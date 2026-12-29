import { api } from "../api";
import { createPortal } from "react-dom";
import { ExpandablePanel } from "../shared/parts";
import { PreviewClock } from "./preview/previewClock";
import { PlaybackPreview } from "./preview/PlaybackPreview";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  AudioLines,
  Play,
  Pause,
  Repeat,
  SkipBack,
  SkipForward,
} from "lucide-react";
import { text as tr, message } from "../shared/locale";
import type { Track } from "../model";
import type { Cue } from "../lyrics/lyrics";
import { timingClock } from "../lyrics/lrc";
import { chord, keyName, type Bindings } from "./StudioOptions";
import { Timeline } from "./Timeline";

export function Transport({
  previewHost,
  track,
  keys,
  lines,
  step,
  redo,
  cue,
  mark,
  finish,
  undo,
  jump,
  word,
  adjust,
}: {
  previewHost: HTMLDivElement | null;
  track: Track;
  keys: Bindings;
  lines: Cue[];
  step: (delta: number) => void;
  redo: () => void;
  cue?: Cue;
  mark: (ms: number) => void;
  finish: (ms: number) => void;
  undo: () => void;
  word: number;
  adjust: (key: "start" | "end", ms: number) => void;
  jump?: { ms: number };
}) {
  const ref = useRef<HTMLAudioElement>(null);
  const [clock] = useState(() => new PreviewClock());
  const [waveform, showWaveform] = useState<boolean>();
  const [url, load] = useState("");
  const [playing, play] = useState(false);
  const [time, set] = useState(0);
  const [length, size] = useState(track.seconds * 1000);
  const [rate, speed] = useState(1);
  const [offset, correct] = useState(0);
  const stampTime = () => Math.max(0, now() + offset);
  const [loop, repeat] = useState(false);
  const [error, report] = useState("");
  const start = cue?.words[0].start;
  const end = cue?.words.at(-1)?.end;
  const canLoop = start != null && end != null && end > start;
  useEffect(() => {
    let active = true;
    api
      .preview(track.path)
      .then((value) => {
        if (active) load(value);
      })
      .catch((e) => report(message(e)));
    return () => {
      active = false;
    };
  }, [track.path]);
  function now() {
    return error || !ref.current?.readyState
      ? time
      : Math.round(ref.current.currentTime * 1000);
  }
  function seek(ms: number) {
    const value = Math.max(0, Math.min(length, ms));
    if (ref.current?.readyState && !error)
      ref.current.currentTime = value / 1000;
    clock.reset(value);
    set(value);
  }
  useEffect(() => {
    if (jump) seek(jump.ms);
  }, [jump]);
  function syncAudio() {
    const ms = ref.current!.currentTime * 1000;
    clock.reset(ms);
    set(Math.round(ms));
  }
  function failed() {
    report(tr("无法播放此格式，可拖动进度条手动打点。"));
  }
  function toggle() {
    const audio = ref.current!;
    if (!audio.paused) audio.pause();
    else if (url && !error) void audio.play().catch(failed);
  }
  const updatePlayback = useEffectEvent(
    (stamp: number, refreshControls: boolean) => {
      const audio = ref.current!;
      const t = audio.currentTime * 1000;
      if (loop && canLoop && (t >= end || t < start)) return seek(start);
      if (audio.paused || audio.seeking || audio.readyState < 3)
        clock.reset(t, stamp);
      else clock.advance(t, stamp, audio.playbackRate);
      if (refreshControls) set(Math.round(t));
    },
  );
  useEffect(() => {
    if (!playing) return;
    let lastControls = -Infinity;
    function update() {
      const stamp = performance.now();
      const refresh = stamp - lastControls >= 1000 / 30;
      updatePlayback(stamp, refresh);
      if (refresh) lastControls = stamp;
      frame = requestAnimationFrame(update);
    }
    let frame = requestAnimationFrame(update);
    return () => cancelAnimationFrame(frame);
  }, [playing]);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        document.querySelector("dialog[open]") ||
        e.target instanceof HTMLTextAreaElement ||
        (e.target instanceof HTMLInputElement && e.target.type !== "range")
      )
        return;
      if (e.isComposing || e.metaKey) return;
      const code = chord(e);
      if (code === keys.previous || code === keys.next)
        seek(now() + (code === keys.previous ? -50 : 50));
      else if (
        code === "Shift+" + keys.previous ||
        code === "Shift+" + keys.next
      )
        seek(now() + (code === "Shift+" + keys.previous ? -1000 : 1000));
      else if (code === keys.up || code === keys.down)
        step(code === keys.up ? -1 : 1);
      else if (code === keys.undo) undo();
      else if (code === keys.redo) redo();
      else if (code === keys.play) {
        if (!e.repeat) toggle();
      } else if (code === keys.mark) {
        if (!e.repeat) mark(stampTime());
      } else if (code === keys.finish) {
        if (!e.repeat) finish(stampTime());
      } else if (code === keys.loop && canLoop) {
        if (!loop) seek(start);
        repeat(!loop);
      } else return;
      e.preventDefault();
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });
  return (
    <section className="transport-panel">
      <audio
        ref={ref}
        src={url || undefined}
        preload="auto"
        onLoadedMetadata={(e) => {
          if (Number.isFinite(e.currentTarget.duration))
            size(Math.round(e.currentTarget.duration * 1000));
          e.currentTarget.playbackRate = rate;
        }}
        onPlay={() => {
          syncAudio();
          play(true);
        }}
        onPause={() => {
          syncAudio();
          play(false);
        }}
        onWaiting={syncAudio}
        onPlaying={syncAudio}
        onSeeked={syncAudio}
        onRateChange={syncAudio}
        onError={failed}
      />
      {previewHost &&
        createPortal(
          <PlaybackPreview lines={lines} clock={clock} selected={cue} />,
          previewHost,
        )}
      <ExpandablePanel id="playback-details" open={!!waveform}>
        {waveform !== undefined && (
          <Timeline
            url={track.size < 128 * 1024 * 1024 ? url : ""}
            length={length}
            time={time}
            seek={seek}
            cue={cue}
            word={word}
            adjust={adjust}
          />
        )}
      </ExpandablePanel>
      <div className="line scrub">
        <button
          aria-label={tr("波形")}
          aria-expanded={!!waveform}
          aria-controls="playback-details"
          onClick={() => showWaveform(!waveform)}
        >
          <AudioLines />
        </button>
        <strong>{timingClock(time)}</strong>
        <input
          className="grow"
          type="range"
          aria-label={tr("播放位置")}
          min={0}
          max={length}
          step={1}
          value={time}
          onChange={(e) => seek(e.target.valueAsNumber)}
        />
        <small>{timingClock(length)}</small>
        <label>
          {tr("打点补偿")}{" "}
          <input
            type="number"
            step={10}
            value={offset || ""}
            placeholder="0"
            onChange={(e) => correct(Math.round(Number(e.target.value)))}
          />{" "}
          ms
        </label>
      </div>
      {error && <small className="error">{error}</small>}
      <div className="line deck">
        <button aria-label="- 50 ms" onClick={() => seek(now() - 50)}>
          <SkipBack />
        </button>
        <button
          className="primary"
          disabled={!!error || !url}
          aria-label={playing ? tr("暂停") : tr("播放")}
          onClick={toggle}
        >
          {playing ? <Pause /> : <Play />}
        </button>
        <button aria-label="+ 50 ms" onClick={() => seek(now() + 50)}>
          <SkipForward />
        </button>
        <button
          aria-label={tr("循环当前行")}
          disabled={!canLoop}
          aria-pressed={loop && canLoop}
          onClick={() => {
            if (!loop && canLoop) seek(start);
            repeat(!loop);
          }}
        >
          <Repeat />
        </button>
        {[0.5, 0.75, 1].map((n) => (
          <button
            key={n}
            aria-pressed={rate === n}
            onClick={() => {
              speed(n);
              ref.current!.playbackRate = n;
            }}
          >
            {n}×
          </button>
        ))}
        <div className="grow" />
        <button
          className="pale"
          disabled={!cue}
          onClick={() => finish(stampTime())}
        >
          {tr("标记结束")} <kbd>{keyName(keys.finish)}</kbd>
        </button>
        <button
          className="primary"
          disabled={!cue}
          onClick={() => mark(stampTime())}
        >
          {tr("打点并前进")} <kbd>{keyName(keys.mark)}</kbd>
        </button>
      </div>
    </section>
  );
}

import { TransitionItem } from "./parts";
import { AnimatePresence } from "motion/react";
import { useEffect, useRef, useState } from "react";
import {
  AudioLines,
  Play,
  Pause,
  Repeat,
  SkipBack,
  SkipForward,
} from "lucide-react";
import { text as tr, message } from "./locale";
import { api, type Track } from "./model";
import type { Cue } from "./lyrics";
import { timingClock } from "./lrc";
import { chord, keyName, type Bindings } from "./StudioOptions";
import { Timeline } from "./Timeline";

export function Transport({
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
    set(value);
  }
  useEffect(() => {
    if (jump) seek(jump.ms);
  }, [jump]);
  function failed() {
    report(tr("无法播放此格式，可拖动进度条手动打点。"));
  }
  function toggle() {
    const audio = ref.current!;
    if (!audio.paused) audio.pause();
    else if (url && !error) void audio.play().catch(failed);
  }
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    function update() {
      const t = Math.round(ref.current!.currentTime * 1000);
      if (loop && canLoop && (t >= end || t < start)) seek(start);
      else {
        set(t);
      }
      frame = requestAnimationFrame(update);
    }
    frame = requestAnimationFrame(update);
    return () => cancelAnimationFrame(frame);
  }, [playing, loop, start, end]);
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
        onPlay={() => play(true)}
        onPause={() => play(false)}
        onError={failed}
      />
      {waveform !== undefined && (
        <div hidden={!waveform}>
          <PlaybackPreview lines={lines} time={time} />
          <Timeline
            url={track.size < 128 * 1024 * 1024 ? url : ""}
            length={length}
            time={time}
            seek={seek}
            cue={cue}
            word={word}
            adjust={adjust}
          />
        </div>
      )}
      <div className="line scrub">
        <button
          aria-label={tr("波形")}
          aria-expanded={!!waveform}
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

function PlaybackPreview({ lines, time }: { lines: Cue[]; time: number }) {
  const playing = lines.filter((line, i) => {
    const first = line.words[0].start;
    const last = line.words.at(-1)!;
    if (first == null || time < first) return false;
    const next = lines[i + 1]?.words[0].start;
    const from = last.start ?? first;
    return (
      time < (last.end ?? (next != null && next > from ? next : from + 3000))
    );
  });
  return (
    <div className="playback-preview">
      <AnimatePresence mode="popLayout">
        {playing.slice(-2).map((cue) => (
          <TransitionItem key={cue.rowId} className={cue.duet ? "duet" : ""}>
            <strong>
              {cue.bg ? "(" : ""}
              {cue.words.map((w, j) => {
                const start = w.start;
                const end = w.end ?? cue.words[j + 1]?.start;
                const progress =
                  start == null || time < start
                    ? 0
                    : end == null || end <= start
                      ? 100
                      : Math.min(100, ((time - start) * 100) / (end - start));
                return (
                  <span
                    key={j}
                    style={{
                      backgroundImage:
                        "linear-gradient(90deg,var(--blue) " +
                        progress +
                        "%, var(--grey) " +
                        progress +
                        "%)",
                    }}
                  >
                    {w.text}
                  </span>
                );
              })}
              {cue.bg ? ")" : ""}
            </strong>
            <small>
              {[cue.translation, cue.roman].filter(Boolean).join(" · ")}
            </small>
          </TransitionItem>
        ))}
      </AnimatePresence>
    </div>
  );
}

import { useEffect, useRef, useState } from "react";
import { Play, Pause, Repeat, SkipBack, SkipForward } from "lucide-react";
import { text as tr, message } from "./locale";
import { api, type Track } from "./model";
import type { Cue } from "./lyrics";
import { clock } from "./lrc";
import { Timeline } from "./Timeline";

export function Transport({
  track,
  cue,
  mark,
  finish,
  undo,
  jump,
  word,
  adjust,
}: {
  track: Track;
  cue?: Cue;
  mark: (ms: number) => void;
  finish: (ms: number) => void;
  undo: () => void;
  word: number;
  adjust: (key: "start" | "end", ms: number) => void;
  jump?: { ms: number };
}) {
  const ref = useRef<HTMLAudioElement>(null);
  const [url, load] = useState("");
  const [playing, play] = useState(false);
  const [time, set] = useState(0);
  const [length, size] = useState(track.seconds * 1000);
  const [rate, speed] = useState(1);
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
      if (e.ctrlKey && e.code === "KeyZ") undo();
      else if (e.ctrlKey || e.altKey || e.metaKey) return;
      else if (e.code === "Space") {
        if (!e.repeat) toggle();
      } else if (e.code === "KeyD") {
        if (!e.repeat) mark(now());
      } else if (e.code === "KeyF") {
        if (!e.repeat) finish(now());
      } else if (e.code === "ArrowLeft" || e.code === "ArrowRight")
        seek(
          now() + (e.code === "ArrowLeft" ? -1 : 1) * (e.shiftKey ? 1000 : 50),
        );
      else return;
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
      <Timeline
        url={track.size < 128 * 1024 * 1024 ? url : ""}
        length={length}
        time={time}
        seek={seek}
        cue={cue}
        word={word}
        adjust={adjust}
      />
      <div className="line scrub">
        <strong>{clock(time / 1000)}</strong>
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
        <small>{clock(length / 1000)}</small>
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
        <button className="pale" disabled={!cue} onClick={() => finish(now())}>
          {tr("标记结束")} <kbd>F</kbd>
        </button>
        <button className="primary" disabled={!cue} onClick={() => mark(now())}>
          {tr("打点并前进")} <kbd>D</kbd>
        </button>
      </div>
    </section>
  );
}

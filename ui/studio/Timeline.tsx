import { useEffect, useRef, useState } from "react";
import { text as tr } from "../shared/locale";
import { clock } from "../lyrics/lrc";
import type { Cue } from "../lyrics/lyrics";

import { spectrogram } from "./spectrum";
async function peaks(url: string, signal: AbortSignal) {
  const response = await fetch(url, { signal });
  if (!response.ok) throw Error(response.statusText);
  const context = new OfflineAudioContext(1, 1, 12000);
  const audio = await context.decodeAudioData(await response.arrayBuffer());
  if (signal.aborted) return;
  const data = audio.getChannelData(0);
  const bins = new Float32Array(Math.ceil(data.length / 120));
  for (let i = 0; i < data.length; i++) {
    const bin = Math.floor(i / 120);
    bins[bin] = Math.max(bins[bin], Math.abs(data[i]));
  }
  return { bins, draw: spectrogram(data) };
}

export function Timeline({
  url,
  length,
  time,
  seek,
  cue,
  word,
  adjust,
}: {
  url: string;
  length: number;
  time: number;
  seek: (ms: number) => void;
  cue?: Cue;
  word: number;
  adjust: (key: "start" | "end", ms: number) => void;
}) {
  const [samples, set] = useState<Awaited<ReturnType<typeof peaks>>>();
  const [frequency, show] = useState(false);
  const [bpm, tempo] = useState(0);
  const [origin, align] = useState(0);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [zoom, change] = useState(12);
  const [width, resize] = useState(0);
  const [drag, startDrag] = useState<number>();
  const [handle, move] = useState<{ key: "start" | "end"; ms: number }>();
  const span = Math.min(zoom * 1000, Math.max(length, 1));
  const left =
    drag ??
    Math.min(Math.max(time - span * 0.36, 0), Math.max(0, length - span));
  const pct = (ms: number) => ((ms - left) / span) * 100 + "%";
  useEffect(() => {
    const watcher = new ResizeObserver(([v]) => resize(v.contentRect.width));
    watcher.observe(canvas.current!);
    return () => watcher.disconnect();
  }, []);
  useEffect(() => {
    if (!url || length > 1800000) return;
    const controller = new AbortController();
    peaks(url, controller.signal)
      .then((v) => {
        if (!controller.signal.aborted) set(v);
      })
      .catch(() => {});
    return () => controller.abort();
  }, [url, length > 1800000]);
  useEffect(() => {
    const el = canvas.current!;
    const ctx = el.getContext("2d")!;
    const scale = devicePixelRatio;
    if (
      el.width !== Math.round(width * scale) ||
      el.height !== Math.round(100 * scale)
    ) {
      el.width = Math.round(width * scale);
      el.height = Math.round(100 * scale);
    }
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, width, 100);
    const colors = getComputedStyle(el);
    ctx.font = "11px Consolas";
    const tick = span <= 6000 ? 500 : span <= 15000 ? 1000 : 5000;
    for (let t = Math.ceil(left / tick) * tick; t <= left + span; t += tick) {
      const x = ((t - left) * width) / span;
      ctx.fillStyle = colors.getPropertyValue("--line");
      ctx.fillRect(x, 18, 1, 82);
      ctx.fillStyle = colors.getPropertyValue("--grey");
      ctx.fillText(clock(t / 1000), x + 4, 12);
    }
    if (bpm >= 20 && bpm <= 400) {
      const period = 60000 / bpm;
      ctx.fillStyle = colors.getPropertyValue("--blue");
      for (
        let i = Math.ceil((left - origin) / period);
        origin + i * period <= left + span;
        i++
      ) {
        ctx.globalAlpha = i % 4 === 0 ? 0.55 : 0.22;
        ctx.fillRect(((origin + i * period - left) * width) / span, 18, 1, 82);
      }
      ctx.globalAlpha = 1;
    }
    if (!samples) return;
    if (frequency) return samples.draw(ctx, left, span, width);
    const past = colors.getPropertyValue("--blue"),
      future = colors.getPropertyValue("--grey");
    for (let x = 0; x < width; x += 3) {
      const ms = left + (span * x) / width;
      const h = Math.max(
        1,
        Math.sqrt(samples.bins[Math.floor(ms / 10)] || 0) * 34,
      );
      ctx.fillStyle = ms <= time ? past : future;
      ctx.fillRect(x, 57 - h, 2, h * 2);
    }
  }, [time, left, width, span, samples, bpm, origin, frequency]);
  return (
    <div className="timeline">
      <div className="line">
        {samples ? (
          <>
            <button aria-pressed={!frequency} onClick={() => show(false)}>
              {tr("波形")}
            </button>
            <button aria-pressed={frequency} onClick={() => show(true)}>
              {tr("频谱")}
            </button>
          </>
        ) : (
          <small>{tr("时间轴")}</small>
        )}
        <div className="grow" />
        <label>
          BPM{" "}
          <input
            type="number"
            placeholder="—"
            value={bpm || ""}
            min={20}
            max={400}
            onChange={(e) => tempo(Number(e.target.value))}
          />
        </label>
        {bpm >= 20 && bpm <= 400 && (
          <button onClick={() => align(time)}>{tr("对齐首拍")}</button>
        )}
        <div className="grow" />
        {[5, 12, 30].map((n) => (
          <button key={n} aria-pressed={zoom === n} onClick={() => change(n)}>
            {n}s
          </button>
        ))}
      </div>
      <div className="wave">
        <canvas ref={canvas} />
        {cue?.words.map(
          (w, i) =>
            w.start != null && (
              <i
                key={i}
                className={i === word ? "selected" : ""}
                style={{
                  left: pct(w.start),
                  width:
                    (Math.max(
                      0,
                      (w.end ?? cue.words[i + 1]?.start ?? w.start) - w.start,
                    ) *
                      100) /
                      span +
                    "%",
                }}
              />
            ),
        )}
        <em style={{ left: pct(time) }} />
        <input
          type="range"
          aria-label={tr("时间轴")}
          min={left}
          max={left + span}
          step={1}
          value={time}
          onPointerDown={() => startDrag(left)}
          onPointerUp={() => startDrag(undefined)}
          onPointerCancel={() => startDrag(undefined)}
          onChange={(e) => seek(e.target.valueAsNumber)}
        />
        {(["start", "end"] as const).map((key) => {
          const ms = handle?.key === key ? handle.ms : cue?.words[word]?.[key];
          if (ms == null || ms < left || ms > left + span) return null;
          return (
            <button
              key={key}
              className={"boundary " + key}
              style={{ left: pct(ms) }}
              aria-label={
                tr(key === "start" ? "开始" : "结束") + " · " + ms + " ms"
              }
              onPointerDown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                startDrag(left);
                move({ key, ms });
              }}
              onPointerMove={(e) => {
                if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
                const x =
                  e.clientX - canvas.current!.getBoundingClientRect().left;
                move({
                  key,
                  ms: Math.max(
                    0,
                    Math.min(length, Math.round(left + (span * x) / width)),
                  ),
                });
              }}
              onPointerUp={() => {
                if (handle) adjust(key, handle.ms);
                move(undefined);
                startDrag(undefined);
              }}
              onPointerCancel={() => {
                move(undefined);
                startDrag(undefined);
              }}
              onKeyDown={(e) => {
                if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
                  e.stopPropagation();
                  e.preventDefault();
                  adjust(
                    key,
                    Math.max(
                      0,
                      Math.min(length, ms + (e.key === "ArrowLeft" ? -10 : 10)),
                    ),
                  );
                }
              }}
            />
          );
        })}
      </div>
    </div>
  );
}

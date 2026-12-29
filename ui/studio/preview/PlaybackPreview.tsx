import {
  memo,
  useMemo,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { useReducedMotion } from "motion/react";
import type { Cue } from "../../lyrics/lyrics";
import { text as tr } from "../../shared/locale";
import type { PreviewClock } from "./previewClock";
import { paintVoice } from "./voicePainter";
import { prepareVoice } from "./pluginMotion";
import { usePreviewScroll } from "./previewScroll";

function lineEnd(lines: Cue[], i: number) {
  const words = lines[i].words;
  const last = words.at(-1)!;
  const from = last.start ?? words[0].start ?? 0;
  const next = lines[i + 1]?.words[0].start;
  return last.end ?? (next != null && next > from ? next : from + 3000);
}

// A new React tree is needed only when entering or leaving a line.
// Glyphs subscribe directly to the same clock, independent of control renders.
function useLineTime(lines: Cue[], clock: PreviewClock) {
  const snapshot = useMemo(() => {
    const edges = lines
      .flatMap((cue, i) => {
        const start = cue.words[0].start;
        return start == null ? [] : [start, lineEnd(lines, i)];
      })
      .sort((a, b) => a - b);
    return () => {
      let lo = 0,
        hi = edges.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (edges[mid] <= clock.time) lo = mid + 1;
        else hi = mid;
      }
      return edges[lo - 1] ?? -1;
    };
  }, [lines, clock]);
  return useSyncExternalStore(clock.subscribe, snapshot, snapshot);
}

export const PlaybackPreview = memo(function PlaybackPreview({
  lines,
  clock,
  selected,
}: {
  lines: Cue[];
  clock: PreviewClock;
  selected?: Cue;
}) {
  const time = useLineTime(lines, clock);
  const reduced = !!useReducedMotion();
  const active = new Set<number>();
  let focus = -1;
  let latest = -1;
  for (let i = 0; i < lines.length; i++) {
    const start = lines[i].words[0].start;
    if (start == null || time < start) continue;
    if (start >= latest) {
      latest = start;
      focus = i;
    }
    if (time < lineEnd(lines, i)) active.add(i);
  }
  // Keep the lead in view when a background voice starts midway through it.
  for (const i of active) if (!lines[i].bg) focus = i;
  if (focus < 0 || (!active.size && selected?.words[0].start == null))
    focus = selected ? lines.indexOf(selected) : 0;
  const panel = usePreviewScroll(
    focus,
    reduced,
    lines,
    Array.from(active).join(","),
  );
  const first = Math.max(0, focus - 10);
  return (
    <section
      ref={panel}
      className="playback-preview"
      aria-label={tr("歌词预览")}
    >
      {lines.slice(first, focus + 11).map((cue, j) => {
        const i = first + j;
        const playing = active.has(i);
        return (
          <PreviewLine
            key={cue.rowId}
            cue={cue}
            focus={i === focus}
            playing={playing}
            clock={clock}
            end={lineEnd(lines, i)}
            reduced={reduced}
          />
        );
      })}
    </section>
  );
});

const PreviewLine = memo(function PreviewLine({
  cue,
  focus,
  clock,
  playing,
  end,
  reduced,
}: {
  cue: Cue;
  focus: boolean;
  clock: PreviewClock;
  playing: boolean;
  end: number;
  reduced: boolean;
}) {
  const text = useRef<HTMLElement>(null);
  // A plain line timestamp has no per-word duration to sweep.
  const timed = cue.words.length > 1 || cue.words[0].end != null;
  const voice = useMemo(
    () => (timed ? prepareVoice(cue, end) : null),
    [cue, end, timed],
  );
  const painter = useRef<ReturnType<typeof paintVoice> | null>(null);
  useLayoutEffect(() => {
    if (!timed) return;
    const controller = paintVoice(text.current!, clock, reduced);
    painter.current = controller;
    return () => {
      controller.dispose();
      painter.current = null;
    };
  }, [timed, clock, reduced]);
  useLayoutEffect(() => {
    if (voice) painter.current?.update(voice);
  }, [voice, clock, reduced]);
  useLayoutEffect(() => {
    painter.current?.activate(playing);
  }, [playing, voice, clock, reduced]);
  return (
    <div
      className="preview-line"
      data-id={cue.rowId}
      data-active={playing}
      data-timed={timed}
      data-focus={focus}
      data-duet={cue.duet}
      data-bg={cue.bg}
    >
      <strong ref={text}>
        {cue.bg && "("}
        {cue.words.map((word, i) =>
          word.rest ? null : (
            <span className="preview-word" key={i}>
              {voice
                ? voice.words[i].glyphs.map((glyph, j) => (
                    <span className="preview-glyph" key={j}>
                      {glyph}
                    </span>
                  ))
                : word.text}
            </span>
          ),
        )}
        {cue.bg && ")"}
        {voice && <canvas aria-hidden="true" />}
      </strong>
      {cue.translation && <small>{cue.translation}</small>}
      {cue.roman && <small>{cue.roman}</small>}
    </div>
  );
});

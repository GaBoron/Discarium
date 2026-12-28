import {
  useCallback,
  useLayoutEffect,
  useRef,
  type CSSProperties,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import type { Cue } from "./lyrics";

function lineEnd(lines: Cue[], index: number) {
  const words = lines[index].words;
  const last = words.at(-1)!;
  const from = last.start ?? words[0].start ?? 0;
  const next = lines[index + 1]?.words[0].start;
  return last.end ?? (next != null && next > from ? next : from + 3000);
}

export function PlaybackPreview({
  lines,
  time,
  selected,
}: {
  lines: Cue[];
  time: number;
  selected?: Cue;
}) {
  const visible: { cue: Cue; end: number }[] = [];
  for (let i = lines.length - 1; i >= 0 && visible.length < 2; i--) {
    const cue = lines[i];
    const start = cue.words[0].start;
    if (start == null || time < start) continue;
    const end = lineEnd(lines, i);
    if (time < end) visible.unshift({ cue, end });
  }
  // Keep the editing context visible before the first mark and in gaps.
  if (!visible.length && selected) visible.push({ cue: selected, end: 0 });

  return (
    <div className="playback-preview" data-overlap={visible.length > 1}>
      <AnimatePresence initial={false} mode="popLayout">
        {visible.map(({ cue, end }) => (
          <motion.div
            key={cue.rowId}
            className="preview-voice"
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -10 }}
            transition={{ duration: 0.2 }}
          >
            <PreviewLine cue={cue} time={time} end={end} />
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

function PreviewLine({
  cue,
  time,
  end,
}: {
  cue: Cue;
  time: number;
  end: number;
}) {
  const viewport = useRef<HTMLDivElement>(null);
  const reduced = useReducedMotion();
  let current = -1;
  if (end) {
    for (let i = cue.words.length - 1; i >= 0; i--) {
      const { start, rest } = cue.words[i];
      if (!rest && start != null && start <= time) {
        current = i;
        break;
      }
    }
  }
  const follow = useCallback(() => {
    const box = viewport.current!;
    const word = box.querySelector<HTMLElement>('[aria-current="true"]');
    const top = word
      ? word.offsetTop + (word.offsetHeight - box.clientHeight) / 2
      : 0;
    box.scrollTo({
      top: Math.max(0, top),
      behavior: reduced ? "instant" : "smooth",
    });
  }, [reduced]);
  useLayoutEffect(follow, [current, follow]);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(follow);
    observer.observe(viewport.current!);
    return () => observer.disconnect();
  }, [follow]);
  return (
    <div
      className="preview-viewport scroll"
      ref={viewport}
      data-duet={cue.duet}
      data-bg={cue.bg}
    >
      <div className="preview-text">
        <strong>
          {cue.bg && "("}
          {cue.words.map((word, i) => {
            if (word.rest) return null;
            const start = word.start;
            const stop = word.end ?? cue.words[i + 1]?.start ?? end;
            const fraction =
              !end || start == null || time < start
                ? 0
                : stop <= start
                  ? 1
                  : Math.min(1, (time - start) / (stop - start));
            return (
              <span
                key={i}
                aria-current={i === current}
                data-singing={i === current && fraction < 1}
                style={{ "--edge": fraction * 120 - 10 + "%" } as CSSProperties}
              >
                {word.text}
              </span>
            );
          })}
          {cue.bg && ")"}
        </strong>
        {cue.translation && <small>{cue.translation}</small>}
        {cue.roman && <small>{cue.roman}</small>}
      </div>
    </div>
  );
}

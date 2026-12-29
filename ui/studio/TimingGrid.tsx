import { memo, useEffect, useRef } from "react";
import { AnimatePresence, motion } from "motion/react";
import { TransitionItem } from "../shared/parts";
import { text as tr } from "../shared/locale";
import { timingClock } from "../lyrics/lrc";
import { wordsOf, type Score } from "./score";
import type { Cue } from "../lyrics/lyrics";

type Navigation = {
  select: (line: number, word?: number) => void;
  seek: (jump: { ms: number }) => void;
};

export function TimingGrid({
  score,
  select,
  seek,
}: Navigation & { score: Score }) {
  const { lines, line, word } = score;
  const active = useRef<HTMLButtonElement>(null);
  const outline = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const observer = new ResizeObserver(() => {
      active.current?.scrollIntoView({ block: "nearest" });
      outline.current?.scrollIntoView({ block: "nearest" });
    });
    observer.observe(panel.current!);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    const options: ScrollIntoViewOptions = {
      block: "nearest",
      inline: "nearest",
      behavior: matchMedia("(prefers-reduced-motion: reduce)").matches
        ? "instant"
        : "smooth",
    };
    active.current?.scrollIntoView(options);
    outline.current?.scrollIntoView(options);
  }, [line, word, lines]);

  return (
    <div ref={panel} className="score-grid grow">
      <section className="column cue-list" aria-label={tr("歌词速览")}>
        <div className="line">
          <b className="grow">{tr("歌词速览")}</b>
          <small>
            {line + 1} / {lines.length}
          </small>
        </div>
        <div className="scroll">
          {lines.map((cue, i) => (
            <button
              key={cue.rowId}
              ref={i === line ? outline : null}
              aria-current={i === line}
              onClick={() => select(i)}
              onDoubleClick={() => {
                const ms = cue.words[0].start;
                if (ms != null) seek({ ms });
              }}
            >
              <small>{i + 1}</small>
              <span>
                {wordsOf(cue).trim() ||
                  tr(cue.words.some((w) => w.rest) ? "空拍" : "未填写")}
              </span>
            </button>
          ))}
        </div>
      </section>
      <motion.div layoutScroll className="scroll cue-scroll">
        <AnimatePresence mode="popLayout">
          {lines.map((cue, i) => (
            <TransitionItem key={cue.rowId} position={i}>
              <CueRow
                cue={cue}
                index={i}
                word={i === line ? word : -1}
                active={active}
                select={select}
                seek={seek}
              />
            </TransitionItem>
          ))}
        </AnimatePresence>
      </motion.div>
    </div>
  );
}

function TimeStamp({ kind, ms }: { kind: "start" | "end"; ms: number | null }) {
  return (
    <span
      className="cue-time"
      data-kind={kind}
      data-empty={ms == null}
      title={tr(kind === "start" ? "开始" : "结束")}
    >
      {ms == null ? "—" : timingClock(ms)}
    </span>
  );
}

// Only the previous and next active rows need to redraw when timing advances.
const CueRow = memo(function CueRow({
  cue: c,
  index: i,
  word,
  active,
  select,
  seek,
}: Navigation & {
  cue: Cue;
  index: number;
  word: number;
  active: React.RefObject<HTMLButtonElement | null>;
}) {
  return (
    <div className="cue-row" aria-current={word >= 0}>
      <button
        className="cue-index"
        onClick={() => select(i)}
        onDoubleClick={() => {
          const ms = c.words[0].start;
          if (ms != null) seek({ ms });
        }}
      >
        {i + 1}
        {c.bg && <small>BG</small>}
        {c.duet && <small>V2</small>}
      </button>
      <div>
        <div className="tokens">
          {c.words.map((w, j) => {
            const selected = j === word;
            return (
              <button
                key={j}
                ref={selected ? active : null}
                aria-pressed={selected}
                onClick={() => select(i, j)}
                onDoubleClick={() => w.start != null && seek({ ms: w.start })}
              >
                <TimeStamp kind="start" ms={w.start} />
                <span>{w.rest ? tr("空拍") : w.text || tr("未填写")}</span>
                <TimeStamp kind="end" ms={w.end} />
              </button>
            );
          })}
        </div>
        {c.translation && <small>{c.translation}</small>}
        {c.roman && <small>{c.roman}</small>}
      </div>
      <div className="cue-range">
        <TimeStamp kind="start" ms={c.words[0].start} />
        <TimeStamp kind="end" ms={c.words.at(-1)!.end} />
      </div>
    </div>
  );
});

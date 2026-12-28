import { memo, useMemo, type CSSProperties } from "react";
import { useReducedMotion } from "motion/react";
import type { Cue } from "./lyrics";
import { text as tr } from "./locale";
import { prepareVoice } from "./pluginMotion";
import { usePreviewScroll } from "./previewScroll";

function lineEnd(lines: Cue[], i: number) {
  const words = lines[i].words;
  const last = words.at(-1)!;
  const from = last.start ?? words[0].start ?? 0;
  const next = lines[i + 1]?.words[0].start;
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
            time={playing ? time : null}
            end={lineEnd(lines, i)}
            reduced={reduced}
          />
        );
      })}
    </section>
  );
}

const PreviewLine = memo(function PreviewLine({
  cue,
  focus,
  time,
  end,
  reduced,
}: {
  cue: Cue;
  focus: boolean;
  time: number | null;
  end: number;
  reduced: boolean;
}) {
  const playing = time != null;
  const voice = useMemo(
    () => (playing ? prepareVoice(cue, end) : null),
    [cue, end, playing],
  );
  const frame = time == null ? null : voice?.sample(time, reduced);
  return (
    <div
      className="preview-line"
      data-id={cue.rowId}
      data-active={playing}
      data-focus={focus}
      data-duet={cue.duet}
      data-bg={cue.bg}
    >
      <strong>
        {cue.bg && "("}
        {voice && frame
          ? voice.words.map(({ glyphs, offset }, i) => (
              <span key={i} className="preview-word">
                {glyphs.map((glyph, j) => {
                  const at = offset + j * 5;
                  const progress = Math.max(
                    0,
                    Math.min(1, frame[i] * glyphs.length - j),
                  );
                  const style: CSSProperties & { "--edge": string } = {
                    "--edge": progress * 120 - 10 + "%",
                  };
                  if (!reduced) {
                    style.transform = `translate(${frame[at + 2]}em,${-frame[at]}em) scale(${frame[at + 1]})`;
                    if (frame[at + 3] > 0)
                      style.textShadow = `0 0 ${frame[at + 4]}em color-mix(in srgb,var(--blue) ${frame[at + 3] * 100}%,transparent)`;
                  }
                  return (
                    <span className="preview-glyph" key={j} style={style}>
                      {glyph}
                    </span>
                  );
                })}
              </span>
            ))
          : cue.words.map((word, i) =>
              word.rest ? null : (
                <span key={i} className="preview-word">
                  {word.text}
                </span>
              ),
            )}
        {cue.bg && ")"}
      </strong>
      {cue.translation && <small>{cue.translation}</small>}
      {cue.roman && <small>{cue.roman}</small>}
    </div>
  );
});

import type { prepareVoice } from "./pluginMotion";
import type { PreviewClock } from "./previewClock";

type Voice = ReturnType<typeof prepareVoice>;

// Use measured advances, so narrow letters, wide glyphs and wrapped fragments
// share one continuous highlight edge. Distances are in local CSS pixels.
export function paintVoice(
  root: HTMLElement,
  voice: Voice,
  clock: PreviewClock,
  reduced: boolean,
) {
  const nodes = root.querySelectorAll<HTMLElement>(".preview-glyph");
  let cursor = 0;
  const words = voice.words.map(({ glyphs, offset }) => ({
    width: 0,
    parts: glyphs.map((_, j) => ({
      node: nodes[cursor++],
      at: offset + j * 5,
      left: 0,
      width: 0,
      edge: NaN,
      lift: NaN,
      scale: NaN,
      shift: NaN,
      glow: NaN,
    })),
  }));
  let fade = 0;
  function draw(ms: number) {
    const frame = voice.sample(ms, reduced);
    for (let i = 0; i < words.length; i++) {
      const word = words[i];
      const edge = frame[i] * (word.width + fade) - fade / 2;
      for (const part of word.parts) {
        const { node, at } = part;
        const local = Math.max(
          -fade / 2,
          Math.min(part.width + fade / 2, edge - part.left),
        );
        if (local !== part.edge) {
          part.edge = local;
          node.style.setProperty("--edge", local + "px");
        }
        if (reduced) continue;
        const lift = frame[at],
          scale = frame[at + 1],
          shift = frame[at + 2],
          glow = frame[at + 3];
        if (
          lift !== part.lift ||
          scale !== part.scale ||
          shift !== part.shift
        ) {
          part.lift = lift;
          part.scale = scale;
          part.shift = shift;
          node.style.transform = `translate3d(${shift}em,${-lift}em,0) scale(${scale})`;
        }
        if (glow !== part.glow) {
          part.glow = glow;
          node.style.textShadow =
            glow > 0
              ? `0 0 ${frame[at + 4]}em color-mix(in srgb,var(--preview-ink) ${glow * 100}%,transparent)`
              : "";
        }
      }
    }
  }
  function measure() {
    fade = parseFloat(getComputedStyle(root).fontSize) * 0.5;
    for (const word of words) {
      word.width = 0;
      for (const part of word.parts) {
        part.left = word.width;
        part.width = parseFloat(getComputedStyle(part.node).width);
        word.width += part.width;
      }
    }
    draw(clock.time);
  }
  measure();
  const observer = new ResizeObserver(measure);
  observer.observe(root);
  const unsubscribe = clock.subscribe(draw);
  return () => {
    unsubscribe();
    observer.disconnect();
    if (!reduced)
      for (const node of nodes) {
        node.style.transform = "";
        node.style.textShadow = "";
      }
  };
}

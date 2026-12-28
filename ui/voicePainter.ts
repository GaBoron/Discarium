import type { prepareVoice } from "./pluginMotion";
import type { PreviewClock } from "./previewClock";
import { measureVoice } from "./glyphAtlas";
import { paintFrame } from "./glyphRaster";

// Keep the same masks through entry and release, including when the next
// voice has already started. Match ActivationEnvelope's 300/450 ms ramps.
export function paintVoice(
  root: HTMLElement,
  clock: PreviewClock,
  reduced: boolean,
) {
  const canvas = root.querySelector("canvas")!;
  const ctx = canvas.getContext("2d")!;
  let voice: ReturnType<typeof prepareVoice>;
  let layout: ReturnType<typeof measureVoice>;
  let image: ImageData;
  let active = false;
  let level = 0;
  let lastTime = clock.time;
  let frame = 0;
  let unsubscribe: (() => void) | undefined;
  function draw() {
    if (!layout) return;
    const dark = document.documentElement.dataset.theme === "dark";
    const motion = level > 0 ? voice.sample(lastTime, reduced) : null;
    paintFrame(image, layout.words, motion, layout.em, level, reduced, dark);
    ctx.putImageData(image, 0, 0);
  }
  function measure() {
    layout = measureVoice(root, voice);
    if (!layout) {
      delete root.dataset.painted;
      canvas.width = 0;
      return;
    }
    const { width, height, pad, ratio } = layout;
    if (canvas.width !== width || canvas.height !== height || !image) {
      canvas.width = width;
      canvas.height = height;
      image = ctx.createImageData(width, height);
    }
    canvas.style.width = width / ratio + "px";
    canvas.style.height = height / ratio + "px";
    canvas.style.inset = -pad / ratio + "px auto auto " + -pad / ratio + "px";
    draw();
    root.dataset.painted = "true";
  }
  const observer = new ResizeObserver(measure);
  observer.observe(root);
  const theme = new MutationObserver(draw);
  theme.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });
  return {
    // Editing a boundary changes the timing data, never restart the ongoing
    // rise or release just because the score object acquired a new identity.
    update(next: ReturnType<typeof prepareVoice>) {
      voice = next;
      measure();
    },
    activate(next: boolean) {
      if (active === next) return;
      active = next;
      cancelAnimationFrame(frame);
      unsubscribe?.();
      if (active) {
        lastTime = clock.time;
        unsubscribe = clock.subscribe((ms) => {
          lastTime = ms;
          if (!frame) draw();
        });
      }
      const from = level;
      const to = active ? 1 : 0;
      const start = performance.now();
      const duration = active ? 300 : 450;
      function blend(now: number) {
        const t = reduced
          ? 1
          : Math.min(1, Math.max(0, (now - start) / duration));
        level = from + (to - from) * t;
        draw();
        frame = t < 1 ? requestAnimationFrame(blend) : 0;
      }
      blend(start);
    },
    dispose() {
      cancelAnimationFrame(frame);
      unsubscribe?.();
      observer.disconnect();
      theme.disconnect();
      delete root.dataset.painted;
    },
  };
}

import type { GlyphMask, WordRun } from "./glyphRaster";
import type { prepareVoice } from "./pluginMotion";

// Reuse glyphs across adjacent lines. Rows keep their own references when
// entries leave the cache, so eviction never touches a playing frame.
const cache = new Map<string, GlyphMask>();
let sample: HTMLCanvasElement;
let target: HTMLCanvasElement;

function coverage(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
) {
  const pixels = ctx.getImageData(0, 0, width, height).data;
  const mask = new Uint8ClampedArray(width * height);
  for (let i = 0; i < mask.length; i++) mask[i] = pixels[i * 4 + 3];
  return mask;
}

function raster(text: string, font: string, em: number, advance: number) {
  const key = font + "|" + text;
  const found = cache.get(key);
  if (found) return found;
  const width = Math.ceil(advance + em);
  const height = Math.ceil(em * 2);
  // Supersample before caching. The margin leaves transparent neighbours
  // for bilinear sampling, descenders and the long-note glow.
  sample ??= document.createElement("canvas");
  target ??= document.createElement("canvas");
  sample.width = width * 2;
  sample.height = height * 2;
  const ctx = sample.getContext("2d")!;
  ctx.scale(2, 2);
  ctx.font = font;
  ctx.textAlign = "center";
  const metrics = ctx.measureText(text);
  const baseline =
    height / 2 +
    (metrics.fontBoundingBoxAscent - metrics.fontBoundingBoxDescent) / 2;
  ctx.fillText(text, width / 2, baseline);
  target.width = width;
  target.height = height;
  const output = target.getContext("2d", { willReadFrequently: true })!;
  output.drawImage(sample, 0, 0, width, height);
  const alpha = coverage(output, width, height);
  output.clearRect(0, 0, width, height);
  output.filter = `blur(${em * 0.14}px)`;
  output.drawImage(sample, 0, 0, width, height);
  const halo = coverage(output, width, height);
  const mask = { width, height, alpha, halo };
  if (cache.size >= 512) cache.delete(cache.keys().next().value!);
  cache.set(key, mask);
  return mask;
}

export function measureVoice(
  root: HTMLElement,
  voice: ReturnType<typeof prepareVoice>,
) {
  const style = getComputedStyle(root);
  const rect = root.getBoundingClientRect();
  const width = parseFloat(style.width);
  if (!rect.width || !width || !rect.height) return;
  const ratio = Math.max(1, window.devicePixelRatio);
  // Remove the current row spring's scale from all DOM measurements.
  const unit = (ratio * width) / rect.width;
  const em = parseFloat(style.fontSize) * ratio;
  const pad = Math.ceil(em * 0.6);
  // Leave extremely tall pasted passages in the normal text layout rather
  // than exceeding the backing store limits of the WebView.
  if (rect.height * unit > 8192 || rect.height * unit * width * ratio > 4000000)
    return;
  const font = `${style.fontWeight} ${em}px ${style.fontFamily}`;
  const nodes = root.querySelectorAll<HTMLElement>(".preview-glyph");
  let index = 0;
  const words: WordRun[] = voice.words.map(({ glyphs, offset }) => {
    const run: WordRun = { width: 0, glyphs: [] };
    glyphs.forEach((text, j) => {
      const bounds = nodes[index++].getBoundingClientRect();
      const advance = bounds.width * unit;
      if (text.trim())
        run.glyphs.push({
          mask: raster(text, font, em, advance),
          x: pad + (bounds.left - rect.left + bounds.width / 2) * unit,
          y: pad + (bounds.top - rect.top + bounds.height / 2) * unit,
          left: run.width,
          advance,
          at: offset + j * 5,
        });
      run.width += advance;
    });
    return run;
  });
  return {
    words,
    em,
    pad,
    ratio,
    width: Math.ceil(width * ratio) + 2 * pad,
    height: Math.ceil(rect.height * unit) + 2 * pad,
  };
}

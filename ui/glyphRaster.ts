// The masks are rasterized once. Interpolate their coverage in device pixels
// instead of asking the text rasterizer to hint a new baseline every frame.
export type GlyphMask = {
  width: number;
  height: number;
  alpha: Uint8ClampedArray;
  halo: Uint8ClampedArray;
};
export type Glyph = {
  mask: GlyphMask;
  x: number;
  y: number;
  advance: number;
  left: number;
  at: number;
};
export type WordRun = { width: number; glyphs: Glyph[] };

function bilinear(
  mask: Uint8ClampedArray,
  i: number,
  stride: number,
  x: number,
  y: number,
) {
  const top = mask[i] + x * (mask[i + 1] - mask[i]);
  const bottom =
    mask[i + stride] + x * (mask[i + stride + 1] - mask[i + stride]);
  return top + y * (bottom - top);
}

export function paintFrame(
  image: ImageData,
  words: WordRun[],
  frame: Float32Array | null,
  em: number,
  intensity: number,
  reduced: boolean,
  dark: boolean,
) {
  const { data, width, height } = image;
  data.fill(0);
  const fade = em * 0.5;
  const base = 0.38 + 0.2 * intensity;
  for (let i = 0; i < words.length; i++) {
    const word = words[i];
    const progress = frame?.[i] ?? 0;
    const edge = progress * (word.width + fade) - fade * 0.5;
    for (const { mask, x, y, advance, left, at } of word.glyphs) {
      const { width: w, height: h, alpha, halo } = mask;
      const motion = frame && !reduced ? frame : null;
      const lift = motion ? motion[at] * em * intensity : 0;
      const scale = motion ? 1 + (motion[at + 1] - 1) * intensity : 1;
      const shift = motion ? motion[at + 2] * em * intensity : 0;
      const glow = motion ? motion[at + 3] * intensity : 0;
      // As in WordHighlightPainter, scale around the bottom centre of the glyph.
      const dx = x + shift - (w * scale) / 2;
      const dy = y - lift - (h * scale) / 2 + (1 - scale) * em * 0.5;
      const right = Math.min(width, Math.ceil(dx + w * scale));
      const bottom = Math.min(height, Math.ceil(dy + h * scale));
      for (let py = Math.max(0, Math.floor(dy)); py < bottom; py++) {
        const sy = (py + 0.5 - dy) / scale - 0.5;
        if (sy < 0 || sy >= h - 1) continue;
        const row = Math.floor(sy);
        const fy = sy - row;
        for (let px = Math.max(0, Math.floor(dx)); px < right; px++) {
          const sx = (px + 0.5 - dx) / scale - 0.5;
          if (sx < 0 || sx >= w - 1) continue;
          const column = Math.floor(sx);
          const index = row * w + column;
          const fx = sx - column;
          const ink = bilinear(alpha, index, w, fx, fy);
          const bloom = glow > 0 ? bilinear(halo, index, w, fx, fy) * glow : 0;
          if (ink === 0 && bloom === 0) continue;
          const distance = left + advance / 2 + sx + 0.5 - w / 2;
          const lit =
            progress === 0
              ? 0
              : progress === 1
                ? 1
                : Math.max(0, Math.min(1, 0.5 + (edge - distance) / fade));
          const coverage = ink * (base + (1 - base) * lit * intensity);
          const a = coverage + bloom * (1 - coverage / 255);
          const pos = (py * width + px) * 4;
          data[pos] = dark ? 255 : 32;
          data[pos + 1] = dark ? 255 : 33;
          data[pos + 2] = dark ? 255 : 36;
          data[pos + 3] += a * (1 - data[pos + 3] / 255);
        }
      }
    }
  }
}

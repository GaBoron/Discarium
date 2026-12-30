// A 256-sample Hann window at 12 kHz gives 46.875 Hz bins.
// Cache one second per tile so scrubbing never transforms an entire song.
const N = 256;
const windowFn = Float32Array.from(
  { length: N },
  (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1)),
);
const cos = Float32Array.from({ length: N / 2 }, (_, i) =>
  Math.cos((2 * Math.PI * i) / N),
);
const sin = Float32Array.from(
  { length: N / 2 },
  (_, i) => -Math.sin((2 * Math.PI * i) / N),
);
const reversed = Uint8Array.from({ length: N }, (_, i) =>
  parseInt(i.toString(2).padStart(8, "0").split("").reverse().join(""), 2),
);

export function waveformPeaks(data: Float32Array) {
  const bins = new Float32Array(Math.ceil(data.length / 120));
  for (let bin = 0; bin < bins.length; bin++) {
    const end = Math.min(data.length, (bin + 1) * 120);
    let peak = 0;
    for (let i = bin * 120; i < end; i++)
      peak = Math.max(peak, Math.abs(data[i]));
    bins[bin] = peak;
  }
  return bins;
}

function workspace() {
  return {
    real: new Float32Array(N),
    imag: new Float32Array(N),
    bins: new Uint8ClampedArray(N / 2),
  };
}

export function spectrum(
  data: Float32Array,
  offset: number,
  scratch = workspace(),
) {
  const { real, imag, bins } = scratch;
  // Bit reversal replaces every real sample, including zero padding at EOF.
  imag.fill(0);
  for (let i = 0; i < N; i++)
    real[reversed[i]] = (data[offset + i] ?? 0) * windowFn[i];
  for (let n = 2; n <= N; n *= 2) {
    for (let base = 0; base < N; base += n) {
      for (let j = 0; j < n / 2; j++) {
        const k = (j * N) / n,
          a = base + j,
          b = a + n / 2;
        const x = cos[k] * real[b] - sin[k] * imag[b];
        const y = sin[k] * real[b] + cos[k] * imag[b];
        real[b] = real[a] - x;
        imag[b] = imag[a] - y;
        real[a] += x;
        imag[a] += y;
      }
    }
  }
  for (let i = 0; i < bins.length; i++)
    bins[i] =
      255 + 70 * Math.log10(Math.max(1e-6, Math.hypot(real[i], imag[i]) / 64));
  return bins;
}

export function spectrogram(data: Float32Array) {
  const tiles = new Map<number, HTMLCanvasElement>();
  const scratch = workspace();
  function tile(second: number) {
    const previous = tiles.get(second);
    if (previous) return previous;
    const el = document.createElement("canvas");
    el.width = 50;
    el.height = N / 2;
    const ctx = el.getContext("2d")!;
    const image = ctx.createImageData(50, N / 2);
    const pixels = image.data;
    for (let i = 0; i < 50; i++) {
      const bins = spectrum(data, second * 12000 + i * 240, scratch);
      for (let j = 0; j < N / 2; j++) {
        const offset = ((N / 2 - 1 - j) * 50 + i) * 4;
        const v = bins[j];
        pixels[offset] = 36;
        pixels[offset + 1] = 80 + v / 3;
        pixels[offset + 2] = 246;
        pixels[offset + 3] = v;
      }
    }
    ctx.putImageData(image, 0, 0);
    if (tiles.size >= 64) tiles.delete(tiles.keys().next().value!);
    tiles.set(second, el);
    return el;
  }
  return (
    ctx: CanvasRenderingContext2D,
    left: number,
    span: number,
    width: number,
  ) => {
    const scale = width / span;
    for (let i = Math.floor(left / 1000); i * 1000 < left + span; i++)
      ctx.drawImage(tile(i), (i * 1000 - left) * scale, 20, 1000 * scale, 80);
  };
}

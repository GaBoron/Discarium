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

export function spectrum(data: Float32Array, offset: number) {
  const real = new Float32Array(N),
    imag = new Float32Array(N);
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
  return Uint8ClampedArray.from(
    real.subarray(0, N / 2),
    (v, i) =>
      255 + 70 * Math.log10(Math.max(1e-6, Math.hypot(v, imag[i]) / 64)),
  );
}

export function spectrogram(data: Float32Array) {
  const tiles = new Map<number, HTMLCanvasElement>();
  function tile(second: number) {
    const previous = tiles.get(second);
    if (previous) return previous;
    const el = document.createElement("canvas");
    el.width = 50;
    el.height = N / 2;
    const ctx = el.getContext("2d")!;
    const image = ctx.createImageData(50, N / 2);
    for (let i = 0; i < 50; i++) {
      const bins = spectrum(data, second * 12000 + i * 240);
      for (let j = 0; j < N / 2; j++) {
        const offset = ((N / 2 - 1 - j) * 50 + i) * 4;
        const v = bins[j];
        image.data.set([36, 80 + v / 3, 246, v], offset);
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

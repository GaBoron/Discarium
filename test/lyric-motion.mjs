// Run with node --test test/lyric-motion.mjs from the repository root.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "vite";

let server, motion;
before(async () => {
  server = await createServer({
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  });
  motion = await server.ssrLoadModule("/ui/studio/preview/pluginMotion.ts");
});
after(async () => server?.close());

test("position and velocity survive retargeting at different frame rates", () => {
  const follow = (fps) => {
    const spring = new motion.Spring(0);
    const positions = [];
    for (let i = 0; i < fps; i++) {
      positions.push(spring.step(100, 1 / fps, 76, Math.sqrt(76) * 1.44));
    }
    assert.ok(Math.max(...positions) > 103 && Math.max(...positions) < 105);
    assert.ok(Math.abs(spring.value - 100) < 1);
    const prev = spring.value;
    spring.step(0, 1 / fps, 90, 15);
    assert.ok(spring.value > 90 && spring.value < prev);
    return positions;
  };
  const slow = follow(30),
    fast = follow(120);
  slow.forEach((y, i) => assert.ok(Math.abs(y - fast[i * 4 + 3]) < 0.001));
});

test("long-note frames preserve progress, glyph offsets and independent voices", () => {
  const cue = {
    bg: false,
    words: [
      { start: 0, end: 2000, text: "ab" },
      { start: 2000, end: 3000, text: "c" },
    ],
  };
  const lead = motion.prepareVoice(cue, 3000);
  const backing = motion.prepareVoice({ ...cue, bg: true }, 3000);
  const first = lead.words[0].offset;
  let previous = -1;
  for (let ms = 0; ms <= 2000; ms += 10) {
    const frame = lead.sample(ms, false);
    assert.ok(frame.every(Number.isFinite));
    assert.ok(frame[0] >= previous);
    previous = frame[0];
    assert.ok(Math.abs(frame[0] - ms / 2000) < 1e-6);
    assert.equal(frame[1], 0);
    if (ms === 1000) {
      assert.ok(frame[first + 1] > 1);
      assert.ok(frame[first + 3] > 0);
      assert.notEqual(frame[first], frame[first + 5]);
      assert.ok(backing.sample(ms, false)[first] > frame[first]);
    }
  }
  assert.deepEqual([...lead.sample(2500, true)], [1, 0.5]);
  assert.deepEqual([...lead.sample(500, true)], [0.25, 0]);
});

test("rest markers and combining characters share the correct frame layout", () => {
  const voice = motion.prepareVoice(
    {
      bg: false,
      words: [
        { rest: true, text: "", start: 0, end: 100 },
        { text: "é", start: 100, end: null },
        { text: "尾", start: null, end: null },
      ],
    },
    1100,
  );
  assert.equal(voice.words[1].glyphs.length, 1);
  assert.equal(voice.words[1].offset, 6);
  assert.deepEqual([...voice.sample(600, true)], [1, 0.5, 0]);
});

test("sparse audio readings produce continuous frames at playback speed", async () => {
  const { PreviewClock } = await server.ssrLoadModule("/ui/studio/preview/previewClock.ts");
  for (const hz of [60, 120]) {
    for (const speed of [0.5, 0.75, 1]) {
      const clock = new PreviewClock();
      clock.reset(1000, 0);
      const frames = [];
      const stop = clock.subscribe((ms) => frames.push(ms));
      for (let i = 1; i <= hz; i++) {
        const now = (i * 1000) / hz;
        clock.advance(1000 + Math.floor(now / 250) * 250 * speed, now, speed);
      }
      assert.equal(frames.length, hz);
      frames.forEach((ms, i) =>
        assert.ok(
          Math.abs(ms - 1000 - (((i + 1) * 1000) / hz) * speed) < 0.001,
        ),
      );
      clock.reset(200, 1001);
      assert.equal(frames.at(-1), 200);
      stop();
      clock.advance(200, 1020, speed);
      assert.equal(frames.at(-1), 200);
    }
  }
});

test("stalled audio stops extrapolating and a seek resets the estimate", async () => {
  const { PreviewClock } = await server.ssrLoadModule("/ui/studio/preview/previewClock.ts");
  const clock = new PreviewClock();
  clock.reset(0, 0);
  for (let i = 1; i <= 100; i++) clock.advance(0, i * 10, 1);
  assert.equal(clock.time, 350);
  clock.reset(5000, 1000);
  clock.advance(5016, 1016, 1);
  assert.equal(clock.time, 5016);
  clock.advance(300, 1032, 1);
  assert.equal(clock.time, 300);
});

// A small coverage mask with two strokes lets the test measure position in
// the final RGBA buffer, regardless of font availability on the build host.
function rasterFixture() {
  const alpha = new Uint8ClampedArray(32 * 32);
  for (let y = 8; y < 24; y++) {
    for (let x = 8; x < 24; x++)
      if (x === 10 || y === 15) alpha[y * 32 + x] = 255;
  }
  const mask = {
    alpha,
    width: 32,
    height: 32,
    halo: new Uint8ClampedArray(32 * 32),
  };
  const image = {
    width: 64,
    height: 40,
    data: new Uint8ClampedArray(64 * 40 * 4),
  };
  const glyph = { mask, x: 20, y: 20, advance: 16, left: 0, at: 2 };
  function pixel(x, y) {
    return image.data[(y * 64 + x) * 4 + 3];
  }
  function center() {
    let weight = 0,
      sum = 0;
    for (let y = 0; y < 40; y++)
      for (let x = 0; x < 64; x++) {
        const a = pixel(x, y);
        weight += a;
        sum += a * y;
      }
    return sum / weight;
  }
  return { image, glyph, pixel, center };
}

test("a single soft sweep crosses unequal glyph widths without restarting", async () => {
  const { paintFrame } = await server.ssrLoadModule("/ui/studio/preview/glyphRaster.ts");
  const { image, glyph, pixel } = rasterFixture();
  const words = [
    {
      width: 40,
      glyphs: [
        { ...glyph, advance: 16 },
        { ...glyph, x: 40, left: 16, advance: 24, at: 7 },
      ],
    },
  ];
  const frame = new Float32Array([0.5]);
  paintFrame(image, words, frame, 20, 1, true, true);
  assert.equal(pixel(20, 19), 255);
  assert.ok(pixel(32, 19) > pixel(34, 19));
  assert.equal(pixel(46, 19), 148);
});

test("subpixel rise continues after a short note and releases without snapping", async () => {
  const { paintFrame } = await server.ssrLoadModule("/ui/studio/preview/glyphRaster.ts");
  const { image, glyph, center } = rasterFixture();
  const words = [{ width: 16, glyphs: [glyph] }];
  const voice = motion.prepareVoice(
    { bg: false, words: [{ text: "A", start: 0, end: 200 }] },
    200,
  );
  const positions = [];
  for (let i = 0; i <= 120; i++) {
    const frame = voice.sample(200 + (i * 1000) / 120, false);
    paintFrame(image, words, frame, 18, 1, false, true);
    positions.push(center());
  }
  assert.ok(positions[0] - positions.at(-1) > 0.55);
  assert.ok(new Set(positions.slice(0, 65)).size > 60);
  for (let i = 1; i < positions.length; i++)
    assert.ok(Math.abs(positions[i] - positions[i - 1]) < 0.025);
  let previous = positions.at(-1);
  for (let i = 1; i <= 27; i++) {
    paintFrame(
      image,
      words,
      voice.sample(1200, false),
      18,
      1 - i / 27,
      false,
      true,
    );
    const y = center();
    assert.ok(Math.abs(y - previous) < 0.06);
    previous = y;
  }
  paintFrame(image, words, null, 18, 0, false, true);
  assert.equal(center(), previous);
});

test("reduced motion preserves brightness while disabling positional movement", async () => {
  const { paintFrame } = await server.ssrLoadModule("/ui/studio/preview/glyphRaster.ts");
  const { image, glyph, pixel, center } = rasterFixture();
  const words = [{ width: 16, glyphs: [glyph] }];
  const values = [0, 0.5, 1].map((level) => {
    paintFrame(image, words, new Float32Array([1]), 18, level, true, false);
    return [pixel(20, 19), center()];
  });
  assert.ok(values[0][0] < values[1][0] && values[1][0] < values[2][0]);
  assert.ok(Math.abs(values[0][1] - values[2][1]) < 0.001);
});

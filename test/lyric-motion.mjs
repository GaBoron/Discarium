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
  motion = await server.ssrLoadModule("/ui/pluginMotion.ts");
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
  const { PreviewClock } = await server.ssrLoadModule("/ui/previewClock.ts");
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
  const { PreviewClock } = await server.ssrLoadModule("/ui/previewClock.ts");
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

test("a single soft sweep crosses unequal glyph widths without quantizing to letters", async (t) => {
  const { PreviewClock } = await server.ssrLoadModule("/ui/previewClock.ts");
  const { paintVoice } = await server.ssrLoadModule("/ui/voicePainter.ts");
  const clock = new PreviewClock();
  clock.reset(0, 0);
  const nodes = [6, 24].map((width) => ({
    width,
    style: {
      setProperty(key, value) {
        this[key] = value;
      },
    },
  }));
  const root = { fontSize: 20, querySelectorAll: () => nodes };
  globalThis.getComputedStyle = (node) => node;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  t.after(() => {
    delete globalThis.getComputedStyle;
    delete globalThis.ResizeObserver;
  });
  const voice = motion.prepareVoice(
    { bg: false, words: [{ text: "iW", start: 0, end: 1000 }] },
    1000,
  );
  const dispose = paintVoice(root, voice, clock, false);
  const frames = [];
  for (let i = 0; i <= 100; i++) {
    clock.advance(Math.floor(i / 25) * 250, i * 10, 1);
    const edges = nodes.map((n) => parseFloat(n.style["--edge"]));
    assert.ok(Math.abs(edges[0] - Math.min(11, 0.4 * i - 5)) < 0.001);
    assert.ok(Math.abs(edges[1] - Math.max(-5, 0.4 * i - 11)) < 0.001);
    frames.push(edges.join(","));
  }
  assert.equal(new Set(frames).size, 101);
  dispose();
});

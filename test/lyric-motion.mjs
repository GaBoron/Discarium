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

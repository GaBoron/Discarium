import base64 from "virtual:lyric-motion";
import type { Cue } from "../../lyrics/lyrics";

type Engine = {
  memory: WebAssembly.Memory;
  spring: (
    x: number,
    v: number,
    target: number,
    dt: number,
    k: number,
    d: number,
  ) => bigint;
  layout: (count: number) => number;
  prepare: (background: boolean) => void;
  frame: (ms: bigint, transforms: boolean) => number;
};
let compiled: WebAssembly.Module;
function instance() {
  compiled ??= new WebAssembly.Module(
    Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)),
  );
  return new WebAssembly.Instance(compiled).exports as unknown as Engine;
}

let physics: Engine;
const bits = new BigInt64Array(1);
const floats = new Float32Array(bits.buffer);

export class Spring {
  velocity = 0;
  constructor(public value: number) {}
  step(target: number, dt: number, k: number, d: number) {
    physics ??= instance();
    // Same packed position/velocity pair as the plugin's SpringMotion.
    bits[0] = physics.spring(this.value, this.velocity, target, dt, k, d);
    this.value = floats[1];
    this.velocity = floats[0];
    return this.value;
  }
}

const segments = new Intl.Segmenter(undefined, { granularity: "grapheme" });
const eastAsian =
  /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u;

// Match WordAnimation.kt's layout and packed frame format. Each voice owns its
// WASM memory so a simultaneous backing vocal cannot replace the lead's frame.
export function prepareVoice(cue: Cue, end: number) {
  let engine: Engine | undefined;
  const count = cue.words.length;
  const layout = new BigInt64Array(count * 6);
  let size = count * 2;
  const words = cue.words.map((word, i) => {
    const { text, start } = word;
    const stop = word.end ?? cue.words[i + 1]?.start ?? end;
    const glyphs = word.rest
      ? []
      : Array.from(segments.segment(text), (g) => g.segment);
    const length = text.trim().length;
    const emphasis = (length >= 2 && length <= 7) || eastAsian.test(text);
    const offset = size;
    size += glyphs.length * 5;
    layout.set(
      [start ?? end, stop, 1, +emphasis, glyphs.length, glyphs.length].map(
        (n) => BigInt(Math.round(n)),
      ),
      i * 6,
    );
    return { glyphs, offset };
  });

  return {
    words,
    sample(time: number, reduced: boolean) {
      if (!engine) {
        engine = instance();
        const address = engine.layout(count);
        new BigInt64Array(engine.memory.buffer, address, layout.length).set(
          layout,
        );
        engine.prepare(cue.bg);
      }
      const pointer = engine.frame(BigInt(Math.round(time)), !reduced);
      return new Float32Array(
        engine.memory.buffer,
        pointer,
        reduced ? count : size,
      );
    },
  };
}

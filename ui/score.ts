import type { Cue, Word } from "./lyrics";

export type Selection = { line: number; word: number };
export type Score = Selection & { lines: Cue[] };

export const untimed = (text: string): Word => ({
  text,
  start: null,
  end: null,
});
export const newCue = (text = ""): Cue => ({
  words: [untimed(text)],
  translation: "",
  roman: "",
  bg: false,
  duet: false,
});
export const wordsOf = (cue: Cue) => cue.words.map((w) => w.text).join("");

export function replaceCue(score: Score, cue: Cue, word = score.word): Score {
  const lines = score.lines.slice();
  lines[score.line] = cue;
  return { ...score, lines, word: Math.min(word, cue.words.length - 1) };
}
export function updateWord(score: Score, patch: Partial<Word>) {
  const cue = score.lines[score.line];
  const words = cue.words.slice();
  words[score.word] = { ...words[score.word], ...patch };
  return replaceCue(score, { ...cue, words });
}
export function segment(score: Score, parts: string[]) {
  const cue = score.lines[score.line];
  const words = parts.filter(Boolean).map(untimed);
  if (!words.length) return score;
  words[0].start = cue.words[0].start;
  words[words.length - 1].end = cue.words.at(-1)!.end;
  return replaceCue(score, { ...cue, words }, 0);
}
export function stamp(score: Score, ms: number): Score {
  const { line, word, lines } = score;
  const cue = lines[line];
  const prev = cue.words[word - 1];
  if (prev?.start != null && prev.start >= ms) return score;
  const words = cue.words.slice();
  if (prev) words[word - 1] = { ...prev, end: ms };
  const end = words[word].end;
  words[word] = {
    ...words[word],
    start: ms,
    end: end != null && end > ms ? end : null,
  };
  const next = replaceCue(score, { ...cue, words });
  if (word + 1 < words.length) return { ...next, word: word + 1 };
  if (line + 1 < lines.length) return { ...next, line: line + 1, word: 0 };
  return next;
}
export function shift(score: Score, delta: number): Score {
  const move = (v: number | null) =>
    v === null ? null : Math.max(0, v + delta);
  return {
    ...score,
    lines: score.lines.map((cue) => ({
      ...cue,
      words: cue.words.map((w) => ({
        ...w,
        start: move(w.start),
        end: move(w.end),
      })),
    })),
  };
}

type History = { past: Score[]; now: Score; future: Score[] };
type Action =
  | { type: "edit" | "select" | "load"; score: Score }
  | { type: "undo" | "redo" };
export function history(state: History, action: Action): History {
  const { past, now, future } = state;
  switch (action.type) {
    case "load":
      return { past: [], now: action.score, future: [] };
    case "select":
      return { ...state, now: action.score };
    case "edit":
      return now === action.score
        ? state
        : { past: [...past.slice(-79), now], now: action.score, future: [] };
    case "undo":
      return past.length
        ? {
            past: past.slice(0, -1),
            now: past.at(-1)!,
            future: [now, ...future],
          }
        : state;
    case "redo":
      return future.length
        ? { past: [...past, now], now: future[0], future: future.slice(1) }
        : state;
  }
}

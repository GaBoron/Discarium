import type { Cue, Word, Metadata } from "../lyrics/lyrics";

type Selection = { line: number; word: number };
export type Score = Selection & { lines: Cue[]; metadata?: Metadata };

export const untimed = (text: string): Word => ({
  text,
  start: null,
  end: null,
});
// Assign identity on import, including snapshots saved before row IDs existed.
export function identifyRows(lines: Cue[]) {
  return lines.map((cue) => ({ ...cue, rowId: crypto.randomUUID() }));
}
export const newCue = (text = ""): Cue => ({
  rowId: crypto.randomUUID(),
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
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

// Keep whitespace and punctuation with a singable unit, never on a beat of their own.
export function lyricUnits(text: string) {
  const parts: string[] = [];
  let prefix = "";
  let inWord = false;
  for (const { segment: ch } of graphemes.segment(text)) {
    const separate =
      /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}ー\p{Extended_Pictographic}]/u.test(
        ch,
      );
    const letter = /[\p{L}\p{N}]/u.test(ch);
    if (separate || (letter && !inWord)) {
      parts.push(prefix + ch);
      prefix = "";
    } else if (parts.length) parts[parts.length - 1] += ch;
    else prefix += ch;
    inWord = !separate && (letter || (inWord && /['’\-]/u.test(ch)));
  }
  return parts.length ? parts : [text];
}

export function splitLines(lines: Cue[]) {
  return lines.map((cue) => {
    if (cue.words.length !== 1 || cue.words[0].rest) return cue;
    const source = cue.words[0];
    const parts = lyricUnits(source.text);
    if (parts.length < 2) return cue;
    const words = parts.map(untimed);
    words[0].start = source.start;
    words[words.length - 1].end = source.end;
    return { ...cue, words };
  });
}

export function stamp(score: Score, ms: number): Score {
  const { line, word, lines } = score;
  const cue = lines[line];
  const prev = cue.words[word - 1];
  if (prev?.start != null && prev.start >= ms) return score;
  const words = cue.words.slice();
  // An explicit release before the next attack represents a real gap.
  if (prev && (prev.end == null || prev.end > ms))
    words[word - 1] = { ...prev, end: ms };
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
  | { type: "edit" | "load"; score: Score }
  | ({ type: "select" } & Selection)
  | { type: "undo" | "redo" };
export function history(state: History, action: Action): History {
  const { past, now, future } = state;
  switch (action.type) {
    case "load":
      return { past: [], now: action.score, future: [] };
    case "select":
      return {
        ...state,
        now: { ...now, line: action.line, word: action.word },
      };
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

// Moving text between timing slots keeps existing boundaries in chronological order.
export function moveWord(score: Score, delta: number) {
  const { line, word, lines } = score;
  const cue = lines[line];
  const words = cue.words.slice();
  const index = word + delta;
  if (!words[index] || words[index].rest || words[word].rest) return score;
  const text = words[word].text;
  words[word] = { ...words[word], text: words[index].text };
  words[index] = { ...words[index], text };
  return replaceCue(score, { ...cue, words }, index);
}

export function splitWord(score: Score, position: number) {
  const { line, word, lines } = score;
  const cue = lines[line];
  const w = cue.words[word];
  if (
    position <= 0 ||
    position >= w.text.length ||
    /[\uDC00-\uDFFF]/.test(w.text[position])
  )
    return score;
  const words = cue.words.slice();
  const mid =
    w.start != null && w.end != null && w.end - w.start >= 2
      ? Math.floor((w.start + w.end) / 2)
      : null;
  words.splice(
    word,
    1,
    { ...w, text: w.text.slice(0, position), end: mid },
    { ...w, text: w.text.slice(position), start: mid },
  );
  return replaceCue(score, { ...cue, words }, word + 1);
}
export function joinWord(score: Score) {
  const cue = score.lines[score.line];
  const words = cue.words.slice();
  const i = score.word;
  if (!words[i + 1] || words[i].rest || words[i + 1].rest) return score;
  words.splice(i, 2, {
    ...words[i],
    end: words[i + 1].end,
    text: words[i].text + words[i + 1].text,
  });
  return replaceCue(score, { ...cue, words });
}
export function arrange(
  score: Score,
  op: "up" | "down" | "copy" | "break" | "join" | "clear",
) {
  const lines = score.lines.slice();
  const { line, word } = score;
  const cue = lines[line];
  let index = line;
  if (op === "up" || op === "down") {
    index += op === "up" ? -1 : 1;
    if (!lines[index]) return score;
    lines.splice(line, 1);
    lines.splice(index, 0, cue);
  } else if (op === "break") {
    if (!word) return score;
    lines.splice(
      line,
      1,
      { ...cue, words: cue.words.slice(0, word) },
      {
        ...cue,
        rowId: crypto.randomUUID(),
        translation: "",
        roman: "",
        words: cue.words.slice(word),
      },
    );
    index++;
  } else if (op === "join") {
    const next = lines[line + 1];
    if (!next || next.duet !== cue.duet || next.bg !== cue.bg) return score;
    const merge = (a: string, b: string) => [a, b].filter(Boolean).join(" ");
    lines.splice(line, 2, {
      ...cue,
      words: [...cue.words, ...next.words],
      translation: merge(cue.translation, next.translation),
      roman: merge(cue.roman, next.roman),
    });
  } else {
    const copy = {
      ...cue,
      words: cue.words.map((w) => ({ ...w, start: null, end: null })),
    };
    if (op === "copy")
      lines.splice(++index, 0, { ...copy, rowId: crypto.randomUUID() });
    else lines[line] = copy;
  }
  return { ...score, lines, line: index, word: 0 };
}

export type Layout = "single" | "translation" | "roman" | "both";
export function annotated(
  text: string,
  layout: Layout,
  stacked: boolean,
  separator: string,
  divider: string,
  swap: boolean,
  beats = false,
) {
  const source = text.replace(/\r/g, "").trim().split("\n");
  const result: Cue[] = [];
  const count = layout === "both" ? 3 : layout === "single" ? 1 : 2;
  for (let i = 0; i < source.length;) {
    if (!source[i].trim()) {
      i++;
      continue;
    }
    const parts = stacked
      ? source.slice(i, i + count)
      : count === 1
        ? [source[i]]
        : source[i].split(separator);
    i += stacked ? count : 1;
    const prefix = parts[0].match(/^[<>]+/)?.[0] || "";
    const main = parts[0].slice(prefix.length).trim();
    const cue = newCue(main);
    cue.bg = prefix.includes("<");
    cue.duet = prefix.includes(">");
    const words: Word[] = [];
    for (const part of divider ? main.split(divider) : [main]) {
      const body = beats ? part.replace(/\^+$/, "") : part;
      if (body) words.push(untimed(body));
      for (let i = body.length; i < part.length; i++)
        words.push({ ...untimed(""), rest: true });
    }
    if (words.some((w) => !w.rest)) cue.words = words;
    if (layout === "both" && swap) [parts[1], parts[2]] = [parts[2], parts[1]];
    if (layout === "translation" || layout === "both")
      cue.translation = parts[1] ?? "";
    if (layout === "roman" || layout === "both")
      cue.roman = parts[count - 1] ?? "";
    result.push(cue);
  }
  return result;
}

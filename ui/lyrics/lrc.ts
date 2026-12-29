const timestamp = /^\[\d+:[0-5]\d(?:[.:]\d{1,3})?\]/;
const pad = (n: number) => String(n).padStart(2, "0");

export type LyricRole = "original" | "translation" | "roman";

// LRC has no role tags. Keep the source roles only for exact, recent renders.
const renderedRoles = new Map<string, LyricRole[]>();

export function rememberLrcRoles(
  text: string,
  lines: { translation: string; roman: string }[],
) {
  const roles: LyricRole[] = [];
  for (const line of lines) {
    roles.push("original");
    if (line.translation) roles.push("translation");
    if (line.roman) roles.push("roman");
  }
  if (roles.length !== text.split(/\r?\n/).length) return;
  renderedRoles.delete(text);
  renderedRoles.set(text, roles);
  if (renderedRoles.size > 8)
    renderedRoles.delete(renderedRoles.keys().next().value!);
}

function script(text: string) {
  if (/[\u3040-\u30ff]/u.test(text)) return "ja";
  if (/[\uac00-\ud7af\u1100-\u11ff]/u.test(text)) return "ko";
  if (/[\u3400-\u9fff]/u.test(text)) return "zh";
  return /\p{Script=Latin}/u.test(text) ? "latin" : "other";
}

const japaneseHints = new Set(
  "wa wo ga ni no de to kimi boku watashi anata kono sono".split(" "),
);
// SPW Lyrics TimedSecondaryLyrics. Consume single consonants separately
// where possible to avoid ambiguous repeated regex alternatives on long lines.
const romajiWord = /^(?:[aeioun'kstp]|(?:[hmyrwgzdbjf]|ch|ry|gy|by)[aeiou])+$/;

function romanization(language: string, text: string) {
  if (language === "zh")
    return /[āáǎàēéěèīíǐìōóǒòūúǔùǖǘǚǜ]|\b[a-zü]+[1-5]\b/iu.test(text);
  if (language === "ko")
    return /\b(sarang|saranghae|neoreul|naneun|geudae|uri|nae|eodi|eotteoke)\b/i.test(
      text,
    );
  if (language !== "ja") return false;
  const words =
    text
      .toLowerCase()
      .normalize("NFD")
      .replace(/\p{M}/gu, "")
      .match(/[a-z']+/g) ?? [];
  return (
    words.length >= 2 &&
    words.some((word) => japaneseHints.has(word)) &&
    words.filter((word) => romajiWord.test(word)).length >= words.length * 0.8
  );
}

type TimedRow = {
  index: number;
  start: number;
  text: string;
  wordTimed: boolean;
};

function classify(rows: TimedRow[], known?: LyricRole[]) {
  const groups = new Map<number, TimedRow[]>();
  for (const row of rows) {
    const group = groups.get(row.start);
    if (group) group.push(row);
    else groups.set(row.start, [row]);
  }
  const roles: LyricRole[] = [];
  const parents: number[] = [];
  for (const group of groups.values()) {
    let main = group.find((row) => row.wordTimed) ?? group[0];
    const language = script(main.text);
    const used = new Set<LyricRole>();
    for (const row of group) {
      let role: LyricRole = known?.[row.index] ?? "original";
      if (known && role === "original") {
        main = row;
        used.clear();
      } else if (!known && row !== main && !row.wordTimed) {
        const candidate = script(row.text);
        if (candidate !== language && candidate !== "other") {
          if (
            candidate === "latin" &&
            !used.has("roman") &&
            romanization(language, row.text)
          )
            role = "roman";
          else if (!used.has("translation")) role = "translation";
        }
      }
      roles[row.index] = role;
      if (role !== "original") {
        parents[row.index] = main.index;
        used.add(role);
      }
    }
  }
  return { roles, parents };
}

function stampMillis(time: string) {
  const [minutes, seconds, fraction = ""] = time.slice(1, -1).split(/[:.]/);
  return (+minutes * 60 + +seconds) * 1000 + Number(fraction.padEnd(3, "0"));
}

export function lrcRoles(text: string) {
  const known = renderedRoles.get(text);
  if (known) return known;
  const rows: TimedRow[] = [];
  for (const { index, time, words } of lyricRows(text)) {
    if (!time) continue;
    const start = stampMillis(time);
    const plain = words.replace(/[\[<]\d+:[0-5]\d(?:[.:]\d{1,3})?[\]>]/g, "");
    rows.push({ index, start, text: plain, wordTimed: words !== plain });
  }
  return classify(rows).roles;
}

export function mergeLrcRows<
  T extends {
    words: { start: number | null; end: number | null; text: string }[];
    translation: string;
    roman: string;
  },
>(value: string, lines: T[]) {
  const rows = lines.map((line, index) => ({
    index,
    start: line.words[0].start ?? -1,
    text: line.words.map((w) => w.text).join(""),
    wordTimed: line.words.length > 1 || line.words[0].end !== null,
  }));
  // The Rust LRC parser sorts by time, but the editor keeps the source order.
  const known = renderedRoles.get(value);
  const sortedRoles =
    known && known.length === rows.length
      ? value
          .split(/\r?\n/)
          .map((line, i) => ({
            stamp: line.match(timestamp)?.[0] ?? "",
            role: known[i],
          }))
          .sort((a, b) => stampMillis(a.stamp) - stampMillis(b.stamp))
          .map((row) => row.role)
      : undefined;
  const { roles, parents } = classify(rows, sortedRoles);
  const result = lines.slice();
  for (const row of rows) {
    const parent = parents[row.index];
    if (parent === undefined) continue;
    result[parent] = { ...result[parent], [roles[row.index]]: row.text };
  }
  return result.filter((_, index) => parents[index] === undefined);
}

export function timingClock(ms: number) {
  const ticks = Math.round(ms);
  return (
    pad(Math.floor(ticks / 60000)) +
    ":" +
    pad(Math.floor(ticks / 1000) % 60) +
    "." +
    String(ticks % 1000).padStart(3, "0")
  );
}

export function clock(seconds: number) {
  const ticks = Math.round(seconds * 100);
  return (
    pad(Math.floor(ticks / 6000)) +
    ":" +
    pad(Math.floor(ticks / 100) % 60) +
    "." +
    pad(ticks % 100)
  );
}

export function lyricRows(text: string) {
  return text
    .split(/\r?\n/)
    .map((line, index) => {
      const time = line.match(timestamp)?.[0] || "";
      return { index, time, words: line.slice(time.length) };
    })
    .filter(
      ({ words }) => words.trim() && !/^\s*\[[a-z]+:.*\]\s*$/i.test(words),
    );
}

export function markLine(text: string, index: number, seconds: number) {
  const lines = text.split(/\r?\n/);
  // Only replace the leading cue. Keep repeated timestamps and metadata intact.
  lines[index] =
    "[" + clock(seconds) + "]" + lines[index].replace(timestamp, "");
  return lines.join(text.includes("\r\n") ? "\r\n" : "\n");
}

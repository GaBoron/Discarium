const timestamp = /^\[\d+:[0-5]\d(?:[.:]\d{1,3})?\]/;
const pad = (n: number) => String(n).padStart(2, "0");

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

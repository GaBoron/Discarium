import { invoke } from "@tauri-apps/api/core";
import { mergeLrcRows, rememberLrcRoles } from "./lrc";
export type Word = {
  rest?: boolean;
  text: string;
  start: number | null;
  end: number | null;
};
export type Cue = {
  rowId?: string;
  words: Word[];
  translation: string;
  roman: string;
  duet: boolean;
  bg: boolean;
};
export type Metadata = [string, string][];
export type Lyrics = { metadata?: Metadata; format: string; lines: Cue[] };
export async function parseLyrics(value: string) {
  const doc = await invoke<Lyrics>("parse_lyrics", { value });
  if (["LRC", "Enhanced LRC", "SPL"].includes(doc.format))
    doc.lines = mergeLrcRows(value, doc.lines);
  return doc;
}
export const renderLyrics = async (
  lines: Cue[],
  target: string,
  metadata?: Metadata,
) => {
  const text = await invoke<string>("render_lyrics", {
    lines: lines.map((c) => ({ ...c, words: c.words.filter((w) => !w.rest) })),
    target,
    metadata,
  });
  if (target === "LRC") rememberLrcRoles(text, lines);
  return text;
};
export const formats = [
  "TTML",
  "LRC",
  "Enhanced LRC",
  "SPL",
  "LYS",
  "WebVTT",
  "ASS",
  "SSA",
  "SRT",
  "TXT",
];

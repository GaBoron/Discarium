import { invoke } from "@tauri-apps/api/core";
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
export const parseLyrics = (value: string) =>
  invoke<Lyrics>("parse_lyrics", { value });
export const renderLyrics = (
  lines: Cue[],
  target: string,
  metadata?: Metadata,
) =>
  invoke<string>("render_lyrics", {
    lines: lines.map((c) => ({ ...c, words: c.words.filter((w) => !w.rest) })),
    target,
    metadata,
  });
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

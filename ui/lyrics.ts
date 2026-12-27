import { invoke } from "@tauri-apps/api/core";
export type Word = { text: string; start: number | null; end: number | null };
export type Cue = {
  words: Word[];
  translation: string;
  roman: string;
  duet: boolean;
  bg: boolean;
};
export type Lyrics = { format: string; lines: Cue[] };
export const parseLyrics = (value: string) =>
  invoke<Lyrics>("parse_lyrics", { value });
export const renderLyrics = (lines: Cue[], target: string) =>
  invoke<string>("render_lyrics", { lines, target });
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

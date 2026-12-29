import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import type { Candidate, Fields, Library, Track } from "./model";

type SaveOutcome = {
  track: Track;
  summary: Track;
  bytes: number;
  warning?: string;
};
type EnrichedCandidate = {
  candidate: Candidate;
  notice?: string;
};

export const api = {
  scan: (add = false, remove: string | null = null, rebuild = false) =>
    invoke<Library>("scan", { add, remove, rebuild }),
  thumbnail: (key: string) => invoke<ArrayBuffer>("thumbnail", { key }),
  read: (path: string) => invoke<Track>("open_track", { path }),
  save: (t: Track, patch: Fields, cover?: string) =>
    invoke<SaveOutcome>("save", {
      path: t.path,
      stamp: t.stamp,
      patch,
      cover: cover ?? null,
    }),
  search: (query: string, source: string) =>
    invoke<Candidate[]>("search", { query, source }),
  preview: async (path: string) => {
    await invoke<void>("allow_preview", { path });
    return convertFileSrc(path);
  },
  lyrics: (id: string, source: string, context?: Record<string, string>) =>
    invoke<string>("fetch_lyrics", { id, source, context: context ?? null }),
  enrich: (candidate: Candidate, source: string) =>
    invoke<EnrichedCandidate>("enrich_candidate", { candidate, source }),
  cover: (url: string) => invoke<string>("fetch_cover", { url }),
  pick: (image: boolean) => invoke<string | null>("import_file", { image }),
  export: (image: boolean, value: string, format?: string) =>
    invoke<boolean>("export_file", { image, value, format }),
};

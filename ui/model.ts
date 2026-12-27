import { invoke, convertFileSrc } from "@tauri-apps/api/core";
export const names: Record<string, string> = {
  title: "歌曲名",
  artist: "歌手",
  album: "专辑",
  albumArtist: "专辑歌手",
  date: "发行日期",
  genre: "流派",
  track: "音轨号",
  disc: "碟片号",
  composer: "作曲",
  lyricist: "作词",
  language: "语言",
  copyright: "版权",
  comment: "备注",
  lyrics: "内嵌歌词",
};
export type Fields = Record<string, string>;
export type CoverState = "none" | "ready" | "unreadable" | "pending";
export type Track = {
  path: string;
  stamp: string;
  externalIds?: Record<string, string>;
  fields: Fields;
  cover: string;
  coverState?: CoverState;
  seconds: number;
  bitrate: number;
  hz: number;
  size: number;
  embedded: boolean;
};
export type SaveOutcome = {
  track: Track;
  summary: Track;
  bytes: number;
  warning?: string;
};
export type Library = {
  roots: string[];
  tracks: Track[];
  warnings: string[];
  cache: string;
  bytes: number;
};
export type Candidate = {
  id: string | null;
  credit?: string;
  fields: Fields;
  image: string;
  seconds: number;
  externalIds?: Record<string, string>;
  context?: Record<string, string>;
  qualityHint?: string;
};
export type EnrichedCandidate = {
  candidate: Candidate;
  notice?: string;
};
// Borrow artwork only for display. Never change the source candidate used for tag writes.
export function previewCovers(rows: Candidate[]) {
  const normalize = (value: string) =>
    (value || "").normalize("NFKC").trim().toLowerCase();
  const byTrack = new Map<string, Candidate[]>();
  const key = ({ fields }: Candidate) =>
    JSON.stringify([normalize(fields.title), normalize(fields.artist)]);
  for (const row of rows) {
    if (!row.image || !normalize(row.fields.artist)) continue;
    const id = key(row);
    const group = byTrack.get(id) ?? [];
    group.push(row);
    byTrack.set(id, group);
  }
  return rows.map((row) => {
    const album = normalize(row.fields.album);
    const candidates = byTrack.get(key(row)) ?? [];
    const matches = candidates.filter(
      (other) =>
        other.image !== row.image &&
        (!row.seconds ||
          !other.seconds ||
          Math.abs(row.seconds - other.seconds) <= 3) &&
        (!album || album === normalize(other.fields.album)),
    );
    if (
      !album &&
      new Set(matches.map((c) => normalize(c.fields.album))).size > 1
    )
      return undefined;
    return matches[0]?.image;
  });
}

export const api = {
  scan: (add = false, remove: string | null = null, rebuild = false) =>
    invoke<Library>("scan", { add, remove, rebuild }),
  read: (path: string) => invoke<Track>("open_track", { path }),
  restore: (t: Track, backup: string) =>
    invoke<SaveOutcome>("restore_backup", {
      path: t.path,
      stamp: t.stamp,
      backup,
    }),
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
  parseLyrics: (value: string) =>
    invoke<{
      format: string;
      lines: {
        words: { text: string; start: number | null; end: number | null }[];
        translation: string;
        roman: string;
        duet: boolean;
        bg: boolean;
      }[];
    }>("parse_lyrics", { value }),
  enrich: (candidate: Candidate, source: string) =>
    invoke<EnrichedCandidate>("enrich_candidate", { candidate, source }),
  cover: (url: string) => invoke<string>("fetch_cover", { url }),
  pick: (image: boolean) => invoke<string | null>("import_file", { image }),
  export: (image: boolean, value: string, format?: string) =>
    invoke<boolean>("export_file", { image, value, format }),
};
export const file = (path: string) => path.split(/[\\/]/).pop()!;
export const title = (t: Track) =>
  t.fields.title || file(t.path).replace(/\.[^.]+$/, "");
export const duration = (seconds: number) =>
  Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
export const mb = (size: number) => (size / 1048576).toFixed(2) + " MB";
export function diff(t: Track, draft: Track) {
  return Object.fromEntries(
    Object.entries(draft.fields).filter(([k, v]) => (t.fields[k] || "") !== v),
  );
}
export function hasCover(t: Pick<Track, "cover" | "coverState">) {
  return t.coverState ? t.coverState !== "none" : Boolean(t.cover);
}
export function pickCandidateFields(
  draft: Pick<Track, "fields" | "cover" | "coverState">,
  candidate: Pick<Candidate, "fields" | "image">,
  missing: boolean,
) {
  return [
    ...Object.keys(candidate.fields).filter(
      (k) => candidate.fields[k] && (!missing || !draft.fields[k]),
    ),
    ...(candidate.image && (!missing || !hasCover(draft)) ? ["cover"] : []),
  ];
}
export function mergeEnrichedSelection(
  draft: Pick<Track, "fields" | "cover" | "coverState">,
  base: Pick<Candidate, "fields" | "image">,
  enriched: Pick<Candidate, "fields" | "image">,
  currentSelected: string[],
  missing: boolean,
  manuallyToggled: ReadonlySet<string>,
) {
  const eligible = new Set(pickCandidateFields(draft, enriched, missing));
  const next = new Set(currentSelected);
  for (const k of eligible) {
    if (manuallyToggled.has(k)) continue;
    const isNew =
      k === "cover"
        ? !base.image && Boolean(enriched.image)
        : !base.fields[k] && Boolean(enriched.fields[k]);
    if (isNew) next.add(k);
  }
  return [...next];
}
export function mergeTracks(tracks: Track[], updated: Track[]) {
  if (!updated.length) return tracks;
  const byPath = new Map(updated.map((t) => [t.path, t]));
  return tracks.map((t) => byPath.get(t.path) ?? t);
}
export function filter(tracks: Track[], query: string, kind: number) {
  const words = query.toLowerCase().trim().split(/\s+/);
  return tracks.filter((t) => {
    if (kind === 1 && t.fields.title && t.fields.artist && t.fields.album)
      return false;
    if (kind === 2 && hasCover(t)) return false;
    if (kind === 3 && t.embedded) return false;
    const text = [file(t.path), ...Object.values(t.fields)]
      .join(" ")
      .toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

export const orderKeys = [
  "title",
  "artist",
  "album",
  "file",
  "seconds",
  "size",
] as const;
export type OrderKey = (typeof orderKeys)[number];
export function sortTracks(
  tracks: Track[],
  key: OrderKey,
  reverse: boolean,
  locale: string,
) {
  const collator = new Intl.Collator(locale, {
    numeric: true,
    sensitivity: "base",
  });
  function value(t: Track) {
    if (key === "title") return title(t);
    if (key === "file") return file(t.path);
    if (key === "seconds" || key === "size") return t[key];
    return t.fields[key] || "";
  }
  return [...tracks].sort((a, b) => {
    const x = value(a),
      y = value(b);
    if (x === "" || y === "") return Number(x === "") - Number(y === "");
    const diff =
      typeof x === "number" && typeof y === "number"
        ? x - y
        : collator.compare(String(x), String(y));
    return (reverse ? -diff : diff) || collator.compare(title(a), title(b));
  });
}

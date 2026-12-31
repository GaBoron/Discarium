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
type CoverState = "none" | "ready" | "unreadable" | "pending";
export type ArtistPhoto = { kind: number; description: string };
export type PhotoEdit = ArtistPhoto & { index: number | null; data: string };
export type Track = {
  artistPhotos?: ArtistPhoto[];
  photoEdits?: PhotoEdit[];
  path: string;
  stamp: string;
  externalIds?: Record<string, string>;
  fields: Fields;
  cover: string;
  thumbKey?: string;
  coverState?: CoverState;
  seconds: number;
  bitrate: number;
  hz: number;
  size: number;
  embedded: boolean;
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

export const file = (path: string) =>
  path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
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
// Library updates replace track objects, so changed tags invalidate their search text.
const searchable = new WeakMap<Track, string>();

export function filter(tracks: Track[], query: string, kind: number) {
  const normalized = query.toLowerCase().trim();
  if (!normalized && !kind) return tracks;
  const words = normalized.split(/\s+/);
  return tracks.filter((t) => {
    if (kind === 1 && t.fields.title && t.fields.artist && t.fields.album)
      return false;
    if (kind === 2 && hasCover(t)) return false;
    if (kind === 3 && t.embedded) return false;
    if (!normalized) return true;
    let text = searchable.get(t);
    if (text === undefined) {
      text = [file(t.path), ...Object.values(t.fields)].join(" ").toLowerCase();
      searchable.set(t, text);
    }
    return words.every((w) => text.includes(w));
  });
}

export type LibraryGroup = {
  portrait?: { track: Track; index: number };
  id: string;
  name: string;
  artist: string;
  cover: Track;
  tracks: Track[];
};

// Split display credits without changing the original tag or writing inferred separators.
export function artistNames(value = "") {
  const names = new Map<string, string>();
  for (const part of value.split(
    /(?:[\r\n、,，;；&＆|×／]|\s*\/\s*|\s+\+\s+|\b(?:feat|ft)\.?\s+|\s+with\s+)/i,
  )) {
    const name = part.trim();
    if (name && !names.has(name.toLowerCase()))
      names.set(name.toLowerCase(), name);
  }
  return [...names.values()];
}

export function groupTracks(
  tracks: Track[],
  by: "artist" | "album",
  locale: string,
) {
  const groups = new Map<string, LibraryGroup>();
  for (const track of tracks) {
    const fields = track.fields;
    const names =
      by === "artist"
        ? artistNames(fields.artist)
        : [fields.album?.trim() || ""];
    if (!names.length) names.push("");
    for (const name of names) {
      const artist =
        by === "album" && name
          ? fields.albumArtist?.trim() || fields.artist?.trim() || ""
          : "";
      const id = JSON.stringify([by, name.toLowerCase(), artist.toLowerCase()]);
      let group = groups.get(id);
      if (!group) {
        group = { id, name, artist, cover: track, tracks: [track] };
        groups.set(id, group);
      } else {
        group.tracks.push(track);
        if (!group.cover.thumbKey && track.thumbKey) group.cover = track;
      }
      if (by === "artist" && track.artistPhotos?.length) {
        const index = track.artistPhotos.findIndex(
          (p) =>
            name && p.description.trim().toLowerCase() === name.toLowerCase(),
        );
        if (index >= 0 || (!group.portrait && names.length === 1)) {
          group.portrait = { track, index: Math.max(0, index) };
        }
      }
    }
  }
  const { compare } = new Intl.Collator(locale, {
    numeric: true,
    sensitivity: "base",
  });
  return [...groups.values()].sort(
    (a, b) =>
      Number(!a.name) - Number(!b.name) ||
      compare(a.name, b.name) ||
      compare(a.artist, b.artist),
  );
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
  const direction = reverse ? -1 : 1;
  const compare = collator.compare;
  const byTitle = (a: Track, b: Track) => compare(title(a), title(b));
  if (key === "title" && tracks.every((t) => t.fields.title))
    return [...tracks].sort(
      (a, b) => direction * compare(a.fields.title, b.fields.title),
    );
  if (key === "seconds" || key === "size")
    return [...tracks].sort(
      (a, b) => direction * (a[key] - b[key]) || byTitle(a, b),
    );

  // File names and fallback titles require path parsing. Resolve them once per row.
  if (key === "title" || key === "file") {
    const rows = tracks.map((track) => ({
      track,
      value: key === "title" ? title(track) : file(track.path),
    }));
    rows.sort(({ track: a, value: x }, { track: b, value: y }) => {
      if (x === "" || y === "") return Number(x === "") - Number(y === "");
      const diff = direction * compare(x, y);
      return key === "title" ? diff : diff || byTitle(a, b);
    });
    return rows.map(({ track }) => track);
  }
  return [...tracks].sort((a, b) => {
    const x = a.fields[key] || "",
      y = b.fields[key] || "";
    if (x === "" || y === "") return Number(x === "") - Number(y === "");
    return direction * compare(x, y) || byTitle(a, b);
  });
}

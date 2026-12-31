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
// Reapply only edits that are independent of the external changes. A picture
// index is meaningful only for the original file version.
export function refreshDraft(base: Track, draft: Track, fresh: Track) {
  if (
    base.path !== fresh.path ||
    draft.path !== base.path ||
    draft.stamp !== base.stamp
  )
    return;
  if (draft.photoEdits?.some((edit) => edit.index !== null)) return;
  const changes = diff(base, draft);
  for (const [key, value] of Object.entries(changes)) {
    const current = fresh.fields[key] ?? "";
    if (current !== (base.fields[key] ?? "") && current !== value) return;
  }
  const coverEdited =
    draft.cover !== base.cover || draft.coverState !== base.coverState;
  if (
    coverEdited &&
    (base.cover !== fresh.cover || base.coverState !== fresh.coverState)
  )
    return;
  return {
    ...fresh,
    fields: { ...fresh.fields, ...changes },
    ...(coverEdited && { cover: draft.cover, coverState: draft.coverState }),
    photoEdits: draft.photoEdits,
  };
}

export function syncOpenedTrack(tracks: Track[], opened: Track) {
  const index = tracks.findIndex((t) => t.path === opened.path);
  if (index < 0) return tracks;
  const old = tracks[index];
  if (old.stamp === opened.stamp && old.thumbKey === opened.thumbKey)
    return tracks;
  const fields = { ...opened.fields };
  delete fields.lyrics;
  delete fields.comment;
  const next = tracks.slice();
  next[index] = { ...opened, fields, cover: "" };
  return next;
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
  const normalized = artistKey(query);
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
      text = artistKey([file(t.path), ...Object.values(t.fields)].join(" "));
      searchable.set(t, text);
    }
    return words.every((w) => text.includes(w));
  });
}

type PortraitRef = { track: Track; index: number };
export type LibraryGroup = {
  portrait?: PortraitRef & { alternatives: PortraitRef[] };
  id: string;
  name: string;
  artist: string;
  cover: Track;
  tracks: Track[];
};

// Ignore width variants, invisible tag separators and repeated spaces without
// erasing meaningful punctuation or accents in stage names.
export function artistKey(value = "") {
  return value
    .normalize("NFKC")
    .replace(/[\u0000\u200b\u2060\ufeff]/g, "")
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
}

type ArtistImage = { name: string; image: string };
export function matchingPortraits(
  query: string,
  rows: ArtistImage[],
  strict = false,
) {
  const key = artistKey(query);
  if (!key) return [];
  const exact = rows.filter((row) => artistKey(row.name) === key);
  if (strict || exact.length) return exact;
  return rows.filter((row) => artistKey(row.name).startsWith(key)).slice(0, 6);
}

// Earlier versions saved parts of comma-containing names as picture descriptions.
// Only expand a fragment when it identifies a single credit unambiguously.
export function portraitCredit(artists: string[], description: string) {
  const key = artistKey(description);
  if (!key) return;
  const exact = artists.find((name) => artistKey(name) === key);
  if (exact) return exact;
  const matches = artists.filter((name) =>
    artistKey(name)
      .split(",")
      .some((part) => part.trim() === key),
  );
  return matches.length === 1 ? matches[0] : undefined;
}

export function portraitQuery(
  artists: string[],
  description = "",
  selected = "",
) {
  if (!artists.length) return description.trim();
  return (
    portraitCredit(artists, description) ??
    (artists.includes(selected) ? selected : artists[0])
  );
}

export function portraitIndex(
  track: Track,
  name: string,
  count = artistNames(track.fields.artist).length,
) {
  const photos = track.artistPhotos ?? [];
  const key = artistKey(name);
  const exact = photos.findIndex(
    (p) => key && artistKey(p.description) === key,
  );
  if (exact >= 0) return exact;
  if (count === 1) return photos.findIndex((p) => !artistKey(p.description));
  return -1;
}

export function artistPortraits(tracks: Track[]) {
  const candidates = new Map<string, (PortraitRef & { priority: number })[]>();
  for (const track of tracks) {
    if (!track.artistPhotos?.length) continue;
    const artists = artistNames(track.fields.artist);
    track.artistPhotos.forEach((photo, index) => {
      const description = artistKey(photo.description);
      const name = description
        ? portraitCredit(artists, photo.description)
        : artists.length === 1
          ? artists[0]
          : undefined;
      if (!name) return;
      const key = artistKey(name);
      const priority = description === key ? 0 : description ? 1 : 2;
      const list = candidates.get(key) ?? [];
      list.push({ track, index, priority });
      candidates.set(key, list);
    });
  }
  // Inferred matches are display-only. Batch replacement still requires
  // portraitIndex to identify a writable slot on the specific track.
  const portraits = new Map<string, NonNullable<LibraryGroup["portrait"]>>();
  for (const [key, list] of candidates) {
    list.sort((a, b) => a.priority - b.priority);
    const [first, ...alternatives] = list;
    portraits.set(key, {
      track: first.track,
      index: first.index,
      alternatives,
    });
  }
  return portraits;
}

// Commas can be part of an artist name. Split display credits without changing the original tag or writing inferred separators.
export function artistNames(value = "") {
  const names = new Map<string, string>();
  for (const part of value.split(
    /(?:[\r\n\u0000、;；&＆|×／]|\s*\/\s*|\s+\+\s+|\b(?:feat|ft)\.?\s+|\s+with\s+)/i,
  )) {
    const name = part
      .replace(/[\u0000\u200b\u2060\ufeff]/g, "")
      .trim()
      .replace(/\s+/g, " ");
    const key = artistKey(name);
    if (key && !names.has(key)) names.set(key, name);
  }
  return [...names.values()];
}

export function groupTracks(
  tracks: Track[],
  by: "artist" | "album",
  locale: string,
  portraits = by === "artist" ? artistPortraits(tracks) : undefined,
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
      const key = by === "artist" ? artistKey(name) : name.toLowerCase();
      const id = JSON.stringify([by, key, artist.toLowerCase()]);
      let group = groups.get(id);
      if (!group) {
        group = { id, name, artist, cover: track, tracks: [track] };
        if (by === "artist") group.portrait = portraits?.get(key);
        groups.set(id, group);
      } else {
        group.tracks.push(track);
        if (!group.cover.thumbKey && track.thumbKey) group.cover = track;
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

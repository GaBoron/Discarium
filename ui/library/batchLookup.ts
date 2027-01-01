import { api } from "../api";
import {
  DEFAULT_ARTIST_RULES,
  artistKey,
  artistNames,
  hasCover,
  matchingPortraits,
  names,
  portraitIndex,
  title,
  type ArtistRules,
  type Track,
  type Candidate,
  type Fields,
  type PhotoEdit,
} from "../model";
import {
  coverSources,
  portraitSources,
  lyricSources,
  metadataSources,
} from "../lookup/sources";
import {
  removeVersionNoise,
  scoreCandidate,
  splitArtists,
} from "../lookup/matching";
import { message, text as tr } from "../shared/locale";

export const categories = [
  "专辑封面",
  "艺术家图片",
  "基本标签",
  "内嵌歌词",
] as const;
export type Category = (typeof categories)[number];
export type Sources = Record<Category, string>;
export const providers: Record<Category, string[]> = {
  专辑封面: coverSources,
  艺术家图片: portraitSources,
  基本标签: metadataSources,
  内嵌歌词: lyricSources,
};
export const defaults: Sources = {
  专辑封面: "网易云音乐",
  艺术家图片: "网易云音乐",
  基本标签: "网易云音乐",
  内嵌歌词: "网易云音乐",
};

export type Change = {
  source: string;
  key: string;
  value: string;
  photo?: { name: string; index: number };
};
export type ResultRow = {
  track: Track;
  changes: Change[];
  notes: string[];
  matches: string[];
};

export function createLookup(
  sources: Sources,
  enabled: Category[],
  missing: boolean,
  stopped: () => boolean,
  stage: (label: string, partial: ResultRow) => void,
  service = api,
  artistRules: ArtistRules = DEFAULT_ARTIST_RULES,
) {
  const portraits = new Map<string, string>();
  return async (track: Track): Promise<ResultRow> => {
    const changes: Change[] = [];
    const notes: string[] = [];
    const result: ResultRow = { track, changes, notes, matches: [] };
    const report = (label: string) =>
      stage(label, {
        ...result,
        matches: [...result.matches],
        changes: [...changes],
        notes: [...notes],
      });
    const { fields } = track;
    const wanted = {
      基本标签: enabled.includes("基本标签"),
      专辑封面: enabled.includes("专辑封面") && (!missing || !hasCover(track)),
      内嵌歌词: enabled.includes("内嵌歌词") && (!missing || !track.embedded),
    };
    const artists = artistNames(fields.artist, artistRules);
    const query = {
      title: title(track),
      artists: splitArtists(fields.artist || ""),
      album: fields.album || "",
      albumArtists: splitArtists(fields.albumArtist || ""),
      durationMs: track.seconds ? track.seconds * 1000 : undefined,
      externalIds: track.externalIds,
    };
    // Share a recording lookup across categories, never across tracks.
    const matches = new Map<string, Candidate | undefined>();
    const enrichedSources = new Set<string>();
    async function match(source: string) {
      if (!matches.has(source)) {
        report("匹配歌曲");
        const words =
          source === "PetitLyrics"
            ? removeVersionNoise(query.title) || query.title
            : [query.title, ...artists].join(" ");
        const rows = await service.search(words, source);
        const best = rows
          .map((row) => ({
            row,
            rank: scoreCandidate(query, { ...row, source }),
          }))
          .filter(
            ({ rank }) => rank.passesAutomaticGate && !rank.artistConflict,
          )
          .sort((a, b) => b.rank.score - a.rank.score)[0]?.row;
        matches.set(source, best);
      }
      return matches.get(source);
    }

    async function find(
      category: Category,
      lookup: (source: string) => Promise<string | undefined>,
    ) {
      const choice = sources[category];
      const targets = choice === "全部来源" ? providers[category] : [choice];
      const failures: string[] = [];
      for (const source of targets) {
        if (stopped()) return;
        try {
          const failure = await lookup(source);
          if (!failure) return;
          failures.push(tr(source) + " · " + tr(failure));
        } catch (e) {
          failures.push(tr(source) + " · " + message(e));
        }
      }
      if (!stopped()) notes.push(tr(category) + " · " + failures.join(" / "));
    }
    for (const category of ["基本标签", "专辑封面", "内嵌歌词"] as const) {
      if (!wanted[category]) continue;
      await find(category, async (source) => {
        let best = await match(source);
        if (stopped()) return;
        if (!best) return "未找到可靠匹配";
        if (
          category === "基本标签" ||
          (category === "专辑封面" &&
            !best.image &&
            source === "网易云音乐" &&
            !enrichedSources.has(source))
        ) {
          report(category);
          enrichedSources.add(source);
          try {
            const enriched = await service.enrich(best, source);
            best = enriched.candidate;
            matches.set(source, best);
            if (enriched.notice) notes.push(message(enriched.notice));
          } catch (e) {
            notes.push(tr(source) + " · " + message(e));
          }
          if (stopped()) return;
        }
        const before = changes.length;
        if (category === "基本标签") {
          for (const key of Object.keys(names)) {
            const value = best.fields[key]?.trim();
            if (
              key !== "lyrics" &&
              key !== "comment" &&
              value &&
              value !== fields[key] &&
              (!missing || !fields[key]?.trim())
            )
              changes.push({ key, value, source });
          }
        } else if (category === "专辑封面") {
          if (!best.image) return "此来源未提供封面";
          if (
            fields.album &&
            artistKey(fields.album) !== artistKey(best.fields.album)
          )
            return "专辑不同，已跳过封面";
          changes.push({ key: "cover", value: best.image, source });
        } else {
          report("搜索歌词");
          const value =
            best.id && (await service.lyrics(best.id, source, best.context));
          if (stopped()) return;
          if (!value?.trim()) return "未找到歌词";
          changes.push({ key: "lyrics", value, source });
        }
        if (changes.length === before) return "无需更改";
        const description = [
          tr(source),
          best.fields.title,
          best.fields.artist,
          best.fields.album,
        ]
          .filter(Boolean)
          .join(" · ");
        if (!result.matches.includes(description))
          result.matches.push(description);
      });
    }
    if (enabled.includes("艺术家图片")) {
      if (/\.(m4a|mp4)$/i.test(track.path))
        notes.push(tr("此格式不支持独立的艺术家图片"));
      else if (!artists.length) notes.push(tr("缺少歌手名称"));
      else
        for (const name of artists) {
          if (stopped()) break;
          const index = portraitIndex(track, name, artists.length);
          if (missing && index >= 0) continue;
          if (
            /\.(wv|ape|mpc)$/i.test(track.path) &&
            index < 0 &&
            (track.artistPhotos?.some((p) => p.kind === 8) ||
              changes.some((c) => c.photo && c.photo.index < 0))
          ) {
            notes.push(tr("APEv2 只能保存一张同类型艺术家图片"));
            break;
          }
          report("搜索艺术家图片");
          await find("艺术家图片", async (source) => {
            const key = source + ":" + artistKey(name);
            if (!portraits.has(key)) {
              const images = await service.artistImages(name, source);
              portraits.set(
                key,
                matchingPortraits(name, images, true)[0]?.image || "",
              );
            }
            if (stopped()) return;
            const value = portraits.get(key);
            if (value)
              changes.push({
                key: "portrait",
                source,
                value,
                photo: { name, index },
              });
            else return name + " · " + tr("未找到艺术家图片");
          });
        }
    }
    if (!stopped() && !changes.length && !notes.length)
      notes.push(tr("无需更改"));
    return result;
  };
}

// Keep URLs during review. Download only the selected originals for one write at a time.
export async function saveResult({ track, changes }: ResultRow, service = api) {
  const patch: Fields = {};
  const photos: PhotoEdit[] = [];
  let cover: string | undefined;
  for (const { key, value, photo } of changes) {
    if (photo)
      photos.push({
        kind: 8,
        index: photo.index < 0 ? null : photo.index,
        description: photo.name,
        data: await service.cover(value),
      });
    else if (key === "cover") cover = await service.cover(value);
    else patch[key] = value;
  }
  return service.save(track, patch, cover, photos.length ? photos : undefined);
}

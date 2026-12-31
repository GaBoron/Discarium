import { api } from "../api";
import {
  artistKey,
  artistNames,
  hasCover,
  matchingPortraits,
  names,
  portraitIndex,
  title,
  type Track,
  type Fields,
  type PhotoEdit,
} from "../model";
import { scoreCandidate, splitArtists } from "../lookup/matching";
import { message, text as tr } from "../shared/locale";

export const categories = [
  "专辑封面",
  "艺术家图片",
  "基本标签",
  "内嵌歌词",
] as const;
export type Category = (typeof categories)[number];
export type Change = {
  key: string;
  value: string;
  photo?: { name: string; index: number };
};
export type ResultRow = {
  track: Track;
  changes: Change[];
  notes: string[];
  match?: string;
};

export function createLookup(
  source: string,
  enabled: Category[],
  missing: boolean,
  stopped: () => boolean,
  stage: (label: string, partial: ResultRow) => void,
  service = api,
) {
  const portraits = new Map<string, string>();
  return async (track: Track): Promise<ResultRow> => {
    const changes: Change[] = [];
    const notes: string[] = [];
    const result: ResultRow = { track, changes, notes };
    const report = (label: string) =>
      stage(label, { ...result, changes: [...changes], notes: [...notes] });
    const { fields } = track;
    const art = enabled.includes("专辑封面") && (!missing || !hasCover(track));
    const lyrics =
      enabled.includes("内嵌歌词") && (!missing || !track.embedded);
    const tags = enabled.includes("基本标签");
    const artists = artistNames(fields.artist);
    if (art || tags || lyrics) {
      report("匹配歌曲");
      try {
        const query = {
          title: title(track),
          artists: splitArtists(fields.artist || ""),
          album: fields.album || "",
          durationMs: track.seconds ? track.seconds * 1000 : undefined,
          externalIds: track.externalIds,
        };
        const rows = await service.search(
          [query.title, ...artists].join(" "),
          source,
        );
        const best = rows
          .map((row) => ({
            row,
            rank: scoreCandidate(query, { ...row, source }),
          }))
          .filter(
            ({ rank }) => rank.passesAutomaticGate && !rank.artistConflict,
          )
          .sort((a, b) => b.rank.score - a.rank.score)[0]?.row;
        if (!best) notes.push(tr("未找到可靠匹配"));
        else {
          result.match = [
            best.fields.title,
            best.fields.artist,
            best.fields.album,
          ]
            .filter(Boolean)
            .join(" · ");
          if (tags && !stopped()) {
            report("基本标签");
            let metadata = best.fields;
            try {
              const enriched = await service.enrich(best, source);
              metadata = enriched.candidate.fields;
              if (enriched.notice) notes.push(message(enriched.notice));
            } catch (e) {
              notes.push(message(e));
            }
            for (const key of Object.keys(names)) {
              const value = metadata[key]?.trim();
              if (
                key !== "lyrics" &&
                key !== "comment" &&
                value &&
                value !== fields[key] &&
                (!missing || !fields[key]?.trim())
              )
                changes.push({ key, value });
            }
          }
          if (art) {
            if (!best.image) notes.push(tr("此来源未提供封面"));
            else if (
              fields.album &&
              artistKey(fields.album) !== artistKey(best.fields.album)
            )
              notes.push(tr("专辑不同，已跳过封面"));
            else changes.push({ key: "cover", value: best.image });
          }
          if (lyrics && !stopped()) {
            report("搜索歌词");
            const value =
              best.id && (await service.lyrics(best.id, source, best.context));
            if (value?.trim()) changes.push({ key: "lyrics", value });
            else notes.push(tr("未找到歌词"));
          }
        }
      } catch (e) {
        notes.push(message(e));
      }
    }
    if (enabled.includes("艺术家图片")) {
      if (/\.(m4a|mp4)$/i.test(track.path))
        notes.push(tr("此格式不支持独立的艺术家图片"));
      else if (!artists.length) notes.push(tr("缺少歌手名称"));
      else
        for (const name of artists) {
          if (stopped()) break;
          const index = portraitIndex(track, name);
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
          try {
            const key = artistKey(name);
            if (!portraits.has(key)) {
              const images = await service.artistImages(name, source);
              portraits.set(
                key,
                matchingPortraits(name, images, true)[0]?.image || "",
              );
            }
            const value = portraits.get(key);
            if (value)
              changes.push({ key: "portrait", value, photo: { name, index } });
            else notes.push(name + " · " + tr("未找到艺术家图片"));
          } catch (e) {
            notes.push(name + " · " + message(e));
          }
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

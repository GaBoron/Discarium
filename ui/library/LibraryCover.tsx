import { useEffect, useState } from "react";
import { api } from "../api";
import type { Track, LibraryGroup } from "../model";
import { Cover } from "../shared/parts";
import { createThumbnailCache } from "./thumbnails";

const subscribe = createThumbnailCache((key) => {
  if (!key.startsWith("[")) return api.thumbnail(key);
  const [path, stamp, index] = JSON.parse(key);
  return api.artistPhoto(path, stamp, index, true);
});

export function GroupCover({ group }: { group: LibraryGroup }) {
  return (
    <LibraryCover
      track={group.portrait?.track ?? group.cover}
      portrait={group.portrait?.index}
      alternatives={group.portrait?.alternatives}
      albumKey={group.cover.thumbKey}
    />
  );
}

export function LibraryCover({
  track,
  portrait,
  alternatives,
  albumKey,
}: {
  track: Track;
  portrait?: number;
  alternatives?: NonNullable<LibraryGroup["portrait"]>["alternatives"];
  albumKey?: string;
}) {
  const key =
    portrait === undefined
      ? track.thumbKey
      : JSON.stringify([track.path, track.stamp, portrait]);
  const [image, setImage] = useState<{ key: string; url: string }>();
  useEffect(() => {
    if (!key) return;
    let url: string | undefined;
    const backups =
      alternatives?.map(({ track, index }) =>
        JSON.stringify([track.path, track.stamp, index]),
      ) ?? [];
    if (portrait !== undefined && albumKey) backups.push(albumKey);
    const cancel = subscribe(
      key,
      (blob) => {
        url = URL.createObjectURL(blob);
        setImage({ key, url });
      },
      backups,
    );
    return () => {
      cancel?.();
      if (url) URL.revokeObjectURL(url);
    };
  }, [key, alternatives, albumKey, portrait]);
  const src = image && image.key === key ? image.url : undefined;
  return (
    <Cover
      path={track.path}
      artist={portrait !== undefined}
      src={src}
      coverState={
        track.coverState === "ready" && !src ? "pending" : track.coverState
      }
    />
  );
}

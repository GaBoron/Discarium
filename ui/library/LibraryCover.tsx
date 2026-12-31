import { useEffect, useState } from "react";
import { api } from "../api";
import type { Track } from "../model";
import { Cover } from "../shared/parts";
import { createThumbnailCache } from "./thumbnails";

const subscribe = createThumbnailCache((key) => {
  if (!key.startsWith("[")) return api.thumbnail(key);
  const [path, stamp, index] = JSON.parse(key);
  return api.artistPhoto(path, stamp, index, true);
});

export function LibraryCover({
  track,
  portrait,
}: {
  track: Track;
  portrait?: number;
}) {
  const key =
    portrait === undefined
      ? track.thumbKey
      : JSON.stringify([track.path, track.stamp, portrait]);
  const [image, setImage] = useState<{ key: string; url: string }>();
  useEffect(() => {
    if (!key) return;
    let url: string | undefined;
    const cancel = subscribe(key, (blob) => {
      url = URL.createObjectURL(blob);
      setImage({ key, url });
    });
    return () => {
      cancel?.();
      if (url) URL.revokeObjectURL(url);
    };
  }, [key]);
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

import { useEffect, useState } from "react";
import { api } from "../api";
import type { Track } from "../model";
import { Cover } from "../shared/parts";
import { createThumbnailCache } from "./thumbnails";

const subscribe = createThumbnailCache(api.thumbnail);

export function LibraryCover({ track }: { track: Track }) {
  const key = track.thumbKey;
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
      src={src}
      coverState={
        track.coverState === "ready" && !src ? "pending" : track.coverState
      }
    />
  );
}

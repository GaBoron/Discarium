type Listener = (image: Blob) => void;

export function createThumbnailCache(
  read: (key: string) => Promise<ArrayBuffer>,
) {
  const images = new Map<string, Blob>();
  const listeners = new Map<string, Set<Listener>>();
  const queued = new Set<string>();
  const loading = new Set<string>();
  let bytes = 0;

  function cache(key: string, image: Blob) {
    images.set(key, image);
    bytes += image.size;
    for (const [oldest, blob] of images) {
      if (images.size <= 128 && bytes <= 4 * 1024 * 1024) break;
      images.delete(oldest);
      bytes -= blob.size;
    }
  }

  async function load(key: string) {
    loading.add(key);
    try {
      const image = new Blob([await read(key)], { type: "image/jpeg" });
      cache(key, image);
      listeners.get(key)?.forEach((notify) => notify(image));
    } catch {
      // A scan may have evicted the file. Leave the placeholder and retry on remount.
    } finally {
      loading.delete(key);
      listeners.delete(key);
      pump();
    }
  }

  function pump() {
    for (const key of queued) {
      if (loading.size >= 4) break;
      queued.delete(key);
      void load(key);
    }
  }

  return (key: string, notify: Listener) => {
    const hit = images.get(key);
    if (hit) {
      images.delete(key);
      images.set(key, hit);
      notify(hit);
      return;
    }
    const group = listeners.get(key) ?? new Set<Listener>();
    group.add(notify);
    listeners.set(key, group);
    if (!loading.has(key)) queued.add(key);
    pump();
    return () => {
      group.delete(notify);
      if (!group.size) {
        queued.delete(key);
        listeners.delete(key);
      }
    };
  };
}

import { useEffect, useEffectEvent, useRef, useState } from "react";
import { AnimatePresence } from "motion/react";
import { Download, ImagePlus, Search, Trash2, Undo2 } from "lucide-react";
import { api } from "../api";
import {
  artistNames,
  portraitCredit,
  portraitQuery,
  matchingPortraits,
  type ArtistRules,
  type Track,
  type PhotoEdit,
} from "../model";
import { message, text as tr } from "../shared/locale";
import { Cover, Sheet } from "../shared/parts";
import { Picker } from "../shared/Picker";
import { ImageSource } from "./ImageSource";

const kinds = [7, 8, 10];

function ArtistSearch({
  name,
  apply,
  close,
}: {
  name: string;
  apply: (data: string) => void;
  close: () => void;
}) {
  const [query, setQuery] = useState(name);
  const [source, setSource] = useState("网易云音乐");
  const [rows, setRows] = useState<{ name: string; image: string }[]>([]);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const cancelled = useRef(false);
  function dismiss() {
    cancelled.current = true;
    close();
  }
  async function search() {
    setBusy(true);
    setNotice("");
    setRows([]);
    try {
      const results = matchingPortraits(
        query,
        await api.artistImages(query, source),
      );
      setRows(results);
      if (!results.length) setNotice(tr("未找到艺术家图片"));
    } catch (e) {
      setNotice(message(e));
    } finally {
      setBusy(false);
    }
  }
  async function choose(url: string) {
    setBusy(true);
    try {
      const data = await api.cover(url);
      if (!cancelled.current) apply(data);
    } catch (e) {
      setNotice(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet title={tr("搜索艺术家图片")} close={dismiss}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!busy && query.trim()) void search();
        }}
      >
        <input
          autoFocus
          value={query}
          aria-label={tr("艺术家名称")}
          placeholder={tr("艺术家名称")}
          disabled={busy}
          onChange={(e) => {
            setQuery(e.target.value);
            setRows([]);
            setNotice("");
          }}
        />
        <ImageSource
          disabled={busy}
          source={source}
          change={(s) => {
            setSource(s);
            setRows([]);
            setNotice("");
          }}
        />
        <button className="primary" disabled={busy || !query.trim()}>
          <Search />
          {tr("搜索")}
        </button>
      </form>
      {(busy || notice) && (
        <p role="status">{busy ? tr("正在加载…") : notice}</p>
      )}
      <div className="scroll artist-grid">
        {rows.map((row) => (
          <button
            key={row.image}
            disabled={busy}
            onClick={() => choose(row.image)}
          >
            <span className="artist-tile">
              <Cover artist path={row.name} src={row.image} />
            </span>
            <b>{row.name}</b>
          </button>
        ))}
      </div>
    </Sheet>
  );
}

export function ArtistPictures({
  draft,
  artistRules,
  update,
  report,
  stale,
}: {
  draft: Track;
  artistRules: ArtistRules;
  update: (track: Track) => void;
  report: (message: string) => void;
  stale: () => void;
}) {
  const photos = draft.artistPhotos ?? [];
  const edits = draft.photoEdits ?? [];
  const added = edits.filter((e) => e.index === null);
  const artists = artistNames(draft.fields.artist, artistRules);
  const [artist, setArtist] = useState(artists[0] || "");
  const [kind, setKind] = useState(8);
  const [position, select] = useState(0);
  const [searching, setSearching] = useState(false);
  const [original, setOriginal] = useState<{ index: number; data: string }>();
  const labels = [
    tr("主要艺术家／独奏者"),
    tr("艺术家／表演者"),
    tr("乐队／管弦乐团"),
  ];
  const entries = [...photos, ...added];
  const index = Math.min(position, entries.length);
  const entry = entries[index];
  const edit =
    index < photos.length
      ? edits.find((e) => e.index === index)
      : added[index - photos.length];
  const options = entries.map(
    (p, i) =>
      i +
      1 +
      " · " +
      (portraitCredit(artists, p.description) ||
        p.description ||
        labels[kinds.indexOf(p.kind)]),
  );
  options.push(tr("添加图片"));
  const selected = portraitQuery(artists, entry?.description, artist);
  const src = edit?.data ?? (original?.index === index ? original.data : "");
  const readFailed = useEffectEvent((error: unknown) => {
    if (String(error) === "文件已变化" || String(error) === "读取时文件已变化")
      stale();
    else report(message(error));
  });
  useEffect(() => {
    if (index >= photos.length || edit) return;
    let active = true;
    api
      .artistPhoto(draft.path, draft.stamp, index)
      .then((bytes) => {
        if (active)
          setOriginal({ index, data: new TextDecoder().decode(bytes) });
      })
      .catch((e) => {
        if (active) readFailed(e);
      });
    return () => {
      active = false;
    };
  }, [draft.path, draft.stamp, index, photos.length, edit]);

  function change(data?: string) {
    const next: PhotoEdit[] = edits.filter((e) => e !== edit);
    if (data !== undefined && (data || index < photos.length)) {
      const replacement = {
        index: index < photos.length ? index : null,
        kind: entry?.kind ?? kind,
        description: entry?.description ?? selected,
        data,
      };
      if (edit) next.splice(edits.indexOf(edit), 0, replacement);
      else next.push(replacement);
    }
    update({ ...draft, photoEdits: next });
    setSearching(false);
  }
  async function pick() {
    try {
      const data = await api.pick(true);
      if (data) change(data);
    } catch (e) {
      report(message(e));
    }
  }
  async function output() {
    try {
      if (await api.export(true, src)) report(tr("已导出"));
    } catch (e) {
      report(message(e));
    }
  }
  if (/\.(m4a|mp4)$/i.test(draft.path))
    return <p>{tr("此格式不支持独立的艺术家图片")}</p>;
  return (
    <>
      <div className="artist-options">
        {entries.length > 0 && (
          <Picker
            label={tr("艺术家图片")}
            options={options}
            value={options[index]}
            onChange={(s) => {
              const next = options.indexOf(s);
              if (next === entries.length) {
                const unused = artists.find((name) =>
                  entries.every(
                    (p) => p.description.toLowerCase() !== name.toLowerCase(),
                  ),
                );
                if (unused) setArtist(unused);
              }
              select(next);
            }}
          />
        )}
        {entry ? (
          <small>
            {labels[kinds.indexOf(entry.kind)]} · 0x
            {entry.kind.toString(16).toUpperCase().padStart(2, "0")}
          </small>
        ) : (
          <>
            {artists.length > 0 && (
              <Picker
                label={tr("艺术家名称")}
                options={artists}
                value={selected}
                onChange={setArtist}
              />
            )}
            <Picker
              label={tr("图片类型")}
              options={labels}
              value={labels[kinds.indexOf(kind)]}
              onChange={(s) => setKind(kinds[labels.indexOf(s)])}
            />
          </>
        )}
      </div>
      <div className="artwork portrait">
        <Cover artist path={selected} src={src} />
        <div>
          <button className="pale" onClick={() => setSearching(true)}>
            <Search />
            {tr("搜索艺术家图片")}
          </button>
          <button onClick={pick}>
            <ImagePlus />
            {entry ? tr("替换图片") : tr("添加图片")}
          </button>
          <button disabled={!src} onClick={output}>
            <Download />
            {tr("导出原图")}
          </button>
          {entry && (
            <button disabled={edit?.data === ""} onClick={() => change("")}>
              <Trash2 />
              {tr("移除图片")}
            </button>
          )}
          {edit && (
            <button onClick={() => change()}>
              <Undo2 />
              {tr("撤销图片修改")}
            </button>
          )}
        </div>
      </div>
      {edit?.data === "" && <p>{tr("保存后将移除此图片")}</p>}
      <AnimatePresence>
        {searching && (
          <ArtistSearch
            name={selected}
            apply={change}
            close={() => setSearching(false)}
          />
        )}
      </AnimatePresence>
    </>
  );
}

import { text as tr, message } from "./locale";
import { ConvertLyrics } from "./ConvertLyrics";
import { LyricCode } from "./LyricCode";
import { useState } from "react";
import {
  Search,
  Undo2,
  Check,
  ImagePlus,
  Trash2,
  Download,
  FileUp,
  PenLine,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { api, names, duration, title, file, mb, type Track } from "./model";
import { Cover, FieldsForm } from "./parts";
export function Editor({
  draft,
  update,
  dirty,
  save,
  undo,
  lookup,
  convert,
  makeLyrics,
  studio,
  report,
}: {
  draft: Track;
  update: (t: Track) => void;
  dirty: boolean;
  save: () => void;
  undo: () => void;
  convert: () => void;
  makeLyrics: () => void;
  studio: () => void;
  lookup: (lyrics?: boolean) => void;
  report: (s: string) => void;
}) {
  const [tab, setTab] = useState(0);
  const [direction, setDirection] = useState(1);
  const change = (k: string, v: string) =>
    update({ ...draft, fields: { ...draft.fields, [k]: v } });
  async function pick(image: boolean) {
    try {
      const v = await api.pick(image);
      if (v !== null) {
        if (image) update({ ...draft, cover: v });
        else change("lyrics", v);
      }
    } catch (e) {
      report(message(e));
    }
  }
  const [exporting, setExporting] = useState(false);
  async function outputCover() {
    try {
      if (await api.export(true, draft.cover)) report(tr("已导出"));
    } catch (e) {
      report(message(e));
    }
  }
  const ext = file(draft.path).split(".").pop()?.toUpperCase();
  const switchTo = (i: number) => {
    setDirection(Math.sign(i - tab));
    setTab(i);
  };
  return (
    <div className="editor column">
      <div className="column">
        <div className="hero">
          <button
            aria-label={tr("管理封面")}
            onClick={() => switchTo(2)}
            className="sleeve"
          >
            <motion.div
              key={draft.cover.slice(-80)}
              initial={{ scale: 0.88, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
            >
              <Cover path={draft.path} src={draft.cover} />
            </motion.div>
            <span>
              <PenLine />
            </span>
          </button>
          <motion.div
            key={draft.path}
            initial={{ y: 6, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            className="grow track-heading"
          >
            <h1 data-tip={title(draft)}>{title(draft)}</h1>
            <p>
              {draft.fields.artist || tr("未知歌手")} ·{" "}
              {draft.fields.album || tr("未知专辑")}
            </p>
            <div className="info">
              <strong>{ext}</strong>
              {[
                duration(draft.seconds),
                draft.hz ? draft.hz / 1000 + " kHz" : "",
                draft.bitrate ? draft.bitrate + " kbps" : "",
                mb(draft.size),
              ]
                .filter(Boolean)
                .join("  ·  ")}
            </div>
          </motion.div>
        </div>
        <nav>
          {[tr("基本标签"), tr("内嵌歌词"), tr("封面")].map((v, i) => (
            <button
              key={i}
              aria-pressed={tab === i}
              onClick={() => switchTo(i)}
            >
              {v}
              {i === tab && <motion.i layoutId="underline" />}
            </button>
          ))}
        </nav>
        <div className="column tab-viewport">
          <AnimatePresence initial={false} mode="popLayout" custom={direction}>
            <motion.div
              className="scroll panel"
              key={tab}
              initial={{ x: direction * 100 + "%" }}
              animate={{ x: "0%" }}
              variants={{ leave: (d: number) => ({ x: -d * 100 + "%" }) }}
              exit="leave"
            >
              {tab === 0 ? (
                <FieldsForm
                  trackPath={draft.path}
                  values={draft.fields}
                  keys={names}
                  change={change}
                />
              ) : tab === 1 ? (
                <div className="column lyrics">
                  <div className="line">
                    <button onClick={() => lookup(true)}>
                      <Search />
                      {tr("搜索歌词")}
                    </button>
                    <button onClick={studio}>
                      <PenLine />
                      {tr("制作歌词")}
                    </button>
                    <button onClick={makeLyrics}>{tr("逐行打点")}</button>
                    <button disabled={!draft.fields.lyrics} onClick={convert}>
                      {tr("格式转换")}
                    </button>
                    <button onClick={() => pick(false)}>
                      <FileUp />
                      {tr("导入文本")}
                    </button>
                    <button
                      disabled={!draft.fields.lyrics}
                      onClick={() => setExporting(true)}
                    >
                      <Download />
                      {tr("导出")}
                    </button>
                  </div>
                  <LyricCode
                    key={draft.path}
                    value={draft.fields.lyrics || ""}
                    change={(v) => change("lyrics", v)}
                  />
                </div>
              ) : (
                <div className="artwork">
                  <Cover path={draft.path} src={draft.cover} />
                  <div>
                    <button onClick={() => pick(true)}>
                      <ImagePlus />
                      {draft.cover ? tr("更换封面") : tr("添加封面")}
                    </button>
                    <button disabled={!draft.cover} onClick={outputCover}>
                      <Download />
                      {tr("导出原图")}
                    </button>
                    <button
                      disabled={!draft.cover}
                      onClick={() => update({ ...draft, cover: "" })}
                    >
                      <Trash2 />
                      {tr("移除封面")}
                    </button>
                  </div>
                </div>
              )}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
      {exporting && (
        <ConvertLyrics
          value={draft.fields.lyrics}
          close={() => setExporting(false)}
        />
      )}
      <footer>
        {tab === 0 && (
          <button className="pale" onClick={() => lookup()}>
            <Search />
            {tr("在线匹配")}
          </button>
        )}
        <div className="grow" />
        <AnimatePresence>
          {dirty && (
            <motion.button
              initial={{ x: 14, opacity: 0 }}
              animate={{ x: 0, opacity: 1 }}
              exit={{ x: 14, opacity: 0 }}
              onClick={undo}
            >
              <Undo2 />
              {tr("还原")}
            </motion.button>
          )}
        </AnimatePresence>
        <button className="primary" disabled={!dirty} onClick={save}>
          <Check />
          {tr("保存标签")}
        </button>
      </footer>
    </div>
  );
}

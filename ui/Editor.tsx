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
  makeLyrics,
  report,
  dir,
}: {
  draft: Track;
  update: (t: Track) => void;
  dirty: boolean;
  save: () => void;
  undo: () => void;
  makeLyrics: () => void;
  lookup: (lyrics?: boolean) => void;
  report: (s: string) => void;
  dir: number;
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
      report(String(e));
    }
  }
  async function output(image: boolean) {
    try {
      if (await api.export(image, image ? draft.cover : draft.fields.lyrics))
        report("已导出");
    } catch (e) {
      report(String(e));
    }
  }
  const ext = file(draft.path).split(".").pop()?.toUpperCase();
  const switchTo = (i: number) => {
    setDirection(Math.sign(i - tab));
    setTab(i);
  };
  return (
    <div className="editor column">
      <AnimatePresence mode="popLayout" custom={dir}>
        <motion.div
          className="column"
          key={draft.path}
          initial={{ opacity: 0, y: dir * 26 }}
          animate={{ opacity: 1, y: 0 }}
          variants={{ leave: (d: number) => ({ opacity: 0, y: -d * 22 }) }}
          exit="leave"
        >
          <div className="hero">
            <button
              title="管理封面"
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
            <div className="grow">
              <h1 title={title(draft)}>{title(draft)}</h1>
              <p>
                {draft.fields.artist || "未知歌手"} ·{" "}
                {draft.fields.album || "未知专辑"}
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
            </div>
          </div>
          <nav>
            {["基本标签", "内嵌歌词", "封面"].map((v, i) => (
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
          <AnimatePresence mode="popLayout" custom={direction}>
            <motion.div
              className="scroll panel"
              key={tab}
              initial={{ opacity: 0, x: direction * 34 }}
              animate={{ opacity: 1, x: 0 }}
              variants={{ leave: (d: number) => ({ opacity: 0, x: -d * 30 }) }}
              exit="leave"
            >
              {tab === 0 ? (
                <FieldsForm
                  values={draft.fields}
                  keys={names}
                  change={change}
                />
              ) : tab === 1 ? (
                <div className="column lyrics">
                  <div className="line">
                    <button onClick={() => lookup(true)}>
                      <Search />
                      搜索歌词
                    </button>
                    <button onClick={makeLyrics}>
                      <PenLine />
                      制作歌词
                    </button>
                    <button onClick={() => pick(false)}>
                      <FileUp />
                      导入文本
                    </button>
                    <button
                      disabled={!draft.fields.lyrics}
                      onClick={() => output(false)}
                    >
                      <Download />
                      导出
                    </button>
                  </div>
                  <textarea
                    aria-label="内嵌歌词"
                    placeholder="粘贴歌词或导入 UTF-8 文件，保留原有时间标签"
                    value={draft.fields.lyrics || ""}
                    onChange={(e) => change("lyrics", e.target.value)}
                  />
                </div>
              ) : (
                <div className="artwork">
                  <Cover path={draft.path} src={draft.cover} />
                  <div>
                    <button onClick={() => pick(true)}>
                      <ImagePlus />
                      {draft.cover ? "更换" : "添加"}封面
                    </button>
                    <button
                      disabled={!draft.cover}
                      onClick={() => output(true)}
                    >
                      <Download />
                      导出原图
                    </button>
                    <button
                      disabled={!draft.cover}
                      onClick={() => update({ ...draft, cover: "" })}
                    >
                      <Trash2 />
                      移除封面
                    </button>
                  </div>
                </div>
              )}
            </motion.div>
          </AnimatePresence>
        </motion.div>
      </AnimatePresence>
      <footer>
        <button className="pale" onClick={() => lookup()}>
          <Search />
          在线匹配
        </button>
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
              还原
            </motion.button>
          )}
        </AnimatePresence>
        <button className="primary" disabled={!dirty} onClick={save}>
          <Check />
          保存标签
        </button>
      </footer>
    </div>
  );
}

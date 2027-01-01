import { api } from "../api";
import { text as tr, message } from "../shared/locale";
import { ConvertLyrics } from "../lyrics/ConvertLyrics";
import { LyricCode } from "../lyrics/LyricCode";
import { ArtistPictures } from "./ArtistPictures";
import { useState } from "react";
import {
  Search,
  AudioLines,
  Undo2,
  Check,
  ImagePlus,
  Trash2,
  Download,
  FileUp,
  PenLine,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  names,
  duration,
  hasCover,
  title,
  file,
  mb,
  type ArtistRules,
  type Track,
} from "../model";
import {
  ActionBar,
  TransitionItem,
  Cover,
  FieldsForm,
  Tabs,
} from "../shared/parts";
export function Editor({
  draft,
  artistRules,
  update,
  dirty,
  save,
  undo,
  lookup,
  convert,
  studio,
  gain,
  report,
  stale,
}: {
  draft: Track;
  artistRules: ArtistRules;
  update: (t: Track) => void;
  dirty: boolean;
  save: () => void;
  undo: () => void;
  convert: () => void;
  studio: () => void;
  gain: () => void;
  lookup: (target: "lyrics" | "lookup" | "cover") => void;
  report: (s: string) => void;
  stale: () => void;
}) {
  const [tab, setTab] = useState(0);
  const [direction, setDirection] = useState(1);
  const change = (k: string, v: string) =>
    update({ ...draft, fields: { ...draft.fields, [k]: v } });
  async function pick(image: boolean) {
    try {
      const v = await api.pick(image);
      if (v !== null) {
        if (image) update({ ...draft, cover: v, coverState: "ready" });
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
              <Cover
                path={draft.path}
                src={draft.cover}
                coverState={draft.coverState}
              />
            </motion.div>
            <span>
              <PenLine />
            </span>
          </button>
          <div className="grow track-heading">
            <AnimatePresence mode="popLayout">
              <TransitionItem key={draft.path} variant="heading">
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
              </TransitionItem>
            </AnimatePresence>
          </div>
        </div>
        <Tabs
          labels={[
            tr("基本标签"),
            tr("内嵌歌词"),
            tr("封面"),
            tr("艺术家图片"),
          ]}
          active={tab}
          onChange={switchTo}
        />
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
                  <LyricCode
                    key={draft.path}
                    value={draft.fields.lyrics || ""}
                    change={(v) => change("lyrics", v)}
                  />
                </div>
              ) : tab === 3 ? (
                <ArtistPictures
                  key={draft.path + draft.stamp}
                  artistRules={artistRules}
                  stale={stale}
                  draft={draft}
                  update={update}
                  report={report}
                />
              ) : (
                <div className="artwork">
                  <Cover
                    path={draft.path}
                    src={draft.cover}
                    coverState={draft.coverState}
                  />
                  <div>
                    <button onClick={() => pick(true)}>
                      <ImagePlus />
                      {hasCover(draft) ? tr("更换封面") : tr("添加封面")}
                    </button>
                    <button disabled={!draft.cover} onClick={outputCover}>
                      <Download />
                      {tr("导出原图")}
                    </button>
                    <button
                      disabled={!hasCover(draft)}
                      onClick={() =>
                        update({ ...draft, cover: "", coverState: "none" })
                      }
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
      <AnimatePresence>
        {exporting && (
          <ConvertLyrics
            value={draft.fields.lyrics}
            close={() => setExporting(false)}
          />
        )}
      </AnimatePresence>
      <ActionBar
        tools={
          tab === 1 ? (
            <>
              <button className="pale" onClick={() => lookup("lyrics")}>
                <Search />
                {tr("搜索歌词")}
              </button>
              <button onClick={studio}>
                <PenLine />
                {tr("制作歌词")}
              </button>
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
            </>
          ) : (
            (tab === 0 || tab === 2) && (
              <>
                <button
                  className="pale"
                  onClick={() => lookup(tab === 2 ? "cover" : "lookup")}
                >
                  <Search />
                  {tr(tab === 2 ? "搜索封面" : "在线匹配")}
                </button>
                {tab === 0 && (
                  <button onClick={gain}>
                    <AudioLines />
                    ReplayGain
                  </button>
                )}
              </>
            )
          )
        }
      >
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
      </ActionBar>
    </div>
  );
}

import { ExpandablePanel, TransitionItem } from "../shared/parts";
import { WindowControls } from "../shared/WindowControls";
import { useCallback, useEffect, useReducer, useState, useRef } from "react";
import {
  ArrowLeft,
  Check,
  Undo2,
  Redo2,
  Plus,
  Trash2,
  SlidersHorizontal,
  History,
  Search,
  Download,
  AudioLines,
  PanelRight,
} from "lucide-react";
import { AnimatePresence } from "motion/react";
import { text as tr, message } from "../shared/locale";
import { title, type Track } from "../model";
import {
  parseLyrics,
  renderLyrics,
  type Metadata,
  type Cue,
} from "../lyrics/lyrics";
import {
  history,
  identifyRows,
  replaceCue,
  updateWord,
  newCue,
  shift,
  stamp,
  splitLines,
  type Score,
} from "./score";
import { TimingGrid } from "./TimingGrid";
import { Lookup } from "../lookup/Lookup";
import { ScoreHistory } from "./ScoreHistory";
import { CueTools } from "./CueTools";
import { ImportText } from "./ImportText";
import { StudioOptions, loadKeys, keyName } from "./StudioOptions";
import { ConvertLyrics } from "../lyrics/ConvertLyrics";
import { Transport } from "./Transport";
import "./studio.css";

const blank: Score = { lines: [], line: 0, word: 0 };
export function Studio({
  track,
  back,
  apply,
}: {
  track: Track;
  back: () => void;
  apply: (text: string) => void;
}) {
  const [{ past, now, future }, dispatch] = useReducer(history, {
    now: blank,
    past: [],
    future: [],
  });
  const { line, word, lines } = now;
  const cue = lines[line];
  const [snapshots, view] = useState(false);
  const [search, lookup] = useState(false);
  const [options, configure] = useState(false);
  const [keys, rebind] = useState(loadKeys);
  const trackTags: Metadata = [
    ["musicName", track.fields.title],
    ["artists", track.fields.artist],
    ["album", track.fields.album],
  ];
  const metadata = trackTags.filter(([, value]) => value);
  for (const tag of now.metadata ?? []) {
    if (!trackTags.some(([key, value]) => key === tag[0] && value))
      metadata.push(tag);
  }
  if (!metadata.some(([key]) => key === "musicName")) {
    metadata.push(["musicName", title(track)]);
  }
  const [error, report] = useState("");
  const [input, write] = useState<string>();
  const [jump, seek] = useState<{ ms: number }>();
  const [busy, lock] = useState(false);
  const lastMarked = useRef<{ line: number; word: number } | undefined>(
    undefined,
  );
  const [preview, showPreview] = useState(true);
  const [previewHost, setPreviewHost] = useState<HTMLDivElement | null>(null);
  const [annotations, showAnnotations] = useState(false);
  function edit(score: Score) {
    lastMarked.current = undefined;
    report("");
    dispatch({ type: "edit", score });
  }
  function patch(p: Partial<Cue>) {
    edit(replaceCue(now, { ...cue, ...p }));
  }
  const select = useCallback((line: number, word = 0) => {
    lastMarked.current = undefined;
    dispatch({ type: "select", line, word });
  }, []);
  function undo() {
    report("");
    lastMarked.current = undefined;
    dispatch({ type: "undo" });
  }
  async function read(text: string, first = false, autoSplit = true) {
    if (!text.trim()) {
      if (!first) write("");
      return;
    }
    lastMarked.current = undefined;
    lock(true);
    try {
      const doc = await parseLyrics(text);
      const score = {
        ...blank,
        lines: identifyRows(
          autoSplit && doc.format === "TXT" ? splitLines(doc.lines) : doc.lines,
        ),
        metadata: doc.metadata?.length ? doc.metadata : undefined,
      };
      dispatch({ type: first ? "load" : "edit", score });
      write(undefined);
      report("");
    } catch (e) {
      report(message(e));
      write(text);
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void read(track.fields.lyrics || "", true);
  }, [track.path]);
  const [exporting, setExporting] = useState(false);
  async function output() {
    if (missing !== -1) return report(tr("存在未打点的行"));
    lock(true);
    try {
      const value = await renderLyrics(lines, "TTML", metadata);
      apply(value);
    } catch (e) {
      report(message(e));
    } finally {
      lock(false);
    }
  }
  function insert() {
    const copy = lines.slice();
    const index = cue ? line + 1 : 0;
    copy.splice(index, 0, newCue());
    edit({ ...now, lines: copy, line: index, word: 0 });
  }
  function remove() {
    const copy = lines.filter((_, i) => i !== line);
    edit({
      ...now,
      lines: copy,
      line: Math.max(0, Math.min(line, copy.length - 1)),
      word: 0,
    });
  }
  function mark(ms: number) {
    if (!cue) return;
    const next = stamp(now, ms);
    if (next === now) report(tr("请检查起止时间"));
    else {
      edit(next);
      lastMarked.current = { line, word };
    }
  }
  function finish(ms: number) {
    if (!cue) return;
    const selected = { ...now, ...lastMarked.current };
    const start = lines[selected.line].words[selected.word].start;
    if (start == null || ms <= start) return report(tr("请检查起止时间"));
    edit({ ...updateWord(selected, { end: ms }), line, word });
  }
  const unfinished = (w: Cue["words"][number]) =>
    (!w.text.trim() && !w.rest) || w.start == null;
  const missing = lines.findIndex((c) => c.words.some(unfinished));
  function redo() {
    lastMarked.current = undefined;
    report("");
    dispatch({ type: "redo" });
  }
  return (
    <section className="studio column">
      <header data-tauri-drag-region>
        <button onClick={back} aria-label={tr("返回曲库")}>
          <ArrowLeft />
        </button>
        <AudioLines />
        <b>{title(track)}</b>
        <div className="grow" data-tauri-drag-region />
        <button
          aria-label={tr("歌词预览")}
          aria-pressed={preview}
          disabled={!cue}
          onClick={() => showPreview(!preview)}
        >
          <PanelRight />
        </button>
        <button onClick={() => view(true)} aria-label={tr("打轴历史")}>
          <History />
        </button>
        <button onClick={() => configure(true)} aria-label={tr("快捷键")}>
          <SlidersHorizontal />
        </button>
        <button
          disabled={!past.length}
          onClick={undo}
          aria-label={tr("撤销打点")}
        >
          <Undo2 />
        </button>
        <button
          disabled={!future.length}
          onClick={redo}
          aria-label={tr("重做")}
        >
          <Redo2 />
        </button>
        <button
          disabled={busy || !cue}
          aria-label={tr("导出")}
          onClick={() => setExporting(true)}
        >
          <Download />
        </button>
        <button className="primary" disabled={busy || !cue} onClick={output}>
          <Check />
          {tr("应用 TTML 到草稿")}
        </button>
        <WindowControls />
      </header>
      {cue ? (
        <>
          <section className="score-tools">
            <div className="tool-group">
              <div className="line">
                <button
                  disabled={busy || !cue}
                  data-tip={tr("仅拆分尚未分词的行")}
                  onClick={() => {
                    const next = splitLines(lines);
                    if (next.some((c, i) => c !== lines[i]))
                      edit({ ...now, lines: next });
                  }}
                >
                  {tr("全曲分词")}
                </button>
                <button
                  aria-label={tr("搜索歌词")}
                  disabled={busy}
                  onClick={() => lookup(true)}
                >
                  <Search />
                </button>
                <button disabled={busy} onClick={() => write("")}>
                  {tr("导入文本")}
                </button>
                <button onClick={insert} aria-label={tr("插入一行")}>
                  <Plus />
                </button>
              </div>
              <div className="line">
                <small className="grow">{tr("整体偏移")}</small>
                {[-50, 50].map((n) => (
                  <button
                    key={n}
                    disabled={!cue}
                    onClick={() => edit(shift(now, n))}
                  >
                    {n > 0 ? "+" : ""}
                    {n} ms
                  </button>
                ))}
              </div>
            </div>
            <CueTools score={now} edit={edit}>
              <div className="line voice-tools">
                <button
                  aria-pressed={cue.duet}
                  onClick={() => patch({ duet: !cue.duet })}
                >
                  {tr("对唱")}
                </button>
                <button
                  aria-pressed={cue.bg}
                  onClick={() => patch({ bg: !cue.bg })}
                >
                  {tr("背景人声")}
                </button>
                <button onClick={remove} aria-label={tr("移除本行")}>
                  <Trash2 />
                </button>

                <button
                  aria-expanded={annotations}
                  aria-controls="cue-annotations"
                  onClick={() => showAnnotations(!annotations)}
                >
                  {tr("翻译")} / {tr("音译")}
                </button>
              </div>
            </CueTools>
          </section>
          <ExpandablePanel open={annotations} id="cue-annotations">
            <div className="fields secondary">
              <label>
                {tr("翻译")}
                <textarea
                  rows={1}
                  value={cue.translation}
                  onChange={(e) => patch({ translation: e.target.value })}
                />
              </label>
              <label>
                {tr("音译")}
                <textarea
                  rows={1}
                  value={cue.roman}
                  onChange={(e) => patch({ roman: e.target.value })}
                />
              </label>
            </div>
          </ExpandablePanel>
          <div className="timing-workspace grow" data-preview={preview}>
            <TimingGrid score={now} select={select} seek={seek} />
            <div
              className="preview-host"
              ref={setPreviewHost}
              inert={!preview}
            />
          </div>
        </>
      ) : (
        <TransitionItem
          key="empty"
          className="empty-score grow"
          variant="panel"
        >
          <AudioLines />
          <h2>{tr("制作歌词")}</h2>
          <div className="line">
            <button className="primary" onClick={() => write("")}>
              {tr("导入文本")}
            </button>
            <button disabled={busy} onClick={() => lookup(true)}>
              {tr("搜索歌词")}
            </button>
            <button className="pale" onClick={insert}>
              <Plus />
              {tr("插入一行")}
            </button>
          </div>
        </TransitionItem>
      )}
      <div className="line status-strip">
        {error ? (
          <button className="error" onClick={() => report("")}>
            {error}
          </button>
        ) : (
          <small className="grow">
            {keyName(keys.play)} · {tr("播放或暂停")}　{tr("双击定位")}
          </small>
        )}
        {missing !== -1 && (
          <button
            onClick={() =>
              select(missing, lines[missing].words.findIndex(unfinished))
            }
          >
            {tr("下一处未完成")}
          </button>
        )}
      </div>
      <Transport
        previewHost={preview ? previewHost : null}
        track={track}
        cue={cue}
        word={word}
        adjust={(key, ms) => edit(updateWord(now, { [key]: ms }))}
        mark={mark}
        finish={finish}
        keys={keys}
        lines={lines}
        redo={redo}
        step={(delta) => {
          if (lines[line + delta]) select(line + delta);
        }}
        undo={undo}
        jump={jump}
      />
      <AnimatePresence>
        {exporting && (
          <ConvertLyrics
            key="ConvertLyrics"
            score={{ format: tr("制作歌词"), lines, metadata }}
            close={() => setExporting(false)}
          />
        )}
        {search && (
          <Lookup
            key="Lookup"
            lyrics
            draft={track}
            close={() => lookup(false)}
            apply={(t) => void read(t.fields.lyrics)}
          />
        )}
        {snapshots && (
          <ScoreHistory
            key="ScoreHistory"
            score={now}
            path={track.path}
            close={() => view(false)}
            restore={(s) => {
              edit({ ...s, lines: identifyRows(s.lines) });
              view(false);
            }}
          />
        )}
        {options && (
          <StudioOptions
            key="StudioOptions"
            keys={keys}
            close={() => configure(false)}
            save={(bindings) => {
              localStorage.setItem("timingKeys", JSON.stringify(bindings));
              rebind(bindings);
              configure(false);
            }}
          />
        )}
        {input !== undefined && (
          <ImportText
            key="ImportText"
            initial={input}
            error={error}
            busy={busy}
            read={(text, split) => void read(text, false, split)}
            apply={(lines) => {
              edit({ ...blank, lines });
              write(undefined);
            }}
            close={() => {
              write(undefined);
              report("");
            }}
          />
        )}
      </AnimatePresence>
    </section>
  );
}

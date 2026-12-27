import { useEffect, useReducer, useState, useRef } from "react";
import {
  ArrowLeft,
  Check,
  Minus,
  Square,
  X,
  Undo2,
  Redo2,
  Plus,
  Trash2,
  Scissors,
  Combine,
  Download,
  AudioLines,
} from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { text as tr, message } from "./locale";
import { api, title, type Track } from "./model";
import { parseLyrics, renderLyrics, type Cue } from "./lyrics";
import {
  history,
  replaceCue,
  updateWord,
  newCue,
  segment,
  shift,
  stamp,
  wordsOf,
  type Score,
} from "./score";
import { clock } from "./lrc";
import { Sheet } from "./parts";
import { ConvertLyrics } from "./ConvertLyrics";
import { Transport } from "./Transport";
import "./studio.css";

const win = getCurrentWindow();
const blank: Score = { lines: [], line: 0, word: 0 };
const showTime = (value: number | null) =>
  value == null ? "—" : clock(value / 1000);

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
  const token = cue?.words[word];
  const [error, report] = useState("");
  const [input, write] = useState<string>();
  const [jump, seek] = useState<{ ms: number }>();
  const [busy, lock] = useState(false);
  const lastMarked = useRef<{ line: number; word: number } | undefined>(
    undefined,
  );
  const active = useRef<HTMLButtonElement>(null);
  function edit(score: Score) {
    lastMarked.current = undefined;
    report("");
    dispatch({ type: "edit", score });
  }
  function patch(p: Partial<Cue>) {
    edit(replaceCue(now, { ...cue, ...p }));
  }
  function select(line: number, word = 0) {
    lastMarked.current = undefined;
    dispatch({ type: "select", score: { ...now, line, word } });
  }
  function undo() {
    report("");
    lastMarked.current = undefined;
    dispatch({ type: "undo" });
  }
  useEffect(() => {
    active.current?.scrollIntoView({ block: "nearest" });
  }, [line, lines.length]);
  async function read(text: string, first = false) {
    if (!text.trim()) {
      write("");
      return;
    }
    lastMarked.current = undefined;
    lock(true);
    try {
      const doc = await parseLyrics(text);
      const score = { ...blank, lines: doc.lines };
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
      const value = await renderLyrics(lines, "TTML");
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
    edit({ lines: copy, line: index, word: 0 });
  }
  function remove() {
    const copy = lines.filter((_, i) => i !== line);
    edit({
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
  const missing = lines.findIndex((c) =>
    c.words.some((w) => !w.text.trim() || w.start == null),
  );
  function split() {
    const units = wordsOf(cue).match(/[A-Za-z0-9'’]+\s*|\S\s*/gu);
    if (units) edit(segment(now, units));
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
          disabled={!past.length}
          onClick={undo}
          aria-label={tr("撤销打点")}
        >
          <Undo2 />
        </button>
        <button
          disabled={!future.length}
          onClick={() => dispatch({ type: "redo" })}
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
        <div className="window">
          <button aria-label={tr("最小化")} onClick={() => win.minimize()}>
            <Minus />
          </button>
          <button
            aria-label={tr("最大化或还原")}
            onClick={() => win.toggleMaximize()}
          >
            <Square />
          </button>
          <button aria-label={tr("关闭")} onClick={() => win.close()}>
            <X />
          </button>
        </div>
      </header>
      <div className="score-grid grow">
        <section className="column cue-list">
          <div className="line">
            <b className="grow">
              {tr("歌词文本")} · {lines.length}
            </b>
            <button onClick={() => write("")}>{tr("导入文本")}</button>
            <button onClick={insert} aria-label={tr("插入一行")}>
              <Plus />
            </button>
          </div>
          <div className="scroll">
            {lines.map((c, i) => (
              <button
                key={i}
                ref={i === line ? active : null}
                aria-pressed={i === line}
                onClick={() => select(i)}
                onDoubleClick={() => {
                  const ms = c.words[0].start;
                  if (ms != null) seek({ ms });
                }}
              >
                <small>{showTime(c.words[0].start)}</small>
                <span className="grow">
                  <b>{wordsOf(c) || tr("未填写")}</b>
                  {c.translation && <small>{c.translation}</small>}
                </span>
                {c.duet && <small>V2</small>}
              </button>
            ))}
          </div>
          <div className="line offset">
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
        </section>
        <section className="column workbench">
          <div className="scroll inspector">
            {cue ? (
              <>
                <div className="line">
                  <small className="grow">
                    {line + 1} / {lines.length} · {word + 1} /{" "}
                    {cue.words.length}
                  </small>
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
                </div>
                <div className="tokens">
                  {cue.words.map((w, i) => (
                    <button
                      key={i}
                      aria-pressed={i === word}
                      onClick={() => select(line, i)}
                      onDoubleClick={() =>
                        w.start != null && seek({ ms: w.start })
                      }
                    >
                      {w.text || tr("未填写")}
                      <small>{showTime(w.start)}</small>
                    </button>
                  ))}
                </div>
                <div className="line boundaries">
                  <label className="grow">
                    {tr("选中文字")}
                    <input
                      value={token.text}
                      onChange={(e) =>
                        edit(updateWord(now, { text: e.target.value }))
                      }
                    />
                  </label>
                  {(["start", "end"] as const).map((key) => (
                    <label key={key}>
                      {tr(key === "start" ? "开始" : "结束")} · ms
                      <input
                        type="number"
                        step={10}
                        min={0}
                        placeholder="—"
                        value={token[key] ?? ""}
                        onChange={(e) =>
                          edit(
                            updateWord(now, {
                              [key]:
                                e.target.value === ""
                                  ? null
                                  : Math.max(
                                      0,
                                      Math.round(e.target.valueAsNumber),
                                    ),
                            }),
                          )
                        }
                      />
                    </label>
                  ))}
                  <button onClick={split} aria-label={tr("重新分词")}>
                    <Scissors />
                    {tr("分词")}
                  </button>
                  <button
                    disabled={cue.words.length < 2}
                    onClick={() => edit(segment(now, [wordsOf(cue)]))}
                    aria-label={tr("合并为一行")}
                  >
                    <Combine />
                  </button>
                </div>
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
              </>
            ) : (
              <button className="pale" onClick={insert}>
                <Plus />
                {tr("插入一行")}
              </button>
            )}
          </div>
          <div className="line status-strip">
            {error ? (
              <button className="error" onClick={() => report("")}>
                {error}
              </button>
            ) : (
              <small className="grow">
                {tr("空格播放或暂停 · 双击定位 · 方向键微调")}
              </small>
            )}
            {missing !== -1 && (
              <button
                onClick={() =>
                  select(
                    missing,
                    lines[missing].words.findIndex(
                      (w) => !w.text.trim() || w.start == null,
                    ),
                  )
                }
              >
                {tr("下一处未完成")}
              </button>
            )}
          </div>
          <Transport
            track={track}
            cue={cue}
            word={word}
            adjust={(key, ms) => edit(updateWord(now, { [key]: ms }))}
            mark={mark}
            finish={finish}
            undo={undo}
            jump={jump}
          />
        </section>
      </div>
      {exporting && (
        <ConvertLyrics
          score={{ format: tr("制作歌词"), lines }}
          close={() => setExporting(false)}
        />
      )}
      {input !== undefined && (
        <Sheet
          title={tr("导入文本")}
          close={() => {
            write(undefined);
            report("");
          }}
        >
          <p>
            {tr("支持粘贴分行文本或带时间轴的歌词，导入将替换当前工作区。")}
          </p>
          <textarea
            className="timing-text"
            autoFocus
            value={input}
            placeholder={tr("输入或粘贴歌词，每行一句")}
            onChange={(e) => write(e.target.value)}
          />
          {error && <p className="error">{error}</p>}
          <footer>
            <button
              onClick={() =>
                api
                  .pick(false)
                  .then((v) => {
                    if (v != null) write(v);
                  })
                  .catch((e) => report(message(e)))
              }
            >
              {tr("打开文件")}
            </button>
            <div className="grow" />
            <button
              className="primary"
              disabled={busy || !input.trim()}
              onClick={() => read(input)}
            >
              {tr("开始打点")}
            </button>
          </footer>
        </Sheet>
      )}
    </section>
  );
}

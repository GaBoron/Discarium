import { useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "motion/react";
import {
  ArrowRight,
  Check,
  Search,
  Square,
  ChevronLeft,
  ChevronRight,
} from "lucide-react";
import { names, title, type ArtistRules, type Track } from "../model";
import { text as tr, message } from "../shared/locale";
import { Cover, Sheet, Tabs } from "../shared/parts";
import { LibraryCover } from "./LibraryCover";
import { Picker } from "../shared/Picker";
import {
  categories,
  defaults,
  providers,
  createLookup,
  saveResult,
  type Category,
  type ResultRow,
  type Change,
} from "./batchLookup";
import "./batchSearch.css";

function Mark({ on }: { on: boolean }) {
  return (
    <span aria-hidden className={"check" + (on ? " checked" : "")}>
      <Check />
    </span>
  );
}
function Diff({
  track,
  change,
  on,
  toggle,
  order,
}: {
  track: Track;
  change: Change;
  on: boolean;
  toggle: () => void;
  order: number;
}) {
  const { key, value, photo } = change;
  const image = photo || key === "cover";
  const old =
    key === "lyrics" && track.embedded ? tr("内嵌歌词") : track.fields[key];
  return (
    <motion.button
      className="lookup-diff"
      aria-pressed={on}
      onClick={toggle}
      initial={{ opacity: 0, y: 5 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.24, delay: Math.min(order, 5) * 0.035 }}
    >
      <Mark on={on} />
      <span>
        {photo ? photo.name : tr(names[key] || "专辑封面")}
        <small title={tr(change.source)}>{tr(change.source)}</small>
      </span>
      {image ? (
        <>
          {photo && photo.index < 0 ? (
            <small>—</small>
          ) : (
            <LibraryCover track={track} portrait={photo?.index} />
          )}
          <ArrowRight />
          <motion.span
            className="lookup-new"
            initial={{ opacity: 0, scale: 0.88, x: -8 }}
            animate={{ opacity: 1, scale: 1, x: 0 }}
          >
            <Cover artist={!!photo} path={track.path} src={value} />
          </motion.span>
        </>
      ) : (
        <>
          <small title={old}>{old || "—"}</small>
          <ArrowRight />
          <motion.b
            initial={{ opacity: 0, x: -8 }}
            animate={{ opacity: 1, x: 0 }}
            title={value}
          >
            {value}
          </motion.b>
        </>
      )}
    </motion.button>
  );
}

function SearchOptions({
  mode,
  setMode,
  enabled,
  setEnabled,
  sources,
  setSources,
}: {
  mode: number;
  setMode: (mode: number) => void;
  enabled: Category[];
  setEnabled: (enabled: Category[]) => void;
  sources: typeof defaults;
  setSources: (sources: typeof defaults) => void;
}) {
  return (
    <div className="batch-options">
      <Tabs
        labels={[tr("仅补全缺失"), tr("覆盖已有")]}
        active={mode}
        onChange={setMode}
      />
      <div className="line batch-heading">
        <b className="grow">{tr("搜索内容")}</b>
        <button
          onClick={() =>
            setEnabled(
              enabled.length === categories.length ? [] : [...categories],
            )
          }
        >
          {tr(enabled.length === categories.length ? "取消全选" : "全选")}
        </button>
      </div>
      {categories.map((c, i) => {
        const on = enabled.includes(c);
        const choices = ["全部来源", ...providers[c]];
        return (
          <div key={c} className="line batch-option" data-above={i >= 2}>
            <button
              className="grow"
              aria-pressed={on}
              onClick={() =>
                setEnabled(
                  on ? enabled.filter((v) => v !== c) : [...enabled, c],
                )
              }
            >
              <Mark on={on} />
              {tr(c)}
            </button>
            <Picker
              label={tr(c) + " · " + tr("来源")}
              options={choices.map(tr)}
              value={tr(sources[c])}
              onChange={(label) => {
                setSources({
                  ...sources,
                  [c]: choices.find((v) => tr(v) === label)!,
                });
                if (!on) setEnabled([...enabled, c]);
              }}
            />
          </div>
        );
      })}
      {enabled.some((c) => sources[c] === "全部来源") && (
        <p>{tr("全部来源会按列表顺序尝试，找到可用结果后停止。")}</p>
      )}
    </div>
  );
}

type Phase = "setup" | "search" | "review" | "write" | "done";
const pageSize = 24;
export function BatchSearch({
  items,
  artistRules,
  close,
  apply,
}: {
  items: Track[];
  artistRules: ArtistRules;
  close: () => void;
  apply: (tracks: Track[], bytes?: number) => void;
}) {
  const [sources, setSources] = useState(defaults);
  const [enabled, setEnabled] = useState<Category[]>([
    "专辑封面",
    "艺术家图片",
  ]);
  const [mode, setMode] = useState(0);
  const [phase, setPhase] = useState<Phase>("setup");
  const [stage, setStage] = useState("");
  const [partial, preview] = useState<ResultRow>();
  const [current, setCurrent] = useState<Track>();
  const [rows, setRows] = useState<ResultRow[]>([]);
  const [excluded, exclude] = useState(new Set<Change>());
  const [changesOnly, setChangesOnly] = useState(false);
  const [page, show] = useState(0);
  const [saved, setSaved] = useState<{ tracks: Track[]; bytes?: number }>({
    tracks: [],
  });
  const [outcomes, setOutcomes] = useState(new Map<string, string>());
  const [stopping, setStopping] = useState(false);
  const stop = useRef(false);
  const running = phase === "search" || phase === "write";
  const review = phase === "review";
  const setup = phase === "setup";
  const writing = phase === "write" || phase === "done";
  const selected = useMemo(
    () =>
      running && !writing
        ? []
        : rows.filter((row) =>
            row.changes.some((change) => !excluded.has(change)),
          ),
    [rows, excluded, running, writing],
  );
  const total = writing ? selected.length : items.length;
  const count = writing ? outcomes.size : rows.length;
  const listed = useMemo(() => {
    if (review && changesOnly) return rows.filter((row) => row.changes.length);
    if (writing) return selected;
    return rows;
  }, [review, changesOnly, rows, writing, selected]);
  const pages = Math.ceil((setup ? items.length : listed.length) / pageSize);
  const latest = rows.slice(-pageSize).reverse();
  if (partial) latest.unshift(partial);
  const visible =
    phase === "search"
      ? latest
      : listed.slice(page * pageSize, (page + 1) * pageSize);
  function dismiss() {
    if (running) return;
    close();
    if (saved.tracks.length) apply(saved.tracks, saved.bytes);
  }
  async function search() {
    stop.current = false;
    setStopping(false);
    setChangesOnly(false);
    show(0);
    exclude(new Set());
    setRows([]);
    setPhase("search");
    const lookup = createLookup(
      sources,
      enabled,
      mode === 0,
      () => stop.current,
      (label, row) => {
        setStage(label);
        preview(row.matches.length || row.changes.length ? row : undefined);
      },
      undefined,
      artistRules,
    );
    const results: ResultRow[] = [];
    for (const track of items) {
      if (stop.current) break;
      setCurrent(track);
      setStage("正在搜索…");
      const row = await lookup(track);
      preview(undefined);
      if (stop.current) break;
      results.push(row);
      setRows([...results]);
      // Yield even when all lookups were cached or skipped.
      if (results.length % 20 === 0)
        await new Promise((resolve) => setTimeout(resolve, 0));
    }
    setCurrent(undefined);
    setPhase("review");
  }
  async function save() {
    show(0);
    setPhase("write");
    setStage("正在写入");
    const tracks: Track[] = [];
    let bytes: number | undefined;
    const statuses = new Map<string, string>();
    for (const row of selected) {
      setCurrent(row.track);
      try {
        const res = await saveResult({
          ...row,
          changes: row.changes.filter((c) => !excluded.has(c)),
        });
        tracks.push(res.summary);
        bytes = res.bytes;
        statuses.set(
          row.track.path,
          tr("已保存 ") + (res.warning ? message(res.warning) : ""),
        );
      } catch (e) {
        statuses.set(row.track.path, tr("写入失败") + " · " + message(e));
      }
      setOutcomes(new Map(statuses));
    }
    setSaved({ tracks, bytes });
    setCurrent(undefined);
    setPhase("done");
  }
  return (
    <Sheet
      title={tr("批量搜索") + " · " + items.length + tr(" 首")}
      close={dismiss}
    >
      <div className="lookup-batch column">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            className={setup ? "batch-setup" : "column"}
            key={setup ? "setup" : "results"}
            initial={{ opacity: 0, x: setup ? -24 : 24 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: setup ? -24 : 24 }}
            transition={{ duration: 0.18 }}
          >
            {setup ? (
              <SearchOptions
                {...{ mode, setMode, enabled, setEnabled, sources, setSources }}
              />
            ) : (
              <motion.div
                className="lookup-status"
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
              >
                <div className="line">
                  <b className="grow" aria-live="polite">
                    {running
                      ? tr(stage)
                      : review
                        ? tr("待写入") + " " + selected.length + tr(" 首")
                        : tr("已保存 ") + saved.tracks.length + tr(" 首")}
                  </b>
                  <small>
                    {count} / {total}
                  </small>
                </div>
                <div
                  className="lookup-meter"
                  role="progressbar"
                  aria-valuenow={count}
                  aria-valuemax={total}
                >
                  <motion.div
                    key={String(writing)}
                    animate={{ scaleX: count / total }}
                    initial={{ scaleX: 0 }}
                  />
                </div>
                <AnimatePresence mode="popLayout" initial={false}>
                  {current && (
                    <motion.div
                      className="line lookup-current"
                      key={current.path}
                      initial={{ opacity: 0, y: 9 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -9 }}
                      transition={{ duration: 0.17 }}
                    >
                      <LibraryCover track={current} />
                      <div className="grow">
                        <b>{title(current)}</b>
                        <small>
                          {current.fields.artist || tr("未知歌手")} ·{" "}
                          {current.fields.album || current.path}
                        </small>
                      </div>
                      <span className="lookup-pulse" aria-hidden>
                        {[0, 1, 2, 3, 4].map((i) => (
                          <i key={i} />
                        ))}
                      </span>
                    </motion.div>
                  )}
                </AnimatePresence>
                {review && (
                  <div className="line">
                    <p className="grow">
                      {tr("仅写入勾选项，校验成功后清理临时备份。")}
                    </p>
                    <button
                      aria-pressed={changesOnly}
                      onClick={() => {
                        show(0);
                        setChangesOnly(!changesOnly);
                      }}
                    >
                      <Mark on={changesOnly} />
                      {tr("仅看有更改的歌曲")}
                    </button>
                    <button
                      disabled={!selected.length && !excluded.size}
                      onClick={() =>
                        exclude(
                          excluded.size
                            ? new Set()
                            : new Set(rows.flatMap((r) => r.changes)),
                        )
                      }
                    >
                      {tr(excluded.size ? "全选" : "取消全选")}
                    </button>
                  </div>
                )}
              </motion.div>
            )}
            <div className={setup ? "batch-queue column" : "column"}>
              {setup && <b>{tr("待搜索歌曲")}</b>}
              <motion.div
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.2 }}
                className="scroll"
                style={{ overflowAnchor: "none" }}
                key={phase + page + String(changesOnly)}
              >
                {review && stopping && (
                  <p>{tr("已停止搜索，保留已完成的结果。")}</p>
                )}
                {review && changesOnly && !listed.length && (
                  <p>{tr("无需更改")}</p>
                )}
                {setup
                  ? items
                      .slice(page * pageSize, (page + 1) * pageSize)
                      .map((t, i) => (
                        <div className="line lookup-queue" key={t.path}>
                          <small>
                            {String(page * pageSize + i + 1).padStart(2, "0")}
                          </small>
                          <LibraryCover track={t} />
                          <div className="grow">
                            <b>{title(t)}</b>
                            <small>{t.fields.artist || t.path}</small>
                          </div>
                        </div>
                      ))
                  : visible.map(({ track, matches, changes, notes }, i) => (
                      <motion.div
                        key={track.path}
                        className="lookup-result"
                        layout={phase === "search" ? "position" : false}
                        initial={{ opacity: 0, y: 8 }}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{
                          duration: 0.24,
                          delay: running ? 0 : Math.min(i, 5) * 0.035,
                        }}
                      >
                        <div className="line">
                          <LibraryCover track={track} />
                          <div className="grow">
                            <b title={track.path}>
                              {title(track)} ·{" "}
                              {track.fields.artist || tr("未知歌手")}
                            </b>
                            <small title={track.path}>{track.path}</small>
                          </div>
                          {review && !!changes.length && (
                            <button
                              onClick={() => {
                                const next = new Set(excluded);
                                const off = changes.every((c) => next.has(c));
                                changes.forEach((c) =>
                                  off ? next.delete(c) : next.add(c),
                                );
                                exclude(next);
                              }}
                            >
                              {changes.filter((c) => !excluded.has(c)).length} /{" "}
                              {changes.length}
                            </button>
                          )}
                        </div>
                        {matches.map((match) => (
                          <small
                            key={match}
                            className="lookup-match"
                            title={match}
                          >
                            {match}
                          </small>
                        ))}
                        <div inert={!review}>
                          {changes
                            .filter(
                              (change) => !writing || !excluded.has(change),
                            )
                            .map((change, order) => (
                              <Diff
                                key={change.photo?.name + "-" + change.key}
                                track={track}
                                change={change}
                                order={order}
                                on={!excluded.has(change)}
                                toggle={() => {
                                  const next = new Set(excluded);
                                  if (!next.delete(change)) next.add(change);
                                  exclude(next);
                                }}
                              />
                            ))}
                        </div>
                        {notes.map((note, j) => (
                          <p key={j}>{note}</p>
                        ))}
                        {writing && (
                          <p>
                            {outcomes.get(track.path) ??
                              (changes.some((c) => !excluded.has(c))
                                ? tr("待写入")
                                : tr("已跳过"))}
                          </p>
                        )}
                      </motion.div>
                    ))}
              </motion.div>
            </div>
          </motion.div>
        </AnimatePresence>
        <footer>
          <button
            disabled={phase === "write" || (phase === "search" && stopping)}
            onClick={
              phase === "search"
                ? () => {
                    stop.current = true;
                    setStopping(true);
                  }
                : review
                  ? () => {
                      show(0);
                      setPhase("setup");
                    }
                  : dismiss
            }
          >
            {phase === "search" ? (
              <>
                <Square />
                {tr(stopping ? "正在停止…" : "停止搜索")}
              </>
            ) : (
              tr(review ? "返回" : phase === "done" ? "完成" : "取消")
            )}
          </button>
          {!running && pages > 1 && (
            <div className="line">
              <button
                aria-label={tr("上一页")}
                disabled={!page}
                onClick={() => show(page - 1)}
              >
                <ChevronLeft />
              </button>
              <small>
                {page + 1} / {pages}
              </small>
              <button
                aria-label={tr("下一页")}
                disabled={page + 1 >= pages}
                onClick={() => show(page + 1)}
              >
                <ChevronRight />
              </button>
            </div>
          )}
          {setup && (
            <button
              className="primary"
              disabled={!enabled.length}
              onClick={search}
            >
              <Search />
              {tr("开始搜索")}
            </button>
          )}
          {review && (
            <button
              className="primary"
              disabled={!selected.length}
              onClick={save}
            >
              {tr("确认写入")} · {selected.length}
            </button>
          )}
        </footer>
      </div>
    </Sheet>
  );
}

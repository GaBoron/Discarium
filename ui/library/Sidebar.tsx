import { text as tr } from "../shared/locale";
import { useEffect, useState, useMemo, useRef, useLayoutEffect } from "react";
import {
  ListFilter,
  AudioLines,
  PenLine,
  ArrowDown,
  Search,
  ListChecks,
  RefreshCw,
  X,
  Check,
  ChevronLeft,
  ChevronRight,
} from "lucide-react";
import { motion, AnimatePresence, animate, useMotionValue } from "motion/react";
import { Picker } from "../shared/Picker";
import { spring, Tabs } from "../shared/parts";
import {
  title,
  duration,
  filter,
  groupTracks,
  artistPortraits,
  type ArtistRules,
  type LibraryGroup,
  orderKeys,
  sortTracks,
  type OrderKey,
  type Track,
} from "../model";
import { GroupCover, LibraryCover } from "./LibraryCover";
import { ROW_HEIGHT, trackWindow } from "./trackWindow";
export function Sidebar({
  hidden,
  tracks,
  artistRules,
  artistIndexVersion,
  current,
  open,
  scan,
  busy,
  batch,
}: {
  hidden: boolean;
  tracks: Track[];
  artistRules: ArtistRules;
  artistIndexVersion: number;
  current?: Track;
  open: (t: Track, row: HTMLElement) => void;
  scan: () => void;
  busy: boolean;
  batch: (tracks: Track[], action: "batch" | "batch-search" | "gain") => void;
}) {
  const [q, query] = useState("");
  const [tab, setTab] = useState(0);
  const [detail, setDetail] = useState<{ id: string; label: string }>();
  const overview = tab !== 0 && !detail;
  const returnTop = useRef(0);
  const [kind, setKind] = useState(0);
  const [menu, toggle] = useState(false);
  const [multi, select] = useState(false);
  const [marks, mark] = useState<string[]>([]);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const [order, setOrder] = useState<OrderKey>(
    () => orderKeys.find((k) => k === localStorage.getItem("order")) || "title",
  );
  const [reverse, setReverse] = useState(
    () => localStorage.getItem("reverse") === "true",
  );
  const sortLabels = [
    tr("歌曲名"),
    tr("歌手"),
    tr("专辑"),
    tr("文件名"),
    tr("时长"),
    tr("大小"),
  ];
  const locale = document.documentElement.lang;
  const by = tab === 1 ? "artist" : "album";
  const groupLabel = (group: LibraryGroup) =>
    group.name || tr(by === "artist" ? "未知歌手" : "未知专辑");
  const portraits = useMemo(
    () => (tab === 1 ? artistPortraits(tracks, artistRules) : undefined),
    [tracks, tab, artistRules, artistIndexVersion],
  );
  const groups = useMemo(
    () =>
      tab
        ? groupTracks(
            filter(tracks, q, kind),
            by,
            locale,
            portraits,
            artistRules,
          )
        : [],
    [
      tracks,
      q,
      kind,
      tab,
      by,
      locale,
      portraits,
      artistRules,
      artistIndexVersion,
    ],
  );
  const currentGroup = useMemo(
    () => detail && groups.find((g) => g.id === detail.id),
    [detail, groups],
  );
  useEffect(() => {
    if (tab === 1 && detail && !currentGroup) setDetail(undefined);
  }, [tab, detail, currentGroup, artistIndexVersion]);
  const sorted = useMemo(() => {
    if (tab) return [];
    return sortTracks(tracks, order, reverse, locale);
  }, [tracks, order, reverse, locale, tab]);
  const results = useMemo(() => {
    if (!tab) return filter(sorted, q, kind);
    if (!detail) return [];
    return currentGroup
      ? sortTracks(currentGroup.tracks, order, reverse, locale)
      : [];
  }, [sorted, tab, currentGroup, detail, q, kind, order, reverse, locale]);
  const rows = overview ? groups : results;
  // Render the first window immediately when the controls reset scroll position.
  const controlsKey = JSON.stringify([
    tab,
    detail?.id,
    q,
    kind,
    order,
    reverse,
  ]);
  const previousControls = useRef(controlsKey);
  const { start, end, before, after } = trackWindow(
    rows.length,
    previousControls.current === controlsKey ? top : returnTop.current,
    height,
  );
  const visible = rows.slice(start, end);
  const previousResults = useRef<typeof rows>([]);
  const changed = previousResults.current !== rows;
  useLayoutEffect(() => {
    previousResults.current = rows;
  }, [rows]);
  const activeIndex = useMemo(
    () =>
      !multi && current
        ? results.findIndex((t) => t.path === current.path)
        : -1,
    [multi, current?.path, results],
  );
  useLayoutEffect(() => {
    const node = list.current!;
    const resize = () => setHeight(node.clientHeight);
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  const highlightY = useMotionValue(0);
  const prevActiveIndex = useRef(-1);
  useLayoutEffect(() => {
    previousControls.current = controlsKey;
    setTop(returnTop.current);
    list.current?.scrollTo(0, returnTop.current);
    returnTop.current = 0;
  }, [controlsKey]);
  useLayoutEffect(() => {
    const prev = prevActiveIndex.current;
    prevActiveIndex.current = activeIndex;
    if (activeIndex < 0) return;
    const targetY = activeIndex * ROW_HEIGHT;
    if (prev < 0 || matchMedia("(prefers-reduced-motion: reduce)").matches) {
      highlightY.jump(targetY);
      return;
    }
    let startY = highlightY.get();
    const container = list.current;
    if (container) {
      const minY = Math.max(0, container.scrollTop - ROW_HEIGHT);
      const maxY = Math.min(
        container.scrollTop + container.clientHeight,
        Math.max(0, (results.length - 1) * ROW_HEIGHT),
      );
      if (targetY < minY || targetY > maxY) {
        highlightY.jump(targetY);
        return;
      }
      if (startY < minY) startY = minY;
      else if (startY > maxY) startY = maxY;
      if (startY !== highlightY.get()) highlightY.jump(startY);
    }
    if (startY === targetY) return;
    const controls = animate(highlightY, targetY, spring);
    return () => controls.stop();
  }, [activeIndex]);
  const labels = [
    tr("全部歌曲"),
    tr("缺少基础标签"),
    tr("缺少封面"),
    tr("缺少歌词"),
  ];
  const marked = useMemo(() => new Set(marks), [marks]);
  const selected = useMemo(
    () => (marked.size ? tracks.filter((t) => marked.has(t.path)) : []),
    [tracks, marked],
  );
  const allMarked =
    multi && results.length > 0 && results.every((t) => marked.has(t.path));
  function toggleResults() {
    const next = new Set(marked);
    for (const t of results) {
      if (allMarked) next.delete(t.path);
      else next.add(t.path);
    }
    mark([...next]);
  }
  return (
    <aside className="column" inert={hidden}>
      <header data-tauri-drag-region>
        <h2>{tr("我的音乐")}</h2>
        <div className="grow" data-tauri-drag-region />
        <button aria-label={tr("重新扫描")} disabled={busy} onClick={scan}>
          <RefreshCw className={busy ? "spin" : ""} />
        </button>
        <button
          aria-label={tr("批量编辑")}
          disabled={overview}
          aria-pressed={multi}
          onClick={() => {
            select(!multi);
            mark([]);
          }}
        >
          <ListChecks />
        </button>
      </header>
      <Tabs
        labels={[tr("歌曲"), tr("歌手"), tr("专辑")]}
        active={tab}
        disabled={multi}
        onChange={(index) => {
          setTab(index);
          setDetail(undefined);
          toggle(false);
        }}
      />
      <div className="line search">
        <label>
          <Search />
          <input
            placeholder={tr("搜索歌曲、歌手或专辑")}
            value={q}
            onChange={(e) => query(e.target.value)}
          />
          <AnimatePresence>
            {q && (
              <motion.button
                aria-label={tr("清空")}
                initial={{ width: 0, opacity: 0, scale: 0.7 }}
                animate={{ width: 24, opacity: 1, scale: 1 }}
                exit={{ width: 0, opacity: 0, scale: 0.7 }}
                style={{ padding: 0 }}
                onClick={() => query("")}
              >
                <X />
              </motion.button>
            )}
          </AnimatePresence>
        </label>
        <button
          aria-label={tr("筛选")}
          aria-pressed={kind !== 0}
          onClick={() => toggle(!menu)}
        >
          <ListFilter />
        </button>
        <AnimatePresence>
          {menu && (
            <motion.div
              className="menu"
              initial={{ scale: 0.84, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.84, opacity: 0 }}
              style={{ transformOrigin: "calc(100% - 19px) top" }}
              onMouseLeave={() => toggle(false)}
            >
              {labels.map((v, i) => (
                <button
                  key={v}
                  onClick={() => {
                    setKind(i);
                    toggle(false);
                  }}
                >
                  {v}
                  {i === kind && <Check />}
                </button>
              ))}
            </motion.div>
          )}
        </AnimatePresence>
      </div>
      <div className="counter">
        {multi ? (
          tr("已选")
        ) : detail ? (
          <button
            className="group-back"
            disabled={multi}
            title={tr("返回") + " · " + detail.label}
            onClick={() => {
              const index = groups.findIndex((g) => g.id === detail.id);
              returnTop.current = Math.max(0, index * ROW_HEIGHT - height / 2);
              setDetail(undefined);
            }}
          >
            <ChevronLeft />
            {currentGroup?.portrait && <GroupCover group={currentGroup} />}
            <b>{detail.label}</b>
          </button>
        ) : overview && !kind ? (
          tr(tab === 1 ? "歌手列表" : "专辑列表")
        ) : (
          labels[kind]
        )}
        <small>{multi ? selected.length + tr(" 首") : rows.length}</small>
        <AnimatePresence mode="popLayout" initial={false}>
          {!multi && !overview && (
            <motion.div
              key="order"
              className="line order"
              initial={{ opacity: 0, x: 12 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: 12 }}
            >
              <Picker
                compact
                label={tr("歌曲排序")}
                options={sortLabels}
                value={sortLabels[orderKeys.indexOf(order)]}
                onChange={(label) => {
                  const key = orderKeys[sortLabels.indexOf(label)];
                  setOrder(key);
                  localStorage.setItem("order", key);
                }}
              />
              <button
                aria-label={reverse ? tr("降序") : tr("升序")}
                onClick={() => {
                  setReverse(!reverse);
                  localStorage.setItem("reverse", String(!reverse));
                }}
              >
                <ArrowDown
                  style={{ transform: reverse ? "none" : "rotate(180deg)" }}
                />
              </button>
            </motion.div>
          )}
          {multi && (
            <motion.button
              key="all"
              initial={{ x: 16, opacity: 0 }}
              animate={{ x: 0, opacity: 1 }}
              exit={{ x: 16, opacity: 0 }}
              disabled={!results.length}
              onClick={toggleResults}
            >
              {tr(allMarked ? "取消全选" : "全选结果")}
            </motion.button>
          )}
        </AnimatePresence>
      </div>
      <motion.div
        className="scroll tracks"
        data-multi={multi}
        layoutScroll
        ref={list}
        style={{ overflowAnchor: "none" }}
        onScroll={(e) =>
          setTop(
            Math.floor(e.currentTarget.scrollTop / ROW_HEIGHT) * ROW_HEIGHT,
          )
        }
      >
        <AnimatePresence>
          {activeIndex >= 0 && (
            <motion.i
              key="highlight"
              aria-hidden="true"
              className="highlight"
              style={{ y: highlightY }}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ opacity: { duration: 0.14 } }}
            />
          )}
        </AnimatePresence>
        <div aria-hidden style={{ height: before }} />
        <AnimatePresence mode="popLayout" custom={changed}>
          {visible.map((t, i) => (
            <motion.button
              layout="position"
              layoutDependency={start + i}
              key={"tracks" in t ? t.id : t.path}
              initial={changed ? { opacity: 0, x: -14 } : false}
              animate={{ opacity: 1, x: 0 }}
              exit="leave"
              variants={{
                leave: (animateExit: boolean) =>
                  animateExit
                    ? { opacity: 0, x: -18 }
                    : { opacity: 0, transition: { duration: 0 } },
              }}
              transition={{
                opacity: { duration: 0.17, delay: Math.min(i, 9) * 0.016 },
              }}
              className="row"
              aria-pressed={
                "tracks" in t
                  ? undefined
                  : multi
                    ? marked.has(t.path)
                    : current?.path === t.path
              }
              onClick={(event) => {
                if ("tracks" in t) {
                  setDetail({ id: t.id, label: groupLabel(t) });
                  return;
                }
                if (!multi) return open(t, event.currentTarget);
                mark(
                  marked.has(t.path)
                    ? marks.filter((p) => p !== t.path)
                    : [...marks, t.path],
                );
              }}
            >
              {"tracks" in t ? (
                <>
                  <GroupCover group={t} />
                  <span className="grow">
                    <b>{groupLabel(t)}</b>
                    <small>
                      {t.artist && t.artist + " · "}
                      {t.tracks.length === 1
                        ? tr("1 首")
                        : t.tracks.length + tr(" 首")}
                    </small>
                  </span>
                  <ChevronRight />
                </>
              ) : (
                <>
                  <span
                    aria-hidden="true"
                    className={"check " + (marked.has(t.path) ? "checked" : "")}
                  >
                    <Check />
                  </span>
                  <LibraryCover key={t.thumbKey} track={t} />
                  <span className="grow">
                    <b>{title(t)}</b>
                    <small>
                      {t.fields.artist || tr("未知歌手")}
                      {t.fields.album && " · " + t.fields.album}
                    </small>
                  </span>
                  <small>{duration(t.seconds)}</small>
                </>
              )}
            </motion.button>
          ))}
        </AnimatePresence>
        <div aria-hidden style={{ height: after }} />
        <AnimatePresence>
          {!rows.length && (
            <motion.p
              initial={{ x: -14, opacity: 0 }}
              animate={{ x: 0, opacity: 1 }}
              exit={{ x: -14, opacity: 0 }}
            >
              {busy
                ? tr("正在读取音乐文件…")
                : !tracks.length
                  ? tr("还没有可编辑的歌曲")
                  : tr("没有符合条件的歌曲")}
            </motion.p>
          )}
        </AnimatePresence>
      </motion.div>
      <AnimatePresence>
        {multi && (
          <motion.div
            style={{ overflow: "hidden", flexShrink: 0 }}
            initial={{ height: 0 }}
            animate={{ height: "auto" }}
            exit={{ height: 0 }}
          >
            <footer className="batch-actions">
              <button
                aria-label={tr("取消")}
                title={tr("取消")}
                onClick={() => {
                  select(false);
                  mark([]);
                }}
              >
                <X />
              </button>
              <button
                className="pale"
                disabled={!selected.length}
                onClick={() => batch(selected, "batch-search")}
              >
                <Search />
                {tr("批量搜索")}
              </button>
              <button
                className="primary"
                disabled={!selected.length}
                onClick={() => batch(selected, "batch")}
              >
                <PenLine />
                {tr("批量编辑")}
              </button>
              <button
                className="gain-action"
                disabled={!selected.length}
                onClick={() => batch(selected, "gain")}
              >
                <AudioLines />
                ReplayGain
              </button>
            </footer>
          </motion.div>
        )}
      </AnimatePresence>
    </aside>
  );
}

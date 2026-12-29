import { text as tr } from "../shared/locale";
import { useState, useMemo, useRef, useLayoutEffect } from "react";
import {
  ListFilter,
  ArrowDown,
  Search,
  ListChecks,
  RefreshCw,
  X,
  Check,
} from "lucide-react";
import { motion, AnimatePresence, animate, useMotionValue } from "motion/react";
import { Picker } from "../shared/Picker";
import { Cover, spring } from "../shared/parts";
import {
  title,
  duration,
  filter,
  orderKeys,
  sortTracks,
  type OrderKey,
  type Track,
} from "../model";
const ROW_HEIGHT = 70;
export function Sidebar({
  hidden,
  tracks,
  current,
  open,
  scan,
  busy,
  batch,
}: {
  hidden: boolean;
  tracks: Track[];
  current?: Track;
  open: (t: Track, row: HTMLElement) => void;
  scan: () => void;
  busy: boolean;
  batch: (tracks: Track[]) => void;
}) {
  const [q, query] = useState("");
  const [kind, setKind] = useState(0);
  const [menu, toggle] = useState(false);
  const [multi, select] = useState(false);
  const [marks, mark] = useState<string[]>([]);
  const [limit, setLimit] = useState(75);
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
  const results = useMemo(
    () => sortTracks(filter(tracks, q, kind), order, reverse, locale),
    [tracks, q, kind, order, reverse, locale],
  );
  const visible = results.slice(0, limit);
  const activeIndex =
    !multi && current ? visible.findIndex((t) => t.path === current.path) : -1;
  const highlightY = useMotionValue(0);
  const prevActiveIndex = useRef(-1);
  useLayoutEffect(() => {
    setLimit(75);
    list.current?.scrollTo(0, 0);
  }, [q, kind, order, reverse]);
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
        Math.max(0, (visible.length - 1) * ROW_HEIGHT),
      );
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
  const selected = tracks.filter((t) => marks.includes(t.path));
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
          aria-pressed={multi}
          onClick={() => {
            select(!multi);
            mark([]);
          }}
        >
          <ListChecks />
        </button>
      </header>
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
        {labels[kind]}
        <small>{results.length}</small>
        <AnimatePresence mode="popLayout" initial={false}>
          {!multi && (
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
              onClick={() => mark(results.map((t) => t.path))}
            >
              {tr("全选结果")}
            </motion.button>
          )}
        </AnimatePresence>
      </div>
      <motion.div
        className="scroll tracks"
        data-multi={multi}
        layoutScroll
        ref={list}
        onScroll={(e) => {
          const n = e.currentTarget;
          if (
            n.scrollHeight - n.scrollTop - n.clientHeight < 310 &&
            limit < results.length
          )
            setLimit(limit + 75);
        }}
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
        <AnimatePresence mode="popLayout">
          {visible.map((t, i) => (
            <motion.button
              layout="position"
              layoutDependency={i}
              key={t.path}
              initial={{ opacity: 0, x: -14 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -18 }}
              transition={{
                opacity: { duration: 0.17, delay: Math.min(i, 9) * 0.016 },
              }}
              className="row"
              aria-pressed={
                multi ? marks.includes(t.path) : current?.path === t.path
              }
              onClick={(event) => {
                if (!multi) return open(t, event.currentTarget);
                mark(
                  marks.includes(t.path)
                    ? marks.filter((p) => p !== t.path)
                    : [...marks, t.path],
                );
              }}
            >
              <span
                aria-hidden="true"
                className={"check " + (marks.includes(t.path) ? "checked" : "")}
              >
                <Check />
              </span>
              <Cover path={t.path} src={t.cover} coverState={t.coverState} />
              <span className="grow">
                <b>{title(t)}</b>
                <small>
                  {t.fields.artist || tr("未知歌手")}
                  {t.fields.album && " · " + t.fields.album}
                </small>
              </span>
              <small>{duration(t.seconds)}</small>
            </motion.button>
          ))}
        </AnimatePresence>
        <AnimatePresence>
          {!results.length && (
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
            <footer>
              <button
                onClick={() => {
                  select(false);
                  mark([]);
                }}
              >
                {tr("取消")}
              </button>
              <button
                className="primary"
                disabled={!selected.length}
                onClick={() => batch(selected)}
              >
                {tr("编辑 ")}
                {selected.length}
                {tr(" 首")}
              </button>
            </footer>
          </motion.div>
        )}
      </AnimatePresence>
    </aside>
  );
}

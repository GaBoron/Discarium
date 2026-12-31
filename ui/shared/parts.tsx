import { text as tr } from "./locale";
import { motion } from "motion/react";
import { X, Disc3, UserRound } from "lucide-react";
import {
  useLayoutEffect,
  useId,
  useRef,
  useState,
  type Ref,
  type ReactNode,
} from "react";
export const spring = {
  type: "tween",
  duration: 0.26,
  ease: [0.2, 0.76, 0.24, 1],
} as const;

export function Tabs({
  labels,
  active,
  onChange,
  disabled,
  segmented,
  tips,
}: {
  labels: string[];
  active: number;
  onChange: (index: number) => void;
  disabled?: boolean;
  segmented?: string;
  tips?: string[];
}) {
  const id = useId();
  return (
    <nav
      className={segmented ? "segmented" : undefined}
      role={segmented ? "group" : undefined}
      aria-label={segmented}
    >
      {labels.map((label, i) => (
        <button
          key={i}
          data-tip={tips?.[i] || undefined}
          aria-description={tips?.[i] || undefined}
          disabled={disabled}
          aria-pressed={active === i}
          onClick={() => onChange(i)}
        >
          {label}
          {active === i && <motion.i layoutId={id} />}
        </button>
      ))}
    </nav>
  );
}
// Keep the contents mounted so closing a panel preserves its controls.
export function ExpandablePanel({
  open,
  id,
  children,
}: {
  open: boolean;
  id: string;
  children: ReactNode;
}) {
  return (
    <div className="expandable-panel" id={id} inert={!open} data-open={open}>
      <div>{children}</div>
    </div>
  );
}

export function Preference({
  label,
  children,
  detail,
}: {
  label: string;
  children: ReactNode;
  detail?: ReactNode;
}) {
  return (
    <div className="preference">
      <div className="line">
        <b className="grow">{label}</b>
        {children}
      </div>
      {detail}
    </div>
  );
}

export function ActionBar({
  tools,
  children,
}: {
  tools?: ReactNode;
  children: ReactNode;
}) {
  return (
    <footer className="action-bar">
      {tools && <div className="line action-tools">{tools}</div>}
      <div className="line action-commit">{children}</div>
    </footer>
  );
}

// Forward the measured element for AnimatePresence's popLayout mode.
export function TransitionItem({
  ref,
  children,
  className,
  variant = "row",
  position,
}: {
  ref?: Ref<HTMLDivElement>;
  children: ReactNode;
  className?: string;
  variant?: "row" | "panel" | "heading";
  position?: number;
}) {
  const row = variant === "row";
  const offset = variant === "heading" ? 36 : 12;
  return (
    <motion.div
      ref={ref}
      className={className}
      layout={row ? "position" : false}
      layoutDependency={position}
      initial={{ opacity: 0, x: row ? 0 : offset, y: row ? 10 : 0 }}
      animate={{ opacity: 1, x: 0, y: 0 }}
      exit={{ opacity: 0, x: row ? 0 : -offset, y: row ? -10 : 0 }}
      transition={
        variant === "heading" ? spring : { ...spring, duration: 0.18 }
      }
    >
      {children}
    </motion.div>
  );
}

export function Cover({
  artist = false,
  path,
  src,
  fallback,
  coverState,
}: {
  path: string;
  artist?: boolean;
  src?: string;
  fallback?: string;
  coverState?: "none" | "ready" | "unreadable" | "pending";
}) {
  const [failed, setFailed] = useState<string[]>([]);
  const image = [src, fallback].find((url) => url && !failed.includes(url));
  let seed = 0;
  for (const c of path) seed = (seed * 31 + c.charCodeAt(0)) >>> 0;
  const color = [
    "#4172ec",
    "#f6855e",
    "#6c56be",
    "#228988",
    "#d95170",
    "#b48c52",
  ][seed % 6];
  const Placeholder = artist ? UserRound : Disc3;
  const tip = artist
    ? tr("艺术家图片")
    : coverState === "unreadable"
      ? tr("封面无法预览")
      : coverState === "pending"
        ? tr("缩略图暂未生成")
        : tr("没有封面");
  return image ? (
    <img
      className="art"
      key={image === src ? "primary" : "fallback"}
      src={image}
      loading={image.startsWith("https:") ? "lazy" : "eager"}
      referrerPolicy="no-referrer"
      onError={() => setFailed((prev) => [...prev.slice(-1), image])}
      alt={tr(artist ? "艺术家图片" : "专辑封面")}
    />
  ) : (
    <span className="art placeholder" style={{ color }} data-tip={tip}>
      <Placeholder size="61%" strokeWidth={1.35} />
    </span>
  );
}
export function Sheet({
  title,
  children,
  close,
  origin = "right",
}: {
  title: string;
  children: ReactNode;
  close: () => void;
  origin?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  const start =
    origin === "confirm"
      ? { scale: 0.94, y: 8, opacity: 0 }
      : origin === "right"
        ? { x: "100%" }
        : origin === "left"
          ? { x: "-100%" }
          : { y: "100%" };
  return (
    <motion.dialog
      ref={ref}
      initial={{ backgroundColor: "rgba(17,27,53,0)" }}
      animate={{ backgroundColor: "rgba(17,27,53,0.26)" }}
      exit={{ backgroundColor: "rgba(17,27,53,0)" }}
      transition={{ duration: 0.22, ease: "easeOut" }}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <motion.section
        className={"sheet " + origin}
        initial={start}
        animate={{ x: 0, y: 0, scale: 1, opacity: 1 }}
        exit={start}
        transition={spring}
      >
        <header>
          <h2>{title}</h2>
          <button aria-label={tr("关闭")} onClick={close}>
            <X />
          </button>
        </header>
        {children}
      </motion.section>
    </motion.dialog>
  );
}
export function FieldsForm({
  trackPath,
  values,
  change,
  keys,
}: {
  trackPath?: string;
  values: Record<string, string>;
  change: (k: string, v: string) => void;
  keys: Record<string, string>;
}) {
  const form = useRef<HTMLDivElement>(null);
  const previous = useRef<{ path?: string; heights: number[] }>({
    heights: [],
  });
  const running = useRef<Animation[]>([]);
  useLayoutEffect(() => {
    if (!trackPath) return;
    const fields = Array.from(form.current!.querySelectorAll("textarea"));
    const last = previous.current;
    // A rapid second switch should start at the currently visible height.
    const from = running.current.some((a) => a.playState === "running")
      ? fields.map((field) => field.offsetHeight)
      : last.heights;
    running.current.forEach((a) => a.cancel());
    running.current = [];
    const heights = fields.map((field) => field.offsetHeight);
    previous.current = { path: trackPath, heights };
    if (
      last.path === trackPath ||
      matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;
    running.current = fields.flatMap((field, i) => {
      if (!from[i] || from[i] === heights[i]) return [];
      return field.animate(
        [{ height: from[i] + "px" }, { height: heights[i] + "px" }],
        { duration: 260, easing: "cubic-bezier(.2,.76,.24,1)" },
      );
    });
  }, [trackPath, values]);
  return (
    <div ref={form} className="fields">
      {Object.entries(keys)
        .filter(([k]) => k !== "lyrics")
        .map(([k, label]) => (
          <label key={k} className={k === "comment" ? "wide" : ""}>
            {tr(label)}
            {(k === "artist" || k === "albumArtist") && (
              <small className="artist-hint">{tr("多位歌手请分行填写")}</small>
            )}
            <textarea
              rows={k === "comment" ? 3 : 1}
              placeholder={k === "date" ? "YYYY-MM-DD" : tr("未填写")}
              value={values[k] || ""}
              onChange={(e) => change(k, e.target.value)}
            />
          </label>
        ))}
    </div>
  );
}

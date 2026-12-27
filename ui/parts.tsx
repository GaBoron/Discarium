import { text as tr } from "./locale";
import { motion } from "motion/react";
import { X, Disc3 } from "lucide-react";
import { useLayoutEffect, useRef, type ReactNode } from "react";
export const spring = {
  type: "tween",
  duration: 0.26,
  ease: [0.2, 0.76, 0.24, 1],
} as const;
export function Cover({ path, src }: { path: string; src?: string }) {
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
  return src ? (
    <img className="art" src={src} alt={tr("专辑封面")} />
  ) : (
    <span
      className="art placeholder"
      style={{ color }}
      data-tip={tr("没有封面")}
    >
      <Disc3 size="61%" strokeWidth={1.35} />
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
  useLayoutEffect(() => {
    if (!trackPath || matchMedia("(prefers-reduced-motion: reduce)").matches)
      return;
    const animations = Array.from(
      form.current!.querySelectorAll("textarea"),
      (field, i) =>
        field.animate(
          [{ color: "transparent" }, { color: getComputedStyle(field).color }],
          {
            duration: 210,
            delay: Math.min(6, Math.floor(i / 2)) * 16,
            fill: "backwards",
            easing: "ease-out",
          },
        ),
    );
    return () => animations.forEach((animation) => animation.cancel());
  }, [trackPath]);
  return (
    <div ref={form} className="fields">
      {Object.entries(keys)
        .filter(([k]) => k !== "lyrics")
        .map(([k, label]) => (
          <label key={k} className={k === "comment" ? "wide" : ""}>
            {tr(label)}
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

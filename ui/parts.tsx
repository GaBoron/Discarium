import { motion } from "motion/react";
import { X, Disc3 } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
export const spring = {
  type: "spring",
  stiffness: 390,
  damping: 36,
  mass: 0.95,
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
    <img className="art" src={src} alt="专辑封面" />
  ) : (
    <span className="art placeholder" style={{ color }} title="没有封面">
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
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  const start =
    origin === "right"
      ? { x: "100%" }
      : origin === "left"
        ? { x: "-100%" }
        : { y: "100%" };
  return (
    <motion.dialog
      ref={ref}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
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
        animate={{ x: 0, y: 0 }}
        exit={start}
        transition={spring}
      >
        <header>
          <h2>{title}</h2>
          <button aria-label="关闭" onClick={close}>
            <X />
          </button>
        </header>
        {children}
      </motion.section>
    </motion.dialog>
  );
}
export function FieldsForm({
  values,
  change,
  keys,
}: {
  values: Record<string, string>;
  change: (k: string, v: string) => void;
  keys: Record<string, string>;
}) {
  return (
    <div className="fields">
      {Object.entries(keys)
        .filter(([k]) => k !== "lyrics")
        .map(([k, label]) => (
          <motion.label
            layout="position"
            key={k}
            className={k === "comment" ? "wide" : ""}
          >
            {label}
            <textarea
              rows={k === "comment" ? 3 : 1}
              placeholder={k === "date" ? "YYYY-MM-DD" : "未填写"}
              value={values[k] || ""}
              onChange={(e) => change(k, e.target.value)}
            />
          </motion.label>
        ))}
    </div>
  );
}

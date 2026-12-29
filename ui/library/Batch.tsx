import { api } from "../api";
import { text as tr, message } from "../shared/locale";
import { motion, AnimatePresence } from "motion/react";
import { useState } from "react";
import { names, title, type Track, type Fields } from "../model";
import { Sheet, FieldsForm } from "../shared/parts";
export function Batch({
  items,
  close,
  apply,
}: {
  items: Track[];
  close: () => void;
  apply: (updated: Track[], bytes?: number) => void;
}) {
  const [values, set] = useState<Fields>({});
  const [count, progress] = useState(0);
  const [busy, start] = useState(false);
  const [errors, finish] = useState<string[]>();
  const [saved, setSaved] = useState<{ tracks: Track[]; bytes?: number }>({
    tracks: [],
  });
  const changes = Object.fromEntries(
    Object.entries(values).filter(([, v]) => v.trim()),
  );
  const [review, confirm] = useState(false);
  async function save() {
    start(true);
    const issues: string[] = [];
    const updated: Track[] = [];
    let latestBytes: number | undefined;
    let done = 0;
    for (const t of items) {
      try {
        const res = await api.save(t, changes);
        updated.push(res.summary);
        latestBytes = res.bytes;
      } catch (e) {
        issues.push(title(t) + " · " + message(e));
      }
      progress(++done);
    }
    setSaved({ tracks: updated, bytes: latestBytes });
    finish(issues);
    start(false);
  }
  function dismiss() {
    if (busy) return;
    close();
    if (saved.tracks.length) apply(saved.tracks, saved.bytes);
  }
  return (
    <Sheet title={tr("批量编辑 · ") + items.length + tr(" 首")} close={dismiss}>
      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={errors ? "done" : review ? "review" : "form"}
          className="scroll"
          initial={{ x: review ? 30 : -30, opacity: 0 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: review ? 30 : -30, opacity: 0 }}
        >
          {errors ? (
            <>
              <h3>
                {tr("已保存 ")}
                {items.length - errors.length}
                {tr(" 首")}
              </h3>
              {errors.map((v, i) => (
                <p key={i}>{message(v)}</p>
              ))}
            </>
          ) : review ? (
            <>
              <p>
                {tr(
                  "下列字段会覆盖所选歌曲的原值。每首歌只保留写入前的完整备份。",
                )}
              </p>
              {Object.entries(changes).map(([k, v]) => (
                <p key={k}>
                  {tr(names[k])}　<b>{v}</b>
                </p>
              ))}
              <hr />
              {items.map((t) => (
                <p key={t.path}>{t.path}</p>
              ))}
            </>
          ) : (
            <>
              <p>{tr("留空的字段保持原值")}</p>
              <FieldsForm
                keys={names}
                values={values}
                change={(k, v) => set({ ...values, [k]: v })}
              />
            </>
          )}
        </motion.div>
      </AnimatePresence>
      <footer>
        <button
          disabled={busy}
          onClick={review && !errors ? () => confirm(false) : dismiss}
        >
          {errors ? tr("完成") : review ? tr("返回") : tr("取消")}
        </button>
        {!errors && (
          <button
            className="primary"
            disabled={busy || !Object.keys(changes).length}
            onClick={review ? save : () => confirm(true)}
          >
            {busy
              ? count + " / " + items.length
              : review
                ? tr("确认写入")
                : tr("预览更改")}
          </button>
        )}
      </footer>
    </Sheet>
  );
}

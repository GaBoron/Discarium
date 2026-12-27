import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import type { Metadata } from "./lyrics";
import { Sheet } from "./parts";
import { text as tr } from "./locale";

export const defaults = {
  play: "Space",
  mark: "KeyD",
  finish: "KeyF",
  previous: "ArrowLeft",
  next: "ArrowRight",
  up: "ArrowUp",
  down: "ArrowDown",
  loop: "KeyL",
  undo: "Ctrl+KeyZ",
  redo: "Ctrl+KeyY",
};
export type Bindings = typeof defaults;
type Action = keyof Bindings;
const labels: Record<Action, string> = {
  play: "播放或暂停",
  mark: "打点并前进",
  finish: "标记结束",
  previous: "后退",
  next: "前进",
  up: "上一行",
  down: "下一行",
  loop: "循环当前行",
  undo: "撤销打点",
  redo: "重做",
};
const actions = Object.keys(defaults) as Action[];
export function loadKeys(): Bindings {
  try {
    const value = JSON.parse(localStorage.getItem("timingKeys") || "null");
    if (value && actions.every((k) => typeof value[k] === "string"))
      return value;
  } catch {}
  return defaults;
}
export function chord(
  e: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey">,
) {
  return (
    (e.ctrlKey ? "Ctrl+" : "") +
    (e.altKey ? "Alt+" : "") +
    (e.shiftKey ? "Shift+" : "") +
    e.code
  );
}
export const keyName = (key: string) =>
  key.replace(/Key|Digit/g, "").replace("Space", tr("空格"));
const names: Record<string, string> = {
  musicName: "歌曲名",
  artists: "歌手",
  album: "专辑",
  ttmlAuthorGithubLogin: "制作者",
  ncmMusicId: "网易云音乐 ID",
  qqMusicId: "QQ Music ID",
  appleMusicId: "Apple Music ID",
};
export function StudioOptions({
  metadata,
  keys,
  save,
  close,
}: {
  metadata: Metadata;
  keys: Bindings;
  save: (tags: Metadata, bindings: Bindings) => void;
  close: () => void;
}) {
  const [rows, change] = useState<Metadata>(() => [
    ...metadata,
    ...Object.keys(names)
      .filter((k) => !metadata.some(([key]) => key === k))
      .map((k): [string, string] => [k, ""]),
  ]);
  const [bindings, set] = useState(keys);
  const duplicates = new Set(Object.values(bindings)).size !== actions.length;
  return (
    <Sheet title={tr("歌词信息与快捷键")} close={close}>
      <div className="scroll">
        {rows.map(([key, value], i) => (
          <div key={i} className="line boundaries tag-row">
            <input
              aria-label={tr("字段名")}
              value={key}
              onChange={(e) =>
                change(
                  rows.map((r, j) => (i === j ? [e.target.value, value] : r)),
                )
              }
            />
            <input
              aria-label={key}
              placeholder={tr(names[key] || "字段值")}
              value={value}
              onChange={(e) =>
                change(
                  rows.map((r, j) => (i === j ? [key, e.target.value] : r)),
                )
              }
            />
            <button
              aria-label={tr("移除字段")}
              onClick={() => change(rows.filter((_, j) => j !== i))}
            >
              <Trash2 />
            </button>
          </div>
        ))}
        <button onClick={() => change([...rows, ["", ""]])}>
          <Plus />
          {tr("添加字段")}
        </button>
        <h3>{tr("快捷键")}</h3>
        <p>{tr("选中输入框后按新快捷键。")}</p>
        {actions.map((k) => (
          <label key={k} className="line boundaries tag-row">
            <span className="grow">{tr(labels[k])}</span>
            <input
              readOnly
              value={keyName(bindings[k])}
              onKeyDown={(e) => {
                if (
                  e.metaKey ||
                  !/^(Key[A-Z]|Digit\d|Space|Arrow(Left|Right|Up|Down)|Enter|F[1-9])$/.test(
                    e.code,
                  )
                )
                  return;
                e.preventDefault();
                set({ ...bindings, [k]: chord(e) });
              }}
            />
          </label>
        ))}
      </div>
      <footer>
        <button onClick={() => set(defaults)}>{tr("重置快捷键")}</button>
        <div className="grow" />
        {duplicates && <small className="error">{tr("快捷键重复")}</small>}
        <button
          disabled={duplicates || rows.some(([k, v]) => v && !k.trim())}
          className="primary"
          onClick={() =>
            save(
              rows.filter(([k, v]) => k.trim() && v),
              bindings,
            )
          }
        >
          {tr("完成")}
        </button>
      </footer>
    </Sheet>
  );
}

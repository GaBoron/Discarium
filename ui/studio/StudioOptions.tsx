import { useState } from "react";
import { ActionBar, Sheet } from "../shared/parts";
import { text as tr } from "../shared/locale";

const defaults = {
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
export function StudioOptions({
  keys,
  save,
  close,
}: {
  keys: Bindings;
  save: (bindings: Bindings) => void;
  close: () => void;
}) {
  const [bindings, set] = useState(keys);
  const duplicates = new Set(Object.values(bindings)).size !== actions.length;
  return (
    <Sheet title={tr("快捷键")} close={close}>
      <div className="scroll">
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
      <ActionBar
        tools={
          <button onClick={() => set(defaults)}>{tr("重置快捷键")}</button>
        }
      >
        {duplicates && <small className="error">{tr("快捷键重复")}</small>}
        <button
          disabled={duplicates}
          className="primary"
          onClick={() => save(bindings)}
        >
          {tr("完成")}
        </button>
      </ActionBar>
    </Sheet>
  );
}

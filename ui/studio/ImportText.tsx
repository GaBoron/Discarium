import { useState } from "react";
import { api } from "../api";
import { text as tr, message } from "../shared/locale";
import { Sheet } from "../shared/parts";
import { Picker } from "../shared/Picker";
import { annotated, type Layout } from "./score";
import type { Cue } from "../lyrics/lyrics";
const layouts: Record<Layout, string> = {
  single: "原文",
  translation: "原文和翻译",
  roman: "原文和音译",
  both: "原文、翻译和音译",
};
export function ImportText({
  initial,
  close,
  read,
  apply,
  error,
  busy,
}: {
  initial: string;
  close: () => void;
  read: (value: string, split: boolean) => void;
  apply: (lines: Cue[]) => void;
  error: string;
  busy: boolean;
}) {
  const [input, write] = useState(initial);
  const [autoSplit, toggleSplit] = useState(true);
  const [marked, enable] = useState(false);
  const [layout, set] = useState<Layout>("single");
  const [stacked, stack] = useState(false);
  const [beats, markBeats] = useState(false);
  const [swap, reverse] = useState(false);
  const [divider, divide] = useState("\\");
  const [separator, separate] = useState("|");
  const [problem, report] = useState("");
  const types = Object.keys(layouts) as Layout[];
  return (
    <Sheet
      title={tr("导入文本")}
      close={() => {
        if (!busy) close();
      }}
    >
      <p>{tr("支持粘贴分行文本或带时间轴的歌词，导入将替换当前工作区。")}</p>
      <div className="line">
        <button aria-pressed={!marked} onClick={() => enable(false)}>
          {tr("自动识别")}
        </button>
        <button aria-pressed={marked} onClick={() => enable(true)}>
          {tr("带标记的纯文本")}
        </button>
        <div className="grow" />
        {!marked && (
          <button
            aria-pressed={autoSplit}
            onClick={() => toggleSplit(!autoSplit)}
          >
            {tr("自动分词")}
          </button>
        )}
        {marked && (
          <Picker
            label={tr("文本排列")}
            options={types.map((k) => tr(layouts[k]))}
            value={tr(layouts[layout])}
            onChange={(v) => set(types.find((k) => tr(layouts[k]) === v)!)}
          />
        )}
      </div>
      {marked && (
        <>
          <p>{tr("行首 < 表示背景人声，> 表示对唱。")}</p>
          <div className="line boundaries">
            <label className="grow">
              {tr("分词符")}
              <input value={divider} onChange={(e) => divide(e.target.value)} />
            </label>
            <button aria-pressed={beats} onClick={() => markBeats(!beats)}>
              ^ {tr("空拍")}
            </button>
            {layout !== "single" && (
              <>
                {!stacked && (
                  <label className="grow">
                    {tr("分栏符")}
                    <input
                      value={separator}
                      onChange={(e) => separate(e.target.value)}
                    />
                  </label>
                )}
                <button aria-pressed={stacked} onClick={() => stack(!stacked)}>
                  {tr("交错行")}
                </button>
                {layout === "both" && (
                  <button aria-pressed={swap} onClick={() => reverse(!swap)}>
                    {tr("音译在前")}
                  </button>
                )}
              </>
            )}
          </div>
        </>
      )}
      <textarea
        className="timing-text"
        autoFocus
        value={input}
        placeholder={tr("输入或粘贴歌词，每行一句")}
        onChange={(e) => write(e.target.value)}
      />
      {(problem || error) && <p className="error">{problem || error}</p>}
      <footer>
        <button
          onClick={async () => {
            try {
              const value = await api.pick(false);
              if (value !== null) {
                write(value);
                report("");
              }
            } catch (e) {
              report(message(e));
            }
          }}
        >
          {tr("打开文件")}
        </button>
        <div className="grow" />
        <button
          className="primary"
          disabled={
            busy ||
            !input.trim() ||
            (marked && layout !== "single" && !stacked && !separator)
          }
          onClick={() =>
            marked
              ? apply(
                  annotated(
                    input,
                    layout,
                    stacked,
                    separator,
                    divider,
                    swap,
                    beats,
                  ),
                )
              : read(input, autoSplit)
          }
        >
          {tr("开始打点")}
        </button>
      </footer>
    </Sheet>
  );
}

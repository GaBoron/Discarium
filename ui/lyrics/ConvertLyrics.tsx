import { useEffect, useState } from "react";
import { text as tr, message } from "../shared/locale";
import { ActionBar, Sheet } from "../shared/parts";
import { Picker } from "../shared/Picker";
import { LyricCode } from "./LyricCode";
import { api } from "../api";
import { parseLyrics, renderLyrics, formats, type Lyrics } from "./lyrics";

export function ConvertLyrics({
  value = "",
  score,
  apply,
  close,
}: {
  value?: string;
  score?: Lyrics;
  apply?: (s: string) => void;
  close: () => void;
}) {
  const [doc, load] = useState<Lyrics | undefined>(score);
  const [target, select] = useState(score ? "TTML" : "LRC");
  const [preview, setPreview] = useState("");
  const [error, report] = useState("");
  const [saving, save] = useState(false);
  useEffect(() => {
    let active = true;
    if (score) return;
    parseLyrics(value)
      .then((next) => {
        if (!active) return;
        if (!apply)
          select(formats.includes(next.format) ? next.format : "TTML");
        else
          select(
            next.format === "LRC"
              ? "TTML"
              : next.format === "TXT"
                ? "TXT"
                : "LRC",
          );
        load(next);
      })
      .catch((e) => report(message(e)));
    return () => {
      active = false;
    };
  }, [value, score, !!apply]);
  useEffect(() => {
    if (!doc) return;
    let active = true;
    const result =
      target === doc.format
        ? Promise.resolve(value)
        : renderLyrics(doc.lines, target, doc.metadata);
    result
      .then((raw) => {
        if (active) setPreview(raw);
      })
      .catch((e) => {
        if (active) report(message(e));
      });
    return () => {
      active = false;
    };
  }, [doc, target, value]);
  async function output() {
    save(true);
    try {
      if (await api.export(false, preview, target)) close();
    } catch (e) {
      report(message(e));
    } finally {
      save(false);
    }
  }
  return (
    <Sheet
      title={tr(apply ? "格式转换" : "导出歌词")}
      close={() => {
        if (!saving) close();
      }}
    >
      <div className="line">
        <b className="grow">
          {doc?.format ?? "…"} → {target}
        </b>
        <Picker
          label={tr("目标格式")}
          value={target}
          options={formats}
          disabled={!doc || saving}
          onChange={(v) => {
            if (v !== target) {
              report("");
              setPreview("");
              select(v);
            }
          }}
        />
      </div>
      {doc && doc.format !== target && (
        <p>
          {target === "TXT"
            ? tr("纯文本将移除全部时间标记。")
            : ["LRC", "SRT", "WebVTT", "ASS", "SSA"].includes(target)
              ? tr("只保留逐行时间，翻译和音译另起一行。")
              : target === "TTML"
                ? tr("保留逐字时间、翻译、音译和声部。")
                : target === "LYS"
                  ? tr("保留逐字时间和声部，不含翻译和音译。")
                  : tr("只输出主文本和时间，声部、翻译和音译会丢失。")}{" "}
          {!score && tr("转换会移除原格式的附加元数据。")}
          {target !== "TXT" &&
            target !== "LRC" &&
            doc.lines.some((l) => l.words.at(-1)?.end == null) &&
            tr("缺少结束时间时，取下一行起点或延长三秒。")}
        </p>
      )}
      {error && <p className="error">{error}</p>}
      <LyricCode value={preview} />
      <ActionBar
        tools={
          <button
            className={apply ? "" : "primary"}
            disabled={!preview || saving}
            onClick={output}
          >
            {tr("导出")}
          </button>
        }
      >
        {apply && (
          <button
            className="primary"
            disabled={!preview || saving || preview === value}
            onClick={() => apply(preview)}
          >
            {tr("应用到草稿")}
          </button>
        )}
      </ActionBar>
    </Sheet>
  );
}

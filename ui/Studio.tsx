import { text as tr, message } from "./locale";
import { useLayoutEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { ArrowLeft, Check, Minus, Square, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, file, title, type Track } from "./model";
import "./studio.css";

type Bridge = {
  open: (text: string, language: string, dark: boolean) => void;
  audio: (blob: Blob, name: string) => Promise<void>;
  export: () => string;
};
export function Studio({
  track,
  back,
  apply,
}: {
  track: Track;
  back: () => void;
  apply: (text: string) => void;
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [bridge, ready] = useState<Bridge>();
  const [error, report] = useState("");
  const [loading, setLoading] = useState(true);
  const win = getCurrentWindow();
  useLayoutEffect(() => {
    let active = true;
    const timeout = setTimeout(() => report(tr("编辑器加载超时")), 30000);
    async function connect(event: Event) {
      const detail = (event as CustomEvent<{ source: Window; api: Bridge }>)
        .detail;
      if (detail.source !== frame.current?.contentWindow) return;
      window.removeEventListener("discarium-studio", connect);
      clearTimeout(timeout);
      const editor = detail.api;
      ready(editor);
      try {
        editor.open(
          track.fields.lyrics || "",
          document.documentElement.lang || "zh-CN",
          document.documentElement.dataset.theme === "dark",
        );
        const response = await fetch(await api.preview(track.path));
        if (!response.ok) throw Error(response.statusText);
        const blob = await response.blob();
        if (active) await editor.audio(blob, file(track.path));
      } catch (e) {
        if (active) report(tr("加载失败 · ") + message(e));
      } finally {
        if (active) setLoading(false);
      }
    }
    window.addEventListener("discarium-studio", connect);
    return () => {
      active = false;
      clearTimeout(timeout);
      window.removeEventListener("discarium-studio", connect);
    };
  }, [track]);
  function commit() {
    try {
      const value = bridge?.export();
      if (value) apply(value);
      else report(tr("请先添加歌词行"));
    } catch (e) {
      report(message(e));
    }
  }
  return (
    <motion.section
      className="studio column"
      initial={{ x: "100%" }}
      animate={{ x: "0%" }}
      exit={{ x: "100%" }}
    >
      <header data-tauri-drag-region>
        <button onClick={back}>
          <ArrowLeft />
          {tr("返回曲库")}
        </button>
        <b>{title(track)}</b>
        <div className="grow" data-tauri-drag-region />
        {loading && !error && <small>{tr("正在载入音频…")}</small>}
        <button className="primary" disabled={!bridge} onClick={commit}>
          <Check />
          {tr("应用 TTML 到草稿")}
        </button>
        <div className="window">
          <button aria-label={tr("最小化")} onClick={() => win.minimize()}>
            <Minus />
          </button>
          <button
            aria-label={tr("最大化或还原")}
            onClick={() => win.toggleMaximize()}
          >
            <Square />
          </button>
          <button aria-label={tr("关闭")} onClick={() => win.close()}>
            <X />
          </button>
        </div>
      </header>
      {error && (
        <button className="error" onClick={() => report("")}>
          {error}
        </button>
      )}
      <iframe
        ref={frame}
        aria-label="AMLL TTML Tool"
        src="./studio/index.html"
        allow="cross-origin-isolated; autoplay"
      />
    </motion.section>
  );
}

import { useEffect, useState } from "react";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { emitTo } from "@tauri-apps/api/event";
import { text as tr, message } from "./locale";
import type { Track } from "./model";
import { Studio } from "./Studio";
import { LyricTiming } from "./LyricTiming";
import { Sheet } from "./parts";

type Session = { track: Track; line: boolean };
const win = getCurrentWindow();

export async function focusTiming() {
  const editor = await WebviewWindow.getByLabel("studio");
  await editor?.unminimize();
  await editor?.setFocus();
}

export async function openTiming(
  track: Track,
  line: boolean,
  apply: (lyrics: string) => void,
) {
  const session = { track: { ...track, cover: "" }, line };
  const stopReady = await win.listen("timing-ready", () =>
    emitTo("studio", "timing-start", session),
  );
  try {
    const stopApply = await win.listen<string>(
      "timing-apply",
      ({ payload }) => {
        apply(payload);
        void emitTo("studio", "timing-applied");
      },
    );
    try {
      await new Promise<void>((resolve, reject) => {
        const editor = new WebviewWindow("studio", {
          url: "index.html",
          title: tr(line ? "逐行打点" : "制作歌词") + " · Discarium",
          width: line ? 780 : 1320,
          height: 840,
          minWidth: line ? 540 : 900,
          minHeight: 540,
          center: true,
          decorations: line,
          maximized: !line,
        });
        void editor.once("tauri://error", (e) => reject(e.payload));
        void editor.once("tauri://destroyed", () => resolve()).catch(reject);
      });
    } finally {
      stopApply();
    }
  } finally {
    stopReady();
  }
}

export function TimingWindow() {
  const [session, start] = useState<Session>();
  const [confirm, ask] = useState(false);
  const [error, report] = useState("");
  useEffect(() => {
    const hooks = Promise.all([
      win.listen<Session>("timing-start", (e) => start(e.payload)),
      win.listen("timing-applied", () => win.destroy()),
      win.onCloseRequested((e) => {
        e.preventDefault();
        ask(true);
      }),
    ]);
    hooks
      .then(() => emitTo("main", "timing-ready"))
      .catch((e) => report(message(e)));
    return () => {
      void hooks.then((stops) => stops.forEach((stop) => stop()));
    };
  }, []);
  const apply = (value: string) =>
    void emitTo("main", "timing-apply", value).catch((e) => report(message(e)));
  return (
    <>
      {session &&
        (session.line ? (
          <LyricTiming
            track={session.track}
            change={(lyrics) =>
              start({
                ...session,
                track: {
                  ...session.track,
                  fields: { ...session.track.fields, lyrics },
                },
              })
            }
            close={() => apply(session.track.fields.lyrics ?? "")}
          />
        ) : (
          <Studio track={session.track} back={() => ask(true)} apply={apply} />
        ))}
      {error && <p className="toast">{error}</p>}
      {confirm && (
        <Sheet
          origin="confirm"
          title={tr("离开制作页并放弃未应用的编辑？")}
          close={() => ask(false)}
        >
          <footer>
            <button autoFocus onClick={() => ask(false)}>
              {tr("继续编辑")}
            </button>
            <button className="primary" onClick={() => win.destroy()}>
              {tr("放弃修改")}
            </button>
          </footer>
        </Sheet>
      )}
    </>
  );
}

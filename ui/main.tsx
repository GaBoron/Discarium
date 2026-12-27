import { useEffect, useState, useRef } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import {
  LibraryBig,
  AudioWaveform,
  FolderOpen,
  Settings2,
  Minus,
  Square,
  X,
  FolderPlus,
  RotateCw,
  Disc3,
  TriangleAlert,
  Folder,
  AudioLines,
} from "lucide-react";
import { api, diff, mb, file, names, type Library, type Track } from "./model";
import { spring, Sheet } from "./parts";
import { Picker } from "./Picker";
import { Sidebar } from "./Sidebar";
import { Editor } from "./Editor";
import { Lookup } from "./Lookup";
import { Studio } from "./Studio";
import { LyricTiming } from "./LyricTiming";
import { Batch } from "./Batch";
import "./style.css";
import { focusCover } from "./coverMotion";
document.addEventListener("contextmenu", (event) => event.preventDefault());
const win = getCurrentWindow();
document.documentElement.dataset.theme =
  localStorage.getItem("theme") || "light";
function App() {
  const [theme, setTheme] = useState(document.documentElement.dataset.theme);
  const [lib, setLib] = useState<Library>({
    roots: [],
    tracks: [],
    cache: "",
    bytes: 0,
    warnings: [],
  });
  const [track, setTrack] = useState<Track>();
  const [draft, update] = useState<Track>();

  const [panel, show] = useState("");
  const [batch, select] = useState<Track[]>([]);
  const [busy, setBusy] = useState(true);
  const [writing, write] = useState(false);
  const [notice, report] = useState("");
  const [progress, setProgress] = useState<[number, number]>([0, 0]);
  const serial = useRef(0);
  const patch = track && draft ? diff(track, draft) : {};
  const artChanged = track?.cover !== draft?.cover;
  const dirty = Object.keys(patch).length > 0 || artChanged;
  const [question, ask] = useState<string>();
  const answer = useRef<(ok: boolean) => void>(undefined);
  function discard(exiting = false) {
    if (answer.current) return false;
    if (!dirty && panel !== "studio") return true;
    ask(
      !exiting && panel === "studio"
        ? "离开制作页并放弃未应用的编辑？"
        : exiting
          ? "放弃未保存的修改并退出？"
          : "放弃这首歌尚未保存的修改？",
    );
    return new Promise<boolean>((resolve) => {
      answer.current = resolve;
    });
  }
  function respond(ok: boolean) {
    answer.current?.(ok);
    answer.current = undefined;
    ask(undefined);
  }
  const quitting = useRef(false);
  const active = useRef({ dirty, writing, panel, discard });
  active.current = { dirty, writing, panel, discard };
  useEffect(() => {
    const listen = win.listen<[number, number]>("scan-progress", (e) =>
      setProgress(e.payload),
    );
    listen.then(
      () => scan(),
      () => scan(),
    );
    const unlisten = win.onCloseRequested((e) => {
      const v = active.current;
      if (v.writing || v.panel === "batch") return e.preventDefault();
      if (v.dirty || v.panel === "studio") {
        e.preventDefault();
        Promise.resolve(v.discard(true)).then((ok) => {
          if (ok) quitting.current = true;
        });
      }
    });
    return () => {
      listen.then((f) => f());
      unlisten.then((f) => f());
    };
  }, []);
  useEffect(() => {
    if (notice) {
      const timer = setTimeout(() => report(""), 5500);
      return () => clearTimeout(timer);
    }
  }, [notice]);
  function launchStudio() {
    ++serial.current;
    show("studio");
  }
  async function open(t: Track, force = false, row?: HTMLElement) {
    if (
      !force &&
      (busy || writing || t.path === track?.path || !(await discard()))
    )
      return;
    const id = ++serial.current;
    try {
      const next = await api.read(t.path);
      if (id !== serial.current) return;
      focusCover(row);
      setTrack(next);
      update(next);
    } catch (e) {
      if (id === serial.current) report(String(e));
    }
  }
  async function scan(
    add = false,
    remove: string | null = null,
    rebuild = false,
  ) {
    if (writing || !(await discard())) return;
    ++serial.current;
    setProgress([0, 0]);
    setBusy(true);
    try {
      const data = await api.scan(add, remove, rebuild);
      setLib(data);
      const next =
        data.tracks.find((t) => t.path === track?.path) || data.tracks[0];
      if (next) await open(next, true);
      else {
        setTrack(undefined);
        update(undefined);
      }
    } catch (e) {
      report(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function save() {
    if (!draft || !track || writing) return;
    write(true);
    ++serial.current;
    try {
      const next = await api.save(
        track,
        patch,
        artChanged ? draft.cover : undefined,
      );
      setTrack(next);
      update(next);
      show("");
      report("标签已保存，原文件已备份");
      setLib(await api.scan());
    } catch (e) {
      show("");
      report(String(e));
    } finally {
      write(false);
    }
  }
  return (
    <MotionConfig transition={spring} reducedMotion="user">
      <motion.main initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
        <div className="rail" inert={panel === "studio"} data-tauri-drag-region>
          <div className="logo" title="Discarium">
            <Disc3 />
          </div>
          <button
            title="我的音乐"
            aria-pressed={!["folders", "settings"].includes(panel)}
            onClick={() => show("")}
          >
            <LibraryBig />
          </button>
          <button
            title="制作歌词"
            disabled={!draft || busy || writing}
            onClick={launchStudio}
          >
            <AudioWaveform />
          </button>
          <button title="音乐文件夹" onClick={() => show("folders")}>
            <FolderOpen />
          </button>
          <div className="grow" data-tauri-drag-region />
          <button title="设置" onClick={() => show("settings")}>
            <Settings2 />
          </button>
        </div>
        <Sidebar
          hidden={panel === "studio"}
          tracks={lib.tracks}
          current={track}
          busy={busy}
          open={(t, row) => open(t, false, row)}
          scan={() => scan()}
          batch={async (items) => {
            if (!busy && !writing && (await discard())) {
              update(track);
              ++serial.current;
              select(items);
              show("batch");
            }
          }}
        />
        <article className="column" inert={panel === "studio"}>
          <header data-tauri-drag-region>
            <AudioLines />
            <b>Discarium</b>
            <div className="grow" data-tauri-drag-region />
            {busy && progress[1] > 0 && <small>{progress.join(" / ")}</small>}
            {!!lib.warnings.length && (
              <button title="查看扫描提示" onClick={() => show("folders")}>
                <TriangleAlert />
                {lib.warnings.length}
              </button>
            )}
            <div className="window">
              <button title="最小化" onClick={() => win.minimize()}>
                <Minus />
              </button>
              <button title="最大化或还原" onClick={() => win.toggleMaximize()}>
                <Square />
              </button>
              <button title="关闭" onClick={() => win.close()}>
                <X />
              </button>
            </div>
          </header>
          {draft ? (
            <div className="column" inert={busy || writing}>
              <Editor
                draft={draft}

                update={(t) => {
                  ++serial.current;
                  update((current) => (current?.path === t.path ? t : current));
                }}
                report={report}
                dirty={dirty}
                save={() => {
                  ++serial.current;
                  show("save");
                }}
                undo={() => update(track)}
                studio={launchStudio}
                makeLyrics={() => {
                  ++serial.current;
                  show("timing");
                }}
                lookup={(lyrics) => {
                  ++serial.current;
                  show(lyrics ? "lyrics" : "lookup");
                }}
              />
            </div>
          ) : (
            <motion.div
              className="empty"
              initial={{ scale: 0.89, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
            >
              <div className="record">
                <Disc3 className={busy ? "spin" : ""} />
              </div>
              <h2>{busy ? "正在扫描音乐" : "把音乐带到这里"}</h2>
              <p>
                {busy
                  ? progress[1]
                    ? "已处理 " + progress.join(" / ") + " 首"
                    : "正在读取曲目标签与封面"
                  : "添加存放音乐的文件夹，开始整理标签和封面。"}
              </p>
              <button
                className="primary"
                disabled={busy}
                onClick={() => scan(true)}
              >
                <FolderPlus />
                添加文件夹
              </button>
            </motion.div>
          )}
        </article>
        <AnimatePresence>
          {panel === "folders" && (
            <Sheet
              key={panel}
              title="音乐文件夹"
              origin="left"
              close={() => show("")}
            >
              <div className="scroll">
                <p>自动扫描子文件夹。移除文件夹只会更新曲库，不会删除音乐。</p>
                {lib.roots.map((p) => (
                  <motion.div layout key={p} className="folder">
                    <Folder />
                    <div className="grow">
                      <b>{file(p) || p}</b>
                      <p>{p}</p>
                    </div>
                    <button
                      title="移出曲库"
                      disabled={busy}
                      onClick={() => scan(false, p)}
                    >
                      <X />
                    </button>
                  </motion.div>
                ))}
                {!!lib.warnings.length && <h3>扫描提示</h3>}
                {lib.warnings.map((v, i) => (
                  <p key={i}>{v}</p>
                ))}
              </div>
              <footer>
                <button disabled={busy} onClick={() => scan()}>
                  <RotateCw className={busy ? "spin" : ""} />
                  重新扫描
                </button>
                <button
                  className="primary"
                  disabled={busy}
                  onClick={() => scan(true)}
                >
                  <FolderPlus />
                  添加文件夹
                </button>
              </footer>
            </Sheet>
          )}
          {panel === "settings" && (
            <Sheet
              key={panel}
              title="设置"
              origin="left"
              close={() => show("")}
            >
              <div className="scroll">
                <div className="line preference">
                  <b>外观</b>
                  <Picker
                    label="外观"
                    value={theme === "dark" ? "深色" : "浅色"}
                    options={["浅色", "深色"]}
                    onChange={(v) => {
                      const mode = v === "深色" ? "dark" : "light";
                      setTheme(mode);
                      document.documentElement.dataset.theme = mode;
                      localStorage.setItem("theme", mode);
                    }}
                  />
                </div>
                <h3>曲库缓存 · {mb(lib.bytes)}</h3>
                <p>{lib.cache}</p>
                <p>
                  扫描时自动移除失效记录，仅保留最多 64 MB 的索引和封面缩略图。
                </p>
                <button
                  className="pale"
                  disabled={busy}
                  onClick={() => scan(false, null, true)}
                >
                  <RotateCw className={busy ? "spin" : ""} />
                  重建缓存
                </button>
                <h3>写入与备份</h3>
                <p>
                  每次写入前，会在歌曲旁保留以 .discarium.bak
                  结尾的原文件。备份不参与缓存清理。需要恢复时，复制备份并改回原音频扩展名。
                </p>
                <h3>过渡动画</h3>
                <p>自动遵循 Windows 的动画效果设置。</p>
              </div>
            </Sheet>
          )}
          {(panel === "lookup" || panel === "lyrics") && draft && (
            <Lookup
              lyrics={panel === "lyrics"}
              key={panel}
              draft={draft}
              apply={update}
              close={() => show("")}
            />
          )}
          {panel === "studio" && draft && (
            <Studio
              key="studio"
              track={draft}
              back={async () => {
                if (await discard()) show("");
              }}
              apply={(lyrics) => {
                update({ ...draft, fields: { ...draft.fields, lyrics } });
                show("");
              }}
            />
          )}
          {panel === "timing" && draft && (
            <LyricTiming
              key={panel}
              track={draft}
              change={(lyrics) =>
                update({ ...draft, fields: { ...draft.fields, lyrics } })
              }
              close={() => show("")}
            />
          )}
          {panel === "batch" && (
            <Batch
              key={panel}
              items={batch}
              close={() => show("")}
              refresh={() => scan()}
            />
          )}
          {panel === "save" && draft && (
            <Sheet
              key={panel}
              title="确认保存标签"
              origin="bottom"
              close={() => {
                if (!writing) show("");
              }}
            >
              <div className="scroll">
                <p>{draft.path}</p>
                {Object.entries(patch).map(([k, v]) => (
                  <div className="change" key={k}>
                    <small>{names[k]}</small>
                    <b>{v || "清空"}</b>
                  </div>
                ))}
                {artChanged && <p>{draft.cover ? "更新封面" : "移除封面"}</p>}
                <p>原文件将备份在同一目录，文件名以 .discarium.bak 结尾。</p>
              </div>
              <footer>
                <button disabled={writing} onClick={() => show("")}>
                  取消
                </button>
                <button disabled={writing} className="primary" onClick={save}>
                  {writing ? "正在保存…" : "确认写入"}
                </button>
              </footer>
            </Sheet>
          )}
        </AnimatePresence>
        <AnimatePresence
          onExitComplete={() => {
            if (quitting.current) void win.destroy();
          }}
        >
          {question && (
            <Sheet
              key="discard"
              title={question}
              origin="confirm"
              close={() => respond(false)}
            >
              <footer>
                <button autoFocus onClick={() => respond(false)}>
                  继续编辑
                </button>
                <button className="primary" onClick={() => respond(true)}>
                  放弃修改
                </button>
              </footer>
            </Sheet>
          )}
          {notice && (
            <motion.button
              className="toast"
              initial={{ y: 40, opacity: 0 }}
              animate={{ y: 0, opacity: 1 }}
              exit={{ y: 40, opacity: 0 }}
              onClick={() => report("")}
            >
              {notice}
            </motion.button>
          )}
        </AnimatePresence>
      </motion.main>
    </MotionConfig>
  );
}
createRoot(document.getElementById("root")!).render(<App />);

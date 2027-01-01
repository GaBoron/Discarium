import { api } from "./api";
import { ArtistRulesPreference } from "./settings/ArtistRulesPreference";
import { BackupPreference } from "./settings/BackupPreference";
import { WindowControls } from "./shared/WindowControls";
import { text as tr, message } from "./shared/locale";
import { useEffect, useState, useRef } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import {
  LibraryBig,
  AudioWaveform,
  FolderOpen,
  Settings2,
  X,
  FolderPlus,
  RotateCw,
  Disc3,
  TriangleAlert,
  Folder,
  AudioLines,
} from "lucide-react";
import {
  diff,
  file,
  groupTracks,
  loadArtistRules,
  mergeTracks,
  syncOpenedTrack,
  refreshDraft,
  saveArtistRules,
  names,
  type ArtistRules,
  type Library,
  type Track,
} from "./model";
import { UpdatePreference } from "./settings/UpdatePreference";
import { spring, Sheet, Preference } from "./shared/parts";
import { Picker } from "./shared/Picker";
import { Sidebar } from "./library/Sidebar";
import { ConvertLyrics } from "./lyrics/ConvertLyrics";
import { Editor } from "./library/Editor";
import { Lookup } from "./lookup/Lookup";
import { Studio } from "./studio/Studio";
import { BatchSearch } from "./library/BatchSearch";
import { Batch } from "./library/Batch";
import { ReplayGain } from "./library/ReplayGain";
import "./style.css";
import "./shared/tips";
import { focusCover } from "./library/coverMotion";
document.addEventListener("contextmenu", (event) => event.preventDefault());
const win = getCurrentWindow();
document.documentElement.lang =
  localStorage.getItem("locale") === "en-US" ? "en-US" : "zh-CN";
document.documentElement.dataset.theme =
  localStorage.getItem("theme") || "light";
function App() {
  const [locale, setLocale] = useState(document.documentElement.lang);
  const [theme, setTheme] = useState(document.documentElement.dataset.theme);
  const [artistRules, setArtistRules] = useState<ArtistRules>(() =>
    loadArtistRules(),
  );
  const [artistIndexVersion, setArtistIndexVersion] = useState(0);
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
  const [opening, setOpening] = useState<{ id: number; track: Track }>();
  const refreshed = useRef<string | undefined>(undefined);
  const patch = track && draft ? diff(track, draft) : {};
  const artChanged =
    track?.cover !== draft?.cover ||
    (track?.coverState === "unreadable" && draft?.coverState === "none");
  const dirty =
    Object.keys(patch).length > 0 || artChanged || !!draft?.photoEdits?.length;
  const [question, ask] = useState<string>();
  const answer = useRef<(ok: boolean) => void>(undefined);
  function discard(exiting = false) {
    if (answer.current) return false;
    if (panel === "studio") {
      ask(
        tr(
          exiting
            ? "放弃打轴和未保存的标签修改并退出？"
            : "离开制作页并放弃未应用的编辑？",
        ),
      );
      return new Promise<boolean>((resolve) => {
        answer.current = resolve;
      });
    }
    if (!dirty) return true;
    ask(
      exiting
        ? tr("放弃未保存的修改并退出？")
        : tr("放弃这首歌尚未保存的修改？"),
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
  const active = useRef({
    dirty,
    writing,
    panel,
    discard,
    draft,
    opening,
    busy,
  });
  active.current = { dirty, writing, panel, discard, draft, opening, busy };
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
      if (
        v.writing ||
        v.panel === "batch" ||
        v.panel === "batch-search" ||
        v.panel === "gain"
      )
        return e.preventDefault();
      if (v.panel === "studio" || v.dirty) {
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
    if (!draft || busy || writing || panel) return;
    ++serial.current;
    show("studio");
  }
  async function navigate(destination: string) {
    if (panel !== "studio" || (await discard())) show(destination);
  }
  function installOpenedTrack(next: Track, edited = next) {
    setTrack(next);
    update(edited);
    setLib((prev) => {
      const tracks = syncOpenedTrack(prev.tracks, next);
      return tracks === prev.tracks ? prev : { ...prev, tracks };
    });
  }
  async function refreshChanged() {
    if (!track || !draft || opening) return;
    const id = ++serial.current;
    try {
      const next = await api.read(track.path);
      if (serial.current !== id) return;
      const edited = dirty ? refreshDraft(track, draft, next) : next;
      if (!edited) {
        report(tr("文件已变化，草稿已保留。重新选择歌曲可载入最新版本。"));
        return;
      }
      refreshed.current = next.path + next.stamp;
      installOpenedTrack(next, edited);
      if (dirty) report(tr("已重新载入，草稿已保留，请核对后保存。"));
    } catch (e) {
      if (serial.current === id) report(message(e));
    }
  }
  async function open(t: Track, force = false, row?: HTMLElement) {
    if (
      !force &&
      (busy || writing || opening?.track.path === t.path || !(await discard()))
    )
      return;
    const id = ++serial.current;
    setOpening({ id, track: t });
    try {
      const next = await api.read(t.path);
      if (id !== serial.current) return;
      if (track?.path !== next.path) focusCover(row);
      refreshed.current = undefined;
      installOpenedTrack(next);
    } catch (e) {
      if (id === serial.current) report(message(e));
    } finally {
      setOpening((current) => (current?.id === id ? undefined : current));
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
      report(message(e));
    } finally {
      setBusy(false);
    }
  }
  async function save() {
    if (!draft || !track || writing) return;
    write(true);
    ++serial.current;
    try {
      const result = await api.save(
        track,
        patch,
        artChanged ? draft.cover : undefined,
        draft.photoEdits,
      );
      setTrack(result.track);
      update(result.track);
      setLib((prev) => ({
        ...prev,
        tracks: mergeTracks(prev.tracks, [result.summary]),
        bytes: result.bytes,
      }));
      show("");
      const base = tr("标签已保存");
      report(result.warning ? `${base} · ${message(result.warning)}` : base);
    } catch (e) {
      if (String(e) === "文件已在其他地方修改，请重新扫描") {
        await refreshChanged();
      } else report(message(e));
      show("");
    } finally {
      write(false);
    }
  }
  async function applyBatch(updated: Track[], bytes?: number) {
    if (!updated.length) return;
    setLib((prev) => ({
      ...prev,
      tracks: mergeTracks(prev.tracks, updated),
      bytes: bytes ?? prev.bytes,
    }));
    const currentHit = track && updated.find((t) => t.path === track.path);
    if (currentHit) await open(currentHit, true);
  }
  function updateArtistRules(next: ArtistRules) {
    const saved = saveArtistRules(next);
    setArtistRules(saved);
    setArtistIndexVersion((v) => v + 1);
  }
  function rebuildArtistIndex() {
    setArtistIndexVersion((v) => v + 1);
    const count = groupTracks(
      lib.tracks,
      "artist",
      locale,
      undefined,
      artistRules,
    ).filter((g) => g.name).length;
    report(tr("已重建艺术家索引 · ") + count + tr(" 位歌手"));
  }
  return (
    <MotionConfig transition={spring} reducedMotion="user">
      <motion.main
        className={panel === "studio" ? "making" : ""}
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
      >
        <div className="rail" data-tauri-drag-region>
          <div className="logo" data-tip="Discarium">
            <Disc3 />
          </div>
          <button
            aria-label={tr("我的音乐")}
            aria-pressed={!["folders", "settings", "studio"].includes(panel)}
            onClick={() => navigate("")}
          >
            <LibraryBig />
          </button>
          <button
            aria-label={tr("制作歌词")}
            disabled={!draft || busy || writing}
            aria-pressed={panel === "studio"}
            onClick={launchStudio}
          >
            <AudioWaveform />
          </button>
          <button
            aria-label={tr("音乐文件夹")}
            onClick={() => navigate("folders")}
          >
            <FolderOpen />
          </button>
          <div className="grow" data-tauri-drag-region />
          <button aria-label={tr("设置")} onClick={() => navigate("settings")}>
            <Settings2 />
          </button>
        </div>
        <Sidebar
          hidden={panel === "studio"}
          tracks={lib.tracks}
          artistRules={artistRules}
          artistIndexVersion={artistIndexVersion}
          current={opening?.track ?? track}
          busy={busy}
          open={(t, row) => open(t, false, row)}
          scan={() => scan()}
          batch={async (items, action) => {
            if (!busy && !writing && (await discard())) {
              update(track);
              ++serial.current;
              select(items);
              show(action);
            }
          }}
        />
        <article className="column" inert={panel === "studio"}>
          <header data-tauri-drag-region>
            <AudioLines />
            <b>Discarium</b>
            <div className="grow" data-tauri-drag-region />
            <AnimatePresence>
              {busy && progress[1] > 0 && (
                <motion.small
                  key="progress"
                  initial={{ opacity: 0, x: 10 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: 10 }}
                >
                  {progress.join(" / ")}
                </motion.small>
              )}
              {!!lib.warnings.length && (
                <motion.button
                  key="warnings"
                  initial={{ opacity: 0, x: 10 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: 10 }}
                  aria-label={tr("查看扫描提示")}
                  onClick={() => show("folders")}
                >
                  <TriangleAlert />
                  {lib.warnings.length}
                </motion.button>
              )}
            </AnimatePresence>
            <WindowControls />
          </header>
          <AnimatePresence mode="wait" initial={false}>
            {draft ? (
              <motion.div
                key="editor"
                className="column"
                inert={busy || writing || !!opening}
                initial={{ x: "-100%" }}
                animate={{ x: "0%" }}
                exit={{ x: "-100%" }}
              >
                <Editor
                  draft={draft}
                  artistRules={artistRules}
                  stale={() => {
                    if (busy || writing || panel || opening) return;
                    if (refreshed.current === draft.path + draft.stamp) {
                      report(tr("读取时文件已变化"));
                      return;
                    }
                    void refreshChanged();
                  }}
                  update={(t) => {
                    const latest = active.current;
                    if (
                      latest.opening ||
                      latest.writing ||
                      latest.busy ||
                      latest.draft !== draft
                    )
                      return;
                    ++serial.current;
                    update((current) => (current === draft ? t : current));
                  }}
                  report={report}
                  dirty={dirty}
                  save={() => {
                    ++serial.current;
                    show("save");
                  }}
                  undo={() => update(track)}
                  studio={launchStudio}
                  gain={async () => {
                    if (!track || !(await discard())) return;
                    update(track);
                    ++serial.current;
                    select([track]);
                    show("gain");
                  }}
                  convert={() => {
                    ++serial.current;
                    show("convert");
                  }}
                  lookup={(target) => {
                    ++serial.current;
                    show(target);
                  }}
                />
              </motion.div>
            ) : (
              <motion.div
                key="empty"
                exit={{ scale: 0.9, opacity: 0 }}
                className="empty"
                initial={{ scale: 0.89, opacity: 0 }}
                animate={{ scale: 1, opacity: 1 }}
              >
                <div className="record">
                  <Disc3 className={busy ? "spin" : ""} />
                </div>
                <h2>{busy ? tr("正在扫描音乐") : tr("把音乐带到这里")}</h2>
                <p>
                  {busy
                    ? progress[1]
                      ? tr("已处理 ") + progress.join(" / ") + tr(" 首")
                      : tr("正在读取曲目标签与封面")
                    : tr("添加存放音乐的文件夹，开始整理标签和封面。")}
                </p>
                <button
                  className="primary"
                  disabled={busy}
                  onClick={() => scan(true)}
                >
                  <FolderPlus />
                  {tr("添加文件夹")}
                </button>
              </motion.div>
            )}
          </AnimatePresence>
        </article>
        <AnimatePresence>
          {panel === "folders" && (
            <Sheet
              key={panel}
              title={tr("音乐文件夹")}
              origin="left"
              close={() => show("")}
            >
              <div className="scroll">
                <p>
                  {tr(
                    "自动扫描子文件夹。移除文件夹只会更新曲库，不会删除音乐。",
                  )}
                </p>
                {lib.roots.map((p) => (
                  <motion.div layout key={p} className="folder">
                    <Folder />
                    <div className="grow">
                      <b>{file(p) || p}</b>
                      <p>{p}</p>
                    </div>
                    <button
                      aria-label={tr("移出曲库")}
                      disabled={busy}
                      onClick={() => scan(false, p)}
                    >
                      <X />
                    </button>
                  </motion.div>
                ))}
                <button
                  className="pale"
                  disabled={busy}
                  onClick={() => scan(false, null, true)}
                >
                  <RotateCw className={busy ? "spin" : ""} />
                  {tr("重建缓存")}
                </button>
                {!!lib.warnings.length && <h3>{tr("扫描提示")}</h3>}
                {lib.warnings.map((v, i) => (
                  <p key={i}>{message(v)}</p>
                ))}
              </div>
              <footer>
                <button disabled={busy} onClick={() => scan()}>
                  <RotateCw className={busy ? "spin" : ""} />
                  {tr("重新扫描")}
                </button>
                <button
                  className="primary"
                  disabled={busy}
                  onClick={() => scan(true)}
                >
                  <FolderPlus />
                  {tr("添加文件夹")}
                </button>
              </footer>
            </Sheet>
          )}
          {panel === "settings" && (
            <Sheet
              key={panel}
              title={tr("设置")}
              origin="left"
              close={() => show("")}
            >
              <div
                className="scroll settings-scroll"
                onCopy={(e) => {
                  if (
                    !(e.target instanceof HTMLInputElement) &&
                    !(e.target instanceof HTMLTextAreaElement)
                  )
                    e.preventDefault();
                }}
              >
                <Preference label={tr("外观")}>
                  <Picker
                    label={tr("外观")}
                    value={theme === "dark" ? tr("深色") : tr("浅色")}
                    options={[tr("浅色"), tr("深色")]}
                    onChange={(v) => {
                      const mode = v === tr("深色") ? "dark" : "light";
                      setTheme(mode);
                      document.documentElement.dataset.theme = mode;
                      localStorage.setItem("theme", mode);
                    }}
                  />
                </Preference>
                <Preference label={tr("语言")}>
                  <Picker
                    label={tr("语言")}
                    options={["简体中文", "English"]}
                    value={locale === "en-US" ? "English" : "简体中文"}
                    onChange={(label) => {
                      const language = label === "English" ? "en-US" : "zh-CN";
                      document.documentElement.lang = language;
                      localStorage.setItem("locale", language);
                      setLocale(language);
                    }}
                  />
                </Preference>
                <ArtistRulesPreference
                  rules={artistRules}
                  onChange={updateArtistRules}
                  onRebuild={rebuildArtistIndex}
                />
                <BackupPreference />
                <UpdatePreference />
              </div>
            </Sheet>
          )}
          {(panel === "lookup" || panel === "lyrics" || panel === "cover") &&
            draft && (
              <Lookup
                lyrics={panel === "lyrics"}
                coverOnly={panel === "cover"}
                key={panel}
                draft={draft}
                apply={update}
                close={() => show("")}
              />
            )}
          {panel === "convert" && draft && (
            <ConvertLyrics
              key="convert"
              value={draft.fields.lyrics}
              close={() => show("")}
              apply={(lyrics) => {
                update({ ...draft, fields: { ...draft.fields, lyrics } });
                show("");
              }}
            />
          )}
          {panel === "studio" && draft && (
            <Studio
              key={draft.path}
              track={draft}
              back={() => navigate("")}
              apply={(lyrics) => {
                update({ ...draft, fields: { ...draft.fields, lyrics } });
                show("");
              }}
            />
          )}
          {panel === "batch-search" && (
            <BatchSearch
              key={panel}
              items={batch}
              artistRules={artistRules}
              close={() => show("")}
              apply={applyBatch}
            />
          )}
          {panel === "gain" && (
            <ReplayGain
              key={panel}
              items={batch}
              close={() => show("")}
              apply={applyBatch}
            />
          )}
          {panel === "batch" && (
            <Batch
              key={panel}
              items={batch}
              close={() => show("")}
              apply={applyBatch}
            />
          )}
          {panel === "save" && draft && (
            <Sheet
              key={panel}
              title={tr("确认保存标签")}
              origin="bottom"
              close={() => {
                if (!writing) show("");
              }}
            >
              <div className="scroll">
                <p>{draft.path}</p>
                {Object.entries(patch).map(([k, v]) => (
                  <div className="change" key={k}>
                    <small>{tr(names[k])}</small>
                    <b>{v || tr("清空")}</b>
                  </div>
                ))}
                {artChanged && (
                  <p>{draft.cover ? tr("更新封面") : tr("移除封面")}</p>
                )}
                {draft.photoEdits?.map((edit, i) => (
                  <p key={i}>
                    {edit.data ? tr("更新艺术家图片") : tr("移除艺术家图片")} ·{" "}
                    {edit.description || tr("未命名")}
                  </p>
                ))}
                <p>{tr("写入校验成功后清理临时备份。")}</p>
              </div>
              <footer>
                <button disabled={writing} onClick={() => show("")}>
                  {tr("取消")}
                </button>
                <button
                  disabled={writing}
                  className="primary"
                  onClick={() => save()}
                >
                  {writing ? tr("正在保存…") : tr("确认写入")}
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
                  {tr("继续编辑")}
                </button>
                <button className="primary" onClick={() => respond(true)}>
                  {tr("放弃修改")}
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

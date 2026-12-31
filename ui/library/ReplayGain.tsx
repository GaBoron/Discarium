import { Channel, invoke } from "@tauri-apps/api/core";
import { useMemo, useState } from "react";
import { api } from "../api";
import {
  GainTrack,
  GainOptions,
  LoudnessControl,
  minTarget,
  maxTarget,
  reference,
} from "./GainControls";
import { title, type Fields, type Track } from "../model";
import { text as tr, message } from "../shared/locale";
import { Sheet, TransitionItem } from "../shared/parts";
import "./replayGain.css";

type Row = {
  current: Fields;
  loudness: number | null;
  peak: number | null;
  error: string | null;
};
type Analysis = { rows: Row[]; album: [number, number] | null };
const pageSize = 30;

function albumKey({ fields }: Track) {
  const album = fields.album?.trim();
  return (
    album &&
    JSON.stringify([
      album,
      fields.albumArtist?.trim() || fields.artist?.trim() || "",
    ]).toLowerCase()
  );
}

function patchFor(row: Row, album: Analysis["album"], target: number): Fields {
  if (row.loudness === null || row.peak === null) return {};
  function gain(loudness: number) {
    const value = target - loudness;
    return (value >= 0 ? "+" : "") + value.toFixed(2) + " dB";
  }
  return {
    trackGain: gain(row.loudness),
    trackPeak: row.peak.toFixed(6),
    ...(album && { albumGain: gain(album[0]), albumPeak: album[1].toFixed(6) }),
  };
}

export function ReplayGain({
  items,
  close,
  apply,
}: {
  items: Track[];
  close: () => void;
  apply: (updated: Track[], bytes?: number) => void;
}) {
  const [target, setTarget] = useState(String(reference));
  const [album, setAlbum] = useState(false);
  const [skip, setSkip] = useState(false);
  const [truePeak, setTruePeak] = useState(false);
  const [analysis, setAnalysis] = useState<Analysis>();
  const [busy, setBusy] = useState<"scan" | "save">();
  const [done, progress] = useState(0);
  const [page, setPage] = useState(0);
  const [error, fail] = useState("");
  const [saved, finish] = useState<{
    tracks: Track[];
    bytes?: number;
    notices: string[];
  }>();
  const sameAlbum = useMemo(() => {
    const key = albumKey(items[0]);
    return items.length > 1 && !!key && items.every((t) => albumKey(t) === key);
  }, [items]);
  const valid = Number(target) >= minTarget && Number(target) <= maxTarget;
  const incomplete = album && analysis && !analysis.album;
  const failures = useMemo(
    () => analysis?.rows.filter((row) => row.error).length ?? 0,
    [analysis],
  );
  const changes = useMemo(() => {
    const pending = new Map<Track, Fields>();
    if (analysis && valid && !incomplete) {
      analysis.rows.forEach((row, i) => {
        const patch = patchFor(row, analysis.album, Number(target));
        if (Object.entries(patch).some(([k, v]) => row.current[k] !== v))
          pending.set(items[i], patch);
      });
    }
    return pending;
  }, [analysis, items, valid, incomplete, target]);
  const offset = page * pageSize;

  async function analyze() {
    setBusy("scan");
    setPage(0);
    progress(0);
    fail("");
    const channel = new Channel<number>();
    channel.onmessage = progress;
    try {
      setAnalysis(
        await invoke<Analysis>("analyze_gain", {
          sources: items.map(({ path, stamp }) => ({ path, stamp })),
          truePeak,
          album,
          skip: skip && !album,
          progress: channel,
        }),
      );
    } catch (e) {
      fail(message(e));
    } finally {
      setBusy(undefined);
    }
  }
  async function save() {
    setBusy("save");
    progress(0);
    const tracks: Track[] = [];
    const notices: string[] = [];
    analysis?.rows.forEach((row, i) => {
      if (row.error) notices.push(title(items[i]) + " · " + message(row.error));
    });
    let bytes: number | undefined;
    for (const [track, patch] of changes) {
      try {
        const result = await api.save(track, patch);
        tracks.push(result.summary);
        bytes = result.bytes;
        if (result.warning)
          notices.push(title(track) + " · " + message(result.warning));
      } catch (e) {
        notices.push(title(track) + " · " + message(e));
      }
      progress((n) => n + 1);
    }
    finish({ tracks, bytes, notices });
    setBusy(undefined);
  }
  function dismiss() {
    if (busy === "scan") {
      void invoke("cancel_gain").catch((e) => fail(message(e)));
      return;
    }
    if (busy) return;
    close();
    if (saved) apply(saved.tracks, saved.bytes);
  }
  return (
    <Sheet
      origin="confirm"
      title={
        items.length === 1
          ? "ReplayGain"
          : "ReplayGain · " + items.length + tr(" 首")
      }
      close={dismiss}
    >
      <div
        className="scroll gain"
        key={saved ? "done" : analysis ? "preview" + page : "setup" + page}
      >
        {saved ? (
          <TransitionItem variant="panel">
            <h3>
              {tr("已保存 ")}
              {saved.tracks.length}
              {tr(" 首")}
            </h3>
            {saved.notices.map((notice, i) => (
              <p key={i}>{notice}</p>
            ))}
          </TransitionItem>
        ) : (
          <>
            {!analysis && items.length === 1 && <GainTrack track={items[0]} />}
            <LoudnessControl
              value={target}
              change={setTarget}
              valid={valid}
              disabled={!!busy}
            />
            {!analysis ? (
              <>
                <GainOptions
                  truePeak={truePeak}
                  setTruePeak={setTruePeak}
                  album={album}
                  setAlbum={setAlbum}
                  sameAlbum={sameAlbum}
                  skip={skip}
                  setSkip={setSkip}
                  disabled={!!busy}
                />
                {items.length > 1 && (
                  <div className="gain-list">
                    {items.slice(offset, offset + pageSize).map((track) => (
                      <GainTrack key={track.path} track={track} />
                    ))}
                  </div>
                )}
              </>
            ) : (
              <TransitionItem variant="panel">
                {analysis.album && (
                  <p>
                    {tr("专辑响度")} {analysis.album[0].toFixed(2)} LUFS
                  </p>
                )}
                {failures > 0 && !album && (
                  <p className="gain-error">
                    {tr("分析失败")} · {failures}
                  </p>
                )}
                {incomplete && (
                  <p className="gain-error">
                    {tr("有曲目分析失败，无法写入专辑结果。")}
                  </p>
                )}
                {analysis.rows
                  .slice(offset, offset + pageSize)
                  .map((row, i) => {
                    const track = items[offset + i];
                    const patch = changes.get(track) ?? {};
                    return (
                      <section key={track.path}>
                        <GainTrack track={track} loudness={row.loudness} />
                        {row.error ? (
                          <p className="gain-error">{message(row.error)}</p>
                        ) : (
                          row.loudness === null && <p>{tr("已跳过")}</p>
                        )}
                        {(Object.keys(row.current).length > 0 ||
                          changes.has(track)) && (
                          <table>
                            <thead>
                              <tr>
                                <th>{tr("标签")}</th>
                                <th>{tr("现有值")}</th>
                                <th>{tr("写入值")}</th>
                              </tr>
                            </thead>
                            <tbody>
                              {Object.entries({
                                trackGain: "曲目增益",
                                trackPeak: truePeak ? "真实峰值" : "采样峰值",
                                albumGain: "专辑增益",
                                albumPeak: "专辑峰值",
                                reference: "参考响度",
                              }).map(
                                ([name, label]) =>
                                  (row.current[name] || patch[name]) && (
                                    <tr key={name}>
                                      <th>{tr(label)}</th>
                                      <td>{row.current[name] || "—"}</td>
                                      <td>{patch[name] || tr("保持原值")}</td>
                                    </tr>
                                  ),
                              )}
                            </tbody>
                          </table>
                        )}
                      </section>
                    );
                  })}
              </TransitionItem>
            )}
            {error && (
              <p role="alert" className="gain-error">
                {error}
              </p>
            )}
          </>
        )}
      </div>
      {!saved && items.length > pageSize && (
        <div className="line gain-pages">
          <button disabled={!page} onClick={() => setPage(page - 1)}>
            {tr("上一页")}
          </button>
          {page + 1} / {Math.ceil(items.length / pageSize)}
          <button
            disabled={offset + pageSize >= items.length}
            onClick={() => setPage(page + 1)}
          >
            {tr("下一页")}
          </button>
        </div>
      )}
      <footer>
        <button
          className={analysis && !saved ? "gain-cancel" : undefined}
          disabled={busy === "save"}
          onClick={dismiss}
        >
          {tr(saved ? "完成" : "取消")}
        </button>
        {analysis && !saved && (
          <button disabled={!!busy} onClick={() => setAnalysis(undefined)}>
            {tr("返回")}
          </button>
        )}
        {!saved && (
          <button
            className="primary"
            disabled={!!busy || !valid || (!!analysis && !changes.size)}
            onClick={analysis ? save : analyze}
          >
            {busy
              ? done + " / " + (analysis ? changes.size : items.length)
              : analysis
                ? tr("确认写入") + " (" + changes.size + ")"
                : tr("开始分析")}
          </button>
        )}
      </footer>
    </Sheet>
  );
}

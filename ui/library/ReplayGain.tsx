import { Channel, invoke } from "@tauri-apps/api/core";
import { useMemo, useState } from "react";
import { api } from "../api";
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
  const [target, setTarget] = useState("-18");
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
    return items.length > 1 && key && items.every((t) => albumKey(t) === key);
  }, [items]);
  const valid = Number(target) >= -30 && Number(target) <= -5;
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
      if (row.error) notices.push(items[i].path + " · " + message(row.error));
    });
    let bytes: number | undefined;
    for (const [track, patch] of changes) {
      try {
        const result = await api.save(track, patch);
        tracks.push(result.summary);
        bytes = result.bytes;
        if (result.warning)
          notices.push(track.path + " · " + message(result.warning));
      } catch (e) {
        notices.push(track.path + " · " + message(e));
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
    <Sheet title={"ReplayGain · " + items.length + tr(" 首")} close={dismiss}>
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
            <label className="line">
              {tr("目标响度")}
              <input
                type="number"
                min="-30"
                max="-5"
                step="0.1"
                value={target}
                disabled={!!busy}
                aria-invalid={!valid}
                aria-describedby="gain-range"
                onChange={(e) => setTarget(e.target.value)}
              />{" "}
              LUFS
              <span id="gain-range" className={valid ? "" : "gain-error"}>
                −30 … −5
              </span>
            </label>
            <p>{tr("参考响度")} −18 LUFS</p>
            {!analysis ? (
              <fieldset disabled={!!busy}>
                <label className="line">
                  <input
                    type="checkbox"
                    checked={truePeak}
                    onChange={(e) => setTruePeak(e.target.checked)}
                  />
                  {tr("使用真实峰值")}
                </label>
                <p>
                  {tr(
                    "采样峰值取最大样本幅度，真实峰值还会估算采样点之间的峰值。",
                  )}
                </p>
                {items.length > 1 && (
                  <>
                    <label className="line">
                      <input
                        type="checkbox"
                        disabled={!sameAlbum}
                        checked={album}
                        onChange={(e) => setAlbum(e.target.checked)}
                      />
                      {tr("计算专辑增益")}
                    </label>
                    <p>
                      {sameAlbum
                        ? tr("仅用所选曲目计算，请选齐整张专辑。")
                        : tr("请选择同一专辑和专辑歌手的曲目。")}
                    </p>
                  </>
                )}
                <label className="line">
                  <input
                    type="checkbox"
                    checked={skip && !album}
                    disabled={album}
                    onChange={(e) => setSkip(e.target.checked)}
                  />
                  {tr("跳过已有有效曲目增益和峰值的歌曲")}
                </label>
                <p>
                  {album
                    ? tr("专辑分析会重新测量全部所选曲目。")
                    : tr("跳过时不检查原目标响度和峰值类型。")}
                </p>
                {items.slice(offset, offset + pageSize).map((t) => (
                  <p key={t.path}>{t.path}</p>
                ))}
              </fieldset>
            ) : (
              <TransitionItem variant="panel">
                <p>
                  {tr(truePeak ? "真实峰值" : "采样峰值")} ·{" "}
                  {tr("仅写入标签，不重新编码音频。")}
                </p>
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
                        <h3>
                          {title(track)}{" "}
                          {row.loudness !== null && (
                            <span>{row.loudness.toFixed(2)} LUFS</span>
                          )}
                        </h3>
                        <p>{track.path}</p>
                        {row.error ? (
                          <p className="gain-error">{message(row.error)}</p>
                        ) : (
                          row.loudness === null && <p>{tr("已跳过")}</p>
                        )}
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
                              trackPeak: "曲目峰值",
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
        <div className="line">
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
        <button disabled={busy === "save"} onClick={dismiss}>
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

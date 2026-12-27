import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { AnimatePresence } from "motion/react";
import { message, text as tr } from "./locale";
import { Preference, TransitionItem } from "./parts";

type Status = {
  folder: string;
  bytes: number;
  pending: number;
  current: { source: string; saved: number; copy: { path: string } } | null;
};

export function BackupPreference({
  path,
  stamp,
  disabled,
  restore,
}: {
  path?: string;
  stamp?: string;
  disabled: boolean;
  restore: (backup: string) => void;
}) {
  const [status, setStatus] = useState<Status>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [review, setReview] = useState(false);
  const request = useRef(0);
  async function load(action: string) {
    const id = ++request.current;
    setBusy(true);
    setReview(false);
    setError("");
    try {
      const next = await invoke<Status>("backup_status", {
        path: path ?? null,
        action,
      });
      if (id === request.current) setStatus(next);
    } catch (e) {
      if (id === request.current) setError(message(e));
    } finally {
      if (id === request.current) setBusy(false);
    }
  }
  useEffect(() => {
    void load("read");
  }, [path, stamp]);
  const version = status?.current;
  return (
    <Preference
      label={tr("写入与备份")}
      detail={
        <div className="feedback" role="status">
          {error && <div className="error">{error}</div>}
          {status && (
            <>
              <div>{status.folder}</div>
              <div>
                {tr("已登记备份")} · {(status.bytes / 1048576).toFixed(2)} MiB
              </div>
              {status.pending > 0 && (
                <div className="error">
                  {tr("有未完成的事务，请检查磁盘连接并重新扫描。")}
                </div>
              )}
              <p>
                {tr("每首歌保留写入前的完整文件。更改位置只影响后续写入。")}
              </p>
              <div className="line">
                <button disabled={busy} onClick={() => load("choose")}>
                  {tr("选择父目录")}
                </button>
                <button disabled={busy} onClick={() => load("default")}>
                  {tr("使用默认目录")}
                </button>
              </div>
              {version && version.source === path && (
                <>
                  <p>
                    {tr("当前歌曲")} ·{" "}
                    {new Date(version.saved * 1000).toLocaleString(
                      document.documentElement.lang,
                    )}
                    <br />
                    {version.source}
                  </p>
                  <AnimatePresence mode="wait" initial={false}>
                    {review ? (
                      <TransitionItem variant="panel" key="confirm">
                        <div>{version.copy.path}</div>
                        <p>
                          {tr("用此备份替换上方歌曲？当前文件将成为新的备份。")}
                        </p>
                        <div className="line">
                          <button onClick={() => setReview(false)}>
                            {tr("取消")}
                          </button>
                          <button
                            className="primary"
                            disabled={disabled || busy}
                            onClick={() => restore(version.copy.path)}
                          >
                            {tr("确认恢复")}
                          </button>
                        </div>
                      </TransitionItem>
                    ) : (
                      <TransitionItem variant="panel" key="restore">
                        <button
                          disabled={disabled || busy}
                          onClick={() => setReview(true)}
                        >
                          {tr("恢复上一个版本")}
                        </button>
                        {disabled && <div>{tr("请先完成当前编辑。")}</div>}
                      </TransitionItem>
                    )}
                  </AnimatePresence>
                </>
              )}
              {path && !version && <p>{tr("当前歌曲暂无备份")}</p>}
            </>
          )}
        </div>
      }
    >
      <button disabled={busy} onClick={() => load("read")}>
        {tr("刷新")}
      </button>
    </Preference>
  );
}

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { message, text as tr } from "../shared/locale";
import { mb } from "../model";
import { Preference } from "../shared/parts";

type Status = {
  folder: string;
  bytes: number;
  pending: number;
};

export function BackupPreference() {
  const [status, setStatus] = useState<Status>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  async function load(action: "read" | "choose" | "default") {
    const id = ++request.current;
    setBusy(true);
    setError("");
    try {
      const next = await invoke<Status>("backup_status", {
        path: null,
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
  }, []);
  return (
    <Preference
      label={tr("写入与备份")}
      detail={
        (error || status) && (
          <div className="feedback" role="status">
            {error && <div className="error">{error}</div>}
            <div>{tr("写入校验成功后清理临时备份。")}</div>
            {status?.folder && <div>{status.folder}</div>}
            {status && status.bytes > 0 && (
              <div>
                {tr("已登记备份")} ·{" "}
                {status.bytes >= 2 ** 30
                  ? (status.bytes / 2 ** 30).toFixed(2) + " GB"
                  : mb(status.bytes)}
              </div>
            )}
            {status && status.pending > 0 && (
              <div className="error">
                {tr("有未完成的事务，请检查磁盘连接并重新扫描。")}
              </div>
            )}
          </div>
        )
      }
    >
      <div className="line">
        <button className="pale" disabled={busy} onClick={() => load("choose")}>
          {tr("选择")}
        </button>
        <button disabled={busy} onClick={() => load("default")}>
          {tr("恢复默认")}
        </button>
      </div>
    </Preference>
  );
}

import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence } from "motion/react";
import { Download, ExternalLink, RefreshCw } from "lucide-react";
import { message, text as tr } from "../shared/locale";
import { Preference, TransitionItem } from "../shared/parts";

type Update =
  | { status: "current" | "unpublished" }
  | { status: "available"; tag: string; asset: boolean };

export function UpdatePreference() {
  const [version, setVersion] = useState("");
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState<Update>();
  const [error, setError] = useState("");
  const latest = result?.status === "available" ? result : undefined;
  useEffect(() => {
    void getVersion()
      .then(setVersion)
      .catch(() => setVersion("—"));
  }, []);

  async function check() {
    setChecking(true);
    setResult(undefined);
    setError("");
    try {
      setResult(await invoke<Update>("check_update"));
    } catch (e) {
      setError(String(e));
    } finally {
      setChecking(false);
    }
  }

  async function open(download: boolean) {
    setError("");
    try {
      await invoke("open_release", { tag: latest?.tag ?? null, download });
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <Preference
      label={tr("当前版本") + " · " + version}
      detail={
        <div role="status">
          <AnimatePresence mode="wait">
            {(result || error) && (
              <TransitionItem
                className="feedback"
                key={result?.status ?? "failure"}
                variant="panel"
              >
                {result?.status === "current" && tr("已是最新版本")}
                {result?.status === "unpublished" && tr("GitHub 暂无正式版本")}
                {latest && (
                  <>
                    <b>
                      {tr("发现新版本")} {latest.tag}
                    </b>
                    {!latest.asset && (
                      <div>{tr("未确认对应的安装包，请查看发布页。")}</div>
                    )}
                  </>
                )}
                {error && <div className="error">{message(error)}</div>}
                {(latest || error) && (
                  <div className="line">
                    {latest?.asset && (
                      <button className="primary" onClick={() => open(true)}>
                        <Download />
                        {tr("下载更新")}
                      </button>
                    )}
                    <button onClick={() => open(false)}>
                      <ExternalLink />
                      {tr("查看发布页")}
                    </button>
                  </div>
                )}
              </TransitionItem>
            )}
          </AnimatePresence>
        </div>
      }
    >
      <button className="pale" disabled={checking} onClick={check}>
        <RefreshCw className={checking ? "spin" : ""} />
        {tr(checking ? "正在检查…" : "检查更新")}
      </button>
    </Preference>
  );
}

import { useEffect, useState } from "react";
import { Copy, Minus, Square, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { text as tr } from "./locale";

const win = getCurrentWindow();

export function WindowControls() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    let revision = 0;
    async function refresh() {
      const current = ++revision;
      const value = await win.isMaximized();
      if (current === revision) setMaximized(value);
    }
    const unsubscribe = win.onResized(refresh);
    void unsubscribe.then(refresh);
    return () => {
      void unsubscribe.then((stop) => stop());
    };
  }, []);
  return (
    <div className="window">
      <button aria-label={tr("最小化")} onClick={() => win.minimize()}>
        <Minus />
      </button>
      <button
        aria-label={tr(maximized ? "还原窗口" : "最大化")}
        onClick={() => win.toggleMaximize()}
      >
        {maximized ? <Copy /> : <Square />}
      </button>
      <button aria-label={tr("关闭")} onClick={() => win.close()}>
        <X />
      </button>
    </div>
  );
}

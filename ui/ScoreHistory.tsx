import { useState } from "react";
import { Trash2, Save } from "lucide-react";
import type { Score } from "./score";
import { wordsOf } from "./score";
import { text as tr } from "./locale";
import { Sheet } from "./parts";

type Snapshot = { date: number; path: string; score: Score };
const storage = "studioSnapshots.v1";
function read(): Snapshot[] {
  const json = localStorage.getItem(storage);
  return json ? JSON.parse(json) : [];
}
export function ScoreHistory({
  path,
  score,
  close,
  restore,
}: {
  path: string;
  score: Score;
  close: () => void;
  restore: (s: Score) => void;
}) {
  const [rows, set] = useState(read);
  const [error, report] = useState(false);
  function save(next: Snapshot[]) {
    try {
      localStorage.setItem(storage, JSON.stringify(next));
      set(next);
      report(false);
    } catch {
      report(true);
    }
  }
  return (
    <Sheet title={tr("打轴历史")} close={close}>
      <p>{tr("快照保存在本机，最多保留最近 12 份。")}</p>
      <div className="scroll">
        {rows
          .filter((row) => row.path === path)
          .map((row) => (
            <div className="line change" key={row.date}>
              <div className="grow">
                <small>
                  {new Date(row.date).toLocaleString()} ·{" "}
                  {row.score.lines.length}
                </small>
                <b>{wordsOf(row.score.lines[0])}</b>
              </div>
              <button onClick={() => restore(row.score)}>
                {tr("恢复快照")}
              </button>
              <button
                aria-label={tr("删除快照")}
                onClick={() => save(rows.filter((item) => item !== row))}
              >
                <Trash2 />
              </button>
            </div>
          ))}
      </div>
      {error && <p className="error">{tr("快照空间不足")}</p>}
      <footer>
        <button
          className="primary"
          disabled={!score.lines.length}
          onClick={() =>
            save([{ date: Date.now(), path, score }, ...rows.slice(0, 11)])
          }
        >
          <Save />
          {tr("保存快照")}
        </button>
      </footer>
    </Sheet>
  );
}

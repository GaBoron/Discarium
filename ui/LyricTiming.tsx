import { text as tr, message } from "./locale";
import { useEffect, useMemo, useRef, useState } from "react";
import { Pause, Play, Undo2, Timer } from "lucide-react";
import { api, title, type Track } from "./model";
import { clock, lyricRows, markLine } from "./lrc";
import { Sheet } from "./parts";

export function LyricTiming({
  track,
  change,
  close,
}: {
  track: Track;
  change: (text: string) => void;
  close: () => void;
}) {
  const audio = useRef<HTMLAudioElement>(null);
  const current = useRef<HTMLButtonElement>(null);
  const text = track.fields.lyrics || "";
  const rows = useMemo(() => lyricRows(text), [text]);
  const [editing, edit] = useState(!rows.length);
  const [cursor, select] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [position, seek] = useState(0);
  const [length, setLength] = useState(track.seconds);
  const [error, report] = useState("");
  const history = useRef<{ index: number; line: string; cursor: number }[]>([]);
  const [undoCount, setUndoCount] = useState(0);

  useEffect(() => {
    const player = audio.current!;
    let active = true;
    api
      .preview(track.path)
      .then((url) => {
        if (active) player.src = url;
      })
      .catch((e) => {
        if (active) report(message(e));
      });
    return () => {
      active = false;
      player.pause();
      player.removeAttribute("src");
      player.load();
    };
  }, [track.path]);
  useEffect(() => {
    current.current?.scrollIntoView({ block: "nearest" });
  }, [cursor, editing]);

  function stamp() {
    const row = rows[cursor];
    if (!row) return;
    const time = error ? position : audio.current!.currentTime;
    history.current.push({
      index: row.index,
      line: row.time + row.words,
      cursor,
    });
    setUndoCount(history.current.length);
    change(markLine(text, row.index, time));
    select(cursor + 1);
  }
  function undo() {
    const previous = history.current.pop();
    if (!previous) return;
    const lines = text.split(/\r?\n/);
    lines[previous.index] = previous.line;
    change(lines.join(text.includes("\r\n") ? "\r\n" : "\n"));
    select(previous.cursor);
    setUndoCount(history.current.length);
  }
  function done() {
    audio.current?.pause();
    close();
  }
  function failed() {
    report(tr("无法播放此格式，可拖动进度条手动打点。"));
  }
  return (
    <Sheet title={tr("制作歌词")} close={done}>
      <b>{title(track)}</b>
      <audio
        ref={audio}
        preload="metadata"
        onTimeUpdate={(e) => seek(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => {
          if (Number.isFinite(e.currentTarget.duration))
            setLength(e.currentTarget.duration);
        }}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onError={failed}
      />
      <div className="line transport">
        <button
          className="pale"
          aria-label={playing ? tr("暂停") : tr("播放")}
          disabled={!!error}
          onClick={() => {
            const player = audio.current!;
            if (playing) player.pause();
            else if (player.src) player.play().catch(failed);
          }}
        >
          {playing ? <Pause /> : <Play />}
        </button>
        <small>{clock(position)}</small>
        <input
          type="range"
          aria-label={tr("播放位置")}
          min={0}
          max={length}
          step={0.01}
          value={position}
          onChange={(e) => {
            const time = e.target.valueAsNumber;
            seek(time);
            if (!error) audio.current!.currentTime = time;
          }}
        />
        <small>{clock(length)}</small>
      </div>
      {error && <p className="error">{error}</p>}
      <div className="line">
        <small className="grow">
          {editing
            ? tr("每行一句，修改自动保留在草稿中")
            : cursor === rows.length
              ? tr("已到末行，可选中任意行重新打点")
              : tr("选中一行，按下打点后自动前进")}
        </small>
        <button
          disabled={editing && !rows.length}
          onClick={() => {
            edit(!editing);
            select(0);
          }}
        >
          {editing ? tr("开始打点") : tr("编辑文本")}
        </button>
      </div>
      {editing ? (
        <textarea
          className="timing-text"
          aria-label={tr("歌词文本")}
          placeholder={tr("输入或粘贴歌词，每行一句")}
          value={text}
          onChange={(e) => {
            history.current = [];
            setUndoCount(0);
            change(e.target.value);
          }}
        />
      ) : (
        <div className="scroll cues">
          {rows.map(({ time, words, index }, i) => (
            <button
              key={index}
              ref={cursor === i ? current : null}
              aria-pressed={cursor === i}
              onClick={() => select(i)}
            >
              <small>{time || "—"}</small>
              <span>{words}</span>
            </button>
          ))}
        </div>
      )}
      <footer>
        <button onClick={done}>{tr("完成")}</button>
        <div className="grow" />
        <button disabled={editing || !undoCount} onClick={undo}>
          <Undo2 />
          {tr("撤销打点")}
        </button>
        <button
          className="primary"
          disabled={editing || !rows[cursor]}
          onClick={stamp}
        >
          <Timer />
          {tr("打点并下一行")}
        </button>
      </footer>
    </Sheet>
  );
}

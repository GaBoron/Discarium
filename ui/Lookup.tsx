import { useState } from "react";
import { Search, ChevronLeft, Check, ArrowDownToLine } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  api,
  names,
  duration,
  title,
  type Track,
  type Candidate,
} from "./model";
import { Cover, Sheet } from "./parts";
export function Lookup({
  lyrics,
  draft,
  apply,
  close,
}: {
  lyrics: boolean;
  draft: Track;
  apply: (t: Track) => void;
  close: () => void;
}) {
  const [query, setQuery] = useState(
    [title(draft), draft.fields.artist].filter(Boolean).join(" "),
  );
  const [source, setSource] = useState("网易云音乐");
  const [results, setResults] = useState<Candidate[]>();
  const [candidate, setCandidate] = useState<Candidate>();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function search() {
    if (!query.trim() || busy) return;
    setBusy(true);
    setError("");
    setResults(undefined);
    try {
      setResults(await api.search(query.trim(), source));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function preview(c: Candidate) {
    if (!c.id) return setError("此版本缺少曲目编号");
    setBusy(true);
    setError("");
    try {
      const value = await api.lyrics(c.id);
      setCandidate({ ...c, fields: { ...c.fields, lyrics: value } });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  function choose(c: Candidate, missing: boolean) {
    setCandidate(c);
    setError("");
    setSelected([
      ...Object.keys(c.fields).filter(
        (k) => c.fields[k] && (!missing || !draft.fields[k]),
      ),
      ...(c.image && (!missing || !draft.cover) ? ["cover"] : []),
    ]);
  }
  async function merge() {
    if (!candidate) return;
    setBusy(true);
    try {
      const cover = selected.includes("cover")
        ? await api.cover(candidate.image)
        : draft.cover;
      apply({
        ...draft,
        cover,
        fields: {
          ...draft.fields,
          ...Object.fromEntries(
            Object.entries(candidate.fields).filter(([k]) =>
              selected.includes(k),
            ),
          ),
        },
      });
      close();
    } catch (e) {
      setError("封面下载失败，可取消勾选封面后重试。" + String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      title={lyrics ? "搜索歌词 · 网易云音乐" : "在线匹配"}
      close={() => {
        if (!busy) close();
      }}
      origin="bottom"
    >
      <AnimatePresence initial={false} mode="wait">
        {!candidate ? (
          <motion.div
            key="search"
            className="column"
            initial={{ x: -22, opacity: 0 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: -22, opacity: 0 }}
          >
            <form
              onSubmit={(e) => {
                e.preventDefault();
                search();
              }}
            >
              <input
                disabled={busy}
                autoFocus
                aria-label="关键词"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
              {!lyrics && (
                <select
                  aria-label="匹配平台"
                  disabled={busy}
                  value={source}
                  onChange={(e) => {
                    setResults(undefined);
                    setSource(e.target.value);
                  }}
                >
                  {[
                    "网易云音乐",
                    "Apple Music · 香港",
                    "Apple Music · 美国",
                  ].map((s) => (
                    <option key={s}>{s}</option>
                  ))}
                </select>
              )}
              <button className="primary" disabled={busy}>
                <Search />
                搜索
              </button>
            </form>
            <div className="scroll">
              {!results ? (
                <p>
                  {busy
                    ? "正在搜索…"
                    : "输入歌名、歌手或专辑名。仅在点击搜索后向所选平台发送关键词。"}
                </p>
              ) : !results.length ? (
                <p>未找到匹配曲目，请更换关键词或平台</p>
              ) : (
                results.map((c, i) => (
                  <motion.button
                    className="row"
                    key={i}
                    initial={{ opacity: 0, y: 10 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ delay: Math.min(i, 8) * 0.024 }}
                    disabled={busy}
                    onClick={() => (lyrics ? preview(c) : choose(c, false))}
                  >
                    <Cover path={c.fields.title} src={c.image} />
                    <span className="grow">
                      <b>{c.fields.title}</b>
                      <small>
                        {c.fields.artist} · {c.fields.album}
                      </small>
                    </span>
                    <small>{duration(c.seconds)}</small>
                  </motion.button>
                ))
              )}
            </div>
          </motion.div>
        ) : lyrics ? (
          <motion.div
            key="preview"
            className="column"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
          >
            <div className="line">
              <button onClick={() => setCandidate(undefined)}>
                <ChevronLeft />
                返回
              </button>
              <b>
                {candidate.fields.title} · {candidate.fields.artist}
              </b>
            </div>
            <div className="scroll">
              <p className="lyric-preview">{candidate.fields.lyrics}</p>
            </div>
            <footer>
              <small>
                {draft.fields.lyrics
                  ? "将替换草稿中的歌词"
                  : "保存标签后写入文件"}
              </small>
              <button
                className="primary"
                onClick={() => {
                  apply({
                    ...draft,
                    fields: {
                      ...draft.fields,
                      lyrics: candidate.fields.lyrics,
                    },
                  });
                  close();
                }}
              >
                应用到草稿
              </button>
            </footer>
          </motion.div>
        ) : (
          <motion.div
            key="compare"
            className="column"
            initial={{ x: 42, opacity: 0 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: 42, opacity: 0 }}
          >
            <div className="line">
              <button
                disabled={busy}
                onClick={() => {
                  setCandidate(undefined);
                  setError("");
                }}
              >
                <ChevronLeft />
                返回
              </button>
              <div className="grow" />
              <button onClick={() => choose(candidate, true)}>只补缺失</button>
              <button onClick={() => choose(candidate, false)}>全选</button>
            </div>
            <div className="scroll">
              {[...Object.keys(candidate.fields), "cover"].map((k) => {
                const image = k === "cover",
                  v = image ? candidate.image : candidate.fields[k];
                if (!v) return null;
                return (
                  <button
                    key={k}
                    className="compare"
                    disabled={busy}
                    onClick={() =>
                      setSelected(
                        selected.includes(k)
                          ? selected.filter((x) => x !== k)
                          : [...selected, k],
                      )
                    }
                  >
                    <span
                      className={
                        "check " + (selected.includes(k) ? "checked" : "")
                      }
                    >
                      <Check />
                    </span>
                    {names[k] || "封面"}
                    {image ? (
                      <>
                        <Cover path="" src={draft.cover} />
                        <Cover path="" src={v} />
                      </>
                    ) : (
                      <>
                        <small>{draft.fields[k] || "—"}</small>
                        <b>{v}</b>
                      </>
                    )}
                  </button>
                );
              })}
            </div>
            <footer>
              <small>原值 → 在线候选</small>
              <button
                disabled={busy || !selected.length}
                className="primary"
                onClick={merge}
              >
                <ArrowDownToLine />
                {busy ? "正在导入" : "应用到草稿"}
              </button>
            </footer>
          </motion.div>
        )}
      </AnimatePresence>
      {error && <p className="error">{error}</p>}
    </Sheet>
  );
}

import { text as tr, message } from "./locale";
import { LyricCode } from "./LyricCode";
import { Picker } from "./Picker";
import { useState, useRef, useMemo } from "react";
import { Search, ChevronLeft, Check, ArrowDownToLine } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  api,
  previewCovers,
  names,
  duration,
  title,
  type Track,
  type Candidate,
} from "./model";
import { Cover, Sheet } from "./parts";
const lyricSources = [
  "AMLL",
  "QQ音乐",
  "酷狗音乐",
  "网易云音乐",
  "LRCLIB",
  "LunaBeat",
  "Unison",
  "汽水音乐",
  "酷我音乐",
  "Apple Music / lrc.red",
  "PetitLyrics",
];
const metadataSources = [
  ...lyricSources,
  "MusicBrainz",
  "Apple Music · 香港",
  "Apple Music · 美国",
  "Apple Music · 日本",
];
type Match = Candidate & { source: string };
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
  const initialQuery = [title(draft), draft.fields.artist]
    .filter(Boolean)
    .join(" ");
  const [query, setQuery] = useState(initialQuery);
  const sources = lyrics ? lyricSources : metadataSources;
  const [source, setSource] = useState("全部来源");
  const [results, setResults] = useState<Match[]>();
  const previews = useMemo(() => previewCovers(results ?? []), [results]);
  const [candidate, setCandidate] = useState<Candidate>();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const generation = useRef(0);
  const [pending, setPending] = useState(0);
  const [failures, setFailures] = useState<string[]>([]);
  function clearSearch() {
    generation.current++;
    setPending(0);
    setFailures([]);
    setError("");
    setResults(undefined);
  }
  function search() {
    if (!query.trim() || busy || pending) return;
    clearSearch();
    const request = generation.current;
    const targets = source === "全部来源" ? sources : [source];
    setPending(targets.length);
    const distance = (c: Match) =>
      c.seconds && draft.seconds
        ? Math.abs(c.seconds - draft.seconds)
        : Infinity;
    for (const provider of targets) {
      const words =
        provider === "PetitLyrics" && query === initialQuery
          ? title(draft)
          : query.trim();
      api
        .search(words, provider)
        .then((rows) => {
          if (request !== generation.current) return;
          const incoming = rows.map((c) => ({ ...c, source: provider }));
          if (incoming.length)
            setResults((previous) => {
              const all = [...(previous ?? []), ...incoming];
              return targets.length === 1
                ? all
                : all.sort((a, b) => distance(a) - distance(b));
            });
        })
        .catch((reason) => {
          if (request === generation.current)
            setFailures((previous) => [
              ...previous,
              tr(provider) + " · " + message(reason),
            ]);
        })
        .finally(() => {
          if (request !== generation.current) return;
          setPending((count) => count - 1);
          setResults((previous) => previous ?? []);
        });
    }
  }
  async function preview(c: Match) {
    if (!c.id) return setError(tr("此版本缺少曲目编号"));
    setBusy(true);
    setError("");
    try {
      const value = await api.lyrics(c.id, c.source);
      setCandidate({ ...c, fields: { ...c.fields, lyrics: value } });
    } catch (e) {
      setError(message(e));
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
      setError(tr("封面下载失败，可取消勾选封面后重试。") + message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      title={lyrics ? tr("搜索歌词") : tr("在线匹配")}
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
                aria-label={tr("关键词")}
                value={query}
                onChange={(e) => {
                  clearSearch();
                  setQuery(e.target.value);
                }}
              />
              <Picker
                label={tr("匹配平台")}
                disabled={busy}
                value={tr(source)}
                onChange={(s) => {
                  clearSearch();
                  setSource(
                    ["全部来源", ...sources].find((key) => tr(key) === s)!,
                  );
                }}
                options={["全部来源", ...sources].map(tr)}
              />
              <button className="primary" disabled={busy || pending > 0}>
                <Search />
                {pending ? tr("正在搜索…") + pending : tr("搜索")}
              </button>
            </form>
            <AnimatePresence initial={false} mode="wait">
              <motion.div
                className="scroll"
                key={results?.length ? "results" : pending ? "loading" : "help"}
                initial={{ y: 8, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: -8, opacity: 0 }}
                transition={{ duration: 0.14 }}
              >
                {!results || (pending > 0 && !results.length) ? (
                  <p>
                    {pending
                      ? tr("正在搜索…")
                      : tr(
                          "输入歌名、歌手或专辑名。点击搜索后向所选平台发送关键词，全部来源会同时查询所有列出的平台。",
                        )}
                  </p>
                ) : !results.length ? (
                  <p>{tr("未找到匹配曲目，请更换关键词或平台")}</p>
                ) : (
                  results.map((c, i) => (
                    <motion.button
                      className="row"
                      key={
                        c.id
                          ? c.source + ":" + c.id
                          : c.source + ":" + c.fields.title + i
                      }
                      initial={{ opacity: 0, y: 10 }}
                      animate={{ opacity: 1, y: 0 }}
                      transition={{ delay: Math.min(i, 8) * 0.024 }}
                      disabled={busy}
                      onClick={() => (lyrics ? preview(c) : choose(c, false))}
                    >
                      <Cover
                        path={c.fields.title}
                        src={c.image}
                        fallback={previews[i]}
                      />
                      <span className="grow">
                        <b>{c.fields.title}</b>
                        <small>
                          {tr(c.source)} · {c.fields.artist} · {c.fields.album}
                        </small>
                      </span>
                      <small>{duration(c.seconds)}</small>
                    </motion.button>
                  ))
                )}
              </motion.div>
            </AnimatePresence>
          </motion.div>
        ) : lyrics ? (
          <motion.div
            key="preview"
            className="column"
            initial={{ x: 42, opacity: 0 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: 42, opacity: 0 }}
          >
            <div className="line">
              <button onClick={() => setCandidate(undefined)}>
                <ChevronLeft />
                {tr("返回")}
              </button>
              <b>
                {candidate.fields.title} · {candidate.fields.artist}
              </b>
            </div>
            {candidate.credit && (
              <small className="credit">{candidate.credit}</small>
            )}
            {/x-translation/.test(candidate.fields.lyrics) && (
              <small>{tr("原文和翻译")} · TTML</small>
            )}
            <LyricCode value={candidate.fields.lyrics} />
            <footer>
              <small>
                {draft.fields.lyrics
                  ? tr("将替换草稿中的歌词")
                  : tr("保存标签后写入文件")}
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
                {tr("应用到草稿")}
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
                {tr("返回")}
              </button>
              <div className="grow" />
              <button onClick={() => choose(candidate, true)}>
                {tr("只补缺失")}
              </button>
              <button onClick={() => choose(candidate, false)}>
                {tr("全选")}
              </button>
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
                    {tr(names[k] || "封面")}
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
              <small>{tr("原值 → 在线候选")}</small>
              <button
                disabled={busy || !selected.length}
                className="primary"
                onClick={merge}
              >
                <ArrowDownToLine />
                {busy ? tr("正在导入") : tr("应用到草稿")}
              </button>
            </footer>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {(error || (!candidate && failures.length > 0)) && (
          <motion.p
            className="error lookup-error"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
          >
            {error || failures.join(" / ")}
          </motion.p>
        )}
      </AnimatePresence>
    </Sheet>
  );
}

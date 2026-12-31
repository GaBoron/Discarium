import { api } from "../api";
import { text as tr, message } from "../shared/locale";
import { LyricCode, LyricLegend } from "../lyrics/LyricCode";
import { parseLyrics, renderLyrics } from "../lyrics/lyrics";
import { Picker } from "../shared/Picker";
import { useEffect, useState, useRef, useMemo } from "react";
import { Search, ChevronLeft, Check, ArrowDownToLine } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  previewCovers,
  pickCandidateFields,
  mergeEnrichedSelection,
  names,
  duration,
  title,
  type Track,
  type Candidate,
} from "../model";
import {
  ConcurrencyLimiter,
  LruCache,
  compareRankedCandidates,
  evaluateLyricsQuality,
  evaluateParsedLyricsQuality,
  removeVersionNoise,
  runWithConcurrency,
  scoreCandidate,
  splitArtists,
  type CandidateScore,
  type LyricsQualityProfile,
  type TrackQuery,
} from "./matching";
import { Cover, Sheet } from "../shared/parts";

import { lyricSources, metadataSources, coverSources } from "./sources";

const SEARCH_CONCURRENCY = 6;
const PROVIDER_TIMEOUT_MS = 8_000;

const searchLimiter = new ConcurrencyLimiter(SEARCH_CONCURRENCY);
const lyricCache = new LruCache<string, string>(64);

type Match = Candidate & {
  source: string;
  match: CandidateScore;
  verifiedQuality?: LyricsQualityProfile;
};

function candidateKey(source: string, id: string | null) {
  return id ? `${source}:${id}` : "";
}

function qualitySummary(profile: LyricsQualityProfile): string {
  const parts: string[] = [];
  if (profile.isInstrumental) {
    parts.push(tr("纯音乐"));
  } else if (profile.granularity === "word") {
    parts.push(tr("逐字"));
  } else if (profile.granularity === "line") {
    parts.push(tr("逐行"));
  } else {
    parts.push(tr("纯文本"));
  }
  parts.push(profile.format);
  if (profile.hasTranslation && profile.hasRomanization) {
    parts.push(tr("原文、翻译和音译"));
  } else if (profile.hasTranslation) {
    parts.push(tr("原文和翻译"));
  } else if (profile.hasRomanization) {
    parts.push(tr("原文和音译"));
  }
  if (profile.hasBackgroundVocals) parts.push(tr("背景人声"));
  if (profile.hasDuet) parts.push(tr("对唱"));
  if (!profile.timelineHealthy) parts.push(tr("时间轴待核对"));
  return parts.join(" · ");
}

function confidenceLabel(match: CandidateScore): string {
  if (match.confidence === "exact") return tr("精确匹配");
  if (match.confidence === "high") return tr("高置信匹配");
  if (match.confidence === "conflict") return tr("版本冲突");
  return "";
}

export function Lookup({
  lyrics,
  coverOnly,
  draft,
  apply,
  close,
}: {
  lyrics: boolean;
  coverOnly?: boolean;
  draft: Track;
  apply: (t: Track) => void;
  close: () => void;
}) {
  const trackTitle = title(draft);
  // Timeline checks depend on this local track's duration.
  const profileCache = useMemo(
    () => new LruCache<string, LyricsQualityProfile>(64),
    [draft.seconds],
  );
  const initialQuery = [trackTitle, draft.fields.artist]
    .filter(Boolean)
    .join(" ");
  const trackQuery = useMemo<TrackQuery>(
    () => ({
      title: trackTitle,
      externalIds: draft.externalIds,
      artists: splitArtists(draft.fields.artist || ""),
      album: draft.fields.album || "",
      albumArtists: splitArtists(draft.fields.albumArtist || ""),
      durationMs: draft.seconds > 0 ? draft.seconds * 1000 : undefined,
    }),
    [
      trackTitle,
      draft.externalIds,
      draft.fields.artist,
      draft.fields.album,
      draft.fields.albumArtist,
      draft.seconds,
    ],
  );
  const [query, setQuery] = useState(initialQuery);
  const sources = lyrics
    ? lyricSources
    : coverOnly
      ? coverSources
      : metadataSources;
  const [source, setSource] = useState("全部来源");
  const [results, setResults] = useState<Match[]>();
  const previews = useMemo(() => previewCovers(results ?? []), [results]);
  const [candidate, setCandidate] = useState<Match>();
  const [lrc, setLrc] = useState("");
  const [roles, setRoles] = useState({ translation: false, roman: false });
  const [useLrc, setUseLrc] = useState(false);
  const previewText = useLrc ? lrc : (candidate?.fields.lyrics ?? "");
  const [verifiedProfile, setVerifiedProfile] =
    useState<LyricsQualityProfile>();
  const [detailNotice, setDetailNotice] = useState("");
  const [enriching, setEnriching] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const generation = useRef(0);
  const detailGeneration = useRef(0);
  const selectionMode = useRef<"all" | "missing">("all");
  const manuallyToggled = useRef<Set<string>>(new Set());
  const [pending, setPending] = useState(0);
  const [failures, setFailures] = useState<string[]>([]);

  useEffect(
    () => () => {
      generation.current++;
      detailGeneration.current++;
    },
    [],
  );

  function clearSearch() {
    generation.current++;
    detailGeneration.current++;
    setPending(0);
    setFailures([]);
    setError("");
    setDetailNotice("");
    setVerifiedProfile(undefined);
    setResults(undefined);
  }

  function search() {
    if (!query.trim() || busy || pending) return;
    clearSearch();
    const request = generation.current;
    const targets = source === "全部来源" ? sources : [source];
    setPending(targets.length);
    const trimmed = query.trim();

    const settled = new Set<string>();
    const finishProvider = (provider: string) => {
      if (settled.has(provider)) return false;
      settled.add(provider);
      if (request === generation.current) {
        setPending((count) => Math.max(0, count - 1));
        setResults((previous) => previous ?? []);
      }
      return true;
    };

    void runWithConcurrency(
      targets,
      searchLimiter,
      PROVIDER_TIMEOUT_MS,
      async (provider) => {
        const words =
          provider === "PetitLyrics" && trimmed === initialQuery.trim()
            ? removeVersionNoise(trackTitle) || trackTitle
            : trimmed;
        try {
          const rows = await api.search(words, provider);
          if (request !== generation.current || settled.has(provider)) return;
          const incoming: Match[] = rows
            .filter((c) => !coverOnly || c.image || provider === "网易云音乐")
            .map((c) => {
              const key = candidateKey(provider, c.id);
              const verifiedQuality =
                lyrics && key ? profileCache.get(key) : undefined;
              return {
                ...c,
                source: provider,
                match: scoreCandidate(trackQuery, { ...c, source: provider }),
                verifiedQuality,
              };
            });
          if (incoming.length) {
            setResults((previous) => {
              const all = [...(previous ?? []), ...incoming];
              return all.sort(compareRankedCandidates);
            });
          }
        } catch (reason) {
          if (request === generation.current && !settled.has(provider)) {
            setFailures((previous) => [
              ...previous,
              tr(provider) + " · " + message(reason),
            ]);
          }
        } finally {
          finishProvider(provider);
        }
      },
      () => request !== generation.current,
      (provider) => {
        if (finishProvider(provider) && request === generation.current) {
          setFailures((previous) => [
            ...previous,
            tr(provider) + " · " + tr("请求超时"),
          ]);
        }
      },
    );
  }

  async function preview(c: Match) {
    if (!c.id) return setError(tr("此版本缺少曲目编号"));
    const request = generation.current;
    setBusy(true);
    setError("");
    try {
      const key = candidateKey(c.source, c.id);
      let value = key ? lyricCache.get(key) : undefined;
      if (value === undefined) {
        value = await api.lyrics(c.id, c.source, c.context);
        if (key) lyricCache.set(key, value);
      }
      const parsed = await parseLyrics(value).catch(() => undefined);
      const profile = parsed
        ? evaluateParsedLyricsQuality(parsed, trackQuery.durationMs)
        : evaluateLyricsQuality(value, trackQuery.durationMs);
      if (key) profileCache.set(key, profile);
      const translation = Boolean(
        parsed?.lines.some((line) => line.translation.trim()),
      );
      const roman = Boolean(parsed?.lines.some((line) => line.roman.trim()));
      const lineText =
        parsed?.format === "TTML" && (translation || roman)
          ? await renderLyrics(parsed.lines, "LRC").catch(() => "")
          : "";
      if (request !== generation.current) return;
      setLrc(lineText);
      setRoles({ translation, roman });
      setUseLrc(Boolean(lineText));
      setVerifiedProfile(profile);
      setCandidate({
        ...c,
        verifiedQuality: profile,
        fields: { ...c.fields, lyrics: value },
      });
      setResults((previous) =>
        previous
          ? previous
              .map((row) =>
                row.source === c.source && row.id === c.id
                  ? { ...row, verifiedQuality: profile }
                  : row,
              )
              .sort(compareRankedCandidates)
          : previous,
      );
    } catch (e) {
      if (request === generation.current) setError(message(e));
    } finally {
      if (request === generation.current) setBusy(false);
    }
  }

  function choose(c: Match, missing: boolean, triggerEnrich = false) {
    selectionMode.current = missing ? "missing" : "all";
    manuallyToggled.current = new Set();
    setCandidate(c);
    setError("");
    if (coverOnly) {
      setSelected(c.image ? ["cover"] : []);
      if (c.image) return;
    } else setSelected(pickCandidateFields(draft, c, missing));
    if (!triggerEnrich) return;

    setDetailNotice("");
    const key = candidateKey(c.source, c.id);
    if (!key) return;

    const reqId = ++detailGeneration.current;
    setEnriching(true);
    api
      .enrich(c, c.source)
      .then((res) => {
        if (reqId !== detailGeneration.current) return;
        const merged: Match = {
          ...c,
          ...res.candidate,
          source: c.source,
          match: c.match,
        };
        setCandidate(merged);
        setSelected((prev) =>
          coverOnly
            ? merged.image
              ? ["cover"]
              : []
            : mergeEnrichedSelection(
                draft,
                c,
                merged,
                prev,
                selectionMode.current === "missing",
                manuallyToggled.current,
              ),
        );
        setDetailNotice(res.notice ? tr(res.notice) : "");
      })
      .catch(() => {
        if (reqId !== detailGeneration.current) return;
        setDetailNotice(tr("详情补充未完成，已保留基础信息；可稍后重试。"));
      })
      .finally(() => {
        if (reqId === detailGeneration.current) setEnriching(false);
      });
  }

  async function merge() {
    if (!candidate) return;
    setBusy(true);
    try {
      const replaceCover = selected.includes("cover");
      const cover = replaceCover
        ? await api.cover(candidate.image)
        : draft.cover;
      apply({
        ...draft,
        cover,
        coverState: replaceCover ? "ready" : draft.coverState,
        fields: {
          ...draft.fields,
          ...Object.fromEntries(
            Object.entries(candidate.fields).filter(
              ([k, v]) => selected.includes(k) && Boolean(v.trim()),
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
      title={
        coverOnly ? tr("搜索封面") : lyrics ? tr("搜索歌词") : tr("在线匹配")
      }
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
                  results.map((c, i) => {
                    const badge = confidenceLabel(c.match);
                    const verified = c.verifiedQuality
                      ? qualitySummary(c.verifiedQuality)
                      : "";
                    return (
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
                        onClick={() =>
                          lyrics ? preview(c) : choose(c, false, true)
                        }
                      >
                        <Cover
                          path={c.fields.title}
                          src={c.image}
                          fallback={coverOnly ? undefined : previews[i]}
                        />
                        <span className="grow">
                          <b>{c.fields.title}</b>
                          <small>
                            {[
                              tr(c.source),
                              c.fields.artist,
                              c.fields.album,
                              badge,
                              verified,
                            ]
                              .filter(Boolean)
                              .join(" · ")}
                          </small>
                        </span>
                        <small>{duration(c.seconds)}</small>
                      </motion.button>
                    );
                  })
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
              <button
                onClick={() => {
                  setCandidate(undefined);
                  setVerifiedProfile(undefined);
                }}
              >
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
            {verifiedProfile && (
              <small>{qualitySummary(verifiedProfile)}</small>
            )}
            {(roles.translation || roles.roman) && (
              <div className="line">
                <LyricLegend {...roles} />
                {lrc && (
                  <Picker
                    compact
                    label={tr("目标格式")}
                    options={["LRC", "TTML"]}
                    value={useLrc ? "LRC" : "TTML"}
                    onChange={(format) => setUseLrc(format === "LRC")}
                  />
                )}
              </div>
            )}
            <LyricCode value={previewText} />
            {useLrc && (
              <small>{tr("只保留逐行时间，翻译和音译另起一行。")}</small>
            )}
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
                      lyrics: previewText,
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
                  detailGeneration.current++;
                  setEnriching(false);
                  setCandidate(undefined);
                  setDetailNotice("");
                  setError("");
                }}
              >
                <ChevronLeft />
                {tr("返回")}
              </button>
              <div className="grow" />
              {!coverOnly && (
                <>
                  <button onClick={() => choose(candidate, true)}>
                    {tr("只补缺失")}
                  </button>
                  <button onClick={() => choose(candidate, false)}>
                    {tr("全选")}
                  </button>
                </>
              )}
            </div>
            {enriching && <small>{tr("正在补充详情…")}</small>}
            {detailNotice && <small>{detailNotice}</small>}
            {!enriching && !candidate.image && (
              <small>{tr("此来源未提供封面")}</small>
            )}
            <div className="scroll">
              {(coverOnly
                ? ["cover"]
                : [...Object.keys(candidate.fields), "cover"]
              ).map((k) => {
                const image = k === "cover",
                  v = image ? candidate.image : candidate.fields[k];
                if (!v) return null;
                return (
                  <button
                    key={k}
                    className={coverOnly ? "compare cover-pair" : "compare"}
                    disabled={busy}
                    onClick={() => {
                      manuallyToggled.current.add(k);
                      setSelected(
                        selected.includes(k)
                          ? selected.filter((x) => x !== k)
                          : [...selected, k],
                      );
                    }}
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

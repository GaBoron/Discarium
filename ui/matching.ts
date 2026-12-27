export type ExternalIds = Record<string, string>;

export type TrackQuery = {
  title: string;
  artists: string[];
  album: string;
  albumArtists?: string[];
  durationMs?: number;
  externalIds?: ExternalIds;
};

export type MatchCandidateInput = {
  id: string | null;
  source: string;
  fields: Record<string, string>;
  seconds: number;
  externalIds?: ExternalIds;
  qualityHint?: string;
};

export type MatchConfidence = "exact" | "high" | "low" | "conflict";

export type CandidateScore = {
  score: number;
  titleScore: number;
  artistScore: number | null;
  albumScore: number | null;
  durationScore: number | null;
  versionConflict: boolean;
  artistConflict: boolean;
  sameRecording: boolean;
  isrcMatch: boolean;
  isrcConflict: boolean;
  platformIdMatch: boolean;
  platformIdConflict: boolean;
  passesAutomaticGate: boolean;
  confidence: MatchConfidence;
};

export type LyricsGranularity = "plain" | "line" | "word";

export type LyricsQualityProfile = {
  granularity: LyricsGranularity;
  format: string;
  isInstrumental: boolean;
  hasRealLyrics: boolean;
  timelineHealthy: boolean;
  bodyComplete: boolean;
  spanHealthy: boolean;
  timingCoverageBucket: number;
  endTimingCoverageBucket: number;
  anomalyBucket: number;
  structuralRichness: number;
  secondaryRichness: number;
  secondaryCoverageBucket: number;
  hasBackgroundVocals: boolean;
  hasDuet: boolean;
  hasTranslation: boolean;
  hasRomanization: boolean;
  lineCount: number;
  timingAnomalyCount: number;
};

const BRACKETS = /[\[【(（].*?[\]】)）]/g;
const NON_ALNUM = /[^\p{L}\p{N}]+/gu;
const ARTIST_SPLIT =
  /\s*(?:\/|、|,|，|;|；|&|＆|\+|×|\||\r?\n|\bfeat(?:\.|\b)|\bft(?:\.|\b)|\bwith\b)\s*/i;
const VERSION_REGEX =
  /\bofficial\s*(?:video|audio|mv)\b|\blyrics?\s*video\b|\blive\b|现场版?|\bremix\b|\bremaster(?:ed)?\b|\bacoustic\b|\borganic\s*version\b|\bcover\b|\binstrumental\b|\binst\.?(?=\s|$|[\])）】])|\boff\s*vocal\b|\bkaraoke\b|纯?伴奏|和声伴奏|纯音乐|无人声|消音|翻唱|完整版|\bradio\s*edit\b|\bsped\s*up\b|\bslowed\b|\bdemo\b|\btv\s*(?:size|ver\.?)\b|\ba\s*cappella\b|\bacapella\b|清唱|\bunplugged\b|钢琴版|交响版|\bdj版?|\bpiano\s*ver(?:sion)?\b|\borchestral\b|加速版|慢放|变速|升调|降调|\breprise\b/gi;
const ISRC_REGEX = /^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$/;

const INSTRUMENTAL_NOTICES = new Set([
  "纯音乐",
  "纯音乐请欣赏",
  "纯音乐敬请欣赏",
  "此歌曲为纯音乐",
  "本歌曲为纯音乐",
  "此歌曲为纯音乐请欣赏",
  "本歌曲为纯音乐请欣赏",
  "此歌曲为没有填词的纯音乐请您欣赏",
  "此歌曲为没有填词的纯音乐请欣赏",
  "没有填词的纯音乐请欣赏",
  "instrumental",
  "instrumentalmusic",
  "instrumentalpleaseenjoy",
  "instrumentalmusicpleaseenjoy",
  "thisisaninstrumental",
  "thisisaninstrumentalpleaseenjoy",
]);

export const SOURCE_PRIORITY: Record<string, number> = {
  AMLL: 0,
  QQ音乐: 1,
  酷狗音乐: 2,
  网易云音乐: 3,
  LunaBeat: 4,
  Unison: 5,
  LRCLIB: 6,
  汽水音乐: 7,
  酷我音乐: 8,
  "Apple Music / lrc.red": 9,
  PetitLyrics: 10,
  MusicBrainz: 11,
  "Apple Music · 香港": 12,
  "Apple Music · 美国": 13,
  "Apple Music · 日本": 14,
};

export function normalizeText(value: string): string {
  return (value || "")
    .normalize("NFKC")
    .toLowerCase()
    .replace(/\u2019/g, "'")
    .replace(BRACKETS, " ")
    .replace(NON_ALNUM, " ")
    .trim()
    .replace(/\s+/g, " ");
}

export function compactText(value: string): string {
  return normalizeText(value).replace(/\s+/g, "");
}

export function splitArtists(value: string): string[] {
  if (!value || !value.trim()) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of value.split(ARTIST_SPLIT)) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const key = compactText(trimmed);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(trimmed);
  }
  return out;
}

export function removeVersionNoise(value: string): string {
  return (value || "")
    .normalize("NFKC")
    .replace(VERSION_REGEX, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function versionTokens(value: string): Set<string> {
  const raw = (value || "").normalize("NFKC").toLowerCase();
  const matches = raw.match(VERSION_REGEX) ?? [];
  const tokens = new Set<string>();
  for (const m of matches) {
    const norm = m.replace(/\s+/g, " ").replace(/\.$/, "").trim();
    if (!norm) continue;
    if (norm === "live" || norm === "现场" || norm === "现场版") {
      tokens.add("live");
    } else if (norm === "cover" || norm === "翻唱") {
      tokens.add("cover");
    } else if (
      [
        "instrumental",
        "inst",
        "off vocal",
        "karaoke",
        "伴奏",
        "纯伴奏",
        "和声伴奏",
        "纯音乐",
        "无人声",
        "消音",
      ].includes(norm)
    ) {
      tokens.add("instrumental");
    } else if (norm === "remaster" || norm === "remastered") {
      tokens.add("remaster");
    } else if (
      norm === "a cappella" ||
      norm === "acapella" ||
      norm === "清唱"
    ) {
      tokens.add("acapella");
    } else if (
      norm === "piano ver" ||
      norm === "piano version" ||
      norm === "钢琴版"
    ) {
      tokens.add("piano");
    } else if (norm === "orchestral" || norm === "交响版") {
      tokens.add("orchestral");
    } else if (norm === "tv size" || norm === "tv ver") {
      tokens.add("tv_size");
    } else if (norm === "dj" || norm === "dj版") {
      tokens.add("dj");
    } else if (norm === "sped up" || norm === "加速版") {
      tokens.add("sped_up");
    } else if (norm === "slowed" || norm === "慢放") {
      tokens.add("slowed");
    } else {
      tokens.add(norm);
    }
  }
  return tokens;
}

function levenshtein(a: string, b: string): number {
  if (a === b) return 0;
  if (!a.length) return b.length;
  if (!b.length) return a.length;
  let prev = new Array<number>(b.length + 1);
  let curr = new Array<number>(b.length + 1);
  for (let j = 0; j <= b.length; j++) prev[j] = j;
  for (let i = 1; i <= a.length; i++) {
    curr[0] = i;
    const ca = a.charCodeAt(i - 1);
    for (let j = 1; j <= b.length; j++) {
      const cost = ca === b.charCodeAt(j - 1) ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
    }
    [prev, curr] = [curr, prev];
  }
  return prev[b.length];
}

export function textSimilarity(leftRaw: string, rightRaw: string): number {
  const ln = normalizeText(leftRaw);
  const rn = normalizeText(rightRaw);
  if (!ln && !rn) return 1.0;
  if (!ln || !rn) return 0.0;
  const lc = ln.replace(/\s+/g, "");
  const rc = rn.replace(/\s+/g, "");
  if (ln === rn || lc === rc) return 1.0;

  const maxLen = Math.max(lc.length, rc.length);
  const minLen = Math.min(lc.length, rc.length);
  const edit = 1.0 - levenshtein(lc, rc) / maxLen;

  const lt = new Set(ln.split(" ").filter(Boolean));
  const rt = new Set(rn.split(" ").filter(Boolean));
  let inter = 0;
  for (const t of lt) if (rt.has(t)) inter++;
  const tokenDice =
    lt.size + rt.size > 0 ? (2.0 * inter) / (lt.size + rt.size) : 0.0;

  const contains =
    lc.includes(rc) || rc.includes(lc) ? 0.78 + (0.22 * minLen) / maxLen : 0.0;

  return Math.max(
    0,
    Math.min(1, Math.max(contains, edit * 0.75 + tokenDice * 0.25)),
  );
}

function durationScore(localMs?: number, remoteMs?: number): number | null {
  if (!localMs || localMs <= 0 || !remoteMs || remoteMs <= 0) return null;
  const diff = Math.abs(localMs - remoteMs);
  if (diff <= 1500) return 1.0;
  if (diff <= 3000) return 0.85;
  if (diff <= 5000) return 0.6;
  if (diff <= 8000) return 0.3;
  return 0.0;
}

function normalizeIsrc(raw?: string): string | null {
  if (!raw) return null;
  const cleaned = raw.replace(/[\s-]+/g, "").toUpperCase();
  return ISRC_REGEX.test(cleaned) ? cleaned : null;
}

function ownPlatformKeys(source: string): Set<string> {
  switch (source) {
    case "网易云音乐":
      return new Set(["ncmmusicid", "neteaseid", "serviceid"]);
    case "QQ音乐":
      return new Set(["qqmusicid", "qqmusicmid", "serviceid"]);
    case "酷狗音乐":
      return new Set(["kugouhash", "serviceid"]);
    case "酷我音乐":
      return new Set(["kuwoid", "serviceid"]);
    case "Apple Music / lrc.red":
    case "Apple Music · 香港":
    case "Apple Music · 美国":
    case "Apple Music · 日本":
      return new Set(["applemusicid", "serviceid"]);
    default:
      return new Set(["serviceid"]);
  }
}

function setsEqual(a: Set<string>, b: Set<string>): boolean {
  if (a.size !== b.size) return false;
  for (const v of a) if (!b.has(v)) return false;
  return true;
}

export function scoreCandidate(
  query: TrackQuery,
  candidate: MatchCandidateInput,
): CandidateScore {
  const cTitle = candidate.fields.title || "";
  const cAlbum = candidate.fields.album || "";
  const cArtists = splitArtists(candidate.fields.artist || "");
  const cDurationMs =
    candidate.seconds > 0 ? candidate.seconds * 1000 : undefined;

  const titleScore = textSimilarity(query.title, cTitle);

  const localAllArtists = Array.from(
    new Map(
      [...query.artists, ...(query.albumArtists ?? [])]
        .filter(Boolean)
        .map((a) => [compactText(a), a]),
    ).values(),
  );

  let artistScore: number | null = null;
  if (localAllArtists.length > 0 && cArtists.length > 0) {
    let localCov = 0;
    let strongest = 0;
    for (const la of localAllArtists) {
      let best = 0;
      for (const ra of cArtists) {
        const sim = textSimilarity(la, ra);
        if (sim > best) best = sim;
        if (sim > strongest) strongest = sim;
      }
      localCov += best;
    }
    localCov /= localAllArtists.length;

    let remoteCov = 0;
    for (const ra of cArtists) {
      let best = 0;
      for (const la of localAllArtists) {
        const sim = textSimilarity(la, ra);
        if (sim > best) best = sim;
      }
      remoteCov += best;
    }
    remoteCov /= cArtists.length;

    const balanced =
      Math.min(localCov, remoteCov) * 0.35 +
      Math.max(localCov, remoteCov) * 0.65;
    artistScore = Math.max(
      0,
      Math.min(1, Math.max(strongest * 0.85, balanced)),
    );
  }

  const albumScore =
    query.album.trim() && cAlbum.trim()
      ? textSimilarity(query.album, cAlbum)
      : null;

  const durScore = durationScore(query.durationMs, cDurationMs);

  let weighted = titleScore * 0.55;
  let totalWeight = 0.55;
  if (artistScore !== null) {
    weighted += artistScore * 0.3;
    totalWeight += 0.3;
  }
  if (albumScore !== null) {
    weighted += albumScore * 0.1;
    totalWeight += 0.1;
  }
  if (durScore !== null) {
    weighted += durScore * 0.2;
    totalWeight += 0.2;
  }
  const raw = weighted / totalWeight;

  const localVersions = new Set([
    ...versionTokens(query.title),
    ...versionTokens(query.album),
  ]);
  const remoteVersions = new Set([
    ...versionTokens(cTitle),
    ...versionTokens(cAlbum),
  ]);
  const versionConflict =
    (localVersions.size > 0 || remoteVersions.size > 0) &&
    !setsEqual(localVersions, remoteVersions);

  let artistConflict = false;
  if (query.artists.length >= 2 && cArtists.length >= 2) {
    artistConflict = query.artists.some(
      (la) => !cArtists.some((ra) => textSimilarity(la, ra) >= 0.72),
    );
  }

  const localIds = new Map<string, string>();
  for (const [k, v] of Object.entries(query.externalIds ?? {})) {
    if (v && v.trim()) localIds.set(k.toLowerCase(), v.trim());
  }
  const remoteIds = new Map<string, string>();
  for (const [k, v] of Object.entries(candidate.externalIds ?? {})) {
    if (v && v.trim()) remoteIds.set(k.toLowerCase(), v.trim());
  }

  const localIsrc = normalizeIsrc(localIds.get("isrc"));
  const remoteIsrc = normalizeIsrc(remoteIds.get("isrc"));
  const isrcMatch = Boolean(
    localIsrc && remoteIsrc && localIsrc === remoteIsrc,
  );
  const isrcConflict = Boolean(
    localIsrc && remoteIsrc && localIsrc !== remoteIsrc,
  );

  let platformIdMatch = false;
  let platformIdConflict = false;
  const strictKeys = ownPlatformKeys(candidate.source);
  for (const [k, lv] of localIds.entries()) {
    if (k === "isrc") continue;
    const rv = remoteIds.get(k);
    if (!rv) continue;
    if (lv === rv) {
      platformIdMatch = true;
    } else if (strictKeys.has(k)) {
      platformIdConflict = true;
    }
  }

  const sameRecording =
    !isrcConflict && !platformIdConflict && (platformIdMatch || isrcMatch);
  const hasConflict =
    versionConflict || artistConflict || isrcConflict || platformIdConflict;
  const score = Math.max(0, raw - (hasConflict ? 0.25 : 0));

  let passesAutomaticGate = false;
  if (!versionConflict && !isrcConflict && !platformIdConflict) {
    if (durScore === null || durScore >= 0.6) {
      if (sameRecording && titleScore >= 0.9) {
        passesAutomaticGate = true;
      } else if (!artistConflict) {
        const tierTitleArtist =
          titleScore >= 0.84 &&
          artistScore !== null &&
          artistScore >= 0.72 &&
          score >= 0.8;
        const tierTitleAlbum =
          titleScore >= 0.9 &&
          albumScore !== null &&
          albumScore >= 0.78 &&
          score >= 0.82;
        const tierCorroborated =
          titleScore >= 0.78 &&
          artistScore !== null &&
          artistScore >= 0.88 &&
          albumScore !== null &&
          albumScore >= 0.82 &&
          score >= 0.8;
        passesAutomaticGate =
          tierTitleArtist || tierTitleAlbum || tierCorroborated;
      }
    }
  }

  const confidence: MatchConfidence = hasConflict
    ? "conflict"
    : sameRecording && passesAutomaticGate
      ? "exact"
      : passesAutomaticGate
        ? "high"
        : "low";

  return {
    score,
    titleScore,
    artistScore,
    albumScore,
    durationScore: durScore,
    versionConflict,
    artistConflict,
    sameRecording,
    isrcMatch,
    isrcConflict,
    platformIdMatch,
    platformIdConflict,
    passesAutomaticGate,
    confidence,
  };
}

// --- Verified Lyrics Quality Evaluation (from actual fetched content only) ---

function parseTimeMs(raw: string): number | null {
  const s = raw.trim().replace(",", ".");
  if (!s) return null;
  if (s.endsWith("ms")) {
    const n = Number(s.slice(0, -2));
    return Number.isFinite(n) && n >= 0 ? Math.round(n) : null;
  }
  const clean = s.endsWith("s") ? s.slice(0, -1) : s;
  const parts = clean.split(":");
  let total = 0;
  for (const p of parts) {
    const v = Number(p);
    if (!Number.isFinite(v) || v < 0) return null;
    total = total * 60 + v;
  }
  return Math.round(total * 1000);
}

function isInstrumentalText(texts: string[]): boolean {
  const nonEmpty = texts.map((t) => t.trim()).filter(Boolean);
  if (!nonEmpty.length) return false;
  return nonEmpty.every((t) => {
    const norm = t
      .normalize("NFKC")
      .toLowerCase()
      .replace(/純/g, "纯")
      .replace(/樂/g, "乐")
      .replace(/賞/g, "赏")
      .replace(/為/g, "为")
      .replace(/詞/g, "词")
      .replace(/沒/g, "没")
      .replace(/請/g, "请")
      .replace(/[^\p{L}\p{N}]/gu, "");
    return INSTRUMENTAL_NOTICES.has(norm);
  });
}

type ParsedLine = {
  startMs: number | null;
  endMs: number | null;
  text: string;
  words: { startMs: number; endMs: number; text: string }[];
  bg: boolean;
  duet: boolean;
  translation: boolean;
  roman: boolean;
};

export function evaluateLyricsQuality(
  raw: string,
  trackDurationMs?: number,
): LyricsQualityProfile {
  const trimmed = (raw || "").replace(/^\uFEFF/, "").trim();
  const lines: ParsedLine[] = [];
  let format = "TXT";

  if (trimmed.startsWith("<?xml") || trimmed.startsWith("<tt")) {
    format = "TTML";
    const pRegex = /<p\b([^>]*)>([\s\S]*?)<\/p>/gi;
    let m: RegExpExecArray | null;
    while ((m = pRegex.exec(trimmed))) {
      const attrs = m[1];
      const body = m[2];
      const beginMatch = attrs.match(/\bbegin="([^"]+)"/i);
      const endMatch = attrs.match(/\bend="([^"]+)"/i);
      const agentMatch = attrs.match(/\bagent="([^"]+)"/i);
      const roleMatch = attrs.match(/\brole="([^"]+)"/i);
      const pRole = (roleMatch?.[1] || "").toLowerCase();
      if (pRole === "x-credit") continue;
      const bg =
        pRole === "x-bg" ||
        pRole === "background" ||
        /role="(?:x-bg|background)"/i.test(body);
      const duet = (agentMatch?.[1] || "") === "v2";
      const hasTr = /role="(?:x-translation|translation)"/i.test(body);
      const hasRm =
        /role="(?:x-roman|romanization|transliteration|x-rt)"/i.test(body);

      const strippedBody = body.replace(
        /<span\b[^>]*role="(?:x-translation|translation|x-roman|romanization|transliteration|x-rt[^"]*)"[^>]*>[\s\S]*?<\/span>/gi,
        "",
      );

      const words: { startMs: number; endMs: number; text: string }[] = [];
      const spanRegex = /<span\b([^>]*)>([^<]*)<\/span>/gi;
      let sm: RegExpExecArray | null;
      while ((sm = spanRegex.exec(strippedBody))) {
        const sAttrs = sm[1];
        const sText = sm[2];
        const sb = sAttrs.match(/\bbegin="([^"]+)"/i);
        const se = sAttrs.match(/\bend="([^"]+)"/i);
        if (sb && se && sText) {
          const st = parseTimeMs(sb[1]);
          const en = parseTimeMs(se[1]);
          if (st !== null && en !== null) {
            words.push({ startMs: st, endMs: en, text: sText });
          }
        }
      }
      const plain = strippedBody.replace(/<[^>]+>/g, "").trim();
      if (!plain && !words.length) continue;
      lines.push({
        startMs: beginMatch
          ? parseTimeMs(beginMatch[1])
          : (words[0]?.startMs ?? null),
        endMs: endMatch
          ? parseTimeMs(endMatch[1])
          : (words[words.length - 1]?.endMs ?? null),
        text: plain || words.map((w) => w.text).join(""),
        words,
        bg,
        duet,
        translation: hasTr,
        roman: hasRm,
      });
    }
    // Check linked translations/transliterations in Apple/lrc.red TTML
    const hasLinkedTr =
      /<translations\b/i.test(trimmed) && /<translation\b/i.test(trimmed);
    const hasLinkedRm =
      /<transliterations\b/i.test(trimmed) &&
      /<transliteration\b/i.test(trimmed);
    if (hasLinkedTr || hasLinkedRm) {
      for (const l of lines) {
        if (hasLinkedTr) l.translation = true;
        if (hasLinkedRm) l.roman = true;
      }
    }
  } else {
    const rawLines = trimmed
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    const rangeRe = /^\[(\d+),(\d+)\](.*)$/;
    const lrcRe = /^\[(\d{1,4}:[0-5]\d(?:[.:]\d{1,3})?)\](.*)$/;
    const elrcWordRe = /<(\d{1,4}:[0-5]\d(?:[.:]\d{1,3})?)>([^<]*)/g;
    const yrcWordRe = /\((\d+),(\d+),\d+\)([^(]*)/g;
    const qrcWordRe = /([^(]+)\((\d+),(\d+)\)/g;

    for (const row of rawLines) {
      if (/^\[[A-Za-z][\w-]*:.*\]$/.test(row)) continue;
      const rm = row.match(rangeRe);
      if (rm) {
        const startMs = Number(rm[1]);
        const dur = Number(rm[2]);
        const body = rm[3];
        const words: { startMs: number; endMs: number; text: string }[] = [];
        if (body.startsWith("(")) {
          format = "YRC";
          let wm: RegExpExecArray | null;
          while ((wm = yrcWordRe.exec(body))) {
            const ws = Number(wm[1]);
            const wd = Number(wm[2]);
            words.push({ startMs: ws, endMs: ws + wd, text: wm[3] });
          }
        } else {
          format = "QRC";
          let wm: RegExpExecArray | null;
          while ((wm = qrcWordRe.exec(body))) {
            const ws = Number(wm[2]);
            const wd = Number(wm[3]);
            words.push({ startMs: ws, endMs: ws + wd, text: wm[1] });
          }
        }
        lines.push({
          startMs,
          endMs: startMs + dur,
          text: words.length ? words.map((w) => w.text).join("") : body,
          words,
          bg: false,
          duet: false,
          translation: false,
          roman: false,
        });
        continue;
      }
      const lm = row.match(lrcRe);
      if (lm) {
        const startMs = parseTimeMs(lm[1]);
        const body = lm[2];
        const words: { startMs: number; endMs: number; text: string }[] = [];
        if (body.includes("<")) {
          const matches = [...body.matchAll(elrcWordRe)];
          for (let i = 0; i < matches.length; i++) {
            const ws = parseTimeMs(matches[i][1]);
            const nextWs = matches[i + 1]
              ? parseTimeMs(matches[i + 1][1])
              : null;
            if (ws !== null && matches[i][2]) {
              words.push({
                startMs: ws,
                endMs: nextWs ?? ws + 300,
                text: matches[i][2],
              });
            }
          }
          if (words.length >= 2) format = "Enhanced LRC";
        }
        if (format === "TXT") format = "LRC";
        const plain = words.length
          ? words.map((w) => w.text).join("")
          : body.trim();
        if (plain) {
          lines.push({
            startMs,
            endMs: words.length ? words[words.length - 1].endMs : null,
            text: plain,
            words,
            bg: false,
            duet: false,
            translation: false,
            roman: false,
          });
        }
      } else {
        lines.push({
          startMs: null,
          endMs: null,
          text: row,
          words: [],
          bg: false,
          duet: false,
          translation: false,
          roman: false,
        });
      }
    }
  }

  const primary = lines.filter((l) => !l.bg && l.text.trim().length > 0);
  const lineCount = primary.length;
  const charCount = primary.reduce(
    (sum, l) => sum + l.text.replace(/\s+/g, "").length,
    0,
  );
  const isInstrumental = isInstrumentalText(primary.map((l) => l.text));
  const hasRealLyrics = lineCount > 0 && !isInstrumental;

  const timedPrimary = primary.filter((l) => l.startMs !== null);
  const validWordLine = (l: ParsedLine) =>
    l.words.length >= 2 &&
    l.words.every((w) => w.startMs <= w.endMs) &&
    l.words.every(
      (w, idx) =>
        idx === 0 ||
        (l.words[idx - 1].startMs <= w.startMs &&
          l.words[idx - 1].endMs <= w.endMs),
    );
  const wordTimedCount = timedPrimary.filter(validWordLine).length;
  const granularity: LyricsGranularity =
    timedPrimary.length === 0
      ? "plain"
      : wordTimedCount * 10 >= timedPrimary.length * 8
        ? "word"
        : "line";

  let anomalyCount = 0;
  let hasSevereAnomaly = false;
  let validLineTimed = 0;
  let validEndLines = 0;
  let validKaraokeLines = 0;
  let totalWords = 0;
  let positiveWords = 0;
  let prevStart = -1;
  let minStart = Infinity;
  let maxEnd = 0;
  const overrunLimit =
    trackDurationMs && trackDurationMs > 0
      ? trackDurationMs + 15_000
      : Infinity;

  for (const l of primary) {
    if (l.startMs !== null) {
      if (l.startMs < 0 || l.startMs < prevStart || l.startMs > overrunLimit) {
        anomalyCount++;
        hasSevereAnomaly = true;
      } else {
        validLineTimed++;
      }
      prevStart = Math.max(prevStart, l.startMs);
      minStart = Math.min(minStart, l.startMs);
    }
    const effEnd =
      l.endMs ??
      (l.words.length ? Math.max(...l.words.map((w) => w.endMs)) : null);
    if (effEnd !== null) {
      if (
        effEnd < 0 ||
        (l.startMs !== null && effEnd < l.startMs) ||
        effEnd > overrunLimit
      ) {
        anomalyCount++;
        hasSevereAnomaly = true;
      } else if (l.startMs !== null) {
        validEndLines++;
      }
      maxEnd = Math.max(maxEnd, effEnd);
    } else if (l.startMs !== null) {
      maxEnd = Math.max(maxEnd, l.startMs);
    }
    if (l.words.length > 0) {
      const ok = validWordLine(l);
      const badBound = l.words.some(
        (w) => w.startMs < 0 || w.endMs > overrunLimit,
      );
      if (!ok || badBound) {
        anomalyCount++;
        if (badBound) hasSevereAnomaly = true;
      }
      totalWords += l.words.length;
      positiveWords += l.words.filter((w) => w.endMs > w.startMs).length;
      const wordChars = l.words
        .map((w) => w.text)
        .join("")
        .replace(/\s+/g, "").length;
      const lineChars = l.text.replace(/\s+/g, "").length;
      if (ok && !badBound && wordChars * 10 >= lineChars * 8) {
        validKaraokeLines++;
      }
    }
  }

  if (
    granularity === "word" &&
    totalWords >= 4 &&
    positiveWords * 2 < totalWords
  ) {
    anomalyCount++;
    hasSevereAnomaly = true;
  }

  const timingCoverage =
    granularity === "plain" || lineCount === 0
      ? 0
      : granularity === "word"
        ? validKaraokeLines / lineCount
        : validLineTimed / lineCount;
  const timingCoverageBucket = Math.min(20, Math.floor(timingCoverage * 20));

  const endTimingCoverage =
    granularity === "plain" || timedPrimary.length === 0
      ? 0
      : validEndLines / timedPrimary.length;
  const endTimingCoverageBucket = Math.min(
    10,
    Math.floor(endTimingCoverage * 10),
  );

  const spanRatio =
    trackDurationMs &&
    trackDurationMs > 0 &&
    timedPrimary.length > 0 &&
    Number.isFinite(minStart)
      ? Math.max(
          0,
          Math.min(1.2, (maxEnd - Math.max(0, minStart)) / trackDurationMs),
        )
      : null;

  const anomalyRate = lineCount > 0 ? anomalyCount / lineCount : 0;
  const anomalyBucket =
    anomalyCount === 0
      ? 0
      : anomalyRate <= 0.05
        ? 1
        : anomalyRate <= 0.1
          ? 2
          : 3;
  const timelineHealthy = !hasSevereAnomaly && anomalyRate <= 0.1;

  const bodyComplete =
    trackDurationMs && trackDurationMs >= 60_000
      ? lineCount >= 4 &&
        charCount >= 20 &&
        (spanRatio === null || spanRatio >= 0.3)
      : lineCount >= 1 && charCount >= 1;
  const spanHealthy = spanRatio === null || spanRatio >= 0.55;

  const hasBackgroundVocals = lines.some((l) => l.bg);
  const hasDuet = lines.some((l) => l.duet);
  const structuralRichness = Number(hasBackgroundVocals) + Number(hasDuet);

  const secondaryThreshold = Math.min(
    lineCount,
    Math.max(1, Math.floor((lineCount + 3) / 4)),
  );
  const trCount = primary.filter((l) => l.translation).length;
  const rmCount = primary.filter((l) => l.roman).length;
  const hasTranslation = lineCount > 0 && trCount >= secondaryThreshold;
  const hasRomanization = lineCount > 0 && rmCount >= secondaryThreshold;
  const secondaryRichness = Number(hasTranslation) + Number(hasRomanization);
  const secondaryCov =
    secondaryRichness === 0 || lineCount === 0
      ? 0
      : ((hasTranslation ? trCount / lineCount : 0) +
          (hasRomanization ? rmCount / lineCount : 0)) /
        secondaryRichness;
  const secondaryCoverageBucket = Math.min(4, Math.floor(secondaryCov * 4));

  return {
    granularity,
    format,
    isInstrumental,
    hasRealLyrics,
    timelineHealthy,
    bodyComplete,
    spanHealthy,
    timingCoverageBucket,
    endTimingCoverageBucket,
    anomalyBucket,
    structuralRichness,
    secondaryRichness,
    secondaryCoverageBucket,
    hasBackgroundVocals,
    hasDuet,
    hasTranslation,
    hasRomanization,
    lineCount,
    timingAnomalyCount: anomalyCount,
  };
}

function granularityRank(g: LyricsGranularity): number {
  return g === "word" ? 2 : g === "line" ? 1 : 0;
}

/** Positive if `a` is higher quality than `b`. */
export function compareQuality(
  a: LyricsQualityProfile,
  b: LyricsQualityProfile,
): number {
  const diff = (x: number, y: number) => x - y;
  return (
    diff(Number(a.hasRealLyrics), Number(b.hasRealLyrics)) ||
    diff(Number(a.timelineHealthy), Number(b.timelineHealthy)) ||
    diff(Number(a.bodyComplete), Number(b.bodyComplete)) ||
    diff(granularityRank(a.granularity), granularityRank(b.granularity)) ||
    diff(a.timingCoverageBucket, b.timingCoverageBucket) ||
    diff(a.endTimingCoverageBucket, b.endTimingCoverageBucket) ||
    diff(b.anomalyBucket, a.anomalyBucket) || // lower anomaly bucket wins
    diff(Number(a.spanHealthy), Number(b.spanHealthy)) ||
    diff(a.structuralRichness, b.structuralRichness) ||
    diff(a.secondaryRichness, b.secondaryRichness) ||
    diff(a.secondaryCoverageBucket, b.secondaryCoverageBucket)
  );
}

export type RankedCandidate = {
  source: string;
  match: CandidateScore;
  verifiedQuality?: LyricsQualityProfile;
};

/** Comparator for `Array.prototype.sort` (negative means `a` comes first). */
export function compareRankedCandidates(
  a: RankedCandidate,
  b: RankedCandidate,
): number {
  if (a.match.passesAutomaticGate !== b.match.passesAutomaticGate) {
    return a.match.passesAutomaticGate ? -1 : 1;
  }
  if (a.match.sameRecording !== b.match.sameRecording) {
    return a.match.sameRecording ? -1 : 1;
  }
  // Only compare verified lyrics quality when BOTH candidates have been fetched & parsed!
  if (a.verifiedQuality && b.verifiedQuality) {
    const q = compareQuality(b.verifiedQuality, a.verifiedQuality);
    if (q !== 0) return q;
  }
  if (Math.abs(b.match.score - a.match.score) >= 0.01) {
    return b.match.score - a.match.score;
  }
  const pa = SOURCE_PRIORITY[a.source] ?? 99;
  const pb = SOURCE_PRIORITY[b.source] ?? 99;
  return pa - pb;
}

/** Bounded in-memory LRU cache for verified lyrics & enriched candidate details. */
export class LruCache<K, V> {
  private readonly map = new Map<K, V>();
  private readonly max: number;
  constructor(max = 64) {
    this.max = max;
  }
  get(key: K): V | undefined {
    const val = this.map.get(key);
    if (val === undefined) return undefined;
    this.map.delete(key);
    this.map.set(key, val);
    return val;
  }
  set(key: K, value: V): void {
    if (this.map.has(key)) this.map.delete(key);
    while (this.map.size >= this.max) {
      const oldest = this.map.keys().next().value;
      if (oldest === undefined) break;
      this.map.delete(oldest);
    }
    this.map.set(key, value);
  }
}

/** Run async provider tasks with bounded concurrency and per-task timeout. */
export async function runWithConcurrency<T>(
  items: T[],
  limit: number,
  timeoutMs: number,
  worker: (item: T) => Promise<void>,
  isCancelled: () => boolean,
  onTimeout?: (item: T) => void,
): Promise<void> {
  let cursor = 0;
  const workers = Array.from(
    { length: Math.min(limit, items.length) },
    async () => {
      while (!isCancelled()) {
        const idx = cursor++;
        if (idx >= items.length) break;
        const item = items[idx];
        let timer: ReturnType<typeof setTimeout> | undefined;
        let timedOut = false;
        try {
          await Promise.race([
            worker(item),
            new Promise<void>((resolve) => {
              timer = setTimeout(() => {
                timedOut = true;
                resolve();
              }, timeoutMs);
            }),
          ]);
          if (timedOut && !isCancelled()) {
            onTimeout?.(item);
          }
        } finally {
          if (timer !== undefined) clearTimeout(timer);
        }
      }
    },
  );
  await Promise.allSettled(workers);
}

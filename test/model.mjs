import assert from "node:assert/strict";
import test from "node:test";
import { filter, diff, title, groupTracks, refreshDraft, syncOpenedTrack } from "../ui/model.ts";

const a = {
  path: "D:\\音乐\\Ocean.flac",
  fields: { artist: "甲", title: "海岸", album: "Tide", genre: "Ambient" },
  cover: "image",
  embedded: false,
};
const b = {
  path: "D:\\音乐\\Field.m4a",
  fields: { artist: "乙" },
  cover: "",
  embedded: true,
};

test("a new file version retains independent edits and rejects conflicting changes", () => {
  const base = { ...a, stamp: "old" };
  const draft = { ...base, fields: { ...base.fields, title: "Mine", genre: "" } };
  const latest = { ...base, stamp: "new", fields: { ...base.fields, album: "Updated" } };
  const kept = refreshDraft(base, draft, latest);
  assert.equal(kept.stamp, "new");
  assert.equal(kept.fields.album, "Updated");
  assert.deepEqual(diff(latest, kept), { title: "Mine", genre: "" });
  assert.equal(refreshDraft(base, draft, { ...latest, fields: { ...latest.fields, title: "Other" } }), undefined);
  assert.equal(refreshDraft(base, { ...draft, photoEdits: [{ index: 0 }] }, latest), undefined);
  assert.equal(refreshDraft(base, { ...draft, cover: "mine" }, { ...latest, cover: "theirs" }), undefined);
  assert.equal(refreshDraft(base, draft, b), undefined);
});

test("open updates stale sidebar entries without caching full artwork or lyrics", () => {
  const tracks = [{ ...a, stamp: "old", thumbKey: "old-art" }, b];
  assert.equal(syncOpenedTrack(tracks, tracks[0]), tracks);
  const next = syncOpenedTrack(tracks, {
    ...a, stamp: "new", fields: { title: "Fresh", comment: "note", lyrics: "sample" },
  });
  assert.equal(next[1], b);
  assert.equal(next[0].stamp, "new");
  assert.equal(next[0].thumbKey, undefined);
  assert.equal(next[0].cover, "");
  assert.deepEqual(next[0].fields, { title: "Fresh" });
});

test("local search intersects terms across tags and filenames", () => {
  assert.deepEqual(filter([a, b], "  甲 AMBIENT ocean  ", 0), [a]);
  assert.deepEqual(filter([a, b], "海岸 乙", 0), []);
  assert.deepEqual(filter([a, b], "", 1), [b]);
  assert.deepEqual(filter([a, b], "", 2), [b]);
  assert.deepEqual(filter([a, b], "", 3), [a]);
});

test("artist lists combine spelling variants and put untagged songs last", () => {
  const artist = (name) => ({ ...a, fields: { artist: name } });
  const first = artist(" Band 2 ");
  const second = { ...artist("band 2"), thumbKey: "art" };
  const groups = groupTracks([b, artist(" "), artist("Band 10"), first, second], "artist", "en");
  assert.deepEqual(groups.map((g) => g.name), ["Band 2", "Band 10", "乙", ""]);
  assert.deepEqual(groups[0].tracks, [first, second]);
  assert.equal(groups[0].cover, second);
});

test("collaborations belong to each artist once with the corresponding embedded portrait", () => {
  const duet = {
    ...a,
    fields: { artist: "Alpha\nBeta / Alpha feat. Gamma & Delta、beta; Echo" },
    artistPhotos: [{kind:8, description:"Beta"}, {kind:7, description:"Alpha"}],
  };
  const groups = groupTracks([duet], "artist", "en");
  assert.deepEqual(groups.map(g => g.name), ["Alpha","Beta","Delta","Echo","Gamma"]);
  assert.ok(groups.every(g => g.tracks.length === 1 && g.tracks[0] === duet));
  assert.deepEqual(groups.map(g => g.portrait?.index), [1,0,undefined,undefined,undefined]);
});

test("album lists keep guest tracks together and distinguish namesakes", () => {
  const guest = { ...b, fields: { artist: "乙", albumArtist: "甲", album: "Tide" } };
  const other = { ...b, fields: { artist: "乙", album: "Tide" } };
  const groups = groupTracks([a, guest, other, b], "album", "zh-CN");
  assert.equal(groups.length, 3);
  assert.deepEqual(groups.find((g) => g.artist === "甲").tracks, [a, guest]);
  assert.deepEqual(groups.find((g) => g.artist === "乙").tracks, [other]);
  assert.deepEqual(groups.at(-1).tracks, [b]);
});

test("display fallback never becomes a tag without an edit", () => {
  assert.equal(title(b), "Field");
  assert.deepEqual(diff(b, { ...b, fields: { artist: "", title: "" } }), {
    artist: "",
  });
  assert.deepEqual(diff(a, { ...a, fields: { ...a.fields, album: "潮汐" } }), {
    album: "潮汐",
  });
});

import {
  clock,
  lyricRows,
  markLine,
  lrcRoles,
  mergeLrcRows,
  rememberLrcRoles,
} from "../ui/lyrics/lrc.ts";

test("same-time roles use script and phonetic evidence, preserving parallel voices", () => {
  const classify = (...rows) =>
    lrcRoles(rows.map((s) => "[00:01]" + s).join("\n"));
  assert.deepEqual(classify("きみ", "你", "kimi wa", "ぼく"), [
    "original",
    "translation",
    "roman",
    "original",
  ]);
  assert.deepEqual(classify("你好", "nǐ hǎo", "hello"), [
    "original",
    "roman",
    "translation",
  ]);
  assert.deepEqual(classify("测试", "ce4 shi4"), ["original", "roman"]);
  assert.deepEqual(classify("우리", "uri"), ["original", "roman"]);
  assert.deepEqual(classify("かな", "English text"), [
    "original",
    "translation",
  ]);
  assert.deepEqual(classify("甲", "<00:01.0>か<00:01.5>な", "<00:01.0>B"), [
    "translation",
    "original",
    "original",
  ]);
  assert.deepEqual(lrcRoles("[00:01.1]A\n[00:01.100]甲\n[00:01.101]乙"), [
    "original",
    "translation",
    "original",
  ]);
});

test("explicit roles survive LRC rendering and take precedence over script guesses", () => {
  const value = "[00:01.000]甲\n[00:01.000]jia";
  const rows = ["甲", "jia"].map((text) => ({
    words: [{ start: 1000, end: null, text }],
    translation: "",
    roman: "",
  }));
  assert.equal(mergeLrcRows(value, rows)[0].translation, "jia");
  rememberLrcRoles(value, [{ translation: "", roman: "jia" }]);
  assert.deepEqual(lrcRoles(value), ["original", "roman"]);
  assert.deepEqual(mergeLrcRows(value, rows), [{ ...rows[0], roman: "jia" }]);
  assert.deepEqual(lrcRoles(value + " "), ["original", "translation"]);
  const unsorted = "[00:02.000]A\n" + value;
  rememberLrcRoles(unsorted, [
    { translation: "", roman: "" },
    { translation: "", roman: "jia" },
  ]);
  const later = { ...rows[0], words: [{ start: 2000, end: null, text: "A" }] };
  assert.deepEqual(mergeLrcRows(unsorted, [...rows, later]), [
    { ...rows[0], roman: "jia" },
    later,
  ]);
});

test("LRC cues round across minute boundaries and preserve metadata and repeated tags", () => {
  assert.equal(clock(59.999), "01:00.00");
  assert.equal(clock(6000.02), "100:00.02");
  const text = "[ar:甲]\r\n\r\n第一行\r\n[00:02.123][00:09]第二行\r\n";
  const rows = lyricRows(text);
  assert.deepEqual(
    rows.map((row) => row.index),
    [2, 3],
  );
  const first = markLine(text, rows[0].index, 0);
  assert.equal(
    markLine(first, rows[1].index, 3.25),
    "[ar:甲]\r\n\r\n[00:00.00]第一行\r\n[00:03.25][00:09]第二行\r\n",
  );
});

import { file, sortTracks } from "../ui/model.ts";
test("path sorting keeps stable title ties and ascending file tie breakers", () => {
  const first = { path: "a/b\\2.flac", fields: { title: "B" } };
  const second = { path: "b\\a/2.flac", fields: { title: "A" } };
  const other = { path: "10.flac", fields: { title: "a" } };
  const empty = { path: ".flac", fields: {} };
  assert.equal(file(first.path), "2.flac");
  assert.equal(file(second.path), "2.flac");
  const rows = [first, second, other];
  assert.deepEqual(sortTracks(rows, "file", true, "en"), [other, second, first]);
  assert.deepEqual(sortTracks(rows, "title", false, "en"), [second, other, first]);
  assert.deepEqual(sortTracks([empty, ...rows], "title", true, "en"), [...rows, empty]);
});
test("sort tracks numerically, keep missing tags last and preserve library order", () => {
  const tracks = [
    { ...a, path: "10.flac", seconds: 25 },
    { ...b, path: "2.flac", seconds: 60 },
  ];
  for (const [key, desc] of [
    ["file", false],
    ["seconds", true],
  ]) {
    assert.deepEqual(sortTracks(tracks, key, desc, "en"), [
      tracks[1],
      tracks[0],
    ]);
  }
  assert.deepEqual(sortTracks(tracks, "album", true, "zh-CN"), tracks);
  assert.equal(tracks[0].path, "10.flac");
});

import {
  history,
  newCue,
  segment,
  shift,
  stamp,
  wordsOf,
} from "../ui/studio/score.ts";
test("word timing advances without mutating undo snapshots", () => {
  const empty = { line: 0, word: 0, lines: [newCue("A B"), newCue("C")] };
  const split = segment(empty, ["A ", "B"]);
  assert.equal(wordsOf(split.lines[0]), "A B");
  const first = stamp(split, 1250);
  assert.equal(first.word, 1);
  assert.equal(stamp(first, 1249), first);
  const second = stamp(first, 2400);
  assert.equal(second.line, 1);
  assert.equal(second.word, 0);
  assert.equal(second.lines[0].words[0].end, 2400);
  assert.equal(first.lines[0].words[0].end, null);
  const state = history(
    { past: [], now: first, future: [] },
    { type: "edit", score: second },
  );
  const undone = history(state, { type: "undo" });
  assert.equal(undone.now, first);
  assert.equal(history(undone, { type: "redo" }).now, second);
  const moved = shift(second, -50);
  assert.equal(moved.lines[0].words[0].start, 1200);
  assert.equal(moved.lines[1].words[0].start, null);
});

import {
  annotated,
  moveWord,
  splitWord,
  joinWord,
  arrange,
} from "../ui/studio/score.ts";
test("annotated imports keep both voices, secondary text and custom word breaks", () => {
  const [cue] = annotated("<>A/B|one|two", "both", false, "|", "/", true);
  assert.ok(cue.bg && cue.duet);
  assert.equal(cue.translation, "two");
  assert.equal(cue.roman, "one");
  assert.deepEqual(
    cue.words.map((w) => w.text),
    ["A", "B"],
  );
  assert.equal(
    annotated("A\nT\nB\nU", "translation", true, "|", "/", false)[1]
      .translation,
    "U",
  );
});
test("local splits, moves, line breaks and merges preserve timing slots and project metadata", () => {
  const cue = newCue("AB");
  cue.words[0] = { text: "AB", start: 100, end: 300 };
  const s = { lines: [cue], word: 0, line: 0, metadata: [["artists", "B"]] };
  const split = splitWord(s, 1);
  const moved = moveWord(split, -1);
  assert.equal(wordsOf(moved.lines[0]), "BA");
  assert.equal(moved.lines[0].words[0].start, 100);
  assert.deepEqual(joinWord({ ...split, word: 0 }), s);
  const broken = arrange(split, "break");
  assert.equal(broken.lines[1].words[0].start, 200);
  const copied = arrange(broken, "copy");
  assert.equal(copied.lines[2].words[0].start, null);
  assert.equal(new Set(copied.lines.map((row) => row.rowId)).size, 3);
  assert.equal(broken.lines[0].rowId, cue.rowId);
  assert.deepEqual(arrange({ ...broken, line: 0 }, "join").lines, split.lines);
  assert.equal(cue.words[0].text, "AB");
});

import { spectrum, waveformPeaks } from "../ui/studio/spectrum.ts";
test("waveform preserves absolute peaks across full and partial 10 ms bins", () => {
  const samples = new Float32Array(241);
  samples[119] = -0.75;
  samples[120] = 0.25;
  samples[240] = -1;
  assert.deepEqual([...waveformPeaks(samples)], [0.75, 0.25, 1]);
  assert.equal(waveformPeaks(new Float32Array()).length, 0);
});
test("spectrum maps a 750 Hz test signal to bin 16 and silence to zero", () => {
  const signal = Float32Array.from({ length: 256 }, (_, i) =>
    Math.sin((2 * Math.PI * i * 750) / 12000),
  );
  const bins = spectrum(signal, 0);
  assert.equal(bins.indexOf(Math.max(...bins)), 16);
  assert.ok(!spectrum(signal, 256).some(Boolean));
});

test("explicit releases and annotated rests leave gaps", () => {
  const lines = annotated("A^/B", "single", false, "|", "/", false, true);
  assert.equal(lines[0].words[1].rest, true);
  const score = { line: 0, word: 0, lines };
  const marked = stamp(stamp(stamp(score, 100), 200), 350);
  assert.equal(marked.lines[0].words[0].end, 200);
  assert.equal(marked.lines[0].words[2].start, 350);
  const released = stamp({ ...marked, word: 1 }, 250);
  assert.equal(released.lines[0].words[0].end, 200);
});

import { lyricUnits, splitLines } from "../ui/studio/score.ts";

test("automatic splitting preserves mixed scripts, punctuation and timing boundaries", () => {
  const text = "「你好！」 Don't café e\u0301lan かな 한글👩‍💻";
  assert.deepEqual(lyricUnits(text), [
    "「你",
    "好！」 ",
    "Don't ",
    "café ",
    "e\u0301lan ",
    "か",
    "な ",
    "한",
    "글",
    "👩‍💻",
  ]);
  const cue = { ...newCue("甲乙"), translation: "A" };
  cue.words[0] = { text: "甲乙", start: 123, end: 500 };
  const [split] = splitLines([cue]);
  assert.deepEqual(split.words, [
    { text: "甲", start: 123, end: null },
    { text: "乙", start: null, end: 500 },
  ]);
  assert.equal(split.translation, "A");
  assert.equal(splitLines([split])[0], split);
  assert.equal(cue.words.length, 1);
});

import { previewCovers } from "../ui/model.ts";
test("preview artwork skips conflicting albums, artists and timings without modifying results", () => {
  const row = {
    fields: { title: "Demo", artist: "Singer", album: "A" },
    seconds: 180,
    image: "",
  };
  const source = { ...row, image: "cover" };
  const live = {
    ...source,
    fields: { ...row.fields, album: "Live" },
    image: "live",
  };
  const missing = { ...row, fields: { ...row.fields, album: "" } };
  assert.deepEqual(
    previewCovers([
      row,
      source,
      live,
      missing,
      { ...row, seconds: 200 },
      { ...row, fields: { ...row.fields, artist: "Other" } },
    ]),
    ["cover", undefined, undefined, undefined, undefined, undefined],
  );
  assert.equal(row.image, "");
});

import { hasCover, mergeTracks, pickCandidateFields } from "../ui/model.ts";

test("missing cover filter and fill-missing selection share coverState semantics", () => {
  const ready = { ...a, path: "1.flac", cover: "", thumbKey: "key", coverState: "ready" };
  const unreadable = { ...b, path: "2.flac", cover: "", coverState: "unreadable" };
  const pending = { ...b, path: "3.flac", cover: "", coverState: "pending" };
  const missing = { ...b, path: "4.flac", cover: "", coverState: "none" };
  const all = [ready, unreadable, pending, missing];

  assert.equal(hasCover(ready), true);
  assert.equal(hasCover(unreadable), true);
  assert.equal(hasCover(pending), true);
  assert.equal(hasCover(missing), false);
  assert.deepEqual(filter(all, "", 2), [missing]);

  const candidate = {
    fields: { title: "新标题", artist: "新歌手" },
    image: "https://example.com/cover.jpg",
  };
  // Fill-missing must NOT auto-select cover for unreadable or pending tracks.
  assert.deepEqual(pickCandidateFields(unreadable, candidate, true), ["title"]);
  assert.deepEqual(pickCandidateFields(pending, candidate, true), ["title"]);
  assert.deepEqual(pickCandidateFields(missing, candidate, true), [
    "title",
    "cover",
  ]);
  // Select-all still allows replacing unreadable cover explicitly.
  assert.deepEqual(pickCandidateFields(unreadable, candidate, false), [
    "title",
    "artist",
    "cover",
  ]);

  const updated = { ...unreadable, fields: { ...unreadable.fields, title: "已更新" } };
  const merged = mergeTracks(all, [updated]);
  assert.equal(merged.length, 4);
  assert.equal(merged[0], ready);
  assert.equal(merged[1], updated);
  assert.equal(merged[2], pending);
  assert.equal(merged[3], missing);
});

import {
  ConcurrencyLimiter,
  LruCache,
  compareQuality,
  compareRankedCandidates,
  evaluateLyricsQuality,
  evaluateParsedLyricsQuality,
  runWithConcurrency,
  scoreCandidate,
  splitArtists,
  versionTokens,
} from "../ui/lookup/matching.ts";
import { mergeEnrichedSelection } from "../ui/model.ts";

test("matching engine handles multi-artist, version conflicts, ISRC and recording IDs", () => {
  const artist = "30年前，50年后";
  const credits = artist + "\nTyler, The Creator";
  assert.deepEqual(splitArtists(credits), [artist, "Tyler, The Creator"]);
  assert.equal(groupTracks([{ ...a, fields: { artist } }], "artist", "zh")[0].name, artist);
  assert.deepEqual(splitArtists("Alpha / Beta feat. Gamma & Alpha"), [
    "Alpha",
    "Beta",
    "Gamma",
  ]);
  assert.deepEqual(
    [...versionTokens("Demo Song (Live 现场版) [Remix]")].sort(),
    ["demo", "live", "remix"],
  );

  const query = {
    title: "Starlight",
    artists: ["Alpha", "Beta"],
    album: "Night Sky",
    durationMs: 210_000,
    externalIds: { isrc: "USABC2400001", ncmMusicId: "1001" },
  };

  const exact = scoreCandidate(query, {
    id: "1001",
    source: "网易云音乐",
    fields: { title: "Starlight", artist: "Alpha / Beta", album: "Night Sky" },
    seconds: 210,
    externalIds: { isrc: "USABC2400001", ncmMusicId: "1001" },
  });
  assert.equal(exact.sameRecording, true);
  assert.equal(exact.passesAutomaticGate, true);
  assert.equal(exact.confidence, "exact");

  // Live version conflicts with studio recording even with identical duration
  const live = scoreCandidate(query, {
    id: "2002",
    source: "QQ音乐",
    fields: {
      title: "Starlight (Live)",
      artist: "Alpha / Beta",
      album: "Night Sky",
    },
    seconds: 210,
  });
  assert.equal(live.versionConflict, true);
  assert.equal(live.passesAutomaticGate, false);
  assert.equal(live.confidence, "conflict");

  // Multi-artist conflict rejects mismatched duet collaborator
  const wrongCollab = scoreCandidate(query, {
    id: "3003",
    source: "QQ音乐",
    fields: { title: "Starlight", artist: "Alpha / Other", album: "Night Sky" },
    seconds: 210,
  });
  assert.equal(wrongCollab.artistConflict, true);
  assert.equal(wrongCollab.passesAutomaticGate, false);

  const alias = scoreCandidate(query, {
    id: "1", source: "MusicBrainz", seconds: 210,
    fields: { title: "星光 (又名 Starlight)", artist: "甲 (aka Alpha) / Beta" },
  });
  assert.equal(alias.confidence, "high");
  const unrelated = scoreCandidate(query, {
    id: "8", source: "MusicBrainz", seconds: 210,
    fields: { title: "Starlight", artist: "Other", album: "Night Sky" },
    externalIds: query.externalIds,
  });
  assert.equal(unrelated.sameRecording, false);
  assert.equal(unrelated.passesAutomaticGate, false);
  assert.equal(versionTokens("Starlight (Official Video)").size, 0);
  const sharedAlbum = scoreCandidate({...query, externalIds: { albumId: "7" }}, {
    id: "7", source: "MusicBrainz", seconds: 210,
    fields: {title: "Starlight"}, externalIds: {albumId: "7"},
  });
  assert.equal(sharedAlbum.sameRecording, false);

  // ISRC conflict hard-rejects even if title/artist match
  const wrongIsrc = scoreCandidate(query, {
    id: "4004",
    source: "Unison",
    fields: { title: "Starlight", artist: "Alpha / Beta", album: "Night Sky" },
    seconds: 210,
    externalIds: { isrc: "USXYZ2499999" },
  });
  assert.equal(wrongIsrc.isrcConflict, true);
  assert.equal(wrongIsrc.passesAutomaticGate, false);
});

test("lyrics quality evaluation handles single-quoted and namespaced TTML consistently with parsed documents", () => {
  const singleQuotedNamespacedTtml = `<?xml version='1.0' encoding='UTF-8'?>
  <tt:tt xmlns:tt='http://www.w3.org/ns/ttml' xmlns:ttm='http://www.w3.org/ns/ttml#metadata'>
    <tt:body><tt:div>
      <tt:p begin='00:01.000' end='00:04.000'><tt:span begin='00:01.000' end='00:02.500'>One </tt:span><tt:span begin='00:02.500' end='00:04.000'>two</tt:span><tt:span ttm:role='x-translation'>一二</tt:span></tt:p>
      <tt:p begin='00:05.000' end='00:08.000'><tt:span begin='00:05.000' end='00:06.500'>Three </tt:span><tt:span begin='00:06.500' end='00:08.000'>four</tt:span><tt:span ttm:role='x-translation'>三四</tt:span></tt:p>
      <tt:p begin='00:10.000' end='00:14.000'><tt:span begin='00:10.000' end='00:12.000'>Five </tt:span><tt:span begin='00:12.000' end='00:14.000'>six</tt:span><tt:span ttm:role='x-translation'>五六</tt:span></tt:p>
      <tt:p begin='00:15.000' end='00:20.000'><tt:span begin='00:15.000' end='00:17.500'>Seven </tt:span><tt:span begin='00:17.500' end='00:20.000'>eight</tt:span><tt:span ttm:role='x-translation'>七八</tt:span></tt:p>
    </tt:div></tt:body>
  </tt:tt>`;
  const fromRaw = evaluateLyricsQuality(singleQuotedNamespacedTtml, 30_000);
  const fromParsed = evaluateParsedLyricsQuality(
    {
      format: "TTML",
      lines: [
        {
          words: [
            { text: "One ", start: 1000, end: 2500 },
            { text: "two", start: 2500, end: 4000 },
          ],
          translation: "一二",
          roman: "",
          duet: false,
          bg: false,
        },
        {
          words: [
            { text: "Three ", start: 5000, end: 6500 },
            { text: "four", start: 6500, end: 8000 },
          ],
          translation: "三四",
          roman: "",
          duet: false,
          bg: false,
        },
        {
          words: [
            { text: "Five ", start: 10000, end: 12000 },
            { text: "six", start: 12000, end: 14000 },
          ],
          translation: "五六",
          roman: "",
          duet: false,
          bg: false,
        },
        {
          words: [
            { text: "Seven ", start: 15000, end: 17500 },
            { text: "eight", start: 17500, end: 20000 },
          ],
          translation: "七八",
          roman: "",
          duet: false,
          bg: false,
        },
      ],
    },
    30_000,
  );
  assert.deepEqual(fromRaw, fromParsed);
  assert.equal(fromRaw.granularity, "word");
  assert.equal(fromRaw.hasTranslation, true);
  assert.equal(fromRaw.timelineHealthy, true);
});

test("lyrics quality evaluation distinguishes verified content, timing anomalies and preserves strict transitivity", () => {
  const wordTtml = `<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
    <p begin="00:01.000" end="00:04.000"><span begin="00:01.000" end="00:02.500">One </span><span begin="00:02.500" end="00:04.000">two</span><span ttm:role="x-translation">一二</span></p>
    <p begin="00:05.000" end="00:08.000"><span begin="00:05.000" end="00:06.500">Three </span><span begin="00:06.500" end="00:08.000">four</span><span ttm:role="x-translation">三四</span></p>
    <p begin="00:10.000" end="00:14.000"><span begin="00:10.000" end="00:12.000">Five </span><span begin="00:12.000" end="00:14.000">six</span><span ttm:role="x-translation">五六</span></p>
    <p begin="00:15.000" end="00:20.000"><span begin="00:15.000" end="00:17.500">Seven </span><span begin="00:17.500" end="00:20.000">eight</span><span ttm:role="x-translation">七八</span></p>
  </div></body></tt>`;
  const lineLrc =
    "[00:01.00]One two\n[00:05.00]Three four\n[00:10.00]Five six\n[00:15.00]Seven eight";
  const brokenLrc = "[00:10.00]Late\n[00:02.00]Out of order\n[05:00.00]Overrun";
  const instrumental = "[00:00.00]纯音乐，请欣赏";

  assert.equal(evaluateLyricsQuality("[0,100]A(0,0)B(0,0)").granularity, "line");
  assert.equal(evaluateLyricsQuality("[0,100]A(0,50)B(50,50)\nUntimed").granularity, "line");
  const pWord = evaluateLyricsQuality(wordTtml, 30_000);
  const pLine = evaluateLyricsQuality(lineLrc, 30_000);
  const pBroken = evaluateLyricsQuality(brokenLrc, 30_000);
  const pInst = evaluateLyricsQuality(instrumental, 30_000);

  assert.equal(pWord.granularity, "word");
  assert.equal(pWord.hasTranslation, true);
  assert.equal(pWord.timelineHealthy, true);
  assert.equal(pLine.granularity, "line");
  assert.equal(pBroken.timelineHealthy, false);
  assert.equal(pInst.isInstrumental, true);
  assert.equal(pInst.hasRealLyrics, false);
  assert.ok(compareQuality(pWord, pLine) > 0);
  assert.ok(compareQuality(pLine, pBroken) > 0);

  // Recording match gate outranks a version-conflicting word-synced candidate
  const query = { title: "Song", artists: ["Singer"], album: "LP", durationMs: 30_000 };
  const studioMatch = scoreCandidate(query, {
    id: "1",
    source: "LRCLIB",
    fields: { title: "Song", artist: "Singer", album: "LP" },
    seconds: 30,
  });
  const liveMatch = scoreCandidate(query, {
    id: "2",
    source: "AMLL",
    fields: { title: "Song (Live)", artist: "Singer", album: "LP" },
    seconds: 30,
  });
  const ranked = [
    { source: "AMLL", match: liveMatch, verifiedQuality: pWord },
    { source: "LRCLIB", match: studioMatch, verifiedQuality: pLine },
  ].sort(compareRankedCandidates);
  assert.equal(ranked[0].source, "LRCLIB");

  // Strict transitivity across all 6 permutations of mixed verified/unverified candidates
  const mk = (id, score, verifiedQuality) => ({
    id,
    source: "LRCLIB",
    match: { ...studioMatch, score },
    verifiedQuality,
  });
  const itemA = mk("A", 0.9, pLine);
  const itemB = mk("B", 0.85, undefined);
  const itemC = mk("C", 0.8, pWord);
  const perms = [
    [itemA, itemB, itemC],
    [itemA, itemC, itemB],
    [itemB, itemA, itemC],
    [itemB, itemC, itemA],
    [itemC, itemA, itemB],
    [itemC, itemB, itemA],
  ];
  for (const perm of perms) {
    const order = [...perm].sort(compareRankedCandidates).map((x) => x.id);
    assert.deepEqual(order, ["A", "B", "C"]);
  }
});

test("async enrichment respects missing-only switch, coverState and manual toggles", () => {
  const draft = {
    fields: { title: "Song", composer: "Existing Composer", genre: "Rock" },
    cover: "",
    coverState: "unreadable",
  };
  const base = {
    fields: { title: "Song", artist: "Singer" },
    image: "",
  };
  const enriched = {
    fields: {
      title: "Song",
      artist: "Singer",
      composer: "Online Composer",
      genre: "Pop",
      lyricist: "Online Lyricist",
    },
    image: "https://coverartarchive.org/release/12345678-1234-1234-1234-1234567890ab/front-500",
  };
  // User clicked "只补缺失" while enrichment was in-flight: currentSelected = ["artist"]
  const missingResult = mergeEnrichedSelection(
    draft,
    base,
    enriched,
    ["artist"],
    true,
    new Set(),
  );
  // Only missing field "lyricist" is added; existing composer/genre and unreadable cover are NOT auto-selected!
  assert.deepEqual(missingResult.sort(), ["artist", "lyricist"]);

  // If user manually unchecked lyricist before arrival (or toggled cover), respect manual toggle
  const manualResult = mergeEnrichedSelection(
    { ...draft, coverState: "none" },
    base,
    enriched,
    ["artist"],
    true,
    new Set(["lyricist", "cover"]),
  );
  assert.deepEqual(manualResult, ["artist"]);
});

test("ConcurrencyLimiter enforces true in-flight bound across timeouts and overlapping batches", async () => {
  const cache = new LruCache(2);
  cache.set("a", 1);
  cache.set("b", 2);
  assert.equal(cache.get("a"), 1);
  cache.set("c", 3);
  assert.equal(cache.get("b"), undefined);
  assert.equal(cache.get("a"), 1);

  const limiter = new ConcurrencyLimiter(2);
  let active = 0;
  let maxActive = 0;
  const started = [];
  const timedOut = [];
  let batch1Cancelled = false;

  const batch1 = runWithConcurrency(
    ["b1-slow1", "b1-slow2", "b1-queued"],
    limiter,
    25,
    async (item) => {
      started.push(item);
      active++;
      maxActive = Math.max(maxActive, active);
      try {
        await new Promise((r) => setTimeout(r, 90));
      } finally {
        active--;
      }
    },
    () => batch1Cancelled,
    (item) => timedOut.push(item),
  );

  // Wait for batch1's 2 slow items to time out in UI while still holding real slots,
  // then cancel batch1 and immediately start batch2 on the SAME shared limiter.
  await new Promise((r) => setTimeout(r, 40));
  batch1Cancelled = true;

  const batch2 = runWithConcurrency(
    ["b2-1", "b2-2", "b2-3"],
    limiter,
    200,
    async (item) => {
      started.push(item);
      active++;
      maxActive = Math.max(maxActive, active);
      try {
        await new Promise((r) => setTimeout(r, 20));
      } finally {
        active--;
      }
    },
    () => false,
  );

  await Promise.all([batch1, batch2]);
  assert.ok(maxActive <= 2, `expected real in-flight <= 2, got ${maxActive}`);
  assert.deepEqual(timedOut.sort(), ["b1-slow1", "b1-slow2"]);
  assert.equal(started.includes("b1-queued"), false);
  assert.equal(limiter.activeCount, 0);
});

import { trackWindow } from "../ui/library/trackWindow.ts";
import { createThumbnailCache } from "../ui/library/thumbnails.ts";

test("10k rows keep a bounded window through jumps and search", () => {
  const tracks = Array.from({ length: 10000 }, (_, i) => ({
    ...a,
    path: `track-${i}.wav`,
  }));
  for (const top of [0, 345678, 699300]) {
    const { start, end, before, after } = trackWindow(tracks.length, top, 700);
    assert.ok(start * 70 <= top && end * 70 >= top + 700);
    assert.ok(end - start <= 23);
    assert.equal(before + (end - start) * 70 + after, 700000);
  }
  const hits = filter(tracks, "甲 track-9999", 0);
  assert.deepEqual(hits, [tracks[9999]]);
  assert.equal(trackWindow(hits.length, 699300, 700).start, 0);
  const edited = { ...hits[0], fields: { artist: "乙" } };
  assert.deepEqual(filter([edited], "甲", 0), []);
});

test("thumbnail requests coalesce, skip stale rows and limit concurrent reads", async () => {
  const reads = new Map();
  const subscribe = createThumbnailCache(
    (key) => new Promise((resolve) => reads.set(key, resolve)),
  );
  const seen = [];
  const cancel = subscribe("shared", () => seen.push("stale"));
  subscribe("shared", () => seen.push("visible"));
  cancel();
  for (let i = 1; i <= 3; i++) subscribe(String(i), () => {});
  subscribe("offscreen", () => {})();
  subscribe("next", () => {});
  assert.equal(reads.size, 4);
  reads.get("shared")(new ArrayBuffer(8));
  await Promise.resolve();
  assert.deepEqual(seen, ["visible"]);
  assert.ok(reads.has("next") && !reads.has("offscreen"));
  subscribe("shared", () => seen.push("cached"));
  assert.deepEqual(seen, ["visible", "cached"]);
});

test("thumbnail cache evicts by both count and bytes and retries failures", async () => {
  for (const [size, count] of [[8, 129], [512 * 1024, 9]]) {
    let reads = 0;
    const subscribe = createThumbnailCache(async () => {
      if (++reads === 1) throw new Error("missing");
      return new ArrayBuffer(size);
    });
    subscribe("0", () => {});
    await Promise.resolve();
    for (let i = 0; i < count; i++) {
      await new Promise((resolve) => subscribe(String(i), resolve));
    }
    await new Promise((resolve) => subscribe("0", resolve));
    assert.equal(reads, count + 2);
  }
});

test("failed portrait reads try alternate songs and stop after the row leaves", async () => {
  const calls = [];
  const subscribe = createThumbnailCache(async (key) => {
    calls.push(key);
    if (key !== "second") throw Error("unavailable");
    return new ArrayBuffer(20);
  });
  const image = await new Promise(resolve => subscribe("first", resolve, ["second", "album"]));
  assert.equal(image.size, 20);
  assert.deepEqual(calls, ["first", "second"]);
  const cancel = subscribe("gone", () => assert.fail("stale row"), ["unused"]);
  cancel();
  await Promise.resolve();
  assert.deepEqual(calls, ["first", "second", "gone"]);
});

import {
  DEFAULT_ARTIST_RULES,
  artistNames,
  artistRulesEqual,
  normalizeArtistRules,
} from "../ui/model.ts";

test("custom artist rules support configured separators, unsplit exceptions and rebuild without altering tags", () => {
  const rules = normalizeArtistRules({
    separators: ["/", "&", "feat.", ",", "vs."],
    exceptions: ["AC/DC", "Simon & Garfunkel", "A&B"],
  });
  assert.deepEqual(artistNames("AC/DC", rules), ["AC/DC"]);
  assert.deepEqual(artistNames("AC/DC feat. Slash", rules), ["AC/DC", "Slash"]);
  assert.deepEqual(artistNames("Slash feat. AC/DC", rules), ["Slash", "AC/DC"]);
  assert.deepEqual(artistNames("simon ＆ garfunkel / Paul Simon", rules), [
    "simon ＆ garfunkel",
    "Paul Simon",
  ]);
  // Exceptions only match complete segments, never substrings inside other names.
  assert.deepEqual(artistNames("BA&BC", rules), ["BA", "BC"]);
  assert.deepEqual(artistNames("A&B Extra", rules), ["A", "B Extra"]);
  // Custom word and punctuation separators work while preserving word boundaries.
  assert.deepEqual(artistNames("Alpha, Beta vs. Gamma", rules), [
    "Alpha",
    "Beta",
    "Gamma",
  ]);
  assert.deepEqual(artistNames("Devs, Other", rules), ["Devs", "Other"]);
  // Empty separator list still splits multi-value newline tags without splitting inline punctuation.
  const lineOnly = normalizeArtistRules({ separators: [], exceptions: [] });
  assert.deepEqual(artistNames("AC/DC\nSimon & Garfunkel", lineOnly), [
    "AC/DC",
    "Simon & Garfunkel",
  ]);

  // Rebuilding artist index updates grouping and portrait resolution without mutating track tags.
  const rawArtist = "Simon & Garfunkel / Paul Simon";
  const track = {
    ...a,
    fields: { artist: rawArtist },
    artistPhotos: [{ kind: 8, description: "Simon & Garfunkel" }],
  };
  const before = groupTracks([track], "artist", "en", undefined, DEFAULT_ARTIST_RULES);
  assert.deepEqual(
    before.map((g) => g.name),
    ["Garfunkel", "Paul Simon", "Simon"],
  );
  assert.equal(before[0].portrait, undefined);

  const after = groupTracks([track], "artist", "en", undefined, rules);
  assert.deepEqual(
    after.map((g) => g.name),
    ["Paul Simon", "Simon & Garfunkel"],
  );
  assert.equal(after[1].portrait?.index, 0);
  assert.equal(track.fields.artist, rawArtist);
  assert.equal(artistRulesEqual(DEFAULT_ARTIST_RULES, normalizeArtistRules()), true);
});


import assert from "node:assert/strict";
import test from "node:test";
import { filter, diff, title } from "../ui/model.ts";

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

test("local search intersects terms across tags and filenames", () => {
  assert.deepEqual(filter([a, b], "  甲 AMBIENT ocean  ", 0), [a]);
  assert.deepEqual(filter([a, b], "海岸 乙", 0), []);
  assert.deepEqual(filter([a, b], "", 1), [b]);
  assert.deepEqual(filter([a, b], "", 2), [b]);
  assert.deepEqual(filter([a, b], "", 3), [a]);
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

import { clock, lyricRows, markLine } from "../ui/lrc.ts";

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

import { sortTracks } from "../ui/model.ts";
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
} from "../ui/score.ts";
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

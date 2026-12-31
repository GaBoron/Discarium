import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import {
  artistPortraits,
  groupTracks,
  matchingPortraits,
} from "../ui/model.ts";

// Resolve the same extensionless TypeScript imports as the app, without a WebView.
const hook = registerHooks({
  resolve(specifier, context, next) {
    if (
      specifier.startsWith(".") &&
      context.parentURL?.endsWith(".ts") &&
      !specifier.endsWith(".ts")
    )
      return next(specifier + ".ts", context);
    return next(specifier, context);
  },
});
const { createLookup, saveResult, categories } =
  await import("../ui/library/batchLookup.ts");
hook.deregister();
globalThis.document = { documentElement: { lang: "zh-CN" } };

const track = {
  path: "test.flac",
  fields: { artist: "Alpha", title: "Dawn" },
  seconds: 180,
  cover: "",
  embedded: false,
};
const candidate = {
  id: "1",
  fields: { ...track.fields, album: "Sky" },
  seconds: 180,
  image: "cover",
};
const service = {
  search: async () => [candidate],
  enrich: async (candidate) => ({ candidate }),
  artistImages: async (name) => [{ name, image: "photo" }],
  lyrics: async () => "sample",
};
const noop = () => {};

test("filtered artist groups share portraits across width, spacing and invisible variants", () => {
  const a = { ...track, fields: { artist: "Ａlpha  Band / Alpha Band" } };
  const b = {
    ...track,
    fields: { artist: "Alpha\u200b Band" },
    artistPhotos: [{ description: "alpha band" }],
  };
  const groups = groupTracks([a, b], "artist", "en");
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].tracks, [a, b]);
  assert.equal(
    groupTracks([a], "artist", "en", artistPortraits([a, b]))[0].portrait.track,
    b,
  );
});
test("artist lookup suppresses fan pages and unrelated recommendations", () => {
  const exact = { name: "华晨宇", image: "a" };
  const other = [
    { name: "华晨宇歌迷会", image: "b" },
    { name: "张杰", image: "c" },
  ];
  assert.deepEqual(matchingPortraits("华晨宇", [...other, exact]), [exact]);
  assert.deepEqual(matchingPortraits("华晨宇", other, true), []);
});
test("preview streams changes and saves only confirmed fields and photos in one write", async () => {
  const stages = [];
  const find = createLookup(
    "网易云音乐",
    categories,
    true,
    () => false,
    (_, row) => stages.push(row),
    service,
  );
  const row = await find(track);
  assert.deepEqual(
    stages.map((r) => r.changes.length),
    [0, 0, 2, 3],
  );
  assert.deepEqual(
    row.changes.map((c) => c.key),
    ["album", "cover", "lyrics", "portrait"],
  );
  const writes = [];
  await saveResult(
    {
      ...row,
      changes: row.changes.filter(
        (c) => c.key !== "cover" && c.key !== "lyrics",
      ),
    },
    {
      cover: async (url) => {
        assert.equal(url, "photo");
        return "bytes";
      },
      save: async (...args) => writes.push(args),
    },
  );
  assert.deepEqual(writes, [
    [
      track,
      { album: "Sky" },
      undefined,
      [{ kind: 8, index: null, description: "Alpha", data: "bytes" }],
    ],
  ]);
});
test("missing-only mode skips existing images and lyrics, and shares portrait searches", async () => {
  let calls = 0;
  const find = createLookup(
    "QQ音乐",
    ["专辑封面", "艺术家图片", "内嵌歌词"],
    true,
    () => false,
    noop,
    {
      artistImages: async (name) => {
        calls++;
        return service.artistImages(name);
      },
    },
  );
  const tagged = { ...track, cover: "old", embedded: true };
  assert.deepEqual(
    (await find({ ...tagged, artistPhotos: [{ description: "Alpha" }] }))
      .changes,
    [],
  );
  await find(tagged);
  await find({ ...tagged, path: "two.flac" });
  assert.equal(calls, 1);
});
test("conflicting recordings, mismatched albums and cancelled requests do not fill artwork", async () => {
  const find = createLookup(
    "网易云音乐",
    ["专辑封面"],
    true,
    () => false,
    noop,
    service,
  );
  for (const fields of [
    { ...track.fields, album: "Other" },
    { ...track.fields, title: "Dawn (Live)" },
    { ...track.fields, artist: "Beta" },
  ])
    assert.deepEqual((await find({ ...track, fields })).changes, []);
  let cancelled = false;
  const cancel = createLookup(
    "网易云音乐",
    ["内嵌歌词", "艺术家图片"],
    true,
    () => cancelled,
    noop,
    {
      search: async () => {
        cancelled = true;
        return [candidate];
      },
    },
  );
  const row = await cancel(track);
  assert.deepEqual(row.changes, []);
  assert.deepEqual(row.notes, []);
});

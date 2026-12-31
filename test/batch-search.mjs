import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import {
  artistPortraits,
  artistNames,
  portraitQuery,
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
const { createLookup, saveResult, categories, defaults, providers } =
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
test("portrait queries use complete credits even with legacy picture descriptions", async () => {
  const name = "30年前，50年后";
  const artists = artistNames(name);
  assert.equal(portraitQuery(artists, "30年前"), name);
  assert.equal(portraitQuery(artists, "50年后"), name);
  assert.equal(portraitQuery(["Other", ...artists], "30年前"), name);
  assert.equal(portraitQuery(["Other", ...artists], "", name), name);
  assert.equal(portraitQuery([], "Guest"), "Guest");
  assert.equal(portraitQuery([name, "30年前"], "30年前"), "30年前");
  assert.equal(portraitQuery(["Other", name], "", "Other"), "Other");
  const queries = [];
  const find = createLookup(
    defaults,
    ["艺术家图片"],
    false,
    () => false,
    noop,
    {
      artistImages: async (query) => {
        queries.push(query);
        return [{ name, image: "photo" }];
      },
    },
  );
  await find({
    ...track,
    fields: { artist: name },
    artistPhotos: [{ description: "30年前" }],
  });
  assert.deepEqual(queries, [name]);
});

test("portrait lists prefer complete names and preserve safe alternatives across tracks", () => {
  const name = "30年前，50年后";
  const legacy = {
    ...track,
    fields: { artist: name },
    artistPhotos: [{ description: "30年前" }],
  };
  const exact = {
    ...legacy,
    path: "other.flac",
    artistPhotos: [{ description: name }],
  };
  const [group] = groupTracks([legacy, exact], "artist", "zh");
  assert.equal(group.portrait.track, exact);
  assert.equal(group.portrait.alternatives[0].track, legacy);
  assert.equal(groupTracks([legacy], "artist", "zh")[0].portrait.index, 0);
  const ambiguous = {
    ...legacy,
    fields: { artist: name + " / 30年前，另一位" },
  };
  assert.equal(artistPortraits([ambiguous]).size, 0);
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
    defaults,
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
    { ...defaults, 艺术家图片: "QQ音乐" },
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
    defaults,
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
    defaults,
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

test("batch sources share a recording by provider and forward lyric context", async () => {
  const calls = [];
  const find = createLookup(
    { ...defaults, 内嵌歌词: "PetitLyrics", 艺术家图片: "QQ音乐" },
    categories,
    true,
    () => false,
    noop,
    {
      ...service,
      search: async (words, source) => {
        calls.push([words, source]);
        return [
          { ...candidate, id: source + "-id", context: { token: source } },
        ];
      },
      lyrics: async (...args) => {
        calls.push(args);
        return "sample";
      },
    },
  );
  const row = await find(track);
  assert.deepEqual(calls, [
    ["Dawn Alpha", "网易云音乐"],
    ["Dawn", "PetitLyrics"],
    ["PetitLyrics-id", "PetitLyrics", { token: "PetitLyrics" }],
  ]);
  assert.deepEqual(
    row.changes.map((c) => c.source),
    ["网易云音乐", "网易云音乐", "PetitLyrics", "QQ音乐"],
  );
  assert.equal(row.matches.length, 2);
});

test("all lyric sources stop on success and never request metadata-only catalogs", async () => {
  assert.equal(providers.内嵌歌词.length, 11);
  assert.ok(!providers.内嵌歌词.includes("MusicBrainz"));
  const calls = [];
  const find = createLookup(
    { ...defaults, 内嵌歌词: "全部来源" },
    ["内嵌歌词"],
    false,
    () => false,
    noop,
    {
      search: async (_, source) => {
        calls.push(source);
        if (calls.length === 1) throw Error("offline");
        return [candidate];
      },
      lyrics: async () => (calls.length === 2 ? "" : "sample"),
    },
  );
  const row = await find(track);
  assert.deepEqual(calls, providers.内嵌歌词.slice(0, 3));
  assert.deepEqual(row.changes, [
    { key: "lyrics", value: "sample", source: calls[2] },
  ]);
  assert.deepEqual(row.notes, []);
});

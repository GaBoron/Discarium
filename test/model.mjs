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

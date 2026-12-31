export const lyricSources = [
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
export const metadataSources = [
  ...lyricSources,
  "MusicBrainz",
  "Apple Music · 香港",
  "Apple Music · 美国",
  "Apple Music · 日本",
];

export const portraitSources = ["网易云音乐", "QQ音乐"];
export const coverSources = metadataSources.filter(
  (source) =>
    !["AMLL", "LunaBeat", "Unison", "LRCLIB", "PetitLyrics"].includes(source),
);

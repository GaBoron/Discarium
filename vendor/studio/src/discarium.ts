import { useEffect } from "react";
import { audioEngine } from "./modules/audio/audio-engine";
import { amllToTTML, ttmlLyricToAmllResult } from "./modules/ttml-processor";
import { globalStore as store } from "./states/store";
import {
  lyricLinesAtom,
  newLyricLinesAtom,
  isDirtyAtom,
  darkModeAtom,
  DarkMode,
} from "./states/main";
import { newLyricLine, newLyricWord } from "./types/ttml";
import i18n from "./i18n";

document.addEventListener("contextmenu", (event) => event.preventDefault());

export function useDiscarium(openFile: (file: File) => void) {
  useEffect(() => {
    const api = {
      open(text: string, language: string, dark: boolean) {
        store.set(darkModeAtom, dark ? DarkMode.Dark : DarkMode.Light);
        void i18n.changeLanguage(language);
        if (!text.trim()) return;
        const ext = /<tt(?:\s|>)/i.test(text)
          ? "ttml"
          : /^\[\d+,\d+\]\(\d+,/m.test(text)
            ? "yrc"
            : /^\[\d+,\d+\]/m.test(text)
              ? "qrc"
              : /<\d+:\d+/.test(text)
                ? "eslrc"
                : /\[\d+:\d+/.test(text)
                  ? "lrc"
                  : "";
        if (ext) openFile(new File([text], "draft." + ext));
        else
          store.set(newLyricLinesAtom, {
            metadata: [],
            lyricLines: text
              .split(/\r?\n/)
              .filter((line) => line.trim())
              .map((word) => ({
                ...newLyricLine(),
                words: [{ ...newLyricWord(), word }],
              })),
          });
      },
      async audio(blob: Blob, name: string) {
        await audioEngine.loadMusic(
          new File([blob], name, { type: blob.type }),
        );
      },
      dirty: () => store.get(isDirtyAtom),
      export() {
        const doc = store.get(lyricLinesAtom);
        if (!doc.lyricLines.length) return "";
        const result = amllToTTML(ttmlLyricToAmllResult(doc));
        if (!result.success) throw Error(JSON.stringify(result.error));
        return result.data;
      },
    };
    window.parent.dispatchEvent(
      new CustomEvent("discarium-studio", { detail: { api, source: window } }),
    );
  }, [openFile]);
}

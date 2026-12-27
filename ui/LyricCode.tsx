import { useLayoutEffect, useRef } from "react";
import {
  Annotation,
  EditorState,
  Compartment,
  Transaction,
} from "@codemirror/state";
import {
  EditorView,
  keymap,
  lineNumbers,
  highlightActiveLine,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { searchKeymap } from "@codemirror/search";
import {
  StreamLanguage,
  HighlightStyle,
  syntaxHighlighting,
} from "@codemirror/language";
import { xml } from "@codemirror/lang-xml";
import { tags } from "@lezer/highlight";
import "./code.css";

const external = Annotation.define<boolean>();
const timing = StreamLanguage.define({
  token(stream) {
    if (
      stream.match(
        /^(?:\[\d+:\d+(?:[.:]\d+)?\]|<\d+:\d+(?:\.\d+)?>|\d+:\d\d:\d\d[,.]\d+|\[\d+,\d+\])/,
      )
    )
      return "number";
    if (stream.match(/^\[[a-z][\w-]*:[^\]]*\]/i)) return "meta";
    if (stream.match(/^(?:\(\d+,\d+(?:,\d+)?\)|-->)/)) return "keyword";
    stream.next();
    stream.eatWhile(/[^\d<[(-]/);
    return null;
  },
});
const markup = (value: string) => /^\s*(?:<\?xml|<tt[\s>])/i.test(value);
const colors = HighlightStyle.define([
  {
    tag: [tags.number, tags.tagName, tags.angleBracket],
    color: "var(--syntax-time)",
  },
  {
    tag: [tags.meta, tags.attributeName, tags.keyword],
    color: "var(--syntax-mark)",
  },
  { tag: tags.attributeValue, color: "var(--syntax-value)" },
  { tag: tags.comment, color: "var(--grey)", fontStyle: "italic" },
]);

export function LyricCode({
  value,
  change,
}: {
  value: string;
  change?: (text: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  const latest = useRef(change);
  latest.current = change;
  const isXml = markup(value);
  const languageCode = document.documentElement.lang;
  const language = useRef(new Compartment());
  useLayoutEffect(() => {
    const editor = new EditorView({
      parent: host.current!,
      doc: value,
      extensions: [
        lineNumbers(),
        EditorView.lineWrapping,
        syntaxHighlighting(colors),
        language.current.of(isXml ? xml() : timing),
        EditorView.contentAttributes.of({
          "aria-label": document.documentElement.lang.startsWith("en")
            ? "Lyrics"
            : "内嵌歌词",
          spellcheck: "false",
        }),
        keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
        change
          ? [history(), highlightActiveLine()]
          : [EditorState.readOnly.of(true), EditorView.editable.of(false)],
        EditorView.updateListener.of((update) => {
          if (
            update.docChanged &&
            update.transactions.some((t) => !t.annotation(external))
          )
            latest.current?.(update.state.doc.toString());
        }),
      ],
    });
    view.current = editor;
    return () => {
      editor.destroy();
      view.current = null;
    };
  }, [languageCode]);
  useLayoutEffect(() => {
    const editor = view.current!;
    editor.dispatch({
      effects: language.current.reconfigure(isXml ? xml() : timing),
    });
  }, [isXml]);
  useLayoutEffect(() => {
    const editor = view.current!;
    if (editor.state.doc.toString() !== value.replace(/\r\n?/g, "\n"))
      editor.dispatch({
        changes: { from: 0, to: editor.state.doc.length, insert: value },
        annotations: [external.of(true), Transaction.addToHistory.of(false)],
      });
  }, [value]);
  return <div ref={host} className="lyric-code" />;
}

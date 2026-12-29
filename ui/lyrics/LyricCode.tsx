import { useLayoutEffect, useRef } from "react";
import {
  Annotation,
  EditorState,
  Compartment,
  Transaction,
  type Range,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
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
  syntaxTree,
} from "@codemirror/language";
import { xml } from "@codemirror/lang-xml";
import { tags } from "@lezer/highlight";
import { lrcRoles, type LyricRole } from "./lrc";
import { text as tr } from "../shared/locale";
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
const markup = (value: string) =>
  /^\s*(?:<\?xml|<(?:\w+:)?tt[\s>])/i.test(value);

function lyricMarks(view: EditorView) {
  const { state } = view;
  const marks: Range<Decoration>[] = [];
  const text = state.doc.toString();
  if (markup(text)) {
    const stack: (LyricRole | undefined)[] = [];
    syntaxTree(state).iterate({
      enter(node) {
        if (node.name === "Element") {
          const tag = node.node.getChild("OpenTag");
          const open = tag ? state.sliceDoc(tag.from, tag.to) : "";
          const role = /\brole\s*=\s*["']([^"']+)["']/i.exec(open)?.[1];
          let current = stack.at(-1);
          if (/^<(?:\w+:)?p\b/i.test(open)) current = "original";
          if (
            /^<(?:\w+:)?translation\b/i.test(open) ||
            /^(?:x-)?translation$/i.test(role ?? "")
          )
            current = "translation";
          if (
            /^<(?:\w+:)?transliteration\b/i.test(open) ||
            /^(?:x-roman|romanization|transliteration|x-rt(?:-before|-after)?)$/i.test(
              role ?? "",
            )
          )
            current = "roman";
          stack.push(current);
        }
        const role = stack.at(-1);
        if (role && node.name === "Text" && node.to > node.from)
          marks.push(
            Decoration.mark({ class: "lyric-" + role }).range(
              node.from,
              node.to,
            ),
          );
      },
      leave(node) {
        if (node.name === "Element") stack.pop();
      },
    });
  } else {
    const roles = lrcRoles(text);
    for (let i = 1; i <= state.doc.lines; i++) {
      const line = state.doc.line(i);
      if (/^\[\d+:[0-5]\d/.test(line.text))
        marks.push(
          Decoration.line({
            class: "lyric-" + (roles?.[i - 1] ?? "original"),
          }).range(line.from),
        );
    }
  }
  return Decoration.set(marks);
}

const lyricColors = ViewPlugin.fromClass(
  class {
    decorations;
    constructor(view: EditorView) {
      this.decorations = lyricMarks(view);
    }
    update(update: import("@codemirror/view").ViewUpdate) {
      if (
        update.docChanged ||
        syntaxTree(update.state) !== syntaxTree(update.startState)
      )
        this.decorations = lyricMarks(update.view);
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

export function LyricLegend({
  translation,
  roman,
}: {
  translation: boolean;
  roman: boolean;
}) {
  return (
    <small className="lyric-legend">
      <span className="lyric-original">{tr("原文")}</span>
      {translation && <span className="lyric-translation">{tr("翻译")}</span>}
      {roman && <span className="lyric-roman">{tr("音译")}</span>}
    </small>
  );
}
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
        lyricColors,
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

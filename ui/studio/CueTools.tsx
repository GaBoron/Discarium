import { useRef } from "react";
import {
  ArrowUp,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  Copy,
  Split,
  Merge,
  Plus,
  Trash2,
  TimerReset,
  Scissors,
  Combine,
} from "lucide-react";
import { text as tr } from "../shared/locale";
import {
  arrange,
  joinWord,
  moveWord,
  replaceCue,
  splitWord,
  updateWord,
  segment,
  lyricUnits,
  wordsOf,
  untimed,
  type Score,
} from "./score";

export function CueTools({
  children,
  score,
  edit,
}: {
  children: React.ReactNode;
  score: Score;
  edit: (next: Score) => void;
}) {
  const { line, word, lines } = score;
  const cue = lines[line];
  const words = cue.words;
  const token = words[word];
  const next = lines[line + 1];
  const field = useRef<HTMLInputElement>(null);
  function splice(remove: boolean) {
    const copy = words.slice();
    if (remove) copy.splice(word, 1);
    else copy.splice(word + 1, 0, untimed(""));
    edit(replaceCue(score, { ...cue, words: copy }, remove ? word : word + 1));
    field.current?.focus();
  }
  function divide() {
    const position = field.current?.selectionStart ?? 0;
    const split = splitWord(score, position);
    if (split !== score) edit(split);
    else edit(splitWord(score, Array.from(token.text)[0]?.length ?? 0));
  }
  function split() {
    edit(segment(score, lyricUnits(wordsOf(cue))));
  }
  return (
    <>
      <div className="token-tools">
        <div className="line boundaries">
          <label className="grow">
            {tr("选中文字")}
            <input
              ref={field}
              value={token.text}
              placeholder={token.rest ? tr("空拍") : ""}
              onChange={(e) =>
                edit(updateWord(score, { rest: false, text: e.target.value }))
              }
            />
          </label>
          {(["start", "end"] as const).map((key) => (
            <label key={key}>
              {tr(key === "start" ? "开始" : "结束")} · ms
              <input
                type="number"
                step={10}
                min={0}
                value={token[key] ?? ""}
                placeholder="—"
                onChange={(e) =>
                  edit(
                    updateWord(score, {
                      [key]:
                        e.target.value === ""
                          ? null
                          : Math.max(0, Math.round(e.target.valueAsNumber)),
                    }),
                  )
                }
              />
            </label>
          ))}
        </div>
        {children}
      </div>
      <div className="edit-tools">
        <div className="line tool-row">
          <small>{tr("字词")}</small>
          <button
            disabled={!word || token.rest || words[word - 1]?.rest}
            onClick={() => edit(moveWord(score, -1))}
            aria-label={tr("左移文字")}
          >
            <ArrowLeft />
          </button>
          <button
            disabled={!words[word + 1] || token.rest || words[word + 1]?.rest}
            onClick={() => edit(moveWord(score, 1))}
            aria-label={tr("右移文字")}
          >
            <ArrowRight />
          </button>
          <button onClick={() => splice(false)} aria-label={tr("插入词")}>
            <Plus />
          </button>
          <button
            disabled={words.length === 1}
            onClick={() => splice(true)}
            aria-label={tr("移除词")}
          >
            <Trash2 />
          </button>
          <button
            disabled={Array.from(token.text).length < 2}
            onClick={divide}
            aria-label={tr("在光标处拆词")}
          >
            <Scissors />
          </button>
          <button
            disabled={!words[word + 1] || token.rest || words[word + 1]?.rest}
            onClick={() => edit(joinWord(score))}
            aria-label={tr("合并下一词")}
          >
            <Combine />
          </button>
          <small className="word-count">
            {word + 1} / {words.length}
          </small>
        </div>
        <div className="line tool-row">
          <small>{tr("本行")}</small>
          <button
            disabled={!line}
            onClick={() => edit(arrange(score, "up"))}
            aria-label={tr("上移本行")}
          >
            <ArrowUp />
          </button>
          <button
            disabled={!next}
            onClick={() => edit(arrange(score, "down"))}
            aria-label={tr("下移本行")}
          >
            <ArrowDown />
          </button>
          <button
            onClick={() => edit(arrange(score, "copy"))}
            aria-label={tr("复制本行文字")}
          >
            <Copy />
          </button>
          <button
            disabled={!word}
            onClick={() => edit(arrange(score, "break"))}
            aria-label={tr("从选中词换行")}
          >
            <Split />
          </button>
          <button
            disabled={!next || cue.duet !== next.duet || cue.bg !== next.bg}
            onClick={() => edit(arrange(score, "join"))}
            aria-label={tr("合并下一行")}
          >
            <Merge />
          </button>
          <button
            onClick={() => edit(arrange(score, "clear"))}
            aria-label={tr("清除本行时间")}
          >
            <TimerReset />
          </button>
          <button
            disabled={words.some((w) => w.rest)}
            onClick={split}
            aria-label={tr("重新分词")}
          >
            {tr("分词")}
          </button>
          <button
            disabled={words.length < 2}
            onClick={() => edit(segment(score, [wordsOf(cue)]))}
          >
            {tr("整行")}
          </button>
        </div>
      </div>
    </>
  );
}

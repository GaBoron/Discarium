import { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Plus, RotateCw, X } from "lucide-react";
import {
  DEFAULT_ARTIST_RULES,
  artistRulesEqual,
  normalizeArtistRules,
  type ArtistRules,
} from "../model";
import { text as tr } from "../shared/locale";
import { ExpandablePanel, Preference } from "../shared/parts";

export function ArtistRulesPreference({
  rules,
  onChange,
  onRebuild,
}: {
  rules: ArtistRules;
  onChange: (next: ArtistRules) => void;
  onRebuild: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [sepInput, setSepInput] = useState("");
  const [excInput, setExcInput] = useState("");
  const isDefault = artistRulesEqual(rules, DEFAULT_ARTIST_RULES);

  function addSeparator() {
    const value = sepInput.trim();
    if (!value) return;
    onChange(
      normalizeArtistRules({
        ...rules,
        separators: [...rules.separators, value],
      }),
    );
    setSepInput("");
  }

  function removeSeparator(target: string) {
    onChange(
      normalizeArtistRules({
        ...rules,
        separators: rules.separators.filter((item) => item !== target),
      }),
    );
  }

  function addException() {
    const value = excInput.trim();
    if (!value) return;
    onChange(
      normalizeArtistRules({
        ...rules,
        exceptions: [...rules.exceptions, value],
      }),
    );
    setExcInput("");
  }

  function removeException(target: string) {
    onChange(
      normalizeArtistRules({
        ...rules,
        exceptions: rules.exceptions.filter((item) => item !== target),
      }),
    );
  }

  return (
    <Preference
      label={tr("歌手拆分规则")}
      detail={
        <>
          <div className="feedback">
            {rules.separators.length} {tr("个分隔符")} ·{" "}
            {rules.exceptions.length} {tr("个例外")}
          </div>
          <ExpandablePanel open={open} id="artist-rules-panel">
            <div className="artist-rules">
              <div className="rule-section">
                <small>{tr("识别分隔符")}</small>
                <div className="rule-chips">
                  <AnimatePresence initial={false}>
                    {rules.separators.map((sep) => (
                      <motion.span
                        layout
                        key={sep}
                        className="rule-chip"
                        initial={{ scale: 0.85, opacity: 0 }}
                        animate={{ scale: 1, opacity: 1 }}
                        exit={{ scale: 0.85, opacity: 0 }}
                        transition={{ duration: 0.16 }}
                      >
                        <span>{sep}</span>
                        <button
                          type="button"
                          aria-label={tr("移除") + " " + sep}
                          onClick={() => removeSeparator(sep)}
                        >
                          <X />
                        </button>
                      </motion.span>
                    ))}
                  </AnimatePresence>
                  {!rules.separators.length && (
                    <span className="rule-empty">{tr("仅按换行拆分")}</span>
                  )}
                </div>
                <form
                  className="rule-add"
                  onSubmit={(e) => {
                    e.preventDefault();
                    addSeparator();
                  }}
                >
                  <input
                    value={sepInput}
                    aria-label={tr("识别分隔符")}
                    placeholder={tr("添加分隔符，如 ,")}
                    onChange={(e) => setSepInput(e.target.value)}
                  />
                  <button
                    type="submit"
                    className="pale"
                    disabled={!sepInput.trim()}
                  >
                    <Plus />
                    {tr("添加")}
                  </button>
                </form>
              </div>

              <div className="rule-section">
                <small>{tr("不拆分例外")}</small>
                <div className="rule-chips">
                  <AnimatePresence initial={false}>
                    {rules.exceptions.map((name) => (
                      <motion.span
                        layout
                        key={name}
                        className="rule-chip"
                        initial={{ scale: 0.85, opacity: 0 }}
                        animate={{ scale: 1, opacity: 1 }}
                        exit={{ scale: 0.85, opacity: 0 }}
                        transition={{ duration: 0.16 }}
                      >
                        <span>{name}</span>
                        <button
                          type="button"
                          aria-label={tr("移除") + " " + name}
                          onClick={() => removeException(name)}
                        >
                          <X />
                        </button>
                      </motion.span>
                    ))}
                  </AnimatePresence>
                  {!rules.exceptions.length && (
                    <span className="rule-empty">{tr("暂无例外")}</span>
                  )}
                </div>
                <form
                  className="rule-add"
                  onSubmit={(e) => {
                    e.preventDefault();
                    addException();
                  }}
                >
                  <input
                    value={excInput}
                    aria-label={tr("不拆分例外")}
                    placeholder={tr("添加组合或艺名，如 AC/DC")}
                    onChange={(e) => setExcInput(e.target.value)}
                  />
                  <button
                    type="submit"
                    className="pale"
                    disabled={!excInput.trim()}
                  >
                    <Plus />
                    {tr("添加")}
                  </button>
                </form>
              </div>

              <div className="line rule-footer">
                <button
                  type="button"
                  disabled={isDefault}
                  onClick={() => onChange(DEFAULT_ARTIST_RULES)}
                >
                  {tr("恢复默认")}
                </button>
              </div>
              <p className="rule-note">
                {tr(
                  "仅用于曲库浏览归类，不改写原音频标签；多歌手写入仍以分行为准。",
                )}
              </p>
            </div>
          </ExpandablePanel>
        </>
      }
    >
      <div className="line">
        <button
          className="pale"
          aria-expanded={open}
          aria-controls="artist-rules-panel"
          onClick={() => setOpen(!open)}
        >
          {tr(open ? "收起" : "配置")}
        </button>
        <button onClick={onRebuild}>
          <RotateCw />
          {tr("重建索引")}
        </button>
      </div>
    </Preference>
  );
}

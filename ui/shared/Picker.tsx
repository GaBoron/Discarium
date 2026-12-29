import { useState, useRef, useId, useLayoutEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, ChevronDown } from "lucide-react";

export function Picker({
  label,
  options,
  value,
  onChange,
  disabled = false,
  compact = false,
}: {
  label: string;
  options: string[];
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  compact?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  useLayoutEffect(() => {
    if (open) {
      const selected = list.current?.querySelector<HTMLButtonElement>(
        '[aria-selected="true"]',
      );
      selected?.focus({ preventScroll: true });
      selected?.scrollIntoView({ block: "nearest" });
    }
  }, [open]);
  function close() {
    setOpen(false);
    trigger.current?.focus();
  }
  return (
    <div
      className={"picker" + (compact ? " compact" : "")}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape" && open) {
          e.preventDefault();
          e.stopPropagation();
          close();
          return;
        }
        if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
        e.preventDefault();
        if (!open) return setOpen(true);
        const items = Array.from(list.current!.querySelectorAll("button"));
        const index = items.indexOf(
          document.activeElement as HTMLButtonElement,
        );
        const next =
          e.key === "Home"
            ? 0
            : e.key === "End"
              ? items.length - 1
              : index + (e.key === "ArrowDown" ? 1 : -1);
        items[(next + items.length) % items.length]?.focus();
      }}
    >
      <button
        type="button"
        ref={trigger}
        disabled={disabled}
        aria-label={label + " · " + value}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? id : undefined}
        onClick={() => setOpen(!open)}
        onMouseDown={(e) => {
          if (open) e.preventDefault();
        }}
      >
        {value}
        <ChevronDown />
      </button>
      <AnimatePresence>
        {open && (
          <motion.div
            id={id}
            role="listbox"
            aria-label={label}
            ref={list}
            className="menu"
            initial={{ y: -5, scaleY: 0.78, opacity: 0 }}
            animate={{ y: 0, scaleY: 1, opacity: 1 }}
            exit={{ y: -5, scaleY: 0.78, opacity: 0 }}
            transition={{ duration: 0.18, ease: "easeOut" }}
          >
            {options.map((option) => (
              <button
                type="button"
                key={option}
                role="option"
                tabIndex={-1}
                aria-selected={value === option}
                onClick={() => {
                  onChange(option);
                  close();
                }}
              >
                {option}
                {value === option && <Check />}
              </button>
            ))}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

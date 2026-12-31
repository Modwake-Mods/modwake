import { useLayoutEffect, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";

import { cn } from "@/lib/cn";

import { fieldClass } from "./TextInput";

interface ComboboxProps extends Omit<ComponentProps<"input">, "value" | "onChange"> {
  value: string;
  onChange: (value: string) => void;
  /** Offered while typing; the field still accepts any text. */
  suggestions: string[];
  /** Called when a suggestion is picked or Enter is pressed. */
  onCommit?: (value: string) => void;
  /** Classes of the input itself. */
  inputClassName?: string;
  /** Draws a bare input, for fields that bring their own frame. */
  bare?: boolean;
}

/** A text field with a list of suggestions drawn by Modwake, not the system. */
export function Combobox({
  value,
  onChange,
  suggestions,
  onCommit,
  className,
  inputClassName,
  bare,
  onKeyDown,
  onBlur,
  onFocus,
  ...props
}: ComboboxProps) {
  const input = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [rect, setRect] = useState<DOMRect | null>(null);

  const term = value.trim().toLowerCase();
  const matches = suggestions
    .filter((item) => item.toLowerCase() !== term && (!term || item.toLowerCase().includes(term)))
    .slice(0, 50);
  const shown = open && matches.length > 0;
  const current = active < matches.length ? active : 0;

  useLayoutEffect(() => {
    if (!shown) return;
    const update = () => input.current && setRect(input.current.getBoundingClientRect());
    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [shown]);

  const pick = (item: string) => {
    onChange(item);
    onCommit?.(item);
    setOpen(false);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (shown && event.key === "ArrowDown") {
      event.preventDefault();
      setActive((current + 1) % matches.length);
      return;
    }
    if (shown && event.key === "ArrowUp") {
      event.preventDefault();
      setActive((current - 1 + matches.length) % matches.length);
      return;
    }
    if (shown && (event.key === "Enter" || event.key === "Tab") && matches[current] && term) {
      event.preventDefault();
      pick(matches[current]);
      return;
    }
    if (event.key === "Escape" && shown) {
      event.stopPropagation();
      setOpen(false);
      return;
    }
    onKeyDown?.(event);
  };

  return (
    <div className={cn("relative", className)}>
      <input
        ref={input}
        type="text"
        spellCheck={false}
        autoComplete="off"
        value={value}
        onChange={(event) => {
          onChange(event.target.value);
          setOpen(true);
          setActive(0);
        }}
        onFocus={(event) => {
          setOpen(true);
          onFocus?.(event);
        }}
        onBlur={(event) => {
          setOpen(false);
          onBlur?.(event);
        }}
        onKeyDown={handleKeyDown}
        className={cn(
          bare
            ? "w-full bg-transparent outline-none placeholder:text-muted/70"
            : cn(fieldClass, "h-9 px-3"),
          inputClassName,
        )}
        {...props}
      />
      {shown &&
        rect &&
        createPortal(
          <ul
            role="listbox"
            style={{ left: rect.left, top: rect.bottom + 6, width: Math.max(rect.width, 200) }}
            className="mw-menu fixed z-[400] max-h-64 animate-fade-in overflow-y-auto rounded-xl border border-white/10 bg-[var(--mw-popover)]/95 p-1.5 shadow-[0_18px_48px_rgb(0_0_0/0.6)] backdrop-blur-xl"
          >
            {matches.map((item, index) => (
              <li
                key={item}
                role="option"
                aria-selected={index === current}
                onPointerDown={(event) => {
                  event.preventDefault();
                  pick(item);
                }}
                onPointerEnter={() => setActive(index)}
                className={cn(
                  "cursor-pointer truncate rounded-lg px-2.5 py-1.5 text-[13px]",
                  index === current ? "bg-white/10 text-fg" : "text-fg/85",
                )}
              >
                {item}
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </div>
  );
}

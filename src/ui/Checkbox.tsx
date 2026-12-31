import { Check, Minus } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "@/lib/cn";

interface CheckboxProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  /** Some, not all, of a group is checked. */
  indeterminate?: boolean;
  label?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
  className?: string;
  /** Accessible name when there is no visible label. */
  ariaLabel?: string;
}

/** Modwake's checkbox. Never use the native one. */
export function Checkbox({
  checked,
  onChange,
  indeterminate,
  label,
  hint,
  disabled,
  className,
  ariaLabel,
}: CheckboxProps) {
  const on = checked || indeterminate;
  const box = (
    <span
      className={cn(
        "mw-checkbox flex size-[18px] shrink-0 items-center justify-center rounded-[5px] border transition-all duration-150",
        on
          ? "mw-checked border-transparent bg-gradient-to-br from-[var(--mw-play-from)] to-[var(--mw-play-to)] text-white shadow-[0_2px_8px_-2px_var(--mw-play-to)]"
          : "border-white/20 bg-white/[0.04] group-hover:border-white/35",
      )}
    >
      {indeterminate ? (
        <Minus className="size-3" strokeWidth={3} />
      ) : checked ? (
        <Check className="size-3" strokeWidth={3} />
      ) : null}
    </span>
  );
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={indeterminate ? "mixed" : checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={(event) => {
        event.stopPropagation();
        onChange(!checked);
      }}
      className={cn(
        "group flex items-start gap-2.5 rounded-ui text-left text-sm outline-offset-4 disabled:cursor-default disabled:opacity-50",
        className,
      )}
    >
      <span className={cn(label ? "mt-px" : undefined)}>{box}</span>
      {label && (
        <span className="min-w-0">
          <span className="block leading-snug">{label}</span>
          {hint && <span className="mt-0.5 block text-xs leading-snug text-muted">{hint}</span>}
        </span>
      )}
    </button>
  );
}

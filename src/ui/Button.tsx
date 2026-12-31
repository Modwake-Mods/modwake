import type { ComponentProps } from "react";

import { cn } from "@/lib/cn";

/**
 * The small square buttons of a toolbar (sort, refresh, view…). Every one
 * looks the same: same height, border and background.
 */
export const toolButtonClass =
  "mw-tool-btn flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-ui border border-line bg-white/[0.03] px-2.5 text-sm text-muted transition-colors hover:bg-white/[0.07] hover:text-fg disabled:pointer-events-none disabled:opacity-40 data-[state=open]:bg-white/[0.07] data-[state=open]:text-fg";

type Variant = "primary" | "secondary" | "ghost" | "danger";
type Size = "sm" | "md";

interface ButtonProps extends ComponentProps<"button"> {
  variant?: Variant;
  size?: Size;
}

const variants: Record<Variant, string> = {
  primary:
    "mw-btn-primary bg-gradient-to-r from-[var(--mw-play-from)] to-[var(--mw-play-to)] text-white font-medium shadow-[0_6px_20px_-8px_var(--mw-play-to)] hover:brightness-110",
  secondary:
    "mw-btn-secondary border border-line bg-white/[0.05] text-fg hover:border-white/15 hover:bg-white/[0.09]",
  ghost: "mw-btn-ghost text-muted hover:bg-white/[0.06] hover:text-fg",
  danger: "bg-danger text-white font-medium hover:brightness-110",
};

const sizes: Record<Size, string> = {
  sm: "h-8 px-3 text-xs",
  md: "h-9 px-4 text-sm",
};

export function Button({
  variant = "primary",
  size = "md",
  className,
  type = "button",
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      className={cn(
        "inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-ui transition duration-150 active:scale-[0.98]",
        "disabled:pointer-events-none disabled:opacity-40",
        sizes[size],
        variant === "ghost" && size === "md" && "px-3",
        variants[variant],
        className,
      )}
      {...props}
    />
  );
}

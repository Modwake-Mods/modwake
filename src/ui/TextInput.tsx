import type { ComponentProps } from "react";

import { cn } from "@/lib/cn";

/** Look shared by every text field, select and combobox trigger. */
export const fieldClass =
  "mw-field w-full rounded-ui border border-line bg-white/[0.04] text-sm outline-none transition-colors placeholder:text-muted/70 hover:border-white/12 focus:border-accent/70 focus:bg-white/[0.06] focus:ring-2 focus:ring-accent/20 disabled:opacity-50";

export function TextInput({ className, ...props }: ComponentProps<"input">) {
  return (
    <input
      type="text"
      spellCheck={false}
      autoComplete="off"
      className={cn(fieldClass, "h-9 px-3", className)}
      {...props}
    />
  );
}

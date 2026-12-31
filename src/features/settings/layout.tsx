import type { ReactNode } from "react";

import { cn } from "@/lib/cn";

export function Group({
  title,
  hint,
  children,
}: {
  title: string;
  hint?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div>
      <h2 className="mb-1 px-1 text-sm font-semibold text-fg">{title}</h2>
      {hint && <p className="mb-3 max-w-xl px-1 text-xs text-muted">{hint}</p>}
      <div className="mw-panel divide-y divide-white/[0.06] rounded-2xl px-5">{children}</div>
    </div>
  );
}

export function Row({
  title,
  hint,
  children,
  className,
  stacked,
}: {
  title: ReactNode;
  hint?: ReactNode;
  children?: ReactNode;
  className?: string;
  /** Puts the controls under the text, for wide content such as chip lists. */
  stacked?: boolean;
}) {
  if (stacked) {
    return (
      <div className={cn("py-4", className)}>
        <div className="text-sm font-medium">{title}</div>
        {hint && <div className="mt-0.5 text-xs leading-relaxed text-muted">{hint}</div>}
        {children && <div className="mt-3 flex flex-wrap items-center gap-2">{children}</div>}
      </div>
    );
  }
  return (
    <div className={cn("flex items-center justify-between gap-6 py-4", className)}>
      <div className="min-w-0 grow">
        <div className="text-sm font-medium">{title}</div>
        {hint && <div className="mt-0.5 max-w-md text-xs leading-relaxed text-muted">{hint}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}

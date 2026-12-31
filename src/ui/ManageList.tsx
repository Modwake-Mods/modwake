import type { ReactNode } from "react";

import { cn } from "@/lib/cn";

import { Tooltip } from "./Tooltip";
import { t } from "@/lib/i18n";

/**
 * The body of a "Manage …" dialog (profiles, instances): a short hint and
 * one row per entry, the one in use highlighted.
 */
export function ManageList({
  hint,
  empty,
  children,
}: {
  hint: ReactNode;
  empty?: ReactNode;
  children: ReactNode;
}) {
  return (
    <>
      <p className="mb-3 text-sm text-muted">{hint}</p>
      {empty ?? <ul className="space-y-1.5">{children}</ul>}
    </>
  );
}

/** One entry: icon, name with badges, a detail line, and its actions. */
export function ManageRow({
  icon,
  name,
  badges,
  detail,
  detailTitle,
  active,
  actions,
}: {
  icon: ReactNode;
  name: string;
  badges?: ReactNode;
  detail: ReactNode;
  detailTitle?: string;
  active: boolean;
  actions: ReactNode;
}) {
  return (
    <li
      className={cn(
        "flex min-w-0 items-center gap-3 rounded-ui px-3 py-2.5 transition-colors",
        active ? "bg-accent/12" : "bg-white/[0.03] hover:bg-white/[0.05]",
      )}
    >
      <span
        className={cn(
          "flex size-5 shrink-0 items-center justify-center",
          active ? "text-accent-soft" : "text-muted",
        )}
      >
        {icon}
      </span>
      <div className="min-w-0 grow">
        <div className="flex min-w-0 items-center gap-1.5">
          <span className="truncate text-sm font-medium">{name}</span>
          {active && (
            <span className="shrink-0 rounded bg-accent/20 px-1.5 py-px text-[10px] font-semibold text-accent-soft">
              {t("In use")}
            </span>
          )}
          {badges}
        </div>
        <p className="truncate text-xs text-muted tabular-nums" title={detailTitle}>
          {detail}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-0.5">{actions}</div>
    </li>
  );
}

/** A small icon action of a row, with its label as tooltip. */
export function ManageAction({
  label,
  danger,
  disabled,
  onClick,
  children,
}: {
  label: string;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip label={label}>
      <button
        aria-label={label}
        disabled={disabled}
        onClick={onClick}
        className={cn(
          "rounded-md p-1.5 text-muted transition-colors disabled:pointer-events-none disabled:opacity-35",
          danger ? "hover:bg-danger/15 hover:text-danger" : "hover:bg-white/10 hover:text-fg",
        )}
      >
        {children}
      </button>
    </Tooltip>
  );
}

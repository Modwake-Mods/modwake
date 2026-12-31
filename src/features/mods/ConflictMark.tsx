import { ArrowDown, ArrowUp, Zap } from "lucide-react";

import { cn } from "@/lib/cn";
import { Tooltip } from "@/ui";

import type { ConflictBadge, Relation } from "./types";
import { t } from "@/lib/i18n";

/** Lightning mark on a row: green when the mod only overwrites, amber when it is overwritten. */
export function ConflictMark({ badge }: { badge: ConflictBadge | undefined }) {
  if (!badge || (badge.wins === 0 && badge.loses === 0)) {
    return <span className="w-5 shrink-0" />;
  }
  const label = [
    badge.wins > 0 &&
      (badge.wins === 1
        ? t("Overwrites {wins} mod", { wins: badge.wins })
        : t("Overwrites {wins} mods", { wins: badge.wins })),
    badge.loses > 0 &&
      (badge.loses === 1
        ? t("Overwritten by {loses} mod", { loses: badge.loses })
        : t("Overwritten by {loses} mods", { loses: badge.loses })),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <Tooltip label={label}>
      <span
        aria-label={label}
        className={cn(
          "flex w-5 shrink-0 justify-center",
          badge.loses > 0 ? "text-warning" : "text-success",
        )}
      >
        <Zap className="size-4 fill-current" />
      </span>
    </Tooltip>
  );
}

/**
 * Ring color for a row that conflicts with the selected mod: amber when the
 * row overwrites the selected mod, green when the selected mod overwrites it.
 */
export function relationClass(relation: Relation | undefined): string {
  if (relation === "beats") return "ring-1 ring-inset ring-warning/70 bg-warning/10";
  if (relation === "beaten") return "ring-1 ring-inset ring-success/70 bg-success/10";
  return "";
}

export function RelationTag({ relation }: { relation: Relation | undefined }) {
  if (!relation) return null;
  return (
    <span
      className={cn(
        "flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium",
        relation === "beats" ? "bg-warning/15 text-warning" : "bg-success/15 text-success",
      )}
    >
      {relation === "beats" ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />}
      {relation === "beats" ? t("Overwrites selected") : t("Overwritten by selected")}
    </span>
  );
}

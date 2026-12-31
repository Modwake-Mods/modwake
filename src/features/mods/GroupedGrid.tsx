import type { CSSProperties, ReactNode } from "react";

import { cn } from "@/lib/cn";

import { SortableSeparator } from "./SeparatorHeader";
import type { SeparatorHandlers, ViewItem } from "./types";
import { useTargetGroup } from "./useModDnd";

type ModItem = Extract<ViewItem, { kind: "mod" }>;
type SeparatorItem = Extract<ViewItem, { kind: "separator" }>;

type Section =
  | { kind: "loose"; key: string; mods: ModItem[] }
  | { kind: "group"; key: string; header: SeparatorItem; mods: ModItem[] };

/** Splits the view's items into runs of loose mods and whole groups. */
function sections(items: ViewItem[]): Section[] {
  const out: Section[] = [];
  for (const item of items) {
    const last = out.at(-1);
    if (item.kind === "separator") {
      out.push({ kind: "group", key: `s:${item.separator.id}`, header: item, mods: [] });
    } else if (last?.kind === "group" && item.group === last.header.separator.id) {
      last.mods.push(item);
    } else if (last?.kind === "loose") {
      last.mods.push(item);
    } else {
      out.push({ kind: "loose", key: `m:${item.mod.id}`, mods: [item] });
    }
  }
  return out;
}

/**
 * Cards in a grid, with each group in a box of its own: its header across
 * the top and its cards below, so a header never sits beside a card. The
 * box lights up while a dragged mod would join the group.
 */
export function GroupedGrid({
  items,
  separators,
  gridClassName,
  gridStyle,
  renderCard,
}: {
  items: ViewItem[];
  separators: SeparatorHandlers;
  gridClassName: string;
  gridStyle?: CSSProperties;
  renderCard: (item: ModItem) => ReactNode;
}) {
  const target = useTargetGroup();
  return (
    <div className="flex flex-col gap-3">
      {sections(items).map((section) =>
        section.kind === "loose" ? (
          <ul key={section.key} className={gridClassName} style={gridStyle}>
            {section.mods.map(renderCard)}
          </ul>
        ) : (
          <section
            key={section.key}
            className={cn(
              // No box of its own: it only lights up while a mod would join it.
              "-mx-2 rounded-lg px-2 pb-2 transition-colors duration-150",
              target === section.header.separator.id && "bg-accent/6",
              section.mods.length === 0 && "pb-0",
            )}
          >
            <ul>
              <SortableSeparator item={section.header} handlers={separators} />
            </ul>
            {section.mods.length > 0 && (
              <ul className={gridClassName} style={gridStyle}>
                {section.mods.map(renderCard)}
              </ul>
            )}
          </section>
        ),
      )}
    </div>
  );
}

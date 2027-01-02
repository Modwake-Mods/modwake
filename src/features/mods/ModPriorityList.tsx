import { GripVertical } from "lucide-react";
import { memo, useContext, useEffect } from "react";

import type { ModEntry } from "@/bindings";
import { useScrollElement } from "@/features/layout/ScrollContext";
import { cn } from "@/lib/cn";
import { useVirtualRows } from "@/lib/useVirtualRows";
import { Switch } from "@/ui";

import type { ColumnDef } from "./columns";
import { ConflictMark, relationClass, RelationTag } from "./ConflictMark";
import { ModActions, ModLabelChip, UpdateChip } from "./ModActions";
import { ModIcon } from "./ModIcon";
import { SortableSeparator } from "./SeparatorHeader";
import {
  ModsLocked,
  rowHandlers,
  type ConflictBadge,
  type ModViewProps,
  type Relation,
  type RowHandlers,
} from "./types";
import {
  itemKey,
  ModDnd,
  useDragState,
  useModSortable,
  useMotionClass,
  useTargetGroup,
} from "./useModDnd";
import { t } from "@/lib/i18n";

interface ModPriorityListProps extends ModViewProps {
  columns: readonly ColumnDef[];
  /** Mods the search found; `null` without a search. The others are dimmed. */
  matches: ReadonlySet<number> | null;
  /** The match the search is on: the list scrolls to it. */
  currentMatch: number | null;
}

/** Row height (h-12) plus its bottom margin (mb-1), in pixels. */
const ROW_STRIDE = 52;

export function ModPriorityList(props: ModPriorityListProps) {
  const {
    items,
    separators,
    columns,
    selected,
    conflicts,
    related,
    onMove,
    matches,
    currentMatch,
  } = props;
  const handlers = rowHandlers(props);
  const scroller = useScrollElement();
  return (
    <div className="thm-mod-priority @container">
      <p className="mb-3 px-1 text-xs text-muted">
        {t("Drag to reorder. Mods lower in the list override the ones above.")}
      </p>

      {columns.length > 0 && (
        <div className="flex items-center gap-3 border border-transparent px-3 pb-1.5 text-[11px] font-medium uppercase tracking-wider text-muted">
          <span className="w-4 shrink-0" />
          <span className="w-6 shrink-0" />
          <span className="w-8 shrink-0" />
          <span className="min-w-24 grow truncate">{t("Name")}</span>
          {columns.map((column) => (
            <span
              key={column.id}
              className={cn("shrink-0", column.width, column.align === "right" && "text-right")}
            >
              {column.label}
            </span>
          ))}
          <span className="w-5 shrink-0" />
          <span className="w-9 shrink-0" />
          <span className="w-6 shrink-0" />
        </div>
      )}

      <ModDnd items={items} selected={selected} onMove={onMove} layout="list">
        <Rows
          items={items}
          scroller={scroller}
          columns={columns}
          selected={selected}
          conflicts={conflicts}
          related={related}
          separators={separators}
          matches={matches}
          currentMatch={currentMatch}
          handlers={handlers}
        />
      </ModDnd>
    </div>
  );
}

function Rows({
  items,
  scroller,
  columns,
  selected,
  conflicts,
  related,
  separators,
  matches,
  currentMatch,
  handlers,
}: Pick<
  ModPriorityListProps,
  | "items"
  | "columns"
  | "selected"
  | "conflicts"
  | "related"
  | "separators"
  | "matches"
  | "currentMatch"
> & {
  scroller: HTMLElement | null;
  handlers: RowHandlers;
}) {
  const { active } = useDragState();
  const activeIndex = active === null ? null : items.findIndex((item) => itemKey(item) === active);
  const rows = useVirtualRows<HTMLUListElement>({
    count: items.length,
    stride: ROW_STRIDE,
    scroller,
    pinned: activeIndex,
  });
  // Rows out of view may not exist yet, so the place comes from the index.
  // Only a new match scrolls: changes to the list leave the user where they are.
  useEffect(() => {
    const list = rows.ref.current;
    if (currentMatch === null || !list || !scroller) return;
    const index = items.findIndex((item) => item.kind === "mod" && item.mod.id === currentMatch);
    if (index < 0) return;
    const top = list.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
    const middle = (scroller.clientHeight - ROW_STRIDE) / 2;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    scroller.scrollTo({
      top: scroller.scrollTop + top + index * ROW_STRIDE - middle,
      behavior: calm ? "auto" : "smooth",
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentMatch, scroller]);
  return (
    <ul ref={rows.ref}>
      {rows.before > 0 && <li aria-hidden style={{ height: rows.before }} />}
      {items
        .slice(rows.start, rows.end)
        .map((item) =>
          item.kind === "separator" ? (
            <SortableSeparator
              key={itemKey(item)}
              item={item}
              handlers={separators}
              className="mb-1"
            />
          ) : (
            <Row
              key={itemKey(item)}
              mod={item.mod}
              group={item.group}
              position={item.mod.priority}
              columns={columns}
              isSelected={selected.has(item.mod.id)}
              badge={conflicts.get(item.mod.id)}
              relation={related.get(item.mod.id)}
              found={
                matches === null
                  ? undefined
                  : item.mod.id === currentMatch
                    ? "current"
                    : matches.has(item.mod.id)
                      ? "match"
                      : "other"
              }
              {...handlers}
            />
          ),
        )}
      {rows.after > 0 && <li aria-hidden style={{ height: rows.after }} />}
    </ul>
  );
}

interface RowProps extends RowHandlers {
  mod: ModEntry;
  /** The group the mod is in, to light it up while a mod is dragged in. */
  group: string | null;
  position: number;
  columns: readonly ColumnDef[];
  isSelected: boolean;
  badge: ConflictBadge | undefined;
  relation: Relation | undefined;
  /** What the search makes of the mod, while there is one. */
  found: "current" | "match" | "other" | undefined;
}

const Row = memo(function Row({
  mod,
  group,
  position,
  columns,
  isSelected,
  badge,
  relation,
  found,
  onToggle,
  onRemove,
  onReinstall,
  onProperties,
  onSelect,
  onContextMenu,
}: RowProps) {
  const locked = useContext(ModsLocked);
  const { attributes, listeners, setNodeRef, isDragging, dropProps } = useModSortable(
    `m:${mod.id}`,
  );
  const drag = useDragState();
  const motion = useMotionClass(group);
  const targetGroup = useTargetGroup();
  const inTarget = group !== null && targetGroup === group;
  const carried = drag.carried(`m:${mod.id}`);
  const count = drag.count;

  return (
    <li
      ref={setNodeRef}
      {...dropProps}
      onClick={(event) => onSelect(mod, event)}
      onContextMenu={(event) => onContextMenu(mod, event)}
      aria-selected={isSelected}
      className={cn(
        "mw-mod-row mb-1 flex h-12 items-center gap-3 rounded-ui px-3 text-sm transition-colors",
        motion,
        (carried || isDragging) && "opacity-40",
        isSelected
          ? "bg-accent/15"
          : inTarget
            ? "bg-accent/8"
            : relationClass(relation) || "bg-black/20 hover:bg-black/30",
        found === "current" && "outline-2 -outline-offset-2 outline-accent",
        found === "match" && "outline -outline-offset-1 outline-accent/50",
        found === "other" && "opacity-45",
      )}
    >
      <button
        aria-label={t("Reorder {name}", { name: mod.name })}
        className="w-4 shrink-0 cursor-grab touch-none text-muted hover:text-fg active:cursor-grabbing"
        {...attributes}
        {...listeners}
      >
        <GripVertical className="size-4" />
      </button>
      {isDragging && count > 1 ? (
        <span className="w-6 shrink-0 rounded-full bg-accent text-center text-[11px] font-semibold tabular-nums text-white">
          {count}
        </span>
      ) : (
        <span className="w-6 shrink-0 text-right text-xs tabular-nums text-muted">{position}</span>
      )}
      <ModIcon path={mod.icon} className="size-8 shrink-0" />
      <span className={cn("min-w-24 grow truncate font-medium", !mod.enabled && "text-fg/60")}>
        {mod.name}
      </span>
      <ModLabelChip mod={mod} />
      <UpdateChip mod={mod} />
      <RelationTag relation={relation} />
      {columns.map((column) => (
        <span
          key={column.id}
          className={cn(
            "shrink-0 truncate text-[13px] text-muted",
            column.width,
            column.align === "right" && "text-right tabular-nums",
          )}
        >
          {column.value(mod)}
        </span>
      ))}
      <ConflictMark badge={badge} />
      <Switch
        label={t("Enable {name}", { name: mod.name })}
        checked={mod.enabled}
        onChange={(enabled) => onToggle(mod, enabled)}
        disabled={locked || mod.blocked}
      />
      <ModActions
        mod={mod}
        onRemove={onRemove}
        onReinstall={onReinstall}
        onProperties={onProperties}
      />
    </li>
  );
});

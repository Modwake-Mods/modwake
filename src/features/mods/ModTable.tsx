import { memo, useContext } from "react";

import type { ModEntry } from "@/bindings";
import { useScrollElement } from "@/features/layout/ScrollContext";
import { cn } from "@/lib/cn";
import { formatBytes } from "@/lib/format";
import { useVirtualRows } from "@/lib/useVirtualRows";
import { Switch } from "@/ui";

import { ConflictMark, relationClass, RelationTag } from "./ConflictMark";
import { ModActions, ModLabelChip, UpdateChip } from "./ModActions";
import { ModIcon } from "./ModIcon";
import { SortableSeparator } from "./SeparatorHeader";
import {
  itemKey,
  ModDnd,
  useDragState,
  useModSortable,
  useMotionClass,
  useTargetGroup,
} from "./useModDnd";
import {
  ModsLocked,
  rowHandlers,
  type ConflictBadge,
  type ModViewProps,
  type Relation,
  type RowHandlers,
} from "./types";
import { t } from "@/lib/i18n";

/** Row height (h-13) in pixels, used by the virtualizer. */
const ROW_STRIDE = 52;
const GRID =
  "grid grid-cols-[3.5rem_1.25rem_minmax(0,2.5fr)_minmax(0,1fr)_minmax(0,1.2fr)_5rem_2rem] items-center gap-3";

export function ModTable(props: ModViewProps) {
  const { items, selected, onMove } = props;
  return (
    <div className="thm-mod-table">
      <div
        className={cn(
          GRID,
          "border-b border-line px-3 pb-2 text-[11px] font-medium uppercase tracking-wider text-muted",
        )}
      >
        <span>{t("On")}</span>
        <span />
        <span>{t("Name")}</span>
        <span>{t("Version")}</span>
        <span>{t("Author")}</span>
        <span className="text-right">{t("Size")}</span>
        <span />
      </div>
      <ModDnd items={items} selected={selected} onMove={onMove} layout="list">
        <Rows {...props} />
      </ModDnd>
    </div>
  );
}

function Rows(props: ModViewProps) {
  const { items, separators, selected, conflicts, related } = props;
  const handlers = rowHandlers(props);
  const scroller = useScrollElement();
  const { active } = useDragState();
  const activeIndex = active === null ? null : items.findIndex((item) => itemKey(item) === active);
  const rows = useVirtualRows<HTMLUListElement>({
    count: items.length,
    stride: ROW_STRIDE,
    scroller,
    pinned: activeIndex,
  });
  return (
    <ul ref={rows.ref} className="mt-1">
      {rows.before > 0 && <li aria-hidden style={{ height: rows.before }} />}
      {items
        .slice(rows.start, rows.end)
        .map((item) =>
          item.kind === "separator" ? (
            <SortableSeparator
              key={itemKey(item)}
              item={item}
              handlers={separators}
              className="h-13 pt-1"
            />
          ) : (
            <Row
              key={item.mod.id}
              mod={item.mod}
              group={item.group}
              isSelected={selected.has(item.mod.id)}
              badge={conflicts.get(item.mod.id)}
              relation={related.get(item.mod.id)}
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
  isSelected: boolean;
  badge: ConflictBadge | undefined;
  relation: Relation | undefined;
}

const Row = memo(function Row({
  mod,
  group,
  isSelected,
  badge,
  relation,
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
  return (
    <li
      ref={setNodeRef}
      {...dropProps}
      {...attributes}
      {...listeners}
      role="row"
      onClick={(event) => onSelect(mod, event)}
      onContextMenu={(event) => onContextMenu(mod, event)}
      aria-selected={isSelected}
      className={cn(
        "mw-mod-row h-13 rounded-ui px-3 text-sm transition-colors",
        motion,
        (isDragging || drag.carried(`m:${mod.id}`)) && "opacity-40",
        GRID,
        isSelected
          ? "bg-accent/15"
          : inTarget
            ? "bg-accent/8"
            : relationClass(relation) || "hover:bg-white/5",
        !mod.enabled && !isSelected && "text-fg/70",
      )}
    >
      <Switch
        label={t("Enable {name}", { name: mod.name })}
        checked={mod.enabled}
        onChange={(enabled) => onToggle(mod, enabled)}
        disabled={locked || mod.blocked}
      />
      <ConflictMark badge={badge} />
      <div className="flex min-w-0 items-center gap-3">
        <ModIcon path={mod.icon} className="size-9 shrink-0" />
        <span className="flex min-w-0 flex-col items-start">
          <span className="max-w-full truncate font-medium">{mod.name}</span>
          <span className="flex max-w-full gap-1">
            <ModLabelChip mod={mod} />
            <UpdateChip mod={mod} />
          </span>
        </span>
        <RelationTag relation={relation} />
      </div>
      <span className="truncate text-muted">{mod.version ?? "-"}</span>
      <span className="truncate text-muted">{mod.author ?? "-"}</span>
      <span className="text-right tabular-nums text-muted">{formatBytes(mod.sizeBytes)}</span>
      <ModActions
        mod={mod}
        onRemove={onRemove}
        onReinstall={onReinstall}
        onProperties={onProperties}
      />
    </li>
  );
});

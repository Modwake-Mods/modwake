import { memo, useContext } from "react";

import type { ModEntry } from "@/bindings";
import { cn } from "@/lib/cn";
import { formatBytes } from "@/lib/format";
import { Switch } from "@/ui";

import { ConflictMark, relationClass, RelationTag } from "./ConflictMark";
import { ModActions, ModLabelChip, UpdateChip } from "./ModActions";
import { ModIcon } from "./ModIcon";
import { GroupedGrid } from "./GroupedGrid";
import { ModDnd, useDragState, useModSortable, useMotionClass } from "./useModDnd";
import {
  ModsLocked,
  rowHandlers,
  type ConflictBadge,
  type ModViewProps,
  type Relation,
  type RowHandlers,
} from "./types";
import { t } from "@/lib/i18n";

/**
 * Cards use `content-visibility: auto` (see `.mw-mod-card`), so the browser
 * skips layout and paint for the ones off screen.
 */
export function ModGrid(props: ModViewProps) {
  const { items, separators, selected, conflicts, related } = props;
  const handlers = rowHandlers(props);
  return (
    <ModDnd items={items} selected={selected} onMove={props.onMove} layout="grid">
      <GroupedGrid
        items={items}
        separators={separators}
        gridClassName="thm-mod-grid grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3"
        renderCard={(item) => (
          <Card
            key={item.mod.id}
            mod={item.mod}
            group={item.group}
            isSelected={selected.has(item.mod.id)}
            badge={conflicts.get(item.mod.id)}
            relation={related.get(item.mod.id)}
            {...handlers}
          />
        )}
      />
    </ModDnd>
  );
}

interface CardProps extends RowHandlers {
  mod: ModEntry;
  group: string | null;
  isSelected: boolean;
  badge: ConflictBadge | undefined;
  relation: Relation | undefined;
}

const Card = memo(function Card({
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
}: CardProps) {
  const locked = useContext(ModsLocked);
  const { attributes, listeners, setNodeRef, isDragging, dropProps } = useModSortable(
    `m:${mod.id}`,
  );
  const drag = useDragState();
  const motion = useMotionClass(group);
  return (
    <li
      ref={setNodeRef}
      {...dropProps}
      {...attributes}
      {...listeners}
      onClick={(event) => onSelect(mod, event)}
      onContextMenu={(event) => onContextMenu(mod, event)}
      aria-selected={isSelected}
      className={cn(
        motion,
        (isDragging || drag.carried(`m:${mod.id}`)) && "opacity-40",
        "mw-mod-card flex flex-col gap-4 rounded-lg p-4 transition-colors",
        isSelected ? "bg-accent/15" : relationClass(relation) || "bg-black/20 hover:bg-black/30",
      )}
    >
      <div className="flex items-start gap-3">
        <ModIcon path={mod.icon} className="size-14 shrink-0" />
        <div className="min-w-0 grow pt-0.5">
          <p className="truncate text-sm font-medium">{mod.name}</p>
          <p className="truncate text-xs text-muted">
            {[mod.version, mod.author].filter(Boolean).join(" by ") || t("Unknown")}
          </p>
          <span className="mt-1 flex flex-wrap gap-1">
            <ModLabelChip mod={mod} />
            <UpdateChip mod={mod} />
          </span>
        </div>
        <ModActions
          mod={mod}
          onRemove={onRemove}
          onReinstall={onReinstall}
          onProperties={onProperties}
        />
      </div>
      <div className="flex items-center justify-between gap-2 text-xs text-muted">
        <span className="tabular-nums">{formatBytes(mod.sizeBytes)}</span>
        <RelationTag relation={relation} />
        <span className="ml-auto flex items-center gap-2">
          <ConflictMark badge={badge} />
          <Switch
            label={t("Enable {name}", { name: mod.name })}
            checked={mod.enabled}
            onChange={(enabled) => onToggle(mod, enabled)}
            disabled={locked || mod.blocked}
          />
        </span>
      </div>
    </li>
  );
});

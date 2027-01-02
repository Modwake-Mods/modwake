import { memo, useContext } from "react";

import type { ModEntry } from "@/bindings";
import { cn } from "@/lib/cn";
import { Switch } from "@/ui";

import { ConflictMark, relationClass } from "./ConflictMark";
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

interface ModTilesProps extends ModViewProps {
  /** Width of a tile's picture, in pixels. */
  size: number;
}

/** Square tiles where the mod's picture is the main thing. */
export function ModTiles(props: ModTilesProps) {
  const { items, separators, selected, conflicts, related, size } = props;
  const handlers = rowHandlers(props);
  return (
    <ModDnd items={items} selected={selected} onMove={props.onMove} layout="grid">
      <GroupedGrid
        items={items}
        separators={separators}
        gridClassName="thm-mod-tiles grid gap-3"
        gridStyle={{ gridTemplateColumns: `repeat(auto-fill, minmax(${size + 16}px, 1fr))` }}
        renderCard={(item) => (
          <Tile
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

interface TileProps extends RowHandlers {
  mod: ModEntry;
  group: string | null;
  isSelected: boolean;
  badge: ConflictBadge | undefined;
  relation: Relation | undefined;
}

const Tile = memo(function Tile({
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
}: TileProps) {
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
      onDoubleClick={() => onProperties(mod)}
      onContextMenu={(event) => onContextMenu(mod, event)}
      aria-selected={isSelected}
      title={mod.name}
      className={cn(
        motion,
        (isDragging || drag.carried(`m:${mod.id}`)) && "opacity-40",
        "mw-mod-card group/tile relative flex min-w-0 flex-col gap-2 rounded-lg p-2 transition-colors",
        isSelected ? "bg-accent/15" : relationClass(relation) || "bg-black/20 hover:bg-black/30",
      )}
    >
      <div className="relative">
        <ModIcon
          path={mod.icon}
          className={cn(
            "aspect-square w-full rounded-md transition-[filter,opacity]",
            !mod.enabled && "opacity-45 grayscale",
          )}
        />
        <span className="absolute left-1.5 top-1.5 flex max-w-[calc(100%-2.5rem)] flex-wrap gap-1">
          <ModLabelChip mod={mod} className="bg-black/70 backdrop-blur" />
          <UpdateChip mod={mod} />
        </span>
        <span className="absolute right-1 top-1 rounded-md bg-black/60 opacity-0 backdrop-blur transition-opacity group-hover/tile:opacity-100 group-aria-selected/tile:opacity-100">
          <ModActions
            mod={mod}
            onRemove={onRemove}
            onReinstall={onReinstall}
            onProperties={onProperties}
          />
        </span>
        {badge && (
          <span className="absolute bottom-1.5 left-1.5 rounded-md bg-black/70 px-1 py-0.5 backdrop-blur">
            <ConflictMark badge={badge} />
          </span>
        )}
      </div>
      <div className="thm-mod-caption flex min-w-0 items-center gap-2 px-0.5">
        <span
          className={cn(
            "min-w-0 grow truncate text-[13px] font-medium",
            !mod.enabled && "text-fg/60",
          )}
        >
          {mod.name}
          {/* Shown by themes with roomier tiles. */}
          {mod.author && (
            <span className="thm-mod-author hidden truncate text-xs font-normal text-muted">
              {t("By {author}", { author: mod.author })}
            </span>
          )}
        </span>
        <Switch
          label={t("Enable {name}", { name: mod.name })}
          checked={mod.enabled}
          onChange={(enabled) => onToggle(mod, enabled)}
          disabled={locked || mod.blocked}
        />
      </div>
    </li>
  );
});

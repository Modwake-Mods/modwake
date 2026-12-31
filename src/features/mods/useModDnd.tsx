import {
  closestCenter,
  DndContext,
  KeyboardSensor,
  MeasuringStrategy,
  PointerSensor,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragMoveEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { SortableContext, sortableKeyboardCoordinates, useSortable } from "@dnd-kit/sortable";
import { FolderClosed, FolderOutput, GripVertical } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { cn } from "@/lib/cn";

import { ModIcon } from "./ModIcon";
import { ModsLocked, type ViewItem } from "./types";
import { t } from "@/lib/i18n";

const DRAG_DISTANCE_PX = 5;
/** Measure droppables once per drag instead of on every frame. */
const MEASURING = { droppable: { strategy: MeasuringStrategy.BeforeDragging } };
/**
 * Rows and cards stay where they are while dragging: a line shows where
 * the drop lands and the group it joins lights up. Shifting the others
 * around made full-width group headers jump beside cards in the grid.
 */
const NO_SHIFT = () => null;

/** Drop key of the zone that takes mods out of their group. */
export const LOOSE_KEY = "loose";

/** How far outside the list the pointer still counts as on it, in pixels. */
const EDGE_PX = 24;

interface Point {
  x: number;
  y: number;
}

/** What the collision below reports: the pointer and the row's place on screen. */
interface Hit {
  pointer: Point;
  rect: DOMRect;
}

/**
 * The row the pointer is on, else the nearest one: first along the same
 * line of cards, then by distance to its edge. Only the pointer counts,
 * never the dragged card. Rows are measured live, because a long list
 * mounts new ones while it scrolls. Without a pointer (keyboard), the
 * closest row.
 */
const collision: CollisionDetection = (args) => {
  const pointer = args.pointerCoordinates;
  if (!pointer) {
    return closestCenter({
      ...args,
      droppableContainers: args.droppableContainers.filter((entry) => entry.id !== LOOSE_KEY),
    });
  }
  const { x, y } = pointer;
  let left = Infinity;
  let top = Infinity;
  let best: { id: string | number; rect: DOMRect; sameRow: boolean; distance: number } | null =
    null;
  for (const { id, node } of args.droppableContainers) {
    const rect = node.current?.getBoundingClientRect();
    if (!rect) continue;
    if (id === LOOSE_KEY) {
      // Everything below its top edge is outside the groups.
      if (y >= rect.top && x >= rect.left && x <= rect.right) {
        return [{ id, data: { pointer, rect } }];
      }
      continue;
    }
    left = Math.min(left, rect.left);
    top = Math.min(top, rect.top);
    const dx = Math.max(rect.left - x, 0, x - rect.right);
    const dy = Math.max(rect.top - y, 0, y - rect.bottom);
    const sameRow = dy === 0;
    const distance = Math.hypot(dx, dy);
    if (
      !best ||
      (sameRow && !best.sameRow) ||
      (sameRow === best.sameRow && distance < best.distance)
    ) {
      best = { id, rect, sameRow, distance };
    }
  }
  if (!best || x < left - EDGE_PX || y < top - EDGE_PX) return [];
  return [{ id: best.id, data: { pointer, rect: best.rect } }];
};

export const itemKey = (item: ViewItem) =>
  item.kind === "mod" ? `m:${item.mod.id}` : `s:${item.separator.id}`;

/** Where a drop lands: next to `key`, or inside the group `key` heads. */
export interface DropTarget {
  key: string;
  /** After `key` (below it in a list, right of it in a grid). */
  after: boolean;
  /** The group the dragged mods end up in. */
  group: string | null;
  /** Dropped on a group header: the mods join that group. */
  into: boolean;
  /** Over the dragged mods themselves: dropping there changes nothing. */
  still?: boolean;
}

interface DragState {
  /** Key of the row being dragged. */
  active: string | null;
  /** Mods the dragged row carries (the whole selection when it is in it). */
  count: number;
  /** Whether a row moves along with the dragged one. */
  carried: (key: string) => boolean;
  target: DropTarget | null;
}

const DragContext = createContext<DragState>({
  active: null,
  count: 1,
  carried: () => false,
  target: null,
});

export const useDragState = () => useContext(DragContext);

/** The group a dragged mod would join, to light it up. Null otherwise. */
export function useTargetGroup(): string | null {
  const { active, target } = useDragState();
  return active?.startsWith("m:") && target ? target.group : null;
}

/** Groups whose mods are fading in (just opened) or out (closing). */
export interface GroupMotionState {
  entering: ReadonlySet<string>;
  leaving: ReadonlySet<string>;
}

export const GroupMotion = createContext<GroupMotionState>({
  entering: new Set(),
  leaving: new Set(),
});

/** The fade class of a mod in `group`, while its group opens or closes. */
export function useMotionClass(group: string | null): string | undefined {
  const motion = useContext(GroupMotion);
  if (group === null) return undefined;
  if (motion.leaving.has(group)) return "mw-leave";
  if (motion.entering.has(group)) return "mw-enter";
  return undefined;
}

/**
 * A draggable row, card or header of a mods view. `dropProps` marks where
 * a drop would land, for the line the CSS draws (`data-drop`).
 */
export function useModSortable(key: string) {
  const locked = useContext(ModsLocked);
  const sortable = useSortable({ id: key, disabled: locked });
  const { target, active } = useDragState();
  let drop: "before" | "after" | "into" | undefined;
  if (target?.key === key && active !== key && !target.still) {
    drop = target.into ? "into" : target.after ? "after" : "before";
  }
  return {
    setNodeRef: sortable.setNodeRef,
    attributes: sortable.attributes,
    listeners: sortable.listeners,
    isDragging: sortable.isDragging,
    dropProps: { "data-drop": drop },
  };
}

interface ModDndProps {
  items: ViewItem[];
  selected: ReadonlySet<number>;
  /** `active` was dropped next to `over`; `after` tells which side. */
  onMove: (active: string, over: string, after: boolean) => void;
  layout: "list" | "grid";
  children: ReactNode;
}

/**
 * Drag and drop shared by every mods view: rows and cards move in the load
 * order and in and out of groups, and separators move with their mods.
 * Dropping a mod on a group's header or among its mods puts it in the group.
 */
export function ModDnd({ items, selected, onMove, layout, children }: ModDndProps) {
  const [active, setActive] = useState<string | null>(null);
  const [target, setTarget] = useState<DropTarget | null>(null);
  const targetRef = useRef<DropTarget | null>(null);
  const [origin, setOrigin] = useState<Point | null>(null);
  const keys = useMemo(() => items.map(itemKey), [items]);
  const byKey = useMemo(() => new Map(items.map((item) => [itemKey(item), item])), [items]);
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: DRAG_DISTANCE_PX } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const inSelection = active?.startsWith("m:") === true && selected.has(Number(active.slice(2)));
  const carried = (key: string) =>
    inSelection && key !== active && key.startsWith("m:") && selected.has(Number(key.slice(2)));
  const state = useMemo<DragState>(
    () => ({
      active,
      count: inSelection ? selected.size : 1,
      carried: (key) =>
        inSelection && key !== active && key.startsWith("m:") && selected.has(Number(key.slice(2))),
      target,
    }),
    [active, inSelection, selected, target],
  );

  const show = (next: DropTarget | null) => {
    const now = targetRef.current;
    if (now?.key === next?.key && now?.after === next?.after && now?.into === next?.into) return;
    targetRef.current = next;
    setTarget(next);
  };

  const onDragStart = ({ active: dragged, activatorEvent }: DragStartEvent) => {
    setOrigin(pointerOf(activatorEvent));
    setActive(String(dragged.id));
    show(null);
  };

  const onDragMove = ({ active: dragged, collisions }: DragMoveEvent) => {
    // Not `over`: dnd-kit updates it one step after the pointer moves.
    const found = collisions?.[0];
    if (!found) return show(null);
    const key = String(found.id);
    if (key === LOOSE_KEY) return show({ key, after: false, group: null, into: false });
    const hit = found.data as Partial<Hit> | undefined;
    const pointer = hit?.pointer;
    const rect = hit?.rect;
    const draggedKey = String(dragged.id);
    const entry = byKey.get(key);
    if (!entry) return show(null);
    const movingMod = draggedKey.startsWith("m:");
    const group = entry.kind === "mod" ? entry.group : entry.separator.id;
    // Well below the last group is outside of it, not in it.
    if (movingMod && group !== null && pointer && rect && pointer.y > rect.bottom + EDGE_PX) {
      return show(null);
    }
    if (key === draggedKey || carried(key)) {
      return show({ key, after: false, group, into: false, still: true });
    }
    // A group cannot land among its own mods.
    if (!movingMod && draggedKey === `s:${group}`) return show(null);
    // Mods dropped on a header join that group, wherever the pointer is.
    if (movingMod && entry.kind === "separator") {
      return show({ key, after: true, group, into: true });
    }
    // The half of the row under the pointer decides before or after.
    let after: boolean;
    if (!pointer || !rect) {
      after = keys.indexOf(key) > keys.indexOf(draggedKey);
    } else {
      const sameRow = pointer.y >= rect.top && pointer.y <= rect.bottom;
      after =
        layout === "grid" && sameRow && entry.kind === "mod"
          ? pointer.x > rect.left + rect.width / 2
          : pointer.y > rect.top + rect.height / 2;
    }
    show({ key, after, group: entry.kind === "mod" ? entry.group : null, into: false });
  };

  const finish = () => {
    setActive(null);
    show(null);
  };

  const onDragEnd = ({ active: dragged }: DragEndEvent) => {
    const drop = targetRef.current;
    finish();
    if (drop && !drop.still) onMove(String(dragged.id), drop.key, drop.after);
  };

  const dragged = active ? byKey.get(active) : undefined;
  // Mods in a group can always be taken out, even when every mod is in one.
  const inGroup = dragged?.kind === "mod" && dragged.group !== null;

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={collision}
      measuring={MEASURING}
      onDragStart={onDragStart}
      onDragMove={onDragMove}
      onDragEnd={onDragEnd}
      onDragCancel={finish}
    >
      <SortableContext items={keys} strategy={NO_SHIFT}>
        <DragContext.Provider value={state}>
          <div className={layout === "grid" ? "mw-dnd-grid" : "mw-dnd-list"}>
            {children}
            {inGroup && <LooseZone over={target?.key === LOOSE_KEY} />}
          </div>
        </DragContext.Provider>
      </SortableContext>
      {dragged && origin && <DragPreview item={dragged} count={state.count} origin={origin} />}
    </DndContext>
  );
}

/** Where mods are dropped to leave their group. It stays in view. */
function LooseZone({ over }: { over: boolean }) {
  const { setNodeRef } = useDroppable({ id: LOOSE_KEY });
  return (
    <div
      ref={setNodeRef}
      className={cn(
        "sticky bottom-4 z-20 mt-3 flex h-14 items-center justify-center gap-2 rounded-ui border-2 border-dashed text-sm font-medium backdrop-blur transition-colors",
        over ? "border-accent bg-accent/20 text-fg" : "border-line bg-bg/80 text-muted",
      )}
    >
      <FolderOutput className="size-4" />
      {t("Drop here to take out of the group")}
    </div>
  );
}

function pointerOf(event: Event | null): Point | null {
  if (!event) return null;
  if (event instanceof MouseEvent) return { x: event.clientX, y: event.clientY };
  if (typeof TouchEvent !== "undefined" && event instanceof TouchEvent) {
    const touch = event.touches[0];
    return touch ? { x: touch.clientX, y: touch.clientY } : null;
  }
  return null;
}

/** Where the preview hangs from the pointer. */
const hang = ({ x, y }: Point) => `translate3d(${x + 12}px, ${y + 12}px, 0)`;

/**
 * What hangs from the pointer: the mod (and how many go with it) or the
 * group. It follows the pointer itself, not the corner of the dragged card.
 */
function DragPreview({ item, count, origin }: { item: ViewItem; count: number; origin: Point }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const follow = (event: PointerEvent) => {
      if (box.current) box.current.style.transform = hang({ x: event.clientX, y: event.clientY });
    };
    window.addEventListener("pointermove", follow, true);
    return () => window.removeEventListener("pointermove", follow, true);
  }, []);
  return createPortal(
    <div
      ref={box}
      style={{ transform: hang(origin) }}
      className="pointer-events-none fixed left-0 top-0 z-[500] flex h-11 w-max max-w-72 items-center gap-2.5 rounded-ui border border-accent-soft/60 bg-surface px-3 text-sm shadow-2xl"
    >
      <GripVertical className="size-4 shrink-0 text-muted" />
      {item.kind === "separator" ? (
        <>
          <FolderClosed className="size-5 shrink-0 text-accent-soft" />
          <span className="min-w-0 truncate font-medium">{item.separator.name}</span>
          <span className="shrink-0 text-xs text-muted">({item.mods.length})</span>
        </>
      ) : (
        <>
          <ModIcon path={item.mod.icon} className="size-7 shrink-0" />
          <span className="min-w-0 truncate font-medium">{item.mod.name}</span>
          {count > 1 && (
            <span className="shrink-0 rounded-full bg-accent px-1.5 text-[11px] font-semibold tabular-nums text-white">
              +{count - 1}
            </span>
          )}
        </>
      )}
    </div>,
    document.body,
  );
}

import { createContext, type MouseEvent } from "react";

import type { ModEntry, Separator } from "@/bindings";

/** How a mod relates to the conflicts of the game. */
export interface ConflictBadge {
  /** Mods this one overwrites. */
  wins: number;
  /** Mods that overwrite this one. */
  loses: number;
}

/** Relation of a row to the single selected mod, used to highlight conflicts. */
export type Relation = "beats" | "beaten";

/** A row of a mods view: a separator header or a mod. */
export type ViewItem =
  | { kind: "separator"; separator: Separator; mods: ModEntry[]; shown: number }
  | { kind: "mod"; mod: ModEntry; group: string | null };

export interface SeparatorHandlers {
  onCollapse: (separator: Separator, collapsed: boolean) => void;
  onRename: (separator: Separator, name: string) => void;
  /** Turns every mod of the group on or off. */
  onEnableGroup: (mods: ModEntry[], enabled: boolean) => void;
  onSeparatorMenu: (separator: Separator, mods: ModEntry[], event: MouseEvent) => void;
}

export interface ModViewProps {
  /** Mods shown, in order, without separators. */
  mods: ModEntry[];
  /** What the view draws: mods, and separators when there are any. */
  items: ViewItem[];
  separators: SeparatorHandlers;
  /**
   * A row was dropped on another. `active` and `over` are row keys
   * (`m:<mod id>` or `s:<separator id>`); `down` tells which way it went.
   */
  onMove: (active: string, over: string, down: boolean) => void;
  selected: ReadonlySet<number>;
  /** Conflicts among enabled mods, by mod id. */
  conflicts: ReadonlyMap<number, ConflictBadge>;
  /** Conflict relation of each mod to the selected one. */
  related: ReadonlyMap<number, Relation>;
  onToggle: (mod: ModEntry, enabled: boolean) => void;
  onRemove: (mod: ModEntry) => void;
  /** Installs the mod again from its kept archive, to pick other options. */
  onReinstall: (mod: ModEntry) => void;
  onProperties: (mod: ModEntry) => void;
  /** Plain, ctrl and shift clicks on a row. Clicks on controls are already filtered out. */
  onSelect: (mod: ModEntry, event: MouseEvent) => void;
  onContextMenu: (mod: ModEntry, event: MouseEvent) => void;
}

export type RowHandlers = Pick<
  ModViewProps,
  "onToggle" | "onRemove" | "onReinstall" | "onProperties" | "onSelect" | "onContextMenu"
>;

/** The row handlers of a view's props, to pass on to each row. */
export function rowHandlers(props: RowHandlers): RowHandlers {
  const { onToggle, onRemove, onReinstall, onProperties, onSelect, onContextMenu } = props;
  return { onToggle, onRemove, onReinstall, onProperties, onSelect, onContextMenu };
}

/** True while the game is being deployed: mods cannot change until it ends. */
export const ModsLocked = createContext(false);

/** Loaders the instance in use runs, to warn about mods made for another one. */
export interface ModsCompatibility {
  /** Every loader the game's plugin knows. */
  loaders: readonly string[];
  /** Loaders the instance runs. Empty when unknown: nothing is flagged. */
  accepts: readonly string[];
  instance: string;
  /** The game leaves these mods out of the deployment. */
  skipped: boolean;
}

export const ModsCompat = createContext<ModsCompatibility | null>(null);

/** Whether a mod is made for a loader the instance in use does not run. */
export function isIncompatible(mod: ModEntry, compat: ModsCompatibility | null): boolean {
  const loader = mod.label?.id;
  if (!compat || !loader || compat.accepts.length === 0) return false;
  return compat.loaders.includes(loader) && !compat.accepts.includes(loader);
}

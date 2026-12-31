import type { DraggableAttributes, DraggableSyntheticListeners } from "@dnd-kit/core";
import { ChevronRight, FolderInput, GripVertical, MoreVertical } from "lucide-react";
import { useContext, useEffect, useRef, useState, type MouseEvent } from "react";

import type { ModEntry, Separator } from "@/bindings";
import { cn } from "@/lib/cn";
import { Switch } from "@/ui";

import { ModsLocked, type SeparatorHandlers, type ViewItem } from "./types";
import { GroupMotion, useModSortable, useTargetGroup } from "./useModDnd";
import { t } from "@/lib/i18n";

interface SeparatorHeaderProps extends SeparatorHandlers {
  separator: Separator;
  mods: ModEntry[];
  /** Mods of the group the current search shows. */
  shown: number;
  handle?: { attributes: DraggableAttributes; listeners: DraggableSyntheticListeners };
  /** A dragged mod would join this group: `into` when over the header. */
  dropping?: "into" | "member";
  className?: string;
}

/**
 * The header of a group of mods: name (click to rename), how many of its
 * mods are on, a switch for all of them, and a chevron to fold it.
 */
export function SeparatorHeader({
  separator,
  mods,
  shown,
  handle,
  dropping,
  className,
  onCollapse,
  onRename,
  onEnableGroup,
  onSeparatorMenu,
}: SeparatorHeaderProps) {
  const locked = useContext(ModsLocked);
  // A closing group shows closed while its mods fade out.
  const motion = useContext(GroupMotion);
  const collapsed = separator.collapsed || motion.leaving.has(separator.id);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(separator.name);
  const input = useRef<HTMLInputElement>(null);
  const enabled = mods.filter((mod) => mod.enabled).length;
  const allOn = mods.length > 0 && enabled === mods.length;

  useEffect(() => {
    if (editing) {
      input.current?.focus();
      input.current?.select();
    }
  }, [editing]);

  const commit = () => {
    setEditing(false);
    const name = draft.trim();
    if (name && name !== separator.name) onRename(separator, name);
    else setDraft(separator.name);
  };

  const toggle = (event: MouseEvent) => {
    if ((event.target as HTMLElement).closest("button, input, [role=switch]")) return;
    onCollapse(separator, !collapsed);
  };

  return (
    <div
      onClick={toggle}
      onContextMenu={(event) => {
        event.stopPropagation();
        onSeparatorMenu(separator, mods, event);
      }}
      className={cn(
        "mw-separator group/sep flex h-12 cursor-pointer select-none items-center gap-2 rounded-ui px-1 text-sm transition-colors",
        dropping === "into" &&
          "bg-accent/15 outline-2 -outline-offset-2 outline-dashed outline-accent",
        dropping === "member" && "bg-accent/8",
        className,
      )}
    >
      {handle && (
        <button
          aria-label={t("Move {name}", { name: separator.name })}
          className="w-4 shrink-0 cursor-grab touch-none text-muted opacity-60 hover:text-fg hover:opacity-100 active:cursor-grabbing"
          {...handle.attributes}
          {...handle.listeners}
        >
          <GripVertical className="size-4" />
        </button>
      )}
      <button
        aria-label={
          collapsed
            ? t("Expand {name}", { name: separator.name })
            : t("Collapse {name}", { name: separator.name })
        }
        aria-expanded={!collapsed}
        onClick={() => onCollapse(separator, !collapsed)}
        className="shrink-0 rounded-md p-0.5 text-muted transition-colors hover:bg-white/10 hover:text-fg"
      >
        <ChevronRight
          className={cn("size-4 transition-transform duration-150", !collapsed && "rotate-90")}
        />
      </button>
      {editing ? (
        <input
          ref={input}
          value={draft}
          maxLength={80}
          spellCheck={false}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === "Enter") commit();
            if (event.key === "Escape") {
              setDraft(separator.name);
              setEditing(false);
            }
          }}
          className="h-8 min-w-0 max-w-80 grow rounded-md border border-accent/60 bg-black/30 px-2 text-sm font-semibold outline-none"
        />
      ) : (
        <button
          title={t("Click to rename")}
          onClick={() => {
            setDraft(separator.name);
            setEditing(true);
          }}
          className="min-w-0 truncate rounded-md px-1 py-0.5 text-left font-semibold text-fg hover:bg-white/10"
        >
          {separator.name}
        </button>
      )}
      <span
        className="shrink-0 text-xs tabular-nums text-muted"
        title={t("{enabled} of {count} on", { enabled, count: mods.length })}
      >
        ({enabled}/{mods.length} {mods.length === 1 ? t("mod") : t("mods")})
        {shown !== mods.length && ` ${t("· {shown} shown", { shown })}`}
      </span>
      {dropping === "into" ? (
        <span className="flex min-w-0 grow items-center gap-1.5 text-xs font-medium text-accent-soft">
          <FolderInput className="size-3.5 shrink-0" />
          <span className="truncate">{t("Drop to add to {name}", { name: separator.name })}</span>
        </span>
      ) : (
        <span className="h-px min-w-4 grow bg-line" />
      )}
      <Switch
        label={
          allOn
            ? t("Disable every mod in {name}", { name: separator.name })
            : t("Enable every mod in {name}", { name: separator.name })
        }
        checked={allOn}
        disabled={locked || mods.length === 0}
        onChange={(on) => onEnableGroup(mods, on)}
      />
      <button
        aria-label={t("Actions for {name}", { name: separator.name })}
        onClick={(event) => onSeparatorMenu(separator, mods, event)}
        className="shrink-0 rounded-md p-1 text-muted transition-colors hover:bg-white/10 hover:text-fg"
      >
        <MoreVertical className="size-4" />
      </button>
    </div>
  );
}

/** A separator row that can be dragged, with its mods, in any view. */
export function SortableSeparator({
  item,
  handlers,
  className,
}: {
  item: Extract<ViewItem, { kind: "separator" }>;
  handlers: SeparatorHandlers;
  className?: string;
}) {
  const key = `s:${item.separator.id}`;
  const { attributes, listeners, setNodeRef, isDragging, dropProps } = useModSortable(key);
  const targetGroup = useTargetGroup();
  const dropping =
    dropProps["data-drop"] === "into"
      ? "into"
      : targetGroup === item.separator.id
        ? "member"
        : undefined;
  return (
    <li
      ref={setNodeRef}
      {...(dropping ? {} : dropProps)}
      className={cn("mw-separator-item rounded-ui", className, isDragging && "opacity-40")}
    >
      <SeparatorHeader
        separator={item.separator}
        mods={item.mods}
        shown={item.shown}
        handle={{ attributes, listeners }}
        dropping={dropping}
        {...handlers}
      />
    </li>
  );
}

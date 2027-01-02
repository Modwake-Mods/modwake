import {
  closestCenter,
  DndContext,
  KeyboardSensor,
  MeasuringStrategy,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Check, GripVertical, Lock, RotateCcw, Save, Wand2 } from "lucide-react";
import { memo, useCallback, useMemo, useState } from "react";

import type { GameSummary, LoadOrder, PluginFile, SortSuggestion } from "@/bindings";
import { gameDetailsKey, useGameDetails } from "@/features/games/hooks";
import { useScrollElement } from "@/features/layout/ScrollContext";
import { historyKey, loadOrderKey } from "@/features/mods/hooks";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { useDeployLock } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { useVirtualRows } from "@/lib/useVirtualRows";
import { Button, Dialog, EmptyState, Spinner, Switch, Tooltip, useToast } from "@/ui";
import { t } from "@/lib/i18n";

import { missingMasters, PluginIssuesDialog } from "./PluginIssuesDialog";

const ROW_STRIDE = 44;
const MEASURING = { droppable: { strategy: MeasuringStrategy.BeforeDragging } };

interface Draft {
  order: string[];
  active: ReadonlySet<string>;
}

function draftOf(order: LoadOrder): Draft {
  return {
    order: order.plugins.map((p) => p.name),
    active: new Set(order.plugins.filter((p) => p.active).map((p) => p.name)),
  };
}

/**
 * The plugin load order of the game. It is separate from the mod priority:
 * mod priority decides which file wins, plugin order decides which record
 * wins inside the game.
 */
export function PluginsPanel({ game }: { game: GameSummary }) {
  const client = useQueryClient();
  const toast = useToast();
  const {
    data: order,
    isPending,
    error,
  } = useQuery({
    queryKey: loadOrderKey(game.id),
    queryFn: () => ipc.loadOrder(game.id),
  });
  const [draft, setDraft] = useState<Draft | null>(null);
  const [suggestion, setSuggestion] = useState<SortSuggestion | null>(null);
  const [showIssues, setShowIssues] = useState(false);
  const openIssues = useCallback(() => setShowIssues(true), []);
  const deploying = useDeployLock(game.id);
  const { data: details } = useGameDetails(game.id);
  const options = useMutation({
    mutationFn: ({ autoEnable, autoSort }: { autoEnable: boolean; autoSort: boolean }) =>
      ipc.setPluginOptions(game.id, autoEnable, autoSort),
    onSettled: () => client.invalidateQueries({ queryKey: gameDetailsKey(game.id) }),
    onError: (err) => toast.push("error", errorMessage(err)),
  });
  const autoEnable = details?.autoEnablePlugins ?? false;
  const autoSort = details?.autoSortPlugins ?? false;

  const save = useMutation({
    mutationFn: (next: Draft) =>
      ipc.saveLoadOrder(
        game.id,
        next.order.map((name) => ({ name, active: next.active.has(name) })),
      ),
    onSuccess: (saved) => {
      client.setQueryData(loadOrderKey(game.id), saved);
      void client.invalidateQueries({ queryKey: historyKey(game.id) });
      setDraft(null);
      toast.push("success", t("Plugin order saved."));
    },
    onError: (err) => toast.push("error", errorMessage(err)),
  });

  const suggest = useMutation({
    mutationFn: () => ipc.suggestLoadOrder(game.id),
    onSuccess: setSuggestion,
    onError: (err) => toast.push("error", errorMessage(err)),
  });

  if (isPending) return <Spinner />;
  if (error || !order) {
    return <EmptyState title={t("The plugin list is not available")} hint={errorMessage(error)} />;
  }

  const current = draft ?? draftOf(order);
  const byName = new Map(order.plugins.map((p) => [p.name, p]));
  const dirty = draft !== null;
  const activeFull = current.order.filter(
    (n) => current.active.has(n) && !byName.get(n)?.light,
  ).length;
  const activeLight = current.order.filter(
    (n) => current.active.has(n) && byName.get(n)?.light,
  ).length;
  const loaded = loadedSet(current, byName);
  const issues = missingMasters(order.plugins, loaded);
  const missing = issues.length;

  const toggle = (name: string) => {
    const active = new Set(current.active);
    if (!active.delete(name)) active.add(name);
    setDraft({ order: current.order, active });
  };

  return (
    <div className="animate-fade-in space-y-4">
      <p className="text-xs text-muted">
        {t("Mod priority decides which")} <em>{t("file")}</em>{" "}
        {t("wins. The plugin order decides which")} <em>{t("record")}</em>{" "}
        {t("wins inside the game.")}
      </p>

      <div className="flex flex-wrap gap-x-8 gap-y-2 rounded-ui bg-black/20 px-4 py-3">
        <PluginOption
          label={t("Activate plugins of enabled mods")}
          hint={t("Turns on the plugins of the mods you enable.")}
          checked={autoEnable}
          disabled={!details || !order.writable || options.isPending}
          onChange={(value) => options.mutate({ autoEnable: value, autoSort })}
        />
        <PluginOption
          label={t("Sort automatically{value}", {
            value: details?.sorter ? ` ${t("with {sorter}", { sorter: details.sorter })}` : "",
          })}
          hint={t("Sorts after every deploy, over your manual changes.")}
          checked={autoSort}
          disabled={!details || !order.writable || options.isPending}
          onChange={(value) => options.mutate({ autoEnable, autoSort: value })}
        />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Counter label={t("Full")} value={activeFull} max={order.maxFull} />
          <Counter label={t("Light")} value={activeLight} max={order.maxLight} />
          {missing > 0 && (
            <button
              onClick={openIssues}
              className="flex items-center gap-1.5 rounded-ui bg-danger/15 px-2.5 py-1 text-xs text-danger transition-colors hover:bg-danger/25"
            >
              <AlertTriangle className="size-3.5" />
              {missing === 1
                ? t("{missing} missing master", { missing })
                : t("{missing} missing masters", { missing })}
            </button>
          )}
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            className="px-3 py-1.5"
            disabled={!order.writable || suggest.isPending || deploying}
            onClick={() => suggest.mutate()}
          >
            <Wand2 className={cn("size-4", suggest.isPending && "animate-pulse")} />
            {suggest.isPending ? t("Sorting") : t("Sort")}
          </Button>
          <Button
            variant="ghost"
            disabled={!dirty || save.isPending}
            onClick={() => setDraft(null)}
          >
            <RotateCcw className="size-4" />
            {t("Revert")}
          </Button>
          <Button
            disabled={!dirty || !order.writable || save.isPending || deploying}
            onClick={() => save.mutate(current)}
          >
            <Save className="size-4" />
            {save.isPending ? t("Saving") : t("Save")}
          </Button>
        </div>
      </div>

      {!order.writable && (
        <p className="rounded-ui border border-warning/30 bg-warning/10 px-3 py-2 text-xs">
          {order.listFile
            ? t("Read-only: its permission is turned off in Manage game.")
            : t("Modwake could not find where the game keeps its plugin list.")}
        </p>
      )}

      {current.order.length === 0 ? (
        <EmptyState
          title={t("No plugins found")}
          hint={t("They appear once mods that contain them are deployed.")}
        />
      ) : (
        <PluginList
          order={current.order}
          active={current.active}
          byName={byName}
          editable={order.writable}
          onReorder={(next) => setDraft({ order: next, active: current.active })}
          onToggle={toggle}
          onShowIssues={openIssues}
        />
      )}
      {order.listFile && (
        <p className="text-[11px] text-muted">
          {t("Saved to {listFile}", { listFile: order.listFile })}
        </p>
      )}

      {showIssues && (
        <PluginIssuesDialog
          missing={issues}
          editable={order.writable}
          onActivate={(names) =>
            setDraft({ order: current.order, active: new Set([...current.active, ...names]) })
          }
          onClose={() => setShowIssues(false)}
        />
      )}

      {suggestion && (
        <SortDialog
          current={current.order}
          suggestion={suggestion}
          onClose={() => setSuggestion(null)}
          onApply={() => {
            setDraft({ order: suggestion.order, active: current.active });
            setSuggestion(null);
          }}
        />
      )}
    </div>
  );
}

/** Lowercase names of the plugins the game will load: active or implicit. */
function loadedSet(draft: Draft, byName: ReadonlyMap<string, PluginFile>): Set<string> {
  const loaded = new Set<string>();
  for (const name of draft.order) {
    if (draft.active.has(name) || byName.get(name)?.implicit) loaded.add(name.toLowerCase());
  }
  return loaded;
}

function PluginOption({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  disabled: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <Tooltip label={hint}>
      <span className="flex items-center gap-2.5 text-sm">
        <Switch label={label} checked={checked} disabled={disabled} onChange={onChange} />
        {label}
      </span>
    </Tooltip>
  );
}

function Counter({ label, value, max }: { label: string; value: number; max: number | null }) {
  const over = max !== null && value > max;
  return (
    <span
      className={cn(
        "rounded-ui px-2.5 py-1 text-xs tabular-nums",
        over ? "bg-danger/15 text-danger" : "bg-black/20 text-muted",
      )}
    >
      {label} {value}
      {max !== null && ` / ${max}`}
    </span>
  );
}

interface PluginListProps {
  order: string[];
  active: ReadonlySet<string>;
  byName: ReadonlyMap<string, PluginFile>;
  editable: boolean;
  onReorder: (order: string[]) => void;
  onToggle: (name: string) => void;
  onShowIssues: () => void;
}

function PluginList({
  order,
  active,
  byName,
  editable,
  onReorder,
  onToggle,
  onShowIssues,
}: PluginListProps) {
  const scroller = useScrollElement();
  const [dragging, setDragging] = useState<string | null>(null);
  const draggingIndex = dragging === null ? null : order.indexOf(dragging);
  const rows = useVirtualRows<HTMLUListElement>({
    count: order.length,
    stride: ROW_STRIDE,
    scroller,
    pinned: draggingIndex,
  });
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const firstMovable = useMemo(
    () => order.findIndex((name) => !byName.get(name)?.implicit),
    [order, byName],
  );
  const loaded = useMemo(() => loadedSet({ order, active }, byName), [order, active, byName]);

  const onDragEnd = ({ active: dragged, over }: DragEndEvent) => {
    setDragging(null);
    if (!over || dragged.id === over.id) return;
    const from = order.indexOf(String(dragged.id));
    let to = order.indexOf(String(over.id));
    if (from < 0 || to < 0) return;
    // Implicit plugins stay on top.
    if (firstMovable >= 0) to = Math.max(to, firstMovable);
    onReorder(arrayMove(order, from, to));
  };

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      measuring={MEASURING}
      onDragStart={({ active: dragged }: DragStartEvent) => setDragging(String(dragged.id))}
      onDragEnd={onDragEnd}
      onDragCancel={() => setDragging(null)}
    >
      <SortableContext items={order} strategy={verticalListSortingStrategy}>
        <ul ref={rows.ref}>
          {rows.before > 0 && <li aria-hidden style={{ height: rows.before }} />}
          {order.slice(rows.start, rows.end).map((name, offset) => {
            const plugin = byName.get(name);
            if (!plugin) return null;
            return (
              <PluginRow
                key={name}
                plugin={plugin}
                index={rows.start + offset}
                active={active.has(name) || plugin.implicit}
                missing={plugin.masters.filter((m) => !loaded.has(m.toLowerCase()))}
                editable={editable}
                onToggle={onToggle}
                onShowIssues={onShowIssues}
              />
            );
          })}
          {rows.after > 0 && <li aria-hidden style={{ height: rows.after }} />}
        </ul>
      </SortableContext>
    </DndContext>
  );
}

interface PluginRowProps {
  plugin: PluginFile;
  index: number;
  active: boolean;
  missing: string[];
  editable: boolean;
  onToggle: (name: string) => void;
  onShowIssues: () => void;
}

const PluginRow = memo(function PluginRow({
  plugin,
  index,
  active,
  missing,
  editable,
  onToggle,
  onShowIssues,
}: PluginRowProps) {
  const locked = plugin.implicit || !editable;
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: plugin.name,
    disabled: locked,
  });
  const ext = plugin.name.split(".").pop()?.toUpperCase() ?? "";

  return (
    <li
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      className={cn(
        "mb-1 flex h-10 items-center gap-3 rounded-ui border px-3 text-sm",
        isDragging
          ? "relative z-10 border-accent-soft/60 bg-surface shadow-2xl"
          : "border-transparent bg-black/20",
        !active && "text-fg/55",
      )}
    >
      {locked ? (
        <Lock className="size-3.5 w-4 shrink-0 text-muted/60" />
      ) : (
        <button
          aria-label={t("Reorder {name}", { name: plugin.name })}
          className="w-4 shrink-0 cursor-grab touch-none text-muted hover:text-fg active:cursor-grabbing"
          {...attributes}
          {...listeners}
        >
          <GripVertical className="size-4" />
        </button>
      )}
      <span className="w-8 shrink-0 text-right text-xs tabular-nums text-muted">{index + 1}</span>
      <button
        role="checkbox"
        aria-checked={active}
        aria-label={t("Activate {name}", { name: plugin.name })}
        disabled={locked}
        onClick={() => onToggle(plugin.name)}
        className={cn(
          "flex size-4 shrink-0 items-center justify-center rounded-[4px] border",
          active ? "border-accent bg-accent text-accent-fg" : "border-white/25",
          locked && "opacity-60",
        )}
      >
        {active && <Check className="size-3" strokeWidth={3} />}
      </button>
      <span className="min-w-0 grow truncate">{plugin.name}</span>
      {missing.length > 0 && active && (
        <Tooltip label={t("Missing masters: {list}", { list: missing.join(", ") })}>
          <button
            onClick={onShowIssues}
            className="flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-xs text-danger transition-colors hover:bg-danger/15"
          >
            <AlertTriangle className="size-3.5" />
            {t("Missing master")}
          </button>
        </Tooltip>
      )}
      {plugin.provider && (
        <Tooltip label={t("From {provider}", { provider: plugin.provider })}>
          <span className="max-w-48 shrink-0 truncate text-xs text-muted">{plugin.provider}</span>
        </Tooltip>
      )}
      <span className="flex w-28 shrink-0 justify-end gap-1">
        {plugin.implicit && <Flag tone="muted">{t("Game")}</Flag>}
        {plugin.master && <Flag tone="accent">{t("Master")}</Flag>}
        {plugin.light && <Flag tone="success">{t("Light")}</Flag>}
        {!plugin.master && !plugin.light && <Flag tone="muted">{ext}</Flag>}
      </span>
    </li>
  );
});

function Flag({ tone, children }: { tone: "accent" | "success" | "muted"; children: string }) {
  return (
    <span
      className={cn(
        "rounded-md px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider",
        tone === "accent" && "bg-accent/15 text-accent-soft",
        tone === "success" && "bg-success/15 text-success",
        tone === "muted" && "bg-white/5 text-muted",
      )}
    >
      {children}
    </span>
  );
}

/** Shows what the sorter would move before anything changes. */
function SortDialog({
  current,
  suggestion,
  onApply,
  onClose,
}: {
  current: string[];
  suggestion: SortSuggestion;
  onApply: () => void;
  onClose: () => void;
}) {
  const moves = suggestion.order
    .map((name, to) => ({ name, from: current.indexOf(name), to }))
    .filter((move) => move.from !== move.to);
  const unchanged = moves.length === 0;

  return (
    <Dialog
      open
      title={t("Suggested plugin order ({sorter})", { sorter: suggestion.sorter })}
      onClose={onClose}
      size="md"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Close")}
          </Button>
          <Button disabled={unchanged} onClick={onApply}>
            {t("Apply to the list")}
          </Button>
        </>
      }
    >
      <p className="mb-3 text-xs text-muted">
        {suggestion.sorter === "LOOT"
          ? t("Sorted by LOOT with its community rules.")
          : t("Every plugin goes after the masters it needs.")}
      </p>
      {suggestion.note && (
        <p className="mb-3 rounded-ui border border-warning/30 bg-warning/10 px-3 py-2 text-xs">
          {suggestion.note}
        </p>
      )}
      {unchanged ? (
        <p className="py-6 text-center text-sm">{t("The order is already right.")}</p>
      ) : (
        <ul className="max-h-80 space-y-1 overflow-y-auto">
          {moves.map((move) => (
            <li
              key={move.name}
              className="flex items-center gap-3 rounded-ui bg-black/20 px-3 py-1.5 text-sm"
            >
              <span className="min-w-0 grow truncate">{move.name}</span>
              <span className="shrink-0 font-mono text-xs tabular-nums text-muted">
                {move.from + 1} → {move.to + 1}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

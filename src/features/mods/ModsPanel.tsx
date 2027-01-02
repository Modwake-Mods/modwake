import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  ArrowDownAZ,
  ArrowDownWideNarrow,
  ArrowUpAZ,
  CheckSquare,
  ChevronDown,
  ChevronsDownUp,
  ChevronsUpDown,
  ChevronUp,
  CloudDownload,
  Columns3,
  FileArchive,
  FolderInput,
  FolderOpen,
  FolderPlus,
  Info,
  LayoutGrid,
  List,
  ListOrdered,
  PackageOpen,
  Plus,
  Power,
  PowerOff,
  RefreshCw,
  RotateCcw,
  SeparatorHorizontal,
  Square,
  SquareStack,
  Trash2,
  X,
  Zap,
  Compass,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
} from "react";

import type { GameSummary, ModEntry, ModsView, Separator, SeparatorLayout } from "@/bindings";
import { useSettings, useUpdateSettings } from "@/features/settings/hooks";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { useLocalStorage } from "@/lib/useLocalStorage";
import {
  Button,
  EmptyState,
  Menu,
  MenuCheckboxItem,
  MenuItem,
  MenuLabel,
  SearchInput,
  Spinner,
  Tooltip,
  useContextMenu,
  type ContextMenuEntry,
  toolButtonClass,
  useToast,
} from "@/ui";

import { COLUMNS, DEFAULT_COLUMNS, type ColumnId } from "./columns";
import {
  modsKey,
  useConflictBadges,
  useConflicts,
  useMods,
  useRelations,
  useRemoveMods,
  useReorderMods,
  useSetModsEnabled,
} from "./hooks";
import { useExportPackage } from "./ExportDialog";
import { ModGrid } from "./ModGrid";
import { ModPriorityList } from "./ModPriorityList";
import { ModTable } from "./ModTable";
import { ModTiles } from "./ModTiles";
import { useRemoteMod } from "./remote";
import {
  fromTokens,
  moveGroup,
  moveIntoGroup,
  moveMods,
  newSeparatorId,
  tokenKey,
  useTokens,
  useSaveSeparators,
  useSeparators,
  type Token,
} from "./separators";
import {
  isIncompatible,
  ModsCompat,
  ModsLocked,
  type ModsCompatibility,
  type SeparatorHandlers,
  type ViewItem,
} from "./types";
import { CollectionBanner } from "./Collection";
import { DependenciesBanner } from "./Dependencies";
import { MissingLoaderBanner } from "./MissingLoaderBanner";
import { errorMessage } from "./notify";
import { TileSizeButton } from "./TileSizeButton";
import { GroupMotion, LOOSE_KEY, type GroupMotionState } from "./useModDnd";
import { separatorName } from "./SeparatorHeader";
import { useConfirmRemove } from "./useConfirmRemove";
import type { ModInstaller } from "./useModInstaller";
import { t } from "@/lib/i18n";

type SortKey = "priority" | "name" | "size";
type Direction = "asc" | "desc";

const SORT_LABELS: Record<SortKey, string> = {
  priority: t("Load order"),
  name: t("Name"),
  size: t("Size"),
};

const compare: Record<SortKey, (a: ModEntry, b: ModEntry) => number> = {
  priority: (a, b) => a.priority - b.priority,
  name: (a, b) => a.name.localeCompare(b.name),
  size: (a, b) => a.sizeBytes - b.sizeBytes,
};

const VIEWS = [
  { mode: "priority", label: t("Load order"), icon: ListOrdered },
  { mode: "list", label: t("List"), icon: List },
  { mode: "grid", label: t("Grid"), icon: LayoutGrid },
  { mode: "tiles", label: t("Tiles"), icon: SquareStack },
] as const satisfies readonly { mode: ModsView; label: string; icon: unknown }[];

const iconButton = toolButtonClass;

const EMPTY: ModEntry[] = [];
const NO_LAYOUT: SeparatorLayout = { separators: [], order: [] };

interface ModsPanelProps {
  game: GameSummary;
  installer: ModInstaller;
  /** The game is being deployed: nothing can change until it ends. */
  locked: boolean;
  onShowConflicts: (mod: ModEntry) => void;
  onProperties: (mod: ModEntry) => void;
  /** Opens Explore, when the game has it. */
  onExplore?: () => void;
}

/** How long a group takes to fade its mods in or out, in milliseconds. */
const GROUP_FADE_MS = 150;

export function ModsPanel({
  game,
  installer,
  locked,
  onShowConflicts,
  onProperties,
  onExplore,
}: ModsPanelProps) {
  const client = useQueryClient();
  const { data: mods, isPending, isFetching } = useMods(game.id);
  const { data: conflictReport } = useConflicts(game.id);
  const setModsEnabled = useSetModsEnabled(game.id);
  const reorder = useReorderMods(game.id);
  const removeMods = useRemoveMods(game.id);
  const savedLayout = useSeparators(game.id);
  const saveLayout = useSaveSeparators(game.id);
  const showMenu = useContextMenu();
  const remote = useRemoteMod();
  const askRemove = useConfirmRemove();
  const [selection, setSelection] = useState<ReadonlySet<number>>(new Set());
  const anchor = useRef<number | null>(null);
  const [columnIds, setColumnIds] = useLocalStorage<ColumnId[]>(
    "mw.priorityColumns",
    DEFAULT_COLUMNS,
  );
  const [tileSize, setTileSize] = useLocalStorage<number>("mw.tileSize", 128);
  const { data: settings } = useSettings();
  const updateSettings = useUpdateSettings();
  const [query, setQuery] = useState("");
  const [sortKey, setSortKey] = useState<SortKey>("priority");
  const [direction, setDirection] = useState<Direction>("asc");
  const view: ModsView = settings?.modsView ?? "list";
  const inOrderView = view === "priority";
  // Mods the settings keep off show as off, whatever was saved.
  const all = useMemo(
    () => (mods ?? EMPTY).map((mod) => (mod.blocked ? { ...mod, enabled: false } : mod)),
    [mods],
  );
  const ordered = useMemo(() => [...all].sort(compare.priority), [all]);
  // Separators can be turned off in Settings: the list is flat then.
  const separatorsOn = settings?.showSeparators !== false;
  const layout = separatorsOn ? savedLayout : NO_LAYOUT;
  const tokens = useTokens(ordered, layout);
  const hasSeparators = layout.separators.length > 0;
  const currentView = VIEWS.find((entry) => entry.mode === view) ?? VIEWS[1];

  // Mods Modwake can update by itself (sites that need their own page are
  // updated one by one from the mod's menu).
  const toast = useToast();
  const exportPackage = useExportPackage(game);
  const updatable = useMemo(() => all.filter((mod) => mod.update?.direct), [all]);
  const updateAll = useMutation({
    mutationFn: async (mods: ModEntry[]) => {
      for (const mod of mods) await ipc.redownloadMod(mod.gameId, mod.id, true);
    },
    onSuccess: (_, mods) =>
      toast.push(
        "info",
        mods.length === 1
          ? t("Updating {count} mod.", { count: mods.length })
          : t("Updating {count} mods.", { count: mods.length }),
      ),
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const compat = useMemo<ModsCompatibility | null>(
    () =>
      game.instance
        ? {
            loaders: game.loaders,
            accepts: game.instance.accepts,
            instance: game.instance.name,
            skipped: game.skipIncompatible,
          }
        : null,
    [game.instance, game.loaders, game.skipIncompatible],
  );

  // In load order a search hides nothing, so mods can still be dragged: it
  // marks the matches and goes to them, one by one with Enter.
  const [matchAt, setMatchAt] = useState(0);
  const matches = useMemo(() => {
    const term = query.trim().toLowerCase();
    if (!inOrderView || !term) return null;
    return ordered.filter(
      (mod) =>
        mod.name.toLowerCase().includes(term) &&
        !(game.hideIncompatible && isIncompatible(mod, compat)),
    );
  }, [ordered, query, inOrderView, game.hideIncompatible, compat]);
  const matchIds = useMemo(
    () => (matches ? new Set(matches.map((mod) => mod.id)) : null),
    [matches],
  );
  const matchIndex = matches?.length ? matchAt % matches.length : 0;
  const currentMatch = matches?.[matchIndex]?.id ?? null;
  const stepMatch = (by: number) => {
    const count = matches?.length ?? 0;
    if (count > 0) setMatchAt((matchIndex + by + count) % count);
  };

  // What the view draws: groups in load order; inside each, the search and
  // sort of the toolbar. Folded groups keep their header only.
  const items = useMemo(() => {
    const term = inOrderView ? "" : query.trim().toLowerCase();
    // Mods for another loader than the instance's, when the game hides them.
    const hidden = (mod: ModEntry) => game.hideIncompatible && isIncompatible(mod, compat);
    const arrange = (list: ModEntry[]) => {
      if (inOrderView) return list.filter((mod) => !hidden(mod));
      const filtered = list.filter(
        (mod) => !hidden(mod) && (!term || mod.name.toLowerCase().includes(term)),
      );
      filtered.sort(compare[sortKey]);
      return direction === "asc" ? filtered : filtered.reverse();
    };
    const membersOf = (id: string) =>
      tokens.flatMap((token) => (token.kind === "mod" && token.group === id ? [token.mod] : []));
    const out: ViewItem[] = [];
    if (inOrderView) {
      const openForMatch = new Set(
        tokens.flatMap((token) =>
          token.kind === "mod" && token.group !== null && matchIds?.has(token.mod.id)
            ? [token.group]
            : [],
        ),
      );
      // The real load order: each group where its mods are.
      for (const token of tokens) {
        if (token.kind === "separator") {
          const members = membersOf(token.separator.id);
          out.push({
            kind: "separator",
            separator: token.separator,
            mods: members,
            shown: arrange(members).length,
          });
        } else {
          // A folded group opens while the search is on one of its mods.
          const folded =
            token.group !== null &&
            layout.separators.find((s) => s.id === token.group)?.collapsed &&
            !openForMatch.has(token.group);
          if (!folded && !hidden(token.mod))
            out.push({ kind: "mod", mod: token.mod, group: token.group });
        }
      }
      return out;
    }
    // Sorted views: the mods in no group first, then each group, all sorted.
    const loose = tokens.flatMap((token) =>
      token.kind === "mod" && token.group === null ? [token.mod] : [],
    );
    for (const mod of arrange(loose)) out.push({ kind: "mod", mod, group: null });
    for (const token of tokens) {
      if (token.kind !== "separator") continue;
      const members = membersOf(token.separator.id);
      const shown = arrange(members);
      if (term && shown.length === 0) continue;
      out.push({
        kind: "separator",
        separator: token.separator,
        mods: members,
        shown: shown.length,
      });
      if (!token.separator.collapsed)
        for (const mod of shown) out.push({ kind: "mod", mod, group: token.separator.id });
    }
    return out;
  }, [
    tokens,
    layout,
    query,
    sortKey,
    direction,
    inOrderView,
    matchIds,
    game.hideIncompatible,
    compat,
  ]);

  const visible = useMemo(
    () => items.flatMap((item) => (item.kind === "mod" ? [item.mod] : [])),
    [items],
  );

  const columns = useMemo(
    () => COLUMNS.filter((column) => columnIds.includes(column.id)),
    [columnIds],
  );
  const selectedMods = useMemo(
    () => ordered.filter((mod) => selection.has(mod.id)),
    [ordered, selection],
  );
  const selectedIds = useMemo(() => new Set(selectedMods.map((mod) => mod.id)), [selectedMods]);
  const focus = selectedMods.length === 1 ? (selectedMods[0]?.id ?? null) : null;
  const badges = useConflictBadges(conflictReport);
  const related = useRelations(conflictReport, focus);

  const selectAll = useCallback(() => {
    setSelection(new Set(visible.map((mod) => mod.id)));
  }, [visible]);
  const selectNone = useCallback(() => {
    setSelection(new Set());
    anchor.current = null;
  }, []);

  const confirmRemove = async (targets: ModEntry[], everything = false) => {
    if (targets.length === 0 || locked) return;
    if (!(await askRemove(targets, { everything }))) return;
    removeMods.mutate(targets.map((mod) => mod.id));
    selectNone();
  };

  const setEnabled = (targets: ModEntry[], enabled: boolean) => {
    if (locked) return;
    const ids = targets
      .filter((mod) => mod.enabled !== enabled && !mod.blocked)
      .map((mod) => mod.id);
    if (ids.length > 0) setModsEnabled.mutate({ ids, enabled });
  };

  /** Saves a new arrangement: the load order and, with separators, the layout. */
  const commit = (nextTokens: Token[], separators: Separator[] = layout.separators) => {
    if (locked) return;
    const next = fromTokens(nextTokens, separators);
    const before = ordered.map((mod) => mod.id);
    if (next.ids.length === before.length && next.ids.some((id, index) => id !== before[index])) {
      reorder.mutate(next.ids);
    }
    if (separators.length > 0 || layout.separators.length > 0) saveLayout.mutate(next.layout);
  };

  const updateSeparator = (id: string, change: Partial<Separator>) => {
    saveLayout.mutate({
      ...layout,
      separators: layout.separators.map((separator) =>
        separator.id === id ? { ...separator, ...change } : separator,
      ),
    });
  };

  // Opening or closing a group fades its mods in or out. A closing group
  // stays open while its mods fade, then folds.
  const [motion, setMotion] = useState<GroupMotionState>({
    entering: new Set(),
    leaving: new Set(),
  });
  const animate = (kind: keyof GroupMotionState, id: string, on: boolean) =>
    setMotion((now) => {
      const next = new Set(now[kind]);
      if (on) next.add(id);
      else next.delete(id);
      return { ...now, [kind]: next };
    });
  const setCollapsed = (id: string, collapsed: boolean) => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      updateSeparator(id, { collapsed });
      return;
    }
    if (collapsed) {
      animate("leaving", id, true);
      window.setTimeout(() => {
        latest.current.updateSeparator(id, { collapsed: true });
        animate("leaving", id, false);
      }, GROUP_FADE_MS);
    } else {
      updateSeparator(id, { collapsed: false });
      animate("entering", id, true);
      window.setTimeout(() => animate("entering", id, false), GROUP_FADE_MS + 60);
    }
  };

  const setAllCollapsed = (collapsed: boolean) => {
    saveLayout.mutate({
      ...layout,
      separators: layout.separators.map((separator) => ({ ...separator, collapsed })),
    });
  };

  /**
   * Adds a group. With mods selected, it holds them: it goes where the
   * first of them is, and they gather under it.
   */
  const addSeparator = (targets: ModEntry[]) => {
    if (locked || !separatorsOn) return;
    const separator: Separator = {
      id: newSeparatorId(),
      name: targets.length > 0 ? t("New group") : t("New separator"),
      collapsed: false,
      members: [],
    };
    const separators = [...layout.separators, separator];
    const header: Token = { kind: "separator", separator };
    if (targets.length === 0) {
      commit([...tokens, header], separators);
      return;
    }
    const keys = new Set(targets.map((mod) => `m:${mod.id}`));
    // In front of the first selected mod, or of the group that holds it.
    let first = tokens.findIndex((token) => keys.has(tokenKey(token)));
    const owner = tokens[first];
    if (owner?.kind === "mod" && owner.group !== null) {
      first = tokens.findIndex(
        (token) => token.kind === "separator" && token.separator.id === owner.group,
      );
    }
    const placed = [...tokens.slice(0, first), header, ...tokens.slice(first)];
    commit(moveIntoGroup(placed, keys, separator.id), separators);
  };

  /** Deletes a group; its mods stay where they are, in no group. */
  const removeSeparator = (separator: Separator) => {
    saveLayout.mutate({
      separators: layout.separators.filter((entry) => entry.id !== separator.id),
      order: layout.order.filter((entry) => entry !== `s:${separator.id}`),
    });
  };

  /** Deletes a group with every mod in it. */
  const removeGroup = async (separator: Separator, members: ModEntry[]) => {
    if (locked || !(await askRemove(members, { group: separatorName(separator) }))) return;
    try {
      await removeMods.mutateAsync(members.map((mod) => mod.id));
    } catch {
      // Reported by the mutation: the group stays with its mods.
      return;
    }
    latest.current.removeSeparator(separator);
    selectNone();
  };

  const moveTo = (targets: ModEntry[], separatorId: string | null) => {
    const keys = new Set(targets.map((mod) => `m:${mod.id}`));
    commit(moveIntoGroup(tokens, keys, separatorId));
  };

  const onMove = (active: string, over: string, down: boolean) => {
    if (active.startsWith("s:")) {
      commit(moveGroup(tokens, active, over, down));
      return;
    }
    const id = Number(active.slice(2));
    const keys = selectedIds.has(id)
      ? new Set(selectedMods.map((mod) => `m:${mod.id}`))
      : new Set([active]);
    commit(
      over === LOOSE_KEY ? moveIntoGroup(tokens, keys, null) : moveMods(tokens, keys, over, down),
    );
  };

  const moveEntries = (targets: ModEntry[]): ContextMenuEntry[] =>
    hasSeparators
      ? [
          { type: "separator" },
          { type: "label", label: t("Move to group") },
          ...layout.separators.slice(0, 12).map(
            (separator) =>
              ({
                label: separatorName(separator),
                icon: <FolderInput />,
                disabled: locked,
                onSelect: () => moveTo(targets, separator.id),
              }) satisfies ContextMenuEntry,
          ),
          {
            label: t("Out of any group"),
            icon: <FolderInput />,
            disabled:
              locked ||
              targets.every(
                (mod) =>
                  !tokens.some((t) => t.kind === "mod" && t.mod.id === mod.id && t.group !== null),
              ),
            onSelect: () => moveTo(targets, null),
          },
        ]
      : [];

  const globalEntries = (): ContextMenuEntry[] => [
    {
      label: t("Enable all mods"),
      icon: <Power />,
      disabled: locked || all.every((mod) => mod.enabled || mod.blocked),
      onSelect: () => setEnabled(all, true),
    },
    {
      label: t("Disable all mods"),
      icon: <PowerOff />,
      disabled: locked || all.every((mod) => !mod.enabled),
      onSelect: () => setEnabled(all, false),
    },
    {
      label: t("Remove all mods"),
      icon: <Trash2 />,
      danger: true,
      disabled: locked || all.length === 0,
      onSelect: () => void confirmRemove(all, true),
    },
    { type: "separator" },
    {
      label: t("Add separator"),
      icon: <SeparatorHorizontal />,
      disabled: locked || !separatorsOn,
      onSelect: () => addSeparator([]),
    },
    ...(hasSeparators
      ? ([
          {
            label: t("Collapse all groups"),
            icon: <ChevronsDownUp />,
            onSelect: () => setAllCollapsed(true),
          },
          {
            label: t("Expand all groups"),
            icon: <ChevronsUpDown />,
            onSelect: () => setAllCollapsed(false),
          },
        ] satisfies ContextMenuEntry[])
      : []),
    { type: "separator" },
    { label: t("Select all"), icon: <CheckSquare />, shortcut: "Ctrl+A", onSelect: selectAll },
    {
      label: t("Select none"),
      icon: <Square />,
      shortcut: "Esc",
      disabled: selectedMods.length === 0,
      onSelect: selectNone,
    },
  ];

  const separatorEntries = (separator: Separator, members: ModEntry[]): ContextMenuEntry[] => [
    { type: "label", label: separatorName(separator) },
    {
      label: t("Enable its mods"),
      icon: <Power />,
      disabled: locked || members.every((mod) => mod.enabled || mod.blocked),
      onSelect: () => setEnabled(members, true),
    },
    {
      label: t("Disable its mods"),
      icon: <PowerOff />,
      disabled: locked || members.every((mod) => !mod.enabled),
      onSelect: () => setEnabled(members, false),
    },
    {
      label: t("Select its mods"),
      icon: <CheckSquare />,
      disabled: members.length === 0,
      onSelect: () => setSelection(new Set(members.map((mod) => mod.id))),
    },
    {
      label: separator.collapsed ? t("Expand") : t("Collapse"),
      icon: separator.collapsed ? <ChevronsUpDown /> : <ChevronsDownUp />,
      onSelect: () => setCollapsed(separator.id, !separator.collapsed),
    },
    { type: "separator" },
    {
      label: t("Delete separator"),
      icon: <Trash2 />,
      danger: true,
      onSelect: () => removeSeparator(separator),
    },
    {
      label: t("Delete separator and its mods"),
      icon: <Trash2 />,
      danger: true,
      disabled: locked || members.length === 0,
      onSelect: () => void removeGroup(separator, members),
    },
  ];

  const modEntries = (mod: ModEntry, targets: ModEntry[]): ContextMenuEntry[] => {
    if (targets.length > 1) {
      return [
        { type: "label", label: t("{count} mods selected", { count: targets.length }) },
        {
          label: t("Enable selected"),
          icon: <Power />,
          disabled: locked || targets.every((entry) => entry.enabled || entry.blocked),
          onSelect: () => setEnabled(targets, true),
        },
        {
          label: t("Disable selected"),
          icon: <PowerOff />,
          disabled: locked || targets.every((entry) => !entry.enabled),
          onSelect: () => setEnabled(targets, false),
        },
        {
          label: t("New group from selection"),
          icon: <SeparatorHorizontal />,
          disabled: locked || !separatorsOn,
          onSelect: () => addSeparator(targets),
        },
        {
          label: t("Export mods as package"),
          icon: <PackageOpen />,
          onSelect: () => exportPackage.mutate(targets.map((entry) => entry.id)),
        },
        {
          label: t("Remove selected"),
          icon: <Trash2 />,
          danger: true,
          shortcut: "Del",
          disabled: locked,
          onSelect: () => void confirmRemove(targets),
        },
        ...moveEntries(targets),
        { type: "separator" },
        { label: t("Select none"), icon: <Square />, shortcut: "Esc", onSelect: selectNone },
      ];
    }
    const badge = badges.get(mod.id);
    return [
      { type: "label", label: mod.name },
      mod.enabled
        ? {
            label: t("Disable"),
            icon: <PowerOff />,
            disabled: locked,
            onSelect: () => setEnabled([mod], false),
          }
        : {
            label: t("Enable"),
            icon: <Power />,
            disabled: locked || mod.blocked,
            onSelect: () => setEnabled([mod], true),
          },
      { label: t("Properties"), icon: <Info />, onSelect: () => onProperties(mod) },
      {
        label: t("Open mod location"),
        icon: <FolderOpen />,
        onSelect: () => void ipc.openModFolder(mod.id),
      },
      ...(mod.reinstallable
        ? [
            {
              label: t("Reinstall"),
              icon: <RotateCcw />,
              disabled: locked,
              onSelect: () => installer.reinstall(mod),
            } satisfies ContextMenuEntry,
          ]
        : []),
      ...remote.entries(mod, locked),
      ...(badge
        ? [
            {
              label: t("Show conflicts"),
              icon: <Zap />,
              onSelect: () => onShowConflicts(mod),
            } satisfies ContextMenuEntry,
          ]
        : []),
      {
        label: t("New group with this mod"),
        icon: <SeparatorHorizontal />,
        disabled: locked || !separatorsOn,
        onSelect: () => addSeparator([mod]),
      },
      ...moveEntries([mod]),
      { type: "separator" },
      {
        label: t("Remove"),
        icon: <Trash2 />,
        danger: true,
        shortcut: "Del",
        disabled: locked,
        onSelect: () => void confirmRemove([mod]),
      },
    ];
  };

  // Rows are memoized, so their handlers must keep their identity. They read
  // the latest render through this ref, which is updated after each commit.
  const current = {
    visible,
    selectedIds,
    selectedMods,
    modEntries,
    separatorEntries,
    setEnabled,
    confirmRemove,
    installer,
    onProperties,
    updateSeparator,
    removeSeparator,
    setCollapsed,
    onMove,
  };
  const latest = useRef(current);
  useLayoutEffect(() => {
    latest.current = current;
  });

  const onSelect = useCallback((mod: ModEntry, event: MouseEvent) => {
    if ((event.target as HTMLElement).closest("button, a, input, [role=switch]")) return;
    const { visible: rows, selectedIds: picked } = latest.current;
    const additive = event.ctrlKey || event.metaKey;

    if (event.shiftKey && anchor.current !== null) {
      const from = rows.findIndex((entry) => entry.id === anchor.current);
      const to = rows.findIndex((entry) => entry.id === mod.id);
      if (from >= 0 && to >= 0) {
        const range = rows.slice(Math.min(from, to), Math.max(from, to) + 1);
        const next = new Set(additive ? picked : []);
        for (const entry of range) next.add(entry.id);
        setSelection(next);
        return;
      }
    }

    anchor.current = mod.id;
    if (additive) {
      const next = new Set(picked);
      if (!next.delete(mod.id)) next.add(mod.id);
      setSelection(next);
    } else {
      setSelection(new Set([mod.id]));
    }
  }, []);

  const onModContextMenu = useCallback(
    (mod: ModEntry, event: MouseEvent) => {
      const { selectedIds: ids, selectedMods: picked, modEntries: entries } = latest.current;
      // Like a file manager: right-clicking outside the selection selects that item alone.
      const inSelection = ids.has(mod.id);
      const targets = inSelection ? picked : [mod];
      if (!inSelection) {
        anchor.current = mod.id;
        setSelection(new Set([mod.id]));
      }
      showMenu(event, entries(mod, targets));
    },
    [showMenu],
  );

  const onToggle = useCallback((mod: ModEntry, enabled: boolean) => {
    latest.current.setEnabled([mod], enabled);
  }, []);
  const onRemove = useCallback((mod: ModEntry) => {
    void latest.current.confirmRemove([mod]);
  }, []);
  const onReinstall = useCallback((mod: ModEntry) => {
    latest.current.installer.reinstall(mod);
  }, []);
  const onShowProperties = useCallback((mod: ModEntry) => {
    latest.current.onProperties(mod);
  }, []);
  const onListMove = useCallback((active: string, over: string, down: boolean) => {
    latest.current.onMove(active, over, down);
  }, []);

  const separatorHandlers = useMemo<SeparatorHandlers>(
    () => ({
      onCollapse: (separator, collapsed) => latest.current.setCollapsed(separator.id, collapsed),
      onRename: (separator, name) => latest.current.updateSeparator(separator.id, { name }),
      onEnableGroup: (members, enabled) => latest.current.setEnabled(members, enabled),
      onSeparatorMenu: (separator, members, event) =>
        showMenu(event, latest.current.separatorEntries(separator, members)),
    }),
    [showMenu],
  );

  // Keyboard shortcuts for the list. Ignored while typing in a field or in a dialog.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest("input, textarea, [role=dialog], [role=menu]")) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
        event.preventDefault();
        setSelection(new Set(latest.current.visible.map((mod) => mod.id)));
      } else if (event.key === "Escape") {
        setSelection(new Set());
        anchor.current = null;
      } else if (event.key === "Delete" && latest.current.selectedMods.length > 0) {
        void latest.current.confirmRemove(latest.current.selectedMods);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const installDisabled = installer.isPending || locked || game.status.kind !== "ready";

  const viewProps = {
    mods: visible,
    items,
    separators: separatorHandlers,
    selected: selectedIds,
    conflicts: badges,
    related,
    onToggle,
    onRemove,
    onReinstall,
    onProperties: onShowProperties,
    onSelect,
    onContextMenu: onModContextMenu,
    onMove: onListMove,
  };

  return (
    <div className="animate-fade-in">
      <div className="thm-mods-toolbar mb-5 flex flex-wrap items-center gap-2">
        <div className="flex">
          <Button
            variant="secondary"
            disabled={installDisabled}
            onClick={() => void installer.pickFiles()}
            className="rounded-r-none px-3.5 py-1.5"
          >
            <Plus className="size-4" />
            {installer.isPending ? t("Installing") : t("Install mod")}
          </Button>
          <Menu
            align="start"
            trigger={
              <Button
                variant="secondary"
                aria-label={t("More ways to install")}
                disabled={installDisabled}
                className="rounded-l-none border-l border-black/25 px-2 py-1.5"
              >
                <ChevronDown className="size-3.5" />
              </Button>
            }
          >
            <MenuItem
              icon={<FileArchive className="size-4" />}
              onSelect={() => void installer.pickFiles()}
            >
              {t("From a file")}
            </MenuItem>
            <MenuItem
              icon={<FolderPlus className="size-4" />}
              onSelect={() => void installer.pickFolder()}
            >
              {t("From a folder")}
            </MenuItem>
            {game.usesInstances && (
              <MenuItem
                icon={<SquareStack className="size-4" />}
                onSelect={() => void installer.pickModpack()}
              >
                {t("Modpack (.mrpack or .zip)")}
              </MenuItem>
            )}
          </Menu>
        </div>
        {updatable.length > 0 && (
          <Button
            variant="secondary"
            disabled={locked || updateAll.isPending}
            onClick={() => updateAll.mutate(updatable)}
            className="px-3 py-1.5"
          >
            <CloudDownload
              className={cn("size-4 text-success", updateAll.isPending && "animate-pulse")}
            />
            {t("Update all")}
            <span className="rounded-full bg-success/20 px-1.5 text-[11px] font-semibold tabular-nums text-success">
              {updatable.length}
            </span>
          </Button>
        )}
        {separatorsOn && (
          <Tooltip
            label={selectedMods.length > 0 ? t("New group from selection") : t("Add separator")}
          >
            <button
              aria-label={t("Add separator")}
              disabled={locked}
              onClick={() => addSeparator(selectedMods)}
              className={iconButton}
            >
              <SeparatorHorizontal className="size-4" />
            </button>
          </Tooltip>
        )}
        {hasSeparators && (
          <Tooltip
            label={
              layout.separators.every((entry) => entry.collapsed)
                ? t("Expand all groups")
                : t("Collapse all groups")
            }
          >
            <button
              aria-label={t("Collapse or expand all groups")}
              onClick={() => setAllCollapsed(!layout.separators.every((entry) => entry.collapsed))}
              className={iconButton}
            >
              {layout.separators.every((entry) => entry.collapsed) ? (
                <ChevronsUpDown className="size-4" />
              ) : (
                <ChevronsDownUp className="size-4" />
              )}
            </button>
          </Tooltip>
        )}

        <div className="ml-auto flex min-w-0 items-center gap-1">
          {matches && (
            <span className="mr-1 flex shrink-0 items-center gap-1.5 text-xs tabular-nums text-muted">
              <span className="mr-1">
                {matches.length > 0 ? `${matchIndex + 1}/${matches.length}` : t("No matches")}
              </span>
              <button
                aria-label={t("Previous match")}
                disabled={matches.length < 2}
                onClick={() => stepMatch(-1)}
                className={iconButton}
              >
                <ChevronUp className="size-4" />
              </button>
              <button
                aria-label={t("Next match")}
                disabled={matches.length < 2}
                onClick={() => stepMatch(1)}
                className={iconButton}
              >
                <ChevronDown className="size-4" />
              </button>
            </span>
          )}
          <SearchInput
            className="thm-mods-search mr-1 w-56 min-w-0"
            placeholder={inOrderView ? t("Find a mod") : t("Search mods")}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setMatchAt(0);
            }}
            onKeyDown={(event) => {
              if (inOrderView && event.key === "Enter") stepMatch(event.shiftKey ? -1 : 1);
            }}
          />

          {inOrderView ? (
            <Menu
              trigger={
                <button aria-label={t("Fields")} className={iconButton}>
                  <Columns3 className="size-4" />
                </button>
              }
            >
              <MenuLabel>{t("Fields")}</MenuLabel>
              {COLUMNS.map((column) => (
                <MenuCheckboxItem
                  key={column.id}
                  checked={columnIds.includes(column.id)}
                  onChange={(checked) =>
                    setColumnIds(
                      COLUMNS.map((entry) => entry.id).filter((id) =>
                        id === column.id ? checked : columnIds.includes(id),
                      ),
                    )
                  }
                >
                  {column.label}
                </MenuCheckboxItem>
              ))}
            </Menu>
          ) : (
            <>
              <Menu
                trigger={
                  <button
                    aria-label={t("Sort by {value}", { value: SORT_LABELS[sortKey] })}
                    className={iconButton}
                  >
                    <ArrowDownWideNarrow className="size-4" />
                  </button>
                }
              >
                <MenuLabel>{t("Sort by")}</MenuLabel>
                {(Object.keys(SORT_LABELS) as SortKey[]).map((key) => (
                  <MenuItem key={key} active={key === sortKey} onSelect={() => setSortKey(key)}>
                    {SORT_LABELS[key]}
                  </MenuItem>
                ))}
              </Menu>
              <Tooltip label={direction === "asc" ? t("Ascending") : t("Descending")}>
                <button
                  aria-label={t("Reverse order")}
                  onClick={() => setDirection(direction === "asc" ? "desc" : "asc")}
                  className={iconButton}
                >
                  {direction === "asc" ? (
                    <ArrowDownAZ className="size-4" />
                  ) : (
                    <ArrowUpAZ className="size-4" />
                  )}
                </button>
              </Tooltip>
            </>
          )}

          {view === "tiles" && (
            <TileSizeButton value={tileSize} onChange={setTileSize} className={iconButton} />
          )}

          <Tooltip label={t("Refresh mods")}>
            <button
              aria-label={t("Refresh mods")}
              disabled={isFetching}
              onClick={() => void client.invalidateQueries({ queryKey: modsKey(game.id) })}
              className={iconButton}
            >
              <RefreshCw className={cn("size-4", isFetching && "animate-spin")} />
            </button>
          </Tooltip>

          <Menu
            trigger={
              <button
                aria-label={t("View: {label}", { label: currentView.label })}
                className={cn(toolButtonClass, "text-fg")}
              >
                <currentView.icon className="size-4" />
                <ChevronDown className="size-3.5 text-muted" />
              </button>
            }
          >
            <MenuLabel>{t("View")}</MenuLabel>
            {VIEWS.map(({ mode, label, icon: Icon }) => (
              <MenuItem
                key={mode}
                icon={<Icon className="size-4" />}
                active={view === mode}
                onSelect={() => updateSettings.mutate({ modsView: mode })}
              >
                {label}
              </MenuItem>
            ))}
          </Menu>
        </div>
      </div>

      <MissingLoaderBanner game={game} mods={ordered} />
      <CollectionBanner game={game} />
      <DependenciesBanner game={game} />

      {isPending ? (
        <Spinner />
      ) : all.length === 0 && !hasSeparators ? (
        <EmptyState
          title={t("No mods yet")}
          hint={t("Drop a mod here or install one from a file.")}
          action={
            onExplore && (
              <Button onClick={onExplore}>
                <Compass className="size-4" />
                {t("Explore mods")}
              </Button>
            )
          }
        />
      ) : items.length === 0 ? (
        <EmptyState title={t("No mods match your search")} />
      ) : (
        <ModsLocked.Provider value={locked}>
          <ModsCompat.Provider value={compat}>
            <GroupMotion.Provider value={motion}>
              <div
                onContextMenu={(event) => showMenu(event, globalEntries())}
                className="min-h-64 pb-20"
              >
                {view === "priority" ? (
                  <ModPriorityList
                    {...viewProps}
                    columns={columns}
                    matches={matchIds}
                    currentMatch={currentMatch}
                  />
                ) : view === "grid" ? (
                  <ModGrid {...viewProps} />
                ) : view === "tiles" ? (
                  <ModTiles {...viewProps} size={tileSize} />
                ) : (
                  <ModTable {...viewProps} />
                )}
              </div>
            </GroupMotion.Provider>
          </ModsCompat.Provider>
        </ModsLocked.Provider>
      )}

      {selectedMods.length > 1 && (
        <SelectionBar
          count={selectedMods.length}
          total={visible.length}
          allEnabled={locked || selectedMods.every((mod) => mod.enabled || mod.blocked)}
          allDisabled={locked || selectedMods.every((mod) => !mod.enabled)}
          onSelectAll={selectAll}
          onSelectNone={selectNone}
          onEnable={() => setEnabled(selectedMods, true)}
          onDisable={() => setEnabled(selectedMods, false)}
          onExport={() => exportPackage.mutate(selectedMods.map((mod) => mod.id))}
          onRemove={() => void confirmRemove(selectedMods)}
        />
      )}
    </div>
  );
}

interface SelectionBarProps {
  count: number;
  total: number;
  allEnabled: boolean;
  allDisabled: boolean;
  onSelectAll: () => void;
  onSelectNone: () => void;
  onEnable: () => void;
  onDisable: () => void;
  onExport: () => void;
  onRemove: () => void;
}

/**
 * Floats at the bottom left of the content area while several mods are
 * selected. It starts after the sidebar, so it never covers it.
 */
function SelectionBar({
  count,
  total,
  allEnabled,
  allDisabled,
  onSelectAll,
  onSelectNone,
  onEnable,
  onDisable,
  onExport,
  onRemove,
}: SelectionBarProps) {
  const item =
    "flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs transition-colors enabled:hover:bg-white/10 disabled:opacity-40";
  return (
    <div
      role="toolbar"
      aria-label={t("Selection")}
      className="fixed bottom-5 left-[calc(var(--mw-sidebar-width)+1.25rem)] z-40 flex animate-rise items-center gap-1 rounded-lg border border-white/10 bg-header/95 p-1.5 shadow-[0_16px_48px_rgb(0_0_0/0.55)] backdrop-blur"
    >
      <span className="px-2 text-xs font-medium tabular-nums text-accent-soft">
        {t("{count} selected", { count })}
      </span>
      <span className="h-5 w-px bg-white/10" />
      <button className={item} onClick={onSelectAll} disabled={count === total}>
        <CheckSquare className="size-4" />
        {t("All")}
      </button>
      <button className={item} onClick={onSelectNone}>
        <Square className="size-4" />
        {t("None")}
      </button>
      <span className="h-5 w-px bg-white/10" />
      <button className={item} onClick={onEnable} disabled={allEnabled}>
        <Power className="size-4" />
        {t("Enable")}
      </button>
      <button className={item} onClick={onDisable} disabled={allDisabled}>
        <PowerOff className="size-4" />
        {t("Disable")}
      </button>
      <button className={item} onClick={onExport}>
        <PackageOpen className="size-4" />
        {t("Export")}
      </button>
      <button className={cn(item, "text-danger")} onClick={onRemove}>
        <Trash2 className="size-4" />
        {t("Remove")}
      </button>
      <span className="h-5 w-px bg-white/10" />
      <Tooltip label={t("Clear selection (Esc)")}>
        <button aria-label={t("Clear selection")} className={item} onClick={onSelectNone}>
          <X className="size-4" />
        </button>
      </Tooltip>
    </div>
  );
}

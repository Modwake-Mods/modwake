import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { Download, Loader2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";

import type { ExternalMod, GameSummary, ModEntry, ToolInfo } from "@/bindings";
import { ConflictsPanel } from "@/features/conflicts/ConflictsPanel";
import { ExplorePanel } from "@/features/explore/ExplorePanel";
import { ExportDialog } from "@/features/mods/ExportDialog";
import { useUndoShortcut } from "@/features/mods/HistoryMenu";
import { invalidateGame, useConflicts, useMods } from "@/features/mods/hooks";
import { ModsPanel } from "@/features/mods/ModsPanel";
import { errorMessage } from "@/features/mods/notify";
import { PropertiesDialog } from "@/features/mods/PropertiesDialog";
import { ScanDialog } from "@/features/mods/ScanDialog";
import {
  acceptsFile,
  ARCHIVE_EXTENSIONS,
  PACKAGE_EXTENSION,
  useModInstaller,
  type ModInstaller,
} from "@/features/mods/useModInstaller";
import { useSettings } from "@/features/settings/hooks";
import { useDeployLock, useShownDeployQueue } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { PluginsPanel } from "@/features/plugins/PluginsPanel";
import { ProfileMenu } from "@/features/profiles/ProfileMenu";
import { OfferDialog } from "@/features/tools/OfferDialog";
import { ToolsPanel } from "@/features/tools/ToolsPanel";
import { mediaUrl } from "@/lib/media";
import { Button, EmptyState, Spinner, Tabs, useToast, type TabDef } from "@/ui";

import { HelpDialog } from "./HelpDialog";
import { Hero } from "./Hero";
import { useGame, useGames, useSetGamePath } from "./hooks";
import { manageGamePath } from "./useGameMenu";
import { t } from "@/lib/i18n";

type TabId = "mods" | "plugins" | "conflicts" | "tools" | "explore";

export function GamePage() {
  const { id } = useParams();
  const { isPending } = useGames();
  const game = useGame(id);

  if (isPending) return <Spinner />;
  if (!game) return <EmptyState title={t("Game not found")} />;

  return <GameBody key={game.id} game={game} />;
}

function GameBody({ game }: { game: GameSummary }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  // The tab lives in the address, so Back returns to the previous tab.
  const [params, setParams] = useSearchParams();
  const tab = (params.get("tab") as TabId | null) ?? "mods";
  const setTab = useCallback(
    (next: TabId) => {
      setParams(
        (previous) => {
          const updated = new URLSearchParams();
          if (next !== "mods") updated.set("tab", next);
          // Explore keeps its own place only while it is open.
          if (next === "explore") {
            for (const key of ["project", "from", "view", "q"]) {
              const value = previous.get(key);
              if (value) updated.set(key, value);
            }
          }
          return updated;
        },
        { replace: false },
      );
    },
    [setParams],
  );
  const [focus, setFocus] = useState<number | null>(null);
  const { data: mods = [] } = useMods(game.id);
  const { data: conflicts } = useConflicts(game.id);
  const installer = useModInstaller(game);
  // Locked only when a deployment takes longer than a second.
  const deploying = useDeployLock(game.id);
  const shownJob = useShownDeployQueue().find((entry) => entry.gameId === game.id);
  // Nothing can change while the game folder is missing.
  const ready = game.status.kind === "ready";
  // Tools the game needs (SMAPI, say) are downloading: changes wait for them.
  const busy = deploying || game.preparing;
  const dragging = useFileDrop(game, installer, busy || !ready);
  const setPath = useSetGamePath();
  const { data: settings } = useSettings();
  const conflictsMode = settings?.conflictsTab ?? "auto";
  const [properties, setProperties] = useState<ModEntry | null>(null);
  const [exporting, setExporting] = useState(false);
  const [help, setHelp] = useState(false);
  const scan = useScan(game);
  const offer = useOffer(game);
  useUndoShortcut(game.id, deploying);

  const activeConflicts = useMemo(
    () => (conflicts?.pairs ?? []).filter((pair) => pair.active).length,
    [conflicts],
  );
  const showConflictsTab =
    conflictsMode === "always" || (conflictsMode === "auto" && activeConflicts > 0);
  const tabs = useMemo(() => {
    const list: TabDef<TabId>[] = [{ id: "mods", label: t("Mods") }];
    if (game.hasPlugins) list.push({ id: "plugins", label: t("Plugins") });
    if (showConflictsTab) {
      list.push({
        id: "conflicts",
        label: t("Conflicts"),
        badge: activeConflicts,
        tone: "warning",
      });
    }
    if (game.hasTools) list.push({ id: "tools", label: t("Tools") });
    if (game.hasSources) list.push({ id: "explore", label: t("Explore") });
    return list;
  }, [game.hasPlugins, game.hasTools, game.hasSources, showConflictsTab, activeConflicts]);
  // A tab that disappears (no more conflicts, say) falls back to Mods.
  const current = tabs.some((entry) => entry.id === tab) ? tab : "mods";

  const showConflicts = useCallback(
    (mod: ModEntry) => {
      if (conflictsMode === "never") return;
      setFocus(mod.id);
      setTab("conflicts");
    },
    [conflictsMode, setTab],
  );

  const locate = async () => {
    const path = await open({ directory: true, title: t("Locate {name}", { name: game.name }) });
    if (typeof path === "string") setPath.mutate({ id: game.id, path });
  };

  return (
    <section className="relative isolate animate-fade-in">
      <DeployBar
        done={shownJob?.done ?? 0}
        total={shownJob?.total ?? 0}
        active={shownJob !== undefined}
      />
      <Backdrop banner={game.media.banner} />
      <Hero
        game={game}
        activeMods={mods.filter((mod) => mod.enabled).length}
        totalMods={mods.length}
        deploying={busy}
        onScan={() => scan.run(false)}
        onRefresh={() => invalidateGame(client, game.id, true)}
        onHelp={() => setHelp(true)}
        onExport={() => setExporting(true)}
      />

      {game.status.kind !== "ready" && (
        <div className="mx-6 mt-5 flex items-center justify-between gap-4 rounded-ui border border-warning/30 bg-warning/10 px-4 py-3">
          <p className="text-sm text-fg/90">
            {game.usesInstances && game.instance && !game.instance.exists
              ? t("The folder of {name} is missing. Pick another instance or add it again.", {
                  name: game.instance.name,
                })
              : game.status.kind === "notFound"
                ? t("Modwake could not find this game.")
                : t("The folder is missing: {list}", { list: game.status.files.join(", ") })}
          </p>
          <div className="flex shrink-0 gap-2">
            <Button variant="ghost" onClick={() => navigate(manageGamePath(game.id))}>
              {t("Manage game")}
            </Button>
            <Button variant="secondary" onClick={() => void locate()}>
              {t("Locate game folder")}
            </Button>
          </div>
        </div>
      )}

      {game.preparing && (
        <div className="mx-6 mt-5 flex items-center gap-3 rounded-ui border border-accent/30 bg-accent/10 px-4 py-3">
          <Loader2 className="size-4 shrink-0 animate-spin text-accent-soft" />
          <p className="text-sm text-fg/90">
            {t("Downloading the tools {name} needs.", { name: game.name })}
          </p>
          <Button
            variant="ghost"
            className="ml-auto shrink-0"
            onClick={() => navigate("/downloads")}
          >
            {t("See downloads")}
          </Button>
        </div>
      )}

      <div className="relative mt-4">
        <Tabs tabs={tabs} value={current} onChange={setTab} />
        <div className="absolute bottom-2 right-6">
          <ProfileMenu game={game} />
        </div>
      </div>
      <div className="thm-game-tabs-content p-6">
        {current === "mods" && (
          <ModsPanel
            game={game}
            installer={installer}
            locked={busy || !ready}
            onShowConflicts={showConflicts}
            onProperties={setProperties}
            onExplore={game.hasSources ? () => setTab("explore") : undefined}
          />
        )}
        {current === "plugins" && <PluginsPanel game={game} />}
        {current === "conflicts" && <ConflictsPanel game={game} focus={focus} onFocus={setFocus} />}
        {current === "tools" && <ToolsPanel game={game} locked={busy || !ready} />}
        {current === "explore" && <ExplorePanel game={game} />}
      </div>

      {installer.dialogs}
      {properties && <PropertiesDialog mod={properties} onClose={() => setProperties(null)} />}
      {exporting && <ExportDialog game={game} mods={mods} onClose={() => setExporting(false)} />}
      {scan.found && <ScanDialog game={game} found={scan.found} onClose={scan.close} />}
      {/* One question at a time: the mods found go first. */}
      {offer.tools && !scan.found && !scan.running && (
        <OfferDialog game={game} tools={offer.tools} onClose={offer.close} />
      )}
      {help && <HelpDialog game={game} onClose={() => setHelp(false)} />}
      {dragging && <DropOverlay game={game} />}
    </section>
  );
}

/**
 * Archives dropped on the window are installed into this game. Returns
 * whether files are being dragged over the window.
 */
function useFileDrop(game: GameSummary, installer: ModInstaller, locked: boolean): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef({ installer, locked });
  useEffect(() => {
    latest.current = { installer, locked };
  });

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        if (payload.type === "enter" || payload.type === "over") setOver(true);
        else if (payload.type === "leave") setOver(false);
        else if (payload.type === "drop") {
          setOver(false);
          if (latest.current.locked) return;
          const accepted = payload.paths.filter((path) => acceptsFile(game, path));
          if (accepted.length > 0) void latest.current.installer.installMany(accepted);
        }
      })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [game]);

  return over;
}

/**
 * Mods already in the game folder when Modwake first opens the game, or when
 * the user asks for a scan.
 */
function useScan(game: GameSummary) {
  const toast = useToast();
  const [found, setFound] = useState<ExternalMod[] | null>(null);
  const scan = useMutation({
    mutationFn: (first: boolean) => ipc.scanMods(game.id, first),
    onSuccess: (list, first) => {
      if (list.length > 0) setFound(list);
      else if (!first) toast.push("info", t("No other mods found."));
    },
    onError: (error, first) => {
      if (!first) toast.push("error", errorMessage(error));
    },
  });
  const ready = game.status.kind === "ready";
  const { mutate } = scan;
  useEffect(() => {
    if (ready) mutate(true);
  }, [ready, mutate]);
  return {
    found,
    running: scan.isPending,
    run: (first: boolean) => mutate(first),
    close: () => setFound(null),
  };
}

/** The tools the game's mods need, offered the first time it is opened. */
function useOffer(game: GameSummary) {
  const [tools, setTools] = useState<ToolInfo[] | null>(null);
  const ready = game.status.kind === "ready" && game.hasTools;
  useEffect(() => {
    if (!ready) return;
    ipc
      .offerTools(game.id)
      .then((list) => list.length > 0 && setTools(list))
      .catch((error: unknown) => console.warn("tools not offered:", error));
  }, [ready, game.id]);
  return { tools, close: () => setTools(null) };
}

/** A thin bar at the top of the page while the game's mods are being deployed. */
function DeployBar({ done, total, active }: { done: number; total: number; active: boolean }) {
  if (!active) return null;
  const percent = total > 0 ? Math.min(100, (done / total) * 100) : null;
  return (
    <div
      role="progressbar"
      aria-label={t("Deploying mods")}
      aria-valuenow={percent ?? undefined}
      className="fixed left-[var(--mw-sidebar-width)] right-0 top-[var(--mw-header-height)] z-[60] h-0.5 overflow-hidden bg-accent/15"
    >
      {percent === null ? (
        <div className="h-full w-1/3 animate-[mw-indeterminate_1.2s_ease-in-out_infinite] bg-accent-soft" />
      ) : (
        <div
          className="h-full bg-accent-soft shadow-[0_0_8px_var(--mw-accent)] transition-[width] duration-200"
          style={{ width: `${percent}%` }}
        />
      )}
    </div>
  );
}

function DropOverlay({ game }: { game: GameSummary }) {
  const own = game.fileTypes.flatMap((type) => type.extensions);
  const kinds = [...ARCHIVE_EXTENSIONS, PACKAGE_EXTENSION, ...own]
    .map((ext) => `.${ext}`)
    .join(", ");
  return (
    <div className="pointer-events-none fixed inset-y-0 left-[var(--mw-sidebar-width)] right-0 z-[140] flex animate-fade-in items-center justify-center bg-black/55 p-10">
      <div className="flex size-full flex-col items-center justify-center gap-3 rounded-xl border-2 border-dashed border-accent-soft/70 bg-accent/5">
        <Download className="size-10 text-accent-soft" />
        <p className="text-lg font-medium">
          {t("Drop to install into {name}", { name: game.name })}
        </p>
        <p className="text-sm text-muted">{t("{kinds} files", { kinds })}</p>
      </div>
    </div>
  );
}

/** A blurred, tinted copy of the banner that bleeds into the whole page, like Steam. */
function Backdrop({ banner }: { banner: string | null }) {
  if (!banner) return null;
  return (
    <div
      aria-hidden
      className="thm-game-backdrop pointer-events-none absolute inset-x-0 top-0 -z-10 h-[720px] overflow-hidden [mask-image:linear-gradient(to_bottom,black_30%,transparent)]"
    >
      <img
        className="size-full scale-125 transform-gpu object-cover opacity-35 blur-3xl saturate-150 will-change-transform"
        src={mediaUrl(banner)}
        alt=""
      />
    </div>
  );
}

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Boxes,
  Check,
  ChevronDown,
  Download,
  FolderInput,
  Loader2,
  RefreshCw,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { useMemo } from "react";

import type { CatalogUpdate, GameId, ModEntry, ToolInfo } from "@/bindings";
import { useMods, useRemoveMods } from "@/features/mods/hooks";
import { errorMessage } from "@/features/mods/notify";
import { useConfirmRemove } from "@/features/mods/useConfirmRemove";
import { useDeployLock, useDownloads, downloadFinished } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { cn } from "@/lib/cn";
import { Button, Menu, MenuItem, MenuLabel, MenuSeparator, Tooltip, useToast } from "@/ui";
import { t } from "@/lib/i18n";

export const titleCase = (value: string) =>
  value.replace(/[-_]/g, " ").replace(/\b\w/g, (char) => char.toUpperCase());

export function compact(count: number): string {
  return new Intl.NumberFormat(undefined, { notation: "compact" }).format(count);
}

export function shortDate(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? "" : date.toLocaleDateString();
}

/** Only mods and modpacks are made for one loader: shaders and packs work with any. */
export const usesLoaders = (projectType: string | null | undefined) =>
  projectType === "mod" || projectType === "modpack";

/** The filters that decide which file of a project is installed. */
export interface FileFilters {
  loader: string | null;
  gameVersion: string | null;
}

/**
 * Installed catalog mods by project id, newer versions by mod id, and the
 * actions to install, reinstall or update a project.
 */
export function useCatalogState(game: GameId, provider: string | null, filters: FileFilters) {
  const toast = useToast();
  const client = useQueryClient();
  const { data: mods = [] } = useMods(game);
  const { data: downloads = [] } = useDownloads();
  const { data: updates = [] } = useQuery({
    queryKey: ["catalogUpdates", game, provider, filters.gameVersion, mods.length],
    queryFn: () => ipc.catalogUpdates(game, provider, filters.gameVersion),
    staleTime: 10 * 60 * 1000,
    enabled: provider !== null && mods.some((mod) => mod.origin?.provider === provider),
  });

  const installed = useMemo(() => {
    const map = new Map<string, ModEntry>();
    // Two sites may use the same id for different mods.
    for (const mod of mods)
      if (mod.origin?.provider === provider) map.set(mod.origin.projectId, mod);
    return map;
  }, [mods, provider]);
  const updateFor = useMemo(() => {
    const map = new Map<number, CatalogUpdate>();
    for (const update of updates) map.set(update.modId, update);
    return map;
  }, [updates]);

  const download = useMutation({
    mutationFn: (job: {
      projectId: string;
      title: string;
      projectType?: string;
      versionId?: string | null;
      replace?: number | null;
      /** A modpack goes into the instance in use. */
      here?: boolean;
    }) =>
      ipc.catalogDownload(game, provider, job.projectId, job.title, {
        ...filters,
        loader: !job.projectType || usesLoaders(job.projectType) ? filters.loader : null,
        versionId: job.versionId,
        replace: job.replace,
        here: job.here,
      }),
    // Without an id the site's page was opened, and a notice says so.
    onSuccess: (id, job) =>
      id !== null && toast.push("info", t("Downloading {title}.", { title: job.title })),
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  // Some projects are tools of the game's plugin: they install as such.
  const { data: tools = [] } = useQuery({
    queryKey: ["tools", game],
    queryFn: () => ipc.listTools(game),
    enabled: provider !== null,
  });
  const toolOf = (projectId: string) =>
    tools.find((tool) => provider !== null && tool.projects[provider] === projectId);
  const installTool = useMutation({
    mutationFn: (tool: ToolInfo) =>
      tool.download === "page" ? ipc.openToolPage(game, tool.id) : ipc.downloadTool(game, tool.id),
    onSuccess: (_, tool) => {
      toast.push("info", t("Downloading {title}.", { title: tool.name }));
      void client.invalidateQueries({ queryKey: ["tools", game] });
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const locked = useDeployLock(game);
  const removeMods = useRemoveMods(game);
  const askRemove = useConfirmRemove();
  const uninstall = async (mod: ModEntry) => {
    if (await askRemove([mod])) removeMods.mutate([mod.id]);
  };

  const busy = (title: string) =>
    downloads.some(
      (item) => item.gameId === game && item.name === title && !downloadFinished(item.state),
    );

  return {
    installed,
    updateFor,
    download,
    busy,
    filters,
    toolOf,
    installTool,
    uninstall,
    /** Mods cannot be removed right now. */
    locked: locked || removeMods.isPending,
  };
}

export type CatalogState = ReturnType<typeof useCatalogState>;

/** Install, Installed (with reinstall) or Update, for one project. */
export function InstallButton({
  catalog,
  projectId,
  title,
  size = "sm",
  fill = false,
  projectType,
  instances = false,
  modpackTarget = "ask",
}: {
  catalog: CatalogState;
  projectId: string;
  title: string;
  size?: "sm" | "md";
  /**
   * As wide as its box, which must be a `@container`: narrow boxes drop
   * the icon, then the text.
   */
  fill?: boolean;
  /** `modpack` asks where the pack goes. */
  projectType?: string;
  /** The game uses instances, so a modpack can go into a new one. */
  instances?: boolean;
  /** Where modpacks go, from the game's settings. */
  modpackTarget?: "ask" | "new" | "current";
}) {
  const mod = catalog.installed.get(projectId);
  const tracked = mod?.update?.direct
    ? { versionId: mod.update.versionId, version: mod.update.version }
    : undefined;
  const update = mod ? (catalog.updateFor.get(mod.id) ?? tracked) : undefined;
  const tool = mod ? undefined : catalog.toolOf(projectId);
  const busy =
    catalog.busy(title) || (tool !== undefined && (tool.downloading || catalog.busy(tool.name)));
  // Fixed sizes: version numbers can be long ("1.12.5+26.4.1-neoforge").
  const pad = cn(size === "sm" ? "h-7 px-2.5 text-xs" : "h-9 px-4 text-sm", fill && "px-1.5");
  const width = fill ? "w-full min-w-0 shrink" : size === "sm" ? "w-[7.5rem]" : "w-40";
  // Installed and Update share the box with their menu button.
  const splitIcon = cn("size-3.5 shrink-0", fill && "@min-[5.75rem]:@max-[7.5rem]:hidden");
  const splitText = cn(fill && "@max-[5.75rem]:hidden");

  if (busy) {
    return (
      <Button
        variant="secondary"
        disabled
        aria-label={t("Downloading")}
        className={cn("shrink-0 justify-center", pad, width)}
      >
        <Loader2 className="size-3.5 animate-spin" />
        <span className={cn(fill && "@max-[7rem]:hidden")}>{t("Downloading")}</span>
      </Button>
    );
  }
  if (tool && !tool.broken && (tool.available || tool.modId !== null)) {
    return (
      <Tooltip label={t("Installed as a tool")}>
        <span
          className={cn(
            pad,
            width,
            "flex shrink-0 items-center justify-center gap-1.5 rounded-ui bg-success/12 font-medium text-success ring-1 ring-success/25",
          )}
        >
          <Check className={splitIcon} />
          <span className={splitText}>{t("Installed")}</span>
        </span>
      </Tooltip>
    );
  }
  if (tool?.download) {
    return (
      <Button
        className={cn("shrink-0 justify-center", pad, width)}
        disabled={catalog.installTool.isPending}
        onClick={() => catalog.installTool.mutate(tool)}
      >
        <Download className="size-3.5" />
        {t("Install")}
      </Button>
    );
  }
  if (!mod) {
    const install = (
      <Button className={cn("shrink-0 justify-center", pad, width)}>
        <Download className="size-3.5" />
        {t("Install")}
        <ChevronDown className={cn("-mr-1 size-3 opacity-70", fill && "@max-[6rem]:hidden")} />
      </Button>
    );
    // A modpack: a new instance or the one in use.
    if (projectType === "modpack" && instances && modpackTarget === "ask") {
      return (
        <Menu trigger={install}>
          <MenuLabel>{t("Install the modpack into")}</MenuLabel>
          <MenuItem
            icon={<Boxes className="size-4" />}
            onSelect={() => catalog.download.mutate({ projectId, title, projectType })}
          >
            {t("A new instance")}
          </MenuItem>
          <MenuItem
            icon={<FolderInput className="size-4" />}
            onSelect={() => catalog.download.mutate({ projectId, title, projectType, here: true })}
          >
            {t("The current instance")}
          </MenuItem>
        </Menu>
      );
    }
    return (
      <Button
        className={cn("shrink-0 justify-center", pad, width)}
        onClick={() =>
          catalog.download.mutate({
            projectId,
            title,
            projectType,
            here: projectType === "modpack" && instances && modpackTarget === "current",
          })
        }
      >
        <Download className="size-3.5" />
        {t("Install")}
      </Button>
    );
  }
  const version = mod.origin?.version;
  const tone = update
    ? "bg-accent text-accent-fg hover:brightness-110"
    : "bg-success/12 text-success hover:bg-success/20";
  return (
    <div
      className={cn(
        "flex shrink-0 overflow-hidden rounded-ui ring-1",
        fill && "w-full",
        update ? "ring-accent/40" : "ring-success/25",
      )}
    >
      {update ? (
        <Tooltip label={t("Update to {version}", { version: update.version })}>
          <button
            aria-label={t("Update {title}", { title })}
            className={cn(
              pad,
              width,
              tone,
              "flex items-center justify-center gap-1.5 font-medium transition",
            )}
            onClick={() =>
              catalog.download.mutate({
                projectId,
                title,
                projectType,
                versionId: update.versionId,
                replace: mod.id,
              })
            }
          >
            <RefreshCw className={splitIcon} />
            <span className={splitText}>{t("Update")}</span>
          </button>
        </Tooltip>
      ) : (
        <Tooltip label={version ? t("Installed version {version}", { version }) : t("Installed")}>
          <span
            className={cn(
              pad,
              width,
              "flex items-center justify-center gap-1.5 bg-success/12 font-medium text-success",
            )}
          >
            <Check className={splitIcon} />
            <span className={splitText}>{t("Installed")}</span>
          </span>
        </Tooltip>
      )}
      <Menu
        trigger={
          <button
            aria-label={t("More install options")}
            className={cn(
              pad,
              tone,
              "flex shrink-0 items-center justify-center border-l px-1.5 transition",
              update ? "border-black/20" : "border-success/20",
            )}
          >
            <ChevronDown className="size-3.5" />
          </button>
        }
      >
        {version && <MenuLabel>{t("Installed: {version}", { version })}</MenuLabel>}
        {mod.origin?.redownloadable && (
          <MenuItem
            icon={<RotateCcw className="size-4" />}
            onSelect={() =>
              catalog.download.mutate({
                projectId,
                title,
                projectType,
                versionId: mod.origin?.versionId,
                replace: mod.id,
              })
            }
          >
            {t("Reinstall this version")}
          </MenuItem>
        )}
        {update && (
          <MenuItem
            icon={<RefreshCw className="size-4" />}
            onSelect={() =>
              catalog.download.mutate({
                projectId,
                title,
                projectType,
                versionId: update.versionId,
                replace: mod.id,
              })
            }
          >
            {t("Update to {version}", { version: update.version })}
          </MenuItem>
        )}
        <MenuItem
          icon={<Download className="size-4" />}
          onSelect={() =>
            catalog.download.mutate({ projectId, title, projectType, replace: mod.id })
          }
        >
          {t("Install the newest version")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem
          danger
          icon={<Trash2 className="size-4" />}
          disabled={catalog.locked}
          onSelect={() => void catalog.uninstall(mod)}
        >
          {t("Uninstall")}
        </MenuItem>
      </Menu>
    </div>
  );
}

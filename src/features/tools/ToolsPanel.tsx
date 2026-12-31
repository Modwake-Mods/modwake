import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  CircleSlash,
  Download,
  ExternalLink,
  FolderOpen,
  Loader2,
  Play,
  Trash2,
  Wrench,
} from "lucide-react";

import type { GameSummary, ToolInfo, ToolSource } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { Button, EmptyState, Spinner, Switch, Tooltip, useConfirm, useToast } from "@/ui";
import { t, translateMessage } from "@/lib/i18n";

const SOURCE_TEXT: Record<ToolSource, string> = {
  plugin: t("Included in the plugin"),
  game: t("Installed in the game folder"),
  shared: t("Shared by every game"),
};

/** Helper programs the game's plugin declares, such as script extenders or sorters. */
export function ToolsPanel({ game, locked = false }: { game: GameSummary; locked?: boolean }) {
  const toast = useToast();
  const confirm = useConfirm();
  const client = useQueryClient();
  const refresh = () => void client.invalidateQueries({ queryKey: ["tools", game.id] });
  const setEnabled = useMutation({
    mutationFn: async ({ tool, enabled }: { tool: ToolInfo; enabled: boolean }) => {
      if (!enabled && tool.required) {
        const go = await confirm({
          title: t("Turn off {name}?", { name: tool.name }),
          message: t("Most mods of {name} need {name2}.", { name: game.name, name2: tool.name }),
          tone: "warning",
          confirm: t("Turn off"),
        });
        if (!go) return;
      }
      await ipc.setToolEnabled(game.id, tool.id, enabled);
    },
    onSettled: refresh,
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const remove = useMutation({
    mutationFn: async (tool: ToolInfo) => {
      const go = await confirm({
        title: t("Remove {name}?", { name: tool.name }),
        message: t("You can download it again later."),
        tone: "danger",
        confirm: t("Remove"),
      });
      if (go) await ipc.removeTool(game.id, tool.id);
    },
    onSettled: refresh,
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const { data: tools, isPending } = useQuery({
    queryKey: ["tools", game.id],
    queryFn: () => ipc.listTools(game.id),
    refetchOnWindowFocus: true,
    refetchInterval: (query) => (query.state.data?.some((tool) => tool.downloading) ? 1500 : false),
  });
  const launch = useMutation({
    mutationFn: (toolId: string) => ipc.launchTool(game.id, toolId),
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const get = useMutation({
    mutationFn: (tool: ToolInfo) =>
      tool.download === "page"
        ? ipc.openToolPage(game.id, tool.id)
        : ipc.downloadTool(game.id, tool.id),
    onSuccess: (_, tool) => {
      if (tool.download === "page") {
        toast.push("info", t("Download {name} in the window that opened.", { name: tool.name }));
      } else {
        toast.push("info", t("Downloading {name}.", { name: tool.name }));
      }
      void client.invalidateQueries({ queryKey: ["tools", game.id] });
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  if (isPending) return <Spinner />;
  if (!tools || tools.length === 0) {
    return (
      <EmptyState
        title={t("No tools for this game")}
        hint={t("This game's plugin includes none.")}
      />
    );
  }

  return (
    <ul className="grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-3">
      {tools.map((tool) => (
        <ToolCard
          key={tool.id}
          tool={tool}
          locked={game.preparing || locked}
          onLaunch={() => launch.mutate(tool.id)}
          onDownload={() => get.mutate(tool)}
          onToggle={(enabled) => setEnabled.mutate({ tool, enabled })}
          onRemove={() => remove.mutate(tool)}
        />
      ))}
    </ul>
  );
}

function ToolCard({
  tool,
  locked,
  onLaunch,
  onDownload,
  onToggle,
  onRemove,
}: {
  tool: ToolInfo;
  locked: boolean;
  onLaunch: () => void;
  onDownload: () => void;
  onToggle: (enabled: boolean) => void;
  onRemove: () => void;
}) {
  // Tools linked into the game folder, like SMAPI, are installed as hidden
  // mods: they can be turned off, and removed unless the game needs them.
  const installed = tool.modId !== null;
  const off = installed && tool.enabled === false;
  return (
    <li className="flex items-start gap-3 rounded-ui border border-white/5 bg-black/20 p-4">
      <div
        className={cn(
          "flex size-10 shrink-0 items-center justify-center rounded-ui bg-surface",
          tool.available ? "text-accent-soft" : "text-muted",
        )}
      >
        <Wrench className="size-5" />
      </div>
      <div className="min-w-0 grow">
        <div className="flex items-center gap-2">
          <p className="truncate text-sm font-medium">{tool.name}</p>
          {tool.version && <span className="shrink-0 text-xs text-muted">v{tool.version}</span>}
          {tool.required && (
            <span className="shrink-0 rounded-full bg-accent/15 px-1.5 py-px text-[10px] font-medium text-accent-soft">
              {t("Required")}
            </span>
          )}
          {!tool.required && tool.recommended && (
            <span className="shrink-0 rounded-full bg-white/5 px-1.5 py-px text-[10px] font-medium text-muted">
              {t("Recommended")}
            </span>
          )}
          {installed && (
            <span className="ml-auto shrink-0">
              <Switch
                label={
                  off
                    ? t("Turn on {name}", { name: tool.name })
                    : t("Turn off {name}", { name: tool.name })
                }
                checked={!off}
                disabled={locked}
                onChange={onToggle}
              />
            </span>
          )}
        </div>
        {tool.description && (
          <p className="mt-0.5 text-xs text-muted">{translateMessage(tool.description)}</p>
        )}
        {off ? (
          <p className="mt-2 flex items-center gap-1.5 text-xs text-muted">
            <CircleSlash className="size-3.5 shrink-0" />
            {t("Turned off")}
          </p>
        ) : (
          <p
            className={cn(
              "mt-2 flex items-center gap-1.5 text-xs",
              tool.available ? "text-success" : "text-warning",
            )}
          >
            {tool.available ? (
              <CheckCircle2 className="size-3.5 shrink-0" />
            ) : (
              <AlertTriangle className="size-3.5 shrink-0" />
            )}
            {tool.available
              ? SOURCE_TEXT[tool.source]
              : tool.downloading
                ? t("Downloading…")
                : tool.broken
                  ? t("Its files are missing from the game folder.")
                  : tool.download
                    ? t("Not installed")
                    : tool.source === "shared"
                      ? t("Not installed. Put it in the tools folder, under {id}.", { id: tool.id })
                      : tool.source === "game"
                        ? t("Not installed")
                        : t("Missing from the plugin folder.")}
          </p>
        )}
        <div className="mt-3 flex flex-wrap gap-2">
          {tool.launchable && tool.available && (
            <Button variant="secondary" className="px-3 py-1.5 text-xs" onClick={onLaunch}>
              <Play className="size-3.5" />
              {t("Open")}
            </Button>
          )}
          {!tool.available && (!installed || tool.broken) && tool.download && (
            <Button
              className="px-3 py-1.5 text-xs"
              disabled={tool.downloading || locked}
              onClick={onDownload}
            >
              {tool.downloading ? (
                <Loader2 className="size-3.5 animate-spin" />
              ) : (
                <Download className="size-3.5" />
              )}
              {tool.downloading
                ? t("Downloading")
                : tool.download === "page"
                  ? t("Open download page")
                  : tool.broken
                    ? t("Repair")
                    : t("Download {name}", { name: tool.name })}
            </Button>
          )}
          {!tool.available && !tool.download && tool.url && (
            <Tooltip label={tool.url}>
              <Button
                variant="secondary"
                className="px-3 py-1.5 text-xs"
                onClick={() => tool.url && void ipc.openUrl(tool.url)}
              >
                <ExternalLink className="size-3.5" />
                {t("Get {name}", { name: tool.name })}
              </Button>
            </Tooltip>
          )}
          {!tool.available && tool.source === "shared" && (
            <Button
              variant="ghost"
              className="px-3 py-1.5 text-xs"
              onClick={() => void ipc.openAppFolder("tools")}
            >
              <FolderOpen className="size-3.5" />
              {t("Tools folder")}
            </Button>
          )}
          {tool.available && !tool.launchable && !installed && (
            <p className="text-xs text-muted">{t("Used by the plugin.")}</p>
          )}
          {installed && !tool.required && (
            <Button
              variant="ghost"
              className="px-3 py-1.5 text-xs"
              disabled={locked}
              onClick={onRemove}
            >
              <Trash2 className="size-3.5" />
              {t("Remove")}
            </Button>
          )}
        </div>
      </div>
    </li>
  );
}

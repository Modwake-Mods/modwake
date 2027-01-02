import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, BellOff, Download, ExternalLink, Power, Puzzle } from "lucide-react";
import { useState } from "react";
import { useNavigate } from "react-router-dom";

import type { GameId, GameSummary, MissingDependency } from "@/bindings";
import { useDownloads, downloadFinished } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { Button, Dialog, Tooltip, useToast } from "@/ui";

import { invalidateGame, useMods } from "./hooks";
import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

const dependenciesKey = (game: GameId) => ["mods", game, "dependencies"] as const;

function useDependencies(game: GameId) {
  const { data: mods = [] } = useMods(game);
  // Mods turned on, added or removed change what is missing.
  const state = mods.map((mod) => `${mod.id}${mod.enabled ? "+" : "-"}`).join();
  return useQuery({
    queryKey: [...dependenciesKey(game), state],
    queryFn: () => ipc.dependencyReport(game),
    enabled: mods.length > 0,
    placeholderData: (previous) => previous,
  });
}

/** Says when enabled mods need others that are not there. */
export function DependenciesBanner({ game }: { game: GameSummary }) {
  const [open, setOpen] = useState(false);
  const { data } = useDependencies(game.id);
  const missing = data?.missing.length ?? 0;
  const incompatible = data?.incompatible.length ?? 0;
  if (missing + incompatible === 0) return null;
  const text =
    missing === 0
      ? incompatible === 1
        ? t("Two mods are incompatible")
        : t("{incompatible} incompatible pairs of mods", { incompatible })
      : missing === 1
        ? t("1 required mod is missing")
        : t("{missing} required mods are missing", { missing });
  return (
    <>
      <button
        onClick={() => setOpen(true)}
        className="mb-4 flex w-full items-center gap-3 rounded-ui border border-warning/30 bg-warning/10 px-3 py-2 text-left transition-colors hover:bg-warning/15"
      >
        <AlertTriangle className="size-4 shrink-0 text-warning" />
        <span className="min-w-0 grow truncate text-sm">{text}</span>
        <span className="shrink-0 text-xs font-medium text-warning">{t("Review")}</span>
      </button>
      {open && <DependenciesDialog game={game} onClose={() => setOpen(false)} />}
    </>
  );
}

function DependenciesDialog({ game, onClose }: { game: GameSummary; onClose: () => void }) {
  const toast = useToast();
  const client = useQueryClient();
  const { data } = useDependencies(game.id);
  const missing = data?.missing ?? [];
  const install = useInstallDependency(game, onClose);
  const refresh = () => client.invalidateQueries({ queryKey: dependenciesKey(game.id) });
  const ignore = useMutation({
    mutationFn: (item: MissingDependency) =>
      ipc.ignoreDependency(game.id, item.neededBy, item.dependency),
    onSuccess: refresh,
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const ready = missing.filter((item) => item.disabledMod !== null || canDownload(item));

  return (
    <Dialog
      open
      size="md"
      title={t("Dependency errors")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Close")}
          </Button>
          {ready.length > 1 && (
            <Button
              disabled={install.isPending}
              onClick={() => {
                for (const item of ready) install.mutate(item);
              }}
            >
              <Download className="size-4" />
              {t("Install all")}
            </Button>
          )}
        </>
      }
    >
      <ul className="space-y-2">
        {missing.map((item) => (
          <li
            key={`${item.dependency.provider}:${item.dependency.projectId}`}
            className="flex items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2.5"
          >
            <Puzzle className="size-4 shrink-0 text-muted" />
            <div className="min-w-0 grow">
              <p className="break-words text-sm font-medium">{item.dependency.name}</p>
              <p className="text-xs text-muted">
                {item.disabledMod !== null
                  ? t("Installed, but turned off.")
                  : t("It is not installed.")}
              </p>
              <p className="break-words text-xs text-muted">
                {t("Needed by {list}", { list: item.neededByNames.join(", ") })}
              </p>
              {item.dependency.note && (
                <p className="mt-1 whitespace-pre-line break-words text-xs">
                  {item.dependency.note}
                </p>
              )}
            </div>
            <InstallAction game={game} item={item} install={install} />
            <Tooltip label={t("Ignore")}>
              <Button
                variant="ghost"
                className="h-8 shrink-0 px-2"
                aria-label={t("Ignore")}
                onClick={() => ignore.mutate(item)}
              >
                <BellOff className="size-4" />
              </Button>
            </Tooltip>
          </li>
        ))}
        {data?.incompatible.map((pair) => (
          <li
            key={`${pair.modId}:${pair.otherId}`}
            className="flex items-center gap-3 rounded-ui border border-warning/30 bg-warning/10 px-3 py-2.5"
          >
            <AlertTriangle className="size-4 shrink-0 text-warning" />
            <p className="min-w-0 grow text-sm">
              {t("{name} is incompatible with {otherName}", {
                name: pair.name,
                otherName: pair.otherName,
              })}
            </p>
          </li>
        ))}
        {missing.length === 0 && data?.incompatible.length === 0 && (
          <li className="py-6 text-center text-sm text-muted">{t("Nothing is missing.")}</li>
        )}
      </ul>
    </Dialog>
  );
}

const canDownload = (item: MissingDependency) => item.tool === null && item.direct;

/** Turns on, downloads or shows the way to a missing mod. */
function useInstallDependency(game: GameSummary, onClose: () => void) {
  const toast = useToast();
  const client = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async (item: MissingDependency) => {
      const { dependency, disabledMod, tool } = item;
      if (disabledMod !== null) {
        await ipc.setModEnabled(disabledMod, true);
        invalidateGame(client, game.id, true);
      } else if (tool !== null) {
        onClose();
        navigate(`/game/${game.id}?tab=tools`);
      } else if (item.direct) {
        await ipc.catalogDownload(
          game.id,
          dependency.provider,
          dependency.projectId,
          dependency.name,
          {
            loader: game.instance?.loader ?? null,
            gameVersion: game.instance?.version ?? null,
          },
        );
      } else {
        await ipc.openUrl(dependency.url);
      }
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

function InstallAction({
  game,
  item,
  install,
}: {
  game: GameSummary;
  item: MissingDependency;
  install: ReturnType<typeof useInstallDependency>;
}) {
  const { data: downloads = [] } = useDownloads();
  const busy = downloads.some(
    (job) =>
      job.gameId === game.id && job.name === item.dependency.name && !downloadFinished(job.state),
  );
  const external = item.disabledMod === null && !canDownload(item) && item.tool === null;
  if (external && !item.dependency.url) return null;
  return (
    <Button
      variant="secondary"
      className="h-8 shrink-0 px-3 text-xs"
      disabled={busy}
      onClick={() => install.mutate(item)}
    >
      {item.disabledMod !== null ? (
        <>
          <Power className="size-3.5" />
          {t("Enable")}
        </>
      ) : external ? (
        <>
          <ExternalLink className="size-3.5" />
          {t("Open page")}
        </>
      ) : (
        <>
          <Download className="size-3.5" />
          {busy ? t("Downloading") : t("Install")}
        </>
      )}
    </Button>
  );
}

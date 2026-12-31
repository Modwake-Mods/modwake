import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  Ban,
  CheckCircle2,
  Download,
  Loader2,
  Pause,
  Play,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import type { ReactNode } from "react";
import { Link } from "react-router-dom";

import type { DownloadInfo } from "@/bindings";
import { useGames } from "@/features/games/hooks";
import { cn } from "@/lib/cn";
import { downloadFinished, downloadsKey, useDownloads } from "@/lib/events";
import { formatBytes } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { Button, EmptyState, Tooltip } from "@/ui";
import { t } from "@/lib/i18n";

const STATE_TEXT: Record<DownloadInfo["state"], string> = {
  queued: t("Waiting"),
  downloading: t("Downloading"),
  paused: t("Paused"),
  installing: t("Installing"),
  done: t("Installed"),
  failed: t("Failed"),
  cancelled: t("Cancelled"),
};

const KIND_TEXT: Record<DownloadInfo["kind"], string> = {
  mod: t("Mod"),
  tool: t("Tool"),
  game: t("Game support"),
  app: t("Modwake update"),
};

/** Mods from online catalogs, tools games need and new game plugins. */
export function DownloadsPage() {
  const client = useQueryClient();
  const { data: downloads = [] } = useDownloads();
  const { data: games = [] } = useGames();
  const clear = useMutation({
    mutationFn: ipc.clearDownloads,
    onSuccess: (list) => client.setQueryData(downloadsKey, list),
  });
  const finished = downloads.some((item) => downloadFinished(item.state));
  const control = useMutation({
    mutationFn: ({ id, action }: { id: string; action: "pause" | "resume" | "cancel" }) =>
      action === "pause"
        ? ipc.pauseDownload(id)
        : action === "resume"
          ? ipc.resumeDownload(id)
          : ipc.cancelDownload(id),
  });

  return (
    <section className="animate-fade-in p-7">
      <div className="flex items-center justify-between gap-4">
        <h1 className="mw-section-title">{t("Downloads")}</h1>
        <Button
          variant="ghost"
          disabled={!finished || clear.isPending}
          onClick={() => clear.mutate()}
        >
          <Trash2 className="size-4" />
          {t("Clear finished")}
        </Button>
      </div>
      {downloads.length === 0 ? (
        <EmptyState
          title={t("No downloads")}
          hint={t("Mods, tools and games you download appear here.")}
        />
      ) : (
        <ul className="mt-6 max-w-3xl space-y-2">
          {[...downloads].reverse().map((item) => {
            const game = games.find((entry) => entry.id === item.gameId);
            const percent =
              item.total && item.total > 0
                ? Math.min(100, (item.received / item.total) * 100)
                : null;
            return (
              <li key={item.id} className="rounded-ui border border-white/5 bg-black/20 p-4">
                <div className="flex items-center gap-3">
                  {item.icon ? (
                    <img
                      src={item.icon}
                      alt=""
                      className="size-9 shrink-0 rounded-md object-cover"
                    />
                  ) : (
                    <StateIcon state={item.state} />
                  )}
                  <div className="min-w-0 grow">
                    <p className="truncate text-sm font-medium">{item.name}</p>
                    <p className="truncate text-xs text-muted">
                      {KIND_TEXT[item.kind]} ·{" "}
                      {item.kind === "game" ? (
                        t("Plugin from the games repository")
                      ) : item.kind === "app" ? (
                        t("Installs the next time Modwake starts")
                      ) : game ? (
                        <Link className="hover:text-fg" to={`/game/${encodeURIComponent(game.id)}`}>
                          {game.name}
                        </Link>
                      ) : (
                        item.gameId
                      )}
                      {item.fileName && ` · ${item.fileName}`}
                    </p>
                  </div>
                  {item.icon && <StateIcon state={item.state} />}
                  <span className="shrink-0 text-xs text-muted tabular-nums">
                    {(item.state === "downloading" || item.state === "paused") && item.received > 0
                      ? item.state === "paused"
                        ? t("Paused · {size}{value}", {
                            size: formatBytes(item.received),
                            value: item.total
                              ? ` ${t("of {size}", { size: formatBytes(item.total) })}`
                              : "",
                          })
                        : `${formatBytes(item.received)}${item.total ? ` ${t("of {size}", { size: formatBytes(item.total) })}` : ""}`
                      : STATE_TEXT[item.state]}
                  </span>
                  {item.kind !== "app" &&
                    (item.state === "queued" ||
                      item.state === "downloading" ||
                      item.state === "paused") && (
                      <div className="flex shrink-0 items-center gap-0.5">
                        {item.state === "paused" ? (
                          <ControlButton
                            label={t("Resume")}
                            onClick={() => control.mutate({ id: item.id, action: "resume" })}
                          >
                            <Play className="size-4" />
                          </ControlButton>
                        ) : (
                          <ControlButton
                            label={t("Pause")}
                            onClick={() => control.mutate({ id: item.id, action: "pause" })}
                          >
                            <Pause className="size-4" />
                          </ControlButton>
                        )}
                        <ControlButton
                          danger
                          label={t("Cancel")}
                          onClick={() => control.mutate({ id: item.id, action: "cancel" })}
                        >
                          <X className="size-4" />
                        </ControlButton>
                      </div>
                    )}
                </div>
                {(item.state === "downloading" ||
                  item.state === "installing" ||
                  item.state === "paused") && (
                  <div className="mt-3 h-1 overflow-hidden rounded-full bg-white/10">
                    <div
                      className={cn(
                        "h-full rounded-full transition-[width]",
                        item.state === "paused" ? "bg-white/30" : "bg-accent",
                        percent === null && "w-1/3",
                        percent === null && item.state !== "paused" && "animate-pulse",
                      )}
                      style={percent === null ? undefined : { width: `${percent}%` }}
                    />
                  </div>
                )}
                {item.error && <p className="mt-2 text-xs text-danger">{item.error}</p>}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function StateIcon({ state }: { state: DownloadInfo["state"] }) {
  if (state === "done") return <CheckCircle2 className="size-5 shrink-0 text-success" />;
  if (state === "failed") return <XCircle className="size-5 shrink-0 text-danger" />;
  if (state === "cancelled") return <Ban className="size-5 shrink-0 text-muted" />;
  if (state === "paused") return <Pause className="size-5 shrink-0 text-muted" />;
  if (state === "queued") return <Download className="size-5 shrink-0 text-muted" />;
  return <Loader2 className="size-5 shrink-0 animate-spin text-accent-soft" />;
}

function ControlButton({
  label,
  danger,
  onClick,
  children,
}: {
  label: string;
  danger?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip label={label}>
      <button
        aria-label={label}
        onClick={onClick}
        className={cn(
          "rounded-md p-1.5 text-muted transition-colors",
          danger ? "hover:bg-danger/15 hover:text-danger" : "hover:bg-white/10 hover:text-fg",
        )}
      >
        {children}
      </button>
    </Tooltip>
  );
}

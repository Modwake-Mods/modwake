import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";

import type { DeployJob, DeployReport, DownloadInfo, GameId, InstallWaiting } from "@/bindings";
import { deployStatusKey, invalidateGame } from "@/features/mods/hooks";
import { useDeployNotifier } from "@/features/mods/notify";
import { useToast } from "@/ui";

import { t, translateMessage } from "@/lib/i18n";
import { ipc } from "./ipc";
import { useDelayed } from "./useDelayed";

export const deployQueueKey = ["deployQueue"] as const;
export const downloadsKey = ["downloads"] as const;

/** A message from the backend, with the page that helps, if any. */
interface Notice {
  level: "info" | "success" | "warning" | "error";
  message: string;
  /** Route such as `/settings/integrations`. */
  page: string | null;
  pageLabel: string | null;
}

/** Last known state of each download, to tell when one fails or ends. */
const downloadStates = new Map<string, DownloadInfo["state"]>();

interface DeployFinished {
  gameId: GameId;
  report: DeployReport | null;
  error: string | null;
}

/** When each queued game was first seen, to hide deployments that end quickly. */
const since = new Map<GameId, number>();
const SHOW_AFTER = 1000;

function track(jobs: DeployJob[]): DeployJob[] {
  const now = Date.now();
  for (const job of jobs) if (!since.has(job.gameId)) since.set(job.gameId, now);
  for (const id of [...since.keys()]) {
    if (!jobs.some((job) => job.gameId === id)) since.delete(id);
  }
  return jobs;
}

/** Deployments waiting or running, kept up to date by the backend. */
export function useDeployQueue() {
  return useQuery({
    queryKey: deployQueueKey,
    queryFn: async () => track(await ipc.deployQueue()),
    staleTime: Infinity,
  });
}

/**
 * The queue as shown to the user: a job appears only after it has been
 * queued for a second, so quick deployments do not flash the progress bar.
 * Locks use `useDeployLock`.
 */
export function useShownDeployQueue(): DeployJob[] {
  const { data = [] } = useDeployQueue();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const waits = data
      .map((job) => SHOW_AFTER - (Date.now() - (since.get(job.gameId) ?? Date.now())))
      .filter((wait) => wait > 0);
    if (waits.length === 0) {
      if (data.length > 0) {
        const timer = setTimeout(() => setNow(Date.now()), 0);
        return () => clearTimeout(timer);
      }
      return;
    }
    const timer = setTimeout(() => setNow(Date.now()), Math.min(...waits) + 10);
    return () => clearTimeout(timer);
  }, [data]);
  return data.filter((job) => now - (since.get(job.gameId) ?? now) >= SHOW_AFTER);
}

/** The job of one game, when it is waiting or deploying. */
export function useDeployJob(game: GameId): DeployJob | undefined {
  const { data } = useDeployQueue();
  return data?.find((job) => job.gameId === game);
}

/**
 * Whether the game's page should be locked by a deployment: only once one
 * has run for a second. Most automatic deployments end sooner, and the
 * backend waits for those by itself before the next change.
 */
export function useDeployLock(game: GameId): boolean {
  return useDelayed(useDeployJob(game) !== undefined, SHOW_AFTER);
}

export function useDownloads() {
  return useQuery({ queryKey: downloadsKey, queryFn: ipc.listDownloads, staleTime: Infinity });
}

/**
 * Downloads that wait for the user's answers (a FOMOD installer or a mod
 * type), by game. The game's page shows the dialog and takes the entry.
 */
const waiting = new Map<GameId, InstallWaiting[]>();
const waitingListeners = new Set<() => void>();

export function takeWaitingInstall(game: GameId): InstallWaiting | undefined {
  const list = waiting.get(game);
  const first = list?.shift();
  if (list && list.length === 0) waiting.delete(game);
  return first;
}

export function useWaitingInstalls(game: GameId): number {
  const [count, setCount] = useState(() => waiting.get(game)?.length ?? 0);
  useEffect(() => {
    const update = () => setCount(waiting.get(game)?.length ?? 0);
    waitingListeners.add(update);
    update();
    return () => {
      waitingListeners.delete(update);
    };
  }, [game]);
  return count;
}

/** Turns backend events into cache updates and notifications. Mount once. */
export function EventBridge() {
  const client = useQueryClient();
  const toast = useToast();
  const notify = useDeployNotifier();
  const navigate = useNavigate();

  useEffect(() => {
    const stops = [
      listen<DeployJob[]>("deploy-queue", ({ payload }) => {
        client.setQueryData(deployQueueKey, track(payload));
      }),
      listen<DeployFinished>("deploy-finished", ({ payload }) => {
        if (payload.report) notify(payload.report);
        if (payload.error) toast.push("error", translateMessage(payload.error));
        void client.invalidateQueries({ queryKey: deployStatusKey(payload.gameId) });
        // Deployed files can add launchers and tools, such as SMAPI.
        void client.invalidateQueries({ queryKey: ["games"] });
        void client.invalidateQueries({ queryKey: ["tools", payload.gameId] });
        invalidateGame(client, payload.gameId);
      }),
      listen<DownloadInfo[]>("downloads", ({ payload }) => {
        client.setQueryData(downloadsKey, payload);
        for (const item of payload) {
          const before = downloadStates.get(item.id);
          if (before !== item.state && item.state === "failed") {
            toast.push(
              "error",
              `${item.name}: ${translateMessage(item.error ?? "The download failed.")}`,
              {
                label: "See downloads",
                onClick: () => navigate("/downloads"),
              },
            );
          }
          downloadStates.set(item.id, item.state);
        }
      }),
      listen<Notice>("notice", ({ payload }) => {
        const { page, pageLabel } = payload;
        toast.push(
          payload.level,
          translateMessage(payload.message),
          page
            ? { label: translateMessage(pageLabel ?? "") || "Open", onClick: () => navigate(page) }
            : undefined,
        );
      }),
      listen<GameId>("separators-changed", ({ payload }) => {
        void client.invalidateQueries({ queryKey: ["separators", payload] });
      }),
      listen<GameId>("games-changed", () => {
        void client.invalidateQueries({ queryKey: ["games"] });
        void client.invalidateQueries({ queryKey: ["instances"] });
        void client.invalidateQueries({ queryKey: ["repoGames"] });
      }),
      listen<GameId>("tools-changed", ({ payload }) => {
        void client.invalidateQueries({ queryKey: ["tools", payload] });
        void client.invalidateQueries({ queryKey: ["games"] });
      }),
      listen<InstallWaiting>("install-waiting", ({ payload }) => {
        const list = waiting.get(payload.gameId) ?? [];
        list.push(payload);
        waiting.set(payload.gameId, list);
        for (const listener of waitingListeners) listener();
        const name =
          payload.outcome.kind === "fomod"
            ? payload.outcome.wizard.name
            : payload.outcome.kind === "chooseType"
              ? payload.outcome.name
              : "";
        toast.push(
          "info",
          t("{name} needs your choices. Open its game to finish.", { name: name || t("A mod") }),
        );
      }),
      listen<GameId>("mods-changed", ({ payload }) => {
        invalidateGame(client, payload, true);
        void client.invalidateQueries({ queryKey: deployStatusKey(payload) });
      }),
    ];
    return () => {
      for (const stop of stops) void stop.then((unlisten) => unlisten());
    };
  }, [client, toast, notify, navigate]);

  return null;
}

/** Done, failed or cancelled: nothing more happens to the download. */
export function downloadFinished(state: DownloadInfo["state"]): boolean {
  return state === "done" || state === "failed" || state === "cancelled";
}

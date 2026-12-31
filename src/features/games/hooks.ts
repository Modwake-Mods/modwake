import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import type { GameId, GameSummary } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { useSettings, useUpdateSettings } from "@/features/settings/hooks";
import { ipc } from "@/lib/ipc";
import { useConfirm, useToast } from "@/ui";
import { t, translateMessage } from "@/lib/i18n";

const KEY = ["games"] as const;

export const gamesKey = KEY;

/**
 * Refetched when the window regains focus: an installer run outside Modwake,
 * such as SMAPI's, changes which launchers and tools exist.
 */
export function useGames() {
  return useQuery({ queryKey: KEY, queryFn: ipc.listGames, refetchOnWindowFocus: true });
}

export function useGame(id: string | undefined): GameSummary | undefined {
  const { data } = useGames();
  return data?.find((game) => game.id === id);
}

export const gameDetailsKey = (id: GameId) => ["gameDetails", id] as const;

export function useGameDetails(id: GameId | undefined) {
  return useQuery({
    queryKey: gameDetailsKey(id ?? ""),
    queryFn: () => ipc.gameDetails(id!),
    enabled: !!id,
  });
}

/** Refreshes everything that shows a game's state after its settings change. */
export function useRefreshGame() {
  const client = useQueryClient();
  return (id: GameId) => {
    void client.invalidateQueries({ queryKey: KEY });
    void client.invalidateQueries({ queryKey: gameDetailsKey(id) });
  };
}

export function useSetGamePath() {
  const refresh = useRefreshGame();
  const toast = useToast();
  return useMutation({
    mutationFn: ({ id, path }: { id: GameId; path: string }) => ipc.setGamePath(id, path),
    onSuccess: (_, { id }) => refresh(id),
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

/**
 * Starts the game through a launcher (`null` uses the default). Problems
 * found before launch, such as missing plugin masters, are shown first and
 * the user decides whether to play anyway.
 */
export function useLaunchGame(game: GameSummary) {
  const toast = useToast();
  const confirm = useConfirm();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (launcher: string | null) => {
      const issues = await ipc.checkLaunch(game.id);
      if (issues.length > 0) {
        const errors = issues.some((issue) => issue.severity === "error");
        const go = await confirm({
          title: errors ? t("Problems found") : t("Before you play"),
          message: t("Launch {name} anyway?", { name: game.name }),
          details: issues.map((issue) => translateMessage(issue.message)),
          tone: errors ? "danger" : "warning",
          confirm: t("Launch anyway"),
        });
        if (!go) return false;
      }
      await ipc.launchGame(game.id, launcher);
      return true;
    },
    onSuccess: (launched) => {
      if (launched) toast.push("info", t("Launching {name}.", { name: game.name }));
      void client.invalidateQueries({ queryKey: runStateKey(game.id) });
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

export const runStateKey = (id: GameId) => ["runState", id] as const;

/** Whether the game runs, checked every few seconds while its page is open. */
export function useRunState(id: GameId) {
  return useQuery({
    queryKey: runStateKey(id),
    queryFn: () => ipc.gameRunState(id),
    refetchInterval: (query) => (query.state.data === "stopped" ? 4000 : 1500),
    staleTime: 0,
  });
}

export function useStopGame(game: GameSummary) {
  const toast = useToast();
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => ipc.stopGame(game.id),
    onSuccess: () => void client.invalidateQueries({ queryKey: runStateKey(game.id) }),
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

export function useFavorites() {
  const { data } = useSettings();
  const update = useUpdateSettings();
  const favorites = data?.favorites ?? [];

  return {
    favorites,
    isFavorite: (id: GameId) => favorites.includes(id),
    toggle: (id: GameId) =>
      update.mutate({
        favorites: favorites.includes(id)
          ? favorites.filter((fav) => fav !== id)
          : [...favorites, id],
      }),
  };
}

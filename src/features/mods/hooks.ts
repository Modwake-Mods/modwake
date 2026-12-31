import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import type { ConflictReport, GameId, ModEntry } from "@/bindings";
import { ipc } from "@/lib/ipc";
import { useToast } from "@/ui";

import { errorMessage, useDeployNotifier } from "./notify";
import type { ConflictBadge, Relation } from "./types";
import { t } from "@/lib/i18n";

export const modsKey = (game: GameId) => ["mods", game] as const;
export const conflictsKey = (game: GameId) => ["conflicts", game] as const;
export const loadOrderKey = (game: GameId) => ["loadOrder", game] as const;
export const historyKey = (game: GameId) => ["history", game] as const;
export const profilesKey = (game: GameId) => ["profiles", game] as const;
export const deployStatusKey = (game: GameId) => ["deployStatus", game] as const;

/**
 * Refreshes what depends on the mod state. The mod list itself is only
 * refetched when `withMods` is set, because a refetch rescans the library.
 */
export function invalidateGame(client: QueryClient, game: GameId, withMods = false) {
  if (withMods) void client.invalidateQueries({ queryKey: modsKey(game) });
  void client.invalidateQueries({ queryKey: conflictsKey(game) });
  void client.invalidateQueries({ queryKey: loadOrderKey(game) });
  void client.invalidateQueries({ queryKey: historyKey(game) });
  void client.invalidateQueries({ queryKey: profilesKey(game) });
  void client.invalidateQueries({ queryKey: deployStatusKey(game) });
}

/** Files waiting to be deployed, for games that do not deploy automatically. */
export function useDeployStatus(game: GameId) {
  return useQuery({ queryKey: deployStatusKey(game), queryFn: () => ipc.deployStatus(game) });
}

export function useMods(game: GameId) {
  return useQuery({ queryKey: modsKey(game), queryFn: () => ipc.listMods(game) });
}

export function useConflicts(game: GameId) {
  return useQuery({ queryKey: conflictsKey(game), queryFn: () => ipc.listConflicts(game) });
}

/** Per mod counts of active conflicts: how many it overwrites and is overwritten by. */
export function useConflictBadges(report: ConflictReport | undefined) {
  return useMemo(() => {
    const badges = new Map<number, ConflictBadge>();
    const bump = (id: number, key: keyof ConflictBadge) => {
      const badge = badges.get(id) ?? { wins: 0, loses: 0 };
      badge[key] += 1;
      badges.set(id, badge);
    };
    for (const pair of report?.pairs ?? []) {
      if (!pair.active) continue;
      bump(pair.winner, "wins");
      bump(pair.loser, "loses");
    }
    return badges as ReadonlyMap<number, ConflictBadge>;
  }, [report]);
}

/** How every other mod relates to `focus`: it beats the focus, or the focus beats it. */
export function useRelations(
  report: ConflictReport | undefined,
  focus: number | null,
  includeInactive = false,
) {
  return useMemo(() => {
    const related = new Map<number, Relation>();
    if (focus === null) return related as ReadonlyMap<number, Relation>;
    for (const pair of report?.pairs ?? []) {
      if (!includeInactive && !pair.active) continue;
      if (pair.winner === focus) related.set(pair.loser, "beaten");
      else if (pair.loser === focus) related.set(pair.winner, "beats");
    }
    return related as ReadonlyMap<number, Relation>;
  }, [report, focus, includeInactive]);
}

/** Enables or disables mods with one restore point and one deploy. */
export function useSetModsEnabled(game: GameId) {
  const client = useQueryClient();
  const toast = useToast();
  const notify = useDeployNotifier();
  return useMutation({
    mutationFn: ({ ids, enabled }: { ids: number[]; enabled: boolean }) =>
      ipc.setModsEnabled(game, ids, enabled),
    onMutate: ({ ids, enabled }) => {
      const set = new Set(ids);
      client.setQueryData<ModEntry[]>(modsKey(game), (mods) =>
        mods?.map((mod) => (set.has(mod.id) ? { ...mod, enabled } : mod)),
      );
    },
    onSuccess: (report) => {
      notify(report);
      // The disable policy may have turned other mods off.
      invalidateGame(client, game, report.disabled.length > 0);
    },
    onError: (error) => {
      toast.push("error", errorMessage(error));
      invalidateGame(client, game, true);
    },
  });
}

/** Persists a new load order. `ids` lists every mod, first loaded first. */
export function useReorderMods(game: GameId) {
  const client = useQueryClient();
  const toast = useToast();
  const notify = useDeployNotifier();
  return useMutation({
    mutationFn: (ids: number[]) => ipc.reorderMods(game, ids),
    onMutate: (ids) => {
      client.setQueryData<ModEntry[]>(modsKey(game), (mods) => {
        if (!mods) return mods;
        const byId = new Map(mods.map((mod) => [mod.id, mod]));
        return ids.flatMap((id, index) => {
          const mod = byId.get(id);
          return mod ? [{ ...mod, priority: index + 1 }] : [];
        });
      });
    },
    onSuccess: (report) => {
      notify(report);
      invalidateGame(client, game);
    },
    onError: (error) => {
      toast.push("error", errorMessage(error));
      invalidateGame(client, game, true);
    },
  });
}

/** Removes mods. Their files go to the trash so Undo can bring them back. */
export function useRemoveMods(game: GameId) {
  const client = useQueryClient();
  const toast = useToast();
  const notify = useDeployNotifier();
  return useMutation({
    mutationFn: (ids: number[]) => ipc.removeMods(game, ids),
    onSuccess: (report, ids) => {
      notify(report);
      toast.push(
        "success",
        ids.length === 1
          ? t("Removed {count} mod.", { count: ids.length })
          : t("Removed {count} mods.", { count: ids.length }),
      );
    },
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => invalidateGame(client, game, true),
  });
}

export function useRestorePoints(game: GameId) {
  return useQuery({ queryKey: historyKey(game), queryFn: () => ipc.listRestorePoints(game) });
}

export function useRestore(game: GameId) {
  const client = useQueryClient();
  const toast = useToast();
  const notify = useDeployNotifier();
  return useMutation({
    mutationFn: (id: number) => ipc.restorePoint(id),
    onSuccess: (report) => {
      notify(report);
      toast.push("success", t("Change undone."));
    },
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => invalidateGame(client, game, true),
  });
}

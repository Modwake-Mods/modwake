import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import type { Settings } from "@/bindings";
import { ipc } from "@/lib/ipc";

const KEY = ["settings"] as const;

export function useSettings() {
  return useQuery({ queryKey: KEY, queryFn: ipc.getSettings });
}

/** Applies a change optimistically and persists it. */
export function useUpdateSettings() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (patch: Partial<Settings>) => {
      const current = client.getQueryData<Settings>(KEY) ?? (await ipc.getSettings());
      const next = { ...current, ...patch };
      await ipc.saveSettings(next);
      return next;
    },
    onMutate: (patch) => {
      client.setQueryData<Settings>(KEY, (current) => current && { ...current, ...patch });
    },
    onSuccess: (next, patch) => {
      client.setQueryData(KEY, next);
      // Where games are looked for changes where they are found.
      if ("stores" in patch || "gameFolders" in patch) {
        void client.invalidateQueries({ queryKey: ["games"] });
        void client.invalidateQueries({ queryKey: ["repoGames"] });
        void client.invalidateQueries({ queryKey: ["gameDetails"] });
      }
    },
    onError: () => client.invalidateQueries({ queryKey: KEY }),
  });
}

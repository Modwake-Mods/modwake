import { save } from "@tauri-apps/plugin-dialog";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router-dom";

import { errorMessage } from "@/features/mods/notify";
import { ipc } from "@/lib/ipc";
import { useConfirm, useToast } from "@/ui";

export const devProjectsKey = ["devProjects"] as const;

export function useDevProjects() {
  return useQuery({ queryKey: devProjectsKey, queryFn: ipc.devList });
}

export const developerPath = (id?: string) =>
  id ? `/developer/${encodeURIComponent(id)}` : "/developer";

/** Packs a plugin into a zip the user picks a place for. */
export function useExportPlugin() {
  const toast = useToast();
  return useMutation({
    mutationFn: async (id: string) => {
      const dest = await save({
        title: "Export plugin",
        defaultPath: `${id}.zip`,
        filters: [{ name: "Zip archive", extensions: ["zip"] }],
      });
      if (!dest) return null;
      const count = await ipc.devExport(id, dest);
      return { dest, count };
    },
    onSuccess: (result) => {
      if (!result) return;
      toast.push("success", `Exported ${result.count} files to ${result.dest}.`);
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

export function useDeletePlugin() {
  const confirm = useConfirm();
  const toast = useToast();
  const client = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async ({ id, name }: { id: string; name: string }) => {
      const ok = await confirm({
        title: `Delete ${name}?`,
        message:
          "The plugin folder is deleted and the game leaves the library. Its mods stay in the library, so creating the plugin again brings them back. This cannot be undone.",
        confirm: "Delete plugin",
        tone: "danger",
      });
      if (!ok) return false;
      await ipc.devDelete(id);
      return true;
    },
    onSuccess: (deleted, { name }) => {
      if (!deleted) return;
      void client.invalidateQueries({ queryKey: devProjectsKey });
      void client.invalidateQueries({ queryKey: ["games"] });
      toast.push("success", `${name} was deleted.`);
      navigate(developerPath());
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

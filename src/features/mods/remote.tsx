import { useMutation } from "@tanstack/react-query";
import { CloudDownload, ExternalLink, RotateCcw } from "lucide-react";

import type { ModEntry } from "@/bindings";
import { ipc } from "@/lib/ipc";
import { useToast, type ContextMenuEntry } from "@/ui";

import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

const SITES: Record<string, string> = {
  modrinth: "Modrinth",
  nexus: "Nexus Mods",
  curseforge: "CurseForge",
  steam: "Steam",
};

export const siteName = (provider: string) => SITES[provider] ?? provider;

/**
 * Actions on where a mod came from: download the same version again, update
 * it, or open its page. Sites that only allow downloads from their own page
 * (Nexus Mods without Premium) get the page.
 */
export function useRemoteMod() {
  const toast = useToast();
  const redownload = useMutation({
    mutationFn: ({ mod, newest }: { mod: ModEntry; newest: boolean }) =>
      ipc.redownloadMod(mod.gameId, mod.id, newest),
    // Without an id the site's page was opened, and a notice says so.
    onSuccess: (id, { mod, newest }) =>
      id !== null &&
      toast.push(
        "info",
        newest
          ? t("Updating {name}.", { name: mod.name })
          : t("Downloading {name}.", { name: mod.name }),
      ),
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const openPage = (mod: ModEntry) => {
    if (mod.origin) void ipc.openUrl(mod.origin.url);
  };

  /** Context menu entries for one mod. */
  const entries = (mod: ModEntry, locked: boolean): ContextMenuEntry[] => {
    const origin = mod.origin;
    if (!origin) return [];
    const list: ContextMenuEntry[] = [];
    if (mod.update) {
      const update = mod.update;
      list.push({
        label: t("Update to {version}", { version: update.version }),
        icon: <CloudDownload />,
        disabled: locked && update.direct,
        onSelect: () => (update.direct ? redownload.mutate({ mod, newest: true }) : openPage(mod)),
      });
    }
    if (origin.redownloadable && !mod.reinstallable) {
      list.push({
        label: t("Reinstall"),
        icon: <RotateCcw />,
        disabled: locked,
        onSelect: () => redownload.mutate({ mod, newest: false }),
      });
    }
    list.push({
      label: t("Open on {value}", { value: siteName(origin.provider) }),
      icon: <ExternalLink />,
      onSelect: () => openPage(mod),
    });
    return list;
  };

  return { redownload, openPage, entries };
}

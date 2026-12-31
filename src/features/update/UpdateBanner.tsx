import { listen } from "@tauri-apps/api/event";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowUpCircle, X } from "lucide-react";
import { useEffect, useState } from "react";

import { errorMessage } from "@/features/mods/notify";
import { ipc, type AppUpdate } from "@/lib/ipc";
import { Button, useToast } from "@/ui";
import { t } from "@/lib/i18n";

export const appUpdateKey = ["appUpdate"] as const;

/** The newer Modwake found in the background, kept current by `app-update` events. */
export function useAppUpdate() {
  const client = useQueryClient();
  useEffect(() => {
    const stop = listen<AppUpdate | null>("app-update", ({ payload }) => {
      client.setQueryData(appUpdateKey, payload);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client]);
  return useQuery({ queryKey: appUpdateKey, queryFn: ipc.appUpdateStatus, staleTime: Infinity });
}

export function useInstallAppUpdate() {
  const toast = useToast();
  return useMutation({
    mutationFn: ipc.installAppUpdate,
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

/**
 * A strip at the bottom of the window once an update is downloaded. Nothing
 * installs until the user clicks; "Later" hides it, and the update installs
 * the next time Modwake starts.
 */
export function UpdateBanner() {
  const { data: update } = useAppUpdate();
  const install = useInstallAppUpdate();
  const [hidden, setHidden] = useState(false);
  if (!update || update.state !== "ready" || hidden) return null;

  return (
    <div
      role="status"
      className="fixed bottom-5 right-5 z-40 flex max-w-md animate-fade-in items-center gap-3 rounded-ui border border-accent-soft/30 bg-surface/95 py-3 pl-4 pr-3 shadow-2xl backdrop-blur"
    >
      <ArrowUpCircle className="size-5 shrink-0 text-accent-soft" />
      <div className="min-w-0 grow">
        <p className="text-sm font-medium">
          {t("Modwake {version} is ready", { version: update.version })}
        </p>
        <p className="text-xs text-muted">{t("It installs the next time Modwake starts.")}</p>
      </div>
      <Button className="shrink-0" disabled={install.isPending} onClick={() => install.mutate()}>
        {install.isPending ? t("Installing") : t("Install and restart")}
      </Button>
      <button
        aria-label={t("Later")}
        onClick={() => setHidden(true)}
        className="shrink-0 rounded-ui p-1.5 text-muted transition-colors hover:bg-white/5 hover:text-fg"
      >
        <X className="size-4" />
      </button>
    </div>
  );
}

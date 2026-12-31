import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, ChevronDown, Settings2, UserRound } from "lucide-react";
import { useState } from "react";

import type { GameSummary } from "@/bindings";
import { invalidateGame, profilesKey } from "@/features/mods/hooks";
import { errorMessage, useDeployNotifier } from "@/features/mods/notify";
import { useDeployLock } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { Menu, MenuItem, MenuLabel, MenuSeparator, useToast } from "@/ui";

import { ManageProfilesDialog } from "./ManageProfilesDialog";
import { t } from "@/lib/i18n";

/**
 * Profiles share the mods library and differ in which mods are enabled, the
 * load order and the plugin list. Switching saves the current one first.
 */
export function ProfileMenu({ game }: { game: GameSummary }) {
  const client = useQueryClient();
  const toast = useToast();
  const deploying = useDeployLock(game.id);
  const notify = useDeployNotifier();
  const [managing, setManaging] = useState(false);
  const { data: profiles = [] } = useQuery({
    queryKey: profilesKey(game.id),
    queryFn: () => ipc.listProfiles(game.id),
  });
  const active = profiles.find((p) => p.active)?.name ?? game.activeProfile;

  const refresh = () => {
    invalidateGame(client, game.id, true);
    void client.invalidateQueries({ queryKey: ["games"] });
  };
  const onError = (error: unknown) => toast.push("error", errorMessage(error));

  const switchTo = useMutation({
    mutationFn: (name: string) => ipc.switchProfile(game.id, name),
    onSuccess: (report, name) => {
      notify(report);
      toast.push("success", t("Now using {name}.", { name }));
    },
    onError,
    onSettled: refresh,
  });
  return (
    <>
      <Menu
        align="end"
        trigger={
          <button
            disabled={switchTo.isPending || deploying}
            className="mw-tool-btn flex items-center gap-2 rounded-ui border border-line bg-black/20 px-3 py-1.5 text-sm transition-colors hover:bg-black/30 disabled:opacity-50"
          >
            <UserRound className="size-4 text-muted" />
            <span className="text-xs text-muted">{t("Profile")}</span>
            <span className="max-w-40 truncate font-medium">{active}</span>
            <ChevronDown className="size-3.5 text-muted" />
          </button>
        }
      >
        <MenuLabel>{t("Profiles")}</MenuLabel>
        {profiles.map((profile) => (
          <MenuItem
            key={profile.name}
            active={profile.active}
            icon={profile.active ? <Check className="size-4" /> : <span className="size-4" />}
            onSelect={() => !profile.active && switchTo.mutate(profile.name)}
          >
            <span className="grow truncate">{profile.name}</span>
            <span className="pl-4 text-xs text-muted tabular-nums">
              {t("{enabledMods} on", { enabledMods: profile.enabledMods })}
            </span>
          </MenuItem>
        ))}
        <MenuSeparator />
        <MenuItem icon={<Settings2 className="size-4" />} onSelect={() => setManaging(true)}>
          {t("Manage profiles…")}
        </MenuItem>
      </Menu>

      <ManageProfilesDialog
        open={managing}
        game={game}
        profiles={profiles}
        busy={switchTo.isPending || deploying}
        onSwitch={(name) => switchTo.mutate(name)}
        onClose={() => setManaging(false)}
      />
    </>
  );
}

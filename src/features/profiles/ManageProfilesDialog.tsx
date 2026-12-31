import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, Copy, Pencil, Plus, Trash2, UserRound } from "lucide-react";
import { useState } from "react";

import type { GameSummary, ProfileInfo } from "@/bindings";
import { invalidateGame, profilesKey } from "@/features/mods/hooks";
import { errorMessage } from "@/features/mods/notify";
import { ipc } from "@/lib/ipc";
import {
  Button,
  Dialog,
  ManageAction,
  ManageList,
  ManageRow,
  PromptDialog,
  useConfirm,
  useToast,
} from "@/ui";
import { t } from "@/lib/i18n";

type Prompt = { kind: "rename" | "duplicate" | "new"; profile: string } | null;

/**
 * Every profile of a game: switch, rename, duplicate, delete and reorder.
 * The profile in use cannot be deleted.
 */
export function ManageProfilesDialog({
  open,
  game,
  profiles,
  busy,
  onSwitch,
  onClose,
}: {
  open: boolean;
  game: GameSummary;
  profiles: ProfileInfo[];
  busy: boolean;
  onSwitch: (name: string) => void;
  onClose: () => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const [prompt, setPrompt] = useState<Prompt>(null);

  const run = useMutation({
    mutationFn: (work: () => Promise<unknown>) => work(),
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => {
      invalidateGame(client, game.id, true);
      void client.invalidateQueries({ queryKey: profilesKey(game.id) });
      void client.invalidateQueries({ queryKey: ["games"] });
    },
  });
  const working = busy || run.isPending;

  const move = (index: number, by: number) => {
    const names = profiles.map((profile) => profile.name);
    const [name] = names.splice(index, 1);
    if (name === undefined) return;
    names.splice(index + by, 0, name);
    // Shown at once; the server keeps it.
    client.setQueryData<ProfileInfo[]>(profilesKey(game.id), (old) =>
      old
        ? names
            .map((n) => old.find((profile) => profile.name === n))
            .filter((p): p is ProfileInfo => !!p)
        : old,
    );
    run.mutate(() => ipc.setProfileOrder(game.id, names));
  };

  const remove = async (name: string) => {
    const ok = await confirm({
      title: t("Delete {name}?", { name }),
      message: t("The mods stay in your library."),
      tone: "danger",
      confirm: "Delete",
    });
    if (ok) run.mutate(() => ipc.deleteProfile(game.id, name));
  };

  return (
    <>
      <Dialog
        open={open && prompt === null}
        title={t("Profiles")}
        size="lg"
        onClose={onClose}
        footer={
          <>
            <Button
              variant="secondary"
              disabled={working}
              onClick={() => setPrompt({ kind: "new", profile: "" })}
            >
              <Plus className="size-4" />
              {t("New profile…")}
            </Button>
            <span className="grow" />
            <Button onClick={onClose}>{t("Done")}</Button>
          </>
        }
      >
        <ManageList hint={t("Each profile keeps its enabled mods and load order.")}>
          {profiles.map((profile, index) => (
            <ManageRow
              key={profile.name}
              icon={<UserRound className="size-4" />}
              name={profile.name}
              active={profile.active}
              detail={
                profile.enabledMods === 1
                  ? t("{enabledMods} mod enabled", { enabledMods: profile.enabledMods })
                  : t("{enabledMods} mods enabled", { enabledMods: profile.enabledMods })
              }
              actions={
                <>
                  {!profile.active && (
                    <Button
                      variant="secondary"
                      className="mr-1 h-7 px-2.5 text-xs"
                      disabled={working}
                      onClick={() => onSwitch(profile.name)}
                    >
                      {t("Use")}
                    </Button>
                  )}
                  <ManageAction
                    label={t("Move up")}
                    disabled={index === 0 || working}
                    onClick={() => move(index, -1)}
                  >
                    <ArrowUp className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={t("Move down")}
                    disabled={index === profiles.length - 1 || working}
                    onClick={() => move(index, 1)}
                  >
                    <ArrowDown className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={t("Rename")}
                    disabled={working}
                    onClick={() => setPrompt({ kind: "rename", profile: profile.name })}
                  >
                    <Pencil className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={t("Duplicate")}
                    disabled={working}
                    onClick={() => setPrompt({ kind: "duplicate", profile: profile.name })}
                  >
                    <Copy className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={profile.active ? t("The profile in use cannot be deleted") : "Delete"}
                    danger
                    disabled={profile.active || working}
                    onClick={() => void remove(profile.name)}
                  >
                    <Trash2 className="size-4" />
                  </ManageAction>
                </>
              }
            />
          ))}
        </ManageList>
      </Dialog>
      <PromptDialog
        open={prompt !== null}
        title={
          prompt?.kind === "rename"
            ? t("Rename {profile}", { profile: prompt.profile })
            : prompt?.kind === "new"
              ? t("New profile")
              : t("Duplicate {profile}", { profile: prompt?.profile ?? "" })
        }
        label={prompt?.kind === "new" ? t("Name") : t("Profile name")}
        initial={
          prompt?.kind === "rename"
            ? prompt.profile
            : prompt?.kind === "new"
              ? ""
              : t("{profile} copy", { profile: prompt?.profile ?? "" })
        }
        confirm={
          prompt?.kind === "rename"
            ? t("Rename")
            : prompt?.kind === "new"
              ? t("Create")
              : t("Duplicate")
        }
        onClose={() => setPrompt(null)}
        onSubmit={(name) => {
          const target = prompt;
          setPrompt(null);
          if (!target) return;
          run.mutate(() =>
            target.kind === "rename"
              ? ipc.renameProfile(game.id, target.profile, name)
              : target.kind === "new"
                ? ipc.createProfile(game.id, name, false)
                : ipc.duplicateProfile(game.id, target.profile, name),
          );
        }}
      />
    </>
  );
}

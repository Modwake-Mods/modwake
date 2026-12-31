import { open } from "@tauri-apps/plugin-dialog";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  Boxes,
  Check,
  ChevronDown,
  FolderOpen,
  FolderPlus,
  Pencil,
  Plus,
  Settings2,
  Trash2,
  Unplug,
  Wrench,
} from "lucide-react";
import { useState, type ReactNode } from "react";

import type { GameSummary, InstanceDetails, InstanceInfo } from "@/bindings";
import { titleCase } from "@/features/explore/shared";
import { LoaderDialog, type LoaderTarget } from "@/features/games/LoaderDialog";
import { invalidateGame } from "@/features/mods/hooks";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import {
  Button,
  Dialog,
  Menu,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  PromptDialog,
  Select,
  TextInput,
  Tooltip,
  useConfirm,
  useToast,
  ManageAction,
  ManageList,
  ManageRow,
} from "@/ui";
import { t } from "@/lib/i18n";

export const instancesKey = (game: string) => ["instances", game] as const;

export function useInstances(game: GameSummary) {
  return useQuery({
    queryKey: instancesKey(game.id),
    queryFn: () => ipc.listInstances(game.id),
    enabled: game.usesInstances,
  });
}

/** One line about an instance: version, loader and launcher. */
export function instanceDetails(instance: InstanceInfo): string {
  const loader = instance.loader
    ? `${instance.loader[0]?.toUpperCase()}${instance.loader.slice(1)}${instance.loaderVersion ? ` ${instance.loaderVersion}` : ""}`
    : null;
  return (
    [instance.version, loader, instance.launcher].filter(Boolean).join(" · ") ||
    t("Unknown version")
  );
}

/**
 * Picks the instance of a game that uses instance folders (Minecraft
 * launchers make one folder per modpack). Each instance keeps its own mods
 * profile; switching moves the deployed mods from one folder to the other.
 */
export function InstanceMenu({ game, disabled }: { game: GameSummary; disabled: boolean }) {
  const client = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const { data: instances = [] } = useInstances(game);
  const [managing, setManaging] = useState(false);
  const active = game.instance;

  const refresh = () => {
    void client.invalidateQueries({ queryKey: instancesKey(game.id) });
    void client.invalidateQueries({ queryKey: ["games"] });
    invalidateGame(client, game.id, true);
  };

  const run = useMutation({
    mutationFn: (work: () => Promise<unknown>) => work(),
    onSuccess: refresh,
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const switchTo = async (instance: InstanceInfo) => {
    if (instance.active) return;
    if (instance.managed) {
      const go = await confirm({
        title: t("Use {name}?", { name: instance.name }),
        message: t("{launcher} manages this folder and may remove the mods Modwake links.", {
          launcher: instance.launcher ?? t("Another app"),
        }),
        confirm: t("Use"),
      });
      if (!go) return;
    }
    run.mutate(() => ipc.switchInstance(game.id, instance.id));
  };

  const custom = instances.filter((instance) => instance.origin === "custom");
  const detected = instances.filter((instance) => instance.origin !== "custom");

  const row = (instance: InstanceInfo) => (
    <MenuItem
      key={instance.id}
      disabled={!instance.exists}
      icon={
        instance.active ? (
          <Check className="size-4 text-accent-soft" />
        ) : (
          <span className="size-4" />
        )
      }
      onSelect={() => void switchTo(instance)}
    >
      <span className="flex min-w-0 grow flex-col">
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="truncate">{instance.name}</span>
          {instance.managed && <AlertTriangle className="size-3 shrink-0 text-warning" />}
        </span>
        <span className="truncate text-[11px] text-muted">
          {instance.exists ? instanceDetails(instance) : t("Folder not found")}
        </span>
      </span>
    </MenuItem>
  );

  return (
    <>
      <Menu
        align="start"
        trigger={
          <button
            disabled={disabled || run.isPending}
            className="thm-game-instance flex h-11 min-w-0 max-w-72 items-center gap-2.5 rounded-ui border border-white/10 bg-white/5 px-3 text-left transition-colors hover:bg-white/10 disabled:opacity-50"
          >
            <Boxes className="size-5 shrink-0 text-accent-soft" />
            <span className="min-w-0 leading-tight">
              <span className="block text-[11px] font-medium uppercase tracking-wider text-muted">
                {t("Instance")}
              </span>
              <span
                className={cn(
                  "block truncate text-sm",
                  active?.exists === false ? "text-warning" : "text-fg/90",
                )}
              >
                {active?.name ?? t("Default")}
              </span>
            </span>
            <ChevronDown className="size-4 shrink-0 text-muted" />
          </button>
        }
      >
        {detected.length > 0 && <MenuLabel>{t("Found on this PC")}</MenuLabel>}
        {detected.map(row)}
        {custom.length > 0 && (
          <>
            <MenuSeparator />
            <MenuLabel>{t("Added by you")}</MenuLabel>
            {custom.map(row)}
          </>
        )}
        <MenuSeparator />
        <MenuItem icon={<Settings2 className="size-4" />} onSelect={() => setManaging(true)}>
          {t("Manage instances…")}
        </MenuItem>
      </Menu>
      {active?.managed && (
        <Tooltip
          label={t("{launcher} manages this instance and may remove the mods Modwake links.", {
            launcher: active.launcher ?? t("Another app"),
          })}
        >
          <AlertTriangle className="size-4 text-warning" />
        </Tooltip>
      )}
      <ManageInstancesDialog
        open={managing}
        game={game}
        instances={instances}
        busy={run.isPending}
        run={(work) => run.mutate(work)}
        onSwitch={(instance) => void switchTo(instance)}
        onClose={() => setManaging(false)}
      />
    </>
  );
}

const AUTO = "__auto";

/**
 * Every instance of the game: switch, add a folder, make an empty one,
 * correct what Modwake read (name, version, loader), open or remove it.
 */
function ManageInstancesDialog({
  open: shown,
  game,
  instances,
  busy,
  run,
  onSwitch,
  onClose,
}: {
  open: boolean;
  game: GameSummary;
  instances: InstanceInfo[];
  busy: boolean;
  run: (work: () => Promise<unknown>) => void;
  onSwitch: (instance: InstanceInfo) => void;
  onClose: () => void;
}) {
  const toast = useToast();
  const confirm = useConfirm();
  const [editing, setEditing] = useState<InstanceInfo | null>(null);
  const [creating, setCreating] = useState(false);
  const [loaderFor, setLoaderFor] = useState<LoaderTarget | null>(null);

  const removeLoader = async (instance: InstanceInfo) => {
    const ok = await confirm({
      title: t("Remove the loader from {name}?", { name: instance.name }),
      message: t("The instance and its mods stay."),
      tone: "danger",
      confirm: t("Remove loader"),
    });
    if (ok) run(() => ipc.removeLoader(game.id, instance.id));
  };

  const addFolder = async () => {
    const picked = await open({ directory: true, title: t("Pick the instance's game folder") });
    if (typeof picked !== "string") return;
    run(async () => {
      const added = await ipc.addInstance(game.id, picked, null);
      toast.push("success", t("Added {name}.", { name: added.name }));
    });
  };

  const remove = async (instance: InstanceInfo) => {
    const ok = await confirm({
      title: t("Remove {name}?", { name: instance.name }),
      message: t("The folder and your mods library stay."),
      tone: "danger",
      confirm: t("Remove"),
    });
    if (ok) run(() => ipc.removeInstance(game.id, instance.id));
  };

  return (
    <>
      <Dialog
        open={shown && editing === null && !creating && loaderFor === null}
        title={t("Instances")}
        size="lg"
        onClose={onClose}
        footer={
          <>
            <Button variant="secondary" onClick={() => void addFolder()} disabled={busy}>
              <FolderPlus className="size-4" />
              {t("Add folder…")}
            </Button>
            <Button
              variant="secondary"
              onClick={() => (game.hasLoaders ? setLoaderFor({ kind: "new" }) : setCreating(true))}
              disabled={busy}
            >
              <Plus className="size-4" />
              {game.hasLoaders ? t("New instance…") : t("New empty instance")}
            </Button>
            <span className="grow" />
            <Button onClick={onClose}>{t("Done")}</Button>
          </>
        }
      >
        <ManageList
          hint={t("Each instance is a game folder with its own mods.")}
          empty={
            instances.length === 0 ? (
              <p className="py-6 text-center text-sm text-muted">{t("No instances found.")}</p>
            ) : undefined
          }
        >
          {instances.map((instance) => (
            <ManageRow
              key={instance.id}
              icon={<Boxes className="size-5" />}
              name={instance.name}
              active={instance.active}
              badges={
                instance.managed && (
                  <Tooltip
                    label={t(
                      "{launcher} manages this folder and may remove the mods Modwake links.",
                      { launcher: instance.launcher ?? t("Another app") },
                    )}
                  >
                    <AlertTriangle className="size-3.5 shrink-0 text-warning" />
                  </Tooltip>
                )
              }
              detail={`${instance.exists ? instanceDetails(instance) : t("Folder not found")} · ${instance.path}`}
              detailTitle={instance.path}
              actions={
                <>
                  {!instance.active && (
                    <Button
                      variant="secondary"
                      className="h-7 px-2.5 text-xs"
                      disabled={!instance.exists || busy}
                      onClick={() => onSwitch(instance)}
                    >
                      {t("Use")}
                    </Button>
                  )}
                  {game.hasLoaders && !instance.loader && instance.exists && (
                    <Button
                      variant="secondary"
                      className="h-7 px-2.5 text-xs"
                      disabled={busy}
                      onClick={() =>
                        setLoaderFor({
                          kind: "instance",
                          id: instance.id,
                          name: instance.name,
                          version: instance.version,
                        })
                      }
                    >
                      <Wrench className="size-3.5" />
                      {t("Install loader")}
                    </Button>
                  )}
                  {instance.loaderByModwake && (
                    <ManageAction
                      label={t("Remove loader")}
                      danger
                      disabled={busy}
                      onClick={() => void removeLoader(instance)}
                    >
                      <Unplug className="size-4" />
                    </ManageAction>
                  )}
                  <ManageAction label={t("Edit")} onClick={() => setEditing(instance)}>
                    <Pencil className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={t("Open folder")}
                    disabled={!instance.exists}
                    onClick={() => void ipc.openInstanceFolder(game.id, instance.id)}
                  >
                    <FolderOpen className="size-4" />
                  </ManageAction>
                  <ManageAction
                    label={
                      instance.origin === "custom"
                        ? t("Remove from Modwake")
                        : t("Only folders you added can be removed")
                    }
                    danger
                    disabled={instance.origin !== "custom" || busy}
                    onClick={() => void remove(instance)}
                  >
                    <Trash2 className="size-4" />
                  </ManageAction>
                </>
              }
            />
          ))}
        </ManageList>
      </Dialog>
      {editing && (
        <EditInstanceDialog
          key={editing.id}
          game={game}
          instance={editing}
          onClose={() => setEditing(null)}
          onSave={(details) => {
            const target = editing;
            setEditing(null);
            run(async () => {
              if (target.origin === "custom" && details.name && details.name !== target.name) {
                await ipc.renameInstance(game.id, target.id, details.name);
              }
              await ipc.editInstance(game.id, target.id, details);
            });
          }}
        />
      )}
      {loaderFor && (
        <LoaderDialog game={game} target={loaderFor} onClose={() => setLoaderFor(null)} />
      )}
      <PromptDialog
        open={creating}
        title={t("New empty instance")}
        label={t("Name")}
        initial=""
        confirm={t("Create")}
        onClose={() => setCreating(false)}
        onSubmit={(name) => {
          setCreating(false);
          const active = instances.find((instance) => instance.active);
          run(() =>
            ipc.createInstance(game.id, name, active?.version ?? null, active?.loader ?? null),
          );
        }}
      />
    </>
  );
}

function EditInstanceDialog({
  game,
  instance,
  onClose,
  onSave,
}: {
  game: GameSummary;
  instance: InstanceInfo;
  onClose: () => void;
  onSave: (details: InstanceDetails) => void;
}) {
  const [name, setName] = useState(instance.name);
  const [version, setVersion] = useState(instance.version ?? "");
  const [loader, setLoader] = useState<string>(instance.loader ?? AUTO);
  const [loaderVersion, setLoaderVersion] = useState(instance.loaderVersion ?? "");
  const loaderLabel = (value: string) =>
    value === AUTO ? t("As detected") : value === "none" ? t("None (vanilla)") : titleCase(value);

  return (
    <Dialog
      open
      title={t("Edit {name}", { name: instance.name })}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button
            onClick={() =>
              onSave({
                name: name.trim() || null,
                version: version.trim() || null,
                loader: loader === AUTO ? null : loader,
                loaderVersion: loader === "none" ? null : loaderVersion.trim() || null,
              })
            }
          >
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <Field label={t("Name")}>
          <TextInput
            value={name}
            onChange={(event) => setName(event.target.value)}
            className="w-full"
          />
        </Field>
        <Field label={t("Game version")} hint={t("Such as 1.20.1. Leave empty to detect it.")}>
          <TextInput
            value={version}
            placeholder={t("Unknown")}
            onChange={(event) => setVersion(event.target.value)}
            className="w-full"
          />
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("Mod loader")}>
            <Select value={loaderLabel(loader)} className="w-full">
              {[AUTO, "none", ...game.loaders].map((value) => (
                <MenuItem key={value} active={loader === value} onSelect={() => setLoader(value)}>
                  {loaderLabel(value)}
                </MenuItem>
              ))}
            </Select>
          </Field>
          <Field label={t("Loader version")}>
            <TextInput
              value={loaderVersion}
              placeholder={t("Unknown")}
              disabled={loader === "none"}
              onChange={(event) => setLoaderVersion(event.target.value)}
              className="w-full"
            />
          </Field>
        </div>
      </div>
    </Dialog>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block min-w-0">
      <span className="mb-1 block text-xs font-medium text-muted">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-[11px] text-muted">{hint}</span>}
    </label>
  );
}

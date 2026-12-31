import { open } from "@tauri-apps/plugin-dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  FolderOpen,
  FolderSearch,
  Globe,
  Play,
  RotateCcw,
  ScanSearch,
  ShieldCheck,
  SquarePen,
  SquareTerminal,
  XCircle,
} from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router-dom";

import type {
  ChoiceInfo,
  ConflictPolicy,
  GameDetails,
  GameId,
  GameSummary,
  PermissionInfo,
  PermissionKind,
} from "@/bindings";
import { POLICY_TEXT } from "@/features/conflicts/ConflictsPanel";
import { useGameDetails, useGames, useRefreshGame, useSetGamePath } from "@/features/games/hooks";
import { invalidateGame } from "@/features/mods/hooks";
import { errorMessage, useDeployNotifier } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import {
  Button,
  EmptyState,
  MenuItem,
  Select,
  Spinner,
  Switch,
  Tabs,
  type TabDef,
  TextInput,
  Tooltip,
  useConfirm,
  useToast,
} from "@/ui";

import { Group, Row } from "./layout";
import { t, translateMessage } from "@/lib/i18n";

const POLICIES: ConflictPolicy[] = ["priority", "first", "disable"];

const PERMISSION_TEXT: Record<PermissionKind, { label: string; icon: ReactNode }> = {
  read: { label: t("Read files"), icon: <FolderSearch className="size-4" /> },
  write: { label: t("Write files"), icon: <SquarePen className="size-4" /> },
  net: { label: t("Network"), icon: <Globe className="size-4" /> },
  exec: { label: t("Run programs"), icon: <SquareTerminal className="size-4" /> },
  feature: { label: t("Game feature"), icon: <ShieldCheck className="size-4" /> },
};

/** Every game plugin, and the management page of the one in the URL. */
export function GamesSettings({ gameId }: { gameId: string | undefined }) {
  const navigate = useNavigate();
  // The open section stays when another game is picked.
  const { search } = useLocation();
  const { data: games = [], isPending } = useGames();
  const selected = games.find((game) => game.id === gameId);
  const first = games[0]?.id;

  // Without a game in the URL, show the first one.
  useEffect(() => {
    if (!isPending && !selected && first) {
      navigate(`/settings/games/${encodeURIComponent(first)}`, { replace: true });
    }
  }, [isPending, selected, first, navigate]);

  if (isPending) return <Spinner />;
  if (games.length === 0) {
    return (
      <div className="p-7">
        <EmptyState
          title={t("No games yet")}
          hint={t("Add a game to see its settings.")}
          action={
            <Button variant="secondary" onClick={() => void ipc.openAppFolder("plugins")}>
              <FolderOpen className="size-4" />
              {t("Open plugins folder")}
            </Button>
          }
        />
      </div>
    );
  }

  return (
    <div className="grid grid-cols-[15rem_minmax(0,1fr)] gap-6 p-7">
      <nav aria-label={t("Games")} className="space-y-1">
        {games.map((game) => (
          <button
            key={game.id}
            onClick={() => navigate(`/settings/games/${encodeURIComponent(game.id)}${search}`)}
            className={cn(
              "flex w-full items-center gap-3 rounded-ui px-2.5 py-2 text-left text-sm transition-colors",
              game.id === gameId ? "bg-white/10 text-fg" : "text-fg/75 hover:bg-white/5",
            )}
          >
            {game.media.icon ? (
              <img src={mediaUrl(game.media.icon)} alt="" className="size-6 shrink-0 rounded-md" />
            ) : (
              <span className="size-6 shrink-0 rounded-md bg-white/10" />
            )}
            <span className="min-w-0 grow truncate">{game.name}</span>
            <StatusDot game={game} />
          </button>
        ))}
      </nav>
      {selected ? <GameManage key={selected.id} id={selected.id} /> : <Spinner />}
    </div>
  );
}

function StatusDot({ game }: { game: GameSummary }) {
  const ready = game.status.kind === "ready";
  return (
    <Tooltip label={ready ? t("Game found") : t("Game not found")}>
      <span className={cn("size-2 shrink-0 rounded-full", ready ? "bg-success" : "bg-warning")} />
    </Tooltip>
  );
}

function GameManage({ id }: { id: GameId }) {
  const { data: details, isPending, error } = useGameDetails(id);
  const [params, setParams] = useSearchParams();
  if (isPending) return <Spinner />;
  if (error || !details) {
    return <EmptyState title={t("Could not load this game")} hint={errorMessage(error)} />;
  }
  const sections: TabDef<ManageSection>[] = [
    { id: "general", label: t("General") },
    { id: "mods", label: t("Mods") },
    ...(details.iniTweaks.length > 0 ? [{ id: "tweaks" as const, label: t("Game settings") }] : []),
    ...(details.fileAssociations.length > 0
      ? [{ id: "files" as const, label: t("File associations") }]
      : []),
    { id: "permissions", label: t("Permissions") },
  ];
  // A section another game does not have falls back to the first one.
  const section = sections.find((entry) => entry.id === params.get("section"))?.id ?? "general";
  // Each game fades in, so switching games does not jump.
  return (
    <div className="min-w-0 max-w-3xl animate-fade-in [animation-duration:180ms]">
      <Header details={details} />
      <Tabs
        className="mb-6 mt-4 px-0"
        tabs={sections}
        value={section}
        onChange={(next) =>
          setParams(next === "general" ? {} : { section: next }, { replace: true })
        }
      />
      <div className="space-y-9">
        {section === "general" && (
          <>
            <LocationGroup details={details} />
            <LaunchGroup details={details} />
            <RemoveGroup details={details} />
          </>
        )}
        {section === "mods" && (
          <>
            <ModsGroup details={details} />
            <InstancesGroup id={details.id} />
            {details.choices.length > 0 && <ChoicesGroup details={details} />}
          </>
        )}
        {section === "tweaks" && <IniGroup details={details} />}
        {section === "files" && <AssociationsGroup details={details} />}
        {section === "permissions" && <PermissionsGroup details={details} />}
      </div>
    </div>
  );
}

type ManageSection = "general" | "mods" | "tweaks" | "files" | "permissions";

/** File types of the game's plugin that the system can open with Modwake. */
function AssociationsGroup({ details }: { details: GameDetails }) {
  const set = useAction(
    details.id,
    ({ extension, enabled }: { extension: string; enabled: boolean }) =>
      ipc.setFileAssociation(details.id, extension, enabled),
  );
  return (
    <Group
      title={t("File associations")}
      hint={t("Open these files in {name} with a double click.", { name: details.name })}
    >
      {details.fileAssociations.map((item) => (
        <Row
          key={item.extension}
          title={
            <span className="flex min-w-0 items-center gap-2">
              <span className="truncate">{item.name}</span>
              <span className="shrink-0 rounded-md bg-white/5 px-1.5 py-0.5 font-mono text-xs text-muted">
                .{item.extension}
              </span>
            </span>
          }
          hint={
            !item.supported
              ? t("Only available on Windows.")
              : item.modpack
                ? t("Installs the modpack.")
                : item.modType
                  ? t("Installs it as {modType}.", { modType: item.modType })
                  : t("Installs it as a mod.")
          }
        >
          <Switch
            label={t("Open .{extension} files with Modwake", { extension: item.extension })}
            checked={item.enabled}
            disabled={!item.supported || set.isPending}
            onChange={(enabled) => set.mutate({ extension: item.extension, enabled })}
          />
        </Row>
      ))}
    </Group>
  );
}

const MODPACK_TARGETS = [
  { value: "ask", label: t("Ask every time"), hint: t("Asks where each modpack goes.") },
  { value: "new", label: t("A new instance"), hint: t("Each modpack gets its own folder.") },
  {
    value: "current",
    label: t("The current instance"),
    hint: t("Adds the pack's mods to the ones already there."),
  },
] as const;

/** Where modpacks go and which mods show, for games with instances. */
function InstancesGroup({ id }: { id: GameId }) {
  const { data: games = [] } = useGames();
  const game = games.find((entry) => entry.id === id);
  type Options = {
    modpackTarget: GameSummary["modpackTarget"];
    hideIncompatible: boolean;
    skipIncompatible: boolean;
  };
  const save = useAction(id, (value: Options) => ipc.setInstanceOptions(id, value));
  const change = (patch: Partial<Options>) =>
    game &&
    save.mutate({
      modpackTarget: game.modpackTarget,
      hideIncompatible: game.hideIncompatible,
      skipIncompatible: game.skipIncompatible,
      ...patch,
    });
  if (!game?.usesInstances) return null;
  const target =
    MODPACK_TARGETS.find((entry) => entry.value === game.modpackTarget) ?? MODPACK_TARGETS[0];
  return (
    <Group title={t("Instances")} hint={t("Each instance is a game folder with its own mods.")}>
      <Row title={t("Install modpacks into")} hint={target.hint}>
        <div className="w-56">
          <Select value={target.label}>
            {MODPACK_TARGETS.map((entry) => (
              <MenuItem
                key={entry.value}
                active={entry.value === game.modpackTarget}
                onSelect={() => change({ modpackTarget: entry.value })}
              >
                {entry.label}
              </MenuItem>
            ))}
          </Select>
        </div>
      </Row>
      <Row
        title={t("Hide mods for other loaders")}
        hint={t("Hides from the list the mods made for another loader.")}
      >
        <Switch
          label={t("Hide mods for other loaders")}
          checked={game.hideIncompatible}
          onChange={(hideIncompatible) => change({ hideIncompatible })}
        />
      </Row>
      <Row
        title={t("Don't deploy mods for other loaders")}
        hint={t("Keeps them out of the game folder.")}
      >
        <Switch
          label={t("Don't deploy mods for other loaders")}
          checked={game.skipIncompatible}
          onChange={(skipIncompatible) => change({ skipIncompatible })}
        />
      </Row>
    </Group>
  );
}

/** Removes the game's plugin. Its mods stay in the library for when it comes back. */
function RemoveGroup({ details }: { details: GameDetails }) {
  const confirm = useConfirm();
  const toast = useToast();
  const navigate = useNavigate();
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () => ipc.removeGame(details.id),
    onSuccess: () => {
      toast.push("success", t("{name} removed.", { name: details.name }));
      void client.invalidateQueries({ queryKey: ["games"] });
      void client.invalidateQueries({ queryKey: ["repoGames"] });
      navigate("/settings/games");
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const ask = async () => {
    const confirmed = await confirm({
      title: t("Remove {name}", { name: details.name }),
      message: t("Its mods leave the game folder and stay in your library."),
      tone: "danger",
      confirm: t("Remove game"),
    });
    if (confirmed) remove.mutate();
  };
  return (
    <Group title={t("Remove")}>
      <Row title={t("Remove this game")} hint={t("Your mods stay in the library.")}>
        <Button variant="danger" disabled={remove.isPending} onClick={() => void ask()}>
          {t("Remove game")}
        </Button>
      </Row>
    </Group>
  );
}

function Header({ details }: { details: GameDetails }) {
  const navigate = useNavigate();
  return (
    <div className="flex items-start justify-between gap-4">
      <div>
        <h2 className="text-xl font-semibold">{details.name}</h2>
        <p className="mt-1 text-xs text-muted">
          {t("Plugin")} {details.pluginVersion ? `v${details.pluginVersion}` : t("without version")}
          {details.pluginAuthor &&
            ` ${t("by {pluginAuthor}", { pluginAuthor: details.pluginAuthor })}`}{" "}
          {t("· schema {schema}", { schema: details.schema })}
        </p>
      </div>
      <div className="flex gap-2">
        <Button variant="ghost" onClick={() => void ipc.openFolder(details.id, "plugin")}>
          <FolderOpen className="size-4" />
          {t("Plugin folder")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => navigate(`/game/${encodeURIComponent(details.id)}`)}
        >
          <Play className="size-4" />
          {t("Go to game")}
        </Button>
      </div>
    </div>
  );
}

/** Runs a game setting change and refreshes everything that may show it. */
function useAction<T>(id: GameId, action: (arg: T) => Promise<unknown>, done?: string) {
  const client = useQueryClient();
  const refresh = useRefreshGame();
  const toast = useToast();
  return useMutation({
    mutationFn: action,
    onSuccess: () => done && toast.push("success", done),
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => {
      refresh(id);
      invalidateGame(client, id, true);
    },
  });
}

function LocationGroup({ details }: { details: GameDetails }) {
  const setPath = useSetGamePath();
  const client = useQueryClient();
  const refresh = useRefreshGame();
  const toast = useToast();
  // A failed detection keeps the current folder and says so.
  const reset = useMutation({
    mutationFn: () => ipc.resetGamePath(details.id),
    onSuccess: () => toast.push("success", t("Game found.")),
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => {
      refresh(details.id);
      invalidateGame(client, details.id, true);
    },
  });
  const status = details.status;

  const locate = async () => {
    const path = await open({
      directory: true,
      title: t("Locate {name}", { name: details.name }),
      defaultPath: details.installPath ?? undefined,
    });
    if (typeof path === "string") setPath.mutate({ id: details.id, path });
  };

  return (
    <Group title={t("Location")}>
      <Row
        title={
          <span className="flex items-center gap-2">
            {status.kind === "ready" ? (
              <CheckCircle2 className="size-4 text-success" />
            ) : (
              <AlertTriangle className="size-4 text-warning" />
            )}
            {status.kind === "ready"
              ? t("Game found")
              : status.kind === "notFound"
                ? t("Game not found")
                : t("Required files are missing")}
          </span>
        }
        hint={
          <>
            <span className="block break-all font-mono">
              {details.installPath ?? t("No folder set")}
            </span>
            {status.kind === "missingFiles" && (
              <span className="mt-1 block text-warning">
                {t("Missing: {list}", { list: status.files.join(", ") })}
              </span>
            )}
            {details.customPath &&
              details.detectedPath &&
              details.customPath !== details.detectedPath && (
                <span className="mt-1 block">
                  {t("Detected at {detectedPath}", { detectedPath: details.detectedPath })}
                </span>
              )}
          </>
        }
      >
        <Button
          variant="ghost"
          disabled={!details.installPath}
          onClick={() => void ipc.openFolder(details.id, "game")}
        >
          <FolderOpen className="size-4" />
          {t("Open")}
        </Button>
        <Button variant="secondary" disabled={setPath.isPending} onClick={() => void locate()}>
          <FolderSearch className="size-4" />
          {details.installPath ? t("Change") : t("Locate")}
        </Button>
      </Row>
      <Row
        title={t("Detect automatically")}
        hint={
          details.customPath
            ? t("Looks for the game in your stores again.")
            : t("Looks for the game in the stores below.")
        }
      >
        <Button variant="ghost" disabled={reset.isPending} onClick={() => reset.mutate()}>
          <ScanSearch className={cn("size-4", reset.isPending && "animate-pulse")} />
          {reset.isPending ? t("Looking") : t("Detect")}
        </Button>
      </Row>
      {details.stores.length > 0 && (
        <Row title={t("Stores")}>
          {details.stores.map((store) => (
            <Tooltip
              key={store.store}
              label={
                store.found
                  ? t("Installed through {store}", { store: store.store })
                  : t("Not installed through {store}", { store: store.store })
              }
            >
              <span
                className={cn(
                  "flex items-center gap-1.5 rounded-ui px-2.5 py-1 text-xs",
                  store.found ? "bg-success/15 text-success" : "bg-white/5 text-muted",
                )}
              >
                {store.found ? (
                  <CheckCircle2 className="size-3.5" />
                ) : (
                  <XCircle className="size-3.5" />
                )}
                <span className="capitalize">{store.store}</span>
                <span className="font-mono opacity-70">{store.appId}</span>
              </span>
            </Tooltip>
          ))}
        </Row>
      )}
    </Group>
  );
}

function LaunchGroup({ details }: { details: GameDetails }) {
  const setLauncher = useAction(details.id, (launcher: string | null) =>
    ipc.setGameLauncher(details.id, launcher),
  );
  const setArgs = useAction(
    details.id,
    (args: string) => ipc.setGameArgs(details.id, args),
    t("Launch options saved."),
  );
  const [args, setArgsDraft] = useState(details.extraArgs);
  // Follow the saved value when it changes elsewhere.
  const [saved, setSaved] = useState(details.extraArgs);
  if (saved !== details.extraArgs) {
    setSaved(details.extraArgs);
    setArgsDraft(details.extraArgs);
  }

  const fallback = details.launchers.find((l) => l.id === details.defaultLauncher);
  const store = details.launchers.find(
    (l) => l.id === (details.launcher ?? details.defaultLauncher),
  );
  const usesStore = store !== undefined && store.kind !== "executable";

  return (
    <Group title={t("Launch")} hint={t("What Play starts.")}>
      <div className="space-y-1 py-3">
        <LauncherOption
          checked={details.launcher === null}
          title={t("Automatic")}
          hint={
            fallback ? t("Now: {name}", { name: fallback.name }) : t("Picks the best one available")
          }
          onSelect={() => setLauncher.mutate(null)}
        />
        {details.launchers
          .filter((launcher) => launcher.id !== "custom")
          .map((launcher) => (
            <LauncherOption
              key={launcher.id}
              checked={details.launcher === launcher.id}
              disabled={!launcher.available}
              title={launcher.name}
              hint={
                launcher.kind !== "executable"
                  ? launcher.available
                    ? t("Starts through {name}", { name: launcher.name })
                    : t("Not installed through {name}", { name: launcher.name })
                  : launcher.available
                    ? (launcher.executable ?? "")
                    : t("{executable} was not found in the game folder", {
                        executable: launcher.executable ?? t("Executable"),
                      })
              }
              onSelect={() => setLauncher.mutate(launcher.id)}
            />
          ))}
      </div>
      <CustomLauncherRow details={details} />
      <Row
        title={t("Launch arguments")}
        hint={
          <>
            {t("Used by every launcher")}
            {details.defaultArgs.length > 0 && (
              <>
                {" "}
                (<span className="font-mono">{details.defaultArgs.join(" ")}</span>)
              </>
            )}
            . {usesStore && t("{name} ignores them: set them in the store.", { name: store?.name })}
          </>
        }
        className="items-start"
      >
        <TextInput
          className="w-72 font-mono"
          placeholder="-windowed -novid"
          value={args}
          onChange={(event) => setArgsDraft(event.target.value)}
          onBlur={() => args !== details.extraArgs && setArgs.mutate(args)}
          onKeyDown={(event) => event.key === "Enter" && event.currentTarget.blur()}
        />
      </Row>
    </Group>
  );
}

/**
 * A program the user picks to start the game, such as a third-party
 * Minecraft launcher. It shows as the launcher "Custom".
 */
function CustomLauncherRow({ details }: { details: GameDetails }) {
  // Arguments come from "Launch arguments", shared by every launcher.
  const save = useAction(details.id, (executable: string | null) =>
    ipc.setCustomLauncher(details.id, executable, ""),
  );
  const use = useAction(details.id, () => ipc.setGameLauncher(details.id, "custom"));
  const executable = details.customExecutable;
  const selected = details.launcher === "custom";

  const pick = async () => {
    const picked = await open({
      title: t("Pick the program that starts the game"),
      filters: [
        { name: t("Programs"), extensions: ["exe", "bat", "cmd", "lnk", "jar"] },
        { name: t("All files"), extensions: ["*"] },
      ],
    });
    if (typeof picked === "string") save.mutate(picked);
  };

  return (
    <div
      className={cn(
        "mb-3 rounded-ui border px-3 py-2.5",
        selected ? "border-accent-soft/60 bg-accent/10" : "border-transparent bg-black/20",
      )}
    >
      <div className="flex items-center gap-3">
        <SquareTerminal
          className={cn("size-4 shrink-0", selected ? "text-accent-soft" : "text-muted")}
        />
        <div className="min-w-0 grow">
          <p className="text-sm font-medium">{t("Custom launcher")}</p>
          <p className="truncate text-xs text-muted" title={executable ?? undefined}>
            {executable ?? t("Starts the game with a program you pick.")}
          </p>
        </div>
        {executable && !selected && (
          <Button variant="secondary" className="h-7 px-2.5 text-xs" onClick={() => use.mutate()}>
            {t("Use")}
          </Button>
        )}
        <Button variant="secondary" className="h-7 px-2.5 text-xs" onClick={() => void pick()}>
          <FolderOpen className="size-3.5" />
          {executable ? t("Change…") : t("Pick program…")}
        </Button>
        {executable && (
          <Button
            variant="ghost"
            className="h-7 px-2 text-xs text-danger"
            onClick={() => save.mutate(null)}
          >
            {t("Remove")}
          </Button>
        )}
      </div>
    </div>
  );
}

function LauncherOption({
  checked,
  disabled,
  title,
  hint,
  onSelect,
}: {
  checked: boolean;
  disabled?: boolean;
  title: string;
  hint: string;
  onSelect: () => void;
}) {
  return (
    <button
      role="radio"
      aria-checked={checked}
      disabled={disabled}
      onClick={onSelect}
      className={cn(
        "flex w-full items-center gap-3 rounded-ui border px-3 py-2.5 text-left transition-colors disabled:opacity-45",
        checked
          ? "border-accent-soft/60 bg-accent/10"
          : "border-transparent bg-black/20 enabled:hover:bg-black/30",
      )}
    >
      <span
        className={cn(
          "flex size-4 shrink-0 items-center justify-center rounded-full border",
          checked ? "border-accent-soft" : "border-white/30",
        )}
      >
        {checked && <span className="size-2 rounded-full bg-accent-soft" />}
      </span>
      <span className="min-w-0">
        <span className="block text-sm">{title}</span>
        {hint && <span className="block truncate text-xs text-muted">{hint}</span>}
      </span>
    </button>
  );
}

function ModsGroup({ details }: { details: GameDetails }) {
  const client = useQueryClient();
  const notify = useDeployNotifier();
  const refresh = useRefreshGame();
  const toast = useToast();
  const setPolicy = useMutation({
    mutationFn: (policy: ConflictPolicy | null) => ipc.setConflictPolicy(details.id, policy),
    onSuccess: notify,
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => {
      refresh(details.id);
      invalidateGame(client, details.id, true);
    },
  });
  const isDefault = details.conflictPolicy === details.defaultConflictPolicy;

  return (
    <Group title={t("Mods")}>
      <Row
        title={t("When two mods change the same file")}
        hint={POLICY_TEXT[details.conflictPolicy].hint}
        className="items-start"
      >
        {!isDefault && (
          <Tooltip
            label={t("Plugin default: {title}", {
              title: POLICY_TEXT[details.defaultConflictPolicy].title,
            })}
          >
            <Button
              variant="ghost"
              className="px-2"
              aria-label={t("Plugin default")}
              onClick={() => setPolicy.mutate(null)}
            >
              <RotateCcw className="size-4" />
            </Button>
          </Tooltip>
        )}
        <Select
          value={POLICY_TEXT[details.conflictPolicy].title}
          className="w-64"
          disabled={setPolicy.isPending}
        >
          {POLICIES.map((policy) => (
            <MenuItem
              key={policy}
              active={policy === details.conflictPolicy}
              onSelect={() => setPolicy.mutate(policy)}
            >
              <span className="grow">{POLICY_TEXT[policy].title}</span>
              {policy === details.defaultConflictPolicy && (
                <span className="pl-4 text-xs text-muted">{t("default")}</span>
              )}
            </MenuItem>
          ))}
        </Select>
      </Row>
      <Row
        title={t("Mods folder")}
        hint={<span className="font-mono">{details.modsDirectory || t("Game folder")}</span>}
      >
        <Button variant="ghost" onClick={() => void ipc.openFolder(details.id, "mods")}>
          <FolderOpen className="size-4" />
          {t("Mods library")}
        </Button>
      </Row>
      {details.modTypes.length > 0 && (
        <Row stacked title={t("Mod types")} hint={t("The first match decides where a mod goes.")}>
          <Chips items={details.modTypes} />
        </Row>
      )}
      <Row
        title={t("Installers")}
        hint={
          details.installers.includes("fomod")
            ? t("FOMOD installers are supported, except C# scripts.")
            : t("Archives are unpacked as they are.")
        }
      >
        <Chips items={details.installers.length > 0 ? details.installers : ["plain"]} />
      </Row>
      {details.hasPlugins && (
        <Row title={t("Plugin load order")} hint={t("Edited in the game's Plugins tab.")} />
      )}
    </Group>
  );
}

/**
 * Questions the plugin declares, such as which mod loader gets scripts that
 * several loaders accept. "Always ask" shows a dialog at every install.
 */
function ChoicesGroup({ details }: { details: GameDetails }) {
  const set = useAction(details.id, ({ choice, value }: { choice: string; value: string | null }) =>
    ipc.setGameChoice(details.id, choice, value),
  );
  return (
    <Group title={t("Mod choices")} hint={t("What to use when a mod works with several systems.")}>
      {details.choices.map((choice) => (
        <ChoiceRow
          key={choice.id}
          choice={choice}
          busy={set.isPending}
          onChange={(value) => set.mutate({ choice: choice.id, value })}
        />
      ))}
    </Group>
  );
}

function ChoiceRow({
  choice,
  busy,
  onChange,
}: {
  choice: ChoiceInfo;
  busy: boolean;
  onChange: (value: string | null) => void;
}) {
  const current = choice.options.find((option) => option.id === choice.value);
  return (
    <Row title={choice.name} hint={choice.description ?? ""}>
      <Select value={current?.name ?? t("Always ask")} className="w-56" disabled={busy}>
        <MenuItem active={choice.value === null} onSelect={() => onChange(null)}>
          {t("Always ask")}
        </MenuItem>
        {choice.options.map((option) => (
          <MenuItem
            key={option.id}
            active={option.id === choice.value}
            onSelect={() => onChange(option.id)}
          >
            {option.name}
          </MenuItem>
        ))}
      </Select>
    </Row>
  );
}

function Chips({ items }: { items: string[] }) {
  return (
    <span className="flex flex-wrap gap-1.5">
      {items.map((item) => (
        <span key={item} className="rounded-md bg-white/5 px-2 py-0.5 font-mono text-xs text-fg/80">
          {item}
        </span>
      ))}
    </span>
  );
}

function IniGroup({ details }: { details: GameDetails }) {
  const apply = useAction(details.id, ({ index, applied }: { index: number; applied: boolean }) =>
    ipc.setIniTweak(details.id, index, applied),
  );
  return (
    <Group title={t("INI settings")} hint={t("Turning one off restores the previous values.")}>
      {details.iniTweaks.map((tweak) => (
        <Row
          key={tweak.index}
          className="items-start"
          title={
            translateMessage(tweak.description ?? "") ||
            t("[{section}] in {value}", { section: tweak.section, value: fileName(tweak.file) })
          }
          hint={
            <>
              <span className="block break-all font-mono">{tweak.file}</span>
              <span className="mt-1 block font-mono">
                [{tweak.section}]{" "}
                {tweak.values.map((value) => `${value.key}=${value.value || '""'}`).join(", ")}
              </span>
              {!tweak.permitted && (
                <span className="mt-1 block text-warning">{t("Turned off in Permissions.")}</span>
              )}
            </>
          }
        >
          <Switch
            label={translateMessage(tweak.description ?? tweak.section)}
            checked={tweak.applied}
            onChange={(applied) =>
              tweak.permitted && !apply.isPending && apply.mutate({ index: tweak.index, applied })
            }
          />
        </Row>
      ))}
    </Group>
  );
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function PermissionsGroup({ details }: { details: GameDetails }) {
  const client = useQueryClient();
  const toast = useToast();
  // A permission changes what every part of the game page may do, so all of
  // its data is reloaded at once.
  const set = useMutation({
    mutationFn: ({ permission, granted }: { permission: string; granted: boolean }) =>
      ipc.setPermission(details.id, permission, granted),
    onSuccess: (_, { granted }) =>
      toast.push("info", granted ? t("Permission allowed.") : t("Permission removed.")),
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => client.invalidateQueries(),
  });
  return (
    <Group title={t("Permissions")} hint={t("What this plugin can do.")}>
      {details.permissions.length === 0 ? (
        <Row title={t("This plugin asks for no permissions")} />
      ) : (
        details.permissions.map((permission) => (
          <PermissionRow
            key={permission.id}
            permission={permission}
            busy={set.isPending}
            onChange={(granted) => set.mutate({ permission: permission.id, granted })}
          />
        ))
      )}
    </Group>
  );
}

function PermissionRow({
  permission,
  busy,
  onChange,
}: {
  permission: PermissionInfo;
  busy: boolean;
  onChange: (granted: boolean) => void;
}) {
  const text = PERMISSION_TEXT[permission.kind];
  return (
    <Row
      title={
        <span className="flex items-center gap-2">
          <span className="text-muted">{text.icon}</span>
          {translateMessage(permission.description) || text.label}
        </span>
      }
      hint={
        <span className="mt-1 flex flex-wrap gap-1">
          {permission.targets.map((target) => (
            <span
              key={target}
              className="rounded-md bg-white/5 px-1.5 py-0.5 font-mono text-[11px]"
            >
              {target}
            </span>
          ))}
        </span>
      }
      className="items-start"
    >
      {permission.blocked ? (
        <Tooltip label={t("Blocked in Settings › Permissions")}>
          <span>
            <Switch
              label={translateMessage(permission.description) || text.label}
              checked={false}
              disabled
              onChange={() => {}}
            />
          </span>
        </Tooltip>
      ) : (
        <Switch
          label={translateMessage(permission.description) || text.label}
          checked={permission.granted}
          onChange={(granted) => !busy && onChange(granted)}
        />
      )}
    </Row>
  );
}

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Loader2, Sparkles } from "lucide-react";
import { useState, type ReactNode } from "react";

import type { GameSummary, LoaderInfo, VersionChoice } from "@/bindings";
import { invalidateGame } from "@/features/mods/hooks";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { Button, Checkbox, Dialog, MenuItem, Select, TextInput, useToast } from "@/ui";
import { t } from "@/lib/i18n";

const VANILLA = "__none";

/** Where the loader goes: an instance that exists, or a new one. */
export type LoaderTarget =
  { kind: "instance"; id: string; name: string; version: string | null } | { kind: "new" };

/**
 * Installs a mod loader the way a launcher does: pick the game version, the
 * loader (one is recommended for people who do not know) and its version.
 * In `new` mode it makes an instance first, and "None" makes a plain one.
 */
export function LoaderDialog({
  game,
  target,
  suggested,
  onClose,
}: {
  game: GameSummary;
  target: LoaderTarget;
  /** Loader to select first, such as the one the instance's mods need. */
  suggested?: string | null;
  onClose: () => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const creating = target.kind === "new";
  const [name, setName] = useState("");
  const [snapshots, setSnapshots] = useState(false);
  const [pickedGame, setPickedGame] = useState<string | null>(
    target.kind === "instance" ? target.version : null,
  );
  const [pickedLoader, setPickedLoader] = useState<string | null>(suggested ?? null);
  const [pickedVersion, setPickedVersion] = useState<string | null>(null);

  const loaders = useQuery({
    queryKey: ["loaders", game.id],
    queryFn: () => ipc.listLoaders(game.id),
  });
  const gameVersions = useQuery({
    queryKey: ["gameVersions", game.id, snapshots],
    queryFn: () => ipc.listGameVersions(game.id, snapshots),
    staleTime: 15 * 60 * 1000,
  });
  const gameList = gameVersions.data ?? [];
  // The instance's version when the list has it, else the newest release.
  const gameVersion =
    (pickedGame && gameList.some((v) => v.version === pickedGame) ? pickedGame : null) ??
    gameList.find((v) => v.recommended)?.version ??
    gameList[0]?.version ??
    null;

  const loaderList = loaders.data ?? [];
  const loaderId =
    pickedLoader ?? loaderList.find((l) => l.recommended)?.id ?? loaderList[0]?.id ?? null;
  const vanilla = loaderId === VANILLA;
  const loader = loaderList.find((l) => l.id === loaderId) ?? null;

  const versions = useQuery({
    queryKey: ["loaderVersions", game.id, loaderId, gameVersion],
    queryFn: () => ipc.listLoaderVersions(game.id, loaderId ?? "", gameVersion ?? ""),
    enabled: !!loader && !!gameVersion,
    staleTime: 15 * 60 * 1000,
  });
  const versionList = versions.data ?? [];
  const loaderVersion =
    (pickedVersion && versionList.some((v) => v.version === pickedVersion)
      ? pickedVersion
      : null) ??
    versionList.find((v) => v.recommended)?.version ??
    null;

  const runtimeMissing = !!loader?.runtime && !loader.runtime.path;

  const install = useMutation({
    mutationFn: async () => {
      if (!gameVersion) throw new Error(t("Pick a game version."));
      let instance = target.kind === "instance" ? target.id : "";
      if (creating) {
        const label =
          name.trim() || `${vanilla ? t("Vanilla") : (loader?.name ?? "")} ${gameVersion}`.trim();
        instance = await ipc.createInstance(game.id, label, gameVersion, null);
      }
      if (!vanilla && loader && loaderVersion) {
        await ipc.installLoader(game.id, instance, loader.id, gameVersion, loaderVersion);
      }
    },
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["instances", game.id] });
      void client.invalidateQueries({ queryKey: ["games"] });
      invalidateGame(client, game.id, true);
      toast.push(
        "info",
        vanilla
          ? t("Instance created.")
          : t("Installing {name} {loaderVersion}.", {
              name: loader?.name ?? t("the loader"),
              loaderVersion: loaderVersion ?? "",
            }),
      );
      onClose();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const ready = !!gameVersion && (vanilla || (!!loader && !!loaderVersion && !runtimeMissing));

  return (
    <Dialog
      open
      size="md"
      title={
        creating
          ? t("New instance")
          : t("Install a mod loader in {value}", {
              value: target.kind === "instance" ? target.name : "",
            })
      }
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button disabled={!ready || install.isPending} onClick={() => install.mutate()}>
            {install.isPending && <Loader2 className="size-4 animate-spin" />}
            {creating ? t("Create") : t("Install")}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {creating && (
          <Field label={t("Name")}>
            <TextInput
              className="w-full"
              placeholder={`${vanilla ? t("Vanilla") : (loader?.name ?? "")} ${gameVersion ?? ""}`.trim()}
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </Field>
        )}

        <Field label={t("Game version")}>
          <div className="flex items-center gap-3">
            <div className="w-48">
              <Select
                value={gameVersions.isPending ? t("Loading…") : (gameVersion ?? t("None found"))}
                disabled={gameList.length === 0}
              >
                <VersionItems
                  list={gameList}
                  current={gameVersion}
                  onPick={(version) => {
                    setPickedGame(version);
                    setPickedVersion(null);
                  }}
                />
              </Select>
            </div>
            <Checkbox label={t("Show snapshots")} checked={snapshots} onChange={setSnapshots} />
          </div>
          {gameVersions.error && (
            <p className="mt-1 text-xs text-danger">{errorMessage(gameVersions.error)}</p>
          )}
        </Field>

        <Field label={t("Mod loader")}>
          <div role="radiogroup" className="flex flex-col gap-1.5">
            {loaderList.map((entry) => (
              <LoaderRow
                key={entry.id}
                name={entry.name}
                description={entry.description}
                recommended={entry.recommended}
                runtime={entry.runtime}
                checked={entry.id === loaderId}
                onSelect={() => {
                  setPickedLoader(entry.id);
                  setPickedVersion(null);
                }}
              />
            ))}
            {creating && (
              <LoaderRow
                name={t("None")}
                description={t("The game without a mod loader.")}
                checked={vanilla}
                onSelect={() => setPickedLoader(VANILLA)}
              />
            )}
          </div>
          {loaders.isPending && <p className="text-xs text-muted">{t("Loading…")}</p>}
        </Field>

        {loader && !vanilla && (
          <Field label={t("{name} version", { name: loader.name })}>
            {!gameVersion ? (
              <p className="text-sm text-muted">{t("Pick a game version first.")}</p>
            ) : versions.isLoading ? (
              <p className="flex items-center gap-2 text-sm text-muted">
                <Loader2 className="size-4 animate-spin" /> {t("Looking for versions…")}
              </p>
            ) : versions.error ? (
              <p className="text-xs text-danger">{errorMessage(versions.error)}</p>
            ) : versionList.length === 0 ? (
              <p className="text-sm text-muted">
                {t("{name} has no version for {gameVersion}.", { name: loader.name, gameVersion })}
              </p>
            ) : (
              <div className="w-64">
                <Select
                  value={loaderVersion ? labelOf(versionList, loaderVersion) : t("Pick a version")}
                >
                  <VersionItems
                    list={versionList}
                    current={loaderVersion}
                    onPick={setPickedVersion}
                  />
                </Select>
              </div>
            )}
          </Field>
        )}

        {runtimeMissing && loader?.runtime && (
          <p className="flex gap-2 rounded-ui border border-warning/30 bg-warning/10 px-3 py-2 text-xs text-warning">
            <AlertTriangle className="mt-0.5 size-4 shrink-0" />
            <span>
              {loader.runtime.missing ??
                t("{name} needs {name2}, which is not installed.", {
                  name: loader.name,
                  name2: loader.runtime.name,
                })}
            </span>
          </p>
        )}
        {loader?.runtime?.path && (
          <p className="truncate text-[11px] text-muted" title={loader.runtime.path}>
            {t("Uses {name} from {path}", { name: loader.runtime.name, path: loader.runtime.path })}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function labelOf(list: VersionChoice[], version: string) {
  const entry = list.find((v) => v.version === version);
  return entry?.recommended ? t("{version} (recommended)", { version }) : version;
}

/** Version entries; long lists are cut so the menu stays usable. */
function VersionItems({
  list,
  current,
  onPick,
}: {
  list: VersionChoice[];
  current: string | null;
  onPick: (version: string) => void;
}) {
  const shown = list.slice(0, 80);
  if (current && !shown.some((v) => v.version === current)) {
    const entry = list.find((v) => v.version === current);
    if (entry) shown.unshift(entry);
  }
  return (
    <>
      {shown.map((entry) => (
        <MenuItem
          key={entry.version}
          active={entry.version === current}
          onSelect={() => onPick(entry.version)}
        >
          <span className="grow">{entry.version}</span>
          {entry.recommended && (
            <span className="pl-3 text-[11px] text-accent-soft">{t("Recommended")}</span>
          )}
          {!entry.stable && !entry.recommended && (
            <span className="pl-3 text-[11px] text-muted">{t("Pre-release")}</span>
          )}
        </MenuItem>
      ))}
    </>
  );
}

/** One loader of the list: a radio row with what it is and what it needs. */
function LoaderRow({
  name,
  description,
  recommended,
  runtime,
  checked,
  onSelect,
}: {
  name: string;
  description?: string | null;
  recommended?: boolean;
  runtime?: LoaderInfo["runtime"];
  checked: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      role="radio"
      aria-checked={checked}
      onClick={onSelect}
      className={cn(
        "flex w-full min-w-0 items-center gap-3 rounded-ui px-3 py-2.5 text-left transition-colors",
        checked ? "bg-accent/15" : "bg-white/[0.03] hover:bg-white/[0.06]",
      )}
    >
      <span
        className={cn(
          "flex size-4 shrink-0 items-center justify-center rounded-full border-2 transition-colors",
          checked ? "border-accent" : "border-muted/60",
        )}
      >
        {checked && <span className="size-2 rounded-full bg-accent" />}
      </span>
      <span className="min-w-0 grow">
        <span className="flex min-w-0 items-center gap-2">
          <span className="truncate text-sm font-medium">{name}</span>
          {recommended && (
            <span className="flex shrink-0 items-center gap-1 rounded bg-accent/20 px-1.5 py-px text-[10px] font-semibold text-accent-soft">
              <Sparkles className="size-3" /> {t("Recommended")}
            </span>
          )}
        </span>
        {description && <span className="mt-0.5 block text-xs text-muted">{description}</span>}
      </span>
      {runtime && (
        <span
          className={cn(
            "shrink-0 rounded-md px-2 py-0.5 text-[11px]",
            runtime.path ? "bg-white/5 text-muted" : "bg-warning/15 text-warning",
          )}
        >
          {runtime.path
            ? t("{name} found", { name: runtime.name })
            : t("Needs {name}", { name: runtime.name })}
        </span>
      )}
    </button>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <span className="mb-1.5 block text-xs font-medium text-muted">{label}</span>
      {children}
    </div>
  );
}

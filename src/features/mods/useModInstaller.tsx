import { open } from "@tauri-apps/plugin-dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import type {
  FomodChoice,
  FomodWizard as Wizard,
  GameSummary,
  InstallOutcome,
  ModEntry,
} from "@/bindings";
import { takeWaitingInstall, useWaitingInstalls } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { useToast } from "@/ui";

import { ChooseTypeDialog, type TypeQuestion } from "./ChooseTypeDialog";
import { ModpackDialog } from "./ModpackDialog";
import { FomodWizard } from "./FomodWizard";
import { invalidateGame } from "./hooks";
import { errorMessage } from "./notify";
import { takeOpenedFile, useOpenedFiles } from "./openedQueue";
import { t } from "@/lib/i18n";

/** Archive formats Modwake unpacks. Mirrors `ARCHIVE_EXTENSIONS` in Rust. */
export const ARCHIVE_EXTENSIONS = ["zip", "7z", "rar"];

/** A Modwake package: a zip where each folder at the top is one mod. */
export const PACKAGE_EXTENSION = "modwk";

type Job =
  { kind: "install"; path: string; modType?: string | null } | { kind: "reinstall"; mod: ModEntry };

/** File filters of the install dialog: archives, then the game's own types. */
export function installFilters(game: GameSummary) {
  const own = game.fileTypes.filter((type) => type.extensions.length > 0);
  const listed = new Set(own.flatMap((type) => type.extensions));
  const loose = game.extensions.filter((ext) => !listed.has(ext));
  const all = [
    ...new Set([
      ...ARCHIVE_EXTENSIONS,
      PACKAGE_EXTENSION,
      ...game.extensions,
      ...(game.usesInstances ? ["mrpack"] : []),
    ]),
  ];
  return [
    { name: t("All supported files"), extensions: all },
    { name: t("Archives (zip, 7z, rar)"), extensions: ARCHIVE_EXTENSIONS },
    { name: t("Modwake Package (*.modwk)"), extensions: [PACKAGE_EXTENSION] },
    ...own.map((type) => ({ name: type.name, extensions: type.extensions })),
    ...(loose.length > 0 ? [{ name: t("Other mod files"), extensions: loose }] : []),
  ];
}

const extensionOf = (path: string) =>
  path.split(/[\\/]/).pop()?.split(".").pop()?.toLowerCase() ?? "";

/**
 * Whether a file or folder is a modpack, which goes to an instance instead of
 * becoming a mod. CurseForge packs are plain zips: only their contents tell.
 */
async function isModpack(game: GameSummary, path: string): Promise<boolean> {
  const ext = extensionOf(path);
  if (ext === "mrpack") return true;
  if (!game.usesInstances || game.extensions.includes(ext)) return false;
  return ipc.isModpack(path).catch(() => false);
}

const isPackage = (path: string) => extensionOf(path) === PACKAGE_EXTENSION;

/** Whether a dropped or picked file can be installed into the game. */
export function acceptsFile(game: GameSummary, path: string): boolean {
  const ext = extensionOf(path);
  return (
    ARCHIVE_EXTENSIONS.includes(ext) ||
    ext === PACKAGE_EXTENSION ||
    game.extensions.includes(ext) ||
    (game.usesInstances && ext === "mrpack")
  );
}

/**
 * Installs and reinstalls mods. Archives with a FOMOD installer open the
 * wizard, and mods several types accept ask where they go; render `dialogs`
 * somewhere on the page for them to show.
 */
export function useModInstaller(game: GameSummary) {
  const client = useQueryClient();
  const toast = useToast();
  const [wizard, setWizard] = useState<Wizard | null>(null);
  const [question, setQuestion] = useState<TypeQuestion | null>(null);
  const [reinstalling, setReinstalling] = useState(false);

  const done = (entry: ModEntry, again: boolean) => {
    if (entry.blocked) {
      toast.push(
        "warning",
        t("{name} is not a mod for {game}, so it stays off.", {
          name: entry.name,
          game: game.name,
        }),
      );
      invalidateGame(client, game.id, true);
      return;
    }
    toast.push(
      "success",
      again
        ? t("Reinstalled {name}.", { name: entry.name })
        : t("Installed {name}.", { name: entry.name }),
    );
    invalidateGame(client, game.id, true);
  };

  const handle = (outcome: InstallOutcome, again: boolean) => {
    setReinstalling(again);
    if (outcome.kind === "fomod") setWizard(outcome.wizard);
    else if (outcome.kind === "chooseType") setQuestion(outcome);
    else done(outcome.entry, again);
  };

  // Downloads that wait for answers open here, one at a time.
  const waitingCount = useWaitingInstalls(game.id);
  const idle = wizard === null && question === null;
  useEffect(() => {
    if (!idle || waitingCount === 0) return;
    const timer = setTimeout(() => {
      const next = takeWaitingInstall(game.id);
      if (next) handle(next.outcome, false);
    }, 0);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [idle, waitingCount, game.id]);

  // A modpack asks where it goes first: a new instance or the one in use.
  const [packs, setPacks] = useState<string[]>([]);
  const installPack = (path: string) => {
    if (game.modpackTarget === "ask") setPacks((list) => [...list, path]);
    else placePack(path, game.modpackTarget === "current");
  };
  const placePack = (path: string, here: boolean) => {
    setPacks((list) => list.filter((entry) => entry !== path));
    ipc
      .installModpack(game.id, path, here)
      .then(() =>
        toast.push(
          "info",
          here
            ? t("Installing the modpack in the current instance.")
            : t("Installing the modpack in a new instance."),
        ),
      )
      .catch((error: unknown) => toast.push("error", errorMessage(error)));
  };

  const run = useMutation({
    mutationFn: async (job: Job): Promise<InstallOutcome | { kind: "modpack" }> => {
      if (job.kind === "reinstall") return ipc.reinstallMod(job.mod.id);
      if (await isModpack(game, job.path)) return { kind: "modpack" };
      return ipc.installMod(game.id, job.path, job.modType ?? null);
    },
    onSuccess: (outcome, job) => {
      if (outcome.kind !== "modpack") handle(outcome, job.kind === "reinstall");
      else if (job.kind === "install") installPack(job.path);
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const runPackage = useMutation({
    mutationFn: (path: string) => ipc.installPackage(game.id, path),
    onSuccess: ({ installed, waiting, failed }) => {
      const count = installed.length;
      if (count > 0)
        toast.push(
          "success",
          count === 1
            ? t("Installed {count} mod from the package.", { count })
            : t("Installed {count} mods from the package.", { count }),
        );
      if (waiting > 0)
        toast.push(
          "info",
          waiting === 1
            ? t("{waiting} more mod needs your choices.", { waiting })
            : t("{waiting} more mods need your choices.", { waiting }),
        );
      if (failed.length > 0)
        toast.push(
          "warning",
          t("Could not install {list}{value}.", {
            list: failed.slice(0, 3).join(", "),
            value:
              failed.length > 3 ? ` ${t("and {value} more", { value: failed.length - 3 })}` : "",
          }),
        );
      invalidateGame(client, game.id, true);
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const complete = useMutation({
    mutationFn: ({ session, choices }: { session: string; choices: FomodChoice[] }) =>
      ipc.completeFomod(session, choices),
    onSuccess: (entry) => {
      setWizard(null);
      done(entry, reinstalling);
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const choose = useMutation({
    mutationFn: ({
      session,
      typeId,
      remember,
    }: {
      session: string;
      typeId: string;
      remember: boolean;
    }) => ipc.completeChoice(session, typeId, remember),
    onSuccess: (entry) => {
      setQuestion(null);
      done(entry, false);
    },
    onError: (error) => {
      setQuestion(null);
      toast.push("error", errorMessage(error));
    },
  });

  const cancelWizard = () => {
    if (wizard) void ipc.cancelFomod(wizard.session);
    setWizard(null);
  };
  const cancelQuestion = () => {
    if (question) void ipc.cancelChoice(question.session);
    setQuestion(null);
  };

  const installMany = async (paths: string[]) => {
    for (const path of paths.filter(isPackage)) {
      try {
        await runPackage.mutateAsync(path);
      } catch {
        // Reported by onError.
      }
    }
    paths = paths.filter((path) => !isPackage(path));
    for (const path of paths) {
      try {
        const outcome = await run.mutateAsync({ kind: "install", path });
        // One dialog at a time: the rest can be installed again afterwards.
        if (outcome.kind === "fomod" || outcome.kind === "chooseType") {
          if (paths.length > 1) toast.push("info", t("Finish this installer first."));
          return;
        }
      } catch {
        // Reported by onError; keep going with the next file.
      }
    }
  };

  // Files opened from the system with Modwake, as if picked with Install mod.
  const openedCount = useOpenedFiles(game.id);
  const free = idle && !run.isPending && !runPackage.isPending;
  useEffect(() => {
    if (!free || openedCount === 0) return;
    const timer = setTimeout(() => {
      const file = takeOpenedFile(game.id);
      if (!file) return;
      if (file.modpack) installPack(file.path);
      else run.mutate({ kind: "install", path: file.path, modType: file.modType });
    }, 0);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [free, openedCount, game.id]);

  return {
    install: (path: string) =>
      isPackage(path) ? runPackage.mutate(path) : run.mutate({ kind: "install", path }),
    installMany,
    reinstall: (mod: ModEntry) => run.mutate({ kind: "reinstall", mod }),
    /** Opens the file picker with archives and the game's own file types. */
    pickFiles: async () => {
      const picked = await open({
        title: t("Install a mod"),
        multiple: true,
        filters: installFilters(game),
      });
      const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
      if (paths.length > 0) void installMany(paths);
    },
    pickModpack: async () => {
      const picked = await open({
        title: t("Install a modpack"),
        filters: [{ name: t("Modrinth or CurseForge modpack"), extensions: ["mrpack", "zip"] }],
      });
      if (typeof picked === "string") installPack(picked);
    },
    pickFolder: async () => {
      const picked = await open({ directory: true, title: t("Install a mod from a folder") });
      if (typeof picked === "string") run.mutate({ kind: "install", path: picked });
    },
    isPending: run.isPending || runPackage.isPending || complete.isPending || choose.isPending,
    dialogs: (
      <>
        {wizard && (
          <FomodWizard
            key={wizard.session}
            wizard={wizard}
            busy={complete.isPending}
            onCancel={cancelWizard}
            onInstall={(choices) => complete.mutate({ session: wizard.session, choices })}
          />
        )}
        {packs[0] && (
          <ModpackDialog
            key={packs[0]}
            name={packs[0]}
            game={game}
            onCancel={() => setPacks((list) => list.slice(1))}
            onChoose={(here) => placePack(packs[0] ?? "", here)}
          />
        )}
        {question && (
          <ChooseTypeDialog
            key={question.session}
            question={question}
            busy={choose.isPending}
            onCancel={cancelQuestion}
            onChoose={(typeId, remember) =>
              choose.mutate({ session: question.session, typeId, remember })
            }
          />
        )}
      </>
    ),
  };
}

export type ModInstaller = ReturnType<typeof useModInstaller>;

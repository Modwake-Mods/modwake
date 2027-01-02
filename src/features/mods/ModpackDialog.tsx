import { Boxes, FolderInput } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, type ReactNode } from "react";

import type { GameSummary } from "@/bindings";
import { useGames } from "@/features/games/hooks";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { Button, Dialog, useToast } from "@/ui";

import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

/**
 * Where a modpack goes: a new instance made for it (its own mods, version
 * and loader), or the instance in use, next to the mods already there.
 */
export function ModpackDialog({
  name,
  game,
  onChoose,
  onCancel,
}: {
  /** File or project name of the pack. */
  name: string;
  game: GameSummary;
  onChoose: (here: boolean) => void;
  onCancel: () => void;
}) {
  const [here, setHere] = useState(false);
  const file = name.split(/[\\/]/).pop() ?? name;
  const current = game.instance?.name ?? t("the current instance");
  return (
    <Dialog
      open
      title={t("Install modpack")}
      onClose={onCancel}
      footer={
        <>
          <Button variant="ghost" onClick={onCancel}>
            {t("Cancel")}
          </Button>
          <Button onClick={() => onChoose(here)}>{t("Install")}</Button>
        </>
      }
    >
      <p className="truncate text-sm" title={file}>
        {file}
      </p>
      <div role="radiogroup" className="mt-4 space-y-2">
        <Choice
          checked={!here}
          onSelect={() => setHere(false)}
          icon={<Boxes className="size-5" />}
          title={t("New instance (recommended)")}
          hint={t("A separate folder with its own mods.")}
        />
        <Choice
          checked={here}
          onSelect={() => setHere(true)}
          icon={<FolderInput className="size-5" />}
          title={t("Into {current}", { current })}
          hint={t("Adds the pack's mods to this instance.")}
        />
      </div>
    </Dialog>
  );
}

function Choice({
  checked,
  onSelect,
  icon,
  title,
  hint,
}: {
  checked: boolean;
  onSelect: () => void;
  icon: ReactNode;
  title: string;
  hint: string;
}) {
  return (
    <button
      role="radio"
      aria-checked={checked}
      onClick={onSelect}
      className={cn(
        "flex w-full items-start gap-3 rounded-ui border px-3 py-3 text-left transition-colors",
        checked ? "border-accent/60 bg-accent/10" : "border-line hover:bg-white/5",
      )}
    >
      <span className={cn("mt-0.5 shrink-0", checked ? "text-accent-soft" : "text-muted")}>
        {icon}
      </span>
      <span className="min-w-0">
        <span className="block truncate text-sm font-medium">{title}</span>
        <span className="mt-0.5 block text-xs text-muted">{hint}</span>
      </span>
    </button>
  );
}

interface LinkedPack {
  gameId: string;
  projectId: string;
  title: string;
  /** The site, when it is not Modrinth. */
  provider?: string;
  /** The exact version the link names, if any. */
  versionId?: string | null;
}

/**
 * Asks where a modpack opened from a website's link goes, when the game's
 * settings say to ask. Mount once.
 */
export function ModpackLinkPrompt() {
  const toast = useToast();
  const { data: games = [] } = useGames();
  const [queue, setQueue] = useState<LinkedPack[]>([]);

  useEffect(() => {
    const stop = listen<LinkedPack>("modpack-target", ({ payload }) =>
      setQueue((list) => [...list, payload]),
    );
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  const pack = queue[0];
  const game = pack && games.find((entry) => entry.id === pack.gameId);
  if (!pack || !game) return null;

  const done = () => setQueue((list) => list.slice(1));
  return (
    <ModpackDialog
      key={`${pack.gameId}:${pack.projectId}`}
      name={pack.title}
      game={game}
      onCancel={done}
      onChoose={(here) => {
        done();
        ipc
          .catalogDownload(game.id, pack.provider ?? "modrinth", pack.projectId, pack.title, {
            loader: null,
            gameVersion: null,
            versionId: pack.versionId,
            here,
          })
          .then(() => toast.push("info", t("Downloading {title}.", { title: pack.title })))
          .catch((error: unknown) => toast.push("error", errorMessage(error)));
      }}
    />
  );
}

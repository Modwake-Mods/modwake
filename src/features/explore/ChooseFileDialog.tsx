import { listen } from "@tauri-apps/api/event";
import { useQuery } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useEffect, useState } from "react";

import type { CatalogVersion, GameSummary } from "@/bindings";
import { useGames } from "@/features/games/hooks";
import { errorMessage } from "@/features/mods/notify";
import { ipc } from "@/lib/ipc";
import { t } from "@/lib/i18n";
import { Button, Dialog, EmptyState, MenuItem, Select, Spinner, useToast } from "@/ui";

import { shortDate, titleCase } from "./shared";

interface Question {
  gameId: string;
  provider: string;
  projectId: string;
  title: string;
  loader: string | null;
  gameVersion: string | null;
  replace: number | null;
}

/**
 * Asks which file of a mod to install when none fits the instance, or its
 * loader or version is unknown. Mount once.
 */
export function ChooseFilePrompt() {
  const { data: games = [] } = useGames();
  const [queue, setQueue] = useState<Question[]>([]);

  useEffect(() => {
    const stop = listen<Question>("choose-file", ({ payload }) =>
      setQueue((list) => [...list, payload]),
    );
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  const question = queue[0];
  const game = question && games.find((entry) => entry.id === question.gameId);
  if (!question || !game) return null;
  return (
    <ChooseFileDialog
      key={`${question.provider}:${question.projectId}`}
      game={game}
      question={question}
      onClose={() => setQueue((list) => list.slice(1))}
    />
  );
}

const unique = (values: string[]) => [...new Set(values)];
/** Sites mix other labels ("Client", "Java 21") with the versions. */
const versionsOf = (file: CatalogVersion) =>
  file.gameVersions.filter((version) => /^\d/.test(version));

function ChooseFileDialog({
  game,
  question,
  onClose,
}: {
  game: GameSummary;
  question: Question;
  onClose: () => void;
}) {
  const toast = useToast();
  const { provider, projectId, title } = question;
  const [loader, setLoader] = useState<string | null>(null);
  const [version, setVersion] = useState<string | null>(null);
  const { data: files, error } = useQuery({
    queryKey: ["catalogVersions", game.id, provider, projectId, loader, version],
    queryFn: () => ipc.catalogVersions(game.id, provider, projectId, loader, version),
    placeholderData: (previous) => previous,
    retry: false,
  });
  // The choices of the filters come from the whole list, not from what the
  // filters leave.
  const { data: all = [] } = useQuery({
    queryKey: ["catalogVersions", game.id, provider, projectId, null, null],
    queryFn: () => ipc.catalogVersions(game.id, provider, projectId, null, null),
    retry: false,
  });
  const loaders = unique(all.flatMap((file) => file.loaders)).filter((name) =>
    game.loaders.includes(name),
  );
  const versions = unique(all.flatMap(versionsOf)).sort((a, b) =>
    b.localeCompare(a, undefined, { numeric: true }),
  );

  const install = (file: CatalogVersion) => {
    onClose();
    const picked = loader ?? file.loaders.find((name) => game.loaders.includes(name)) ?? null;
    ipc
      .catalogDownload(game.id, provider, projectId, title, {
        loader: picked,
        gameVersion: version,
        versionId: file.id,
        replace: question.replace,
      })
      .then((id) => id !== null && toast.push("info", t("Downloading {title}.", { title })))
      .catch((reason: unknown) => toast.push("error", errorMessage(reason)));
  };

  const target = [question.loader && titleCase(question.loader), question.gameVersion]
    .filter(Boolean)
    .join(" ");
  const known = question.loader !== null && question.gameVersion !== null;

  return (
    <Dialog
      open
      size="lg"
      title={title}
      onClose={onClose}
      footer={
        <Button variant="ghost" onClick={onClose}>
          {t("Cancel")}
        </Button>
      }
    >
      <p className="text-sm text-muted">
        {known
          ? t("There is no file for {target}. Pick another one.", { target })
          : t("Pick the file for your game.")}
      </p>
      <div className="mt-4 flex gap-2">
        {loaders.length > 0 && (
          <div className="w-44">
            <Select value={loader ? titleCase(loader) : t("Any loader")} className="min-w-0">
              <MenuItem active={loader === null} onSelect={() => setLoader(null)}>
                {t("Any loader")}
              </MenuItem>
              {loaders.map((name) => (
                <MenuItem key={name} active={name === loader} onSelect={() => setLoader(name)}>
                  {titleCase(name)}
                </MenuItem>
              ))}
            </Select>
          </div>
        )}
        {versions.length > 0 && (
          <div className="w-44">
            <Select value={version ?? t("Any version")} className="min-w-0">
              <MenuItem active={version === null} onSelect={() => setVersion(null)}>
                {t("Any version")}
              </MenuItem>
              {versions.map((name) => (
                <MenuItem key={name} active={name === version} onSelect={() => setVersion(name)}>
                  {name}
                </MenuItem>
              ))}
            </Select>
          </div>
        )}
      </div>
      {error ? (
        <EmptyState title={t("Could not load the versions")} hint={errorMessage(error)} />
      ) : !files ? (
        <Spinner />
      ) : files.length === 0 ? (
        <EmptyState title={t("No versions match the filters")} />
      ) : (
        <ul className="mt-4 space-y-1.5">
          {files.map((file) => (
            <li
              key={file.id}
              className="flex items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2"
            >
              <div className="min-w-0 grow">
                <p className="truncate text-sm font-medium">{file.name || file.versionNumber}</p>
                <p className="truncate text-xs text-muted">
                  {[...file.loaders.map(titleCase), ...versionsOf(file)].join(" · ")}
                </p>
              </div>
              <span className="hidden shrink-0 text-xs text-muted sm:block">
                {shortDate(file.published)}
              </span>
              <Button
                variant="secondary"
                className="h-8 shrink-0 px-3 text-xs"
                onClick={() => install(file)}
              >
                <Download className="size-3.5" />
                {t("Install")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

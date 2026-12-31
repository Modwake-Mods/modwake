import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

import type { DeployReport, ExistingFile, GameId } from "@/bindings";
import { useGames } from "@/features/games/hooks";
import { useUpdateSettings } from "@/features/settings/hooks";
import { ipc } from "@/lib/ipc";
import { Button, Checkbox, Dialog, useToast } from "@/ui";

import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

interface Finished {
  gameId: GameId;
  report: DeployReport | null;
}

interface Question {
  gameId: GameId;
  files: ExistingFile[];
}

const count = (total: number) =>
  total === 1 ? t("{total} file", { total }) : t("{total} files", { total });

/**
 * Asks what to do with files that were already in the game folder where a
 * mod goes, when Settings says to ask. Mount once.
 */
export function ExistingFilesPrompt() {
  const { data: games = [] } = useGames();
  const [questions, setQuestions] = useState<Question[]>([]);

  useEffect(() => {
    // The newest deployment of a game replaces what it asked before.
    const stop = listen<Finished>("deploy-finished", ({ payload: { gameId, report } }) => {
      if (!report) return;
      setQuestions((list) => [
        ...list.filter((entry) => entry.gameId !== gameId),
        ...(report.existing.length > 0 ? [{ gameId, files: report.existing }] : []),
      ]);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  const question = questions[0];
  if (!question) return null;
  return (
    <ExistingFilesDialog
      key={`${question.gameId}:${question.files.map((file) => file.path).join("|")}`}
      question={question}
      game={games.find((entry) => entry.id === question.gameId)?.name ?? t("the game")}
      onDone={() => setQuestions((list) => list.filter((entry) => entry !== question))}
    />
  );
}

function ExistingFilesDialog({
  question,
  game,
  onDone,
}: {
  question: Question;
  game: string;
  onDone: () => void;
}) {
  const toast = useToast();
  const update = useUpdateSettings();
  const [adopt, setAdopt] = useState(true);
  const [always, setAlways] = useState(false);

  const same = question.files.filter((file) => file.same).map((file) => file.path);
  const other = question.files.filter((file) => !file.same).map((file) => file.path);

  const answer = (replace: boolean) => {
    onDone();
    if (always) update.mutate({ existingFiles: replace ? "overwrite" : "ignore" });
    const adopted = replace && adopt ? same : [];
    const rest = adopted.length > 0 ? other : [...same, ...other];
    ipc
      .resolveExisting(question.gameId, {
        adopt: adopted,
        overwrite: replace ? rest : [],
        ignore: replace ? [] : rest,
      })
      .catch((error: unknown) => toast.push("error", errorMessage(error)));
  };

  return (
    <Dialog
      open
      size="md"
      title={t("Files already in the game folder")}
      onClose={() => answer(false)}
      footer={
        <>
          <Button variant="ghost" onClick={() => answer(false)}>
            {t("Keep")}
          </Button>
          <Button onClick={() => answer(true)}>{t("Replace")}</Button>
        </>
      }
    >
      <p className="text-sm text-fg/85">
        {question.files.length === 1
          ? t(
              "Mods for {game} would replace {value}. Replaced files come back when the mod is turned off.",
              { game, value: count(question.files.length) },
            )
          : t(
              "Mods for {game} would replace {value}. Replaced files come back when the mod is turned off.",
              { game, value: count(question.files.length) },
            )}
      </p>
      <ul className="mt-4 max-h-52 space-y-0.5 overflow-y-auto rounded-ui bg-black/20 p-2">
        {question.files.map((file) => (
          <li key={file.path} className="flex min-w-0 items-center gap-2 px-1.5 py-0.5 text-xs">
            <span className="min-w-0 grow truncate font-mono text-fg/80" title={file.path}>
              {file.path}
            </span>
            {file.same && <span className="shrink-0 text-muted">{t("identical")}</span>}
          </li>
        ))}
      </ul>
      <div className="mt-4 space-y-3">
        {same.length > 0 && (
          <Checkbox
            checked={adopt}
            onChange={setAdopt}
            label={
              other.length === 0
                ? t("They are identical to the mod's")
                : same.length === 1
                  ? t("One is identical to the mod's")
                  : t("{value} are identical to the mod's", { value: count(same.length) })
            }
            hint={t(
              "Probably left from an earlier install. Replace them so Modwake tracks them again.",
            )}
          />
        )}
        <Checkbox
          checked={always}
          onChange={setAlways}
          label={t("Always do this")}
          hint={t("You can change it in Settings.")}
        />
      </div>
    </Dialog>
  );
}

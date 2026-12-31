import { useQuery } from "@tanstack/react-query";

import type { GameSummary } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { currentLanguage, t } from "@/lib/i18n";
import { ipc } from "@/lib/ipc";
import { Dialog, EmptyState, Markdown, Spinner } from "@/ui";

/** The modding guide of the game's plugin. Its first heading is the title. */
export function HelpDialog({ game, onClose }: { game: GameSummary; onClose: () => void }) {
  const language = currentLanguage();
  const { data, error } = useQuery({
    queryKey: ["gameHelp", game.id, language],
    queryFn: () => ipc.gameHelp(game.id, language),
  });
  const [, title, body] = /^\s*#\s+(.+?)\s*(?:\r?\n([\s\S]*))?$/.exec(data ?? "") ?? [];
  return (
    <Dialog open size="xl" title={title ?? game.name} onClose={onClose}>
      <div className="min-h-[40vh] pb-4">
        {error ? (
          <EmptyState title={t("Could not open the help")} hint={errorMessage(error)} />
        ) : data === undefined ? (
          <Spinner />
        ) : (
          <Markdown>{title ? (body ?? "") : (data ?? "")}</Markdown>
        )}
      </div>
    </Dialog>
  );
}

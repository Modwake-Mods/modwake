import { AlertTriangle, Gamepad2 } from "lucide-react";
import { Link } from "react-router-dom";

import type { GameSummary, ViewMode } from "@/bindings";
import { cn } from "@/lib/cn";
import { mediaUrl } from "@/lib/media";

import { UnofficialBadge } from "./UnofficialBadge";
import { useGameMenu } from "./useGameMenu";
import { t } from "@/lib/i18n";

interface GameCardProps {
  game: GameSummary;
  layout: ViewMode;
}

export function GameCard({ game, layout }: GameCardProps) {
  const ready = game.status.kind === "ready";
  const onContextMenu = useGameMenu(game);

  if (layout === "list") {
    return (
      <Link
        to={`/game/${game.id}`}
        onContextMenu={onContextMenu}
        className="thm-game-row flex items-center gap-3 rounded-xl px-3 py-2.5 transition-colors hover:bg-white/[0.05]"
      >
        <span className="flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-white/[0.05]">
          {game.media.icon ? (
            <img
              className="size-7 object-contain"
              src={mediaUrl(game.media.icon)}
              alt=""
              loading="lazy"
            />
          ) : (
            <Gamepad2 className="size-5 text-muted" />
          )}
        </span>
        <span className="min-w-0 truncate text-sm font-medium">{game.name}</span>
        {game.unofficial && <UnofficialBadge size="sm" />}
        {!ready && (
          <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs text-warning">
            <AlertTriangle className="size-3.5" />
            {t("Needs setup")}
          </span>
        )}
      </Link>
    );
  }

  return (
    <Link
      to={`/game/${game.id}`}
      onContextMenu={onContextMenu}
      className="thm-game-grid group relative block aspect-[2/3] overflow-hidden rounded-xl bg-white/[0.03] transition duration-300 hover:-translate-y-1 hover:shadow-[0_20px_40px_-12px_rgb(0_0_0/0.8)]"
    >
      <div className="thm-game-preview size-full">
        {game.media.library ? (
          <img
            className={cn(
              "size-full object-cover transition duration-500 group-hover:scale-[1.04]",
              !ready && "opacity-50 saturate-50",
            )}
            src={mediaUrl(game.media.library)}
            alt={game.name}
            loading="lazy"
          />
        ) : (
          <div className="flex size-full flex-col items-center justify-center gap-3 bg-gradient-to-b from-white/[0.06] to-transparent p-4 text-center">
            <Gamepad2 className="size-8 text-muted/60" />
            <span className="line-clamp-3 text-sm font-semibold">{game.name}</span>
          </div>
        )}
      </div>

      {game.unofficial && (
        <div className="absolute inset-x-0 top-0 flex justify-end p-2">
          <UnofficialBadge size="sm" />
        </div>
      )}

      <div
        className={cn(
          "thm-game-caption absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/90 via-black/50 to-transparent px-3 pb-3 pt-12 transition-opacity duration-200",
          ready ? "opacity-0 group-hover:opacity-100" : "opacity-100",
        )}
      >
        <p className="truncate text-sm font-semibold">{game.name}</p>
        {!ready && (
          <p className="mt-0.5 flex items-center gap-1.5 text-xs font-medium text-warning">
            <AlertTriangle className="size-3.5 shrink-0" />
            {t("Needs setup")}
          </p>
        )}
      </div>
    </Link>
  );
}

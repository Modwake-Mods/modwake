import {
  ChevronDown,
  Download,
  FlaskConical,
  Gamepad2,
  Heart,
  Layers,
  Settings,
} from "lucide-react";
import { useState, type MouseEvent, type ReactNode } from "react";
import { NavLink } from "react-router-dom";

import type { GameSummary } from "@/bindings";
import { useFavorites, useGames } from "@/features/games/hooks";
import { cn } from "@/lib/cn";
import { useGameMenu } from "@/features/games/useGameMenu";
import { useSettings } from "@/features/settings/hooks";
import { useDownloads, useShownDeployQueue, downloadFinished } from "@/lib/events";
import { mediaUrl } from "@/lib/media";
import { t } from "@/lib/i18n";

export function Sidebar() {
  return (
    <nav className="thm-panel flex min-h-0 w-[var(--mw-sidebar-width)] shrink-0 flex-col justify-between overflow-y-auto bg-sidebar px-3 pb-4 pt-2">
      <div className="space-y-0.5">
        <SidebarLink to="/" end icon={<Gamepad2 className="size-[18px]" />}>
          {t("Games")}
        </SidebarLink>
        <Favorites />
      </div>
      <BottomLinks />
    </nav>
  );
}

function BottomLinks() {
  const queue = useShownDeployQueue();
  const { data: settings } = useSettings();
  const { data: downloads = [] } = useDownloads();
  const active = downloads.filter((item) => !downloadFinished(item.state)).length;
  return (
    <div className="space-y-0.5">
      {queue.length > 0 && (
        <SidebarLink to="/queue" icon={<Layers className="size-[18px]" />} badge={queue.length}>
          {t("Queue")}
        </SidebarLink>
      )}
      <SidebarLink to="/downloads" icon={<Download className="size-[18px]" />} badge={active}>
        {t("Downloads")}
      </SidebarLink>
      {settings?.developerMode && (
        <SidebarLink to="/developer" icon={<FlaskConical className="size-[18px]" />}>
          {t("Developer")}
        </SidebarLink>
      )}
      <SidebarLink to="/settings" icon={<Settings className="size-[18px]" />}>
        {t("Settings")}
      </SidebarLink>
    </div>
  );
}

interface SidebarLinkProps {
  to: string;
  end?: boolean;
  icon: ReactNode;
  /** A small count after the label. Hidden when zero. */
  badge?: number;
  className?: string;
  onContextMenu?: (event: MouseEvent) => void;
  children: ReactNode;
}

function SidebarLink({
  to,
  end,
  icon,
  badge,
  className,
  onContextMenu,
  children,
}: SidebarLinkProps) {
  return (
    <NavLink
      to={to}
      end={end}
      onContextMenu={onContextMenu}
      className={({ isActive }) =>
        cn(
          "thm-panel-btn relative flex items-center gap-3 rounded-lg px-3 py-2 text-[13px] font-medium transition-colors",
          isActive
            ? "thm-panel-btn-active bg-white/[0.07] text-fg"
            : "text-muted hover:bg-white/[0.04] hover:text-fg",
          className,
        )
      }
    >
      {({ isActive }) => (
        <>
          {isActive && (
            <span className="thm-panel-mark absolute inset-y-2 left-0 w-[3px] rounded-full bg-gradient-to-b from-[var(--mw-play-from)] to-[var(--mw-play-to)]" />
          )}
          {icon}
          <span className="truncate">{children}</span>
          {!!badge && (
            <span className="ml-auto rounded-full bg-accent/20 px-1.5 py-px text-[10px] font-semibold tabular-nums text-accent-soft">
              {badge}
            </span>
          )}
        </>
      )}
    </NavLink>
  );
}

function Favorites() {
  const [open, setOpen] = useState(true);
  const { favorites } = useFavorites();
  const { data: games } = useGames();
  const favoriteGames = games?.filter((game) => favorites.includes(game.id)) ?? [];

  if (favoriteGames.length === 0) return null;

  return (
    <div className="pt-3">
      <button
        onClick={() => setOpen(!open)}
        className="thm-panel-btn-favorite flex w-full items-center gap-2 px-3 pb-1.5 text-[10px] font-semibold uppercase tracking-[0.16em] text-muted/80 hover:text-fg"
      >
        <Heart className="size-3" />
        {t("Favorites")}
        <span className="opacity-60">{favoriteGames.length}</span>
        <ChevronDown
          className={cn("ml-auto size-3.5 transition-transform", !open && "-rotate-90")}
        />
      </button>
      {open && favoriteGames.map((game) => <FavoriteLink key={game.id} game={game} />)}
    </div>
  );
}

function FavoriteLink({ game }: { game: GameSummary }) {
  const onContextMenu = useGameMenu(game);
  return (
    <SidebarLink
      to={`/game/${game.id}`}
      className="py-2"
      onContextMenu={onContextMenu}
      icon={
        game.media.icon ? (
          <img className="size-[18px]" src={mediaUrl(game.media.icon)} alt="" loading="lazy" />
        ) : (
          <Gamepad2 className="size-[18px]" />
        )
      }
    >
      {game.name}
    </SidebarLink>
  );
}

import {
  FolderOpen,
  Heart,
  HeartOff,
  Image,
  Info,
  Play,
  Settings2,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import type { MouseEvent } from "react";
import { useNavigate } from "react-router-dom";

import type { GameSummary } from "@/bindings";
import { ipc } from "@/lib/ipc";
import { useContextMenu, useToast, type ContextMenuEntry } from "@/ui";

import { useFavorites, useLaunchGame } from "./hooks";
import { t } from "@/lib/i18n";

const icon = (Icon: LucideIcon) => <Icon />;

/** The Games tab of Settings, opened on one game. */
export const manageGamePath = (id: string) => `/settings/games/${encodeURIComponent(id)}`;

/** Right-click menu shared by every place a game is shown. */
export function useGameMenu(game: GameSummary) {
  const show = useContextMenu();
  const navigate = useNavigate();
  const toast = useToast();
  const launch = useLaunchGame(game);
  const { isFavorite, toggle } = useFavorites();
  const favorite = isFavorite(game.id);
  const ready = game.status.kind === "ready";
  const soon = () => toast.push("info", t("Not available yet."));

  const entries: ContextMenuEntry[] = [
    { label: t("Play"), icon: icon(Play), disabled: !ready, onSelect: () => launch.mutate(null) },
    {
      label: favorite ? t("Remove from favorites") : t("Add to favorites"),
      icon: icon(favorite ? HeartOff : Heart),
      onSelect: () => toggle(game.id),
    },
    { type: "separator" },
    {
      label: t("Browse game files"),
      icon: icon(FolderOpen),
      disabled: !game.installPath,
      onSelect: () => void ipc.openFolder(game.id, "game"),
    },
    {
      label: t("Open mods library"),
      icon: icon(FolderOpen),
      onSelect: () => void ipc.openFolder(game.id, "mods"),
    },
    { type: "separator" },
    { label: t("Set custom artwork"), icon: icon(Image), onSelect: soon },
    {
      label: t("Manage game"),
      icon: icon(Settings2),
      onSelect: () => navigate(manageGamePath(game.id)),
    },
    { label: t("Properties"), icon: icon(Info), onSelect: soon },
    { type: "separator" },
    { label: t("Remove from Modwake"), icon: icon(Trash2), danger: true, onSelect: soon },
  ];

  return (event: MouseEvent) => show(event, entries);
}

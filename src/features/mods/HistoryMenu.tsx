import { History, Undo2 } from "lucide-react";
import { useEffect, useRef } from "react";

import type { GameId } from "@/bindings";
import { MenuItem, MenuLabel, MenuSeparator, MenuSub } from "@/ui";

import { useRestore, useRestorePoints } from "./hooks";
import { t, translateMessage } from "@/lib/i18n";

const VISIBLE_POINTS = 15;

function ago(seconds: number): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - seconds);
  if (diff < 60) return t("just now");
  if (diff < 3600) return t("{value} min ago", { value: Math.floor(diff / 60) });
  if (diff < 86_400) return t("{value} h ago", { value: Math.floor(diff / 3600) });
  return new Date(seconds * 1000).toLocaleDateString();
}

/**
 * Ctrl+Z undoes the latest change of the game. Every change to mods, order or
 * plugins saves a restore point first; undoing walks back and drops points,
 * so undoing never adds to the history.
 */
export function useUndoShortcut(game: GameId, locked: boolean) {
  const { data: points = [] } = useRestorePoints(game);
  const restore = useRestore(game);
  const latest = points[0];
  const undoLatest = useRef<() => void>(() => {});

  useEffect(() => {
    undoLatest.current = () => {
      if (latest && !restore.isPending && !locked) restore.mutate(latest.id);
    };
  });

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest("input, textarea, [role=dialog]")) return;
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "z") {
        event.preventDefault();
        undoLatest.current();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

/** Undo and the list of restore points, for the game's More menu. */
export function HistoryMenuItems({ game, locked }: { game: GameId; locked: boolean }) {
  const { data: points = [] } = useRestorePoints(game);
  const restore = useRestore(game);
  const latest = points[0];
  const busy = restore.isPending || locked;

  return (
    <>
      <MenuItem
        icon={<Undo2 className="size-4" />}
        disabled={!latest || busy}
        onSelect={() => latest && restore.mutate(latest.id)}
      >
        <span className="grow truncate">
          {latest ? t("Undo last action") : t("Nothing to undo")}
        </span>
        <span className="pl-4 text-xs text-muted">Ctrl+Z</span>
      </MenuItem>
      <MenuSub
        icon={<History className="size-4" />}
        label={t("History")}
        disabled={points.length === 0 || busy}
      >
        <MenuLabel>{t("Go back to before…")}</MenuLabel>
        {points.slice(0, VISIBLE_POINTS).map((point) => (
          <MenuItem key={point.id} onSelect={() => restore.mutate(point.id)}>
            <span className="min-w-0 grow truncate">
              {translateMessage(point.label.replace(/^Before /, ""))}
            </span>
            <span className="w-24 shrink-0 pl-4 text-right text-xs tabular-nums text-muted">
              {ago(point.createdAt)}
            </span>
          </MenuItem>
        ))}
        {points.length > VISIBLE_POINTS && (
          <>
            <MenuSeparator />
            <p className="px-2.5 py-1 text-xs text-muted">
              {points.length - VISIBLE_POINTS} {t("older points kept")}
            </p>
          </>
        )}
      </MenuSub>
    </>
  );
}

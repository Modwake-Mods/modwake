import { useSyncExternalStore } from "react";

import type { GameId } from "@/bindings";
import type { OpenedFile } from "@/lib/ipc";

/** Files opened from the system that wait for their game's page. */
let queue: OpenedFile[] = [];
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

function change(next: OpenedFile[]) {
  queue = next;
  for (const listener of listeners) listener();
}

export function addOpenedFiles(files: OpenedFile[]) {
  change([...queue, ...files]);
}

/** Takes the next file of a game out of the queue. */
export function takeOpenedFile(game: GameId): OpenedFile | undefined {
  const file = queue.find((entry) => entry.gameId === game);
  if (file) change(queue.filter((entry) => entry !== file));
  return file;
}

/** How many opened files wait for a game. */
export function useOpenedFiles(game: GameId): number {
  return useSyncExternalStore(subscribe, () => queue.filter((entry) => entry.gameId === game).length);
}

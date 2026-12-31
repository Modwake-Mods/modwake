import { useMutation, useQueryClient } from "@tanstack/react-query";
import { File, Folder } from "lucide-react";
import { useState } from "react";

import type { ExternalMod, GameSummary } from "@/bindings";
import { formatBytes } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { BrandIcon, Button, Checkbox, Dialog, useToast } from "@/ui";

import { invalidateGame } from "./hooks";
import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

/**
 * Mods found in the game's mods folder that Modwake does not manage, for
 * example ones installed by hand before Modwake. Importing moves them into
 * the library and deploys them back, so the game sees no difference.
 */
export function ScanDialog({
  game,
  found,
  onClose,
}: {
  game: GameSummary;
  found: ExternalMod[];
  onClose: () => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [picked, setPicked] = useState<ReadonlySet<string>>(
    () => new Set(found.map((mod) => mod.name)),
  );
  const importing = useMutation({
    mutationFn: () => ipc.importMods(game.id, [...picked]),
    onSuccess: (count) => {
      toast.push("success", count === 1 ? t("Added 1 mod.") : t("Added {count} mods.", { count }));
      invalidateGame(client, game.id, true);
      onClose();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const toggle = (name: string) => {
    const next = new Set(picked);
    if (!next.delete(name)) next.add(name);
    setPicked(next);
  };
  const all = picked.size === found.length;

  return (
    <Dialog
      open
      size="md"
      title={t("Mods found in {name}", { name: game.name })}
      onClose={onClose}
      footer={
        <>
          <Button
            variant="ghost"
            className="mr-auto"
            onClick={() => setPicked(all ? new Set() : new Set(found.map((mod) => mod.name)))}
          >
            {all ? t("Select none") : t("Select all")}
          </Button>
          <Button variant="ghost" onClick={onClose} disabled={importing.isPending}>
            {t("Not now")}
          </Button>
          <Button
            disabled={picked.size === 0 || importing.isPending}
            onClick={() => importing.mutate()}
          >
            {importing.isPending ? t("Adding") : t("Add {size} to Modwake", { size: picked.size })}
          </Button>
        </>
      }
    >
      <p className="text-sm text-muted">
        {t("These mods were already in the game. Do you want to manage them with Modwake?")}
      </p>
      <ul className="mt-4 space-y-1">
        {found.map((mod) => (
          <li key={mod.name}>
            <div
              role="presentation"
              onClick={() => toggle(mod.name)}
              className="flex cursor-pointer items-center gap-3 rounded-ui border border-line bg-white/[0.03] px-3 py-2 text-sm transition-colors hover:bg-white/[0.06]"
            >
              <Checkbox
                checked={picked.has(mod.name)}
                onChange={() => toggle(mod.name)}
                ariaLabel={mod.title ?? mod.name}
              />
              {mod.icon ? (
                <img src={mod.icon} alt="" className="size-8 shrink-0 rounded-md object-cover" />
              ) : mod.dir ? (
                <Folder className="size-4 shrink-0 text-muted" />
              ) : (
                <File className="size-4 shrink-0 text-muted" />
              )}
              <span className="min-w-0 grow">
                <span className="block truncate">{mod.title ?? mod.name}</span>
                {(mod.author ?? (mod.title && mod.title !== mod.name)) && (
                  <span className="block truncate text-xs text-muted">
                    {mod.author ? t("by {author}", { author: mod.author }) : mod.name}
                  </span>
                )}
              </span>
              {mod.workshop && <BrandIcon brand="steam" className="size-4 shrink-0" />}
              {mod.version && <span className="shrink-0 text-xs text-muted">{mod.version}</span>}
              <span className="w-16 shrink-0 text-right text-xs tabular-nums text-muted">
                {formatBytes(mod.sizeBytes)}
              </span>
            </div>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

import { useMutation } from "@tanstack/react-query";
import { save } from "@tauri-apps/plugin-dialog";
import { PackageOpen } from "lucide-react";
import { useMemo, useState } from "react";

import type { GameSummary, ModEntry } from "@/bindings";
import { ipc } from "@/lib/ipc";
import { Button, Checkbox, Dialog, SearchInput, useToast } from "@/ui";

import { errorMessage } from "./notify";
import { PACKAGE_EXTENSION } from "./useModInstaller";
import { t } from "@/lib/i18n";

/** Asks where to save and writes the mods into a Modwake package. */
export function useExportPackage(game: GameSummary) {
  const toast = useToast();
  return useMutation({
    mutationFn: async (ids: number[]) => {
      const dest = await save({
        title: t("Export mods as package"),
        defaultPath: `${game.name.replace(/[<>:"/\\|?*]/g, "")} mods.${PACKAGE_EXTENSION}`,
        filters: [{ name: t("Modwake Package"), extensions: [PACKAGE_EXTENSION] }],
      });
      if (!dest) return null;
      return { dest, count: await ipc.exportPackage(game.id, ids, dest) };
    },
    onSuccess: (result) => {
      if (!result) return;
      const { count, dest } = result;
      toast.push(
        "success",
        count === 1
          ? t("Exported {count} mod to {dest}.", { count, dest })
          : t("Exported {count} mods to {dest}.", { count, dest }),
      );
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
}

/** Picks the mods that go into a package. */
export function ExportDialog({
  game,
  mods,
  onClose,
}: {
  game: GameSummary;
  mods: ModEntry[];
  onClose: () => void;
}) {
  const run = useExportPackage(game);
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<ReadonlySet<number>>(
    () => new Set(mods.filter((mod) => mod.enabled).map((mod) => mod.id)),
  );
  const sorted = useMemo(() => [...mods].sort((a, b) => a.name.localeCompare(b.name)), [mods]);
  const term = query.trim().toLowerCase();
  const shown = sorted.filter((mod) => !term || mod.name.toLowerCase().includes(term));

  // All and None act on what the search shows.
  const setShown = (on: boolean) => {
    const next = new Set(picked);
    for (const mod of shown) {
      if (on) next.add(mod.id);
      else next.delete(mod.id);
    }
    setPicked(next);
  };
  const toggle = (id: number, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(id);
    else next.delete(id);
    setPicked(next);
  };

  return (
    <Dialog
      open
      size="md"
      title={t("Export mods as package")}
      onClose={onClose}
      bodyClassName="flex min-h-0 grow flex-col px-6 py-4"
      footer={
        <>
          <span className="grow text-xs tabular-nums text-muted">
            {t("{size} of {count} selected", { size: picked.size, count: mods.length })}
          </span>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button
            disabled={picked.size === 0 || run.isPending}
            onClick={() => run.mutate([...picked], { onSuccess: (result) => result && onClose() })}
          >
            <PackageOpen className="size-4" />
            {run.isPending ? t("Exporting") : t("Export")}
          </Button>
        </>
      }
    >
      <p className="text-sm text-muted">
        {t("One .{PACKAGE_EXTENSION} file with the mods you pick.", { PACKAGE_EXTENSION })}
      </p>
      <div className="mt-3 flex items-center gap-2">
        <SearchInput
          className="min-w-0 grow"
          placeholder={t("Search mods")}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <Button variant="secondary" onClick={() => setShown(true)}>
          {t("All")}
        </Button>
        <Button variant="secondary" onClick={() => setShown(false)}>
          {t("None")}
        </Button>
      </div>
      <ul className="mt-3 min-h-0 grow space-y-0.5 overflow-y-auto rounded-ui bg-black/20 p-2">
        {shown.length === 0 && (
          <li className="py-6 text-center text-sm text-muted">{t("No mods match your search.")}</li>
        )}
        {shown.map((mod) => (
          <li key={mod.id}>
            <Checkbox
              className="w-full px-2 py-1.5 hover:bg-white/5"
              checked={picked.has(mod.id)}
              onChange={(on) => toggle(mod.id, on)}
              label={<span className="block truncate">{mod.name}</span>}
            />
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

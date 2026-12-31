import { AlertTriangle, Wrench } from "lucide-react";
import { useMemo, useState } from "react";

import type { GameSummary, ModEntry } from "@/bindings";
import { titleCase } from "@/features/explore/shared";
import { LoaderDialog } from "@/features/games/LoaderDialog";
import { Button } from "@/ui";
import { t } from "@/lib/i18n";

/**
 * Says so when the instance in use runs no mod loader while its enabled
 * mods need one, and installs the loader most of them are made for.
 */
export function MissingLoaderBanner({ game, mods }: { game: GameSummary; mods: ModEntry[] }) {
  const [open, setOpen] = useState(false);
  const instance = game.instance;
  const needed = useMemo(() => {
    const counts = new Map<string, number>();
    for (const mod of mods) {
      const loader = mod.label?.id;
      if (mod.enabled && loader && game.loaders.includes(loader))
        counts.set(loader, (counts.get(loader) ?? 0) + 1);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
  }, [mods, game.loaders]);

  if (!game.hasLoaders || !instance || instance.loader || !instance.exists || !needed) return null;
  return (
    <>
      <div className="mb-4 flex items-center gap-3 rounded-ui border border-warning/30 bg-warning/10 px-3 py-2">
        <AlertTriangle className="size-4 shrink-0 text-warning" />
        <p className="min-w-0 grow text-sm">
          <span className="font-medium">{instance.name}</span>{" "}
          {t("has no mod loader. Most of its mods need {value}.", { value: titleCase(needed) })}
        </p>
        <Button className="h-8 shrink-0 px-3 text-xs" onClick={() => setOpen(true)}>
          <Wrench className="size-3.5" />
          {t("Install {value}", { value: titleCase(needed) })}
        </Button>
      </div>
      {open && (
        <LoaderDialog
          game={game}
          target={{
            kind: "instance",
            id: instance.id,
            name: instance.name,
            version: instance.version,
          }}
          suggested={needed}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

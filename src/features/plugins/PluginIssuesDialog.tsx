import { AlertTriangle, Check } from "lucide-react";

import type { PluginFile } from "@/bindings";
import { t } from "@/lib/i18n";
import { Button, Dialog } from "@/ui";

/** A master that plugins the game loads need and do not have. */
export interface MissingMaster {
  name: string;
  /** Plugins that need it. */
  neededBy: PluginFile[];
  /** It is in the list, but turned off. */
  inactive: PluginFile | null;
}

/** The missing masters of the loaded plugins, each one once. */
export function missingMasters(
  plugins: readonly PluginFile[],
  loaded: ReadonlySet<string>,
): MissingMaster[] {
  const known = new Map(plugins.map((plugin) => [plugin.name.toLowerCase(), plugin]));
  const found = new Map<string, MissingMaster>();
  for (const plugin of plugins) {
    if (!loaded.has(plugin.name.toLowerCase())) continue;
    for (const master of plugin.masters) {
      const key = master.toLowerCase();
      if (loaded.has(key)) continue;
      const entry = found.get(key) ?? {
        name: master,
        neededBy: [],
        inactive: known.get(key) ?? null,
      };
      entry.neededBy.push(plugin);
      found.set(key, entry);
    }
  }
  return [...found.values()];
}

/** Everything wrong with the plugins, in full, with what can be done about it. */
export function PluginIssuesDialog({
  missing,
  editable,
  onActivate,
  onClose,
}: {
  missing: MissingMaster[];
  editable: boolean;
  onActivate: (names: string[]) => void;
  onClose: () => void;
}) {
  const inactive = missing.flatMap((master) => (master.inactive ? [master.inactive.name] : []));
  return (
    <Dialog
      open
      size="md"
      title={t("Plugin errors")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Close")}
          </Button>
          {inactive.length > 1 && (
            <Button disabled={!editable} onClick={() => onActivate(inactive)}>
              <Check className="size-4" />
              {t("Activate all")}
            </Button>
          )}
        </>
      }
    >
      <p className="mb-3 text-xs text-muted">
        {t("A plugin needs its masters active. Without them the game may close when it starts.")}
      </p>
      <ul className="space-y-2">
        {missing.map((master) => (
          <li
            key={master.name}
            className="rounded-ui border border-danger/30 bg-danger/10 px-3 py-2.5"
          >
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-danger" />
              <div className="min-w-0 grow">
                <p className="break-words text-sm font-medium">{master.name}</p>
                <p className="mt-0.5 break-words text-xs text-muted">
                  {!master.inactive
                    ? t("It is not installed. Install the mod that contains it.")
                    : master.inactive.provider
                      ? t("Installed with {name}, but not active.", {
                          name: master.inactive.provider,
                        })
                      : t("Installed, but not active.")}
                </p>
              </div>
              {master.inactive && (
                <Button
                  variant="secondary"
                  className="h-8 shrink-0 px-3 text-xs"
                  disabled={!editable}
                  onClick={() => onActivate([master.inactive?.name ?? master.name])}
                >
                  {t("Activate")}
                </Button>
              )}
            </div>
            <p className="mt-2.5 pl-7 text-xs font-medium text-muted">{t("Needed by")}</p>
            <ul className="mt-1 space-y-0.5 pl-7 text-xs">
              {master.neededBy.map((plugin) => (
                <li key={plugin.name} className="break-words">
                  {plugin.name}
                  {plugin.provider && <span className="text-muted"> · {plugin.provider}</span>}
                </li>
              ))}
            </ul>
          </li>
        ))}
        {missing.length === 0 && (
          <li className="py-6 text-center text-sm text-muted">{t("Nothing is missing.")}</li>
        )}
      </ul>
      {inactive.length > 0 && (
        <p className="mt-3 text-xs text-muted">
          {t("Save the plugin order afterwards to apply the change.")}
        </p>
      )}
    </Dialog>
  );
}

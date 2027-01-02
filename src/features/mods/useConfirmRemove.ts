import type { ModEntry } from "@/bindings";
import { useSettings } from "@/features/settings/hooks";
import { t } from "@/lib/i18n";
import { useConfirm } from "@/ui";

/** Asks before mods are removed. The answer says whether to go on. */
export function useConfirmRemove() {
  const confirm = useConfirm();
  const { data: settings } = useSettings();
  return (targets: ModEntry[], options: { everything?: boolean; group?: string } = {}) => {
    const what = options.everything
      ? t("all {count} mods", { count: targets.length })
      : targets.length === 1
        ? `"${targets[0]?.name}"`
        : t("{count} mods", { count: targets.length });
    const message = settings?.deletePermanently
      ? t("Remove {what}? The files are deleted permanently.", { what })
      : t("Remove {what}? You can undo it.", { what });
    return confirm({
      title: options.group
        ? t("Delete {name} and its mods", { name: options.group })
        : targets.length === 1
          ? t("Remove mod")
          : t("Remove mods"),
      message,
      tone: "danger",
      confirm: t("Remove"),
    });
  };
}

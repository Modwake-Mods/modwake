import {
  AlertTriangle,
  CloudDownload,
  Compass,
  ExternalLink,
  FolderOpen,
  Info,
  MoreVertical,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { useContext } from "react";

import type { ModEntry } from "@/bindings";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { Menu, MenuItem, MenuSeparator, Tooltip } from "@/ui";

import { siteName, useRemoteMod } from "./remote";
import { isIncompatible, ModsCompat, ModsLocked, type RowHandlers } from "./types";
import { t } from "@/lib/i18n";

export function ModActions({
  mod,
  onRemove,
  onReinstall,
  onProperties,
}: { mod: ModEntry } & Pick<RowHandlers, "onRemove" | "onReinstall" | "onProperties">) {
  const locked = useContext(ModsLocked);
  const remote = useRemoteMod();
  const origin = mod.origin;
  const update = mod.update;
  return (
    <Menu
      trigger={
        <button
          aria-label={t("Actions for {name}", { name: mod.name })}
          className="rounded-md p-1 text-muted transition-colors hover:bg-white/10 hover:text-fg"
        >
          <MoreVertical className="size-4" />
        </button>
      }
    >
      <MenuItem icon={<Info className="size-4" />} onSelect={() => onProperties(mod)}>
        {t("Properties")}
      </MenuItem>
      <MenuItem
        icon={<FolderOpen className="size-4" />}
        onSelect={() => void ipc.openModFolder(mod.id)}
      >
        {t("Open mod location")}
      </MenuItem>
      {mod.reinstallable && (
        <MenuItem
          icon={<RotateCcw className="size-4" />}
          disabled={locked}
          onSelect={() => onReinstall(mod)}
        >
          {t("Reinstall")}
        </MenuItem>
      )}
      {!mod.reinstallable && origin?.redownloadable && (
        <MenuItem
          icon={<RotateCcw className="size-4" />}
          disabled={locked}
          onSelect={() => remote.redownload.mutate({ mod, newest: false })}
        >
          {t("Reinstall")}
        </MenuItem>
      )}
      {update && (
        <MenuItem
          icon={<CloudDownload className="size-4" />}
          disabled={locked && update.direct}
          onSelect={() =>
            update.direct ? remote.redownload.mutate({ mod, newest: true }) : remote.openPage(mod)
          }
        >
          {t("Update to {version}", { version: update.version })}
        </MenuItem>
      )}
      {origin && remote.canView(mod) && (
        <MenuItem icon={<Compass className="size-4" />} onSelect={() => remote.view(mod)}>
          {t("View on {value}", { value: siteName(origin.provider) })}
        </MenuItem>
      )}
      {origin && (
        <MenuItem icon={<ExternalLink className="size-4" />} onSelect={() => remote.openPage(mod)}>
          {t("Open the {value} website", { value: siteName(origin.provider) })}
        </MenuItem>
      )}
      <MenuSeparator />
      <MenuItem
        danger
        icon={<Trash2 className="size-4" />}
        disabled={locked}
        onSelect={() => onRemove(mod)}
      >
        {t("Remove mod")}
      </MenuItem>
    </Menu>
  );
}

const TONES: Record<string, string> = {
  accent: "bg-accent/15 text-accent-soft",
  success: "bg-success/15 text-success",
  warning: "bg-warning/15 text-warning",
  danger: "bg-danger/15 text-danger",
};

/** The mod type a mod was installed as, when the game's plugin names it. */
export function ModLabelChip({ mod, className }: { mod: ModEntry; className?: string }) {
  const compat = useContext(ModsCompat);
  const label = mod.label;
  if (mod.unknown) {
    return (
      <Tooltip
        label={
          mod.blocked
            ? t("Not a mod for this game. You can allow unknown mods in Settings › General.")
            : t("The game's plugin does not recognize these files.")
        }
      >
        <span
          className={cn(
            "inline-flex shrink-0 items-center gap-1 rounded-md bg-warning/15 px-1.5 py-px text-[10px] font-medium text-warning",
            className,
          )}
        >
          <AlertTriangle className="size-3" />
          {t("Unknown")}
        </span>
      </Tooltip>
    );
  }
  if (!label) return null;
  const tone = label.color ? TONES[label.color] : TONES.accent;
  const wrong = isIncompatible(mod, compat);
  return (
    <>
      {wrong && (
        <Tooltip
          label={
            compat?.skipped
              ? t("Made for {name}, but {instance} runs {list}. Not deployed.", {
                  name: label.name,
                  instance: compat?.instance ?? t("this instance"),
                  list: compat?.accepts.join(" or "),
                })
              : t("Made for {name}, but {instance} runs {list}.", {
                  name: label.name,
                  instance: compat?.instance ?? t("this instance"),
                  list: compat?.accepts.join(" or "),
                })
          }
        >
          <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-warning/15 px-1.5 py-px text-[10px] font-medium text-warning">
            <AlertTriangle className="size-3" />
            {t("Wrong loader")}
          </span>
        </Tooltip>
      )}
      <span
        className={`inline-block max-w-full shrink-0 truncate rounded-md px-1.5 py-px text-[10px] font-medium uppercase tracking-wider ${tone ?? ""} ${className ?? ""}`}
        style={
          tone
            ? undefined
            : {
                color: label.color ?? undefined,
                backgroundColor: `color-mix(in srgb, ${label.color ?? "currentColor"} 15%, transparent)`,
              }
        }
      >
        {label.name}
      </span>
    </>
  );
}

/** Shown next to the version when a newer one exists online. */
export function UpdateChip({ mod }: { mod: ModEntry }) {
  const locked = useContext(ModsLocked);
  const remote = useRemoteMod();
  const update = mod.update;
  if (!update) return null;
  const busy = remote.redownload.isPending;
  return (
    <Tooltip
      label={
        update.direct
          ? t("Update to {version}", { version: update.version })
          : t("Version {version} is available. Open its page.", { version: update.version })
      }
    >
      <button
        disabled={(locked && update.direct) || busy}
        // Keeps the click and the drag away from the row or card.
        onPointerDown={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          if (update.direct) remote.redownload.mutate({ mod, newest: true });
          else remote.openPage(mod);
        }}
        className="inline-flex max-w-full shrink-0 items-center gap-1 rounded-md bg-success/20 px-1.5 py-px text-[10px] font-semibold text-success transition-colors hover:bg-success/30 disabled:opacity-50"
      >
        <CloudDownload className={cn("size-3 shrink-0", busy && "animate-pulse")} />
        <span className="truncate">{t("Update · {version}", { version: update.version })}</span>
      </button>
    </Tooltip>
  );
}

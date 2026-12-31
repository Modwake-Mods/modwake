import { useMutation } from "@tanstack/react-query";
import {
  Check,
  ChevronDown,
  CircleHelp,
  CloudDownload,
  FileArchive,
  FlaskConical,
  FolderOpen,
  Heart,
  Loader2,
  MoreHorizontal,
  Package,
  PackageOpen,
  Play,
  RefreshCw,
  ScanSearch,
  Settings2,
  Square,
  UploadCloud,
} from "lucide-react";
import { useEffect, useRef, type ComponentProps, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";

import type { GameSummary, LogoPin, LogoPosition } from "@/bindings";
import { developerPath, useExportPlugin } from "@/features/developer/hooks";
import { useScrollElement } from "@/features/layout/ScrollContext";
import { useDeployStatus } from "@/features/mods/hooks";
import { HistoryMenuItems } from "@/features/mods/HistoryMenu";
import { errorMessage } from "@/features/mods/notify";
import { useSettings } from "@/features/settings/hooks";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import { BrandIcon, Menu, MenuItem, MenuLabel, MenuSeparator, Tooltip, useToast } from "@/ui";

import { useFavorites, useLaunchGame, useRunState, useStopGame } from "./hooks";
import { InstanceMenu } from "./InstanceMenu";
import { UnofficialBadge } from "./UnofficialBadge";
import { manageGamePath, useGameMenu } from "./useGameMenu";
import { t } from "@/lib/i18n";

const PARALLAX_SPEED = 0.35;

/** Where the logo box sits, and how the logo aligns inside it. */
const PIN: Record<LogoPin, { box: string; fit: string }> = {
  BottomLeft: { box: "bottom-0 left-0", fit: "object-left-bottom" },
  BottomCenter: { box: "bottom-0 left-1/2 -translate-x-1/2", fit: "object-bottom" },
  UpperCenter: { box: "left-1/2 top-0 -translate-x-1/2", fit: "object-top" },
  CenterCenter: {
    box: "left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2",
    fit: "object-center",
  },
};

/** Steam's convention: the logo fits in a box of width% × height% of the banner. */
export function logoBox(position: LogoPosition) {
  const pin = PIN[position.pinnedPosition];
  const sized = position.widthPct !== null || position.heightPct !== null;
  return {
    pin,
    style: sized
      ? { width: `${position.widthPct ?? 55}%`, height: `${position.heightPct ?? 100}%` }
      : undefined,
  };
}

interface HeroProps {
  game: GameSummary;
  activeMods: number;
  totalMods: number;
  /** A deployment of this game is waiting or running. */
  deploying: boolean;
  onScan: () => void;
  onRefresh: () => void;
  /** Opens the modding guide of the game. */
  onHelp: () => void;
  /** Opens the dialog that exports mods as a package. */
  onExport: () => void;
}

export function Hero({
  game,
  activeMods,
  totalMods,
  deploying,
  onScan,
  onRefresh,
  onHelp,
  onExport,
}: HeroProps) {
  const banner = useRef<HTMLImageElement>(null);
  const navigate = useNavigate();
  const scroller = useScrollElement();
  const onContextMenu = useGameMenu(game);
  const { isFavorite, toggle } = useFavorites();
  const launch = useLaunchGame(game);
  const { data: runState = "stopped" } = useRunState(game.id);
  const stop = useStopGame(game);
  const toast = useToast();
  const checkUpdates = useMutation({
    mutationFn: () => ipc.checkUpdates(game.id),
    onSuccess: (count) =>
      toast.push(
        count > 0 ? "success" : "info",
        count === 0
          ? t("Every mod is up to date.")
          : count === 1
            ? t("{count} mod has an update.", { count })
            : t("{count} mods have updates.", { count }),
      ),
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const openInstance = () => {
    if (!game.instance) return;
    ipc
      .openInstanceFolder(game.id, game.instance.id)
      .catch((error: unknown) => toast.push("error", errorMessage(error)));
  };
  const favorite = isFavorite(game.id);
  const ready = game.status.kind === "ready";
  const defaultLauncher = game.launchers.find((l) => l.id === game.defaultLauncher);
  const manage = () => navigate(manageGamePath(game.id));
  const { data: settings } = useSettings();
  const manual = settings ? !settings.autoDeploy : false;
  const logo = logoBox(game.media.logoPosition);
  const exportPlugin = useExportPlugin();
  const developer = game.unofficial && !!settings?.developerMode;

  useEffect(() => {
    if (!scroller) return;
    let frame = 0;
    const onScroll = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (banner.current) {
          banner.current.style.transform = `translateY(${scroller.scrollTop * PARALLAX_SPEED}px)`;
        }
      });
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", onScroll);
      cancelAnimationFrame(frame);
    };
  }, [scroller]);

  return (
    <header className="thm-game-hero" onContextMenu={onContextMenu}>
      <div className="thm-game-hero-art relative h-[34vh] max-h-[400px] min-h-60 overflow-hidden bg-black/30">
        <div className="thm-game-hero-banner absolute inset-0 overflow-hidden">
          {game.media.banner && (
            <img
              ref={banner}
              className="size-full object-cover object-top will-change-transform"
              src={mediaUrl(game.media.banner)}
              alt=""
            />
          )}
        </div>
        <div className="thm-game-hero-shade absolute inset-0 bg-gradient-to-t from-[var(--mw-content-from)] via-[var(--mw-content-from)]/10 to-black/30" />
        <div className="thm-game-hero-shade absolute inset-0 bg-[radial-gradient(ellipse_at_top,transparent_40%,rgb(0_0_0/0.35))]" />

        {game.unofficial && (
          <UnofficialBadge
            size="lg"
            className="thm-game-hero-unofficial absolute right-6 top-6 z-10"
          />
        )}

        <div className="thm-game-hero-logo absolute inset-x-6 bottom-6 top-6">
          {game.media.logo ? (
            logo.style ? (
              <div className={cn("absolute", logo.pin.box)} style={logo.style}>
                <img
                  className={cn(
                    "size-full object-contain drop-shadow-[0_4px_16px_rgb(0_0_0/0.6)]",
                    logo.pin.fit,
                  )}
                  src={mediaUrl(game.media.logo)}
                  alt={game.name}
                />
              </div>
            ) : (
              <img
                className={cn(
                  "absolute max-h-full max-w-[55%] drop-shadow-[0_4px_16px_rgb(0_0_0/0.6)]",
                  logo.pin.box,
                )}
                src={mediaUrl(game.media.logo)}
                alt={game.name}
              />
            )
          ) : (
            <h1
              className={cn(
                "absolute text-4xl font-semibold drop-shadow-[0_2px_12px_rgb(0_0_0/0.7)]",
                logo.pin.box,
              )}
            >
              {game.name}
            </h1>
          )}
        </div>
      </div>

      <div className="thm-game-topnav flex items-center justify-between gap-4 border-b border-white/5 bg-gradient-to-b from-black/40 to-black/15 px-6 py-3.5">
        <div className="thm-game-actions flex items-center gap-6">
          {runState !== "stopped" ? (
            <Tooltip
              label={
                runState === "running"
                  ? t("Close {name}", { name: game.name })
                  : t("Waiting for the game to open")
              }
            >
              <button
                disabled={stop.isPending}
                onClick={() => stop.mutate()}
                className="thm-game-play flex h-11 items-center gap-2 rounded-ui bg-white/10 px-9 text-sm font-semibold uppercase tracking-wider text-fg transition hover:bg-danger/80 hover:text-white disabled:cursor-default disabled:opacity-40"
              >
                {runState === "running" ? (
                  <Square className="size-4 fill-current" />
                ) : (
                  <Loader2 className="size-4 animate-spin" />
                )}
                <span>{runState === "running" ? t("Stop") : t("Starting")}</span>
              </button>
            </Tooltip>
          ) : (
            <div className="thm-game-play-group flex">
              <Tooltip
                label={
                  deploying
                    ? t("Deploying mods")
                    : defaultLauncher
                      ? t("Play with {name}", { name: defaultLauncher.name })
                      : t("Play")
                }
              >
                <button
                  disabled={!ready || launch.isPending || deploying}
                  onClick={() => launch.mutate(null)}
                  className="thm-game-play flex h-11 items-center gap-2 rounded-l-ui bg-gradient-to-r from-[var(--mw-play-from)] to-[var(--mw-play-to)] px-9 text-sm font-semibold uppercase tracking-wider text-white shadow-[0_6px_20px_-6px_var(--mw-play-to)] transition hover:brightness-110 disabled:cursor-default disabled:opacity-40 disabled:hover:brightness-100"
                >
                  <Play className="size-4 fill-current" />
                  <span>{t("Play")}</span>
                </button>
              </Tooltip>
              <Menu
                align="start"
                trigger={
                  <button
                    aria-label={t("Launch options")}
                    disabled={!ready || deploying}
                    className="thm-game-play-more flex h-11 w-9 items-center justify-center rounded-r-ui border-l border-black/20 bg-[var(--mw-play-to)] text-white transition hover:brightness-110 disabled:cursor-default disabled:opacity-40"
                  >
                    <ChevronDown className="size-4" />
                  </button>
                }
              >
                <MenuLabel>{t("Launch with")}</MenuLabel>
                {game.launchers.map((launcher) => (
                  <MenuItem
                    key={launcher.id}
                    disabled={!launcher.available}
                    icon={
                      launcher.id === game.defaultLauncher ? (
                        <Check className="size-4" />
                      ) : (
                        <span className="size-4" />
                      )
                    }
                    onSelect={() => launch.mutate(launcher.id)}
                  >
                    <span className="grow">{launcher.name}</span>
                    {!launcher.available && (
                      <span className="pl-4 text-xs text-muted">{t("Not found")}</span>
                    )}
                  </MenuItem>
                ))}
                <MenuSeparator />
                <MenuItem icon={<Settings2 className="size-4" />} onSelect={manage}>
                  {t("Launch options")}
                </MenuItem>
              </Menu>
            </div>
          )}

          {manual && <DeployButton game={game} deploying={deploying} />}

          {game.usesInstances && (
            <InstanceMenu game={game} disabled={deploying || runState !== "stopped"} />
          )}

          <span className="thm-game-stat h-8 w-px bg-white/10" />
          <Stat icon={<Package className="size-5" />} label={t("Active mods")}>
            {activeMods > 0
              ? t("{activeMods} of {totalMods}", { activeMods, totalMods })
              : t("None")}
          </Stat>
        </div>

        <div className="thm-game-buttons flex items-center gap-1.5">
          <Tooltip label={favorite ? t("Remove from favorites") : t("Add to favorites")}>
            <HeroButton
              label={favorite ? t("Remove from favorites") : t("Add to favorites")}
              onClick={() => toggle(game.id)}
            >
              <Heart className={cn("size-4", favorite && "fill-accent-soft text-accent-soft")} />
            </HeroButton>
          </Tooltip>

          {game.hasHelp && (
            <Tooltip label={t("Help")}>
              <HeroButton label={t("Help")} onClick={onHelp}>
                <CircleHelp className="size-4" />
              </HeroButton>
            </Tooltip>
          )}

          <Menu
            trigger={
              <HeroButton label={t("More")}>
                <MoreHorizontal className="size-4" />
              </HeroButton>
            }
          >
            <HistoryMenuItems game={game.id} locked={deploying} />
            <MenuSeparator />
            <MenuItem
              icon={<ScanSearch className="size-4" />}
              disabled={!ready || deploying}
              onSelect={onScan}
            >
              {t("Scan for existing mods")}
            </MenuItem>
            <MenuItem
              icon={<RefreshCw className="size-4" />}
              disabled={deploying}
              onSelect={onRefresh}
            >
              {t("Refresh mods")}
            </MenuItem>
            <MenuItem
              icon={<CloudDownload className="size-4" />}
              onSelect={() => checkUpdates.mutate()}
            >
              {t("Check for updates")}
            </MenuItem>
            <MenuItem
              icon={<PackageOpen className="size-4" />}
              disabled={totalMods === 0}
              onSelect={onExport}
            >
              {t("Export mods as package")}
            </MenuItem>
            <MenuSeparator />
            <MenuItem
              icon={<FolderOpen className="size-4" />}
              disabled={!game.installPath}
              onSelect={() => void ipc.openFolder(game.id, "game")}
            >
              {t("Open game folder")}
            </MenuItem>
            {game.usesInstances && game.instance && (
              <MenuItem
                icon={<FolderOpen className="size-4" />}
                disabled={!game.instance.exists}
                onSelect={openInstance}
              >
                {t("Open current instance folder")}
              </MenuItem>
            )}
            <MenuItem
              icon={<FolderOpen className="size-4" />}
              onSelect={() => void ipc.openFolder(game.id, "mods")}
            >
              {t("Open mods library")}
            </MenuItem>
            {(game.nexusUrl || game.curseforgeUrl || game.workshopUrl) && <MenuSeparator />}
            {game.curseforgeUrl && (
              <MenuItem
                icon={<BrandIcon brand="curseforge" className="size-4" />}
                onSelect={() => void ipc.openUrl(game.curseforgeUrl ?? "")}
              >
                {t("Browse mods on CurseForge")}
              </MenuItem>
            )}
            {game.nexusUrl && (
              <MenuItem
                icon={<BrandIcon brand="nexus" className="size-4" />}
                onSelect={() => void ipc.openUrl(game.nexusUrl ?? "")}
              >
                {t("Browse mods on Nexus Mods")}
              </MenuItem>
            )}
            {game.workshopUrl && (
              <MenuItem
                icon={<BrandIcon brand="steam" className="size-4" />}
                onSelect={() => void ipc.openUrl(game.workshopUrl ?? "")}
              >
                {t("Browse mods on the Steam Workshop")}
              </MenuItem>
            )}
            <MenuSeparator />
            <MenuItem icon={<Settings2 className="size-4" />} onSelect={manage}>
              {t("Manage game")}
            </MenuItem>
            {developer && (
              <>
                <MenuSeparator />
                <MenuLabel>{t("Developer")}</MenuLabel>
                <MenuItem
                  icon={<FlaskConical className="size-4" />}
                  onSelect={() => navigate(developerPath(game.id))}
                >
                  {t("Edit plugin")}
                </MenuItem>
                <MenuItem
                  icon={<FileArchive className="size-4" />}
                  onSelect={() => exportPlugin.mutate(game.id)}
                >
                  {t("Export plugin as .zip")}
                </MenuItem>
              </>
            )}
          </Menu>
        </div>
      </div>
    </header>
  );
}

/** Shown when automatic deployment is off: applies the pending changes. */
function DeployButton({ game, deploying }: { game: GameSummary; deploying: boolean }) {
  const toast = useToast();
  const { data: status } = useDeployStatus(game.id);
  const pending = status?.pending ?? 0;
  const deploy = useMutation({
    mutationFn: () => ipc.deployNow(game.id),
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const label = deploying
    ? t("Deploying mods")
    : pending > 0
      ? pending === 1
        ? t("{pending} file to deploy", { pending })
        : t("{pending} files to deploy", { pending })
      : t("Everything is deployed");
  return (
    <Tooltip label={label}>
      <button
        onClick={() => deploy.mutate()}
        disabled={deploying || deploy.isPending || game.status.kind !== "ready"}
        className={cn(
          "relative flex h-11 items-center gap-2 rounded-ui border px-4 text-sm font-medium transition disabled:cursor-default disabled:opacity-60",
          pending > 0
            ? "border-accent-soft/50 bg-accent/15 text-fg hover:bg-accent/25"
            : "border-white/10 bg-white/5 text-muted hover:bg-white/10",
        )}
      >
        {deploying ? (
          <Loader2 className="size-4 animate-spin" />
        ) : (
          <UploadCloud className="size-4" />
        )}
        {t("Deploy")}
        {pending > 0 && !deploying && (
          <span className="rounded-full bg-accent px-1.5 text-[10px] tabular-nums text-accent-fg">
            {pending > 999 ? "999+" : pending}
          </span>
        )}
      </button>
    </Tooltip>
  );
}

function Stat({ icon, label, children }: { icon: ReactNode; label: string; children: ReactNode }) {
  return (
    <div className="thm-game-stat flex items-center gap-2.5 text-muted">
      {icon}
      <div className="leading-tight">
        <p className="text-[11px] font-medium uppercase tracking-wider">{label}</p>
        <p className="text-sm text-fg/80">{children}</p>
      </div>
    </div>
  );
}

function HeroButton({ label, className, ...props }: ComponentProps<"button"> & { label: string }) {
  return (
    <button
      aria-label={label}
      className={cn(
        "flex size-9 items-center justify-center rounded-ui bg-white/5 text-muted transition-colors hover:bg-white/10 hover:text-fg",
        className,
      )}
      {...props}
    />
  );
}

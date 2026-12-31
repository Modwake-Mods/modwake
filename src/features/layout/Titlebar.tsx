import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeft, ChevronRight, Minus, Square, X } from "lucide-react";
import type { ComponentProps } from "react";
import { useLocation, useNavigate } from "react-router-dom";

import { cn } from "@/lib/cn";
import { t } from "@/lib/i18n";

function historyIndex(): number {
  const state = window.history.state as { idx?: number } | null;
  return state?.idx ?? 0;
}

export function Titlebar() {
  const navigate = useNavigate();
  useLocation();
  const appWindow = getCurrentWindow();

  return (
    <header
      data-tauri-drag-region
      className="thm-titlebar relative flex h-[var(--mw-header-height)] shrink-0 items-center justify-between bg-header pl-3"
    >
      <div className="pointer-events-none flex items-center gap-4" data-tauri-drag-region>
        <span className="text-sm font-semibold tracking-[0.2em] text-fg/90">MODWAKE</span>
      </div>

      <div className="absolute left-[max(var(--mw-sidebar-width),7.5rem)] flex items-center gap-1 pl-3">
        <NavButton label={t("Back")} disabled={historyIndex() === 0} onClick={() => navigate(-1)}>
          <ChevronLeft className="size-4" />
        </NavButton>
        <NavButton label={t("Forward")} onClick={() => navigate(1)}>
          <ChevronRight className="size-4" />
        </NavButton>
      </div>

      <div className="flex h-full">
        <WindowButton label={t("Minimize")} onClick={() => void appWindow.minimize()}>
          <Minus className="size-4" />
        </WindowButton>
        <WindowButton label={t("Maximize")} onClick={() => void appWindow.toggleMaximize()}>
          <Square className="size-3" />
        </WindowButton>
        <WindowButton label={t("Close")} danger onClick={() => void appWindow.close()}>
          <X className="size-4" />
        </WindowButton>
      </div>
    </header>
  );
}

function NavButton({ label, className, ...props }: ComponentProps<"button"> & { label: string }) {
  return (
    <button
      aria-label={label}
      className={cn(
        "flex size-7 items-center justify-center rounded-full text-muted transition-colors",
        "hover:bg-white/10 hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent",
        className,
      )}
      {...props}
    />
  );
}

function WindowButton({
  label,
  danger,
  ...props
}: ComponentProps<"button"> & { label: string; danger?: boolean }) {
  return (
    <button
      aria-label={label}
      className={cn(
        "flex w-11 items-center justify-center text-muted transition-colors hover:text-fg",
        danger ? "hover:bg-danger" : "hover:bg-white/10",
      )}
      {...props}
    />
  );
}

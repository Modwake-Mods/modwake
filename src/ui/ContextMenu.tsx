import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { cn } from "@/lib/cn";

export type ContextMenuEntry =
  | {
      type?: "item";
      label: string;
      icon?: ReactNode;
      shortcut?: string;
      danger?: boolean;
      disabled?: boolean;
      onSelect: () => void;
    }
  | { type: "separator" }
  | { type: "label"; label: string };

interface OpenMenu {
  x: number;
  y: number;
  entries: ContextMenuEntry[];
}

type ShowContextMenu = (event: ReactMouseEvent, entries: ContextMenuEntry[]) => void;

const ContextMenuContext = createContext<ShowContextMenu | null>(null);

const VIEWPORT_MARGIN = 8;

/** Whether the native menu should stay: text fields need copy and paste. */
function wantsNativeMenu(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.closest("input, textarea, [contenteditable='true']") !== null ||
      window.getSelection()?.toString() !== "")
  );
}

export function ContextMenuProvider({ children }: { children: ReactNode }) {
  const [menu, setMenu] = useState<OpenMenu | null>(null);

  const show = useCallback<ShowContextMenu>((event, entries) => {
    // React sends events of a portal (an open menu, a dialog) to the element
    // that rendered it. A right click there is not on that element.
    if (!event.currentTarget.contains(event.target as Node)) return;
    event.preventDefault();
    event.stopPropagation();
    setMenu(entries.length > 0 ? { x: event.clientX, y: event.clientY, entries } : null);
  }, []);

  // The webview's own menu (Back, Reload, Inspect...) has no place in the app.
  useEffect(() => {
    const block = (event: MouseEvent) => {
      if (!wantsNativeMenu(event.target)) event.preventDefault();
    };
    document.addEventListener("contextmenu", block);
    return () => document.removeEventListener("contextmenu", block);
  }, []);

  const close = useCallback(() => setMenu(null), []);

  return (
    <ContextMenuContext.Provider value={show}>
      {children}
      {menu && createPortal(<MenuSurface menu={menu} onClose={close} />, document.body)}
    </ContextMenuContext.Provider>
  );
}

/** Returns a function that opens the app context menu at the pointer. */
export function useContextMenu(): ShowContextMenu {
  const show = useContext(ContextMenuContext);
  if (!show) throw new Error("useContextMenu needs a ContextMenuProvider");
  return show;
}

function MenuSurface({ menu, onClose }: { menu: OpenMenu; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);

  // Measure first, then flip or clamp so the menu never leaves the window.
  useLayoutEffect(() => {
    const node = ref.current;
    if (!node) return;
    const { width, height } = node.getBoundingClientRect();
    const maxLeft = window.innerWidth - width - VIEWPORT_MARGIN;
    const maxTop = window.innerHeight - height - VIEWPORT_MARGIN;
    setPosition({
      left: Math.max(VIEWPORT_MARGIN, Math.min(menu.x, maxLeft)),
      top: Math.max(VIEWPORT_MARGIN, Math.min(menu.y, maxTop)),
    });
  }, [menu]);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    window.addEventListener("wheel", onClose, { passive: true, capture: true });
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("wheel", onClose, true);
    };
  }, [onClose]);

  const onMenuKeyDown = (event: React.KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = [
      ...(ref.current?.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)") ?? []),
    ];
    if (items.length === 0) return;
    const current = items.indexOf(document.activeElement as HTMLElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    items[(current + step + items.length) % items.length]?.focus();
  };

  return (
    <div
      ref={ref}
      role="menu"
      onKeyDown={onMenuKeyDown}
      onContextMenu={(event) => event.preventDefault()}
      style={{
        left: position?.left ?? menu.x,
        top: position?.top ?? menu.y,
        visibility: position ? "visible" : "hidden",
      }}
      className="mw-menu fixed z-[400] min-w-56 max-w-80 animate-fade-in rounded-xl border border-white/10 bg-[var(--mw-popover)]/95 p-1.5 shadow-[0_18px_48px_rgb(0_0_0/0.6)] backdrop-blur-xl"
    >
      {menu.entries.map((entry, index) => {
        if (entry.type === "separator") {
          return (
            <div key={index} role="separator" className="-mx-1.5 my-1.5 h-px bg-white/[0.07]" />
          );
        }
        if (entry.type === "label") {
          return (
            <p
              key={index}
              className="px-2.5 pb-1 pt-1.5 text-[11px] font-medium uppercase tracking-wider text-muted"
            >
              {entry.label}
            </p>
          );
        }
        return (
          <button
            key={index}
            role="menuitem"
            disabled={entry.disabled}
            onClick={() => {
              onClose();
              entry.onSelect();
            }}
            className={cn(
              "mw-menu-item flex w-full items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-left text-[13px] outline-none transition-colors",
              "focus-visible:bg-white/10 enabled:hover:bg-white/10 disabled:opacity-40",
              entry.danger ? "text-danger" : "text-fg",
            )}
          >
            <span className="flex size-4 shrink-0 items-center justify-center text-muted [&>svg]:size-4">
              {entry.icon}
            </span>
            <span className="grow truncate">{entry.label}</span>
            {entry.shortcut && (
              <span className="pl-4 text-xs text-muted tabular-nums">{entry.shortcut}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}

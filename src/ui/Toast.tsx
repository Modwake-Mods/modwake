import { AlertTriangle, CheckCircle2, Info, XCircle } from "lucide-react";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";

import { cn } from "@/lib/cn";

type Kind = "info" | "success" | "warning" | "error";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

interface Toast {
  id: number;
  kind: Kind;
  message: string;
  action?: ToastAction;
}

interface ToastApi {
  push: (kind: Kind, message: string, action?: ToastAction) => void;
}

const DURATION_MS = 4500;
const ToastContext = createContext<ToastApi | null>(null);

const icons = {
  info: { Icon: Info, color: "text-accent-soft" },
  success: { Icon: CheckCircle2, color: "text-success" },
  warning: { Icon: AlertTriangle, color: "text-warning" },
  error: { Icon: XCircle, color: "text-danger" },
} as const;

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);

  const push = useCallback((kind: Kind, message: string, action?: ToastAction) => {
    const id = Date.now() + Math.random();
    setToasts((current) => [...current.slice(-3), { id, kind, message, action }]);
    // Toasts with a button stay a little longer, so there is time to use it.
    const duration = action ? DURATION_MS * 2 : DURATION_MS;
    setTimeout(() => setToasts((current) => current.filter((t) => t.id !== id)), duration);
  }, []);

  const api = useMemo(() => ({ push }), [push]);

  return (
    <ToastContext.Provider value={api}>
      {children}
      <div className="pointer-events-none fixed bottom-4 right-4 z-[450] flex w-96 flex-col gap-2">
        {toasts.map(({ id, kind, message, action }) => {
          const { Icon, color } = icons[kind];
          return (
            <div
              key={id}
              role="status"
              className="pointer-events-auto flex animate-rise items-start gap-3 rounded-xl border border-white/10 bg-[var(--mw-popover)]/95 px-4 py-3 text-sm shadow-[0_18px_48px_rgb(0_0_0/0.6)] backdrop-blur-xl"
            >
              <Icon className={cn("mt-0.5 size-4 shrink-0", color)} />
              <div className="min-w-0">
                <p className="break-words text-fg/90">{message}</p>
                {action && (
                  <button
                    type="button"
                    className="mt-1.5 text-xs font-semibold text-accent-soft hover:underline"
                    onClick={() => {
                      action.onClick();
                      setToasts((current) => current.filter((t) => t.id !== id));
                    }}
                  >
                    {action.label}
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast(): ToastApi {
  const api = useContext(ToastContext);
  if (!api) throw new Error("useToast needs a ToastProvider");
  return api;
}

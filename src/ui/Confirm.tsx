import { AlertTriangle, Info, XCircle } from "lucide-react";
import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from "react";

import { cn } from "@/lib/cn";

import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { t } from "@/lib/i18n";

type Tone = "info" | "warning" | "danger";

export interface ConfirmOptions {
  title: string;
  message: ReactNode;
  /** Bulleted details, such as problems found before launch. */
  details?: string[];
  confirm?: string;
  cancel?: string;
  tone?: Tone;
}

type Confirm = (options: ConfirmOptions) => Promise<boolean>;

const ConfirmContext = createContext<Confirm | null>(null);

const TONES: Record<Tone, { Icon: typeof Info; color: string }> = {
  info: { Icon: Info, color: "text-accent-soft" },
  warning: { Icon: AlertTriangle, color: "text-warning" },
  danger: { Icon: XCircle, color: "text-danger" },
};

/** Replaces the system's message boxes with Modwake's own dialog. */
export function ConfirmProvider({ children }: { children: ReactNode }) {
  const [current, setCurrent] = useState<ConfirmOptions | null>(null);
  const resolver = useRef<((value: boolean) => void) | null>(null);

  const confirm = useCallback<Confirm>((options) => {
    resolver.current?.(false);
    setCurrent(options);
    return new Promise<boolean>((resolve) => {
      resolver.current = resolve;
    });
  }, []);

  const close = (value: boolean) => {
    resolver.current?.(value);
    resolver.current = null;
    setCurrent(null);
  };

  const tone = TONES[current?.tone ?? "info"];
  return (
    <ConfirmContext.Provider value={confirm}>
      {children}
      <Dialog
        open={current !== null}
        title={current?.title ?? ""}
        onClose={() => close(false)}
        footer={
          <>
            <Button variant="ghost" onClick={() => close(false)}>
              {current?.cancel ?? t("Cancel")}
            </Button>
            <Button
              variant={current?.tone === "danger" ? "danger" : "primary"}
              autoFocus
              onClick={() => close(true)}
            >
              {current?.confirm ?? t("OK")}
            </Button>
          </>
        }
      >
        {current && (
          <div className="flex gap-3">
            <tone.Icon className={cn("mt-0.5 size-5 shrink-0", tone.color)} />
            <div className="min-w-0 space-y-2 text-sm text-fg/90">
              <div>{current.message}</div>
              {current.details && current.details.length > 0 && (
                <ul className="list-disc space-y-1 pl-4 text-xs text-muted">
                  {current.details.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}
      </Dialog>
    </ConfirmContext.Provider>
  );
}

export function useConfirm(): Confirm {
  const confirm = useContext(ConfirmContext);
  if (!confirm) throw new Error("useConfirm needs a ConfirmProvider");
  return confirm;
}

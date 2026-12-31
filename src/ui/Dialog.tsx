import { X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { cn } from "@/lib/cn";

import { Button } from "./Button";
import { TextInput } from "./TextInput";
import { t } from "@/lib/i18n";

type DialogSize = "sm" | "md" | "lg" | "xl";

const SIZES: Record<DialogSize, string> = {
  sm: "max-w-md",
  md: "max-w-xl",
  lg: "max-w-3xl",
  xl: "max-w-5xl",
};

interface DialogProps {
  open: boolean;
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  size?: DialogSize;
  className?: string;
  /** Classes of the body. By default it scrolls and has padding. */
  bodyClassName?: string;
}

/** A centered modal. Escape and a click on the backdrop close it. */
export function Dialog({
  open,
  title,
  onClose,
  children,
  footer,
  size = "sm",
  className,
  bodyClassName,
}: DialogProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, onClose]);

  if (!open) return null;
  return createPortal(
    <div
      className="mw-dialog-overlay fixed inset-0 z-[300] flex animate-fade-in items-center justify-center bg-black/65 p-6 backdrop-blur-sm"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal
        aria-label={title}
        className={cn(
          "mw-dialog flex max-h-full w-full animate-rise flex-col overflow-hidden rounded-2xl border border-white/10 bg-[var(--mw-dialog)] shadow-[0_32px_80px_rgb(0_0_0/0.7)]",
          SIZES[size],
          className,
        )}
      >
        <div className="flex items-center justify-between gap-4 px-6 pb-2 pt-5">
          <h2 className="truncate text-base font-semibold">{title}</h2>
          <button
            aria-label={t("Close")}
            onClick={onClose}
            className="-mr-1.5 rounded-full p-1.5 text-muted transition-colors hover:bg-white/10 hover:text-fg"
          >
            <X className="size-4" />
          </button>
        </div>
        <div className={bodyClassName ?? "min-h-0 grow overflow-y-auto px-6 py-4"}>{children}</div>
        {footer && (
          <div className="flex items-center justify-end gap-2 border-t border-line bg-black/20 px-6 py-3.5">
            {footer}
          </div>
        )}
      </div>
    </div>,
    document.body,
  );
}

interface PromptDialogProps {
  open: boolean;
  title: string;
  label: string;
  initial?: string;
  confirm: string;
  onSubmit: (value: string) => void;
  onClose: () => void;
}

/** Asks for one line of text, such as a profile name. */
export function PromptDialog({
  open,
  title,
  label,
  initial = "",
  confirm,
  onSubmit,
  onClose,
}: PromptDialogProps) {
  return (
    <Dialog open={open} title={title} onClose={onClose}>
      {open && (
        <PromptForm
          label={label}
          initial={initial}
          confirm={confirm}
          onSubmit={onSubmit}
          onCancel={onClose}
        />
      )}
    </Dialog>
  );
}

function PromptForm({
  label,
  initial,
  confirm,
  onSubmit,
  onCancel,
}: {
  label: string;
  initial: string;
  confirm: string;
  onSubmit: (value: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(initial);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (value.trim()) onSubmit(value.trim());
      }}
    >
      <label className="block text-xs text-muted">
        {label}
        <TextInput
          ref={input}
          className="mt-1.5"
          value={value}
          maxLength={48}
          onChange={(event) => setValue(event.target.value)}
        />
      </label>
      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" disabled={!value.trim()}>
          {confirm}
        </Button>
      </div>
    </form>
  );
}

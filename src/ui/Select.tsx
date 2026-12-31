import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "@/lib/cn";

import { Menu } from "./Menu";
import { fieldClass } from "./TextInput";

/** A button that opens a menu of `MenuItem` choices. */
export function Select({
  value,
  children,
  className,
  disabled,
}: {
  value: ReactNode;
  children: ReactNode;
  className?: string;
  disabled?: boolean;
}) {
  return (
    <Menu
      align="start"
      trigger={
        <button
          type="button"
          disabled={disabled}
          className={cn(
            fieldClass,
            "flex h-9 w-full min-w-40 items-center justify-between gap-3 px-3 text-left data-[state=open]:border-accent/70 data-[state=open]:ring-2 data-[state=open]:ring-accent/20",
            className,
          )}
        >
          <span className="min-w-0 truncate">{value}</span>
          <ChevronDown className="size-4 shrink-0 text-muted" />
        </button>
      }
    >
      {children}
    </Menu>
  );
}

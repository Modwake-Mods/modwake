import { Search, X } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "@/lib/cn";

import { fieldClass } from "./TextInput";
import { t } from "@/lib/i18n";

export function SearchInput({ className, value, onChange, ...props }: ComponentProps<"input">) {
  const filled = typeof value === "string" && value.length > 0;
  return (
    <label className={cn("mw-search relative block", className)}>
      <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted" />
      <input
        type="search"
        spellCheck={false}
        autoComplete="off"
        value={value}
        onChange={onChange}
        className={cn(fieldClass, "h-9 pl-9 pr-8")}
        {...props}
      />
      {filled && onChange && (
        <button
          type="button"
          aria-label={t("Clear")}
          onClick={() => onChange({ target: { value: "" } } as Parameters<typeof onChange>[0])}
          className="absolute right-2 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded-full text-muted hover:bg-white/10 hover:text-fg"
        >
          <X className="size-3.5" />
        </button>
      )}
    </label>
  );
}

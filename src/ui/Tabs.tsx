import { cn } from "@/lib/cn";

export interface TabDef<T extends string> {
  id: T;
  label: string;
  /** A small count next to the label. Hidden when zero or missing. */
  badge?: number;
  /** Colors the badge to draw attention, for example for conflicts. */
  tone?: "default" | "warning";
}

interface TabsProps<T extends string> {
  tabs: readonly TabDef<T>[];
  value: T;
  onChange: (id: T) => void;
  className?: string;
}

export function Tabs<T extends string>({ tabs, value, onChange, className }: TabsProps<T>) {
  return (
    <div
      role="tablist"
      className={cn("thm-game-tabs flex gap-1 border-b border-line px-6", className)}
    >
      {tabs.map((tab) => (
        <button
          key={tab.id}
          role="tab"
          aria-selected={tab.id === value}
          onClick={() => onChange(tab.id)}
          className={cn(
            "thm-game-tab relative -mb-px flex items-center gap-2 px-3 py-3 text-sm font-medium transition-colors",
            "after:absolute after:inset-x-3 after:bottom-0 after:h-0.5 after:rounded-full after:transition-colors",
            tab.id === value
              ? "text-fg after:bg-gradient-to-r after:from-[var(--mw-play-from)] after:to-[var(--mw-play-to)]"
              : "text-muted after:bg-transparent hover:text-fg",
          )}
        >
          {tab.label}
          {!!tab.badge && (
            <span
              className={cn(
                "rounded-full px-1.5 py-px text-[10px] tabular-nums tracking-normal",
                tab.tone === "warning" ? "bg-warning/20 text-warning" : "bg-white/10 text-fg/80",
              )}
            >
              {tab.badge}
            </span>
          )}
        </button>
      ))}
    </div>
  );
}

import { cn } from "@/lib/cn";

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}

export function Switch({ checked, onChange, label, disabled }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "mw-switch relative h-[22px] w-10 shrink-0 rounded-full border transition-colors duration-200 disabled:cursor-default disabled:opacity-50",
        checked
          ? "border-transparent bg-gradient-to-r from-[var(--mw-play-from)] to-[var(--mw-play-to)]"
          : "border-line bg-white/[0.08]",
      )}
    >
      <span
        className={cn(
          "absolute left-[2px] top-[2px] size-4 rounded-full bg-white shadow-[0_1px_4px_rgb(0_0_0/0.4)] transition-transform duration-200",
          checked && "translate-x-[18px]",
        )}
      />
    </button>
  );
}

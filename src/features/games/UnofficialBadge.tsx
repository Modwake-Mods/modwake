import { FlaskConical } from "lucide-react";

import { cn } from "@/lib/cn";
import { Tooltip } from "@/ui";
import { t } from "@/lib/i18n";

const HINT = t("Not from the Modwake repository.");

type Size = "sm" | "md" | "lg";

const SIZES: Record<Size, { box: string; icon: string }> = {
  sm: { box: "gap-1 px-1.5 py-0.5 text-[10px] tracking-wider", icon: "size-3" },
  md: { box: "gap-1.5 px-2 py-1 text-[11px] tracking-[0.12em]", icon: "size-3.5" },
  lg: { box: "gap-2 px-4 py-2 text-sm tracking-[0.2em]", icon: "size-5" },
};

/** Marks a game whose plugin was made in Developer mode. */
export function UnofficialBadge({ size = "md", className }: { size?: Size; className?: string }) {
  const style = SIZES[size];
  return (
    <Tooltip label={HINT}>
      <span
        className={cn(
          "inline-flex shrink-0 items-center rounded-ui border border-warning/60 bg-black/70 font-semibold uppercase text-warning shadow-[0_4px_16px_rgb(0_0_0/0.45)] backdrop-blur-sm",
          style.box,
          className,
        )}
      >
        <FlaskConical className={style.icon} />
        {t("Unofficial")}
      </span>
    </Tooltip>
  );
}

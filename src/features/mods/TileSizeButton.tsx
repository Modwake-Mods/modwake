import { SquareStack, ZoomIn } from "lucide-react";

import { Menu, MenuLabel, Slider } from "@/ui";
import { t } from "@/lib/i18n";

export const TILE_MIN = 72;
export const TILE_MAX = 224;

/** A button that opens a slider for the size of the tiles of a view. */
export function TileSizeButton({
  value,
  onChange,
  className,
}: {
  value: number;
  onChange: (size: number) => void;
  className: string;
}) {
  return (
    <Menu
      trigger={
        <button aria-label={t("Tile size")} className={className}>
          <ZoomIn className="size-4" />
        </button>
      }
    >
      <MenuLabel>{t("Tile size")}</MenuLabel>
      <div
        className="flex w-60 items-center gap-3 px-2.5 pb-2.5 pt-1"
        onKeyDown={(event) => event.stopPropagation()}
      >
        <SquareStack className="size-3 shrink-0 text-muted" />
        <Slider
          label={t("Tile size")}
          value={value}
          min={TILE_MIN}
          max={TILE_MAX}
          step={8}
          onChange={onChange}
          className="grow"
        />
        <SquareStack className="size-4.5 shrink-0 text-muted" />
        <span className="w-10 shrink-0 text-right text-xs tabular-nums text-muted">{value}px</span>
      </div>
    </Menu>
  );
}

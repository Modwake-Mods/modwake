import { useRef, type KeyboardEvent, type PointerEvent } from "react";

import { cn } from "@/lib/cn";

interface SliderProps {
  value: number;
  onChange: (value: number) => void;
  min?: number;
  max?: number;
  step?: number;
  label: string;
  className?: string;
}

/** A horizontal slider drawn by Modwake. */
export function Slider({
  value,
  onChange,
  min = 0,
  max = 100,
  step = 1,
  label,
  className,
}: SliderProps) {
  const track = useRef<HTMLDivElement>(null);
  const percent = ((Math.min(max, Math.max(min, value)) - min) / (max - min)) * 100;

  const fromPointer = (clientX: number) => {
    const rect = track.current?.getBoundingClientRect();
    if (!rect || rect.width === 0) return;
    const ratio = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    const raw = min + ratio * (max - min);
    onChange(Number((Math.round(raw / step) * step).toFixed(4)));
  };
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    fromPointer(event.clientX);
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) fromPointer(event.clientX);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const delta =
      event.key === "ArrowRight" || event.key === "ArrowUp"
        ? step
        : event.key === "ArrowLeft" || event.key === "ArrowDown"
          ? -step
          : 0;
    if (delta === 0) return;
    event.preventDefault();
    onChange(
      Math.min(max, Math.max(min, Number((value + delta * (event.shiftKey ? 10 : 1)).toFixed(4)))),
    );
  };

  return (
    <div
      ref={track}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onKeyDown={onKeyDown}
      className={cn(
        "group relative flex h-5 cursor-pointer touch-none items-center rounded-full",
        className,
      )}
    >
      <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/10">
        <div
          className="mw-slider-fill h-full rounded-full bg-gradient-to-r from-[var(--mw-play-from)] to-[var(--mw-play-to)]"
          style={{ width: `${percent}%` }}
        />
      </div>
      <div
        className="absolute size-4 -translate-x-1/2 rounded-full border-2 border-white bg-[var(--mw-play-to)] shadow-[0_2px_8px_rgb(0_0_0/0.5)] transition-transform group-active:scale-110"
        style={{ left: `${percent}%` }}
      />
    </div>
  );
}

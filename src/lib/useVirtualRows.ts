import { useLayoutEffect, useRef, useState, type RefObject } from "react";

interface VirtualRowsOptions {
  count: number;
  /** Distance from the top of one row to the next, in pixels. Rows must not vary. */
  stride: number;
  /** The element that scrolls. Usually the main content area. */
  scroller: HTMLElement | null;
  overscan?: number;
  /** Below this many rows everything renders, which keeps small lists simple. */
  threshold?: number;
  /** An index that must stay mounted, such as the row being dragged. */
  pinned?: number | null;
}

interface VirtualRows<T extends HTMLElement> {
  ref: RefObject<T | null>;
  start: number;
  end: number;
  /** Space to leave before the first rendered row. */
  before: number;
  /** Space to leave after the last rendered row. */
  after: number;
}

const DEFAULT_OVERSCAN = 8;
const DEFAULT_THRESHOLD = 60;

/**
 * Renders only the rows near the viewport of `scroller`. The list keeps its
 * full height through spacers, so the scrollbar and drag auto-scroll behave
 * as if every row were there. State only changes when the visible range does.
 */
export function useVirtualRows<T extends HTMLElement>({
  count,
  stride,
  scroller,
  overscan = DEFAULT_OVERSCAN,
  threshold = DEFAULT_THRESHOLD,
  pinned = null,
}: VirtualRowsOptions): VirtualRows<T> {
  const ref = useRef<T>(null);
  const enabled = count > threshold && scroller !== null;
  const [range, setRange] = useState({ start: 0, end: Math.min(count, threshold) });

  useLayoutEffect(() => {
    if (!enabled || !scroller) return;
    let frame = 0;

    const measure = () => {
      const list = ref.current;
      if (!list) return;
      const top = list.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
      const start = Math.max(0, Math.floor(-top / stride) - overscan);
      const end = Math.min(count, Math.ceil((scroller.clientHeight - top) / stride) + overscan);
      setRange((prev) =>
        prev.start === start && prev.end === end ? prev : { start, end: Math.max(start, end) },
      );
    };
    const schedule = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    };

    schedule();
    scroller.addEventListener("scroll", schedule, { passive: true });
    const observer = new ResizeObserver(schedule);
    observer.observe(scroller);
    return () => {
      cancelAnimationFrame(frame);
      scroller.removeEventListener("scroll", schedule);
      observer.disconnect();
    };
  }, [enabled, scroller, count, stride, overscan]);

  if (!enabled) return { ref, start: 0, end: count, before: 0, after: 0 };

  let end = Math.min(range.end, count);
  let start = Math.min(range.start, end);
  if (pinned !== null && pinned >= 0 && pinned < count) {
    start = Math.min(start, pinned);
    end = Math.max(end, pinned + 1);
  }
  return { ref, start, end, before: start * stride, after: (count - end) * stride };
}

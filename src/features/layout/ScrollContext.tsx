import { createContext, useContext } from "react";

/** The element that scrolls the page content, used for the hero parallax. */
export const ScrollContext = createContext<HTMLElement | null>(null);

export function useScrollElement() {
  return useContext(ScrollContext);
}

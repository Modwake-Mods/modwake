import { useState } from "react";
import { Outlet } from "react-router-dom";

import { ScrollContext } from "./ScrollContext";
import { Sidebar } from "./Sidebar";
import { Titlebar } from "./Titlebar";

export function Shell() {
  const [scroller, setScroller] = useState<HTMLElement | null>(null);

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <Titlebar />
      <div className="grid min-h-0 grow grid-cols-[var(--mw-sidebar-width)_minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
        <Sidebar />
        <main
          ref={setScroller}
          className="thm-content mw-content min-h-0 min-w-0 overflow-y-auto overflow-x-hidden rounded-tl-xl border-l border-t border-white/5"
        >
          <ScrollContext.Provider value={scroller}>
            <Outlet />
          </ScrollContext.Provider>
        </main>
      </div>
    </div>
  );
}

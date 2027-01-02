import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { loadLanguage } from "@/lib/i18n";
import { ipc } from "@/lib/ipc";
import "./styles/index.css";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

await loadLanguage();
const { App } = await import("./app/App");

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// The window starts hidden, so it never shows an empty page. A timer and not
// an animation frame: a hidden window may not draw frames.
setTimeout(() => void ipc.showWindow(), 60);

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { loadLanguage } from "@/lib/i18n";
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

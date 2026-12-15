import "@fontsource-variable/inter";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { getBackend } from "./backend";
import { initI18n, resolveLanguage } from "./i18n";
import "./theme/tokens.css";

async function start() {
  const settings = await getBackend().loadSettings();
  initI18n(resolveLanguage(settings.language, navigator.language));
  const root = document.getElementById("root");
  if (!root) throw new Error("missing #root");
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void start();

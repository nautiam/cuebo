import { isTauri } from "@tauri-apps/api/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./assets/fonts/fonts.css";
import { getBackend } from "./backend";
import { installCueClipboard } from "./cues/clipboard";
import { initI18n } from "./i18n";
import { boot } from "./services";
import { installPageGuards } from "./shell/guards";
import { installPageErrorLog } from "./shell/pageErrors";
import "./theme/tokens.css";
import { createTransport } from "./transport";
import { VideoWindow } from "./video/VideoWindow";
import { isVideoWindow } from "./video/view";
import { tauriSource } from "./video/windowBridge";

async function start() {
  const backend = getBackend();
  // Without an engine (a plain browser) the playhead runs on the clock, in silence.
  const transport = createTransport(backend, () => performance.now());
  const frame = () => {
    transport.tick();
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  const services = await boot(backend, undefined, transport);
  installCueClipboard(services);
  const root = document.getElementById("root");
  if (!root) throw new Error("missing #root");
  createRoot(root).render(
    <StrictMode>
      <App services={services} />
    </StrictMode>,
  );
}

// The video window is this page too, with nothing of the main window's but its look.
function startVideoWindow() {
  initI18n("en");
  const root = document.getElementById("root");
  if (!root) throw new Error("missing #root");
  createRoot(root).render(
    <StrictMode>
      <VideoWindow source={isTauri() ? tauriSource : null} />
    </StrictMode>,
  );
}

// Only the main window may write to the log.
if (!isVideoWindow(window.location.search)) installPageErrorLog(getBackend());
installPageGuards();
if (isVideoWindow(window.location.search)) startVideoWindow();
else void start();

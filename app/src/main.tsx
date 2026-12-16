import "@fontsource-variable/inter";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { getBackend } from "./backend";
import { installCueClipboard } from "./cues/clipboard";
import { boot } from "./services";
import { installPageGuards } from "./shell/guards";
import "./theme/tokens.css";
import { createTransport } from "./transport";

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

installPageGuards();
void start();

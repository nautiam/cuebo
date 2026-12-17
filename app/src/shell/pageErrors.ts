import type { Backend } from "../backend/port";

interface Told {
  message: string;
  stack?: string;
}

function told(reason: unknown): Told | null {
  if (reason instanceof Error)
    return { message: `${reason.name}: ${reason.message}`, stack: reason.stack };
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    const { code, message } = reason as { code?: unknown; message: unknown };
    if (typeof message === "string") {
      return { message: typeof code === "string" ? `${code}: ${message}` : message };
    }
  }
  return null;
}

/** Uncaught errors and rejections go to Cuebo's log; the shell caps and limits them. */
export function installPageErrorLog(
  backend: Pick<Backend, "logPageError">,
  target: Window = window,
): () => void {
  const send = ({ message, stack }: Told) => {
    // Not logged if it fails: that would only loop.
    backend.logPageError(message, stack).catch(() => {});
  };
  const onError = (event: ErrorEvent) => {
    send(told(event.error) ?? { message: event.message });
  };
  const onRejection = (event: PromiseRejectionEvent) => {
    const reason = told(event.reason) ?? { message: String(event.reason) };
    send({ ...reason, message: `Unhandled rejection: ${reason.message}` });
  };
  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);
  return () => {
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}

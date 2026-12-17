import type { AudioPort, OscLoopState } from "../backend/port";
import { useDocument } from "../document/store";
import { onMediaChange, trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { fitLoop, loopFor, loopPlays, useLoops } from "../transport/loop";
import type { Transport } from "../transport/port";

// Dragging an edge of the loop changes it on every move.
export const LOOP_STATE_EVERY_MS = 100;

const NO_TRACK: OscLoopState = { on: false, startSeconds: 0, endSeconds: 0 };

function loopStateOf(trackId: string | null): OscLoopState {
  if (!trackId) return NO_TRACK;
  const track = useDocument.getState().document.tracks.find((one) => one.id === trackId);
  const length = trackLength(trackId);
  if (!track || !length) return NO_TRACK;
  const fitted = fitLoop(loopFor(trackId), { ...length, frameRate: track.frameRate });
  if (!fitted) return NO_TRACK;
  return {
    on: loopPlays(useLoops.getState(), trackId),
    startSeconds: fitted.start,
    endSeconds: fitted.end,
  };
}

export function initLoopState(transport: Transport, audio: AudioPort | null): () => void {
  if (!audio) return () => {};
  let sent: string | null = null;
  let sentAt = Number.NEGATIVE_INFINITY;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const send = () => {
    timer = undefined;
    const state = loopStateOf(transport.getState().trackId);
    const text = JSON.stringify(state);
    if (text === sent) return;
    sent = text;
    sentAt = Date.now();
    audio.sendLoopState(state).catch((reason) => {
      console.error("osc_send_loop_state", reason);
      if (sent === text) sent = null;
    });
  };
  const changed = () => {
    if (timer !== undefined) return;
    const wait = sentAt + LOOP_STATE_EVERY_MS - Date.now();
    if (wait <= 0) send();
    else timer = setTimeout(send, wait);
  };
  const stops = [
    transport.subscribe(changed),
    useLoops.subscribe(changed),
    useDocument.subscribe(changed),
    onMediaChange(changed),
    useSession.subscribe(changed),
  ];
  send();
  return () => {
    clearTimeout(timer);
    for (const stop of stops) stop();
  };
}

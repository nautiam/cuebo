import { act, renderHook, waitFor } from "@testing-library/react";
import { expect } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { boot } from "../services";
import type { Transport } from "../transport/port";
import { sampleProject } from "./app";

/** A cue on track `track` of `doc`, of the type at `type` in its list. */
export function cueOf(
  doc: ProjectDocument,
  id: string,
  frame: number,
  type = 0,
  more: Partial<Cue> = {},
  track = 0,
): Cue {
  return {
    id,
    trackId: doc.tracks[track]?.id ?? "",
    frame,
    typeId: doc.cueTypes[type]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
    ...more,
  };
}

export function songProject(tracks = 1): ProjectDocument {
  return sampleProject(Array.from({ length: tracks }, (_, index) => `/music/song${index}.wav`));
}

/** Boots against memory, opens `doc` on its first track, and loads 60 s of audio at 48 kHz. */
export async function openTrack(
  doc: ProjectDocument,
  transport: Transport,
  track = 0,
  backend = new MemoryBackend(),
) {
  await boot(backend, "en", transport);
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[track]?.id ?? null);
    useSession.setState({ screen: "project", notice: null });
  });
  const picked = doc.tracks[track];
  if (!picked) return;
  const media = renderHook(() => useTrackMedia(picked.id));
  await waitFor(() => expect(media.result.current.status).toBe("ready"));
  media.unmount();
  transport.load({
    id: picked.id,
    sampleRate: 48000,
    frames: 2880000,
    preRollSamples: 96000,
    mediaPath: picked.media.main?.absolutePath ?? null,
    frameRate: picked.frameRate,
    offsetFrames: picked.offsetFrames,
    ltcChannels: [],
    mainGainDb: 0,
    aux: [null, null],
  });
}

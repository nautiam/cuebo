import { create } from "zustand";
import type { View } from "./geometry";

/** What the waveform shows, so panels below it can line up with it. */
export const useTimelineView = create<{ view: View | null; sampleRate: number }>(() => ({
  view: null,
  sampleRate: 48000,
}));

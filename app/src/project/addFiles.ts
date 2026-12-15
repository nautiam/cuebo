import { fileNameOf } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { useSession } from "./session";

export const AUDIO_EXTENSIONS = ["wav", "mp3", "flac", "m4a", "aac", "ogg"];

function isAudio(path: string): boolean {
  const name = fileNameOf(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 && AUDIO_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase());
}

/** One track per audio file, in file-name order, as a single undo step. */
export function addTracksFromFiles(paths: string[]): void {
  const audio = paths
    .filter(isAudio)
    .sort((a, b) =>
      fileNameOf(a).localeCompare(fileNameOf(b), undefined, { numeric: true, sensitivity: "base" }),
    );
  const skipped = paths.length - audio.length;
  if (audio.length > 0) {
    const defaults = useSettings.getState().settings.trackDefaults;
    useDocument.getState().addTracks(audio.map((mediaPath) => ({ mediaPath, ...defaults })));
  }
  if (skipped > 0) useSession.setState({ notice: { kind: "skipped", count: skipped } });
}

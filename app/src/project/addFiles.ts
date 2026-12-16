import { AUDIO_EXTENSIONS, fileNameOf } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { editsLocked } from "../show/showMode";
import { useSession } from "./session";

function isAudio(path: string): boolean {
  const name = fileNameOf(path);
  const dot = name.lastIndexOf(".");
  const extension = name.slice(dot + 1).toLowerCase();
  return dot > 0 && AUDIO_EXTENSIONS.some((known) => known === extension);
}

/** One track per audio file, in file-name order, as a single undo step. */
export function addTracksFromFiles(paths: string[]): void {
  if (editsLocked()) return;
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

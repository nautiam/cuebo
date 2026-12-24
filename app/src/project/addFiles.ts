import { AUDIO_EXTENSIONS, fileNameOf } from "../backend/port";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSettings } from "../settings/store";
import { editsLocked } from "../show/showMode";
import { forgetPicked } from "./mediaCache";
import { useSession } from "./session";

function isAudio(path: string): boolean {
  const name = fileNameOf(path);
  const dot = name.lastIndexOf(".");
  const extension = name.slice(dot + 1).toLowerCase();
  return dot > 0 && AUDIO_EXTENSIONS.some((known) => known === extension);
}

/**
 * Asks once whether the audio files have LTC recorded in them, then adds them with
 * `addAskedFiles`. Files that are not audio are only counted.
 */
export function addTracksFromFiles(paths: string[]): void {
  if (editsLocked()) return;
  const audio = paths.filter(isAudio);
  const skipped = paths.length - audio.length;
  if (audio.length > 0) {
    // Files dropped while the question is open join it; one sort keeps the order by name.
    const waiting = useUi.getState().ltcAsk?.paths ?? [];
    const joined = [...new Set([...waiting, ...audio])].sort((a, b) =>
      fileNameOf(a).localeCompare(fileNameOf(b), undefined, { numeric: true, sensitivity: "base" }),
    );
    useUi.setState({ ltcAsk: { paths: joined } });
  }
  if (skipped > 0) useSession.setState({ notice: { kind: "skipped", count: skipped } });
}

/** One track per file, in the order given, as a single undo step; with LTC, the dialog opens on them. */
export function addAskedFiles(paths: string[], hasLtc: boolean): void {
  useUi.setState({ ltcAsk: null });
  if (editsLocked() || paths.length === 0) return;
  const defaults = useSettings.getState().settings.trackDefaults;
  for (const path of paths) forgetPicked(path);
  const ids = useDocument
    .getState()
    .addTracks(paths.map((mediaPath) => ({ mediaPath, ...defaults })));
  if (hasLtc && ids.length > 0) useUi.setState({ ltcDialog: { trackIds: ids } });
}

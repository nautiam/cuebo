import { useEngineStatus } from "../transport/engineStatus";
import type { Transport } from "../transport/port";
import {
  forgetMedia,
  onMediaChange,
  otherVersionPlays,
  readMediaAgain,
  stampsOf,
} from "./mediaCache";

/**
 * The engine alone asks the disk whether a file changed, when a track is loaded. When it read
 * another version than the one drawn and measured here, that is read again. Once for each file
 * and load: a file another program goes on writing would be read without end.
 */
export function initFileVersions(transport: Transport): () => void {
  let loaded: string | null = null;
  const followed = new Set<string>();

  const follow = (path: string, again: (path: string) => void) => {
    if (followed.has(path)) return;
    followed.add(path);
    again(path);
  };

  const check = () => {
    const { trackId } = transport.getState();
    if (trackId !== loaded) {
      loaded = trackId;
      followed.clear();
    }
    const { files, nextFile } = useEngineStatus.getState().status ?? {};
    const main = files?.[0];
    if (main && otherVersionPlays(trackId)) follow(main.path, forgetMedia);
    if (nextFile && stampsOf(nextFile.path).some((stamp) => stamp !== nextFile.stamp)) {
      follow(nextFile.path, nextFile.path === main?.path ? forgetMedia : readMediaAgain);
    }
  };

  const stops = [
    useEngineStatus.subscribe(check),
    transport.subscribe(check),
    onMediaChange(check),
  ];
  return () => {
    for (const stop of stops) stop();
  };
}

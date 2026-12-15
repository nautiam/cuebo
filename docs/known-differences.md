# Known differences from CuePoints

Cuebo follows the layout, workflow and default shortcuts of CuePoints V2 so that its users can work without relearning. This file lists where Cuebo behaves differently, and where CuePoints' public documentation is silent and Cuebo had to pick a value. The per-screen comparison is in `docs/parity/`.

If one of these gets in your way during a show, open an issue: an assumed default is cheap to change.

## Different on purpose

- No account, no sign-in, no cue limit, no update check. Cuebo never uses the network unless you send timecode over it.
- Project files use the `.cuebo` extension and cannot be opened by CuePoints, nor the other way round. Cues move between the two by CSV or TAB export and import.
- Track colour is set in the track dialog instead of a right-click menu.
- A track can be renamed in place by double-clicking its name.
- Settings has a Language section (English, Tiếng Việt) and a default pre-roll for new tracks.
- On Windows and Linux, Cmd shortcuts use Ctrl, Option uses Alt, and Ctrl+Y also redoes.
- No import by OCR.
- On Windows, media on a network share (`\\server\share\…`) is found automatically only when the project file is on the same share. Otherwise map the share to a drive letter, or point Cuebo at the file again. This stops a project file made by someone else from making your computer log in to a server of their choosing.

## Assumed defaults

CuePoints' documentation does not state these; Cuebo uses the values below.

| Setting | Cuebo |
|---|---|
| Offset of a new track | `00:00:00:00` |
| Pre-roll of a new track | 0 seconds |
| Frame rates offered | 24, 25, 29.97 drop-frame, 30 |
| Playhead steps (small, medium, large) | 1 frame, 10 frames, 5 seconds |
| Return to the start point on pause (`R`) | off |
| `,` (to start of track) on a track with pre-roll | goes to the start of the pre-roll |
| Plain mouse wheel over the waveform | scrolls sideways |
| Click on the waveform | moves the playhead, snapped to a frame |
| Closing with unsaved changes | asks: Save, Don't Save, Cancel |
| Audio files accepted | wav, mp3, flac, m4a, aac, ogg |

## Not there yet

- No sound and no timecode output: the playhead runs on a clock until the playback engine lands.
- No cues, cue types, templates, import or export.
- One media slot per track (audio). The project file already has room for the other two.
- Always jumps to the start when changing tracks; track numbering display, track duplication, Edit All Tracks, Skip to End and waveform height are not available.
- Shortcuts cannot be reassigned.

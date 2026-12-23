# Architecture

How Cuebo is put together today, and where the parts that are not built yet will go.
The design this follows is the spec in
[`superpowers/specs/`](superpowers/specs/2026-12-15-cue-timecode-app-design.md)
(Vietnamese). For building and testing, see [development.md](development.md).

## The parts

```
┌────────────────────────────── app window (webview) ──────────────────────────────┐
│  panels, timeline, shortcuts                                                     │
│        │                    │                          │                         │
│  document store       project lifecycle           transport hooks                │
│  (edits, undo)        (open, save, recents,                                      │
│                        media cache)                                              │
│        └──────────┬─────────┘                          │                         │
│              Backend port                         Transport port                 │
└───────────────────│────────────────────────────────────│─────────────────────────┘
                    │ Tauri commands, dialogs,           │ the audio engine, or a clock
                    │ window events                      │ in the page without one
┌───────────────────▼──────────────────────────┐   ┌─────▼───────────────────────────┐
│ shell crate `cuebo` (app/src-tauri)          │   │ audio engine `cuebo-engine`     │
│   commands, macOS menu, settings file        │   │   playback, timecode out and in │
│        │                  │                  │   │        │                        │
│ `cuebo-project`     `cuebo-media`            │   │   `timecode` crate              │
│ .cuebo read/write   decode, waveform peaks   │   └─────────────────────────────────┘
│ templates, backups                           │
│                                              │
│ `cuebo-exchange`: CSV and TAB tables         │
└──────────────────────────────────────────────┘
```

| Part | Where | What it owns |
|---|---|---|
| Interface | `app/src` | Everything on screen, the project while it is open, undo. React 19, TypeScript, Zustand, i18next. |
| Shell | `app/src-tauri` (crate `cuebo`) | The windows, the 54 commands, the settings file, the log, the macOS menu, the video server. Tauri 2. |
| `cuebo-project` | `crates/project` | The `.cuebo` file: model, rules, reading, writing, finding media. Cue type templates. Backup files and how many are kept. |
| `cuebo-exchange` | `crates/exchange` | Reading and writing the CSV and TAB tables of import and export: text encodings, the separator, size limits. Knows nothing about cues. |
| `cuebo-media` | `crates/media` | Decoding audio (Symphonia), reducing it to waveform peaks, reading the samples of one stretch for a deep zoom, finding LTC in a file, and choosing which channels are music. |
| `cuebo-engine` | `crates/engine` | Playback to the audio device, LTC locked to the music, MTC and Art-Net out. Timecode in: LTC, MTC and Art-Net readers (`inputs/`) and the chase logic (`chase.rs`) that locks onto the incoming timecode, rides out dropouts and moves the playhead in Chase. |
| `timecode` | `crates/timecode` | SMPTE maths, LTC encode and decode, MIDI Timecode, Art-Net timecode. No I/O, no dependencies. |
| `cuebo-osc` | `crates/osc` | OSC 1.0 messages: writing one, reading packets from the network with fixed limits, and reading the text of a cue's OSC cell. No I/O, no dependencies. |
| `tc-probe` | `crates/probe` | The Phase 0 hardware probe. Throwaway code, kept apart from the app. |

The Rust crates under `crates/` know nothing about Tauri, so they can be tested and
reused without a window. `cuebo-project` already depends on `timecode`, for the frame
rates and the 24-hour limit; `cuebo-engine` uses it to send and to read timecode.

## Two ports

The interface reaches the outside world through two interfaces and nothing else.

### `Backend` (`app/src/backend/port.ts`)

Files, dialogs and the window: open, save and back up a project, analyse a media file,
read and write a CSV or TAB table, list, load and save templates, load and save settings,
the file and folder pickers, files dropped on the window, the window's close request, and
its title. The shell has sixteen commands for this: `project_open`, `project_save`,
`project_backup`, `backup_folder`, `media_analyze`, `media_scan_ltc`, `media_scan_ltc_cancel`,
`media_window`, `media_window_cancel`, `table_read`,
`table_write`, `templates_list`, `template_load`, `template_save`, `settings_load`,
`settings_save`. Two more go to the log: `open_log_folder` (**Tools > Open Log Folder**)
and `log_page_error`, which `shell/pageErrors.ts` calls for each uncaught error or
rejection of the main window's page (the video window logs none). The shell writes it as
`Cuebo page error: <message> | <frame> | <frame> | <frame>`, with the home folder as `~`,
other folders left out but for a known file name, the account name as `~`, at most 2 KB a
line and 20 lines a minute; the lines it leaves out are counted on the next one.
Tauri turns their snake_case arguments into camelCase on the page's side;
`backend/tauri.test.ts` checks every call against the Rust signatures.

Two of the methods deal with LTC recorded in a file:

- `analyzeMedia(path, excludeChannels)` returns the waveform and, when no channel is
  excluded, an `ltcHint` (channel, timecode at the start of the file, frame rate) from the
  first 30 seconds.
- `scanLtc(path, signal)` reads the whole file and returns an `LtcReport`: for each channel
  that holds LTC, its runs, the measured frame rate and an offset suggestion. Aborting
  `signal` sends `media_scan_ltc_cancel` for that scan. The dialog reads two files at a time.
- `readWindow(path, excludeChannels, startFrame, frames, signal)` returns raw mono samples for
  the waveform at a deep zoom (step 8 of *Media and the waveform*). Aborting `signal` sends
  `media_window_cancel`.

| Implementation | Used | Behaviour |
|---|---|---|
| `TauriBackend` | in the desktop shell | Calls the shell's commands and Tauri's dialog and window APIs. |
| `MemoryBackend` | in tests, and in a plain browser (`pnpm --dir app dev`) | Keeps "files" in memory. Tests script what the dialogs return. |

`getBackend()` picks one at start-up by asking whether the page runs inside Tauri.
Nothing outside `app/src/backend/` imports `@tauri-apps/api`.

### `Transport` (`app/src/transport/port.ts`)

The playhead: load a track, play, pause, seek, and a state the interface subscribes to
(status, position in samples, sample rate, which engine). Position is relative to the
first sample of the audio and is negative during the pre-roll.

There are two implementations. `createEngineTransport` drives the audio engine, and the
position comes from the audio device's own clock; while the engine chases incoming
timecode its state says `driver: "chase"`. `createMockTransport`, used when there is no
engine (a plain browser), is a playhead advanced by the page's clock, in silence.

The engine transport loads a track with the shell command `transport_load`, which carries
the next track and the end action too, as the flat keys `next` and `endAction`. An end
action of Stop, or either key missing, means no next track. `transport_set_next` is still
sent when the next track or the end action changes without a new load.

Any change to the loaded track goes as `transport_edit`. With only a new offset or frame rate
the music plays on and the engine keeps its next track; with anything else the engine loads the
track again and goes on at `resume`, when the page sent one. When the engine has already moved
on to the next track, it only answers the seq, and the page then follows it there.

## The project in memory

`app/src/document/` holds the open project as one immutable value, `ProjectDocument`
(tracks, cue types, cues), inside a Zustand store.

- **Every edit is a pure function** from one document to the next (`tracks.ts`,
  `cueTypes.ts`, `cues.ts`). The
  store applies it and pushes the previous document onto the history.
- **Undo** (`history.ts`) is three lists: past, present, future. It keeps the last 200
  steps. An edit made of several changes (dropping ten files) is one step.
- **Unsaved changes** are detected by identity: the history remembers which document
  value is on disk, and the project is dirty when the present one is a different value.
  Undoing back to the saved state makes the project clean again.
- **Follow-on cues** are placed here. After each edit, `followers.ts` works out where every
  follower cue goes from the cue it follows, and the result is stored in the cue's `frame`.
  So the Rust side never needs to know about `trigger`: it reads and writes frames only.
- **Selection** (the selected track and the selected cues) is in the store but outside
  the history, so undo does not move it unless what was selected goes away. The cue
  selection only ever holds cues that are listed: on the selected track, of a shown type.

What is *not* in the document: where the file is, which media could not be found, the
analysed waveforms, open dialogs, solo and the cue cell being edited, the last backup.
Those are session state (`project/session.ts`, `project/mediaCache.ts`, `panels/ui.ts`,
`cues/session.ts`, `project/backup.ts`) and are never saved or undone. Hidden and locked
cue types, on the other hand, are part of the document.

## Cut, copy and paste

Mod+C, Mod+X and Mod+V are not shortcuts in the key map. `cues/clipboard.ts` listens to
the page's `copy`, `cut` and `paste` events, which both the keys and the macOS Edit menu
send. It leaves them alone on the start screen, while a dialog is open, and in a text
field, where they belong to the text.

- **Copy** puts two forms on the clipboard: `application/x-cuebo-cues+json`, a clip with
  each cue's distance from the first, its type's name and colour, and the frame rate; and
  `text/plain`, the same cues as tab-separated rows with the export columns, for a
  spreadsheet. Some systems keep only the text, so the last clip copied in the window is
  kept and used when the text matches it.
- **Paste** checks every field of a clip before using it, since the clipboard holds what
  any program put there. The first cue lands on the playhead of the selected track. Cues
  that would fall outside the track, onto a cue of their type, or into a type that is
  hidden, locked or out of solo are left out and counted in a message.
- **Cut** copies only the cues that can be changed, then deletes them in one undo step.

## Opening, saving, closing

`project/lifecycle.ts` is the only place that sequences these. It asks the unsaved
question, calls the backend, resets the document store, updates the recent list and
sets the window title.

- **Close.** The shell does not close the window on its own. The page receives the
  close request, asks about unsaved changes if there are any, and only then lets the
  window go. On macOS, *Quit* in the menu is replaced with an item that sends the same
  close request (`src-tauri/src/menu.rs`), because the stock item quits the process
  without asking the page.
- **Menu keys.** The macOS menu's items for page commands go to the page as `menu://item`.
  Their keys follow the key map: at start and after each change in Settings the page sends
  them with `menu_set_accelerators`, which refuses an item or a key it does not know.
- **Menu ticks.** **Tools › Enable Note Overlay** and **Tools › Media Line-Up** are ticked
  from the page: it sends their state with `menu_set_checked` whenever it changes. The system
  flips a tick when the item is clicked; the shell flips it back before telling the page, so a
  click the page refuses (a dialog open) leaves the tick as it was.
- **Open with.** The installers declare the `.cuebo` type; on Linux the deb and rpm add a
  MIME type of their own (`linux/cuebo.xml`) and refresh the system's lists after install and
  removal. The shell (`src-tauri/src/opened.rs`) keeps the `.cuebo` files it is asked to open,
  from its own arguments at start, from those of a second start (`tauri-plugin-single-instance`,
  registered first in `lib.rs`, which also brings the window to the front) and, on macOS, from
  `RunEvent::Opened`. It tells the page with `project://open-requested`, and the page takes them
  with `project_open_requested`, so that the files given at start wait until it listens. The
  page opens the first one as **Open…** does; in Show Mode it asks first. A file asked for while
  another open, new project, close or quit is under way is not opened, and a notice says so.
- **Save As** with a typed name that lacks `.cuebo`: the save dialog only confirmed
  the name as typed, so the shell is asked to create the file and to refuse if one is
  there (`exists`); the dialog then opens again on the full name, where the system asks
  about replacing.

## Media and the waveform

1. A track names an audio file by path. When a track appears in the list (a project is
   opened, a track is added), the media cache asks the backend to analyse its file.
   Tracks that share a file share the result.
2. The shell decodes the whole file on a blocking thread (`cuebo-media`) and reduces it
   to one minimum and one maximum per 256 sample frames, with the channels mixed to
   one.
3. The result crosses to the page as raw bytes, not JSON: a 24-byte little-endian
   header (sample rate, channels, frame count, frames per bucket, bucket count), then
   the minima and the maxima as 32-bit floats, then a 15-byte tail with the LTC hint
   (step 5). An hour of audio is about 5 MB.
4. The page builds coarser levels from that (`timeline/peaks.ts`) and paints the
   waveform on a canvas (`timeline/paint.ts`) at whatever zoom is asked for.
   `timeline/geometry.ts` holds the maths between samples and pixels, without any DOM.
5. While it analyses, and when no LTC channel is excluded, the shell also listens for LTC
   in the first 30 seconds of every channel (at most the first 8). A channel that locks
   becomes the hint in the tail of the result. The page uses it to say that a track
   probably has LTC, and does nothing else with it.
6. A track records the channels that hold LTC in `ltcChannels`. Those channels are left
   out of the mono mix of the waveform, and the same rule (`music_channels` in
   `cuebo-media`) decides what plays and what an audio export writes. The media cache
   key is the path plus the sorted `ltcChannels`, so changing them draws the waveform
   again.
7. `media_scan_ltc` decodes the whole file at its own sample rate, on a blocking thread
   like `media_analyze`, and gives up after 60 seconds if no channel has locked. The
   LTC dialog calls it when the user asks to read the LTC of a track.

8. Once a device pixel of the waveform spans fewer samples than a bucket of the peaks, the
   page asks `media_window` for the raw samples shown and half as much again on each side,
   80 ms after the view stops moving, at most 2^20 frames (4 MB). The shell seeks in the file
   (`WindowReader` in `cuebo-media`: a seek a little before, then decoding on, since MP3 and
   AAC need some audio before the first sample comes out right) and mixes the channels as
   for the peaks. It keeps the reader of the last file open, so an MP3 without a seek table
   is walked through once. The page checks every whole bucket of the window against the
   peaks and draws it only if the lowest and highest values are the same: a window read from
   the wrong place is dropped and logged, and that file is not asked again until it is
   analysed again; so is a file whose read fails for any reason but a cancel. It keeps the last
   two windows. Where a pixel spans at most one sample it draws a line through the samples;
   otherwise a minimum and a maximum per pixel, as from the peaks. The check compares only
   the extremes, so it catches a wrong seek or an encoder delay in music but not a shift in
   silence or a steady tone.

The format of a file is recognised from its content, not from its extension. The
extension list (`AUDIO_EXTENSIONS`) only decides what the file picker offers and which
dropped files become tracks.

An MP4 file's sound starts with the encoder's priming samples, which its edit list (`elst`)
says to skip. symphonia 0.6.1 reads that box and ignores it, so `cuebo-media` reads it itself
(`elst.rs`), only when symphonia opened the file as `isomp4` (mp4, m4a, m4v, mov, whatever
the extension). It takes the first track whose handler is `soun`, and in its edit list the
first edit with a media time: that media time is skipped, and the empty edits (`-1`) before it
become silence in front of the sound. Both are turned from the track's and the movie's
timescale into frames at the rate `decode` runs at. A box that is damaged, missing or strange
(another negative media time, a skip past the track's length or over an hour) leaves the sound
as symphonia decodes it. `decode_frames` drops and inserts those frames, and `probe` gives the
length with them, so the waveform, the LTC scan, playback from memory, the PCM cache and the
audio export all move together; the cache's `FORMAT_VERSION` is 2, so a cache made before is
made again. The test files are in `fixtures/video`, with the commands that made them in its
`README.md`. Later edits are not followed, so the padding at the end of the sound is not cut.

## Long tracks

The engine has two sources of music. A track up to 90 minutes is decoded into memory, as
before. A longer one, up to 4 hours (`StreamConfig` in `crates/engine/src/stream.rs`), plays
from a PCM cache on disk through a block stream. The shell passes the cache folder
(`pcm-cache` in the app's data folder) and the cap from the settings; without a data folder
the engine keeps every track in memory.

- **The cache** (`pcm_cache.rs`): the track decoded once at the engine's rate to a file of
  stereo f32, behind a header with a format version and the key: absolute path, size,
  modification time, the LTC channels left out, the rate. A wrong header or length is no
  cache. It is written to a temporary file and renamed; an error or a cancel removes the
  temporary file, and a full disk is `not enough disk space for the cache`. While something
  plays, writing is held to 50 MB/s. Opening a cache touches its modification time.
- **The cap**: before a build the other caches are trimmed to the cap less the new one's
  size, and to the cap after it; on a full disk everything not kept goes and the build is
  tried once more. Eviction is by modification time, oldest first, and never removes the
  caches held, being made or wanted (the loaded track and the next one). A file that cannot
  be removed, or a cache folder that cannot be read, leaves `Problem::Cache` (the count of
  stuck files, or the error of the folder), which does not stop playback and clears at the
  next trim that leaves nothing stuck.
- **The block stream** (`block_stream.rs`): a loader thread reads blocks of 32,768 frames into
  slots allocated up front, around the playhead (6 s ahead, 10 s while a cache is being made,
  2 s behind). A table of atomics maps each block to its slot, and a slot's version is odd
  while it is written, so a read that saw it change is thrown away. The audio side never
  waits: a block not there yet is silence, counted in `EngineStatus.underruns`, and the music
  fades back in when it comes; the position and the timecode run on.
- **Faults**: a block that fails is tried again; three failures in a row give
  `Problem::Media` (*the cache could not be read*), which clears once every block reads again.
  A load waits at most 5 s for the head of the track before it plays silence.
- **The next track**: its cache is made while the current one plays, at the write limit; if
  it is not ready at the end, the engine changes to it and holds a play until the cache is
  done. `TransportState.play_pending` (`playPending` in the shell) says so, the page shows
  it as *starting*, so Pause stays on and cancels it; a Play or Go sent while a track is
  prepared is held the same way. The progress of the next track is reported too, and the bar
  shows it before the change. A next track that comes with the load is wanted before the
  loader thread starts, so the first trim of the loaded track already keeps its cache; the
  current track is still decoded first.
- **Background builds**: when the next track's build is left (that track or another is
  loaded), it is kept as the one background build (`keep_background`; a new one cancels the
  old). A load, or a next track, with the same file at the same rate takes it back
  (`adopt`) and goes on from its progress; a next track with another file or none, a new rate
  or the shutdown cancels it. A build that ends with nobody wanting it is kept as the spare.
- **Priority**: the `cuebo-load` thread, which decodes and builds caches, lowers itself to the
  lowest priority (`ThreadPriority::Min`; a refusal is ignored), so that it leaves the CPU to
  the music. On Windows it stays at normal priority instead (`decode_priority`): below normal,
  a busy Windows leaves the thread waiting 2 to 4 s for its starvation boost, and a load
  waits that long (#73).
- **Temp files**: a build writes to a temp file it alone made; an error or a cancel removes
  it. A temp file of another run is removed by a trim after `STALE_TEMP` (10 minutes), and at
  any age by a trim to 0: **Clear cache**, and the retry after a full disk.
- **Seeking**: before a `Seek` goes to the core, the control thread pins the target in the
  stream and waits for its blocks, at most 250 ms (`SEEK_WAIT`), so the core and every output
  jump together. A newer seek ends the wait at once, so a drag on the ruler is never held
  back and the last seek wins; so does a block that keeps failing. Every seek is counted,
  also one dropped while chasing (it turns the chase off and does not move the playhead), so
  the waits after it do not give up at once. Past 250 ms the seek is sent anyway and the
  missing blocks play as an underrun. The same pin and wait come before a loop goes to the
  core (at A), when a track whose stream is still held is selected again (at 0), and for the
  last seek once a load is done. The loader reads the next two blocks to play first, then
  the first two of the seek target, then the rest in order (behind the playhead, the nearest
  first). Four blocks (`PIN_BLOCKS`, about 2.7 s at 48 kHz) stay loaded from each of the last
  two targets, and from loop A while the playhead is before B. While chase drives, nothing
  waits (`chase_seek`): a short silence beats falling behind the incoming timecode.
- **A file that does not give its length** (`probe` has no frame count) cannot be cached,
  since the cache is sized up front: it is decoded into memory and refused past 90 minutes.

## Timecode

The `timecode` crate is the reference: frame counts, drop-frame, LTC, MIDI Timecode and
Art-Net. The interface needs the same arithmetic to draw the ruler and the clock
without a round trip to the shell, so `app/src/timecode/timecode.ts` repeats the part
it needs. Both are tested against the same file, `fixtures/timecode-vectors.json`.

The scanner for LTC in a file (`ltc/scan.rs`) sits next to the LTC decoder it is built on.
It is pure: it takes samples and returns runs of frames, the measured frame rate and the
offset that puts the file's first sample at the right timecode. `cuebo-media` feeds it
from the decoder; the page only shows its report. Cuebo does not play the LTC of a file
back: a channel marked as LTC is left out of the music, and the LTC Cuebo sends is always
the one it generates from the track's offset.

With several audio devices, the LTC of slots 2 and 3 is made by an `LtcRenderer`
that runs in the callback of its own device. It reads the `TimeMap` of slot 1, the music
device, which says where the music is at a given time, and keeps a smoother for its own
clock. It turns "this sample reaches the ear at this moment" into a position in the music and
asks the same pure `render_ltc` function for the frame there. When the two clocks are a
sample or more apart it moves the LTC by whole samples; it never resamples the LTC and never
changes the speed of the music on slot 1. The callback takes no lock and allocates nothing.

Music on slots 2 and 3 (plan 20) is not read again there: slot 1's core is the one place
that reads music, and the other slots copy what it plays.

- **The tap.** Just before `mix`, after the volume, the fades, the loop and the sound of
  Media 2 and 3 are in `left` and `right`, the callback of slot 1 copies them into a ring
  for each slot that plays music (`FollowTap`), with a mark for each block: the first output
  frame of slot 1, the count and when it is heard. The ring holds output frames, not
  positions in the music, so a seek, a chase or a change of track needs nothing on the other
  side. A block that does not fit is left out whole, and the reader sees a hole.
- **The follower** (`Follower`, in `slot_follow.rs`) runs in the callback of slot 2 or 3. It
  keeps a smoother for slot 1's clock, from the marks, and one for its own device. For each
  callback it wants the frame of slot 1 heard at the same moment as its own first frame,
  less the slot's **Delay**, and a second-order loop on that phase error sets the ratio of a
  `rubato::Async` sinc resampler (128 taps; its delay of 63 frames of slot 1 is counted in
  the position). The loop is wide (0.5 Hz) while it locks and narrows to 0.01 Hz, so that the
  jitter of timestamps does not reach the pitch. An error over 5 ms, or a clock that breaks,
  fades out in 5 ms and starts again at the wanted frame; a hole fades out and goes on where
  the lock would have been. Every buffer is allocated when the slot opens.
- **The delay D.** A slot can only play frames slot 1 has already made. When a slot with
  music is heard later than slot 1, its **Delay** counted, slot 1 runs ahead by D, up to
  500 ms: the core renders D early, the anchors it publishes say `heard_at + D`, and slot 1's
  own sound goes through a delay line of D before the device. Since LTC, MTC, Art-Net, OSC
  and the video all read their time from the `TimeMap`, they move by D together.
- **When D changes.** D changes only while nothing sounds: stopped, a
  pause whose fade has played out and whose delay line is drained, or a chase holding the
  transport. The core publishes `drained` and the D in effect in its snapshot; the control
  thread sends `OutputDelay` once, while quiet, and the core keeps a new D waiting until the
  line is drained, never cutting one (a Play right after Pause plays on the old D,
  and the new one waits for the next silence). A new D is a new generation. While playing, D
  never changes. The first need of a slot comes from the reported latencies
  (`Health::note_latency`, `first_need`); after that it is measured at each silence from the
  least lead seen over at least a second, and `plan_output_delay` gives
  `D = max(need) + margin` (20 ms and one callback of slot 1), sent when it moves by more
  than 5 ms. A slot not measured yet does not lower D, and D
  goes back to 0 only once no slot plays music. Every transport command is heard D later.
  The chase reads the D the core applied: its lead moves by ΔD, is clamped at
  `MAX_CHASE_LEAD + D`, and it settles for `CHASE_SETTLE + D + lat_1`.
- **Behind.** While playing, a slot whose least lead stays under 3 ms
  for 500 ms, that has a real hole, or that starts again three times in a second on its own
  clock, is `behind`: its music fades out, its follower keeps running muted so its lead is
  still measured, and its LTC goes on. It does not come back while playing; at the next
  silence D rises to fit it (up to 500 ms) and the music comes back at the next Play. A slot
  that would need more than 500 ms stays behind and is left out of D. A slot that opens, or
  whose music is turned on, while playing waits muted and fades in once its lead has been at
  least 5 ms for a second; after 3 s it is behind. Slot 1 does not notice any of it, bit for
  bit. Two cases leave a slot behind for a whole song: a show that never stops (the next
  track, an A–B loop), and Play pressed before D could be worked out.
- **Where the tap is.** The tap takes slot 1's mix after the main and
  Media 2/3 sources, the volume, the fades and the loop, before slot 1's routing: slot 1 can
  carry LTC only while slot 2 plays the music. The **OUT** volume applies to slots 2 and 3
  too; there is no gain of their own. The follower always resamples (rubato `Async`). On the
  silent clock (slot 1 lost) there is no tap and the music slots are silent; D is kept, and
  the silent clock and the next core of slot 1 are built with it. With ±1 ms of timestamp
  jitter a slot stays within about 3 samples and 14 ppm of slot 1.

On a simulated clock (`tests/multidevice.rs`, ±200 ppm, ±100 µs of jitter) the follower stays
within half a sample of slot 1, and the rest after taking out a 1 kHz tone is −109 dB; with
±1 ms of jitter it stays within about 3 samples.

A device that goes away is seen two ways, for every slot: cpal's error callback
(`DeviceNotAvailable`, `HostUnavailable`, `StreamInvalidated`) and a watchdog on the control
thread that takes a callback silent for 2 s (`DEVICE_SILENCE`) for a lost device.
`StreamInvalidated` has its own path (`Health::invalidate`, read with
`Health::invalidated`). A lost device is looked for again by a thread of its own,
`cuebo-devices` (`device_watch`):

- It runs only while the engine says a slot is missing its device (slot 1 not connected,
  failed or with no device, or slot 2 or 3 lost or failed), once a second (`WATCH_EVERY`),
  or while the LTC input of timecode in has lost its device, and only reads the names of
  the output devices (and of the input devices), never their configurations, which on ALSA
  would open each PCM. When there is nothing to look for it sleeps on a condvar. It posts
  what it finds (`Found`) to the engine's mailbox as `Message::DeviceFound`; dropping the
  engine stops it.
- The engine tells it what to look for (`Wanted`) after each change of a slot's state: the
  name slot 1 waits for while it is `NotConnected` or `Failed`, the names of slots 2 and 3
  while they are `Lost` or `Failed`, the names open on the other slots (`outputs_in_use`),
  and `default_output` while slot 1 is on System default with no device. A name is told
  once; a name that still fails is asked for again, so a device that is listed but does not
  open is tried once a second.
- The control thread opens a device only when a name it waits for is there, so the slow part
  (reading the configuration, building the stream) runs only when there is a device to open.
  A name matches exactly first; failing that, the same name without the suffix that
  `unique_names` adds to equal names, when only one device has it and no other slot uses it.
- For System default with no device, the thread reports `Kind::DefaultOutput`: on Windows
  and macOS when `default_output_device()` gives a device (which opens nothing), on Linux,
  where ALSA always has a `default`, when the list of output names changes.
- Slot 1 has a state of its own, `MusicSlotStatus` in `EngineStatus.music_slot`: `Running`,
  `NotConnected` (the chosen name is not listed), `Failed` (listed, but it will not open) or
  `NoDevice` (System default and no output device listed). Which of the first three is
  decided with `DeviceNames::outputs()`, not `list()`. The control thread no longer lists
  the devices on a beat: `list()` is for Settings and for an open the user asked for.
- Slot 1 lost (`device_gone`) while stopped goes the old way: `reopen(None)` halts the
  transport where it was and moves to the silent clock. When the device is found while
  stopped, it is opened at that position, Stopped. Lost while playing or chasing, it runs on,
  as below.
- `StreamInvalidated` on slot 1 (a new system default on Windows, a new sample rate) opens
  the chosen device again at once, without waiting for the watch, also on System default.
  Stopped, it halts the transport as `reopen` does; playing, it runs on as below. Invalidated
  again within `WATCH_EVERY`, it is taken
  as lost instead, so it is opened at most about once a second. Slots 2 and 3 do the same in
  `ltc_tick`, and `open_ltc` opens by name without listing the devices: "no output device is
  named" makes the slot `Lost`, any other error `Failed`.
- Slot 1 lost while playing or chasing does not stop the transport. `run_on_silent` builds
  the silent clock with the delay D already applied, seeks it to where the old path is heard
  at that moment (its smoother, clamped in the A–B loop), and sends `RunOn`. A Load with
  Play (a GO) or a Seek sent while the device stood still is run from where it asked, not
  from the old path; a Load alone is not run on, and a Pause is kept. The LTC slots on other
  devices are not opened again: each gets `LtcCommand::Clock` with the new map, then a new
  feed, and MTC, Art-Net and OSC a new feed, once the new core has applied its place
  (`clock_after`); an LTC slot keeps the old line while the time it renders for is still
  before the new core's first playing block. The music slots get a new follower and join
  again. When the device is back, it is
  attached in two phases. Its stream is opened into `Control.incoming` (`attaching()`) while
  the old clock still drives every output; at the first tick it reports a latency, or after
  200 ms (`ATTACH_WAIT`) with none, it is installed at the place the old clock reaches when
  its first block is heard (from the new core's timestamps), or, while Chase drives, at the
  place the incoming timecode gives for that moment (`chased_from`), with Play, and the
  music comes in by `Attach` with the 5 ms ramp. A stream lost, invalidated or with no
  callback in those 200 ms is let go: slot 1 is lost again and looked for again.
  Until the new core has applied that Seek and Play, `playing()` and `quiet()` keep the
  state it is meant to have, so no D is planned and no second Play goes out. A device chosen
  by hand while playing still halts.
- The settings are never written because of a lost device: the chosen name and its routing
  stay, and the routing is sent again when the name matches. The shell writes one line to
  its log (`log::line`: standard error and `cuebo.log`) for each change of state of slot 1 or of an LTC slot, from the pure
  function `device_log(before, after, ltc_devices)` in `app/src-tauri/src/audio.rs`; the same
  state again (a `Failed` device tried every second) writes nothing, and a slot switched on
  with its device missing writes its *not connected* line.
- The LTC input of timecode in is looked for in the same way (T1c). A source that reports
  `InputProblem::InputDevice` and has an `input_device()` name puts that name in
  `Wanted.inputs`; `Found { kind: Input }` makes the control thread call
  `source.reopen(device)` with the name found, which may be another label for the same
  device. The LTC source closes its dead stream first, opens the device on its channel
  again, and keeps the new label. One that still fails is asked for again, so it is tried
  once a second. A source on the default input has no name and is not looked for.

An A–B loop belongs to one track and is held by the engine in that track's samples
(`Engine::set_loop`). The core goes back from B to A on the sample, inside the callback and
with no fade; each jump is a new generation, so the LTC starts again at the first frame edge
after A and MTC, Art-Net and the other LTC slots relocate at once. The callback publishes an
anchor for each jump in its buffer, and the `TimeMap` keeps the recent anchors in a fixed
array of 400, by time: an anchor less than 10 ms after the one kept before it takes its place,
unless that one is a break. The senders read the anchor in effect a few milliseconds ahead
(`in_effect`), and an LTC slot follows each jump that falls inside its own buffer, so a loop
shorter than a buffer is followed jump by jump. A reader looks back from the newest anchor only
as far as the time it asks about, so its cost grows with the output delay, not with the array.
The kept anchors reach at least 2.4 s back, even with a jump every frame and buffers of 128
samples; with a longer output delay the oldest anchor kept is taken, so a jump can be told
early by what the delay is past that. Each anchor carries B of the loop when B is still ahead
of it: an output that runs ahead of what the music has rendered holds at B until the jump is
published, so nothing past B goes out. A loop set behind the playhead holds nothing back, and a
loop cleared lets the outputs go on when the music after the clear is heard. One render keeps
at most 15 jumps; with a loop so short that a buffer holds more,
the outputs skip the earlier rounds of that buffer (they hold at B) and never play past B. A
load or the switch to the next track ends the loop on the audio side; the engine sends it again
when its track is loaded again, but not to the next track, even one with the same id. B is held
before the end of the track, a span shorter than a frame is refused and forgotten, and chasing
timecode turns the loop off.

A track's timecode is always derived, never stored as text:

```
frame at a sample   = floor(sample × rate ÷ sample rate)
timecode frame      = frame at the playhead + the track's offsetFrames, wrapped at 24 hours
```

with the rate as an exact fraction (30000/1001 for 29.97), so nothing drifts.

## Level meters

The meters show what goes out on each channel of a device slot. The peak is taken after `mix`,
so the routing, the volume, the LTC level, **Mute** and **Mono** are in it: in `Core::render`
for slot 1, the silent clock included, and in `LtcRenderer::render` for slots 2 and 3, after the
LTC is written. Each block takes the highest absolute value of each channel in a local and
writes it once into that channel's `AtomicU32` with `fetch_max` on the `f32` bits
(`meter.rs`), which order as the numbers do for values of zero or more. The callback takes no
lock and allocates nothing; `tests/no_alloc.rs` covers the metered path. The array of a slot is
made when its device opens, with that device's number of channels, so a new device brings its
own count.

`Engine::take_levels` reads every array with `swap(0)`: each peak is the highest since the last
read, and 0 when nothing sounded. A slot that is switched off is not in the list; one that is on
but not open reports zeros with `live: false`; one on the device of slot 1 reports the peaks of
slot 1. Slot 1 is `live` only on a device, not on the silent clock.

The shell's `meter_watch(on)` starts or stops one thread, `cuebo-meters`, that reads the levels
every 33 ms and sends `meter://levels` to the main window alone, as
`{ slots: [{ slot, live, peaks }] }` with the peaks linear and rounded to four places. A second
`on` while it runs starts nothing; `off` returns once the thread has ended, and a start
meanwhile waits for it. When the main window closes the thread is told to stop without waiting
on the main thread. An empty list is sent once, not at every tick. The page asks for levels
only while a meter is on screen and the window is not hidden (`app/src/meters/useMeters.ts`);
each strip keeps the highest peak of the reports since its last animation frame, and
`levels.ts` turns it into dB, holds the peak mark 1.5 s and lets the bar and the mark fall
20 dB a second.

## OSC

The `cuebo-osc` crate (`crates/osc`) is pure, like `timecode`: it writes and reads OSC 1.0
messages (whole numbers, numbers with a decimal part, text, yes and no) and nothing else. It
reads a packet with fixed limits: 1024 bytes, 16 arguments, 256 bytes for the address and for
a text, bundles in bundles 4 deep. A length that a packet only claims is compared with what
is left before anything is cut, and nothing is allocated for it.

The text of a cell is read in two places, `crates/osc/src/syntax.rs` and
`app/src/osc/syntax.ts`. So that they cannot drift apart, both are tested on the same
`fixtures/osc-vectors.json`, as the timecode maths are on `timecode-vectors.json`. The same
file holds the cases of the names in braces, which only the interface replaces
(`app/src/osc/placeholders.ts`).

The interface owns the cues, so it works out what each track sends (`app/src/osc/events.ts`):
a list of a sample and a text for each cue that has a message. It sends the list of the loaded
track and of the next one to the engine with `osc_set_events(trackId, events)` whenever the
cues, the types or the loading change (`app/src/osc/sync.ts`). The shell
(`src-tauri/src/audio.rs`) reads each text with `parse_cell`, picks its destination (a
`[name]` wins over the place the interface gave), encodes it, and counts the cells it refuses.
It keeps the texts, so that new destinations in the settings send them again with their new
places. The engine does not know cues: it gets a sample, a destination and the bytes of each
message (`crates/engine/src/outputs/osc.rs`). Its sender follows the same time map as the
timecode outputs and sends each message as one datagram when the audio side reaches its
sample, moved by its destination's offset. A jump over a cue does not send it, and a jump back
under half a second sends nothing again, unless a loop made it: the time map marks those, and
each round sends its cues. The time map also keeps where each break began, so a cue
just after a Play or a seek is not taken for one that was jumped over. After a break of the same
track, or a new track loaded on a clock the sender already follows, after another track or
after none, a cue heard at most 150 ms (`LATE_MAX_MS`, `outputs/sender.rs`) before the sender
sees the new anchor is still sent, late; an earlier one counts as jumped over (#77, #82). A
switch at the end of a track goes on from the next track's first sample instead.

The state of the A–B loop is not timed (`app/src/osc/loopState.ts`): the interface sends it
with `osc_send_loop_state` on each change, at most once in 100 ms. The shell encodes
`/cuebo/abloop/state` and keeps the last one, and gives it to the engine only while its box is
ticked. The engine sends it at once through the same sockets as the cues, with their counts and
Mute, and again when the sockets open anew or Mute is turned off. The other status messages
(playing, volume, chase) go the same way: the interface sends them with `osc_send_status`, at
most once in 100 ms for each, and the shell keeps the last of each next to the loop's state.
`osc_send_loop_state` is unchanged.

OSC in is the shell's (`src-tauri/src/osc_in.rs`): a UDP socket on the interface and port of the settings, read into a
buffer of 1024 bytes. A command that passes the checks leaves the shell as the event
`osc://command` (`app/src/osc/commands.ts` listens), and the interface runs it as it runs a
key, with its own sequence numbers. The engine takes no transport command from the network.
The socket is read through `UdpReader` (`crates/engine/src/udp.rs`), as Art-Net timecode in is:
it waits with mio until a packet is there, because on Windows a packet that comes just as a read
timeout (`set_read_timeout`) ends can be lost, and nothing counts it.
`/cuebo/system/ping` and `/cuebo/system/version` never reach the interface: the shell answers
them from the listening socket, to the source address and port, once they pass the checks,
and neither Send OSC nor Mute OSC applies (`reply_of` in `osc_in.rs`). A packet gets one answer
at most, so a bundle of questions cannot turn into a burst; a `version` with an argument is an
answer, dropped, so that two Cuebos do not answer each other for ever.

## Video

The engine does not decode video. A `<video>` element of the web view plays the file, muted,
and is moved to follow the position the engine reports. In the code today:

- `app/src/video/clock.ts`, pure functions: `videoTarget` says what the video should show at a
  given moment (black, or a time in the file, playing or held), from the last transport state,
  the slot's offset, the length of the video and of the music. Black before the video starts
  (in the pre-roll too, unless the offset is negative), the last frame of a video shorter than
  the music, the frame where the music ends for a longer one. Stopped at position 0, it is black
  unless the offset is negative; then it is the frame at −offset, where the music will start.
  A sample rate of 0 or a time that is not a finite number gives black, never a seek. `correction` says whether to seek or to start or stop the
  element: at once when it is more than 80 ms off, after five calls in a row between 40 and
  80 ms, and never under 40 ms.
- `app/src/video/NotesOverlay.tsx`, the note of the cue just passed, and Settings > Video
  (`video` in the settings file).
- `app/src/video/sources.ts`, `useVideoServing`: asks the backend to serve the file of every
  video slot of the open project (`serveVideo`), and stops serving a slot whose file is
  removed (`unserveVideo`). A path that was not found when the project opened is never
  handed over. Opening a project clears the table, as the shell forgets its own then; closing
  to the start screen and starting a new project clear it too, and first ask the shell to
  forget its own (`clearVideos`, `video_clear`), since only the page knows of those. The shell
  runs commands side by side, so the page sends serving, `video_clear` and opening a project
  one at a time (`replacingVideos`): a serve asked for before a clear cannot land after it,
  and one asked for while a project opens never reaches the shell. The page only plays the
  address `serveVideo` gives back.
- `app/src/video/VideoView.tsx`: `VideoPicture`, one `<video muted playsInline>` that reads no
  store, so the video window draws it too, and `VideoView`, which feeds it in the main window.
  On every animation frame it reads the transport and, through `videoTarget` and
  `correction`, seeks, plays or pauses the element. While the music stands still and the
  picture is right, it looks at the element only every 250 ms, but a seek or a Play is met at
  the next frame. `stepVideo` does not seek while the element is still seeking or has no
  current frame (`readyState` under `HAVE_CURRENT_DATA`), nor within 100 ms of its last seek
  (`SEEK_INTERVAL_MS`): a slow decoder reports the new `currentTime` before the picture, and
  measuring drift from it would seek again and again. An error inside a frame is logged once
  and the loop goes on. After a playback error it stops until the address changes. The clock
  counts from the transport's `heardAtMs`; without one, from the moment of reading.
- `transport/engine.ts` keeps the engine's last word on when a position is heard, and pairs
  every position it shows with the moment that line gives it: the engine's own, a guess
  between events, or the start of a play or a seek it holds while the sound catches up. A seek
  or a load forgets it until the engine answers, and outside playing it is `null`.
- `heardAtMs` in the engine's transport state: while playing, the time on the system clock at
  which `positionSamples` is heard at the output of the music device, `null` otherwise. The
  engine takes it from the smoothed line of the music device's clock (the `Smoother` over the
  anchors of the `TimeMap`), so it does not shake with the callbacks. The offset between that
  clock and the system clock is read again at each report, because the monotonic clock stops
  while the machine sleeps and the system clock can be set. Right after a seek or a play it
  comes from the first anchor of the new sound. While chasing it is still the music device's.

The files come from a small HTTP server of the shell on 127.0.0.1 (`app/src-tauri/src/video.rs`
and `video/server.rs`), the same on the three systems. WebKitGTK hands a media URL to
GStreamer, which cannot read a custom scheme, so a scheme of Cuebo's own would not play on
Linux; the project owner chose this server for all three on 17 December.

- `video_serve(trackId, slot, path)` registers the file of a slot and returns
  `http://127.0.0.1:<port>/<token>/<trackId>/<slot>?v=<n>`: no path in it, the track id
  encoded. `v` goes up on each registration, so that the web view does not keep an old copy.
  The call is refused with `io` when the server could not start, and with `invalid` for a file
  that is not a video. `video_unserve` forgets a slot, and `video_clear` every slot.
- The port is chosen by the system at start-up, and the token, 128 bits from the system's
  random source, is made fresh at each start.
- Without a `Range` header the whole file is sent, in pieces of 64 KiB; with one, the part
  asked for (206). Connections are kept alive.

The video window is a second web view of the same app (`?view=video`), with its own
capability, `capabilities/video.json`. It hears the same transport events, and gets from the
shell, through `video://cues`, only what its overlays need: the cues' frames, numbers, labels
and notes, the colours of the cue types, the address of the video and the overlay settings.
The shell checks that feed: unknown fields are refused, the address must be one it serves,
times must be finite, and it takes at most 20,000 cues, 256 cue types and 4096 bytes in each
label, note or file name; a feed over a limit is refused whole. So the page
(`app/src/video/feed.ts`, `fitFeed`) cuts the feed down to those limits first and says so once
per track (`video.feedTrimmed`). The page sends a feed 100 ms after a change and checks every
second; a send that fails is sent again at the next check, and its error is shown once until
a send works again. The shell keeps the last feed and transport state for a window that opens
later (`video_window_state`), and forgets the feed when the window closes, since it may name
videos no longer served.

The main window calls `video_window_open`, `video_window_close`, `video_window_feed` and
`video_monitors` (the screens, with the main one marked; the page has it in
`windowBridge.ts` but nothing calls it yet). The video window calls only `video_window_state`
(the last feed, the last transport state and whether it is in full screen) and
`video_window_set_fullscreen`. With `video_serve`, `video_unserve` and `video_clear` these
are the shell's nine video commands.

`video_window_open` builds the window once: two calls at once find the window the first one
built, and in the page a second press while an open or close is still running does nothing
(`toggleVideoWindow`); whether the window is open changes only when the shell says so
(`video://window`). A failure to open or close it is shown as a message. When the system
changes full screen on its own (its button or keys), the shell notices it as the window moves
or resizes and tells the window through `video://fullscreen`. The window's place, in physical
pixels, and whether it is in full screen follow the window as it moves and are written under
`video.window` in the settings file when it closes; the next open uses them. A settings file
that cannot be read is not written over.

## Settings

`settings.json` in the system's configuration folder for `io.github.nautiam.cuebo`:
language, the recent list, the defaults for new tracks, whether the playhead returns to
the start on stop, the Cues, Tracks, Backup and Shortcuts sections, the layout
(Timeline Breakdown on or off, the waveform's share of the height), Audio Output, the
timecode out and in, OSC, and Video (the Notes Overlay, what the video window shows, and the
video window's place). The shell reads and writes it
(`src-tauri/src/settings.rs`). A missing file loads as the defaults; a file that is there but
cannot be read makes `settings_load` return an error, and Cuebo then does not write over
it. Values out of range are put back to
their defaults, and a file that cannot be parsed is moved aside as `settings.bad.json`
so that the next save does not destroy it.

## Templates and backups

- **Templates** are files in `Documents/Cuebo/Templates` (`crates/project/src/template.rs`,
  format in [project-file-format.md](project-file-format.md#templates)). The page lists,
  loads and saves them by name only; the shell turns a name into a path and refuses a
  name that is not a safe file name on every system.
- **Backups** are timed by the page (`project/backup.ts`), which knows when the document
  changed. The shell writes the copy (`project_backup`) into the backup folder through a
  temporary file and then deletes the oldest copies of that project name beyond the number
  to keep (`crates/project/src/backup.rs`). Only files named
  `<name> YYYY-MM-DD HH.MM.SS.cuebo` are ever deleted. `project_open` says when an opened
  file is a backup in that folder (`backupOf`), and the page then treats it as an unsaved
  copy of that project.

## Security choices

A project file can come from someone else, so opening one is treated as reading
untrusted input.

- **The window loads only what is bundled.** The Content-Security-Policy is
  `default-src 'self'`, with inline styles, `data:` fonts and images, and the IPC
  channel as the only additions. No remote scripts, no `eval`. Videos are the one
  exception: `media-src` also names the video server, with its port. The port is known only at
  start-up, so the shell adds exactly `http://127.0.0.1:<port>` to the policy then; the file
  itself has `media-src 'self'`.
- **Few permissions.** Each command is declared in `src-tauri/build.rs`, so a window may call
  only those its capability lists. Besides 52 of Cuebo's 54 commands, the main window may
  listen to events, set its title, close itself, and show the open and save dialogs
  (`src-tauri/capabilities/default.json`). It has no file-system, shell or network
  permission: every file access goes through a command with a fixed purpose.
- **Videos come from a server on this computer only.** The shell serves the videos the page
  registered from a small HTTP server on 127.0.0.1, on a random port. Every URL holds a
  128-bit token made fresh at each start, and no file path. A request is refused with an
  empty 404 when:
  - its `Host` is not exactly `127.0.0.1:<port>`, which stops DNS rebinding;
  - its token is wrong;
  - its track and slot are not registered.

  Other limits:
  - Only GET and HEAD are answered (others get 405); a request with a body gets 400.
  - A request head is at most 8 KiB and 64 lines; a longer or malformed one gets 400.
  - Only regular files with a video extension (`mp4`, `m4v`, `webm`, `mov`) are served, at
    most 512. A link is resolved when the file is registered, the file is checked again when
    it is read, and a FIFO is never opened.
  - At most 16 connections are open at once. A silent one is closed after 15 seconds, and so is
    one whose request head has not arrived whole 15 seconds after its first byte.
  - Tauri's `asset:` scheme stays off, and there is no scheme of Cuebo's own.

  Opening another project forgets every registered video, on its own; closing to the start
  screen and starting a new project forget them through `video_clear`.
- **No network path chosen by a file (Windows).** Opening a path such as
  `\\server\share\file` makes Windows log in to that server, which hands over the
  user's password hash. So a media path on a share is only tried when the project file
  is on the same share, and device paths are never tried (`crates/project/src/paths.rs`,
  deny by default).
- **Unverified paths stay unread.** A path the project named but that was not found at
  opening is remembered as unverified for the session. The page will not ask the shell
  to read it, even if it reappears through undo. Only a file the person picks in a
  dialog becomes trusted.
- **Reading never writes.** Opening a project does not modify it. Saving validates
  first, writes a temporary file beside the target, flushes it and renames it over. Tables,
  templates and backups are written the same way.
- **Imported files are bounded.** A table over 8 MB or 50,000 rows, or one that is not
  text, is refused before it reaches the page; a template is read up to 1 MB and 200
  types.
- **OSC listens only when asked.** Listening is off at first, and then it is on 127.0.0.1,
  this computer only. Reaching it from another computer takes a network interface chosen in
  Settings, and Allowed senders can narrow that to some addresses. Packets are read in a buffer
  of 1024 bytes with the limits of the `cuebo-osc` crate, at most 50 commands a second from one
  address are taken, and a packet that the checks refuse is dropped and counted. A destination
  cannot be the address and port that Cuebo listens on, and a packet from one of the
  sockets Cuebo sends from is dropped, so that it cannot hear itself. A socket bound to no
  interface is known by its port and an address of this computer. No command edits the
  project or turns Show Mode on or off; only the volume and the Notes Overlay change a
  setting, and `/cuebo/project/save` only writes the project to the file it already has.
  Only `ping` and `version` are answered, to the source address and port, after every check
  (not sent by Cuebo, Allowed senders, 50 messages a second from one address), with one
  answer for each packet; an answer is never answered, and a source that is multicast,
  broadcast or port 0 gets none.
- **Allowed senders is not authentication.** It compares the source IP address of a UDP
  packet, which another computer on the network can fake. Listening on a network interface
  is meant for a show network the user trusts.
- **A project cannot choose where OSC goes.** A cue holds only the text of a message. The
  destinations are in the settings of the computer, Send OSC is off at first, and opening a
  project that holds messages says where they would go. With Send OSC on, the messages of a
  project from someone else do go to those destinations once Play is pressed.
- **The video window can change nothing.** Its capability (`capabilities/video.json`) allows
  listening to events and two commands of its own, `video_window_state` and
  `video_window_set_fullscreen`, and none of the project commands; the main window cannot call
  those two. It has no context menu and cannot be reloaded. Quitting closes it with the main
  window.
- **The page cannot be reloaded from inside.** The webview's reload keys and its
  context menu (outside text fields) are disabled, since a reload would drop the open
  project.

## What is not built yet

| Part | Where it will go |
|---|---|
| Export to grandMA2, Hog 4 and Avolites; XML import from grandMA2, grandMA3 and Hog 4 | Phase 2. The exports that exist are in `app/src/exchange`: ChamSys MagicQ, Reaper markers, a grandMA3 timecode XML file, and ETC Eos, sent over OSC on TCP 3037 from the Export dialog. |
| AppImage or Flatpak | After 0.1.0, next to the `.deb` and `.rpm` the *Release* workflow builds. |
| Real-time priority for the timecode threads on macOS | After 0.1.0, through the system call itself; it waits for a real Mac. |

The order is in the [roadmap](roadmap.md).

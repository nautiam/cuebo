# Roadmap

What Cuebo is meant to become, in the order it will be built. Each phase ends with
something that runs. There are no dates: this is a spare-time, open-source project.

The full design, with the reasons, is the spec in
[`superpowers/specs/`](superpowers/specs/2026-12-15-cue-timecode-app-design.md)
(Vietnamese). What has landed so far is in the [changelog](../CHANGELOG.md).

## Where it stands

| Phase | State |
|---|---|
| 0. Hardware probe | The tool is built. Waiting for runs on real Windows and Mac hardware. |
| 1A. Programming | Done in the code: projects, tracks, waveform (down to the samples at a deep zoom), cues and cue types, templates, CSV and TAB import and export, backups, settings, both languages, audio playback, timecode out, channel routing, level meters, the A–B loop, cue types per track, tracks up to 4 hours, the macOS menu bar and the new look. The audio has not yet been measured on real Windows, Mac or Linux hardware. |
| 1B. Running a show | Done in the code: what a track does at its end, the next track read ahead, Show Mode. Tried by script on one Windows 11 computer (see [Open questions](#open-questions)); not yet with real receivers, nor on Mac or Linux. Released in 0.1.0, a pre-release. |
| 2. Console export | In progress: follow-on cues and the audio file with LTC are done in the code. Reaper markers, the export to ChamSys MagicQ, grandMA2, grandMA3 and ETC Eos, and XML import from grandMA2 and grandMA3 are done in the code. Hog 4 and Avolites are not started. |
| 3. Two-way sync | In progress: receiving timecode and chasing it, OSC in and out, reading LTC that is already in an audio file and three device slots are done in the code. A device that goes away is opened again by itself when it is plugged back in, done in the code (plan 22, part 1). Music on slots 2 and 3 is done in the code (plan 20). Running on while slot 1 is lost is done in the code too (plan 22, part 2). The rest is not started. |
| 4. Video | Done in the code (plan 13): the video slots, the video area, the video window, the Notes Overlay and the engine's moment of hearing (`heardAtMs`). Audio in the extra slots, now **Media 2** and **Media 3**, is done in the code too (plan 18). Not yet tried on real hardware. |

## Phase 0: hardware probe

A small command-line tool, [`tc-probe`](tc-probe.md), that plays music on two channels
and LTC on another channel of the same audio device for ten minutes, and can record its
own output through a loopback cable to measure the result.

It answers one question before the audio engine is written: does the audio library
(`cpal`) open the devices and channels a show needs, on Windows and on macOS, without
dropouts? It passes when, on both systems, the device opens with the chosen channel
assignment (a two-channel device included), ten minutes play without an underrun, and
the LTC decodes back without a wrong frame.

## Phase 1: the first usable version

### 1A. Programming a show

| Item | State |
|---|---|
| Projects: new, open, save, recent list | Done |
| Tracks with frame rate, offset and pre-roll | Done |
| Waveform, ruler, zoom, overview | Done |
| Settings, English and Vietnamese | Done: Cues, Tracks, Shortcuts, Backup, Audio Output, Timecode, OSC, Video, Language |
| Installers for Windows, macOS and Linux | Built by CI, unsigned |
| Audio playback | Done in the code; not yet measured on real Windows, Mac or Linux machines (phase 0 and the [hardware checklist](hardware-checklist.md) are still to run) |
| Timecode out: LTC, MIDI Timecode, Art-Net | Done in the code; on one Windows 11 computer, a recorder on the same computer read all three back in tracks of 20 seconds, each frame following the one before, and in a track of 10 minutes (see [Open questions](#open-questions)) (MTC over loopMIDI, Art-Net to `127.0.0.1`, LTC from the loopback of the computer's own output). Not yet measured with real receivers, nor on Mac or Linux (phase 0 and the [hardware checklist](hardware-checklist.md) are still to run) |
| Channel routing on one audio device | Done in the code; not yet measured on real Windows, Mac or Linux machines (phase 0 and the [hardware checklist](hardware-checklist.md) are still to run) |
| Cue types, cues on the waveform, the cue list, Timeline Breakdown | Done |
| Reassigning the playback and cue keys | Done |
| Ctrl+Shift on Windows and Linux where a Mac has Cmd+Option (the two label settings, the large cue moves): Ctrl+Alt is AltGr on many layouts, and Linux desktops take Ctrl+Alt+arrows | Done |
| CSV and TAB import and export | Done |
| Backup, templates | Done |
| Quicker cue editing (plan 14): typing TIME in the cue list, selecting cues with a box, a key for Go to End | Done |
| The A–B loop for rehearsing a part of a track, with its keys, the ruler, and OSC `/cuebo/abloop` (plan 14) | Done in the code; on Windows 11, Art-Net and MTC went back to A without a wrong frame in 104 rounds of a 2-second loop, read on the same computer; the jump of the timecode at each loop not yet tried on a real receiver |
| Level meters for every output channel of the three device slots, on the bottom bar and in Settings > Audio Output (plan 15) | Done in the code; not yet tried on real hardware |
| Cue types shown or hidden per track (project file version 7), **Edit All Tracks…** in the project menu, and a **Track** menu on macOS (plan 16) | Done |
| Tracks up to 4 hours: longer than 90 minutes, the music is read once into a cache on disk and plays from it, with a cache limit and **Clear cache** in Settings > Audio Output (plan 17) | Done in the code; not yet tried on real hardware |
| The waveform down to the samples themselves at a deep zoom | Done |
| The macOS menu bar: **File**, **Track**, **Tools** (with ticks) and **Window** menus, whose keys follow Settings > Shortcuts | Done in the code; not yet tried on a Mac |
| A new look (a dark palette with one orange-red accent, Be Vietnam Pro and JetBrains Mono bundled), a new app icon, and **Tools > About Cuebo** | Done; the icons not yet checked in real installers |
| The cue list, the menus and Settings from the keyboard alone, and track names read by a screen reader | Done in the code; not yet tried with a screen reader on each system |
| Licences in the installers (`LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.txt`, the font licences) | Done |

### 1B. Running a show

| Item | State |
|---|---|
| What happens at the end of a track: stop, play the next track, or go to it and wait; chosen for all tracks and for each track | Done in the code; the three choices were tried by script on Windows 11; not yet with real receivers, nor on Mac or Linux |
| The next track read ahead, so that the change has no gap | Done in the code; on Windows 11, the loopback of the computer's own output had no silence of 1 ms or more at the change; not yet measured on Mac or Linux |
| Show Mode, which locks the project during a show | Done; tried by script on Windows 11, where every way to edit that was tried was refused (what is left is in [Open questions](#open-questions)) |
| Project file version 2 (`endOfTrack`) | Done |
| A *Release* workflow that builds the installers and makes a draft release when a tag is pushed | Done; run on the tag `v0.1.0`: its release has the six installers and `SHA256SUMS.txt` |
| A log file (`cuebo.log`, with **Tools > Open Log Folder**) to attach to a problem report | Done in the code; not yet tried on real Windows, Mac or Linux machines |

Cuebo 0.1.0, 0.2.0, 0.3.0, 0.4.0 and 0.4.1 are published, each as a pre-release. The `tc-probe`
runs are still to come, and the [hardware checklist](hardware-checklist.md) is still to be finished (see
[`releasing.md`](releasing.md), *After 0.1.0*).

## Phase 2: export to lighting consoles

| Item | State |
|---|---|
| ChamSys MagicQ cue export (CSV, imported with Import TC Timings) | Done in the code; the file layout was measured on MagicQ 1.9.8.3, and timecode from a live source has not yet been tried |
| grandMA3 timecode export (XML, imported with Import Timecode; one Goto per cue) | Done in the code; the file layout was tried on grandMA3 onPC 2.5.1.1 |
| grandMA2 timecode export (XML: a sequence and a timecode per track, imported with Import At Sequence and Import At Timecode) | Done in the code; tried on grandMA2 onPC 3.9.63.11 with its own clock; timecode from an outside source not tried |
| ETC Eos: event lists sent over OSC on TCP 3037, from the Export Cues dialog; cues are not recorded | Done in the code; the event lists were tried on ETCnomad 3.3.11.29 on Windows, where MTC from Cuebo over loopMIDI fired the events once the list's Type was set to MIDI by hand; not yet tried on an Eos console |
| Hog 4 and Avolites. The order depends on which consoles are at hand to test with. | Not started |
| Reaper markers | Done in the code; the file layout has not yet been tried on REAPER itself |
| XML import from grandMA2, grandMA3 and Hog 4 | grandMA3 done in the code (a timecode it exported, through Import Cues…; the reading was tried on files from grandMA3 onPC 2.5.1.1); grandMA2 done in the code (a timecode it exported, with an optional sequence file for the cue numbers; tried on files from grandMA2 onPC 3.9.63.11); Hog 4 not started |
| Follow-on cues (trigger and trigger delay columns), project file version 3 | Done |
| Exporting an audio file with LTC: LTC only, LTC on the left, or LTC on the right | Done in the code; on Windows, the exported files (24-bit WAV, 48 kHz, 25 fps and 29.97 DF) were read back by Cuebo itself; not yet checked with another LTC reader or a console, and not yet measured on real Mac or Linux machines |

## Phase 3: two-way sync

- Receiving timecode (LTC, MIDI Timecode, Art-Net) and chasing it: done in the code (see [the user guide](user-guide.md#following-timecode-from-another-machine)); in a short trial on Windows 11, Cuebo locked to MTC at 30 fps that a script sent over loopMIDI, and chased it; not yet tried with real equipment.
- Reading LTC that is already in an audio file: done in the code (see [the user guide](user-guide.md#files-with-ltc-already-in-them)); not yet tried on real files from a show.
- OSC in and out, with OSC and command columns (plan 11, done in the code: see [the user guide](user-guide.md#osc-messages-from-the-cues-and-commands-from-other-machines)). Volume, Notes Overlay, save, ping and version commands, and the status messages (transport, volume, chase, A–B loop), are done in the code too; not yet tried with QLab or a console.
- Several audio devices at once (plan 12): three device slots, where slots 2 and 3 play LTC with their own delay. Done in the code; not yet tried on real hardware. Music on slots 2 and 3 (plan 20): a **Play music** switch for each, a copy of slot 1 resampled to follow its clock, one **Slot N delay (ms)** for music and LTC, and an extra delay of every output when a slot is slower than slot 1. Done in the code; not yet tried on real hardware.
- A device that goes away during a show, opened again by itself when it is plugged back in (plan 22, part 1): done in the code; not yet tried on real Windows, Mac or Linux hardware. The LTC slots and the LTC input of timecode in open again by themselves too.
- The playhead, the timecode and the cues running on while the device of slot 1 is lost, and the music coming back at the right place with a fade-in (plan 22, part 2): done in the code; not yet tried on real hardware.

## Phase 4: video

Plan 13, Media Line-Up in plan 16, and the sound of the extra slots in plan 18. Everything
below is done in the code; none of it has been tried on real hardware yet.

- The two extra media slots per track, **Video 1** and **Video 2** (now **Media 2** and
  **Media 3**), with an offset and a switch to hide them (project file version 6): done in
  the code.
- Video playback in the area below the waveform, muted and following the music within a
  frame: done in the code, not yet measured.
- A video window that can go on another screen, with the timecode and the countdown under the
  picture: done in the code.
- The Notes Overlay (Tools > Enable Note Overlay, Settings > Video) over the video: done in the
  code.
- The moment the engine hears a position (`heardAtMs`), so that the video makes up for the
  delay of the output: done in the code.
- Media Line-Up (plan 16): **Tools > Media Line-Up**, or Ctrl+L (Cmd+L on a Mac), shows a lane
  for Media 2 and Media 3 of the selected track, whether they hold a video or an audio file;
  dragging a slot's bar changes its offset. Done in
  the code; not yet tried on real hardware.
- Audio in the extra slots (plan 18): **Media 2** and **Media 3** take an audio file or a
  video, and their sound plays with the music, with a volume and **Mute** for each slot, in
  the track dialog and in Media Line-Up (project file version 8). Done in the code; not yet
  tried on real hardware.

## After the first release

Left for after 0.1.0:

- **Opening a `.cuebo` file with a double click**: done in the code; the double click itself
  is not yet tried. On Windows 11, starting an unpacked build from the command line
  with a file opened it, in the window already open when Cuebo was running, also with a
  Vietnamese or a relative path; Cuebo asked first with unsaved changes or in Show Mode. A file
  that does not exist was tried on a local build with the fix `fd10db51`: Cuebo said that it
  could not open it and kept the open project; before the fix it said nothing. The
  installers declare the file type (on Linux with a MIME type of its own,
  `application/x-cuebo-project`). Cuebo opens the file it is given, through the system's
  open event on macOS and from the command line on Windows and Linux, asking first about
  unsaved changes, as **Open…** does. A second double click while Cuebo runs opens the file
  in the window already open, passed on by `tauri-plugin-single-instance`.
- **AppImage or Flatpak for other Linux distributions**, with the source of the bundled LGPL
  libraries attached.
- **Real-time priority for the timecode threads on macOS.** The threads that send MTC, OSC
  and Art-Net, and the one that keeps the clock when there is no device, would ask macOS for
  a fixed share of each few milliseconds, through the system call itself (no new crate).
  It waits for a real Mac, since it cannot be checked on Linux.

## Not planned

Left out on purpose, unless the project owner changes their mind:

- Cloud sync, accounts, and permissions for several people.
- Recording rehearsals, reading cues from video (OCR), NDI.
- Reading CuePoints project files. That format is not published; cues move across by
  CSV or TAB.
- Selling, licensing, or holding features back.

## Open questions

Things that need the project owner or real hardware before they can be settled:

- The three probe reports from real Windows and Mac machines.
- On Windows, parts of the app have been operated in trials, through screen automation:
  adding tracks and cues, sending event lists to ETCnomad, sending MTC and opening an MTC
  input over loopMIDI, and exporting audio files with LTC and reading them back. Later
  trials, on Windows 11, sent key and mouse events through the web view's developer tools
  instead: the change of track and Show Mode (below), chasing MTC over loopMIDI, and the
  notices when the MIDI port or the network interface of an output is gone. The app
  has not yet been operated by hand on macOS. In particular, the
  macOS *Quit* fix and the menu shortcuts are untested there, and so are Cmd+Option+L,
  Cmd+Option+P and Cmd+C, V, A, Z, which the macOS menu may take before the page does.
- Cues, import, export, templates and backups were tried by hand in a browser page; the
  desktop build still needs a pass with real dialogs and files on each system.
- The change from one track to the next was tried on a built app on Windows 11, by script,
  with two tracks of 20 seconds: play the next track, go to it and wait, stop, and a change
  of frame rate and offset (25 fps to 29.97 drop-frame). A recorder on the same computer read
  the outputs. MTC, Art-Net and LTC went to the next track's timecode at the change, each OSC
  cue came once, and the music had no gap. Still to try: LTC through a cable or a second
  device, real receivers, longer tracks, three tracks or more, a pre-roll, a change while a
  dialog is open, and Mac and Linux.
- Show Mode was tried on the same build, by script: adding, moving, deleting, cutting and
  pasting cues, editing the cells and the note, undo and redo, and adding, editing and moving
  tracks were refused, and the saved file did not change. Play, Pause, choosing a track, OUT
  and Mute LTC still worked. A second round on that build, stopped and playing, found the
  rest refused too: the LTC dialog, Media Line-Up, the A–B loop, the OSC and COMMAND cells,
  and the first round's edits while the music played. Finding a missing file was refused as
  well, seen while stopped only, since choosing that track stops the music. Still to try:
  dropping a file on the window and the question about LTC that follows, Show Mode coming on
  while a system file dialog is open, and Mac and Linux.
- A track of 10 minutes was played twice on the same build, with MTC, Art-Net, LTC and 600 OSC
  cues on together, and read by a recorder on the same computer. MTC and Art-Net had every
  frame in order, and LTC moved 0.08 ms against Art-Net from start to end. LTC was read from
  the loopback of the computer's own output, not through a cable, and could not be read where
  another program played a sound. The second run had all 600 cues; the first had 599, most
  likely because the recorder lost one. In the second run the longest time between two Art-Net
  packets was 62.4 ms (a frame is 33.3 ms), and 13 were over 45 ms, all within 25 seconds; the
  cause is not known. Still to try: real receivers, LTC through a cable, longer runs, and Mac
  and Linux.
- An A–B loop of 2 seconds went round 104 times on the same build: each cue in the loop was
  sent once in every round, also the one on the last frame before B, and the timecode went
  back to A each time without a wrong frame (Art-Net and MTC). Still to try: LTC over the
  jump, other lengths and frame rates, real receivers, and Mac and Linux.
- Cues in the last 10 ms before a track change, a stop, a Pause or B were tried by script on the
  CI build of `f73e29d9`, with the build of `97fa450b`, from before the fix, as the control. On
  the control, cues in the last 4 ms were lost before a change to the next track (30 of 144)
  and before a track that waits (10 of 54); before a Pause (24 in 119 pauses) and before B, cues
  were lost too, but never the first of those on one frame. On `f73e29d9` none was lost in
  these. Of the 120 pauses sent over OSC to each build, one never reached Cuebo, most likely a
  fault on Windows fixed since. Before a stop at the end of a track neither build lost a cue, so
  that trial settles nothing.
- Pause and then Play within 40 ms, around a track change, was tried 141 times on `f73e29d9`.
  Once in the 141, Play did nothing and Cuebo stayed paused at the start of the next track: most
  likely the two commands changed places on their way to the engine. The same trial on a local
  build with the fix `9d428e1c` ran 470 times: Play was never lost, and the play state that Cuebo
  sends over OSC agreed with the timecode each time. A fault that came once in 141 may still
  hide in 470. Once on each build, a cue 1 or 3 ms before the end of the track was not sent when
  Pause fell on it or just after, a known limit. At one of the 47 changes, in 12 of the 13
  rounds, Art-Net did not send the label of a last frame that lasts 1 ms; its cue was sent in
  all but one of them.
- The track of 10 minutes was played once more, on `f73e29d9`, without reading LTC: all 600 cues
  once, MTC and Art-Net with every frame in order, and at most 34.8 ms between two Art-Net
  packets, with the computer at 35 % CPU in the median. The longer intervals of the earlier
  round did not come back; their cause is still not known.
- The trials of the change of track, the track that waits, the stop, Pause and B were run again on
  the CI build of `8bbd4c32`: every cue came once. Pause and then Play within 40 ms ran one round of
  47, with no Play lost and no cue missing. Cuebo counted all 448 OSC commands sent to it.
- A–B loops of 102 to 469 ms were tried on the same build, by script, 20 seconds each: every cue in
  the loop was sent in every round, in order, at most 1.5 ms from its time. On the control, a local
  build from before the fix, no cue was sent again after the first round; a loop of 602 ms worked on
  both. Still to try: LTC over the jump, other frame rates, real receivers, and Mac and Linux.
- Changing the track being chased was tried on the same build, with Art-Net and with MTC (over
  loopMIDI) in from a script on the same computer: the LTC channel 24 times, and the audio file,
  Media 2 and Media 3 (audio files) 36 times. The chase stayed on each time; the control lost it at
  the second change of the LTC channel. Each change but the offset of Media 2 stopped the track for
  0.1 to 0.3 seconds. After a new LTC channel or audio file it then ran 72 to 161 ms late for up to a
  second, until the chase jumped to the incoming timecode. A cue that fell in the stop or in that
  jump was not sent: 23 of 1,008. No cue was sent twice. Still to try: LTC in, a video in Media 2 or
  3, a real sender, and Mac and Linux.
- The same 60 changes were made again on the CI build of `ac468a1f`, which has the fix for that late
  return. The chase stayed on each time, and the track came back on the incoming timecode at once,
  every cue within 5 ms. It still stopped for 0.1 to 0.3 seconds, and 18 of 1,057 cues, all in or at
  the edge of a stop, were not sent. The LTC channel was also changed 0 to 1 second after the chase
  began to play, 18 times: on time again each time, 9 of 294 cues not sent. A change of only the
  volume of the main file, 26 times, never stopped the track and lost no cue. Still to try: LTC in
  from a real device, a video in Media 2 or 3, the system's file dialog, and the sound itself, which
  was not recorded.
- On the same build, Cuebo counted all of 2,000 OSC commands sent 1 to 61 ms apart by a script on the
  same computer. Commands lost on Windows before the fix had come 0.7 to 3 seconds after the one
  before; only 25 were sent 0.3 seconds or more apart this time, and all were counted. The loops of
  102 to 602 ms sent every cue in every round again.
- Moving the playhead over a video in Media 2 (H.264, 1280x720, 30 fps, 90 seconds) while stopped was
  tried on the same build, with clicks and drags on the ruler, against the build of `8bbd4c32`: the
  picture took as long to come on both, 11 to 23 ms in the median and at most 90 ms. With the video
  standing still, Cuebo itself used 2 to 3 % of one core on both, without the web view. Still to try:
  moving while playing, the video window, other codecs, longer files, two videos at once, and Mac
  and Linux.
- Sending event lists to ETCnomad v3 was tried again on the same build: all eight sends went through,
  one of them to `localhost` with Eos in Blind, and the list held the same three events after the
  last. On port 3032, Cuebo said that no Eos console answered there. The fault on Windows that this
  build fixes is rare, and this trial had no way to notice it, so it shows only that sending works.
  Still to try: a real console, Eos on another computer, and Eos slow to answer.
- Editing cues, changing the OSC offset, and adding and deleting cues while playing were tried on the
  CI build of `a9c95673`, against that of `ac468a1f`, from before the fix for cues lost in an edit.
  With changes at any moment, both sent all of 11,242 cues once. With each change timed to come as 40
  cues at one moment went out, the new build sent all of 47,214 cues once, and the old one lost 970.
  Still to try: two or more destinations, another computer, chasing, a loop, a busy computer, a sound
  device that stalls during the change, and Mac and Linux.
- Code signing: there is no certificate, so the installers warn on first run. It comes
  after 0.1.0.
- Timecode in, OSC with a real console, the second and third audio device, and video on
  each system are in the code and in the [hardware checklist](hardware-checklist.md); none of
  that has been run on real hardware yet.

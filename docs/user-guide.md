# Cuebo user guide

Tiếng Việt: [vi/huong-dan-su-dung.md](vi/huong-dan-su-dung.md).

This guide covers the test builds from `main`. Cuebo is early and not ready for a show: it
plays tracks through one audio device, and on a second or third device if you ask, places
cues on them, carries on from one track to the next, locks the project while a show runs,
and sends timecode as LTC, MIDI Timecode and Art-Net, but it has only been tried by script
on one Windows 11 computer, not with show equipment nor on a real Mac. What comes next is in
the [roadmap](roadmap.md).

- [Install](#install)
- [The start screen](#the-start-screen)
- [The main window](#the-main-window)
- [Projects](#projects)
- [Tracks](#tracks)
- [Frame rate, offset and pre-roll](#frame-rate-offset-and-pre-roll)
- [Files with LTC already in them](#files-with-ltc-already-in-them)
- [The waveform](#the-waveform)
- [Playback and the clock](#playback-and-the-clock)
- [Sound and timecode out](#sound-and-timecode-out)
- [Following timecode from another machine](#following-timecode-from-another-machine)
- [OSC: messages from the cues, and commands from other machines](#osc-messages-from-the-cues-and-commands-from-other-machines)
- [Video](#video)
- [Running a show](#running-a-show)
- [Cue types](#cue-types)
- [Backups](#backups)
- [Undo and redo](#undo-and-redo)
- [Settings](#settings)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [When something goes wrong](#when-something-goes-wrong)
- [Where Cuebo keeps things](#where-cuebo-keeps-things)

## Install

The installers are on the [Releases](https://github.com/nautiam/cuebo/releases) page: a
`.exe` or `.msi` for Windows, a `.dmg` for each kind of Mac, a `.deb` or `.rpm` for Linux.
They have no code-signing certificate yet. What each system needs, how to check a
download, install it, get past the warning, update and uninstall Cuebo, and what to do when
it goes wrong is in the README, for each system:

- [Download and check](../README.md#download-and-check)
- [Windows](../README.md#windows)
- [macOS](../README.md#macos)
- [Linux](../README.md#linux)
- [Report a problem](../README.md#report-a-problem)
- [Try a release on real equipment](../README.md#try-a-release-on-real-equipment)

The `.msi` installs Cuebo for every user of the computer, so it needs administrator rights. To
install it silently, run it with those rights, for example in PowerShell:
`Start-Process msiexec -Verb RunAs -ArgumentList '/i Cuebo_0.4.0_x64_en-US.msi /qn'`. Run with `/qn` and without
them, it fails with code 1603 (Error 1925), and Windows shows no UAC prompt.

### What the system asks the first time

The first time Cuebo uses some parts of the computer, the system asks you. Say yes to
what you use; each can be changed later.

| When | Who asks | If you said no |
|---|---|---|
| You choose **LTC audio input** as the source in **Settings > Timecode** | macOS asks for the **microphone**: Cuebo listens to that input for timecode and records nothing. | No timecode comes in. Turn Cuebo on in *System Settings > Privacy & Security > Microphone*. On Windows, check *Settings > Privacy & security > Microphone > Let desktop apps access your microphone*. |
| Cuebo lists or saves [templates](#templates) | macOS asks for the **Documents** folder, where they are kept. | The template list stays empty. Turn on *Documents Folder* for Cuebo in *System Settings > Privacy & Security > Files and Folders*. |
| Cuebo sends or receives Art-Net or OSC on the network | macOS 15 and later ask for the **local network**. | Nothing reaches the network or comes from it. Turn Cuebo on in *System Settings > Privacy & Security > Local Network*. |
| Cuebo receives **Art-Net timecode**, or OSC commands with **Listen on** set to a network interface ([Settings > OSC](#settings--osc)) | The **firewall**: Windows always, macOS when its firewall is on. **This computer only** needs no question. | Nothing comes in from other computers. On Windows, allow Cuebo in *Windows Security > Firewall & network protection > Allow an app through firewall*, at least for private networks. On macOS, allow it in *System Settings > Network > Firewall > Options*. |

While Cuebo is not signed, macOS may ask about the firewall again after each update.

On Linux nothing asks. If a firewall such as `ufw` is on, allow what Cuebo listens on:
UDP port 6454 for Art-Net timecode, and the UDP **Listening port** of
[Settings > OSC](#settings--osc) (8000 at first) for OSC commands.

## The start screen

Cuebo opens on a start screen with two buttons, a choice and a list:

- **New Project** starts an empty, unsaved project named *Untitled*. The **Cue types**
  choice beside it starts the project with the seven default cue types or with the
  types of a [template](#templates).
- **Open…** asks for a `.cuebo` file.
- **Recent projects** lists the last ten projects you opened or saved, newest first.
  Click one to open it. If its file cannot be opened any more, the message that says so
  has **Remove from list**, which takes it off the list; it does not delete the file.

Double-clicking a `.cuebo` file also opens it in Cuebo, once Cuebo is installed. If Cuebo
is already running, the file opens in the window already open, and Cuebo first asks about
unsaved changes, as **Open…** does. In Show Mode it first asks whether to open another
project; **Cancel** keeps the show as it is. Cuebo opens one project at a time: of several
files opened at once, only the first opens.

## The main window

```
┌──────────────┬──────────────────────────────────────────┬───────────────┐
│ Tracks    ⋯  │ cue types (empty for now)                │ Timecode      │
│              ├──────────────────────────────────────────┤ 01:00:12:08   │
│ ▌Opening     │ timecode ruler                           │ 30 FPS        │
│ ▌Act one     │ waveform                                 │               │
│ ▌Finale      │                                          │               │
│              ├──────────────────────────────────────────┤               │
│              │ overview of the whole track              │               │
│              ├──────────────────────────────────────────┤               │
│ + New  Edit  │ Track details                            │               │
├──────────────┴──────────────────────────────────────────┴───────────────┤
│ ⚙   ⏮  ▶  ↺   0:12 ───●───────────────────  3:48   OUT ━━●━  LTC ━●━ ◁) │
└─────────────────────────────────────────────────────────────────────────┘
```

| Area | What it is for |
|---|---|
| **Tracks** (left) | The tracks of the project, in show order. The **⋯** button at the top is the project menu, the wrench beside it the Tools menu, and the window button after it the Window menu; **New Track** and **Edit** are at the bottom. |
| **Cue types** (above the waveform) | One key per cue type. Click one to drop a cue at the playhead. The **⋯** button opens the cue type menu. |
| **Waveform** (centre) | The selected track, with a timecode ruler above it and an overview of the whole track below. |
| **Next cue and track details** (below the waveform) | The next cue with a countdown, and the selected track's audio file, length, format, frame rate, offset, pre-roll and what it does when it ends (**When a track ends**). If the file is missing, it says so here and offers **Locate File…**. Mod+T swaps the track details for the Timeline Breakdown. |
| **Timecode and cues** (right) | The timecode at the playhead and the track's frame rate, and below them the cue list of the selected track. |
| **Playback controls** (bottom) | Settings, go to start, go to end, play or pause, return to start on stop, the A–B loop, Show Mode, the position slider, the music volume (**OUT**), the LTC level, the LTC mute button, the OSC mute button (**Mute OSC**) and the level meter of slot 1 (see *Level meters*). A message at the right end says when there is no audio device. |

The window title shows the project's name. A dot in front of it (`• Untitled — Cuebo`)
means there are changes that are not saved.

The Tools menu (the wrench) has **Enable Note Overlay** (see
[Notes Overlay](#notes-overlay)), **Media Line-Up** (see [Media Line-Up](#media-line-up)),
**Open Log Folder** (see [Sending the log with a report](#sending-the-log-with-a-report))
and **About Cuebo**. **About Cuebo** shows the version, *Copyright (C) 2026 Hoang Anh Tuan*
as in `NOTICE`, the licence (*Free software under the GNU General Public License, version 3
or later (GPL-3.0-or-later).*) and *Comes with absolutely no warranty.* **Close** shuts it.
On macOS the menu bar also has the system's own **About Cuebo**, in the Cuebo menu, with the
name, the version and the same copyright line.

## Projects

A project is one file with the `.cuebo` extension. It holds the tracks and their
settings. It does not hold the audio: it points at the audio files where they are.

The project menu (**⋯** at the top of the track list) has:

| Command | Shortcut | What it does |
|---|---|---|
| **New Project** | | Starts an empty project. |
| **Open…** | Ctrl/Cmd+O | Opens a `.cuebo` file. |
| **Save** | Ctrl/Cmd+S | Saves to the project's file. The first time, it asks where. |
| **Save As…** | Ctrl/Cmd+Shift+S | Saves to a new file and carries on working in that file. |
| **Edit All Tracks…** | | See [Edit a track](#edit-a-track). |
| **Import Cues…** | Ctrl/Cmd+Shift+I | See [Importing cues](#importing-cues). |
| **Export Cues…** | Ctrl/Cmd+Shift+E | See [Exporting cues](#exporting-cues). |
| **Save Template…** | | Saves the project's cue types as a [template](#templates). |
| **Load Template…** | | Adds the cue types of a template that the project does not have yet. |
| **Export Audio File: LTC only…**, **Export Audio File: LTC left…**, **Export Audio File: LTC right…** | | See [Exporting an audio file with LTC](#exporting-an-audio-file-with-ltc). |
| **Close Project** | | Goes back to the start screen. |

In Show Mode, **Edit All Tracks…**, **Import Cues…** and **Load Template…** are off. When the
selected track has no music to play, the three **Export Audio File** items are off, with the
line *Export Audio File needs a track with music to play.* under them.

If there are unsaved changes when you start, open or close a project, or close the
window, Cuebo asks **Save changes to …?** with **Save**, **Don't Save** and **Cancel**.

### Moving a project to another computer

Keep the project file and its audio in one folder (the audio can be in subfolders) and
move the folder. Cuebo looks for each audio file relative to the project file first,
and then at the full path it had when you last saved.

If a file is still not found, the track stays in the project and says so. See
[A track says its audio file was not found](#a-track-says-its-audio-file-was-not-found).

## Tracks

A track is one piece of music with its own frame rate, timecode offset and pre-roll.

### Add tracks

- **With a project open, drop audio files on the window.** Each file becomes one
  track, in file-name order, named after the file. Files that are not audio are skipped, and a notice says how
  many.
- Or choose **New Track** (Ctrl/Cmd+N), give it a name, and pick the file with
  **Choose File…**.

Cuebo reads wav (PCM), mp3, flac, m4a (AAC), aac and ogg (Vorbis). Other kinds of audio
inside those files, such as Opus or Apple Lossless, are not read.

New tracks start with the frame rate and pre-roll from [Settings](#settings).

### Select, rename, reorder

- Click a track to select it. The waveform, the details and the clock follow.
  `<` and `>` select the previous and next track.
- Double-click a track's name to rename it in place.
- Drag a track up or down to change the order.

### Edit a track

Select a track, then **Edit** at the bottom of the track list (or Ctrl/Cmd+E) opens the
track dialog:

| Field | Notes |
|---|---|
| **Name** | |
| **Audio file** | **Choose File…** points the track at another file. A slider, *Volume of the main file*, sets its level, from −∞ to 0 dB (see [Media 2 and Media 3 on a track](#media-2-and-media-3-on-a-track)). |
| **Colour** | The colour of the track's marker and waveform. |
| **Frame rate** | 24, 25, 29.97 drop-frame or 30. |
| **Offset** | The timecode of the first sample of the audio, written `HH:MM:SS:FF`. |
| **Pre-roll (seconds)** | 0 to 3600. |
| **LTC in the file** | *None*, or *Channel n* when the file carries LTC. **Read LTC…** opens [the LTC dialog](#files-with-ltc-already-in-them); **Use this channel as music again** puts the channel back into the music. |
| **When a track ends** | *As in Settings* (and the choice it stands for), *Stop*, *Play the next track* or *Go to the next track and wait*. See [When a track ends](#when-a-track-ends). |
| **Media 2**, **Media 3** | An audio or a video file, its **Offset (seconds)**, a volume slider, **Mute** and, for a video, **Show**. See [Media 2 and Media 3 on a track](#media-2-and-media-3-on-a-track). |

**Delete Track** is at the bottom of the same dialog and asks before it deletes.
**Duplicate Track** adds a copy of the track, with its cues, right after it and opens the
copy, named "*name* copy". **Previous Track** and **Next Track** keep what you changed
and open the track above or below, so you can go through every track without closing
the dialog. These three wait while a field holds a value Cuebo refuses.
**⋯ › Edit All Tracks…** in the project menu (on macOS also **Track › Edit All Tracks…** in
the menu bar) opens the dialog on the first track, whichever is selected, to go through
them all with **Next Track**. It has no key. In the project menu it is off while there is no
track and in Show Mode. The macOS menu item can always be chosen, but it does nothing while
there is no track, while Show Mode is on, or while a dialog is open.
Deleting can be undone.

## Frame rate, offset and pre-roll

- **Frame rate** is the timecode rate the track will send. 29.97 is drop-frame: the
  frame numbers `00` and `01` are skipped at the start of every minute except each
  tenth minute, so timecode keeps up with the clock on the wall. Cuebo will not accept
  an offset that names a skipped frame.
- **Offset** is the timecode at the first sample of the audio. A common habit is one
  hour per song: `01:00:00:00` for the first, `02:00:00:00` for the second, so the
  console can tell songs apart by the hour.
- **Pre-roll** is time added before the audio starts. Timecode already runs during the
  pre-roll, counting up to the offset, which gives receiving equipment time to lock
  before the music begins. The pre-roll is shaded on the waveform.

Changing a track's frame rate keeps the offset's timecode as written (`01:00:00:00`
stays `01:00:00:00`). If its frame number does not exist at the new rate, the offset
becomes the nearest one that does.

Timecode runs from `00:00:00:00` to `23:59:59` and its last frame, then wraps to zero.
A pre-roll before an offset of `00:00:00:00` therefore shows times just below 24 hours.

## Files with LTC already in them

Some audio files carry timecode as LTC on one channel, next to the music on the other
(a file made for a show, or a stem from another system). Cuebo can find that LTC and take
the frame rate and offset of the track from it.

When you add audio files (dropped on the window), Cuebo asks one question for the whole set. Files dropped while the question is open join it, sorted by name:
**Does this media have LTC recorded in it?** **No LTC** is the default: it has the focus, and
Enter or Escape chooses it. It adds the tracks as usual. **Has LTC** adds the tracks as one
step, then opens the timecode dialog on exactly those tracks. The **New Track** dialog asks the same, with **No LTC** and **Has LTC** under *LTC in the file*, once a file is chosen.

If you answered **No LTC** and the first 30 seconds of the file still hold LTC, the track's
details say *Channel n has LTC: HH:MM:SS:FF, nn fps*, the timecode at the start of the file,
with a button **Use this timecode…**. At a frame rate Cuebo does not offer it says
*Channel n has LTC at nn fps, which is not a frame rate Cuebo offers* instead. (Channels are
counted from 1.) The line is not shown in Show Mode, or once the channel has been set aside.
The same dialog opens from a track's **Read LTC…** button.

The **Timecode in the file** dialog reads each file and has a row for each track. It stops
reading a file that has no LTC in its first 60 seconds:

- the track's name, the channel, the timecode at the very first sample of the file, which
  Cuebo suggests as the **Offset**, and the frame rate measured. If the LTC starts after
  some silence within that first minute, Cuebo counts back to the start of the file; a file
  whose LTC starts later than about 60 seconds in says *No LTC found*. A row is ticked at
  first only when there is one channel with LTC, at a frame rate Cuebo offers, in one steady
  run. A file with no LTC says *No LTC found* and cannot be ticked.
- **Take the LTC channel out of the music and the waveform** is ticked, for every row. The
  channel is then no longer played, drawn, or written into an exported audio file. A file
  whose every channel is LTC has no music left, and the track plays silence of the same length.
- **Apply** sets the frame rate, the offset and the channel of every ticked row together, as
  one step. Cues keep their place in the music; their timecodes follow the new offset. **Undo**
  puts it all back. Closing the dialog
  sets nothing; a file that is still being read, or a track deleted meanwhile, is left alone.

The dialog warns when:

- the timecode **jumps**: *The timecode jumps at m:ss*. The LTC does not run on in one piece,
  and the offset is right for the part before the jump only.
- the LTC **drops out and comes back in place**. This is only a note: the offset still holds.
- the LTC's frames are off Cuebo's frame edges by more than half a millisecond (*The LTC's
  frames are … ms off*). Cuebo's own LTC for the track will be a fraction of a frame early or late
  against the file's.
- the frame rate is **not supported** (23.976, or 29.97 without drop-frame): *… fps is not a
  frame rate Cuebo offers*. Cuebo then changes neither the frame rate nor the offset, and
  only sets the channel aside. With **Take the LTC channel out of the music and the
  waveform** unticked, the dialog adds *With the LTC channel kept, Apply changes nothing for
  this file.*
- **every channel is LTC**: the music will be silent.

Cuebo does not play the LTC that is in the file. The LTC, MIDI Timecode and Art-Net it
sends are made from the track's offset, as for any track. To look again, open the track and
press **Read LTC…**; to bring the channel back as music, press **Use this channel as music
again**.

## The waveform

| To do this | Do this |
|---|---|
| Move the playhead | Click the waveform. The playhead lands on the nearest frame. Drag along the ruler to scrub. |
| Scroll sideways | Turn the mouse wheel, or swipe sideways on a trackpad. |
| Zoom | Hold Alt (Option on a Mac) or Ctrl (Control on a Mac, not Cmd) and turn the wheel, or pinch. The point under the pointer stays put. |
| Fit the whole track | Double-click the ruler. |

The strip under the waveform is the whole track. The box on it is the part you see
above: drag the box to scroll, drag its edges to zoom, or click outside it to centre
the view there.

While a track plays, the view follows the playhead. If you scroll or zoom by hand, it
stops following until the playhead comes back into view or you press Play again.

Zoomed in far, the waveform shows the samples themselves, read from the file once the view
stays still for a moment; at the deepest zoom it is a line through each sample. Until they
arrive, and for a file whose samples cannot be read in place, it shows the coarser shape.

## Playback and the clock

Play plays the selected track through the audio device chosen in
[Settings > Audio Output](#audio-output), and sends timecode on the outputs that are on;
see [Sound and timecode out](#sound-and-timecode-out). Without an audio device the
playhead and the timecode still run, in silence, and the bottom bar says
*No audio device: playing silently*. The same place on the bar also says when a device is
disconnected or cannot be opened (see
[When an audio device goes away](#when-an-audio-device-goes-away)), when the music is being
prepared, and when a file, the cache or timecode in has a problem.

| Control | Shortcut | What it does |
|---|---|---|
| **Go to start** | `,` | Puts the playhead at the start of the track: the start of the pre-roll, if there is one. |
| **Go to end** | `.` | Puts the playhead at the end of the track. |
| **Play** / **Pause** | Space | |
| **Return to start on stop** | `R` | When on, pausing puts the playhead back where playback began. The same happens when the track runs to its end, but not when it hands over to the next track (see [When a track ends](#when-a-track-ends)). |
| **A–B loop** | `\` | Turns the loop on or off; see [A–B loop](#ab-loop). |
| **Position** slider | | Drag to move through the track. Elapsed time is on its left, remaining time on its right. |

Pressing Play at the end of a track starts it over. Selecting another track while one plays
stops playback: the new track is loaded stopped, and Play starts it. Only the change at the
end of a track (see [When a track ends](#when-a-track-ends)) goes on playing. Selecting
another track puts the playhead at that track's start; with
**Go to the start when changing tracks** off in [Settings](#settings), it stays at the same
time instead, on the nearest frame, or at the end of a shorter track.

The **Timecode** clock shows the timecode at the playhead: the track's offset plus the
time from the first sample, at the track's frame rate.

Under the clock, **Previous** is the time since the last cue (`-2.9s`) and **Next** the
time to the next one (`1.1s`); a dash means there is none. Above the track details the
next cue is written out, its type, number and label, with a countdown big enough to read
from across a room. In its last five seconds the countdown takes the colour of the cue's
type. Both count the cues the cue list shows, so in solo only the soloed types count.
Turn them off with **Countdown to the next and from the previous cue** in Settings > Cues.

### A–B loop

The A–B loop plays one part of a track over and over, to rehearse it. It belongs to the track
loaded to play, which is normally the selected one.

| To do this | Do this |
|---|---|
| Set the start of the loop (A) | Press `[`. |
| Set the end of the loop (B) | Press `]`. |
| Turn the loop on or off | Press `\`, or the loop button on the bottom bar, after **Return to start on stop**. The button is lit while the loop plays. |
| Move A or B | Drag the left or right edge of the loop on the ruler. |

- `[` and `]` put the point at the start of the frame the playhead is in; in the pre-roll,
  at the start of the music. Setting a point does not turn the loop on.
- With no A the loop starts at the start of the music; with no B it ends at the end of the
  track; with neither it is the whole track. A B before A swaps the two, and so does dragging
  one edge past the other.
- The loop is at least one frame long and stays inside the track.
- On the ruler the loop is a light band, darker while it plays. Its edges land on frame
  boundaries. A click inside the band moves the playhead, as a click on the ruler does.
- While the loop is on and the playhead reaches B, it jumps back to A, on the very sample,
  with no fade. It can click, as a seek can. Playing from before A goes on to B and then
  loops; playing from after B goes on to the end without looping. While it loops the track
  never reaches its end, so [what a track does at its end](#when-a-track-ends) does not happen.
- The timecode jumps back with the music each time: LTC, MIDI Timecode and Art-Net go back to
  A, as after a seek. The OSC messages of the cues in the loop go again each time round, by the
  rule for jumping back (see [When the messages go](#when-the-messages-go)).
- Each track keeps its own A, B and on or off while Cuebo runs. The loop is not saved in the
  project and is not an undo step; it is gone when Cuebo starts again.
- **Show Mode** turns every loop off at once, and the music plays on. While it is on, the
  keys, the button, the edges and the OSC commands of the loop do nothing. A and B are kept:
  after Show Mode, press `\` to loop again.
- **Chase** turns every loop off when it starts. While Cuebo chases, the button is dimmed
  and says the loop is off, and the keys, the edges and the OSC commands do nothing. After
  the chase the loop stays off; turn it on again yourself.
- Over OSC, `/cuebo/abloop` and `/cuebo/abloop/set` do the same; see
  [Commands from other machines](#commands-from-other-machines).

### Timeline Breakdown

Press Mod+T to put the Timeline Breakdown where the track details are: one lane for each
shown cue type, in the cue type bar's order, with every cue of that type as a mark lined
up with its pin on the waveform. The lanes follow the waveform as you zoom and scroll, and
the playhead runs through them. Click a mark to select the cue and move the playhead to
it. Drag across empty lanes to select with a box, as on the waveform: only the cues in the
lanes the box touches are selected, and Shift adds them. A click on an empty lane does
nothing. In solo only the soloed types
have a lane. Press Mod+T again for the track details.

### Waveform height

Drag the edge between the waveform and the panel under it to share the height between
them; the waveform takes from 30 % to 80 %. You can also click the edge and press ↑ or ↓.
Cuebo remembers the share.

### Cue list width

Drag the edge between the waveform and the panel on the right to change the width of that
panel; it takes from 300 to 720 px. You can also click the edge and press ← or →. Cuebo
remembers the width. In a narrow window the panel stays narrower, because the waveform
keeps at least 400 px.

## Sound and timecode out

Cuebo plays the music of the selected track through one audio device (slot 1), and on up to
two more devices when you ask (see *Three device slots*), and sends timecode three ways,
which can all run at once:

- **LTC** is an audio signal on a channel of the same device as the music, so it stays
  locked to the music sample by sample. It can also go to a second or third device, with
  or without the music (see *Three device slots*).
- **MIDI Timecode** (MTC) goes to a MIDI port. It is off at first.
- **Art-Net timecode** goes over the network. It is off at first, and while it is off
  Cuebo sends no network packet at all.

### Audio Output

**Settings > Audio Output** chooses the device and what each of its channels plays.
Ctrl+Shift+, (Cmd+Shift+, on a Mac) opens Settings on this section.

- **Output device:** **System default** follows the device the system uses; or pick one
  of the devices listed, shown as *name (N ch)*. A device you chose before that is not
  connected now stays in the list as *name (not connected)*. **Refresh** reads the list
  again, for a device plugged in while Settings is open. The device you chose is opened by
  itself when it is plugged in, without **Refresh** (see
  [When an audio device goes away](#when-an-audio-device-goes-away)).
- The line under it says which device is in use: *In use: name, N channels, rate Hz*, or
  why there is none: *Not connected · waiting for name*, *Could not open the device · Cuebo
  tries again every second*, or *No audio device · Cuebo opens one when it is plugged in*.
  Pointing at it gives the reason. While a device that came back during playback is being
  opened, it says *Connecting · name*: some devices, Bluetooth among others, take a few
  hundred ms to start. Cuebo waits up to 2 seconds, then lets it go and tries again. Nothing
  to do; if it keeps coming back, look at the device or its cable.
- **Channels:** one row per channel of the device in use, **Channel 1**, **Channel 2** and
  so on, each set to one of **Mute**, **Track Audio Left**, **Track Audio Right**,
  **Track Audio Mono** or **LTC**. The rows are there only while a device is in use, and
  Cuebo remembers them for each device. A device with one channel starts with
  **Track Audio Mono**; a device with two or more starts with **Track Audio Left** on
  channel 1, **Track Audio Right** on channel 2 and the rest on **Mute**. At most 64
  channels are offered: on a device with more, the page says *Channels after 64 cannot be
  used.* A channel the saved routing does not cover shows **Mute**.
- **Restore Defaults** goes back to **System default**, puts back the default channels of
  the device in use (the channels of other devices are kept) and sets the music volume to
  0 dB.

Two common set-ups:

| Device | Channels | Result |
|---|---|---|
| A laptop or a stereo card (2 channels) | Channel 1 **Track Audio Mono**, Channel 2 **LTC** | The music, folded to mono, on the left output; LTC on the right, for the console's timecode input. |
| A card with more outputs (for example 4) | Channel 1 **Track Audio Left**, Channel 2 **Track Audio Right**, Channel 3 **LTC**, Channel 4 **Mute** | Stereo music on outputs 1 and 2; LTC alone on output 3. |

### Three device slots

*Not tried on real hardware yet.*

**Settings > Audio Output** has three slots, **Slot 1**, **Slot 2** and **Slot 3**. Each
slot has a device and a switch, **Use slot 2** and **Use slot 3**.

- **Slot 1** is the device in the section above. It plays the music and keeps the clock:
  everything else follows it.
- **Slot 2 and slot 3** play LTC, and the music too when you ask. Each has **Slot 2 device**
  (or **Slot 3 device**), a switch **Play music**, off at first, one row per channel
  (**Channel 1**, **Channel 2** and so on) and **Slot 2 delay (ms)** (or **Slot 3 delay
  (ms)**). Pick the device, switch the slot on, and set its channels. The channels of a device
  are remembered by its name, as for slot 1.
  - With **Play music** off, a channel is **Mute** or **LTC**, as before. Changing one keeps
    the other channels saved for that device: the channels are saved by the device's name,
    and shared with slot 1.
  - With **Play music** on, a channel takes any of the five sources of slot 1: **Mute**,
    **Track Audio Left**, **Track Audio Right**, **Track Audio Mono** or **LTC**. The rows
    show again what was saved for that device; a channel with nothing saved is **Mute**.
- The music on slot 2 or 3 is what slot 1 plays: the **OUT** volume, the fades, the A–B loop,
  and the sound of Media 2 and Media 3. To stay with slot 1, whose device has a clock of its
  own, Cuebo plays it a few hundred parts per million faster or slower, too little to hear
  as a change of pitch. The music on slot 1 is not changed at all, bit for bit.
- The music is taken from slot 1 after the mix, before slot 1's own
  channels: slot 1 can carry LTC only while slot 2 plays the music. The **OUT** volume sets
  slots 2 and 3 too; a slot has no volume of its own. Cuebo always follows slot 1 by
  resampling the music: there is no setting to move it by whole samples instead.
- Slots 2 and 3 cannot share a device: the device of the other slot is in the list as
  *name (used by slot n)* and cannot be chosen. A settings file that has both on the same
  device turns slot 3 off and keeps its device and delay.
- LTC on slots 2 and 3 stays in step with the music even though the devices have clocks of
  their own. Cuebo does not change the speed of the music on slot 1; it moves the LTC by one
  whole sample when the two clocks have drifted that far, as before, also on a slot that
  plays music.
- The slots are saved in the settings of this computer, not in the project.
- MTC, Art-Net and chasing follow slot 1, as before.

**Slot 2 delay (ms)** and **Slot 3 delay (ms)** go from −250 to 250 and start at 0. They
were called *Slot 2 LTC delay (ms)* and *Slot 3 LTC delay (ms)* before, and each now
moves both the music and the LTC of its slot. The system
reports how long a device takes to play a sound, and some devices report it wrongly. A
positive value plays that slot later, a negative one earlier. Set it from a measurement
(below), not by guessing.

**When a slot with music is slower than slot 1.** A device that takes longer than slot 1 to
play a sound (with its delay counted) would play the music late. Then every output of Cuebo
waits a little longer, the same amount for all of them, so that this slot can keep up. Cuebo
works the amount out itself (below it is called D), at most 500 ms, and Settings > Audio
Output says *Every output plays N ms later so that slots 2 and 3 keep up.* when it is
above 0. Slot 1, the LTC of every slot, MTC, Art-Net, the OSC messages and the video all
move by it together, so they stay in step with one another; only the time from pressing Play
to hearing the music grows by that much.

**When D changes.** D changes only while nothing sounds: while the
transport is stopped, once a pause has played out its last sound, or while a chase holds
the transport waiting for timecode. While the music plays, D never changes. The first D
comes from the delays the devices report, as soon as slot 1 and the slot have both started.
After that, at each silence (a stop, or a pause that has played out), Cuebo measures how much
room each slot had and sets D again, up or down. When no slot plays music any more, D stays as it is
until the next silence and then goes back to 0.

**Everything is heard D later.** With D above 0, every transport
command is heard D later: Play, Pause, Stop, a seek, **Go to Cue**, a jump of the A–B loop.
Pause shows the transport paused at once, while the music goes on for up to D. Press Play
again before that has played out, and a new D waits for the next silence.

**When a slot cannot keep up.** While playing, if slot 2 or 3 has less
than 3 ms of music in hand for half a second, has a gap, or has to start again three times
in a second, its music fades out and its LTC goes on; one short dip is not enough. Under the
slot, which has **Play music** on, a line says *Slot n's music is silent until the shared
delay (now N ms) covers this device, at the next stop at the earliest · the LTC still plays*
while the music plays, and *The music is silent: this
device cannot keep up with slot 1 · the LTC still plays* while it does not. The music does not come back by itself while
playing: at the next silence Cuebo raises D so that the slot fits, and the music comes back
at the next Play. A slot that would need more than 500 ms stays silent, and the other slot
still plays. Slot 1 is not touched.

A slot can stay silent for a whole song in two cases: a show that never
stops, going on from track to track or round an A–B loop, so that there is no silence to
raise D in; and Play pressed very soon after the slot opened, before D could be worked out,
when the D in place was not enough. Stop once and press Play again.

**Turning the music on while playing.** A slot whose **Play music** is
turned on, or that opens, while the music plays starts silent and waits. If the D in place
leaves it room for a whole second, its music fades in, about a second later; if it has not
come in after 3 seconds it stays silent until the next stop, as above. While it waits, the
line under the slot says *Slot n's music comes in after about a second, or at the next stop
if this device needs more delay · the LTC still plays*. Turning **Play music** off while
playing fades the music of that slot out, and so does setting its last music channel to
**Mute** or **LTC**. A slot with **Play music** on but no channel set to **Track Audio
Left**, **Right** or **Mono** plays no music; the line under it says *Slot n plays no music:
set one of its channels to Track Audio Left, Right or Mono*.

**Timestamps that wobble.** Cuebo follows slot 1 from the times the
devices give for each buffer. When they wobble by ±1 ms, as on WASAPI and with some USB
drivers, the music of a slot stays within about 3 samples of slot 1, and its speed within
about 14 parts per million, as measured on a simulated clock.

**An example: headphones.** The music plays on the main speakers through slot 1. A small
USB interface for the operator's headphones is slot 2, with **Play music** on and its two
channels on **Track Audio Left** and **Track Audio Right**. If the headphones are a little
ahead of or behind the speakers, set **Slot 2 delay (ms)** from a measurement.

The line under each slot says what the slot is doing:

| Line | Meaning | What to do |
|---|---|---|
| *No device* | No device is chosen for the slot. | Choose one in **Slot n device**. |
| *Connected · N output channels* | The device is open and plays LTC on its **LTC** channels, and the music on its **Track Audio Left**, **Track Audio Right** and **Track Audio Mono** channels when **Play music** is on. | Nothing. |
| *Slot n's music is silent until the shared delay (now N ms) covers this device, at the next stop at the earliest · the LTC still plays* | **Play music** is on, but the slot did not have enough music in hand while playing. It stays silent until the transport stops; then Cuebo raises the delay of every output, and the music comes back at the next Play. | Stop when the song allows, and press Play again. |
| *The music is silent: this device cannot keep up with slot 1 · the LTC still plays* | As above, while the music does not play. The line stays after a stop when the slot would need more than 500 ms. | Choose a faster device for the slot, or check **Slot n delay (ms)**. |
| *Not connected · last seen with N channels* | The device was working and has gone. Cuebo looks for its name every second and opens it when it is back. The channels you set are kept. | Plug it in again, or pick another device yourself. Cuebo never picks another device for you. |
| *Not connected* | As above, with no channel count to show. | The same. |
| *Could not open the device · Cuebo tries again every second* | The device is chosen but Cuebo cannot open it, for example because another program holds it or it does not take the settings. Cuebo tries to open it again every second. The channels you set are kept. | Close the other program, or pick another device yourself. Cuebo never picks another device for you. |
| *Same device as slot 1: set LTC on its channels* | You chose the device of slot 1. Cuebo opens it once and does not open it a second time. | Set **LTC** on a channel in slot 1, or choose another device. |
| *Same device as slot 1, on name in place of the one chosen: set LTC on its channels* | Slot 1 plays on an identical device in place of the one chosen. The slot sends its LTC through slot 1 on that device and waits for its own. | Plug the device chosen back in, or choose another device. |

A slot that is switched off shows no line apart from *No device* when it has none. Inside
Cuebo a slot is *off*, *running*, *lost*, *failed* or *same as music*. The screen has its
own line for *lost* (*Not connected…*) and for *failed* (*Could not open the device…*). In
both, Cuebo looks again every second. For both, the bottom bar says *LTC device
disconnected* when the slot plays no music, and *Slot n device disconnected: its music and
LTC stopped* when it does (below).

What happens when the device of a slot goes away during a show is in
[When an audio device goes away](#when-an-audio-device-goes-away).
While slot 1 is lost, the music of slots 2 and 3 is silent too until slot 1 is back, and D
stays as it was.

**Show Mode.** Changing or switching off slot 2 or 3 is allowed in Show Mode. While the
music plays, Cuebo asks *Change the LTC device while playing?* first and says that the
timecode on that device may stop for a moment; the music of slot 1 is not touched either
way. When the slot plays music before or after the change (see below), any change while the
music plays (the **Play music** switch, **Use slot n**, the device, the channels, the delay)
asks *Change the music on this device while playing?* first, with **Change** and **Cancel**,
and says what the change does to the music. After **Change**:

- music turned off, or taken off its last channel, fades out at once;
- music turned on, or on a device that had no music channel, waits to come in, as in
  *Turning the music on while playing*;
- a slot switched off, or moved off its device, stops its music and LTC there at once; on
  the new device the music waits to come in;
- any other change of a channel is heard at once; when the last music channel turns to
  **LTC**, its LTC comes in about 50 ms later;
- a new delay moves the music and the LTC of that device at once.

A slot plays music when it is switched on, has **Play music** on and a device other than
slot 1's, and routes the music to at least one channel; on slot 1's device, slot 1 plays the
music. A change asks the music question when the slot plays music before it or after it.
Otherwise turning **Play music** on or off asks nothing, and any other change asks the LTC
question. A new device the slot plays no music on, or no device, is told only as the music
stopping; a device given to a slot that played no music is told as the music coming in, and
as any LTC the slot played on its old device stopping.
Changing slot 1 while playing stops playback, as before.

**Measuring the delay**

1. Set **Slot 2 delay (ms)** to 0, and put a track with a click at a frame start on slot 1,
   or the file of **Export Audio File: LTC only…**.
2. Record the music output and the LTC output together, on a third device or on a device
   with two inputs, at 48 kHz or more. Or feed the LTC to a receiver that shows the
   difference between its input and a reference.
3. Look at the recording in an audio editor: the distance between a frame edge of the LTC
   and the matching beat of the music, in milliseconds. A positive distance means the LTC is
   late.
4. Put the opposite of that number in **Slot 2 delay (ms)** and record again. Cuebo
   aims at 1 ms or less between the LTC edge and the music, and your measurement should be
   close to that.
   Repeat after half an hour of playing, since the clocks of two devices drift apart.

**One device is enough for most shows.** A card with enough outputs needs only slot 1.

### When an audio device goes away

*Not tried on real hardware yet.*

A USB interface whose cable is pulled, or that loses power, goes away from the system.
When the device of slot 1 goes while playing, the show goes on without its sound, and Cuebo
takes the device back by itself as soon as it returns.

- **Slot 1 lost while playing:** the show does not stop. The playhead runs on by the
  computer's own clock, and so do the timecode (MTC, Art-Net, and the LTC of slots 2 and 3 on
  devices of their own, which are not opened again), the cues, their OSC messages and the A–B
  loop. The delay that every output waits for slots 2 and 3 stays as it was. Only what played
  on the lost device is silent: the music of slot 1 and any LTC on its channels. The music of
  slots 2 and 3 goes silent too, since it follows slot 1. Under **Output device**, slot 1 says
  *Not connected · waiting for name*, or *Could not open the device · Cuebo tries again every
  second* when the device is still listed but has stopped answering. On **System default** it
  says *No audio device · Cuebo opens one when it is plugged in* once no output device is
  left. Pointing at the line gives the reason. The bottom bar turns red with *Audio device
  disconnected: music is silent, timecode runs on*, also in Show Mode and on
  **System default**. When slot 1 has a channel on **LTC**, it says *Audio device
  disconnected: music and the LTC on it are silent, the playhead and other timecode run on*
  instead.
- **A device that stops answering:** it is taken as lost after 2 seconds, and the playhead
  does not stand still meanwhile, also when the system has just opened the device again and it
  does not start. A move of the playhead (a seek, **Go to Cue**) or a track played at once in
  those seconds starts from the place you chose, as if the sound had been heard: the new track
  from its start, the jump at the time you picked, without the time the device stood still. A
  track only loaded, not played, waits at its start, and a pause made then stays where it was
  made.
- **Slot 1 back while playing:** plug the same device in again and Cuebo opens it by itself,
  with no button to press. The music comes back at the place the playhead has reached, with
  a fade-in of 5 ms so that it does not click, and the line on the bar goes. The LTC on its
  channels goes on at the right frame. The music of slots 2 and 3 comes in about a second
  later, or at the next stop if a slot cannot keep up by then. Until the device starts, which
  can take a few hundred ms, Bluetooth among others, slot 1 says *Connecting · name*; one that
  has not started after 2 seconds is let go and tried again.
- **Slot 1 lost or back while stopped:** nothing plays, so nothing runs on. Lost, the bar says
  *Audio device disconnected: press Play once it is back* (*Audio device disconnected, and the
  LTC on it stopped: press Play once it is back* when slot 1 has a channel on **LTC**); Play
  still moves the playhead and the timecode, in silence. Back, Cuebo opens the device where
  the playhead stands.
- **Choosing another Output device while playing:** playback still stops, as before. Press
  Play to go on.
- **Slot 2 or 3 lost:** the music of slot 1 goes on, and so do the other timecode outputs.
  The lost slot stops at once: its LTC, and its music if **Play music** is on. The bottom
  bar turns red, also in Show Mode, with *LTC device disconnected*, or with
  *Slot 2 device disconnected: its music and LTC stopped* when the slot plays music. The
  line under the slot says *Not connected · last seen with N channels* (*Not connected* when
  Cuebo never learnt how many channels it had), or
  *Could not open the device · Cuebo tries again every second* when the device is still
  listed but will not open. The shared delay stays as it was, also over a stop, so that the
  music of the slot does not wait for a stop when it is back. When the same device is
  plugged in again Cuebo opens it by itself, and the LTC goes on at the right frame for
  where the music is, without pressing Play. While playing, its music comes in about a
  second later; if the slot cannot keep up by then, it stays silent until the next stop. If
  it does not come back, look at the cable and the line under the slot. To drop the delay it
  keeps, switch the slot off or turn **Play music** off: the delay goes down at the next
  stop.
- **The device of timecode in lost:** the LTC input comes back by itself too when its device
  is plugged in again, on the same channel (see
  [Following timecode from another machine](#following-timecode-from-another-machine)).
- **When it is back,** the line that said the device was gone goes away by itself. There is
  no message that it is connected again.
- **The log.** Each time a slot's device goes, will not open or comes back, Cuebo writes one
  line to its log, in English only:

  | Line | When |
  | --- | --- |
  | `Cuebo: audio device X is not connected` | The device X of slot 1 is gone. |
  | `Cuebo: audio device X would not open` | X is listed but does not open. |
  | `Cuebo: audio device X is back` | X is open again. |
  | `Cuebo: there is no audio output device` | Slot 1 is on **System default** and the system has no output device. |
  | `Cuebo: the system default audio device would not open` | Slot 1 is on **System default**, a device is listed, and the default does not open. Once one opens, the line is `Cuebo: audio device X is back`, with X the device opened. |
  | `Cuebo: audio device X (LTC slot 2) is not connected` | The same three lines for slot 2 or 3, with the slot. |

  A line is written only when the state changes: a device that still does not open, tried
  again every second, is not written again. Switching on a slot whose device is missing
  writes its *not connected* line once. The lines go to `cuebo.log`, on Windows too
  (**Tools > Open Log Folder**, see [Sending the log with a report](#sending-the-log-with-a-report)),
  and to standard error when Cuebo is started from a terminal.
- **Starting Cuebo without the device:** if the device saved in the settings is not plugged
  in, slot 1 says *Not connected · waiting for name*, and Play still moves the playhead and
  the timecode, in silence; the bar then says *Audio device disconnected: music is silent,
  timecode runs on* while playing, and *Audio device disconnected: press Play once it is back*
  while stopped; with a channel of slot 1 on **LTC**, *Audio device disconnected: music and
  the LTC on it are silent, the playhead and other timecode run on* and *Audio device
  disconnected, and the LTC on it stopped: press Play once it is back*. Plug the device in and
  Cuebo opens it at once, also while playing: the music comes in at the place the playhead has
  reached.
- **Starting Cuebo with no device at all, on System default:** slot 1 says *No audio device ·
  Cuebo opens one when it is plugged in*, and the bar says *No audio device: playing
  silently*. Plug a device in and Cuebo opens the system's default: on Windows and macOS
  once the system has a default device again, on Linux once the list of devices changes.
  When devices are listed but the default will not open, slot 1 says *Could not open the
  device · Cuebo tries again every second* and the bar *Cannot open the audio device:
  playing silently*; Cuebo tries again every second on Windows and macOS, and on Linux each
  time the list of devices changes.
- **Linux, System default, a device plugged back very fast:** if the default device goes and
  is listed again within about a second, before Cuebo looks at the list, the list does not
  change after that, so slot 1 can stay at *Could not open the device · Cuebo tries again
  every second* (or at *No audio device · Cuebo opens one when it is plugged in*) without
  opening it. Press Play, which tries the device once more, or choose
  another **Output device** and then **System default** again.
- **System default:** with **System default** chosen for slot 1, a change of the system's
  default device (headphones plugged in, an HDMI screen switched on) makes Cuebo open the new
  default at once, without waiting for the next look. While playing, the show does not
  stop: the playhead and the timecode run on, and the music comes in on the new device at
  the place the playhead has reached. A device whose sample rate is changed while it is in
  use is opened again at once in the same way, on slot 1 or on slot 2 or 3 (there the music
  goes on). A device that is reset again within the second is taken as lost and looked
  for, so Cuebo opens it at most about once a second.
- **Apart from that, Cuebo never switches to another device on its own,** and never changes
  the settings because a device went away: the chosen device and the channels set for it are
  kept.

**How Cuebo finds the device again.** While a slot has no device, Cuebo looks at the list of
devices once a second, on a thread of its own, and only reads the list without opening
anything; it looks only while some slot is missing its device. Cuebo remembers the device you
chose itself, by the identity the system gives it, and not only its name, so the device is
found as itself first, then by its exact name. Two devices with the same name are told apart
by a suffix, which can change when they are plugged in again; then Cuebo takes the device
with the same name without the suffix if there is just one such device, unless another slot
is using that device or Cuebo is keeping it for another slot, and with two it keeps saying
the device is not connected. A device that is listed but will not open is tried again once a
second.

**Two identical devices.** Plugged into another port, a device can get a new identity from
the system, on Windows and macOS above all. If it is the only one of its kind, Cuebo uses it
in place of the one chosen, and Settings says so: *In use in place of …* under slot 1,
*Connected in place of …* under slot 2 or 3. Choose that device in the list to keep it.
Until you do, it is a stand-in every time, and once a second identical device is plugged in,
the slot keeps waiting for the one chosen. A device saved under a plain name only, such as
*USB* from older settings, is still found by its name. In Settings it shows as
*USB (by name)*, beside its own entry in the list (*USB (2 ch)*), and the box points at
*USB (by name)*. Choose the device's own entry, not *USB (by name)*, and Cuebo remembers the
device itself; choosing *USB (by name)* again changes nothing. The same goes for
**Output device**, **Slot 2 device** and **Slot 3 device**.

### Another way: one device made by the system

A device with many channels is enough to put the music on one interface and the LTC on
another. The system joins the two interfaces into one device, and Cuebo sees it as a single
device with the channels of both. This way plays the music on both interfaces without
**Play music** on slot 2 or 3: Cuebo sees one device and one clock, and
how the two interfaces stay together is up to the system.

*Not tried on real hardware yet.*

**macOS: an Aggregate Device**

1. Open **Audio MIDI Setup** (Applications › Utilities).
2. Click **+** at the bottom left and choose **Create Aggregate Device**.
3. In the list, tick **Use** for each interface. The order in which the outputs are ticked
   decides their channel numbers, so tick the interface for the music first and the one
   for the LTC second.
4. Set **Clock Source** to the interface for the music, and tick **Drift Correction** for
   every other interface. The system then follows the drift between the two clocks.
5. In Cuebo, open **Settings > Audio Output** and choose the Aggregate Device as the
   **Output device**.
6. Set the channels of the first interface to **Track Audio Left** and **Track Audio
   Right**, and a channel of the second interface to **LTC**. Leave the rest on **Mute**.

**Linux: PipeWire**

PipeWire can join several outputs into one combined sink. If your system has this, make one
combined sink of the two interfaces, choose it in Cuebo, and set the channels as above. The
way to make it depends on the distribution, and Cuebo does not set it up for you.

**Windows**

The system has no joined device that Cuebo can use. Use one interface that has enough
outputs, or the slots above for LTC on a second or third interface.

### Levels on the bottom bar

At the right of the bottom bar:

- **OUT** is the music volume, from -60 dB to 0 dB. At -60 dB it shows *Off* and the music
  is silent. It does not change the LTC.
- **LTC** is the LTC level, from -40 dB to 0 dB; it starts at -18 dB.
- The speaker button, **Mute LTC**, silences the LTC and leaves the music playing.
- **Mute OSC** stops the OSC messages of the cues (see
  [When the messages go](#when-the-messages-go)).

The sliders change the sound as you drag them, and the value is saved when you let go.
In a build without the audio engine, such as the interface running in a browser, the bar
says *No audio engine in this build* and the four controls are off. In a window narrower
than 1200 px, the dB values of **OUT** and **LTC** (and *Off*) are hidden.

### Level meters

*Not tried on real hardware yet.*

A level meter shows the peak of each output channel of a device slot, as it goes out: after
the routing, the **OUT** volume, the LTC level, **Mute** and **Mono**. Use it to see that the
music and the timecode reach the channels you meant, and that nothing clips.

- **Bottom bar:** a thin meter for slot 1, one bar per channel that plays something, at the
  right, after the mute buttons. It has no channel names, and leaves out **Mute** channels;
  rest the pointer on the light at the end of a bar to see its channel number.
- **Settings > Audio Output:** a meter for slot 1 under its channels, with the name of what
  each channel plays (*Left*, *Right*, *Mono*, *LTC*, *Mute*), and one for **Slot 2** and
  **Slot 3** under their channels while the slot is switched on.

How to read it:

- Each bar runs from −60 dBFS at the left to 0 dBFS at the right, with marks at −18, −6 and
  0 dBFS. Lower than −60 dBFS the bar is empty. LTC at its first level, −18 dBFS, reaches the
  first mark.
- The bar rises at once and falls by 20 dB a second. A thin mark stays on the highest peak
  for 1.5 seconds, then falls at the same speed.
- The round light at the right of a bar turns red when a peak reaches 0 dBFS, the top of the
  scale: the sound on that channel clipped. It stays red until you click it. Each channel has
  its own light.
- In Settings, a **Mute** channel stays empty. A **Mono** channel shows the music as it goes
  out, left and right added and halved.
- With no device open for the slot, the meter is dimmed and says *No device*. Slot 1 still
  moves then, since Cuebo plays in silence on its own clock: the routing can be checked
  before the device is plugged in. Slot 2 or 3 shows its channels empty until its device
  opens.
- A slot set to the same device as slot 1 shows the meter of slot 1.
- The meters are read about 30 times a second, and only while one is on screen. A hidden
  window stops them.

In a build without the audio engine, such as the interface running in a browser, the meters
say *No device* and do not move.

### Long tracks

*Not tried on real hardware yet.*

A track can be up to 4 hours long. A track up to 90 minutes is held in memory while it plays,
as before. A longer one is read once into a cache on disk, and plays from there, so it takes
little memory.

- **The first time.** While a long track is read into the cache, the bottom bar says
  *Preparing music… 42%*, and **Play** is greyed out, with the same words when you point at
  it, until the cache is ready. Reading a 4-hour file takes a while. If you select another
  track or close Cuebo before it is done, the reading starts again from the beginning next
  time.
- **After that** the track plays from its cache at once, also after Cuebo is restarted. It is
  read again only when its audio file changes (another file in its place, the file in another
  place, or a new size or date), when the LTC channels taken out of the music change (see
  [Files with LTC already in them](#files-with-ltc-already-in-them)), or when the audio
  device runs at another sample rate.
- **The next track.** A long next track is read into the cache as soon as this one is
  loaded, more slowly once this one plays. Until the change the transport bar says *Next
  track: preparing music… 42%*. If it is not ready when this track ends, Cuebo changes to it
  and waits until the cache is ready, then plays. While it waits the button shows **Pause**:
  pressing Pause (or Stop) cancels the waiting, and the track does not start by itself. A
  Play or a Go pressed while a track is still being prepared works the same way.
- **A next track left half read.** If you load that next track at once, or load another
  track, its reading goes on in the background; only one such reading runs at a time.
  Loading that track again, or making it the next track again, goes on from where the reading
  was instead of from 0 %. Making a track with another file the next one, leaving no next
  track, a change of sample rate or quitting Cuebo stops it. Before a show, select each long
  track in turn and wait until it is ready.
- **Where.** The cache is the `pcm-cache` folder in Cuebo's data folder
  (`%APPDATA%\io.github.nautiam.cuebo\` on Windows,
  `~/Library/Application Support/io.github.nautiam.cuebo/` on macOS,
  `~/.local/share/io.github.nautiam.cuebo/` on Linux). It holds samples at the device's rate:
  about 1.3 GB for each hour of music at 48 kHz, twice that at 96 kHz. The limit of 20 GB
  holds about 15 hours at 48 kHz.

**Settings > Audio Output** has a **Long tracks** group:

- **Cache limit (GB)** is 20 at first, from 1 to 1024; a value outside goes to the nearest
  end. A change applies at once. When the cache passes the limit, the files used least
  recently go first; the loaded track and the next one are always kept. A track larger than
  the limit is still read into the cache and plays, and the cache is then over its limit.
- **Clear cache** removes every file of the cache but those of the loaded track and the next
  one, and also the half-written files that a run of Cuebo quit while reading left behind,
  however old they are. It then says what it removed and what it kept:

  | When | It says |
  | --- | --- |
  | Files removed, the loaded or next track kept | *Removed 5.2 GB from the cache; 2.6 GB is kept for the loaded and next tracks.* |
  | Files removed, nothing kept | *Removed 5.2 GB from the cache.* |
  | Only the loaded and next tracks were there | *Nothing to remove: 2.6 GB is kept for the loaded and next tracks.* |
  | The cache was empty | *The cache was already empty.* |
  | Some files could not be removed | *Removed 5.2 GB, but some files could not be removed: 3.1 GB is still in the cache.* |
  | No file could be removed | *No file could be removed: 3.1 GB is still in the cache.* |
  | Some files removed, what is left unknown | *Removed 5.2 GB, but some files could not be removed.* |
  | Nothing removed, the folder could not be read | *The cache could not be cleared.* and the reason |

  What is kept is the cache of the loaded track and of the next track: once another track is
  loaded or made the next one, **Clear cache** removes it too. Where some files could not be
  removed, pointing at the line gives how many (*3 files in the cache could not be removed*,
  in English only).

When things go wrong:

- **The disk cannot keep up.** If a part of the music is not read from the disk in time, that
  part is silent, the playhead, the timecode (LTC, MTC, Art-Net) and the OSC cues run on
  without a jump, and the music fades back in. The bottom bar says *Music dropped out: the
  disk could not keep up*, until 5 seconds after the last dropout, in Show Mode too.
- **The disk cannot be read.** A part of the cache that cannot be read sounds the same: it
  is silent, and the bar says *Music dropped out: the disk could not keep up*. After three
  failures in a row the bar says *Cannot read this track's cache: clear the cache and load
  the track again*; pointing at it gives *the cache could not be read:* and the reason. The
  line goes by itself once the cache can be read again. If it stays, click **Clear cache**
  and select the track again: its cache is made anew.
- **The disk is full.** When the cache cannot be written, Cuebo first removes every old cache
  it does not need and tries again. If there is still not enough room, nothing half-written
  is kept, and the bar says *Not enough disk space for this track's cache: free some space or
  clear the cache*; pointing at it gives the reason, *not enough disk space for the cache*.
  Free some space on the disk that holds Cuebo's data folder (not the disk of the music
  file), then select the track again.
- **Old caches that cannot be removed.** The bar, and Settings > Audio Output, say *Some old
  music caches could not be removed: the cache may be over its limit*; pointing at it gives
  how many, or why the folder could not be read. Another program most often holds the files
  (an antivirus on Windows), or the folder's permissions forbid it. The music still plays.
  Close that program and click **Clear cache**: the line goes once nothing is left stuck.
- **Longer than 4 hours.** Such a track is refused: the bar says *This track is longer than
  4 hours: Cuebo cannot play it*, and pointing at it gives the reason, *longer than 4 hours*.
- **A file that does not give its length.** Some files do not say how long they are: some
  MP3 files, a FLAC file that does not record its count of samples, some Ogg and AAC files.
  Such a file cannot go to the cache, so it plays only from memory, up to 90 minutes. A
  longer one is refused, after Cuebo has read it up to that point, which takes a while: the
  bar says *This file does not give its length and is longer than 90 minutes: save it again
  as FLAC*, and pointing at it gives the reason in the engine's words. Save it again as FLAC
  and point the track at the new file.

The bottom bar names the problem and what to do; pointing at it always gives the reason as
the engine gave it, in English. A problem it does not know still says *Cannot play this
track's audio file*. When the audio device has a problem too, the track's problem shows as a
second notice beside the device's, and it goes once a later load reads the file. A problem
with the cache shows the same way, beside a problem of the device or of the file; no
problem is told twice.

| Problem | The bottom bar says | What to do |
| --- | --- | --- |
| The file has no sound: a video without a sound track, or an audio file that holds none | *This track's file has no audio* | Point the track at a file with sound. |
| The disk of the cache is full | *Not enough disk space for this track's cache: free some space or clear the cache* | Free space on the disk of Cuebo's data folder, or click **Clear cache**, then select the track again. |
| The track is over 4 hours | *This track is longer than 4 hours: Cuebo cannot play it* | Cut the file into shorter tracks. |
| The file gives no length and is over 90 minutes | *This file does not give its length and is longer than 90 minutes: save it again as FLAC* | Save it again as FLAC and point the track at the new file. |
| The cache cannot be read | *Cannot read this track's cache: clear the cache and load the track again* | Click **Clear cache**, then select the track again. |
| The disk of the cache refuses a file that large (most often FAT32, 4 GB a file at most) | *The cache's disk cannot hold a file this large (FAT32)* | Keep Cuebo's data folder on a disk that is not FAT32 (NTFS, APFS, ext4). |
| The cache cannot be written | *Cannot write this track's cache: check that Cuebo may write to its data folder* | Check the permissions of Cuebo's data folder, then select the track again. |
| Anything else | *Cannot play this track's audio file* | Point at it for the reason. |

**Moving the playhead in a long track.** A seek, **Go to Cue**, a cue picked in the list or
an OSC command to a place whose music is not read yet waits for it, up to 250 ms: the music,
the playhead, the timecode (LTC, MTC, Art-Net) and the OSC cues go on from where they were,
then jump there together. A seek stops waiting as soon as a newer one comes, so a drag on the
ruler is never held back, and it ends where you let go. If the music is not there after
250 ms, the jump goes ahead anyway: the music is
silent until it is read, and the bar says *Music dropped out: the disk could not keep up*.
An [A–B loop](#ab-loop) keeps the music from A on at hand, so each lap comes back at A with
no gap.

### Timecode

**Settings > Timecode** has a group for each output.

- **LTC:** **LTC level** and **Mute LTC**, the same as on the bottom bar. Which channel
  carries LTC is set in [Audio Output](#audio-output).
- **MTC:**
  - **Send MIDI Timecode** turns it on.
  - **MIDI port:** on macOS and Linux the first choice is **Cuebo (virtual port)**: Cuebo
    makes a MIDI port named `Cuebo` that other programs on the same computer can listen to.
    Windows has no virtual MIDI ports: install loopMIDI, make a port in it, and choose that
    port here. For a MIDI interface or a console's MIDI input, choose its port directly.
    **Refresh** reads the list of ports again, and opens the chosen port if it failed before:
    start loopMIDI after Cuebo, then press **Refresh**. While nothing plays it always opens
    the port again, so press it too after the port was removed and made again. Opening
    **Settings > Timecode** does the same as **Refresh**. A saved port that is no longer
    listed stays in the list as *name (not connected)*.
- **Art-Net:**
  - **Send Art-Net timecode** turns it on.
  - **Network interface:** **Automatic**, or the interface to send from, shown as
    *name (address)*. Its own **Refresh** reads the list again, and a saved interface that
    is no longer listed stays in the list as *name (not connected)*.
  - **Broadcast** sends to every machine on the network; **One address** sends to one
    machine, whose IPv4 address goes in **IP address** (for example `192.168.1.50`). An
    address that is not IPv4 is marked and not saved.
  - Art-Net uses UDP port 6454.
- **Offset (frames)**, in the MTC and Art-Net groups, shifts the timecode that output sends
  by -30 to 30 frames, for a receiver that runs early or late. A value outside that range
  becomes the nearest end when you leave the field.
- Each group shows its state: *Off*, *Sending* or *Failed*, with the reason after *Failed*
  (a port that is gone, a network interface that is not there). While MTC has failed, the
  bottom bar says *MTC not sent: see Settings > Timecode* too, and likewise for Art-Net. When
  both have failed it says so in one line: *MTC, Art-Net not sent: see Settings > Timecode*.
  An output that sends again shows *Sending* once it has gone 5 seconds without failing.
- **Restore Defaults** puts back every timecode setting: LTC at -18 dB and not muted, MTC
  and Art-Net off, the virtual port, automatic interface, broadcast, no offsets, and for
  **Timecode in**: **Source** Off, **Follow**, no offset and a freewheel of 10 frames.

### What the outputs do

- **Timecode is the track's offset plus the playhead position**, at the track's frame
  rate, rounded down to a frame. It is the same timecode the clock shows.
- **In the pre-roll** the timecode counts up to the offset while the music is silent.
- **Pause:** LTC goes silent; MTC and Art-Net send the position once more and then stop.
- **Moving the playhead:** LTC starts again on the next frame edge; MTC sends a full-frame
  message with the new position.
- **The audio device of slot 1 is unplugged while playing:** the timecode runs on with the
  playhead, by the computer's clock, and the bottom bar says *Audio device disconnected: music
  is silent, timecode runs on*, or *Audio device disconnected: music and the LTC on it are
  silent, the playhead and other timecode run on* when slot 1 has a channel on **LTC**. Plug
  it back in and Cuebo opens it by itself; the music comes back where the playhead is (see
  [When an audio device goes away](#when-an-audio-device-goes-away)).
- **The audio device cannot be opened:** the bar says *Cannot open the audio device:
  playing silently*, slot 1 says *Could not open the device · Cuebo tries again every
  second*, and the playhead and the timecode run in silence. While the device is listed,
  Cuebo tries to open it once a second, and opens it as soon as it can; then the line goes
  away. A device that is not listed any more is *Not connected* instead, and opened when it
  comes back.
- **A track's audio cannot be played:** the bar says *Cannot play this track's audio
  file*.
- **While playing, the computer does not go to sleep.**

### Limits

- A track can be up to 4 hours long; one longer than 90 minutes plays from a cache on disk
  (see [Long tracks](#long-tracks)).
- The music is played on slot 1; slots 2 and 3 carry LTC, and a copy of slot 1's music
  when **Play music** is on (see *Three device slots*). There is no ASIO on Windows.
- Opening Cuebo a second time does not start a second copy: it brings the open window to
  the front. On Linux with GNOME a minimized window stays minimized; click Cuebo in the dock.

## Following timecode from another machine

*Not yet tried with real equipment* (an LTC input, a MIDI port, an Art-Net console); the
[hardware checklist](hardware-checklist.md#timecode-in) has the checks still to run.

Cuebo can listen to timecode from another machine (a sound desk, a playback computer, a
lighting console) and either show where that machine is or play the music along with it.
It listens to one source at a time.

### Choosing the source

**Settings > Timecode** has two halves: **Timecode in** at the top and **Timecode out** below
it (LTC, MTC and Art-Net, as before). The **Timecode in** group has a **Source**:

- **Off** (the default).
- **LTC audio input:** choose the **Input device** and the **Channel** that carries LTC.
  The input device does not have to be the output device.
- **MIDI Timecode:** choose the **MIDI port** to listen to. On macOS and Linux the list
  starts with **Cuebo In (virtual port)**: Cuebo makes a MIDI port named `Cuebo In` that
  other programs on the same computer can send to. Windows has no virtual MIDI ports:
  use loopMIDI, as for MTC out. Started after Cuebo, its port opens once **Refresh** lists
  it.
- **Art-Net timecode:** choose the **Network interface** and, if you want, a **Stream**
  (0 to 255). With **Stream** empty, Cuebo takes every stream.

The virtual port `Cuebo In` is offered on macOS and Linux, as the output port is.

Settings also has **Offset (frames)**, which shifts the incoming timecode by -30 to 30
frames for a source that arrives early or late (a slow audio interface, for instance).
The group shows its state: *Off*, *No signal*, *Locking*, *Locked*, *Freewheeling* or *Stopped*,
with the reason after a problem (the device or port cannot be opened, the port is in
use, the frame rate differs).

Cuebo does not send out and listen on the same MIDI port: Settings refuses that choice.
Art-Net that Cuebo itself sends is ignored when it comes back in.

Art-Net uses UDP port 6454, and Cuebo does not share it. If another program on the
same computer already holds the port (a console's onPC software, for example), the group
says *Port 6454 is in use*. Close the other program, or listen from another computer.
To try the port again, change any setting of the group, for example **Source** to **Off**
and back.

### Follow and Chase

**Mode** has two choices.

- **Follow:** Cuebo's own transport does not change. The timeline draws a second needle at
  the incoming position, and the clock shows a second line, **IN**, with the incoming
  timecode. Nothing plays and nothing is sent because of the incoming timecode. Use it
  to see where the other machine is and which cue is next.
- **Chase:** Cuebo plays, jumps and pauses to match the incoming timecode, and the music
  comes out of the speakers. The incoming timecode minus the track's offset is the
  position in the track. Before the start of the track Cuebo waits at the start, silent;
  after its end it waits at the end. The first Play on an audio device that has just been
  opened can come up to 200 ms late, while Cuebo waits for the device to tell its delay; the
  position still follows the incoming timecode.

**Follow** is the mode at first. Choosing a source never starts the music by
itself; you switch to **Chase** yourself.

Cuebo does not change the speed of the music to match the other machine. The two
clocks drift apart by a few milliseconds a minute, so when Cuebo is more than 2 frames
away from the incoming position for half a second, it jumps to it. You may hear a small
click at that moment. When the incoming timecode jumps by more than a frame and stays
there, Cuebo jumps to it at once.

With a [long track](#long-tracks) played from the cache, Cuebo does not wait for the music
while the incoming timecode drives, so that it never falls behind the other machine. After a
large jump the music can be silent for a moment, how long depending on the disk, and the bar
says *Music dropped out: the disk could not keep up*.

Cuebo follows on the selected track only and never changes track by itself. When
the incoming timecode belongs to another track, the group says *Incoming timecode belongs
to track …* and Cuebo waits. Selecting another track yourself keeps Chase
on, whatever **Go to the start when changing tracks** says: the incoming timecode places the
new track.

Changing the LTC channel, the audio file, or the file of Media 2 or Media 3 of the track being
chased keeps Chase on, but the music stops for a moment and then plays on at the incoming
timecode. A cue that falls in that moment may not be sent, so make such changes before the show.

While Chase is on, the **Play** button and Space read **Stop chasing**. Pressing
them takes Cuebo back to **Follow**, and **Mode** in the settings turns to **Follow** too.
Pause and any move of the playhead do the same: a click on the timeline, the keys that move
the playhead, go to start or end, a jump to a cue, or the OSC commands
`/cuebo/transport/goto`, `/cuebo/cue/goto` and `/cuebo/transport/stop`; such a move only
stops the chase and does not move the playhead. If you keep dragging, the playhead follows the
mouse once the chase is off. Stopping a chase leaves the transport as it was: if the
music was playing it plays on, from Cuebo's own clock. The next press of Play
or Pause works as usual, so press it once more to stop the music. Choose **Chase** to chase
again. The bottom bar says **Chasing** while it follows. A chase
turns the [A–B loop](#ab-loop) off, and it stays off afterwards.

If the device of slot 1 goes away while chasing, the chase goes on as playing does (see
[When an audio device goes away](#when-an-audio-device-goes-away)): the playhead, the
timecode out, the cues and OSC run on, and only the music is silent. When the device is
back, the music comes in at the playhead with a fade-in of 5 ms.

The timecode Cuebo sends out (LTC, MTC, Art-Net) goes on being made from Cuebo's own
position, so a console downstream sees a steady clock even when the source wobbles. This
makes Cuebo a bridge: LTC in from the sound desk, Art-Net out to a console that has no LTC
input. In **Follow**, the outputs follow Cuebo's own transport as before.

### The second needle

In **Follow** and in **Chase** the timeline draws a second needle, in another colour, at
the incoming position when it falls inside the selected track. Its timecode is the **IN**
line of the clock. It is the same timecode the source sends, less the track's offset,
and the needle moves only when there is a signal.

### When the signal is lost

- **Freewheel:** when the signal stops without warning (an LTC cable that drops a few
  frames, a network hiccup), Cuebo goes on at the last speed for a short time and then
  stops where it got to. The group says *Freewheeling*, then *No signal*.
- A source that stops on purpose (MIDI Timecode's full-frame message, or timecode that
  stands still for 2 frames) stops Cuebo at once, with no freewheel.
- Cuebo never switches to another source or device by itself. The line under **Input
  device** names the device in use, *In use: name* (with **System default**, the name of the
  system's default input), or says *name will not open*. When the **Input device** of LTC is
  unplugged, that line says *name will not open*, and Cuebo looks for the device's name once
  a second. Plugged in again, it is opened by itself on the same **Channel**, within about a
  second, and Cuebo listens on. If the system lists it under
  another label when it comes back (*USB Audio #2* becomes *USB Audio* when its twin is
  not plugged in), Cuebo opens it under that label and keeps it, and the list shows it as
  usual, not as *(not connected)*. A device that is listed but will not open is tried again
  once a second. For MTC and Art-Net, the group still says *Cannot open the timecode input*
  when the port cannot be opened.
- Cuebo looks for the input device only when it was lost while it ran. It does not look in
  two cases: the device was already missing when Cuebo started, or when the Timecode
  settings were last changed; or the **Input device** is **System default**, which has no
  name to look for. Then plug the device in and set **Source** to **Off** and back to **LTC
  audio input** (or choose the device again in **Input device**): Cuebo opens it.

The freewheel lasts **10 frames**. **Freewheel (frames)** in the same group sets it
from 0 to 250 frames.

### A different frame rate

Set the track to the frame rate of the machine that sends. If they differ, Cuebo still
follows, but the group says *Incoming rate (25) differs from this track (30)* and the
numbers will not agree. Cuebo does not change the track's frame rate for you. LTC and
MIDI Timecode report their rate; Cuebo needs about a second of LTC to tell 29.97 from 30.

### Show Mode and timecode in

Show Mode locks the **Source** and the **Mode**, since changing them in the middle of a
show is dangerous. **Stop chasing** still works. Quitting while Cuebo chases asks
*Quit while playing?*, as it does for playback. If the signal is lost, Cuebo freewheels and
stops; it does not look for another source.

## OSC: messages from the cues, and commands from other machines

OSC is a short message sent over the network to a program or a console: QLab, a lighting
desk, a projector. A cue can send one when the music reaches it. Another machine can also
send commands to Cuebo, such as Play or Go to cue 12.

### A message in a cue

Tick **OSC** and **COMMAND** in **Settings > Cues** to get the two columns. They are off at
first. Double-click a cell, or press Enter on it, to edit it as you edit NOTE.

A message is written as one line:

```
[QLab] /cue/12/go
/light 1 0.5 "two words"
/fx/strobe true
```

- **`[name]`** is the name of a destination in Settings > OSC. Without it the message goes
  to the first destination.
- **The address** comes next. It starts with `/` and has no spaces.
- **The arguments** follow, separated by spaces:
  - `12` and `-3` are whole numbers;
  - `1.5` is a number with a decimal part. Use a dot, not a comma;
  - `"two words"` is text. Inside the quotes, `\"` is a quote and `\\` is a backslash;
  - a word with no quotes, such as `hello`, is text too;
  - `true` and `false`, in small letters, are yes and no.
- A word that starts like a number must be one. `1,5`, `12abc`, `1.2.3`, `+5`, `.5`, `5.`
  and `1e3` are refused, not sent as text. A whole number must fit in 32 bits.
- At most 16 arguments, 256 bytes for the address and for each text, 512 characters for the
  cell, and 1024 bytes for the whole message.

A cell that does not read has a red edge. Its tooltip says where and why: *Character 4: this
looks like a number but is not one (use a dot: 1.5)*. While you type, the same line shows
under the cell. A message that does not read is kept, so that you can mend it, and is not
sent. A text of more than 512 characters is refused, not cut.

### Names in braces

A name in braces is replaced by a value of the cue before the message is read. Capitals do
not matter.

| Name | Is replaced by |
|---|---|
| `{CueID}` | The cue number; empty without one. |
| `{CueType}` | The name of the cue type. |
| `{CueLabel}` | The label. |
| `{Command}` | The COMMAND of the cue. |
| `{Note}` | The note. |
| `{PositionSeconds}` | The time of the cue in seconds from the start of the music, as a number. The track's offset is not counted. |
| `{PositionHHMMSSFF}` | The time the cue list shows, with the track's offset, as text. |
| `{Fade}` | The fade time up of the cue, in seconds, as a number. |
| `{OutFade}` | The fade time down, in seconds, as a number. |

- **Text** (`CueID`, `CueType`, `CueLabel`, `Command`, `Note`, `PositionHHMMSSFF`) among the
  arguments becomes one text argument, whatever it holds: quotes, spaces and backslashes
  cannot break the message. `/text {CueLabel}` with the label `Say "hi"` sends
  `/text "Say \"hi\""`. Inside quotes you wrote yourself, the text is only escaped:
  `/text "Cue {CueID}: {CueLabel}"` sends one text.
- **In the address**, the text is put in as it is, except that each space and quote becomes
  `_`: `/cue/{CueID}/start` with cue 12 sends `/cue/12/start`, and a label `Intro A` in
  `/go/{CueLabel}` sends `/go/Intro_A`.
- **Numbers** are written with up to 3 decimals and at least one: 12 is `12.0`, 12.3456 is
  `12.346`. A missing fade is `0.0`. A number is never put in quotes.
- A name that Cuebo does not know, or one with no closing brace, stays as it is. Nothing is
  replaced inside `[name]`, and a value that looks like a name is not read again.

**COMMAND** is free text for the receiving console. Cuebo does not run it. It goes into the
CSV file when you export cues, and you can send it with `{Command}`.

### The message of a cue type

In **⋯ › Edit Cue Types…** each type has a **Default OSC** line. A cue of that type whose own
OSC cell is empty sends the message of its type. The cell shows it dimmed. A message of a
type that does not read is red there too.

### When the messages go

- A message goes at the moment the music of the cue is heard, as the LTC for that moment
  does. The cues of a follow-on type go where their frame is.
- Cues on the same frame go in the order of the list. Each message is a packet of its own,
  sent by UDP.
- **Moving the playhead:**
  - Cues that the playhead jumps over are not sent.
  - After a jump back of half a second or more, playing sends the cues after the new place
    again.
  - A jump back of less than half a second, such as the small catch-up of a chase, sends
    nothing again.
  - An [A–B loop](#ab-loop) sends its cues again each round, however short it is.
  - Pausing and playing again at the very place of a cue does not send that cue twice.
- A cue is not sent when its type is hidden on its track.
- A cue with no message, or one that does not read, sends nothing.
- With **Mute OSC** on, nothing is sent but the cues go by: turning it off in the middle of a
  song does not send the ones you missed.
- When a message cannot be sent, the others still go. The destination counts what was not
  sent.
- A destination that sends later still gets a cue heard just before you pause, stop, seek or
  load another track, after you do. One that sends earlier may already have the cues that come
  just after that place.
- Changing a destination's offset or address in the middle of a song sends nothing again; a cue
  still waiting for its offset goes to the new address. Turning Send OSC on, or adding or
  removing a destination, in the middle of a song sends only the cues still ahead.

### Settings > OSC

**OSC out**

- **Send OSC** is off at first. A project that someone else made cannot send a thing until you
  turn it on here: destinations belong to your computer, never to the project file.
- **Send status** is off at first. While **Send OSC** is on, it sends to every destination,
  when they change, `/cuebo/abloop/state` (the A–B loop of the loaded track),
  `/cuebo/volume/state` (OUT, 0–255), `/cuebo/transport/state` (1 while playing) and
  `/cuebo/chase/state` (1 while chasing). See [Status messages](#status-messages).
- Up to five destinations, added with **Add destination**, each with:
  - **Name**: not empty, not the name of another, and without `[` or `]`;
  - **IP address**: an IPv4 address, such as `192.168.1.50`;
  - **Port**: 1 to 65535;
  - **Network interface**: **Automatic**, or the one to send from;
  - **Offset (ms)**, from -250 to 250: a positive value sends later, a negative one earlier,
    for a receiver that is slow or fast. A value outside is held at the nearest end.
- Each destination shows *Off*, *Sending* or *Failed*, with how many messages were sent and
  how many could not be.
- A destination cannot be the address and port on which Cuebo listens: it would hear its own
  messages. Settings refuse it and say so.

**OSC in**

- **Listen for commands** is off at first.
- **Listen on**: **This computer only** at first, or a network interface. Choose a network
  interface to be heard from other computers.
- **Listening port**: 8000 at first. If another program has it, the group says *Port 8000 is
  in use*. If the interface chosen in **Listen on** is gone, it says *The network interface
  is not there*.
- **Allowed senders**: IPv4 addresses, separated by commas. Empty means every computer that
  can reach the interface chosen above. A list in which none is an address, say a name typed
  into settings.json, is not empty: Cuebo does not listen, and the group says *None of the
  allowed senders is an IPv4 address, so OSC in stays closed*. When only some are no address,
  the others are heard, and a line under the list says that each sender must be one.
- The group shows *Off*, *Listening* or *Failed*, how many commands came in and were dropped,
  and the last command.

**Mute OSC** on the bottom bar, next to Mute LTC, stops the messages of the cues at once. It
works in Show Mode. **Restore Defaults** empties the section.

**Safety**

- **Allowed senders** only compares IP addresses. A computer on the same network can fake the
  source address of a UDP packet, so this is not a password or any kind of sign-in.
- At first Cuebo listens on this computer only. When it listens on a network interface, use
  it only on a show network you trust.
- The commands drive playback, choose a cue or a track, set the OUT volume, turn the Notes
  Overlay on or off, and save the project to its own file; they never edit the project.
- A project from someone else can hold OSC messages. While **Send OSC** is on, they go to the
  destinations set on this computer as soon as you press Play. Cuebo says so when the project
  opens (see below); if the project is not yours, read its OSC column first.

### Commands from other machines

Cuebo takes these OSC messages. None of them changes the project, so they work in Show Mode
too, except the two of the A–B loop, which Show Mode and a chase ignore. They do nothing while
no project is open, on the start screen, volume, label and save included; only the two of
`/cuebo/system/` are answered at any time. Like the other commands, they do not wait for an
open dialog.

| Address | Argument | Does |
|---|---|---|
| `/cuebo/transport/play` | none | Play |
| `/cuebo/transport/pause` | none | Pause |
| `/cuebo/transport/stop` | none | Pause and go to the start of the track |
| `/cuebo/transport/playpause` | none | Play or pause |
| `/cuebo/transport/goto` | seconds, a number | Go to that time of the track |
| `/cuebo/cue/next`, `/cuebo/cue/prev` | none | The next or the previous cue |
| `/cuebo/cue/goto` | the cue number or the label | Go to that cue of the selected track |
| `/cuebo/track/select` | a number from 1, or a name | Select that track |
| `/cuebo/track/next`, `/cuebo/track/prev` | none | The next or the previous track |
| `/cuebo/chase/stop` | none | Stop chasing |
| `/cuebo/abloop` | none, or `0` / `1` (`false` / `true` too) | With none, turn the [A–B loop](#ab-loop) of the loaded track on or off; with `0` turn it off, with `1` on |
| `/cuebo/abloop/set` | two numbers: A and B, in seconds from the start of the music, not negative | Set A and B of the loaded track's loop and turn it on; a B before A swaps them; both at or past the end of the track: ignored |
| `/cuebo/volume/set` | a number from 0 to 255, whole or not; outside, the nearest end | Set the **OUT** volume (table below) |
| `/cuebo/volume/adjust` | a number with a sign, whole or not, such as `10` or `-2.5`; held from −255 to 255 | Add it to the volume on the same 0–255 scale, held from 0 to 255 |
| `/cuebo/label/show`, `/cuebo/label/hide` | none | Turn the [Notes Overlay](#notes-overlay) on or off, as **Tools > Enable Note Overlay** does |
| `/cuebo/project/save` | none | Save the project to its file. Nothing is saved when the project has no file yet, such as a backup just opened (a line says *Not saved over OSC: the project has no file yet*), or while a save is under way (*Not saved over OSC: a save is under way*) |
| `/cuebo/system/ping` | none; one is ignored | Answer `/cuebo/system/pong`, with no argument |
| `/cuebo/system/version` | none | Answer `/cuebo/system/version` with the version of Cuebo as text, such as `"0.1.0"`. A `version` that carries an argument is an answer, not a question: it is dropped and counted, so that two Cuebos do not answer each other for ever |

- A cue is found by its number first (5.0 is cue 5), then by its label. A cue of a type hidden
  on the selected track is not found. If there is none, a line says so.
- Anything else is dropped and counted. No command turns Show Mode on or off or edits the
  project, and only the volume and the Notes Overlay change a setting.
- The two answers go back to the address and port the question came from, straight from the
  port Cuebo listens on, whatever **Send OSC** and **Mute OSC** say. Only a question that
  passed every filter is answered: **Allowed senders**, the limit below, and not sent by Cuebo
  itself. A bundle gets one answer, for its first question; the questions after it are
  dropped and counted. A question from a multicast or broadcast address gets no answer.
  Nothing else is sent back to the sender of a command.
- *Last command* in Settings > OSC shows `ping` or `version` for a question that is answered.
  A question that gets no answer, such as one from a multicast or broadcast address or one
  after the first of a bundle, does not show there and is counted as dropped.
- At most 50 commands a second from one address are taken.

The volume scale is even in dB: `dB = −60 + 60 × v / 255`, where 0 is off, as **OUT** at its
lowest, and 255 is 0 dB. Some values:

| Value | OUT |
|---|---|
| 255 | 0 dB |
| 191 | −15.1 dB |
| 128 | −29.9 dB |
| 64 | −44.9 dB |
| 0 | *Off* |

- The sound changes at once. The setting is written to disk half a second after the last
  volume message, so a fade by OSC does not write the file at every step.
- A volume set by OSC keeps its decimals, and the bottom bar shows it with one decimal, such
  as `-29.9 dB`; a whole number shows as before, such as `-6 dB`. At a level such as
  −29.88 dB the slider's knob stands at the nearest step (−30) while the label says
  `-29.9 dB`; dragging the slider goes back to steps of 1 dB.
- **Restore Defaults** in Settings > Audio Output drops a level that OSC set and that is not
  written to the file yet, and puts **OUT** back to 0 dB.

### Status messages

With **Send status** ticked in Settings > OSC, while **Send OSC** is on and **Mute OSC** is
off, Cuebo tells every destination what it is doing, so that a controller can show it. The
messages leave from the same port as the messages of the cues.

| Address | Argument |
|---|---|
| `/cuebo/transport/state` | `1` while playing, also when a chase started it; `0` when not |
| `/cuebo/volume/state` | the **OUT** volume on the 0–255 scale above, a whole number: `round((dB + 60) × 255 / 60)`, so a whole value set by OSC comes back as it went in; one with a decimal comes back rounded (`12.5` comes back as `13`) |
| `/cuebo/chase/state` | `1` while chasing timecode from another machine, `0` when not |
| `/cuebo/abloop/state` | the state of the A–B loop (below) |

- Each goes when it changes, from the slider, from OSC or from Settings, at most once in each
  tenth of a second for each address; the last value always goes.
- The whole set, the loop's state and the three above, goes once when **Send status** is
  ticked, when **Send OSC** is turned on, when a destination is added or its address, port or
  interface changes, when **Mute OSC** is turned off, and when a destination that failed is
  tried again (the same settings saved again). A change of a destination's **Offset (ms)**
  alone sends nothing. Nothing is sent on a timer.
- A message the shell refuses is not tried again until the next change, as for the loop's
  state.
- Cuebo sends no recording or connection status, and not the play position.

### The state of the A–B loop

The status messages include what the [A–B loop](#ab-loop) of the loaded track does.

| Address | Arguments |
|---|---|
| `/cuebo/abloop/state` | Three: on (`1`) or off (`0`), a whole number; then A and B, in seconds from the start of the music, numbers with a decimal part |

- A and B are those the loop band shows: an A not set is the start of the track, a B not set
  its end, and A is never after B. They are sent while the loop is off too.
- On is `1` only while the loop plays. A chase turns the loop off, so it sends `0`.
- With no project open or no track loaded, the message is `0 0.0 0.0`.
- It goes when on, A or B changes, and when another track is loaded. While an edge of the loop
  is dragged, at most one message goes in each tenth of a second, and the last value always
  goes.
- It also goes once at each of the times the whole set goes (above). It is not sent again on
  a timer.
- **Mute OSC** stops it, as it stops the messages of the cues. It counts in what each
  destination sent and could not send.
- It goes to the destinations of this computer only, never back to the sender of a command,
  and no command asks for it.

### Show Mode and OSC

In Show Mode the cells OSC and COMMAND cannot be edited, and the destinations, the
interface, the port and the **Allowed senders** of Settings > OSC are locked, with
**Send OSC**, **Send status** and **Listen for commands**; in fact the whole section is
locked, **Add destination**, **Remove** and **Restore Defaults** included. The messages of
the cues still go, **Mute OSC** still works, and so do the commands that come in, volume,
label and save included, all but `/cuebo/abloop` and `/cuebo/abloop/set`, which are ignored.

### When you open a project

If **Send OSC** is on and the project has an OSC message in a cue or a cue type, a line says
*This project sends OSC to* and the names of your destinations. Nothing is sent before you
play, and the destinations are always yours, never the project's.

## Video

A track can have up to two videos besides its music. The music always comes from the audio
device; the videos play in silence and follow it.

### Notes Overlay

The Notes Overlay shows the note of the cue just passed, large, over the video: the last cue
at or before the playhead. A cue without a note shows nothing, even when an earlier cue has
one, and nothing shows before the first cue. With **Show the cue ID before the note**, the cue
number comes first (`12 House to half`); a cue without a number shows its note alone.

Turn it on or off with **Tools > Enable Note Overlay**: the wrench button at the top of the
track list, next to the project menu. The item has a tick while the overlay is on. On macOS
it is also **Tools › Enable Note Overlay** in the menu bar; that item has the same tick, and
does nothing while a dialog is open. It works in Show Mode too, since it only changes what is
shown.

**Settings > Video**, group **Notes Overlay**:

| Setting | At first | What it does |
|---|---|---|
| **Show the Notes Overlay** | off | The same switch as Tools > Enable Note Overlay. |
| **Text size (px)** | 48 | From 12 to 200. A number outside is held at the nearest end when you press Enter or leave the field. |
| **Shrink the text to fit** | on | A note too long for the picture is drawn smaller until it fits, never below 12 px. |
| **Position** | Bottom | **Top**, **Middle** or **Bottom** of the picture. |
| **Text colour** | Cue type colour | **Cue type colour** (the colour of the cue's type), **Black** or **White**. |
| **Show the cue ID before the note** | on | The cue number, then the note. |
| **Background colour** and **Background opacity (%)** | black, 70 % | The box behind the text. 0 % shows no box, 100 % hides the picture behind it. |

The group **Video window** has **Show the timecode**, **Show the countdown** and
**Show the Cuebo logo in the corner**, all on at first; they apply to the video window
(below). **Restore Defaults** puts the section back and keeps where the video window was.
Show Mode locks the section.

### Media 2 and Media 3 on a track

The music of a track is its main slot, which every track must have. The track dialog has two
more groups, **Media 2** and **Media 3**, for a second and a third file that plays with it.
Each takes an audio file (`wav`, `mp3`, `flac`, `m4a`, `aac`, `ogg`) or a video file (`mp4`,
`m4v`, `mov`, `webm`). Each group has:

- **Choose File…**, for the file, and **Remove**;
- **Offset (seconds)**, from −3600 to 3600, such as `-2.5`: a positive offset starts the slot
  later than the music, a negative one starts it earlier, inside the file. It moves the
  picture and the sound together. A number past an hour is held at 3600 or −3600; a text that
  is not a number turns the field red and **Done** waits for a good one;
- a volume slider, *Volume of Media 2* (or 3), from −∞ (−60 dB, off) to 0 dB, in steps of
  0.5 dB, 0 dB at first; the value is shown next to it, such as `−6 dB` or `−∞`;
- **Mute**, which turns the sound of the slot off and keeps its volume;
- **Show**, for a video file only: with it off, the slot's video is not shown. It does not
  change the sound.

The music has a volume slider of its own too, *Volume of the main file*, from −∞ to 0 dB,
but no **Mute**.

Like the other fields of the dialog, they apply when you press **Done**, as one undo step.
Show Mode locks them.

**The sound.** The sound of Media 2 and Media 3 plays with the music, sample for sample, moved
by the slot's offset; before the slot starts and after its file ends, the slot is silent. The
three are added together into *Track Audio* and go where the
[channels](#audio-output) send Track Audio. A slot has no channels of its own. Nothing holds
the sum down: three loud files together can pass 0 dBFS and clip. Watch the
[level meters](#level-meters) and lower a volume when a meter turns red.

- The sound of a slot is read once the music of the track is in, and never holds **Play**
  back. It is read into a cache on disk whatever its length, as a track longer than 90
  minutes is (a file that does not give its length, or a computer with no data folder, keeps
  it in memory). While a slot is being read it says *Preparing… 42%*, in the track dialog and
  in Media Line-Up, and it is silent; once it is ready it comes in at the right place, also
  in the middle of playing. A slot that comes in while playing stays silent until its first
  block of sound is read, then fades in over 5 ms, so it does not click. Like a track, a
  slot is at most 4 hours long.
- A seek far into the track waits for the sound of the slots too, as for the music: at most
  250 ms in all, for every slot together. A slot not ready by then is silent for a moment
  and comes in at the right place.
- The volume and **Mute** of a slot belong to its track: they do not change Media 2 or
  Media 3 of another track.
- A change of volume, of **Mute** or of offset while playing does not load the track again.
  A new volume or **Mute** ramps in over 10 ms, so it does not click. A new offset fades the
  slot out, moves it, and fades it back in at its new place, instead of jumping.
- If the disk does not give the music of a slot in time, only that slot is silent for a
  moment; the playhead and the LTC do not move, and the bar says *Music dropped out: the disk
  could not keep up*, as for the music of the track.
- The [level meters](#level-meters) of slot 1 measure the sum, Media 2 and Media 3 included.
- Cuebo reads the sound of a video in `mp4`, `m4v` and `mov` when it is AAC-LC (mono or
  stereo) or PCM. In any other case, such as a `webm` file, or AAC with more than two
  channels, the video still plays, without sound, and the track plays as usual.

When the sound of a slot cannot be played, the track still plays without it, and the slot
says why, in the track dialog and in Media Line-Up:

| Why | The slot says | What to do |
| --- | --- | --- |
| No sound Cuebo can play: a video without sound, or a sound format it does not read | *This file has no audio Cuebo can play* | Save the sound again as AAC-LC or PCM (or as a separate audio file). |
| A file longer than 4 hours | *This file is longer than Cuebo can play* | Shorten the file, or split it into two tracks. |
| The file cannot be opened | *Can't open this file. It may have been moved or deleted.* | Check that the file is where it was, then choose it again. |
| The sound in the file is damaged | *The audio in this file is damaged.* | Export the file again from its source. |
| The disk of the cache is full | *Not enough disk space to prepare this file.* | Free some space on the disk of Cuebo's data folder, or click **Clear cache**, then select the track again. |
| Cuebo could not start reading it | *Couldn't start preparing this file.* | Select the track again; if it stays, restart Cuebo. |

**The picture.** Only one video is shown, in the video area and in the video window: the
first of Media 2 and Media 3 that is a video and is shown. An audio file in Media 2 leaves
the picture to a video in Media 3. Against the music:

- the picture is black until the video starts: with no offset that is the first sample of
  the music, so the pre-roll is black; a positive offset keeps it black for that many seconds
  of music. With a negative offset the video already runs during the pre-roll, and stopped at
  the start the picture shows the frame the music will start on (that many seconds into the
  file);
- a video shorter than the music holds its last frame;
- a video longer than the music stops at the frame where the music ends.

A video that is not found when the project opens gets the same warning as missing music in
the track list, with the label *Locate the missing files for …*. The dialog it opens names each
missing file with **Locate Media 2…** or **Locate Media 3…**; the offset, the volume,
**Mute** and **Show** of the slot stay as they were. Choosing the same file again with
**Choose File…** in the track dialog finds it too. Until then Cuebo does not read the old
path, and the video area says *Video file not found*. The file of each slot, its offset,
volume, mute and whether it is shown are saved in the project (version 8 of the
[project file](project-file-format.md)).

A project saved before this version that has a video in Media 2 or Media 3 opens with that
slot muted, so that it sounds as it did: turn **Mute** off to hear it. A file put in a slot
from now on is not muted.

### Media Line-Up

Media Line-Up lines Media 2 and Media 3 up with the music by dragging, instead of typing the
offset, and sets their volume.
Turn it on or off with **Tools > Media Line-Up** (the item has a tick while it is on) or with
Ctrl+L (Cmd+L on a Mac), which you can change in Settings > Shortcuts. On macOS it is also
**Tools › Media Line-Up** in the menu bar; that item has the same tick, shows the key it has
in Settings and follows a change there, and does nothing while a dialog is open. It only
changes what is shown, so it works in Show Mode too, and it is off whenever Cuebo starts.

While it is on, a lane under the waveform shows each of Media 2 and Media 3 of the selected
track that has a file: a bar from where the slot starts to where it ends, with the slot and
the file name. A slot with sound Cuebo can read draws its waveform in the bar; a video
without readable sound keeps a plain bar. A hidden slot keeps its lane, drawn faint. A file
whose length Cuebo could not read (yet) has a faint bar that runs to the end of the track; it
can still be dragged. Each lane also has the slot's volume slider and an **M** button (*Mute
Media 2*), and says *Preparing… n%*, or why its sound cannot be played (see the table
above), when that is so.

- Drag a bar sideways to move its slot, picture and sound together. The offset lands on a
  frame of the track; hold Shift for steps of one millisecond. A move of less than 3 pixels
  moves nothing.
- The offset stays from −3600 to 3600 seconds, as in the track dialog.
- The bar follows the pointer, and the project changes once, when you let go: one undo step.
  Escape during the drag puts the bar back and changes nothing.
- Choosing another track, turning Media Line-Up off or turning Show Mode on during a drag ends
  it, and nothing is changed. In Show Mode the bars cannot be dragged.
- A drag on a bar neither moves the playhead nor changes the cue selection.
- Dragging the volume and letting go is one undo step, and so is a click on **M**. Both
  change the sound at once, while playing too, without a click or a gap. Show Mode locks
  them, as it locks the bars.

### Files Cuebo plays

Cuebo takes `mp4`, `m4v`, `webm` and `mov` files as video. Whether the picture plays depends
on the codecs of the system's web view, not on Cuebo: Windows uses WebView2, macOS WebKit,
Linux WebKitGTK. The web view plays the picture only. The sound of a video is read by Cuebo
itself and plays with the music (see [Media 2 and Media 3](#media-2-and-media-3-on-a-track)).

When a file cannot be played, the video area says *Cannot play this video:* and the name of
the file. The music, LTC, MIDI Timecode, Art-Net and OSC go on as before.

**Linux** plays video through GStreamer. On Ubuntu 24.04 install two more packages:

```
sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav
```

H.264 needs `gstreamer1.0-libav`. Without these two packages no video plays at all, not even
VP9 in WebM, which GStreamer on its own can read. With them, on Ubuntu 24.04, both an H.264
`mp4` and a VP9 `webm` played in a test, and a seek landed on the right frame each time, in
17 to 34 ms (about 0.1 to 0.2 s for the first seek after starting).

### The video area

When the selected track has a video that is shown, the area below the waveform shows it: the
first of **Media 2** and **Media 3** that is a video and is shown. The next cue and its
countdown become a strip under the picture, with the button **Open the video window**
(**Close the video window** while it is open), and the Notes Overlay is drawn over the
picture. A track without a video keeps the area as it was, with the track details or the
Timeline Breakdown.

Cuebo aims to keep the video within 40 ms of the music while playing (one frame at 25 fps; the
same 40 ms at every frame rate), and to reach the right picture within half a second after a
seek, a change of track or a jump while chasing. It moves the picture only when it is more
than 80 ms off, or between 40 and 80 ms off several times in a row, so that a steady video is
not stopped for nothing. While the video is still seeking or has no picture yet, it is not
asked to seek again, and two seeks are at least 100 ms apart, so that a file slow to load is
not asked over and over. This has not yet been measured on real hardware.

### The video window

The video can also go to a window of its own, for another screen. Open or close it with
**Window > Video Window** (the window button at the top of the track list; the item has a tick
while the window is open), with the button in the video area, or with a key you set for
**Open or close the video window** in Settings > Shortcuts (it has none at first). On macOS it
is also **Window › Video Window** in the menu bar; that item has no tick, shows the key you gave
it (not a punctuation key such as `,`, nor Space or a key past F12), can always be chosen, and does nothing while a dialog
is open. There is one video window. It is there only
in the desktop app, not in a plain browser.

- It opens on the screen and at the place where it was last. If its saved place no longer fits
  on that screen, it opens in the middle of that screen; if that screen is no longer
  connected, in the middle of the main screen. Never outside a screen. Wayland on Linux names
  no main screen, so there it is the screen the main window is on (the first screen the system
  lists when that is not known); Wayland may also not let Cuebo put the window where it was.
- Double-click it or press F to fill the screen; Esc leaves full screen. Full screen left with
  the system's own button or keys is noticed too. A window closed in full screen opens in full
  screen next time.
- It shows the video of the track loaded to play, which is normally the selected one: the
  same slot as the video area, the first of Media 2 and Media 3 that is a video and is shown.
  A track without a video shows *No video for this track*.
- It takes at most 20,000 cues of a track and 256 cue types, and a label, note or file name
  of at most 4096 bytes. A track with more shows its first 20,000 cues and the long texts cut
  short, and a message in the main window says so, once for that track. When the window
  cannot be updated, a message says why and Cuebo tries again within a second. When the window
  cannot be opened or closed, a message says why too.
- Under the picture: the timecode and the next cue's label (or number) with its countdown,
  each switched in Settings > Video, group **Video window**. Over it: the Notes Overlay, when
  it is on.
- In the top-right corner: the Cuebo logo, over the picture, 5 % of the window in from the
  right and from the top, and 44 px high in a window 1080 px high; it grows and shrinks with
  the window and takes no clicks.
- Nothing in the video window changes the project. It has no right-click menu and cannot be
  reloaded. Its only control is full screen, which Show Mode leaves alone, as it does the
  button and the menu that open and close the window.
- Quitting Cuebo closes it. Closing the main window asks *Quit while playing?* first
  only when Show Mode is on and the music is playing; otherwise it asks only about unsaved
  changes.

### Measuring how far the video is from the music

Make a test track whose music has a short click and whose video has a flash at the same time,
and put a cue there. Play it, and record the screen together with the sound (a screen recorder
that takes the system's sound, or a phone filming the screen and the speakers). Step through
the recording frame by frame in a video editor and count the frames between the flash and the
click. 40 ms or less, at every frame rate, is what Cuebo aims for (see
[The video area](#the-video-area)); if the video is always late or early by the same amount,
set that amount as the slot's offset.

## Running a show

### When a track ends

What a track does when its audio runs out is one of three things:

| Choice | What happens |
|---|---|
| **Stop** | Playback stops at the end of the track. This is how Cuebo started out, and it is the setting at first. |
| **Play the next track** | The next track is selected and plays on, with no gap in the music. |
| **Go to the next track and wait** | The next track is selected and stops at the start of its pre-roll. Press Play to start it. |

Set it for every track in **Settings > Tracks** (*When a track ends*), and override it for
one track in the track dialog. There, *As in Settings* follows the setting, and it names
the choice it stands for. The choice belongs to the track that is ending, and a track's own
choice is saved in the project. If you change it while the track plays, the new choice
holds at once.

The *next track* is the one right below in the track list. The last track has none, and
neither has a track whose next track has no audio to play (no file, a file that is not
found, or an empty one): the track simply stops at its end.

While Cuebo chases timecode in, none of the three happens: when the timecode runs past the end
of the track, Cuebo stands at the end and waits for the timecode (see
[Follow and Chase](#follow-and-chase)). If you stop chasing while it stands there, the track
stays at its end, even with **Return to start on stop** on, and what it does at its end is not
run then; Play starts it over, as Play at the end of any track does.

With **Play the next track**:

- Cuebo reads the next track ahead while the first one plays, so the change needs no wait.
  If the next track is long and is not ready yet when the first one ends, Cuebo still
  changes to it and starts it as soon as it is ready. This holds once the waveform of the
  next track has appeared. If you open a project and play a short track at once, and the
  track ends before the next track's waveform has appeared, Cuebo has not yet been told of
  the next track and stops at the end instead.
- The music is not cut and does not repeat a sample at the change. The next track starts
  with its own pre-roll: the music is silent for that time while the timecode runs.
- The timecode jumps to the next track's offset, which can be anything: with track 1 at
  `01:00:00:00` and track 2 at `02:00:00:00`, the timecode goes from the end of track 1
  straight to `02:00:00:00` minus track 2's pre-roll. LTC starts again on the first frame
  edge of the new track, MIDI Timecode sends a full-frame message, and Art-Net follows.
- The track list selects the next track, and the waveform and the clock change to it.
- **Return to start on stop** does not apply at the change.
- Routing, music volume and LTC level stay as they are.

Cuebo never changes to a track you have just moved away from. If you select another
track before the end, that track plays on with its own choice, and if you change the next
track (its file, offset or place in the list), the change is taken into account at once.

Only two tracks are kept in memory: the one that plays and the one after it. A track longer
than 90 minutes plays from its cache on disk instead (see [Long tracks](#long-tracks)). A
long next track that is not in the cache yet is read while this one plays, and the bar says
*Next track: preparing music… n%*; if it is not ready at the change, Cuebo changes to it and
waits until it is ready, then plays, and **Pause** cancels that (see
[Long tracks](#long-tracks)).

### Show Mode

Show Mode locks the project so that a stray key or click cannot change it during a show.
Turn it on with the lock button, next to the **A–B loop** button on the bottom bar,
or with a key of your own (see below). While it is on, the bottom bar says **Show Mode**
and the button is lit. It is off whenever Cuebo starts: it is never saved.

While it is on, **nothing in the project changes**:

- Cues cannot be dropped, moved, copied, labelled, numbered, faded, cut, pasted or
  deleted, by keys, mouse, or the cue list. A click on a cue type drops nothing.
- Tracks cannot be added, dropped onto the window, renamed, recoloured, reordered,
  relinked or deleted, and the track dialog does not open.
- Cue types and templates cannot be changed or loaded, and nothing can be imported.
- Undo and redo do nothing.

Turning Show Mode on also turns the [A–B loop](#ab-loop) off, and the loop stays locked
while Show Mode is on.

These still work: Play, Pause, the position slider and moving the playhead, going to a
cue (the cue keys, **Go to Cue**), choosing a track, **Return to start on stop**,
Timeline Breakdown, Save, opening a project and Settings (so that you can still fix an
audio device during a show). Selecting tracks and cues, and copying cues, also work, and so
do **Export Cues…** (Mod+Shift+E), **Save Template…** and the three **Export Audio File**
items: they only read the project. Only **Import Cues…**, **Load Template…** and **Edit All
Tracks…** are off in the project menu.

Turning Show Mode off while the music plays asks first: *Turn off Show Mode while
playing?*, with **Turn Off** and **Cancel**. Closing the window or quitting while the
music plays in Show Mode asks *Quit while playing?*, before the question about unsaved
changes if there is one. Double-clicking a `.cuebo` file in Show Mode, playing or not,
asks *Open another project in Show Mode?*, also before the question about unsaved
changes; **Open…** in the project menu does not ask it. **Cancel** is the button that has
the keyboard, so Enter keeps you where you are.

Show Mode has no key at first. To give it one, open **Settings > Shortcuts** and click
*Turn Show Mode on or off* (see [Changing keys](#changing-keys)).

## Cue types

A cue type is a department or a kind of cue: Lighting, Sound, Video and so on. A new
project starts with seven: Lighting, Sound, Video, Pyro, Choreo, Notes and Standby.

The bar above the waveform has one key per type shown on the selected track. The first ten
carry the number key that drops a cue of that type (1 to 9, then 0), so the number keys
follow the selected track.

- **Drop a cue:** click a type. The cue lands on the frame under the playhead on the
  selected track, and is selected. In the pre-roll it lands on the first frame of the
  music. If a cue of that type is already on that frame, that cue is selected instead.
  A locked type drops nothing.
- **Solo:** Alt/Option-click a type to see only its cues. Alt/Option-click more types to
  add them, or a soloed one to take it away; taking away the last one leaves solo. The
  other types are dimmed and do nothing. **S**, at the left of the bar, leaves solo;
  Alt/Option-click on **S** clears the choice and stays in solo. Solo is not saved and
  ends when you change track or open the cue type editor.

**⋯ › Edit Cue Types…** lists every type, hidden ones included. In each row you can
rename the type (press Enter or leave the field), pick its colour, untick **Shown** to
hide it (its cues leave the waveform and the cue list, and the number keys of the types
after it move up), tick **Locked** to protect its cues from changes, move it up or down,
and delete it. **⋯ › New Type** opens the same dialog with the cursor in the new type's
name. Names are unique, ignoring capitals, and up to 40 characters. Deleting a type that
has cues asks first, and deletes its cues with it. A locked type cannot be deleted: unlock
it first. Each change is one undo step.

### Shown or hidden on each track

Cue types can be shown or hidden for each track, or for the whole project.

- **Per track** is how a new project starts. **Shown** in the cue type editor then shows or
  hides the type on the selected track only; with no track selected it cannot be changed. A
  new track hides what the selected track hides (with none selected, every type shows), and
  a new cue type shows on every track.
- **For the whole project** is how a project saved before this way existed opens, so it looks
  as it did. **Shown** then shows or hides the type on every track.
- **⋯ › Cue Type Visibility Per Track** in the cue type menu has a tick while it is per track,
  and switches between the two. What shows on a track keeps showing there: switching to per
  track gives every track what the project hid, and switching to the whole project hides a
  type only when it was hidden on every track.
- **⋯ › Reset Type Visibility to Used Types** shows only the types that have cues and hides
  the others: per track, each track shows the types it has cues of; for the whole project,
  the types that some track has cues of.
- **⋯ › Copy Type Visibility to All Tracks** makes every track hide what the selected track
  hides, and show what it shows. It is off for the whole project and with no track selected.
- Each of these is one undo step, and Show Mode locks them. They have no keys.
- On macOS all three are in the **Track** menu too. The items there have no tick: the cue type
  menu shows the mode. In Show Mode the macOS items can be chosen, and do nothing.
- A cue of a type hidden on its track cannot be selected and is not sent over OSC. A type
  hidden on a track drops no cue there, pasting onto that track leaves out its cues, and
  importing into that track leaves out its rows. When the export dialog opens, a type is
  ticked when it shows on at least one of the ticked tracks.

### Templates

A template is a list of cue types, names and colours, kept on your computer to start
other projects with.

- **⋯ › Save Template…** in the project menu asks for a name and saves every cue type of
  the project, hidden ones included, in their order. A name that is already a template
  asks before it replaces it. A name cannot contain `/ \ : * ? " < > |`, start or end
  with a space or a dot, be a device name such as `CON` or `COM1`, or be longer than 80
  characters.
- **⋯ › Load Template…** adds the template's types that the project does not have yet,
  matching names and ignoring capitals, as one undo step. A notice says how many were
  added.
- On the start screen, pick a template in **Cue types** before **New Project**.
- On macOS both are also in the **File** menu, as **Save Template…** and **Load Template…**.
  They can always be chosen, but do nothing while a dialog is open, and **Load Template…**
  does nothing in Show Mode.

Templates are files in the `Cuebo/Templates` folder of your Documents folder, one
`.cuebo-template` file each. Copy one to another computer's folder to use it there.

### Cues on the waveform

Each cue shows on the waveform as a pin and a line in its type's colour, on the first
sample of its frame. A cue with a fade has a shaded triangle that runs from the cue to
the end of the fade.

- **Select:** click a pin. Cmd/Ctrl-click adds a cue to the selection or takes it out;
  Shift-click selects every cue between the last one clicked and this one. A click on
  the empty waveform moves the playhead and clears the selection; with Shift held it only
  moves the playhead.
- **Select with a box:** drag across the empty waveform. A faint box follows the pointer,
  and on release the cues whose pins lie inside it are selected in place of the old
  selection; hold Shift to add them to it. The box stops at the edges of the waveform, and
  Escape drops it without changing the selection. A move of less than 4 px is a click.
  Selecting with a box works in Show Mode too.
- **Move:** drag a pin. Every selected cue moves by the same number of frames, and the
  group stops when its first cue reaches the start of the music or its last cue the end,
  or when a follow-on cue it pushes along reaches the end. S and Alt+← / Alt+→ stop there
  too. The playhead follows the cue you hold; hold Ctrl during the drag for the other way.
  A drag the system cancels (another window takes the pointer, say) puts the cues and the
  playhead back where they were.
- **Copy:** hold Alt/Option when you start the drag. The cues stay and the copies are
  selected. A copy that would land on a cue of its type is not made, nor is one of a
  locked cue, and Cuebo says how many were left out.
- **Edit:** double-click a pin to open that cue's LABEL in the cue list.
- Cues of a locked type do not move. A whole drag is one undo step.

### The cue list

The list at the right shows the cues of the selected track in time order: **TIME** (the
cue's timecode, offset included), **CUE** (its number), **CUE TYPE**, **LABEL**, **FADE**
and **NOTE**. The row of the cue at or before the playhead is marked, and while the track
plays the list scrolls to keep it in view.

- Click a row to select its cue; Cmd/Ctrl-click and Shift-click work as on the waveform.
  Click a time to move the playhead to that cue.
- Double-click a cell, or click it and press Enter, to edit it. Enter applies and Escape
  puts the old value back. Tab and Shift+Tab apply and move to the next or previous cell;
  the up and down arrows apply and move to the same cell one row up or down. If Cuebo
  cannot use what you typed, the cell stays open and says why. Clicking outside the cell
  keeps a value Cuebo can use and drops one it cannot. Cues of a locked type cannot be
  edited.
- **TIME** takes a timecode as the list shows it, with the track's offset: `HH:MM:SS:FF`, and
  `;` before the frames works too. Cuebo takes the offset off, moves the cue there as dragging
  its pin would, orders the list again and keeps the cue selected; this is one undo step. A
  time before the start of the track, after its end, or a frame that drop-frame timecode
  skips is refused with the reason, and so is a time that would carry a follow-on cue of
  this one past the end. While Cuebo does not know the length of the music (it is missing or
  cannot be read), it cannot tell the end: a later time is taken, as a dragged pin is. A
  follow-on cue's time comes from the cue it follows, so its TIME cannot be typed. The up
  and down arrows go from TIME to TIME in the new order of the list, passing over follow-on
  cues; Tab goes on to the first cell of the row.
- **CUE** takes a number such as `12` or `12.5`. Type `10+1` to number this cue 10 and
  the cues of the same type below it 11, 12, and so on; with several rows selected, the
  selected cues are numbered instead, in time order. The number after `+` is the step:
  `10+5` gives 10, 15, 20, and `10+0.5` gives 10, 10.5, 11. A step of 0 is refused.
- **CUE TYPE** opens a list of the project's cue types: pick one with the arrows or the
  mouse, then Enter applies it and Escape keeps the old one. With several rows selected, the
  selected cues all take the new type, as one undo step. A locked type is not in the list.
  The cue keeps its time, number, label, fade, note and its own OSC message; an empty OSC
  cell now sends the message of the new type. A cue whose new type already has a cue at the
  same time stays as it was. A follow-on cue stays where it is and follows the cue before it
  in its new type; with none, or when no delay from 0 to 3600 seconds keeps it there (a
  long fade before it, say), it becomes a TC cue. The other follow-on cues go by the usual
  rule, the cue right before them of their type: one that followed the changed cue in its
  old type becomes a TC cue where it is, and one of the new type that comes after it now
  follows it and moves with its delay. A cue of a type hidden on this track leaves the list.
- **FADE** takes seconds: `2` fades up in 2 seconds, `1/2` fades up in 1 and down in 2,
  and `+` fades to the next cue of the same type. A comma works as the decimal point. A
  fade lasts at most 3600 seconds; a longer one is refused with *A fade can last up to 3600
  seconds.*
- Drag the edge of a column heading to make it wider or narrower. Cuebo remembers the
  width for every track and project.
- Point at a cell to read all of its text when the cell is too narrow.
- Ctrl+F (Cmd+F on a Mac) opens a search box above the list. As you type, the list keeps
  only the cues whose LABEL, NOTE or CUE holds the text. Case and Vietnamese accents do not
  matter, and đ counts as d: `dao cu` finds *Đạo cụ*. With no cue left the list says so.
  The box stays while it has text; Escape clears it, closes it and puts the keyboard back
  in the list. Only the list is searched: the waveform, Timeline Breakdown and exports keep
  every cue. A search lets go of the selected cues it hides, and while searching, Ctrl+A
  (Cmd+A) selects only the cues the list shows and `10+1` in CUE numbers only those.
  Dropping a cue, `L` or `F`, or a double-click on a pin, for a cue the search hides, clears
  the search first, and so does pasting cues it would hide.
- With one cue selected, a box under the list shows its **LABEL** and its whole **NOTE**. The
  note can take several lines: Enter starts a new one. Clicking outside a field, or Ctrl+Enter
  (Cmd+Enter on a Mac), applies it as one undo step; Enter applies the label too. Escape puts
  the old text back. Escape, Enter and Ctrl+Enter put the keyboard back on the cue's row.
  Selecting another cue keeps what was typed, and *Pause while labelling* pauses playback
  while you type here, as in a cell. For a cue of a locked type both fields are read only. In the list a
  note's line breaks read as spaces, and Enter, F2 or a double-click on that NOTE cell opens
  the note in the box instead, so its lines are kept; Tab passes over that cell. The Notes
  Overlay shows the note on its lines and a CSV file keeps them; a TAB or MagicQ file writes
  them as spaces.

**Using the cue list from the keyboard.** The list is one stop for Tab: Tab lands on one
cell, the one you were last on, or else the TIME of the current cue. From there:

| Key | What it does |
|---|---|
| ← / → | The cell to the left or right |
| ↑ / ↓ | The same cell one row up or down; that cue is selected |
| Home / End | The first or last cell of the row |
| Enter or F2 | Edit the cell; Escape puts the old value back and returns to the cell |

In the list, ↑ and ↓ only select a cue: they do not move the playhead, and ← and → do not
move it either. With Shift, Alt or Mod the arrows do what they do elsewhere (move the
playhead or the cues), and Space and the number keys still work.

### Follow-on cues

A cue can follow another one instead of sitting at a time of its own: it goes a set time
after that cue, wherever that cue is. This is how a cue that must always come one second
after another one, or after its fade, is kept right when the first one is moved.

Turn on **TRIGGER and TRIGDELAY** in **Settings > Cues** (it is off at first) to get two
more columns in the cue list:

| Cell | What it holds |
|---|---|
| **TRIGGER** | **TC**: the cue has its own time, as every cue did until now. **F/O With**: the cue goes **TRIGDELAY** seconds after the cue it follows. **F/O After**: the cue goes after the fade of the cue it follows, plus **TRIGDELAY** seconds. |
| **TRIGDELAY** | The delay in seconds, from 0 to 3600 (a comma works as the decimal point; empty is 0). It is blank, and Tab goes past it, for a TC cue. |

- The cue a cue follows is the one right before it on the same track and of the same cue
  type. The first cue of a type has none, so its TRIGGER offers only TC.
- *F/O After* waits for the longer of the cue's fade up and fade down. If that cue's fade is
  `+` (fade to the next cue), it counts as no fade.
- A follower is always at least one frame after the cue it follows, and it never goes past
  the next cue of the same type that is not a follower: it stops one frame before it.
  Several followers that are squeezed together stay one frame apart.
- Choosing F/O With or F/O After for a cue that already has a time sets TRIGDELAY to the
  distance it has now, so the cue does not move. Choosing TC again leaves it where it is.
- Delete the cue a cue follows and the follower becomes a TC cue, where it was.
- Drag or nudge a follower while the cue it follows stays put, and its TRIGDELAY changes to
  the new place; drag it before or onto that cue and it becomes a TC cue. Move both
  together and the delay stays.
- A new cue put between a cue and its follower becomes what the follower follows.
  A pasted follower follows the cue before the place it is pasted at, or becomes a TC cue
  if there is none. **Import Cues…** always makes TC cues, and **Export Cues…** writes the
  time each cue is at, in the TIME column.
- On the waveform, a line joins each follower to the cue it follows, in the cue type's
  colour.
- The two cells are not edited in [Show Mode](#show-mode), like the other cells.

### Keys for cues, copy and paste

- **1 to 9 and 0** drop a cue of the first ten shown types at the playhead. Holding a key
  down drops one cue.
- **↑ and ↓** move the playhead to the previous or next cue and select it. In the cue list
  itself they only select (see [The cue list](#the-cue-list)).
- **S** moves the selected cues so the first of them sits on the playhead; the others keep
  their distance from it.
- **Alt+← and Alt+→** move the selected cues and the playhead together by one frame; add
  Shift for ten frames. **Ctrl+Shift+← and →** (Cmd+Option on a Mac) move them five seconds.
- **L** and **F** open the label or the fade of the cue: the selected one when exactly one
  is selected, otherwise the one at or before the playhead. F does nothing while the FADE
  column is hidden in **Settings > Cues**; L works whatever columns are shown.
- **Mod+X, Mod+C and Mod+V** cut, copy and paste the selected cues; on macOS, the Edit menu
  does the same. Pasted cues go on the selected track with the first cue on the playhead,
  and are selected. A cue is left out, and Cuebo says how many were, when it would land past
  the end of the track, on a cue of its type at the same frame, or in a type that is locked,
  hidden on the selected track, or left out of solo. A type the project does not have yet is
  added, except in solo. Cut takes only the cues it removes, so locked cues stay put and are
  not copied. Copied cues also go on the clipboard as text, one cue a line, with tabs
  between Track, Time, Cue, Type, Label, Fade and Note, ready for a spreadsheet.
- **Mod+G** opens *Go to Cue*: type a cue number and press Enter to move the playhead to
  that cue on the selected track.

To type a cue's label as soon as you drop it, turn on **Label cues when they are created**
with Ctrl+Shift+L (Cmd+Option+L on a Mac). Enter keeps the label; Escape keeps the cue
without one. To stop the music while you type in any cell of the list, turn on **Pause while
labelling** with Ctrl+Shift+P (Cmd+Option+P on a Mac); playback goes on when the cell closes,
and a click on Play then leaves it playing. Cuebo says which way each one is now.

### Importing cues

**⋯ › Import Cues…** in the project menu, or Mod+Shift+I, reads a CSV or TAB file, or a
grandMA2 or grandMA3 timecode, into the selected track. On macOS it is also **File › Import Cues…** in the
menu bar, which can always be chosen but does nothing in Show Mode or while a dialog is open.
Cuebo recognises
the separator itself (comma, semicolon or tab: the one most of the first lines have, so a
title line does not matter) and reads UTF-8 files, with or without a byte order mark, and
UTF-16 files with one. Text in any other encoding is read as Latin-1, and the dialog warns
that accented letters may be wrong; save the file again as "CSV UTF-8" in your spreadsheet
and import it. A file larger than 8 MB or with more than 50,000 rows, or one that is not
text, is refused and the dialog says why; nothing changes. With no track selected the
dialog does not open, and a message says *Select a track to import cues into.*

The dialog shows the first eight rows, and uses at most the first 64 columns of a wider file
(it says so). Above each column, choose what it holds: **TIME**, **CUE** (the number),
**CUE TYPE**, **LABEL**, **FADE**, **NOTE**, **OSC** or **COMMAND**, or *Not used*. A field
is on one column only. Cuebo guesses the columns from the first row when its names are
`time`, `timecode`, `tc` or `start`; `label`, `name`, `cue name` or `description`; `cue`,
`cue id`, `cue number`, `number` or `no`; `fade` or `fade time`; `note`, `notes`, `info` or
`comment`; `type` or `cue type`; `osc` or `osc message`; `command`. Without such names it
takes the first column that reads as time, and with no header row the column right after it
is LABEL. **The first row is a header** is ticked when the
first row looks like one (a first row that holds a time never does); untick it if the first
row is a cue. Spaces around a cell are ignored.

- **Time** is a timecode (`01:00:02:00`), which includes the track's offset, or seconds
  from the start of the track (`2.5` or `2,5`); choose which under **Time is written
  as**. A timecode that wraps past midnight with the offset is read that way.
- **Cue type:** a name in the type column picks the type, ignoring capitals. A name the
  project does not have becomes a new cue type, up to 32 per file, under the same rules as
  in Cue Types. An empty cell, a name that is refused, or a file with no type column uses
  **Cue type when the file gives none**, which can only be a type that is shown on the
  track the cues go to, not locked, and in solo if you are in solo.
- **Cue** and **Fade** are read like the cells of the cue list; one that cannot be read
  leaves that field empty and the cue still comes in.

The dialog says how many cues will come in. A row is left out, and the message after the
import counts it, when its time cannot be read or lies outside the track (before the
offset, or after the end of the audio), when its type is locked, hidden on the track the
cues go to, or left out of solo, or when a cue of that type is already on that frame, on the
track or earlier in the file. Blank rows are skipped without being counted. The whole import
is one undo step and the imported cues are selected.

#### A grandMA3 timecode

A file whose name ends in `.xml` is read as a timecode that grandMA3 exported
(`Export Timecode N "<file>"`, in `gma3_library/datapools/timecodes`). This includes the files
Cuebo writes (see [Exporting a timecode for grandMA3](#exporting-a-timecode-for-grandma3)).
There are no columns to choose, only the **Cue type when the file gives none**, and the same
rows are left out as for a table.

- Each `Goto` event of a sequence becomes a cue, with its cue number. Its label is the cue's
  name when grandMA3 wrote the name instead of `Cue <number>`. A `Go+` event with a cue comes in
  too, and the dialog notes that a `Go+` fires its cue without asserting it.
- Left out and counted: events of any other kind (*not a Goto or Go+*), and events that do not
  name a cue of a sequence (*no cue to go to*). Tracks whose target is not a sequence, tracks
  without a cue, fader sub-tracks and markers are left out without a count. A track with no
  target is read: onPC removes the target when it cannot find the sequence, and keeps the events.
- With several tracks that have cues, choose one under **grandMA3 track**. A track without a
  name is shown as *Track 2* and so on, by its place in the file.
- The time is the event's place in its time range, plus where the range starts, plus the
  timecode's offset. That gives the timecode the console receives, so it is read like a
  timecode in a table, with the track's offset. It is rounded to the nearest frame of the
  track the cues go to. grandMA3 shows frames only as a readout, so its frame rate is not used.
  On a 29.97 drop-frame track, a time on a label that drop frame skips moves to the next label.
  An event whose time, time range start or timecode offset cannot be read counts as
  *unreadable time*.
- A file made by a grandMA3 older than 2.0 is read, with a warning to check the cues.
- Tried with timecodes exported by grandMA3 onPC 2.5.1.1.

#### A grandMA2 timecode

An `.xml` file that grandMA2 exported with `Export Timecode N "<file>"` (written to the
`importexport` folder) is read too, and so are the files Cuebo writes (see
[Exporting a timecode for grandMA2](#exporting-a-timecode-for-grandma2)). As for grandMA3,
there is only the **Cue type when the file gives none** to choose.

- Each `Goto` event becomes a cue. grandMA2 names the cue `<name> <number>`, or
  `Cue <number>` when it has no name, and Cuebo reads the number and the label from that.
- Left out and counted: other events, such as `Go` or `Top` (*not a Goto*), and events without
  a cue (*no cue to go to*). An event whose time, offset or sequence cannot be read counts as
  *unreadable time*.
- When a cue's number cannot be read from its name, the dialog says how many such events there
  are and takes the cue's place in the sequence as its number. **Choose Sequence File…** then
  reads a sequence that grandMA2 exported (`Export Sequence N "<file>"`) and takes the numbers
  and names from it. The file belongs to the track it was chosen for. When it holds none of the
  cues the events go to, the dialog says so.
- With several tracks, in one timecode or more, choose one under **grandMA2 track**. Each is
  shown as *timecode name: track name*.
- Times count in thirtieths of a second, whatever frame format the timecode shows, plus the
  timecode's offset. They are rounded to the frames of the track the cues go to.
- Tried with timecodes exported by grandMA2 onPC 3.9.63.11.

### Exporting cues

**⋯ › Export Cues…** in the project menu, or Mod+Shift+E, writes the cues to a CSV or TAB
file, a file for REAPER, ChamSys MagicQ, grandMA2 or grandMA3, or a cue sheet to print, or sends them to ETC Eos (below). On macOS it is also
**File › Export Cues…** in the menu bar, which can always be chosen but does nothing while a
dialog is open. The dialog has three parts: the **cue types** to write, the **tracks** (with
**Select All**), and the **format**. At first every track is ticked, and so is every type
that shows on at least one of them. A type hidden on every ticked track, or one left out of
solo, is listed and not ticked; tick it to write its cues. A locked type is ticked like any
other: exporting only reads. **Export** is off while nothing is left to write, and the
dialog says how many cues and files it will write. In a project with no cues the dialog
does not open, and a message says *There are no cues to export.*

- **Columns:** `Track`, `Time`, `Cue`, `Type`, `Label`, `Fade`, `Note`, `OSC`, `COMMAND`,
  with that header in English whatever the language. Copied cues on the clipboard have the
  first seven only. Time is the timecode with the track's offset added, as in
  the cue list. Fade is written as in the cue list (`2`, `1/2` or `+`). Rows follow the
  order of the tracks, then time. Cells are written as they are: a label such as `+1` or
  `-3 dB` stays as typed, so a spreadsheet may take it for a formula, but importing the
  file back gives the same cues.
- **CSV** is UTF-8 with a byte order mark, so Excel reads accented letters; a cell with a
  comma, a quote or a line break is put in quotes. **TAB** is UTF-8 without the mark; a tab
  or a line break inside a cell becomes a space, and a cell with a quote is put in quotes
  with each quote doubled.
- **One file** is named after the project (`Show.csv` or `Show.tsv`) and the system's save
  dialog asks before it replaces a file. A name typed without an ending (`.csv`; `.tsv`,
  `.tab` or `.txt` for TAB) gets `.csv` or `.tsv` added, and Cuebo then asks itself before
  it replaces a file of that name. Tick **One file for each track** to choose a folder
  instead: each file is `Show - 01 Track name.csv`, numbered by the track's place in the
  project, and a track with no cue to write gets no file. Files already in the folder are
  named in one question, and replaced only if you say so; the others are kept and the
  ones already written stay. Characters a file name cannot hold are replaced with `_`.
- If a file cannot be written, the dialog stays open and says which file and why, and how
  many files were written before it.

Exporting does not change the project: it is not an undo step and does not mark the project
as changed. A CSV or TAB file made here can be read with **Import Cues…**.

### Exporting markers for Reaper

In the **Export Cues** dialog, the format **Reaper markers (CSV)** writes the cues as a list
of markers that REAPER can read. The cue types, the tracks and **One file for each track**
work as for a CSV file.

- Each cue becomes one marker. Its name is the cue's number and then its label (`12 Intro`),
  either of them alone if the other is empty. The markers are numbered `M1`, `M2`, … in
  time order in each file. In one file for several tracks, all their markers are in one list,
  sorted by the time from the start of their own track, so the tracks' markers mix; for
  REAPER, tick **One file for each track**.
- A marker's time counts from the first sample of the music on its track. The track's
  **Offset** and **Pre-roll** are not added. So in REAPER, put the audio file at the start of
  the project (position 0), and the markers fall on the same moments in the music.
- The file name ends with ` - Reaper.csv` (`Show - Reaper.csv`), so that it does not replace a
  CSV file of the same name. It is written without a byte order mark.
- The columns are `#`, `Name`, `Start`, `End` and `Length`. `Start` is written as `m:ss.mmm`
  (minutes can go past 59); `End` and `Length` are empty, which is what a marker has.

To bring the markers into REAPER, open **View > Region/Marker Manager** and use **Import**
(to merge with the markers already there, or to replace them), or drag the `.csv` file onto
that window.

The layout of the file is worked out from REAPER's User Guide (v7.86); it has not yet been
tried on REAPER itself. A Reaper file cannot be read back with **Import Cues…**.

### Exporting cues for ChamSys MagicQ

In the **Export Cues** dialog, the format **ChamSys MagicQ (CSV)** writes the cues as a file
that MagicQ reads as cue timings. The cue types, the tracks and **One file for each track**
work as for a CSV file.

To bring it into MagicQ, first select the playback the cues are for, then open **Cue Stack ›
View TC › Import TC Timings**, choose the file, and use **Make Cues**. MagicQ also offers
**Make TC Stack** and **Load Markers** there; Cuebo's file has only been tried with **Make
Cues**, on MagicQ 1.9.8.3. Set the **Timecode Frame Type** to match the frame rate of the
track:

| Track | Frame Type |
|---|---|
| 24 fps | Film 24 |
| 25 fps | EBU 25 |
| 30 fps | SMPTE30 |
| 29.97 drop-frame | NTSC30 (not yet tried) |

Only EBU 25 has been tried so far (the other types are locked in MagicQ's Demo Mode).

- Each cue becomes one line: `hh:mm:ss.cc`, a name, a comment, and an empty last cell. The
  first line is a header, which MagicQ always skips.
- The time is the timecode MagicQ will receive from Cuebo: the cue's position with the
  track's **Offset** added, as in the TIME column of the cue list. The last two digits are
  hundredths of a second (a frame at 25 fps is `.04`, so frame 12 is `.48`). MagicQ cannot
  read frames, and reads `.500` as five seconds more.
- The name is the cue's number and then its label (`12 Intro`), cut to 15 bytes, which is
  all MagicQ keeps; the cut falls between letters, so an accented letter is never split.
  MagicQ numbers the cues 1, 2, 3 itself, so the number stays in the name.
- The comment is the full name, then ` / ` and the cue's note, up to 159 bytes.
- A quote mark `"` is written as `'` and a line break as a space, because MagicQ would turn
  them into something else.
- The lines are in time order. MagicQ marks a time that goes backwards with `*`.
- Keep the show from crossing 24:00:00. If a track's offset makes its cues pass midnight, the
  times wrap to `00:00:00` and the cues after the wrap come first in the file, so the order in
  the stack is the reverse of the order they play. Choose offsets that stay within one day.
- The file name ends with ` - MagicQ.csv`. It is UTF-8 without a byte order mark.
- Each import adds its cues at the end of the Cue Stack of the playback that is selected. For
  separate stacks, export one file for each cue type (untick the others) and import each into
  its own playback. A file made for REAPER cannot be used for MagicQ.

### Exporting a timecode for grandMA3

In the **Export Cues** dialog, the format **grandMA3 (timecode XML)** writes one timecode file
for each track that has cues: track 1 goes to Sequence 1 and Timecode 1, track 2 to Sequence 2
and Timecode 2, and so on. Each cue becomes a `Goto` of its cue number in that sequence, at
the time the console receives, counted from the track's **Offset**. A cue with no number a
console can take (up to three decimals) gets the next whole number after the largest one on its
track. An unnumbered cue that moves in time changes the automatic numbers after it, so give
cues their own numbers before recording them on the console. Only the timecode is written,
never the sequence.

1. Record the cues in Sequence L (L is the track's place in the project), with the same numbers.
   A cue that is not there at import loses its link, and recording it later does not bring the
   link back.
2. Copy the file to `gma3_library/datapools/timecodes`.
3. Run `Import Timecode L "<file>"`.

- The file name is `Show - Track name - grandMA3 TC1.xml`. It is UTF-8 with a byte order mark.
- The frame rate shown is that of the track; a 29.97 drop-frame track shows 30 fps, with the
  times of its timecode labels.
- The layout was tried on grandMA3 onPC 2.5.1.1. Times past one hour have not been tried.

### Exporting a timecode for grandMA2

In the **Export Cues** dialog, the format **grandMA2 (timecode XML)** writes two files for each
track that has cues: a sequence and a timecode. Track L goes to Sequence L on executor 1.L,
and to Timecode L. grandMA2 points an event at a cue by its place in the sequence, not by its
number. So the sequence file holds exactly the cue numbers of the export, in order, with the
cues' labels as names. Cue numbers are worked out as for grandMA3.

1. Copy both files into the `importexport` folder. On onPC it is
   `C:\ProgramData\MA Lighting Technologies\grandma\gma2_V_<version>\importexport`.
2. Run `Import "<sequence file>" At Sequence L /nc` into an empty sequence, with the file name
   but without `.xml`. The cues it makes hold no values yet: record into them afterwards. A
   sequence of your own works too, if it has exactly these cue numbers in this order.
3. Run `Assign Sequence L At Executor 1.L`.
4. Run `Import "<timecode file>" At Timecode L /nc`.

- Times are thirtieths of a second, counted from the track's **Offset**, which becomes the
  timecode's offset. The frame format shown follows the track's frame rate. A 29.97 drop-frame
  track shows 30 FPS, with the times of its timecode labels.
- The file names are `Show - Track name - grandMA2 TC1.xml` and
  `Show - Track name - grandMA2 Seq1.xml`.
- Tried on grandMA2 onPC 3.9.63.11. Both files imported. With the timecode played on onPC's own
  clock, the right cues ran at the right times. Timecode from an outside source has not been
  tried, because onPC cannot receive it without MA hardware. How the offset applies is read from
  onPC's timecode window.

### Printing a cue sheet

In the **Export Cues** dialog, the format **Printable sheet (HTML)** writes one web page with
the chosen cues. Open it in a web browser, then use the browser's Print command to print it or
save it as PDF. Cuebo has no PDF writer of its own.

- The page names the project and the date and time of the export. Each track has its own
  part, with its frame rate and offset, and starts on a new page when printed.
- Columns: TIME (with the track's offset added, as in the cue list), CUE, CUE TYPE (with a
  small square in the type's colour), LABEL, FADE and NOTE. Line breaks in a note are kept.
  Column names follow the language of Cuebo. Rows follow time.
- The page is set for A4 portrait, black on white. The column names repeat on each printed
  page, and a row is never cut across two pages.
- The file is named `Show - cue sheet.html`. With **One file for each track**, each file is
  `Show - 01 Track name - cue sheet.html`. The page loads nothing from the network.

### Sending cues to ETC Eos

In the **Export Cues** dialog, the format **ETC Eos (send over the network)** writes no file: it
sends the cues to a running Eos console over the network. Type the console's **Address** (a
host name or an IP address); **Port** is 3037, the TCP port Eos always listens on. Both are
remembered. **Send** is off while the address is empty.

- The console must be in Live. If it stays in Blind, the dialog says so: close Blind and send
  again.
- Only events are sent: one event list for each track (track 1 to list 1, firing cue list 1),
  one event per cue at the time the console receives. The cues themselves are never recorded:
  record them on the console, or they link by number once they are there. Cue numbers work as
  for grandMA3. A list that is sent again replaces the one before.
- The link from each cue list to its event list (Execute Timecode) is set only if the cue list
  exists when you send. Sent before the cues are recorded, the events arrive without it: send
  again once the cues are there.
- The event list is made for SMPTE timecode (LTC), Source 1, External on. To run it from MIDI
  timecode (MTC), set the list's Type to MIDI on the console. ETCnomad reads MTC from a virtual
  port such as loopMIDI only with Setup > Device > Show Control > USB MIDI/SMPTE on.
- Eos event lists run at 24, 25 or 30 fps, so a 29.97 drop-frame track is sent at 30. The
  dialog says so before sending, and also when a track has two cues with the same number.
- When the console answers every command with no error, the dialog closes and a notice says
  *Sent n commands to …*. Otherwise the dialog stays open: it shows the errors the console
  answered with, five at most, or says that not every reply was read.

### Exporting an audio file with LTC

The **⋯** menu above the track list has three items that write the selected track as a
WAV file with timecode in it:

| Menu item | What the file holds |
|---|---|
| **Export Audio File: LTC only…** | One channel: the LTC. |
| **Export Audio File: LTC left…** | Two channels: LTC on the left, the music mixed to mono on the right. |
| **Export Audio File: LTC right…** | Two channels: the music mixed to mono on the left, LTC on the right. |

Each asks where to save, and suggests `<track name> LTC.wav`, `<track name> LTC left.wav`
or `<track name> LTC right.wav`. A box with a progress bar and **Cancel** shows while the
file is written. The items are off, with a line saying why, when the selected track has no
music Cuebo can play.

- The file is 24-bit WAV at the sample rate of the track's audio file. Nothing is
  resampled. A mono music file stays as it is; a stereo one is mixed to mono as
  (left + right) / 2.
- The file holds the music of the main slot only, not Media 2 or Media 3. LTC channels of
  the file (see [Files with LTC already in them](#files-with-ltc-already-in-them)) are left
  out of the music.
- A file that would pass 4 GB is refused.
- The file starts at the start of the track's pre-roll, so its first LTC frame is the
  track's offset minus its pre-roll (it wraps at 24 hours), and ends at the last sample of
  the music. The music is silent during the pre-roll while the LTC runs.
- The LTC level is the one in **Settings > Timecode**, and **Mute LTC** does not apply: with
  LTC muted, the file still holds LTC at that level. The music keeps its own level: the
  **OUT** volume does not apply, nor does the track's *Volume of the main file*, nor the
  volume of Media 2 or Media 3: the file keeps the level of the music file. The LTC is the
  same, sample for sample, as the LTC Cuebo plays for that track at that sample rate.
- **Cancel**, or a failure such as a full disk or a folder that cannot be written, leaves no
  file behind, not even a half-written one. Only one export runs at a time.
- Exporting does not change the project, and works in [Show Mode](#show-mode) and while
  music is playing; the music keeps playing.

Use the file where something else must run alongside the timecode: in an editing program,
or on another player, with the LTC going to the lighting desk.

## Backups

Cuebo copies the open project to a backup folder now and then, so that a crash or a wrong
turn costs minutes and not the show.

- **When:** every 5 minutes (**Settings > Backup**, 1 to 120), when the project has unsaved
  changes that the last backup does not have. A project that is saved and unchanged is not
  backed up, nothing is written on the start screen, and a project that has not changed
  since its last backup is not written again. A backup you have just opened counts as
  backed up until you edit it. A backup does not save the project, mark it
  as saved or add an undo step.
- **Where:** the `Backups` folder in Cuebo's data folder (`%APPDATA%\io.github.nautiam.cuebo\`
  on Windows, `~/Library/Application Support/io.github.nautiam.cuebo/` on macOS,
  `~/.local/share/io.github.nautiam.cuebo/` on Linux), or the folder you choose in
  Settings; the folder in use is shown there. Each backup is a project file named
  `<project> 1a2b3c4d 2026-12-15 21.30.05.cuebo`: eight letters and digits that come from
  where the project file is, then the local date and time. It is written more compactly
  than a saved project but opened as any project is. An untitled project
  uses *Untitled* (*Chưa đặt tên* when Cuebo is in Vietnamese), without the eight letters and
  digits. A project name that a file name cannot hold is repaired in the backup's
  name: `/ \ : * ? " < > |` and control characters become `_`, spaces and dots at the ends
  go, it is cut to 80 characters, and a Windows device name such as `CON` gets a `_` in
  front.
- **How many:** the newest 20 of each project (1 to 200 in Settings). Older ones are
  deleted. Only files with that name and a date and time are ever deleted; other files in
  the folder are left alone. Backups of another project are counted apart, also of one with
  the same file name in another folder. A copy opened from a backup has a set of its own,
  with eight letters and digits from that backup file; all untitled projects are counted
  together. Backups
  of a project with a file, named before Cuebo added the eight letters and digits, are
  never deleted.
- **Back Up Now** in Settings > Backup writes one at once, also with automatic backup off or
  nothing changed, and says where it went or why it could not. It is off on the start
  screen, where no project is open, and while the backup it started is being written. **Back
  up every (minutes)** and **Backups to keep for each project** are off while **Back up
  automatically** is off.
- **If a backup cannot be written** (the folder is full, read-only or gone), a message at the top says so once. It is shown again only
  after a backup has worked in between.
- **Restoring:** choose **Open…** and pick the backup file. It opens as a copy that was not
  saved, titled with the project's name and a dot, and is not added to the recent list.
  **Save** asks where to save it, suggesting `<project>.cuebo`, so a backup is never
  written over by saving. This works only for a file in the backup folder in use now. A
  backup copied or moved elsewhere, or one left in the old folder after **Change Folder…**
  or **Use Default Folder**, opens as an ordinary project: it keeps its place, goes on the
  recent list, and **Save** writes over it.

## Undo and redo

Every change to the project can be undone: adding, deleting, renaming and reordering
tracks, and every field of the track dialog. Ctrl/Cmd+Z undoes; Ctrl/Cmd+Shift+Z
redoes (Ctrl+Y also works on Windows and Linux). Cuebo keeps the last 200 steps.
Dropping several files at once is one step.

Undo history belongs to the open project and is gone when you close it.

## Settings

The gear button at the left of the bottom bar (or Ctrl/Cmd+,) opens Settings.

- **Cues:**
  - **Label cues when they are created** and **While labelling** (**Keep playing** or
    **Pause**): the same two settings as Ctrl+Shift+L and Ctrl+Shift+P
    (Cmd+Option+L and Cmd+Option+P on a Mac).
  - **Default fade (seconds)**: the fade a new cue gets, from 0 to 3600 seconds; leave it
    empty for none. It is saved when you press Enter or leave the field; a value Cuebo
    refuses goes back to the saved one.
  - **Countdown to the next and from the previous cue**: the countdown under the clock and
    the next-cue strip.
  - **Return to start on stop**: the same as the button and `R`.
  - **Auto-scroll the cue list** while playing, and **Move the playhead with a dragged cue**.
  - **Row height** of the cue list: Small, Medium or Large.
  - **Columns**: tick CUE, FADE, NOTE, TRIGGER and TRIGDELAY, OSC and COMMAND to show them
    (the last three are off at first), and use the arrows to order them.
    **Reset Order** puts the order back and keeps what is ticked; **Reset Widths** puts
    back the widths you dragged.
  - **Restore Defaults** puts back every setting on this page.
- **Tracks:** **Default frame rate** and **Default pre-roll (seconds)** for new tracks,
  **Track numbering** (Number and name, Number only, Name only) and **Go to the start
  when changing tracks**, and **When a track ends** (Stop, Play the next track, Go to the
  next track and wait; see [When a track ends](#when-a-track-ends)). **Restore Defaults**
  puts back 30 fps, no pre-roll, number and name, going to the start, and Stop.
- **Shortcuts:** the keys of the playback and cue group and the three step sizes; see
  [Changing keys](#changing-keys). **Restore Defaults** puts back every key and step size.
- **Backup:** **Back up automatically**, **Back up every (minutes)**, **Backups to keep for
  each project**, the backup folder (**Change Folder…**, **Use Default Folder**) and **Back Up
  Now**; see [Backups](#backups). **Restore Defaults** puts back automatic backup every 5
  minutes, 20 kept, the default folder.
- **Audio Output:** the device and what each of its channels plays, slots 2 and 3, and
  **Long tracks** (**Cache limit (GB)**, **Clear cache**); see [Audio Output](#audio-output),
  [Three device slots](#three-device-slots) and [Long tracks](#long-tracks).
- **Timecode:** **Timecode in** (see
  [Following timecode from another machine](#following-timecode-from-another-machine)) and
  the LTC, MTC and Art-Net out; see [Timecode](#timecode).
- **OSC:** sending the messages of the cues, the status messages, and listening for
  commands; see [Settings > OSC](#settings--osc).
- **Video:** the Notes Overlay and what the video window shows; see
  [Notes Overlay](#notes-overlay).
- **Language:** **Same as the system**, **English** or **Tiếng Việt**. The change
  applies at once. **Restore Defaults** here goes back to **Same as the system**.

Settings are saved as you change them and apply to every project.

## Keyboard shortcuts

*Mod* is Cmd on a Mac and Ctrl on Windows and Linux. Windows and Linux have the same keys; the
table gives each key there and on a Mac.

On a keyboard of another script, such as Russian, Greek or Hebrew, most keys that type a letter
or digit of that script, punctuation keys included, work as the character in the same place on
a US keyboard: on a Russian keyboard Ctrl+ы saves and Ctrl+б opens Settings (Ctrl+, on a US
keyboard), and a key pressed in **Settings > Shortcuts** is kept as that US character. A Latin
layout such as French AZERTY or Dvorak keeps the letter printed on the key, except with Alt
(Option on a Mac) held: Option changes what a key types, so with Alt or Option a letter or digit
key is read by where it sits on a US keyboard. On Dvorak, Cmd+Option+L on a Mac is the key
where L is on a US keyboard.

These are the keys Cuebo starts with; [Changing keys](#changing-keys) says which can be changed.

| Windows and Linux | macOS | Action |
|---|---|---|
| Space | Space | Play or pause |
| ← / → | ← / → | Move the playhead one frame (in the cue list: the next cell instead) |
| Shift+← / Shift+→ | Shift+← / Shift+→ | Move the playhead ten frames |
| Ctrl+← / Ctrl+→ | Cmd+← / Cmd+→ | Move the playhead five seconds |
| `,` | `,` | Go to the start of the track |
| `.` | `.` | Go to the end of the track |
| `[` / `]` | `[` / `]` | Set the start (A) / the end (B) of the A–B loop at the playhead |
| `\` | `\` | A–B loop, on or off |
| `<` / `>` | `<` / `>` | Previous / next track |
| `R` | `R` | Return to start on stop, on or off |
| Ctrl+N | Cmd+N | New track |
| Ctrl+E | Cmd+E | Edit the selected track |
| Ctrl+O | Cmd+O | Open a project |
| Ctrl+S | Cmd+S | Save |
| Ctrl+Shift+S | Cmd+Shift+S | Save as |
| Ctrl+, | Cmd+, | Settings |
| Ctrl+Shift+, | Cmd+Shift+, | Settings, on Audio Output |
| Ctrl+Z | Cmd+Z | Undo |
| Ctrl+Shift+Z or Ctrl+Y | Cmd+Shift+Z | Redo |
| 1 … 9, 0 | 1 … 9, 0 | Drop a cue of the first ten shown types at the playhead |
| ↑ / ↓ | ↑ / ↓ | Go to the previous / next cue and select it (in the cue list: select only, the playhead stays) |
| `S` | `S` | Bring the selected cues to the playhead, keeping their spacing |
| `L` / `F` | `L` / `F` | Type the label / fade of the selected cue, or of the cue at the playhead |
| Delete or Backspace | Delete or Backspace | Delete the selected cues |
| Ctrl+A | Cmd+A | Select every cue in the list (while searching, the cues it shows) |
| Alt+← / Alt+→ | Option+← / Option+→ | Move the selected cues and the playhead together one frame |
| Alt+Shift+← / Alt+Shift+→ | Option+Shift+← / Option+Shift+→ | Move the selected cues and the playhead together ten frames |
| Ctrl+Shift+← / Ctrl+Shift+→ | Cmd+Option+← / Cmd+Option+→ | Move the selected cues and the playhead together five seconds |
| Ctrl+X / Ctrl+C / Ctrl+V | Cmd+X / Cmd+C / Cmd+V | Cut / copy / paste cues |
| Ctrl+G | Cmd+G | Go to Cue |
| Ctrl+F | Cmd+F | Find cues in the cue list |
| Ctrl+Shift+I | Cmd+Shift+I | Import cues from a CSV or TAB file or a grandMA2 or grandMA3 timecode |
| Ctrl+Shift+E | Cmd+Shift+E | Export cues (CSV, TAB, Reaper, MagicQ, grandMA2, grandMA3, printable sheet or Eos) |
| Ctrl+T | Cmd+T | Timeline Breakdown, on or off |
| | | Show Mode, on or off (no key at first; [give it one](#changing-keys)) |
| | | The video window, open or close (no key at first; [give it one](#changing-keys)) |
| Ctrl+L | Cmd+L | [Media Line-Up](#media-line-up), on or off |
| Ctrl+Shift+L | Cmd+Option+L | Label cues when they are created, on or off |
| Ctrl+Shift+P | Cmd+Option+P | Pause while typing in a cue, on or off |
| F or Shift+F, Esc | F or Shift+F, Esc | In the video window: full screen on or off, and leave full screen |
| | Cmd+Q, Cmd+H, Cmd+Option+H, Cmd+M, Cmd+W | macOS menu bar: Quit Cuebo, Hide, Hide Others, Minimize, Close Window; **View** also has the system's full-screen item and key |

Things to know:

- Shortcuts rest while a dialog is open.
- In a dialog, Enter presses its main button: **Add Track** or **Done** in the track dialog,
  **Save** when Cuebo asks to save changes, **Export**, **Import**, **Done** in Settings,
  **Done** in Cue Types. It does not when the keyboard is on another button (Enter presses
  that one, as before), in a field of several lines, while a list is open, or when the main
  button is off. Enter never presses a button that deletes, such as **Delete Track**: a
  question whose only button deletes stays as it was. In a field of Settings, Enter applies
  that field and leaves Settings open.
- In the cue list the plain arrows, Home, End, Enter and F2 move between cells and edit them
  (see [Using the cue list from the keyboard](#the-cue-list)).
- On a slider (the **OUT** volume, the LTC level, the volume of Media 2 or Media 3, *Volume
  of the main file*), the plain arrows, Home, End, Page Up and Page Down move that control,
  not the playhead; with Shift, Mod or Alt they stay shortcuts. The position slider is the
  exception: its keys move the playhead.
- A menu (the **⋯** buttons, the wrench, the window button) opens with Enter, Space or ↓, and
  ↑ opens it on the last item. Inside it, ↑ and ↓ go round the items, Home and End go to the
  first and last, and Escape closes it and puts the keyboard back on its button.
- In Settings, the list of sections is one stop for Tab: ↑, ↓, Home and End change section.
- After a project opens, or a new one starts, the keyboard is on **New Track**.
- While you type in a text field, plain keys, Delete and Alt+arrow type, and undo, redo,
  Mod+A, cut, copy, paste, Mod+arrow and Ctrl+Shift+arrow (Cmd+Option+arrow on a Mac)
  belong to the text.
- F5 and Ctrl/Cmd+R do nothing, and right-click shows a menu only in text fields. Both
  would otherwise reload the window and drop an unsaved project.

### Changing keys

**Settings > Shortcuts** lists the keys of the playback and cue group. Click one, press the
new key, and it works at once. **Delete** or **Backspace** while a key waits (or the **×**
beside it) takes the key away and leaves the action with no key; **Escape**, or a click
elsewhere, stops waiting and changes nothing.

- **What can be changed:** Play / Pause, the two move keys, previous and next cue, go to
  start, go to end, the loop's A, B and on or off, previous and next track, return to start
  on stop, bring the cues to the playhead, label, fade, Show Mode on or off and the video
  window open or close (neither has a key at first), Media Line-Up on or off, find cues, and
  the ten keys that drop a cue of the first ten types. A slot takes one key, with Shift if you
  like, but not Ctrl, Cmd or Alt combinations. Media Line-Up and find cues are the
  exceptions: each takes Ctrl
  (Cmd on a Mac) with a letter, and nothing else, except Q, H, M and W, which macOS uses to
  quit, hide, minimize and close the window, and a letter a fixed shortcut already has: N,
  O, S, Z, A, G, T, E, C, X, V and Y (Y because Ctrl+Y is redo on Windows and Linux; it is
  refused on a Mac too). Cuebo says why, as in *Ctrl+S is
  already Save, so … cannot be used for Media Line-Up.*
- **The move keys carry the rest.** The key you give *Move the playhead back* is the small
  step, with Shift the medium step, with Ctrl or Cmd the large step, and with Alt, Alt+Shift
  and Ctrl+Shift (Cmd+Option on a Mac) the same three steps that move the selected cues too.
  So these two take only a letter or a named key such as Home, with no Shift, no digit and no
  punctuation, and a key that would turn one of those into a shortcut that cannot be changed
  is refused: `S` would make Ctrl or Cmd+S, which saves, `Z` Ctrl or Cmd+Z, which undoes,
  and on Windows and Linux `I` Ctrl+Shift+I, which imports cues. The message says which
  shortcut it would be. On Linux, if `U` is a move key, the IBus input method may take
  Ctrl+Shift+U for itself, to type a character by its code.
- **A key someone else has** is taken from that slot, which is then left with no key, and a
  message says so. A key that would be one of the move keys' Shift, Ctrl, Cmd or Alt
  variants is refused instead, and the message says whose.
- **What cannot be changed:** every other shortcut with Ctrl or Cmd (new, open, save, undo, cut,
  copy, paste, select all, Go to Cue, Timeline Breakdown, import, export, the two label
  settings, Settings and Audio Output settings), Delete and Backspace. Typing in a text field still never runs a changed key.
- **Step sizes** are in the same section: the amount of each step, a whole number from 1
  to 600, in frames or in seconds. It is saved when you press Enter or leave the field, and
  a value Cuebo refuses goes back to the saved one.
- **Restore Defaults** puts back every key and the three step sizes at once.

The keys shown on the cue type bar follow the keys you chose.

## When something goes wrong

### A track says its audio file was not found

The file was moved, renamed or is on a drive that is not connected. Click the warning
triangle beside the track's name in the track list (a screen reader calls it **Locate the
audio file for …**, or **Locate the missing files for …** when a Media 2 or Media 3 video is
missing too), or **Locate File…** in the waveform area or the track details, then **Locate
File…**, and pick the file.
Save the project to keep the new location.

On Windows, a file on a network share (`\\server\share\…`) is found automatically only
when the project file is on the same share. Otherwise map the share to a drive letter,
or locate the file again. This is deliberate: it stops a project made by someone else
from making your computer log in to a server of their choosing.

### Messages

Messages appear at the top of the window, or in the dialog or Settings page you are using
when they concern it (for example importing cues, exporting a file or backing up). At the
top of the window, one that only reports what happened (cues imported, cues left out, files
skipped) goes away after 8 seconds; an error stays until you click **Dismiss**.

| Message | What it means |
|---|---|
| *This is not a Cuebo project file.* | The file is not a `.cuebo` project, whatever its name. |
| *This project was made by a newer version of Cuebo.* | Update Cuebo. An older version never opens a newer project, so it cannot damage it. |
| *This project file is damaged.* | The file is a Cuebo project but its contents do not add up. The message under it says what. Nothing is changed on disk. |
| *The file could not be read or written.* | The disk, the folder's permissions, or a file that is gone. |
| *This audio format is not supported.* | Cuebo could not recognise the file as audio it can read. |
| *This file has no audio.* | The file, often a video, has no sound, or its sound track holds none. |
| *This audio file could not be read.* | The file was recognised but is damaged. |
| *This is not a Cuebo template.* | The file in the templates folder is not a template, or is from a newer Cuebo, or holds a type Cuebo refuses. |
| *The audio file was not found.* | Exporting an audio file: the track's audio file is not where the project says; see [above](#a-track-says-its-audio-file-was-not-found). |
| *The file is too large: up to 8 MB and 50,000 rows.* | A cue file to import is bigger than Cuebo reads. |
| *This file is not text.* | A cue file to import holds bytes that text never has, so it is not a CSV or TAB file. |
| *This name cannot be used as a file name.* | The name has characters, or a form, that a file name cannot hold. |
| *A file with this name already exists.* | Cuebo does not write over that file here; choose another name. |
| *Another audio export is still running.* | Wait for it to end, or cancel it, before starting the next. |

When a project on the recent list cannot be read (it was moved or deleted, or its drive is
gone), the message also offers **Remove from list**.

### Other things

- **The save dialog opens a second time.** You typed a name without `.cuebo` in
  **Save As…**, and a project with that name and the extension is already there. Cuebo
  shows the dialog again on the full name so that the system can ask before replacing.
- **Your settings and recent list are back to the defaults.** `settings.json` could not
  be read at all. Cuebo renamed it to `settings.bad.json`, without a message, and started
  fresh. If only one part of the file is wrong, only that part goes back to its defaults.
- **Settings says *Your settings could not be read*.** `settings.json` is there but Cuebo
  may not open it, for example while another program holds it. Cuebo runs on the defaults
  and does not write over the file until it starts again and can read it.
- **A long track takes a few seconds to show its waveform.** Cuebo reads the whole file
  once to draw it. *Reading audio…* shows meanwhile.
- **On macOS, check that you saved before you quit from the Dock.** Quit from the menu
  or with Cmd+Q asks about unsaved changes; quitting from the Dock icon or logging out
  does not.
- **These builds have not yet been tried by hand on Windows or macOS.** If a shortcut
  or a dialog misbehaves there, please open an issue.

### Sending the log with a report

Cuebo writes what goes wrong, and where it stopped if it closed by itself, to `cuebo.log`
in its log folder (below). **Tools > Open Log Folder**, also in the Tools menu of the macOS
menu bar, shows that folder. Attach the `cuebo*.log` files there to the issue.

The newest lines are in `cuebo.log`. Past 1 MB it becomes `cuebo.1.log` and a new file
starts; Cuebo keeps three old files, so the folder never holds more than about 5 MB.
If another program keeps `cuebo.log` from moving, the old files are left as they are,
Cuebo tries again a little later, and past 2 MB it starts `cuebo.log` again from the top.
The log has the errors of the interface too, one line each, at most 20 a minute. In those
lines Cuebo leaves out the folders and writes `~` for your home folder and your account name.
The other lines can still name the files and folders you used, and so the name of your
account in their paths: read the log before you send it. Cuebo never sends it anywhere
itself.

A longer list of what differs from CuePoints, and what is not there yet, is in
[known-differences.md](known-differences.md).

## Where Cuebo keeps things

| What | Where |
|---|---|
| Projects | Where you save them, as `.cuebo` files. The format is described in [project-file-format.md](project-file-format.md). |
| Templates | `Documents/Cuebo/Templates/`, one `.cuebo-template` file each. |
| Backups | The `Backups` folder in Cuebo's data folder, or the folder chosen in Settings > Backup; see [Backups](#backups). |
| The cache of long tracks | The `pcm-cache` folder in Cuebo's data folder; see [Long tracks](#long-tracks). |
| Settings and the recent list | `settings.json` in Cuebo's configuration folder (below). |
| The log | `cuebo.log` and up to three older `cuebo.N.log` in Cuebo's log folder (below); see [Sending the log with a report](#sending-the-log-with-a-report). |

| System | Configuration folder | Data folder | Log folder |
|---|---|---|---|
| Windows | `%APPDATA%\io.github.nautiam.cuebo\` | `%APPDATA%\io.github.nautiam.cuebo\` | `%LOCALAPPDATA%\io.github.nautiam.cuebo\logs\` |
| macOS | `~/Library/Application Support/io.github.nautiam.cuebo/` | `~/Library/Application Support/io.github.nautiam.cuebo/` | `~/Library/Logs/io.github.nautiam.cuebo/` |
| Linux | `~/.config/io.github.nautiam.cuebo/` | `~/.local/share/io.github.nautiam.cuebo/` | `~/.local/share/io.github.nautiam.cuebo/logs/` |

On Windows, WebView2 keeps its own files for Cuebo in
`%LOCALAPPDATA%\io.github.nautiam.cuebo\EBWebView\`, about 33 MB, which uninstalling leaves
behind.

Cuebo has no account and sends nothing anywhere. All it puts on the network is Art-Net
timecode, only while **Send Art-Net timecode** is on, and the OSC messages of the cues, only
while **Send OSC** is on, with the status messages when **Send status** is on too. It
listens for OSC only while **Listen for commands** is on, and answers only `ping` and
`version`, to the machine that asked. It listens for Art-Net timecode (port 6454) only while
the **Source** of **Timecode in** is **Art-Net timecode**. The videos come from a small
server on 127.0.0.1, which only this computer can reach.

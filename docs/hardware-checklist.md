# Hardware checklist

Run this by hand on a real machine before each release. It checks what the automated
tests cannot: real audio devices, real MIDI ports and a real network. Copy the file, fill
it in, and keep it with the release.

The tolerances are the ones in the design (section 6 of the
[spec](superpowers/specs/2026-12-15-cue-timecode-app-design.md)).

## This run

| | |
|---|---|
| Operating system and version | |
| Computer | |
| Audio device (name, number of outputs) | |
| Second audio device, if any | |
| MIDI receiver (software or hardware) | |
| Art-Net receiver (console or onPC software) | |
| LTC receiver | |
| Screens (how many, resolution); on Linux, X11 or Wayland | |
| Cuebo build (CI run or commit) | |
| Date | |

## Before you start

- Make a project with one track of at least 31 minutes, frame rate 30, offset
  `01:00:00:00`, pre-roll 5 seconds.
- Add a second track of a few minutes with a different frame rate (25, or 29.97 to check
  drop-frame).
- Note the receivers' frame rate settings: they must match the track.

## Tried on Windows without equipment

On 2026-12-23 and 24, parts of this list were tried on one Windows 11 computer. The app was driven mostly
by script through the web view's developer tools, and the outputs were read on the same computer.
No console, cable, MIDI interface or second audio device was used, so every box below stays
empty: each check still needs its run. The rows from *Long run* to the missing file were tried
on the CI build of `97fa450b`, except the missing file, which was tried on a local build with
the fix `fd10db51`. The last rows were tried on the CI build of `f73e29d9`; where they name a
control, the same script also ran on `97fa450b`, from before the fix. Pause and then Play was
tried again on a local build with the fix `9d428e1c`. The rows that name `8bbd4c32` were tried on
its CI build; there the control is a local build from before those fixes. The rows that name
`ac468a1f` were tried on its CI build, with no control unless the row names one. The rows that name
`a9c95673` were tried on its CI build; there the control is the CI build of `ac468a1f`, from before
the fix.

| Check | What was seen | Still to do |
|---|---|---|
| MTC: *MTC into software* | A script read the MTC from loopMIDI in tracks of 20 seconds, with every frame in order | Receiving software or a console, the pre-roll |
| MTC: *A port that goes away* | A loopMIDI port removed while playing: *Failed* with a reason, the bottom bar said so, and the playhead ran on. With the port back, **Refresh** brought MTC back | A real MIDI interface; the music and the other outputs meanwhile |
| Timecode in: *Chase* | Cuebo locked to 30 fps MTC sent by a script over loopMIDI for less than a minute, and its clock showed the incoming timecode | A real sender, half an hour, music |
| OSC: *QLab receives the messages* | A script on the same computer received each cue once, also across a change of track | QLab |
| Change of track | MTC (loopMIDI), Art-Net (`127.0.0.1`) and LTC (the loopback of the computer's own output) went to the next track's timecode with no wrong frame, also from 25 fps to 29.97 drop-frame; the music had no silence of 1 ms or more | Real receivers, LTC through a cable, tracks longer than 20 seconds |
| Long run: *30 minutes without drift* | One track of 10 minutes at 30 fps, played twice with MTC, Art-Net, LTC and 600 OSC cues on, read by a recorder on the same computer. MTC and Art-Net had every frame in order. From start to end, LTC moved 0.08 ms against Art-Net. LTC came from the loopback of the computer's own output, and could not be read in the one or two places per run where another program played a sound. OSC: 600 of 600 cues in the second run; 599 in the first, where the recorder most likely lost one (the same recorder also lost packets sent to it without Cuebo). The longest time between two Art-Net packets was 43.4 ms in the first run and 62.4 ms in the second (a frame is 33.3 ms), cause unknown | Real receivers, LTC through a cable, 30 minutes, the longer Art-Net intervals |
| Art-Net: the two A–B loop checks, on Windows with no load added | A loop of 2 seconds at 30 fps, 104 full rounds: Art-Net and MTC went back to A at every jump with no wrong or repeated frame. Each of the four cues in the loop, one of them on the last frame before B, was sent once in every round, and the cue after B never | A Mac with small buffers, a busy computer, real receivers, LTC over the jump, other loop lengths and frame rates |
| Media Line-Up: *Show Mode* | By script, stopped and playing: dragging the Media 2 bar, its volume and **Mute** did nothing in Show Mode | Media Line-Up turned off and on in Show Mode |
| Show Mode, other ways to edit | Refused, stopped and playing: **Use this timecode…**, the A–B loop (also over OSC), the OSC and COMMAND cells, and the cue and track edits. Finding a missing file was refused too, seen while stopped only, since choosing that track stops the music. The music played on and the project file did not change | Dropping a file on the window and the question about LTC after a drop, Show Mode coming on while a system file dialog is open |
| A `.cuebo` file that does not exist, from the command line | Cuebo said that it could not open the file, both at the start and when already running, and the open project stayed. Next to a file that exists, that file opened | A double click in Explorer, unsaved changes, Show Mode |
| Cues 1 to 10 ms before a change to the next track | 48 tracks of 3 seconds that play into each other: all 144 cues once, and the last timecode label of each track sent. The control lost 30 cues, all in the last 4 ms | Real receivers, longer tracks, other frame rates |
| Cues 1 to 10 ms before the end of a track, the next one waiting for Play | 18 tracks: all 54 cues once, in two rounds. The control lost 10 | The same |
| Cues 1 to 10 ms before a stop at the end of a track | 18 tracks: all 54 cues once, but the control lost none either, so this settles nothing | A trial that shows the fault on the control |
| Pause just after a cue | 120 pauses in a track with three cues on every frame, 119 of which took effect, about 19 of them within 4 ms after a cue: all 9,534 cues once. The control lost 24, never the first of a frame. On each build one Pause sent over OSC never reached Cuebo, most likely a fault on Windows fixed since | Pause by key and by click |
| Cues 1 to 10 ms before B | A loop of about 2 seconds, some 30 rounds at each distance, three cues on the last frame: each once in every round, and none when B stands on the cue. At 1 to 4 ms the control lost cues, never the first of the frame | LTC over the jump, other lengths and frame rates |
| Pause, then Play within 40 ms, up to 70 ms before or after a track change | On `f73e29d9`, 141 times: once, Play did nothing and Cuebo stayed paused at the start of the next track, most likely because the two commands changed places. **With the fix `9d428e1c`, 470 times: Play was never lost**, and the play state sent over OSC agreed with the timecode each time. Once on each build, a cue 1 or 3 ms before the end was not sent when Pause fell on it or just after, a known limit. At one change, in 12 of the 13 rounds, Art-Net did not send the label of a last frame that lasts 1 ms; its cue was sent in all but one of them. The control ran 47 times and lost cues in the last 4 ms, but no Play, so it is no control for that fault | Pause and Play by key and by click, a busy computer |
| Long run, again | The same track of 10 minutes, played once, LTC not read: 600 of 600 cues once, 18,001 Art-Net packets and 72,000 MTC quarter frames in order, no underrun. The longest time between two Art-Net packets was 34.8 ms, with the computer at 35 % CPU in the median. The longer intervals of the earlier run did not come back; their cause is still not known | The same as for *Long run* |
| The rows above on cues before a track change, a stop, a Pause and B, again on `8bbd4c32` | Every cue once in each of them. Pause, then Play within 40 ms: one round of 47, no Play lost, all 144 cues once. Cuebo counted all 448 OSC commands sent to it | The same as for those rows |
| A–B loops shorter than half a second, on `8bbd4c32` | Loops of 102, 202, 302, 402 and 469 ms at 30 fps, 20 seconds each, a cue on every frame: each cue once in every round, in order, at most 1.5 ms from its time. The control sent nothing after the first round. A loop of 602 ms worked on both | Real receivers, LTC over the jump, other frame rates, a Mac with small buffers |
| Changing the track being chased, on `8bbd4c32` | Timecode in at 30 fps from a script on the same computer, once as Art-Net and once as MTC over loopMIDI. The LTC channel, 12 changes each: used as music again, **Read LTC…** and **Apply**, undo and redo. The audio file and Media 2 and 3 (audio files), 18 changes each: another file, added, removed, the offset, undo and redo; the script answered in place of the system's file dialog. The chase stayed on through all 60; the control lost it at the second change of the LTC channel. Each change but the offset of Media 2 stopped the track for 0.1 to 0.3 seconds. After a new LTC channel or audio file it then ran 72 to 161 ms late for up to a second before it jumped to the incoming timecode; after a change of Media 2 or 3 it was on time at once. A cue that fell in the stop or in the jump was not sent: 23 of 1,008. None was sent twice | A real sender, LTC in, a video in Media 2 or 3, the system's file dialog |
| Changing the track being chased, again on `ac468a1f` | The same 60 changes: the chase stayed on through all of them. Each change but the offset of Media 2 stopped the track for 0.1 to 0.3 seconds, and it came back on the incoming timecode at once, every cue within 5 ms. 18 of 1,057 cues, all in or at the edge of a stop, were not sent; none was sent twice | A real sender, LTC in from a real device, a video in Media 2 or 3, the system's file dialog, the sound itself |
| Changing the track just after the chase began to play, on `ac468a1f` | Art-Net in at 30 fps from a script. The LTC channel changed by undo and redo 0 to 1 second after the play, 18 times, half of them with the input just opened again: on time again each time, every cue within 10 ms, after a stop of 0.1 to 0.3 seconds; 9 of 294 cues not sent. Only the volume of the main file, 18 times in the same way and 8 times in a longer chase: no stop, every cue sent once | The same; that the volume heard changes |
| OSC commands sent to Cuebo, on `ac468a1f` | 2,000 commands from a script on the same computer, 1 to 61 ms apart: Cuebo counted all of them. The commands lost on Windows before the fix had come 0.7 to 3 seconds after the one before; only 25 were sent 0.3 seconds or more apart here, all counted | Many commands seconds apart, another computer, a console |
| A–B loops shorter than half a second, again on `ac468a1f` | The six loops of 102 to 602 ms, 20 seconds each: every cue once in every round after the first, and A came round again within 1.1 ms of its time | The same as for that row |
| Moving the playhead over a video, on `ac468a1f` | A made-up H.264 file in Media 2 (1280x720, 30 fps, 90 seconds, a key frame every 2 seconds), stopped: 60 clicks on the ruler 400 ms apart, 80 clicks 120 ms apart, and 4 drags. From the start of each seek to its picture: 11 to 23 ms in the median, 56 to 78 ms for 95 in 100, 82 ms at most, in three runs. The build of `8bbd4c32`, run once: 11 to 23, 59 to 77 and 89 ms. Cuebo itself, without the web view, used 2 to 3 % of one core with the video standing still, on both builds | Moving while playing, the video window, other codecs, longer files, two videos at once, the CPU of the web view |
| Cues to ETC Eos, on `ac468a1f` | ETCnomad v3, Offline, on the same computer. Three cues to `127.0.0.1` arrived in 0.6 seconds, with the right times, labels and actions, and took the place of the list's four old events; a cue list linked to the list kept its link. With Eos in Blind and the address `localhost`: sent, in 2.7 seconds. Six more sends: all went through, and there were still three events. On port 3032, Cuebo said that what answered there was not an Eos console | An Eos console, Eos on another computer, Eos slow or silent partway, MTC into the new list. The trial had no way to notice the rare fault on Windows that this build fixes, so it does not show that it is gone |
| Editing while playing, at any moment, on `a9c95673` | 1,022 cues in a minute, 67 or 100 ms apart, some three at a time, sent as OSC to a script on the same computer. Names and times of other cues typed, undone and redone (3 runs, 2,410 changes); the OSC offset typed, from −250 to +250 ms (4 runs, 1,222 changes); cues dropped at the playhead, and later ones deleted and brought back (3 runs, 1,440 changes); one run with no change. Every cue once, within 2 ms of its time, or 5 ms with the offset changing. A cue dropped at the playhead was not sent. The control did as well, so this does not show the fix | Two or more destinations, another computer, chasing, a loop, a busy computer, a sound device that stalls during the change |
| Editing just as cues go out, on `a9c95673` | 40 cues at one moment every half second, single cues between them, 5,246 in a minute; each change was timed to come as the 40 went out. A name undone and redone, the OSC offset between +30 and −30 ms, four cues deleted and brought back: 3 runs and about 370 changes each. Every one of the 47,214 cues was sent once. In the same runs the control did not send 970 of them: 436, 310 and 224 | The same as for the row above |

## First install

- [ ] **macOS on Apple silicon.** Install the `.dmg` on a Mac with an Apple chip and open
  Cuebo for the first time.
  Expected: macOS does not say *“Cuebo” is damaged*; only Gatekeeper's warning for an
  unsigned app shows. Before macOS 15, Control-click > **Open** opens it; on macOS 15 and
  later, **Open Anyway** in System Settings > Privacy & Security opens it.
- [ ] **macOS on Intel.** Install the `_x64.dmg` on a Mac with an Intel chip and open Cuebo
  for the first time.
  Expected: the same as on Apple silicon, and Cuebo starts.
- [ ] **Linux, Ubuntu 22.04 and Debian 12.** Install the `.deb` with
  `sudo apt install ./<file>.deb` on each, and start Cuebo.
  Expected: it installs, pulling in the ALSA library if it is missing, and starts.
- [ ] **Linux, Fedora.** Install the `.rpm` with `sudo dnf install ./<file>.rpm`, and start
  Cuebo.
  Expected: it installs, pulling in `alsa-lib` if it is missing, and starts.
- [ ] **Windows, the `.exe`.** Run the `.exe` installer as a user without administrator
  rights.
  Expected: it installs without asking for administrator rights, and Cuebo starts.
- [ ] **Windows, the `.msi`.** Run the `.msi` installer as an administrator.
  Expected: it installs Cuebo for every account on the computer, and Cuebo starts from
  another account too.

## LTC

- [ ] **LTC into a receiver.** In Settings > Audio Output, set one channel to **LTC** and
  connect that output to the receiver's LTC input. Press Play from the start of the
  pre-roll.
  Expected: the receiver locks during the pre-roll, shows `00:59:55:00` counting up, and
  shows `01:00:00:00` when the music starts. Its frames match the Cuebo clock.
- [ ] **Level and mute.** Move **LTC** on the bottom bar from -18 dB to -30 dB and back;
  press **Mute LTC**, then again.
  Expected: the receiver keeps lock at both levels; it loses LTC while muted and locks again
  after; the music does not change.
- [ ] **The meter shows the LTC routing.** In Settings > Audio Output, with the device of
  slot 1 open, set a channel to **LTC** and play. Do the same on slot 2 or 3 if you use one.
  Expected: the meter of each slot moves on its **LTC** channels only, near the −18 dBFS mark
  at the first LTC level, and on the channel that is connected to the receiver; a **Mute**
  channel stays empty and no clip light turns red. With **Mute LTC** the LTC bars fall to
  empty.
- [ ] **Pause and move the playhead.** While playing, pause; then click elsewhere on the
  waveform and press Play.
  Expected: on pause the receiver stops at the last frame shown in Cuebo. After the jump it
  locks again at the new position without showing a wrong frame on the way.
- [ ] **Pause while the sound breaks up.** On an interface set to its smallest buffer, with
  LTC, MTC and Art-Net received, load the computer until the music breaks up, and pause
  during a break.
  Expected: no receiver steps back a frame on pause; each stops at the frame shown in Cuebo.
  On a Mac, also play for a few minutes on a busy computer without pausing: no receiver ever
  steps back a frame while playing.

## LTC in a file

You need a real music file with LTC recorded in it: stereo with the LTC on one channel
and, if you have one, a file with four channels and the LTC on the third or fourth. Know
the timecode the file carries (look at it on a receiver or in the editor that made it).

- [ ] **Suggested rate and offset.** Add the file with **Has LTC** (drop it on the window,
  or use **New Track**). In the LTC dialog, leave the row ticked and press Apply.
  Expected: the dialog shows the channel, the first timecode and the frame rate of the
  file, and the track takes that rate and an offset that puts the file's first sample at
  the timecode you know.
- [ ] **The LTC channel is not heard.** Play the track with the music on the speakers and
  the Track Audio output connected to a meter or a receiver.
  Expected: the speakers play the music on both sides; the LTC channel is silent on the
  speakers and on Track Audio.
- [ ] **The waveform.** Look at the track in the timeline, and at the four-channel file.
  Expected: the waveform shows the music only, with no square wave from the LTC channel.
- [ ] **Cuebo's LTC against the file's.** Send the track's timecode as LTC (Settings >
  Audio Output) to one receiver, and play the file's own LTC into a second one (or into
  the same receiver one after the other). Compare the two at several places in the track.
  Expected: the two timecodes agree within one frame, at the start, after a jump of the
  playhead, and near the end.

## MTC

- [ ] **MTC into software.** In Settings > Timecode, turn on **Send MIDI Timecode**. On
  macOS or Linux choose **Cuebo (virtual port)** and listen to the port `Cuebo` in the
  receiving software. On Windows install loopMIDI, make a port, choose it in Cuebo and listen
  to it. Press Play.
  Expected: the status says *Sending*; the software follows Cuebo's clock frame for frame,
  also through the pre-roll.
- [ ] **Jumps.** While playing, move the playhead several times, then pause.
  Expected: the software follows each jump at once (full-frame message) and stops when Cuebo
  pauses. Its timecode never runs backwards between jumps.
- [ ] **Offset.** Set **Offset (frames)** to 2.
  Expected: the software shows two frames more than the Cuebo clock.
- [ ] **A port that goes away.** Choose a hardware MIDI port, then unplug the interface.
  Expected: the MTC status says *Failed* with a reason; the music and the other outputs keep
  running.

## Art-Net

- [ ] **Art-Net into a console or onPC software.** In Settings > Timecode, turn on
  **Send Art-Net timecode**, choose the network interface the console is on, and
  **Broadcast**. Press Play.
  Expected: the status says *Sending*; the console shows Cuebo's timecode frame for frame.
- [ ] **One address.** Choose **One address** and type the console's IP address.
  Expected: the console still receives the timecode.
- [ ] **Off means off.** Turn **Send Art-Net timecode** off and watch the network with a
  packet capture tool (for example Wireshark, filter `udp.port == 6454`) while playing.
  Expected: no packet on UDP port 6454 leaves the machine.
- [ ] **A loop with small buffers on macOS.** On a Mac, set the interface to its smallest
  buffer (128 frames or less), set a loop of a few seconds and let it go round ten times with
  Art-Net received. The automated test of this is not checked on the macOS build machines,
  whose timers wake late.
  Expected: at each jump back to A, the console's timecode jumps when the music does, within
  a frame.
- [ ] **The last frame before B on a busy computer.** Let a loop go round ten times with LTC,
  MTC and Art-Net received while the computer is heavily loaded.
  Expected: each receiver shows the last frame before B, then the frame of A; none jumps
  back to A from the frame before the last one.

## Long run

- [ ] **30 minutes without drift.** With LTC, MTC and Art-Net all on and received, play the
  long track for 30 minutes without touching it.
  Expected: no dropout in the music; at the end the three receivers show the same timecode,
  within one frame, and the LTC receiver never lost lock. The computer did not go to sleep.
- [ ] **The Play button on a busy computer.** With a device set to a large buffer, or a
  Bluetooth one, load the computer heavily and press Play, Pause and Play again many times.
  Expected: the Play button and the state shown never flick back a step for a moment
  (playing, then stopped, then playing again).

## Long tracks

Use a track of 3 to 4 hours (FLAC, or a WAV under 4 GB) with cues spread over it, and a
second long track after it. Clear the cache first (**Settings > Audio Output > Clear cache**).

- [ ] **Preparing.** Select the long track.
  Expected: the bottom bar says *Preparing music… n%*, counting up; **Play** is greyed out
  until it reaches the end, then plays. Selecting the track again after a restart of Cuebo
  plays at once, with no *Preparing*.
- [ ] **On an SSD.** With the cache on an SSD, play the long track for 30 minutes with LTC,
  MTC and Art-Net received.
  Expected: no dropout and no *Music dropped out: the disk could not keep up*; the receivers
  show the same timecode within one frame.
- [ ] **On a spinning disk.** Do the same with Cuebo's data folder on a spinning disk (on an
  external drive, or a computer that has one).
  Expected: as on the SSD. Write down any dropout and when it happened.
- [ ] **Under load.** Play the long track while the computer is busy: copy a large file on
  the same disk, and keep the processor busy (a build, a video export).
  Expected: no dropout. If one happens, the music is silent for a moment, then fades back
  in; the playhead and the LTC run on without a jump, and the notice goes 5 seconds after
  the last dropout.
- [ ] **Seek far and Go to cue.** While playing, click far ahead on the ruler, then go to a
  cue near the end, then one near the start.
  Expected: the music comes in at the new place within about 250 ms each time, at the right
  place; the playhead and the timecode on the receivers jump there with the music, together.
  Drag the playhead along the ruler too: the music follows the drag, as with a short track,
  and stops right where you let go. On a slow disk there can be short silences during the
  drag. If the disk is too slow for 250 ms, the music is silent a little longer and the bar
  says *Music dropped out: the disk could not keep up*.
- [ ] **A–B loop.** Set a loop of about 10 seconds near the end of the long track and let it
  go round several times.
  Expected: each time round the music comes back at A with no gap and no stray sound, and
  the LTC jumps back with it.
- [ ] **Chase on a long track.** Chase timecode from another machine on the long track, and
  make the sender jump far ahead.
  Expected: Cuebo follows the jump at once; the music may be silent for a moment and the bar
  may say *Music dropped out: the disk could not keep up*. Write down how long the silence
  lasts on an SSD and on a spinning disk.
- [ ] **The next track, already in the cache.** Select the first long track and wait until
  the second, next to it, is ready (select it once to see). Set the first to play the next
  one at its end, and play across the change.
  Expected: the next track starts with no gap, as with short tracks.
- [ ] **The next track, not in the cache yet.** Select a track that is not next to either
  long track and click **Clear cache**. The second long track must be long (3 to 4 hours,
  about 4 to 5.5 GB at 48 kHz). Set the first long track to play the next one at its end,
  select it, and at once seek to about a minute before its end and press Play.
  Expected: if the second track is not ready at the change, Cuebo changes to it and waits,
  the bar says *Preparing music… n%*, and it plays by itself once ready. Write down how long
  it waited.
  If the second track was ready before the change, write that down and try again with a
  longer next track.
- [ ] **Next track preparing.** Set up as in the item above.
  Expected: before the change the transport bar says *Next track: preparing music… n%*.
  After the change the button shows **Pause** while Cuebo waits; pressing **Pause** cancels
  the wait, and the track does not start by itself once its cache is ready.
- [ ] **Load the next track while it is prepared.** While the second long track is being
  prepared as the next one, select it (or load another track), then load it again.
  Expected: its *Preparing music… n%* goes on from where it was, not from 0 %.
- [ ] **Clear cache.** With the long track loaded and other long tracks played before, click
  **Clear cache**.
  Expected: *Removed … from the cache; … is kept for the loaded and next tracks.* Clicking
  again says *Nothing to remove: … is kept for the loaded and next tracks.*, as only the
  files of the loaded track and the next one are left; those two still play at once.
  Another long track played before says *Preparing music…* again when selected.
- [ ] **A nearly full disk.** Put Cuebo's data folder on a disk with less free space than
  a long track not in the cache takes (about 1.3 GB an hour at 48 kHz), and select that
  track, with no other long track in the cache.
  Expected: the bottom bar says *Not enough disk space for this track's cache: free some
  space or clear the cache*; pointing at it gives *not enough disk space for the cache*. No
  half-written file is left in `pcm-cache`. Free some space, select the track again: it is
  prepared and plays.
- [ ] **Changing the limit.** With several long tracks in the cache, set **Cache limit (GB)**
  below what they take, then leave the field.
  Expected: at once, the files used least recently are removed until the cache fits; the
  loaded track and the next one are kept. The size of the `pcm-cache` folder shows it.
- [ ] **The 95-minute test.** Before a release, on a build machine, run
  `CUEBO_CACHE_MINUTES=95 cargo test --release -p cuebo-engine --lib -- --ignored --nocapture --exact pcm_cache::tests::measure_a_long_build`.
  Expected: it passes. Write down the time and the memory (VmHWM, on Linux) it prints.
- [ ] **Seek and loop near the end of 95 minutes.** Before a release, on a build machine, run
  `cargo test --release -p cuebo-engine --test long_tracks -- --ignored --nocapture --exact ninety_five_minutes_seek_and_loop_near_the_end`.
  Expected: it passes.
- [ ] **Apple Silicon.** On a Mac with Apple Silicon, run
  `cargo test --release -p cuebo-engine`, then the ignored tests of `long_tracks` too
  (`cargo test --release -p cuebo-engine --test long_tracks -- --ignored`). The tests of
  the block stream on x86 cannot catch a missing memory fence; an ARM machine can.
  Expected: every test passes.

## Channels

- [ ] **A two-channel device.** On a laptop's own output or a stereo card, set Channel 1 to
  **Track Audio Mono** and Channel 2 to **LTC**.
  Expected: the music, in mono, only on the left; LTC only on the right; the receiver locks
  on the right channel.
- [ ] **A card with more outputs.** Set Channel 1 **Track Audio Left**, Channel 2
  **Track Audio Right**, another channel **LTC**, and the rest **Mute**.
  Expected: every channel of the card is listed; stereo music on outputs 1 and 2, LTC only
  on its output, silence on the muted ones.
- [ ] **The channels are remembered per device.** Switch to another device and back.
  Expected: each device gets back the channels set for it.

## Timecode in

Timecode in is in the app, but none of this has been tried on real equipment yet. For a
source you can use another copy of Cuebo (sending LTC, MTC or Art-Net), or the real equipment below. Set the track to
the frame rate of the sender. Start with **Follow**, then repeat the checks in **Chase**
where they say so.

- [ ] **LTC in from a real generator.** Connect an LTC generator or a sound desk to an
  audio input of the computer. In Settings > Timecode, set **Source** to **LTC audio input**,
  choose the **Input device** and the **Channel**, and start the generator at
  `01:00:00:00`.
  Expected: the group goes from *Locking* to *Locked* within a second at 25 or 30 fps, a
  little longer at 29.97; the **IN** line of the clock shows the generator's timecode, and
  the second needle sits at the same place in the track.
- [ ] **The microphone permission on macOS.** On a Mac that has never run Cuebo, choose an
  LTC input device for the first time. Do it once with macOS in English and once in
  Vietnamese.
  Expected: macOS asks for the microphone with *Cuebo listens to the audio input you choose
  to read LTC timecode from it. It records nothing.* in English, and *Cuebo nghe đầu vào âm
  thanh bạn chọn để đọc timecode LTC. Cuebo không ghi âm gì cả.* in Vietnamese. After
  **Allow**, LTC in works. After **Don't Allow**, turning Cuebo on again in System Settings >
  Privacy & Security > Microphone makes it work again.
- [ ] **MTC from a console or a DAW.** Send MIDI Timecode from a lighting console or a DAW
  to a MIDI port of the computer (or to `Cuebo In` on macOS and Linux, from a program on
  the same computer). Choose it as **MIDI Timecode** and play, then locate to another time.
  Expected: **IN** follows the sender at every frame rate it offers; a locate moves the
  needle at once; when the sender stops, Cuebo stops with no freewheel.
- [ ] **Art-Net from an onPC console on another computer.** On a second computer, run a
  console's onPC software that sends Art-Net timecode on the same network. Choose
  **Art-Net timecode** and the network interface. Try it with **Stream** empty, then with
  the stream the console sends, then with another stream.
  Expected: Cuebo follows the console with **Stream** empty or right, and shows *No signal*
  with the wrong one. With the console's software on the same computer as Cuebo, the group
  says *Port 6454 is in use*.
- [ ] **Chase.** Switch **Mode** to **Chase**, start the sender, and let it run for half an
  hour with music playing.
  Expected: the music plays within a frame of the sender; the jumps Cuebo makes to catch up
  with the sender are counted, and there is none while the two are within 2 frames.
- [ ] **Chase on a Mac's own audio.** On a Mac, play to its built-in output in Chase, start
  the sender, and take Art-Net out to a console. The automated tests of this run on a
  simulated device, not on the audio of the macOS build machines.
  Expected: the music starts within about a quarter of a second of *Locked* and stays within
  a frame of the sender; the console shows the sender's timecode within a frame.
- [ ] **Chase on a track whose file is gone.** With LTC in and **Chase** on, select a track
  whose audio file has been renamed or deleted, and start the sender. Then point the track
  at the right file again (**Locate File…**).
  Expected: Art-Net (or MTC) out still follows the LTC in, and the lights or the desk's
  screen follow it; Cuebo reports the file problem and no stutter or click is heard. Once
  the right file is chosen, the music plays at the right place within about a second. With
  an output delay of 500 ms (from a slow slot 2 or 3), the timecode out still moves in small
  steps, every 150 ms or about 4 frames at 25 fps, not in jumps of about 16 frames.
- [ ] **Chase on a device just opened.** In Chase with the sender running, choose another
  **Output device** for slot 1 by hand, or unplug the device and plug it back in.
  Expected: the music comes in at the incoming timecode in one go, up to 200 ms after the
  device opens, while Cuebo waits for it to tell its delay; there is no second jump of one
  or two frames just after.
- [ ] **Play while a track loads.** In Chase, select a track whose file is damaged and press
  Play while it is still loading; then do it with a good long track and stop the sender
  before the track is ready.
  Expected: Play never stays waiting. With the damaged file it is answered at once and Cuebo
  stays stopped; with the sender stopped it is answered too.
- [ ] **Unplug the cable while it runs.** In Chase, pull the LTC cable (or the network cable,
  or the MIDI cable) for about a second, and put it back. Then pull it for ten seconds.
  Expected: after the short break the music goes on with no stop and no jump; the group says
  *Freewheeling* for the length of the freewheel, which is 10 frames unless changed. After
  the long break it says *No signal* and Cuebo stops where it was. When the cable is back,
  it locks again and follows.
- [ ] **A jump of the timecode.** While the sender runs, locate it to another time inside the
  track, then to a time outside the track.
  Expected: inside the track, Cuebo jumps to the new position within a few frames and
  plays on. Outside, it waits at the start or at the end, silent.
- [ ] **A different frame rate.** Send 30 fps to a track set to 25.
  Expected: Cuebo follows and the group says the incoming rate differs from the track's;
  the track's frame rate does not change.
- [ ] **Bridge.** In Chase, send LTC in and take Art-Net or MTC out to a console that has no
  LTC input.
  Expected: the console runs at the timecode of the sender, within a frame, and keeps a
  steady clock through the short break above.
- [ ] **Chase past the end of a track.** With a real audio device as slot 1, chase a short
  track and let the sender run its timecode past the end of the track. Do it three times,
  with the track set to **Stop**, to **Play the next track** and to **Go to the next track
  and wait**.
  Expected: all three times, Cuebo stands at the end of the track; nothing of the next track
  is heard, and the selected track does not change. When the timecode comes back inside the
  track, Cuebo chases it again.
- [ ] **Stop chasing and Show Mode.** In Chase, press Space; then turn Show Mode on and try
  to change the source.
  Expected: Space says **Stop chasing** and takes Cuebo to Follow, with the music stopped.
  In Show Mode the **Source** and **Mode** cannot be changed and **Stop chasing** still
  works.

## OSC

A QLab or another OSC receiver on the network is needed, and a
second computer or a phone that can send OSC for the commands.

- [ ] **QLab receives the messages.** In Settings > OSC, add a destination with QLab's address
  and port 53000, and turn **Send OSC** on. Give two cues of a track the messages
  `[QLab] /cue/1/start` and `[QLab] /cue/2/start`, where 1 and 2 are cues of QLab's workspace.
  Play the track.
  Expected: QLab starts each cue when the music reaches the cue, and the destination says
  *Sending* with the right count.
- [ ] **The delay against LTC.** Send the same track's LTC to a recorder or a second
  computer, and put the message of a cue that makes a click in QLab on the same moment. Record
  both.
  Expected: the click comes within a few milliseconds of the LTC frame of the cue. If it is
  early or late, **Offset (ms)** of the destination brings it back.
- [ ] **Jumps.** Play past a cue, go back by more than half a second and play again; then
  pause and play again on the very place of a cue.
  Expected: after the jump back the cues that follow are sent again; the cue at the place of
  the pause is not sent twice; a cue that you jumped over is not sent.
- [ ] **Mute OSC and Show Mode.** Press **Mute OSC** during a song and press it again.
  Expected: nothing is sent while it is on and nothing is sent late afterwards. It works in
  Show Mode too.
- [ ] **Commands from another machine.** In Settings > OSC, turn **Listen for commands** on,
  choose the interface in **Listen on**, and send the commands of the user guide from
  Companion, a phone or another computer: play, pause, stop, go to a cue by its number and
  by its label, next and previous cue, select a track by its number and by its name.
  Expected: each does what the table says, also with Show Mode on, and the group shows the
  last command and the count.
- [ ] **Allowed senders.** Put the address of one computer in **Allowed senders**, and send a
  command from another.
  Expected: nothing happens, the command is counted as dropped, and one from the allowed
  computer works.
- [ ] **A busy port.** Start another program that listens on port 8000, then turn **Listen for
  commands** on.
  Expected: the group says *Port 8000 is in use* and Cuebo does not listen on another port.
  Turn the other program off and try again.
- [ ] **A destination that is Cuebo itself.** Add a destination with the address and port that
  Cuebo listens on.
  Expected: Settings refuse it and say why.
- [ ] **A project from someone else.** With **Send OSC** on, open a project that holds
  messages.
  Expected: a line says *This project sends OSC to* and the names of your destinations. Turn
  **Send OSC** off and open it again: no line, and no message goes out.
- [ ] **The firewall.** On Windows and macOS, turn listening on with a network interface.
  Expected: the system may ask to allow Cuebo on the network. After you allow it, another
  computer reaches the port.
- [ ] **Volume, label, system, save and status.** Use an OSC tool already on the machine
  that can both send and show what it receives. Turn **Listen for commands**, **Send OSC** and
  **Send status** on, and add the tool's address and port as a destination. Send
  `/cuebo/volume/set 128`, `/cuebo/volume/adjust 10`, `/cuebo/system/ping`,
  `/cuebo/system/version`, `/cuebo/project/save`, `/cuebo/label/show` and
  `/cuebo/label/hide`. Then press Play and Pause, drag **OUT**, and start and stop a chase.
  Expected: **OUT** shows `-29.9 dB`, then `-27.5 dB`; the tool receives
  `/cuebo/system/pong` and `/cuebo/system/version` with the version, at the port it sent
  from, also with **Mute OSC** on, and *Last command* shows `ping`, then `version`; a saved
  project is saved, and an unsaved one says *Not saved over OSC: the project has no file
  yet*; the Notes Overlay turns on and off. Sending `/cuebo/system/version "0.1.0"` gets no
  answer and counts as dropped. The tool receives `/cuebo/volume/state` (128, then 138),
  `/cuebo/transport/state` 1 and 0, and `/cuebo/chase/state` 1 and 0, each when it changes,
  with no steady repeat.

## Losing the device

- [ ] **Unplug in the middle of a show, on each system.** On Linux (ALSA), Windows and
  macOS, use a USB audio device as slot 1, with LTC on a second device (slot 2), MTC and
  Art-Net received, an A–B loop on, and cues that send OSC. While playing, unplug the USB
  device, wait 10 seconds, and plug it back in. Do it again with **System default** on slot 1.
  Expected: the playhead does not stop, and the loop still goes round. The LTC of slot 2,
  MTC and Art-Net run on without a jump (the LTC may drop one frame at the unplug and one at
  the plug-back, no more): they do not stand still at the unplug or at the plug-back, MTC
  sends no extra full-frame message, and Art-Net and MTC never send a frame before one they
  have sent (at the plug-back at most the frame just sent goes out once more). Each cue in
  that moment sends its OSC once. Slot 1 says *Not
  connected · waiting for name* (on **System default**, *No audio device · Cuebo opens one
  when it is plugged in*, or *Could not open the device · Cuebo tries again every second*)
  and the bottom bar *Audio device disconnected: music is silent, timecode runs on*, in red,
  also in Show Mode and on **System default**; with a channel of slot 1 set to **LTC**, the
  bar says *Audio device disconnected: music and the LTC on it are silent, the playhead and
  other timecode run on* instead. Cuebo does not switch to another device.
  After the plug-back the device is opened by itself, without pressing anything, the music
  comes back at the place the playhead has reached with no click, and both lines go away.
  With a slow device (Bluetooth), slot 1 may say *Connecting · name* for a moment first, then
  *In use: name, N channels, rate Hz*; Cuebo waits up to 2 seconds for it, and a device that
  has not started by then says *Could not open the device · Cuebo tries again every second*.
  Do it once more with a Bluetooth device, or one set to a large buffer, as slot 1, and change
  the Art-Net offset just as it comes back: Art-Net and MTC do not stand still at the
  plug-back, and the new offset is used.
  Write down, for each system, how long Cuebo took to see the device gone (at once, or after
  the 2 s watchdog), whether the playhead, MTC or Art-Net stood still in that time, and
  whether the device has the same name after the plug-back.
- [ ] **A cue chosen while the device stands.** On a system where Cuebo took the 2 s
  watchdog to see the device gone, unplug it again while playing and, before the bar
  changes, press **Go to Cue** for a cue further on. Do it again with Pause, and once more with
  Pause and then Play, before the bar changes.
  Expected: once the bar changes, the playhead and the timecode are at that cue plus the
  time since you pressed, not later by the time the device stood still. A Pause stops the
  playhead where it was pressed, without running on past it and jumping back; after Pause
  and Play, the playhead runs on by the silent clock once the bar changes.
- [ ] **Music on slot 2 across a loss of slot 1.** With **Play music** on slot 2, unplug the
  device of slot 1 while playing and plug it back in.
  Expected: the music of slot 2 goes silent with slot 1, its LTC runs on; after the
  plug-back the music of slot 2 comes in about a second after that of slot 1, or at the next
  stop.
- [ ] **Choose another device while playing.** While playing, choose another **Output
  device** for slot 1 in Settings.
  Expected: playback stops, as before; Play goes on from there on the new device.
- [ ] **Unplug while stopped.** Unplug the USB device while stopped, plug it back in, then
  press Play.
  Expected: the device is opened by itself before Play; the music plays from where it was.
- [ ] **A device that will not open.** Choose a device for slot 1 and let another program
  hold it on its own (a DAW in exclusive mode on Windows, or `aplay -D hw:…` on Linux).
  Expected: slot 1 says *Could not open the device · Cuebo tries again every second* and the
  bar *Cannot open the audio device: playing silently*; within about a second of closing
  the other program, Cuebo opens the device and the lines go away.
- [ ] **Two devices with the same name.** With two identical USB interfaces, unplug one and
  plug it into another port.
  Expected: after the plug-back, Cuebo takes the slot's own interface back as itself, even
  under a new suffix. If the system gave it a new identity and it is the only one of that
  name that no other slot uses, Cuebo uses it as a stand-in: Settings says *In use in place
  of …* under slot 1, or *Connected in place of …* under slot 2 or 3; choosing it in the list
  keeps it, and the line goes away. With two such, the slot stays not connected. Cuebo never
  takes an interface that another slot is using.
- [ ] **Twins on slot 1 and slot 2.** Put two identical USB interfaces on slot 1 and slot 2,
  play, and unplug the interface of slot 1; then plug it back in.
  Expected: playback runs on; slot 1 stays not connected while it is out, and slot 2 is not
  touched: it keeps its device, its channels and its LTC. After the plug-back slot 1 takes
  its own interface back, and the music comes back where the playhead is.
- [ ] **The device chosen after a restart.** Choose a USB interface for slot 1 and another
  for slot 2, quit Cuebo, restart the computer, and open Cuebo again. Do it on Windows, macOS
  and Linux.
  Expected: each slot opens the device chosen as itself, and Settings shows no *in place of*
  line. Write down any system where it does.
- [ ] **The device chosen on another port.** Unplug the interface of slot 1 and plug it into
  another USB port, then do the same for slot 2. Do it on Windows, macOS and Linux.
  Expected: write down, for each system, whether Settings says *In use in place of …* or
  *Connected in place of …*. Choosing the interface in the list makes that line go away.
- [ ] **Slot 2 on slot 1's interface while slot 1 stands in.** With two identical USB
  interfaces, set slot 1 to one of them and slot 2 to the same interface as slot 1, with the
  other one plugged in. Play, and unplug slot 1's interface: the music goes on on the other
  one. Then plug slot 1's interface back in.
  Expected: while it is out, slot 2 says *Same device as slot 1, on* the other interface's
  name *in place of the one chosen: set LTC on its channels*. After the plug-back
  slot 2 sends its LTC on slot 1's own interface, and its level meters show its own channels.
- [ ] **Windows: System default, then plug headphones in.** Choose **System default** for
  slot 1, play, and plug headphones in (or switch an HDMI screen on) so that Windows changes
  its default device. Do the same on macOS and Linux.
  Expected: Cuebo opens the new default device at once, and playback does not stop: the
  music goes on from the place the playhead has reached, on the new device. Write down how
  long the music is silent on each system.
- [ ] **Another sample rate while playing.** Change the device's sample rate in the Sound
  control panel (Windows) or Audio MIDI Setup (macOS) while playing, on slot 1 and then on
  the device of slot 2.
  Expected: on slot 1, Cuebo opens the device again at once at the new rate; playback does
  not stop, the playhead does not stand still, and the music and the timecode go on from
  where they are heard, with no jump ahead (about 50-60 ms before this was fixed); the
  playhead on screen does not jump ahead either just as the device starts again. The LTC
  of slot 2 loses at most one frame there. On slot 2 the music goes on and the LTC goes on
  after a short gap. Write down what is heard.
- [ ] **An Aggregate Device that loses a member (macOS).** Unplug one interface of an
  Aggregate Device used as slot 1.
  Expected: write down what Cuebo shows and whether the device is opened again after the
  plug-back.
- [ ] **Looking for devices does not disturb the sound.** With slot 3 on a device that is
  unplugged, play for 10 minutes on slots 1 and 2.
  Expected: no click or dropout on slots 1 and 2 while Cuebo looks for slot 3 every second.
- [ ] **Start without the device.** Quit Cuebo, unplug the device of slot 1, start Cuebo,
  press Play, then plug the device in, then press Pause.
  Expected: slot 1 says *Not connected · waiting for name*; Play runs by the silent clock,
  and the bar says *Audio device disconnected: music is silent, timecode runs on* (with a
  channel of slot 1 set to **LTC**, *Audio device disconnected: music and the LTC on it are
  silent, the playhead and other timecode run on*). Once plugged in, the device is
  opened by itself while it plays, the music comes in at the place the playhead has reached,
  and the lines go away.
- [ ] **Unplug the LTC input.** With timecode in from a named LTC input device (not
  **System default**), unplug it and plug it back in.
  Expected: the line under **Input device** says *name will not open* while it is out;
  within about 1 s of the plug-back Cuebo opens it again by itself, on the same channel, the
  line says *In use: name* again, and Cuebo locks to the timecode again. Write down whether
  the device comes back under the same name.
- [ ] **The input device line.** In Settings > Timecode, with **LTC audio input**, choose
  **System default**; then choose a named device, unplug it, and plug it back in, first in the
  same port, then in another port where the system gives it another label. Do it on a Mac and
  on Windows.
  Expected: with **System default**, the line under **Input device** says *In use:* and the
  real name of the default input, a name that is in the list. Unplugged, the named device's
  line says *name will not open*; plugged back in, within 1 to 2 seconds it says *In use:
  name* again. Back under another label, the list shows the device as usual, with no
  *(not connected)*.
- [ ] **A loop behind the playhead.** Set an A–B loop early in the track, play past B
  (the loop stays on, but behind the playhead), then unplug the device of slot 1 and plug it
  back in; do it again by changing its sample rate, and once more by pausing while the device
  stands still.
  Expected: the music and the playhead go on towards the end of the track; they never go
  back to A to loop there.
- [ ] **Lost just before the loop.** Turn an A–B loop on, play from before A, and unplug the
  device of slot 1 about half a second before the playhead reaches A.
  Expected: the playhead runs on to A and goes round the loop; it does not jump to near B.
  After the plug-back the music and the timecode match the playhead.
- [ ] **Same device as slot 1 on slot 2.** Choose the device of slot 1 for slot 2 too
  (*Same device as slot 1: set LTC on its channels*), play, unplug the device and plug it
  back in. Do it with a named device, then once more with **System default** on slot 1.
  Expected, both times: after the plug-back the music of slot 1 comes back by itself; slot 2
  does not take the device for its LTC while slot 1 has lost it.
- [ ] **Pause at the plug-back.** Unplug the device of slot 1 while playing, and press Pause
  just as you plug it back in.
  Expected: the bar shows paused at once, a Play pressed then shows as playing, and if the
  device is lost again the playhead stays where it was, not about half a second back.
- [ ] **Unplug in Chase.** In Chase with the sender running, unplug the device of slot 1 and
  plug it back in; then stop the sender and start it again.
  Expected: Cuebo keeps following the sender, in silence after the unplug. After the
  plug-back the music comes back by itself at the right place without stopping the sender,
  and Cuebo stays locked, with at most one jump. Stopping and starting the sender works as
  before. Then stop the sender, so that its timecode stands still, unplug the device and plug
  it back in: the playhead goes to the frame of the timecode in, not to where the device
  stood. On a device that does not tell its delay, record the music against the sender's
  timecode before the unplug and after the plug-back: after, it sits where it sat before,
  within about a millisecond, not 5-20 ms off.
- [ ] **Plug back in at 44.1 kHz with a long track.** Set the USB device to 44.1 kHz and
  load a track longer than 30 minutes. Unplug it while playing, plug it back in.
  Write down how long it takes before the music is heard again. Expected: the playhead runs
  on all the while, and the music comes back at the right place once the track is ready
  again.
- [ ] **No device.** Disable or unplug every output device, keep **System default** for slot
  1, and start Cuebo; then plug a device in.
  Expected: the bottom bar says *No audio device: playing silently*, and slot 1 *No audio
  device · Cuebo opens one when it is plugged in*; Play still moves the playhead and the
  clock. Once plugged in (on Linux, once the device is listed), the device is opened by
  itself while stopped.

## Several audio devices

Use two real interfaces; a third one that records two channels is best for the measurements.

- [ ] **The Aggregate Device on macOS.** Follow *Another way: one device made by the system*
  in the user guide (*macOS: an Aggregate Device*): music on the first interface, LTC on a
  channel of the second.
  Expected: the music is heard on the first; the receiver locks on the LTC of the second and
  keeps lock for 30 minutes.
- [ ] **Two real USB devices, or one USB and the computer's own.** Measure how far the LTC
  frame edge is from the music by recording both on a third device, or on a device with two
  inputs, for 30 minutes and for three hours.
  Expected: the LTC edge stays within 1 ms of the music, at the 99th percentile. In the
  tests this holds while the times the devices report wobble by up to 3 ms; at 5 ms the 99th
  percentile is past 1 ms. When it misses, write down the system and how far it is off.
- [ ] **The latency cpal reports.** Compare the delay between a click in the music and its
  LTC edge with what the setting *Slot 2 delay (ms)* needs to cancel it.
  Expected: write down, for each system, how far the reported latency is from the real one.
  Decide the default of *Slot 2 delay (ms)* and *Slot 3 delay (ms)* from it.
- [ ] **One dropout of the music device on macOS.** On a Mac, with the music on slot 1 and
  LTC on slot 2, cause a single dropout on slot 1 while playing (open a heavy app), and keep
  measuring as above. The automated test of this is not checked on the macOS build machines.
  Expected: after the dropout the LTC edge is where it was against the music; Cuebo does not
  delay the music further for one dropout.
- [ ] **Unplug the LTC device while playing, then plug it back in.**
  Expected: the music keeps playing; the bottom bar says *LTC device disconnected*, also in
  Show Mode; after the plug-back the LTC goes on at the right frame without pressing Play.
- [ ] **Unplug the music device while playing, then plug it back in.**
  Expected: the playhead runs on, and so does the LTC of slots 2 and 3; Cuebo does not
  switch to another device; at the plug-back the device is opened by itself, the music comes
  in at the place the playhead has reached, and the LTC of slots 2 and 3 stays at the right
  frame.
- [ ] **Where the music comes back.** Play a track with a click every second, record the
  music of slot 1 and the LTC of slot 2 together, unplug the device of slot 1 and plug it back
  in. Do it with devices of small and of large buffers.
  Expected: after the plug-back the clicks fall against the LTC where they fell before the
  unplug, in the same recording on the same computer, within about a millisecond. They are
  not a whole buffer late (a few to a few tens of milliseconds), nor a few milliseconds early.
- [ ] **Two devices of the same model.** Use two identical USB interfaces.
  Expected: they have distinct names in the list and each keeps its own channels.
- [ ] **Each system.** Repeat the checks above on Windows (WASAPI), on macOS, and on Linux with
  PipeWire and with plain ALSA.
  Expected: write down which of them open two devices at once, and which do not.
- [ ] **A real console.** Feed the LTC of the second device to a lighting console.
  Expected: it locks and stays locked while the music plays, pauses, and moves to another
  track.
- [ ] **Three devices.** Set slot 1 for the music and slots 2 and 3 for LTC, each on its own
  device, and record all three outputs together.
  Expected: each LTC edge is within 1 ms of the music, at the 99th percentile over 30
  minutes; the lines under the slots say *Connected · N output channels*.
- [ ] **Unplug slot 3 but not slot 2.** Unplug the device of slot 3 while playing.
  Expected: the music and the LTC of slot 2 go on; the bottom bar says *LTC device
  disconnected*; slot 3 says *Not connected · last seen with N channels* and keeps its
  channels; the LTC of slot 3 comes back at the right frame after the plug-back.
- [ ] **The same device twice.** Choose the device of slot 1 in slot 2.
  Expected: slot 2 says *Same device as slot 1: set LTC on its channels* and no second
  stream is opened.
- [ ] **Slot delay.** Measure the offset between the LTC and the music (user guide,
  *Measuring the delay*), put the opposite number in **Slot 2 delay (ms)**, and record again.
  Try -250, 0 and 250 as well.
  Expected: the edge moves by the number set, within 1 ms, and after the correction it is
  within 1 ms of the music.
- [ ] **Show Mode.** Turn Show Mode on, play, and change the device of slot 2.
  Expected: Cuebo asks first; the music does not stop, with either answer.
- [ ] **Pause and seek.** Pause, seek and change track many times while the LTC of the
  second device is recorded.
  Expected: no LTC with a wrong frame, and none that runs on past the stopping point by more
  than half a frame.

## Music on slots 2 and 3

Use two real interfaces with clocks of their own (two USB
interfaces, or one USB interface and the computer's own output), and a third device, or
one with two inputs, to record. Make a track of a steady 1 kHz tone, at least 10 minutes
long, with a click every second.

- [ ] **A long tone on slot 2.** Put slot 1 on the first interface and slot 2 on the second,
  with **Play music** on and its channels on **Track Audio Left** and
  **Track Audio Right**. Play the tone track for 10 minutes and listen to slot 2 on
  headphones.
  Expected: a steady tone on slot 2, with no wobble of pitch, no click and no gap, from start
  to end. Write down the system, the two interfaces and their sample rates.
- [ ] **Slot 2 against slot 1.** Record the outputs of slot 1 and slot 2 together while the
  track plays, for 10 minutes.
  Expected: the clicks of the two outputs stay together from start to end: within about a
  sample on the simulated clock, about 3 samples when the device's times wobble by ±1 ms.
  Write down the largest distance and when it was.
- [ ] **The extra delay D.** Look at Settings > Audio Output with slot 2 playing music, and
  set **Slot 2 delay (ms)** to 0, then to -50, stopping in between (D changes only while
  nothing sounds).
  Expected: when slot 2 is slower than slot 1, the line *Every output plays N ms later so
  that slots 2 and 3 keep up.* shows, with N larger at -50 than at 0, never more than 500.
  Record the music of slot 1 and its LTC
  together: they stay within 1 ms of each other with D in place. Write down D for each
  system and pair of interfaces.
- [ ] **Play music off and on.** Turn **Play music** off on slot 2, then on again.
  Expected: off, slot 2 is silent but for its **LTC** channels, as before plan 20, its rows
  offer only **Mute** and **LTC**, and the line about the extra delay goes. On again, the rows
  offer the five sources and show the channels saved before; a channel never set is **Mute**.
- [ ] **Show Mode.** In Show Mode, while playing, turn **Play music** on or off on slot 2.
  Expected: Cuebo asks *Change the music on this device while playing?*; **Cancel** changes
  nothing; after **Change**, music turned off fades out at once, and music turned on comes in
  about a second later, or at the next Play when the delay D has no room for it; slot 1
  plays on. With **Play music** on, take off the last music channel of slot 2 while playing
  (the only channel still on **Track Audio Left**, **Right** or **Mono**), setting it to
  **Mute**: the question says the music fades out, and after **Change** it fades instead of
  clicking. Set that channel to **LTC** instead: the LTC comes in about 50 ms later. Change
  the delay of slot 2: the question says the music and the LTC jump to the new delay at once.
- [ ] **A slot that cannot keep up.** While the tone plays, load the computer heavily until
  slot 2 cannot keep up. Then stop and press Play again. (Unplugging the cable of slot 2 is
  another test: once plugged back, the slot joins again about a second later.)
  Expected: the music of slot 2 fades out instead of crackling, its LTC goes on, the line
  under slot 2 says *Slot 2's music is silent until the shared delay (now N ms) covers this
  device, at the next stop at the earliest · the LTC still plays*, and the music stays silent until the stop, even once the slot is steady.
  After the stop the line about the extra delay may show a larger N, and at Play the music
  of slot 2 comes back. Slot 1 plays on untouched.
- [ ] **Slot 2 unplugged and plugged in again.** While the tone plays with **Play music** on
  slot 2, pull out its cable, wait a few seconds and plug it in again. Do it once more with a
  device that has another buffer size, or change the buffer size of the same device while it
  is out.
  Expected: at once the bottom bar says *Slot 2 device disconnected: its music and LTC
  stopped* and slot 1 plays on untouched. Plugged in again, the LTC of slot 2 goes on at once
  at the right frame and its music comes in within a few seconds, or at the next stop. The N
  of *Every output plays N ms later so that slots 2 and 3 keep up.* stays while the slot is
  out, also over a stop.
- [ ] **D does not change while playing.** With slot 2 playing music, play a track that goes
  on to the next one by itself, through three tracks, and watch the line *Every output plays
  N ms later so that slots 2 and 3 keep up.*.
  Expected: N stays the same until the transport stops; Pause shows paused at once and the
  music stops about N ms later.
- [ ] **A slot that plays no music.** Turn **Play music** on for slot 2 on a Bluetooth
  headset but leave every channel on **Mute** or **LTC**; then, on a two-channel device, set
  only channel 3 to **Track Audio Left** (saved from a larger device).
  Expected: both times slot 2 says *Slot 2 plays no music: set one of its channels to Track
  Audio Left, Right or Mono*, and the line *Every output plays N ms later so that slots 2
  and 3 keep up.* does not show: no output waits for it (before, about 200 ms and about
  57 ms).
- [ ] **A loop with the extra delay.** With slot 2 playing music and the line *Every output
  plays N ms later so that slots 2 and 3 keep up.* showing, set a loop of a few seconds and
  let it go round, with the video window open.
  Expected: the playhead and the video go back to A when the jump back is heard, not N ms
  early, and the playhead does not stand at A while the sound catches up.
- [ ] **Slot 1 carries LTC only.** Set every channel of slot 1 to **LTC** or **Mute**, and
  slot 2 to **Track Audio Left** and **Track Audio Right**, with **Play music** on.
  Expected: the music plays on slot 2 at the level of **OUT**; slot 1 plays only LTC.

## Video

Make a test track whose music has a click and whose video has a flash at the same time (user guide, *Measuring how far the video
is from the music*). Use an H.264 `mp4` and a VP9 `webm`, in Media 2. If the video has sound
of its own, turn **Mute** on in its slot for this section, so that only the music clicks.

- [ ] **Each system.** Play both files on Windows (WebView2), on macOS and on Linux.
  Expected: both play, or the video area says *Cannot play this video* with the file name and
  the music, LTC and MTC go on. Write down which codec plays where.
- [ ] **Linux packages.** On Ubuntu 24.04, first without `gstreamer1.0-plugins-bad` and
  `gstreamer1.0-libav`, then with both.
  Expected: without them no video plays and the music goes on; with them both files play.
- [ ] **In step while playing.** Record the screen with the sound for 30 minutes.
  Expected: the flash and the click are no more than one frame apart, from start to end.
- [ ] **Seek, change track, chase.** Seek, change track and let a chase jump 10 seconds.
  Expected: the right picture within half a second each time; black before the video's start,
  also in the pre-roll when the offset is 0.
- [ ] **Offset.** Give Media 2 an offset of +2 s and then −2 s.
  Expected: the flash moves by 2 s against the click, later and then earlier. With −2 s the
  video already runs in the pre-roll, and stopped at the start it shows the frame 2 s into the
  file; with +2 s the first 2 s are black.
- [ ] **A file slow to load.** Play a large video from a slow disk or a USB stick, and seek
  several times while it is still loading.
  Expected: the picture catches up within a second or two of the file being read, without
  stuttering back and forth; the music does not wait for it.
- [ ] **The video window in step.** Open the video window and record it with the sound for 30
  minutes, as above.
  Expected: no more than one frame between the flash and the click, as in the video area.
- [ ] **Two screens.** Open the video window on the second screen, make it fill the screen
  (F or a double-click) and leave with Esc. Quit Cuebo and start it again.
  Expected: the window opens on the second screen where it was.
- [ ] **The saved screen is gone.** Close the window, unplug the second screen and open the
  window again.
  Expected: it opens in the middle of the main screen, never outside a screen.
- [ ] **A saved place that no longer fits.** Change the resolution of the second screen to a
  smaller one, then open the window.
  Expected: it opens in the middle of that screen.
- [ ] **Full screen is kept, on each system.** Make the video window fill the screen, close it
  and open it again; then quit Cuebo in full screen and start it again. Do it on Windows, macOS
  and Linux.
  Expected: the window opens in full screen again each time. Write down any system where it
  does not.
- [ ] **Full screen left by the system.** Leave full screen with the system's own way (the
  green button or Ctrl+Cmd+F on macOS, F11 or the window manager's key on Linux, Windows' own
  key if it has one), then press F.
  Expected: F fills the screen again at once: the window knew it had left full screen.
- [ ] **Wayland (Linux).** On a Wayland session with two screens, open the video window for
  the first time (no saved place), then move it to the second screen, close it and open it
  again.
  Expected: Wayland names no screen as the main one, so the first open goes to the screen the
  main window is on (move the main window to the second screen first to check this). Wayland
  does not let an app place its own windows, so the saved place may not be kept, and Cuebo may
  not learn where the main window is; then the first screen in the system's list is used. Write
  down where the window opens. An X11 session should keep the place.
- [ ] **The video window cannot reach other commands.** In a debug build, open the web
  inspector of the video window and call, from its console,
  `window.__TAURI_INTERNALS__.invoke("settings_load")`, then `"project_save"`, `"video_serve"`
  and `"video_window_feed"` (any arguments).
  Expected: each is refused as not allowed, while `invoke("video_window_state")` answers. In
  the main window, `invoke("video_window_state")` and
  `invoke("video_window_set_fullscreen", { fullscreen: true })` are refused.
- [ ] **`pnpm tauri dev` on Linux.** Start Cuebo several times with `pnpm --dir app tauri dev`,
  and several times by running the binary it builds (`target/debug/cuebo`) straight.
  Seen during development: the dev command sometimes ends at once with `ELIFECYCLE` while the binary run
  straight keeps going. Write down how often each happens; a test of the video window that
  needs the web inspector can use the binary run straight, which is a debug build too.
- [ ] **Closing the main window on Windows.** With the video window open, close the main window
  (and answer the unsaved question with Don't Save).
  Expected: the video window closes too and Cuebo ends; no window is left behind.
- [ ] **Quit on macOS, then cancel.** With the video window open and unsaved changes, press
  Cmd+Q and answer **Cancel**.
  Expected: Cuebo keeps running and the video window stays open. Press Cmd+Q again and answer
  **Don't Save**: both windows close.
- [ ] **Show Mode with two windows.** Turn Show Mode on, play, and try to quit and to close the
  main window. Open and close the video window and make it fill the screen.
  Expected: Cuebo asks first, as with one window; opening, closing and full screen still work;
  the video window offers no way to change the project.

## Media Line-Up

Use the test track of the Video section (the click and the flash), with a video in both
Media 2 and Media 3, both muted.

- [ ] **Turning it on.** Choose **Tools > Media Line-Up**, then turn it off and on again with
  Ctrl+L on Windows and Linux, and Cmd+L on macOS.
  Expected: a lane under the waveform for each of Media 2 and Media 3, with a bar from where
  the video starts to where it ends and the slot and file name on it; the menu item has a
  tick while it is on, and the key turns it on and off as the menu does.
- [ ] **Drag on a frame.** Drag the bar of Media 2 to the right by about one second, let go,
  and play across the flash.
  Expected: the offset in the track dialog is a whole number of frames of the track (at
  30 fps, a multiple of 1/30 s); the flash moves by the same amount against the click, and
  the video and the music stay in step from there on.
- [ ] **Drag by the millisecond.** Drag the bar of Media 3 while holding Shift, let go, and
  play across the flash.
  Expected: the offset moves in steps of one millisecond, not of a frame; the video follows
  it, as above.
- [ ] **Escape.** Start dragging a bar, press Escape before letting go, then let go.
  Expected: the bar goes back to where it was and the offset does not change.
- [ ] **One undo step.** Drag a bar, let go, and undo once (Mod+Z).
  Expected: the offset is back to what it was before the drag, in one step.
- [ ] **A video of unknown length.** Put a file that is not a real video, such as a text file
  renamed `broken.mp4`, in Media 2.
  Expected: its bar is faint and runs to the end of the track; it can still be dragged.
- [ ] **Show Mode.** Turn Show Mode on and try to drag a bar; then turn Media Line-Up off and
  on.
  Expected: the bar does not move and the offset does not change; the lanes still turn on and
  off.

## Media 2 and 3 audio

Make a track whose music has a click every second, and a Media 2 file with a click at the
same times (the same click track with a flash, for a video). Turn **Mute** off in Media 2.

- [ ] **mp4 from QuickTime, HandBrake and ffmpeg.** Put in Media 2 an `mp4` made by each of
  QuickTime (macOS), HandBrake and ffmpeg, all with AAC sound, and play each one on Linux,
  macOS and Windows.
  Expected: the click of Media 2 lands on the click of the music, within 1 ms, and on the
  flash of the picture, within one frame. Write down any file whose sound is late (an `mp4`
  without an edit list can be 20 to 45 ms late).
- [ ] **Changing it while playing.** Open Media Line-Up and, while the track plays, drag the
  bar of Media 2, drag its slider (*Volume of Media 2*) from 0 dB to −∞ and back, and click
  **M** (*Mute Media 2*) on and off.
  Expected: no click, crackle or gap in the music or in Media 2; the playhead and the LTC do
  not jump; each drag and each click is one undo step.
- [ ] **Three long files on a spinning disk.** Put the project and three files of an hour or
  more (music, Media 2, Media 3) on a spinning disk, and play for 30 minutes, with a few
  seeks.
  Expected: no *Music dropped out: the disk could not keep up*, and no gap in any of the
  three.
- [ ] **A 4-hour Media 2.** Put a 4-hour audio file in Media 2 of a long track, and play
  near its end.
  Expected: the track plays while Media 2 is still being prepared, Media 2 silent; once it is
  ready, its sound comes in at the right place, also near the end.
- [ ] **An old show.** Open `fixtures/project-v7.cuebo` (saved before version 8, with a
  video in Media 2).
  Expected: Media 2 is muted, so the show sounds as before; saved and opened again, it still
  is.

## Change of track

- [ ] **Change of track.** Set a short track to **Play the next track** and play across the
  change with LTC, MTC and Art-Net received.
  Expected: the receivers follow to the next track's offset without a wrong frame, and the
  music has no gap.

## Export Audio File

- [ ] **The LTC of an exported file.** Choose **Export Audio File: LTC only…** for a track,
  then play the WAV it writes from another computer or player into a receiver's LTC input.
  Do the same with **Export Audio File: LTC left…** and **Export Audio File: LTC right…**.
  Expected: the receiver locks and shows the timecode of the track, with its offset, from
  the start to the end of the file without a wrong frame.

## Reaper markers

- [ ] **Markers in REAPER.** Export the cues as **Reaper markers (CSV)**, place the track's
  music at the start of a REAPER project, and import the file in **View > Region/Marker
  Manager**.
  Expected: each marker sits at the moment of its cue in the music, named by the cue's
  number and label.

## ChamSys MagicQ

- [ ] **Cues run at the timecode Cuebo plays.** Export a track as **ChamSys MagicQ (CSV)**,
  import it into MagicQ (Cue Stack › View TC › Import TC Timings › Make Cues) and set MagicQ
  to Unlocked Mode, taking Art-Net, MIDI Timecode or LTC from Cuebo. Play the track at 24, 25
  and 30 fps and at 29.97 drop-frame.
  Expected: each cue goes at the moment of its time, within a frame, at every frame rate.

## Cue types shown per track

- [ ] **An old project keeps its look.** Open a project saved before version 7 of the file
  (by an older Cuebo, or `fixtures/project-v6.cuebo`). Open the cue type menu (⋯ on the cue
  type bar), then save the project, close it and open it again.
  Expected: **Cue Type Visibility Per Track** has no tick, so types are shown or hidden for
  the whole project, and every track shows the same types as before. After saving and
  opening again it is still the same: no tick, the same types shown.

## Menus on macOS

Only on macOS.

- [ ] **Edit All Tracks.** Choose **Track › Edit All Tracks…** in the menu bar: with tracks,
  with no track, in Show Mode, and while a dialog (Settings, say) is open.
  Expected: with tracks it opens the track dialog on the first track. The item can always
  be chosen, but with no track, in Show Mode or with a dialog open it does nothing.
- [ ] **Shown per track.** **Cue Type Visibility Per Track**, **Reset Type Visibility to
  Used Types** and **Copy Type Visibility to All Tracks** are in the cue type menu (⋯ on the
  cue type bar). Choose each of them in the macOS menu bar, then turn Show Mode on and choose
  them again.
  Expected: each does what the same item of the ⋯ menu does: the first switches between per
  track and the whole project, the second shows on each track only the types it has cues of,
  the third makes every track show what the selected track shows. In Show Mode none of them
  does anything.
- [ ] **File, Tools and Window.** Choose **File › Import Cues…**, **Export Cues…**,
  **Save Template…**, **Load Template…**, **Tools › Enable Note Overlay**, **Tools › Media
  Line-Up** and **Window › Video Window** in the menu bar; press Cmd+Shift+I, Cmd+Shift+E and
  Cmd+L; then turn Show Mode on and try them again, and once more with Settings open.
  Expected: each does what the same item of the project, Tools or Window menu does, once per
  choice or key press. In Show Mode Import Cues… and Load Template… do nothing and the others
  still work; with Settings open none of them does anything.
- [ ] **Menu keys follow Settings.** Look at **Tools › Media Line-Up**, then change its key to
  Cmd+K in Settings > Shortcuts and look again; give **Window › Video Window** the key V, then
  take both keys away.
  Expected: the item shows Cmd+L, then Cmd+K at once, and Cmd+K turns Line-Up on and off
  once per press while Cmd+L no longer does anything. Video Window shows V, and V opens and
  closes the window once per press; typing v in a cue's LABEL cell types the letter and opens
  nothing. With both keys taken away the items show none, and neither key does anything.
- [ ] **Menu ticks.** Turn the Notes Overlay and Media Line-Up on and off from the menu bar,
  from the Tools button, with Cmd+L and from Settings > Video; quit with the overlay on and
  start again; then open Settings and choose both items in the menu bar.
  Expected: **Tools › Enable Note Overlay** and **Tools › Media Line-Up** are ticked exactly
  while each is on, whichever way it changed, and the overlay is ticked again after the
  restart. With Settings open nothing changes, and neither tick moves.
- [ ] **Undo, redo and select all, away from a text field.** Move a cue, press Cmd+Z, then
  Cmd+Shift+Z, then Cmd+A.
  Expected: the cue goes back, then forward again, then every cue is selected; no beep. If
  the text undo of **Edit › Undo** or **Edit › Select All** runs instead, the menu takes
  these keys before the page, and those items have to be sent to the page.
- [ ] **The same keys in a text field.** In a track name and in an OSC cell, type a few
  words, then press Cmd+Z, Cmd+Shift+Z and Cmd+A.
  Expected: the typing is undone and done again, and all the text of the field is selected;
  the cues do not change.
- [ ] **Copy, cut and paste cues.** With no text selected, select two cues and open the
  **Edit** menu; then press Cmd+C, select another track and press Cmd+V; then Cmd+X on a cue.
  Lock the cue's type and open **Edit** again. Do it again in a text field, with some of its
  text selected.
  Expected: **Copy** is on while cues are selected, **Cut** while one of them is not locked,
  and **Paste** while a track is selected. The cues are copied, pasted at the playhead of the
  other track, and cut. In the field the text is copied, cut and pasted, not the cues.
- [ ] **Cmd+Option+L and Cmd+Option+P,** away from a text field and while typing in a cell.
  Expected: **Label cues when they are created** and **Pause while labelling** turn on and off
  once per press; the Finder does not open the Downloads folder.
- [ ] **Cmd+Option+← and Cmd+Option+→** with cues selected, then in a text field.
  Expected: away from a field the cues move by the large step; in a field the cues do not
  move.

## Keyboard only

- [ ] **A show without the mouse.** Unplug the mouse, or leave it alone. Open a project with
  Mod+O, add a track with Mod+N, drop cues with the number keys, edit a TIME and a LABEL in
  the cue list (Tab to the list, Enter or F2 to edit), play and pause with Space, and open
  and close Settings with Mod+, and Escape.
  Expected: everything can be done, and the keyboard focus can always be seen.
- [ ] **Cue list keys in the real window.** In the cue list, try ←, →, ↑, ↓, Home, End,
  Enter, F2 and Escape, on each system.
  Expected: they do what the user guide says (*Using the cue list from the keyboard*): ↑ and
  ↓ select a cue without moving the playhead, and Escape puts the old value back. Neither
  the system nor the web view takes any of these keys. On macOS, try Fn+← and Fn+→ too, the
  Home and End of a laptop keyboard.
- [ ] **Menus from the keyboard.** Tab to the **⋯** button of the project menu and to the
  wrench of the Tools menu, open each with Enter, move with ↑ and ↓, and close with Escape.
  Expected: ↑ and ↓ go round the items, and after Escape the focus is back on the button that
  opened the menu.
- [ ] **Screen reader.** Turn on Narrator (Windows), VoiceOver (macOS) or Orca (Linux), and
  go through the track list with ↑ and ↓.
  Expected: the name of each track the arrows reach is read out. With the interface in
  Vietnamese, the voice reads Vietnamese when the system has a Vietnamese voice.

## Log file

- [ ] **Open Log Folder.** On each system, choose **Tools > Open Log Folder** (the wrench above
  the track list), and on macOS also **Tools › Open Log Folder** in the menu bar.
  Expected: the file manager opens the log folder named in the user guide
  (`%LOCALAPPDATA%\io.github.nautiam.cuebo\logs\` on Windows,
  `~/Library/Logs/io.github.nautiam.cuebo/` on macOS,
  `~/.local/share/io.github.nautiam.cuebo/logs/` on Linux), and `cuebo.log` is in it.
- [ ] **Session header.** Quit Cuebo, start it again, and open `cuebo.log`.
  Expected: the session starts with a line such as `2026-12-18T10:23:45.123Z Cuebo 0.1.0 on
  windows x86_64`: the time in UTC, the version, the system and the architecture, and no
  account name and no machine name.
- [ ] **Device lines.** Unplug the audio device of slot 1, wait a few seconds, and plug it
  back in. Then open `cuebo.log`.
  Expected: a line `Cuebo: audio device X is not connected` when it went and `Cuebo: audio
  device X is back` when it opened again, each after a time in UTC; on Windows too, where
  Cuebo has no console.

## Look and icons

The icons come from the SVGs in `app/src-tauri/icons/`: `icon.svg` for the large sizes,
`icon-small-16.svg`, `icon-small-24.svg` and `icon-small-32.svg` drawn on whole pixels for
32 px and below, and `icon-macos.svg`, with the margin of the macOS grid, for `icon.icns`.

- [ ] **Installer and app icon.** Install a real build: the `.msi` or the `.exe` on Windows,
  the `.dmg` on macOS, the `.deb` or the `.rpm` on Linux. Look at the icon in the
  Start menu and the taskbar (Windows), in the Dock and the Finder (macOS), and in the
  applications menu and the task bar (Linux).
  Expected: the HM block, black with its short stroke off-white, on an orange-red square with
  rounded corners; sharp, with nothing cut off at the edges.
- [ ] **Small sizes.** Look at the icon where it is small: an Explorer window in the list
  view, the title bar of the window, Alt+Tab (Windows); the title bar and the task switcher
  (Linux).
  Expected: the strokes of the block stay apart, each one clear, not blurred into one patch;
  the gap in the H is still open at 16 px.
- [ ] **macOS icon shape.** On macOS, put Cuebo in the Dock beside other apps.
  Expected: the icon has the same size and margin as the other apps' icons: not larger, not
  smaller, and with no white border.
- [ ] **Fonts without the internet.** Turn the network off, then start Cuebo. Switch the
  language to Vietnamese in Settings.
  Expected: the text of the interface is in Be Vietnam Pro and the timecode figures in
  JetBrains Mono, as before the network went off; every Vietnamese accent shows, with no
  box or fallback letter.
- [ ] **About Cuebo.** Open **Tools > About Cuebo** (the wrench above the track list). On
  macOS also open **About Cuebo** in the Cuebo menu of the menu bar.
  Expected: Tools > About Cuebo shows the mark, the name, *Version* and the number of this
  build, *Copyright (C) 2026 Hoang Anh Tuan*, *Free software under the GNU General Public
  License, version 3 or later (GPL-3.0-or-later).* and *Comes with absolutely no warranty.*,
  as in `NOTICE`; **Close** shuts it. The macOS item shows the name, the same version and
  the same copyright line. Write down the version shown, and whether it matches the installer.

## Notes

Anything that did not match, with the time it happened and what was on screen:


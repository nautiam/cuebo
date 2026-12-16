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
| Cuebo build (CI run or commit) | |
| Date | |

## Before you start

- Make a project with one track of at least 31 minutes, frame rate 30, offset
  `01:00:00:00`, pre-roll 5 seconds.
- Add a second track of a few minutes with a different frame rate (25, or 29.97 to check
  drop-frame).
- Note the receivers' frame rate settings: they must match the track.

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
- [ ] **Pause and move the playhead.** While playing, pause; then click elsewhere on the
  waveform and press Play.
  Expected: on pause the receiver stops at the last frame shown in Cuebo. After the jump it
  locks again at the new position without showing a wrong frame on the way.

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

## Long run

- [ ] **30 minutes without drift.** With LTC, MTC and Art-Net all on and received, play the
  long track for 30 minutes without touching it.
  Expected: no dropout in the music; at the end the three receivers show the same timecode,
  within one frame, and the LTC receiver never lost lock. The computer did not go to sleep.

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

## Losing the device

- [ ] **Unplug while playing, then plug back in.** Use a USB audio device. While playing,
  unplug it.
  Expected: playback pauses, the bottom bar says *Audio device disconnected: paused*, and
  Cuebo does not switch to another device. Plug the device back in and press Play: the
  music plays again from where it paused.
- [ ] **Plug back in at 44.1 kHz with a long track.** Set the USB device to 44.1 kHz and
  load a track longer than 30 minutes. Unplug it while playing, plug it back in, press Play.
  Write down how long it takes before the music starts. Expected: the Play button shows
  Pause while it waits, and pressing it again cancels the play.
- [ ] **No device.** Disable or unplug every output device and start Cuebo.
  Expected: the bottom bar says *No audio device: playing silently*; Play still moves the
  playhead and the clock.

## ChamSys MagicQ

- [ ] **Cues run at the timecode Cuebo plays.** Export a track as **ChamSys MagicQ (CSV)**,
  import it into MagicQ (Cue Stack › View TC › Import TC Timings › Make Cues) and set MagicQ
  to Unlocked Mode, taking Art-Net, MIDI Timecode or LTC from Cuebo. Play the track at 24, 25
  and 30 fps and at 29.97 drop-frame.
  Expected: each cue goes at the moment of its time, within a frame, at every frame rate.

## Notes

Anything that did not match, with the time it happened and what was on screen:


# Known differences from CuePoints

Cuebo follows the layout, workflow and default shortcuts of CuePoints V2 so that its users can work without relearning. This file lists where Cuebo behaves differently, and where CuePoints' public documentation is silent and Cuebo had to pick a value. The per-screen comparison is in `docs/parity/`.

If one of these gets in your way during a show, open an issue: an assumed default is cheap to change.

## Different on purpose

- No account, no sign-in, no cue limit, no update check. Cuebo uses the network only for what you turn on: Art-Net timecode in or out, and OSC.
- Project files use the `.cuebo` extension and cannot be opened by CuePoints, nor the other way round. Cues move between the two by CSV or TAB export and import.
- Track colour is set in the track dialog instead of a right-click menu.
- A right-click outside a text field opens no browser menu, and the reload keys (F5, Ctrl/Cmd+R) do nothing, so a page reload cannot drop an unsaved project.
- A track can be renamed in place by double-clicking its name.
- Settings has a Language section (English, Tiếng Việt) and a default pre-roll for new tracks.
- On Windows and Linux, Cmd shortcuts use Ctrl, Option uses Alt, Cmd+Option uses Ctrl+Shift, and Ctrl+Y also redoes.
- While you type in a text field, undo, redo, select all, cut, copy, paste, Cmd/Ctrl + arrow and Ctrl+Shift + arrow (Cmd+Option + arrow on a Mac) belong to the text, not to the project or the playhead.
- Copied cues are also put on the clipboard as tab-separated text (Track, Time, Cue, Type, Label, Fade, Note), so they paste into a spreadsheet.
- Ctrl+Shift+L and Ctrl+Shift+P (Cmd+Option+L and Cmd+Option+P on a Mac) say in a message which way they turned their setting.
- Shortcuts rest while a dialog is open.
- Show Mode, a switch that locks everything that changes the project, is Cuebo's own addition: CuePoints' public documentation has no such mode. It is off at every start, so it does not get in the way of anyone who does not use it.
- No import by OCR.
- The cue type bar's **⋯** menu holds New Type, Edit Cue Types… and the three items for showing types per track; ordering, hiding, locking, renaming, colour and deleting are in the Cue Types dialog.
- Two cue types cannot share a name (ignoring capitals): import, export and paste find a type by its name.
- Numbering a selection in a row is done by typing `10+1` in a CUE cell with the rows selected, not from a right-click menu.
- The CUE and FADE columns are shown or hidden in Settings > Cues only; there are no Tools menu toggles for them.
- A locked cue type is saved in the project and protects its cues from every change, for everyone who opens the file.
- On Windows, media on a network share (`\\server\share\…`) is found automatically only when the project file is on the same share. Otherwise map the share to a drive letter, or point Cuebo at the file again. This stops a project file made by someone else from making your computer log in to a server of their choosing.
- Cuebo does not play the LTC that is in a file. The LTC it sends is always made from the track's offset.
- The sound of Media 2 and Media 3 is added to the music as Track Audio and goes where the channels send Track Audio. A slot cannot be sent to channels of its own.
- No limiter: when the music and the two extra slots together pass 0 dBFS, the sound clips. Nothing lowers it on its own; the level meters show it, and each slot has its volume slider (*Volume of Media 2*, *Volume of Media 3*).
- An exported audio file with LTC holds the music of the main slot only, not the sound of Media 2 or Media 3.
- An exported audio file keeps the music at the level of its file: the track's *Volume of the main file* is not applied to it, nor is the **OUT** volume.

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
| Zoom | Option/Alt or Ctrl (Control on a Mac) + wheel, or a pinch, around the pointer; double-click the ruler to fit the track |
| Scrolling or zooming by hand while playing | the view stops following the playhead until it comes back into view or Play is pressed |
| Return to the start point | also applies when a track runs to its end and stops; it does not apply when the track hands over to the next one; moving the playhead while playing moves the start point |
| Play at the end of a track | starts over from the start of the pre-roll |
| Keys of the A–B loop | `[` sets A, `]` sets B, `\` turns it on or off; `.` goes to the end of the track |
| Where `[` and `]` put a point | the start of the frame at the playhead; the start of the music in the pre-roll; setting a point does not turn the loop on |
| A loop with A or B not set | A is the start of the music, B the end of the track |
| Shortest loop | one frame of the track; a B before A swaps the two |
| Playing from after B with the loop on | plays on to the end of the track, without looping |
| The A–B loop is kept | per track, for the session only: not in the project file, not in undo |
| A–B loop in Show Mode and while chasing | turned off, and locked; it stays off after a chase |
| Several audio files dropped at once | one track each, in file-name order |
| Changing the frame rate of a track | the offset keeps its timecode, and cues keep their place in time |
| Audio files accepted | in the main slot: wav, mp3, flac, m4a, aac, ogg; in Media 2 and Media 3, those or a video file (mp4, m4v, mov, webm) |
| Cue types of a new project | Lighting, Sound, Video, Pyro, Choreo, Notes, Standby |
| A hidden cue type | its cues leave the waveform and the cue list of that track; the number keys of the types after it move up |
| Where cue types are shown or hidden | for each track in a new project; for the whole project in a file from before version 7, as before; **Cue Type Visibility Per Track** in the cue type menu switches |
| Switching to per track | every track hides what the project hid, so nothing changes on screen |
| Switching to the whole project | a type is hidden when it was hidden on every track |
| A new track (per track) | hides what the selected track hides; with no track selected, every type shows. A new cue type shows on every track |
| Reset Type Visibility to Used Types | sets the whole list again: per track, each track shows the types it has cues of and hides the others; for the whole project, the types some track has cues of show and the others are hidden; one undo step |
| Copy Type Visibility to All Tracks | per track only, from the selected track: every track hides and shows what it does; one undo step, no key |
| Deleting a cue type | deletes its cues too, after asking with their count; a locked type must be unlocked first |
| A second cue of the same type on the same frame | selects the cue already there instead |
| Dropping a cue in the pre-roll | the cue goes on the first frame of the music |
| How a cue looks on the waveform | a pin and a line in the type's colour; a shaded triangle for the fade |
| Double-click on a cue | opens its label for editing |
| Click on the empty waveform | moves the playhead and clears the cue selection; with Shift it only moves the playhead |
| Drag on the empty waveform | selects the cues inside a box; Shift adds; dragging the ruler scrubs |
| Playhead during a cue drag | follows the cue; Ctrl swaps this for one drag |
| Columns shown in the cue list | CUE, FADE and NOTE all shown, in that order |
| Auto-scroll of the cue list while playing | on |
| Which row is marked as playing | the cue at or before the playhead |
| `10+1` in a CUE cell | numbers that cue and the cues of its type below, or the selected cues |
| "Next cue" for a `+` fade | the next cue of the same type |
| Number of a new cue | empty |
| TIME in the cue list | typed as shown, with the track's offset; a follow-on cue's time cannot be typed |
| Order of the cue list | always by time |
| Key for each cue action | ↑ ↓ previous and next cue, `S` snap to playhead, `L` label, `F` fade, Delete and Backspace delete, Mod+A select all, Mod+G Go to Cue, Mod+T breakdown, Ctrl+Shift+L and Ctrl+Shift+P (Cmd+Option on a Mac) the two label settings, Alt + the playhead step keys move cues, Ctrl+Shift (Cmd+Option on a Mac) by the large step |
| Holding a key down | repeats the playhead and cue steps and ↑ ↓; drops, deletes and toggles happen once |
| Cue `L` and `F` work on | the one selected cue, otherwise the cue at or before the playhead |
| `F` while the FADE column is hidden | does nothing |
| Paste | onto the selected track, first cue on the playhead, pasted cues selected; types missing from the project are added |
| Cues that do not fit when pasting | left out, with a message saying how many |
| ↑ / ↓ with several cues on one frame | from the selected cue, walk the list one row at a time |
| Alt+arrow at the end of the track | the cues stop at the end and the playhead moves by the same amount |
| Pause while labelling | covers every cell of the list, not only the label; playback goes on only if the pause was Cuebo's |
| Go to Cue | looks among the cues listed for the selected track |
| Countdown | shown both under the clock (previous and next) and as a next-cue strip with a large count above the track details; it counts the cues the list shows, so solo narrows it |
| Colour of the countdown | the next cue's type colour in its last five seconds |
| Timeline Breakdown | takes the place of the track details; one lane per shown type in the bar's order; a click selects the cue and moves the playhead |
| Import: separator and header | CSV or TAB; the separator is the one most of the first lines have; the first row is a header when its names are known or the second row is the first to hold a time, and never when it holds a time itself; one tick to correct it |
| Import: text encoding | UTF-8 with or without a byte-order mark; UTF-16 only with one; any other file is read as Latin-1 and the dialog warns that accented letters may be wrong |
| Import: time | a timecode includes the track's offset; seconds count from the start of the track; a time before the offset, or after the end of the audio, is left out; with no audio length, a time before the offset is left out unless it wraps past midnight within twelve hours |
| Import: cue type | a name in the type column picks the type, a new name adds one (32 at most per file); an empty or refused name uses the type chosen in the dialog, which cannot be hidden, locked or out of solo |
| Import: rows left out | unreadable time, outside the track, locked type, a type hidden on that track or out of solo, same type and frame as another cue; counted in a message |
| Import: a cue number or fade that cannot be read | that field stays empty and the cue comes in |
| Import: a very wide file | the first 64 columns are used and shown; the rest are left out |
| Import: one undo step | the imported cues are selected afterwards |
| Export: what is ticked at first | every track, and every type shown on at least one of the ticked tracks; a type hidden on all of them, or out of solo, is listed and not ticked; a locked type is ticked |
| Export: file names | `<project>.csv` or `<project>.tsv`; with one file for each track `<project> - 01 <track>.csv`, numbered by the track's place in the project; characters a file name cannot hold become `_`, names are cut to 120 characters |
| Export: a track with no cue to write | gets no file; Export is off when no cue is left |
| Export: files already in the folder | named in one question; a no keeps them and everything else is still written |
| Export: a cell that starts with `=`, `+`, `-` or `@` | written as typed, not changed for spreadsheets, so that it imports back as the same cue |
| Backup: when | every 5 minutes while the project has unsaved changes the last backup does not have; nothing on the start screen; a saved, unchanged project is not backed up; a backup never saves the project, marks it saved or adds an undo step |
| Backup: how many | the newest 20 for each project name, by the time in the name; only files named `<name> <date> <time>.cuebo` in the folder are ever deleted |
| Backup: the name of a project | its file name without `.cuebo`, or *Untitled* (*Chưa đặt tên* in Vietnamese), repaired so that every system takes it: forbidden and control characters become `_`, ends trimmed, cut to 80 characters, `_` in front of a Windows device name |
| Backup: a failure | one message at the top, shown again only after a backup worked in between |
| Backup: opening one | from the backup folder in use: an unsaved copy named after its project, not in the recent list; Save asks where to save; it is not backed up again until you change it. A backup copied or moved elsewhere, or left in the old folder after the folder changed, opens as an ordinary project |
| Shortcuts: what can be reassigned | the playback and cue group (29 keys, some with no key at first); the shortcuts with Ctrl or Cmd, Delete and Backspace are fixed, except Media Line-Up, which takes Ctrl or Cmd with a letter |
| Shortcuts: the two move keys | their Shift, Ctrl or Cmd, Alt, Alt+Shift and Ctrl+Shift (Cmd+Option on a Mac) variants follow the key; they take a letter or a named key only (no digit, no punctuation, no Shift), and a key that would make a fixed shortcut (`S`, `Z`, `C`, `X`, `V`, `A`, …, and `I` on Windows and Linux, as Ctrl+Shift+I imports cues) is refused |
| Shortcuts: a key another slot has | taken from that slot, which is left with no key; a key that is a variant of a move key is refused, both ways round |
| Shortcuts: a settings file with a clash | a key written in the file beats a stock key; between two written keys the earlier slot in the list keeps it; an unusable value is ignored and the stock key stays |
| Shortcuts: Restore Defaults | puts back every key and the three step sizes, without asking |
| Waveform share of the height | 60 % at first, from 30 % to 80 %; ↑ and ↓ on the focused edge change it by 5 % |
| Audio device | the system's default output, opened at the device's default sample rate with the most channels it offers there |
| Channels of a device with no saved routing | one channel: Track Audio Mono; two or more: channel 1 Track Audio Left, channel 2 Track Audio Right, the rest Mute |
| The device of slot 1 lost while playing | the playhead runs on by the computer's clock, with MTC, Art-Net, the LTC of the other slots, the cues and OSC; only the music and any LTC on the lost device are silent, and the bottom bar says *Audio device disconnected: music is silent, timecode runs on*, or *Audio device disconnected: music and the LTC on it are silent, the playhead and other timecode run on* when slot 1 has a channel on **LTC**. Cuebo opens the device by itself when it is plugged in again, and the music comes back at the place the playhead has reached, with a fade-in of 5 ms. CuePoints shows *Not connected*, keeps the routing and goes on when the device is back, but does not say what its transport does meanwhile |
| Finding a lost device again | once a second, on a thread of its own, only while a slot is missing its device, reading names only; the exact name first, then the same name without the suffix that tells two equal devices apart when there is just one such device and no other slot uses it or is kept waiting for it; with two, the slot stays not connected. A device listed that will not open is tried once a second |
| System default when the system's default changes | Cuebo opens the new default at once, on every system, without waiting for the next look; while playing the show does not stop: the music goes on, on the new device, at the place the playhead has reached. A device reset again within a second is taken as lost, so it is opened at most about once a second |
| Music volume | 0 dB, from -60 dB to 0 dB; at -60 dB the music is off |
| LTC level | -18 dBFS, from -40 to 0 |
| Level meters | peak, from -60 to 0 dBFS with marks at -18, -6 and 0; the peak mark held 1.5 s; the bar and the mark fall 20 dB a second; the clip light at 0 dBFS stays until clicked |
| MTC and Art-Net offset | 0 frames, from -30 to 30 |
| Art-Net destination | broadcast |
| Name of the virtual MIDI port | `Cuebo` |
| Music on play, pause and moving the playhead | fades in or out over 5 ms |
| What a track does when it ends | stops (*Stop*); *Play the next track* and *Go to the next track and wait* are chosen in Settings > Tracks, or for one track in its dialog |
| The next track | the track right below in the list; none for the last track, or when it has no audio to play |
| Next track playing on by itself | its pre-roll still runs: the music is silent and the timecode runs |
| First sample of a track reached by itself | has no 5 ms fade-in (the fade is only for jumping into the middle of the music) |
| Routing, music volume and LTC level at a change of track | stay as they are |
| Show Mode: at start-up | off, never saved; no default key |
| Show Mode: what still works | play, pause, the position slider, moving the playhead, going to a cue, choosing a track, Return to start on stop, Timeline Breakdown, Save, opening a project, and Settings (so that a device can be fixed during a show) |
| Show Mode: turning it off or quitting while playing | asks first; Cancel is the default button; "playing" includes starting |
| Show Mode: opening or closing a project | allowed, and Show Mode stays on |
| Export Audio File | three choices only (LTC only, LTC left, LTC right); 24-bit WAV at the sample rate of the audio file, never resampled; starts at the start of the pre-roll (the music silent, the LTC running); LTC level as in Settings > Timecode; the music mixed to mono as (left + right) / 2 and not changed by the OUT volume; no file is left behind when it is cancelled or fails |
| Follow-on cues: the TRIGGER and TRIGDELAY columns | off at first; turned on together in Settings > Cues |
| Follow-on cue: the cue it follows | the cue right before it on the same track and of the same cue type; the first cue of a type is always a TC cue |
| Follow-on cue: how far it goes | at least one frame after the cue it follows, and never past the next cue of that type that is not a follower (it stops one frame before it); followers squeezed together stay one frame apart, even when that makes them reach the next cue |
| F/O After | waits for the longer of the fade up and the fade down of the cue it follows; a fade to the next cue (`+`) counts as none |
| TC cue made a follower | TRIGDELAY is set to the distance it has now, so the cue does not move (0 if it is before the cue it follows); a distance over 3600 seconds is cut to 3600 |
| A follower moved by hand while the cue it follows stays | TRIGDELAY changes to the new place; moved before or onto the cue it follows, or more than 3600 seconds after it, it becomes a TC cue there |
| A follower and the cue it follows moved together | the delay does not change |
| A cue put between a cue and its follower | becomes what the follower follows |
| A cue it follows is deleted | the follower becomes a TC cue where it was |
| A follower pasted or copied | keeps its trigger and delay; follows the cue before the place it lands, or becomes a TC cue if there is none |
| Two followers that would land on the same frame | the later one goes one frame after the earlier, so they never share a frame |
| Import and export of follower cues | Import Cues… makes TC cues; Export Cues… writes the TIME each cue is at, with no trigger columns |
| Reaper markers (CSV): the layout | the columns `#`, `Name`, `Start`, `End`, `Length`, with `Start` as `m:ss.mmm` from the start of the music (no offset, no pre-roll) and `End` and `Length` empty; worked out from the screenshot of the Region/Marker Manager in REAPER's User Guide (v7.86), and not yet tried on REAPER itself; no byte order mark |
| ChamSys MagicQ (CSV): the layout | a header line `Timecode,Name,Comment,Options`, then `hh:mm:ss.cc` (the offset added, hundredths of a second as `floor(frames × 100 / nominal fps)`), the name (number and label, 15 bytes at most, cut between characters), the comment (full name and note, 159 bytes at most) and an empty cell; times in order; no byte order mark; measured by importing into MagicQ 1.9.8.3 in Demo Mode on Linux |
| ChamSys MagicQ (CSV): the frames-to-hundredths conversion | `floor(frames × 100 / nominal fps)`. Measured: MagicQ turns hundredths back into frames by rounding half up, so the original frame comes back, and 25 fps cues ran on the right frame with MagicQ's Timecode Simulator. Not tried: a Frame Type other than EBU 25 (locked in Demo Mode) and live timecode. A show that crosses 24:00:00 is written in wrapped order, so the stack order is not the play order |
| Longest track that can be played | 4 hours; a longer one is refused, naming the limit. Up to 90 minutes the music is held in memory; a longer track is read once into a cache on disk and plays from there |
| The cache of long tracks | the `pcm-cache` folder in Cuebo's data folder; 20 GB at first (1 to 1024 GB, of 1024³ bytes); the files used least recently go first, never those of the loaded track and the next one; a track larger than the limit is still cached, and the cache is then over it |
| The cache: when a track is read again | when its audio file has another path, size or modification date, when the LTC channels taken out of the music change, when the device runs at another sample rate, or when a reading was cut short (another track selected, Cuebo closed), which starts it again from the beginning |

## Timecode in

Cuebo receives timecode and can chase it. CuePoints' public documentation lists the sources
(LTC audio input, MIDI Timecode, Art-Net timecode) and a second needle on the home screen,
and says nothing on what follows. The choices below are Cuebo's own, and each is a line of
its own so that one can change without the others.

- **Follow is the default mode.** With a source chosen, Cuebo draws a second needle and an
  **IN** line on the clock and plays nothing. **Chase**, which plays the music along with
  the source, is a choice the user makes.
- **No varispeed.** Cuebo does not change the speed of the music on slot 1 to match the
  sender (slots 2 and 3 with music only follow slot 1, by a few hundred ppm). It
  jumps to the incoming position when it is more than 2 frames away for half a second, and
  a small click can be heard at that moment.
- **No change of track.** Chase works on the selected track. Timecode that belongs to
  another track is reported, and Cuebo does not switch to it.
- **No shared Art-Net port.** Cuebo listens on UDP port 6454 and does not share it with
  another program on the computer. A busy port is reported as *Port 6454 is in use*.
- **Play, Pause or a seek mean stop chasing.** During Chase, Play and Space read **Stop
  chasing** and take Cuebo back to Follow; Pause and any move of the playhead do the same.
  The transport stays as it was: music that was playing plays on.
- **Freewheel is 10 frames**, from 0 to 250 in Settings. After that, Cuebo stops where it is
  and never changes source or device by itself.
- **A virtual MIDI input, `Cuebo In`, on macOS and Linux.** Windows needs loopMIDI, as for
  MIDI Timecode out.
- Not a default but a rule: a track whose frame rate differs from the incoming one still
  follows, with a warning; and Cuebo does not send out and listen on the same MIDI port.
- Show Mode locks the source and the mode of timecode in.

## OSC

CuePoints' public documentation is the model. These are where Cuebo differs, and what it
chose.

- **Only UDP.** There is no TCP and no SLIP.
- **Status goes to the destinations, named `/cuebo/<group>/state`.** With **Send status** on,
  every destination of this computer gets `/cuebo/transport/state`, `/cuebo/volume/state`,
  `/cuebo/chase/state` and `/cuebo/abloop/state`, where CuePoints names its messages
  `/status/...`. They go when they change, at most once in 100 ms for each address, with no
  1 Hz beat. There is no recording or connection status, and the position is not
  reported.
- **Only `ping` and `version` are answered.** The answer goes straight from the listening
  port to the source address and port of the question, whatever Send OSC and Mute OSC say. A
  bundle gets one answer, for its first question. A `version` that carries an argument is
  taken for an answer and dropped, so that two Cuebos do not answer each other for ever. A
  question from a multicast or broadcast address gets no answer. Nothing else goes back to the
  sender of a command, and no command asks for the status.
- **Status needs Send OSC on and Mute OSC off.** It goes to every destination from the port
  the cues send from. The whole set (the loop's state and the three others) goes again when
  Send status is ticked, Send OSC is turned on, a destination is added or its address, port
  or interface changes, Mute OSC is turned off, or a failed destination is tried again; a new
  offset alone sends nothing. A message the shell refuses is not tried again until the next
  change, as for the loop's state.
- **The commands start with `/cuebo/`**, where CuePoints' start with `/cuepoints/`. The groups
  transport, cue, track, volume, label and system are there, with `/cuebo/chase/stop`,
  `/cuebo/project/save`, and the A–B loop as `/cuebo/abloop` (on or off) and
  `/cuebo/abloop/set` (A and B in seconds). CuePoints' recording group is not.
- **The volume scale is Cuebo's own.** CuePoints gives a scale of 0 to 255 and does not say
  how it maps to the sound. Cuebo makes it even in dB: `dB = −60 + 60 × v / 255`, so 0 is off
  and 255 is 0 dB.
- **`/cuebo/label/show` and `/cuebo/label/hide` switch the Notes Overlay**, the text over the
  video.
- **`/cuebo/cue/goto` by label.** Cuebo looks for the cue number first, then for the label,
  ignoring capitals. CuePoints matches the label exactly and takes the last cue that matches.
- **Show Mode and a chase ignore the loop's commands.** The other commands work in Show Mode.
- **Cuebo does not run COMMAND.** As in CuePoints, it is a text for the receiving console. It
  goes into the CSV file, and `{Command}` puts it into a message.
- **Send OSC and Listen for commands are off at first.** A project from someone else sends
  nothing until you turn Send OSC on, and opening one that holds messages says where they
  would go.
- **The destinations are in the settings of the computer**, never in the project file. There
  are five at most, and `[name]` at the start of a message picks one.
- **A destination cannot be the address and port that Cuebo listens on.**
- **Listening starts on this computer only** (127.0.0.1). Listening to other computers means
  choosing a network interface, and **Allowed senders** can narrow it to some addresses. At
  most 50 commands a second from one address are taken.
- **In an address, a text from a cue has its spaces and quotes turned into `_`**; among the
  arguments it is always one text.
- **Numbers are strict.** A word that starts like a number and is not one (`1,5`, `12abc`)
  makes the cell red and is not sent as text. `true` and `false` are in small letters.
- **A jump of the playhead sends no cue that it jumps over.** A jump back of half a second or
  more sends the cues after the new place again, and a smaller one, as a chase makes, sends
  nothing again.
- **A cue of a type hidden on its track sends nothing.**
- **A destination has an offset in milliseconds**, from -250 to 250, for a receiver that is
  early or late.
- **A destination's host is an IPv4 address or `localhost`.** No names are looked up.
- **A new offset while a song plays can send a cue twice.** A cue that already went can go once
  more when its destination's offset grows. A new address or interface, or turning Send OSC on
  in the middle of a song, sends only the cues still ahead.

## Not there yet

- The sound of a video in Media 2 or Media 3 is read only when it is AAC-LC (mono or stereo) or PCM in `mp4`, `m4v` or `mov`. Not read: `webm` (Opus, Vorbis), AC-3, E-AC-3, HE-AAC, AAC with more than two channels, ALAC. The video still plays, without sound, and the slot says *This file has no audio Cuebo can play*. Other failures have lines of their own (see the user guide).
- An `mp4` file that has no edit list (`elst`) plays its sound 20 to 45 ms late against the picture, as in every other player: the encoder's priming samples are not marked, so nothing knows to skip them.
- A track with only Media 2 or Media 3 and no main slot does not play: the main slot is still required.
- A large video on a slow disk takes longer to be read before its sound is ready: about 2.6 s for a 390 MB file on a spinning disk (an estimate, not measured), about 0.6 s when the file is already in the system's cache. The track plays meanwhile, the slot silent and marked *Preparing… n%*.
- No NDI: video goes to a screen of the computer, through the video window, and nowhere else.
- No XML import, and no export to grandMA, Eos, Hog 4 or Avolites.
- In the macOS menu, an item shows no key the menu cannot name: a punctuation key (such as `,`), since the menu names a key by where it sits and the keymap by the character it types, Space, or a key past F12.
- The window cannot be made narrower than 1024 × 640.
- The builds are not signed, so Windows and macOS warn before the first run.
- No ASIO on Windows.
- CuePoints has up to three device slots, and the music can play on any of them. In Cuebo
  slots 2 and 3 play music only with **Play music** on, off at first, and
  then they play a copy of slot 1, resampled by a few hundred ppm to follow its clock; slot 1
  is never resampled. CuePoints' page says nothing about drift between devices and shows no
  delay for each slot, so the resampling, the one **Slot N delay (ms)** for each slot
  (music and LTC together) and the extra delay D of every output (at most 500 ms) when a
  slot with music is slower than slot 1 are Cuebo's own choices.
- A slot with music stays within about a sample of slot 1 when the device's timestamps jitter
  by a few hundred microseconds; with ±1 ms of jitter (WASAPI, some USB drivers) it stays
  within about 3 samples and 14 ppm. Measured on a simulated clock, not yet on real hardware.
- The delay D of every output changes only while nothing sounds
  (stopped, a pause that has played out, a chase holding), never while playing. Every
  transport command, Pause too, is heard D later; Play pressed right after Pause keeps the old
  D, and a new one waits for the next silence.
- A slot that cannot keep up while playing stays silent until the
  next stop, then D rises and its music comes back at the next Play. It can stay silent for a
  whole song when the show never stops (track after track, or an A–B loop) or when Play is
  pressed very soon after the slot opened, before D was worked out. Music turned on for a
  slot while playing comes in about a second later if D has room, otherwise at the next Play.
- The music of slots 2 and 3 is taken before slot 1's channels, so
  slot 1 can carry LTC only. The **OUT** volume sets all three slots; slots 2 and 3 have no
  volume of their own. There is no setting to follow slot 1 by whole samples (Slip) instead
  of resampling. When slot 1 is lost, the music of slots 2 and 3 is silent too.
- When the music stops, the LTC on slot 2 or 3 can run on past the stopping point by up to
  half a frame. Slot 1 stops the LTC with the music at the same sample, as now.
- With two identical USB interfaces, if slot 1 loses its interface while the other one is
  plugged in, the music plays on the other one. A slot 2 or 3 set to slot 1's interface
  then says *Same device as slot 1: set LTC on its channels* and sends no LTC on that
  interface, even once it is plugged back in. Choose slot 1's interface again under
  **Output device**: the music moves back to it, and the slot's LTC comes back with it.
- Slot 1's device lost while paused leaves the transport stopped rather than paused, at the
  same place, and it stays stopped when the device is back. Play goes on from there as
  usual, but playback paused by **Pause while labelling** does not start again when you
  finish typing.
- On macOS, chasing timecode with no audio output device on a busy computer, the playhead
  can jump back once, by up to about 75 ms, just after it starts, then follows the timecode.
  Choose an output device and it does not happen.
- The level meters show the output only: no meter for the audio inputs, none while an audio file is exported, and no loudness (LUFS) or RMS.
- LTC that runs backwards in a file is not recognised. 23.976 and 29.97 without drop-frame are reported but not set, because Cuebo has no such frame rate.
- A track longer than 4 hours cannot be played. A track longer than 90 minutes cannot be played until it is read into the cache, which takes a while (*Preparing music… 42%*), and starts again from the beginning if it was cut short. A long next track that is not ready at the change makes Cuebo wait there until it is, then play; Pause cancels that wait, and the track does not start by itself. A next track left half read goes on reading in the background, one at a time, and picks up where it was when it is loaded again.
- With two copies of Cuebo open at once, **Clear cache** in one can spoil a cache that the other is making, since it removes half-written files however new they are. Do not open two copies at once.
- While chasing timecode from another machine, a long track can be silent for a moment after a large jump, for as long as the disk takes (not measured yet), and the bar says *Music dropped out: the disk could not keep up*: while the incoming timecode drives, Cuebo does not wait for the music to be read from the disk.
- A seek, Go to Cue or an OSC command in a long track waits for the music, and a seek far into a track for the sound of Media 2 and Media 3 too, up to 250 ms in all; meanwhile the music, the playhead and the timecode go on from where they were, then jump together. A seek stops waiting as soon as a newer one comes, so a drag on the ruler is never held back and ends where you let go. Past 250 ms the jump goes ahead and the music is silent until it is read, with the dropout notice. The A–B loop keeps the music from A on at hand.
- A file that does not give its length (some MP3, FLAC, Ogg or AAC files) cannot go to the cache, so it plays only from memory, up to 90 minutes; a longer one is refused, after being read up to that point, and the bottom bar says *This file does not give its length and is longer than 90 minutes: save it again as FLAC*.
- A WAV file larger than 4 GB (RF64) cannot be read yet. Use FLAC for a track that long.
- An exported audio file with LTC also stops at 4 GB, the most a WAV file can hold: an export that would pass it is refused and leaves no file. With two channels that is about 4 hours at 48 kHz and about 2 hours at 96 kHz.
- The cache knows a file by its modification date. On a FAT32 drive (and maybe exFAT, depending on the system), which keeps dates in local time, a change of time zone or of daylight saving time makes the cache be read again. FAT32 keeps dates to 2 seconds only, so a file replaced within 2 seconds by another of the same size could keep the old cache.
- With Cuebo's data folder on a FAT32 drive, a cache over 4 GiB (about 3.1 hours at 48 kHz) cannot be written, and the bottom bar says *The cache's disk cannot hold a file this large (FAT32)*; pointing at it gives *the cache file is too large for the disk it is on*.
- No timecode that runs on through all the tracks without jumping: at each change it goes to the next track's offset.
- The shortcut that opens Settings on Audio Output (Mod+Shift+,) cannot be reassigned, like the other shortcuts with Ctrl or Cmd.
- The LTC input of timecode in is looked for again only when its device was lost while it ran. It is not looked for when the device was already missing when Cuebo started or when the Timecode settings were last changed, nor when the **Input device** is **System default**. Plug the device in, then set **Source** to **Off** and back to **LTC audio input**, or choose the device again.
- On Linux, with slot 1 on **System default**: a default device that goes and is listed again within about a second, before Cuebo has looked at the list, can leave slot 1 at *Could not open the device · Cuebo tries again every second* (or at *No audio device · Cuebo opens one when it is plugged in*), since the list then never changes. Press Play, which tries the device once more, or choose another **Output device** and then **System default** again.

# Changelog

What changed in Cuebo, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). What changed while Cuebo was built,
before its first release, is at the end, under *Before 0.1.0 (development history)*. Test
builds of `main` come from CI.

## [Unreleased]

## [0.4.1] - 2026-12-25

Fixes only, most of them about music files that change on disk while the project is open. Still
early and not yet ready for a show: read *Not yet tried* and *Known limits* in the notes of 0.1.0
before you rely on it.

### Fixed

- **A music or video file that changed on disk**, for example one exported again over the old
  one: choosing its track again now gives the new sound, waveform and length together. In 0.4.0
  only the sound was new, so a longer file was cut short at its old length and a shorter one ended
  in silence.
  - You can play at once, also under **Chase**: the new waveform and length follow as soon as
    Cuebo has read them, without a gap in the sound. If the track is then already past the end of
    a shorter file, it ends there as at any end, with the playhead at the new end, and the next
    track follows.
  - With **Go to the start when changing tracks** off, the playhead comes along to its time in the
    new file, also past the old end.
  - Cues past the end of a shorter file stay in the project.
  - A changed file that cannot be read, such as one another program is still writing, leaves the
    track with the waveform and length it had. Choosing the track again reads the file once more.
- Picking the same file again in the track dialog, for the music or for Media 2 and Media 3, reads
  it as it is now, both its sound and its length. So does adding a new track with a file another
  track has. The loaded track takes it once it no longer plays and **Chase** is off, and the
  playhead stays at its time, or goes to the end of a file that is shorter than that.
- Giving another track the music file that is playing, or the next track's, in the track dialog or
  with **Locate File…**, no longer stops the music, at once or at the end of the playing track. If
  the file changed on disk, the other track has it as it is now. The playing track takes it once
  it pauses or stops; the next track plays and shows the version read ahead for it, and takes the
  new one once it is chosen, or once it pauses or stops.
- A file added to Media 2 or 3 of the loaded track is read as it is on disk, also when it changed
  after the next track had read it ahead.
- Play, Pause and seek no longer wait for a drive that hangs, such as a network drive that is gone,
  or for each file of a slow one. When a track is loaded or the next one changes, Cuebo looks for
  changed files for 200 ms at most in all, then goes on with the music it has. The files it did
  not get to come first the next time.
- An A–B loop stays at its times when the music file of its track is replaced by one of another
  sample rate. Before, a loop from 4 to 8 s at 48 kHz went to 4.35 to 8.71 s at 44.1 kHz.
- OSC cues no longer go out early when the audio device stalls right after OSC is turned on while
  playing, or right after the audio stream is reopened while playing.
- Turning OSC on, or adding an OSC destination, while the audio device stalls no longer loses the
  cues heard right after the device goes on.
- Windows: uninstalling what `setup.exe` installed no longer leaves `.cuebo` files tied to a file
  type that is gone, and leaves them alone when another program opens them by then.
- The level meter of the bottom bar no longer covers the cue list with a device of many channels,
  such as the default device of Ubuntu, which offers 64: it shows only the channels that play
  something. In Settings, the meter of such a device scrolls.
- Linux: while the file dialog shows an error of its own, for example after a path that does not
  exist was typed, Cuebo now acts at once on commands that come in over OSC, and its window goes on
  to the next track. Before, both waited until that error was closed.
- A waveform that fails to draw no longer blanks the whole window: only its place says so, and the
  transport buttons and the cue list stay. Cuebo tries again once the music file is read again, or
  once another track is chosen.

### Known limits

- Cuebo looks for a changed file when a track is loaded, not while it plays. A track whose file
  changes while it plays keeps what it has, also after a pause, until it is chosen again or the
  file is picked again in the track dialog. A next track read ahead before its file changed plays
  the version read ahead.
- With **Go to the start when changing tracks** off, a **Play** pressed past the old end of a longer
  file, before Cuebo has read its new length, starts the track over and stays there. Wait for the new
  waveform before you press **Play**, or seek to the place again.
- While **Chase** is on, the loaded track is not loaded again when its file changes, also when the
  timecode stands: in a show, sound without a gap matters more. A track chosen while **Chase** is
  on plays the changed file.
- When Media 2 or 3 of a track has the same file as its music, the new waveform and length of that
  file come once the track no longer plays.
- A file that changes but keeps its size and its modification date is not seen as changed.
- While a drive does not answer, a changed file may go unnoticed, also on another drive. A file
  picked again just then can show its new waveform and length with the old sound: choose the track
  again once the drive answers.
- When OSC is turned on just as an audio device with long buffers stalls, the cues of about one
  buffer can still go out early.
- Linux: while the file dialog shows an error of its own, the progress of an export stands still,
  and a `.cuebo` file opened from the file manager is not opened, until that error is closed.

## [0.4.0] - 2026-12-24

Still early and not yet ready for a show: read *Not yet tried* and *Known limits* in the
notes of 0.1.0 before you rely on it.

### Added

- **Export Cues** can write a timecode for grandMA2: for each track a sequence file and a
  timecode file, imported with `Import … At Sequence` and `Import … At Timecode`. grandMA2
  points an event at a cue by its place in the sequence, so the sequence file holds exactly the
  exported cue numbers. Tried on grandMA2 onPC 3.9.63.11.
- **Import Cues…** also reads a timecode that grandMA2 exported: each `Goto` becomes a cue,
  with the cue number and name grandMA2 wrote. When the number is missing, a sequence that
  grandMA2 exported can give it. Other events are counted and left out.
- **Export Cues** can write a printable cue sheet (HTML): open it in a web browser, then
  print it or save it as PDF. Each track starts on a new page, with time, cue, type, label,
  fade and note.
- With one cue selected, a box under the cue list shows its label and its whole note, and
  the note can take several lines. In the list a note's line breaks read as spaces.
- The CUE TYPE cell of the cue list can be edited: pick another type for the cue, or for
  all the selected cues at once.
- Ctrl+F (Cmd+F on a Mac) searches the cue list: it keeps the cues whose label, note or cue
  number holds the text, whatever the case or the Vietnamese accents.
- **Import Cues…** also reads a timecode that grandMA3 exported (an `.xml` file): each `Goto`
  event of a sequence becomes a cue on the selected track, with its cue number and, when
  grandMA3 wrote one, the cue's name as its label. A `Go+` event with a cue comes in too, and
  the dialog says so; other events are counted and left out. With several tracks in the file,
  choose which one to import. The times are rounded to the frames of the track the cues go to.
- Drag the edge between the waveform and the cue list to make the cue list wider or
  narrower, from 300 to 720 px; Cuebo remembers the width. In a narrow window the cue list
  stays narrower, because the waveform keeps at least 400 px.
- Double-click a `.cuebo` file to open it in Cuebo: the installers declare the file type
  (on Linux with a MIME type of its own, `application/x-cuebo-project`). While Cuebo runs,
  the file opens in the window already open, after asking about unsaved changes. In Show
  Mode, Cuebo asks before the file replaces the show.

### Fixed

- Opening a project again while it is open, or its backup or a **Save As** copy of it, no longer
  leaves its tracks at *Reading audio…* with **Play** off. The same held for a music file put
  back in its place and found again with **Locate File…**. A video changed on disk also shows its
  new length in *Media Line-Up* once the project is opened again.
- A music or video file changed on disk is heard as it is now once its track is loaded again,
  as when the project is opened again. Before, the waveform was the new file's and the sound
  was still the old one's. A track that is playing goes on with what it has.
- The Windows `setup.exe` and its uninstaller have the Cuebo icon.
- Changing the cues or an OSC destination's **Offset (ms)** while playing no longer loses a
  cue. Before, one due in the few milliseconds the change came in was sometimes not sent, and
  one already heard but still waiting for the offset never was when the offset was lowered.
- Pressing on the edge between the waveform and the lower panel gives it the keyboard, so
  the up and down arrow keys then change the height of the waveform, as the guide says.
- In the cue list, pointing at a cell shows all of its text, so a long label, note, OSC
  message or cue type name can be read when its column is too narrow.
- Sending cues to ETC Eos at `localhost` works when the console listens on IPv4 only, as
  ETCnomad does on Windows: Cuebo tries each address the name resolves to.
- A MIDI port that appears after Cuebo starts, such as a loopMIDI port, works once **Refresh**
  lists it. Before, MTC stayed failed until it was turned off and on again, and timecode in
  stayed unopened until its settings changed.
- On Windows the loopMIDI hint shows only while no MIDI port is listed besides the built-in
  Microsoft GS Wavetable Synth (for MTC in: no port at all), not while a port works.
- A MIDI port that goes away while nothing plays, such as a loopMIDI port removed and made
  again, no longer leaves MTC saying *Sending* over a dead port: **Refresh**, or opening the
  Timecode settings, opens the port again, or shows that it failed when the port is gone.
  While MTC sends during playback, neither touches it.
- MTC or Art-Net that fails is told on the bottom bar, not only in the Timecode settings:
  *MTC not sent: see Settings > Timecode*. When both fail, one line names both. One that fails
  on and off stays *Failed* until sending has gone well for 5 seconds.
- A settings file from a newer Cuebo with an Art-Net mode this version does not know turns
  Art-Net off, and keeps its other settings: before, Art-Net broadcast to the whole network,
  which nobody had chosen.
- Red notices no longer run off the bottom bar in a narrow window: they are cut short, and
  pointing at one shows all of its text.
- A cue in the last 4 ms of a track sends its OSC when the next track follows by itself:
  before, it was never sent. Several cues that close before the end of a loop are all sent, and
  before a pause or a seek no longer only the first. Art-Net and MTC likewise send their last
  frame before a next track with another frame rate or start timecode.
- A cue exactly at the end of a track that stops there is no longer sent, and one just before
  the end, a pause or a seek no longer lost, when the audio device reports its time a little
  late or early. Nor is a cue or a timecode frame right at a pause, a seek or the end of a song
  sent when the device reports its last buffers more than 4 ms late. After the device stood
  still for a moment, a seek no longer sends the cues of the time it stood, which nobody heard.
  Nor is a cue exactly at B sent when the A–B loop is turned on or moved just before B.
- An OSC destination with an **Offset (ms)** that sends later gets every cue heard before a
  stop, a pause, the next track, a jump of the A–B loop or a seek, and those heard before you
  ask for another track: before, the ones still waiting for their time were lost. One that sends
  earlier no longer gets a cue exactly at the end of a track or at B of the loop. Changing the
  offset in the middle of a song no longer sends a cue again.
- A cue in the first milliseconds after a jump of the A–B loop, a seek or a play still sends its
  OSC when the computer is held up for a moment there and the next jump or stop is already on
  its way to a device with a long delay: before, it could be lost.
- A cue added or moved inside a playing loop sends its OSC on that pass even when another cue
  stands at or past the end of the loop, and that other cue is no longer sent twice when the
  loop is then turned off.
- Commands to the player always take effect in the order they were given. Before, a Play right
  after a Pause, from OSC for example, could reach the player first: Cuebo then stood still
  while its window showed it playing. The same held for a seek, a loop or a change of track.
- The transport, volume and loop states sent over OSC go out in the order they came about, and
  the last edit of the cues is the one whose OSC messages are sent: before, an older one could
  arrive last and stay.
- Pause, Play or a seek right as the next track begins, while its music is still loading, is no
  longer lost, also when that track waits at its start. Before, the track could play after a
  Pause, stay paused or go back to its start, and the window could stay on the track before.
- Copying cues with an Alt/Option-drag shows only the copies that will be made, and
  says how many cues were not copied, as pasting does.
- A **Save As…** that ends after another project was opened or started now puts the saved file
  on the recent list.
- An entry of **Allowed senders** in `settings.json` that is not an IPv4 address is no longer
  dropped in silence: Settings > OSC shows it and says what each entry must be.
- When a next track begins before its music is prepared, Media 2 and 3 come in with Media 1
  where the track is, not a moment later.
- The LTC of slots 2 and 3 runs on unbroken into the next track, also when that track's music is
  ready only just before the switch, or when what follows it is changed just after. It could
  fall silent for a moment there.
- Chase turned on just as the next track begins stands and plays at the timecode in that next
  track. It could stay at the track's start, or play a few frames off for a moment.
- While chasing, the playhead in the window moves to the timecode when that is moved with the
  track stopped or paused. Before, the window kept the old place until the track played.
- Chase turned off and on again goes back to the timecode even when that has not moved since, and
  so does another track loaded while chasing. Before, the track stayed where it was until the
  timecode moved.
- Moving the playhead while chasing (a click on the timeline, a jump to a cue, an OSC goto) only
  stops the chase, as the guide says. Before, the playhead in the window jumped for a moment, and
  the music could jump there too.
- Changing the LTC channels, the music file, or Media 2 or 3 of a track while chasing keeps the
  chase on, and the track comes back right on the timecode. Before, the chase could turn off, or
  the track came back up to 0.16 s late, for half a second or for the rest of the run. Changed
  just as the chase began to play, it also stayed silent about 0.2 s longer than it had to.
- Selecting another track while Cuebo chases keeps **Chase** on, also with **Go to the start when
  changing tracks** off.
- Chase turned on again right after it was stopped stays on. Before, a stop still on its way to the
  engine could turn it off again while the settings said **Chase**. So could a Play, a Pause or a
  move of the playhead made right before Chase was turned on.
- A move of the playhead made just as the music of the next track, or of Media 2 or 3, is ready no
  longer leaves a short silence at the new place. Nor does moving Media 2 or 3 right after it.
- Changing a track just as the next one begins (its offset, frame rate, pre-roll, LTC channel,
  music or Media 2/3 file) no longer stops the music or goes back to the track before.
- An A–B loop shorter than half a second sends its cues over OSC each round. Before, they went out
  in the first round only.
- A cue already heard and waiting for its OSC destination's offset also goes out, on time, when
  the audio device stalls or another one is chosen, and when the address or interface of a
  destination changes. Before, it was held until the device ran again, or lost.
- While an audio device stands or is slow to begin, the playhead and a video wait for the music.
  Before, the playhead ran on and jumped back at each report, in a chase above all, and a video
  could go back a little when the music began.
- On Windows an OSC command sent to Cuebo is no longer lost when it comes at an unlucky moment.
  Before, one now and then did nothing (6 of 2,000 in a trial), and the *dropped* count did not
  show it. An Art-Net timecode packet could be lost the same way.
- When a stalled audio device plays on, the cues and the timecode of the time it stood still no
  longer go out all at once: each waits until its sound is heard.
- On Windows, sending cues to ETC Eos no longer now and then says that it failed although Eos had
  the cues.

## [0.3.0] - 2026-12-22

Still early and not yet ready for a show: read *Not yet tried* and *Known limits* in the
notes of 0.1.0 before you rely on it.

### Added

- **Save** no longer writes over a project file that another program or computer changed
  since Cuebo opened or last saved it. Cuebo asks first: **Overwrite**, **Save As…** or
  **Cancel**. A save over OSC writes nothing then and shows the message instead.
- Export a timecode XML file for grandMA3, one per track. Record the cues on the desk
  before you import it: an event whose cue is missing loses its link. Tried on grandMA3
  onPC 2.5.1.1.
- Send cues to ETC Eos from the Export dialog, over OSC on TCP 3037: enter the address and
  port, then **Send**. The result and any errors show in the dialog. Not yet tried on a
  real Eos or on Nomad.
- Warnings, for Eos and grandMA3, when a track is 29.97 drop-frame and when two cues on a
  track share a number.

## [0.2.0] - 2026-12-22

Still early and not yet ready for a show: read *Not yet tried* and *Known limits* in the
notes of 0.1.0 before you rely on it.

### Added

- The video window shows the Cuebo logo in its top-right corner, over the picture, sized to
  the window. Turn it off with **Show the Cuebo logo in the corner** in Settings > Video; it
  is on at first.

### Fixed

- The main window no longer shows and then jumps when Cuebo starts: it is placed on the
  screen first and shown after.
- **Export Cues** opens its save and folder dialogs in the project's folder, not in Documents.
- Opening Cuebo a second time no longer starts a second copy, which would share the OSC and
  Art-Net ports and the audio devices with the first: the open window comes to the front
  instead, and is restored if it was minimized, except on Linux with GNOME, where it stays
  minimized. A `.cuebo` file handed to that second start is not opened, since Cuebo does not
  yet open the file it is started with.

## [0.1.0] - 2026-12-21

The first release of Cuebo. It is early and not yet ready for a show: read *Not yet tried*
below before you rely on it.

### Added

- **Projects.** New, open and save `.cuebo` project files, a list of recent projects, a
  prompt before unsaved changes are lost, and an automatic backup, every 5 minutes unless
  you change it. Templates keep the cue types of a project for the next one.
- **Tracks.** Add audio files by dropping them on the window (wav, mp3, flac, m4a, aac,
  ogg), up to 4 hours each. Rename, reorder and colour them, set the frame rate (24, 25,
  29.97 drop-frame, 30), timecode offset and pre-roll of each, and relink a file that
  moved. A track longer than 90 minutes is read once into a cache on disk, with a size
  limit that keeps the caches of the loaded track and the next one, and **Clear cache**.
- **Waveform and transport.** A waveform with a timecode ruler, zoom down to the samples
  themselves, an overview strip, the playhead, a timecode clock and a countdown to the next
  cue. An A–B loop to rehearse a part of a track.
- **Cues.** Cue types with their own colours and keys, which can be soloed, locked or
  hidden; drop cues with the keys 1 to 0 while the music plays; drag, label, number and fade
  them; cut, copy and paste; select with a box; type a cue's time in the cue list; *Go to
  Cue*; *Timeline Breakdown*; cue types shown or hidden per track; **Edit All Tracks…**.
  Follow-on cues go a set time after another cue, or after its fade (the TRIGGER and
  TRIGDELAY columns).
- **Import and export.** Cues from and to CSV or TAB files. Markers for Reaper (CSV), cues
  for ChamSys MagicQ (CSV, for *Import TC Timings*), and an audio file with LTC (24-bit
  WAV: LTC only, or LTC on the left or the right channel with the music in mono on the
  other).
- **Sound.** The music on up to three audio devices: slot 1, and slots 2 and 3, which play
  LTC and, with **Play music**, the music too, in step with slot 1. Each output channel
  plays the left, right or mono music, LTC, or nothing. Level meters for every output
  channel. A device that goes away is opened again by itself when it is plugged back in.
  If the device of slot 1 goes away while playing, its music and any LTC on it are silent,
  and so is the music of slots 2 and 3, which follows slot 1; the playhead, the cues and the
  timecode on the other outputs run on. The bottom bar says so, and says when the LTC on
  that device is silent too. When the device is back, the music comes in again at the
  right place, with no need to press Play. When the system itself opens the device again
  (after a change of its sample rate, say), the music, the playhead and the timecode go on
  from where they are heard, with no jump ahead. If the device goes away in a pre-roll, or
  just before A of an A–B loop, the playhead runs on through the pre-roll, or on to A and
  into the loop. Cuebo remembers the device you chose itself, not only its name in the list,
  and Settings say when a slot plays on an identical device in place of the one chosen.
- **Timecode out.** LTC on any channel of the three slots, MIDI Timecode and Art-Net, all
  locked to the music; MIDI Timecode and Art-Net each with an offset in frames.
- **Timecode in.** Receive LTC from an audio input, MIDI Timecode or Art-Net, and follow it
  or chase it with the music. When the chased timecode runs past the end of the track, the
  music pauses there and waits, whatever the track does at its end. Read the LTC already
  recorded in an audio file, to take its frame rate and offset and to leave that channel out
  of the music.
- **Running a show.** What a track does at its end (stop, play the next, or go to the next
  and wait), the next track read ahead so that the change has no gap, and Show Mode, which
  locks the project against changes during a show.
- **OSC.** An OSC message from each cue, with a default per cue type and up to five
  destinations. Transport, A–B loop, volume, Notes Overlay and save commands over OSC, an
  answer to ping and version, and the state sent back.
- **Video and more media.** Two more slots per track, **Media 2** and **Media 3**, for a
  video or an audio file played with the music; a video window for another screen; the
  Notes Overlay; *Media Line-Up* to line them up by dragging and set the volume of each.
- **The app.** English and Vietnamese; keyboard shortcuts, with the playback and cue keys
  changeable, the same on Windows and Linux (Ctrl, Alt and Ctrl+Shift where macOS has Cmd,
  Option and Cmd+Option), and working on keyboards for scripts other than Latin, such as
  Russian or Greek; undo and redo; the macOS menu bar; the cue list, the menus and Settings
  from the keyboard alone; a log file (**Tools > Open Log Folder**) to attach to a problem
  report.
- **Installers** for Windows x64 (`.exe`, `.msi`), macOS on Apple silicon and Intel
  (`.dmg`) and Linux x64 (`.deb`, `.rpm`), with their checksums in `SHA256SUMS.txt`.

### Fixed

- An Allowed senders list for OSC in with no IPv4 address in it, say a computer name typed
  into settings.json, no longer lets every computer on the network send commands. Cuebo does not
  listen and says why; an empty list still takes every computer, and a list with some
  addresses takes only those.
- A save that finishes after another project was opened, a new one started or the project
  closed no longer gives the project now open the saved file's path. Before, the next Save
  wrote that project over the file of the one saved.
- A settings file that is there but cannot be read, say while another program holds it, is
  no longer written over with the defaults. Cuebo says the settings could not be read and
  leaves the file alone until it starts again.
- A settings file from a newer Cuebo with an output channel kind, a nudge unit or an Art-Net
  mode this version does not know no longer loses the whole section, and with it the output
  device, volume and routing, the shortcuts or the timecode output, at the next save. That
  channel plays nothing, the nudge step counts frames and Art-Net broadcasts; the next save
  writes those in place of the newer value.
- Backups of two projects with the same file name in different folders no longer delete each
  other: a backup's name now has eight letters and digits from where the project file is.
  Backups of such a project named before are left alone (see the user guide's *Backups*).
- When timecode chase stops at the end of a section, the playhead stays on the frame it stops
  at. Before, it could run past that frame and then step back a little. Pause and Seek while
  chasing are sent once (#65).
- When the music device has rendered a switch to the next track but not yet played it, OSC, MTC
  and Art-Net still send the rest of the track before. Before, the end of that track could be
  dropped (#69).
- The start of a track loaded while playing, after no track was loaded, is sent on OSC, MTC
  and Art-Net even if the sender is held up for a few milliseconds when the track begins: an
  OSC cue there is no longer lost. Before, only a track loaded after another one had that
  margin (#82).
- When the next track is replaced or cleared just as the switch to it has been rendered, OSC,
  MTC and Art-Net still send the rest of the track that is playing and that next track. Before,
  that part could be dropped (#83).
- LTC on slot 2 goes on into the next track when that next track is cleared or replaced just
  as the music device has already moved on to it, even if the engine is busy for a moment
  then. Before, slot 2 fell silent from the start of that track until the engine caught up
  (#84).
- OSC, MTC and Art-Net no longer miss the switch to the next track when that track is shorter
  than what the music device has rendered ahead, or when the track changes several times in a
  row before the first switch is heard. Loading another track at that moment is no longer taken
  for a switch, and when the music device is lost and Cuebo goes on with a silent clock, no
  false switch is reported. Before, a switch could be missed, or one reported that did not
  happen (#86).
- When the music device is lost just before the end of a track and the music of the next track
  is ready before Cuebo catches up, the next track goes on from where it is playing instead of
  starting over. A next track set to Advance still stops at its start. Before, the next track
  started again from the beginning (#87).
- When the music device is lost while playing and the silent clock cannot start, Cuebo stops
  at Paused where the music should have been heard, and drops a Play that was waiting. The
  device's error is still shown. Before, it stayed in Playing until the operator stopped it.
- LTC on slot 2 goes on into a next track whose music was still loading when it was set, even
  if the engine is busy for a moment at the switch. Once its music is ready the next track is
  sent again under a new number; slot 2 kept the first one, and fell silent from the start of
  that track until the engine caught up (#88).
- LTC in at 29.97 fps non-drop or at 23.976 fps is read as 30 and 24 fps, as MTC in already
  was. Before, Cuebo showed *No signal* and gave no reason.
- When an LTC sender changes rate, say from 25 to 30 fps, Cuebo measures the rate again.
  Frames more than 2 % off the rate it follows are dropped until the new rate is measured,
  about one second. Before, frames were read at the old rate for about a second.

### Documentation

- The README says how to install, check, open, update and uninstall Cuebo on Windows, macOS
  and Linux, each in its own section: what each system needs, the packages a Linux system
  needs, X11 and Wayland, what to do when it goes wrong, and where Cuebo keeps its files. It
  says how to report a problem, and points testers to the hardware checklist. The user guide's
  *Install* links to those sections and says which ports to open in a Linux firewall; its
  table of folders gives the data folder too.
- The development guide gives the setup for Linux, Windows and macOS each. The architecture
  notes cover the decode thread's priority on Windows, the late margin for cues after a track
  switch, and what is left for after 0.1.0.

### Security

- On Windows, opening a project never makes the computer log in to a network share named
  inside the project file, unless the project file itself is on that share.
- The app window loads only its own bundled files, and each window may call only the
  commands it needs.
- The video server answers only on 127.0.0.1, only to requests that carry the token made at
  that start, and only for the files of the open project.

### Not yet tried

Cuebo has not yet been tried on real Windows, Mac or Linux machines, nor with real show
equipment. The sound on several devices, running on while slot 1 is lost, the timecode out
and in, Show Mode, the video and the cache of long tracks are done in the code and covered
by automated tests, but not yet measured on real hardware. The ChamSys MagicQ export was
measured on MagicQ 1.9.8.3; neither the Reaper export nor OSC has been tried with REAPER,
QLab or a console. Try Cuebo on your own setup before a show. Report what you find, with
`cuebo.log` attached, on the project's [Issues](https://github.com/nautiam/cuebo/issues)
page.

### Known limits

- The installers are not signed: Windows and macOS warn the first time Cuebo is opened (see
  *Try it* in the README).
- No ASIO on Windows: Cuebo plays through WASAPI.
- A WAV file larger than 4 GB (RF64) cannot be read yet: use FLAC instead.
- With two identical USB interfaces, while slot 1 plays on the other one in place of its
  own, a slot 2 or 3 set to slot 1's interface stays there when its own interface comes back
  on another port under a new identity: its LTC plays on the interface slot 1 is using, and
  its own interface is left unused. Choose the slot's interface again under **Slot n device**.
- On Linux, two identical interfaces can swap names after the computer restarts, since the
  name follows the order in which the system finds them. Cuebo then goes by the name and
  takes the other one. Choose the right interface again in Settings.
- Opening Cuebo a second time starts a second copy instead of bringing the open window to
  the front. The two then share the OSC and Art-Net ports and the audio devices, and one of
  them may fail to listen or to play: run one copy at a time.

Everything that changed while Cuebo was built, before this release, is listed at the end of
the [changelog](https://github.com/nautiam/cuebo/blob/main/CHANGELOG.md), under *Before 0.1.0
(development history)*.

## Before 0.1.0 (development history)

What changed while Cuebo was built, before its first release: new parts, and fixes to parts
that were never released. It is kept for reference; a new user does not need it.

### Added

**The keyboard and screen readers** (2026-12-18)

- The cue list, the menus and the sections of Settings can be used from the keyboard alone:
  the cue list is one Tab stop whose cells the arrows, Home and End walk, with Enter or F2 to
  edit; a menu goes round with ↑ and ↓ and gives the keyboard back to its button on Escape.
  A screen reader names the track the arrows reach in the track list, and the page's
  language follows the language of the interface.

**A log file** (2026-12-18)

- Cuebo writes what goes wrong, and where it stopped if it closed by itself (a panic, with
  its backtrace), to `cuebo.log` in its log folder:
  `%LOCALAPPDATA%\io.github.nautiam.cuebo\logs\` on Windows,
  `~/Library/Logs/io.github.nautiam.cuebo/` on macOS and
  `~/.local/share/io.github.nautiam.cuebo/logs/` on Linux. Each line starts with the time in
  UTC, to the millisecond.
- Past 1 MB the file becomes `cuebo.1.log` and a new one starts; three old files are kept, so
  the folder holds about 5 MB at most. A file another program keeps from moving starts again
  from the top past 2 MB.
- **Tools > Open Log Folder**, also in the Tools menu of the macOS menu bar, shows the folder.
- Each session starts with one line, `Cuebo <version> on <system> <architecture>`: no account
  and no machine name. The device lines of an audio device that goes or comes back are written
  there too, on Windows as well.
- Errors of the interface go to the log too, one line each (`Cuebo page error: …`), from the
  main window only. Folders are left out of them, and the home folder and the account name are
  written `~`; at most 20 such lines are written a minute, and the ones left out are counted.
- Cuebo never sends the log anywhere itself. It can name the files and folders you used, so
  read it before you attach it to a report.

**An audio device that goes away and comes back** (2026-12-18)

- When the device of slot 1 goes away while playing or chasing, the playhead runs on by the
  computer's clock, with the timecode (LTC on the other slots, MTC, Art-Net), the cues and
  OSC; only the music and any LTC on that device are silent, and the bottom bar says *Audio
  device disconnected: music is silent, timecode runs on*. A device that stops answering
  counts as gone after 2 seconds. Plugged in again, the device is opened by itself and the
  music comes back at the place the playhead has reached, with a fade-in of 5 ms.
- Gone while stopped, the bar says *Audio device disconnected: press Play once it is back*;
  under **Output device**, slot 1 says *Not connected · waiting for name*. Plugged in again,
  the device is opened where the playhead stands. Before, Play had to be pressed to open the
  device again.
- Every slot is opened again by itself when its device is back, with no button to press.
  Cuebo looks once a second, on a thread of its own, only while a device is missing, by
  name: the exact name first, then the name without its suffix when only one device has it
  and no other slot uses or waits for it. A device that is listed but will not open is
  tried once a second (*Could not open the device · Cuebo tries again every second*).
- The LTC input of timecode in is opened again by itself too, on the same channel, when its
  named device is back, also under another label (*USB Audio #2* back as *USB Audio*); one
  that will not open is tried once a second. **System default** as the input is not looked
  for.
- With **System default**, a change of the system's default device (headphones, an HDMI
  screen), or a new sample rate on the device in use, opens the device again at once; while
  playing, the playhead runs on and the music comes back on the device opened.
- Started with the saved device not plugged in, slot 1 says it is not connected, Play runs
  by the silent clock, and the device is opened as soon as it is plugged in, also while
  playing, with the music coming in where the playhead is. Started with no device at all on
  **System default**, slot 1 says *No audio device · Cuebo opens one when it is plugged in*.
  A lost device never changes the settings, and there is no message when it is back.
- Each time a slot's device goes, will not open or is back, Cuebo writes one line to its
  standard error, such as `Cuebo: audio device X is not connected`, `… would not open`,
  `… is back` or `Cuebo: there is no audio output device`, with `(LTC slot N)` for slots 2
  and 3; a state that does not change is not written again.

**Music on slots 2 and 3** (2026-12-18)

- Slots 2 and 3 in Settings > Audio Output have a **Play music** switch, off at first. Off, a
  channel is Mute or LTC, as before; on, it takes any of the five sources and shows again
  what was saved for the device (Mute where nothing was), and the slot plays a copy of what
  slot 1 plays (OUT volume, fades, the A–B loop, Media 2
  and 3), resampled by a few hundred ppm to follow slot 1's clock. Slot 1 is not changed, bit
  for bit, and the LTC of slots 2 and 3 still moves by whole samples.
- **Slot N LTC delay (ms)** is now **Slot N delay (ms)**, still −250 to 250 ms, and moves
  both the music and the LTC of its slot.
- When a slot with music is slower than slot 1, every output waits a little longer (at most
  500 ms, shown in Audio Output), so that LTC, MTC, Art-Net, OSC and the video stay together.
  That delay changes only while nothing sounds, never while playing, and every transport
  command is heard that much later.
- A slot that cannot keep up while playing fades its music out, keeps its LTC, says so, and
  stays silent until the next stop; then the delay rises and its music comes back at the next
  Play. Music turned on while playing comes in about a second later if there is room. Slot 1
  goes on.

**The Cuebo mark** (2026-12-18)

- A new look: a dark palette with one orange-red accent (#F04E23), Be Vietnam Pro for text
  and JetBrains Mono for timecode, both bundled with the app, and a new app icon made from
  the HM block, with sharper versions for 16, 24 and 32 px. **Tools > About Cuebo** shows the
  mark, the version and the licence.
- The mark of Cuebo, the HM block, at the top of the README, in a dark and a light version,
  with the mark files and their rules of use in `assets/brand/`. A `NOTICE` file says that
  the code is GPL-3.0-or-later and that the fonts are under the SIL Open Font License 1.1.

**The samples themselves at a deep zoom** (2026-12-18)

- Zoomed in far, the waveform shows the samples read from the file instead of steps of 256
  samples: a line through each sample at the deepest zoom, the lowest and highest sample of
  each pixel just above it. They are read once the view stays still for 80 ms, at most
  2^20 frames at a time, and drawn only if they match the waveform already read; until then,
  or when they do not match, the waveform looks as before.

**Long tracks** (2026-12-17)

- A track can be up to 4 hours long; a longer one is refused. A track longer than 90 minutes
  is read once into a cache on disk (*Preparing music… 42%*, **Play** greyed out until it is
  ready), and plays from there with little memory. It is read again only when its file, its
  LTC channels or the device's sample rate changes, or when a reading was cut short. A long
  next track is read while this one plays, with *Next track: preparing music… 42%* on the
  bar; if it is not ready at the change, Cuebo waits until it is, then plays, and **Pause**
  cancels the wait. A next track left half read goes on in the background, one at a time,
  and picks up where it was when it is loaded again.
- **Settings > Audio Output > Long tracks**: **Cache limit (GB)**, 20 at first, from 1 to
  1024, applied at once; the files used least recently go first, never those of the loaded
  track and the next one. **Clear cache** empties the rest.
- When the disk cannot keep up, or a part of the cache cannot be read, the music is silent
  for a moment while the timecode runs on, and the bottom bar says *Music dropped out: the
  disk could not keep up* until 5 seconds after the last dropout. A cache that cannot be read
  three times in a row gives a notice that goes by itself once the cache reads again.
- The bottom bar names each cache problem and what to do, for example *Not enough disk space
  for this track's cache: free some space or clear the cache*, *Cannot read this track's
  cache: clear the cache and load the track again* or *This track is longer than 4 hours:
  Cuebo cannot play it*; pointing at it gives the engine's reason. Any other problem still
  says *Cannot play this track's audio file*. **Clear cache** says what it removed and what
  it kept for the loaded and next tracks, or what is still in the cache when some files
  could not be removed.
- *Some old music caches could not be removed: the cache may be over its limit* says that
  files of the cache are held by another program or forbidden, or that the cache folder could
  not be read; the music still plays, and **Clear cache** tries again.
- A WAV file larger than 4 GB (RF64) cannot be read yet: use FLAC.
- A file that does not give its length (some MP3, FLAC, Ogg or AAC files) plays from memory
  only, up to 90 minutes; a longer one is refused with *This file does not give its length
  and is longer than 90 minutes: save it again as FLAC*.

**OSC volume, label, system, save and status** (2026-12-17)

- New commands: `/cuebo/volume/set` and `/cuebo/volume/adjust` (0 to 255, even in dB: 0 is
  off, 255 is 0 dB; the setting is written half a second after the last message),
  `/cuebo/label/show` and `/cuebo/label/hide` (the Notes Overlay), `/cuebo/project/save`
  (only a project that has a file and is not being written), and `/cuebo/system/ping` and
  `/cuebo/system/version`, answered with `/cuebo/system/pong` and the version, straight to the
  source address and port of the question, one answer for each packet; a `version` with an
  argument gets none. Show Mode and a chase let them through.
- A save that `/cuebo/project/save` cannot do says *Not saved over OSC: the project has no
  file yet* or *Not saved over OSC: a save is under way*; a volume set by OSC can have a
  decimal, shown on the bar as `-29.9 dB`.
- **Send the A–B loop state** in Settings > OSC is now **Send status**. Ticked, it also sends
  `/cuebo/transport/state`, `/cuebo/volume/state` (0 to 255) and `/cuebo/chase/state` when
  they change, at most once in 100 ms for each. Whoever ticked the box for the A–B loop now
  gets these three messages too.

**Ticks in the macOS Tools menu** (2026-12-17)

- **Tools › Enable Note Overlay** and **Tools › Media Line-Up** in the macOS menu bar have a
  tick while each is on, as in the Tools button's menu, however it was turned on or off.

**The A–B loop's state over OSC** (2026-12-17)

- **Send the A–B loop state**, in Settings > OSC and off at first, sends
  `/cuebo/abloop/state` to every destination: on (`1`) or off (`0`), then A and B in seconds
  from the start of the music. With no track loaded it is `0 0.0 0.0`.
- It goes when the loop of the loaded track changes, at most once in each 100 ms while an edge
  is dragged and always with the last value; and once more when Send OSC or the box is turned
  on, when a destination is added or moved, and when Mute OSC is turned off. Mute OSC stops it;
  it counts in each destination's sent and missed.

**macOS menu keys follow Settings** (2026-12-17)

- **Tools › Media Line-Up** and **Window › Video Window** in the macOS menu show the key they
  have in Settings > Shortcuts, and change with it at once. A key taken away leaves the item
  with none, and the menu no longer takes that key. A punctuation key (such as `,`), Space or
  a key past F12 is not shown on the item.

**More items in the macOS menu** (2026-12-17)

- A **File** menu has **Import Cues…** (Cmd+Shift+I), **Export Cues…** (Cmd+Shift+E),
  **Save Template…** and **Load Template…**; **Tools** has **Enable Note Overlay** and
  **Media Line-Up**; **Window** has **Video Window**. Each does what the same item of the
  page's menus does. None has a tick.
- Like the Track menu, the items can always be chosen but do nothing while a dialog is open;
  Import Cues… and Load Template… also do nothing in Show Mode.

**Sound in Media 2 and Media 3** (2026-12-17)

- The two extra slots of a track, now **Media 2** and **Media 3** (before: Video 1 and
  Video 2), take an audio file (wav, mp3, flac, m4a, aac, ogg) or a video. Their sound plays
  with the music, sample for sample, moved by the slot's offset, and goes where the channels
  send Track Audio. The sound of an mp4, m4v or mov is read when it is AAC-LC (mono, stereo)
  or PCM; otherwise the video plays without sound and the slot says *This file has no audio
  Cuebo can play*. The main slot is still required.
- A slot whose sound cannot be played says why, and the track plays without it: no sound
  Cuebo can play, a file that cannot be opened, damaged sound, a full cache disk, or a
  reading that could not start, each with its own line (*Can't open this file. It may have
  been moved or deleted.*, *Not enough disk space to prepare this file.* and so on). A slot
  that comes in while playing fades in over 5 ms; a seek far into the track waits for the
  slots too, at most 250 ms in all; the volume and **Mute** of a slot apply to its own track
  only.
- A volume slider for each slot, from −∞ (−60 dB) to 0 dB, and **Mute** for Media 2 and
  Media 3. The music's slider (*Volume of the main file*) is in the track dialog only; Media 2
  and Media 3 have theirs (*Volume of Media 2*) and **Mute** in the track dialog, and a slider
  and **M** (*Mute Media 2*) on their lanes in Media Line-Up, one undo step for each change.
  Show Mode locks them. There is no limiter.
- Media 2 and Media 3 start loading once the music is in and never hold up Play: a slot
  still preparing (*Preparing… n%*) is silent, then comes in at the right place. A change of
  volume or **Mute** while playing ramps over 10 ms; a new offset fades the slot out and back
  in at its new place; none of them loads the track again. The level meters of slot 1 include
  Media 2 and Media 3.
- Media Line-Up draws the waveform of a slot with sound.
- Project file version 8: `gainDb` and `muted` on every media reference. A video in Media 2 or
  Media 3 of an older project opens muted, so the show sounds as before.
- An m4a in the main slot now skips the encoder's priming samples, as its edit list (`elst`)
  says: its sound and waveform come about 21 ms earlier than before.

**Edit All Tracks and the Track menu on macOS** (2026-12-17)

- **⋯ › Edit All Tracks…** in the project menu opens the track dialog on the first track, to
  go through them all with **Next Track**. It has no key, and is off with no track and in
  Show Mode.
- On macOS a **Track** menu has **Edit All Tracks…**, **Cue Type Visibility Per Track**,
  **Reset Type Visibility to Used Types** and **Copy Type Visibility to All Tracks**. Its items
  have no tick; they do nothing while there is no track, while Show Mode is on, or while a
  dialog is open.

**Cue types shown or hidden per track** (2026-12-17)

- Each track can show or hide cue types of its own. A new project works per track; a project
  saved before opens as it was, with one choice for the whole project. **Cue Type Visibility
  Per Track** in the cue type menu switches between the two, keeping what shows on each track.
- **Reset Type Visibility to Used Types** sets the list again: each track shows the types it
  has cues of and hides the others (for the whole project: the types some track uses show,
  the others are hidden), as one undo step.
- **Copy Type Visibility to All Tracks**, under it in the same menu, makes every track hide
  and show what the selected track does, as one undo step. It is off for the whole project
  and with no track selected, has no key, and is in the macOS **Track** menu too.
- The number keys 1 to 0, the cue list, paste and import follow the types shown on the
  selected (or target) track, and a cue of a type hidden on its track sends no OSC. When the
  export dialog opens, a type is ticked when it shows on at least one of the ticked tracks.
- Project file version 7: `cueTypeVisibility` and each track's `hiddenCueTypes`. Older files
  still open; an older Cuebo refuses a version 7 file.
- Show Mode locks the three menu items.

**Media Line-Up** (2026-12-17)

- **Tools > Media Line-Up**, or Ctrl+L (Cmd+L on a Mac), shows a lane under the waveform for
  each video slot of the selected track, with a bar from where the video starts to where it
  ends. Drag a bar to change the slot's offset: on a frame of the track, or by the millisecond
  with Shift, from −3600 to 3600 seconds. The project changes once, on release, as one undo
  step; Escape gives the drag up. A video whose length is not known has a faint bar to the end
  of the track. Show Mode locks the drag but not the lanes.
- The key can be changed in Settings > Shortcuts; it takes Ctrl or Cmd with a letter.
- There is no balance of the sound between the slots yet.

**Level meters** (2026-12-17)

- **Level meters** show the peak of every output channel of a device slot, as it goes out
  after the routing, the volume, Mute, Mono and the LTC level: a thin one for slot 1 on the
  bottom bar, and one with the channel names for each slot switched on in Settings > Audio
  Output. The scale runs from -60 to 0 dBFS with marks at -18, -6 and 0; the peak mark holds
  for 1.5 s, and the bar and the mark fall 20 dB a second.
- A red light shows that a channel reached 0 dBFS, and stays on until it is clicked.
- With no device open the meter is dimmed and says *No device*; slot 1 still moves on the
  silent clock, so the routing can be checked before the device is plugged in.
- The meters are read about 30 times a second, and only while one is on screen.

**A–B loop and quicker cue editing** (2026-12-17)

- **A–B loop**, to rehearse a part of a track: `[` sets A and `]` sets B at the playhead, on a
  frame boundary; `\` or a new button on the bottom bar turns the loop on and off. On the
  ruler the loop is a band whose edges can be dragged. The music jumps from B back to A on
  the sample, and LTC, MIDI Timecode and Art-Net jump with it; the OSC of the cues in the loop
  goes again each time. A loop is at least one frame, stays inside the track, and swaps A and
  B when B comes first. Each track has its own, for the session only: it is not saved.
- Show Mode turns every loop off and locks it; a chase turns it off too, and it stays off
  afterwards.
- OSC: `/cuebo/abloop` turns the loop of the loaded track on or off (no argument), or sets it
  (`0` or `1`); `/cuebo/abloop/set a b` sets A and B in seconds and turns it on. Show Mode and
  a chase ignore them.
- **Go to End** has a key, `.`. It, and the three loop keys, can be changed in Settings >
  Shortcuts.
- **TIME** in the cue list can be typed, as the list shows it, with the track's offset. The cue
  moves there with its follow-on cues, as one undo step. A time before the start or after the
  end of the track, or one that would carry a follow-on cue past the end, is refused with the
  reason. A follow-on cue's own TIME cannot be typed.
- **Select cues with a box**: drag across the empty waveform, or across the empty lanes of the
  Timeline Breakdown; Shift adds to the selection, Escape drops the box. Dragging along the
  ruler scrubs the playhead. A Shift-click on the empty waveform moves the playhead and keeps
  the selection.
- Dragging a pin, Alt+arrow and `S` stop where a follow-on cue would pass the end of the track.

**Video** (2026-12-17)

- **Settings > Video**: the **Notes Overlay** (on or off, text size 12 to 200 px, shrink to
  fit, top, middle or bottom, the colour of the cue type, black or white, the cue number
  before the note, the background colour and its opacity) and what the video window shows
  (the timecode, the countdown). Show Mode locks the section.
- **Tools > Enable Note Overlay**, the wrench button next to the project menu, turns the
  overlay on and off, also in Show Mode.
- **Video 1** and **Video 2** in the track dialog: a video file (mp4, m4v, webm, mov), an offset
  in seconds from −3600 to 3600, and **Show**. A missing video gets the warning of the track list
  and **Locate Video 1…** or **Locate Video 2…**, which keeps the offset and **Show**.
- The area below the waveform shows the selected track's video, muted, following the music,
  with the next cue as a strip under it and the Notes Overlay over it. A file that cannot be
  played says *Cannot play this video* with its name; the music goes on.
- The **video window**, for another screen: **Window > Video Window** (a new button at the top
  of the track list), a button in the video area, or a key set for **Open or close the video
  window** (none at first). It opens where it was last, or in the middle of a screen that is
  still there; F or a double-click fills the screen, Esc leaves it. Under the picture, the
  timecode and the countdown to the next cue; over it, the Notes Overlay. It cannot change the
  project, and Show Mode leaves opening, closing and full screen alone.
- The video plays from a small server of the app on 127.0.0.1, with a token made at each
  start; only the files of the open project are served.
- The engine tells the page when a position is heard at the output (`heardAtMs`), so the
  video makes up for the delay of the output and of the message.
- Stopped at the start, a video with a negative offset shows the frame the music will start on;
  with a positive offset the picture stays black until the video starts. A video still seeking
  or without a picture is not asked to seek again, and seeks are at least 100 ms apart, so a
  file slow to load is not asked over and over.
- The video window takes at most 20,000 cues, 256 cue types and 4096 bytes per text; a track
  with more is cut short with a message. A window that could not be updated is tried again within
  a second, and one that could not be opened or closed says so. Full screen left with the
  system's own button or keys is noticed, and the window opens in full screen again if it was
  closed that way.
- The video server closes a connection whose request head has not arrived whole within
  15 seconds.
- Done in the code; not tried on real hardware.

**Three audio device slots** (2026-12-17)

- Done in the code; not tried on real hardware. In **Settings > Audio Output**, slot 1 plays
  the music and keeps the clock. Slots 2 and 3 play LTC only, each on a device of its own
  with its own channels (**Mute** or **LTC**) and an **LTC delay** from -250 to 250 ms. They
  aim to stay within 1 ms of the music. In a simulation of 30 minutes with clocks up to
  200 ppm apart, 99 % of the frame edges were within 0.33 ms; with 5 ms of jitter in the
  times the system reports, within 1.3 ms. Two slots cannot share a device.
- A slot says *Connected*, *Not connected · last seen with N channels* or *Same device as
  slot 1*. When the device of slot 2 or 3 is lost, the music goes on, the bottom bar says
  *LTC device disconnected*, and the slot opens again when the device returns. In Show Mode,
  changing these slots asks first.
- The user guide has a new section, *Three device slots*, with how to measure the delay. The
  Aggregate Device way stays as another way. Music on slots 2 and 3 is for a later plan.

**OSC** (2026-12-17)

- **OSC** and **COMMAND**, two columns of the cue list, off at first: Settings > Cues turns
  them on. A cell is edited in place. OSC holds one message, such as `[QLab] /cue/12/go` or
  `/light 1 0.5 "two words"`; a message that does not read has a red edge and says where and
  why. COMMAND is free text for the receiving console, and Cuebo does not run it.
- Names in braces in a message are replaced by the cue's own: `{CueID}`, `{CueType}`,
  `{CueLabel}`, `{Command}`, `{Note}`, `{PositionSeconds}`, `{PositionHHMMSSFF}`, `{Fade}` and
  `{OutFade}`. A text from a cue always stays one argument, whatever quotes it holds.
- **Default OSC** for each cue type, in the Cue Types dialog: sent by the cues of the type that
  have no message of their own.
- **Settings > OSC**: **Send OSC** (off at first) and up to five destinations, each with a
  name, an IPv4 address, a port, a network interface and an **Offset (ms)**; **Listen for
  commands** (off at first) with the interface (this computer only at first), the port (8000)
  and **Allowed senders**. A destination cannot be the address Cuebo listens on. Each part shows
  its state and its counts.
- **Mute OSC** on the bottom bar, next to Mute LTC; it works in Show Mode. Show Mode locks the
  two cells, the destinations, the interface, the port and the switches.
- Commands over OSC: play, pause, stop, play or pause, go to a time, the next and previous cue,
  go to a cue by its number or its label, select a track by its number or its name, the next and
  previous track, and stop chasing, all under `/cuebo/`. None of them changes the project.
- Opening a project that holds OSC messages, with **Send OSC** on, says where they would go.
  The destinations are in the settings of the computer, never in the project file.
- The CSV file of the cues has two more columns, OSC and COMMAND, and the import takes them.

**Timecode in and Chase** (2026-12-17)

- Cuebo can listen to timecode from another machine, one source at a time: LTC from an audio
  input (a device and a channel; it need not be the output device), MIDI Timecode from a MIDI
  port (on macOS and Linux also a virtual port, *Cuebo In*), or Art-Net timecode from a network
  interface and an optional stream. It never switches to another source by itself.
- **Follow** is the mode at first. Cuebo's own transport does not change: the timeline draws a
  second needle at the incoming position and the clock shows the incoming timecode on a line
  of its own. Nothing plays and nothing is sent because of it.
- **Chase** plays, jumps and pauses to match the incoming timecode, on the selected track,
  with the track's offset taken off. Cuebo does not change the speed of the music: when it is
  more than 2 frames from the incoming position for half a second it jumps to it, and when the
  incoming timecode jumps and stays there it follows at once. Choosing a source never starts
  Chase by itself.
- **Freewheel:** when the signal stops without warning, Cuebo goes on at the last speed for a
  few frames (10 at first, 0 to 250 in the settings) and then stops where it got to. A source
  that stops on purpose (a MIDI Timecode full-frame message, or timecode that stands still for
  2 frames) stops Cuebo at once.
- Play, Pause or a seek while Chase is on takes Cuebo back to Follow, in the settings too,
  and leaves the transport as it was: playing music plays on from Cuebo's own clock, and
  the next Play or Pause works as usual. Show Mode locks the source and the mode, but **Stop chasing** still
  works.
- The group in the settings says what is wrong: *Incoming rate (25) differs from this track
  (30)* when the frame rates differ (Cuebo does not change the track's rate), *Incoming
  timecode belongs to track …* when it comes from another track, and *Port 6454 is in use*
  when another program holds the Art-Net port. A device or MIDI port that cannot be opened is
  reported the same way.
- The LTC, MIDI Timecode and Art-Net that Cuebo sends are still made from its own position, so
  Cuebo can bridge one kind of timecode to another. Art-Net that Cuebo sent itself is ignored
  when it comes back in.
- **Settings > Timecode** has the **Timecode in** group (source, mode, offset, freewheel and
  what the engine hears), and the bottom bar says **Chasing** while Cuebo chases. Not yet
  tried with real equipment.

**LTC in an audio file** (2026-12-17)

- Adding audio files, by dropping them on the window or with **New Track**, now asks one
  question for the whole set: *Does this media have LTC recorded in it?* **No LTC** is the
  default; it has the focus, and Enter and Escape choose it. **Has LTC** adds the tracks as
  one undo step and opens the **Timecode in the file** dialog on exactly those tracks. Files
  dropped while the question is open join it, sorted by name.
- The dialog reads each file whole and has a row for each track, with the channel that holds
  LTC, the timecode at the start of the file (the offset Cuebo suggests) and the frame rate measured. A row is
  ticked at first only when one channel has LTC, at a frame rate Cuebo offers, in one steady
  run. **Take the LTC channel out of the music and the waveform** is ticked at first: the
  channel is then neither played, drawn, nor written into an exported audio file. **Apply**
  sets the frame rate, the offset and the channel of every ticked row as one undo step. Cues
  keep their place in the music; their timecodes follow the new offset. Undo puts it all back.
- The dialog warns when the timecode jumps, when the LTC drops out and comes back in place,
  when its frames are more than half a millisecond off Cuebo's frame edges, when the frame
  rate is not one Cuebo offers (23.976, or 29.97 without drop-frame; then only the channel
  is set aside) and when every channel is LTC, so that the music will be silent.
- When you answered **No LTC** and Cuebo still hears LTC in the first 30 seconds, the track's
  details say *Channel n has LTC: …* with a **Use this timecode…** button. The line is not
  shown in Show Mode.
- The track dialog has an *LTC in the file* row (*None*, or *Channel n*), a **Read LTC…**
  button that opens the same dialog, and **Use this channel as music again**.
- Cuebo does not play the LTC that is in a file. The LTC, MIDI Timecode and Art-Net it sends
  are made from the track's offset, as before.
- Project file format 4: each track has `ltcChannels`, the channels that hold LTC, counted
  from 0 (empty at first). Version 1, 2 and 3 files still open and are saved as version 4;
  an older Cuebo refuses a version 4 file.

**ChamSys MagicQ** (2026-12-17)

- ChamSys MagicQ (CSV): a format in the Export Cues dialog that writes each cue as a line of
  the timing file MagicQ imports (Cue Stack › View TC › Import TC Timings › Make Cues): the
  timecode with the track's offset added, a name of up to 15 bytes, and a comment with the full
  name and the note. The layout comes from measurements on MagicQ 1.9.8.3; timecode from a
  live source has not yet been tried.

**Reaper markers** (2026-12-17)

- Reaper markers (CSV): a format in the Export Cues dialog that writes each cue as a marker
  for REAPER's Region/Marker Manager, timed from the start of the music on its track. The
  file layout is worked out from REAPER's User Guide and has not yet been tried on REAPER.

**Follow-on cues** (2026-12-17)

- Follow-on cues (TRIGGER/TRIGDELAY): a cue can follow the cue before it of the same type,
  *F/O With* (a delay after it) or *F/O After* (after its fade, plus a delay), and stays
  with it when that cue moves. Settings > Cues turns the two columns on; the timeline
  draws a line from each follower to the cue it follows.
- Project file format 3: each cue has a `trigger` (`null` or a kind and a delay in seconds).
  Version 1 and 2 files still open and are saved as version 3; an older Cuebo refuses a
  version 3 file.

**Export Audio File** (2026-12-17)

- *Export Audio File* in the **⋯** menu above the track list: writes the selected track as a
  24-bit WAV at the sample rate of its audio file, with LTC only, LTC on the left and the
  music mixed to mono on the right, or the other way round. The file starts at the start of
  the track's pre-roll; the LTC level is the one in Settings > Timecode. A box shows the
  progress and has Cancel, which leaves no file. It works in Show Mode and while playing.

**Running a show** (2026-12-16)

- What happens at the end of a track, with three choices: **Stop** (as before), **Play the
  next track**, and **Go to the next track and wait** (it is selected, stopped at the
  start of its pre-roll, and Play starts it). The choice is made for all tracks in
  Settings > Tracks and can be overridden for one track in its dialog (*As in Settings*
  leaves it to the setting). The next track is the one below in the list; the last track,
  or a next track with no audio to play, has none.
- A change of track without a gap: while a track plays, Cuebo decodes the next one ahead,
  and the change happens on the very next sample. The timecode jumps to the next track's
  offset (its pre-roll still runs), LTC starts again on a frame edge, MIDI Timecode sends a
  full-frame message and Art-Net follows. The track list selects the new track. Only two
  tracks are held in memory, the one playing and the next. If the next track has not been
  decoded yet when the track ends, Cuebo still changes and starts it as soon as it is ready.
- Show Mode: a lock for a running show, off at every start and never saved. Nothing in the
  project can change while it is on: cues, tracks, cue types, undo and redo, import, dropped
  files. Playing, pausing, moving the playhead, going to a cue, changing track, saving and
  opening Settings still work. Turning it off, or quitting, while the music plays asks
  first. The lock button is on the bottom bar, and *Turn Show Mode on or off* in
  Settings > Shortcuts can be given a key (it has none at first).
- The project file is now version 2: each track has an `endOfTrack` field. Version 1 files
  still open, and are saved as version 2. A version 2 file does not open in an older Cuebo,
  which says it was made by a newer version.
- A *Release* workflow: pushing a tag such as `v0.1.0` builds the installers on Windows,
  macOS (both kinds) and Linux and creates a draft release with a checksum file. Nothing is
  published until the project owner does it; see `docs/releasing.md`.

**The app** (2026-12-15)

- Start screen with *New Project*, *Open…* and a list of up to ten recent projects.
- Project files with the `.cuebo` extension. Saving writes a new file and then swaps it
  in, so a save that fails leaves the old file as it was.
- A prompt (*Save*, *Don't Save*, *Cancel*) before unsaved changes are lost: on closing
  the window, starting or opening another project, and closing the project.
- Tracks: add by dropping audio files on the window (one track per file, in file-name
  order) or with *New Track*; rename, reorder by dragging, colour, delete.
- Per track: frame rate (24, 25, 29.97 drop-frame, 30), timecode offset and pre-roll.
  Changing the frame rate keeps the offset's timecode and keeps cues at the same moment
  in the music.
- Audio files read: wav (PCM), mp3, flac, m4a (AAC), aac, ogg (Vorbis). A file is
  recognised by its content, not its extension.
- Media is stored as a path relative to the project file and as an absolute path, so a
  project folder moved with its audio still opens. A track whose file is not found says
  so and offers *Locate File…*.
- Waveform with a timecode ruler (drop-frame aware, wraps at 24 hours), zoom around the
  pointer, an overview strip, and a shaded pre-roll.
- Playhead, timecode clock, transport bar (go to start, play or pause, return to start
  on stop, position slider with elapsed and remaining time).
- Keyboard shortcuts for transport, moving the playhead, tracks and project commands.
- Undo and redo for every change to the project.
- Settings: default frame rate and pre-roll for new tracks, and language (same as the
  system, English, Tiếng Việt).
- Installers from CI for Windows (x64), macOS (Apple silicon and Intel) and Linux
  (`.deb`, `.rpm`). They are not signed.

**Cues** (2026-12-16)

- Cue type bar above the waveform: one key per shown type, coloured, with its drop key
  (1 to 9, 0) on the first ten. Click a type to drop a cue of that type at the playhead on
  the selected track; in the pre-roll the cue goes on the first frame of the music. A
  second drop of the same type on the same frame selects the cue already there.
- Solo: Alt/Option-click a type to show only it; Alt/Option-click others to add or remove
  them. **S** leaves solo; Alt/Option-click on **S** clears the choice and stays in solo.
  Solo ends when you change track or open the cue type editor.
- *Cue Types* dialog (from the **⋯** menu of the bar): add, rename, recolour, hide, lock,
  reorder and delete types. Names are unique, ignoring case, and up to 40 characters.
  Deleting a type that has cues asks first and says how many go with it. A locked type
  cannot be deleted until it is unlocked.
- Cues on the waveform: a pin and a line in the type's colour, and a shaded triangle for
  the fade. Click to select, Cmd/Ctrl-click to add or remove, Shift-click for a range.
  Drag to move every selected cue by whole frames (the group stops at the start and end
  of the track); Alt/Option-drag copies them. The playhead follows the drag (Ctrl swaps
  this for one drag). Cues of a locked type do not move. A click on the empty waveform
  clears the selection.
- Cue list beside the waveform: TIME (with the track's offset), CUE, CUE TYPE, LABEL,
  FADE and NOTE, in time order. The row of the cue at or before the playhead is marked
  and kept in view while playing. Click a time to move the playhead there. Double-click
  or press Enter on a cell to edit it; Enter applies, Escape cancels, Tab and the up and
  down arrows apply and move. Type `10+1` in a CUE cell to number that cue and the cues
  of its type below it (or the selected cues) 10, 11, 12…; type `+` in FADE to fade to
  the next cue of the type, or `1/2` for 1 second up and 2 down. Drag a column edge to
  resize it; the width is kept in the settings.
- Cue keys: 1 to 9 and 0 drop a cue of the first ten shown types; ↑ / ↓ go to the
  previous or next cue and select it; `S` brings the selected cues to the playhead;
  `L` and `F` open the label or fade of the selected cue (or the one at the playhead);
  Delete removes the selected cues; Mod+A selects every cue in the list; Alt+arrow moves
  the selected cues and the playhead together, by the playhead steps.
- Cut, copy and paste of cues (Mod+X, Mod+C, Mod+V, or the Edit menu). Pasted cues land
  with their first cue on the playhead of the selected track. Copied cues are also put on
  the clipboard as tab-separated text, so they can be pasted into a spreadsheet.
- *Go to Cue* (Mod+G): type a cue number to move the playhead to that cue.
- Label cues when they are created (Ctrl+Shift+L on Windows and Linux, Cmd+Option+L on
  macOS) and pause playback while you type in a cue (Ctrl+Shift+P, Cmd+Option+P). Both are
  off at first.
- Countdown: under the clock, the time to the next cue and since the previous one; above
  the track details, the next cue's type, number and label with a large countdown that
  takes the type's colour in the last five seconds.
- Timeline Breakdown (Mod+T): one lane per shown cue type under the waveform, lined up
  with it as you zoom and scroll. Click a mark to select its cue and move the playhead
  there.
- Drag the edge under the waveform, or focus it and press ↑ or ↓, to give the waveform
  between 30 % and 80 % of the height. The share is kept in the settings.
- Settings > Cues: label on create, pause while labelling, default fade, countdown,
  return to start on stop, auto-scroll, playhead follows a dragged cue, row height, and
  which of CUE, FADE and NOTE show and in what order (with Reset Order and Reset Widths).
  Settings > Tracks adds track numbering and going to the start when changing tracks.
- Dialogs keep Tab inside them, and Escape closes only the dialog on top.
- Templates: Save Template… and Load Template… in the project menu keep the cue types,
  names and colours, in `Documents/Cuebo/Templates`. Loading adds only the types the
  project does not have. The start screen can start a new project from a template.
- Import Cues… (project menu, Mod+Shift+I): reads a CSV or TAB file into the selected
  track, after a step where you say which column is the time, cue number, type, label,
  fade and note. Rows with a time that cannot be read or outside the track, in a locked,
  hidden or non-solo type, or on the frame of a cue of the same type are left out and
  counted; new type names add cue types. One undo step, and the imported cues are selected.
- Export Cues… (project menu, Mod+Shift+E): writes cues to a CSV or TAB file, as one file
  or one file for each track. Choose the cue types and tracks; the time includes the track's
  offset; CSV has a byte order mark for Excel. Files already in the folder are named and
  replaced only after a yes. A file name typed without an ending gets `.csv` or `.tsv`.
  It does not change the project.
- Settings > Shortcuts: the keys of the playback and cue group can be changed (click a key and
  press the new one; Delete or Backspace takes it away) and the three step sizes set, in
  frames or seconds. The two move keys carry their Shift, Ctrl or Cmd, and Alt variants, so
  they take only a letter or a named key, and a key that would make a shortcut that
  cannot be changed (`S` is Ctrl or Cmd+S) is refused with the reason. The keys on the cue
  type bar follow. Shortcuts with Ctrl or Cmd, Delete and Backspace stay as they are.
- Import Cues…: the separator is the one most of the first lines have, so a title line or a
  line with one cell no longer makes a semicolon or TAB file read as one column. A file that
  is not UTF-8 or UTF-16 is read as Latin-1 and the dialog warns that accented letters may be
  wrong.
- The cue list stays quick with thousands of cues selected (after an import, Select All, or a
  large paste).
- Opening a backup and leaving it alone no longer makes the next automatic backup a copy of it
  (which pushed the oldest backup out); it is backed up again once edited. A first row such as
  `00:00:01:00,Start` in an imported file is a cue, not a header.
- Automatic backup: every 5 minutes, when the project has unsaved changes that no backup
  has yet, Cuebo writes `<project> <date> <time>.cuebo` to a `Backups` folder in its data
  folder (or the folder chosen in Settings > Backup) and keeps the newest 20 of each
  project name. It does not save the project or mark it saved. **Back Up Now**, the
  interval, the count and the folder are in Settings > Backup. A backup that cannot be
  written is reported once at the top. Opening a backup gives an unsaved copy named after
  its project, which Save asks where to put, and which is not added to the recent list.
  A project name that is long or holds characters a file name cannot have is backed up
  under a repaired name.
- Pasting skips cues that would land on a cue of their type or in a hidden type or one
  left out of solo, and cues another program wrote with a colour, fade, number or offset
  the project file would refuse; cut takes only the cues it removes, and AltGr characters typed in a text field no longer work as
  shortcuts.
- The track dialog has Duplicate Track (the copy comes after the original, with its
  cues), Previous Track and Next Track. Go to End is on the playback bar. With going to
  the start turned off, changing track keeps the time position. The track list follows
  the track numbering setting.
- A message that only reports what happened (cues imported or left out, files skipped)
  goes away after 8 seconds, so it no longer covers the cue type bar; errors stay until
  dismissed.

**Sound and timecode out** (2026-12-16)

- Playback through one audio device: the selected track plays on Play, with the playhead
  and the clock following the audio. The music is held in memory and resampled to the
  device's rate, so cues fall where they are heard. Without a device, or when it cannot be
  opened, the playhead and the timecode run in silence and the bottom bar says so; a device
  unplugged while playing pauses playback, and Cuebo does not switch to another one.
- Timecode out, all three at once: LTC on a channel of the same device, locked to the
  music sample by sample, restarting on a frame edge after the playhead moves; MIDI
  Timecode, with a virtual port named `Cuebo` on macOS and Linux, or a chosen port (on
  Windows, loopMIDI); Art-Net timecode on UDP port 6454, broadcast or to one IPv4 address,
  from a chosen network interface. MTC and Art-Net are off at first; with Art-Net off no
  network packet is sent. Each has an offset of -30 to 30 frames.
- Channel routing: each channel of the device plays Mute, Track Audio Left, Track Audio
  Right, Track Audio Mono or LTC, remembered for each device. A two-channel device can
  carry mono music on one side and LTC on the other.
- Settings > Audio Output (device, Refresh, channels) and Settings > Timecode (LTC, MTC,
  Art-Net, with the state of each output). Mod+Shift+, opens Settings on Audio Output.
- Bottom bar: **OUT** music volume (-60 dB is off), **LTC** level (-18 dB at first) and
  **Mute LTC**. They change the sound while dragged and are saved on release.
- While playing, the computer does not go to sleep. Tracks longer than 90 minutes cannot be
  played.

**Timecode library and hardware probe** (2026-12-15)

- `timecode` crate: SMPTE timecode maths for 24, 25, 29.97 drop-frame and 30 fps, an LTC
  encoder and decoder, MIDI Timecode (quarter-frame and full-frame messages) and Art-Net
  timecode packets. No I/O.
- `tc-probe`: a command-line tool that plays a click track or a WAV file together with
  LTC on chosen output channels, for ten minutes unless told otherwise, optionally listens to its own output
  through a loopback cable, and writes a JSON report with a verdict.

**Documentation**

- User guide in English and Vietnamese, development and architecture notes, the project
  file format, the roadmap and this changelog.

**Licences in the installers** (2026-12-18)

- The installers now carry Cuebo's licence and notice (`LICENSE`, `NOTICE`), the licences of
  the libraries built into the app (`THIRD-PARTY-NOTICES.txt`) and the licences of its two
  fonts.

### Changed

- Cuebo remembers which audio device you chose, not only its name in the list, when that name
  tells two identical devices apart (*USB Audio (hw:CARD=USB,DEV=0)*). A device found again
  under another name is then known by itself rather than by its name. The settings file keeps
  the name too, so an older Cuebo still reads it.
- A device saved under a plain name such as *USB* shows in Settings as *USB (by name)*, beside
  its entry in the list: choose that entry to remember the device itself. The device lists
  find the device chosen even when its name in the list has changed, and a slot never shows an
  identical device under the same name as its own.
- When slot 1 or slot 2 or 3 plays on an identical device because the one chosen is missing,
  Settings say so: *In use in place of …* for slot 1, *Connected in place of …* for slot 2
  or 3. Choose that device in the list to keep it.
- On a Mac with no audio output device, the timing that drives the LTC of the other slots,
  MIDI Timecode, Art-Net and OSC now runs at the system's real-time priority, as audio does.
  Before, it ran at normal priority, so a busy Mac could make the timecode late.
- **Tools > About Cuebo** now shows the copyright line, *Copyright (C) 2026 Hoang Anh
  Tuan*, and *Comes with absolutely no warranty.*, as the GPL asks of a program you use on
  screen; the About item of the macOS menu shows the copyright line too.
- Media 2 and Media 3 now say so plainly when a file is longer than 4 hours: *This file is
  longer than Cuebo can play*. The notices for a file that is too long, a file that does not
  give its length and the cache are now chosen by what went wrong, not by the words of the
  engine, so the bottom bar and the slots tell them the same way.
- The borders of text fields, lists and colour boxes are lighter, so they are easier to see,
  and the cue type chips dimmed by solo are easier to read.
- The cues on the timeline are drawn in a new way, so on a track with thousands of cues,
  selecting, dragging and zooming are about two to nine times quicker. Where two cues sit on
  the same spot, the selected one is on top, and a click there takes it. A click, a double
  click and a drag work as before. A screen reader now reads the cues in the cue list, not
  on the timeline.
- In a dialog, Enter presses the main button (**Add Track** or **Done** in the track dialog,
  **Save**, **Export**, **Import**), never a button that deletes; in a field of Settings it
  applies the field and leaves Settings open. The pointer over a cue on the timeline changes
  at once when the cue goes from under it or comes under it, after a drop or a delete.
- With a large project, saving and the automatic backup no longer make the window stall for a
  moment, opening it is quicker, and saving takes less memory. Backups are written more
  compactly, about a third smaller; the project file is written as before, easy to read.
  Cuebo opens both, so older backups still open as usual.
- Getting ready for a release. On macOS, Cuebo asks, in English or Vietnamese, for the
  microphone (to read LTC in), the local network (Art-Net, OSC) and the Documents folder
  (templates); it is signed ad hoc, so a Mac with an Apple chip no longer says it is
  damaged; it needs macOS 11 or later. On Linux, the `.deb` and `.rpm` ask for the ALSA sound
  library, and the builds run on Ubuntu 22.04, Debian 12 and later. The README downloads
  from the Releases page and says which Windows installer needs administrator rights (the
  `.msi`) and which does not (the `.exe`). The user guide explains the permission questions
  of the first run.
- Vietnamese is written with the tone marks in the older place (*xóa*, *hủy*, *tùy*, not *xoá*,
  *huỷ*, *tuỳ*), the same way in the interface and in the user guide.
- In Settings > Timecode, with **LTC audio input**, a line under **Input device** names the
  device in use (*In use: name*, the real name of the default input with **System
  default**), or says *name will not open*; for LTC, *Cannot open the timecode input* no
  longer shows at the bottom of the group, while MTC and Art-Net keep it. A chosen device
  back under another label no longer shows as *(not connected)*.
- Slots 2 and 3 with **Play music** tell more: a line while a slot is joining the music
  (*Slot n's music comes in after about a second, or at the next stop if this device needs
  more delay*), and *Slot n plays no music: set one of its channels to Track Audio Left,
  Right or Mono* when none of its channels carries music. A slot plays music when it is on,
  has **Play music**, has a device other than slot 1's, and has a Track Audio Left, Right or
  Mono channel the device has. In Show Mode, the question before a change of a slot asks
  about the music only when the slot plays music before or after the change, and says what
  the change does to it (**Play music**, **Use slot n**, the device, the channels, the
  delay). A new device for a slot that stops playing music says the old device stops its
  music and LTC at once; one for a slot that starts says *Any LTC the slot played on its old
  device stops at once; on the new one the music comes in after about a second at the
  earliest.* Otherwise **Play music** asks nothing, and any other change asks the LTC
  question.
- While the device of a slot that plays music is lost, the shared delay of every output
  stays as it was, also over a stop, so that when the device is back the slot's music
  comes in after about a second, without waiting for a stop. To drop the extra delay, switch the slot off or turn **Play music** off:
  the delay goes down at the next stop.
- On Windows and Linux, moving the selected cues by the large step is Ctrl+Shift+← / →
  instead of Ctrl+Alt+← / →, and the two labelling switches are Ctrl+Shift+L and
  Ctrl+Shift+P instead of Ctrl+Alt+L and Ctrl+Alt+P: many Linux desktops take Ctrl+Alt+arrows
  to change workspace and Ctrl+Alt+L to lock the screen. Windows and Linux now have the same
  keys; macOS keeps Cmd+Option. On Windows and Linux, Settings > Shortcuts no longer takes
  `I` for **Move the playhead back** or **Move the playhead forward**, since Ctrl+Shift+I
  imports cues; a saved `I` there goes back to the default key.

### Fixed

- When a device heard well after it plays, such as Bluetooth, is lost in the last moment of
  a track with *play the next* on, the next track now comes in when it would have been heard
  on the lost device. In that wait, **Pause** stays Paused at the start of the next track,
  **Play** keeps the right time, a seek runs on from where it was sent, and a device that
  comes back carries on from the same place. Before, the next track came in early, by about
  the device's latency (some 100 ms at 200 ms), the end of the track not yet heard was
  skipped, and the transport could end up off or Stopped.
- A next track that starts in the middle of the device's sound buffer now sends its cues and
  its Art-Net and MIDI Timecode frames from its first sample, on time, whatever the buffer
  size. Before, its first OSC cue and its first Art-Net and MIDI Timecode frames went out
  late, by 2 to 3 ms with no device and about 17 ms with a 1024-sample buffer, more with
  bigger buffers, and Art-Net could send one frame the track before does not have.
- On a device that prepares its sound far ahead (big buffers, or a large output latency such
  as Bluetooth), the last cues of a track now go out, and Art-Net and MIDI Timecode run to
  its end before *play the next* moves on. Before, cues due in that last moment, about the
  device's lead (some 340 ms with 8192-sample buffers), never went out, and Art-Net and MIDI
  Timecode went quiet for that time. Loading another track in that moment still drops what
  the old track had left, as before.
- With two identical USB interfaces, when slot 1 lost its interface and the music went on on
  the other one, a slot 2 or 3 set to slot 1's interface sent no LTC on it, even once it was
  plugged back in. The slot now waits for its interface and sends its LTC there when it is
  back. Until then it says *Same device as slot 1, on … in place of the one chosen: set LTC
  on its channels*, with the name of the interface slot 1 is using. It does not take a third
  identical interface plugged in meanwhile.
- When the device of slot 1 is lost near the end of a track and the playhead runs on into the
  next one, the next track comes in at the right place, as when playing through, with its
  first sound faded in. Before, it came in off by as much as the playhead had run past the
  end.
- When **Play** is pressed after **Pause** while the audio device stops answering for a
  moment (a stuck driver or a busy computer, with the device still plugged in), Play is shown
  at once, and the music comes in at the right place when the device answers again. Before,
  the screen showed Paused until the device was counted as lost, which takes seconds.
- **Pause** pressed while the device stops answering now leaves the playhead where Pause was
  shown, and with **Return to start on stop** on it goes back to the start. Before, the
  playhead went back to where the device had stopped once it answered again, and it did not
  go back to the start.
- A seek while the device stops answering now comes in where you sought once the device
  answers again. Before, the music did not come in there.
- While chasing timecode, a device that stops answering now makes the chase seek once and
  follow when the device answers again. Before, the chase could seek again and again, or
  never settle.
- While chasing timecode with no audio output device on a busy computer, the playhead now
  starts on the timecode. Before, it could start up to about 75 ms ahead and jump back once
  in the first fifth of a second (seen on a Mac).
- With an A–B loop, a seek to A while the device stops answering now plays on from A. Before,
  the playhead wrapped round to near B when the device answered again.
- When the device is lost a second time after the playhead has already run past the end of
  the track, the next track now comes in at the right place. Before, it started from its
  beginning, and the part run past the end was lost.
- A seek, yours or the chase's, right after the device is opened again now goes, and is
  shown, where asked. Before, it could be held back and shown short of where it went.
- While chasing timecode, when the timecode stops while the device is not answering, Paused
  now shows at once where the timecode stopped, and a locate of the stopped timecode shows at
  once at the new place. Before, Paused showed only once the device was counted as lost, and
  the locate was not shown.
- On a slow computer, or while the device stops answering, what the screen shows no longer
  goes back. Before, the playhead could step back now and then, and the transport could
  flash Stopped with no track after a load, also after the page reloaded.
- When the device is opened again, or lost, while paused, the transport now stays Paused at
  the same place, also when the music is read again at the device's new sample rate, so
  playback paused by **Pause while labelling** starts again when you finish typing. Before,
  the transport became Stopped at the same place and stayed stopped.
- **Pause** then **Play** while the device stops answering no longer makes the playhead jump
  back. Before, it jumped ahead at Pause, then back by about 35 ms when the device answered.
- **Pause** pressed while the device stops answering, or just after the music moved to a new
  device, now stops where you were hearing it when you pressed. Before, it stopped later, by
  however long the app took to get the press; or it stepped back; or, in a loop, it wrapped
  round.
- While the device stops answering, the playhead on screen now moves steadily. Before, it
  could jump ahead and back at each update.
- While chasing timecode, after the device stops answering for a moment while playing, the
  chase looks again once what plays after it is heard, and seeks back onto the timecode if
  the music is more than half a frame off. Before, the music could stay 2 to 4 frames off.
- A seek while the device stops answering no longer steps back a little when the device
  answers early. Before, the playhead stepped back by up to the device's latency plus the
  output delay.
- **Pause** pressed just as the device is opened again now stays Paused, and **Play** pressed
  just before plays. Before, Pause could come back Stopped (seen on a Mac), and Play could
  come back Paused.
- When the device is lost in the last few milliseconds of a track, the next track now comes
  in on time. Before, it came in up to one audio block late, a few ms to about 20 ms.
- When a 44.1 kHz device is lost near the end of a track, with **Play the next track** on and
  the next track still being prepared for the new rate, the transport now runs on into the
  next track on time, and its music comes in at the right place once it is ready. Before,
  the transport stopped at the end of the track, and the next track's music came in late.
- **Pause** while running on with no device, followed by the music read again for a device
  back at another sample rate, now stays Paused where it was paused; a seek still on its way
  wins. Before, the transport did not stay Paused there, or went back to the last seek.
- While Chase follows timecode in that runs past the end of the track, Cuebo now pauses at
  the end of the track and waits for the timecode, whatever the track does at its end. On a
  real device, a track set to **Stop** used to stop for good, and one set to **Play the next
  track** let the next track be heard for a moment. Stopping the chase while Cuebo stands
  there leaves the track at its end, even with **Return to start on stop** on, without
  running what it does at its end; Play then starts it over, as at the end of any track.
- When the device of slot 1 is lost and comes back while playing, or Chase takes a device
  again, the music and the timecode come back in at the place being heard, within a tenth of
  a millisecond. Before, the music could come in one block of sound late (a few to a few tens
  of milliseconds, depending on the device) or up to 5 ms early, and with a device that does
  not tell its delay, Chase could be 5-20 ms off.
- When Chase starts playing on an audio device Cuebo has just opened or taken (reopened, or
  chosen by hand while chasing), the music no longer jumps once more just after Play; before,
  it landed one or two frames off and then jumped. The first Play now waits for the device
  to tell its delay, up to 200 ms, and comes in at the incoming timecode in one go.
- When the system opens the device of slot 1 again while playing (after a change of its
  sample rate, say), the music and the timecode go on from where they are heard; before,
  they jumped about 50-60 ms ahead. The playhead and the position on screen no longer jump a
  few milliseconds ahead (3 to 8 ms) for a moment either, just as the device starts again.
  A device opened again that then does not start no longer holds the playhead still: it runs
  on with the music until Cuebo counts the device as lost, after about 2 seconds.
- With an A–B loop set behind the playhead, losing the device or having it opened again
  while playing, or pausing while the device stands still, no longer sends the music back to
  A to loop there: it plays on to the end of the track, as the loop is behind it.
- When the audio device is lost just before the playhead reaches an A–B loop from before A,
  the playhead runs on to A and then goes round the loop with the music; before, it could
  jump to near B. When the device is lost during the pre-roll, the playhead runs on through
  the pre-roll; before, it jumped to 0.
- A slot set to **Same device as slot 1** no longer keeps that device for its LTC while
  slot 1 has lost it, also when slot 1 is on **System default**; before, the music of slot 1
  did not come back until the LTC slot was changed.
- When the device of slot 1 is lost and comes back at once while playing, the LTC of slots 2
  and 3 goes on, losing at most one frame just where slot 1 comes back; before, it could drop
  up to three frames.
- A Pause pressed just as slot 1 takes a device that plays one block and then stands still
  now shows as paused at once, a Play after it is shown too, and when the device is then
  counted as lost the playhead stays where it was; before, it went back about half a second.
- While chasing timecode that has stopped, a device that stands still and is then lost, or
  is plugged in again, no longer leaves the playhead where the old device stood: it goes back
  to the frame of the timecode in.
- When the audio device stands still after it has been playing, before Cuebo counts it as
  lost, a Play, a Pause or a seek sent then is no longer lost: the playhead stops at the
  Pause instead of running on past it and jumping back, and a Play after a Pause still plays
  on when the device is counted as lost.
- A device of slot 1 that takes more than 200 ms to start, such as a Bluetooth device or one
  with large buffers, is opened again when it comes back while playing; before, it was given
  up and tried again for ever, and came back only at the next stop. Cuebo now waits up to
  2 seconds for it, and meanwhile **Output device** says *Connecting · name*. A listed device
  that does not start in that time says *Could not open the device · Cuebo tries again every
  second*, and keeps saying so while it is tried again.
- On a busy computer, or with a device that renders in large blocks, the Play button and the
  transport state shown no longer flick back a step for a moment (playing, then stopped,
  then playing again).
- When the device of slot 1 comes back while playing, Art-Net and MIDI Timecode go on without
  a break. Before, with a device that renders in large blocks and a small output delay, they
  stood still for about 60-80 ms, and up to about 190 ms with blocks of 200 ms. A setting
  changed at that moment, such as the Art-Net offset or the MIDI port, is still applied.
- When the audio device takes a track or a seek and then stops answering, a Play or a Pause
  pressed after it is no longer lost: the playhead stands or runs as you asked.
- When the device of slot 1 goes away while playing, Art-Net and MIDI Timecode go on without
  a break, and MIDI Timecode sends no extra full-frame message. Before, they stopped for the
  output delay and 50-70 ms more (about 170 ms with a delay of 100 ms). The OSC messages of
  cues that fall in that moment still go, each once; before, one could be lost.
- When the device of slot 1 is lost while LTC plays on one of its channels, the bottom bar and
  the audio settings now say that the LTC on it is silent too: *Audio device disconnected:
  music and the LTC on it are silent, the playhead and other timecode run on*, or, while
  stopped, *Audio device disconnected, and the LTC on it stopped: press Play once it is back*.
  Before, they said the timecode ran on.
- When the device of slot 1 comes back while playing, the LTC of slots 2 and 3 goes on frame
  by frame. Before, it could fall silent for one frame at that moment, so a receiver lost two
  frames and saw the LTC jump by 3.
- When the audio device goes away while playing, or the system opens it again (after a change
  of its sample rate, say), the playhead runs on without a break; before, it stood still for
  about 40-55 ms first, then went on. A Pause pressed at that moment still holds: the playhead
  runs up to where the Pause is heard and stays there.
- Enter in **Default pre-roll (seconds)** in Settings > Tracks no longer closes Settings, as
  in the other fields; a value Cuebo cannot use goes back to the saved one on Enter or when
  you leave the field.
- In the smallest window the bottom bar no longer draws over itself: the times and the
  position slider always keep room, a long notice is cut short with "…" and shows in full
  when you point at it, and below 1200 px wide the dB values of the level sliders are
  hidden.
- After pressing Play or moving the playhead during playback, the playhead no longer steps
  back to the position the audio had reached a moment before.
- The bottom bar no longer flashes *No audio device: playing silently* while the audio
  device is being opened.
- A device whose channels the saved routing does not cover shows the channels the audio
  engine really uses: the missing ones are Mute. Channels after the 64th are not offered
  and the page says so.
- The Art-Net address in Settings > Timecode is saved when you press Enter or leave the
  field, not on every key.
- Changing track while the previous one is still being decoded stops that work at once
  instead of letting it run to the end, so the memory it needed is freed early.
- Opening a cell that is out of view (with `L`, a double click on a pin, or Tab and the
  arrows) scrolls the cue list to it.
- The cue list, the timeline and the breakdown stay quick with thousands of cues: the list
  draws only the rows in view, and choosing a cue or moving the playhead no longer redraws
  every row, pin or mark.
- An error message no longer repeats itself ("This file is not text. the file is not text"): the
  program's own text is shown only when it adds something, such as the system error.
- The *Previous* time on the clock reads `0.0s`, not `-0.0s`, when the playhead is on a cue.
- Switching to another window while a cue cell is open no longer closes the cell, saves
  it or starts the music again.
- Tab past the last cue cell leaves the keyboard focus on that cell, not on the page.
- The default fade in Settings > Cues is saved when you press Enter or leave the field,
  not on every key, so a half-typed number is not kept.
- The Timeline Breakdown scrolls when there are more cue types than fit.
- A paste that adds no cue keeps the cues you had selected.
- Settings > Shortcuts: a click anywhere else ends the wait for a key, also where a click does
  not move focus; the key that was just taken is not pressed again as it is released. The
  Replace questions (templates, export) put the keyboard on their Replace button.
- Import Cues… uses at most the first 64 columns of a file and says so. A file or folder dialog
  that fails is reported in Export and in Settings > Backup instead of being ignored. Select
  All, S and the arrow keys work on a selection of hundreds of thousands of cues. A project
  opens even when Cuebo's data folder cannot be found.
- Go to Cue takes only a number the Cue cell takes, so "1e1" or "0x10" no longer finds cue
  10 or 16. A cue drag the system cancels puts the playhead back too. A click on Play while
  Pause while labelling has stopped the music leaves it playing instead of pausing it.
- macOS: *Quit* (Cmd+Q) asks about unsaved changes instead of quitting at once. Not yet
  confirmed on a Mac.
- Reloading the page inside the app window (F5, Ctrl/Cmd+R, or *Reload* in the
  right-click menu) no longer throws away an unsaved project: the keys do nothing and
  the browser menu is shown only in text fields.
- *Save As* with a name typed without `.cuebo` no longer replaces an existing project of
  that name without asking.
- A bad value in `settings.json` resets only its own part of the settings (cues, backup,
  shortcuts and so on), so the language and the recent list survive. Settings changed
  quickly one after another are written in that order.
- Seeking many times in a row (holding a key, or dragging the position slider fast) no longer
  makes a short silence at a place you did not mean to go to, and no longer shows *Music
  dropped out: the disk could not keep up*: a seek that a newer one has replaced is not
  played, and the music goes on where it was until the new place is ready.
- A file with no sound in it (a video without an audio track, an empty audio file) is no
  longer reported as a format Cuebo does not read, nor as a damaged file: adding or relinking
  it says *This file has no audio.*, and the bottom bar says *This track's file has no
  audio*. A file that is really damaged is reported as before.
- A click on a cue on the timeline lands where the cue is drawn, on high-resolution screens
  too.
- Pressing Play while a track is still loading, when that track then fails to load (a damaged
  file, a file with no audio, a sample rate Cuebo cannot use), no longer leaves Play hanging:
  it answers at once and Cuebo stays stopped. The same holds when timecode in has taken over
  playing.
- A problem with a track's file (damaged, no audio, a sample rate Cuebo cannot use) is no
  longer hidden by a problem with the audio device: the bottom bar shows it as a second
  notice beside the device's, with the same words as before. Once a later load reads the file
  (the disk plugged back in, the file chosen again), the old notice goes.
- Pressing Play while a track is loading and then having timecode in stop chasing before the
  track is ready no longer leaves Play hanging: it is answered.
- A track whose music has a sample rate Cuebo cannot use stays silent and keeps its notice
  when its offset or frame rate is changed; before, Play then played the music at the wrong
  pitch and speed. And Play pressed just after changing track, while the new
  track is loading, now waits for that track: a problem of the track before no longer ends
  the wait early.
- When the next track has sound in Media 2 or Media 3 and is changed at the very moment the
  current track hands over to it, the music goes on. Before, all sound, the main music too,
  could stop while the bottom bar still said it was playing.
- Chasing timecode on a track whose music cannot be played (a damaged file, no audio, a
  sample rate Cuebo cannot use) no longer makes Cuebo seek and try to play every moment, nor
  open the audio device again and again. The playhead and the timecode out (MTC, Art-Net,
  LTC) still follow the timecode in, so a lighting desk fed through Cuebo runs on through
  that song. A device plugged back in is opened, at most once a second, and once a good file
  is loaded the chase plays at the right place within about a second.
- A problem with the cache (a full disk, a cache that cannot be read) is no longer hidden by a
  problem of the audio device or of the file: it shows as a notice beside them on the bottom
  bar, and no problem is told twice.
- A slot with **Play music** on but no channel on Track Audio Left, Right or Mono no longer
  delays every output: before, a Bluetooth headset with no music route added about 200 ms.
  Taking the last music channel off a slot while playing fades its music out instead of
  cutting it; turned to LTC, that channel's LTC comes in about 50 ms later. The line of a
  slot that is behind now says its music comes in at the next stop at the earliest.
- A slot whose music route is saved on a channel its device does not have (channel 3 on a
  two-channel device, say) is no longer taken for a music slot: it no longer delays every
  output, by about 57 ms before, while playing no music. It still says *Slot n plays no
  music…*.
- The installers name the publisher as Hoang Anh Tuan, on Windows (MSI and NSIS) and in the
  `.deb`, instead of "github". The `.deb` and `.rpm` packages carry a long description, the
  opening of the README, where the `.deb` said "(none)", and the 256 px icon of the Linux
  packages goes into the right `hicolor/256x256` folder.
- The video server inside Cuebo no longer drops a connection, or cuts a video short in the
  middle of its file, when the system interrupts it while it reads; it reads again, and each
  request keeps its time limit. Waiting for the next request of the video window has a fixed
  time limit too, so interruptions that come again and again no longer keep a connection
  open for ever.
- On a busy computer, when a playing track runs on into the next one, what follows the moment
  the music is heard (the video, the playhead on screen) no longer hitches once.
- Chasing timecode in on a track whose file is broken or still decoding, before any music
  plays, the timecode out (LTC, Art-Net) follows in small steps, every 150 ms or about 4
  frames at 25 fps. Before, each step also waited for the output delay: with 500 ms it
  jumped about 16 frames at a time. Once music plays, nothing changes.
- Changing the offset of **Media 2** or **Media 3** while playing, in the track dialog or by
  dragging in the Media Line-Up, plays that slot from the right place at once, even after a
  long move; before, its sound could drop out, go quiet or crackle for a moment. Dragging
  the offset on and on no longer slows down Pause or Seek.
- On a busy computer, when the sound is held up, pressing Pause at that moment no longer
  makes LTC, MTC or Art-Net send a frame behind one already sent: the timecode out never
  runs ahead of the sound already played. This now holds also on a device that renders the
  sound in uneven bursts, as some do on macOS, where the timecode could still step back a
  frame while playing: Cuebo learns how far ahead that device renders and never sends
  past it.
- When the device of slot 2 or 3 is lost while the slot plays music, the bottom bar says
  *Slot n device disconnected: its music and LTC stopped*; before, it said only *LTC device
  disconnected*. A slot with LTC only still says *LTC device disconnected*.
- On macOS, with cues selected and no text selected, **Copy**, **Cut** and **Paste** in the
  **Edit** menu, and Cmd+C, Cmd+X and Cmd+V, work on the cues; before, the menu could
  grey them out and the keys did nothing. Copy works while a cue is selected, Cut while one
  can be changed, and Paste while a track is selected. With text selected on the page, Copy
  copies the text, and in a text field all three work as before. Not yet tried on a real
  Mac. Windows and Linux are unchanged.
- With the A–B loop on, the last frame before B is no longer dropped when the computer is
  busy at that moment: before, LTC, MTC and Art-Net could jump from the frame before it
  straight back to A. That frame is still sent while it is heard before the jump, an old
  frame is never sent once the jump is heard, and the timecode still never runs ahead of
  the sound already played.
- Shortcuts with a letter now work on keyboards for scripts other than Latin (Russian,
  Greek, Hebrew, Arabic, Hindi, Thai and others): Ctrl+S, Ctrl+Shift+L, the number keys that
  drop cues, `S`, `L`, `F` and the rest. A key that types a letter or a digit of that script
  works as the Latin key in the same place on a US keyboard, so Ctrl+ы saves the project as
  Ctrl+S does. A punctuation key that types a letter of the script does the same: on a
  Russian keyboard б ю х ъ work as , . [ ], and Ctrl+б opens Settings as Ctrl+, does.
  Settings > Shortcuts saves such a key as that Latin letter or US character. The `F` key
  for full screen in the video window follows the same rule. Latin keyboards laid out
  differently (AZERTY, QWERTZ, Dvorak) still follow the letter printed on the key, as
  before. On a Thai or Arabic keyboard, a key that types a punctuation mark itself still
  works as that mark.
- When the cache is near its **Cache limit (GB)**, choosing a track no longer deletes the
  cache of the track after it, so that track does not have to read its music into the cache
  again, which takes minutes for a long one.
- When the device of slot 1 comes back while playing, Art-Net and MTC no longer step back a
  frame: before, they could send the frame before the one just sent, then that one again.
  Now at most the frame just sent goes out once more.
- With the A–B loop on while every output plays later so that slots 2 and 3 keep up (the
  shared delay that Settings > Audio Output shows), the playhead and the video window go
  back to A when the jump back is heard. Before, both went back one delay early, and the
  playhead then stood at A until the sound caught up.
- When the device of slot 1 comes back while playing but then stops answering, a Pause or
  Play pressed then is heard one shared delay later, as on a device that plays. Before, it
  counted at once, so when Cuebo moved on from that device, the music and the timecode were
  off by about that delay.

### Security

- On Windows, opening a project never contacts a network share named inside the project
  file, unless the project file itself is on that share. Without this, a project made
  by someone else could make the computer log in to a server of their choosing. Undoing
  a relink does not bring such a path back as readable.
- The app window loads only its own bundled files (a strict Content-Security-Policy; the
  video server's address is the one addition, for video). Beyond 42 of Cuebo's 44 commands
  it may only listen to window events, set the window title, close the window, and show the
  open and save dialogs. The video window may only listen to events and call its own two
  commands (its state and full screen); it can change nothing in the project.
- The video server answers only on 127.0.0.1, only a request whose `Host` is exactly its own
  address and whose URL holds the token made at that start, and only for the files the open
  project registered. A URL holds no file path.

[Unreleased]: https://github.com/nautiam/cuebo/compare/v0.4.1...HEAD
[0.4.1]: https://github.com/nautiam/cuebo/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/nautiam/cuebo/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/nautiam/cuebo/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/nautiam/cuebo/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/nautiam/cuebo/releases/tag/v0.1.0

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/cuebo-mark_nen-toi.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/brand/cuebo-mark_nen-sang.svg">
  <img alt="Cuebo" src="assets/brand/cuebo-mark_nen-sang.svg" width="64">
</picture>

# Cuebo

An open-source desktop app for placing cues on a music track and sending timecode
(LTC, MIDI Timecode, Art-Net) locked to that music, so lighting, video and pyro systems
can run automatically. Windows, macOS and Linux. English and Vietnamese.

Tiếng Việt: [README.vi.md](README.vi.md).

## Status

Early, and not ready for a show. The app has no release yet; test builds come from CI.

| Part | State |
|---|---|
| Projects: new, open, save, recent list, prompt before losing changes | Works |
| Tracks: add, rename, reorder, colour, frame rate, offset, pre-roll, relink a moved file | Works |
| Waveform, timecode ruler, zoom (down to the samples themselves), overview strip, playhead, timecode clock | Works |
| Keyboard shortcuts (the playback and cue keys can be reassigned), undo and redo, settings, English and Vietnamese | Works |
| Sound: the music on one audio device, with each channel assigned to the music or LTC, LTC on up to two more devices, and level meters for every output channel | In the code; not yet tried on real Windows and Mac hardware |
| Tracks up to 4 hours: one longer than 90 minutes is read once into a cache on disk and plays from it, with a cache limit and **Clear cache** | In the code; not yet tried on real hardware |
| Timecode output (LTC, MIDI Timecode, Art-Net) | In the code; not yet tried on real Windows and Mac hardware |
| Cue types and cues: drop, drag, label, number, fade, solo, lock, hide, cut and paste, Go to Cue, Timeline Breakdown | Works |
| Typing a cue's TIME in the cue list, selecting cues with a box, cue types shown or hidden per track, **Edit All Tracks…** | Works |
| The A–B loop for rehearsing a part of a track | In the code; the jump of the timecode at each loop not yet tried on a real receiver |
| Templates of cue types, CSV and TAB import and export, automatic backups | Works |
| Follow-on cues: a cue goes a set time after another cue, or after its fade, wherever that cue is (TRIGGER and TRIGDELAY columns; project file version 3) | Works |
| Export an audio file with LTC (LTC only, LTC on the left, LTC on the right; 24-bit WAV) | In the code; not yet measured on real Windows and Mac hardware |
| Export markers for Reaper (CSV) | In the code; not yet tried on REAPER itself |
| Export cues for ChamSys MagicQ (CSV, imported with Import TC Timings) | In the code; the file layout was measured on MagicQ 1.9.8.3, but timecode from a live source has not been tried |
| What a track does at its end (stop, play the next, go to the next and wait), the next track read ahead, Show Mode | In the code; not yet tried on real Windows and Mac hardware |
| Read LTC already recorded in an audio file: the frame rate and offset from it, and the channel left out of the music | In the code; not yet tried on real files from a show |
| Receive timecode (LTC from an audio input, MIDI Timecode, Art-Net) and follow it, or chase it with the music | In the code; not yet tried with real equipment |
| Send an OSC message from each cue (OSC column, a default per cue type, up to five destinations), take transport, A–B loop, volume, Notes Overlay and save commands over OSC, answer ping and version, and send the state back | In the code; not yet tried with QLab or a console |
| Two extra slots per track, **Media 2** and **Media 3**, that take a video or an audio file and play its sound with the music; a video window for another screen, the Notes Overlay; Media Line-Up to line the videos and their sound up by dragging and set the volume of each slot | In the code; not yet tried on real hardware |
| The macOS menu bar: File, Track, Tools and Window menus, with the keys set in Settings | In the code; not yet tried on a Mac |
| The look: a dark palette with an orange-red accent, bundled fonts, the app icon, **Tools > About Cuebo** | Works; the icons not yet checked in real installers |
| A log file, `cuebo.log`, with **Tools > Open Log Folder**, to attach to a problem report | In the code; not yet tried on real Windows and Mac hardware |
| Music on device slots 2 and 3 | In progress |
| A lost audio device opened again by itself when it is plugged back in: on slot 1, playback stops and the device opens again where it stopped, without playing on; the LTC slots and the LTC input open again too | In the code; not yet tried on real Windows and Mac hardware |
| The playhead, timecode and cues running on while the device of slot 1 is lost, and the music coming back at the right place | In progress |

What comes next is in the [roadmap](docs/roadmap.md).

## Try it

1. **Download a build.** Open the repository's *Actions* tab, pick the latest green *CI*
   run on `main`, and download the artifact for your machine:

   | Artifact | For | Contains |
   |---|---|---|
   | `cuebo-app-windows-x64` | Windows, 64-bit | an installer `.exe` and an `.msi` |
   | `cuebo-app-macos-arm64` | macOS, Apple silicon | a `.dmg` |
   | `cuebo-app-macos-x64` | macOS, Intel | a `.dmg` |
   | `cuebo-app-linux-x64` | Linux, 64-bit | a `.deb`, an `.rpm` and an AppImage |

   GitHub asks you to sign in before it lets you download an artifact. Unzip it.

   The builds are meant for Windows 10 and macOS 11 or later. They have not been tried
   on real Windows or Mac machines yet.

2. **Get past the warning for unsigned software.** These builds are not signed yet.

   - Windows: SmartScreen says it protected your PC. Choose *More info*, then
     *Run anyway*.
   - macOS: open the `.dmg` and drag Cuebo to Applications. Gatekeeper refuses to open
     an unsigned app by a double click.
     - Before macOS 15: Control-click (right-click) Cuebo, choose *Open*, then *Open*
       again in the question.
     - macOS 15 and later: that is no longer enough. Open Cuebo once (it is refused), then
       go to *System Settings > Privacy & Security*, find the message about Cuebo and click
       **Open Anyway**.
     - On any version, you can instead remove the quarantine flag once, in Terminal:

     ```
     xattr -d com.apple.quarantine /Applications/Cuebo.app
     ```

   - Linux: install the `.deb` (`sudo apt install ./<file>.deb`) or the `.rpm`, or `chmod +x`
     the AppImage and run it.

3. **Make a project.** Choose *New Project*, drop a few audio files on the window (wav,
   mp3, flac, m4a, aac, ogg), and save. The [user guide](docs/user-guide.md) covers the
   rest.

## Documentation

| For | Read |
|---|---|
| Using the app | [User guide](docs/user-guide.md), [Hướng dẫn sử dụng](docs/vi/huong-dan-su-dung.md) |
| Follow-on cues and exports | [Follow-on cues](docs/user-guide.md#follow-on-cues), [Exporting cues](docs/user-guide.md#exporting-cues), [Reaper](docs/user-guide.md#exporting-markers-for-reaper), [ChamSys MagicQ](docs/user-guide.md#exporting-cues-for-chamsys-magicq), [Audio file with LTC](docs/user-guide.md#exporting-an-audio-file-with-ltc) |
| Coming from CuePoints | [Known differences](docs/known-differences.md) |
| Testing audio hardware | [Hardware probe](docs/tc-probe.md), [Hardware checklist](docs/hardware-checklist.md) |
| Building and changing the code | [Development](docs/development.md), [Architecture](docs/architecture.md) |
| The `.cuebo` file | [Project file format](docs/project-file-format.md) |
| What changed | [Changelog](CHANGELOG.md) |
| Sending a change | [Contributing](CONTRIBUTING.md) |

The full list is in [docs/README.md](docs/README.md).

## Build from source

Rust (stable), Node 22 and pnpm 10.

```
pnpm --dir app install
pnpm --dir app dev          # the interface in a browser, nothing touches the disk
pnpm --dir app tauri dev    # the desktop app
```

On Linux the desktop app needs the WebKitGTK development files first; the package list,
the checks to run before a commit and the layout of the code are in
[docs/development.md](docs/development.md).

## Licence

- Cuebo, copyright 2026 Hoang Anh Tuan, is licensed GPL-3.0-or-later. See [LICENSE](LICENSE).
- The fonts Be Vietnam Pro and JetBrains Mono are under the SIL Open Font License 1.1;
  their licences are in `app/src/assets/fonts/`.

The full notice is in [NOTICE](NOTICE).

Cuebo follows the layout and default shortcuts of CuePoints so that its users can work
without relearning. It is a separate program written from scratch, is not affiliated
with CuePoints, and does not read or write its files.

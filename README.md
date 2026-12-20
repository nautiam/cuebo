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

Early, and not ready for a show. The first release, 0.1.0, is a pre-release on the
[Releases](https://github.com/nautiam/cuebo/releases) page; test builds of `main` come from CI.

| Part | State |
|---|---|
| Projects: new, open, save, recent list, prompt before losing changes | Works |
| Tracks: add, rename, reorder, colour, frame rate, offset, pre-roll, relink a moved file | Works |
| Waveform, timecode ruler, zoom (down to the samples themselves), overview strip, playhead, timecode clock | Works |
| Keyboard shortcuts (the playback and cue keys can be reassigned), undo and redo, settings, English and Vietnamese | Works |
| Sound: the music on up to three audio devices (slot 1, and slots 2 and 3 with **Play music**), each channel assigned to the music or LTC, and level meters for every output channel | In the code; not yet tried on real Windows, Mac or Linux hardware |
| Tracks up to 4 hours: one longer than 90 minutes is read once into a cache on disk and plays from it, with a cache limit and **Clear cache** | In the code; not yet tried on real hardware |
| Timecode output (LTC, MIDI Timecode, Art-Net) | In the code; not yet tried on real Windows, Mac or Linux hardware |
| Cue types and cues: drop, drag, label, number, fade, solo, lock, hide, cut and paste, Go to Cue, Timeline Breakdown | Works |
| Typing a cue's TIME in the cue list, selecting cues with a box, cue types shown or hidden per track, **Edit All Tracks…** | Works |
| The A–B loop for rehearsing a part of a track | In the code; the jump of the timecode at each loop not yet tried on a real receiver |
| Templates of cue types, CSV and TAB import and export, automatic backups | Works |
| Follow-on cues: a cue goes a set time after another cue, or after its fade, wherever that cue is (TRIGGER and TRIGDELAY columns; project file version 3) | Works |
| Export an audio file with LTC (LTC only, LTC on the left, LTC on the right; 24-bit WAV) | In the code; not yet measured on real Windows, Mac or Linux hardware |
| Export markers for Reaper (CSV) | In the code; not yet tried on REAPER itself |
| Export cues for ChamSys MagicQ (CSV, imported with Import TC Timings) | In the code; the file layout was measured on MagicQ 1.9.8.3, but timecode from a live source has not been tried |
| What a track does at its end (stop, play the next, go to the next and wait), the next track read ahead, Show Mode | In the code; not yet tried on real Windows, Mac or Linux hardware |
| Read LTC already recorded in an audio file: the frame rate and offset from it, and the channel left out of the music | In the code; not yet tried on real files from a show |
| Receive timecode (LTC from an audio input, MIDI Timecode, Art-Net) and follow it, or chase it with the music | In the code; not yet tried with real equipment |
| Send an OSC message from each cue (OSC column, a default per cue type, up to five destinations), take transport, A–B loop, volume, Notes Overlay and save commands over OSC, answer ping and version, and send the state back | In the code; not yet tried with QLab or a console |
| Two extra slots per track, **Media 2** and **Media 3**, that take a video or an audio file and play its sound with the music; a video window for another screen, the Notes Overlay; Media Line-Up to line the videos and their sound up by dragging and set the volume of each slot | In the code; not yet tried on real hardware |
| The macOS menu bar: File, Track, Tools and Window menus, with the keys set in Settings | In the code; not yet tried on a Mac |
| The look: a dark palette with an orange-red accent, bundled fonts, the app icon, **Tools > About Cuebo** | Works; the icons not yet checked in real installers |
| The cue list, the menus and Settings from the keyboard alone, and track names read by a screen reader | In the code; not yet tried with a screen reader on each system |
| A log file, `cuebo.log`, with **Tools > Open Log Folder**, to attach to a problem report | In the code; not yet tried on real Windows, Mac or Linux hardware |
| A lost audio device opened again by itself when it is plugged back in, on slot 1, the LTC slots and the LTC input | In the code; not yet tried on real Windows, Mac or Linux hardware |
| The playhead, timecode and cues running on while the device of slot 1 is lost, and the music coming back at the right place | In the code; not yet tried on real hardware |

What comes next is in the [roadmap](docs/roadmap.md).

## Try it

### Download and check

Open the [Releases](https://github.com/nautiam/cuebo/releases) page and, under the newest
release, download the file for your machine (`<version>` is the release's number, for
example `0.1.0`):

| For | File |
|---|---|
| Windows, 64-bit | `Cuebo_<version>_x64-setup.exe` or `Cuebo_<version>_x64_en-US.msi` |
| macOS, Apple silicon | `Cuebo_<version>_aarch64.dmg` |
| macOS, Intel | `Cuebo_<version>_x64.dmg` |
| Linux, 64-bit | `Cuebo_<version>_amd64.deb` or `Cuebo-<version>-1.x86_64.rpm` |

There is no AppImage. Download `SHA256SUMS.txt` from the same release too, and check the
file against it before you install:

- Windows, in PowerShell: `Get-FileHash -Algorithm SHA256 .\Cuebo_<version>_x64-setup.exe`,
  then compare the hash with the file's line in `SHA256SUMS.txt`.
- macOS, in Terminal: `shasum -a 256 Cuebo_<version>_aarch64.dmg`, and compare.
- Linux, in the folder of both files: `sha256sum --check --ignore-missing SHA256SUMS.txt`
  prints `OK` after the file's name.

Cuebo needs Windows 10, macOS 11, or a Linux as recent as Ubuntu 22.04 or Debian 12, on a
64-bit machine. It has not been tried on real Windows, Mac or Linux machines yet.

These builds are not signed: Windows and macOS warn the first time Cuebo is opened. The
sections below say how to get past the warning.

### Windows

- **`.exe` or `.msi`.** The `.exe` installs Cuebo for you alone and needs no administrator
  rights. The `.msi` installs it for every account on the computer and asks for an
  administrator; it suits computers that IT departments manage.
- **WebView2.** Cuebo draws its window with Microsoft Edge WebView2, which Windows 11 and an
  up-to-date Windows 10 already have. Where it is missing, the installer downloads it, so
  that computer needs the internet once. For a computer that stays offline, download
  Microsoft's WebView2 *Evergreen Standalone Installer* on another one, and run it on the
  offline computer before Cuebo's installer.
- **The warning.** SmartScreen says it protected your PC. Choose *More info*, then
  *Run anyway*.
- **First start.** Cuebo is in the Start menu. The firewall asks once Cuebo listens on the
  network, for Art-Net timecode or OSC commands; see
  [What the system asks the first time](docs/user-guide.md#what-the-system-asks-the-first-time).
- **Uninstall.** On Windows 11, *Settings > Apps > Installed apps*, then *Uninstall* next to
  Cuebo; on Windows 10, *Settings > Apps > Apps & features*. Both the `.exe` and the `.msi`
  are removed this way.

### macOS

- **Which file.** `aarch64` for a Mac with Apple silicon (M1 and later), `x64` for an Intel
  Mac. *Apple menu > About This Mac* says which one you have.
- **Install.** Open the `.dmg` and drag Cuebo to Applications.
- **The warning.** Gatekeeper refuses to open an unsigned app by a double click.
  - macOS 15 and later: open Cuebo once (it is refused), then go to
    *System Settings > Privacy & Security*, find the message about Cuebo and click
    **Open Anyway**, then confirm.
  - macOS 11 to 14: Control-click (right-click) Cuebo in Applications, choose *Open*, then
    *Open* again in the question.
  - On any version, you can instead remove the quarantine flag once, in Terminal:

    ```
    xattr -d com.apple.quarantine /Applications/Cuebo.app
    ```

- **First start.** macOS asks before Cuebo uses the microphone (LTC audio input), the
  Documents folder (templates) or the local network (Art-Net, OSC); see
  [What the system asks the first time](docs/user-guide.md#what-the-system-asks-the-first-time).
- **Uninstall.** Drag Cuebo from Applications to the Trash.

### Linux

- **Install.** On Debian or Ubuntu, `sudo apt install ./Cuebo_<version>_amd64.deb`. On
  Fedora or another RPM system, `sudo dnf install ./Cuebo-<version>-1.x86_64.rpm`. The
  package is called `cuebo`; Cuebo is in the applications menu, or run `cuebo`.
- **What it needs.** apt or dnf installs these with Cuebo: WebKitGTK 4.1 and GTK 3 for the
  window (`libwebkit2gtk-4.1-0`, `libgtk-3-0`), and ALSA for sound (`libasound2`, or
  `alsa-lib` on RPM systems). Cuebo plays through ALSA; on a system with PipeWire or
  PulseAudio, their ALSA devices are in the list too.
- **Video.** Playing a video needs GStreamer plugins that are not installed with Cuebo; on
  Ubuntu 24.04, `sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav`. See
  [Video](docs/user-guide.md#video).
- **Uninstall.** `sudo apt remove cuebo`, or `sudo dnf remove cuebo`.

### Where Cuebo keeps its files

Projects are `.cuebo` files wherever you save them. Settings, backups, the cache of long
tracks and the log are in Cuebo's own folders, which
[Where Cuebo keeps things](docs/user-guide.md#where-cuebo-keeps-things) lists for each
system. Uninstalling Cuebo leaves your projects where they are.

### Make a project

Choose *New Project*, drop a few audio files on the window (wav, mp3, flac, m4a, aac, ogg),
and save. The [user guide](docs/user-guide.md) covers the rest.

### Test builds of main

Test builds of `main` are in the repository's *Actions* tab: pick the latest green *CI* run
and download the `cuebo-app-…` artifact for your machine. GitHub asks you to sign in first,
and the artifact is a zip with the installers in it.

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
- The licences of the libraries built into Cuebo are in
  [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

The full notice is in [NOTICE](NOTICE).

Cuebo follows the layout and default shortcuts of CuePoints so that its users can work
without relearning. It is a separate program written from scratch, is not affiliated
with CuePoints, and does not read or write its files.

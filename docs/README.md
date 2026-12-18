# Cuebo documentation

## Using Cuebo

| Document | What is in it |
|---|---|
| [User guide](user-guide.md) | Projects, tracks, the waveform, playback, sound and timecode out on up to three audio devices, following timecode from another machine, OSC, video, running a show (end of track, Show Mode), cues and cue types, templates, import and export, backups, settings, shortcuts, and what to do when something goes wrong. |
| [Hướng dẫn sử dụng](vi/huong-dan-su-dung.md) | The user guide in Vietnamese. |
| [Known differences from CuePoints](known-differences.md) | What is different on purpose, which defaults Cuebo had to assume, and what is not there yet. |
| [Running the hardware probe](tc-probe.md) | `tc-probe`: testing an audio interface with music and LTC. |
| [Hardware checklist](hardware-checklist.md) | What to check by hand on a real machine before a release: LTC, MTC and Art-Net into real receivers, a 30-minute run, channel routing, losing the device. |
| [Changelog](../CHANGELOG.md) | What changed. |

## Working on Cuebo

| Document | What is in it |
|---|---|
| [Contributing](../CONTRIBUTING.md) | The rules for a change: commits, code, checks. |
| [Development](development.md) | Setup, running, the six checks, tests, CI. |
| [Architecture](architecture.md) | The parts, the two ports, the project in memory, cut and paste, media, timecode, templates and backups, security choices. |
| [Project file format](project-file-format.md) | The `.cuebo` file, field by field; templates; backups. |
| [Roadmap](roadmap.md) | The phases, what is done, and what is open. |
| [Releasing](releasing.md) | How a release is made: the tag, the *Release* workflow, the draft release, and what to do by hand before the first public one. |

## Design records

These are in Vietnamese and are kept as they were written. They explain why things are
the way they are; the documents above describe how things are now.

| Document | What is in it |
|---|---|
| [Design spec](superpowers/specs/2026-12-15-cue-timecode-app-design.md) | Purpose, goals, limits on following CuePoints, architecture, interface, data, phases. |
| [Plan: timecode core and probe](superpowers/plans/2026-12-15-timecode-core-and-probe.md) | The build plan for the `timecode` crate and `tc-probe`. |
| [Plan: app shell and project](superpowers/plans/2026-12-15-app-shell-and-project.md) | The build plan for the desktop app as it is now. |
| [Plan: cues, templates, import and export, backup](superpowers/plans/2026-12-15-cues-and-exchange.md) | The build plan for cues and everything around them. Built. |
| [Parity checklist: app shell](parity/vo-ung-dung.md) | Screen by screen against CuePoints' public documentation. |
| [Parity checklist: cues](parity/cue.md) | The same for cue types, the cue table, templates, import, export and backup. |

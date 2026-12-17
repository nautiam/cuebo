# OSC: volume, label, system, project save and status out (plan 21)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cuebo takes the CuePoints OSC groups it still lacks (volume, label, system, project save) and sends its status (volume, playing, chasing) back out.

**Architecture:**
- The shell listener (`app/src-tauri/src/osc_in.rs`) parses the new addresses into `Command` and hands them to the page. The exceptions are `ping` and `version`, which the shell answers itself from the listening socket.
- The page (`app/src/osc/commands.ts`) runs volume, label and save.
- Status goes out through a new command `osc_send_status`. The shell keeps the last value of each address beside `HeldOsc.loop_state` and sends it again on the same occasions as the loop state.

**Tech Stack:** Rust (Tauri shell, rosc), TypeScript (React, Zustand), Vitest.

**Spec:** `/home/tuanha57/private/cuebo-kiro/plan21-osc-input.md`. The project owner approved its defaults on 2026-12-17. The CuePoints page notes are in `/home/tuanha57/private/cuebo-kiro/cuepoints-notes-1712.md`.

## Global Constraints

- Prefix `/cuebo/`. Incoming addresses:
  - `/cuebo/volume/set` (i or f, 0–255, clamped);
  - `/cuebo/volume/adjust` (i or f, signed, added on the 0–255 scale, clamped);
  - `/cuebo/label/show`, `/cuebo/label/hide`;
  - `/cuebo/system/ping`, `/cuebo/system/version`;
  - `/cuebo/project/save`.
- Volume rule, linear in dB: `dB = −60 + 60·v/255`. 0 is off (the OUT slider's −60). 255 is 0 dB.
  - Fractional dB set by OSC is kept and shown with one decimal. Dragging the slider still steps in 1 dB.
  - Going out: `v = round((dB + 60)·255/60)`.
- Volume from OSC reaches the engine at once. The settings file is written 500 ms after the last message.
- `label/show` and `label/hide` switch the Notes Overlay, like Tools › Enable Note Overlay.
- `project/save` saves only if the project has a file and no write is in progress. Otherwise it does nothing and shows one line.
- Show Mode and Chase let volume, label and save through. OSC commands still ignore open dialogs, as today.
- Replies:
  - `/cuebo/system/pong`, with no arguments;
  - `/cuebo/system/version s "<CARGO_PKG_VERSION>"`.
  They go from the listening socket to the source address and port of the question. Only messages that passed every filter get a reply: Allowed senders, 50 messages a second, not sent by Cuebo. The shell answers even before a project is open.
- Status out:
  - `/cuebo/volume/state i` (0–255);
  - `/cuebo/transport/state i` (1 playing, 0 not, including play started by chase);
  - `/cuebo/chase/state i` (1 chasing, 0 not).
  `/cuebo/abloop/state` stays as it is.
- All status messages sit under the existing setting `osc.sendState`, off by default. Its label becomes "Send status" ("Gửi trạng thái"). The settings key does not change.
- Status goes out on change, at most once per 100 ms per address, last value wins. The whole set is sent again when the box is ticked, when a destination is added or moved, and when OSC Mute is turned off. There is no 1 Hz beat.
- Not done: `/recording/*`, loop and connection status, the play position.
- One new Tauri command, `osc_send_status`, for the main window only: main 2ea7b4a has 46 commands (44 for the main window), so this makes 47 and 45.

## Review Focus

1. `volume/adjust +1` repeated from 0 reaches 255 in 255 steps. It never sticks on rounding.
2. A spoofed or blocked sender gets no reply, and a flood of pings is held to the 50 per second limit.
3. `project/save` during a save, or on a backup just opened (no path), writes nothing.
4. A user who ticked the box for the A–B loop now gets three more messages. Record this in CHANGELOG.
5. Volume set from OSC while the user drags the slider: the last one wins, and the settings file ends up with the value the engine has.

## Tasks

| Task | Who | Branch | Work | Reviews |
|---|---|---|---|---|
| T1 | W1 | `feat/osc-in-more` | Shell: parse volume, label and project into `Command`, as strictly typed as the old commands; answer ping and version from the listening socket | 2 |
| T2 | W1 | `feat/osc-volume-page` | Page: volume (`volumeFromOsc` / `oscFromVolume` with the table of spec 2.1 as test), label (Notes Overlay), save, fractional dB on the OUT label | 2 |
| T3 | W1 | `feat/osc-status-out` | `osc_send_status`, `HeldOsc` keeping three more messages, page `initStatus` grouping by 100 ms, new label for the box | 2 |
| T4 | Kiro | `feat/osc-status-docs` | user guide en/vi (OSC table), known-differences, `docs/parity/vo-ung-dung.md:130`, architecture (command count), CHANGELOG, hardware-checklist | 1 |

- T1 and T2 can run side by side. Their contract is the command names in `Command`, settled in T1's first commit.
- T3 comes after T1, because both touch the same shell files.
- Every task merges into `feat/osc-status`. Command count: recount at each merge.
- Tests named in the spec, section 4, are required.

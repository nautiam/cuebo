# Development

How to build Cuebo, run it, and check a change. How the parts fit together is in
[architecture.md](architecture.md); the rules for a change are in
[CONTRIBUTING.md](../CONTRIBUTING.md).

## What you need

| Tool | Version | Notes |
|---|---|---|
| Rust | stable, with `rustfmt` and `clippy` | Through [rustup](https://rustup.rs). |
| Node.js | 22 | |
| pnpm | 10 | CI uses 10.30.3. |

### Linux

The development files for audio and for the webview. On Debian and Ubuntu (CI uses
Ubuntu 22.04):

```
sudo apt-get install -y libasound2-dev pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev
```

Without them, part of the checks still runs: see
[On a Linux machine without the system packages](#on-a-linux-machine-without-the-system-packages).

### Windows

The Microsoft C++ build tools (Visual Studio Build Tools, with *Desktop development with
C++*), and Rust's MSVC toolchain, which rustup picks on Windows. WebView2 is part of
Windows 10 and 11. The release build adds `-C target-feature=+crt-static`
(`.github/workflows/release.yml`), so its installers need no Visual C++ runtime.

### macOS

The Xcode command line tools (`xcode-select --install`). CI builds both
`aarch64-apple-darwin` and `x86_64-apple-darwin`; add the other one with
`rustup target add` to build it on one Mac.

Tauri's own [prerequisites page](https://tauri.app/start/prerequisites/) has the details for
each system.

## Run it

```
pnpm --dir app install
```

Then one of:

| Command | What you get |
|---|---|
| `pnpm --dir app dev` | The interface in a browser at `http://localhost:5173`. No desktop shell: files are not read or written, and the file dialogs do nothing. Fast, and enough for most interface work. |
| `pnpm --dir app tauri dev` | The desktop app, with the interface reloading as you edit. |
| `pnpm --dir app tauri build` | Installers for the system you are on, under `target/release/bundle/`. |
| `cargo run -p tc-probe --release -- selftest` | The hardware probe's self-test, which needs no audio device. See [tc-probe.md](tc-probe.md). |

### Measuring speed

- **Do not judge speed on `pnpm --dir app dev`.** On a large project (40 tracks, about
  17,500 cues, 3,000 on one track) every action there is 3 to 5 times slower than in a
  build: dragging a cue takes about 150 ms a step against about 44 ms. React 19's
  development build records a debug stack for every JSX element, and StrictMode renders
  twice.
- **Measure a build** instead: `pnpm --dir app build`, then `pnpm --dir app exec vite preview`.
- **Do not trust frames per second** when the browser pane is hidden: the browser throttles
  `requestAnimationFrame` there. Measure the script and layout time of each action instead,
  with `performance.now()` and long tasks.
- **Numbers from Chromium are only a guide.** The app runs on WebKitGTK, WKWebView or
  WebView2; try the real app before a release.

## Layout

```
app/                     the interface (React, TypeScript, Vite)
  src/
    backend/             the Backend port: files, dialogs, window; two implementations
    document/            the project in memory, its edits and undo history
    cues/                cue session (solo, the cell being edited), drops, cut and paste, countdown
    exchange/            rows for export (also Reaper, MagicQ), column guessing and mapping for import
    project/             opening, saving, recents, media analysis cache, backups
    transport/           the Transport port: the playhead, driven by the audio engine, or by
                         the page's clock when there is none
    timecode/            timecode maths, mirrored from the Rust crate
    timeline/            waveform, ruler, overview: geometry and canvas painting
    panels/              the screens and dialogs
    components/          pieces the panels share, such as the dialog frame
    meters/              the level meters and their levels
    osc/                 OSC: the messages of the cues, the status sent out, commands that come in
    show/                Show Mode
    video/               the video area, the video window and the Notes Overlay
    shortcuts/           key map and what each action does
    settings/            settings store
    shell/               guards against the webview's reload and context menu; page errors to the log
    i18n/                en.json and vi.json
    assets/              fonts/ (Be Vietnam Pro, JetBrains Mono, OFL licences); brand/ (the mark)
    theme/               colour, font and size tokens
    test/                test helpers
  src-tauri/             the desktop shell (crate `cuebo`): commands, menu, settings file, the
                         audio engine for the window, OSC in, the video server, the log
crates/
  timecode/              SMPTE maths, LTC, MIDI Timecode, Art-Net timecode; no I/O
  engine/                crate `cuebo-engine`: the playback core, LTC locked to the music, MTC and
                         Art-Net out, timecode in, the three device slots
  osc/                   crate `cuebo-osc`: writing and reading OSC 1.0 messages; no I/O
  project/               crate `cuebo-project`: the .cuebo file, templates, backups
  exchange/              crate `cuebo-exchange`: CSV and TAB tables
  media/                 crate `cuebo-media`: audio decoding, waveform peaks, finding LTC in a file
  probe/                 crate `tc-probe`: the Phase 0 hardware probe
assets/brand/            the Cuebo mark
fixtures/                files shared by the Rust and TypeScript tests
scripts/                 the icon build, the version check of a release, the third-party notices
docs/                    this documentation
```

The app icons in `app/src-tauri/icons/` are made from `icon.svg`, `icon-macos.svg` (with the margin of the macOS grid) and `icon-small-16.svg`, `icon-small-24.svg`, `icon-small-32.svg` (drawn on whole pixels for 32 px and below).
After changing one, run `scripts/build-icons.sh` from the repository root: it rebuilds every icon file the bundle lists.

The fonts ship with the app in `app/src/assets/fonts/`, with their SIL Open Font License
files (`OFL-BeVietnamPro.txt`, `OFL-JetBrainsMono.txt`), so they work with no network. To
change a font, edit `fonts.css` there and the tokens `--font` (text) and `--font-mono`
(timecode and other figures) in `app/src/theme/tokens.css`.

## Checks

Run all six before a commit, in this order. CI runs the same on Windows, macOS and
Linux.

```
pnpm --dir app check
pnpm --dir app test
pnpm --dir app build
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
```

| Command | What it checks |
|---|---|
| `pnpm --dir app check` | Biome (format and lint), then the TypeScript compiler. |
| `pnpm --dir app test` | The interface tests (Vitest, in jsdom). |
| `pnpm --dir app build` | The production bundle, into `app/dist`. |
| `cargo fmt --check` | Rust formatting. |
| `cargo clippy …` | Rust lints; a warning fails. |
| `cargo test …` | Rust tests. |

`pnpm --dir app build` must come before the cargo commands: the `cuebo` crate embeds
`app/dist` when it is compiled, and does not compile without it.

To let Biome fix formatting and safe lint findings:

```
pnpm --dir app exec biome check --write .
```

### On a Linux machine without the system packages

- **No `libasound2-dev` or `pkg-config`:** add `--no-default-features` to the two
  `cargo clippy` and `cargo test` commands. Everything that does not touch an audio
  device still builds and is tested.
- **No webview packages:** add `--exclude cuebo` to the same two commands. The shell
  crate is left out; the other crates are checked as usual.

## Tests

- **Interface.** Tests sit beside the code as `*.test.ts` and `*.test.tsx`. They run
  against `MemoryBackend`, an in-memory stand-in for the shell, and a transport driven
  by a clock the test controls. `app/src/test/app.tsx` boots the whole app for a test.
- **Rust.** Unit tests are in each module; tests that go through a crate's public
  functions are in its `tests/` folder.
- **Shared fixtures.** `fixtures/timecode-vectors.json` is checked by both the Rust
  `timecode` crate and the TypeScript `timecode` module, which is how the two copies of
  the maths are kept the same. `fixtures/project-v1.cuebo` is read by the Rust project
  tests and by the interface tests. `fixtures/audio/` has short files in each format.
- **Both languages.** A test fails when `en.json` and `vi.json` do not have exactly the
  same keys.
- **The guides' words.** A name in **bold** in a user guide or README must be a label of
  the interface, as `en.json` or `vi.json` writes it (`guideLabels.test.ts`); the few bold
  words that are not are listed in that test. Vietnamese text keeps to the spellings of
  [the glossary](vi/thuat-ngu.md) and marks the tone the old way, which the same test
  checks syllable by syllable (`viTerms.test.ts`).

Nothing yet tests the built app through a real window. Before a release, the app has
to be operated by hand on each system.

### Tests that hold under load

CI runners and a dev machine can be very busy. A test must not count on something being
done within a set time.

- **Wait for a condition, with a wide limit,** instead of sleeping a fixed time:
  `waitFor` in the interface, a loop with a deadline in Rust.

  ```rust
  let until = Instant::now() + Duration::from_secs(10);
  while still_held() {
      assert!(Instant::now() < until);
      thread::sleep(Duration::from_millis(1));
  }
  ```

- **After a click that starts work in the background, wait until the screen is ready
  again** before the next click. A button clicked while it is still disabled does nothing:
  `await waitFor(() => expect(button.disabled).toBe(false))`.
- **Fake only the timers the test needs.** `vi.useFakeTimers()` fakes
  `requestAnimationFrame` too, so advancing the clock runs every frame of a drawing loop:
  ten minutes of them took seconds under load. Use
  `vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] })`.
- **Before changing a file or another resource that a thread may still hold, wait for the
  thread to let go of it**, as in the loop above, which waits for the reader of a stream to
  release its cache before the test damages the file.
- **Run the checks one after another**, as listed in [Checks](#checks); on a small
  machine, do not run Vitest and `cargo test` at the same time.

## CI

`.github/workflows/ci.yml` runs on pushes to `main` and to `ci/**` branches (for trying the
workflow itself), on pull requests, and by hand (*Run workflow*). A change that touches only
Markdown no test reads (the plans under `docs/superpowers/`, `docs/parity/`, `CLAUDE.md`)
starts no run.

| Job | Runs on | What it does |
|---|---|---|
| `test` | Ubuntu 22.04, Windows, macOS, three shards each | The six checks, split by `scripts/ci-shards.mjs` so the slow engine test binaries run on separate machines: shard `a` runs `chase` and `reconnect`, the app checks, the app tests, `cargo fmt` and the third-party notices check and its tests (Linux); `b` runs `ltc_slots` and `devices`, and clippy, with a second pass without audio devices and without the shell crate (Linux); `c` runs every other test target and the probe's self-test, after `node scripts/ci-shards.mjs check` has shown that every test target is in exactly one shard. Each shard runs with `--no-fail-fast`, so one failing test binary does not hide the others. |
| `build` | alongside `test` | Builds `tc-probe` for Windows x64, macOS arm64, macOS x64 and Linux x64 and uploads each as an artifact. |
| `app` | alongside `test`, on `main` only | Builds the installers for the same four targets and uploads them as `cuebo-app-…` artifacts. |

The `test` job keeps the cargo build in a cache (`Swatinem/rust-cache`), one per system,
written only by shard `c` on `main`.

The installers are not signed: there is no certificate yet.

**Adding or updating a dependency.** `THIRD-PARTY-NOTICES.txt`, at the root, lists every Rust
crate and npm package that goes into the installers, with its licence; the installers carry
it. After adding or updating one, run `node scripts/third-party-notices.mjs` and commit the
file. Shard `a` of the `test` job on Linux runs `node scripts/third-party-notices.mjs --check`, which fails
when the file is out of date or when a licence does not fit GPL-3.0-or-later.

## Conventions

- **Commits:** see [CONTRIBUTING.md](../CONTRIBUTING.md#commits).
- **Comments:** few, short, only for a reason the code does not show. English.
- **Messages for the log:** the shell writes them with `log::line(format_args!(…))`
  (`app/src-tauri/src/log.rs`), which goes to stderr and to `cuebo.log`, never
  `eprintln!`. A release build on Windows has no console, so the file is what users send.
  An uncaught error of the page reaches the log through `log_page_error`
  (`app/src/shell/pageErrors.ts`); `console.error` writes nothing to the log.
- **Strings a person sees:** through i18next, in both `en.json` and `vi.json`. The Rust
  side returns an error *code*; the interface turns the code into a sentence.
- **Tests first:** a new behaviour or a fix starts with a test that fails.
- **Ports:** the interface reaches the outside world only through `Backend` and
  `Transport`. A component that imports `@tauri-apps/api` directly cannot be tested in
  jsdom; put the call behind the port instead.
- **One file format owner:** only the `cuebo-project` crate reads or writes `.cuebo`.
  The TypeScript types in `app/src/backend/port.ts` mirror its model by hand, so change
  both together.

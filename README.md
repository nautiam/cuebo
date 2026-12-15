# Cue & timecode app (working title)

An open-source desktop app for placing cues on a music track and sending timecode
(LTC, MIDI Timecode, Art-Net) locked to that music, so lighting, video and pyro
systems can run automatically. Windows, macOS and Linux.

Status: phase 0. This repository currently contains the timecode core library and a
hardware probe used to validate audio output on real machines. See `docs/superpowers/`.

Licensed under GPL-3.0-or-later.

## Building

Rust (stable) is all the timecode library needs:

```
cargo test -p timecode
```

`tc-probe` talks to real audio devices. On Linux that needs the ALSA development files
first: `sudo apt-get install libasound2-dev pkg-config`. Without them, the parts that
do not touch a device still build and test with `--no-default-features`:

```
cargo test --workspace --no-default-features
```

## Running the hardware probe

`tc-probe` plays a click track (or a WAV file) together with LTC on output channels you
choose, for ten minutes, and writes a JSON report. It answers one question before the
app is built on top of it: does this machine's audio output stay glitch-free, and does
the LTC stay locked to the music?

1. **Download the build.** Open the repository's *Actions* tab, pick the latest green
   *CI* run on `main`, and download the artifact for your machine:
   `tc-probe-windows-x64`, `tc-probe-macos-arm64` (Apple silicon), `tc-probe-macos-x64`
   (Intel) or `tc-probe-linux-x64`. Unzip it and open a terminal in that folder.

2. **macOS and Linux: make it runnable.** The download loses the executable flag, and
   on macOS the build is unsigned, so the quarantine flag has to go too:

   ```
   chmod +x tc-probe
   xattr -d com.apple.quarantine tc-probe    # macOS only
   ```

   Run it as `./tc-probe` there, and as `tc-probe.exe` on Windows; the commands below
   write `tc-probe` for short.

3. **List the devices** and note the number of the output you want to test:

   ```
   tc-probe devices
   ```

4. **Run the three tests.** Each plays for 10 minutes; leave the machine alone meanwhile
   and do not let it sleep. LTC is an unpleasant buzz on a speaker, so turn the speakers
   down, not the interface's output level. `<n>` is the output device number from step 3,
   `<m>` the input device number.

   ```
   # 1. Laptop, 2 channels: music in mono on the left, LTC on the right
   tc-probe play --device <n> --map MONO,LTC --report laptop.report.json

   # 2. Multichannel interface: music on outputs 1-2, LTC on output 3
   tc-probe play --device <n> --map L,R,LTC --report multichannel.report.json

   # 3. As test 2, with a cable from output 3 to input 1 and from output 1 to input 2
   tc-probe play --device <n> --map L,R,LTC --loopback-device <m> --loopback-ltc 1 --loopback-click 2 --report loopback.report.json
   ```

   Test 3 is the one that proves the timecode: the probe listens to its own LTC, checks
   that every frame arrives in order, and measures the click against the frame edges.
   Five seconds in, it prints how many LTC frames and clicks it has heard. If either is
   zero, stop with `Ctrl+C`, check the cables and raise the input gain (the click leaves
   the output at -6 dBFS and must come back above -20 dBFS), then start again. On macOS
   the terminal asks for microphone access the first time; allow it.

   Tests 1 and 2 have no cable back, so their verdict rests on the audio system's own
   error reports and on callback timing. Listen as well: a dropout is a gap in the buzz.

   If you have a real LTC receiver (a lighting console or its onPC software with a
   timecode input), feed it the LTC output during test 2 and write down in words what
   it does: does it lock, does it hold for the whole ten minutes, does any frame jump?

5. **Send back the three report files** from each machine, with your notes on the
   receiver. Each run ends with a line such as `verdict: PASS`; a `FAIL` lists why.

`Ctrl+C` stops a test early and still writes the report. `tc-probe play --help` lists
the other options (frame rate, start timecode, sample rate, LTC level, a WAV file as
the music).

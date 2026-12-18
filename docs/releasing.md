# Releasing Cuebo

A release starts when a tag such as `v0.1.0` is pushed. The *Release* workflow
(`.github/workflows/release.yml`) then:

1. checks that the tag matches the version in every file that carries one, and that
   `CHANGELOG.md` has a section for that version;
2. builds the installers on the same four machines as CI: Windows x64, macOS Apple
   silicon, macOS Intel and Linux x64 (`.exe`, `.msi`, `.dmg`, `.deb`, `.rpm`);
3. creates a **draft** release named `Cuebo <version>`, marked as a **pre-release**, with
   the installers, a `SHA256SUMS.txt` file, and the changelog section as its description.

Nothing is published by the workflow. Every release is a pre-release while Cuebo has not
been tried on real Windows, Mac and Linux machines (`--prerelease` in the workflow): GitHub
does not show it as *Latest*. Once it has, drop `--prerelease` from the workflow. The
installers have no code-signing certificate:
the Windows ones are unsigned and the macOS ones are signed ad hoc only, with no
Developer ID or notarization (see the design, section 11); say so in the release text.

## Steps

Use `0.1.0` and the date you tag below; change them for later releases.

1. **Changelog.** In `CHANGELOG.md`, rename `## [Unreleased]` to `## [0.1.0] - <date>`
   (for example `2026-12-20`), where the date is the day of the tag in step 4, and put a
   new, empty `## [Unreleased]` above it. At the bottom, point `[Unreleased]` at
   `https://github.com/nautiam/cuebo/compare/v0.1.0...HEAD` and add
   `[0.1.0]: https://github.com/nautiam/cuebo/releases/tag/v0.1.0`. Update the
   sentence at the top that says Cuebo has no release yet. Update the *Status* section of
   `README.md` and `README.vi.md` (the sentence that says there is no release yet) and the
   phase 1B line of `docs/roadmap.md`.

2. **Versions.** The version must be the same in `app/package.json`,
   `app/src-tauri/tauri.conf.json`, and the `version` of every crate (`crates/*/Cargo.toml`
   and `app/src-tauri/Cargo.toml`). Check them, and the changelog section, with the
   script the workflow runs:

   ```
   scripts/check-version.sh v0.1.0 --notes /tmp/release-notes.md
   ```

   It names every file that does not match. Read `/tmp/release-notes.md`: that is the
   text the draft release will carry. After changing a crate's version, run
   `cargo check --workspace` so that `Cargo.lock` follows, and commit it too.

3. **Commit and merge into `main`.** Commit the changes on a branch, run the checks in
   `CLAUDE.md`, check that `node scripts/third-party-notices.mjs --check` passes, and merge
   into `main`. Wait for CI on `main` to pass.

4. **Tag `main` and push the tag.**

   ```
   git switch main
   git pull
   git tag -a v0.1.0 -m "Cuebo 0.1.0"
   git push origin v0.1.0
   ```

5. **Wait for the workflow.** Open the repository's *Actions* tab and follow the
   *Release* run for the tag. If the version check fails, nothing is built: delete the
   tag (`git push origin :refs/tags/v0.1.0` and `git tag -d v0.1.0`), fix the files, and
   start again from step 3. If a later job fails after the draft was created, delete the
   draft on the *Releases* page before re-running the workflow.

6. **Try the installers.** Publish only once CI on `main` is green and the project owner
   has downloaded the installers from the draft, checked them against `SHA256SUMS.txt`,
   installed them and opened Cuebo with each. The hardware checklist does not hold the
   release back: run `docs/hardware-checklist.md` on Windows, macOS (both kinds of Mac if
   possible) and Linux afterwards, and keep the filled-in checklists with the release.

7. **Publish.** On the *Releases* page, edit the draft, check that **Set as a pre-release**
   is ticked, read the text once more, and publish it. While the installers are not signed,
   paste this at the top of the text:

   ```markdown
   > **These installers are not signed.** Windows and macOS warn the first time Cuebo is
   > opened. Check each download against `SHA256SUMS.txt` first (`Get-FileHash` in
   > PowerShell, `shasum -a 256` on macOS, `sha256sum` on Linux).
   >
   > - **Windows:** SmartScreen says it protected your PC. Choose **More info**, then
   >   **Run anyway**.
   > - **macOS 15 and later:** open the `.dmg` and drag Cuebo to Applications, then open
   >   Cuebo once: it is refused. Go to **System Settings > Privacy & Security**, find the
   >   message about Cuebo and click **Open Anyway**, then confirm.
   > - **macOS 11 to 14:** Control-click (right-click) Cuebo in Applications, choose
   >   **Open**, then **Open** again.
   > - **Any macOS version**, in Terminal instead:
   >   `xattr -d com.apple.quarantine /Applications/Cuebo.app`
   >
   > The same steps are in the README, under
   > [Try it](https://github.com/nautiam/cuebo#try-it).
   ```

## Before the first public release

These are done once, before `0.1.0` is published:

- **Trademark search for the name Cuebo.** The name was chosen without one (design,
  section 12). Search the trademark registers where Cuebo will be offered (for example
  WIPO Global Brand Database, USPTO, EUIPO) for music, lighting and show-control
  software, and look for software of the same name.
- **Signing.** The project owner decided on 2026-12-17 that the first release goes out
  unsigned, with the note of step 7. Signing it later needs a code-signing certificate for
  Windows, and an Apple Developer ID with notarization for macOS. Both are for the project
  owner to get.

## After 0.1.0

`0.1.0` is a pre-release and does not wait for these; they are run with the
[hardware checklist](hardware-checklist.md), before the release is marked as no longer a
pre-release:

- **Run `tc-probe` on real Windows and macOS machines** (design, section 9, phase 0),
  as described in `docs/tc-probe.md`. It confirms that the audio output opens the
  channels asked for and stays glitch-free, which the app relies on.

Also left for after 0.1.0 (see the [roadmap](roadmap.md), *After the first release*):

- **No AppImage in 0.1.0.** The Linux downloads are the `.deb` and the `.rpm`.
- **Code signing**, as in *Signing* above.
- **Only one Cuebo window open at a time**, so that a second start opens the file in the
  window already open.
- **Real-time priority for the timecode threads on macOS.**

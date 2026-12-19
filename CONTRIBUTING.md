# Contributing to Cuebo

Issues and pull requests are on GitHub: <https://github.com/nautiam/cuebo>.

Before you start, read [docs/development.md](docs/development.md) for the setup and
[docs/architecture.md](docs/architecture.md) for how the parts fit together.

## What to send

- **A bug:** what you did, what you expected, what happened, your operating system, and
  the project file if it is needed to reproduce the problem.
- **A difference from CuePoints that gets in your way:** check
  [docs/known-differences.md](docs/known-differences.md) first. Some are deliberate;
  an assumed default is cheap to change.
- **A change:** a branch named `feat/…` or `fix/…` cut from `main`, sent as a pull
  request. For anything larger than a small fix, open an issue first, so the work is
  not wasted if it does not fit the [roadmap](docs/roadmap.md).

## The project owner's rules

These three sections (commits, comments, checks) are the owner's rules. They are also
in [CLAUDE.md](CLAUDE.md), which is the copy that counts if the two ever differ.

### Commits

- Sign every commit off with `git commit -s`. The `Signed-off-by:` line states that you
  have the right to submit the change under the project's licence, GPL-3.0-or-later.
- Commit messages are in Vietnamese, in the form `feat: …`, `fix: …`, `docs: …`,
  `test: …`, `perf: …`, `refactor: …` or `chore: …`, with an optional scope such as
  `feat(timecode): …`.
- No `Co-Authored-By:` line and no line crediting an AI tool.
- Branches are merged into `main` with `git merge --no-ff --signoff` and the message
  `Merge nhánh <branch>: <summary>`.

### Comments

- Few comments. Write one only when the reason is not obvious from the code.
- Do not describe what the code does: the names already say that. No doc comment on
  every function.
- Keep each comment to a line or two.

### Checks

Run these before you commit; CI runs the same on Windows, macOS and Linux.

```
pnpm --dir app check
pnpm --dir app test
pnpm --dir app build
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
```

`pnpm --dir app build` comes before the cargo commands: the desktop shell embeds
`app/dist` when it is compiled. On a Linux machine without the audio packages, add
`--no-default-features` to the last two cargo commands; without Tauri's packages, add
`--exclude cuebo` to them too (see
[docs/development.md](docs/development.md#on-a-linux-machine-without-the-system-packages)).

## How the code has been written so far

Not rules handed down, but what every change so far has done. A change that follows
them is easier to accept.

- The test is written first and seen to fail. A fix comes with the test that
  reproduces the bug.
- Code and comments are in English.
- Every string a person sees goes in both `app/src/i18n/en.json` and
  `app/src/i18n/vi.json`. A test fails when the two files do not have the same keys.
  Vietnamese words follow the [glossary](docs/vi/thuat-ngu.md), with tone marks in the old
  style (xóa, hủy).
- A button or menu item named in a guide is written in **bold**, exactly as the interface
  writes it; a test checks that it is one.
- A new dependency comes with its reason.
- A change a person using Cuebo would notice gets a line under *Unreleased* in
  [CHANGELOG.md](CHANGELOG.md), and an update to the user guide in both languages
  ([English](docs/user-guide.md), [Tiếng Việt](docs/vi/huong-dan-su-dung.md)).

## Staying clear of CuePoints

This one comes from the project's design and is not negotiable: an open-source project
must not create legal risk for the people who contribute to it.

Cuebo follows the screen layout, the workflow and the default shortcuts of CuePoints so
that its users can work at once. It takes nothing else. Do not bring in:

- the name "CuePoints" or the word "CuePoint" for anything in the product (Cuebo says
  "cue");
- its logo, icons, images or colour palette;
- wording from its documentation;
- its code or its installer files.

Describe its behaviour in your own words, and name the public page you read it from.
A place where its documentation is silent and you had to choose goes into
[docs/known-differences.md](docs/known-differences.md).

# Working on Fjor: rules for collaborators (human or AI)

Paste this into your assistant's system prompt or CLAUDE.md, or read it
before your first change.

You are working on **Fjor** (`fjor`), a web browser written in Rust on gpui
(through gpui-kit) and Servo. It is the second piece of the Feather suite of
tools that must stay **ultra-light, fast and modular**. Every rule below
serves those three words. When a rule and a shortcut disagree, follow the
rule; when a rule seems wrong for a case, say so and explain why instead of
quietly breaking it.

## 1. Goals and constraints

- Daily personal use, on Linux, macOS, Windows, and every 42 school machine.
- 42 machines: no sudo, a 15 GB home that follows the user (keep installs
  small), `/goinfre` is a local, wiped cache (fine for build output, never
  for anything the installed app needs).
- Faster and cleaner than mainstream browsers, not bigger: fewer features
  done well beats many features done half. Built-in ad/tracker blocking,
  split panes, and custom search bangs are core v1 features.
- Everything customizable: interface layout (`feather`, `classic`,
  `sidebar`), tab modes (`normal`, `compact`, `collapsed`), shortcuts,
  themes (compatible with Feather's TOML themes), presets, settings. Every
  setting is editable both in its file and in the interface.
- Minimal interface: no icon column, no menus; everything reachable from the
  command/URL palette and shortcuts.

## 2. Lightness and speed

- **No new dependency without a reason you can write in one sentence.**
  Prefer the standard library, then crates already in `Cargo.lock`, then the
  system's own tools (e.g. blocklist updates use the system `curl` instead
  of bundling an HTTP/TLS stack in the UI binary).
- Pin versions of fast-moving crates (`gpui-kit = "=0.11.0"`,
  `servo = "=0.8.0"`). A patched dependency lives in `vendor/` with its
  patch and a note in `vendor/PATCHES.md`.
- Measure, don't guess. `fjor --bench` and `tools/bench.py` check the
  targets in `docs/DESIGN.md` (startup, scroll fps, input p99, ad-block
  lookup, memory). A change that can affect rendering or input gets measured
  before and after.
- Nothing heavy on the UI thread: Servo runs in its isolated child process
  (`fjor-renderer`), and file I/O beyond tiny files, blocklist downloads,
  and history persistence run on background threads or tasks.
- Work only when something changed: debounce session saves and resizes,
  compare before writing, drop superseded `RenderImage` textures from GPUI's
  atlas, redraw only on notify.
- Never write into the user's folders behind their back.

## 3. Modularity

- One module, one concern, with a top-of-file comment saying what it does
  and why: `config.rs`, `bangs.rs`, `adblock.rs`, `session.rs`, `history.rs`,
  `bookmarks.rs`, `cli.rs`, `instance.rs`, `layout.rs`, `skin.rs`,
  `palette.rs`, `settings_page.rs`, `engine/{mod,ipc,fake}.rs`,
  `viewport.rs`, `protocol/`, `renderer/`.
- Keep logic in plain functions over plain data, testable without a window
  (`bangs::resolve_input`, `adblock::Blocker::is_blocked`,
  `session::SplitNode::prune`, `cli::parse`, `instance::pick_window`). The
  UI layer is thin and calls them.
- Data-driven extension points: themes are files, presets are files,
  shortcuts are files, search bangs live in TOML, ad-block rules live in
  text lists.
- App-wide state goes in gpui globals with one clear owner; per-window state
  stays in the browser workspace.
- Wrap third-party components instead of forking them.

## 4. Configuration and state

- Files are the source of truth: `settings.toml`, `keymap.toml`,
  `themes/*.toml`, `presets/*.toml` in the config folder. The interface
  edits them with `toml_edit`, keeping the user's comments.
- Hot reload: changes to these files apply within half a second. A mistake
  keeps the last valid config and shows a one-line error (with file and
  line) in the status bar.
- Every key is optional; defaults live in code and in the commented default
  file written on first launch.
- State that is not a setting (sessions, history, logs, blocklist caches)
  lives in the state or data folder, never in the config folder.
- Overrides for tests and experiments: `FJOR_CONFIG_DIR`, `FJOR_STATE_DIR`,
  `FJOR_DATA_DIR`. Use them; never run experiments against the user's real
  folders.

## 5. Code style

- Rust 2024, `cargo fmt` style, wide lines (up to ~120) when it reads better.
- Comments say **why**, in plain English, as full sentences. Doc comments on
  every public item and every non-obvious private one. No comment that only
  repeats the code.
- Names are whole words (`active_tab_id`, not `act_tb`). Functions do one
  thing; when a function needs a paragraph of explanation, split it.
- Errors: `Result` with messages a user can act on (French when shown to the
  user). Never `unwrap()` on anything that can fail at runtime outside tests.
- Platform differences behind `cfg!`/`#[cfg]`, with a working fallback (or an
  explicit "not on Windows yet" in docs) rather than a compile error.
- Language split: **code, comments, commit messages in English; everything
  the user reads (UI, status bar, README, settings file comments) in
  French.**

## 6. Tests

- Every behavior change comes with a test; every bug fix with a test that
  failed before the fix.
- Test names are sentences describing the behavior:
  `a_bang_rewrites_query_to_target_engine`,
  `a_preset_replaces_only_the_keys_it_sets`.
- UI behavior: headless gpui tests (`#[gpui_kit::test]`, `add_window_view`,
  `simulate_keystrokes`). **No glob import (`use super::*` pulling in
  `gpui_kit::*`) in test modules**: gpui's `test` macro shadows `#[test]`.
  Import names explicitly.
- External programs and Servo are faked in unit/UI tests via
  `engine::fake::FakeWebEngine`. Tests never download, never read the user's
  config or state, and never hit the external network. Real Servo tests
  against a local `127.0.0.1` server are `#[ignore]` integration tests.
- Run the whole suite before every commit and make sure it **compiles and
  passes**; a piped command that hides a failure does not count.

## 7. Verifying and reporting

- Tests are not enough for anything visible: run the release binary and
  look. Screenshots capture only your own Fjor window (by PID, see
  `tools/dev/screenshot.py`, at least 3 s after launch); never capture or
  touch anything else on the screen.
- Report what really happened: what was checked, how, and what was not
  (and why). Wrong estimates and mistakes are said plainly with the fix.
- Clean up only what you created, by exact name (never `rm *.sock` in a
  shared folder).
- Ask before downloading anything, installing outside the project, or doing
  anything hard to undo. Never use sudo.

## 8. Shortcuts and interface

- Default shortcuts follow browser + Feather conventions; `mod` means Cmd on
  macOS, Ctrl elsewhere.
- Before choosing a key, check desktop conflicts (GNOME takes ctrl-alt-arrows,
  ctrl-shift-alt-arrows, alt-`, super-`, ctrl-alt-t) and that it is doable
  with one hand. Every action is remappable in `keymap.toml` and from the
  settings page, and appears in the palette with its shortcut.
- Settings must apply at window creation, not only on change.
- Colors come from theme tokens, never hard-coded; check contrast (selection
  and highlighted rows must be clearly visible).

## 9. Documentation

- `docs/DESIGN.md` is the source of truth for decisions: what, why,
  alternatives rejected, measurements, with dates. Update it in the same
  commit as the change.
- `README.md` is the user guide, in French, short sentences, plain words, no
  jargon: what it does, how to use it, where files go.
- Anything a user must know (a file written somewhere, a download size, a
  limitation) is in the README.

## 10. Git and CI

- Small commits, one subject each. Message: a summary line under ~70
  characters, a blank line, then what changed and why, in English.
- Commit under the human author's own git identity; no AI co-author
  trailers.
- CI builds Linux (ubuntu-22.04, for older glibc on 42 machines), a universal
  macOS binary and Windows, and runs the tests on Linux. Keep all three
  green.
- Never commit build output, `graphify-out/`, or anything from a user's
  config or state folder.

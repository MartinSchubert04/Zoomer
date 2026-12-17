# CLAUDE.md

Zoomer: live screen zoom for Windows, inspired by [boomer](https://github.com/tsoding/boomer). Hold
Ctrl+Shift+Alt and scroll (or pinch on a touchpad) to zoom the real screen; let go and it returns to 1x. A tray app in Rust on raw
Win32 (`windows` crate, no UI framework), with the zoom done by Windows' Magnification API.

## Where each decision lives

| Question | File |
|---|---|
| What boomer does, the plan, discarded alternatives, what's pending | `docs/PLAN.md` |
| Controls, settings, install | `README.md` |
| Look of the settings window (colors, type, components) | `DESIGN.md` |
| What each module does | header comment of each file in `src/` |

## Commands

```powershell
cargo test                                 # pure logic: view math, config, update parsing
cargo build                                # debug build (never copies itself to Programs)
.\target\debug\zoomer.exe --selftest       # checks Magnification API, hooks and cursor without touching the screen
.\target\debug\zoomer.exe --preview-settings   # debug only: opens just the settings window (no hooks, no zoom, nothing saved)
.\target\debug\zoomer.exe --preview-shot       # debug only: covers the primary monitor with a 2x screenshot zoom for 3 s
```

Before calling a change done: `cargo test` and `cargo build` with no errors or warnings. Don't run the
app itself to test unless asked: it installs global hooks and zooms the screen the user is looking at.
Martin tests the published build; ask him to try what changed.

## Versions: commit, tag and push

Every finished fix or feature (tests and build green) gets published without waiting to be asked:
bump the version, commit, tag, and push `main` and the tag. The tag builds `zoomer.exe` in CI and
publishes it with `latest.json`; installed copies update themselves from it within 30 minutes.

- **Which number goes up** (semver, `MAJOR.MINOR.PATCH`):
  - `x.y.Z` (patch): fixes and small tweaks to something that already existed.
  - `x.Y.0` (minor): something new that can be used (an option, a key, a mode), without breaking
    anything.
  - `X.0.0` (major): breaks something that already exists (config format without a migration,
    removing a feature, changing the update channel). Ask before bumping it.
- **Where the version lives**: `Cargo.toml` and the `zoomer` entry in `Cargo.lock` (CI refuses a tag
  that doesn't match `Cargo.toml`).
- **Commit**: `vX.Y.Z: <summary>` in Spanish, a blank line, then one line per change in Spanish, ending
  with the version (see `git log`). Tag `vX.Y.Z` on that commit. No `Co-Authored-By` trailer.
- Changes that are neither a fix nor a feature (docs, this file, CI tweaks) are committed and pushed
  without a tag.

## Structure

```
src/
  main.rs        startup: single instance, copy to %LOCALAPPDATA%\Programs\Zoomer, hidden window, message loop
  app.rs         state and per-tick logic: zoom session, glide, flashlight, freeze, setting commands, updates
  input.rs       low-level keyboard/mouse hooks: decide what to swallow, accumulate wheel/drag, post messages
  touchpad.rs    precision touchpad over Raw Input: two-finger pinch and slide, with tests
  view.rs        pure view math (zoom at cursor, clamp, follow), with tests
  mag.rs         Magnification API wrapper (+ the undocumented smoothing switch)
  overlay.rs     flashlight shade, freeze window and the touchpad gesture shield
  settings.rs    settings window (Direct2D + DirectWrite over Acrylic), key recording, tooltips
  shot.rs        "Zoom only this monitor": zoom drawn from a screenshot in a topmost window (Direct2D)
  tray.rs        tray icon, small right-click menu, notifications
  ticker.rs      animation clock thread (sleeps when not zoomed)
  update.rs      self-update from GitHub Releases (WinHTTP + BCrypt SHA-256), with tests
  config.rs      %APPDATA%\Zoomer\config.ini, with tests
  autostart.rs   HKCU Run entry
  log.rs         %APPDATA%\Zoomer\zoomer.log
.github/workflows/build.yml   tests on main/PR, warms the release cache on main, publishes on vX.Y.Z tags
```

## Project rules

- **Light above all.** No UI framework, no async runtime, no HTTP or JSON crates: Windows already has
  WinHTTP, BCrypt, GDI, Direct2D and DirectWrite. A new dependency needs a reason that Win32 can't cover. Idle CPU must stay
  at 0 (the ticker parks when there is no zoom).
- **Hooks answer fast.** `input.rs` only decides swallow/pass and posts a message; anything slow goes
  in `app.rs`. Windows silently drops a low-level hook that times out.
- **Never hold the app borrowed across a modal loop** (menu, message box): hooks and ticks keep
  arriving. The settings window never touches the app: it keeps a copy of the config to draw and
  posts each change as `WM_Z_SETTING`; `main.rs` applies it and calls `settings::refresh`.
- **Only swallow input while it's ours.** Keys like E, Z or Esc are intercepted only during a zoom
  session, so the shortcut doesn't break other apps' Ctrl+Shift+F or Ctrl+Shift+Z.
- **Defaults behave like boomer; improvements are opt-in** from the settings window.
- Docs in English; code comments in Spanish; interface text in English, literal.
- **Rust disk space.** `--release` only to publish or check the binary size. When done testing a task
  that compiled, `cargo clean` before the push that publishes it.

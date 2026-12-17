# Plan

## What boomer does (the starting point)

[boomer](https://github.com/tsoding/boomer) (Nim, Linux X11 only) is a "launch, look, quit" program:
the window manager runs it from a hotkey, it takes one `XGetImage` screenshot, opens a fullscreen
override-redirect GLX window and draws the screenshot as a texture through a camera.

- Scroll or `=`/`-` zooms around the cursor (`scalePivot`), with inertia: each notch adds speed to the
  scale and `scale_friction` slows it down.
- Left drag pans; on release the view glides and `drag_friction` stops it.
- `f` toggles a flashlight (darkens everything except a circle around the cursor), Ctrl+scroll sizes it.
- `m` mirrors, `0` resets, `r` reloads `~/.config/boomer/config`, `q`/Esc quits.
- Build flags: `-d:live` re-captures every frame, `-d:mitshm` speeds that up, `-d:select` tracks one
  window.

## What Zoomer does instead

A resident tray app with hold-to-zoom on the live screen: hold the shortcut and scroll, let go and it
returns to 1x. Windows first.

**Zoom through the Magnification API** (`MagSetFullscreenTransform`), not by drawing: DWM magnifies the
real screen on the GPU, so content stays live, the binary stays tiny and idle CPU is zero. Input is read
with low-level hooks, which swallow the wheel (so the app under the cursor doesn't also zoom) and, during
a zoom, the drag.

Discarded:

- **Boomer's approach on Windows** (capture + own fullscreen D3D/GL window): a still image, more code,
  more memory. Kept only as the optional "freeze" mode, done cheaply: a window showing a capture that
  the Magnification API zooms like anything else.
- **Desktop Duplication + own rendering for live zoom**: clicks would land in the wrong place under a
  click-through window; the Magnification API keeps the cursor and clicks consistent for free.
- **Tauri/winit/wgpu**: far heavier than what a tray icon, a settings window and two plain windows
  need. The settings window is drawn with Direct2D and DirectWrite, which ship with Windows.

## Done in 0.1.0

- Hold-to-zoom around the cursor, release to return (animated or instant), drag to pan with glide.
- Flashlight (F, `+`/`-`), freeze mode, pin key, follow cursor at edges, even (multiplicative) zoom
  steps, smoothing switch, configurable shortcut, speed and max zoom; all from the tray menu.
- Self-copy to `%LOCALAPPDATA%\Programs\Zoomer`, start with Windows, single instance.
- Self-update from GitHub Releases (`latest.json` + SHA-256), applied when not zooming.

## Done in 0.3.0

- Settings window (left click on the tray icon) instead of the settings in the tray menu: two
  columns, Acrylic, the Neovim look from Ethereon (see `DESIGN.md`). The right-click menu keeps only
  Settings, Pause and Exit.
- The shortcut is recorded by pressing it: any combination of Ctrl, Shift, Alt and Win.
- The action keys (flashlight, bigger, smaller, keep the zoom) are recorded too; the flashlight
  moved from F to E. Assigning a key that another action uses swaps them.
- Flashlight darkness in the window (60 to 90 %).

## Done in 0.4.0

- **Zoom only this monitor** (`screenshot_zoom`, `src/shot.rs`): boomer's approach as an option. A
  capture of the monitor under the cursor, drawn zoomed with Direct2D in a topmost window; moving the
  cursor to another monitor ends it. Tooltips in the settings window.

Findings that led to it (tested with ffmpeg's three Windows capture methods while zoomed 2×):

| Capture method | Who uses it | Sees the Magnification API zoom | Sees Zoom only this monitor |
|---|---|---|---|
| GDI (`gdigrab`) | older apps | yes | yes |
| Desktop Duplication (`ddagrab`) | OBS display capture (default) | yes | yes |
| Windows Graphics Capture (`gfxcapture`) | Chromium: Meet, the new Teams, Discord | **no** | yes |

- The full-screen transform zooms **the whole desktop**: with 2× at the primary's center, the left
  monitor showed a zoomed piece of the primary and the wallpaper. It can't be limited to one monitor.
- The windowed magnifier control (`MagSetWindowSource`, what ZoomIt's live zoom uses) came out as a
  flat grey rectangle with both Windows Graphics Capture and Desktop Duplication, so it's not a way to make a live zoom shareable.
- A live zoom that is also shareable would need to capture a window with Windows Graphics Capture and
  draw it zoomed: only that window, and clicks wouldn't land where they look. Not done.

## Done in 0.5.0

- **Touchpad** (`src/touchpad.rs`): with the shortcut held, a two-finger pinch zooms and a two-finger
  slide pans. The first 2 mm decide which one it is, until a finger lifts.
- The low-level mouse hook isn't expected to see precision touchpad gestures: Windows sends them to the
  window under the cursor. So the contacts are read with Raw Input (HID usage page 0x0D, usage 0x05,
  `RIDEV_INPUTSINK`) and measured in millimeters.
- Raw Input can't swallow anything, so a small invisible window (`Shield`) sits under the cursor from
  the moment two fingers touch until the shortcut is released, to take the gesture instead of the app.

## Done in 0.5.1

- **The zoom survives lifting the fingers.** It went away at the end of each pinch, although nothing in
  the code ends a session then. Likely cause, not confirmed: Windows simulates Ctrl + wheel for the
  pinch and its Ctrl release makes `GetAsyncKeyState` report Ctrl as up while it's still held. After a
  pinch the session now ends when every shortcut key is up, not the first one (`input::held`).

## To verify with real use

- **Pinching several times** with the shortcut held must keep adding zoom. If it still goes away, log
  the keyboard hook events (with their injected flag) during a pinch.
- **Touchpad shield.** Pinching over a browser must not also zoom the page. If it does, the window
  under the cursor is being chosen before the shield appears, and it has to show up with the shortcut
  instead of with the second finger.
- **Multiple monitors.** The math assumes the fullscreen transform maps screen point `p` to content
  `offset + p / scale` across the whole desktop (origin at the primary monitor), and keeps the view
  inside the monitor under the cursor. Martin's setup has a 1920×1080 monitor left of a 2560×1440
  primary: check zooming on each.
- **Elevated windows.** Low-level hooks of a non-elevated process don't see input aimed at an
  administrator window, so the shortcut won't work over one.
- **Pan granularity at high zoom**: the API takes whole-pixel offsets, so at 16× a pan step is 16 screen
  pixels.

## Pending

- **Zoom level indicator ("3.0×")**: everything on screen is magnified, including Zoomer's own windows,
  so an overlay label comes out pixelated at high zoom. Needs a different approach (for example a
  UIAccess build, which must be signed and installed in Program Files).
- **Signed releases**: the update trusts HTTPS to github.com plus the SHA-256 in `latest.json`. An
  Ed25519 signature with the private key as an Actions secret would also cover a compromised release.
- **Mirror** (boomer's `m`): the Magnification API has no negative scale; would need the freeze window
  to draw the capture flipped.
- Linux: X11 could reuse boomer's approach; Wayland blocks global hooks and free capture.

# Zoomer

Live screen zoom for Windows. Hold **Ctrl+Shift+Alt** and scroll to zoom into whatever is under the
cursor; let go and the screen goes back to normal. Inspired by
[boomer](https://github.com/tsoding/boomer) by Tsoding.

Unlike boomer, which takes a screenshot and lets you navigate it, Zoomer zooms the live screen through
Windows' Magnification API (the one behind the Magnifier app), so videos and typing keep moving. It
sits in the tray, weighs about 400 KB and uses no CPU while you are not zooming.

## Install

Download `zoomer.exe` from the [latest release](https://github.com/MartinSchubert04/Zoomer/releases/latest)
and open it. It copies itself to `%LOCALAPPDATA%\Programs\Zoomer\`, starts with Windows and updates
itself when a new release is published. No administrator rights needed.

Windows may warn that the app is from an unknown publisher (the exe is not signed): choose
**More info → Run anyway**.

## Controls

| Control | What it does |
|---|---|
| Ctrl+Shift+Alt + scroll | Zoom in and out around the cursor |
| Let go of any of them | Back to normal |
| Ctrl+Shift+Alt + drag with the left button | Move around while zoomed |
| Ctrl+Shift+Alt + F (while zoomed) | Flashlight: darkens everything except a circle around the cursor |
| Ctrl+Shift+Alt + `+` / `-` (while zoomed) | Flashlight size |
| Ctrl+Shift+Alt + Z (while zoomed, if enabled) | Keep the zoom after letting go; Esc or Ctrl+Shift+Alt+Z again ends it |

Keys are only intercepted during a zoom, so other apps keep their own shortcuts. The shortcut can be changed in the menu.

## Settings

Everything is in the tray icon's menu (left or right click):

| Setting | Default | |
|---|---|---|
| Shortcut | Ctrl+Shift+Alt | Also Ctrl+Shift, Ctrl+Alt or Ctrl+Win |
| Zoom speed | Normal | Slow, Normal, Fast |
| Max zoom | 16× | 4×, 8×, 16×, 32× |
| Flashlight size | Medium | Small, Medium, Large |
| Even zoom steps | Off | Each notch multiplies the zoom instead of adding a fixed amount (boomer adds) |
| Smooth pixels | Off | Bilinear smoothing instead of sharp pixels |
| Glide after drag | On | The view keeps sliding after a drag, like boomer |
| Animate zoom out | On | A short animation back to 1× instead of a jump |
| Follow cursor at edges | Off | The view moves when the cursor reaches the edge |
| Ctrl+Shift+Alt+Z keeps the zoom | Off | Pin the zoom for presenting |
| Freeze screen while zoomed | Off | Zoom into a still capture, like boomer |
| Start with Windows | On | |
| Update automatically | On | Checks GitHub at startup and every 30 minutes |

The menu writes `%APPDATA%\Zoomer\config.ini`. **Open config file** opens it for values the menu
doesn't offer (for example `flashlight_radius = 260` or `flashlight_darkness = 0.6`); hand edits are
picked up on the next zoom. Problems are logged to `%APPDATA%\Zoomer\zoomer.log`.

## Build

```powershell
cargo test
cargo build --release              # target\release\zoomer.exe
.\target\release\zoomer.exe --portable   # run from there without copying itself
```

Releases are built by GitHub Actions when a `vX.Y.Z` tag is pushed (`.github/workflows/build.yml`).

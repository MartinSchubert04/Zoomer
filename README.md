# Zoomer

Live screen zoom for Windows. Hold **Ctrl+Shift+Alt** and scroll (or pinch on a laptop's touchpad) to
zoom into whatever is under the cursor; let go and the screen goes back to normal. Inspired by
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
| Ctrl+Shift+Alt + pinch on the touchpad | The same: spread two fingers to zoom in, bring them together to zoom out |
| Let go of any of them | Back to normal. After a pinch, once you let go of all of them: lift your fingers and pinch again as many times as you need |
| Ctrl+Shift+Alt + drag with the left button, or slide two fingers on the touchpad | Move around while zoomed |
| Ctrl+Shift+Alt + E (while zoomed) | Flashlight: darkens everything except a circle around the cursor |
| Ctrl+Shift+Alt + `+` / `-` (while zoomed) | Flashlight size |
| Ctrl+Shift+Alt + Z (while zoomed, if enabled) | Keep the zoom after letting go; Esc or Ctrl+Shift+Alt+Z again ends it |

Keys are only intercepted during a zoom, so other apps keep their own shortcuts. The shortcut and
every key can be changed in the settings.

The touchpad gestures need a precision touchpad, which nearly every Windows 10 and 11 laptop has
(Settings → Bluetooth & devices → Touchpad shows gesture options if it is one). **Zoom speed** also sets
how much a pinch zooms.

## Settings

Click the tray icon to open the settings; click outside or press Esc to close them. Right click
gives a small menu with Settings, Pause and Exit.

| Setting | Default | |
|---|---|---|
| Hold to zoom | Ctrl+Shift+Alt | Click the field and press any combination of Ctrl, Shift, Alt and Win |
| Flashlight, Bigger / Smaller flashlight, Keep the zoom | E, `+` / `-`, Z | Click the field and press a key; it is used together with the shortcut. A key already in use by another action swaps with it |
| Zoom speed | Normal | Slow, Normal, Fast |
| Max zoom | 16× | 4×, 8×, 16×, 32× |
| Zoom only this monitor | Off | Zooms a screenshot of the monitor you're on, like boomer: people you share your screen with can see it and other monitors stay as they are, but the image doesn't move and clicks are blocked while zoomed. Moving the cursor to another monitor ends the zoom |
| Even zoom steps | Off | Each notch multiplies the zoom instead of adding a fixed amount (boomer adds) |
| Smooth pixels | Off | Bilinear smoothing instead of sharp pixels |
| Glide after drag | On | The view keeps sliding after a drag, like boomer |
| Animate zoom out | On | A short animation back to 1× instead of a jump |
| Follow cursor at edges | Off | The view moves when the cursor reaches the edge |
| Freeze screen while zoomed | Off | Zoom into a still capture, like boomer |
| Key to keep the zoom | Off | Enables the Keep the zoom key, for presenting |
| Flashlight size | Medium | Small, Medium, Large |
| Flashlight darkness | 80% | 60% to 90% |
| Start with Windows | On | |
| Update automatically | On | Checks GitHub at startup and every 30 minutes |
| Pause zooming | Off | Not saved: Zoomer starts unpaused |

Hovering a setting shows what it does.

### Screen sharing and multiple monitors

The normal zoom is done by Windows (the same as the Magnifier app), which zooms the whole desktop at
once: with two monitors, the other one zooms too. Meet, Teams and Discord capture the screen before
that zoom is applied, so people watching your shared screen don't see it (apps that capture with GDI
or Desktop Duplication, like OBS's default display capture, do). **Zoom only this monitor** draws the
zoom in Zoomer's own window from a screenshot instead, so it shows up in any screen share.

Settings are saved to `%APPDATA%\Zoomer\config.ini`, which can also be edited by hand for values
the window doesn't offer (for example `flashlight_radius = 260`); hand edits are picked up on the
next zoom. Problems are logged to `%APPDATA%\Zoomer\zoomer.log`.

## Build

```powershell
cargo test
cargo build --release              # target\release\zoomer.exe
.\target\release\zoomer.exe --portable   # run from there without copying itself
```

Releases are built by GitHub Actions when a `vX.Y.Z` tag is pushed (`.github/workflows/build.yml`).

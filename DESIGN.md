# Zoomer design

The only screen is the settings window. It uses the **Neovim theme from Ethereon**: near black, neutral
greys, everything in a mono font, and color only for states. On top of that it is translucent: the
window is Windows 11 Acrylic and the background is painted with alpha, like Ethereon's opacity.

## Atmosphere

A small, quiet panel that looks like it belongs next to a terminal. No decoration and no icons: text,
thin lines and a few controls.

## Colors and roles

All colors are constants at the top of `src/settings.rs`, by role:

| Role | Value | Use |
|---|---|---|
| `BG` | `#0c0c0c` at 70 % over Acrylic (opaque without Acrylic or with transparency off) | Window |
| `PANEL` / `PANEL_2` | `#131313` / `#1b1b1b` | Segmented controls and key fields / switch track when off |
| `LINE` / `LINE_STRONG` | `#262626` / `#3a3a3a` | Separators and control borders / window border and button borders |
| `TEXT` / `TEXT_2` / `TEXT_3` | `#d4d4d4` / `#9a9a9a` / `#626262` | Labels / section titles and secondary text / version |
| `ACCENT` / `ACCENT_INK` | `#d0d0d0` / `#0c0c0c` | Selected segment, switch on, focus ring, recording field |
| `OK` / `WARN` / `DANGER` | `#98c379` / `#d9bc6e` / `#e06c75` | "Up to date" / "paused" / "Could not check" |
| Hover | white at 5 % (10 % while pressed) | Rows, segments, buttons |

## Typography

One mono font, the first one installed of JetBrains Mono, Cascadia Mono and Consolas (none is bundled:
the exe stays small). 13 px for labels, 12 px for controls and section titles. Section titles in
uppercase. Grayscale antialiasing, since ClearType needs an opaque background.

## Components

- **Section**: uppercase title in `TEXT_2`.
- **Switch**: 30×16 track. On: filled with the accent, dark knob on the right. Off: `PANEL_2` with a
  `LINE_STRONG` border, grey knob on the left. The whole row is clickable.
- **Segmented control**: `PANEL` box with a `LINE` border, radius 6; the selected option is an accent
  pill with radius 4.
- **Key field**: `PANEL` box with the key in the center. Clicking it starts recording: the border turns
  accent and it says "Press keys" (shortcut) or "Press a key" (actions). The shortcut shows the
  modifiers live and is saved when they are all released; Esc cancels.
- **Tooltip**: after 450 ms over a setting (at once if another tooltip was just showing, and at once
  for the control focused with the keyboard). A `PANEL_2` box at 97 %, `LINE_STRONG` border, radius
  6, 320 DIP wide, 12 px text, below the row or above it if it doesn't fit. It says what the setting
  does, never which keys to press.
- **Dimmed row**: a setting that has no effect right now (Freeze with Zoom only this monitor) keeps
  working but its label turns `TEXT_3`, and its tooltip says why.
- **Button**: transparent with a `LINE_STRONG` border, radius 6.
- **Close**: an X drawn with two lines, hover background.

## Layout

Two columns of 380 DIP with a 1 px line between them: zoom and flashlight on the left, keys and app on
the right. Rows of 32 DIP (38 for rows with a control), 18 DIP side padding. A footer with the
version (or the result of the update check) and "Check for updates". The window opens 12 DIP above
the tray icon and scales with the monitor's DPI.

## Motion

None: it opens and closes at once, like the rest of the theme.

## Depth

The window border (`LINE_STRONG`, drawn by Windows) and the Acrylic are the only depth. Controls
have no shadows.

## Do's and don'ts

- Do keep every color in the role constants; a new color is a new role.
- Do keep color for states only.
- Don't add icons or a second font.
- Don't add help text or a list of controls: the window is only for settings.

## Agent guide

New settings go in `layout()` in `src/settings.rs` (a `toggle`, `seg` or `key` row in the right
section), with a command id in `src/app.rs` handled by `App::command`.

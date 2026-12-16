// Icono de la bandeja, su menu (donde estan todas las opciones) y los avisos.

use crate::config::{Combo, Config, Speed, FLASHLIGHT_SIZES, MAX_ZOOMS};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_Z_TRAY: u32 = WM_APP + 5;

// Comandos del menu.
pub const ID_PAUSE: u32 = 1;
pub const ID_COMBO: u32 = 10; // + indice de Combo::ALL
pub const ID_SPEED: u32 = 20; // + indice de Speed::ALL
pub const ID_MAX: u32 = 30; // + indice de MAX_ZOOMS
pub const ID_FLASH: u32 = 40; // + indice de FLASHLIGHT_SIZES
pub const ID_EVEN: u32 = 50;
pub const ID_SMOOTH: u32 = 51;
pub const ID_GLIDE: u32 = 52;
pub const ID_ANIMATE: u32 = 53;
pub const ID_FOLLOW: u32 = 54;
pub const ID_PIN: u32 = 55;
pub const ID_FREEZE: u32 = 56;
pub const ID_AUTOSTART: u32 = 60;
pub const ID_AUTOUPDATE: u32 = 61;
pub const ID_CHECK: u32 = 62;
pub const ID_CONFIG: u32 = 63;
pub const ID_HELP: u32 = 64;
pub const ID_EXIT: u32 = 99;

fn wide<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (i, c) in s.encode_utf16().take(N - 1).enumerate() {
        out[i] = c;
    }
    out
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

pub fn add(hwnd: HWND, tip: &str) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cx = GetSystemMetrics(SM_CXSMICON);
        let icon = LoadImageW(Some(hinst.into()), PCWSTR(1 as _), IMAGE_ICON, cx, cx, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default();
        let mut d = base(hwnd);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = WM_Z_TRAY;
        d.hIcon = icon;
        d.szTip = wide(tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

pub fn set_tip(hwnd: HWND, tip: &str) {
    let mut d = base(hwnd);
    d.uFlags = NIF_TIP | NIF_SHOWTIP;
    d.szTip = wide(tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &base(hwnd));
    }
}

/// Aviso de Windows (en Windows 11 sale como notificacion).
pub fn notify(hwnd: HWND, title: &str, text: &str) {
    let mut d = base(hwnd);
    d.uFlags = NIF_INFO;
    d.szInfoTitle = wide(title);
    d.szInfo = wide(text);
    d.dwInfoFlags = NIIF_INFO;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// El evento de la bandeja que abre el menu (clic izquierdo o derecho).
pub fn is_menu_event(lparam: LPARAM) -> bool {
    let ev = (lparam.0 as u32) & 0xFFFF;
    ev == WM_CONTEXTMENU || ev == NIN_SELECT || ev == NIN_SELECT | NINF_KEY
}

unsafe fn item(m: HMENU, id: u32, text: &str, checked: bool) {
    let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
    let _ = AppendMenuW(m, flags, id as usize, &HSTRING::from(text));
}

unsafe fn radio(sub: HMENU, first: u32, labels: &[String], selected: Option<usize>) {
    for (i, l) in labels.iter().enumerate() {
        let _ = AppendMenuW(sub, MF_STRING, (first + i as u32) as usize, &HSTRING::from(l.as_str()));
    }
    if let Some(i) = selected {
        let _ = CheckMenuRadioItem(sub, first, first + labels.len() as u32 - 1, first + i as u32, MF_BYCOMMAND.0);
    }
}

unsafe fn submenu(m: HMENU, text: &str, sub: HMENU) {
    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(text));
}

unsafe fn sep(m: HMENU) {
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
}

/// Muestra el menu y devuelve el comando elegido. Bloquea hasta que se cierra (el hilo sigue
/// atendiendo los hooks mientras tanto), asi que no se puede llamar con el estado prestado.
pub fn menu(hwnd: HWND, c: &Config, paused: bool, smoothing_available: bool) -> Option<u32> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let title = format!("Zoomer {}", env!("CARGO_PKG_VERSION"));
        let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &HSTRING::from(title));
        sep(m);
        item(m, ID_PAUSE, "Pause", paused);
        sep(m);

        let s = CreatePopupMenu().ok()?;
        let labels: Vec<String> = Combo::ALL.iter().map(|k| format!("{} + wheel", k.label())).collect();
        radio(s, ID_COMBO, &labels, Combo::ALL.iter().position(|k| *k == c.combo));
        submenu(m, "Shortcut", s);

        let s = CreatePopupMenu().ok()?;
        let labels: Vec<String> = Speed::ALL.iter().map(|k| k.label().to_string()).collect();
        radio(s, ID_SPEED, &labels, Speed::ALL.iter().position(|k| *k == c.speed));
        submenu(m, "Zoom speed", s);

        let s = CreatePopupMenu().ok()?;
        let labels: Vec<String> = MAX_ZOOMS.iter().map(|z| format!("{z}\u{00d7}")).collect();
        radio(s, ID_MAX, &labels, MAX_ZOOMS.iter().position(|z| *z == c.max_zoom));
        submenu(m, "Max zoom", s);

        let s = CreatePopupMenu().ok()?;
        let labels: Vec<String> = FLASHLIGHT_SIZES.iter().map(|(_, l)| l.to_string()).collect();
        radio(s, ID_FLASH, &labels, FLASHLIGHT_SIZES.iter().position(|(r, _)| *r == c.flashlight_radius));
        submenu(m, "Flashlight size", s);
        sep(m);

        item(m, ID_EVEN, "Even zoom steps", c.even_zoom);
        if smoothing_available {
            item(m, ID_SMOOTH, "Smooth pixels", c.smooth);
        }
        item(m, ID_GLIDE, "Glide after drag", c.glide);
        item(m, ID_ANIMATE, "Animate zoom out", c.animate_out);
        item(m, ID_FOLLOW, "Follow cursor at edges", c.follow_edges);
        item(m, ID_PIN, &format!("{}+Z keeps the zoom", c.combo.label()), c.pin_key);
        item(m, ID_FREEZE, "Freeze screen while zoomed", c.freeze);
        sep(m);

        item(m, ID_AUTOSTART, "Start with Windows", c.start_with_windows);
        item(m, ID_AUTOUPDATE, "Update automatically", c.auto_update);
        item(m, ID_CHECK, "Check for updates now", false);
        item(m, ID_CONFIG, "Open config file", false);
        item(m, ID_HELP, "Controls\u{2026}", false);
        sep(m);
        item(m, ID_EXIT, "Exit", false);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Sin esto el menu no se cierra al hacer clic afuera.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        (cmd.0 > 0).then_some(cmd.0 as u32)
    }
}

pub fn controls_text(c: &Config) -> String {
    let k = c.combo.label();
    let mut t = format!(
        "Hold {k} and scroll to zoom in and out.\n\
         Let go of {k} and the zoom goes back to normal.\n\
         {k} + drag with the left button: move around while zoomed.\n\
         \n\
         While zoomed, with {k} held:\n\
         F\tflashlight on/off\n\
         + / -\tflashlight size\n"
    );
    if c.pin_key {
        t.push_str("Z\tkeep the zoom after letting go (Esc ends it)\n");
    }
    t
}

pub fn message(hwnd: HWND, title: &str, text: &str) {
    unsafe {
        let _ = MessageBoxW(
            Some(hwnd),
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

pub fn open_file(path: &std::path::Path) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_os_str()), None, None, SW_SHOWNORMAL);
    }
}

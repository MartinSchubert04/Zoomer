// Icono de la bandeja, su menu chico (clic derecho) y los avisos. Las opciones estan en la ventana
// de ajustes (settings.rs), que se abre con clic izquierdo.

use crate::app::{ID_EXIT, ID_PAUSE, ID_SETTINGS};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_Z_TRAY: u32 = WM_APP + 5;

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

pub enum Event {
    /// Clic izquierdo, o Enter con el icono seleccionado: la ventana de ajustes.
    Open,
    /// Clic derecho o la tecla de menu: el menu chico.
    Menu,
    Other,
}

pub fn event(lparam: LPARAM) -> Event {
    let ev = (lparam.0 as u32) & 0xFFFF;
    if ev == NIN_SELECT || ev == NIN_SELECT | NINF_KEY {
        Event::Open
    } else if ev == WM_CONTEXTMENU {
        Event::Menu
    } else {
        Event::Other
    }
}

unsafe fn item(m: HMENU, id: u32, text: &str, checked: bool) {
    let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
    let _ = AppendMenuW(m, flags, id as usize, &HSTRING::from(text));
}

/// Muestra el menu y devuelve el comando elegido. Bloquea hasta que se cierra (el hilo sigue
/// atendiendo los hooks mientras tanto), asi que no se puede llamar con el estado prestado.
pub fn menu(hwnd: HWND, paused: bool) -> Option<u32> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        item(m, ID_SETTINGS, "Settings", false);
        let _ = SetMenuDefaultItem(m, ID_SETTINGS, 0);
        item(m, ID_PAUSE, "Pause", paused);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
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

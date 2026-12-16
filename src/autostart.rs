// "Start with Windows": el valor Zoomer en HKCU\...\Run, apuntando al exe actual (si el exe se
// mueve de carpeta, el proximo arranque corrige la ruta).

use windows::core::{w, HSTRING};
use windows::Win32::System::Registry::*;

const RUN: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn set(enabled: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut key).is_err() {
            crate::log::write("no se pudo abrir la clave Run");
            return;
        }
        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
                let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2);
                let _ = RegSetValueExW(key, &HSTRING::from("Zoomer"), None, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(key, w!("Zoomer"));
        }
        let _ = RegCloseKey(key);
    }
}

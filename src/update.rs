// Actualizacion automatica desde los Releases de GitHub.
//
// Cada Release (tag vX.Y.Z, ver .github/workflows/release.yml) publica `zoomer.exe` y `latest.json`
// ({"version", "url", "sha256"}). Un hilo aparte baja
// github.com/<repo>/releases/latest/download/latest.json al arrancar y cada 30 minutos; si hay una
// version mas nueva baja el exe, comprueba el SHA-256 y lo deja como `zoomer.exe.new` al lado del
// actual. El hilo principal lo aplica cuando no hay zoom: renombra el exe que esta corriendo a
// `zoomer.exe.old` (Windows lo permite), pone el nuevo en su lugar y lo relanza con --updated.
// La version nueva borra el .old.
//
// HTTP con WinHTTP y SHA-256 con BCrypt: los dos vienen con Windows, no suman peso al binario.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const REPO: &str = "MartinSchubert04/Zoomer";
pub const WM_Z_UPDATE: u32 = WM_APP + 6;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

const FIRST_CHECK: Duration = Duration::from_secs(20);
const INTERVAL: Duration = Duration::from_secs(30 * 60);

/// wparam de WM_Z_UPDATE.
pub const UP_TO_DATE: usize = 1;
pub const FAILED: usize = 2;
/// lparam: Box<Staged> (lo libera quien lo recibe).
pub const STAGED: usize = 3;

pub struct Staged {
    pub version: String,
    pub path: PathBuf,
}

#[derive(Debug, PartialEq)]
pub struct Latest {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// Saca el valor de texto de una clave de un JSON plano (latest.json lo escribe el workflow).
pub fn json_str(body: &str, key: &str) -> Option<String> {
    let at = body.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = body[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

pub fn parse_latest(body: &str) -> Option<Latest> {
    Some(Latest {
        version: json_str(body, "version")?,
        url: json_str(body, "url")?,
        sha256: json_str(body, "sha256")?.to_ascii_lowercase(),
    })
}

fn semver(v: &str) -> Option<(u32, u32, u32)> {
    let mut p = v.trim().trim_start_matches('v').split('.').map(|n| n.parse::<u32>().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((semver(candidate), semver(current)), (Some(a), Some(b)) if a > b)
}

pub fn sha256_hex(data: &[u8]) -> Option<String> {
    let mut out = [0u8; 32];
    let st = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    st.is_ok().then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn check(h: *mut core::ffi::c_void, what: &str) -> Result<Handle, String> {
    if h.is_null() {
        Err(format!("{what}: {}", windows::core::Error::from_win32()))
    } else {
        Ok(Handle(h))
    }
}

/// GET por HTTPS siguiendo redirecciones (los assets de GitHub redirigen a otro host).
fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("solo https")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    unsafe {
        let ua = HSTRING::from(format!("Zoomer/{CURRENT}"));
        let session = check(
            WinHttpOpen(&ua, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0),
            "WinHttpOpen",
        )?;
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 60_000);
        let conn = check(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0), "WinHttpConnect")?;
        let req = check(
            WinHttpOpenRequest(
                conn.0,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
            "WinHttpOpenRequest",
        )?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(|e| format!("send: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("receive: {e}"))?;
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("status: {e}"))?;
        if status != 200 {
            return Err(format!("HTTP {status} en {url}"));
        }
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|e| format!("read: {e}"))?;
            if avail == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(req.0, body[start..].as_mut_ptr() as *mut _, avail, &mut read)
                .map_err(|e| format!("read: {e}"))?;
            body.truncate(start + read as usize);
            if body.len() > limit {
                return Err("respuesta demasiado grande".into());
            }
        }
        Ok(body)
    }
}

pub fn exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn fetch_latest() -> Result<Latest, String> {
    let url = format!("https://github.com/{REPO}/releases/latest/download/latest.json");
    let body = get(&url, 64 * 1024)?;
    parse_latest(&String::from_utf8_lossy(&body)).ok_or_else(|| "latest.json invalido".into())
}

/// Baja el exe de un Release y comprueba que sea del repo, un .exe y con el SHA-256 anunciado.
fn fetch_exe(latest: &Latest) -> Result<Vec<u8>, String> {
    let allowed = format!("https://github.com/{REPO}/releases/download/");
    if !latest.url.starts_with(&allowed) {
        return Err(format!("url fuera del repo: {}", latest.url));
    }
    let exe = get(&latest.url, 64 * 1024 * 1024)?;
    if !exe.starts_with(b"MZ") {
        return Err("lo bajado no es un .exe".into());
    }
    if sha256_hex(&exe).as_deref() != Some(latest.sha256.as_str()) {
        return Err("el SHA-256 no coincide".into());
    }
    Ok(exe)
}

/// Para el --selftest: el canal de actualizaciones de punta a punta, sin instalar nada.
pub fn probe() -> Result<String, String> {
    let latest = fetch_latest()?;
    let exe = fetch_exe(&latest)?;
    Ok(format!("latest {} ({} KB, SHA-256 ok)", latest.version, exe.len() / 1024))
}

/// Si hay una version nueva, la baja, la verifica y la deja lista al lado del exe.
fn check_and_stage() -> Result<Option<Staged>, String> {
    let latest = fetch_latest()?;
    if !is_newer(&latest.version, CURRENT) {
        return Ok(None);
    }
    let exe = fetch_exe(&latest)?;
    let path = exe_path().ok_or("no se sabe donde esta el exe")?.with_extension("exe.new");
    std::fs::write(&path, &exe).map_err(|e| format!("no se pudo escribir {}: {e}", path.display()))?;
    Ok(Some(Staged { version: latest.version, path }))
}

/// Arranca el hilo. Lo que se manda por el canal es un pedido manual ("Check for updates now").
pub fn spawn(hwnd: HWND, auto: Arc<AtomicBool>) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let post = |w: usize, l: isize| unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as _)), WM_Z_UPDATE, WPARAM(w), LPARAM(l));
        };
        let mut wait = FIRST_CHECK;
        let mut staged: Option<String> = None;
        loop {
            let manual = match rx.recv_timeout(wait) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            wait = INTERVAL;
            if !manual && !auto.load(Ordering::Relaxed) {
                continue;
            }
            match check_and_stage() {
                Ok(Some(s)) => {
                    // Ya avisada: el hilo principal la aplica cuando termine el zoom.
                    if staged.as_deref() == Some(s.version.as_str()) && !manual {
                        continue;
                    }
                    crate::log::write(&format!("version {} lista para instalar", s.version));
                    staged = Some(s.version.clone());
                    post(STAGED, Box::into_raw(Box::new(s)) as isize);
                }
                Ok(None) => {
                    if manual {
                        post(UP_TO_DATE, 0);
                    }
                }
                Err(e) => {
                    crate::log::write(&format!("actualizacion: {e}"));
                    if manual {
                        post(FAILED, 0);
                    }
                }
            }
        }
    });
    tx
}

/// Pone el exe nuevo en lugar del actual. Devuelve la ruta a relanzar.
pub fn swap(staged: &Staged) -> Result<PathBuf, String> {
    let exe = exe_path().ok_or("sin exe")?;
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("renombrar el exe actual: {e}"))?;
    if let Err(e) = std::fs::rename(&staged.path, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("poner el exe nuevo: {e}"));
    }
    Ok(exe)
}

/// Lo que deja una actualizacion: el exe viejo (puede tardar en soltarse) y uno bajado a medias.
pub fn cleanup() {
    if let Some(exe) = exe_path() {
        for _ in 0..20 {
            let old = exe.with_extension("exe.old");
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn latest_json() {
        let body = r#"{
  "version": "0.2.0",
  "url": "https://github.com/MartinSchubert04/Zoomer/releases/download/v0.2.0/zoomer.exe",
  "sha256": "ABCDEF"
}"#;
        let l = parse_latest(body).unwrap();
        assert_eq!(l.version, "0.2.0");
        assert!(l.url.ends_with("/v0.2.0/zoomer.exe"));
        assert_eq!(l.sha256, "abcdef");
        assert!(parse_latest("{\"version\":\"1.0.0\"}").is_none());
    }

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

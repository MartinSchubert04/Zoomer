// Log minimo en %APPDATA%\Zoomer\zoomer.log, para ver que paso con una actualizacion o un error
// sin consola. Se vacia solo cuando pasa los 256 KB.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX: u64 = 256 * 1024;

pub fn write(msg: &str) {
    let path = crate::config::dir().join("zoomer.log");
    if std::fs::metadata(&path).map(|m| m.len() > MAX).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{secs}] v{} {msg}", env!("CARGO_PKG_VERSION"));
    }
}

// Reloj de las animaciones: mientras hay zoom, un hilo manda WM_Z_TICK a la frecuencia del
// monitor. Sin zoom el hilo queda dormido (park) y Zoomer no usa CPU.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::thread::Thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_Z_TICK: u32 = WM_APP + 4;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
static HWND_: AtomicIsize = AtomicIsize::new(0);
static HZ: AtomicU32 = AtomicU32::new(60);
static THREAD: OnceLock<Thread> = OnceLock::new();

pub fn start(hwnd: HWND) {
    HWND_.store(hwnd.0 as isize, Ordering::Relaxed);
    let t = std::thread::spawn(|| loop {
        while !ACTIVE.load(Ordering::Acquire) {
            std::thread::park();
        }
        let frame = Duration::from_secs_f64(1.0 / HZ.load(Ordering::Relaxed) as f64);
        let t0 = Instant::now();
        // Si la app todavia no proceso el anterior, no se encola otro.
        if !PENDING.swap(true, Ordering::AcqRel) {
            unsafe {
                let _ = PostMessageW(Some(HWND(HWND_.load(Ordering::Relaxed) as _)), WM_Z_TICK, WPARAM(0), LPARAM(0));
            }
        }
        // std usa timers de alta resolucion en Windows: el sleep es preciso.
        std::thread::sleep(frame.saturating_sub(t0.elapsed()));
    });
    let _ = THREAD.set(t.thread().clone());
}

pub fn set_active(on: bool) {
    let was = ACTIVE.swap(on, Ordering::AcqRel);
    if on && !was {
        if let Some(t) = THREAD.get() {
            t.unpark();
        }
    }
}

/// La app llama esto al empezar cada tick.
pub fn ack() {
    PENDING.store(false, Ordering::Release);
}

pub fn set_hz(hz: u32) {
    HZ.store(hz.clamp(30, 360), Ordering::Relaxed);
}

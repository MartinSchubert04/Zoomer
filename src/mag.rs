// Magnification API de Windows (la que usa la Lupa): el zoom lo hace DWM, en vivo y por GPU.
// Zoomer no dibuja nada: solo le pasa escala y desplazamiento.

use crate::view::View;
use windows::core::{s, w};
use windows::core::BOOL;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Magnification::{
    MagGetFullscreenTransform, MagInitialize, MagSetFullscreenTransform, MagUninitialize,
};

// Exportada por Magnification.dll desde Windows 10 pero sin documentar ni estar en los headers.
type SmoothingFn = unsafe extern "system" fn(BOOL) -> BOOL;

pub struct Mag {
    ok: bool,
    smoothing: Option<SmoothingFn>,
    applied: (f32, i32, i32),
}

impl Mag {
    pub fn new() -> Mag {
        let ok = unsafe { MagInitialize().as_bool() };
        if !ok {
            crate::log::write("MagInitialize fallo");
        }
        let smoothing = unsafe {
            LoadLibraryW(w!("Magnification.dll"))
                .ok()
                .and_then(|m| GetProcAddress(m, s!("MagSetFullscreenUseBitmapSmoothing")))
                .map(|f| std::mem::transmute::<_, SmoothingFn>(f))
        };
        Mag { ok, smoothing, applied: (1.0, 0, 0) }
    }

    pub fn is_ok(&self) -> bool {
        self.ok
    }

    pub fn has_smoothing(&self) -> bool {
        self.smoothing.is_some()
    }

    /// Aplica la vista solo si cambio lo que la API ve (escala o pixel de desplazamiento).
    pub fn set(&mut self, v: &View) {
        let r = v.rounded();
        if !self.ok || r == self.applied {
            return;
        }
        if unsafe { MagSetFullscreenTransform(r.0, r.1, r.2) }.as_bool() {
            self.applied = r;
        }
    }

    pub fn reset(&mut self) {
        self.set(&View::IDENTITY);
    }

    pub fn set_smoothing(&self, on: bool) {
        if let Some(f) = self.smoothing {
            unsafe {
                let _ = f(on.into());
            }
        }
    }

    /// Lo que Windows tiene aplicado ahora (para el --selftest).
    pub fn current(&self) -> Option<(f32, i32, i32)> {
        let (mut s, mut x, mut y) = (0f32, 0i32, 0i32);
        unsafe { MagGetFullscreenTransform(&mut s, &mut x, &mut y) }.as_bool().then_some((s, x, y))
    }
}

impl Drop for Mag {
    fn drop(&mut self) {
        if self.ok {
            self.reset();
            unsafe {
                let _ = MagUninitialize();
            }
        }
    }
}

// Las ventanas que Zoomer pone encima de todo (sin robar el foco):
// - Shade: la linterna. Una ventana negra semitransparente con un agujero redondo alrededor del
//   cursor. No recibe clics. Como la Magnification API amplia todo lo que hay en pantalla, el
//   agujero se dibuja con radio `radio / escala` y despues el zoom lo agranda al tamano pedido.
// - Freeze: el modo congelar. Una captura del monitor mostrada como ventana; el zoom la amplia como
//   a cualquier otra cosa, asi lo de abajo puede seguir moviendose sin que se vea.
// - Shield: un cuadradito invisible bajo el cursor que recibe los gestos del touchpad, asi la app de
//   abajo no hace zoom o scroll a la vez (los gestos van a la ventana que esta bajo el cursor).

use std::cell::Cell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    // El bitmap del modo congelar, para el WM_PAINT (que no puede tocar el estado de la app).
    static FROZEN: Cell<isize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub fn w(&self) -> i32 {
        self.right - self.left
    }
    pub fn h(&self) -> i32 {
        self.bottom - self.top
    }
}

unsafe extern "system" fn shade_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Solo le llega a Shield (Shade no recibe el mouse).
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn freeze_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let bmp = FROZEN.with(|f| f.get());
            if bmp != 0 {
                let mem = CreateCompatibleDC(Some(hdc));
                let old = SelectObject(mem, HGDIOBJ(bmp as _));
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let _ = BitBlt(hdc, 0, 0, r.right, r.bottom, Some(mem), 0, 0, SRCCOPY);
                SelectObject(mem, old);
                let _ = DeleteDC(mem);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create(class: PCWSTR, proc_: WNDPROC, ex: WINDOW_EX_STYLE, black: bool) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: hinst.into(),
            lpszClassName: class,
            hbrBackground: if black { HBRUSH(GetStockObject(BLACK_BRUSH).0) } else { HBRUSH::default() },
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Zoomer"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default()
    }
}

fn place_on_top(hwnd: HWND, r: IRect) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.left, r.top, r.w(), r.h(), SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

pub struct Shade {
    hwnd: HWND,
    rect: Option<IRect>,
    alpha: u8,
    hole: (i32, i32, i32),
}

impl Shade {
    pub fn new() -> Shade {
        let hwnd = create(w!("ZoomerShade"), Some(shade_proc), WS_EX_LAYERED | WS_EX_TRANSPARENT, true);
        Shade { hwnd, rect: None, alpha: 0, hole: (i32::MIN, 0, 0) }
    }

    /// Muestra la sombra sobre `monitor` con un agujero en (cx, cy) de radio `r` (coordenadas de
    /// escritorio). Con alpha 0 la esconde.
    pub fn update(&mut self, monitor: IRect, alpha: u8, cx: i32, cy: i32, r: i32) {
        unsafe {
            if alpha == 0 {
                if self.rect.is_some() {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    self.rect = None;
                    self.alpha = 0;
                }
                return;
            }
            if self.alpha != alpha {
                let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA);
                self.alpha = alpha;
            }
            let hole = (cx - monitor.left, cy - monitor.top, r.max(1));
            if self.rect != Some(monitor) || self.hole != hole {
                let full = CreateRectRgn(0, 0, monitor.w(), monitor.h());
                let circle = CreateEllipticRgn(hole.0 - hole.2, hole.1 - hole.2, hole.0 + hole.2 + 1, hole.1 + hole.2 + 1);
                CombineRgn(Some(full), Some(full), Some(circle), RGN_DIFF);
                let _ = DeleteObject(circle.into());
                // Windows se queda con la region: no hay que borrarla.
                SetWindowRgn(self.hwnd, Some(full), true);
                self.hole = hole;
            }
            if self.rect != Some(monitor) {
                place_on_top(self.hwnd, monitor);
                self.rect = Some(monitor);
            }
        }
    }

    /// Vuelve a ponerla arriba de todo (por ejemplo, despues de mostrar la captura congelada).
    pub fn raise(&self) {
        if let Some(r) = self.rect {
            place_on_top(self.hwnd, r);
        }
    }
}

/// Medio lado del cuadradito, en pixeles.
const SHIELD_HALF: i32 = 32;

pub struct Shield {
    hwnd: HWND,
    at: Option<(i32, i32)>,
}

impl Shield {
    pub fn new() -> Shield {
        let hwnd = create(w!("ZoomerShield"), Some(shade_proc), WS_EX_LAYERED, true);
        unsafe {
            // Con alfa 1 de 255 no se ve, pero sigue recibiendo el mouse y los gestos.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
        }
        Shield { hwnd, at: None }
    }

    /// La pone bajo el cursor (o la mueve con el).
    pub fn show(&mut self, x: i32, y: i32) {
        if self.at != Some((x, y)) {
            let (l, t) = (x - SHIELD_HALF, y - SHIELD_HALF);
            place_on_top(self.hwnd, IRect { left: l, top: t, right: l + 2 * SHIELD_HALF, bottom: t + 2 * SHIELD_HALF });
            self.at = Some((x, y));
        }
    }

    pub fn hide(&mut self) {
        if self.at.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn shown(&self) -> bool {
        self.at.is_some()
    }
}

pub struct Freeze {
    hwnd: HWND,
    shown: bool,
}

impl Freeze {
    pub fn new() -> Freeze {
        Freeze { hwnd: create(w!("ZoomerFreeze"), Some(freeze_proc), WINDOW_EX_STYLE(0), false), shown: false }
    }

    /// Captura el monitor tal como se ve ahora y lo tapa con esa captura.
    pub fn show(&mut self, m: IRect) {
        self.hide();
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, m.w(), m.h());
            let old = SelectObject(mem, bmp.into());
            let _ = BitBlt(mem, 0, 0, m.w(), m.h(), Some(screen), m.left, m.top, SRCCOPY | CAPTUREBLT);
            SelectObject(mem, old);
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            FROZEN.with(|f| f.set(bmp.0 as isize));
            place_on_top(self.hwnd, m);
            let _ = UpdateWindow(self.hwnd);
        }
        self.shown = true;
    }

    pub fn hide(&mut self) {
        if !self.shown {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let bmp = FROZEN.with(|f| f.replace(0));
            if bmp != 0 {
                let _ = DeleteObject(HGDIOBJ(bmp as _));
            }
        }
        self.shown = false;
    }
}

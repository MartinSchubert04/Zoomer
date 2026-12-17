// "Zoom only this monitor": el zoom sobre una captura, como boomer, en vez del de la Magnification API.
//
// Al empezar se saca una foto del monitor donde esta el cursor y se muestra en una ventana encima
// de todo, que la dibuja ampliada con Direct2D (en la GPU) en cada tick. Como es una ventana
// normal, la ven Meet, Teams y Discord al compartir pantalla (el zoom de la Magnification API no:
// Windows Graphics Capture captura antes de que se aplique), y los otros monitores quedan como estan.
// La imagen no se mueve y la ventana se queda con los clics mientras dura el zoom.
//
// El estado vive aca (thread-local) porque el WM_PAINT de la ventana tambien lo necesita.

use crate::overlay::IRect;
use crate::view::View;
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Inner {
    hwnd: HWND,
    factory: Option<ID2D1Factory>,
    rt: Option<ID2D1HwndRenderTarget>,
    bmp: Option<ID2D1Bitmap>,
    mon: IRect,
    /// Lo ultimo dibujado (vista y suavizado), para no redibujar si no cambio nada.
    last: Option<(View, bool)>,
    view: View,
    smooth: bool,
}

thread_local! {
    static ST: RefCell<Option<Inner>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Inner) -> R) -> Option<R> {
    ST.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
            let _ = ValidateRect(Some(hwnd), None);
            with(|s| {
                s.last = None;
                let (v, sm) = (s.view, s.smooth);
                render(s, v, sm);
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn window() -> HWND {
    if let Some(h) = with(|s| s.hwnd) {
        return h;
    }
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: w!("ZoomerShot"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZoomerShot"),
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
    };
    let inner = Inner {
        hwnd,
        factory: None,
        rt: None,
        bmp: None,
        mon: IRect::default(),
        last: None,
        view: View::IDENTITY,
        smooth: false,
    };
    ST.with(|s| *s.borrow_mut() = Some(inner));
    hwnd
}

/// Captura el monitor en memoria (BGRA, de arriba hacia abajo).
fn capture(m: IRect) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, m.w(), m.h());
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, m.w(), m.h(), Some(screen), m.left, m.top, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(mem, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: m.w(),
                biHeight: -m.h(),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (m.w() * m.h() * 4) as usize];
        let lines = GetDIBits(mem, bmp, 0, m.h() as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(mem);
        let _ = DeleteObject(bmp.into());
        ReleaseDC(None, screen);
        (ok && lines == m.h()).then_some(px)
    }
}

/// Saca la foto del monitor y la muestra tal cual (sin zoom todavia). Devuelve si se pudo.
pub fn show(m: IRect) -> bool {
    hide();
    let Some(px) = capture(m) else {
        crate::log::write("zoom sobre captura: no se pudo capturar el monitor");
        return false;
    };
    let hwnd = window();
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), m.left, m.top, m.w(), m.h(), SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    let r = with(|s| -> windows::core::Result<()> {
        s.mon = m;
        s.view = View::IDENTITY;
        s.last = None;
        if s.factory.is_none() {
            s.factory = Some(unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? });
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let size = D2D_SIZE_U { width: m.w() as u32, height: m.h() as u32 };
        // Sin esperar al refresco: el hilo tambien atiende los hooks del mouse.
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: s.hwnd, pixelSize: size, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
        let rt = unsafe { s.factory.as_ref().unwrap().CreateHwndRenderTarget(&props, &hp)? };
        let bp = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        s.bmp = Some(unsafe { rt.CreateBitmap(size, Some(px.as_ptr() as *const _), (m.w() * 4) as u32, &bp)? });
        s.rt = Some(rt);
        render(s, View::IDENTITY, false);
        Ok(())
    });
    match r {
        Some(Ok(())) => true,
        other => {
            if let Some(Err(e)) = other {
                crate::log::write(&format!("zoom sobre captura: {e}"));
            }
            hide();
            false
        }
    }
}

fn render(s: &mut Inner, v: View, smooth: bool) {
    s.view = v;
    s.smooth = smooth;
    if s.last == Some((v, smooth)) {
        return;
    }
    let (Some(rt), Some(bmp)) = (&s.rt, &s.bmp) else { return };
    let m = s.mon;
    // El punto p de la pantalla muestra el contenido v.x + p / escala (como la Magnification API).
    let src = |a: i32, b: i32, off: f64, origin: i32| {
        ((off + a as f64 / v.scale - origin as f64) as f32, (off + b as f64 / v.scale - origin as f64) as f32)
    };
    let (sl, sr) = src(m.left, m.right, v.x, m.left);
    let (st, sb) = src(m.top, m.bottom, v.y, m.top);
    let mode = if smooth { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR } else { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
    let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: m.w() as f32, bottom: m.h() as f32 };
    let source = D2D_RECT_F { left: sl, top: st, right: sr, bottom: sb };
    unsafe {
        rt.BeginDraw();
        rt.DrawBitmap(bmp, Some(&dest), 1.0, mode, Some(&source));
        if rt.EndDraw(None, None).is_err() {
            // Se perdio el dispositivo (cambio de driver, bloqueo de pantalla): queda la ultima imagen.
            s.rt = None;
            s.bmp = None;
        }
    }
    s.last = Some((v, smooth));
}

/// Dibuja la captura con esta vista (si cambio algo desde la ultima vez).
pub fn draw(v: &View, smooth: bool) {
    with(|s| render(s, *v, smooth));
}

/// Saca la ventana y suelta la captura (ocupa memoria de video).
pub fn hide() {
    let hwnd = with(|s| {
        s.rt = None;
        s.bmp = None;
        s.last = None;
        s.hwnd
    });
    if let Some(h) = hwnd {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

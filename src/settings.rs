// Ventana de ajustes: se abre con clic izquierdo en el icono de la bandeja, aparece arriba de la
// barra de tareas y se cierra al hacer clic afuera, con Esc o con la X.
//
// Esta dibujada a mano con Direct2D y DirectWrite (vienen con Windows, no suman dependencias) sobre
// el Acrylic de Windows 11: la ventana entera es "vidrio" (DwmExtendFrameIntoClientArea) y se pinta
// encima un fondo casi negro con alfa. Estetica del theme Neovim de Ethereon (ver DESIGN.md): grises,
// todo en mono, el acento es gris claro y el color queda para los estados.
//
// No toca el estado de la app: guarda una copia de la config para dibujar y cada cambio se manda
// como WM_Z_SETTING a la ventana principal, que lo aplica y devuelve la config nueva con refresh().

use crate::app::{
    ID_ANIMATE, ID_AUTOSTART, ID_AUTOUPDATE, ID_CHECK, ID_COMBO, ID_DARK, ID_EVEN, ID_FLASH, ID_FOLLOW,
    ID_FREEZE, ID_GLIDE, ID_KEY, ID_MAX, ID_PAUSE, ID_PIN, ID_SHOT, ID_SMOOTH, ID_SPEED,
};
use crate::config::{
    Combo, Config, Key, Speed, FLASHLIGHT_DARKNESS, FLASHLIGHT_SIZES, KEY_BIGGER, KEY_FLASHLIGHT, KEY_PIN,
    KEY_SMALLER, MAX_ZOOMS,
};
use crate::input;
use crate::update;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Un cambio pedido desde la ventana; wparam = id de comando (los de app.rs).
pub const WM_Z_SETTING: u32 = WM_APP + 7;

// ---- Theme (Neovim de Ethereon) ----
const BG: u32 = 0x0c0c0c;
const PANEL: u32 = 0x131313;
const PANEL_2: u32 = 0x1b1b1b;
const LINE: u32 = 0x262626;
const LINE_STRONG: u32 = 0x3a3a3a;
const TEXT: u32 = 0xd4d4d4;
const TEXT_2: u32 = 0x9a9a9a;
const TEXT_3: u32 = 0x626262;
const ACCENT: u32 = 0xd0d0d0;
const ACCENT_INK: u32 = 0x0c0c0c;
const OK: u32 = 0x98c379;
const WARN: u32 = 0xd9bc6e;
const DANGER: u32 = 0xe06c75;
/// Opacidad del fondo sobre el Acrylic (sin Acrylic, o con la transparencia apagada, es 1).
const GLASS_ALPHA: f32 = 0.7;
/// Hover: blanco al 5 %.
const HOVER: f32 = 0.05;
const FONTS: [&str; 3] = ["JetBrains Mono", "Cascadia Mono", "Consolas"];

// ---- Medidas, en DIP ----
/// Ancho de cada una de las dos columnas.
const COL_W: f32 = 380.0;
/// Ancho de los campos de teclas: el del atajo y el de las acciones.
const COMBO_W: f32 = 170.0;
const KEY_W: f32 = 104.0;
const PAD: f32 = 18.0;
const TITLE_H: f32 = 46.0;
const SECTION_H: f32 = 30.0;
const ROW_H: f32 = 32.0;
const SEG_ROW_H: f32 = 38.0;
const SEG_H: f32 = 26.0;
const SEG_PADX: f32 = 10.0;
const FOOTER_H: f32 = 50.0;
const RADIUS: f32 = 6.0;
const RADIUS_SM: f32 = 4.0;
/// Separacion entre la ventana y la barra de tareas o el borde de la pantalla.
const GAP: f32 = 12.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct R {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl R {
    const fn new(l: f32, t: f32, r: f32, b: f32) -> R {
        R { l, t, r, b }
    }
    fn has(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    fn inset(&self, dx: f32, dy: f32) -> R {
        R::new(self.l + dx, self.t + dy, self.r - dx, self.b - dy)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

enum Kind {
    Section(&'static str),
    /// `dim`: la opcion no tiene efecto ahora (por otra opcion); se ve apagada pero se puede cambiar.
    Toggle { id: u32, label: &'static str, on: bool, tip: Option<&'static str>, dim: bool },
    Seg { base: u32, label: &'static str, label_r: R, opts: Vec<String>, sel: Option<usize>, segs: Vec<R> },
    /// Campo que graba una tecla: el atajo (modificadores) o la tecla de una accion.
    KeyField { field: Field, label: &'static str, value: String, label_r: R },
    Close,
    Check,
}

impl Kind {
    fn focusable(&self) -> bool {
        !matches!(self, Kind::Section(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Combo,
    Action(usize),
}

struct Item {
    /// Fila (interruptores), caja del control (segmentos) o boton.
    r: R,
    kind: Kind,
}

struct Layout {
    items: Vec<Item>,
    w: f32,
    h: f32,
    footer_y: f32,
    /// Donde termina la columna izquierda (linea divisoria).
    split_x: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Idle,
    Checking,
    UpToDate,
    Failed,
}

/// Grabando una tecla en el campo `item`; `acc` junta los modificadores apretados (el atajo).
#[derive(Clone, Copy)]
struct Rec {
    item: usize,
    acc: u8,
}

/// Lo que esta bajo el mouse: item y, en los segmentados, que opcion.
type Spot = (usize, Option<usize>);

struct Gfx {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    /// Texto de los tooltips: con salto de linea, alineado arriba.
    tip: IDWriteTextFormat,
    body: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_center: IDWriteTextFormat,
    /// Ancho de un caracter de cada fuente (es mono).
    cell: f32,
    cell_small: f32,
}

struct State {
    hwnd: HWND,
    owner: HWND,
    cfg: Config,
    paused: bool,
    smoothing: bool,
    status: Status,
    gfx: Option<Gfx>,
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    layout: Option<Layout>,
    dpi: u32,
    glass: bool,
    hover: Option<Spot>,
    pressed: Option<Spot>,
    focus: usize,
    /// El anillo de foco solo se ve despues de usar el teclado (como :focus-visible).
    keyboard: bool,
    tracking: bool,
    closed_at: Option<Instant>,
    quit_on_hide: bool,
    recording: Option<Rec>,
    /// Item cuyo tooltip se ve (con el mouse; con el teclado se ve el del item con foco).
    tip: Option<usize>,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Corre `f` con el estado si no esta prestado (los mensajes pueden llegar anidados).
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn color(hex: u32, a: f32) -> D2D1_COLOR_F {
    let ch = |s: u32| ((hex >> s) & 0xff) as f32 / 255.0;
    D2D1_COLOR_F { r: ch(16), g: ch(8), b: ch(0), a }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn chars(s: &str) -> f32 {
    s.chars().count() as f32
}

// ---- Layout ----

struct Builder {
    items: Vec<Item>,
    y: f32,
    /// Bordes de la columna actual.
    cl: f32,
    cr: f32,
    cell_small: f32,
}

impl Builder {
    fn column(&mut self, left: f32) {
        self.cl = left;
        self.cr = left + COL_W;
        self.y = TITLE_H - 6.0;
    }

    fn section(&mut self, name: &'static str) {
        self.y += 6.0;
        self.items.push(Item { r: R::new(self.cl + PAD, self.y, self.cr - PAD, self.y + SECTION_H), kind: Kind::Section(name) });
        self.y += SECTION_H;
    }

    fn toggle(&mut self, id: u32, label: &'static str, on: bool, tip: Option<&'static str>, dim: bool) {
        let r = R::new(self.cl + PAD - 8.0, self.y, self.cr - PAD + 8.0, self.y + ROW_H);
        self.items.push(Item { r, kind: Kind::Toggle { id, label, on, tip, dim } });
        self.y += ROW_H;
    }

    /// Opciones en un control segmentado, a la derecha de la etiqueta.
    fn seg(&mut self, base: u32, label: &'static str, opts: Vec<String>, sel: Option<usize>) {
        let widths: Vec<f32> = opts.iter().map(|o| chars(o) * self.cell_small + 2.0 * SEG_PADX).collect();
        let total: f32 = widths.iter().sum();
        let label_r = R::new(self.cl + PAD, self.y, self.cr - PAD, self.y + SEG_ROW_H);
        let top = self.y + (SEG_ROW_H - SEG_H - 4.0) / 2.0;
        let x0 = self.cr - PAD - 2.0 - total;
        let mut x = x0;
        let segs: Vec<R> = widths
            .iter()
            .map(|w| {
                let r = R::new(x, top + 2.0, x + w, top + 2.0 + SEG_H);
                x += w;
                r
            })
            .collect();
        let r = R::new(x0 - 2.0, top, x + 2.0, top + SEG_H + 4.0);
        self.items.push(Item { r, kind: Kind::Seg { base, label, label_r, opts, sel, segs } });
        self.y += SEG_ROW_H;
    }

    fn key(&mut self, field: Field, label: &'static str, value: String) {
        let w = if field == Field::Combo { COMBO_W } else { KEY_W };
        let label_r = R::new(self.cl + PAD, self.y, self.cr - PAD, self.y + SEG_ROW_H);
        let top = self.y + (SEG_ROW_H - SEG_H - 4.0) / 2.0;
        let r = R::new(self.cr - PAD - w, top, self.cr - PAD, top + SEG_H + 4.0);
        self.items.push(Item { r, kind: Kind::KeyField { field, label, value, label_r } });
        self.y += SEG_ROW_H;
    }
}

// Tooltips: que hace cada opcion que no se explica sola.
const TIP_SHOT: &str = "Zooms a screenshot of this monitor, like boomer. People you share your screen \
with can see it and other monitors stay as they are, but the image doesn't move and clicks are \
blocked. Moving the cursor to another monitor ends the zoom.";
const TIP_EVEN: &str = "Each wheel notch multiplies the zoom instead of adding a fixed amount, so steps \
feel the same at any zoom.";
const TIP_SMOOTH: &str = "Blends pixels when zoomed instead of showing them as sharp squares.";
const TIP_GLIDE: &str = "The view keeps sliding for a moment after you let go of a drag.";
const TIP_FOLLOW: &str = "Moves the view when the cursor gets near the edge of the screen.";
const TIP_FREEZE: &str = "Zooms into a still capture of the screen, so what's underneath stops moving.";
const TIP_FREEZE_UNUSED: &str = "Not used with Zoom only this monitor, which always zooms a screenshot.";
const TIP_PIN: &str = "With the shortcut held, the Keep the zoom key keeps the zoom after you let go. \
Esc ends it.";
const TIP_UPDATE: &str = "Checks GitHub at startup and every 30 minutes, and installs new versions \
when you're not zooming.";
const TIP_PAUSE: &str = "Turns the shortcut off until you turn this off or restart Zoomer.";

/// Ancho de los tooltips y cuanto se espera con el mouse encima para mostrarlos.
const TIP_W: f32 = 320.0;
const TIP_DELAY_MS: u32 = 450;
const TIP_TIMER: usize = 1;

fn tip_of(it: &Item) -> Option<&'static str> {
    match it.kind {
        Kind::Toggle { tip, .. } => tip,
        _ => None,
    }
}

fn layout(st: &State, g: &Gfx) -> Layout {
    let c = &st.cfg;
    let w = 2.0 * COL_W;
    let mut b = Builder { items: Vec::new(), y: 0.0, cl: 0.0, cr: 0.0, cell_small: g.cell_small };

    // Izquierda: el zoom y la linterna.
    b.column(0.0);
    b.section("ZOOM");
    b.seg(
        ID_SPEED,
        "Zoom speed",
        Speed::ALL.iter().map(|s| s.label().to_string()).collect(),
        Speed::ALL.iter().position(|s| *s == c.speed),
    );
    b.seg(
        ID_MAX,
        "Max zoom",
        MAX_ZOOMS.iter().map(|z| format!("{z}\u{00d7}")).collect(),
        MAX_ZOOMS.iter().position(|z| *z == c.max_zoom),
    );
    b.toggle(ID_SHOT, "Zoom only this monitor", c.screenshot_zoom, Some(TIP_SHOT), false);
    b.toggle(ID_EVEN, "Even zoom steps", c.even_zoom, Some(TIP_EVEN), false);
    if st.smoothing || c.screenshot_zoom {
        b.toggle(ID_SMOOTH, "Smooth pixels", c.smooth, Some(TIP_SMOOTH), false);
    }
    b.toggle(ID_GLIDE, "Glide after drag", c.glide, Some(TIP_GLIDE), false);
    b.toggle(ID_ANIMATE, "Animate zoom out", c.animate_out, None, false);
    b.toggle(ID_FOLLOW, "Follow cursor at edges", c.follow_edges, Some(TIP_FOLLOW), false);
    let freeze_tip = if c.screenshot_zoom { TIP_FREEZE_UNUSED } else { TIP_FREEZE };
    b.toggle(ID_FREEZE, "Freeze screen while zoomed", c.freeze, Some(freeze_tip), c.screenshot_zoom);
    b.toggle(ID_PIN, "Key to keep the zoom", c.pin_key, Some(TIP_PIN), false);
    b.section("FLASHLIGHT");
    b.seg(
        ID_FLASH,
        "Size",
        FLASHLIGHT_SIZES.iter().map(|(_, l)| l.to_string()).collect(),
        FLASHLIGHT_SIZES.iter().position(|(r, _)| *r == c.flashlight_radius),
    );
    b.seg(
        ID_DARK,
        "Darkness",
        FLASHLIGHT_DARKNESS.iter().map(|(_, l)| l.to_string()).collect(),
        FLASHLIGHT_DARKNESS.iter().position(|(d, _)| (d - c.flashlight_darkness).abs() < 0.001),
    );
    let left_end = b.y;

    // Derecha: las teclas y la app. Las acciones se aprietan junto con el atajo.
    b.column(COL_W);
    b.section("KEYS");
    b.key(Field::Combo, "Hold to zoom", c.combo.label());
    b.key(Field::Action(KEY_FLASHLIGHT), "Flashlight", c.keys[KEY_FLASHLIGHT].label());
    b.key(Field::Action(KEY_BIGGER), "Bigger flashlight", c.keys[KEY_BIGGER].label());
    b.key(Field::Action(KEY_SMALLER), "Smaller flashlight", c.keys[KEY_SMALLER].label());
    b.key(Field::Action(KEY_PIN), "Keep the zoom", c.keys[KEY_PIN].label());
    b.section("APP");
    b.toggle(ID_AUTOSTART, "Start with Windows", c.start_with_windows, None, false);
    b.toggle(ID_AUTOUPDATE, "Update automatically", c.auto_update, Some(TIP_UPDATE), false);
    b.toggle(ID_PAUSE, "Pause zooming", st.paused, Some(TIP_PAUSE), false);

    let footer_y = left_end.max(b.y) + 12.0;
    let label = "Check for updates";
    let bw = chars(label) * g.cell_small + 28.0;
    let by = footer_y + (FOOTER_H - 30.0) / 2.0;
    b.items.push(Item { r: R::new(w - PAD - bw, by, w - PAD, by + 30.0), kind: Kind::Check });
    // La X va ultima en el orden de Tab.
    b.items.push(Item { r: R::new(w - PAD - 26.0, 10.0, w - PAD + 4.0, 40.0), kind: Kind::Close });
    Layout { items: b.items, w, h: footer_y + FOOTER_H, footer_y, split_x: COL_W }
}

fn hit(l: &Layout, x: f32, y: f32) -> Option<Spot> {
    l.items.iter().enumerate().find_map(|(i, it)| match &it.kind {
        Kind::Seg { segs, .. } => segs.iter().position(|s| s.has(x, y)).map(|j| (i, Some(j))),
        Kind::Section(_) => None,
        _ => it.r.has(x, y).then_some((i, None)),
    })
}

// ---- Dibujo ----

unsafe fn text_format(dw: &IDWriteFactory, family: &str, size: f32, align: DWRITE_TEXT_ALIGNMENT) -> windows::core::Result<IDWriteTextFormat> {
    let f = dw.CreateTextFormat(
        &HSTRING::from(family),
        None,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        w!("en-us"),
    )?;
    f.SetTextAlignment(align)?;
    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    Ok(f)
}

unsafe fn cell_width(dw: &IDWriteFactory, f: &IDWriteTextFormat) -> f32 {
    let probe = wide("0000000000");
    dw.CreateTextLayout(&probe, f, 1000.0, 100.0)
        .and_then(|l| {
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace / 10.0)
        })
        .unwrap_or(7.5)
}

/// La primera de las fuentes mono que este instalada (no se empaqueta ninguna: el exe es chico).
unsafe fn pick_font(dw: &IDWriteFactory) -> &'static str {
    let mut coll: Option<IDWriteFontCollection> = None;
    if dw.GetSystemFontCollection(&mut coll, false).is_ok() {
        if let Some(c) = coll {
            for name in FONTS {
                let mut index = 0u32;
                let mut exists = BOOL(0);
                if c.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists).is_ok() && exists.as_bool() {
                    return name;
                }
            }
        }
    }
    "Consolas"
}

unsafe fn make_gfx() -> windows::core::Result<Gfx> {
    let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
    let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let family = pick_font(&dw);
    let body = text_format(&dw, family, 13.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
    let small = text_format(&dw, family, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
    let small_center = text_format(&dw, family, 12.0, DWRITE_TEXT_ALIGNMENT_CENTER)?;
    let cell = cell_width(&dw, &body);
    let cell_small = cell_width(&dw, &small);
    let tip = text_format(&dw, family, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
    tip.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
    tip.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
    Ok(Gfx { factory, dw, tip, body, small, small_center, cell, cell_small })
}

struct Painter<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    /// Un pixel fisico, en DIP.
    px: f32,
}

impl Painter<'_> {
    unsafe fn fill(&self, r: R, c: u32, a: f32) {
        self.brush.SetColor(&color(c, a));
        self.rt.FillRectangle(&r.d2d(), self.brush);
    }
    unsafe fn round(&self, r: R, radius: f32, c: u32, a: f32) {
        self.brush.SetColor(&color(c, a));
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        self.rt.FillRoundedRectangle(&rr, self.brush);
    }
    /// Borde de un pixel fisico, por dentro del rectangulo.
    unsafe fn outline(&self, r: R, radius: f32, c: u32) {
        self.brush.SetColor(&color(c, 1.0));
        let h = self.px / 2.0;
        let rr = D2D1_ROUNDED_RECT { rect: r.inset(h, h).d2d(), radiusX: radius - h, radiusY: radius - h };
        self.rt.DrawRoundedRectangle(&rr, self.brush, self.px, None);
    }
    unsafe fn circle(&self, x: f32, y: f32, radius: f32, c: u32) {
        self.brush.SetColor(&color(c, 1.0));
        let e = D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        self.rt.FillEllipse(&e, self.brush);
    }
    unsafe fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: u32) {
        self.brush.SetColor(&color(c, 1.0));
        let p = |x, y| windows_numerics::Vector2 { X: x, Y: y };
        self.rt.DrawLine(p(x0, y0), p(x1, y1), self.brush, width, None);
    }
    unsafe fn text(&self, f: &IDWriteTextFormat, s: &str, r: R, c: u32) {
        self.brush.SetColor(&color(c, 1.0));
        self.rt.DrawText(&wide(s), f, &r.d2d(), self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}

fn status_text(s: Status) -> (String, u32) {
    match s {
        Status::Idle => (format!("Zoomer {}", update::CURRENT), TEXT_3),
        Status::Checking => ("Checking\u{2026}".into(), TEXT_2),
        Status::UpToDate => ("Up to date".into(), OK),
        Status::Failed => ("Could not check".into(), DANGER),
    }
}

unsafe fn paint(st: &mut State) -> windows::core::Result<()> {
    if st.gfx.is_none() {
        st.gfx = Some(make_gfx()?);
    }
    let g = st.gfx.as_ref().unwrap();
    if st.rt.is_none() {
        let mut rc = RECT::default();
        let _ = GetClientRect(st.hwnd, &mut rc);
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 0.0,
            dpiY: 0.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: st.hwnd,
            pixelSize: D2D_SIZE_U { width: rc.right as u32, height: rc.bottom as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = g.factory.CreateHwndRenderTarget(&props, &hp)?;
        // Sobre fondo con alfa no hay ClearType.
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        st.brush = Some(rt.CreateSolidColorBrush(&color(TEXT, 1.0), None)?);
        st.rt = Some(rt);
    }
    let rt = st.rt.as_ref().unwrap();
    let dpi = st.dpi as f32;
    rt.SetDpi(dpi, dpi);
    let p = Painter { rt, brush: st.brush.as_ref().unwrap(), px: 96.0 / dpi };
    let l = st.layout.as_ref().unwrap();
    let focus_item = st.keyboard.then(|| focusables(l).get(st.focus).copied()).flatten();

    rt.BeginDraw();
    rt.Clear(Some(&color(0, 0.0)));
    p.fill(R::new(0.0, 0.0, l.w, l.h), BG, if st.glass { GLASS_ALPHA } else { 1.0 });

    // Titulo.
    p.text(&g.body, "Zoomer", R::new(PAD, 0.0, l.w, TITLE_H), TEXT);
    if st.paused {
        let x = PAD + 7.0 * g.cell;
        p.text(&g.small, "paused", R::new(x, 0.0, l.w, TITLE_H), WARN);
    }

    for (i, it) in l.items.iter().enumerate() {
        let hover = st.hover.filter(|h| h.0 == i);
        let pressed = st.pressed.is_some_and(|h| h.0 == i);
        match &it.kind {
            Kind::Section(name) => {
                p.text(&g.small, name, R::new(it.r.l, it.r.t + 8.0, it.r.r, it.r.b), TEXT_2);
            }
            Kind::Toggle { label, on, dim, .. } => {
                if hover.is_some() {
                    p.round(it.r, RADIUS, 0xffffff, if pressed { HOVER * 2.0 } else { HOVER });
                }
                p.text(&g.body, label, R::new(it.r.l + 8.0, it.r.t, it.r.r, it.r.b), if *dim { TEXT_3 } else { TEXT });
                // Interruptor: prendido = acento lleno con la perilla a la derecha.
                let cy = (it.r.t + it.r.b) / 2.0;
                let track = R::new(it.r.r - 8.0 - 30.0, cy - 8.0, it.r.r - 8.0, cy + 8.0);
                if *on {
                    p.round(track, 8.0, ACCENT, 1.0);
                    p.circle(track.r - 8.0, cy, 5.0, ACCENT_INK);
                } else {
                    p.round(track, 8.0, PANEL_2, 1.0);
                    p.outline(track, 8.0, LINE_STRONG);
                    p.circle(track.l + 8.0, cy, 5.0, TEXT_3);
                }
            }
            Kind::Seg { label, label_r, opts, sel, segs, .. } => {
                p.text(&g.body, label, *label_r, TEXT);
                p.round(it.r, RADIUS, PANEL, 0.9);
                p.outline(it.r, RADIUS, LINE);
                for (j, (s, o)) in segs.iter().zip(opts).enumerate() {
                    let ink = if *sel == Some(j) {
                        p.round(*s, RADIUS_SM, ACCENT, 1.0);
                        ACCENT_INK
                    } else if hover.is_some_and(|h| h.1 == Some(j)) {
                        p.round(*s, RADIUS_SM, 0xffffff, if pressed { HOVER * 2.0 } else { HOVER });
                        TEXT
                    } else {
                        TEXT_2
                    };
                    p.text(&g.small_center, o, *s, ink);
                }
            }
            Kind::Close => {
                if hover.is_some() {
                    p.round(it.r, RADIUS, 0xffffff, HOVER);
                }
                let (cx, cy) = ((it.r.l + it.r.r) / 2.0, (it.r.t + it.r.b) / 2.0);
                let k = 4.5;
                let ink = if hover.is_some() { TEXT } else { TEXT_2 };
                p.line(cx - k, cy - k, cx + k, cy + k, 1.2, ink);
                p.line(cx - k, cy + k, cx + k, cy - k, 1.2, ink);
            }
            Kind::KeyField { field, label, value, label_r } => {
                p.text(&g.body, label, *label_r, TEXT);
                let rec = st.recording.filter(|r| r.item == i);
                p.round(it.r, RADIUS, PANEL, 0.9);
                let edge = if rec.is_some() {
                    ACCENT
                } else if hover.is_some() {
                    LINE_STRONG
                } else {
                    LINE
                };
                p.outline(it.r, RADIUS, edge);
                let (t, ink) = match rec {
                    Some(r) if r.acc != 0 => (Combo(r.acc).label(), TEXT),
                    Some(_) if *field == Field::Combo => ("Press keys".to_string(), TEXT_2),
                    Some(_) => ("Press a key".to_string(), TEXT_2),
                    None => (value.clone(), TEXT),
                };
                p.text(&g.small_center, &t, it.r, ink);
            }
            Kind::Check => {
                if hover.is_some() {
                    p.round(it.r, RADIUS, 0xffffff, if pressed { HOVER * 2.0 } else { HOVER });
                }
                p.outline(it.r, RADIUS, LINE_STRONG);
                p.text(&g.small_center, "Check for updates", it.r, TEXT);
            }
        }
        if focus_item == Some(i) {
            p.outline(it.r.inset(-2.0, -2.0), RADIUS + 2.0, ACCENT);
        }
    }

    // Tooltip: flota sobre lo demas, casi opaco, abajo de la fila (o arriba si no entra).
    let tip_item = if st.keyboard { focus_item } else { st.tip };
    if let Some((it, text)) = tip_item.and_then(|i| l.items.get(i)).and_then(|it| tip_of(it).map(|t| (it, t))) {
        let inner = TIP_W - 24.0;
        if let Ok(layout) = g.dw.CreateTextLayout(&wide(text), &g.tip, inner, 1000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            let h = m.height + 18.0;
            let x = (it.r.l + 8.0).min(l.w - 8.0 - TIP_W).max(8.0);
            let mut y = it.r.b + 4.0;
            if y + h > l.h - 8.0 {
                y = it.r.t - 4.0 - h;
            }
            let b = R::new(x, y, x + TIP_W, y + h);
            p.round(b, RADIUS, PANEL_2, 0.97);
            p.outline(b, RADIUS, LINE_STRONG);
            p.brush.SetColor(&color(TEXT, 1.0));
            rt.DrawTextLayout(
                windows_numerics::Vector2 { X: x + 12.0, Y: y + 9.0 },
                &layout,
                p.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
    }

    // Division entre columnas.
    p.fill(R::new(l.split_x, TITLE_H, l.split_x + p.px, l.footer_y - 12.0), LINE, 1.0);

    // Pie: linea, version o resultado del chequeo.
    p.fill(R::new(0.0, l.footer_y, l.w, l.footer_y + p.px), LINE, 1.0);
    let (s, c) = status_text(st.status);
    p.text(&g.small, &s, R::new(PAD, l.footer_y, l.w, l.footer_y + FOOTER_H), c);

    let r = rt.EndDraw(None, None);
    if r.as_ref().is_err_and(|e| e.code() == D2DERR_RECREATE_TARGET) {
        st.rt = None;
        st.brush = None;
    }
    r
}

fn focusables(l: &Layout) -> Vec<usize> {
    l.items.iter().enumerate().filter(|(_, it)| it.kind.focusable()).map(|(i, _)| i).collect()
}

// ---- Acciones ----

enum Act {
    None,
    Post(u32),
    Hide,
}

/// Lo que hace activar un item (clic, Espacio o Enter). En los segmentados, `pick` es la opcion.
fn activate(st: &mut State, i: usize, pick: Option<usize>) -> Act {
    let Some(l) = st.layout.as_ref() else { return Act::None };
    match &l.items[i].kind {
        Kind::Toggle { id, .. } => Act::Post(*id),
        Kind::Seg { base, sel, opts, .. } => {
            let j = pick.unwrap_or_else(|| sel.map_or(0, |s| (s + 1) % opts.len()));
            if Some(j) == *sel {
                Act::None
            } else {
                Act::Post(base + j as u32)
            }
        }
        Kind::Check => {
            st.status = Status::Checking;
            Act::Post(ID_CHECK)
        }
        Kind::KeyField { .. } => {
            st.recording = Some(Rec { item: i, acc: 0 });
            Act::None
        }
        Kind::Close => Act::Hide,
        Kind::Section(_) => Act::None,
    }
}

fn run(hwnd: HWND, a: Act) {
    match a {
        Act::None => {}
        Act::Post(id) => {
            let owner = with(|s| s.owner).unwrap_or_default();
            unsafe {
                let _ = PostMessageW(Some(owner), WM_Z_SETTING, WPARAM(id as usize), LPARAM(0));
            }
        }
        Act::Hide => hide(hwnd),
    }
    invalidate(hwnd);
}

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn hide(hwnd: HWND) {
    let quit = with(|s| {
        s.closed_at = Some(Instant::now());
        s.hover = None;
        s.pressed = None;
        s.keyboard = false;
        s.recording = None;
        s.tip = None;
        // El render target ocupa memoria de video: se suelta mientras no se ve.
        s.rt = None;
        s.brush = None;
        s.quit_on_hide
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        if quit == Some(true) {
            PostQuitMessage(0);
        }
    }
}

fn on_key(hwnd: HWND, vk: VIRTUAL_KEY) {
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
    let act = with(|s| {
        let Some(l) = s.layout.as_ref() else { return Act::None };
        let f = focusables(l);
        if f.is_empty() {
            return Act::None;
        }
        let cur = f[s.focus.min(f.len() - 1)];
        let step = |s: &mut State, d: isize| {
            s.keyboard = true;
            s.focus = (s.focus as isize + d).rem_euclid(f.len() as isize) as usize;
            Act::None
        };
        match vk {
            VK_ESCAPE => Act::Hide,
            VK_TAB => step(s, if shift { -1 } else { 1 }),
            VK_DOWN => step(s, 1),
            VK_UP => step(s, -1),
            VK_LEFT | VK_RIGHT => {
                s.keyboard = true;
                if let Kind::Seg { sel, opts, .. } = &l.items[cur].kind {
                    let n = opts.len() as isize;
                    let d = if vk == VK_LEFT { -1 } else { 1 };
                    let j = sel.map_or(0, |j| (j as isize + d).clamp(0, n - 1)) as usize;
                    activate(s, cur, Some(j))
                } else {
                    Act::None
                }
            }
            VK_SPACE | VK_RETURN => {
                s.keyboard = true;
                activate(s, cur, None)
            }
            _ => Act::None,
        }
    });
    run(hwnd, act.unwrap_or(Act::None));
}

/// Si hay un campo grabando, la tecla es para el: el atajo se arma con los modificadores apretados
/// y queda al soltarlos todos; una accion toma la primera tecla comun. Esc cancela. Devuelve si la
/// tecla se uso.
fn record_key(hwnd: HWND, vk: u16, down: bool, repeat: bool) -> bool {
    let act = with(|s| {
        let rec = s.recording?;
        let field = match &s.layout.as_ref()?.items.get(rec.item)?.kind {
            Kind::KeyField { field, .. } => *field,
            _ => return None,
        };
        if down && (vk == VK_LWIN.0 || vk == VK_RWIN.0) {
            // Sin esto, soltar Win abre el menu Inicio (y la ventana se cierra).
            input::send_mask_key();
        }
        if down && vk == Key::ESCAPE {
            s.recording = None;
            return Some(Act::None);
        }
        Some(match field {
            Field::Combo => {
                let now = input::mods_down().0;
                if down {
                    s.recording = Some(Rec { acc: rec.acc | now, ..rec });
                    Act::None
                } else if now == 0 && rec.acc != 0 {
                    s.recording = None;
                    Act::Post(ID_COMBO + rec.acc as u32)
                } else {
                    Act::None
                }
            }
            Field::Action(i) if down && !repeat && Key::allowed(vk) => {
                s.recording = None;
                Act::Post(ID_KEY + 256 * i as u32 + vk as u32)
            }
            Field::Action(_) => Act::None,
        })
    })
    .flatten();
    match act {
        Some(a) => {
            run(hwnd, a);
            true
        }
        None => false,
    }
}

fn mouse_at(lparam: LPARAM, dpi: u32) -> (f32, f32) {
    let x = (lparam.0 & 0xffff) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
    let k = 96.0 / dpi as f32;
    (x * k, y * k)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Toda la ventana es area de cliente (sin marco visible), pero conserva el marco para que
        // Windows le ponga sombra, esquinas redondeadas y Acrylic.
        WM_NCCALCSIZE => LRESULT(0),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            if let Some(Err(e)) = with(|s| paint(s)) {
                crate::log::write(&format!("ajustes: no se pudo dibujar: {e}"));
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            let (w, h) = ((lparam.0 & 0xffff) as u32, ((lparam.0 >> 16) & 0xffff) as u32);
            with(|s| {
                if let Some(rt) = &s.rt {
                    let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // En la vista previa de desarrollo no se cierra al perder el foco.
            if (wparam.0 & 0xffff) as u32 == WA_INACTIVE && with(|s| s.quit_on_hide) != Some(true) {
                hide(hwnd);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            with(|s| s.dpi = (wparam.0 & 0xffff) as u32);
            place(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let changed = with(|s| {
                if !s.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    s.tracking = TrackMouseEvent(&mut t).is_ok();
                }
                let (x, y) = mouse_at(lparam, s.dpi);
                let h = s.layout.as_ref().and_then(|l| hit(l, x, y));
                let changed = h != s.hover;
                if changed {
                    // Si ya se estaba viendo un tooltip, el siguiente aparece sin esperar.
                    let warm = s.tip.is_some();
                    s.tip = None;
                    let _ = KillTimer(Some(hwnd), TIP_TIMER);
                    let with_tip = h.map(|h| h.0).filter(|i| s.layout.as_ref().and_then(|l| l.items.get(*i)).and_then(tip_of).is_some());
                    if let Some(i) = with_tip {
                        if warm {
                            s.tip = Some(i);
                        } else {
                            SetTimer(Some(hwnd), TIP_TIMER, TIP_DELAY_MS, None);
                        }
                    }
                }
                s.hover = h;
                changed
            });
            if changed == Some(true) {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with(|s| {
                s.tracking = false;
                s.hover = None;
                s.pressed = None;
                s.tip = None;
            });
            let _ = KillTimer(Some(hwnd), TIP_TIMER);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIP_TIMER => {
            let _ = KillTimer(Some(hwnd), TIP_TIMER);
            with(|s| s.tip = s.hover.map(|h| h.0));
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with(|s| {
                let (x, y) = mouse_at(lparam, s.dpi);
                s.pressed = s.layout.as_ref().and_then(|l| hit(l, x, y));
                s.keyboard = false;
                s.recording = None;
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let act = with(|s| {
                let (x, y) = mouse_at(lparam, s.dpi);
                let up = s.layout.as_ref().and_then(|l| hit(l, x, y));
                let down = s.pressed.take();
                match (down, up) {
                    (Some(d), Some(u)) if d == u => {
                        if let Some(f) = s.layout.as_ref().and_then(|l| focusables(l).iter().position(|i| *i == u.0)) {
                            s.focus = f;
                        }
                        activate(s, u.0, u.1)
                    }
                    _ => Act::None,
                }
            });
            run(hwnd, act.unwrap_or(Act::None));
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let repeat = lparam.0 & (1 << 30) != 0;
            if !record_key(hwnd, wparam.0 as u16, true, repeat) {
                on_key(hwnd, VIRTUAL_KEY(wparam.0 as u16));
            }
            LRESULT(0)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            record_key(hwnd, wparam.0 as u16, false, false);
            LRESULT(0)
        }
        // Sin esto, Alt + una letra hace sonar el aviso de Windows.
        WM_CHAR | WM_SYSCHAR => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---- Ventana ----

/// "Efectos de transparencia" de Windows (Personalizacion > Colores). Apagado = fondo opaco.
fn transparency_on() -> bool {
    let mut v: u32 = 1;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_err() || v != 0
}

unsafe fn dwm_set<T>(hwnd: HWND, attr: DWMWINDOWATTRIBUTE, v: &T) -> bool {
    DwmSetWindowAttribute(hwnd, attr, v as *const T as *const _, std::mem::size_of::<T>() as u32).is_ok()
}

fn create(owner: HWND) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: w!("ZoomerSettings"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("ZoomerSettings"),
            w!("Zoomer settings"),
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
        .ok()?;
        dwm_set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &BOOL(1));
        dwm_set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND);
        dwm_set(hwnd, DWMWA_BORDER_COLOR, &COLORREF(LINE_STRONG));
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        // Acrylic (Windows 11 22H2+). Si no esta, el fondo se pinta opaco.
        let acrylic = dwm_set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_TRANSIENTWINDOW);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let st = State {
            hwnd,
            owner,
            cfg: Config::default(),
            paused: false,
            smoothing: true,
            status: Status::Idle,
            gfx: None,
            rt: None,
            brush: None,
            layout: None,
            dpi: 96,
            glass: acrylic && transparency_on(),
            hover: None,
            pressed: None,
            focus: 0,
            keyboard: false,
            tracking: false,
            closed_at: None,
            quit_on_hide: false,
            recording: None,
            tip: None,
        };
        ST.with(|s| *s.borrow_mut() = Some(st));
        Some(hwnd)
    }
}

/// Donde va la ventana: arriba del icono de la bandeja (o del cursor), dentro del area de trabajo.
fn place(hwnd: HWND) {
    let Some((owner, size)) = with(|s| {
        if s.gfx.is_none() {
            s.gfx = unsafe { make_gfx() }.ok();
        }
        let g = s.gfx.as_ref()?;
        let l = layout(s, g);
        let size = (l.w, l.h);
        s.layout = Some(l);
        Some((s.owner, size))
    })
    .flatten() else {
        return;
    };
    unsafe {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: owner,
            uID: 1,
            ..Default::default()
        };
        let anchor = Shell_NotifyIconGetRect(&id).ok().filter(|r| r.right > r.left).unwrap_or_else(|| {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }
        });
        let center = POINT { x: (anchor.left + anchor.right) / 2, y: (anchor.top + anchor.bottom) / 2 };
        let hmon = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hmon, &mut mi);
        let work = mi.rcWork;
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        with(|s| s.dpi = dx);
        let k = dx as f32 / 96.0;
        let gap = (GAP * k).round() as i32;
        let w = (size.0 * k).ceil() as i32;
        let h = ((size.1 * k).ceil() as i32).min(work.bottom - work.top - 2 * gap);
        // La barra de tareas puede estar en cualquier borde: la ventana va del lado del icono.
        let x = if center.x < work.left {
            work.left + gap
        } else if center.x >= work.right {
            work.right - gap - w
        } else {
            (center.x - w / 2).clamp(work.left + gap, work.right - gap - w)
        };
        let y = if center.y < work.top {
            work.top + gap
        } else {
            work.bottom - gap - h
        };
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }
}

fn window() -> Option<HWND> {
    with(|s| s.hwnd)
}

/// Clic izquierdo en el icono: abre la ventana, o la cierra si ya estaba abierta. Un clic en el
/// icono con la ventana abierta primero la desactiva (y la cierra): ese clic no la vuelve a abrir.
pub fn toggle(owner: HWND, cfg: &Config, paused: bool, smoothing: bool) {
    let hwnd = window().or_else(|| create(owner));
    let Some(hwnd) = hwnd else { return };
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let just_closed = with(|s| s.closed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(400))).unwrap_or(false);
    if visible {
        hide(hwnd);
    } else if !just_closed {
        open(owner, cfg, paused, smoothing);
    }
}

pub fn open(owner: HWND, cfg: &Config, paused: bool, smoothing: bool) {
    let hwnd = window().or_else(|| create(owner));
    let Some(hwnd) = hwnd else { return };
    with(|s| {
        s.cfg = cfg.clone();
        s.paused = paused;
        s.smoothing = smoothing;
        s.status = Status::Idle;
        s.focus = 0;
    });
    place(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    invalidate(hwnd);
}

/// La app aplico un cambio: redibujar con la config nueva.
pub fn refresh(cfg: &Config, paused: bool) {
    let hwnd = with(|s| {
        s.cfg = cfg.clone();
        s.paused = paused;
        let l = s.gfx.as_ref().map(|g| layout(s, g));
        if l.is_some() {
            s.layout = l;
        }
        s.hwnd
    });
    if let Some(h) = hwnd {
        invalidate(h);
    }
}

/// Resultado de "Check for updates". Devuelve false si la ventana no esta a la vista (entonces el
/// aviso va como notificacion).
pub fn show_update_result(kind: usize) -> bool {
    let Some(hwnd) = window() else { return false };
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return false;
    }
    with(|s| {
        s.status = match kind {
            update::UP_TO_DATE => Status::UpToDate,
            update::FAILED => Status::Failed,
            _ => Status::Idle,
        };
    });
    invalidate(hwnd);
    true
}

/// Solo en desarrollo: abre la ventana sola, sin hooks ni zoom, y termina al cerrarla.
#[cfg(debug_assertions)]
pub fn preview(owner: HWND, cfg: &Config) {
    open(owner, cfg, false, true);
    with(|s| {
        s.quit_on_hide = true;
        // ZOOMER_PREVIEW_FOCUS=n: arranca con el foco de teclado en el control n (muestra su tooltip).
        if let Some(n) = std::env::var("ZOOMER_PREVIEW_FOCUS").ok().and_then(|v| v.parse().ok()) {
            s.focus = n;
            s.keyboard = true;
        }
    });
    if let Some(h) = window() {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut r);
        }
        println!("{} {} {} {}", r.left, r.top, r.right, r.bottom);
    }
}

// El estado de Zoomer y lo que pasa en cada tick: la sesion de zoom (empieza con el atajo + rueda o
// pellizco en el touchpad, termina al soltar el atajo: con la rueda cualquiera de sus teclas, despues de
// un pellizco todas), la inercia, la linterna, el modo congelar, los comandos de la ventana de ajustes y
// del menu de la bandeja, y las actualizaciones.
//
// Vive en el hilo principal. Nunca se queda prestado mientras corre un bucle modal (menu, cuadros
// de mensaje): los hooks y los ticks siguen llegando en ese momento.

use crate::config::{self, Combo, Config, Key, Speed, FLASHLIGHT_DARKNESS, FLASHLIGHT_SIZES, MAX_ZOOMS};
use crate::input::{self, Cmd, SHARED};
use crate::mag::Mag;
use crate::overlay::{Freeze, IRect, Shade, Shield};
use crate::touchpad::Touchpad;
use crate::update::{self, Staged};
use crate::view::{ease_out, next_scale, Rect, View};
use crate::{autostart, settings, shot, ticker, tray};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostQuitMessage};

/// Que tan rapido la escala alcanza la pedida (1/s): la "inercia" del zoom de boomer.
const ZOOM_RATE: f64 = 18.0;
/// Friccion del deslizamiento despues de arrastrar (boomer: drag_friction = 6).
const GLIDE_FRICTION: f64 = 6.0;
/// Por debajo de esta velocidad en pantalla (px/s) el deslizamiento se corta (boomer: 15).
const GLIDE_MIN: f64 = 15.0;
/// Duracion de la vuelta a 1x al soltar.
const OUT_SECS: f64 = 0.15;
/// Velocidad del fundido de la linterna (boomer: 6 por segundo).
const FLASH_FADE: f64 = 6.0;
/// Margen de "Follow cursor at edges", en pixeles de pantalla.
const FOLLOW_MARGIN: f64 = 24.0;
/// Deslizar dos dedos por esta distancia (mm) mueve la vista un ancho de pantalla.
const SLIDE_MM: f64 = 100.0;
/// Si algun touchpad ademas manda rueda por el mismo gesto, se ignora hasta este tiempo despues.
const TOUCH_WHEEL: Duration = Duration::from_millis(1000);

// Comandos de la ventana de ajustes y del menu de la bandeja.
pub const ID_SETTINGS: u32 = 1;
pub const ID_PAUSE: u32 = 2;
pub const ID_COMBO: u32 = 100; // + bits de Combo (1..=15)
pub const ID_SPEED: u32 = 20; // + indice de Speed::ALL
pub const ID_MAX: u32 = 30; // + indice de MAX_ZOOMS
pub const ID_FLASH: u32 = 40; // + indice de FLASHLIGHT_SIZES
pub const ID_DARK: u32 = 45; // + indice de FLASHLIGHT_DARKNESS
pub const ID_EVEN: u32 = 50;
pub const ID_SMOOTH: u32 = 51;
pub const ID_GLIDE: u32 = 52;
pub const ID_ANIMATE: u32 = 53;
pub const ID_FOLLOW: u32 = 54;
pub const ID_PIN: u32 = 55;
pub const ID_FREEZE: u32 = 56;
pub const ID_SHOT: u32 = 57;
pub const ID_AUTOSTART: u32 = 60;
pub const ID_AUTOUPDATE: u32 = 61;
pub const ID_CHECK: u32 = 62;
pub const ID_EXIT: u32 = 99;
/// + 256 * accion (KEY_* de config) + codigo de tecla.
pub const ID_KEY: u32 = 1000;

pub struct App {
    hwnd: HWND,
    pub cfg: Config,
    cfg_mtime: Option<SystemTime>,
    pub mag: Mag,
    pub paused: bool,
    view: View,
    target: f64,
    monitor: Rect,
    mon_i: IRect,
    session: bool,
    /// Esta sesion hace zoom sobre una captura (shot.rs) en vez de con la Magnification API.
    shot: bool,
    /// Vuelta animada a 1x: desde que vista y cuanto avanzo (0..1).
    ending: Option<(View, f64)>,
    pinned: bool,
    vel: (f64, f64),
    last: Instant,
    flash_on: bool,
    flash_alpha: f64,
    flash_radius: f64,
    shade: Shade,
    freeze: Freeze,
    touch: Touchpad,
    shield: Shield,
    /// Deslizamiento de dos dedos que el tick todavia no proceso, en pixeles de pantalla.
    touch_pan: (f64, f64),
    /// Ultima vez que hubo dos dedos en el touchpad con el atajo apretado.
    touched: Option<Instant>,
    pending_update: Option<Box<Staged>>,
    pub relaunch: Option<PathBuf>,
    pub update_tx: Option<Sender<()>>,
    pub auto_update: Arc<AtomicBool>,
}

/// El atajo sigue apretado (ver input::held).
fn held() -> bool {
    SHARED.with(|s| input::held(&s.borrow()))
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

/// Monitor bajo el punto y su frecuencia de refresco.
fn monitor_at(p: POINT) -> (IRect, u32) {
    unsafe {
        let hmon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let _ = GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO);
        let r = mi.monitorInfo.rcMonitor;
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        let hz = if EnumDisplaySettingsW(PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            && dm.dmDisplayFrequency > 1
        {
            dm.dmDisplayFrequency
        } else {
            60
        };
        (IRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }, hz)
    }
}

fn to_rect(r: IRect) -> Rect {
    Rect { left: r.left as f64, top: r.top as f64, right: r.right as f64, bottom: r.bottom as f64 }
}

impl App {
    pub fn new(hwnd: HWND, cfg: Config) -> App {
        let auto_update = Arc::new(AtomicBool::new(cfg.auto_update));
        let (mon_i, _) = monitor_at(cursor());
        let app = App {
            hwnd,
            flash_radius: cfg.flashlight_radius as f64,
            cfg,
            cfg_mtime: config::modified(),
            mag: Mag::new(),
            paused: false,
            view: View::IDENTITY,
            target: 1.0,
            monitor: to_rect(mon_i),
            mon_i,
            session: false,
            shot: false,
            ending: None,
            pinned: false,
            vel: (0.0, 0.0),
            last: Instant::now(),
            flash_on: false,
            flash_alpha: 0.0,
            shade: Shade::new(),
            freeze: Freeze::new(),
            touch: Touchpad::default(),
            shield: Shield::new(),
            touch_pan: (0.0, 0.0),
            touched: None,
            pending_update: None,
            relaunch: None,
            update_tx: None,
            auto_update,
        };
        app.apply_config();
        app
    }

    /// Pasa la config a las partes que no la leen solas.
    fn apply_config(&self) {
        self.mag.set_smoothing(self.cfg.smooth);
        self.auto_update.store(self.cfg.auto_update, Ordering::Relaxed);
        SHARED.with(|s| {
            let mut s = s.borrow_mut();
            s.combo = self.cfg.combo;
            s.keys = self.cfg.keys;
            s.pin_key = self.cfg.pin_key;
            s.paused = self.paused;
        });
    }

    /// Si el archivo se edito a mano desde la ultima vez, lo relee.
    fn reload_if_changed(&mut self) {
        let m = config::modified();
        if m.is_some() && m != self.cfg_mtime {
            self.cfg_mtime = m;
            let (c, _) = config::load();
            if c.flashlight_radius != self.cfg.flashlight_radius {
                self.flash_radius = c.flashlight_radius as f64;
            }
            self.cfg = c;
            self.apply_config();
        }
    }

    fn save_config(&mut self) {
        config::save(&self.cfg);
        self.cfg_mtime = config::modified();
        self.apply_config();
    }

    // ---- Sesion de zoom ----

    /// Llego rueda o arrastre desde los hooks.
    pub fn on_input(&mut self) {
        let touching = self.touching();
        let wheel = SHARED.with(|s| {
            let mut s = s.borrow_mut();
            if touching {
                s.wheel = 0;
            }
            s.wheel
        });
        if !self.session && wheel != 0 {
            self.start_session();
        }
        if self.session {
            ticker::set_active(true);
        }
    }

    fn touching(&self) -> bool {
        self.touched.is_some_and(|t| t.elapsed() < TOUCH_WHEEL)
    }

    /// Llego un reporte del touchpad (WM_INPUT). Llegan siempre que se lo toca: sin el atajo
    /// apretado ni se leen.
    pub fn on_touch(&mut self, lparam: LPARAM) {
        // Arrastrando con el boton del touchpad suele haber un dedo apretando y otro moviendo: no es
        // un pellizco.
        let dragging = SHARED.with(|s| s.borrow().dragging);
        if self.paused || dragging || !held() {
            self.touch.reset();
            return;
        }
        let Some(m) = self.touch.read(lparam) else { return };
        self.touched = Some(Instant::now());
        let p = cursor();
        self.shield.show(p.x, p.y);
        if m.zoom > 1.0 && !self.session {
            self.start_session();
        }
        if self.session {
            if m.zoom != 1.0 {
                SHARED.with(|s| s.borrow_mut().pinched = true);
            }
            self.target = (self.target * m.zoom.powf(self.cfg.speed.pinch())).clamp(1.0, self.cfg.max_zoom as f64);
            let k = (self.monitor.right - self.monitor.left) / SLIDE_MM;
            self.touch_pan.0 += m.slide.0 * k;
            self.touch_pan.1 += m.slide.1 * k;
        }
        // Tambien sin zoom: el tick saca el escudo al soltar el atajo.
        ticker::set_active(true);
    }

    fn start_session(&mut self) {
        let from_rest = self.ending.is_none() && self.view == View::IDENTITY;
        if from_rest {
            self.reload_if_changed();
            let (m, hz) = monitor_at(cursor());
            self.mon_i = m;
            self.monitor = to_rect(m);
            ticker::set_hz(hz);
            // La captura se saca antes del primer zoom, tal como se ve la pantalla ahora.
            self.shot = self.cfg.screenshot_zoom && shot::show(m);
            if self.shot {
                self.shade.raise();
            } else if self.cfg.freeze {
                self.freeze.show(m);
                self.shade.raise();
            }
        }
        self.ending = None;
        self.session = true;
        self.pinned = false;
        self.target = self.view.scale;
        self.vel = (0.0, 0.0);
        self.touch_pan = (0.0, 0.0);
        self.last = Instant::now();
        SHARED.with(|s| {
            let mut s = s.borrow_mut();
            s.session = true;
            s.pinned = false;
            s.pinched = false;
        });
        input::send_mask_key();
        ticker::set_active(true);
    }

    fn end(&mut self) {
        if !self.session {
            return;
        }
        self.session = false;
        self.pinned = false;
        self.flash_on = false;
        SHARED.with(|s| {
            let mut s = s.borrow_mut();
            s.session = false;
            s.pinned = false;
            s.pinched = false;
            s.dragging = false;
            s.wheel = 0;
            s.pan = (0, 0);
        });
        if self.cfg.animate_out && self.view != View::IDENTITY {
            self.ending = Some((self.view, 0.0));
            ticker::set_active(true);
        } else {
            self.finish();
        }
    }

    fn finish(&mut self) {
        self.ending = None;
        self.view = View::IDENTITY;
        self.mag.reset();
        self.freeze.hide();
        if self.shot {
            shot::hide();
            self.shot = false;
        }
        if let Some(s) = self.pending_update.take() {
            self.apply_update(s);
        }
    }

    pub fn on_release(&mut self) {
        if self.session && !self.pinned {
            self.end();
        }
    }

    pub fn on_key(&mut self, cmd: Cmd) {
        if !self.session {
            return;
        }
        match cmd {
            Cmd::Flashlight => self.flash_on = !self.flash_on,
            Cmd::Bigger => self.flash_radius = (self.flash_radius * 1.15).min(1500.0),
            Cmd::Smaller => self.flash_radius = (self.flash_radius / 1.15).max(30.0),
            Cmd::Pin => {
                if self.cfg.pin_key {
                    self.pinned = !self.pinned;
                    SHARED.with(|s| s.borrow_mut().pinned = self.pinned);
                    if !self.pinned && !held() {
                        self.end();
                    }
                }
            }
            Cmd::End => self.end(),
        }
        ticker::set_active(true);
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64().clamp(0.0, 0.05);
        self.last = now;
        let (wheel, pan, dragging) = SHARED.with(|s| {
            let mut s = s.borrow_mut();
            let r = (s.wheel, s.pan, s.dragging);
            s.wheel = 0;
            s.pan = (0, 0);
            r
        });
        // Dos dedos deslizandose son un arrastre mas.
        let wheel = if self.touching() { 0 } else { wheel };
        let slide = std::mem::take(&mut self.touch_pan);
        let pan = (pan.0 as f64 + slide.0, pan.1 as f64 + slide.1);
        let dragging = dragging || self.touch.sliding();
        let p = cursor();
        let (cx, cy) = (p.x as f64, p.y as f64);

        if self.shield.shown() {
            if held() {
                self.shield.show(p.x, p.y);
            } else {
                self.shield.hide();
                self.touch.reset();
            }
        }

        // Aca termina la sesion despues de un pellizco; con la rueda es la red de seguridad, por si se
        // perdio el "soltar" del atajo.
        if self.session && !self.pinned && !held() {
            self.end();
        }
        // Con el zoom sobre captura, llevar el cursor a otro monitor lo termina.
        let m = self.mon_i;
        if self.session && self.shot && !(p.x >= m.left && p.x < m.right && p.y >= m.top && p.y < m.bottom) {
            self.end();
        }

        if self.session {
            let c = &self.cfg;
            if wheel != 0 {
                self.target = next_scale(
                    self.target,
                    wheel as f64 / 120.0,
                    c.even_zoom,
                    c.speed.add(),
                    c.speed.mul(),
                    c.max_zoom as f64,
                );
            }
            let s0 = self.view.scale;
            let mut s = s0 + (self.target - s0) * (1.0 - (-ZOOM_RATE * dt).exp());
            if (self.target - s).abs() < 0.002 {
                s = self.target;
            }
            if s != s0 {
                self.view.zoom_at(s, cx, cy);
            }
            let s = self.view.scale;

            // Arrastre: el contenido sigue a la mano (el cursor real queda quieto).
            let mut inst = (0.0, 0.0);
            if pan != (0.0, 0.0) {
                let (dx, dy) = (-pan.0 / s, -pan.1 / s);
                self.view.x += dx;
                self.view.y += dy;
                if dt > 0.0 {
                    inst = (dx / dt, dy / dt);
                }
            }
            if dragging {
                self.vel = (self.vel.0 * 0.5 + inst.0 * 0.5, self.vel.1 * 0.5 + inst.1 * 0.5);
            } else if c.glide && self.vel.0.hypot(self.vel.1) * s > GLIDE_MIN {
                self.view.x += self.vel.0 * dt;
                self.view.y += self.vel.1 * dt;
                let k = (-GLIDE_FRICTION * dt).exp();
                self.vel = (self.vel.0 * k, self.vel.1 * k);
            } else {
                self.vel = (0.0, 0.0);
            }

            // Al arrastrar el cursor no sale del monitor (como en boomer, donde lo frena el borde).
            if dragging {
                self.view.follow(cx, cy, self.monitor, 0.0);
            } else if c.follow_edges {
                self.view.follow(cx, cy, self.monitor, FOLLOW_MARGIN);
            }
            let (hx, hy) = self.view.clamp(self.monitor);
            if hx {
                self.vel.0 = 0.0;
            }
            if hy {
                self.vel.1 = 0.0;
            }
        } else if let Some((from, t)) = self.ending {
            let t = t + dt / OUT_SECS;
            if t >= 1.0 {
                self.finish();
            } else {
                self.view = View::lerp(from, View::IDENTITY, ease_out(t));
                self.ending = Some((from, t));
            }
        }

        if self.shot {
            shot::draw(&self.view, self.cfg.smooth);
        } else {
            self.mag.set(&self.view);
        }

        let goal = if self.flash_on { self.cfg.flashlight_darkness } else { 0.0 };
        let step = FLASH_FADE * dt;
        self.flash_alpha = if goal > self.flash_alpha {
            (self.flash_alpha + step).min(goal)
        } else {
            (self.flash_alpha - step).max(goal)
        };
        // Con la Magnification API la sombra tambien se amplia: el agujero se dibuja chico.
        let r = if self.shot { self.flash_radius } else { self.flash_radius / self.view.scale }.round() as i32;
        self.shade.update(self.mon_i, (self.flash_alpha * 255.0) as u8, p.x, p.y, r);

        ticker::set_active(self.session || self.ending.is_some() || self.flash_alpha > 0.0 || self.shield.shown());
    }

    // ---- Ajustes y menu de la bandeja ----

    pub fn set_paused(&mut self, on: bool) {
        self.paused = on;
        self.apply_config();
        let tip = if on { "Zoomer (paused)".to_string() } else { format!("Zoomer {}", update::CURRENT) };
        tray::set_tip(self.hwnd, &tip);
    }

    pub fn command(&mut self, id: u32) {
        let c = &mut self.cfg;
        let idx = |base: u32, len: usize| (id >= base && id < base + len as u32).then(|| (id - base) as usize);
        if let Some(bits) = idx(ID_COMBO + 1, 15) {
            c.combo = Combo(bits as u8 + 1);
        } else if let Some(i) = idx(ID_SPEED, Speed::ALL.len()) {
            c.speed = Speed::ALL[i];
        } else if let Some(i) = idx(ID_MAX, MAX_ZOOMS.len()) {
            c.max_zoom = MAX_ZOOMS[i];
        } else if let Some(i) = idx(ID_FLASH, FLASHLIGHT_SIZES.len()) {
            c.flashlight_radius = FLASHLIGHT_SIZES[i].0;
            self.flash_radius = c.flashlight_radius as f64;
        } else if let Some(i) = idx(ID_KEY, 4 * 256) {
            if Key::allowed((i % 256) as u16) {
                c.set_key(i / 256, Key((i % 256) as u16));
            }
        } else if let Some(i) = idx(ID_DARK, FLASHLIGHT_DARKNESS.len()) {
            c.flashlight_darkness = FLASHLIGHT_DARKNESS[i].0;
        } else {
            match id {
                ID_PAUSE => {
                    let on = !self.paused;
                    self.set_paused(on);
                    return;
                }
                ID_EVEN => c.even_zoom = !c.even_zoom,
                ID_SMOOTH => c.smooth = !c.smooth,
                ID_GLIDE => c.glide = !c.glide,
                ID_ANIMATE => c.animate_out = !c.animate_out,
                ID_FOLLOW => c.follow_edges = !c.follow_edges,
                ID_PIN => c.pin_key = !c.pin_key,
                ID_FREEZE => c.freeze = !c.freeze,
                ID_SHOT => c.screenshot_zoom = !c.screenshot_zoom,
                ID_AUTOSTART => {
                    c.start_with_windows = !c.start_with_windows;
                    autostart::set(c.start_with_windows);
                }
                ID_AUTOUPDATE => c.auto_update = !c.auto_update,
                ID_CHECK => {
                    if let Some(tx) = &self.update_tx {
                        let _ = tx.send(());
                    }
                    return;
                }
                ID_EXIT => {
                    unsafe { PostQuitMessage(0) };
                    return;
                }
                _ => return,
            }
        }
        self.save_config();
    }

    // ---- Actualizaciones ----

    pub fn on_update(&mut self, kind: usize, staged: Option<Box<Staged>>) {
        match kind {
            // Si la ventana de ajustes esta abierta, el resultado se ve ahi.
            update::UP_TO_DATE if !settings::show_update_result(kind) => tray::notify(
                self.hwnd,
                "Zoomer is up to date",
                &format!("You have the latest version, {}.", update::CURRENT),
            ),
            update::FAILED if !settings::show_update_result(kind) => tray::notify(
                self.hwnd,
                "Could not check for updates",
                "Details are in zoomer.log, in %APPDATA%\\Zoomer.",
            ),
            update::STAGED => {
                if let Some(s) = staged {
                    if self.session || self.ending.is_some() {
                        self.pending_update = Some(s);
                    } else {
                        self.apply_update(s);
                    }
                }
            }
            _ => {}
        }
    }

    fn apply_update(&mut self, s: Box<Staged>) {
        match update::swap(&s) {
            Ok(exe) => {
                crate::log::write(&format!("actualizando a {}", s.version));
                self.relaunch = Some(exe);
                unsafe { PostQuitMessage(0) };
            }
            Err(e) => crate::log::write(&format!("no se pudo instalar {}: {e}", s.version)),
        }
    }
}

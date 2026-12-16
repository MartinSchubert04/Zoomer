// Configuracion: %APPDATA%\Zoomer\config.ini, formato `clave = valor` como el de boomer.
//
// El menu de la bandeja la escribe entera; tambien se puede editar a mano (se relee cuando cambia).
// Claves desconocidas o valores invalidos se ignoran y queda el valor por defecto, asi un archivo
// viejo o roto nunca impide arrancar.

use std::path::PathBuf;
use std::time::SystemTime;

/// Teclas que se mantienen para hacer zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combo {
    /// Por defecto: con las tres casi no choca con ningun atajo de otra app.
    CtrlShiftAlt,
    CtrlShift,
    CtrlAlt,
    CtrlWin,
}

impl Combo {
    pub const ALL: [Combo; 4] = [Combo::CtrlShiftAlt, Combo::CtrlShift, Combo::CtrlAlt, Combo::CtrlWin];

    pub fn key(self) -> &'static str {
        match self {
            Combo::CtrlShiftAlt => "ctrl+shift+alt",
            Combo::CtrlShift => "ctrl+shift",
            Combo::CtrlAlt => "ctrl+alt",
            Combo::CtrlWin => "ctrl+win",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Combo::CtrlShiftAlt => "Ctrl+Shift+Alt",
            Combo::CtrlShift => "Ctrl+Shift",
            Combo::CtrlAlt => "Ctrl+Alt",
            Combo::CtrlWin => "Ctrl+Win",
        }
    }

    fn parse(s: &str) -> Option<Combo> {
        Combo::ALL.into_iter().find(|c| c.key() == s.to_ascii_lowercase().replace(' ', ""))
    }
}

/// Cuanto zoom da cada muesca de la rueda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Slow,
    Normal,
    Fast,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Slow, Speed::Normal, Speed::Fast];

    pub fn key(self) -> &'static str {
        match self {
            Speed::Slow => "slow",
            Speed::Normal => "normal",
            Speed::Fast => "fast",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Slow => "Slow",
            Speed::Normal => "Normal",
            Speed::Fast => "Fast",
        }
    }

    /// Lo que suma una muesca en modo boomer (normal: 1.5 de velocidad / 4 de friccion = 0.375).
    pub fn add(self) -> f64 {
        match self {
            Speed::Slow => 0.2,
            Speed::Normal => 0.375,
            Speed::Fast => 0.75,
        }
    }

    /// Lo que multiplica una muesca en modo parejo.
    pub fn mul(self) -> f64 {
        match self {
            Speed::Slow => 1.1,
            Speed::Normal => 1.2,
            Speed::Fast => 1.4,
        }
    }

    fn parse(s: &str) -> Option<Speed> {
        Speed::ALL.into_iter().find(|v| v.key() == s.to_ascii_lowercase())
    }
}

pub const MAX_ZOOMS: [u32; 4] = [4, 8, 16, 32];
pub const FLASHLIGHT_SIZES: [(u32, &str); 3] = [(120, "Small"), (200, "Medium"), (320, "Large")];

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub combo: Combo,
    pub speed: Speed,
    pub max_zoom: u32,
    /// Radio de la linterna en pixeles de pantalla (boomer: 200).
    pub flashlight_radius: u32,
    /// Cuanto oscurece la linterna, de 0 a 1 (boomer: 0.8).
    pub flashlight_darkness: f64,
    // Mejoras sobre boomer: apagadas por defecto salvo las que boomer ya hacia.
    pub even_zoom: bool,
    pub smooth: bool,
    pub glide: bool,
    pub animate_out: bool,
    pub follow_edges: bool,
    pub pin_key: bool,
    pub freeze: bool,
    pub start_with_windows: bool,
    pub auto_update: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            combo: Combo::CtrlShiftAlt,
            speed: Speed::Normal,
            max_zoom: 16,
            flashlight_radius: 200,
            flashlight_darkness: 0.8,
            even_zoom: false,
            smooth: false,
            glide: true,
            animate_out: true,
            follow_edges: false,
            pin_key: false,
            freeze: false,
            start_with_windows: true,
            auto_update: true,
        }
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}

impl Config {
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            match k.as_str() {
                "shortcut" => c.combo = Combo::parse(v).unwrap_or(c.combo),
                "zoom_speed" => c.speed = Speed::parse(v).unwrap_or(c.speed),
                "max_zoom" => c.max_zoom = v.parse::<u32>().ok().filter(|n| (2..=64).contains(n)).unwrap_or(c.max_zoom),
                "flashlight_radius" => {
                    c.flashlight_radius = v.parse::<u32>().ok().filter(|n| (20..=2000).contains(n)).unwrap_or(c.flashlight_radius)
                }
                "flashlight_darkness" => {
                    c.flashlight_darkness = v.parse::<f64>().ok().filter(|n| (0.05..=1.0).contains(n)).unwrap_or(c.flashlight_darkness)
                }
                "even_zoom" => c.even_zoom = parse_bool(v).unwrap_or(c.even_zoom),
                "smooth_pixels" => c.smooth = parse_bool(v).unwrap_or(c.smooth),
                "glide" => c.glide = parse_bool(v).unwrap_or(c.glide),
                "animate_zoom_out" => c.animate_out = parse_bool(v).unwrap_or(c.animate_out),
                "follow_cursor" => c.follow_edges = parse_bool(v).unwrap_or(c.follow_edges),
                "pin_key" => c.pin_key = parse_bool(v).unwrap_or(c.pin_key),
                "freeze" => c.freeze = parse_bool(v).unwrap_or(c.freeze),
                "start_with_windows" => c.start_with_windows = parse_bool(v).unwrap_or(c.start_with_windows),
                "auto_update" => c.auto_update = parse_bool(v).unwrap_or(c.auto_update),
                _ => {}
            }
        }
        c
    }

    pub fn to_text(&self) -> String {
        let b = |v: bool| if v { "true" } else { "false" };
        format!(
            "# Zoomer settings. The tray menu rewrites this file; hand edits are picked up on the next zoom.\n\
             \n\
             # Keys to hold while scrolling: ctrl+shift+alt, ctrl+shift, ctrl+alt or ctrl+win\n\
             shortcut = {}\n\
             # slow, normal or fast\n\
             zoom_speed = {}\n\
             # 2 to 64\n\
             max_zoom = {}\n\
             # Each wheel notch multiplies the zoom (true) or adds a fixed amount, like boomer (false)\n\
             even_zoom = {}\n\
             # Bilinear smoothing (true) or sharp pixels, like boomer (false)\n\
             smooth_pixels = {}\n\
             # Keep sliding after a drag\n\
             glide = {}\n\
             # Animate back to 1x when you let go\n\
             animate_zoom_out = {}\n\
             # Move the view when the cursor reaches the edge\n\
             follow_cursor = {}\n\
             # Z while zoomed keeps the zoom after you let go (Esc ends it)\n\
             pin_key = {}\n\
             # Zoom into a still capture of the screen instead of the live screen\n\
             freeze = {}\n\
             \n\
             # Flashlight (F while zoomed): radius in screen pixels and darkness from 0.05 to 1\n\
             flashlight_radius = {}\n\
             flashlight_darkness = {}\n\
             \n\
             start_with_windows = {}\n\
             auto_update = {}\n",
            self.combo.key(),
            self.speed.key(),
            self.max_zoom,
            b(self.even_zoom),
            b(self.smooth),
            b(self.glide),
            b(self.animate_out),
            b(self.follow_edges),
            b(self.pin_key),
            b(self.freeze),
            self.flashlight_radius,
            self.flashlight_darkness,
            b(self.start_with_windows),
            b(self.auto_update),
        )
    }
}

/// %APPDATA%\Zoomer (se crea si no existe).
pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let d = base.join("Zoomer");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn path() -> PathBuf {
    dir().join("config.ini")
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

/// Lee la config; la segunda parte dice si el archivo no existia (primer arranque).
pub fn load() -> (Config, bool) {
    match std::fs::read_to_string(path()) {
        Ok(t) => (Config::parse(&t), false),
        Err(_) => (Config::default(), true),
    }
}

pub fn save(c: &Config) {
    if let Err(e) = std::fs::write(path(), c.to_text()) {
        crate::log::write(&format!("no se pudo guardar la config: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.combo = Combo::CtrlAlt;
        c.speed = Speed::Fast;
        c.max_zoom = 32;
        c.even_zoom = true;
        c.flashlight_radius = 320;
        c.flashlight_darkness = 0.5;
        c.auto_update = false;
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn bad_values_keep_defaults() {
        let c = Config::parse("max_zoom = 1000\nshortcut = alt+f4\nglide = maybe\nwhat = 3\nno equals here\n");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn loose_formatting() {
        let c = Config::parse("  # comment\n SHORTCUT=Ctrl + Win \nsmooth_pixels=on\n; other comment\n");
        assert_eq!(c.combo, Combo::CtrlWin);
        assert!(c.smooth);
        assert_eq!(Config::parse("shortcut = Ctrl+Shift+Alt").combo, Combo::CtrlShiftAlt);
        assert_eq!(Config::parse("shortcut = ctrl+shift").combo, Combo::CtrlShift);
    }
}

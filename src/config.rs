// Configuracion: %APPDATA%\Zoomer\config.ini, formato `clave = valor` como el de boomer.
//
// La ventana de ajustes la escribe entera; tambien se puede editar a mano (se relee cuando cambia).
// Claves desconocidas o valores invalidos se ignoran y queda el valor por defecto, asi un archivo
// viejo o roto nunca impide arrancar.

use std::path::PathBuf;
use std::time::SystemTime;

/// Teclas que se mantienen para hacer zoom: cualquier combinacion de Ctrl, Shift, Alt y Win (al
/// menos una), cada una de cualquiera de los dos lados. Se graba desde la ventana de ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo(pub u8);

impl Combo {
    pub const CTRL: u8 = 1;
    pub const SHIFT: u8 = 2;
    pub const ALT: u8 = 4;
    pub const WIN: u8 = 8;
    /// Por defecto: con las tres casi no choca con ningun atajo de otra app.
    pub const DEFAULT: Combo = Combo(Combo::CTRL | Combo::SHIFT | Combo::ALT);
    const NAMES: [(u8, &'static str, &'static str); 4] =
        [(Combo::CTRL, "ctrl", "Ctrl"), (Combo::SHIFT, "shift", "Shift"), (Combo::ALT, "alt", "Alt"), (Combo::WIN, "win", "Win")];

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }

    pub fn key(self) -> String {
        Combo::NAMES.iter().filter(|n| self.has(n.0)).map(|n| n.1).collect::<Vec<_>>().join("+")
    }

    pub fn label(self) -> String {
        Combo::NAMES.iter().filter(|n| self.has(n.0)).map(|n| n.2).collect::<Vec<_>>().join("+")
    }

    pub fn parse(s: &str) -> Option<Combo> {
        let mut bits = 0;
        for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
            let bit = match part.as_str() {
                "ctrl" | "control" => Combo::CTRL,
                "shift" => Combo::SHIFT,
                "alt" => Combo::ALT,
                "win" | "windows" => Combo::WIN,
                _ => return None,
            };
            bits |= bit;
        }
        (bits != 0).then_some(Combo(bits))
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

    /// Exponente del pellizco en el touchpad: con 1, separar los dedos al doble es zoom 2x.
    pub fn pinch(self) -> f64 {
        match self {
            Speed::Slow => 1.0,
            Speed::Normal => 1.5,
            Speed::Fast => 2.2,
        }
    }

    fn parse(s: &str) -> Option<Speed> {
        Speed::ALL.into_iter().find(|v| v.key() == s.to_ascii_lowercase())
    }
}

/// Una tecla comun (no modificador) para las acciones durante el zoom, como codigo de tecla virtual
/// de Windows. Se aprieta junto con el atajo, asi que solo se guarda la tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(pub u16);

impl Key {
    pub const PLUS: u16 = 0xBB; // VK_OEM_PLUS
    pub const MINUS: u16 = 0xBD; // VK_OEM_MINUS
    pub const NUM_PLUS: u16 = 0x6B; // VK_ADD
    pub const NUM_MINUS: u16 = 0x6D; // VK_SUBTRACT
    pub const ESCAPE: u16 = 0x1B;

    /// Teclas que no pueden ser una accion: los modificadores (son el atajo) y Esc (termina el zoom
    /// fijado y cancela la grabacion).
    pub fn allowed(vk: u16) -> bool {
        // Tambien quedan afuera los botones del mouse, las teclas del IME y la tecla "mascara" que
        // manda Zoomer (0xE8).
        !matches!(vk, 0..=0x07 | 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 | Key::ESCAPE | 0xE5 | 0xE7 | 0xE8)
            && vk < 0xF0
    }

    /// Las dos teclas de + y de - (la de la fila y la del teclado numerico) cuentan como la misma.
    pub fn matches(self, vk: u16) -> bool {
        let twin = match self.0 {
            Key::PLUS => Key::NUM_PLUS,
            Key::NUM_PLUS => Key::PLUS,
            Key::MINUS => Key::NUM_MINUS,
            Key::NUM_MINUS => Key::MINUS,
            k => k,
        };
        vk == self.0 || vk == twin
    }

    /// Nombre en el archivo de config.
    pub fn name(self) -> String {
        match self.0 {
            0x30..=0x39 | 0x41..=0x5A => (self.0 as u8 as char).to_ascii_lowercase().to_string(),
            0x70..=0x87 => format!("f{}", self.0 - 0x6F),
            0x60..=0x69 => format!("num{}", self.0 - 0x60),
            Key::PLUS => "plus".into(),
            Key::MINUS => "minus".into(),
            Key::NUM_PLUS => "numplus".into(),
            Key::NUM_MINUS => "numminus".into(),
            0x20 => "space".into(),
            0x0D => "enter".into(),
            0x09 => "tab".into(),
            0xBC => "comma".into(),
            0xBE => "period".into(),
            k => format!("vk{k:02x}"),
        }
    }

    /// Como se muestra en la ventana de ajustes.
    pub fn label(self) -> String {
        match self.0 {
            0x30..=0x39 | 0x41..=0x5A => (self.0 as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", self.0 - 0x6F),
            0x60..=0x69 => format!("Num {}", self.0 - 0x60),
            Key::PLUS => "+".into(),
            Key::MINUS => "-".into(),
            Key::NUM_PLUS => "Num +".into(),
            Key::NUM_MINUS => "Num -".into(),
            0x20 => "Space".into(),
            0x0D => "Enter".into(),
            0x09 => "Tab".into(),
            0xBC => ",".into(),
            0xBE => ".".into(),
            k => format!("Key {k:02X}"),
        }
    }

    pub fn parse(s: &str) -> Option<Key> {
        let s = s.trim().to_ascii_lowercase();
        let k = match s.as_str() {
            "plus" | "+" => Key::PLUS,
            "minus" | "-" => Key::MINUS,
            "numplus" => Key::NUM_PLUS,
            "numminus" => Key::NUM_MINUS,
            "space" => 0x20,
            "enter" => 0x0D,
            "tab" => 0x09,
            "comma" | "," => 0xBC,
            "period" | "." => 0xBE,
            _ if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0].to_ascii_uppercase() as u16,
            _ if s.starts_with("num") => 0x60 + s[3..].parse::<u16>().ok().filter(|n| *n <= 9)?,
            _ if s.starts_with('f') => 0x6F + s[1..].parse::<u16>().ok().filter(|n| (1..=24).contains(n))?,
            _ if s.starts_with("vk") => u16::from_str_radix(&s[2..], 16).ok()?,
            _ => return None,
        };
        Key::allowed(k).then_some(Key(k))
    }
}

/// Las acciones con tecla, en el orden de `Config::keys`.
pub const KEY_FLASHLIGHT: usize = 0;
pub const KEY_BIGGER: usize = 1;
pub const KEY_SMALLER: usize = 2;
pub const KEY_PIN: usize = 3;
const KEY_NAMES: [&str; 4] = ["key_flashlight", "key_bigger", "key_smaller", "key_pin"];

pub const MAX_ZOOMS: [u32; 4] = [4, 8, 16, 32];
pub const FLASHLIGHT_SIZES: [(u32, &str); 3] = [(120, "Small"), (200, "Medium"), (320, "Large")];
pub const FLASHLIGHT_DARKNESS: [(f64, &str); 4] = [(0.6, "60%"), (0.7, "70%"), (0.8, "80%"), (0.9, "90%")];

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
    /// Zoom sobre una captura de un solo monitor, visible al compartir pantalla (shot.rs).
    pub screenshot_zoom: bool,
    pub start_with_windows: bool,
    pub auto_update: bool,
    /// Teclas de linterna, agrandarla, achicarla y fijar el zoom (indices KEY_*). Nunca dos iguales.
    pub keys: [Key; 4],
}

impl Default for Config {
    fn default() -> Self {
        Config {
            combo: Combo::DEFAULT,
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
            screenshot_zoom: false,
            start_with_windows: true,
            auto_update: true,
            keys: [Key(0x45), Key(Key::PLUS), Key(Key::MINUS), Key(0x5A)],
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
                "screenshot_zoom" => c.screenshot_zoom = parse_bool(v).unwrap_or(c.screenshot_zoom),
                "start_with_windows" => c.start_with_windows = parse_bool(v).unwrap_or(c.start_with_windows),
                "auto_update" => c.auto_update = parse_bool(v).unwrap_or(c.auto_update),
                k => {
                    if let (Some(i), Some(key)) = (KEY_NAMES.iter().position(|n| *n == k), Key::parse(v)) {
                        c.set_key(i, key);
                    }
                }
            }
        }
        c
    }

    /// Asigna una tecla a una accion; si otra accion ya la usaba, se queda con la tecla vieja de
    /// esta (se intercambian), asi dos acciones nunca comparten tecla.
    pub fn set_key(&mut self, i: usize, key: Key) {
        let old = self.keys[i];
        if let Some(j) = self.keys.iter().position(|k| *k == key) {
            self.keys[j] = old;
        }
        self.keys[i] = key;
    }

    pub fn to_text(&self) -> String {
        let b = |v: bool| if v { "true" } else { "false" };
        format!(
            "# Zoomer settings. The settings window rewrites this file; hand edits are picked up on the next zoom.\n\
             \n\
             # Keys to hold while scrolling or pinching: any of ctrl, shift, alt and win joined with +\n\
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
             # The pin key while zoomed keeps the zoom after you let go (Esc ends it)\n\
             pin_key = {}\n\
             # Zoom into a still capture of the screen instead of the live screen\n\
             freeze = {}\n\
             # Zoom a screenshot of the monitor you're on, like boomer: visible when sharing your screen,\n\
             # other monitors stay as they are, the image doesn't move and clicks are blocked\n\
             screenshot_zoom = {}\n\
             \n\
             # Flashlight: radius in screen pixels and darkness from 0.05 to 1\n\
             flashlight_radius = {}\n\
             flashlight_darkness = {}\n\
             \n\
             start_with_windows = {}\n\
             auto_update = {}\n\
             \n\
             # Keys pressed with the shortcut while zoomed: a letter, a digit, f1-f24, plus, minus...\n\
             key_flashlight = {}\n\
             key_bigger = {}\n\
             key_smaller = {}\n\
             key_pin = {}\n",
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
            b(self.screenshot_zoom),
            self.flashlight_radius,
            self.flashlight_darkness,
            b(self.start_with_windows),
            b(self.auto_update),
            self.keys[KEY_FLASHLIGHT].name(),
            self.keys[KEY_BIGGER].name(),
            self.keys[KEY_SMALLER].name(),
            self.keys[KEY_PIN].name(),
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
        c.combo = Combo(Combo::CTRL | Combo::ALT);
        c.speed = Speed::Fast;
        c.max_zoom = 32;
        c.even_zoom = true;
        c.flashlight_radius = 320;
        c.flashlight_darkness = 0.5;
        c.auto_update = false;
        c.screenshot_zoom = true;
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
        assert_eq!(c.combo, Combo(Combo::CTRL | Combo::WIN));
        assert!(c.smooth);
        assert_eq!(Config::parse("shortcut = Ctrl+Shift+Alt").combo, Combo::DEFAULT);
        assert_eq!(Config::parse("shortcut = ctrl+shift").combo, Combo(Combo::CTRL | Combo::SHIFT));
        assert_eq!(Config::parse("shortcut = Alt + Win").combo.label(), "Alt+Win");
        // Una tecla que no es modificador, o nada: queda el de fabrica.
        assert_eq!(Config::parse("shortcut = ctrl+z").combo, Combo::DEFAULT);
        assert_eq!(Config::parse("shortcut = ").combo, Combo::DEFAULT);
    }

    #[test]
    fn keys() {
        for n in ["e", "7", "f5", "plus", "minus", "numplus", "num3", "space", "comma", "vkde"] {
            assert_eq!(Key::parse(n).map(|k| k.name()).as_deref(), Some(n), "{n}");
        }
        assert_eq!(Key::parse("E"), Some(Key(0x45)));
        assert_eq!(Key(0x45).label(), "E");
        // Modificadores y Esc no pueden ser una accion.
        assert_eq!(Key::parse("vk10"), None);
        assert_eq!(Key::parse("vk1b"), None);
        assert_eq!(Key::parse("f25"), None);
        assert!(Key(Key::PLUS).matches(Key::NUM_PLUS) && Key(Key::NUM_MINUS).matches(Key::MINUS));
        assert!(!Key(0x45).matches(0x46));

        let c = Config::parse("key_flashlight = q\nkey_pin = x");
        assert_eq!(c.keys[KEY_FLASHLIGHT], Key(0x51));
        assert_eq!(c.keys[KEY_PIN], Key(0x58));
        assert_eq!(Config::parse(&c.to_text()), c);
        // Una tecla que ya usa otra accion: se intercambian.
        let c = Config::parse("key_flashlight = z");
        assert_eq!(c.keys[KEY_FLASHLIGHT], Key(0x5A));
        assert_eq!(c.keys[KEY_PIN], Key(0x45));
    }
}

// Hooks globales de teclado y mouse (WH_KEYBOARD_LL / WH_MOUSE_LL).
//
// Corren en el hilo principal mientras espera mensajes y tienen que contestar enseguida (si tardan,
// Windows los saca sin avisar). Por eso aca solo se decide si un evento se come o pasa, se acumula
// lo que hizo el usuario (rueda, arrastre) y se avisa a la ventana con un mensaje; la logica del
// zoom corre en app.rs.
//
// Que se come (y ya no le llega a la app de abajo):
// - la rueda con el atajo apretado (si no, el navegador tambien haria zoom);
// - el clic izquierdo con el atajo apretado mientras hay zoom, y su soltar; el movimiento durante el
//   arrastre tambien, asi el cursor real queda quieto y solo se mueve la vista;
// - E, Z, + y - con el atajo apretado mientras hay zoom, y Esc (sin el atajo) si el zoom esta fijado.

use crate::config::{Combo, Key, KEY_BIGGER, KEY_FLASHLIGHT, KEY_PIN, KEY_SMALLER};
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_Z_INPUT: u32 = WM_APP + 1;
pub const WM_Z_KEY: u32 = WM_APP + 2;
pub const WM_Z_RELEASE: u32 = WM_APP + 3;

/// Teclas que entiende Zoomer mientras hay zoom (wparam de WM_Z_KEY).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Flashlight = 1,
    Pin = 2,
    End = 3,
    Bigger = 4,
    Smaller = 5,
}

impl Cmd {
    pub fn from(n: usize) -> Option<Cmd> {
        [Cmd::Flashlight, Cmd::Pin, Cmd::End, Cmd::Bigger, Cmd::Smaller].into_iter().find(|c| *c as usize == n)
    }
}

/// Lo que comparten los hooks y la app (mismo hilo, prestamos cortos).
pub struct Shared {
    pub hwnd: isize,
    pub combo: Combo,
    /// Teclas de las acciones (indices KEY_* de config).
    pub keys: [Key; 4],
    pub paused: bool,
    pub pin_key: bool,
    /// Hay una sesion de zoom (las teclas E, Z, Esc... se interceptan).
    pub session: bool,
    pub pinned: bool,
    /// En esta sesion se pellizco el touchpad: termina al soltar todo el atajo (ver `held`).
    pub pinched: bool,
    /// Ctrl esta apretado segun el teclado, sin contar lo que simulen otros.
    ctrl: bool,
    pub dragging: bool,
    /// Se comio el clic izquierdo: tambien hay que comerse su soltar, pase lo que pase.
    pub eat_lbutton_up: bool,
    /// Donde quedo clavado el cursor real durante el arrastre.
    pub anchor: POINT,
    /// Rueda y arrastre acumulados que la app todavia no proceso.
    pub wheel: i32,
    pub pan: (i32, i32),
    /// Ya hay un WM_Z_INPUT en la cola (no hace falta otro).
    pub input_posted: bool,
    /// Teclas cuyo "bajar" se comio: su "soltar" tambien.
    pub eaten: [bool; 256],
}

thread_local! {
    pub static SHARED: RefCell<Shared> = RefCell::new(Shared {
        hwnd: 0,
        combo: Combo::DEFAULT,
        keys: [Key(0); 4],
        paused: false,
        pin_key: false,
        session: false,
        pinned: false,
        pinched: false,
        ctrl: false,
        dragging: false,
        eat_lbutton_up: false,
        anchor: POINT::default(),
        wheel: 0,
        pan: (0, 0),
        input_posted: false,
        eaten: [false; 256],
    });
    static HOOKS: RefCell<Vec<HHOOK>> = const { RefCell::new(Vec::new()) };
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

const SIDES: [(u8, VIRTUAL_KEY, VIRTUAL_KEY, VIRTUAL_KEY); 4] = [
    (Combo::CTRL, VK_CONTROL, VK_LCONTROL, VK_RCONTROL),
    (Combo::SHIFT, VK_SHIFT, VK_LSHIFT, VK_RSHIFT),
    (Combo::ALT, VK_MENU, VK_LMENU, VK_RMENU),
    (Combo::WIN, VK_LWIN, VK_LWIN, VK_RWIN),
];

/// Los modificadores apretados ahora mismo, como Combo (lo usa tambien el grabador de atajos).
pub fn mods_down() -> Combo {
    Combo(SIDES.iter().filter(|s| down(s.1) || down(s.2) || down(s.3)).fold(0, |m, s| m | s.0))
}

/// El atajo esta apretado: todas sus teclas, de cualquiera de los dos lados. Despues de un pellizco
/// alcanza con que quede alguna: para hacer zoom varias veces hay que levantar los dedos, y Windows puede
/// simular Ctrl + rueda con el mismo gesto y dejar Ctrl como suelto aunque siga apretado. Con el zoom
/// fijado no, porque ahi se escribe normal.
pub fn held(s: &Shared) -> bool {
    still_held(mods_down(), s.combo, s.session && s.pinched && !s.pinned, s.ctrl)
}

fn still_held(down: Combo, c: Combo, pinched: bool, ctrl: bool) -> bool {
    let on = down.0 & c.0;
    // Si el atajo es solo Ctrl no queda otra tecla que mirar: vale lo que vio el hook de teclado.
    on == c.0 || (pinched && (on != 0 || (c.0 == Combo::CTRL && ctrl)))
}

/// Si `vk` es una tecla del atajo, la otra del mismo tipo (para saber si soltar `vk` lo suelta).
fn combo_partner(c: Combo, vk: VIRTUAL_KEY) -> Option<VIRTUAL_KEY> {
    SIDES.iter().filter(|s| c.has(s.0)).find_map(|&(_, _, a, b)| {
        if vk == a {
            Some(b)
        } else if vk == b {
            Some(a)
        } else {
            None
        }
    })
}

fn post(hwnd: isize, msg: u32, w: usize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), msg, WPARAM(w), LPARAM(0));
    }
}

fn post_input(s: &mut Shared) {
    if !s.input_posted {
        s.input_posted = true;
        post(s.hwnd, WM_Z_INPUT, 0);
    }
}

fn on_mouse(s: &mut Shared, msg: u32, info: &MSLLHOOKSTRUCT) -> bool {
    match msg {
        WM_LBUTTONUP if s.eat_lbutton_up => {
            s.eat_lbutton_up = false;
            s.dragging = false;
            post_input(s);
            true
        }
        WM_MOUSEMOVE if s.dragging => {
            s.pan.0 += info.pt.x - s.anchor.x;
            s.pan.1 += info.pt.y - s.anchor.y;
            post_input(s);
            true
        }
        _ if s.paused => false,
        WM_MOUSEWHEEL if held(s) => {
            s.wheel += (info.mouseData >> 16) as u16 as i16 as i32;
            post_input(s);
            true
        }
        WM_LBUTTONDOWN if s.session && held(s) => {
            s.dragging = true;
            s.eat_lbutton_up = true;
            s.anchor = info.pt;
            post_input(s);
            true
        }
        _ => false,
    }
}

fn on_key(s: &mut Shared, kb: &KBDLLHOOKSTRUCT) -> bool {
    let vk = kb.vkCode as usize;
    if vk >= 256 {
        return false;
    }
    let up = kb.flags.0 & LLKHF_UP.0 != 0;
    if matches!(VIRTUAL_KEY(vk as u16), VK_LCONTROL | VK_RCONTROL) {
        s.ctrl = !up;
    }
    if up {
        if s.eaten[vk] {
            s.eaten[vk] = false;
            return true;
        }
        // Despues de un pellizco, de ver que se solto todo se ocupa el tick.
        if s.session && !s.pinned && !s.pinched {
            if let Some(other) = combo_partner(s.combo, VIRTUAL_KEY(vk as u16)) {
                if !down(other) {
                    post(s.hwnd, WM_Z_RELEASE, 0);
                }
            }
        }
        return false;
    }
    if s.paused || !s.session {
        return false;
    }
    let held = held(s);
    let is = |i: usize| s.keys[i].matches(vk as u16);
    let cmd = if VIRTUAL_KEY(vk as u16) == VK_ESCAPE {
        // Sin el atajo: Ctrl+Shift+Esc es el Administrador de tareas y no se toca.
        (s.pinned && !held).then_some(Cmd::End)
    } else if !held {
        None
    } else if is(KEY_FLASHLIGHT) {
        Some(Cmd::Flashlight)
    } else if is(KEY_PIN) && s.pin_key {
        Some(Cmd::Pin)
    } else if is(KEY_BIGGER) {
        Some(Cmd::Bigger)
    } else if is(KEY_SMALLER) {
        Some(Cmd::Smaller)
    } else {
        None
    };
    let Some(cmd) = cmd else { return false };
    // Mantener la tecla repite: los interruptores no, el tamano de la linterna si.
    let repeat = s.eaten[vk];
    s.eaten[vk] = true;
    if !repeat || matches!(cmd, Cmd::Bigger | Cmd::Smaller) {
        post(s.hwnd, WM_Z_KEY, cmd as usize);
    }
    true
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        // Lo que inyecta otro programa (o Zoomer) pasa sin tocar.
        if info.flags & LLMHF_INJECTED == 0 {
            let eat = SHARED.with(|s| s.try_borrow_mut().map(|mut s| on_mouse(&mut s, wparam.0 as u32, info)).unwrap_or(false));
            if eat {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.flags.0 & LLKHF_INJECTED.0 == 0 {
            let eat = SHARED.with(|s| s.try_borrow_mut().map(|mut s| on_key(&mut s, kb)).unwrap_or(false));
            if eat {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

pub fn install(hwnd: HWND) -> bool {
    SHARED.with(|s| s.borrow_mut().hwnd = hwnd.0 as isize);
    unsafe {
        let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
        let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), None, 0);
        let ok = m.is_ok() && k.is_ok();
        HOOKS.with(|h| h.borrow_mut().extend(m.ok().into_iter().chain(k.ok())));
        if !ok {
            crate::log::write("no se pudieron instalar los hooks");
        }
        ok
    }
}

pub fn uninstall() {
    HOOKS.with(|h| {
        for hook in h.borrow_mut().drain(..) {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    });
}

/// Aprieta y suelta una tecla sin uso (0xE8, la misma que usa AutoHotkey). Asi, al soltar el atajo,
/// Windows no lo toma como el cambio de idioma (Ctrl+Shift o Alt+Shift), ni abre el menu Inicio (Win) o la barra
/// de menu de la app (Alt): para ellos hubo otra tecla en el medio.
pub fn send_mask_key() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let inputs = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Combo = Combo(Combo::CTRL | Combo::SHIFT | Combo::ALT);

    #[test]
    fn wheel_zoom_needs_the_whole_shortcut() {
        assert!(still_held(ALL, ALL, false, true));
        assert!(!still_held(Combo(Combo::SHIFT | Combo::ALT), ALL, false, true));
    }

    #[test]
    fn pinch_zoom_lasts_until_every_key_is_up() {
        assert!(still_held(Combo(Combo::SHIFT | Combo::ALT), ALL, true, true));
        assert!(still_held(Combo(Combo::ALT), ALL, true, false));
        assert!(!still_held(Combo(0), ALL, true, false));
        // Una tecla que no es del atajo no cuenta.
        assert!(!still_held(Combo(Combo::WIN), ALL, true, false));
    }

    #[test]
    fn ctrl_alone_trusts_the_keyboard_after_a_pinch() {
        let ctrl = Combo(Combo::CTRL);
        assert!(still_held(Combo(0), ctrl, true, true));
        assert!(!still_held(Combo(0), ctrl, true, false));
        assert!(!still_held(Combo(0), ctrl, false, true));
    }
}

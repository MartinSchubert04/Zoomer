// Zoomer: zoom de pantalla en vivo para Windows. Basado en boomer (tsoding), pero en vez de una
// captura que se navega, mantenes Ctrl+Shift+Alt y la rueda (o separar dos dedos en el touchpad) amplia
// la pantalla real; al soltar vuelve.
//
// Arranque: instancia unica, ventana oculta (recibe los mensajes de hooks, bandeja, ticks y
// actualizaciones), hooks, icono en la bandeja y el hilo de actualizaciones. Ver app.rs.
//
//   zoomer.exe              normal
//   zoomer.exe --selftest   comprueba la API de zoom, los hooks y el monitor, sin cambiar nada
//   zoomer.exe --version
//   zoomer.exe --updated    (lo usa la actualizacion) espera a que se cierre la version anterior
//   zoomer.exe --portable   corre desde donde esta, sin copiarse a %LOCALAPPDATA%\Programs\Zoomer

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod input;
mod log;
mod mag;
mod overlay;
mod settings;
mod shot;
mod ticker;
mod touchpad;
mod tray;
mod update;
mod view;

use app::{App, ID_SETTINGS};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Corre `f` con el estado, si no esta prestado (no deberia estarlo nunca: ver app.rs).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// Copia de lo que la ventana de ajustes necesita para dibujarse.
fn snapshot() -> Option<(config::Config, bool, bool)> {
    with_app(|a| (a.cfg.clone(), a.paused, a.mag.has_smoothing()))
}

/// Aplica un comando (de la ventana de ajustes o del menu) y le pasa a la ventana la config nueva.
fn run_command(id: u32) {
    if let Some((cfg, paused)) = with_app(|a| {
        a.command(id);
        (a.cfg.clone(), a.paused)
    }) {
        settings::refresh(&cfg, paused);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        ticker::WM_Z_TICK => {
            ticker::ack();
            with_app(|a| a.tick());
        }
        input::WM_Z_INPUT => {
            input::SHARED.with(|s| s.borrow_mut().input_posted = false);
            with_app(|a| a.on_input());
        }
        WM_INPUT => {
            with_app(|a| a.on_touch(lparam));
            // Windows libera el reporte en DefWindowProc.
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        input::WM_Z_KEY => {
            if let Some(cmd) = input::Cmd::from(wparam.0) {
                with_app(|a| a.on_key(cmd));
            }
        }
        input::WM_Z_RELEASE => {
            with_app(|a| a.on_release());
        }
        update::WM_Z_UPDATE => {
            let staged = (wparam.0 == update::STAGED && lparam.0 != 0)
                .then(|| Box::from_raw(lparam.0 as *mut update::Staged));
            with_app(|a| a.on_update(wparam.0, staged));
        }
        tray::WM_Z_TRAY => match tray::event(lparam) {
            tray::Event::Open => {
                if let Some((cfg, paused, smooth)) = snapshot() {
                    settings::toggle(hwnd, &cfg, paused, smooth);
                }
            }
            tray::Event::Menu => {
                // El menu es un bucle modal: se muestra sin el estado prestado.
                if let Some(paused) = with_app(|a| a.paused) {
                    match tray::menu(hwnd, paused) {
                        Some(ID_SETTINGS) => {
                            if let Some((cfg, paused, smooth)) = snapshot() {
                                settings::open(hwnd, &cfg, paused, smooth);
                            }
                        }
                        Some(id) => run_command(id),
                        None => {}
                    }
                }
            }
            tray::Event::Other => {}
        },
        settings::WM_Z_SETTING => run_command(wparam.0 as u32),
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            // Explorer se reinicio: hay que volver a poner el icono.
            tray::add(hwnd, &format!("Zoomer {}", update::CURRENT));
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

fn message_loop() {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn create_window() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: w!("ZoomerMain"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("ZoomerMain"),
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
        .expect("ventana principal")
    }
}

/// Comprueba lo que Zoomer necesita de Windows sin tocar la pantalla.
fn selftest() -> bool {
    let mut ok = true;
    let mut check = |name: &str, pass: bool, detail: String| {
        println!("{} {name}: {detail}", if pass { "ok  " } else { "FAIL" });
        ok &= pass;
    };
    check("version", true, update::CURRENT.to_string());
    let mag = mag::Mag::new();
    check("MagInitialize", mag.is_ok(), String::new());
    check("current transform", mag.current().is_some(), format!("{:?}", mag.current()));
    check("smoothing switch", true, if mag.has_smoothing() { "available" } else { "not exported" }.into());
    let hwnd = create_window();
    let hooks = input::install(hwnd);
    input::uninstall();
    check("hooks", hooks, String::new());
    check("touchpad", touchpad::Touchpad::listen(hwnd), touchpad::describe());
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    check("cursor", true, format!("{}, {}", p.x, p.y));
    check("sha256", update::sha256_hex(b"abc").is_some(), String::new());
    check("config", true, config::path().display().to_string());
    let probe = update::probe();
    check("update channel", probe.is_ok(), probe.unwrap_or_else(|e| e));
    drop(mag);
    ok
}

/// Si el exe no esta en %LOCALAPPDATA%\Programs\Zoomer (por ejemplo, recien bajado a Descargas), se
/// copia ahi y devuelve esa ruta para lanzarla: asi el inicio con Windows y las actualizaciones
/// siempre apuntan al mismo lugar. Las builds de desarrollo no se copian.
fn install_copy() -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("Zoomer");
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    };
    if exe.parent().is_some_and(|p| same(p, &dir)) {
        return None;
    }
    let target = dir.join("zoomer.exe");
    let copied = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&exe, &target));
    match copied {
        Ok(_) => Some(target),
        Err(e) => {
            log::write(&format!("no se pudo instalar en {}: {e}", dir.display()));
            None
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--version") {
        println!("zoomer {}", update::CURRENT);
        return;
    }
    if has("--selftest") {
        std::process::exit(if selftest() { 0 } else { 1 });
    }
    #[cfg(debug_assertions)]
    if has("--preview-settings") {
        // Solo la ventana de ajustes, para verla en desarrollo: sin hooks, sin zoom, sin guardar.
        let hwnd = create_window();
        settings::preview(hwnd, &config::load().0);
        message_loop();
        return;
    }
    #[cfg(debug_assertions)]
    if has("--preview-shot") {
        // El zoom sobre captura a 2x en el centro del monitor principal, 3 segundos.
        let m = overlay::IRect {
            left: 0,
            top: 0,
            right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
            bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
        };
        if shot::show(m) {
            let v = view::View { scale: 2.0, x: (m.w() / 4) as f64, y: (m.h() / 4) as f64 };
            shot::draw(&v, false);
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < end {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            shot::hide();
        }
        return;
    }
    let updated = has("--updated");

    // Instancia unica. Despues de actualizar, la version nueva espera a que la vieja la suelte
    // (al cerrarse queda "abandonado" y pasa a ser de esta).
    let mutex = unsafe { CreateMutexW(None, true, w!("Local\\Zoomer.SingleInstance")) }.ok();
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let got = updated
            && mutex.map(|m| unsafe { WaitForSingleObject(m, 15_000) }).is_some_and(|r| r == WAIT_OBJECT_0 || r == WAIT_ABANDONED);
        if !got {
            if !updated {
                tray::message(
                    HWND::default(),
                    "Zoomer",
                    "Zoomer is already running. Its icon is in the notification area of the taskbar.",
                );
            }
            return;
        }
    }
    if updated {
        update::cleanup();
    } else if !has("--portable") {
        if let Some(installed) = install_copy() {
            if let Some(m) = mutex {
                unsafe {
                    let _ = ReleaseMutex(m);
                    let _ = CloseHandle(m);
                }
            }
            let _ = std::process::Command::new(installed).spawn();
            return;
        }
    }

    let (cfg, first_run) = config::load();
    if first_run {
        config::save(&cfg);
    }
    autostart::set(cfg.start_with_windows);

    let hwnd = create_window();
    TASKBAR_CREATED.store(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, Ordering::Relaxed);
    let combo = cfg.combo.label();
    let mut app = App::new(hwnd, cfg);
    if !app.mag.is_ok() {
        tray::message(hwnd, "Zoomer", "Windows did not allow screen magnification, so Zoomer cannot zoom.");
        return;
    }
    input::install(hwnd);
    touchpad::Touchpad::listen(hwnd);
    ticker::start(hwnd);
    tray::add(hwnd, &format!("Zoomer {}", update::CURRENT));
    app.update_tx = Some(update::spawn(hwnd, app.auto_update.clone()));
    APP.with(|a| *a.borrow_mut() = Some(app));

    if updated {
        tray::notify(hwnd, "Zoomer updated", &format!("Now on version {}.", update::CURRENT));
    } else if first_run {
        tray::notify(
            hwnd,
            "Zoomer is running",
            &format!("Hold {combo} and scroll, or pinch on a touchpad, to zoom. Click this icon for settings."),
        );
    }

    message_loop();

    // Salida: sacar los hooks, volver a 1x (Drop de Mag) y el icono; soltar la instancia unica
    // antes de lanzar la version nueva si es una actualizacion.
    input::uninstall();
    let relaunch = APP.with(|a| a.borrow_mut().take()).and_then(|a| a.relaunch.clone());
    tray::remove(hwnd);
    if let Some(m) = mutex {
        unsafe {
            let _ = ReleaseMutex(m);
            let _ = CloseHandle(m);
        }
    }
    if let Some(exe) = relaunch {
        if let Err(e) = std::process::Command::new(&exe).arg("--updated").spawn() {
            log::write(&format!("no se pudo relanzar {}: {e}", exe.display()));
        }
    }
}

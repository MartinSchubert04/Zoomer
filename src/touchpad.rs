// Touchpad de precision (notebooks): separar o juntar dos dedos hace zoom y deslizarlos mueve la vista.
//
// El hook de mouse no ve estos gestos: Windows se los manda directo a la ventana bajo el cursor. Por
// eso se leen los dedos con Raw Input (WM_INPUT, que llega aunque Zoomer no tenga el foco) y el
// gesto se arma aca, en milimetros para que se sienta igual en cualquier touchpad.
//
// Raw Input solo mira: no puede comerse el gesto. De que no le llegue a la app de abajo se ocupa la
// ventana Shield de overlay.rs.

use std::mem::size_of;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::UI::Input::*;

// Codigos del estandar HID (paginas Generic Desktop y Digitizer).
const PAGE_DESKTOP: u16 = 0x01;
const USAGE_X: u16 = 0x30;
const USAGE_Y: u16 = 0x31;
const PAGE_DIGITIZER: u16 = 0x0D;
const USAGE_TOUCHPAD: u16 = 0x05;
const USAGE_TIP: u16 = 0x42;
/// El touchpad cree que es un dedo y no la palma.
const USAGE_CONFIDENCE: u16 = 0x47;
const USAGE_CONTACT_ID: u16 = 0x51;
const USAGE_CONTACT_COUNT: u16 = 0x54;

/// Cuanto tiene que cambiar algo (mm) para decidir si el gesto es pellizco o deslizamiento.
const DECIDE_MM: f64 = 2.0;
/// Con los dedos casi pegados la proporcion se dispara: por debajo de esto cuenta como esto.
const MIN_SPREAD_MM: f64 = 8.0;

/// Un dedo apoyado, en milimetros desde la esquina del touchpad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finger {
    pub id: u32,
    pub x: f64,
    pub y: f64,
}

// ---- El gesto (sin nada de Win32: tiene tests) ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Undecided,
    Pinch,
    Slide,
}

/// Lo que se movieron los dedos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Por cuanto se multiplico la separacion entre los dedos.
    pub zoom: f64,
    /// Deslizamiento, en milimetros.
    pub slide: (f64, f64),
}

impl Motion {
    const NONE: Motion = Motion { zoom: 1.0, slide: (0.0, 0.0) };
}

/// Dos dedos: lo primero que se mueve decide si es pellizco o deslizamiento, y queda asi hasta
/// levantar alguno (si no, al pellizcar la vista tambien se correria).
struct Gesture {
    ids: (u32, u32),
    mode: Mode,
    spread: f64,
    mid: (f64, f64),
}

impl Gesture {
    fn measure(a: Finger, b: Finger) -> (f64, (f64, f64)) {
        ((a.x - b.x).hypot(a.y - b.y).max(MIN_SPREAD_MM), ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))
    }

    fn new(a: Finger, b: Finger) -> Gesture {
        let (spread, mid) = Gesture::measure(a, b);
        Gesture { ids: (a.id, b.id), mode: Mode::Undecided, spread, mid }
    }

    fn feed(&mut self, a: Finger, b: Finger) -> Motion {
        let (spread, mid) = Gesture::measure(a, b);
        let slide = (mid.0 - self.mid.0, mid.1 - self.mid.1);
        let mut m = Motion::NONE;
        match self.mode {
            Mode::Undecided => {
                let (pinched, slid) = ((spread - self.spread).abs(), slide.0.hypot(slide.1));
                if pinched.max(slid) < DECIDE_MM {
                    return m;
                }
                // Con un dedo quieto y el otro alejandose, el medio se corre la mitad: gana el pellizco.
                self.mode = if pinched >= slid { Mode::Pinch } else { Mode::Slide };
            }
            Mode::Pinch => m.zoom = spread / self.spread,
            Mode::Slide => m.slide = slide,
        }
        self.spread = spread;
        self.mid = mid;
        m
    }
}

// ---- Lectura de los dedos ----

/// Donde vienen los datos de un dedo dentro del reporte, y como pasarlos a milimetros.
struct Slot {
    link: u16,
    x: Axis,
    y: Axis,
    confidence: bool,
}

#[derive(Clone, Copy)]
struct Axis {
    min: i32,
    mm: f64,
}

impl Axis {
    fn new(v: &HIDP_VALUE_CAPS, fallback_mm: f64) -> Axis {
        let logical = (v.LogicalMax as f64 - v.LogicalMin as f64).max(1.0);
        // Exponente de 4 bits con signo; unidad 0x11 = centimetros, 0x13 = pulgadas.
        let exp = ((v.UnitsExp & 0xF) as i32 ^ 8) - 8;
        let unit = match v.Units {
            0x11 => 10.0,
            0x13 => 25.4,
            _ => 0.0,
        };
        let physical = (v.PhysicalMax as f64 - v.PhysicalMin as f64) * unit * 10f64.powi(exp);
        let size = if (10.0..1000.0).contains(&physical) { physical } else { fallback_mm };
        Axis { min: v.LogicalMin, mm: size / logical }
    }

    fn to_mm(self, v: u32) -> f64 {
        (v as f64 - self.min as f64) * self.mm
    }
}

struct Device {
    handle: HANDLE,
    /// "Preparsed data" de HID: describe el formato de los reportes. En u64 por la alineacion.
    pre: Vec<u64>,
    slots: Vec<Slot>,
}

impl Device {
    fn open(handle: HANDLE) -> Option<Device> {
        unsafe {
            let mut size = 0u32;
            GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, None, &mut size);
            if size == 0 {
                return None;
            }
            let mut pre = vec![0u64; (size as usize).div_ceil(8)];
            let got = GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, Some(pre.as_mut_ptr().cast()), &mut size);
            if got == u32::MAX {
                return None;
            }
            let mut d = Device { handle, pre, slots: Vec::new() };
            let mut caps = HIDP_CAPS::default();
            if HidP_GetCaps(d.pre(), &mut caps) != HIDP_STATUS_SUCCESS {
                return None;
            }
            let mut n = caps.NumberInputValueCaps;
            let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
            if n == 0 || HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, d.pre()) != HIDP_STATUS_SUCCESS {
                return None;
            }
            values.truncate(n as usize);
            let mut n = caps.NumberInputButtonCaps;
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); n as usize];
            if n == 0 || HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut n, d.pre()) != HIDP_STATUS_SUCCESS {
                return None;
            }
            buttons.truncate(n as usize);

            let value = |link: u16, page: u16, usage: u16| {
                values.iter().find(|v| v.LinkCollection == link && v.UsagePage == page && v.Anonymous.NotRange.Usage == usage)
            };
            let button = |link: u16, usage: u16| {
                buttons.iter().any(|b| {
                    b.LinkCollection == link
                        && b.UsagePage == PAGE_DIGITIZER
                        && if b.IsRange {
                            (b.Anonymous.Range.UsageMin..=b.Anonymous.Range.UsageMax).contains(&usage)
                        } else {
                            b.Anonymous.NotRange.Usage == usage
                        }
                })
            };
            // Cada dedo es una coleccion con su identificador, X e Y.
            for link in 0..caps.NumberLinkCollectionNodes {
                let id = value(link, PAGE_DIGITIZER, USAGE_CONTACT_ID);
                let (x, y) = (value(link, PAGE_DESKTOP, USAGE_X), value(link, PAGE_DESKTOP, USAGE_Y));
                if let (Some(_), Some(x), Some(y)) = (id, x, y) {
                    let (x, y) = (Axis::new(x, 100.0), Axis::new(y, 60.0));
                    d.slots.push(Slot { link, x, y, confidence: button(link, USAGE_CONFIDENCE) });
                }
            }
            (!d.slots.is_empty()).then_some(d)
        }
    }

    fn pre(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.pre.as_ptr() as isize)
    }

    fn value(&self, link: u16, page: u16, usage: u16, report: &[u8]) -> Option<u32> {
        let mut v = 0u32;
        let r = unsafe { HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, self.pre(), report) };
        (r == HIDP_STATUS_SUCCESS).then_some(v)
    }

    /// Cuantos contactos trae el cuadro. Si no entran en un reporte siguen en otros, con 0 aca.
    fn count(&self, report: &[u8]) -> usize {
        self.value(0, PAGE_DIGITIZER, USAGE_CONTACT_COUNT, report).unwrap_or(0) as usize
    }

    /// El contacto de un lugar del reporte, si hay un dedo apoyado (no la palma, ni uno que se levanto).
    fn finger(&self, s: &Slot, report: &mut [u8]) -> Option<Finger> {
        let mut on = [0u16; 16];
        let mut n = on.len() as u32;
        let r = unsafe { HidP_GetUsages(HidP_Input, PAGE_DIGITIZER, Some(s.link), on.as_mut_ptr(), &mut n, self.pre(), report) };
        if r != HIDP_STATUS_SUCCESS {
            return None;
        }
        let on = &on[..n as usize];
        if !on.contains(&USAGE_TIP) || (s.confidence && !on.contains(&USAGE_CONFIDENCE)) {
            return None;
        }
        Some(Finger {
            id: self.value(s.link, PAGE_DIGITIZER, USAGE_CONTACT_ID, report)?,
            x: s.x.to_mm(self.value(s.link, PAGE_DESKTOP, USAGE_X, report)?),
            y: s.y.to_mm(self.value(s.link, PAGE_DESKTOP, USAGE_Y, report)?),
        })
    }
}

#[derive(Default)]
pub struct Touchpad {
    dev: Option<Device>,
    buf: Vec<u64>,
    /// El cuadro que se esta juntando: dedos, contactos vistos y cuantos faltan ver en total.
    fingers: Vec<Finger>,
    seen: usize,
    expect: usize,
    gesture: Option<Gesture>,
}

impl Touchpad {
    /// Pide los reportes de los touchpads de precision, tambien con otra app en primer plano. Si no
    /// hay ninguno (o se conecta despues) no molesta.
    pub fn listen(hwnd: HWND) -> bool {
        let dev = RAWINPUTDEVICE {
            usUsagePage: PAGE_DIGITIZER,
            usUsage: USAGE_TOUCHPAD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        match unsafe { RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32) } {
            Ok(()) => true,
            Err(e) => {
                crate::log::write(&format!("touchpad: no se pudo escuchar: {e}"));
                false
            }
        }
    }

    /// Olvida el gesto en curso (se solto el atajo).
    pub fn reset(&mut self) {
        self.gesture = None;
        self.expect = 0;
    }

    /// Hay dos dedos moviendo la vista.
    pub fn sliding(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.mode == Mode::Slide)
    }

    /// Procesa un WM_INPUT. Con dos dedos apoyados devuelve lo que se movieron.
    pub fn read(&mut self, lparam: LPARAM) -> Option<Motion> {
        let h = HRAWINPUT(lparam.0 as _);
        let head = size_of::<RAWINPUTHEADER>();
        let mut size = 0u32;
        unsafe { GetRawInputData(h, RID_INPUT, None, &mut size, head as u32) };
        let mut buf = std::mem::take(&mut self.buf);
        buf.resize((size as usize).div_ceil(8), 0);
        let got = unsafe { GetRawInputData(h, RID_INPUT, Some(buf.as_mut_ptr().cast()), &mut size, head as u32) };
        // Encabezado, tamano de cada reporte, cantidad y los reportes uno atras del otro.
        let mut out = None;
        if got != u32::MAX && got as usize > head + 8 {
            let (hdr, bytes) = unsafe {
                (&*(buf.as_ptr() as *const RAWINPUTHEADER), std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, got as usize))
            };
            let each = u32::from_ne_bytes(bytes[head..head + 4].try_into().unwrap()) as usize;
            if hdr.dwType == RIM_TYPEHID.0 && each > 0 {
                let handle = hdr.hDevice;
                for report in bytes[head + 8..].chunks_exact_mut(each) {
                    if let Some(m) = self.report(handle, report) {
                        let t = out.get_or_insert(Motion::NONE);
                        t.zoom *= m.zoom;
                        t.slide.0 += m.slide.0;
                        t.slide.1 += m.slide.1;
                    }
                }
            }
        }
        self.buf = buf;
        out
    }

    fn report(&mut self, handle: HANDLE, report: &mut [u8]) -> Option<Motion> {
        if self.dev.as_ref().is_none_or(|d| d.handle != handle) {
            self.reset();
            self.dev = Device::open(handle);
        }
        let d = self.dev.as_ref()?;
        let count = d.count(report);
        if count > 0 {
            self.fingers.clear();
            self.seen = 0;
            self.expect = count;
        }
        if self.expect == 0 {
            return None;
        }
        for s in d.slots.iter().take(self.expect - self.seen) {
            self.fingers.extend(d.finger(s, report));
            self.seen += 1;
        }
        if self.seen < self.expect {
            return None;
        }
        self.expect = 0;
        self.frame()
    }

    /// Un cuadro completo. Solo cuentan exactamente dos dedos: los gestos de tres son de Windows.
    fn frame(&mut self) -> Option<Motion> {
        let [a, b] = self.fingers[..] else {
            self.gesture = None;
            return None;
        };
        let (a, b) = if a.id <= b.id { (a, b) } else { (b, a) };
        match &mut self.gesture {
            Some(g) if g.ids == (a.id, b.id) => Some(g.feed(a, b)),
            g => {
                *g = Some(Gesture::new(a, b));
                Some(Motion::NONE)
            }
        }
    }
}

/// Los touchpads de precision conectados.
fn devices() -> Vec<Device> {
    let item = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0u32;
    unsafe {
        GetRawInputDeviceList(None, &mut n, item);
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize];
        let got = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, item);
        if got == u32::MAX {
            return Vec::new();
        }
        list.truncate(got as usize);
        list.iter()
            .filter(|d| d.dwType == RIM_TYPEHID)
            .filter(|d| {
                let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
                let mut size = info.cbSize;
                let r = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some(&mut info as *mut _ as *mut _), &mut size);
                r != u32::MAX && info.Anonymous.hid.usUsagePage == PAGE_DIGITIZER && info.Anonymous.hid.usUsage == USAGE_TOUCHPAD
            })
            .filter_map(|d| Device::open(d.hDevice))
            .collect()
    }
}

/// Para el --selftest.
pub fn describe() -> String {
    let list: Vec<String> = devices().iter().map(|d| format!("precision touchpad, {} contacts per report", d.slots.len())).collect();
    if list.is_empty() {
        "no precision touchpad".into()
    } else {
        list.join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: u32, x: f64, y: f64) -> Finger {
        Finger { id, x, y }
    }

    /// Pasa cuadros de dedos y junta lo que se movio.
    fn run(t: &mut Touchpad, frames: &[Vec<Finger>]) -> Motion {
        let mut total = Motion::NONE;
        for fr in frames {
            t.fingers = fr.clone();
            if let Some(m) = t.frame() {
                total.zoom *= m.zoom;
                total.slide.0 += m.slide.0;
                total.slide.1 += m.slide.1;
            }
        }
        total
    }

    #[test]
    fn pinch_zooms_and_does_not_slide() {
        let mut t = Touchpad::default();
        // Un dedo quieto y el otro alejandose: de 20 a 60 mm.
        let frames: Vec<_> = (0..=40).map(|i| vec![f(1, 10.0, 30.0), f(2, 30.0 + i as f64, 30.0)]).collect();
        let m = run(&mut t, &frames);
        assert_eq!(m.slide, (0.0, 0.0));
        // Los primeros 2 mm son los que deciden el gesto: 60 / 22.
        assert!((m.zoom - 60.0 / 22.0).abs() < 1e-9, "{m:?}");
        assert!(!t.sliding());
        let back: Vec<_> = frames.into_iter().rev().collect();
        assert!(run(&mut t, &back).zoom < 1.0);
    }

    #[test]
    fn slide_moves_and_does_not_zoom() {
        let mut t = Touchpad::default();
        // Los dedos nunca van perfectamente juntos: la separacion tiembla un poco.
        let frames: Vec<_> = (0..=30)
            .map(|i| vec![f(1, 10.0 + i as f64, 30.0), f(2, 30.0 + i as f64 + (i % 2) as f64 * 0.4, 30.0)])
            .collect();
        let m = run(&mut t, &frames);
        assert_eq!(m.zoom, 1.0);
        assert!((m.slide.0 - 28.0).abs() < 0.5, "{m:?}");
        assert!(t.sliding());
    }

    #[test]
    fn other_finger_counts_end_the_gesture() {
        let mut t = Touchpad::default();
        let two = vec![f(1, 10.0, 30.0), f(2, 30.0, 30.0)];
        run(&mut t, &[two.clone(), vec![f(1, 20.0, 30.0), f(2, 40.0, 30.0)]]);
        assert!(t.sliding());
        t.fingers = vec![f(1, 10.0, 30.0)];
        assert_eq!(t.frame(), None);
        assert!(!t.sliding());
        t.fingers = vec![f(1, 0.0, 0.0), f(2, 30.0, 0.0), f(3, 60.0, 0.0)];
        assert_eq!(t.frame(), None);
        // Cambiar de dedos empieza de cero, sin salto.
        assert_eq!(run(&mut t, &[two, vec![f(3, 0.0, 0.0), f(4, 90.0, 0.0)]]), Motion::NONE);
        // El orden en que vienen no importa.
        assert_eq!(run(&mut t, &[vec![f(4, 90.0, 0.0), f(3, 0.0, 0.0)]]), Motion::NONE);
    }

    /// Arma reportes con el formato del touchpad real de esta maquina y comprueba que se leen igual.
    /// Sin touchpad (en CI) no hay nada que probar.
    #[test]
    fn reads_reports_of_the_real_touchpad() {
        for d in devices() {
            unsafe {
                let mut caps = HIDP_CAPS::default();
                assert_eq!(HidP_GetCaps(d.pre(), &mut caps), HIDP_STATUS_SUCCESS);
                let mut n = caps.NumberInputValueCaps;
                let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
                let _ = HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, d.pre());
                let id = values.iter().find(|v| v.LinkCollection == d.slots[0].link).unwrap().ReportID;

                // Los dos dedos en uno o mas reportes, segun cuantos entren en cada uno.
                let mut reports = Vec::new();
                for (k, slots) in [(1u32, 400u32), (2, 900)].chunks(d.slots.len()).enumerate() {
                    let mut r = vec![0u8; caps.InputReportByteLength as usize];
                    assert_eq!(HidP_InitializeReportForID(HidP_Input, id, d.pre(), &mut r), HIDP_STATUS_SUCCESS);
                    let mut set = |link, page, usage, v| {
                        assert_eq!(HidP_SetUsageValue(HidP_Input, page, Some(link), usage, v, d.pre(), &mut r), HIDP_STATUS_SUCCESS);
                    };
                    set(0, PAGE_DIGITIZER, USAGE_CONTACT_COUNT, if k == 0 { 2 } else { 0 });
                    for ((cid, x), s) in slots.iter().zip(&d.slots) {
                        set(s.link, PAGE_DIGITIZER, USAGE_CONTACT_ID, *cid);
                        set(s.link, PAGE_DESKTOP, USAGE_X, *x);
                        set(s.link, PAGE_DESKTOP, USAGE_Y, 300);
                    }
                    for (_, s) in slots.iter().zip(&d.slots) {
                        let mut on = [USAGE_TIP, USAGE_CONFIDENCE];
                        let mut n = if s.confidence { 2 } else { 1 };
                        let st = HidP_SetUsages(HidP_Input, PAGE_DIGITIZER, Some(s.link), on.as_mut_ptr(), &mut n, d.pre(), &r);
                        assert_eq!(st, HIDP_STATUS_SUCCESS);
                    }
                    reports.push(r);
                }

                let (s0, handle) = (&d.slots[0], d.handle);
                let (x1, x2) = (s0.x.to_mm(400), s0.x.to_mm(900));
                let size = (s0.x.mm, s0.y.mm);
                assert!(size.0 > 0.001 && size.0 < 1.0 && (size.0 / size.1 - 1.0).abs() < 0.5, "mm por unidad: {size:?}");
                let mut t = Touchpad::default();
                let mut last = None;
                for r in &mut reports {
                    last = t.report(handle, r);
                }
                assert_eq!(last, Some(Motion::NONE));
                assert_eq!(t.fingers.len(), 2);
                assert_eq!((t.fingers[0].id, t.fingers[1].id), (1, 2));
                assert!((t.fingers[0].x - x1).abs() < 1e-9 && (t.fingers[1].x - x2).abs() < 1e-9);
            }
        }
    }
}

// Matematica de la vista ampliada, sin nada de Win32 (por eso tiene tests).
//
// La Magnification API recibe una escala y un desplazamiento: en el punto de pantalla `p` se ve el
// contenido `desplazamiento + p / escala`. Todo esta en pixeles fisicos, con el origen en la esquina
// del monitor principal (los monitores a la izquierda tienen x negativa).

/// Rectangulo de pantalla (un monitor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Lo que se le pasa a la Magnification API.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl View {
    pub const IDENTITY: View = View { scale: 1.0, x: 0.0, y: 0.0 };

    /// Donde se ve en pantalla un punto del contenido.
    pub fn to_screen(&self, cx: f64, cy: f64) -> (f64, f64) {
        ((cx - self.x) * self.scale, (cy - self.y) * self.scale)
    }

    /// Cambia la escala dejando el punto de contenido (cx, cy) en el mismo lugar de la pantalla.
    /// Es el `scalePivot` de boomer: el zoom se centra en el cursor.
    pub fn zoom_at(&mut self, scale: f64, cx: f64, cy: f64) {
        let (vx, vy) = self.to_screen(cx, cy);
        self.scale = scale;
        self.x = cx - vx / scale;
        self.y = cy - vy / scale;
    }

    /// Limita el desplazamiento para que el monitor muestre solo su propio contenido (sin salirse
    /// por los bordes). Devuelve si tuvo que corregir x e y, para frenar la inercia en ese eje.
    pub fn clamp(&mut self, m: Rect) -> (bool, bool) {
        let k = 1.0 - 1.0 / self.scale;
        let (x, y) = (self.x, self.y);
        self.x = x.clamp(m.left * k, m.right * k);
        self.y = y.clamp(m.top * k, m.bottom * k);
        (self.x != x, self.y != y)
    }

    /// Mueve la vista lo justo para que el punto (cx, cy) quede visible, a `margin` pixeles de
    /// pantalla del borde (seguir al cursor).
    pub fn follow(&mut self, cx: f64, cy: f64, m: Rect, margin: f64) {
        let s = self.scale;
        if cx < self.x + (m.left + margin) / s {
            self.x = cx - (m.left + margin) / s;
        } else if cx > self.x + (m.right - margin) / s {
            self.x = cx - (m.right - margin) / s;
        }
        if cy < self.y + (m.top + margin) / s {
            self.y = cy - (m.top + margin) / s;
        } else if cy > self.y + (m.bottom - margin) / s {
            self.y = cy - (m.bottom - margin) / s;
        }
    }

    /// Interpolacion lineal entre dos vistas (la animacion de vuelta a 1x).
    pub fn lerp(a: View, b: View, t: f64) -> View {
        View {
            scale: a.scale + (b.scale - a.scale) * t,
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
        }
    }

    /// Lo que entiende la API: escala f32 y desplazamiento entero.
    pub fn rounded(&self) -> (f32, i32, i32) {
        (self.scale as f32, self.x.round() as i32, self.y.round() as i32)
    }
}

/// Nueva escala objetivo despues de `notches` muescas de rueda (120 unidades = 1 muesca; los
/// touchpads mandan fracciones). `even`: multiplicativo (cada muesca se siente igual en cualquier
/// nivel); si no, suma fija como boomer.
pub fn next_scale(target: f64, notches: f64, even: bool, step_add: f64, step_mul: f64, max: f64) -> f64 {
    let s = if even {
        target * step_mul.powf(notches)
    } else {
        target + step_add * notches
    };
    s.clamp(1.0, max.max(1.0))
}

/// Curva para las animaciones: rapido al principio, suave al final.
pub fn ease_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: Rect = Rect { left: 0.0, top: 0.0, right: 2560.0, bottom: 1440.0 };
    const LEFT: Rect = Rect { left: -1920.0, top: 0.0, right: 0.0, bottom: 1080.0 };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn zoom_keeps_the_cursor_point_in_place() {
        let mut v = View::IDENTITY;
        v.zoom_at(2.0, 1000.0, 500.0);
        let (sx, sy) = v.to_screen(1000.0, 500.0);
        assert!(close(sx, 1000.0) && close(sy, 500.0));
        // el punto bajo el cursor sigue donde estaba antes del segundo zoom
        let (ex, ey) = v.to_screen(1200.0, 300.0);
        v.zoom_at(5.0, 1200.0, 300.0);
        let (sx2, sy2) = v.to_screen(1200.0, 300.0);
        assert!(close(sx2, ex) && close(sy2, ey));
    }

    #[test]
    fn clamp_keeps_the_view_inside_the_monitor() {
        let mut v = View { scale: 2.0, x: -50.0, y: 9999.0 };
        let (cx, cy) = v.clamp(PRIMARY);
        assert!(cx && cy);
        assert!(close(v.x, 0.0));
        assert!(close(v.y, 720.0)); // 1440 * (1 - 1/2)
        let mut id = View { scale: 1.0, x: 30.0, y: -30.0 };
        id.clamp(PRIMARY);
        assert_eq!(id, View::IDENTITY);
    }

    #[test]
    fn clamp_works_on_a_monitor_left_of_the_primary() {
        let mut v = View { scale: 4.0, x: 0.0, y: 0.0 };
        v.clamp(LEFT);
        // a la escala 4 el contenido visible del monitor izquierdo es [x - 480, x]: x en [-1440, 0]
        assert!(close(v.x, 0.0));
        v.x = -5000.0;
        v.clamp(LEFT);
        assert!(close(v.x, -1440.0));
    }

    #[test]
    fn follow_moves_just_enough() {
        let mut v = View { scale: 4.0, x: 0.0, y: 0.0 };
        // visible: x en [0, 640]; el cursor en 700 empuja la vista
        v.follow(700.0, 100.0, PRIMARY, 0.0);
        assert!(close(v.x, 60.0));
        assert!(close(v.y, 0.0));
        // ahora se ve [60, 700]: un punto adentro no mueve nada
        v.follow(100.0, 100.0, PRIMARY, 0.0);
        assert!(close(v.x, 60.0));
    }

    #[test]
    fn scale_steps() {
        assert!(close(next_scale(1.0, 1.0, false, 0.375, 1.2, 16.0), 1.375));
        assert!(close(next_scale(2.0, 1.0, true, 0.375, 1.2, 16.0), 2.4));
        assert!(close(next_scale(1.0, -3.0, true, 0.375, 1.2, 16.0), 1.0));
        assert!(close(next_scale(15.0, 4.0, true, 0.375, 1.2, 16.0), 16.0));
        // medio paso de touchpad
        assert!(close(next_scale(1.0, 0.5, false, 0.4, 1.2, 16.0), 1.2));
    }

    #[test]
    fn lerp_and_ease() {
        let a = View { scale: 3.0, x: 100.0, y: 50.0 };
        assert_eq!(View::lerp(a, View::IDENTITY, 1.0), View::IDENTITY);
        assert_eq!(View::lerp(a, View::IDENTITY, 0.0), a);
        assert!(close(ease_out(1.0), 1.0) && close(ease_out(0.0), 0.0) && ease_out(0.5) > 0.5);
    }
}

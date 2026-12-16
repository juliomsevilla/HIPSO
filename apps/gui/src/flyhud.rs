//! Mandos en pantalla del vuelo por dentro de la nube: una palanca para moverse, otra para mirar,
//! botones para subir y bajar, la velocidad y la salida. Sirven para volar solo con el ratón.

use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};

const R: f32 = 50.0;
const MARGIN: f32 = 24.0;

/// Lo que piden los mandos en un fotograma.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Pad {
    /// Palanca izquierda: x lateral, y positivo hacia atrás (como la pantalla).
    pub mv: Vec2,
    /// Palanca derecha: x gira a la derecha, y mira hacia abajo.
    pub look: Vec2,
    /// +1 sube, -1 baja.
    pub vert: f32,
    /// Pasos de velocidad pedidos (+1 más rápido, -1 más lento).
    pub speed_step: i8,
    pub exit: bool,
}

/// Zona muerta y respuesta cuadrática: cerca del centro se avanza despacio y se afina la posición;
/// al fondo, a toda velocidad.
pub fn curve(v: Vec2) -> Vec2 {
    const DEAD: f32 = 0.08;
    let l = v.length();
    if l <= DEAD {
        return Vec2::ZERO;
    }
    let l1 = ((l - DEAD) / (1.0 - DEAD)).min(1.0);
    v / l * l1 * l1
}

fn stick(ui: &mut Ui, painter: &Painter, id: &str, c: Pos2) -> Vec2 {
    let resp = ui.interact(
        Rect::from_center_size(c, Vec2::splat(2.0 * R)),
        ui.id().with(id),
        Sense::drag(),
    );
    let raw = if resp.dragged() {
        resp.interact_pointer_pos().map_or(Vec2::ZERO, |p| {
            let d = (p - c) / R;
            if d.length() > 1.0 { d / d.length() } else { d }
        })
    } else {
        Vec2::ZERO
    };
    let line = Stroke::new(1.5, Color32::from_white_alpha(200));
    painter.circle_filled(c, R, Color32::from_black_alpha(90));
    painter.circle_stroke(c, R, line);
    painter.circle_stroke(c, R * 0.35, Stroke::new(1.0, Color32::from_white_alpha(70)));
    painter.circle_filled(
        c + raw * R * 0.75,
        15.0,
        Color32::from_white_alpha(if resp.dragged() { 235 } else { 150 }),
    );
    curve(raw)
}

fn hold(ui: &mut Ui, painter: &Painter, id: &str, c: Pos2, glyph: fn(&Painter, Pos2)) -> bool {
    let resp = ui.interact(
        Rect::from_center_size(c, Vec2::splat(40.0)),
        ui.id().with(id),
        Sense::drag(),
    );
    let down = resp.is_pointer_button_down_on();
    painter.circle_filled(
        c,
        19.0,
        Color32::from_black_alpha(if down { 150 } else { 90 }),
    );
    painter.circle_stroke(c, 19.0, Stroke::new(1.5, Color32::from_white_alpha(200)));
    glyph(painter, c);
    down
}

fn tri(p: &Painter, c: Pos2, up: bool) {
    let s = if up { -1.0 } else { 1.0 };
    p.add(egui::Shape::convex_polygon(
        vec![
            c + Vec2::new(-7.0, -3.5 * s),
            c + Vec2::new(7.0, -3.5 * s),
            c + Vec2::new(0.0, 5.0 * s),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
}

fn up(p: &Painter, c: Pos2) {
    tri(p, c, true);
}

fn down(p: &Painter, c: Pos2) {
    tri(p, c, false);
}

fn minus(p: &Painter, c: Pos2) {
    p.line_segment(
        [c - Vec2::new(6.0, 0.0), c + Vec2::new(6.0, 0.0)],
        Stroke::new(2.0, Color32::WHITE),
    );
}

fn plus(p: &Painter, c: Pos2) {
    minus(p, c);
    p.line_segment(
        [c - Vec2::new(0.0, 6.0), c + Vec2::new(0.0, 6.0)],
        Stroke::new(2.0, Color32::WHITE),
    );
}

/// Dibuja los mandos sobre `rect` y devuelve lo que piden. Debe llamarse después de pintar la
/// escena, para que queden encima y reciban el ratón antes que la vista.
pub fn show(ui: &mut Ui, rect: Rect, speed: f64) -> Pad {
    let painter = ui.painter_at(rect);
    let lc = rect.left_bottom() + Vec2::new(MARGIN + R, -(MARGIN + R));
    // la brújula ocupa la esquina derecha: la palanca de mirar queda a su izquierda
    let rc = rect.right_bottom() + Vec2::new(-(MARGIN + R + 56.0), -(MARGIN + R));
    let mv = stick(ui, &painter, "fly_move", lc);
    let look = stick(ui, &painter, "fly_look", rc);
    let bx = lc.x + R + 34.0;
    let rise = hold(ui, &painter, "fly_up", Pos2::new(bx, lc.y - 24.0), up);
    let sink = hold(ui, &painter, "fly_down", Pos2::new(bx, lc.y + 24.0), down);
    let mid = Pos2::new(rect.center().x, rect.bottom() - MARGIN - 19.0);
    let mut speed_step = 0;
    let slow = Pos2::new(mid.x - 62.0, mid.y);
    let fast = Pos2::new(mid.x + 62.0, mid.y);
    for (id, c, glyph, step) in [
        ("fly_slow", slow, minus as fn(&Painter, Pos2), -1),
        ("fly_fast", fast, plus, 1),
    ] {
        let r = ui.interact(
            Rect::from_center_size(c, Vec2::splat(40.0)),
            ui.id().with(id),
            Sense::click(),
        );
        painter.circle_filled(
            c,
            19.0,
            Color32::from_black_alpha(if r.is_pointer_button_down_on() {
                150
            } else {
                90
            }),
        );
        painter.circle_stroke(c, 19.0, Stroke::new(1.5, Color32::from_white_alpha(200)));
        glyph(&painter, c);
        if r.clicked() {
            speed_step = step;
        }
    }
    painter.text(
        mid,
        Align2::CENTER_CENTER,
        format!("{speed:.1} m/s"),
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    let ex = Rect::from_min_size(
        Pos2::new(rect.right() - 150.0 - 12.0, rect.top() + 8.0),
        Vec2::new(150.0, 26.0),
    );
    let r = ui.interact(ex, ui.id().with("fly_exit"), Sense::click());
    painter.rect_filled(
        ex,
        13.0,
        Color32::from_black_alpha(if r.hovered() { 150 } else { 100 }),
    );
    painter.text(
        ex.center(),
        Align2::CENTER_CENTER,
        "Salir del vuelo (F)",
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    Pad {
        mv,
        look,
        vert: f32::from(rise) - f32::from(sink),
        speed_step,
        exit: r.clicked(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_zone_ignores_small_movements() {
        assert_eq!(curve(Vec2::new(0.05, 0.0)), Vec2::ZERO);
    }

    #[test]
    fn full_deflection_is_full_speed_in_the_same_direction() {
        let v = curve(Vec2::new(0.0, -1.0));
        assert!((v - Vec2::new(0.0, -1.0)).length() < 1e-6);
    }

    #[test]
    fn response_is_gentle_near_the_centre() {
        let half = curve(Vec2::new(0.5, 0.0));
        assert!(half.x > 0.0 && half.x < 0.3, "{half:?}");
    }
}

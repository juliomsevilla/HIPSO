//! Texto con halo blanco para lo que se pinta sobre la nube de puntos: se lee con puntos de
//! cualquier color detrás. Con el tema oscuro el fondo ya es oscuro y el halo estorba: el texto es
//! blanco y sin halo.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Vec2};

/// Si el tema es el oscuro. Lo fija la aplicación en cada fotograma.
static DARK: AtomicBool = AtomicBool::new(false);

pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// El color del texto: el pedido si ya es oscuro y, si no, el mismo más oscuro, porque el halo es
/// blanco y un texto claro no se leería sobre él.
fn legible(c: Color32) -> Color32 {
    let luz = (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0;
    if luz < 0.5 {
        return c;
    }
    let k = 0.38;
    Color32::from_rgb(
        (f32::from(c.r()) * k) as u8,
        (f32::from(c.g()) * k) as u8,
        (f32::from(c.b()) * k) as u8,
    )
}

/// Pinta `texto` con un halo blanco alrededor. Devuelve el rectángulo del texto.
pub fn text(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    texto: impl ToString,
    font: FontId,
    color: Color32,
) -> Rect {
    let texto = texto.to_string();
    // con el tema oscuro, texto blanco y sin halo
    if is_dark() {
        return painter.text(pos, anchor, texto, font, Color32::WHITE);
    }
    for (dx, dy) in [
        (-1.6, 0.0),
        (1.6, 0.0),
        (0.0, -1.6),
        (0.0, 1.6),
        (-1.2, -1.2),
        (1.2, -1.2),
        (-1.2, 1.2),
        (1.2, 1.2),
    ] {
        painter.text(
            pos + Vec2::new(dx, dy),
            anchor,
            &texto,
            font.clone(),
            Color32::WHITE,
        );
    }
    painter.text(pos, anchor, texto, font, legible(color))
}

/// Un cuadrado de color con un borde blanco fino y algo transparente, para que no se confunda con
/// los puntos de detrás sin pesar más que el propio color.
pub fn swatch(painter: &Painter, rect: Rect, color: Color32) {
    if !is_dark() {
        painter.rect_filled(rect.expand(0.9), 2.4, Color32::from_white_alpha(150));
    }
    painter.rect_filled(rect, 1.8, color);
}

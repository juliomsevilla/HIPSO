//! Marcadores de extensión y cortinilla: guardar vistas con nombre y comparar capas partiendo el
//! mapa por una línea.

use eframe::egui::{Pos2, Rect};
use hipso_core::view::Plan;
use std::path::{Path, PathBuf};

/// Una vista guardada con nombre.
#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub name: String,
    pub plan: Plan,
}

/// El nombre que se ofrece para un marcador nuevo: «Vista 1», «Vista 2»… sin repetir.
pub fn next_name(marks: &[Bookmark]) -> String {
    (1..)
        .map(|n| format!("Vista {n}"))
        .find(|name| !marks.iter().any(|m| &m.name == name))
        .unwrap_or_default()
}

/// Qué se enseña a cada lado de la línea de la cortinilla.
///
/// Las capas marcadas (y la nube, si se pide) solo se ven del lado de la línea que se deja
/// abierto, así que por el otro asoma lo que hay debajo: se compara una capa con lo que la cubre.
#[derive(Clone, Debug)]
pub struct Swipe {
    pub on: bool,
    /// Posición de la línea como fracción del ancho (o del alto) de la vista.
    pub frac: f32,
    pub vertical: bool,
    /// Se ven a la derecha de la línea (o debajo, si es horizontal); con `flip`, al otro lado.
    pub flip: bool,
    /// Las capas que parte la línea, por su archivo.
    pub layers: Vec<PathBuf>,
    pub cloud: bool,
    pub basemap: bool,
}

impl Default for Swipe {
    fn default() -> Self {
        Self {
            on: false,
            frac: 0.5,
            vertical: true,
            flip: false,
            layers: Vec::new(),
            cloud: false,
            basemap: false,
        }
    }
}

/// Lo ancho de la zona que agarra el puntero para mover la línea, en puntos.
pub const GRAB: f32 = 14.0;

impl Swipe {
    pub fn holds(&self, path: &Path) -> bool {
        self.on && self.layers.iter().any(|p| p == path)
    }

    pub fn toggle_layer(&mut self, path: &Path) {
        if let Some(i) = self.layers.iter().position(|p| p == path) {
            self.layers.remove(i);
        } else {
            self.layers.push(path.to_path_buf());
        }
    }

    /// La parte de `rect` donde se ven las capas partidas.
    pub fn open_side(&self, rect: Rect) -> Rect {
        let f = self.frac.clamp(0.0, 1.0);
        match (self.vertical, self.flip) {
            (true, false) => Rect::from_min_max(
                Pos2::new(rect.left() + rect.width() * f, rect.top()),
                rect.max,
            ),
            (true, true) => Rect::from_min_max(
                rect.min,
                Pos2::new(rect.left() + rect.width() * f, rect.bottom()),
            ),
            (false, false) => Rect::from_min_max(
                Pos2::new(rect.left(), rect.top() + rect.height() * f),
                rect.max,
            ),
            (false, true) => Rect::from_min_max(
                rect.min,
                Pos2::new(rect.right(), rect.top() + rect.height() * f),
            ),
        }
    }

    /// El rectángulo fino que se agarra para mover la línea.
    pub fn handle(&self, rect: Rect) -> Rect {
        let f = self.frac.clamp(0.0, 1.0);
        if self.vertical {
            let x = rect.left() + rect.width() * f;
            Rect::from_min_max(
                Pos2::new(x - GRAB / 2.0, rect.top()),
                Pos2::new(x + GRAB / 2.0, rect.bottom()),
            )
        } else {
            let y = rect.top() + rect.height() * f;
            Rect::from_min_max(
                Pos2::new(rect.left(), y - GRAB / 2.0),
                Pos2::new(rect.right(), y + GRAB / 2.0),
            )
        }
    }

    /// Mueve la línea hasta donde está el puntero.
    pub fn drag_to(&mut self, rect: Rect, p: Pos2) {
        let f = if self.vertical {
            (p.x - rect.left()) / rect.width().max(1.0)
        } else {
            (p.y - rect.top()) / rect.height().max(1.0)
        };
        self.frac = f.clamp(0.02, 0.98);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(110.0, 220.0))
    }

    #[test]
    fn bookmark_names_skip_the_ones_in_use() {
        let p = Plan {
            cx: 0.0,
            cy: 0.0,
            scale: 1.0,
        };
        let marks = vec![
            Bookmark {
                name: "Vista 1".into(),
                plan: p,
            },
            Bookmark {
                name: "Vista 3".into(),
                plan: p,
            },
        ];
        assert_eq!(next_name(&marks), "Vista 2");
        assert_eq!(next_name(&[]), "Vista 1");
    }

    #[test]
    fn the_open_side_follows_the_line_and_the_flip() {
        let mut s = Swipe {
            frac: 0.25,
            ..Swipe::default()
        };
        assert_eq!(s.open_side(rect()).min.x, 35.0);
        assert_eq!(s.open_side(rect()).max.x, 110.0);
        s.flip = true;
        assert_eq!(
            (s.open_side(rect()).min.x, s.open_side(rect()).max.x),
            (10.0, 35.0)
        );
        s.vertical = false;
        s.flip = false;
        assert_eq!(s.open_side(rect()).min.y, 70.0);
    }

    #[test]
    fn dragging_clamps_inside_the_view() {
        let mut s = Swipe::default();
        s.drag_to(rect(), Pos2::new(60.0, 0.0));
        assert!((s.frac - 0.5).abs() < 1e-6);
        s.drag_to(rect(), Pos2::new(-500.0, 0.0));
        assert_eq!(s.frac, 0.02);
        s.drag_to(rect(), Pos2::new(500.0, 0.0));
        assert_eq!(s.frac, 0.98);
    }

    #[test]
    fn only_marked_layers_are_split_and_only_while_on() {
        let mut s = Swipe::default();
        let a = Path::new("a.tif");
        s.toggle_layer(a);
        assert!(!s.holds(a));
        s.on = true;
        assert!(s.holds(a));
        assert!(!s.holds(Path::new("b.tif")));
        s.toggle_layer(a);
        assert!(!s.holds(a));
    }
}

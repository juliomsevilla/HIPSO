//! Puntos preparados para el dibujo 3D en la GPU: posición y tamaño en el mundo, y color ya
//! resuelto. Se separan para que una edición (selección, clase) solo obligue a recolorear.

use std::borrow::Cow;

use crate::edit::{self, SelOp, Session};
use crate::view::{PointStore, Style};

/// Los puntos visibles de un almacén, en el formato que lee el renderizador de la GPU.
#[derive(Clone, Debug, Default)]
pub struct PackedPoints {
    /// x, y, z locales al origen del almacén y tamaño del punto en unidades del mapa.
    pub pos: Vec<[f32; 4]>,
    /// Rojo, verde y azul empaquetados como `R | G << 8 | B << 16`.
    pub rgb: Vec<u32>,
    /// Índice de cada punto en el almacén, para recolorear sin repetir la selección.
    pub index: Vec<u32>,
}

fn pack_rgb(c: [u8; 3]) -> u32 {
    u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16
}

/// Empaqueta los puntos que `st` deja ver. `spacing` es el tamaño de los puntos de un almacén sin
/// niveles; con niveles manda el espaciado de cada nivel, que se divide entre dos en cada uno.
pub fn pack(s: &PointStore, st: &Style, spacing: f64) -> PackedPoints {
    let mut out = PackedPoints::default();
    for i in 0..s.len() {
        if !st.visible(s, i) {
            continue;
        }
        let size = match s.lvl.get(i) {
            Some(l) => s.lvl_spacing0 / f64::from(1u32 << u32::from(*l).min(30)),
            None => spacing,
        };
        out.pos.push([s.x[i], s.y[i], s.z[i], size as f32]);
        out.rgb.push(pack_rgb(st.color(s, i)));
        out.index.push(i as u32);
    }
    out
}

/// El almacén con las ediciones de la sesión y la selección actual aplicadas. Un nodo leído del
/// archivo viene sin editar, y la caché lo comparte entre cuadros: solo se copia cuando hay algo
/// que aplicar.
pub fn with_edits<'a>(
    s: &'a PointStore,
    session: Option<&Session>,
    ops: &[SelOp],
) -> Cow<'a, PointStore> {
    let edited = session.is_some_and(Session::is_dirty);
    if !edited && ops.is_empty() {
        return Cow::Borrowed(s);
    }
    let mut c = s.clone();
    if let Some(ses) = session.filter(|_| edited) {
        ses.apply_to(&mut c);
    }
    if !ops.is_empty() {
        c.selected = edit::selection(&c, ops);
    }
    Cow::Owned(c)
}

/// Los colores de los puntos `index` con el estado actual del almacén.
pub fn pack_colors(s: &PointStore, st: &Style, index: &[u32]) -> Vec<u32> {
    index
        .iter()
        .map(|&i| pack_rgb(st.color(s, i as usize)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Action, Attr, Edit, Mode, Region};
    use crate::view::{ColorBy, HIGHLIGHT};

    fn store(n: usize) -> PointStore {
        PointStore {
            x: (0..n).map(|i| i as f32).collect(),
            y: vec![0.0; n],
            z: vec![0.0; n],
            class: vec![2; n],
            intensity: vec![0; n],
            ret: vec![0x11; n],
            src: vec![0; n],
            scan: vec![0; n],
            file: vec![0; n],
            ..PointStore::default()
        }
    }

    #[test]
    fn pack_skips_deleted_and_outside() {
        let mut s = store(4);
        s.deleted = vec![false, true, false, false];
        s.outside = vec![false, false, true, false];
        let p = pack(&s, &Style::default(), 1.0);
        assert_eq!(p.index, vec![0, 3]);
        assert_eq!(p.pos.len(), 2);
    }

    #[test]
    fn pack_size_follows_level_spacing() {
        let mut s = store(2);
        s.lvl = vec![2, 0];
        s.lvl_spacing0 = 4.0;
        let p = pack(&s, &Style::default(), 9.0);
        assert_eq!(p.pos[0][3], 1.0);
        assert_eq!(p.pos[1][3], 4.0);
        let s = store(1);
        assert_eq!(pack(&s, &Style::default(), 9.0).pos[0][3], 9.0);
    }

    #[test]
    fn pack_colors_highlights_selected() {
        let mut s = store(2);
        let st = Style::default();
        let p = pack(&s, &st, 1.0);
        s.selected = vec![true, false];
        let c = pack_colors(&s, &st, &p.index);
        assert_eq!(c[0], pack_rgb(HIGHLIGHT));
        assert_eq!(c[1], p.rgb[1]);
    }

    #[test]
    fn pack_without_rgb_uses_style_mode() {
        let s = store(1);
        let mut st = Style::default();
        st.color_by = ColorBy::Class;
        let p = pack(&s, &st, 1.0);
        assert_eq!(p.rgb[0], pack_rgb(st.class_colors[2]));
        assert_ne!(p.rgb[0], 0);
    }

    fn over_z(lo: f64, hi: f64) -> Vec<SelOp> {
        vec![SelOp {
            mode: Mode::New,
            region: Region::All,
            attr: Attr { z: Some((lo, hi)), ..Attr::default() },
        }]
    }

    #[test]
    fn edits_survive_node_reload() {
        let mut s = store(3);
        s.z = vec![0.0, 5.0, 10.0];
        let mut ses = Session::new(&s);
        ses.edits.push(Edit::new(over_z(4.0, 6.0), Action::Delete, "borrar".into()));
        // el nodo recargado vuelve del archivo sin editar: las ediciones se aplican otra vez
        for _ in 0..2 {
            let fresh = s.clone();
            let e = with_edits(&fresh, Some(&ses), &[]);
            assert_eq!(pack(&e, &Style::default(), 1.0).index, vec![0, 2]);
            assert!(fresh.deleted.is_empty(), "la caché compartida no se toca");
        }
    }

    #[test]
    fn with_edits_marks_the_selection_and_borrows_when_nothing_applies() {
        let mut s = store(3);
        s.z = vec![0.0, 5.0, 10.0];
        assert!(matches!(with_edits(&s, None, &[]), Cow::Borrowed(_)));
        let e = with_edits(&s, None, &over_z(4.0, 6.0));
        assert_eq!(e.selected, vec![false, true, false]);
    }
}

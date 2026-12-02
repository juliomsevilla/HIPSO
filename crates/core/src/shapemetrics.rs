//! Índices de forma de polígonos (rodales, manchas de vegetación, parcelas, huecos): cuánto se
//! parece cada uno a un círculo, cuán alargado y cuán complejo es su borde. Son los que usa la
//! ecología del paisaje y la gestión forestal para comparar manchas, y se calculan con la
//! geometría de cada polígono, sin ráster.
//!
//! Por cada polígono (con sus huecos y partes) se añaden estos campos:
//!
//! | Campo | Qué es |
//! |---|---|
//! | `AREA_M2` | Área, sin los huecos |
//! | `PERIM_M` | Perímetro: el contorno exterior más el de los huecos |
//! | `PERIM_AREA` | Perímetro entre área (1/m): crece cuanto más borde por unidad de superficie |
//! | `GRAVELIUS` | Coeficiente de compacidad de Gravelius, `P / (2·√(π·A))`: 1 en un círculo, más cuanto más irregular |
//! | `POLSBY` | Compacidad de Polsby y Popper (1991), `4·π·A / P²`: 1 en un círculo, hacia 0 cuanto más alargado o con más borde |
//! | `FRACTAL` | Índice de dimensión fractal del borde, `2·ln(P/4) / ln(A)` (McGarigal y Marks, 1995): 1 en una forma simple, hacia 2 en una compleja; vacío si el área no pasa de 1 |
//! | `EJE_LARGO`, `EJE_CORTO` | Los lados del rectángulo mínimo girado que envuelve al polígono (m) |
//! | `ELONGAC` | Elongación, `1 − eje corto / eje largo`: 0 en un cuadrado, hacia 1 en una forma lineal |
//! | `R_GIRO` | Radio de giro: la raíz del momento polar de inercia del área respecto a su centroide entre el área (m); `r/√2` en un círculo de radio `r` |
//!
//! El perímetro y el área son los del polígono tal cual, sin generalizar el contorno: una línea
//! quebrada muy fina tiene más perímetro que la misma forma suavizada, y todos los índices que lo
//! usan cambian con la escala del dibujo.

use geo::MultiPolygon;

use crate::geomops::{Feature, PolyLayer};

/// Los campos que se añaden, en orden.
pub const FIELDS: [&str; 10] = [
    "AREA_M2",
    "PERIM_M",
    "PERIM_AREA",
    "GRAVELIUS",
    "POLSBY",
    "FRACTAL",
    "EJE_LARGO",
    "EJE_CORTO",
    "ELONGAC",
    "R_GIRO",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub area: f64,
    pub perimeter: f64,
    pub long_axis: f64,
    pub short_axis: f64,
    pub gyration: f64,
}

impl Shape {
    pub fn perimeter_area(&self) -> f64 {
        self.perimeter / self.area
    }

    pub fn gravelius(&self) -> f64 {
        self.perimeter / (2.0 * (std::f64::consts::PI * self.area).sqrt())
    }

    pub fn polsby_popper(&self) -> f64 {
        4.0 * std::f64::consts::PI * self.area / (self.perimeter * self.perimeter)
    }

    /// NaN si el área no pasa de 1 (el logaritmo no daría un índice).
    pub fn fractal(&self) -> f64 {
        if self.area > 1.0 && self.perimeter > 4.0 {
            2.0 * (self.perimeter / 4.0).ln() / self.area.ln()
        } else {
            f64::NAN
        }
    }

    pub fn elongation(&self) -> f64 {
        if self.long_axis > 0.0 { 1.0 - self.short_axis / self.long_axis } else { f64::NAN }
    }
}

type Ring = Vec<[f64; 2]>;

/// Los anillos de un polígono múltiple: `(anillo, es_hueco)`, sin el vértice de cierre repetido.
fn rings(m: &MultiPolygon<f64>) -> Vec<(Ring, bool)> {
    let mut out = Vec::new();
    for p in &m.0 {
        let ring = |l: &geo::LineString<f64>| -> Ring {
            let mut v: Ring = l.0.iter().map(|c| [c.x, c.y]).collect();
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            v
        };
        out.push((ring(p.exterior()), false));
        for h in p.interiors() {
            out.push((ring(h), true));
        }
    }
    out.retain(|(r, _)| r.len() >= 3);
    out
}

/// Las medidas de un polígono múltiple, o `None` si no tiene área.
pub fn measure(m: &MultiPolygon<f64>) -> Option<Shape> {
    let rs = rings(m);
    let first = rs.first()?.0.first().copied()?;
    // respecto a un vértice, para no restar números enormes (coordenadas UTM)
    let rel = |p: &[f64; 2]| (p[0] - first[0], p[1] - first[1]);
    let (mut area, mut sx, mut sy, mut ixx, mut iyy, mut perimeter) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut hull_points: Vec<[f64; 2]> = Vec::new();
    for (ring, hole) in &rs {
        let n = ring.len();
        let (mut a, mut cx, mut cy, mut qx, mut qy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in 0..n {
            let (x0, y0) = rel(&ring[i]);
            let (x1, y1) = rel(&ring[(i + 1) % n]);
            let cross = x0 * y1 - x1 * y0;
            a += cross;
            cx += (x0 + x1) * cross;
            cy += (y0 + y1) * cross;
            qx += (x0 * x0 + x0 * x1 + x1 * x1) * cross;
            qy += (y0 * y0 + y0 * y1 + y1 * y1) * cross;
            perimeter += (x1 - x0).hypot(y1 - y0);
        }
        // el exterior suma su área y un hueco la resta, sea cual sea el sentido en que se dibujó
        let sign = if (a >= 0.0) != *hole { 1.0 } else { -1.0 };
        area += sign * a / 2.0;
        sx += sign * cx / 6.0;
        sy += sign * cy / 6.0;
        ixx += sign * qx / 12.0;
        iyy += sign * qy / 12.0;
        if !*hole {
            hull_points.extend(ring.iter().copied());
        }
    }
    if !(area > 0.0) {
        return None;
    }
    let (cx, cy) = (sx / area, sy / area);
    let polar = (ixx + iyy) - area * (cx * cx + cy * cy);
    let (long_axis, short_axis) = min_rectangle(&hull_points);
    Some(Shape {
        area,
        perimeter,
        long_axis,
        short_axis,
        gyration: (polar.max(0.0) / area).sqrt(),
    })
}

/// La envolvente convexa de unos puntos (cadena monótona de Andrew), en sentido antihorario.
pub(crate) fn convex_hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: &[f64; 2], a: &[f64; 2], b: &[f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut hull: Vec<[f64; 2]> = Vec::with_capacity(p.len() * 2);
    for pt in &p {
        while hull.len() >= 2 && cross(&hull[hull.len() - 2], &hull[hull.len() - 1], pt) <= 0.0 {
            hull.pop();
        }
        hull.push(*pt);
    }
    let lower = hull.len() + 1;
    for pt in p.iter().rev().skip(1) {
        while hull.len() >= lower && cross(&hull[hull.len() - 2], &hull[hull.len() - 1], pt) <= 0.0 {
            hull.pop();
        }
        hull.push(*pt);
    }
    hull.pop();
    hull
}

/// El rectángulo girado de menor área que envuelve a los puntos: sus cuatro esquinas, en sentido
/// antihorario, y sus lados `(largo, corto)`. Uno de sus lados va siempre sobre un lado de la
/// envolvente convexa (calibres rotatorios).
pub(crate) fn min_rectangle_corners(points: &[[f64; 2]]) -> Option<([[f64; 2]; 4], f64, f64)> {
    let hull = convex_hull(points);
    let n = hull.len();
    if n < 3 {
        return None;
    }
    // (área, origen, eje u, eje v, extremos en u y en v)
    let mut best: Option<(f64, [f64; 2], [f64; 2], [f64; 4])> = None;
    for i in 0..n {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len == 0.0 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (mut lo_u, mut hi_u, mut lo_v, mut hi_v) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for p in &hull {
            let (u, v) = ((p[0] - a[0]) * ux + (p[1] - a[1]) * uy, -(p[0] - a[0]) * uy + (p[1] - a[1]) * ux);
            lo_u = lo_u.min(u);
            hi_u = hi_u.max(u);
            lo_v = lo_v.min(v);
            hi_v = hi_v.max(v);
        }
        let area = (hi_u - lo_u) * (hi_v - lo_v);
        if best.as_ref().is_none_or(|b| area < b.0) {
            best = Some((area, a, [ux, uy], [lo_u, hi_u, lo_v, hi_v]));
        }
    }
    let (_, o, [ux, uy], [lo_u, hi_u, lo_v, hi_v]) = best?;
    // la base (u, v) con v = (−uy, ux) girado 90° a la izquierda de u
    let at = |u: f64, v: f64| [o[0] + u * ux - v * uy, o[1] + u * uy + v * ux];
    let corners = [at(lo_u, lo_v), at(hi_u, lo_v), at(hi_u, hi_v), at(lo_u, hi_v)];
    let (w, h) = (hi_u - lo_u, hi_v - lo_v);
    Some((corners, w.max(h), w.min(h)))
}

/// Los lados (largo, corto) del rectángulo girado de menor área que envuelve a los puntos.
fn min_rectangle(points: &[[f64; 2]]) -> (f64, f64) {
    min_rectangle_corners(points).map_or((0.0, 0.0), |(_, l, s)| (l, s))
}

/// Un valor con `decimals` decimales; vacío si no es un número.
fn text(v: f64, decimals: usize) -> String {
    if v.is_finite() { format!("{v:.decimals$}") } else { String::new() }
}

/// La capa con los campos de [`FIELDS`] añadidos (o sustituidos, si ya estaban) a cada polígono. Los
/// que no tienen área quedan con los campos vacíos.
pub fn shape_metrics(layer: &PolyLayer) -> PolyLayer {
    let metric = crate::geomops::metric_of(layer);
    let mut out = layer.clone();
    for f in &mut out.features {
        let projected = metric.as_ref().and_then(|m| m.polygons(&f.geom, false).ok());
        put(f, projected);
    }
    out
}

fn put(f: &mut Feature, projected: Option<MultiPolygon<f64>>) {
    f.attrs.retain(|(k, _)| !FIELDS.contains(&k.as_str()));
    let values: Vec<String> = match measure(projected.as_ref().unwrap_or(&f.geom)) {
        // las longitudes y las áreas, al diezmilésimo; los cocientes, con cifras de sobra: el
        // perímetro entre el área de un rodal grande es 0,000982
        Some(s) => vec![
            text(s.area, 4),
            text(s.perimeter, 4),
            text(s.perimeter_area(), 9),
            text(s.gravelius(), 6),
            text(s.polsby_popper(), 6),
            text(s.fractal(), 6),
            text(s.long_axis, 4),
            text(s.short_axis, 4),
            text(s.elongation(), 6),
            text(s.gyration, 4),
        ],
        None => vec![String::new(); FIELDS.len()],
    };
    for (k, v) in FIELDS.iter().zip(values) {
        f.attrs.push(((*k).to_string(), v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Coord, LineString, Polygon};

    fn poly(ext: &[[f64; 2]], holes: &[&[[f64; 2]]]) -> MultiPolygon<f64> {
        let line = |r: &[[f64; 2]]| LineString::new(r.iter().map(|p| Coord { x: p[0], y: p[1] }).collect());
        MultiPolygon::new(vec![Polygon::new(line(ext), holes.iter().map(|h| line(h)).collect())])
    }

    fn rect(w: f64, h: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h], [0.0, 0.0]]
    }

    fn circle(r: f64, n: usize) -> Vec<[f64; 2]> {
        (0..=n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                [500_000.0 + r * a.cos(), 4_500_000.0 + r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn a_rectangle_has_exact_measures() {
        let s = measure(&poly(&rect(40.0, 10.0), &[])).unwrap();
        assert!((s.area - 400.0).abs() < 1e-9 && (s.perimeter - 100.0).abs() < 1e-9);
        assert!((s.long_axis - 40.0).abs() < 1e-9 && (s.short_axis - 10.0).abs() < 1e-9);
        assert!((s.elongation() - 0.75).abs() < 1e-9);
        // el radio de giro de un rectángulo: raíz de (w² + h²) / 12
        assert!((s.gyration - (40.0f64.powi(2) + 10.0f64.powi(2)).sqrt() / 12f64.sqrt()).abs() < 1e-9);
        assert!((s.perimeter_area() - 0.25).abs() < 1e-12);
        // el cuadrado: elongación 0, Polsby π/4, Gravelius 2/√π
        let q = measure(&poly(&rect(10.0, 10.0), &[])).unwrap();
        assert!(q.elongation().abs() < 1e-12);
        assert!((q.polsby_popper() - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
        assert!((q.gravelius() - 2.0 / std::f64::consts::PI.sqrt()).abs() < 1e-12);
        // y el índice fractal de un cuadrado de 10 m: 2 ln(10) / ln(100) = 1
        assert!((q.fractal() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_fine_circle_is_the_reference_for_compactness_and_gyration() {
        let r = 25.0;
        let s = measure(&poly(&circle(r, 720), &[])).unwrap();
        assert!((s.polsby_popper() - 1.0).abs() < 1e-3, "{}", s.polsby_popper());
        assert!((s.gravelius() - 1.0).abs() < 1e-3);
        assert!((s.gyration - r / 2f64.sqrt()).abs() < 1e-2, "{}", s.gyration);
        assert!((s.long_axis - 2.0 * r).abs() < 0.05 && (s.short_axis - 2.0 * r).abs() < 0.05);
        assert!(s.elongation() < 1e-3);
    }

    #[test]
    fn holes_take_from_the_area_and_add_to_the_perimeter_in_any_winding() {
        // un cuadrado de 20 con un hueco de 10, dibujado el hueco en los dos sentidos
        let hole_ccw: Vec<[f64; 2]> = vec![[5.0, 5.0], [15.0, 5.0], [15.0, 15.0], [5.0, 15.0], [5.0, 5.0]];
        let hole_cw: Vec<[f64; 2]> = hole_ccw.iter().rev().copied().collect();
        for hole in [&hole_ccw, &hole_cw] {
            let s = measure(&poly(&rect(20.0, 20.0), &[hole])).unwrap();
            assert!((s.area - 300.0).abs() < 1e-9, "{}", s.area);
            assert!((s.perimeter - 120.0).abs() < 1e-9);
            // el hueco central aleja la masa del centro: más radio de giro que el cuadrado macizo
            let solid = measure(&poly(&rect(20.0, 20.0), &[])).unwrap();
            assert!(s.gyration > solid.gyration);
        }
        // el sentido del exterior tampoco importa
        let rev: Vec<[f64; 2]> = rect(40.0, 10.0).iter().rev().copied().collect();
        assert!((measure(&poly(&rev, &[])).unwrap().area - 400.0).abs() < 1e-9);
    }

    #[test]
    fn the_rotated_rectangle_follows_a_tilted_shape() {
        // un rectángulo de 30 × 6 girado 30°: sus ejes siguen siendo 30 y 6
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let pts: Vec<[f64; 2]> = rect(30.0, 6.0).iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c]).collect();
        let m = measure(&poly(&pts, &[])).unwrap();
        assert!((m.long_axis - 30.0).abs() < 1e-9 && (m.short_axis - 6.0).abs() < 1e-9);
        // un triángulo rectángulo de catetos 12 y 5: el rectángulo mínimo tiene un lado sobre la hipotenusa
        let t = measure(&poly(&[[0.0, 0.0], [12.0, 0.0], [0.0, 5.0], [0.0, 0.0]], &[])).unwrap();
        assert!((t.area - 30.0).abs() < 1e-9);
        assert!(t.long_axis * t.short_axis <= 12.0 * 5.0 + 1e-9);
    }

    #[test]
    fn the_layer_gets_the_fields_and_an_empty_polygon_gets_blanks() {
        let layer = PolyLayer {
            features: vec![
                Feature { geom: poly(&rect(10.0, 10.0), &[]), attrs: vec![("ID".into(), "1".into()), ("AREA_M2".into(), "viejo".into())] },
                Feature { geom: MultiPolygon::new(vec![]), attrs: vec![("ID".into(), "2".into())] },
            ],
            prj: None,
        };
        let out = shape_metrics(&layer);
        let get = |f: usize, k: &str| out.features[f].attrs.iter().find(|a| a.0 == k).map(|a| a.1.clone());
        assert_eq!(get(0, "ID").as_deref(), Some("1"));
        assert_eq!(get(0, "AREA_M2").as_deref(), Some("100.0000"), "sustituye el campo que ya estaba");
        assert_eq!(out.features[0].attrs.iter().filter(|a| a.0 == "AREA_M2").count(), 1);
        assert_eq!(get(1, "AREA_M2").as_deref(), Some(""));
        for k in FIELDS {
            assert!(get(0, k).is_some() && get(1, k).is_some(), "{k}");
        }
    }
}

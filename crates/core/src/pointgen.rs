//! Puntos nuevos a partir de una capa: aleatorios (dentro de polígonos, a lo largo de líneas o en la
//! caja de unos puntos) y regulares (una cuadrícula dentro de polígonos, a intervalos a lo largo de
//! líneas o en la caja de unos puntos). El generador de números es propio y con semilla, de modo que
//! la misma orden da siempre los mismos puntos.

use geo::{Contains, Point};

use crate::fieldtype::FieldType;
use crate::view::{Feature, GeomKind, VectorData};
use crate::vecops::geometry_of;
use crate::{Error, Result};

/// SplitMix64: un generador pequeño y de buena calidad para muestreos.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Un número en [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Qué pide el muestreo aleatorio.
#[derive(Debug, Clone, Copy)]
pub struct RandomOptions {
    /// Puntos por elemento (con `per_feature`) o en total, repartidos según el tamaño de cada elemento.
    pub count: usize,
    pub per_feature: bool,
    /// Distancia mínima entre puntos; 0 la desactiva.
    pub min_distance: f64,
    pub seed: u64,
}

fn new_layer() -> VectorData {
    VectorData { points: true, fields: vec!["id".into(), "orig".into()], ..VectorData::default() }
}

fn push(out: &mut VectorData, x: f64, y: f64, orig: usize) {
    out.features.push(Feature { parts: vec![vec![[x, y]]] });
    let id = out.features.len();
    out.text.push(vec![id.to_string(), orig.to_string()]);
    out.num.push(vec![id as f64, orig as f64]);
}

fn finish(mut out: VectorData) -> VectorData {
    out.types = vec![FieldType::infer(["1"].into_iter()); 2];
    out.fix_types();
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for f in &out.features {
        for p in f.parts.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
    }
    out.bounds = if b[0].is_finite() { b } else { [0.0; 4] };
    out
}

/// Una rejilla de comprobación de la distancia mínima: las celdas miden esa distancia.
struct Spacing {
    d: f64,
    cells: std::collections::HashMap<(i64, i64), Vec<[f64; 2]>>,
}

impl Spacing {
    fn new(d: f64) -> Self {
        Self { d, cells: std::collections::HashMap::new() }
    }

    fn key(&self, x: f64, y: f64) -> (i64, i64) {
        ((x / self.d).floor() as i64, (y / self.d).floor() as i64)
    }

    /// Acepta el punto si ninguno anterior está más cerca que la distancia mínima.
    fn accept(&mut self, x: f64, y: f64) -> bool {
        if self.d <= 0.0 {
            return true;
        }
        let (kx, ky) = self.key(x, y);
        for i in kx - 1..=kx + 1 {
            for j in ky - 1..=ky + 1 {
                if let Some(v) = self.cells.get(&(i, j))
                    && v.iter().any(|p| (p[0] - x).hypot(p[1] - y) < self.d)
                {
                    return false;
                }
            }
        }
        self.cells.entry((kx, ky)).or_default().push([x, y]);
        true
    }
}

fn polygon_area(parts: &[Vec<[f64; 2]>]) -> f64 {
    crate::geomops::multipolygon_of(parts).unsigned_area()
}

use geo::Area;

fn line_length(parts: &[Vec<[f64; 2]>]) -> f64 {
    parts.iter().map(|p| p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>()).sum()
}

/// El punto a `t` metros del inicio, a lo largo de las partes de una línea.
fn along(parts: &[Vec<[f64; 2]>], mut t: f64) -> Option<[f64; 2]> {
    for p in parts {
        for w in p.windows(2) {
            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            if t <= l && l > 0.0 {
                let f = t / l;
                return Some([w[0][0] + (w[1][0] - w[0][0]) * f, w[0][1] + (w[1][1] - w[0][1]) * f]);
            }
            t -= l;
        }
    }
    None
}

/// Cuántos puntos toca a cada elemento: `count` cada uno o el total repartido según su `size`, con el
/// método del mayor resto, de modo que suman exactamente el total.
fn shares(sizes: &[f64], o: &RandomOptions) -> Vec<usize> {
    if o.per_feature {
        return vec![o.count; sizes.len()];
    }
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 {
        return vec![0; sizes.len()];
    }
    let exact: Vec<f64> = sizes.iter().map(|s| s / total * o.count as f64).collect();
    let mut n: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut rest: Vec<usize> = (0..n.len()).collect();
    rest.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    for i in rest.into_iter().take(o.count.saturating_sub(n.iter().sum())) {
        n[i] += 1;
    }
    n
}

/// Puntos aleatorios: dentro de los polígonos, a lo largo de las líneas o en la caja de unos puntos.
pub fn random_points(d: &VectorData, kind: GeomKind, o: &RandomOptions) -> Result<VectorData> {
    if o.count == 0 {
        return Err(Error::Param("el número de puntos debe ser mayor que 0".into()));
    }
    let mut rng = Rng(o.seed);
    let mut space = Spacing::new(o.min_distance);
    let mut out = new_layer();
    match kind {
        GeomKind::Polygon => {
            let sizes: Vec<f64> = d.features.iter().map(|f| polygon_area(&f.parts)).collect();
            for (i, n) in shares(&sizes, o).into_iter().enumerate() {
                let Some(g) = geometry_of(&d.features[i].parts, kind) else { continue };
                let b = crate::vecops::bbox(&d.features[i].parts);
                if b.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                let (mut got, mut tries) = (0, 0usize);
                while got < n && tries < 2000 * n.max(1) {
                    tries += 1;
                    let (x, y) = (b[0] + rng.unit() * (b[2] - b[0]), b[1] + rng.unit() * (b[3] - b[1]));
                    if g.contains(&Point::new(x, y)) && space.accept(x, y) {
                        push(&mut out, x, y, i + 1);
                        got += 1;
                    }
                }
            }
        }
        GeomKind::Line => {
            let sizes: Vec<f64> = d.features.iter().map(|f| line_length(&f.parts)).collect();
            for (i, n) in shares(&sizes, o).into_iter().enumerate() {
                let (mut got, mut tries) = (0, 0usize);
                while got < n && tries < 200 * n.max(1) {
                    tries += 1;
                    if let Some(p) = along(&d.features[i].parts, rng.unit() * sizes[i])
                        && space.accept(p[0], p[1])
                    {
                        push(&mut out, p[0], p[1], i + 1);
                        got += 1;
                    }
                }
            }
        }
        GeomKind::Point => {
            let b = d.bounds;
            if !(b[2] > b[0] && b[3] > b[1]) {
                return Err(Error::Param("los puntos no tienen extensión: no hay dónde repartir los nuevos".into()));
            }
            let (mut got, mut tries) = (0, 0usize);
            while got < o.count && tries < 2000 * o.count {
                tries += 1;
                let (x, y) = (b[0] + rng.unit() * (b[2] - b[0]), b[1] + rng.unit() * (b[3] - b[1]));
                if space.accept(x, y) {
                    push(&mut out, x, y, 0);
                    got += 1;
                }
            }
        }
    }
    Ok(finish(out))
}

/// Puntos regulares: una cuadrícula de `dx` por `dy` dentro de cada polígono, un punto cada `dx`
/// a lo largo de las líneas o la cuadrícula en la caja de unos puntos. La cuadrícula se alinea con la
/// esquina de la caja de la capa; `centered` la desplaza medio paso para que los puntos queden en el
/// centro de las celdas.
pub fn regular_points(d: &VectorData, kind: GeomKind, dx: f64, dy: f64, centered: bool) -> Result<VectorData> {
    if !(dx > 0.0 && dy > 0.0) {
        return Err(Error::Param("el espaciado debe ser mayor que 0".into()));
    }
    let mut out = new_layer();
    let shift = if centered { 0.5 } else { 0.0 };
    let b = d.bounds;
    match kind {
        GeomKind::Polygon => {
            let n_est = ((b[2] - b[0]) / dx) * ((b[3] - b[1]) / dy);
            if n_est > 50_000_000.0 {
                return Err(Error::Param(format!("saldrían unos {n_est:.0} puntos: aumenta el espaciado")));
            }
            for (i, f) in d.features.iter().enumerate() {
                let Some(g) = geometry_of(&f.parts, kind) else { continue };
                let fb = crate::vecops::bbox(&f.parts);
                if fb.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                let first_x = b[0] + ((fb[0] - b[0]) / dx - shift).ceil().max(0.0) * dx + shift * dx;
                let first_y = b[1] + ((fb[1] - b[1]) / dy - shift).ceil().max(0.0) * dy + shift * dy;
                let mut y = first_y;
                while y <= fb[3] {
                    let mut x = first_x;
                    while x <= fb[2] {
                        if g.contains(&Point::new(x, y)) {
                            push(&mut out, x, y, i + 1);
                        }
                        x += dx;
                    }
                    y += dy;
                }
            }
        }
        GeomKind::Line => {
            for (i, f) in d.features.iter().enumerate() {
                let total = line_length(&f.parts);
                let mut t = shift * dx;
                while t <= total {
                    if let Some(p) = along(&f.parts, t) {
                        push(&mut out, p[0], p[1], i + 1);
                    }
                    t += dx;
                }
            }
        }
        GeomKind::Point => {
            if !(b[2] > b[0] && b[3] > b[1]) {
                return Err(Error::Param("los puntos no tienen extensión".into()));
            }
            let mut y = b[1] + shift * dy;
            while y <= b[3] {
                let mut x = b[0] + shift * dx;
                while x <= b[2] {
                    push(&mut out, x, y, 0);
                    x += dx;
                }
                y += dy;
            }
        }
    }
    Ok(finish(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, s: f64) -> Feature {
        Feature { parts: vec![vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s], [x0, y0]]] }
    }

    fn layer(features: Vec<Feature>) -> VectorData {
        let n = features.len();
        let mut d = VectorData {
            polygons: true,
            features,
            fields: vec!["a".into()],
            text: vec![vec!["x".into()]; n],
            num: vec![vec![f64::NAN]; n],
            ..VectorData::default()
        };
        d.bounds = [0.0, 0.0, 30.0, 10.0];
        d
    }

    #[test]
    fn random_points_stay_inside_and_share_the_total_by_area() -> Result<()> {
        // un cuadrado de 10 y otro de 20: el total de 30 se reparte 10 y 20 por el área (100 y 400 → 6 y 24)
        let d = layer(vec![square(0.0, 0.0, 10.0), square(20.0, 0.0, 20.0)]);
        let o = RandomOptions { count: 30, per_feature: false, min_distance: 0.0, seed: 7 };
        let r = random_points(&d, GeomKind::Polygon, &o)?;
        assert_eq!(r.features.len(), 30);
        let in_first = r.num.iter().filter(|n| n[1] == 1.0).count();
        assert_eq!(in_first, 6);
        for (f, n) in r.features.iter().zip(&r.num) {
            let [x, y] = f.parts[0][0];
            let (x0, s) = if n[1] == 1.0 { (0.0, 10.0) } else { (20.0, 20.0) };
            assert!(x >= x0 && x <= x0 + s && y >= 0.0 && y <= s, "{x} {y}");
        }
        // la misma semilla da los mismos puntos y otra, otros
        let again = random_points(&d, GeomKind::Polygon, &o)?;
        assert_eq!(again.features[3].parts, r.features[3].parts);
        let other = random_points(&d, GeomKind::Polygon, &RandomOptions { seed: 8, ..o })?;
        assert_ne!(other.features[3].parts, r.features[3].parts);
        Ok(())
    }

    #[test]
    fn the_minimum_distance_is_kept() -> Result<()> {
        let d = layer(vec![square(0.0, 0.0, 10.0)]);
        let o = RandomOptions { count: 20, per_feature: true, min_distance: 2.0, seed: 3 };
        let r = random_points(&d, GeomKind::Polygon, &o)?;
        assert!(r.features.len() > 5);
        for (i, a) in r.features.iter().enumerate() {
            for b in &r.features[i + 1..] {
                let (p, q) = (a.parts[0][0], b.parts[0][0]);
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) >= 2.0);
            }
        }
        Ok(())
    }

    #[test]
    fn regular_points_fill_a_polygon_on_a_grid() -> Result<()> {
        let d = layer(vec![square(0.0, 0.0, 10.0)]);
        // cuadrícula de 2 desde la esquina: 0, 2, ..., 10 en cada eje, y los del borde (x=0, y=0 …) los
        // cuenta `contains` solo si son interiores: quedan x,y en {2,4,6,8}
        let r = regular_points(&d, GeomKind::Polygon, 2.0, 2.0, false)?;
        assert_eq!(r.features.len(), 16);
        // centradas: medio paso, 1, 3, 5, 7, 9 → 25 puntos
        let c = regular_points(&d, GeomKind::Polygon, 2.0, 2.0, true)?;
        assert_eq!(c.features.len(), 25);
        Ok(())
    }

    #[test]
    fn regular_points_along_a_line_are_one_spacing_apart() -> Result<()> {
        let mut d = layer(vec![Feature { parts: vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]] }]);
        d.polygons = false;
        let r = regular_points(&d, GeomKind::Line, 3.0, 3.0, false)?;
        // longitud 15: a 0, 3, 6, 9, 12, 15
        assert_eq!(r.features.len(), 6);
        assert_eq!(r.features[4].parts[0][0], [10.0, 2.0]);
        Ok(())
    }
}

//! El ajuste de la edición vectorial: dado un punto del mapa y las geometrías de las capas, a qué
//! punto «salta» el cursor. Se puede ajustar a los vértices, a los extremos de las líneas, a las
//! intersecciones entre segmentos, a los puntos medios de los segmentos, a los centros (el
//! centroide de un polígono, el punto de media longitud de una línea) y, como último recurso, a
//! cualquier punto de un borde.
//!
//! Entre varios puntos a tiro gana el más cercano; si empatan, el de la clase que más precisión da
//! (intersección, vértice, extremo, punto medio, centro). Un borde solo cuenta cuando no hay ningún
//! punto a tiro: los puntos mandan sobre los bordes.

/// A qué se ajusta un punto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Intersection,
    Vertex,
    Endpoint,
    Midpoint,
    Centre,
    Edge,
}

impl SnapKind {
    pub const ALL: [SnapKind; 6] = [
        SnapKind::Vertex,
        SnapKind::Endpoint,
        SnapKind::Intersection,
        SnapKind::Midpoint,
        SnapKind::Centre,
        SnapKind::Edge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Intersection => "Intersección",
            SnapKind::Vertex => "Vértice",
            SnapKind::Endpoint => "Extremo",
            SnapKind::Midpoint => "Punto medio",
            SnapKind::Centre => "Centro",
            SnapKind::Edge => "Borde",
        }
    }

    /// Cuanto menor, más preferido cuando dos puntos empatan en distancia.
    fn rank(self) -> u8 {
        match self {
            SnapKind::Intersection => 0,
            SnapKind::Vertex => 1,
            SnapKind::Endpoint => 2,
            SnapKind::Midpoint => 3,
            SnapKind::Centre => 4,
            SnapKind::Edge => 5,
        }
    }
}

/// Qué clases de punto se buscan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    pub vertices: bool,
    pub endpoints: bool,
    pub intersections: bool,
    pub midpoints: bool,
    pub centres: bool,
    pub edges: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self { vertices: true, endpoints: true, intersections: true, midpoints: false, centres: false, edges: false }
    }
}

impl Modes {
    pub fn any(&self) -> bool {
        self.vertices || self.endpoints || self.intersections || self.midpoints || self.centres || self.edges
    }

    pub fn get(&self, k: SnapKind) -> bool {
        match k {
            SnapKind::Vertex => self.vertices,
            SnapKind::Endpoint => self.endpoints,
            SnapKind::Intersection => self.intersections,
            SnapKind::Midpoint => self.midpoints,
            SnapKind::Centre => self.centres,
            SnapKind::Edge => self.edges,
        }
    }

    pub fn set(&mut self, k: SnapKind, on: bool) {
        match k {
            SnapKind::Vertex => self.vertices = on,
            SnapKind::Endpoint => self.endpoints = on,
            SnapKind::Intersection => self.intersections = on,
            SnapKind::Midpoint => self.midpoints = on,
            SnapKind::Centre => self.centres = on,
            SnapKind::Edge => self.edges = on,
        }
    }
}

/// La geometría de un elemento.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub parts: &'a [Vec<[f64; 2]>],
    pub polygon: bool,
}

/// El punto al que se ajusta el cursor y a qué clase pertenece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub point: [f64; 2],
    pub kind: SnapKind,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// El punto de un segmento más cercano a `m`.
fn closest_on(a: [f64; 2], b: [f64; 2], m: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return a;
    }
    let t = (((m[0] - a[0]) * dx + (m[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    [a[0] + t * dx, a[1] + t * dy]
}

/// La intersección de dos segmentos, si se cruzan en un punto (no paralelos ni colineales).
pub fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den == 0.0 {
        return None;
    }
    let (qp0, qp1) = (c[0] - a[0], c[1] - a[1]);
    let t = (qp0 * s[1] - qp1 * s[0]) / den;
    let u = (qp0 * r[1] - qp1 * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some([a[0] + t * r[0], a[1] + t * r[1]])
}

/// El centroide de un anillo (por área); un anillo sin área da el promedio de sus vértices.
fn ring_centroid(ring: &[[f64; 2]]) -> Option<[f64; 2]> {
    let n = ring.len();
    if n == 0 {
        return None;
    }
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let cross = p[0] * q[1] - q[0] * p[1];
        a += cross;
        cx += (p[0] + q[0]) * cross;
        cy += (p[1] + q[1]) * cross;
    }
    if a.abs() < 1e-12 {
        let s = ring.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        return Some([s[0] / n as f64, s[1] / n as f64]);
    }
    Some([cx / (3.0 * a), cy / (3.0 * a)])
}

/// El punto de media longitud de una línea.
fn line_centre(line: &[[f64; 2]]) -> Option<[f64; 2]> {
    let total: f64 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
    if total == 0.0 {
        return line.first().copied();
    }
    let mut left = total / 2.0;
    for w in line.windows(2) {
        let l = dist(w[0], w[1]);
        if left <= l {
            let t = left / l;
            return Some([w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]);
        }
        left -= l;
    }
    line.last().copied()
}

/// Ofrece un punto candidato: se queda si está a tiro y es el más cercano (o empata y es de una
/// clase preferida).
fn offer(best: &mut Option<(f64, u8, Hit)>, m: [f64; 2], tol: f64, p: [f64; 2], kind: SnapKind) {
    let d = dist(p, m);
    if d <= tol && best.is_none_or(|(bd, br, _)| d < bd - 1e-12 || (d <= bd + 1e-12 && kind.rank() < br)) {
        *best = Some((d, kind.rank(), Hit { point: p, kind }));
    }
}

/// El punto al que se ajusta `m`, a menos de `tol`.
pub fn snap<'a>(sources: impl IntoIterator<Item = Source<'a>>, m: [f64; 2], tol: f64, modes: Modes) -> Option<Hit> {
    if !modes.any() {
        return None;
    }
    let mut best: Option<(f64, u8, Hit)> = None;
    // los segmentos que pasan a tiro, para las intersecciones y los bordes
    let mut near: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for s in sources {
        for (pi, part) in s.parts.iter().enumerate() {
            let _ = pi;
            let n = part.len();
            if modes.vertices {
                for q in part {
                    offer(&mut best, m, tol, *q, SnapKind::Vertex);
                }
            }
            if modes.endpoints && !s.polygon && n >= 2 {
                offer(&mut best, m, tol, part[0], SnapKind::Endpoint);
                offer(&mut best, m, tol, part[n - 1], SnapKind::Endpoint);
            }
            for w in part.windows(2) {
                if modes.midpoints {
                    offer(&mut best, m, tol, [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0], SnapKind::Midpoint);
                }
                if (modes.edges || modes.intersections) && dist(closest_on(w[0], w[1], m), m) <= tol * 1.5 {
                    near.push((w[0], w[1]));
                }
            }
            if modes.centres {
                let c = if s.polygon && pi == 0 { ring_centroid(part) } else if s.polygon { None } else { line_centre(part) };
                if let Some(c) = c {
                    offer(&mut best, m, tol, c, SnapKind::Centre);
                }
            }
        }
    }
    if modes.intersections {
        for i in 0..near.len() {
            for j in i + 1..near.len() {
                let ((a, b), (c, d)) = (near[i], near[j]);
                // segmentos que comparten un extremo no se cruzan: ahí ya hay un vértice
                if a == c || a == d || b == c || b == d {
                    continue;
                }
                if let Some(p) = intersect(a, b, c, d) {
                    offer(&mut best, m, tol, p, SnapKind::Intersection);
                }
            }
        }
    }
    if best.is_none() && modes.edges {
        for (a, b) in near {
            offer(&mut best, m, tol, closest_on(a, b, m), SnapKind::Edge);
        }
    }
    best.map(|b| b.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(p: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
        vec![p.to_vec()]
    }

    fn all() -> Modes {
        Modes { vertices: true, endpoints: true, intersections: true, midpoints: true, centres: true, edges: true }
    }

    fn only(k: SnapKind) -> Modes {
        let mut m = Modes { vertices: false, endpoints: false, intersections: false, midpoints: false, centres: false, edges: false };
        m.set(k, true);
        m
    }

    #[test]
    fn snaps_to_the_nearest_vertex_within_tolerance_only() {
        let l = line(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        let src = [Source { parts: &l, polygon: false }];
        let h = snap(src, [9.7, 0.2], 1.0, only(SnapKind::Vertex));
        assert_eq!(h, Some(Hit { point: [10.0, 0.0], kind: SnapKind::Vertex }));
        assert_eq!(snap(src, [5.0, 5.0], 1.0, only(SnapKind::Vertex)), None);
        assert_eq!(snap(src, [9.7, 0.2], 1.0, Modes { vertices: false, ..only(SnapKind::Vertex) }), None);
    }

    #[test]
    fn endpoints_are_only_the_ends_of_lines_not_of_polygon_rings() {
        let l = line(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        let ring = vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 0.0]]];
        let h = snap([Source { parts: &l, polygon: false }], [10.2, 10.1], 1.0, only(SnapKind::Endpoint));
        assert_eq!(h.map(|h| (h.point, h.kind)), Some(([10.0, 10.0], SnapKind::Endpoint)));
        assert_eq!(snap([Source { parts: &ring, polygon: true }], [0.1, 0.1], 1.0, only(SnapKind::Endpoint)), None);
    }

    #[test]
    fn crossing_segments_give_an_intersection_where_there_is_no_vertex() {
        let a = line(&[[0.0, 0.0], [10.0, 10.0]]);
        let b = line(&[[0.0, 10.0], [10.0, 0.0]]);
        let src = [Source { parts: &a, polygon: false }, Source { parts: &b, polygon: false }];
        let h = snap(src, [5.3, 4.8], 1.0, only(SnapKind::Intersection));
        assert_eq!(h.map(|h| h.kind), Some(SnapKind::Intersection));
        let p = h.map_or([0.0; 2], |h| h.point);
        assert!((p[0] - 5.0).abs() < 1e-9 && (p[1] - 5.0).abs() < 1e-9, "{p:?}");
        // segmentos que no llegan a cruzarse no dan intersección
        let c = line(&[[0.0, 0.0], [4.0, 4.0]]);
        let d = line(&[[0.0, 10.0], [10.0, 0.0]]);
        let src2 = [Source { parts: &c, polygon: false }, Source { parts: &d, polygon: false }];
        assert_eq!(snap(src2, [5.0, 5.0], 1.0, only(SnapKind::Intersection)), None);
        // una intersección de un polígono consigo mismo (un lazo) también se encuentra
        let bow = vec![vec![[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0], [0.0, 0.0]]];
        let h2 = snap([Source { parts: &bow, polygon: true }], [5.1, 5.0], 1.0, only(SnapKind::Intersection));
        assert_eq!(h2.map(|h| h.kind), Some(SnapKind::Intersection));
    }

    #[test]
    fn midpoints_and_centres() {
        let l = line(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        let src = [Source { parts: &l, polygon: false }];
        assert_eq!(snap(src, [5.2, 0.1], 1.0, only(SnapKind::Midpoint)).map(|h| h.point), Some([5.0, 0.0]));
        // media longitud de una línea de 20: a 10 de su inicio, en el vértice
        assert_eq!(snap(src, [9.9, 0.2], 1.0, only(SnapKind::Centre)).map(|h| h.point), Some([10.0, 0.0]));
        let sq = vec![vec![[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0], [0.0, 0.0]]];
        assert_eq!(snap([Source { parts: &sq, polygon: true }], [4.3, 2.2], 1.0, only(SnapKind::Centre)).map(|h| h.point), Some([4.0, 2.0]));
    }

    #[test]
    fn an_edge_only_counts_when_no_point_is_in_reach_and_ties_prefer_precision() {
        let l = line(&[[0.0, 0.0], [10.0, 0.0]]);
        let src = [Source { parts: &l, polygon: false }];
        let h = snap(src, [3.0, 0.4], 1.0, all());
        assert_eq!(h, Some(Hit { point: [3.0, 0.0], kind: SnapKind::Edge }));
        // con un vértice a tiro, el vértice manda aunque el borde esté más cerca
        let h2 = snap(src, [0.6, 0.0], 1.0, all());
        assert_eq!(h2.map(|h| h.kind), Some(SnapKind::Vertex));
        // a igual distancia, un vértice que es además extremo se da como vértice
        let h3 = snap(src, [0.0, 0.5], 1.0, all());
        assert_eq!(h3.map(|h| h.kind), Some(SnapKind::Vertex));
        assert_eq!(snap(src, [0.0, 0.5], 1.0, Modes { vertices: false, endpoints: false, intersections: false, midpoints: false, centres: false, edges: false }), None);
    }
}

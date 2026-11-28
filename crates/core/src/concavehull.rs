//! Casco cóncavo de un conjunto de puntos: el contorno de la triangulación de Delaunay una vez
//! quitados, desde fuera, los triángulos de borde cuyo lado más largo supera un umbral. El umbral se
//! da como una razón entre 0 y 1 de la diferencia entre el lado más largo y el más corto de la
//! triangulación: con 1 no se quita nada (es el casco convexo) y con 0 se quitan todos los
//! triángulos que se pueden, hasta dejar un contorno que sigue los puntos de cerca.
//!
//! Un triángulo de borde solo se quita si el contorno sigue siendo un solo anillo sin tocarse: no se
//! abren huecos ni se pellizca el casco por un vértice. Por eso el resultado son anillos exteriores
//! sin huecos, y puede haber más de uno cuando la triangulación tiene piezas sueltas.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use delaunator::{EMPTY, Point, triangulate};

use crate::{Error, Result};

/// Un triángulo de borde en la cola, el de lado más largo primero.
struct Border {
    len: f64,
    tri: usize,
}

impl PartialEq for Border {
    fn eq(&self, o: &Self) -> bool {
        self.len == o.len && self.tri == o.tri
    }
}
impl Eq for Border {}
impl PartialOrd for Border {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Border {
    fn cmp(&self, o: &Self) -> Ordering {
        self.len.total_cmp(&o.len).then(o.tri.cmp(&self.tri))
    }
}

/// Los anillos exteriores (cerrados, con el primer vértice repetido al final) del casco cóncavo de
/// `pts` para una razón de longitud `ratio` entre 0 y 1.
pub fn concave_hull(pts: &[[f64; 2]], ratio: f64) -> Result<Vec<Vec<[f64; 2]>>> {
    if !(0.0..=1.0).contains(&ratio) {
        return Err(Error::Param("la razón del casco cóncavo debe estar entre 0 y 1".into()));
    }
    let points: Vec<Point> = pts.iter().map(|p| Point { x: p[0], y: p[1] }).collect();
    let tri = triangulate(&points);
    let nt = tri.triangles.len() / 3;
    if nt == 0 {
        return Err(Error::Param("hacen falta al menos tres puntos que no estén en línea".into()));
    }
    let dist = |a: usize, b: usize| (pts[a][0] - pts[b][0]).hypot(pts[a][1] - pts[b][1]);
    // lado más largo de cada triángulo y extremos de todos los lados
    let mut longest = vec![0.0f64; nt];
    let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
    for t in 0..nt {
        for k in 0..3 {
            let l = dist(tri.triangles[3 * t + k], tri.triangles[3 * t + (k + 1) % 3]);
            longest[t] = longest[t].max(l);
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    let threshold = lo + ratio * (hi - lo);
    let mut removed = vec![false; nt];
    // aristas de borde que tiene cada vértice
    let mut border_at = vec![0u32; pts.len()];
    // una arista de la media arista `e` es de borde si no tiene opuesta o su triángulo ya se quitó
    let is_border = |e: usize, removed: &[bool]| {
        let o = tri.halfedges[e];
        o == EMPTY || removed[o / 3]
    };
    // triángulos vivos que tiene cada vértice: el casco contiene todos los puntos, así que no se quita
    // un triángulo que deje a uno de ellos sin ninguno
    let mut live = vec![0u32; pts.len()];
    for &v in &tri.triangles {
        live[v] += 1;
    }
    let mut heap = BinaryHeap::new();
    for t in 0..nt {
        let mut any = false;
        for k in 0..3 {
            let e = 3 * t + k;
            if tri.halfedges[e] == EMPTY {
                any = true;
                border_at[tri.triangles[e]] += 1;
                border_at[tri.triangles[3 * t + (k + 1) % 3]] += 1;
            }
        }
        if any {
            heap.push(Border { len: longest[t], tri: t });
        }
    }
    while let Some(Border { len, tri: t }) = heap.pop() {
        if len <= threshold {
            break;
        }
        if removed[t] {
            continue;
        }
        let edges: Vec<usize> = (0..3).filter(|k| is_border(3 * t + k, &removed)).collect();
        let removable = match edges.len() {
            // un triángulo suelto es una pieza entera: se queda
            3 | 0 => false,
            // quitarlo deja el vértice del lado opuesto en el borde: no puede estarlo ya, o el casco
            // se pellizcaría por él
            1 => {
                let opposite = tri.triangles[3 * t + (edges[0] + 2) % 3];
                border_at[opposite] == 0
            }
            // dos lados de borde: el vértice que los une queda fuera, y solo puede quedar si tiene más
            // triángulos
            _ => {
                let shared = (0..3).find(|k| !edges.contains(k)).unwrap_or(0);
                live[tri.triangles[3 * t + (shared + 2) % 3]] > 1
            }
        };
        if !removable {
            continue;
        }
        removed[t] = true;
        for k in 0..3 {
            live[tri.triangles[3 * t + k]] -= 1;
        }
        for k in 0..3 {
            let e = 3 * t + k;
            let (a, b) = (tri.triangles[e], tri.triangles[3 * t + (k + 1) % 3]);
            if edges.contains(&k) {
                border_at[a] -= 1;
                border_at[b] -= 1;
            } else {
                // el vecino queda expuesto
                border_at[a] += 1;
                border_at[b] += 1;
                let n = tri.halfedges[e] / 3;
                heap.push(Border { len: longest[n], tri: n });
            }
        }
    }
    // el contorno: las aristas de borde de los triángulos que quedan, en el sentido del triángulo
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for t in (0..nt).filter(|t| !removed[*t]) {
        for k in 0..3 {
            if is_border(3 * t + k, &removed) {
                next.entry(tri.triangles[3 * t + k]).or_default().push(tri.triangles[3 * t + (k + 1) % 3]);
            }
        }
    }
    let mut rings = Vec::new();
    let starts: Vec<usize> = {
        let mut s: Vec<usize> = next.keys().copied().collect();
        s.sort_unstable();
        s
    };
    for start in starts {
        while let Some(first) = next.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![pts[start], pts[first]];
            let mut at = first;
            while at != start {
                let Some(to) = next.get_mut(&at).and_then(Vec::pop) else { break };
                ring.push(pts[to]);
                at = to;
            }
            if at == start && ring.len() >= 4 {
                rings.push(ring);
            }
        }
    }
    Ok(rings)
}

/// El casco cóncavo de los vértices de una capa, como capa de polígonos: uno en total o, con `by`
/// (un campo), uno por cada valor distinto de ese campo. Cada polígono lleva el valor del campo, el
/// área y el número de vértices usados; un grupo con menos de tres vértices distintos, o todos en
/// línea, se deja fuera.
pub fn hull_layer(
    d: &crate::view::VectorData,
    ratio: f64,
    by: Option<&str>,
) -> Result<crate::view::VectorData> {
    use crate::fieldtype::FieldType;
    use crate::view::{Feature, VectorData};
    let col = match by {
        Some(name) => Some(
            d.fields
                .iter()
                .position(|f| f.eq_ignore_ascii_case(name))
                .ok_or_else(|| Error::Param(format!("la capa no tiene el campo «{name}»")))?,
        ),
        None => None,
    };
    // los vértices de cada grupo, en el orden en que aparece cada valor
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<[f64; 2]>> = HashMap::new();
    for (i, f) in d.features.iter().enumerate() {
        let key = col.map_or(String::new(), |c| d.text.get(i).and_then(|r| r.get(c)).cloned().unwrap_or_default());
        let g = groups.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            Vec::new()
        });
        g.extend(f.parts.iter().flatten().copied());
    }
    let mut out = VectorData { polygons: true, fields: Vec::new(), ..VectorData::default() };
    if let Some(name) = by {
        out.fields.push(name.to_string());
    }
    out.fields.extend(["area".to_string(), "points".to_string()]);
    let mut types = Vec::new();
    if let Some(c) = col {
        types.push(d.field_type(c));
    }
    types.extend([FieldType::Real, FieldType::Integer]);
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for key in order {
        let mut pts = groups.remove(&key).unwrap_or_default();
        pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        pts.dedup();
        let Ok(rings) = (if pts.len() >= 3 { concave_hull(&pts, ratio) } else { Err(Error::Param(String::new())) }) else {
            continue;
        };
        if rings.is_empty() {
            continue;
        }
        let area: f64 = rings.iter().map(|r| ring_area(r).abs()).sum();
        for p in rings.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        let mut text = Vec::new();
        let mut num = Vec::new();
        if by.is_some() {
            text.push(key.clone());
            num.push(key.trim().parse::<f64>().unwrap_or(f64::NAN));
        }
        text.extend([format!("{area}"), pts.len().to_string()]);
        num.extend([area, pts.len() as f64]);
        out.features.push(Feature { parts: rings });
        out.text.push(text);
        out.num.push(num);
    }
    if out.features.is_empty() {
        return Err(Error::Param("ningún grupo tiene tres o más vértices que no estén en línea".into()));
    }
    out.types = types;
    out.bounds = b;
    Ok(out)
}

/// El área de un anillo cerrado, con signo (positiva en sentido antihorario).
pub fn ring_area(r: &[[f64; 2]]) -> f64 {
    r.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un cuadrado de 10 x 10 con una muesca profunda en el centro del lado de abajo, con puntos cada
    /// metro en el borde y dentro.
    fn notched() -> Vec<[f64; 2]> {
        let mut p = Vec::new();
        for x in 0..=10 {
            for y in 0..=10 {
                // la muesca: sin puntos en el rectángulo 3..7 x 0..6
                if (4..=6).contains(&x) && y <= 5 {
                    continue;
                }
                p.push([f64::from(x), f64::from(y)]);
            }
        }
        p
    }

    #[test]
    fn a_ratio_of_one_is_the_convex_hull_and_zero_follows_the_notch() -> Result<()> {
        let p = notched();
        let convex = concave_hull(&p, 1.0)?;
        assert_eq!(convex.len(), 1);
        assert!((ring_area(&convex[0]).abs() - 100.0).abs() < 1e-9);
        // todos los puntos quedan dentro del casco o sobre su borde (la red es regular, y un punto
        // sobre un lado cuenta como dentro)
        let outside = |rings: &[Vec<[f64; 2]>]| {
            let ring = &rings[0];
            let inside = |q: [f64; 2]| {
                let mut c = false;
                for w in ring.windows(2) {
                    if (w[0][1] > q[1]) != (w[1][1] > q[1])
                        && q[0] < (w[1][0] - w[0][0]) * (q[1] - w[0][1]) / (w[1][1] - w[0][1]) + w[0][0]
                    {
                        c = !c;
                    }
                }
                c
            };
            let on_edge = |q: [f64; 2]| {
                ring.windows(2).any(|w| {
                    let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                    let l2 = dx * dx + dy * dy;
                    let t = (((q[0] - w[0][0]) * dx + (q[1] - w[0][1]) * dy) / l2).clamp(0.0, 1.0);
                    (w[0][0] + t * dx - q[0]).hypot(w[0][1] + t * dy - q[1]) < 1e-9
                })
            };
            p.iter().filter(|q| !inside(**q) && !on_edge(**q)).count()
        };
        // con 0,3 el casco sigue la muesca (de 3 x 5 = 15 de área, más sus bordes) y deja fuera casi toda
        let tight = concave_hull(&p, 0.3)?;
        let area: f64 = tight.iter().map(|r| ring_area(r).abs()).sum();
        assert!(area < 90.0 && area > 70.0, "{area}");
        assert_eq!(outside(&tight), 0);
        // con razón 0 el umbral queda por debajo de cualquier lado: se quita todo lo que se puede, y
        // aun así el casco contiene todos los puntos
        let none = concave_hull(&p, 0.0)?;
        assert!(none.iter().map(|r| ring_area(r).abs()).sum::<f64>() > 0.0);
        assert_eq!(outside(&none), 0);
        Ok(())
    }

    #[test]
    fn a_layer_gives_one_hull_per_group_with_its_area() -> Result<()> {
        use crate::view::{Feature, VectorData};
        let mut d = VectorData { points: true, fields: vec!["rodal".into()], ..VectorData::default() };
        for (g, x0) in [("a", 0.0), ("b", 100.0)] {
            for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0), (2.0, 1.5)] {
                d.features.push(Feature { parts: vec![vec![[x0 + x, y]]] });
                d.text.push(vec![g.into()]);
                d.num.push(vec![f64::NAN]);
            }
        }
        let h = hull_layer(&d, 1.0, Some("rodal"))?;
        assert_eq!(h.features.len(), 2);
        assert_eq!(h.fields, vec!["rodal", "area", "points"]);
        assert_eq!(h.text[0], vec!["a", "12", "5"]);
        assert_eq!(h.text[1][0], "b");
        let todo = hull_layer(&d, 1.0, None)?;
        assert_eq!(todo.features.len(), 1);
        assert!(hull_layer(&d, 1.0, Some("no")).is_err());
        Ok(())
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(concave_hull(&[[0.0, 0.0], [1.0, 1.0]], 0.5).is_err());
        assert!(concave_hull(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], 2.0).is_err());
        // tres puntos en línea no tienen triangulación
        assert!(concave_hull(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]], 0.5).is_err());
    }
}


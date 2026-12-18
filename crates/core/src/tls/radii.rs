//! Radio de cada nodo del esqueleto: se mide donde hay puntos, se alisa para que no engorde hacia
//! la punta y se deduce donde no hay medida.

use rayon::prelude::*;

use crate::geom3::frame;
use crate::knn::KdTree;
use crate::pointgraph::NONE;
use crate::tls::section::{Grade, SectionParams, fit_section, project};
use crate::tls::skeleton::{Skeleton, children};
use crate::tls::taper::{TaperPoint, fit_taper};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadiusSource {
    /// Ajuste de una sección con puntos.
    Measured,
    /// Medida corregida por la regresión monótona del eje.
    Smoothed,
    /// Curva de perfil del tronco.
    Taper,
    /// Modelo de tuberías.
    Inferred,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeRadius {
    pub r: f32,
    pub source: RadiusSource,
    pub grade: Option<Grade>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RadiusParams {
    /// Semigrosor (m) de la rebanada que se proyecta en cada nodo.
    pub window: f64,
    /// Menor radio (m) que se acepta como medida: los programas de este tipo engordan las ramas
    /// finas (Demol et al., 2022).
    pub r_min_fit: f64,
    /// Radio (m) de la punta de una rama.
    pub r_tip: f64,
    pub min_points: usize,
}

impl Default for RadiusParams {
    fn default() -> Self {
        Self {
            window: 0.10,
            r_min_fit: 0.025,
            r_tip: 0.003,
            min_points: 30,
        }
    }
}

/// Distancia a la que se miran los nodos vecinos para dar dirección al eje.
const REACH: f64 = 0.20;
/// Altura sobre la base (m) por debajo de la cual la base se ensancha de verdad y no se alisa.
const FLARE: f64 = 1.3;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dist(a, [0.0; 3]).max(1e-12);
    [a[0] / n, a[1] / n, a[2] / n]
}

fn weight(g: Grade) -> f64 {
    match g {
        Grade::Good => 1.0,
        Grade::Fair => 0.4,
        Grade::Poor => 0.0,
    }
}

/// Regresión monótona decreciente ponderada por fusión de bloques vecinos (Barlow et al., 1972).
fn pava_decreasing(y: &[f64], w: &[f64]) -> Vec<f64> {
    // bloques de (suma ponderada, peso, cuántos valores)
    let mut blocks: Vec<(f64, f64, usize)> = Vec::new();
    for (&v, &wt) in y.iter().zip(w) {
        blocks.push((v * wt, wt, 1));
        while blocks.len() >= 2 {
            let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
            if a.0 / a.1 >= b.0 / b.1 {
                break;
            }
            blocks.truncate(blocks.len() - 2);
            blocks.push((a.0 + b.0, a.1 + b.1, a.2 + b.2));
        }
    }
    blocks
        .iter()
        .flat_map(|&(s, wt, n)| std::iter::repeat_n(s / wt, n))
        .collect()
}

/// Largo total (m) de madera que cuelga de cada nodo, no solo el camino más largo: el modelo de
/// tuberías relaciona la sección con todo lo que sostiene.
fn supported_length(sk: &Skeleton) -> Vec<f64> {
    let mut up = vec![0.0f64; sk.nodes.len()];
    for i in (1..sk.nodes.len()).rev() {
        let par = sk.nodes[i].parent as usize;
        up[par] += up[i] + dist(sk.nodes[i].p, sk.nodes[par].p);
    }
    up
}

/// Radios de todos los nodos. `height` es la cota z de la cima. Si ningún nodo tiene una medida
/// válida, todos salen con radio cero: no se inventa un volumen.
pub fn radii(
    sk: &Skeleton,
    wood: &[[f32; 3]],
    tree: &KdTree,
    height: f64,
    p: &RadiusParams,
) -> Vec<NodeRadius> {
    let n = sk.nodes.len();
    let kids = children(&sk.nodes);
    let up = supported_length(sk);
    let base_z = sk.nodes[0].p[2];
    let section_params = SectionParams {
        min_points: p.min_points,
        r_min: p.r_min_fit,
        ..SectionParams::default()
    };

    // dirección local: nodos a ±20 cm por el propio eje
    let direction = |i: usize| {
        let axis = sk.nodes[i].axis;
        let mut back = i;
        while sk.nodes[back].parent != NONE && dist(sk.nodes[back].p, sk.nodes[i].p) < REACH {
            back = sk.nodes[back].parent as usize;
        }
        let mut fwd = i;
        while let Some(&c) = kids[fwd]
            .iter()
            .find(|&&c| sk.nodes[c as usize].axis == axis)
        {
            fwd = c as usize;
            if dist(sk.nodes[fwd].p, sk.nodes[i].p) >= REACH {
                break;
            }
        }
        unit(sub(sk.nodes[fwd].p, sk.nodes[back].p))
    };

    let mut measured: Vec<Option<(f64, Grade)>> = vec![None; n];
    // los ejes se miden por orden: dentro de un orden son independientes y van en paralelo, cada
    // uno de abajo arriba porque el radio esperado sale del nodo anterior
    let mut axis_nodes: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for (i, nd) in sk.nodes.iter().enumerate() {
        axis_nodes.entry(nd.axis).or_default().push(i);
    }
    let mut levels: std::collections::BTreeMap<u8, Vec<u32>> = Default::default();
    for (&axis, nodes) in &axis_nodes {
        levels.entry(sk.nodes[nodes[0]].order).or_default().push(axis);
    }
    // nodos del tronco medidos y su dirección, para quitar su corteza al medir las ramas
    let mut trunk_nodes: Vec<(usize, f64, [f64; 3])> = Vec::new();
    for (level, axes_here) in &levels {
        let results: Vec<Vec<(usize, f64, Grade)>> = axes_here
            .par_iter()
            .map(|axis| {
                let mut out = Vec::new();
                let mut last: Option<f64> = None;
                let mut misses = 0usize;
                for &i in &axis_nodes[axis] {
                    let node = &sk.nodes[i];
                    if node.bridged {
                        continue;
                    }
                    let parent_r = (node.parent != NONE)
                        .then(|| measured[node.parent as usize].map(|m| m.0))
                        .flatten();
                    let expect = last;
                    // una rama arranca a lo sumo con el radio de su padre: sin radio esperado, ese es el tope
                    let cap = if expect.is_none() && node.axis != 1 {
                        parent_r.map(|r| 0.9 * r)
                    } else {
                        None
                    };
                    let dir = direction(i);
                    let search = expect.or(cap).map_or(1.0, |e| e * 1.6 + p.window + 0.05);
                    let mut hits = Vec::new();
                    tree.within(
                        [node.p[0] as f32, node.p[1] as f32, node.p[2] as f32],
                        search as f32,
                        &mut hits,
                    );
                    let mut near: Vec<[f32; 3]> = hits.iter().map(|h| wood[h.1 as usize]).collect();
                    if node.axis != 1 {
                        // junto al tronco, su corteza llena la rebanada de la rama: se quitan los
                        // puntos que caen dentro del cilindro del tronco más cercano
                        let closest = trunk_nodes.iter().min_by(|a, b| {
                            dist(sk.nodes[a.0].p, node.p).total_cmp(&dist(sk.nodes[b.0].p, node.p))
                        });
                        if let Some(&(q, rq, axis_q)) = closest
                            && dist(sk.nodes[q].p, node.p) < 4.0 * rq + 0.2
                        {
                            {
                                let c = sk.nodes[q].p;
                                near.retain(|pt| {
                                    let d = sub([f64::from(pt[0]), f64::from(pt[1]), f64::from(pt[2])], c);
                                    let along = d[0] * axis_q[0] + d[1] * axis_q[1] + d[2] * axis_q[2];
                                    let off = [
                                        d[0] - along * axis_q[0],
                                        d[1] - along * axis_q[1],
                                        d[2] - along * axis_q[2],
                                    ];
                                    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() > 1.15 * rq
                                });
                            }
                        }
                    }
                    let f = frame(node.p, dir);
                    let flat = project(&near, &f, p.window);
                    let params = SectionParams {
                        r_max: cap.unwrap_or(section_params.r_max),
                        ..section_params.clone()
                    };
                    let Some(fit) = fit_section(&flat, expect, &params) else {
                        misses += 1;
                        if misses >= 5 {
                            last = None;
                        }
                        continue;
                    };
                    misses = 0;
                    // en una rama solo vale un círculo bueno: con arcos a medias se ajustan hojas y
                    // ramillas vecinas
                    let weak = if node.axis == 1 { fit.grade == Grade::Poor } else { fit.grade != Grade::Good };
                    if weak || fit.r < p.r_min_fit {
                        continue;
                    }
                    out.push((i, fit.r, fit.grade));
                    // un círculo a medias fijaría un radio esperado equivocado y cerraría la búsqueda
                    if fit.grade == Grade::Good {
                        last = Some(fit.r);
                    }
                }
                // la base de un tronco nunca es más delgada que lo que tiene encima: un círculo a
                // medias en el arranque, antes del primer bueno, es un arco suelto
                if let Some(k) = out.iter().position(|o| o.2 == Grade::Good) {
                    let good = out[k].1;
                    let mut j = 0;
                    out.retain(|o| {
                        j += 1;
                        j > k || o.1 >= 0.85 * good
                    });
                }
                out
            })
            .collect();
        for (i, r, g) in results.into_iter().flatten() {
            measured[i] = Some((r, g));
        }
        if *level == 1 {
            trunk_nodes = axis_nodes
                .get(&1)
                .into_iter()
                .flatten()
                .filter_map(|&q| measured[q].map(|m| (q, m.0, direction(q))))
                .collect();
        }
    }
    if measured.iter().all(Option::is_none) {
        return vec![
            NodeRadius {
                r: 0.0,
                source: RadiusSource::Inferred,
                grade: None
            };
            n
        ];
    }

    let mut out: Vec<NodeRadius> = (0..n)
        .map(|i| match measured[i] {
            Some((r, g)) => NodeRadius {
                r: r as f32,
                source: RadiusSource::Measured,
                grade: Some(g),
            },
            None => NodeRadius {
                r: 0.0,
                source: RadiusSource::Inferred,
                grade: None,
            },
        })
        .collect();

    // cada eje se alisa por separado: por encima de 1,3 m el radio solo puede bajar
    let mut axes: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for (i, nd) in sk.nodes.iter().enumerate() {
        axes.entry(nd.axis).or_default().push(i);
    }
    for (&axis, nodes) in &axes {
        let ids: Vec<usize> = nodes
            .iter()
            .copied()
            .filter(|&i| measured[i].is_some() && (axis != 1 || sk.nodes[i].p[2] - base_z >= FLARE))
            .collect();
        if ids.len() < 2 {
            continue;
        }
        let y: Vec<f64> = ids
            .iter()
            .filter_map(|&i| measured[i].map(|m| m.0))
            .collect();
        let w: Vec<f64> = ids
            .iter()
            .filter_map(|&i| measured[i].map(|m| weight(m.1)))
            .collect();
        for ((&i, s), (&orig, g)) in ids
            .iter()
            .zip(pava_decreasing(&y, &w))
            .zip(y.iter().zip(ids.iter().map(|&i| measured[i].map(|m| m.1))))
        {
            // una medida Good a menos del 10 % de la curva alisada se respeta tal cual
            if g == Some(Grade::Good) && (s - orig).abs() / orig < 0.10 {
                continue;
            }
            out[i] = NodeRadius {
                r: s as f32,
                source: RadiusSource::Smoothed,
                grade: g,
            };
        }
    }

    // el tronco no medido sigue la curva de perfil ajustada a sus medidas
    let trunk_pts: Vec<TaperPoint> = axes
        .get(&1)
        .into_iter()
        .flatten()
        .filter_map(|&i| {
            measured[i].map(|(r, g)| TaperPoint {
                h: sk.nodes[i].p[2] - base_z,
                d: 2.0 * r,
                weight: weight(g),
            })
        })
        .collect();
    let taper = fit_taper(&trunk_pts, height - base_z);
    if let Some(t) = &taper {
        for &i in axes.get(&1).into_iter().flatten() {
            if measured[i].is_none() {
                out[i] = NodeRadius {
                    r: (t.d(sk.nodes[i].p[2] - base_z) / 2.0) as f32,
                    source: RadiusSource::Taper,
                    grade: None,
                };
            }
        }
    }

    // modelo de tuberías (Chiba, 1990): el área es proporcional a lo que el nodo sostiene
    let reliable = |o: &NodeRadius| {
        matches!(
            o.source,
            RadiusSource::Measured | RadiusSource::Smoothed | RadiusSource::Taper
        )
    };
    let r_tip = p.r_tip;
    for i in 0..n {
        if reliable(&out[i]) {
            continue;
        }
        // el vecino fiable más cercano del propio eje, por debajo o por encima, manda sobre un
        // ancestro de otro eje: un brote cuyo primer nodo no se midió no es más fino que los que
        // se midieron justo después
        let own = &axis_nodes[&sk.nodes[i].axis];
        let at = own.partition_point(|&j| j < i);
        let same_axis = (1..own.len())
            .flat_map(|d| [at.checked_sub(d), Some(at + d)])
            .flatten()
            .filter_map(|k| own.get(k).copied())
            .find(|&j| j != i && reliable(&out[j]));
        let mut anchor = same_axis;
        let mut q = sk.nodes[i].parent;
        while anchor.is_none() && q != NONE {
            if reliable(&out[q as usize]) {
                anchor = Some(q as usize);
                break;
            }
            q = sk.nodes[q as usize].parent;
        }
        let anchor = anchor
            .or_else(|| (0..n).find(|&j| reliable(&out[j]) && up[j] > 0.0 && is_below(sk, i, j)));
        if let Some(a) = anchor {
            let (r0, l0) = (f64::from(out[a].r), up[a].max(1e-6));
            let mut r = r_tip + (r0 - r_tip) * (up[i] / l0).clamp(0.0, 1.0).sqrt();
            // una rama sin una sola medida propia es más fina que el umbral de medida: si fuera
            // más gruesa, la sección habría salido
            if sk.nodes[i].axis != 1 && sk.nodes[a].axis != sk.nodes[i].axis {
                r = r.min(p.r_min_fit);
            }
            out[i] = NodeRadius {
                r: r as f32,
                source: RadiusSource::Inferred,
                grade: None,
            };
        }
    }

    // ningún hijo es más grueso que su padre y ninguno baja del radio de la punta
    for i in 1..n {
        let par = sk.nodes[i].parent as usize;
        // una medida no se recorta por un padre que solo es una deducción: la medida es más fiable
        if out[i].r > out[par].r && (!reliable(&out[i]) || reliable(&out[par])) {
            out[i].r = out[par].r;
        }
    }
    for o in &mut out {
        o.r = o.r.max(r_tip as f32);
    }
    out
}

/// `j` cuelga de `i` por la cadena de padres.
fn is_below(sk: &Skeleton, i: usize, j: usize) -> bool {
    let mut q = sk.nodes[j].parent;
    while q != NONE {
        if q as usize == i {
            return true;
        }
        q = sk.nodes[q as usize].parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_monotone_regression_pools_violations() {
        let y = [5.0, 3.0, 4.0, 1.0];
        let r = pava_decreasing(&y, &[1.0; 4]);
        assert_eq!(r, vec![5.0, 3.5, 3.5, 1.0]);
    }

    #[test]
    fn weights_pull_the_pooled_block() {
        let r = pava_decreasing(&[3.0, 4.0], &[1.0, 3.0]);
        assert!((r[0] - 3.75).abs() < 1e-12 && r[0] == r[1]);
    }
}

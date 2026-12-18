//! Reparto de los puntos de una nube entre los árboles sembrados.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::geom3::frame;
use crate::knn::KdTree;
use crate::pointgraph::{Graph, NONE, Source, shortest};
use crate::tls::section::{Grade, SectionParams, fit_section, project};
use crate::tls::seeds::Seed;

#[derive(Clone, Debug, PartialEq)]
pub struct SplitParams {
    pub wood_wood: f32,
    pub wood_leaf: f32,
    pub leaf_leaf: f32,
    /// Pasar de hoja a madera significaría entrar en la rama de otro árbol a través de las hojas.
    pub leaf_wood: f32,
    /// Coste máximo con el que un punto sigue siendo de un árbol.
    pub reach: f32,
}

impl Default for SplitParams {
    fn default() -> Self {
        Self {
            wood_wood: 1.0,
            wood_leaf: 5.0,
            leaf_leaf: 20.0,
            leaf_wood: 1000.0,
            reach: 60.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// Árbol de cada punto; 0 si no tiene.
    pub tree: Vec<u32>,
    /// Pares de semillas unidas: `(conservada, absorbida)`.
    pub merged: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeInfo {
    /// Proporción de las celdas del árbol que son de borde.
    pub share: f32,
    /// El árbol se corta por el borde de la escena.
    pub on_edge: bool,
}

/// Distancia (m) entre maderas de dos árboles para plantearse reunirlos.
const NEAR_WOOD: f32 = 0.10;
/// Niveles (m) y semigrosor con que se examina la unión.
const LEVEL: f32 = 0.10;
const MIN_LEVELS: usize = 3;
/// Grados que cada árbol debe aportar a la circunferencia y que el otro no cubre.
const OWN_ARC: usize = 6;
/// Proporción de celdas de borde desde la que un árbol se avisa como `BORDE`.
const EDGE_SHARE: f32 = 0.05;

fn sectors(points: &[[f32; 2]], c: [f64; 2], r: f64, tol: f64) -> [bool; 36] {
    let mut s = [false; 36];
    for q in points {
        let (u, v) = (f64::from(q[0]) - c[0], f64::from(q[1]) - c[1]);
        if (u.hypot(v) - r).abs() <= tol {
            let a = v.atan2(u).rem_euclid(std::f64::consts::TAU);
            s[((a / std::f64::consts::TAU * 36.0) as usize).min(35)] = true;
        }
    }
    s
}

fn find(uf: &mut [u32], mut a: u32) -> u32 {
    while uf[a as usize] != a {
        uf[a as usize] = uf[uf[a as usize] as usize];
        a = uf[a as usize];
    }
    a
}

/// Reparte los puntos entre las semillas por el camino más barato desde cada una hacia fuera, y
/// reúne las semillas que son un mismo tronco visto por caras distintas.
pub fn split(
    pts: &[[f32; 3]],
    height: &[f32],
    wood: &[bool],
    seeds: &[Seed],
    g: &Graph,
    p: &SplitParams,
) -> Split {
    let n = pts.len();
    let mut sources = Vec::new();
    for (k, s) in seeds.iter().enumerate() {
        for &i in &s.points {
            sources.push(Source {
                node: i,
                label: k as u32,
                cost: 0.0,
            });
        }
    }
    let factor = |u: u32, v: u32| match (wood[u as usize], wood[v as usize]) {
        (true, true) => p.wood_wood,
        (true, false) => p.wood_leaf,
        (false, false) => p.leaf_leaf,
        (false, true) => p.leaf_wood,
    };
    let paths = shortest(g, &sources, |u, v, len, _| len * factor(u, v));
    let mut seed_of: Vec<u32> = (0..n)
        .map(|i| {
            if paths.label[i] != NONE && paths.cost[i] <= p.reach {
                paths.label[i]
            } else {
                NONE
            }
        })
        .collect();

    let merged = merge_halves(pts, height, wood, &mut seed_of, seeds);
    let tree = seed_of
        .iter()
        .map(|&s| if s == NONE { 0 } else { seeds[s as usize].id })
        .collect();
    Split { tree, merged }
}

/// Da a los puntos sin árbol el del punto con árbol más cercano por un grafo con aristas de hasta
/// 1 m, sin pasar de `reach` metros. Solo reparte hoja: la madera suelta es de otro tronco o ruido
/// y, atribuida a un árbol, rompe su esqueleto. Las semillas se siembran a pie de tronco y el reparto por
/// caminos de hoja se agota a pocos metros: sin esto la copa alta se queda sin árbol.
pub fn fill_crowns(pts: &[[f32; 3]], wood: &[bool], tree: &mut [u32], kd: &KdTree, reach: f32) {
    let g = crate::pointgraph::knn_graph(pts, kd, 16, 1.0);
    let sources: Vec<Source> = (0..pts.len() as u32)
        .filter(|&i| tree[i as usize] != 0)
        .map(|i| Source {
            node: i,
            label: tree[i as usize],
            cost: 0.0,
        })
        .collect();
    let paths = shortest(&g, &sources, |_, _, len, _| len);
    for (i, t) in tree.iter_mut().enumerate() {
        if *t == 0 && !wood[i] && paths.label[i] != NONE && paths.cost[i] <= reach {
            *t = paths.label[i];
        }
    }
}

/// Parejas de semillas cuya madera se toca y que, juntas, forman un círculo: son un tronco.
fn merge_halves(
    pts: &[[f32; 3]],
    height: &[f32],
    wood: &[bool],
    seed_of: &mut [u32],
    seeds: &[Seed],
) -> Vec<(u32, u32)> {
    let idx: Vec<u32> = (0..pts.len() as u32)
        .filter(|&i| wood[i as usize] && seed_of[i as usize] != NONE)
        .collect();
    if idx.is_empty() {
        return Vec::new();
    }
    let sub: Vec<[f32; 3]> = idx.iter().map(|&i| pts[i as usize]).collect();
    let tree = KdTree::new(&sub);
    let mut pairs: HashSet<(u32, u32)> = HashSet::new();
    let mut hits = Vec::new();
    for (k, &i) in idx.iter().enumerate() {
        tree.within(sub[k], NEAR_WOOD, &mut hits);
        for h in &hits {
            let (a, b) = (seed_of[i as usize], seed_of[idx[h.1 as usize] as usize]);
            if a != b {
                pairs.insert((a.min(b), a.max(b)));
            }
        }
    }
    let params = SectionParams {
        r_min: 0.03,
        r_max: 1.2,
        ..SectionParams::default()
    };
    let mut uf: Vec<u32> = (0..seeds.len() as u32).collect();
    let mut merged = Vec::new();
    let mut ordered: Vec<(u32, u32)> = pairs.into_iter().collect();
    ordered.sort_unstable();
    for (a, b) in ordered {
        let part = |s: u32, lo: f32| -> Vec<[f32; 3]> {
            idx.iter()
                .filter(|&&i| {
                    seed_of[i as usize] == s && (height[i as usize] - lo).abs() <= LEVEL / 2.0
                })
                .map(|&i| pts[i as usize])
                .collect()
        };
        let (mut joined, mut separate) = (0usize, 0usize);
        let top = |s: u32| {
            seeds[s as usize]
                .rings
                .iter()
                .map(|r| r.h)
                .fold(f32::MIN, f32::max)
        };
        let bottom = |s: u32| {
            seeds[s as usize]
                .rings
                .iter()
                .map(|r| r.h)
                .fold(f32::MAX, f32::min)
        };
        let (lo, hi) = (bottom(a).max(bottom(b)), top(a).min(top(b)));
        let mut h = lo;
        while h <= hi + 1e-4 {
            let (pa, pb) = (part(a, h), part(b, h));
            if pa.len() >= 25 && pb.len() >= 25 {
                let all: Vec<[f32; 3]> = pa.iter().chain(&pb).copied().collect();
                let c = {
                    let n = all.len() as f64;
                    [
                        all.iter().map(|q| f64::from(q[0])).sum::<f64>() / n,
                        all.iter().map(|q| f64::from(q[1])).sum::<f64>() / n,
                        all.iter().map(|q| f64::from(q[2])).sum::<f64>() / n,
                    ]
                };
                let f = frame(c, [0.0, 0.0, 1.0]);
                let (fa, fb) = (project(&pa, &f, 1.0), project(&pb, &f, 1.0));
                let flat: Vec<[f32; 2]> = fa.iter().chain(&fb).copied().collect();
                let whole = fit_section(&flat, None, &params);
                let alone = (
                    fit_section(&fa, None, &params),
                    fit_section(&fb, None, &params),
                );
                let one_circle = whole.as_ref().is_some_and(|w| {
                    matches!(w.shape, crate::tls::section::Shape::Circle)
                        && w.grade != Grade::Poor
                        && {
                            let tol = (0.06 * w.r).clamp(0.015, 0.04);
                            let (sa, sb) = (
                                sectors(&fa, w.center, w.r, tol),
                                sectors(&fb, w.center, w.r, tol),
                            );
                            let only_a = (0..36).filter(|&k| sa[k] && !sb[k]).count();
                            let only_b = (0..36).filter(|&k| sb[k] && !sa[k]).count();
                            only_a >= OWN_ARC && only_b >= OWN_ARC
                        }
                });
                // dos círculos propios, apartados, y que el conjunto no sea uno: dos troncos
                let two = match (&alone.0, &alone.1) {
                    (Some(x), Some(y)) => {
                        let d = (x.center[0] - y.center[0]).hypot(x.center[1] - y.center[1]);
                        x.arc_deg >= 120.0 && y.arc_deg >= 120.0 && d >= 0.8 * (x.r + y.r)
                    }
                    _ => false,
                };
                if one_circle {
                    joined += 1;
                } else if two {
                    separate += 1;
                }
            }
            h += LEVEL;
        }
        if joined >= MIN_LEVELS && separate < 2 {
            let (ra, rb) = (find(&mut uf, a), find(&mut uf, b));
            if ra != rb {
                uf[ra.max(rb) as usize] = ra.min(rb);
                merged.push((seeds[a.min(b) as usize].id, seeds[a.max(b) as usize].id));
            }
        }
    }
    for s in seed_of.iter_mut() {
        if *s != NONE {
            *s = find(&mut uf, *s);
        }
    }
    merged
}

/// Qué árboles se cortan por el borde de la escena. Una celda de 1 m con puntos, tras un cierre de
/// 3 × 3, es de borde si alguna de sus 8 vecinas está vacía; un árbol lo es si al menos el 5 % de
/// sus celdas lo son. `tree` va de 1 a `n`.
pub fn edge_trees(xy: &[[f32; 2]], tree: &[u32], n: usize) -> Vec<EdgeInfo> {
    let cell = |q: &[f32; 2]| (q[0].floor() as i64, q[1].floor() as i64);
    let mut occupied: HashSet<(i64, i64)> = xy.iter().map(cell).collect();
    let neighbours =
        |c: (i64, i64)| (-1..=1).flat_map(move |dx| (-1..=1).map(move |dy| (c.0 + dx, c.1 + dy)));
    // cierre: dilatar y erosionar, para que un hueco de una celda no cuente como borde
    let dilated: HashSet<(i64, i64)> = occupied.iter().flat_map(|&c| neighbours(c)).collect();
    occupied = dilated
        .iter()
        .copied()
        .filter(|&c| neighbours(c).all(|q| dilated.contains(&q)))
        .collect();
    occupied.extend(xy.iter().map(cell));
    let on_edge = |c: (i64, i64)| neighbours(c).any(|q| !occupied.contains(&q));
    let mut cells: BTreeMap<u32, HashSet<(i64, i64)>> = BTreeMap::new();
    for (q, &t) in xy.iter().zip(tree) {
        if t != 0 {
            cells.entry(t).or_default().insert(cell(q));
        }
    }
    let mut cache: HashMap<(i64, i64), bool> = HashMap::new();
    (1..=n as u32)
        .map(|t| {
            let Some(c) = cells.get(&t) else {
                return EdgeInfo {
                    share: 0.0,
                    on_edge: false,
                };
            };
            let edge = c
                .iter()
                .filter(|&&q| *cache.entry(q).or_insert_with(|| on_edge(q)))
                .count();
            let share = edge as f32 / c.len() as f32;
            EdgeInfo {
                share,
                on_edge: share >= EDGE_SHARE,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize, step: f32) -> Vec<[f32; 3]> {
        (0..n).map(|i| [0.0, 0.0, i as f32 * step]).collect()
    }

    #[test]
    fn crown_takes_the_tree_of_the_nearest_labelled_leaf() {
        let pts = line(40, 0.1);
        let wood = vec![false; pts.len()];
        let mut tree = vec![0u32; pts.len()];
        tree[0] = 7;
        let kd = KdTree::new(&pts);
        fill_crowns(&pts, &wood, &mut tree, &kd, 2.0);
        assert!(tree[..=20].iter().all(|&t| t == 7));
        assert!(tree[25..].iter().all(|&t| t == 0), "más allá del alcance no se asigna");
    }

    #[test]
    fn loose_wood_is_never_given_to_a_tree() {
        let pts = line(10, 0.1);
        let mut wood = vec![false; pts.len()];
        wood[5] = true;
        let mut tree = vec![0u32; pts.len()];
        tree[0] = 3;
        let kd = KdTree::new(&pts);
        fill_crowns(&pts, &wood, &mut tree, &kd, 6.0);
        assert_eq!(tree[5], 0);
        assert_eq!(tree[9], 3);
    }
}

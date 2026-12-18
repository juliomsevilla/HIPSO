//! Semillas de árbol: troncos hallados como cadenas de círculos entre 0,7 y 3,5 m, y árboles
//! pequeños que no llegan a esa franja.

use crate::knn::KdTree;
use rayon::prelude::*;
use crate::tls::section::{Grade, SectionParams, Shape, fit_section};
use crate::tls::wood::components;

#[derive(Clone, Debug, PartialEq)]
pub struct SeedParams {
    /// Franja de alturas (m) donde se buscan los troncos.
    pub from: f32,
    pub to: f32,
    /// Separación (m) entre niveles.
    pub step: f32,
    /// Círculos que debe tener una cadena.
    pub min_rings: usize,
    /// Altura (m) que debe abarcar una cadena.
    pub min_span: f32,
}

impl Default for SeedParams {
    fn default() -> Self {
        Self {
            from: 0.7,
            to: 3.5,
            step: 0.1,
            min_rings: 4,
            min_span: 0.5,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub h: f32,
    pub center: [f32; 2],
    pub r: f32,
    pub grade: Grade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedKind {
    Stem,
    Small,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seed {
    pub id: u32,
    pub kind: SeedKind,
    pub rings: Vec<Ring>,
    /// Puntos de madera a menos de `ON_RING` de la circunferencia de algún círculo.
    pub points: Vec<u32>,
}

/// Hasta dónde sube la franja (m) si no se halla ninguna cadena.
const LAST_RESORT: f32 = 6.0;
/// Distancia (m) a la circunferencia dentro de la cual un punto de madera es de la semilla.
const ON_RING: f32 = 0.05;
/// Distancia (m) a la circunferencia de los puntos que un círculo explica.
const EXPLAINED: f32 = 0.02;
const MAX_CIRCLES_PER_LEVEL: usize = 24;
const MIN_ARC: f32 = 120.0;
/// Arco (grados) que exige la segunda pasada, la red de seguridad.
const SAFETY_ARC: f32 = 180.0;
/// Niveles seguidos que exige la red de seguridad: más que los que alcanzan dos ramas de una
/// horquilla que arrancan dentro de la franja.
const SAFETY_RINGS: usize = 5;
/// Pendiente máxima (m de desvío por m de altura) del eje de una cadena.
const MAX_LEAN: f32 = 0.7;
/// Niveles seguidos sin círculo que una cadena aguanta.
const MAX_GAP: usize = 3;

struct Chain {
    /// De arriba abajo: nivel y círculo.
    rings: Vec<(usize, Ring)>,
}

impl Chain {
    fn last(&self) -> (usize, &Ring) {
        let l = &self.rings[self.rings.len() - 1];
        (l.0, &l.1)
    }
}

/// Radio mediano de los círculos de una cadena: un círculo mucho mayor o menor que él no es ese
/// tronco, sino la unión con otros o un trozo de matorral.
fn median_radius(c: &Chain) -> f32 {
    let mut r: Vec<f32> = c.rings.iter().map(|(_, r)| r.r).collect();
    r.sort_by(f32::total_cmp);
    r[r.len() / 2]
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Círculos de un nivel: se extrae uno cada vez y se quitan solo los puntos que dist a menos de
/// `EXPLAINED` de su circunferencia.
fn circles_at(flat: &[[f32; 2]], arc: f32) -> Vec<(Ring, f32)> {
    let params = SectionParams {
        r_min: 0.03,
        r_max: 1.2,
        ..SectionParams::default()
    };
    let mut rest: Vec<[f32; 2]> = flat.to_vec();
    let mut out = Vec::new();
    for _ in 0..MAX_CIRCLES_PER_LEVEL {
        let Some(fit) = fit_section(&rest, None, &params) else {
            break;
        };
        if fit.arc_deg < arc {
            break;
        }
        let c = [fit.center[0] as f32, fit.center[1] as f32];
        let r = fit.r as f32;
        // la sección horizontal de un tronco inclinado es una elipse: se quitan los puntos que la
        // rodean, no solo los del círculo de igual área
        let (a, b, theta) = match fit.shape {
            Shape::Ellipse { ratio, angle } => {
                let k = ratio.sqrt();
                (r / k, r * k, angle)
            }
            Shape::Circle => (r, r, 0.0),
        };
        let (st, ct) = theta.sin_cos();
        let off = |q: &[f32; 2]| {
            let (u, v) = (q[0] - c[0], q[1] - c[1]);
            let (x, y) = (ct * u + st * v, -st * u + ct * v);
            ((x / a).hypot(y / b) - 1.0).abs() * r
        };
        let before = rest.len();
        rest.retain(|q| off(q) > EXPLAINED);
        // un círculo que llega al radio máximo es un ajuste a una nube sin forma de tronco (copa,
        // matorral denso): se quitan sus puntos pero no se guarda
        if r < 0.95 * params.r_max as f32 {
            out.push((
                Ring {
                    h: 0.0,
                    center: c,
                    r,
                    grade: fit.grade,
                },
                fit.arc_deg,
            ));
        }
        if rest.len() == before {
            break;
        }
    }
    // un círculo que rodea a dos o más círculos buenos y separados es la unión de varios troncos
    // (una cepa): no es un tronco y se descarta
    let all: Vec<(Ring, f32)> = out.clone();
    let separate_inside = |o: &Ring| -> bool {
        let inside: Vec<&Ring> = all
            .iter()
            .map(|(r, _)| r)
            .filter(|r| {
                r.r < 0.6 * o.r && r.grade != Grade::Poor && dist2(o.center, r.center) < o.r
            })
            .collect();
        inside.iter().enumerate().any(|(i, a)| {
            inside[i + 1..]
                .iter()
                .any(|b| dist2(a.center, b.center) > 0.5 * (a.r + b.r))
        })
    };
    let unions: Vec<bool> = all.iter().map(|(r, _)| separate_inside(r)).collect();
    let mut k = 0;
    out.retain(|_| {
        k += 1;
        !unions[k - 1]
    });
    let all: Vec<(Ring, f32)> = out.clone();
    // un círculo dentro de otro, o casi concéntrico con él, es la unión de dos troncos o la misma
    // sección ajustada dos veces: no es otro tronco
    let mut k = 0;
    out.retain(|(r, _)| {
        let me = k;
        k += 1;
        !all.iter().enumerate().any(|(j, (o, _))| {
            let d = dist2(o.center, r.center);
            let bigger = o.r > r.r || (o.r == r.r && j < me);
            bigger && (d + r.r <= o.r + EXPLAINED || d < 0.9 * o.r)
        })
    });
    out
}

/// Lado (m) de las celdas en que se parte un nivel ancho y margen (m) con que se leen.
const CELL: f32 = 4.0;
const CELL_MARGIN: f32 = 1.5;

/// Círculos de un nivel. Si la nube es ancha se ajustan por celdas con margen y cada celda se queda
/// los círculos con el centro en ella: así cada árbol cuenta una vez y el ajuste no se pierde entre
/// los puntos de decenas de troncos.
fn circles_by_cell(flat: &[[f32; 2]], arc: f32) -> Vec<(Ring, f32)> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in flat {
        for d in 0..2 {
            lo[d] = lo[d].min(q[d]);
            hi[d] = hi[d].max(q[d]);
        }
    }
    if flat.is_empty() || (hi[0] - lo[0]).max(hi[1] - lo[1]) <= 2.0 * CELL {
        return circles_at(flat, arc);
    }
    let cell_of = |q: &[f32; 2]| {
        (
            ((q[0] - lo[0]) / CELL).floor() as i32,
            ((q[1] - lo[1]) / CELL).floor() as i32,
        )
    };
    let mut grid: std::collections::BTreeMap<(i32, i32), Vec<[f32; 2]>> = Default::default();
    for q in flat {
        grid.entry(cell_of(q)).or_default().push(*q);
    }
    let mut out = Vec::new();
    for (&(cx, cy), own) in &grid {
        if own.len() < 30 {
            continue;
        }
        let (x0, y0) = (lo[0] + cx as f32 * CELL, lo[1] + cy as f32 * CELL);
        let mut local: Vec<[f32; 2]> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for q in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    if q[0] >= x0 - CELL_MARGIN
                        && q[0] < x0 + CELL + CELL_MARGIN
                        && q[1] >= y0 - CELL_MARGIN
                        && q[1] < y0 + CELL + CELL_MARGIN
                    {
                        local.push(*q);
                    }
                }
            }
        }
        out.extend(circles_at(&local, arc).into_iter().filter(|(r, _)| {
            r.center[0] >= x0
                && r.center[0] < x0 + CELL
                && r.center[1] >= y0
                && r.center[1] < y0 + CELL
        }));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn chains_in(
    pts: &[[f32; 3]],
    height: &[f32],
    live: &[u32],
    from: f32,
    to: f32,
    p: &SeedParams,
    arc: f32,
    min_rings: usize,
) -> Vec<Chain> {
    let levels = ((to - from) / p.step).floor() as usize + 1;
    let mut slices: Vec<Vec<[f32; 2]>> = vec![Vec::new(); levels];
    for &i in live {
        let h = height[i as usize];
        if h < from - p.step / 2.0 || h >= to + p.step / 2.0 {
            continue;
        }
        let k = (((h - from) / p.step).round().max(0.0) as usize).min(levels - 1);
        slices[k].push([pts[i as usize][0], pts[i as usize][1]]);
    }
    let rings: Vec<Vec<Ring>> = (0..levels)
        .into_par_iter()
        .map(|k| {
            let h = from + k as f32 * p.step;
            circles_by_cell(&slices[k], arc)
                .into_iter()
                .map(|(mut r, _)| {
                    r.h = h;
                    r
                })
                .collect()
        })
        .collect();

    let mut done: Vec<Chain> = Vec::new();
    let mut active: Vec<Chain> = Vec::new();
    for k in (0..levels).rev() {
        let mut here: Vec<&Ring> = rings[k].iter().collect();
        here.sort_by(|a, b| b.r.total_cmp(&a.r));
        let mut taken = vec![false; active.len()];
        let mut starts: Vec<Chain> = Vec::new();
        for ring in here {
            let mut best: Option<(usize, f32)> = None;
            for (a, chain) in active.iter().enumerate() {
                if taken[a] {
                    continue;
                }
                let (lk, last) = chain.last();
                // un nivel sin círculo no corta la cadena; el desvío admitido crece con el salto
                let gap = (lk - k) as f32;
                let d = dist2(last.center, ring.center);
                if d <= 0.5 * last.r + MAX_LEAN * 0.1 + 0.05 * (gap - 1.0)
                    && (ring.r - last.r).abs() <= 0.35 * last.r + 0.01
                    && (ring.r - median_radius(chain)).abs() <= 0.5 * median_radius(chain) + 0.02
                    && best.is_none_or(|b| d < b.1)
                {
                    best = Some((a, d));
                }
            }
            match best {
                Some((a, _)) => {
                    taken[a] = true;
                    active[a].rings.push((k, ring.clone()));
                }
                // sin cadena libre, o es una unión (esa cadena ya está tomada) o empieza una nueva
                None => starts.push(Chain {
                    rings: vec![(k, ring.clone())],
                }),
            }
        }
        let mut still: Vec<Chain> = Vec::new();
        for chain in active {
            if k + MAX_GAP < chain.last().0 {
                done.push(chain);
            } else {
                still.push(chain);
            }
        }
        still.extend(starts);
        active = still;
    }
    done.extend(active);
    let done = join_stacked(done);
    // la red de seguridad se conforma con tres niveles seguidos
    let span = if min_rings >= p.min_rings {
        p.min_span
    } else {
        p.step * (min_rings - 1) as f32
    };
    done.into_iter()
        .filter(|c| {
            let top = c.rings.first().map_or(0.0, |r| r.1.h);
            let bottom = c.rings.last().map_or(0.0, |r| r.1.h);
            let (a, b) = (
                c.rings.first().map(|r| r.1.center).unwrap_or([0.0; 2]),
                c.rings.last().map(|r| r.1.center).unwrap_or([0.0; 2]),
            );
            c.rings.len() >= min_rings
                && top - bottom >= span - 1e-4
                && dist2(a, b) <= MAX_LEAN * (top - bottom)
        })
        .collect()
}

/// Salto vertical (m) máximo entre el final de una cadena y el principio de otra para que sean el
/// mismo tronco: las cepas y los troncos con matorral pegado dejan huecos de más de 0,3 m.
const MAX_STACK_GAP: f32 = 1.0;

/// Une las cadenas que son tramos del mismo tronco: una acaba donde empieza la otra, con el eje en
/// el mismo sitio y un radio parecido.
fn join_stacked(mut chains: Vec<Chain>) -> Vec<Chain> {
    loop {
        let mut best: Option<(usize, usize, f32)> = None;
        for (a, upper) in chains.iter().enumerate() {
            let Some(top_of_upper) = upper.rings.last() else {
                continue;
            };
            for (b, lower) in chains.iter().enumerate() {
                let Some(base_of_lower) = lower.rings.first() else {
                    continue;
                };
                if a == b {
                    continue;
                }
                // `rings` va de arriba abajo: la primera es la más alta de la cadena
                let (low_end, high_end) = (&top_of_upper.1, &base_of_lower.1);
                let gap = low_end.h - high_end.h;
                if !(-0.3..=MAX_STACK_GAP).contains(&gap) {
                    continue;
                }
                let d = dist2(low_end.center, high_end.center);
                let (r_min, r_max) = (low_end.r.min(high_end.r), low_end.r.max(high_end.r));
                if d <= 0.5 * r_max + 0.1 + 0.2 * gap.max(0.0)
                    && r_max <= 2.5 * r_min
                    && best.is_none_or(|x| d < x.2)
                {
                    best = Some((a, b, d));
                }
            }
        }
        let Some((a, b, _)) = best else {
            return chains;
        };
        let lower = chains.remove(b);
        let a = if b < a { a - 1 } else { a };
        chains[a].rings.extend(lower.rings);
    }
}

/// Cadenas cuyos ejes coinciden en tres niveles o más (o en niveles contiguos: dos cadenas pueden
/// repartirse los niveles de un mismo tronco) son una sola: se queda la más larga.
fn drop_duplicates(mut chains: Vec<Chain>) -> Vec<Chain> {
    // una cadena de círculos grandes que rodean los círculos de otra, en tres niveles o más, es la
    // unión de varios troncos (una cepa) y no un tronco
    let swallowed: Vec<bool> = chains
        .iter()
        .enumerate()
        .map(|(i, big)| {
            chains.iter().enumerate().any(|(j, small)| {
                j != i
                    && big
                        .rings
                        .iter()
                        .filter(|(lv, r)| {
                            small.rings.iter().any(|(sl, sr)| {
                                sl.abs_diff(*lv) <= 1
                                    && sr.r < 0.6 * r.r
                                    && dist2(sr.center, r.center) < r.r
                            })
                        })
                        .count()
                        >= 3
            })
        })
        .collect();
    let mut k = 0;
    chains.retain(|_| {
        k += 1;
        !swallowed[k - 1]
    });
    chains.sort_by_key(|c| std::cmp::Reverse(c.rings.len()));
    let mut kept: Vec<Chain> = Vec::new();
    'next: for c in chains {
        for k in &kept {
            let shared = c
                .rings
                .iter()
                .filter(|(lv, r)| {
                    k.rings.iter().any(|(kl, kr)| {
                        kl.abs_diff(*lv) <= 1 && dist2(kr.center, r.center) < 0.4 * 2.0 * kr.r.max(r.r)
                    })
                })
                .count();
            if shared >= 3 || (shared >= 2 && shared * 2 >= c.rings.len()) {
                continue 'next;
            }
        }
        kept.push(c);
    }
    kept
}

/// Semillas de una nube clasificada. `flow` viene de [`crate::tls::wood::wood`].
pub fn seeds(
    pts: &[[f32; 3]],
    height: &[f32],
    wood: &[bool],
    flow: &[f32],
    p: &SeedParams,
) -> Vec<Seed> {
    let live: Vec<u32> = (0..pts.len() as u32)
        .filter(|&i| wood[i as usize])
        .collect();
    if live.is_empty() {
        return Vec::new();
    }
    let mut chains = drop_duplicates(chains_in(
        pts,
        height,
        &live,
        p.from,
        p.to,
        p,
        MIN_ARC,
        p.min_rings,
    ));
    if chains.is_empty() && p.to < LAST_RESORT {
        chains = drop_duplicates(chains_in(
            pts,
            height,
            &live,
            p.from,
            LAST_RESORT,
            p,
            MIN_ARC,
            p.min_rings,
        ));
    }
    // red de seguridad: lo que las cadenas no explican, con arcos de 180° o más
    let explained = |chains: &[Chain], i: u32| -> bool {
        let q = [pts[i as usize][0], pts[i as usize][1]];
        let h = height[i as usize];
        chains.iter().any(|c| {
            c.rings.iter().any(|(_, r)| {
                (r.h - h).abs() <= p.step / 2.0 + 1e-4
                    && (dist2(q, r.center) - r.r).abs() <= EXPLAINED + 0.01
            })
        })
    };
    let left: Vec<u32> = live
        .iter()
        .copied()
        .filter(|&i| !explained(&chains, i))
        .collect();
    let extra = chains_in(
        pts,
        height,
        &left,
        p.from,
        p.to,
        p,
        SAFETY_ARC,
        SAFETY_RINGS,
    );
    chains.extend(extra);
    let chains = drop_duplicates(chains);

    let mut seeds: Vec<Seed> = chains
        .iter()
        .map(|c| Seed {
            id: 0,
            kind: SeedKind::Stem,
            rings: c.rings.iter().rev().map(|(_, r)| r.clone()).collect(),
            points: Vec::new(),
        })
        .collect();

    // cada punto de madera, a la circunferencia más cercana de su nivel
    let levels = ((p.to.max(LAST_RESORT) - p.from) / p.step).floor() as usize + 2;
    let mut by_level: Vec<Vec<(usize, Ring)>> = vec![Vec::new(); levels];
    for (s, seed) in seeds.iter().enumerate() {
        for r in &seed.rings {
            let k = (((r.h - p.from) / p.step).round().max(0.0)) as usize;
            if let Some(l) = by_level.get_mut(k) {
                l.push((s, r.clone()));
            }
        }
    }
    let mut used = vec![false; pts.len()];
    for &i in &live {
        let h = height[i as usize];
        if h < p.from - p.step / 2.0 {
            continue;
        }
        let k = (((h - p.from) / p.step).round().max(0.0)) as usize;
        let Some(cands) = by_level.get(k) else {
            continue;
        };
        let q = [pts[i as usize][0], pts[i as usize][1]];
        let best = cands
            .iter()
            .map(|(s, r)| (*s, (dist2(q, r.center) - r.r).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((s, d)) = best
            && d < ON_RING
        {
            seeds[s].points.push(i);
            used[i as usize] = true;
        }
    }

    // árboles pequeños: un grupo de madera sin ninguna semilla que toca el suelo, sube más de 1 m y
    // tiene caudal. Un grupo con un tronco sembrado es de ese tronco, aunque pase de la franja.
    let sub: Vec<[f32; 3]> = live.iter().map(|&i| pts[i as usize]).collect();
    let tree = KdTree::new(&sub);
    let keep = vec![true; sub.len()];
    let (label, size) = components(&sub, &keep, &tree);
    let mut by: std::collections::BTreeMap<u32, (f32, f32, f32, bool, Vec<u32>)> =
        Default::default();
    for (k, &i) in live.iter().enumerate() {
        let e = by
            .entry(label[k])
            .or_insert((f32::MAX, f32::MIN, 0.0, false, Vec::new()));
        let h = height[i as usize];
        e.0 = e.0.min(h);
        e.1 = e.1.max(h);
        e.2 = e.2.max(flow[i as usize]);
        e.3 |= used[i as usize] || explained(&chains, i);
        e.4.push(i);
    }
    for (root, (lo, hi, fl, seeded, members)) in by {
        if !seeded && size[root as usize] >= 30 && lo < 0.3 && hi > 1.0 && fl >= 10.0 {
            let base = members
                .iter()
                .min_by(|a, b| height[**a as usize].total_cmp(&height[**b as usize]))
                .map_or(0, |m| *m);
            let q = pts[base as usize];
            seeds.push(Seed {
                id: 0,
                kind: SeedKind::Small,
                rings: vec![Ring {
                    h: lo,
                    center: [q[0], q[1]],
                    r: 0.0,
                    grade: Grade::Poor,
                }],
                points: members,
            });
        }
    }

    // los id por X y después por Y, en el círculo más cercano a 1,3 m
    let key = |s: &Seed| {
        let r = s
            .rings
            .iter()
            .min_by(|a, b| (a.h - 1.3).abs().total_cmp(&(b.h - 1.3).abs()))
            .map_or([0.0; 2], |r| r.center);
        (r[0], r[1])
    };
    seeds.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    });
    for (k, s) in seeds.iter_mut().enumerate() {
        s.id = k as u32 + 1;
    }
    seeds
}

#[cfg(test)]
mod radius_limit_tests {
    use super::circles_at;

    fn ring(r: f32) -> Vec<[f32; 2]> {
        (0..720)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 720.0;
                [r * a.cos(), r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn a_circle_as_big_as_the_limit_is_not_a_trunk() {
        assert!(circles_at(&ring(1.18), 90.0).is_empty());
        assert_eq!(circles_at(&ring(0.20), 90.0).len(), 1);
    }
}

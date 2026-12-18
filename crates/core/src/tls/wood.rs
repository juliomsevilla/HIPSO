//! Madera y hoja en una nube terrestre. Ninguna pista basta sola: la forma local confunde la
//! ramilla con la hoja plana, y los caminos desde el suelo confunden una hoja densa con una rama.

use rayon::prelude::*;

use crate::geom3::{covariance, eigen};
use crate::knn::KdTree;
use crate::pointgraph::{Graph, NONE, Source, flow, knn_graph, shortest};

#[derive(Clone, Debug, PartialEq)]
pub struct WoodParams {
    /// Vecinos con los que se mide la forma local.
    pub k_shape: usize,
    /// Lado (m) del vóxel de los nodos del grafo de caminos.
    pub node_voxel: f32,
    pub k_graph: usize,
    pub max_edge: f32,
    /// Exponente del largo de una arista en el coste.
    pub power: f32,
    /// Celdas que dependen de un nodo para que su entorno sea camino.
    pub min_flow: f32,
    /// Forma por encima de la cual un punto es madera si su componente es grande.
    pub sure: f32,
    /// Forma por encima de la cual un punto es madera si toca madera aceptada.
    pub likely: f32,
    pub min_component: usize,
    /// Distancia (m) a la madera dentro de la cual todo punto se une a ella.
    pub grow: f32,
    /// Distancia (m) a la madera vertical dentro de la cual todo punto se une a ella: la nube de un
    /// tronco escaneado desde varias estaciones tiene un grosor de varios centímetros de puntos
    /// que no tienen forma de línea.
    pub stem_grow: f32,
    /// Cuánto debe alinearse con la vertical el eje local de la madera para engordarla.
    pub stem_axis: f32,
    /// Altura (m) que debe abarcar una pieza de madera para engordarla: un matorral denso también
    /// tiene madera vertical y, engordado, daría árboles falsos.
    pub stem_span: f32,
}

impl Default for WoodParams {
    fn default() -> Self {
        Self {
            k_shape: 30,
            node_voxel: 0.05,
            k_graph: 10,
            max_edge: 1.0,
            power: 2.0,
            min_flow: 4.0,
            sure: 0.90,
            likely: 0.75,
            min_component: 1000,
            grow: 0.03,
            stem_grow: 0.06,
            stem_axis: 0.85,
            stem_span: 2.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wood {
    pub is_wood: Vec<bool>,
    /// Celdas que dependen del nodo de cada punto.
    pub flow: Vec<f32>,
}

/// Menos que esto de componentes de madera son ramas sueltas del suelo o del ruido.
const MIN_PIECE: usize = 30;
/// Alcance (m) de la unión entre puntos de una misma pieza.
const LINK: f32 = 0.05;
/// Celda (m) en la que un nodo cuenta una vez al repartir el peso.
const WEIGHT_CELL: f32 = 0.2;
/// Altura (m) bajo la que un nodo es fuente de los caminos.
const SOURCE_HEIGHT: f32 = 0.3;

fn find(uf: &mut [u32], mut a: u32) -> u32 {
    while uf[a as usize] != a {
        uf[a as usize] = uf[uf[a as usize] as usize];
        a = uf[a as usize];
    }
    a
}

/// Etiqueta de componente (raíz) de los puntos `keep` unidos a menos de `LINK`, y su tamaño.
pub(crate) fn components(pts: &[[f32; 3]], keep: &[bool], tree: &KdTree) -> (Vec<u32>, Vec<usize>) {
    let n = pts.len();
    let mut uf: Vec<u32> = (0..n as u32).collect();
    // por lotes: todos los pares de una nube densa a la vez ocuparían más que la propia nube
    const BATCH: usize = 1 << 20;
    for start in (0..n).step_by(BATCH) {
        let pairs: Vec<(u32, u32)> = (start as u32..(start + BATCH).min(n) as u32)
            .into_par_iter()
            .filter(|&i| keep[i as usize])
            .flat_map_iter(|i| {
                let mut hits = Vec::new();
                tree.within(pts[i as usize], LINK, &mut hits);
                hits.into_iter()
                    .filter(|h| h.1 > i && keep[h.1 as usize])
                    .map(|h| (i, h.1))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (a, b) in pairs {
            let (ra, rb) = (find(&mut uf, a), find(&mut uf, b));
            if ra != rb {
                uf[ra.max(rb) as usize] = ra.min(rb);
            }
        }
    }
    let mut size = vec![0usize; n];
    let mut label = vec![NONE; n];
    for i in 0..n as u32 {
        if keep[i as usize] {
            let r = find(&mut uf, i);
            label[i as usize] = r;
            size[r as usize] += 1;
        }
    }
    (label, size)
}

/// Forma local `(λ1 − λ3) / λ1` de los puntos `at`, con los `k` vecinos de cada uno en `tree`.
fn shape(pts: &[[f32; 3]], at: &[u32], tree: &KdTree, k: usize) -> Vec<f32> {
    at.par_iter()
        .map_init(Vec::new, |hits, &i| {
            tree.nearest(pts[i as usize], k, f32::MAX, hits);
            let (_, c, n) = covariance(hits.iter().map(|h| {
                let q = pts[h.1 as usize];
                [f64::from(q[0]), f64::from(q[1]), f64::from(q[2])]
            }));
            if n < 5 {
                return 0.0;
            }
            let (l, _) = eigen(c);
            if l[0] <= 1e-18 {
                0.0
            } else {
                ((l[0] - l[2]) / l[0]) as f32
            }
        })
        .collect()
}

/// Cuánto se alinea con la vertical el eje principal de los `k` vecinos de cada punto de `at`.
fn verticality(pts: &[[f32; 3]], at: &[u32], tree: &KdTree, k: usize) -> Vec<f32> {
    at.par_iter()
        .map_init(Vec::new, |hits, &i| {
            tree.nearest(pts[i as usize], k, f32::MAX, hits);
            let (_, c, n) = covariance(hits.iter().map(|h| {
                let q = pts[h.1 as usize];
                [f64::from(q[0]), f64::from(q[1]), f64::from(q[2])]
            }));
            if n < 5 {
                return 0.0;
            }
            eigen(c).1[2].abs() as f32
        })
        .collect()
}

/// Arcocoseno con error menor de 7e-5 rad (Abramowitz y Stegun, 4.4.45): el giro se evalúa en cada
/// arista que relaja el camino más corto y la función exacta pesaba más que el resto del coste.
fn acos_approx(x: f32) -> f32 {
    let a = x.abs();
    let r = (1.0 - a).max(0.0).sqrt()
        * (1.570_728_8 + a * (-0.212_114_4 + a * (0.074_261_0 + a * -0.018_729_3)));
    if x < 0.0 { std::f32::consts::PI - r } else { r }
}

/// Reparte los 21 bits bajos de `v` de tres en tres, para entrelazar tres coordenadas.
fn morton(v: u64) -> u64 {
    let mut x = v & 0x1f_ffff;
    x = (x | x << 32) & 0x1f00000000ffff;
    x = (x | x << 16) & 0x1f0000ff0000ff;
    x = (x | x << 8) & 0x100f00f00f00f00f;
    x = (x | x << 4) & 0x10c30c30c30c30c3;
    (x | x << 2) & 0x1249249249249249
}

fn turn_cost(nodes: &[[f32; 3]], power: f32) -> impl Fn(u32, u32, f32, Option<u32>) -> f32 + '_ {
    move |u, v, len, par| {
        let turn = par.map_or(1.0, |p| {
            let (a, b, c) = (nodes[p as usize], nodes[u as usize], nodes[v as usize]);
            let d1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let d2 = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
            let (n1, n2) = (
                (d1[0] * d1[0] + d1[1] * d1[1] + d1[2] * d1[2]).sqrt(),
                (d2[0] * d2[0] + d2[1] * d2[1] + d2[2] * d2[2]).sqrt(),
            );
            if n1 < 1e-9 || n2 < 1e-9 {
                return 1.0;
            }
            let cos =
                ((d1[0] * d2[0] + d1[1] * d2[1] + d1[2] * d2[2]) / (n1 * n2)).clamp(-1.0, 1.0);
            let theta = acos_approx(cos).to_degrees();
            (1.0 + 24.0 * (theta / 90.0).powi(2)).min(25.0)
        });
        let base = if power == 2.0 { len * len } else { len.powf(power) };
        base * turn
    }
}

/// Qué puntos son madera. `height` es la altura de cada punto sobre el suelo y `tree` el índice de
/// `pts`.
pub fn wood(pts: &[[f32; 3]], height: &[f32], tree: &KdTree, p: &WoodParams) -> Wood {
    let n = pts.len();
    if n == 0 {
        return Wood {
            is_wood: Vec::new(),
            flow: Vec::new(),
        };
    }

    // un nodo por vóxel: el primer punto que lo ocupa
    let key = |q: [f32; 3], side: f32| {
        (
            (q[0] / side).floor() as i64,
            (q[1] / side).floor() as i64,
            (q[2] / side).floor() as i64,
        )
    };
    let mut slot: std::collections::HashMap<(i64, i64, i64), u32> =
        std::collections::HashMap::new();
    let mut nodes: Vec<[f32; 3]> = Vec::new();
    let mut node_height: Vec<f32> = Vec::new();
    let mut node_of = vec![0u32; n];
    for i in 0..n {
        let id = *slot.entry(key(pts[i], p.node_voxel)).or_insert_with(|| {
            nodes.push(pts[i]);
            node_height.push(height[i]);
            (nodes.len() - 1) as u32
        });
        node_of[i] = id;
    }
    // los nodos se ordenan por curva Z: el camino más corto salta de vecino en vecino y, con los
    // nodos en el orden de la nube, cada salto cae en una página de memoria distinta
    {
        let min = nodes.iter().fold([f32::MAX; 3], |m, q| {
            [m[0].min(q[0]), m[1].min(q[1]), m[2].min(q[2])]
        });
        let code = |q: [f32; 3]| {
            let c = key([q[0] - min[0], q[1] - min[1], q[2] - min[2]], p.node_voxel);
            morton(c.0 as u64) | morton(c.1 as u64) << 1 | morton(c.2 as u64) << 2
        };
        let mut order: Vec<u32> = (0..nodes.len() as u32).collect();
        order.par_sort_unstable_by_key(|&i| (code(nodes[i as usize]), i));
        let mut rank = vec![0u32; nodes.len()];
        for (new, &old) in order.iter().enumerate() {
            rank[old as usize] = new as u32;
        }
        nodes = order.iter().map(|&i| nodes[i as usize]).collect();
        node_height = order.iter().map(|&i| node_height[i as usize]).collect();
        for k in node_of.iter_mut() {
            *k = rank[*k as usize];
        }
    }
    // la forma se mide una vez por vóxel de nodo: el vecindario de 60 puntos apenas cambia dentro de
    // él, y así el coste sigue a los nodos y no a todos los puntos
    let rep: Vec<u32> = {
        let mut first = vec![0u32; nodes.len()];
        for i in (0..n).rev() {
            first[node_of[i] as usize] = i as u32;
        }
        first
    };
    let node_shape = shape(pts, &rep, tree, p.k_shape);
    let s: Vec<f32> = node_of.iter().map(|&k| node_shape[k as usize]).collect();
    let node_tree = KdTree::new(&nodes);
    let graph: Graph = knn_graph(&nodes, &node_tree, p.k_graph, p.max_edge);
    let sources: Vec<Source> = (0..nodes.len() as u32)
        .filter(|&i| node_height[i as usize] < SOURCE_HEIGHT)
        .map(|i| Source {
            node: i,
            label: i,
            cost: 0.0,
        })
        .collect();
    let cost = turn_cost(&nodes, p.power);
    let mut paths = shortest(&graph, &sources, &cost);
    if paths.order.len() < nodes.len() && !paths.order.is_empty() {
        // los grupos que el primer grafo no alcanza se enlazan con saltos de hasta 2 m
        let far = knn_graph(&nodes, &node_tree, 40, 2.0);
        let again: Vec<Source> = paths
            .order
            .iter()
            .map(|&i| Source {
                node: i,
                label: paths.label[i as usize],
                cost: paths.cost[i as usize],
            })
            .collect();
        paths = shortest(&far, &again, &cost);
    }
    let mut weight = vec![0.0f32; nodes.len()];
    let mut seen: std::collections::HashSet<(i64, i64, i64)> = std::collections::HashSet::new();
    for (i, q) in nodes.iter().enumerate() {
        if seen.insert(key(*q, WEIGHT_CELL)) {
            weight[i] = 1.0;
        }
    }
    let node_flow = flow(&paths, &weight);
    let point_flow: Vec<f32> = node_of.iter().map(|&k| node_flow[k as usize]).collect();

    let mut is_wood: Vec<bool> = (0..n)
        .map(|i| point_flow[i] >= p.min_flow && s[i] >= 0.5)
        .collect();
    let sure: Vec<bool> = s.iter().map(|&v| v >= p.sure).collect();
    let (label, size) = components(pts, &sure, tree);
    for i in 0..n {
        if sure[i] && size[label[i] as usize] >= p.min_component {
            is_wood[i] = true;
        }
    }
    // lo probable vale si toca madera ya aceptada
    let accepted = is_wood.clone();
    let likely: Vec<usize> = (0..n)
        .into_par_iter()
        .filter(|&i| !accepted[i] && s[i] >= p.likely && s[i] < p.sure)
        .filter(|&i| {
            let mut hits = Vec::new();
            tree.within(pts[i], p.node_voxel, &mut hits);
            hits.iter().any(|h| accepted[h.1 as usize])
        })
        .collect();
    for i in likely {
        is_wood[i] = true;
    }
    // remate: lo que está pegado a la madera es madera
    let base = is_wood.clone();
    let grown: Vec<usize> = (0..n)
        .into_par_iter()
        .filter(|&i| !base[i])
        .filter(|&i| {
            let mut hits = Vec::new();
            tree.within(pts[i], p.grow, &mut hits);
            hits.iter().any(|h| base[h.1 as usize])
        })
        .collect();
    for i in grown {
        is_wood[i] = true;
    }
    if p.stem_grow > p.grow {
        let at: Vec<u32> = (0..n as u32).filter(|&i| is_wood[i as usize]).collect();
        let (piece, _) = components(pts, &is_wood, tree);
        let mut span: std::collections::HashMap<u32, (f32, f32)> = std::collections::HashMap::new();
        for &i in &at {
            let e = span
                .entry(piece[i as usize])
                .or_insert((f32::MAX, f32::MIN));
            e.0 = e.0.min(height[i as usize]);
            e.1 = e.1.max(height[i as usize]);
        }
        let up = verticality(pts, &at, tree, 2 * p.k_shape);
        let stem: Vec<u32> = at
            .iter()
            .zip(&up)
            .filter(|(i, v)| {
                let (lo, hi) = span[&piece[**i as usize]];
                **v >= p.stem_axis && hi - lo >= p.stem_span
            })
            .map(|(&i, _)| i)
            .collect();
        let mut is_stem = vec![false; n];
        for &i in &stem {
            is_stem[i as usize] = true;
        }
        let thick: Vec<usize> = (0..n)
            .into_par_iter()
            .filter(|&i| !is_wood[i])
            .filter(|&i| {
                let mut hits = Vec::new();
                tree.within(pts[i], p.stem_grow, &mut hits);
                hits.iter().any(|h| is_stem[h.1 as usize])
            })
            .collect();
        for i in thick {
            is_wood[i] = true;
        }
    }
    let (label, size) = components(pts, &is_wood, tree);
    for i in 0..n {
        if is_wood[i] && size[label[i] as usize] < MIN_PIECE {
            is_wood[i] = false;
        }
    }
    Wood {
        is_wood,
        flow: point_flow,
    }
}

//! Esqueleto de un árbol a partir de su madera: un nodo por anillo de la nube a igual distancia de
//! la base, unidos por los caminos más cortos, con el tronco como eje 1 y cada rama como un eje de
//! orden superior.

use rayon::prelude::*;

use crate::geom3::{covariance, eigen, frame};
use crate::knn::KdTree;
use crate::pointgraph::{self, NONE, Source, knn_graph};
use crate::tls::section::{Grade, SectionParams, fit_section, project};
use crate::tls::taper::{TaperPoint, fit_taper};

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub p: [f64; 3],
    pub parent: u32,
    pub axis: u32,
    pub order: u8,
    /// El nodo no sale de puntos medidos: cruza un hueco.
    pub bridged: bool,
}

/// El nodo 0 es la base y el padre de cada nodo va antes que él.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonParams {
    /// Grosor (m) de cada capa de distancia a la base.
    pub shell: f32,
    /// Distancia (m) a la que dos puntos de una capa son del mismo anillo.
    pub join: f32,
    pub k: usize,
    /// Mayor salto (m) que se tiende sin puntos en medio.
    pub max_jump: f32,
    pub smooth: usize,
}

impl Default for SkeletonParams {
    fn default() -> Self {
        Self {
            shell: 0.10,
            join: 0.08,
            k: 20,
            max_jump: 1.5,
            smooth: 8,
        }
    }
}

/// Eje terminal más corto (m) que se conserva: lo menor es rugosidad de la corteza.
const MIN_AXIS: f64 = 0.15;
const MIN_POINTS: usize = 50;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = norm(a).max(1e-12);
    [a[0] / n, a[1] / n, a[2] / n]
}
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm(sub(a, b))
}

fn find(uf: &mut [u32], mut i: u32) -> u32 {
    while uf[i as usize] != i {
        uf[i as usize] = uf[uf[i as usize] as usize];
        i = uf[i as usize];
    }
    i
}

/// Esqueleto de la madera `wood` de un árbol; `base` son los índices de los puntos del pie. `None`
/// con menos de 50 puntos o si la base no llega a ninguno.
pub fn skeleton(wood: &[[f32; 3]], base: &[u32], p: &SkeletonParams) -> Option<Skeleton> {
    if wood.len() < MIN_POINTS || base.is_empty() {
        return None;
    }
    let tree = KdTree::new(wood);
    let graph = knn_graph(wood, &tree, p.k, 0.25);
    let sources: Vec<Source> = base
        .iter()
        .filter(|&&i| (i as usize) < wood.len())
        .map(|&i| Source {
            node: i,
            label: 0,
            cost: 0.0,
        })
        .collect();
    // el coste es el cuadrado del largo: prefiere muchos pasos cortos a un salto
    let paths = pointgraph::shortest(&graph, &sources, |_, _, l, _| l * l);
    let mut metric = vec![f32::INFINITY; wood.len()];
    for &u in &paths.order {
        let par = paths.parent[u as usize];
        metric[u as usize] = if par == NONE {
            0.0
        } else {
            let l = dist(
                [
                    f64::from(wood[u as usize][0]),
                    f64::from(wood[u as usize][1]),
                    f64::from(wood[u as usize][2]),
                ],
                [
                    f64::from(wood[par as usize][0]),
                    f64::from(wood[par as usize][1]),
                    f64::from(wood[par as usize][2]),
                ],
            );
            metric[par as usize] + l as f32
        };
    }
    let layer = |i: usize| (metric[i] / p.shell) as u32;

    // anillos: componentes de cada capa unidas por las aristas cortas del grafo
    let n = wood.len();
    let mut uf: Vec<u32> = (0..n as u32).collect();
    for &u in &paths.order {
        for (v, l) in graph.edges(u) {
            if metric[v as usize].is_finite()
                && l <= p.join
                && layer(v as usize) == layer(u as usize)
            {
                let (a, b) = (find(&mut uf, u), find(&mut uf, v));
                if a != b {
                    uf[a.max(b) as usize] = a.min(b);
                }
            }
        }
    }
    let mut comp_of = vec![NONE; n];
    let mut keyed: Vec<(u32, u32)> = Vec::new();
    for &u in &paths.order {
        keyed.push((layer(u as usize), find(&mut uf, u)));
    }
    keyed.sort_unstable();
    keyed.dedup();
    let root_comp = find(&mut uf, *paths.order.first()?);
    let mut sums = vec![([0.0f64; 3], 0usize); keyed.len()];
    for &u in &paths.order {
        let key = (layer(u as usize), find(&mut uf, u));
        let c = keyed.binary_search(&key).ok()?;
        comp_of[u as usize] = c as u32;
        for d in 0..3 {
            sums[c].0[d] += f64::from(wood[u as usize][d]);
        }
        sums[c].1 += 1;
    }
    let root = keyed.iter().position(|k| k.0 == 0 && k.1 == root_comp)?;
    // un nodo por anillo, de la base hacia arriba; los anillos sueltos de la capa 0 se descartan
    let mut order: Vec<usize> = (0..keyed.len())
        .filter(|&c| keyed[c].0 > 0 || c == root)
        .collect();
    order.sort_by_key(|&c| (keyed[c].0, c));
    let mut index = vec![NONE; keyed.len()];
    for (k, &c) in order.iter().enumerate() {
        index[c] = k as u32;
    }
    let mut nodes: Vec<Node> = order
        .iter()
        .map(|&c| {
            let (s, m) = sums[c];
            Node {
                p: [s[0] / m as f64, s[1] / m as f64, s[2] / m as f64],
                parent: NONE,
                axis: 0,
                order: 1,
                bridged: false,
            }
        })
        .collect();

    // el padre es el anillo anterior al que van más caminos: por cercanía se confunden ramas que se cruzan
    let mut votes: Vec<std::collections::BTreeMap<u32, u32>> =
        vec![Default::default(); nodes.len()];
    for &u in &paths.order {
        let me = index[comp_of[u as usize] as usize];
        if me == NONE || me == 0 {
            continue;
        }
        let mut q = paths.parent[u as usize];
        let my_layer = layer(u as usize);
        while q != NONE && layer(q as usize) >= my_layer {
            q = paths.parent[q as usize];
        }
        if q == NONE {
            continue;
        }
        let mut up = index[comp_of[q as usize] as usize];
        // un anillo suelto de la capa 0 llegó al suelo por el mismo camino que la raíz: cuelga de ella
        if up == NONE && layer(q as usize) == 0 {
            up = 0;
        }
        if up != NONE && up != me {
            *votes[me as usize].entry(up).or_default() += 1;
        }
    }
    for (i, v) in votes.iter().enumerate().skip(1) {
        let best = v
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(&k, _)| k);
        match best {
            Some(b) if (b as usize) < i => {
                nodes[i].parent = b;
                nodes[i].bridged = layer_gap(&keyed, &order, i, b as usize) > 1;
            }
            _ => {}
        }
    }
    // un anillo sin padre (no alcanzó a ninguno) se descarta con todo lo que cuelgue de él
    let kept = reachable(&nodes);
    let mut sk = compact(nodes, &kept);
    assign_axes(&mut sk.nodes);
    prune(&mut sk);
    assign_axes(&mut sk.nodes);
    smooth(&mut sk, p.smooth);
    Some(sk)
}

fn layer_gap(keyed: &[(u32, u32)], order: &[usize], child: usize, parent: usize) -> u32 {
    keyed[order[child]].0.saturating_sub(keyed[order[parent]].0)
}

/// Nodos con camino hasta la raíz por los padres.
fn reachable(nodes: &[Node]) -> Vec<bool> {
    let mut ok = vec![false; nodes.len()];
    ok[0] = true;
    for i in 1..nodes.len() {
        let par = nodes[i].parent;
        ok[i] = par != NONE && ok[par as usize];
    }
    ok
}

/// Conserva los nodos marcados, con el orden y los padres renumerados.
fn compact(nodes: Vec<Node>, keep: &[bool]) -> Skeleton {
    let mut map = vec![NONE; nodes.len()];
    let mut out: Vec<Node> = Vec::new();
    for (i, mut n) in nodes.into_iter().enumerate() {
        if keep[i] {
            map[i] = out.len() as u32;
            if n.parent != NONE {
                n.parent = map[n.parent as usize];
            }
            out.push(n);
        }
    }
    Skeleton { nodes: out }
}

pub(crate) fn children(nodes: &[Node]) -> Vec<Vec<u32>> {
    let mut c = vec![Vec::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if n.parent != NONE {
            c[n.parent as usize].push(i as u32);
        }
    }
    c
}

/// Largo (m) del camino más largo que sigue hacia arriba desde cada nodo.
pub(crate) fn upstream(nodes: &[Node]) -> Vec<f64> {
    let mut up = vec![0.0f64; nodes.len()];
    for i in (1..nodes.len()).rev() {
        let par = nodes[i].parent as usize;
        up[par] = up[par].max(up[i] + dist(nodes[i].p, nodes[par].p));
    }
    up
}

/// En cada bifurcación sigue el eje el hijo con más largo aguas arriba; si otro llega al 90 % de
/// él, el más alineado con la dirección de llegada.
fn main_children(nodes: &[Node], kids: &[Vec<u32>], up: &[f64]) -> Vec<u32> {
    (0..nodes.len())
        .map(|i| {
            let ks = &kids[i];
            if ks.is_empty() {
                return NONE;
            }
            let reach = |c: u32| up[c as usize] + dist(nodes[c as usize].p, nodes[i].p);
            let longest = ks.iter().map(|&c| reach(c)).fold(0.0, f64::max);
            let incoming = if nodes[i].parent == NONE {
                [0.0, 0.0, 1.0]
            } else {
                unit(sub(nodes[i].p, nodes[nodes[i].parent as usize].p))
            };
            let align = |c: u32| dot(unit(sub(nodes[c as usize].p, nodes[i].p)), incoming);
            ks.iter()
                .copied()
                .filter(|&c| reach(c) >= 0.9 * longest)
                .max_by(|&a, &b| align(a).total_cmp(&align(b)).then(b.cmp(&a)))
                .unwrap_or(ks[0])
        })
        .collect()
}

/// Reparte los números de eje y de orden: el tronco es el eje 1 de orden 1.
fn assign_axes(nodes: &mut [Node]) {
    if nodes.is_empty() {
        return;
    }
    let kids = children(nodes);
    let up = upstream(nodes);
    let main = main_children(nodes, &kids, &up);
    nodes[0].axis = 1;
    nodes[0].order = 1;
    let mut next = 2;
    for i in 0..nodes.len() {
        let (axis, order) = (nodes[i].axis, nodes[i].order);
        for &c in &kids[i] {
            if c == main[i] {
                nodes[c as usize].axis = axis;
                nodes[c as usize].order = order;
            } else {
                nodes[c as usize].axis = next;
                nodes[c as usize].order = order.saturating_add(1);
                next += 1;
            }
        }
    }
}

/// Quita los ejes que nacen de un eje y miden menos de 15 cm contando todo lo que cuelga de ellos.
fn prune(sk: &mut Skeleton) {
    let kids = children(&sk.nodes);
    let up = upstream(&sk.nodes);
    let main = main_children(&sk.nodes, &kids, &up);
    let mut size = vec![1usize; sk.nodes.len()];
    for i in (1..sk.nodes.len()).rev() {
        size[sk.nodes[i].parent as usize] += size[i];
    }
    let mut drop = vec![false; sk.nodes.len()];
    for i in 1..sk.nodes.len() {
        let par = sk.nodes[i].parent as usize;
        // un saliente de uno o dos nodos es un bulto del anillo del tronco, aunque mida más de 15 cm
        let short = main[par] != i as u32
            && (up[i] + dist(sk.nodes[i].p, sk.nodes[par].p) < MIN_AXIS || size[i] < 3);
        drop[i] = drop[par] || short;
    }
    let keep: Vec<bool> = drop.iter().map(|d| !d).collect();
    sk.nodes = compact(std::mem::take(&mut sk.nodes), &keep).nodes;
}

/// Pasadas en las que un nodo de eje sin bifurcación va la mitad hacia la media de sus vecinos.
fn smooth(sk: &mut Skeleton, passes: usize) {
    let kids = children(&sk.nodes);
    for _ in 0..passes {
        let old: Vec<[f64; 3]> = sk.nodes.iter().map(|n| n.p).collect();
        for (i, n) in sk.nodes.iter_mut().enumerate() {
            if n.parent == NONE || kids[i].len() != 1 {
                continue;
            }
            let (a, b) = (old[n.parent as usize], old[kids[i][0] as usize]);
            for d in 0..3 {
                n.p[d] += 0.5 * (0.5 * (a[d] + b[d]) - old[i][d]);
            }
        }
    }
}

/// Nodos del eje 1, de la base a la cima.
fn trunk(sk: &Skeleton) -> Vec<usize> {
    let mut t = vec![0usize];
    while let Some(next) = (t[t.len() - 1] + 1..sk.nodes.len())
        .find(|&i| sk.nodes[i].parent == t[t.len() - 1] as u32 && sk.nodes[i].axis == 1)
    {
        t.push(next);
    }
    t
}

/// Una sección candidata del tronco a lo largo de la recta prolongada.
struct Cut {
    center: [f64; 3],
    r: f64,
    weight: f64,
}

fn cut_at(
    pts: &[[f32; 3]],
    tree: &KdTree,
    at: [f64; 3],
    dir: [f64; 3],
    expect: Option<f64>,
) -> Option<Cut> {
    let mut hits = Vec::new();
    tree.within(
        [at[0] as f32, at[1] as f32, at[2] as f32],
        (expect.unwrap_or(0.5) * 2.5 + 0.3) as f32,
        &mut hits,
    );
    let near: Vec<[f32; 3]> = hits.iter().map(|h| pts[h.1 as usize]).collect();
    let f = frame(at, dir);
    let flat = project(&near, &f, 0.05);
    let params = SectionParams {
        min_points: 15,
        ..SectionParams::default()
    };
    let fit = fit_section(&flat, expect, &params)?;
    let weight = match fit.grade {
        Grade::Good => 1.0,
        Grade::Fair => 0.4,
        Grade::Poor => return None,
    };
    let center = [
        f.origin[0] + f.u[0] * fit.center[0] + f.v[0] * fit.center[1],
        f.origin[1] + f.u[1] * fit.center[0] + f.v[1] * fit.center[1],
        f.origin[2] + f.u[2] * fit.center[0] + f.v[2] * fit.center[1],
    ];
    Some(Cut {
        center,
        r: fit.r,
        weight,
    })
}

/// Sigue el tronco más allá de un hueco mayor que `max_jump`. Prolonga la recta ajustada a los
/// últimos 3 m y busca secciones cada 0,25 m hasta 1 m de la cima `height`; las acepta solo si hay
/// tres seguidas que concuerdan entre sí y con el diámetro esperado, el de la última sección.
/// `pts` es toda la madera del árbol, también la que el esqueleto no alcanzó.
pub fn bridge_stem(
    sk: &mut Skeleton,
    pts: &[[f32; 3]],
    tree: &KdTree,
    height: f64,
    p: &SkeletonParams,
) {
    let t = trunk(sk);
    let Some(&tip) = t.last() else { return };
    let tip_p = sk.nodes[tip].p;
    if height - tip_p[2] < f64::from(p.max_jump) {
        return;
    }
    let recent: Vec<[f64; 3]> = t
        .iter()
        .map(|&i| sk.nodes[i].p)
        .filter(|q| tip_p[2] - q[2] <= 3.0)
        .collect();
    if recent.len() < 3 {
        return;
    }
    let (_, cov, _) = covariance(recent.iter().copied());
    let (_, mut dir) = eigen(cov);
    if dir[2] < 0.0 {
        dir = [-dir[0], -dir[1], -dir[2]];
    }
    if dir[2] < 0.8 {
        return;
    }
    // diámetros medidos a lo largo del tronco ya hallado, para saber cuánto debe medir más arriba
    let base_z = sk.nodes[0].p[2];
    let mut sections: Vec<TaperPoint> = Vec::new();
    let mut radii: Vec<f64> = Vec::new();
    for w in t.windows(2).step_by(2) {
        let (a, b) = (sk.nodes[w[0]].p, sk.nodes[w[1]].p);
        // el borde del hueco deja arcos sueltos: las secciones se toman 20 cm por debajo de la punta
        if b[2] > tip_p[2] - 0.2 {
            continue;
        }
        if let Some(c) = cut_at(pts, tree, b, unit(sub(b, a)), None) {
            sections.push(TaperPoint {
                h: b[2] - base_z,
                d: 2.0 * c.r,
                weight: c.weight,
            });
            radii.push(c.r);
        }
    }
    if radii.len() < 3 {
        return;
    }
    let mut recent = radii[radii.len() - 3..].to_vec();
    recent.sort_by(f64::total_cmp);
    let last_r = recent[1];
    let taper = fit_taper(&sections, height - base_z);
    // sin curva (tronco medido en poco trecho) el diámetro esperado es el de la última sección
    // aceptada, que va siguiendo el afinamiento
    let mut rolling = last_r;
    let mut accepted: Vec<(f64, Cut)> = Vec::new();
    // la recta se vuelve a anclar en la última sección aceptada: un error de ángulo de un grado
    // desplaza 20 cm la predicción a 12 m, más que el radio de un tronco fino
    let mut anchor = (0.0, tip_p);
    let mut heading = dir;
    let mut s = 0.25;
    while anchor.1[2] + (s - anchor.0) * heading[2] < height - 1.0 {
        let step = s - anchor.0;
        let at = [
            anchor.1[0] + heading[0] * step,
            anchor.1[1] + heading[1] * step,
            anchor.1[2] + heading[2] * step,
        ];
        let expect = taper
            .as_ref()
            .map_or(rolling, |t| t.d(at[2] - base_z) / 2.0);
        if expect <= 0.0 {
            break;
        }
        if let Some(c) = cut_at(pts, tree, at, heading, Some(expect)) {
            // sin curva el esperado es el de la sección anterior, que solo puede afinarse poco
            let (lo, hi) = if taper.is_some() {
                (0.6, 1.15)
            } else {
                (0.75, 1.1)
            };
            if c.r >= lo * expect && c.r <= hi * expect {
                rolling = c.r;
                anchor = (s, c.center);
                accepted.push((s, c));
                if accepted.len() >= 3 {
                    let (a, b) = (
                        &accepted[accepted.len() - 3].1.center,
                        &accepted[accepted.len() - 1].1.center,
                    );
                    let d = unit(sub(*b, *a));
                    if d[2] > 0.8 {
                        heading = d;
                    }
                }
            }
        }
        s += 0.25;
    }
    let consistent = |w: &[(f64, Cut)]| {
        let (a, b, c) = (&w[0], &w[1], &w[2]);
        let step = |x: &(f64, Cut), y: &(f64, Cut)| y.0 - x.0 < 0.26;
        if !(step(a, b) && step(b, c)) {
            return false;
        }
        let along = unit(sub(c.1.center, a.1.center));
        let off = |x: &Cut| {
            let d = sub(x.center, a.1.center);
            let proj = dot(d, along);
            norm([
                d[0] - along[0] * proj,
                d[1] - along[1] * proj,
                d[2] - along[2] * proj,
            ])
        };
        let rs = [a.1.r, b.1.r, c.1.r];
        let (lo, hi) = (
            rs.iter().cloned().fold(f64::MAX, f64::min),
            rs.iter().cloned().fold(0.0, f64::max),
        );
        off(&b.1) <= 0.10 && (hi - lo) / (0.5 * (hi + lo)) <= 0.15
    };
    let Some(start) =
        (0..accepted.len().saturating_sub(2)).find(|&k| consistent(&accepted[k..k + 3]))
    else {
        return;
    };
    let target = accepted[start].1.center;
    let gap = dist(tip_p, target);
    let steps = (gap / 0.25).floor() as usize;
    let mut parent = tip as u32;
    let mut fresh: Vec<Node> = Vec::new();
    let base_len = sk.nodes.len() as u32;
    for k in 1..=steps {
        let f = k as f64 / (steps as f64 + 1.0);
        let q = [
            tip_p[0] + (target[0] - tip_p[0]) * f,
            tip_p[1] + (target[1] - tip_p[1]) * f,
            tip_p[2] + (target[2] - tip_p[2]) * f,
        ];
        fresh.push(Node {
            p: q,
            parent,
            axis: 1,
            order: 1,
            bridged: true,
        });
        parent = base_len + fresh.len() as u32 - 1;
    }
    let existing = (1..sk.nodes.len())
        .filter(|&i| sk.nodes[i].axis != 1 && dist(sk.nodes[i].p, target) < 0.15)
        .min_by(|&a, &b| dist(sk.nodes[a].p, target).total_cmp(&dist(sk.nodes[b].p, target)));
    if let Some(e) = existing {
        sk.nodes[e].parent = parent;
    } else {
        let mut prev = target;
        for (_, c) in &accepted[start..] {
            // un tramo sin sección aceptada (otro hueco) se rellena con nodos puenteados
            let jump = dist(prev, c.center);
            let extra = (jump / 0.25).floor() as usize;
            for k in 1..extra {
                let f = k as f64 / extra as f64;
                let q = [
                    prev[0] + (c.center[0] - prev[0]) * f,
                    prev[1] + (c.center[1] - prev[1]) * f,
                    prev[2] + (c.center[2] - prev[2]) * f,
                ];
                fresh.push(Node {
                    p: q,
                    parent,
                    axis: 1,
                    order: 1,
                    bridged: true,
                });
                parent = base_len + fresh.len() as u32 - 1;
            }
            fresh.push(Node {
                p: c.center,
                parent,
                axis: 1,
                order: 1,
                bridged: false,
            });
            parent = base_len + fresh.len() as u32 - 1;
            prev = c.center;
        }
    }
    sk.nodes.extend(fresh);
    resort(sk);
    assign_axes(&mut sk.nodes);
}

/// Reordena los nodos para que cada padre vaya antes que sus hijos tras reenlazar ramas.
fn resort(sk: &mut Skeleton) {
    let kids = children(&sk.nodes);
    let mut order = vec![0usize];
    let mut k = 0;
    while k < order.len() {
        order.extend(kids[order[k]].iter().map(|&c| c as usize));
        k += 1;
    }
    let mut map = vec![NONE; sk.nodes.len()];
    for (new, &old) in order.iter().enumerate() {
        map[old] = new as u32;
    }
    let mut out: Vec<Node> = order.iter().map(|&o| sk.nodes[o].clone()).collect();
    for n in &mut out {
        if n.parent != NONE {
            n.parent = map[n.parent as usize];
        }
    }
    sk.nodes = out;
}

/// Esqueletos de varios árboles a la vez, de mayor a menor número de puntos.
pub fn skeletons(trees: &[(Vec<[f32; 3]>, Vec<u32>)], p: &SkeletonParams) -> Vec<Option<Skeleton>> {
    let mut order: Vec<usize> = (0..trees.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(trees[i].0.len()));
    let mut done: Vec<(usize, Option<Skeleton>)> = order
        .par_iter()
        .map(|&i| (i, skeleton(&trees[i].0, &trees[i].1, p)))
        .collect();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

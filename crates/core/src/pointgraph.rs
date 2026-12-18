//! Grafo de vecinos entre puntos y caminos más cortos desde varias fuentes (Dijkstra, 1959).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use rayon::prelude::*;

use crate::knn::KdTree;

/// Valor de `parent` y `label` en un nodo que ninguna fuente alcanza.
pub const NONE: u32 = u32::MAX;

/// Grafo simétrico en vectores compactos: las aristas del nodo `i` son `to[first[i]..first[i + 1]]`.
pub struct Graph {
    pub first: Vec<u32>,
    pub to: Vec<u32>,
    pub len: Vec<f32>,
}

impl Graph {
    pub fn nodes(&self) -> usize {
        self.first.len().saturating_sub(1)
    }

    pub fn edges(&self, i: u32) -> impl Iterator<Item = (u32, f32)> + '_ {
        let (a, b) = (
            self.first[i as usize] as usize,
            self.first[i as usize + 1] as usize,
        );
        self.to[a..b]
            .iter()
            .copied()
            .zip(self.len[a..b].iter().copied())
    }
}

/// Cada punto con sus `k` vecinos a menos de `max_edge`; si `a` tiene a `b`, `b` tiene a `a`.
pub fn knn_graph(pts: &[[f32; 3]], tree: &KdTree, k: usize, max_edge: f32) -> Graph {
    let n = pts.len();
    // vecinos en una tabla plana de `k` huecos por punto: un `Vec` por punto multiplicaría la memoria
    let mut nb = vec![NONE; n * k];
    let mut nd = vec![0f32; n * k];
    nb.par_chunks_mut(k.max(1))
        .zip(nd.par_chunks_mut(k.max(1)))
        .enumerate()
        .for_each_init(Vec::new, |out, (i, (b, d))| {
            tree.nearest(pts[i], k + 1, max_edge, out);
            for (slot, o) in out.iter().filter(|o| o.1 as usize != i).take(k).enumerate() {
                b[slot] = o.1;
                d[slot] = o.0.sqrt();
            }
        });
    let has = |a: usize, b: usize| nb[a * k..(a + 1) * k].contains(&(b as u32));
    // si el vecino también tiene al punto (la arista ya está en los dos lados); es la comprobación
    // cara, `k` comparaciones por arista, y se hace en paralelo
    let mutual: Vec<bool> = (0..n * k)
        .into_par_iter()
        .map(|e| {
            let j = nb[e];
            j != NONE && has(j as usize, e / k)
        })
        .collect();
    let mut deg = vec![0u32; n];
    for i in 0..n {
        for slot in 0..k {
            let j = nb[i * k + slot];
            if j == NONE {
                break;
            }
            deg[i] += 1;
            if !mutual[i * k + slot] {
                deg[j as usize] += 1;
            }
        }
    }
    let mut first = vec![0u32; n + 1];
    for i in 0..n {
        first[i + 1] = first[i] + deg[i];
    }
    let total = first[n] as usize;
    let (mut to, mut len) = (vec![0u32; total], vec![0f32; total]);
    let mut at: Vec<u32> = first[..n].to_vec();
    for i in 0..n {
        for slot in 0..k {
            let j = nb[i * k + slot];
            if j == NONE {
                break;
            }
            let d = nd[i * k + slot];
            let p = at[i] as usize;
            to[p] = j;
            len[p] = d;
            at[i] += 1;
            if !mutual[i * k + slot] {
                let q = at[j as usize] as usize;
                to[q] = i as u32;
                len[q] = d;
                at[j as usize] += 1;
            }
        }
    }
    Graph { first, to, len }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub node: u32,
    pub label: u32,
    pub cost: f32,
}

pub struct Paths {
    pub cost: Vec<f32>,
    pub parent: Vec<u32>,
    pub label: Vec<u32>,
    /// Orden en que se fijó cada nodo alcanzado, del más barato al más caro.
    pub order: Vec<u32>,
}

struct Item(f32, u32);

impl PartialEq for Item {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    // al revés, para que el montón entregue el menor coste; el empate lo decide el índice
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

/// Caminos más baratos desde todas las fuentes a la vez. `edge(u, v, longitud, padre_de_u)`
/// devuelve el coste de ir de `u` a `v`; un coste infinito corta la arista. El padre permite
/// penalizar giros. Cada nodo toma la etiqueta de la fuente que lo alcanza más barato.
pub fn shortest(
    g: &Graph,
    sources: &[Source],
    edge: impl Fn(u32, u32, f32, Option<u32>) -> f32,
) -> Paths {
    let n = g.nodes();
    let mut p = Paths {
        cost: vec![f32::INFINITY; n],
        parent: vec![NONE; n],
        label: vec![NONE; n],
        order: Vec::new(),
    };
    let mut heap = BinaryHeap::new();
    for s in sources {
        if (s.node as usize) < n && s.cost < p.cost[s.node as usize] {
            p.cost[s.node as usize] = s.cost;
            p.label[s.node as usize] = s.label;
            heap.push(Item(s.cost, s.node));
        }
    }
    let mut done = vec![false; n];
    while let Some(Item(c, u)) = heap.pop() {
        if done[u as usize] || c > p.cost[u as usize] {
            continue;
        }
        done[u as usize] = true;
        p.order.push(u);
        let par = (p.parent[u as usize] != NONE).then_some(p.parent[u as usize]);
        for (v, l) in g.edges(u) {
            if done[v as usize] {
                continue;
            }
            let nc = c + edge(u, v, l, par);
            if nc < p.cost[v as usize] {
                p.cost[v as usize] = nc;
                p.parent[v as usize] = u;
                p.label[v as usize] = p.label[u as usize];
                heap.push(Item(nc, v));
            }
        }
    }
    p
}

/// Cuánto cuelga de cada nodo: su propio peso más el de todo lo que llega a las fuentes pasando por
/// él. Recorre el orden de asentamiento al revés, así que es lineal.
pub fn flow(paths: &Paths, weight: &[f32]) -> Vec<f32> {
    let mut f = weight.to_vec();
    for &u in paths.order.iter().rev() {
        let par = paths.parent[u as usize];
        if par != NONE {
            f[par as usize] += f[u as usize];
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: u64) -> impl FnMut() -> f32 {
        let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        move || {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((s >> 40) as f32) / (1u64 << 24) as f32
        }
    }

    fn from_edges(n: usize, e: &[(u32, u32, f32)]) -> Graph {
        let mut adj = vec![Vec::new(); n];
        for &(a, b, l) in e {
            adj[a as usize].push((b, l));
            adj[b as usize].push((a, l));
        }
        let mut g = Graph {
            first: vec![0],
            to: vec![],
            len: vec![],
        };
        for a in adj {
            for (b, l) in a {
                g.to.push(b);
                g.len.push(l);
            }
            g.first.push(g.to.len() as u32);
        }
        g
    }

    fn bellman(n: usize, e: &[(u32, u32, f32)], s: u32) -> Vec<f32> {
        let mut d = vec![f32::INFINITY; n];
        d[s as usize] = 0.0;
        for _ in 0..n {
            for &(a, b, l) in e {
                for (x, y) in [(a, b), (b, a)] {
                    if d[x as usize] + l < d[y as usize] {
                        d[y as usize] = d[x as usize] + l;
                    }
                }
            }
        }
        d
    }

    #[test]
    fn costs_match_bellman_ford_on_random_graphs() {
        for seed in 0..20 {
            let mut r = rng(seed);
            let n = 300;
            let e: Vec<(u32, u32, f32)> = (0..900)
                .map(|_| {
                    (
                        (r() * n as f32) as u32 % n as u32,
                        (r() * n as f32) as u32 % n as u32,
                        0.1 + r(),
                    )
                })
                .collect();
            let g = from_edges(n, &e);
            let p = shortest(
                &g,
                &[Source {
                    node: 0,
                    label: 7,
                    cost: 0.0,
                }],
                |_, _, l, _| l,
            );
            let want = bellman(n, &e, 0);
            for i in 0..n {
                assert!(
                    (p.cost[i] - want[i]).abs() < 1e-3
                        || (p.cost[i].is_infinite() && want[i].is_infinite()),
                    "seed {seed} nodo {i}"
                );
                assert_eq!(p.label[i] == NONE, want[i].is_infinite());
            }
        }
    }

    #[test]
    fn unreachable_nodes_have_no_label_and_infinite_cost() {
        let g = from_edges(4, &[(0, 1, 1.0)]);
        let p = shortest(
            &g,
            &[Source {
                node: 0,
                label: 1,
                cost: 0.0,
            }],
            |_, _, l, _| l,
        );
        assert!(p.cost[3].is_infinite() && p.label[3] == NONE && p.parent[3] == NONE);
        assert_eq!(p.order, vec![0, 1]);
    }

    fn star() -> Graph {
        let mut e = Vec::new();
        for a in 0..5u32 {
            let base = 1 + a * 10;
            e.push((0, base, 1.0));
            for k in 0..9 {
                e.push((base + k, base + k + 1, 1.0));
            }
        }
        from_edges(51, &e)
    }

    #[test]
    fn flow_of_a_star_from_its_center_is_51_there_and_1_at_each_tip() {
        let g = star();
        let p = shortest(
            &g,
            &[Source {
                node: 0,
                label: 0,
                cost: 0.0,
            }],
            |_, _, l, _| l,
        );
        let f = flow(&p, &[1.0; 51]);
        assert_eq!((f[0], f[10], f[1]), (51.0, 1.0, 10.0));
    }

    #[test]
    fn the_center_of_a_star_drags_the_other_arms_when_the_source_is_a_tip() {
        let g = star();
        let p = shortest(
            &g,
            &[Source {
                node: 10,
                label: 0,
                cost: 0.0,
            }],
            |_, _, l, _| l,
        );
        assert_eq!(flow(&p, &[1.0; 51])[0], 41.0);
    }

    #[test]
    fn a_turn_penalty_can_change_the_path() {
        let g = from_edges(4, &[(0, 1, 1.0), (1, 3, 1.0), (0, 2, 1.0), (2, 3, 1.5)]);
        let p = shortest(
            &g,
            &[Source {
                node: 0,
                label: 0,
                cost: 0.0,
            }],
            |u, v, l, par| {
                if u == 1 && v == 3 && par == Some(0) {
                    l + 5.0
                } else {
                    l
                }
            },
        );
        assert_eq!(p.parent[3], 2);
    }

    #[test]
    fn the_knn_graph_is_symmetric_and_independent_of_threads()
    -> Result<(), rayon::ThreadPoolBuildError> {
        let mut r = rng(5);
        let pts: Vec<[f32; 3]> = (0..2000)
            .map(|_| [r() * 5.0, r() * 5.0, r() * 5.0])
            .collect();
        let t = KdTree::new(&pts);
        let g = knn_graph(&pts, &t, 8, 1.0);
        for i in 0..2000u32 {
            for (j, l) in g.edges(i) {
                assert!(g.edges(j).any(|e| e.0 == i && (e.1 - l).abs() < 1e-6));
            }
        }
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build()?;
        let g1 = one.install(|| knn_graph(&pts, &t, 8, 1.0));
        assert_eq!((g.first, g.to), (g1.first, g1.to));
        Ok(())
    }

    #[test]
    #[ignore = "medida: cargo test --release -p hipso-core --lib -- graph_speed --ignored --nocapture"]
    fn graph_speed() {
        let mut r = rng(9);
        let pts: Vec<[f32; 3]> = (0..5_000_000)
            .map(|_| [r() * 20.0, r() * 20.0, r() * 20.0])
            .collect();
        let t0 = std::time::Instant::now();
        let t = KdTree::new(&pts);
        let g = knn_graph(&pts, &t, 10, 1.0);
        let t1 = t0.elapsed();
        let src: Vec<Source> = (0..1000)
            .map(|i| Source {
                node: i,
                label: i,
                cost: 0.0,
            })
            .collect();
        let p = shortest(&g, &src, |_, _, l, _| l * l * l);
        let f = flow(&p, &vec![1.0; pts.len()]);
        println!(
            "grafo {t1:?}, caminos y flujo {:?}, aristas {}, alcanzados {} ({})",
            t0.elapsed() - t1,
            g.to.len(),
            p.order.len(),
            f[0]
        );
    }
}

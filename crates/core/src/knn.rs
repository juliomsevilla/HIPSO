//! Árbol k-d de puntos 3D para buscar vecinos más próximos y por radio (Bentley, 1975).

/// Puntos por hoja: por debajo de esto, recorrer una hoja entera cuesta menos que bajar un nivel más.
const LEAF: usize = 16;

#[derive(Clone, Copy)]
struct Node {
    /// Eje de corte (0, 1, 2) o 3 en una hoja.
    axis: u8,
    split: f32,
    /// Rango `[lo, hi)` de puntos si es hoja; índices de los hijos izquierdo y derecho si no.
    a: u32,
    b: u32,
}

pub struct KdTree {
    /// Puntos reordenados por hojas, para recorrerlos seguidos en memoria.
    pts: Vec<[f32; 3]>,
    /// Índice original de cada punto reordenado.
    ids: Vec<u32>,
    nodes: Vec<Node>,
}

fn d2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}

impl KdTree {
    pub fn new(pts: &[[f32; 3]]) -> Self {
        let mut items: Vec<(u32, [f32; 3])> = pts
            .iter()
            .copied()
            .enumerate()
            .map(|(i, p)| (i as u32, p))
            .collect();
        let mut nodes = Vec::with_capacity(2 * pts.len() / LEAF + 2);
        if !items.is_empty() {
            let n = items.len();
            build(&mut items, 0, n, &mut nodes);
        }
        let (ids, pts) = items.into_iter().unzip();
        Self { pts, ids, nodes }
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// Los `k` puntos más cercanos a `q` que distan como mucho `max_dist`, por distancia al
    /// cuadrado y después por índice. El propio punto cuenta si está en el árbol.
    pub fn nearest(&self, q: [f32; 3], k: usize, max_dist: f32, out: &mut Vec<(f32, u32)>) {
        out.clear();
        if self.nodes.is_empty() || k == 0 {
            return;
        }
        let mut worst = max_dist * max_dist;
        self.knn(0, q, k, &mut worst, out);
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    }

    /// Todos los puntos a distancia `r` o menos de `q`, ordenados como en [`nearest`].
    pub fn within(&self, q: [f32; 3], r: f32, out: &mut Vec<(f32, u32)>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        self.radius(0, q, r * r, out);
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    }

    fn knn(&self, n: usize, q: [f32; 3], k: usize, worst: &mut f32, out: &mut Vec<(f32, u32)>) {
        let node = self.nodes[n];
        if node.axis == 3 {
            for i in node.a as usize..node.b as usize {
                let d = d2(q, self.pts[i]);
                if d <= *worst {
                    push_k(out, (d, self.ids[i]), k, worst);
                }
            }
            return;
        }
        let diff = q[node.axis as usize] - node.split;
        let (near, far) = if diff <= 0.0 {
            (node.a, node.b)
        } else {
            (node.b, node.a)
        };
        self.knn(near as usize, q, k, worst, out);
        // el otro lado solo puede aportar si el plano de corte está dentro del radio actual
        if diff * diff <= *worst {
            self.knn(far as usize, q, k, worst, out);
        }
    }

    fn radius(&self, n: usize, q: [f32; 3], r2: f32, out: &mut Vec<(f32, u32)>) {
        let node = self.nodes[n];
        if node.axis == 3 {
            for i in node.a as usize..node.b as usize {
                let d = d2(q, self.pts[i]);
                if d <= r2 {
                    out.push((d, self.ids[i]));
                }
            }
            return;
        }
        let diff = q[node.axis as usize] - node.split;
        if diff <= 0.0 || diff * diff <= r2 {
            self.radius(node.a as usize, q, r2, out);
        }
        if diff > 0.0 || diff * diff <= r2 {
            self.radius(node.b as usize, q, r2, out);
        }
    }
}

/// Mantiene en `out` los `k` mejores; cuando está lleno, `worst` pasa a ser la mayor distancia que
/// contiene, para podar la búsqueda.
fn push_k(out: &mut Vec<(f32, u32)>, item: (f32, u32), k: usize, worst: &mut f32) {
    if out.len() < k {
        out.push(item);
    } else if let Some(m) = (0..out.len())
        .max_by(|&i, &j| out[i].0.total_cmp(&out[j].0).then(out[i].1.cmp(&out[j].1)))
        .filter(|&m| (item.0, item.1) < (out[m].0, out[m].1))
    {
        out[m] = item;
    }
    if out.len() == k {
        // un empate en el borde del radio puede entrar por índice: se conserva el cierre
        *worst = out.iter().map(|o| o.0).fold(0.0, f32::max);
    }
}

fn build(items: &mut [(u32, [f32; 3])], lo: usize, hi: usize, nodes: &mut Vec<Node>) -> usize {
    let me = nodes.len();
    nodes.push(Node {
        axis: 3,
        split: 0.0,
        a: lo as u32,
        b: hi as u32,
    });
    if hi - lo <= LEAF {
        return me;
    }
    let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (_, p) in &items[lo..hi] {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    let axis = (0..3)
        .max_by(|&i, &j| (mx[i] - mn[i]).total_cmp(&(mx[j] - mn[j])))
        .unwrap_or(0);
    let mid = lo + (hi - lo) / 2;
    items[lo..hi].select_nth_unstable_by(mid - lo, |a, b| a.1[axis].total_cmp(&b.1[axis]));
    let split = items[mid].1[axis];
    let left = build(items, lo, mid, nodes);
    let right = build(items, mid, hi, nodes);
    nodes[me] = Node {
        axis: axis as u8,
        split,
        a: left as u32,
        b: right as u32,
    };
    me
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(n: usize, seed: u64, flat: bool) -> Vec<[f32; 3]> {
        let mut s = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mut next = || {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((s >> 40) as f32) / (1u64 << 24) as f32 * 10.0
        };
        (0..n)
            .map(|_| [next(), next(), if flat { 0.0 } else { next() }])
            .collect()
    }

    fn brute(pts: &[[f32; 3]], q: [f32; 3], k: usize, max: f32) -> Vec<(f32, u32)> {
        let mut v: Vec<(f32, u32)> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| (d2(q, *p), i as u32))
            .filter(|d| d.0 <= max * max)
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        v.truncate(k);
        v
    }

    #[test]
    fn matches_the_exhaustive_search_for_any_k() {
        let mut out = Vec::new();
        for seed in 0..20 {
            let pts = cloud(5000, seed, seed % 5 == 0);
            let t = KdTree::new(&pts);
            for qi in (0..5000).step_by(397) {
                for k in [1, 10, 80] {
                    t.nearest(pts[qi], k, f32::MAX.sqrt(), &mut out);
                    assert_eq!(
                        out,
                        brute(&pts, pts[qi], k, f32::MAX.sqrt()),
                        "seed {seed} k {k}"
                    );
                }
                t.within(pts[qi], 0.5, &mut out);
                assert_eq!(out, brute(&pts, pts[qi], usize::MAX, 0.5));
            }
        }
    }

    #[test]
    fn repeated_points_empty_and_oversized_k_are_handled() {
        let mut out = Vec::new();
        let t = KdTree::new(&[]);
        t.nearest([0.0; 3], 5, 1.0, &mut out);
        assert!(out.is_empty());
        let pts = vec![[1.0, 1.0, 1.0]; 40];
        let t = KdTree::new(&pts);
        t.nearest([1.0; 3], 100, 1.0, &mut out);
        assert_eq!(out.len(), 40);
        assert!(out.windows(2).all(|w| w[0].1 < w[1].1));
        t.nearest([1.0; 3], 5, 1.0, &mut out);
        assert_eq!(
            out.iter().map(|o| o.1).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4]
        );
    }

    #[test]
    #[ignore = "medida de rendimiento: cargo test --release -- --ignored knn_speed --nocapture"]
    fn knn_speed() {
        let pts = cloud(5_000_000, 3, false);
        let t0 = std::time::Instant::now();
        let t = KdTree::new(&pts);
        let build = t0.elapsed();
        use rayon::prelude::*;
        let t1 = std::time::Instant::now();
        let n: usize = pts
            .par_iter()
            .map_init(Vec::new, |out, p| {
                t.nearest(*p, 10, 1.0, out);
                out.len()
            })
            .sum();
        println!(
            "construir {build:?}, 5 M consultas k=10 {:?} ({n})",
            t1.elapsed()
        );
    }

    #[test]
    fn max_distance_limits_the_result() {
        let pts = cloud(1000, 7, false);
        let t = KdTree::new(&pts);
        let mut out = Vec::new();
        t.nearest(pts[0], 50, 0.3, &mut out);
        assert!(out.iter().all(|o| o.0 <= 0.09 + 1e-6));
        assert_eq!(out, brute(&pts, pts[0], 50, 0.3));
    }
}

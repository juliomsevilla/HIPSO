//! Límites de clase para colorear por intervalos: iguales, cuantiles, rupturas naturales (Jenks),
//! desviación típica y cabeza/cola.
//!
//! Todos devuelven `clases + 1` límites crecientes `[mín, …, máx]`. Un valor igual a un límite
//! interior cae en la clase de arriba, igual que hace el coloreado de la interfaz.
//!
//! Referencias: Jenks, G. F. (1967), «The data model concept in statistical mapping»,
//! *International Yearbook of Cartography* 7; Fisher, W. D. (1958), «On grouping for maximum
//! homogeneity», *JASA* 53(284); Jiang, B. (2013), «Head/tail breaks: a new classification scheme
//! for data with a heavy-tailed distribution», *The Professional Geographer* 65(3).

/// Cómo se reparten los valores en clases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Method {
    #[default]
    Equal,
    Quantile,
    Jenks,
    StdDev,
    HeadTail,
    /// Los límites los escribe la persona: no se recalculan.
    Manual,
}

impl Method {
    pub const ALL: [Method; 6] = [
        Method::Equal,
        Method::Quantile,
        Method::Jenks,
        Method::StdDev,
        Method::HeadTail,
        Method::Manual,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Method::Equal => "Intervalos iguales",
            Method::Quantile => "Cuantiles",
            Method::Jenks => "Rupturas naturales (Jenks)",
            Method::StdDev => "Desviación típica",
            Method::HeadTail => "Cabeza/cola",
            Method::Manual => "Manual",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Method::Equal => "equal",
            Method::Quantile => "quantile",
            Method::Jenks => "jenks",
            Method::StdDev => "stddev",
            Method::HeadTail => "headtail",
            Method::Manual => "manual",
        }
    }

    pub fn from_key(s: &str) -> Option<Method> {
        Method::ALL.into_iter().find(|m| m.key() == s)
    }

    /// El número de clases lo decide la distribución y no la persona.
    pub fn sets_own_count(self) -> bool {
        matches!(self, Method::StdDev | Method::HeadTail)
    }
}

/// Más clases que esto no se distinguen en ninguna rampa.
pub const MAX_CLASSES: usize = 12;
/// Tope de clases de la desviación típica, que sale del rango y no de la petición.
const MAX_STDDEV_CLASSES: usize = 24;
/// Con más valores distintos que esto Jenks trabaja sobre una muestra de cuantiles: el coste crece
/// con el cuadrado de los valores y diez mil bastan para que los límites no se muevan.
const JENKS_SAMPLE: usize = 10_000;
/// Fracción máxima de valores en la cabeza para seguir partiendo (Jiang 2013).
const HEAD_SHARE: f64 = 0.4;

/// Calcula los límites. `sorted` debe estar ordenado, sin NaN. `n` son las clases pedidas y
/// `sd_step` el ancho del intervalo en desviaciones típicas (solo para `StdDev`).
/// `Manual` devuelve vacío: sus límites no salen de los datos.
pub fn breaks(method: Method, sorted: &[f64], n: usize, sd_step: f64) -> Vec<f64> {
    if sorted.is_empty() {
        return Vec::new();
    }
    let n = n.clamp(2, MAX_CLASSES);
    match method {
        Method::Equal => equal(sorted[0], sorted[sorted.len() - 1], n),
        Method::Quantile => quantile(sorted, n),
        Method::Jenks => jenks(sorted, n),
        Method::StdDev => std_dev(sorted, sd_step),
        Method::HeadTail => head_tail(sorted),
        Method::Manual => Vec::new(),
    }
}

pub fn equal(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|k| lo + (hi - lo) * k as f64 / n as f64)
        .collect()
}

pub fn quantile(sorted: &[f64], n: usize) -> Vec<f64> {
    let last = sorted.len() - 1;
    (0..=n).map(|k| sorted[(k * last) / n]).collect()
}

/// Rupturas naturales: la partición en `n` clases de menor suma de cuadrados dentro de cada
/// clase, exacta (programación dinámica de Fisher con la optimización de dividir y vencer).
pub fn jenks(sorted: &[f64], n: usize) -> Vec<f64> {
    let mut v: Vec<f64> = sorted.to_vec();
    v.dedup();
    if v.len() <= n {
        // menos valores distintos que clases: cada valor su clase
        let mut b = v.clone();
        if b.len() < 2 {
            b.push(b[0]);
        }
        return b;
    }
    if v.len() > JENKS_SAMPLE {
        let last = v.len() - 1;
        v = (0..JENKS_SAMPLE)
            .map(|k| v[(k * last) / (JENKS_SAMPLE - 1)])
            .collect();
        v.dedup();
    }
    let m = v.len();
    let mut s1 = vec![0.0; m + 1];
    let mut s2 = vec![0.0; m + 1];
    for (i, x) in v.iter().enumerate() {
        s1[i + 1] = s1[i] + x;
        s2[i + 1] = s2[i] + x * x;
    }
    // suma de cuadrados de v[i..=j]
    let cost = |i: usize, j: usize| -> f64 {
        let cnt = (j - i + 1) as f64;
        let s = s1[j + 1] - s1[i];
        (s2[j + 1] - s2[i] - s * s / cnt).max(0.0)
    };
    // prev[j] = coste mínimo de partir v[0..=j] en k-1 clases
    let mut prev: Vec<f64> = (0..m).map(|j| cost(0, j)).collect();
    // from[k][j] = primer índice de la última clase al partir v[0..=j] en k+1 clases
    let mut from: Vec<Vec<usize>> = vec![vec![0; m]; n];
    for k in 1..n {
        let mut cur = vec![f64::INFINITY; m];
        solve_row(k, m, &prev, &cost, &mut cur, &mut from[k]);
        prev = cur;
    }
    let mut starts = vec![0usize; n];
    let mut end = m - 1;
    for k in (0..n).rev() {
        let s = if k == 0 { 0 } else { from[k][end] };
        starts[k] = s;
        if s == 0 {
            break;
        }
        end = s - 1;
    }
    let mut b = Vec::with_capacity(n + 1);
    b.push(v[0]);
    for &s in &starts[1..] {
        b.push(v[s]);
    }
    b.push(v[m - 1]);
    b
}

/// Rellena una fila de la programación dinámica: `cur[j] = min_i prev[i-1] + cost(i, j)` con
/// `i` entre `k` y `j`. El óptimo `i` crece con `j`, lo que permite dividir y vencer.
fn solve_row(
    k: usize,
    m: usize,
    prev: &[f64],
    cost: &dyn Fn(usize, usize) -> f64,
    cur: &mut [f64],
    from: &mut [usize],
) {
    fn rec(
        lo: usize,
        hi: usize,
        opt_lo: usize,
        opt_hi: usize,
        prev: &[f64],
        cost: &dyn Fn(usize, usize) -> f64,
        cur: &mut [f64],
        from: &mut [usize],
    ) {
        if lo > hi {
            return;
        }
        let mid = (lo + hi) / 2;
        let mut best = f64::INFINITY;
        let mut at = opt_lo;
        for i in opt_lo..=opt_hi.min(mid) {
            let c = prev[i - 1] + cost(i, mid);
            if c < best {
                best = c;
                at = i;
            }
        }
        cur[mid] = best;
        from[mid] = at;
        if mid > lo {
            rec(lo, mid - 1, opt_lo, at, prev, cost, cur, from);
        }
        rec(mid + 1, hi, at, opt_hi, prev, cost, cur, from);
    }
    rec(k, m - 1, k, m - 1, prev, cost, cur, from);
}

/// Intervalos de `step` desviaciones típicas alrededor de la media, recortados al rango. Si salen
/// demasiados, el paso se duplica hasta que quepan.
pub fn std_dev(sorted: &[f64], step: f64) -> Vec<f64> {
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    let n = sorted.len() as f64;
    let mean = sorted.iter().sum::<f64>() / n;
    let sd = (sorted.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
    if !(sd > 0.0) || !(step > 0.0) {
        return vec![lo, hi];
    }
    let mut w = step * sd;
    loop {
        // se centra la clase del medio en la media: los límites caen en media ± (j + ½)·w
        let first = ((lo - mean) / w - 0.5).ceil();
        let mut b = vec![lo];
        let mut j = first;
        loop {
            let x = mean + (j + 0.5) * w;
            if x >= hi {
                break;
            }
            if x > lo {
                b.push(x);
            }
            j += 1.0;
        }
        b.push(hi);
        if b.len() - 1 <= MAX_STDDEV_CLASSES {
            return b;
        }
        w *= 2.0;
    }
}

/// Cabeza/cola: se parte por la media mientras los valores por encima de ella sean una minoría
/// (menos del 40 %). Sirve para distribuciones de cola larga.
pub fn head_tail(sorted: &[f64]) -> Vec<f64> {
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    let mut b = vec![lo];
    let mut head = sorted;
    while b.len() < MAX_CLASSES {
        let mean = head.iter().sum::<f64>() / head.len() as f64;
        let cut = head.partition_point(|x| *x <= mean);
        let upper = &head[cut..];
        if upper.is_empty() || mean <= *b.last().unwrap_or(&lo) || mean >= hi {
            break;
        }
        b.push(mean);
        if (upper.len() as f64) / (head.len() as f64) >= HEAD_SHARE {
            break;
        }
        head = upper;
    }
    b.push(hi);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_and_quantile_cover_the_range() {
        let v = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        assert_eq!(equal(0.0, 10.0, 5), vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        let q = quantile(&v, 2);
        assert_eq!(q, vec![1.0, 5.0, 10.0]);
    }

    #[test]
    fn jenks_separates_obvious_groups() {
        let mut v = vec![1.0, 1.1, 1.2, 0.9, 10.0, 10.2, 9.8, 10.1, 50.0, 51.0, 49.5];
        v.sort_by(f64::total_cmp);
        let b = jenks(&v, 3);
        assert_eq!(b.len(), 4);
        assert_eq!(b[0], 0.9);
        assert_eq!(b[3], 51.0);
        // el segundo grupo empieza en 9,8 y el tercero en 49,5
        assert_eq!(b[1], 9.8);
        assert_eq!(b[2], 49.5);
    }

    #[test]
    fn jenks_matches_brute_force() {
        let v: Vec<f64> = [
            3.0, 4.0, 4.5, 8.0, 9.0, 9.5, 10.0, 20.0, 21.0, 35.0, 36.0, 60.0,
        ]
        .into_iter()
        .collect();
        let n = 4;
        let b = jenks(&v, n);
        let cost = |from: usize, to: usize| {
            let s = &v[from..to];
            let m = s.iter().sum::<f64>() / s.len() as f64;
            s.iter().map(|x| (x - m).powi(2)).sum::<f64>()
        };
        let mut best = f64::INFINITY;
        let m = v.len();
        for a in 1..m {
            for b2 in a + 1..m {
                for c in b2 + 1..m {
                    let t = cost(0, a) + cost(a, b2) + cost(b2, c) + cost(c, m);
                    best = best.min(t);
                }
            }
        }
        let got: f64 = (0..n)
            .map(|k| {
                let lo = v.partition_point(|x| *x < b[k]);
                let hi = if k + 1 == n {
                    m
                } else {
                    v.partition_point(|x| *x < b[k + 1])
                };
                cost(lo, hi)
            })
            .sum();
        assert!((got - best).abs() < 1e-9, "{got} frente a {best}");
    }

    #[test]
    fn jenks_with_fewer_distinct_values_than_classes() {
        let b = jenks(&[2.0, 2.0, 5.0, 5.0], 4);
        assert_eq!(b, vec![2.0, 5.0]);
    }

    #[test]
    fn std_dev_centres_a_class_on_the_mean() {
        let v: Vec<f64> = (0..101).map(|i| f64::from(i) / 10.0).collect();
        let b = std_dev(&v, 1.0);
        let mean = 5.0;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        assert!(b.iter().any(|x| (x - (mean - 0.5 * sd)).abs() < 1e-9));
        assert!(b.iter().any(|x| (x - (mean + 0.5 * sd)).abs() < 1e-9));
        assert_eq!(b[0], 0.0);
        assert_eq!(b[b.len() - 1], 10.0);
    }

    #[test]
    fn head_tail_on_a_power_law() {
        // cola larga: 1/k
        let mut v: Vec<f64> = (1..=1000).map(|k| 1000.0 / f64::from(k)).collect();
        v.sort_by(f64::total_cmp);
        let b = head_tail(&v);
        assert!(b.len() >= 4, "{b:?}");
        assert!(b.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(b[b.len() - 1], 1000.0);
    }

    #[test]
    fn method_keys_round_trip() {
        for m in Method::ALL {
            assert_eq!(Method::from_key(m.key()), Some(m));
        }
    }
}

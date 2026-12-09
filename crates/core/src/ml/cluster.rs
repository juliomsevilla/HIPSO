//! Agrupación sin supervisar: k-medias (Lloyd 1982, con la siembra de Arthur y Vassilvitskii 2007) e
//! ISODATA (Ball y Hall 1965), que parte de k-medias y divide o une grupos para ajustar su número.
//!
//! Los grupos se aprenden de una muestra de píxeles estandarizados y después se asigna cada píxel
//! del ráster al centro más cercano, de modo que el coste no crece con la superficie más que en la
//! asignación.

use rayon::prelude::*;

use super::Rng;
use crate::json::Json;
use crate::{Error, Result, check_cancel};

/// Media y desviación de cada variable. Sin estandarizar, una banda con valores grandes decidiría
/// sola los grupos.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaler {
    pub mean: Vec<f32>,
    pub std: Vec<f32>,
}

impl Scaler {
    pub fn fit(x: &[f32], p: usize) -> Self {
        let mut mean = vec![0f32; p];
        let mut std = vec![1f32; p];
        for f in 0..p {
            let (mut n, mut s, mut s2) = (0f64, 0f64, 0f64);
            for r in x.chunks(p) {
                let v = f64::from(r[f]);
                if !v.is_nan() {
                    n += 1.0;
                    s += v;
                    s2 += v * v;
                }
            }
            if n > 0.0 {
                let m = s / n;
                mean[f] = m as f32;
                let sd = (s2 / n - m * m).max(0.0).sqrt();
                // una variable constante no separa nada: se deja con desviación 1
                std[f] = if sd > 1e-12 { sd as f32 } else { 1.0 };
            }
        }
        Scaler { mean, std }
    }

    pub fn apply(&self, row: &[f32], out: &mut [f32]) {
        for f in 0..row.len() {
            out[f] = (row[f] - self.mean[f]) / self.std[f];
        }
    }
}

#[derive(Clone, Debug)]
pub struct Clusters {
    pub p: usize,
    /// `k × p`, en el espacio estandarizado.
    pub centroids: Vec<f32>,
    pub sizes: Vec<u64>,
    /// Suma de las distancias al cuadrado de la muestra a su centro.
    pub inertia: f64,
}

#[inline]
fn dist2(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

impl Clusters {
    pub fn k(&self) -> usize {
        self.centroids.len() / self.p.max(1)
    }

    /// El grupo más cercano a una fila ya estandarizada y la distancia al cuadrado.
    pub fn nearest(&self, row: &[f32]) -> (usize, f32) {
        let mut best = (0usize, f32::INFINITY);
        for (c, ctr) in self.centroids.chunks(self.p).enumerate() {
            let d = dist2(row, ctr);
            if d < best.1 {
                best = (c, d);
            }
        }
        best
    }
}

/// Siembra k-means++: cada centro nuevo se elige con probabilidad proporcional al cuadrado de la
/// distancia al más cercano ya elegido.
fn seed(x: &[f32], p: usize, k: usize, rng: &mut Rng) -> Vec<f32> {
    let n = x.len() / p;
    let mut c = Vec::with_capacity(k * p);
    let first = rng.below(n);
    c.extend_from_slice(&x[first * p..(first + 1) * p]);
    let mut d: Vec<f32> = x.par_chunks(p).map(|r| dist2(r, &c[..p])).collect();
    while c.len() < k * p {
        let total: f64 = d.iter().map(|&v| f64::from(v)).sum();
        let pick = if total > 0.0 {
            let mut t = rng.unit() * total;
            let mut at = n - 1;
            for (i, &v) in d.iter().enumerate() {
                t -= f64::from(v);
                if t <= 0.0 {
                    at = i;
                    break;
                }
            }
            at
        } else {
            rng.below(n)
        };
        let start = c.len();
        c.extend_from_slice(&x[pick * p..(pick + 1) * p]);
        let new = c[start..].to_vec();
        d.par_iter_mut().zip(x.par_chunks(p)).for_each(|(dv, r)| {
            *dv = dv.min(dist2(r, &new));
        });
    }
    c
}

/// Algoritmo de Lloyd desde unos centros iniciales.
fn lloyd(x: &[f32], p: usize, mut c: Vec<f32>, iters: usize) -> Result<Clusters> {
    let n = x.len() / p;
    let k = c.len() / p;
    let mut labels = vec![u32::MAX; n];
    let mut dists = vec![0f32; n];
    let mut sizes = vec![0u64; k];
    for _ in 0..iters.max(1) {
        check_cancel()?;
        let cl = Clusters {
            p,
            centroids: c.clone(),
            sizes: Vec::new(),
            inertia: 0.0,
        };
        let changed: usize = labels
            .par_iter_mut()
            .zip(dists.par_iter_mut())
            .zip(x.par_chunks(p))
            .map(|((l, d), r)| {
                let (g, dd) = cl.nearest(r);
                *d = dd;
                let moved = *l != g as u32;
                *l = g as u32;
                usize::from(moved)
            })
            .sum();
        let (sums, counts) = labels
            .par_iter()
            .zip(x.par_chunks(p))
            .fold(
                || (vec![0f64; k * p], vec![0u64; k]),
                |(mut s, mut n), (&l, r)| {
                    for f in 0..p {
                        s[l as usize * p + f] += f64::from(r[f]);
                    }
                    n[l as usize] += 1;
                    (s, n)
                },
            )
            .reduce(
                || (vec![0f64; k * p], vec![0u64; k]),
                |(mut a, mut an), (b, bn)| {
                    for (x, y) in a.iter_mut().zip(b) {
                        *x += y;
                    }
                    for (x, y) in an.iter_mut().zip(bn) {
                        *x += y;
                    }
                    (a, an)
                },
            );
        sizes = counts;
        for g in 0..k {
            if sizes[g] > 0 {
                for f in 0..p {
                    c[g * p + f] = (sums[g * p + f] / sizes[g] as f64) as f32;
                }
            } else if let Some((far, _)) =
                dists.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))
            {
                // un grupo vacío se recoloca en la muestra peor representada
                c[g * p..(g + 1) * p].copy_from_slice(&x[far * p..(far + 1) * p]);
            }
        }
        if changed * 10_000 <= n {
            break;
        }
    }
    let cl = Clusters {
        p,
        centroids: c,
        sizes: Vec::new(),
        inertia: 0.0,
    };
    let (counts, inertia) = x
        .par_chunks(p)
        .map(|r| {
            let (g, d) = cl.nearest(r);
            (g, f64::from(d))
        })
        .fold(
            || (vec![0u64; k], 0f64),
            |(mut n, s), (g, d)| {
                n[g] += 1;
                (n, s + d)
            },
        )
        .reduce(
            || (vec![0u64; k], 0f64),
            |(mut a, s), (b, t)| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x += y;
                }
                (a, s + t)
            },
        );
    let _ = sizes;
    Ok(Clusters {
        p,
        centroids: cl.centroids,
        sizes: counts,
        inertia,
    })
}

/// k-medias sobre filas ya estandarizadas, con el mejor de `starts` sembrados.
pub fn kmeans(
    x: &[f32],
    p: usize,
    k: usize,
    starts: usize,
    iters: usize,
    seed_value: u64,
) -> Result<Clusters> {
    let n = x.len() / p.max(1);
    if p == 0 || k < 2 || n < k {
        return Err(Error::Param(
            "k-medias necesita al menos 2 grupos y más muestras que grupos".into(),
        ));
    }
    let mut rng = Rng(seed_value);
    let mut best: Option<Clusters> = None;
    for _ in 0..starts.max(1) {
        let c = lloyd(x, p, seed(x, p, k, &mut rng), iters)?;
        if best.as_ref().is_none_or(|b| c.inertia < b.inertia) {
            best = Some(c);
        }
    }
    best.ok_or_else(|| Error::Param("sin grupos".into()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct IsodataParams {
    pub k_start: usize,
    pub k_min: usize,
    pub k_max: usize,
    pub iters: usize,
    /// Menor número de muestras de un grupo; por debajo se deshace.
    pub min_size: usize,
    /// Un grupo se divide cuando su mayor desviación por variable pasa de esto (en desviaciones de
    /// la muestra entera).
    pub split_std: f32,
    /// Dos grupos se unen cuando la distancia entre sus centros, dividida por la raíz del número de
    /// variables, es menor que esto.
    pub merge_dist: f32,
    pub seed: u64,
}

impl Default for IsodataParams {
    fn default() -> Self {
        Self {
            k_start: 8,
            k_min: 4,
            k_max: 16,
            iters: 20,
            min_size: 20,
            split_std: 0.6,
            merge_dist: 0.4,
            seed: 1,
        }
    }
}

/// ISODATA: tras asignar y recalcular los centros, deshace los grupos pequeños, divide los
/// dispersos si faltan grupos y une los cercanos si sobran, hasta que nada cambia o se agotan las
/// vueltas.
pub fn isodata(x: &[f32], p: usize, prm: &IsodataParams) -> Result<Clusters> {
    if prm.k_min < 2 || prm.k_max < prm.k_min || prm.k_start < 2 {
        return Err(Error::Param(
            "ISODATA necesita 2 ≤ mínimo ≤ máximo de grupos y al menos 2 de partida".into(),
        ));
    }
    let n = x.len() / p.max(1);
    let k0 = prm.k_start.clamp(prm.k_min, prm.k_max);
    if p == 0 || n < k0 {
        return Err(Error::Param("hay menos muestras que grupos".into()));
    }
    let mut rng = Rng(prm.seed);
    let mut cl = lloyd(x, p, seed(x, p, k0, &mut rng), 10)?;
    let mut quiet = 0;
    for it in 0..prm.iters.max(1) {
        check_cancel()?;
        let k = cl.k();
        let mut c = cl.centroids.clone();
        let mut keep: Vec<bool> = cl
            .sizes
            .iter()
            .map(|&s| s as usize >= prm.min_size)
            .collect();
        if keep.iter().filter(|&&v| v).count() < 2 {
            keep = vec![true; k];
        }
        let mut changed = keep.iter().any(|&v| !v);
        let live: Vec<usize> = (0..k).filter(|&g| keep[g]).collect();
        let mut centers: Vec<Vec<f32>> = live
            .iter()
            .map(|&g| c[g * p..(g + 1) * p].to_vec())
            .collect();
        let mut sizes: Vec<u64> = live.iter().map(|&g| cl.sizes[g]).collect();
        // con pocos grupos se divide, con muchos se unen, y entre medias se alterna
        let split = centers.len() <= prm.k_min || (centers.len() < prm.k_max && it % 2 == 1);
        if split {
            // desviación de cada grupo por variable
            let k2 = centers.len();
            let cur = Clusters {
                p,
                centroids: centers.concat(),
                sizes: sizes.clone(),
                inertia: 0.0,
            };
            let (sq, cnt) = x
                .par_chunks(p)
                .fold(
                    || (vec![0f64; k2 * p], vec![0u64; k2]),
                    |(mut s, mut n), r| {
                        let (g, _) = cur.nearest(r);
                        for f in 0..p {
                            s[g * p + f] += f64::from(r[f] - cur.centroids[g * p + f]).powi(2);
                        }
                        n[g] += 1;
                        (s, n)
                    },
                )
                .reduce(
                    || (vec![0f64; k2 * p], vec![0u64; k2]),
                    |(mut a, mut an), (b, bn)| {
                        for (x, y) in a.iter_mut().zip(b) {
                            *x += y;
                        }
                        for (x, y) in an.iter_mut().zip(bn) {
                            *x += y;
                        }
                        (a, an)
                    },
                );
            let mut added = Vec::new();
            for g in 0..k2 {
                if centers.len() + added.len() / 2 >= prm.k_max || cnt[g] < 2 * prm.min_size as u64
                {
                    continue;
                }
                let sd: Vec<f64> = (0..p)
                    .map(|f| (sq[g * p + f] / cnt[g] as f64).sqrt())
                    .collect();
                let (fmax, smax) = sd
                    .iter()
                    .copied()
                    .enumerate()
                    .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
                if smax as f32 > prm.split_std {
                    let mut lo = centers[g].clone();
                    let mut hi = centers[g].clone();
                    lo[fmax] -= (smax * 0.5) as f32;
                    hi[fmax] += (smax * 0.5) as f32;
                    centers[g] = lo;
                    added.extend(hi);
                    changed = true;
                }
            }
            for c in added.chunks(p) {
                centers.push(c.to_vec());
                sizes.push(0);
            }
        } else {
            // se unen los pares más próximos, uno por cada grupo, para no encadenar uniones
            let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
            for a in 0..centers.len() {
                for b in a + 1..centers.len() {
                    let d = (dist2(&centers[a], &centers[b]) / p as f32).sqrt();
                    if d < prm.merge_dist {
                        pairs.push((d, a, b));
                    }
                }
            }
            pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut used = vec![false; centers.len()];
            let mut dead = vec![false; centers.len()];
            for (_, a, b) in pairs {
                if used[a]
                    || used[b]
                    || centers.len() - dead.iter().filter(|&&d| d).count() <= prm.k_min
                {
                    continue;
                }
                let (wa, wb) = (sizes[a].max(1) as f32, sizes[b].max(1) as f32);
                for f in 0..p {
                    centers[a][f] = (centers[a][f] * wa + centers[b][f] * wb) / (wa + wb);
                }
                sizes[a] += sizes[b];
                dead[b] = true;
                used[a] = true;
                used[b] = true;
                changed = true;
            }
            let mut i = 0;
            centers.retain(|_| {
                i += 1;
                !dead[i - 1]
            });
        }
        c = centers.concat();
        cl = lloyd(x, p, c, 5)?;
        // como se alterna, hace falta una vuelta de dividir y otra de unir sin cambios para parar
        quiet = if changed { 0 } else { quiet + 1 };
        if quiet >= 2 {
            break;
        }
    }
    Ok(cl)
}

/// Índice de Calinski–Harabasz: dispersión entre grupos entre la de dentro (mayor es mejor).
pub fn calinski_harabasz(x: &[f32], p: usize, cl: &Clusters) -> f64 {
    let n = x.len() / p.max(1);
    let k = cl.k();
    if k < 2 || n <= k {
        return f64::NAN;
    }
    let mut mean = vec![0f64; p];
    for r in x.chunks(p) {
        for f in 0..p {
            mean[f] += f64::from(r[f]);
        }
    }
    for m in &mut mean {
        *m /= n as f64;
    }
    let between: f64 = (0..k)
        .map(|g| {
            let d: f64 = (0..p)
                .map(|f| (f64::from(cl.centroids[g * p + f]) - mean[f]).powi(2))
                .sum();
            cl.sizes[g] as f64 * d
        })
        .sum();
    (between / (k - 1) as f64) / (cl.inertia / (n - k) as f64).max(1e-300)
}

/// Silueta media (Rousseeuw 1987) de una submuestra de hasta `max` filas: cuánto más cerca está cada
/// una de su grupo que del siguiente más próximo (de −1 a 1).
pub fn silhouette(x: &[f32], p: usize, cl: &Clusters, max: usize) -> f64 {
    let n = x.len() / p.max(1);
    let step = (n / max.max(1)).max(1);
    let idx: Vec<usize> = (0..n).step_by(step).collect();
    let lab: Vec<usize> = idx
        .iter()
        .map(|&i| cl.nearest(&x[i * p..(i + 1) * p]).0)
        .collect();
    let k = cl.k();
    let s: Vec<f64> = (0..idx.len())
        .into_par_iter()
        .filter_map(|a| {
            let mut sum = vec![0f64; k];
            let mut cnt = vec![0u64; k];
            for b in 0..idx.len() {
                if a != b {
                    let d = f64::from(dist2(
                        &x[idx[a] * p..(idx[a] + 1) * p],
                        &x[idx[b] * p..(idx[b] + 1) * p],
                    ))
                    .sqrt();
                    sum[lab[b]] += d;
                    cnt[lab[b]] += 1;
                }
            }
            let own = lab[a];
            if cnt[own] == 0 {
                return None;
            }
            let within = sum[own] / cnt[own] as f64;
            let other = (0..k)
                .filter(|&g| g != own && cnt[g] > 0)
                .map(|g| sum[g] / cnt[g] as f64)
                .fold(f64::INFINITY, f64::min);
            if !other.is_finite() {
                return None;
            }
            Some((other - within) / within.max(other).max(1e-300))
        })
        .collect();
    if s.is_empty() {
        f64::NAN
    } else {
        s.iter().sum::<f64>() / s.len() as f64
    }
}

impl Scaler {
    pub fn to_json(&self) -> String {
        let l = |v: &[f32]| {
            format!(
                "[{}]",
                v.iter()
                    .map(|x| format!("{x:?}"))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        format!("{{\"mean\":{},\"std\":{}}}", l(&self.mean), l(&self.std))
    }

    pub fn from_json(j: &Json) -> Result<Self> {
        let bad = || Error::Format("la estandarización del modelo está dañada".into());
        let f = |k: &str| -> Result<Vec<f32>> {
            j.get(k)
                .and_then(Json::as_array)
                .ok_or_else(bad)?
                .iter()
                .map(|v| v.as_f64().map(|v| v as f32).ok_or_else(bad))
                .collect()
        };
        let (mean, std) = (f("mean")?, f("std")?);
        if mean.len() != std.len() || std.iter().any(|&s| !(s > 0.0)) {
            return Err(bad());
        }
        Ok(Scaler { mean, std })
    }
}

impl Clusters {
    pub fn to_json(&self) -> String {
        let l = |v: Vec<String>| format!("[{}]", v.join(","));
        format!(
            "{{\"p\":{},\"centroids\":{},\"sizes\":{},\"inertia\":{:?}}}",
            self.p,
            l(self.centroids.iter().map(|x| format!("{x:?}")).collect()),
            l(self.sizes.iter().map(u64::to_string).collect()),
            self.inertia
        )
    }

    pub fn from_json(j: &Json) -> Result<Self> {
        let bad = || Error::Format("los grupos del modelo están dañados".into());
        let p = j.get("p").and_then(Json::as_f64).ok_or_else(bad)? as usize;
        let nums = |k: &str| -> Result<Vec<f64>> {
            j.get(k)
                .and_then(Json::as_array)
                .ok_or_else(bad)?
                .iter()
                .map(|v| v.as_f64().ok_or_else(bad))
                .collect()
        };
        let centroids: Vec<f32> = nums("centroids")?.into_iter().map(|v| v as f32).collect();
        let sizes: Vec<u64> = nums("sizes")?.into_iter().map(|v| v as u64).collect();
        if p == 0
            || centroids.is_empty()
            || !centroids.len().is_multiple_of(p)
            || sizes.len() != centroids.len() / p
        {
            return Err(bad());
        }
        Ok(Clusters {
            p,
            centroids,
            sizes,
            inertia: j.get("inertia").and_then(Json::as_f64).unwrap_or(0.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cuatro nubes gaussianas bien separadas en 3 dimensiones.
    fn blobs(per: usize) -> Vec<f32> {
        let centers = [
            [0.0f32, 0.0, 0.0],
            [8.0, 0.0, 0.0],
            [0.0, 8.0, 0.0],
            [8.0, 8.0, 8.0],
        ];
        let mut r = Rng(7);
        let mut x = Vec::new();
        for c in centers {
            for _ in 0..per {
                for v in c {
                    x.push(v + (r.unit() as f32 - 0.5) * 1.5);
                }
            }
        }
        x
    }

    #[test]
    fn kmeans_recovers_four_blobs() -> Result<()> {
        let x = blobs(500);
        let c = kmeans(&x, 3, 4, 3, 50, 1)?;
        assert!(c.sizes.iter().all(|&s| s == 500), "{:?}", c.sizes);
        assert!(silhouette(&x, 3, &c, 800) > 0.7);
        assert!(calinski_harabasz(&x, 3, &c) > 1000.0);
        Ok(())
    }

    #[test]
    fn isodata_finds_the_number_of_groups_from_too_many() -> Result<()> {
        let x = blobs(500);
        let prm = IsodataParams {
            k_start: 10,
            k_min: 2,
            k_max: 12,
            merge_dist: 1.0,
            ..Default::default()
        };
        let c = isodata(&x, 3, &prm)?;
        assert_eq!(c.k(), 4, "{:?}", c.sizes);
        Ok(())
    }

    #[test]
    fn isodata_splits_when_it_starts_with_too_few() -> Result<()> {
        let x = blobs(500);
        let prm = IsodataParams {
            k_start: 2,
            k_min: 2,
            k_max: 8,
            merge_dist: 0.5,
            split_std: 0.6,
            ..Default::default()
        };
        let c = isodata(&x, 3, &prm)?;
        assert!((4..=6).contains(&c.k()), "{}", c.k());
        Ok(())
    }

    #[test]
    fn json_round_trip() -> Result<()> {
        let x = blobs(100);
        let c = kmeans(&x, 3, 4, 1, 20, 2)?;
        let back = Clusters::from_json(&Json::parse(&c.to_json())?)?;
        assert_eq!(c.centroids, back.centroids);
        let s = Scaler::fit(&x, 3);
        assert_eq!(s, Scaler::from_json(&Json::parse(&s.to_json())?)?);
        Ok(())
    }
}

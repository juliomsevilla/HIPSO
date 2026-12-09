//! Comprobación de los datos antes de entrenar: lo que los modelos suponen y lo que conviene saber.
//!
//! El bosque aleatorio y el boosting de árboles no suponen que las variables sean normales, ni que
//! no estén correlacionadas, ni que su relación con la respuesta sea lineal: el informe lo dice para
//! que nadie descarte un modelo por una prueba de normalidad que no le afecta. Lo que sí les
//! perjudica, y se mide aquí, es la colinealidad (reparte la importancia entre variables que dicen
//! lo mismo), el desequilibrio de clases, los datos vacíos y la autocorrelación espacial (infla la
//! exactitud cuando prueba y entrenamiento son vecinos). K-medias e ISODATA sí son sensibles a la
//! escala y a las variables redundantes.

use std::fmt::Write as _;

use super::Rng;
use crate::aba;

#[derive(Clone, Debug)]
pub struct VarCheck {
    pub name: String,
    pub empty: usize,
    pub normality: aba::Normality,
    /// Factor de inflación de la varianza (1 es sin colinealidad; más de 10 es mucha).
    pub vif: f64,
}

#[derive(Clone, Debug)]
pub struct Checks {
    pub n: usize,
    pub vars: Vec<VarCheck>,
    /// Pares de variables con |r| ≥ 0,9, de mayor a menor.
    pub correlated: Vec<(String, String, f64)>,
    /// Muestras por clase.
    pub class_counts: Vec<(String, usize)>,
    /// I de Moran de la respuesta continua y su puntuación z (None con clases).
    pub moran: Option<(f64, f64)>,
}

fn pearson(x: &[f64], y: &[f64]) -> f64 {
    aba::pearson(x, y)
}

/// Inversa de una matriz simétrica `m × m` por Gauss–Jordan con pivote; `None` si es singular.
fn invert(a: &[f64], m: usize) -> Option<Vec<f64>> {
    let mut w: Vec<f64> = vec![0.0; m * 2 * m];
    for i in 0..m {
        for j in 0..m {
            w[i * 2 * m + j] = a[i * m + j];
        }
        w[i * 2 * m + m + i] = 1.0;
    }
    for c in 0..m {
        let piv =
            (c..m).max_by(|&x, &y| w[x * 2 * m + c].abs().total_cmp(&w[y * 2 * m + c].abs()))?;
        if w[piv * 2 * m + c].abs() < 1e-10 {
            return None;
        }
        if piv != c {
            for j in 0..2 * m {
                w.swap(c * 2 * m + j, piv * 2 * m + j);
            }
        }
        let d = w[c * 2 * m + c];
        for j in 0..2 * m {
            w[c * 2 * m + j] /= d;
        }
        for i in 0..m {
            if i != c {
                let f = w[i * 2 * m + c];
                if f != 0.0 {
                    for j in 0..2 * m {
                        w[i * 2 * m + j] -= f * w[c * 2 * m + j];
                    }
                }
            }
        }
    }
    let mut out = vec![0.0; m * m];
    for i in 0..m {
        for j in 0..m {
            out[i * m + j] = w[i * 2 * m + m + j];
        }
    }
    Some(out)
}

/// I de Moran de `z` sobre los `k` vecinos más próximos de cada punto (pesos binarios), y su
/// puntuación z bajo normalidad (Cliff y Ord 1981). Con puntos repetidos o menos de 10 da `None`.
pub fn morans_i(xy: &[(f64, f64)], z: &[f64], k: usize) -> Option<(f64, f64)> {
    let n = xy.len();
    if n < 10 || z.len() != n {
        return None;
    }
    let mean = z.iter().sum::<f64>() / n as f64;
    let d: Vec<f64> = z.iter().map(|v| v - mean).collect();
    let s0: f64 = d.iter().map(|v| v * v).sum();
    if s0 <= 0.0 {
        return None;
    }
    let k = k.min(n - 1);
    let mut w: Vec<Vec<usize>> = Vec::with_capacity(n);
    for i in 0..n {
        let mut dist: Vec<(f64, usize)> = (0..n)
            .filter(|&j| j != i)
            .map(|j| ((xy[i].0 - xy[j].0).powi(2) + (xy[i].1 - xy[j].1).powi(2), j))
            .collect();
        dist.select_nth_unstable_by(k - 1, |a, b| a.0.total_cmp(&b.0));
        w.push(dist[..k].iter().map(|x| x.1).collect());
    }
    let wsum = (n * k) as f64;
    let cross: f64 = (0..n)
        .map(|i| w[i].iter().map(|&j| d[i] * d[j]).sum::<f64>())
        .sum();
    let i_obs = n as f64 / wsum * cross / s0;
    // S1 y S2 de la matriz de pesos (no simétrica)
    let mut wij = std::collections::HashMap::new();
    for (i, row) in w.iter().enumerate() {
        for &j in row {
            *wij.entry((i, j)).or_insert(0.0) += 1.0;
        }
    }
    let s1: f64 = wij
        .iter()
        .map(|(&(i, j), &v)| {
            let back = wij.get(&(j, i)).copied().unwrap_or(0.0);
            0.5 * (v + back) * (v + back)
        })
        .sum();
    let mut rows = vec![0.0; n];
    let mut cols = vec![0.0; n];
    for (&(i, j), &v) in &wij {
        rows[i] += v;
        cols[j] += v;
    }
    let s2: f64 = (0..n).map(|i| (rows[i] + cols[i]).powi(2)).sum();
    let nf = n as f64;
    let e = -1.0 / (nf - 1.0);
    let var =
        (nf * nf * s1 - nf * s2 + 3.0 * wsum * wsum) / ((nf * nf - 1.0) * wsum * wsum) - e * e;
    if var <= 0.0 {
        return None;
    }
    Some((i_obs, (i_obs - e) / var.sqrt()))
}

/// Revisa la matriz `x` (n × p, por filas, NaN los vacíos). `target` es la respuesta (clase o valor)
/// con `class_names` si es una clase; `xy` son las coordenadas de cada fila para la autocorrelación.
pub fn check(
    x: &[f32],
    p: usize,
    names: &[String],
    target: &[f32],
    class_names: &[String],
    xy: &[(f64, f64)],
    seed: u64,
) -> Checks {
    let n = x.len() / p.max(1);
    let mut rng = Rng(seed);
    // submuestra para las pruebas que cuestan más que lineal
    let mut take = |max: usize| -> Vec<usize> {
        let mut idx: Vec<usize> = (0..n).collect();
        if n > max {
            for i in 0..max {
                let j = i + rng.below(n - i);
                idx.swap(i, j);
            }
            idx.truncate(max);
            idx.sort_unstable();
        }
        idx
    };
    let sw = take(5000);
    let cols: Vec<Vec<f64>> = (0..p)
        .map(|f| {
            sw.iter()
                .map(|&r| f64::from(x[r * p + f]))
                .filter(|v| !v.is_nan())
                .collect()
        })
        .collect();
    let complete = take(20_000)
        .into_iter()
        .filter(|&r| x[r * p..(r + 1) * p].iter().all(|v| !v.is_nan()))
        .collect::<Vec<_>>();
    let cc: Vec<Vec<f64>> = (0..p)
        .map(|f| complete.iter().map(|&r| f64::from(x[r * p + f])).collect())
        .collect();
    let mut corr = vec![0.0; p * p];
    let mut correlated = Vec::new();
    for a in 0..p {
        corr[a * p + a] = 1.0;
        for b in a + 1..p {
            let r = pearson(&cc[a], &cc[b]);
            let r = if r.is_nan() { 0.0 } else { r };
            corr[a * p + b] = r;
            corr[b * p + a] = r;
            if r.abs() >= 0.9 {
                correlated.push((names[a].clone(), names[b].clone(), r));
            }
        }
    }
    correlated.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    // con menos muestras que variables la matriz de correlación es singular y su inversa, si sale,
    // es ruido: el VIF no se calcula
    let vif: Vec<f64> = if n <= p {
        vec![f64::NAN; p]
    } else {
        match invert(&corr, p) {
            Some(inv) => (0..p).map(|j| inv[j * p + j]).collect(),
            None => vec![f64::INFINITY; p],
        }
    };
    let vars = (0..p)
        .map(|f| VarCheck {
            name: names[f].clone(),
            empty: (0..n).filter(|&r| x[r * p + f].is_nan()).count(),
            normality: aba::normality(&cols[f]),
            vif: vif[f],
        })
        .collect();
    let class_counts = class_names
        .iter()
        .enumerate()
        .map(|(c, name)| {
            (
                name.clone(),
                target
                    .iter()
                    .filter(|&&t| t as usize == c && !t.is_nan())
                    .count(),
            )
        })
        .collect();
    let moran = if class_names.is_empty() {
        let idx = take(2000);
        let pts: Vec<(f64, f64)> = idx.iter().map(|&i| xy[i]).collect();
        let z: Vec<f64> = idx.iter().map(|&i| f64::from(target[i])).collect();
        morans_i(&pts, &z, 8)
    } else {
        None
    };
    Checks {
        n,
        vars,
        correlated,
        class_counts,
        moran,
    }
}

impl Checks {
    pub fn report(&self, unsupervised: bool) -> String {
        let mut s = format!(
            "Comprobación de los datos: {} muestras, {} variables\n",
            self.n,
            self.vars.len()
        );
        let non_normal = self.vars.iter().filter(|v| v.normality.p < 0.05).count();
        let _ = writeln!(
            s,
            "Normalidad (Shapiro–Wilk, hasta 5000 muestras): {non_normal} de {} variables rechazan la normalidad (p < 0,05).",
            self.vars.len()
        );
        s.push_str(if unsupervised {
            "  k-medias e ISODATA no exigen normalidad, pero sí dan más peso a las variables de mayor dispersión: se estandarizan antes de agrupar.\n"
        } else {
            "  El bosque aleatorio y el boosting de árboles no suponen normalidad, linealidad ni varianza constante: este resultado no los descarta.\n"
        });
        s.push_str("  variable: vacíos / asimetría / curtosis / W (p) / VIF\n");
        for v in &self.vars {
            let _ = writeln!(
                s,
                "  {}: {} / {:.2} / {:.2} / {:.3} ({:.3}) / {}",
                v.name,
                v.empty,
                v.normality.skew,
                v.normality.kurt,
                v.normality.w,
                v.normality.p,
                if v.vif.is_nan() {
                    "—".into()
                } else if v.vif.is_finite() {
                    format!("{:.1}", v.vif)
                } else {
                    "∞".into()
                }
            );
        }
        let high: Vec<&VarCheck> = self
            .vars
            .iter()
            .filter(|v| v.vif.is_infinite() || v.vif > 10.0)
            .collect();
        if self.vars.iter().any(|v| v.vif.is_nan()) {
            s.push_str("Colinealidad: el VIF no se calcula porque hay menos muestras que variables; se miran solo los pares con |r| ≥ 0,9.\n");
        } else if high.is_empty() {
            s.push_str("Colinealidad: ninguna variable pasa de VIF 10.\n");
        } else {
            let _ = writeln!(
                s,
                "Colinealidad: {} variables pasan de VIF 10 ({}). {}",
                high.len(),
                high.iter()
                    .take(6)
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                if unsupervised {
                    "Cuentan doble en la distancia: conviene quitar una de cada par."
                } else {
                    "Los árboles las toleran, pero se reparten la importancia: la de cada una engaña; conviene mirar la de permutación o quitar una de cada par."
                }
            );
        }
        for (a, b, r) in self.correlated.iter().take(8) {
            let _ = writeln!(s, "  {a} ~ {b}: r = {r:.3}");
        }
        if !self.class_counts.is_empty() {
            let max = self
                .class_counts
                .iter()
                .map(|c| c.1)
                .max()
                .unwrap_or(0)
                .max(1);
            let min = self
                .class_counts
                .iter()
                .map(|c| c.1)
                .filter(|&v| v > 0)
                .min()
                .unwrap_or(1);
            let _ = writeln!(
                s,
                "Clases (razón mayor/menor {:.1}):",
                max as f64 / min as f64
            );
            for (c, k) in &self.class_counts {
                let _ = writeln!(s, "  {c}: {k}");
            }
            if max as f64 / min as f64 > 10.0 {
                s.push_str("  Desequilibrio fuerte: la clase pequeña se aprende mal; usa el tope por clase o más muestras de ella.\n");
            }
        }
        if let Some((i, z)) = self.moran {
            let _ = writeln!(
                s,
                "Autocorrelación espacial de la respuesta (I de Moran, 8 vecinos): {i:.3} (z = {z:.1}).{}",
                if z > 1.96 {
                    " Los píxeles vecinos se parecen: el reparto por elemento o por bloques da una exactitud honesta, el reparto por píxel la infla."
                } else {
                    ""
                }
            );
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vif_flags_a_copy_and_leaves_independent_variables_alone() {
        let mut r = Rng(5);
        let n = 600;
        let mut x = Vec::new();
        for _ in 0..n {
            let a = r.unit() as f32;
            let b = r.unit() as f32;
            x.extend([a, b, a * 2.0 + 0.001 * r.unit() as f32]);
        }
        let names: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let y = vec![0.0f32; n];
        let xy: Vec<(f64, f64)> = (0..n).map(|i| (i as f64, 0.0)).collect();
        let c = check(&x, 3, &names, &y, &["k".into()], &xy, 1);
        assert!(c.vars[0].vif > 100.0 && c.vars[2].vif > 100.0);
        assert!(c.vars[1].vif < 1.5);
        assert_eq!(c.correlated.len(), 1);
    }

    #[test]
    fn morans_i_is_high_for_a_smooth_surface_and_near_zero_for_noise() {
        let mut r = Rng(9);
        let pts: Vec<(f64, f64)> = (0..400)
            .map(|i| ((i % 20) as f64, (i / 20) as f64))
            .collect();
        let smooth: Vec<f64> = pts.iter().map(|p| p.0 + p.1).collect();
        let noise: Vec<f64> = pts.iter().map(|_| r.unit()).collect();
        let (i1, z1) = morans_i(&pts, &smooth, 8).unwrap_or_default();
        let (i2, _) = morans_i(&pts, &noise, 8).unwrap_or_default();
        assert!(i1 > 0.8 && z1 > 10.0, "{i1} {z1}");
        assert!(i2.abs() < 0.15, "{i2}");
    }

    #[test]
    fn vif_is_not_computed_with_fewer_samples_than_variables() {
        let mut r = Rng(9);
        let (n, p) = (8, 12);
        let x: Vec<f32> = (0..n * p).map(|_| r.unit() as f32).collect();
        let names: Vec<String> = (0..p).map(|i| format!("v{i}")).collect();
        let y = vec![0.0f32; n];
        let xy: Vec<(f64, f64)> = (0..n).map(|i| (i as f64, 0.0)).collect();
        let c = check(&x, p, &names, &y, &["k".into()], &xy, 1);
        assert!(c.vars.iter().all(|v| v.vif.is_nan()));
        assert!(c.report(false).contains("menos muestras que variables"));
    }
}

//! Métricas de ajuste: las que se escriben en el registro y junto al modelo.

use std::fmt::Write as _;

/// Resultado de comparar clases predichas con las de referencia.
#[derive(Clone, Debug)]
pub struct ClassMetrics {
    /// `matrix[referencia][predicha]`.
    pub matrix: Vec<Vec<u64>>,
    pub overall: f64,
    pub kappa: f64,
    /// Precisión del usuario por clase (de lo predicho como la clase, cuánto lo era); NaN sin
    /// predicciones.
    pub precision: Vec<f64>,
    /// Precisión del productor por clase (de lo que era la clase, cuánto se acertó); NaN sin
    /// muestras.
    pub recall: Vec<f64>,
    pub f1: Vec<f64>,
    pub macro_f1: f64,
    pub n: u64,
}

/// Compara `truth` con `pred` (clases 0..k). Ignora los pares con alguna clase fuera de rango o NaN.
pub fn classification(truth: &[f32], pred: &[f32], k: usize) -> ClassMetrics {
    let mut m = vec![vec![0u64; k]; k];
    for (&t, &p) in truth.iter().zip(pred) {
        if t >= 0.0 && p >= 0.0 && (t as usize) < k && (p as usize) < k {
            m[t as usize][p as usize] += 1;
        }
    }
    from_matrix(m)
}

pub fn from_matrix(matrix: Vec<Vec<u64>>) -> ClassMetrics {
    let k = matrix.len();
    let n: u64 = matrix.iter().flatten().sum();
    let nf = n as f64;
    let diag: f64 = (0..k).map(|i| matrix[i][i] as f64).sum();
    let overall = if n > 0 { diag / nf } else { f64::NAN };
    let row: Vec<f64> = (0..k)
        .map(|i| matrix[i].iter().sum::<u64>() as f64)
        .collect();
    let col: Vec<f64> = (0..k)
        .map(|j| matrix.iter().map(|r| r[j]).sum::<u64>() as f64)
        .collect();
    let chance: f64 = (0..k).map(|i| row[i] * col[i]).sum::<f64>() / (nf * nf).max(1.0);
    let kappa = if chance < 1.0 {
        (overall - chance) / (1.0 - chance)
    } else {
        1.0
    };
    let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { f64::NAN };
    let precision: Vec<f64> = (0..k).map(|i| ratio(matrix[i][i] as f64, col[i])).collect();
    let recall: Vec<f64> = (0..k).map(|i| ratio(matrix[i][i] as f64, row[i])).collect();
    let f1: Vec<f64> = precision
        .iter()
        .zip(&recall)
        .map(|(&p, &r)| {
            if p + r > 0.0 {
                2.0 * p * r / (p + r)
            } else {
                f64::NAN
            }
        })
        .collect();
    // solo cuentan las clases con muestras de referencia
    let present: Vec<f64> = (0..k)
        .filter(|&i| row[i] > 0.0)
        .map(|i| f1[i].max(0.0))
        .collect();
    let macro_f1 = if present.is_empty() {
        f64::NAN
    } else {
        present.iter().sum::<f64>() / present.len() as f64
    };
    ClassMetrics {
        matrix,
        overall,
        kappa,
        precision,
        recall,
        f1,
        macro_f1,
        n,
    }
}

fn pct(v: f64) -> String {
    if v.is_nan() {
        "—".into()
    } else {
        format!("{:.1} %", v * 100.0)
    }
}

impl ClassMetrics {
    /// El texto del registro: exactitud, kappa, F1 y la matriz de confusión con las clases por su
    /// nombre.
    pub fn report(&self, title: &str, names: &[String]) -> String {
        let mut s = format!(
            "{title}: {} muestras, exactitud {}, kappa {:.3}, F1 medio {}\n",
            self.n,
            pct(self.overall),
            self.kappa,
            pct(self.macro_f1)
        );
        s.push_str("  clase: precisión del usuario / del productor / F1\n");
        for (i, name) in names.iter().enumerate().take(self.matrix.len()) {
            let _ = writeln!(
                s,
                "  {name}: {} / {} / {}",
                pct(self.precision[i]),
                pct(self.recall[i]),
                pct(self.f1[i])
            );
        }
        s.push_str("  matriz de confusión (filas: referencia, columnas: predicha)\n");
        for (i, r) in self.matrix.iter().enumerate() {
            let label = names.get(i).map_or(i.to_string(), Clone::clone);
            let _ = writeln!(
                s,
                "  {label}: {}",
                r.iter().map(u64::to_string).collect::<Vec<_>>().join("  ")
            );
        }
        s
    }
}

/// Resultado de comparar valores predichos con los de referencia.
#[derive(Clone, Debug)]
pub struct RegMetrics {
    pub n: u64,
    pub r2: f64,
    pub rmse: f64,
    /// RMSE entre la media de la referencia.
    pub rrmse: f64,
    pub mae: f64,
    /// Media de (predicho − referencia).
    pub bias: f64,
}

/// Ignora los pares con algún NaN.
pub fn regression(truth: &[f32], pred: &[f32]) -> RegMetrics {
    let pairs: Vec<(f64, f64)> = truth
        .iter()
        .zip(pred)
        .filter(|(t, p)| !t.is_nan() && !p.is_nan())
        .map(|(&t, &p)| (f64::from(t), f64::from(p)))
        .collect();
    let n = pairs.len() as f64;
    if pairs.is_empty() {
        return RegMetrics {
            n: 0,
            r2: f64::NAN,
            rmse: f64::NAN,
            rrmse: f64::NAN,
            mae: f64::NAN,
            bias: f64::NAN,
        };
    }
    let mean = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let sse: f64 = pairs.iter().map(|(t, p)| (t - p).powi(2)).sum();
    let sst: f64 = pairs.iter().map(|(t, _)| (t - mean).powi(2)).sum();
    let rmse = (sse / n).sqrt();
    RegMetrics {
        n: pairs.len() as u64,
        // coeficiente de determinación como 1 − SSE/SST, el que usan scikit-learn y caret; puede ser
        // negativo cuando el modelo es peor que predecir la media
        r2: if sst > 0.0 { 1.0 - sse / sst } else { f64::NAN },
        rmse,
        rrmse: if mean != 0.0 {
            rmse / mean.abs()
        } else {
            f64::NAN
        },
        mae: pairs.iter().map(|(t, p)| (t - p).abs()).sum::<f64>() / n,
        bias: pairs.iter().map(|(t, p)| p - t).sum::<f64>() / n,
    }
}

impl RegMetrics {
    pub fn report(&self, title: &str) -> String {
        format!(
            "{title}: {} muestras, R² {:.3}, RMSE {:.4} ({}), MAE {:.4}, sesgo {:+.4}\n",
            self.n,
            self.r2,
            self.rmse,
            pct(self.rrmse),
            self.mae,
            self.bias
        )
    }
}

/// Clase con mayor valor de cada fila de `p` (n × k).
pub fn argmax(p: &[f32], k: usize) -> Vec<f32> {
    p.chunks(k)
        .map(|r| {
            if r.iter().any(|v| v.is_nan()) {
                f32::NAN
            } else {
                (0..k)
                    .max_by(|&a, &b| r[a].total_cmp(&r[b]).then(b.cmp(&a)))
                    .unwrap_or(0) as f32
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kappa_and_f1_match_a_hand_worked_matrix() {
        // 2 clases: [[40, 10], [5, 45]] -> exactitud 0,85; esperado 0,5; kappa 0,7
        let m = from_matrix(vec![vec![40, 10], vec![5, 45]]);
        assert!((m.overall - 0.85).abs() < 1e-12);
        assert!((m.kappa - 0.7).abs() < 1e-12);
        assert!((m.precision[0] - 40.0 / 45.0).abs() < 1e-12);
        assert!((m.recall[0] - 0.8).abs() < 1e-12);
    }

    #[test]
    fn r2_is_negative_when_worse_than_the_mean() {
        let r = regression(&[1.0, 2.0, 3.0], &[3.0, 2.0, 1.0]);
        assert!(r.r2 < 0.0);
        assert!((r.rmse - (8.0f64 / 3.0).sqrt()).abs() < 1e-12);
        assert_eq!(r.bias, 0.0);
    }
}

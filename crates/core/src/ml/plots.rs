//! Bosque aleatorio y boosting como alternativa de ajuste en los modelos de parcelas de ALS: los
//! mismos datos (métricas de las parcelas y variable de campo), el mismo informe, la misma tabla de
//! parcelas y el mismo mapa que el modelo lineal, con una validación cruzada comparable.

use std::fmt::Write as _;

use super::Rng;
use super::boost::{self, BoostParams, Booster, Objective};
use super::forest::{self, Forest, ForestParams, Task};
use crate::aba::{Data, Errors, MapModel, errors, fmt_g};
use crate::{Error, Result, check_cancel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Forest,
    Boost,
}

impl Engine {
    pub fn title(self) -> &'static str {
        match self {
            Engine::Forest => "MODELO DE BOSQUE ALEATORIO (árboles de regresión)",
            Engine::Boost => "MODELO DE BOOSTING (gradient boosting de árboles, como XGBoost)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TreeSpec {
    pub engine: Engine,
    /// Árboles del bosque.
    pub trees: usize,
    /// Rondas del boosting.
    pub rounds: usize,
    /// Profundidad de los árboles del boosting: con pocas parcelas, árboles bajos.
    pub depth: usize,
    pub seed: u64,
}

impl Default for TreeSpec {
    fn default() -> Self {
        Self {
            engine: Engine::Forest,
            trees: 300,
            rounds: 200,
            depth: 3,
            seed: 1,
        }
    }
}

enum Inner {
    Forest(Forest),
    Boost(Box<Booster>),
}

pub struct TreeModel {
    pub response: String,
    pub vars: Vec<String>,
    pub ranges: Vec<(f64, f64)>,
    nonneg: bool,
    inner: Inner,
}

fn predict_inner(inner: &Inner, row: &[f32]) -> f64 {
    let mut out = [0f32; 1];
    match inner {
        Inner::Forest(f) => f.predict_row(row, &mut out),
        Inner::Boost(b) => b.predict_row(row, &mut out),
    }
    f64::from(out[0])
}

impl TreeModel {
    fn predict_row(&self, row: &[f32]) -> f64 {
        predict_inner(&self.inner, row)
    }
}

impl MapModel for TreeModel {
    fn vars(&self) -> &[String] {
        &self.vars
    }

    fn ranges(&self) -> &[(f64, f64)] {
        &self.ranges
    }

    fn estimate(&self, x: &[f64]) -> Option<(f64, f64)> {
        let row: Vec<f32> = x
            .iter()
            .map(|&v| if v.is_finite() { v as f32 } else { f32::NAN })
            .collect();
        Some((self.predict_row(&row), 0.0))
    }

    fn clamps_negative(&self) -> bool {
        self.nonneg
    }

    fn masks_extrapolation(&self) -> bool {
        false
    }

    fn accepts_missing(&self) -> bool {
        true
    }
}

pub struct TreeRow {
    pub key: String,
    pub observed: f64,
    pub fitted: f64,
    pub cv: f64,
}

pub struct TreeFit {
    pub model: TreeModel,
    pub spec: TreeSpec,
    pub rows: Vec<TreeRow>,
    pub fit_errors: Errors,
    pub cv_errors: Errors,
    /// Cuántas partes se hicieron en la validación cruzada (tantas como muestras: una fuera cada vez).
    pub folds: usize,
    /// La importancia de cada métrica, de mayor a menor y en porcentaje.
    pub importance: Vec<(String, f64)>,
    pub notes: Vec<String>,
}

fn train_one(x: &[f32], y: &[f32], p: usize, spec: &TreeSpec) -> Result<Inner> {
    match spec.engine {
        Engine::Forest => {
            let prm = ForestParams {
                trees: spec.trees.max(1),
                seed: spec.seed,
                ..Default::default()
            };
            Ok(Inner::Forest(
                forest::train(x, y, p, Task::Regress, &prm)?.forest,
            ))
        }
        Engine::Boost => {
            let prm = BoostParams {
                rounds: spec.rounds.max(1),
                max_depth: spec.depth.max(1),
                early_stop: 0,
                seed: spec.seed,
                ..Default::default()
            };
            Ok(Inner::Boost(Box::new(boost::train(
                x,
                y,
                p,
                Objective::Squared,
                &prm,
                None,
            )?)))
        }
    }
}

/// Ajusta el modelo con todas las métricas candidatas de `data` y lo juzga por validación cruzada:
/// una muestra fuera cada vez hasta 60 muestras, y en 10 partes a partir de ahí.
pub fn fit(data: &Data, spec: &TreeSpec) -> Result<TreeFit> {
    let n = data.y.len();
    let p = data.names.len();
    if n < 5 {
        return Err(Error::Param(
            "los árboles necesitan al menos 5 muestras".into(),
        ));
    }
    if p == 0 {
        return Err(Error::Param(
            "no hay ninguna métrica con la que ajustar".into(),
        ));
    }
    let mut x = Vec::with_capacity(n * p);
    for i in 0..n {
        for col in &data.x {
            let v = col[i];
            x.push(if v.is_finite() { v as f32 } else { f32::NAN });
        }
    }
    let y: Vec<f32> = data.y.iter().map(|&v| v as f32).collect();
    let mut notes = Vec::new();
    if n < 50 {
        notes.push(format!(
            "Con solo {n} muestras un modelo de árboles aprende poco y un modelo lineal con pocas métricas suele ser más fiable: compara sus validaciones cruzadas."
        ));
    }
    let inner = train_one(&x, &y, p, spec)?;
    let ranges: Vec<(f64, f64)> = data
        .x
        .iter()
        .map(|c| {
            c.iter()
                .filter(|v| v.is_finite())
                .fold((f64::INFINITY, f64::NEG_INFINITY), |a, &v| {
                    (a.0.min(v), a.1.max(v))
                })
        })
        .collect();
    let model = TreeModel {
        response: data.response.clone(),
        vars: data.names.clone(),
        ranges,
        nonneg: data.y.iter().all(|&v| v >= 0.0),
        inner,
    };
    let fitted: Vec<f64> = (0..n)
        .map(|i| model.predict_row(&x[i * p..(i + 1) * p]))
        .collect();

    let folds = if n <= 60 { n } else { 10 };
    let mut order: Vec<usize> = (0..n).collect();
    if folds < n {
        let mut rng = Rng(spec.seed ^ 0x9E37_79B9_7F4A_7C15);
        for i in (1..n).rev() {
            order.swap(i, rng.below(i + 1));
        }
    }
    let mut cv = vec![f64::NAN; n];
    for f in 0..folds {
        check_cancel()?;
        let out: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(k, _)| k % folds == f)
            .map(|(_, &i)| i)
            .collect();
        let keep: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(k, _)| k % folds != f)
            .map(|(_, &i)| i)
            .collect();
        let mut xt = Vec::with_capacity(keep.len() * p);
        let mut yt = Vec::with_capacity(keep.len());
        for &i in &keep {
            xt.extend_from_slice(&x[i * p..(i + 1) * p]);
            yt.push(y[i]);
        }
        let m = train_one(&xt, &yt, p, spec)?;
        for &i in &out {
            cv[i] = predict_inner(&m, &x[i * p..(i + 1) * p]);
        }
    }
    let imp = match &model.inner {
        Inner::Forest(f) => f.importance.clone(),
        Inner::Boost(b) => b.importance.clone(),
    };
    let total: f64 = imp.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut importance: Vec<(String, f64)> = data
        .names
        .iter()
        .cloned()
        .zip(imp.iter().map(|v| 100.0 * v / total))
        .collect();
    importance.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(TreeFit {
        fit_errors: errors(&data.y, &fitted),
        cv_errors: errors(&data.y, &cv),
        rows: (0..n)
            .map(|i| TreeRow {
                key: data.keys[i].clone(),
                observed: data.y[i],
                fitted: fitted[i],
                cv: cv[i],
            })
            .collect(),
        model,
        spec: spec.clone(),
        folds,
        importance,
        notes,
    })
}

impl TreeFit {
    pub fn plots_csv(&self) -> String {
        let sd = {
            let r: Vec<f64> = self.rows.iter().map(|p| p.observed - p.cv).collect();
            let m = r.iter().sum::<f64>() / r.len().max(1) as f64;
            (r.iter().map(|v| (v - m).powi(2)).sum::<f64>()
                / r.len().saturating_sub(1).max(1) as f64)
                .sqrt()
        };
        let mut s = String::from(
            "Muestra,Observado,Ajustado,Residuo,Validacion_cruzada,Error_validacion,Palanca,Residuo_estudentizado,Cook,Aviso\n",
        );
        for p in &self.rows {
            // sin palanca ni distancia de Cook (no existen en un modelo de árboles): el residuo de
            // la validación cruzada entre su desviación hace de residuo estudentizado
            let z = if sd > 0.0 {
                (p.observed - p.cv) / sd
            } else {
                0.0
            };
            let _ = writeln!(
                s,
                "{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.3},{:.4},{}",
                p.key.replace(',', " "),
                p.observed,
                p.fitted,
                p.observed - p.fitted,
                p.cv,
                p.observed - p.cv,
                0.0,
                z,
                0.0,
                if z.abs() > 2.5 { "atipica" } else { "" }
            );
        }
        s
    }

    pub fn report(&self) -> String {
        let n = self.rows.len();
        let m = &self.model;
        let mut s = String::new();
        let _ = writeln!(s, "{}", self.spec.engine.title());
        let _ = writeln!(s, "Variable a estimar: {} · {n} muestras", m.response);
        let _ = writeln!(
            s,
            "Métricas: las {} candidatas, todas (los árboles no necesitan elegirlas, transformarlas ni que sean normales)",
            m.vars.len()
        );
        let _ = match self.spec.engine {
            Engine::Forest => writeln!(s, "Parámetros: {} árboles", self.spec.trees),
            Engine::Boost => writeln!(
                s,
                "Parámetros: {} rondas de árboles de profundidad {}",
                self.spec.rounds, self.spec.depth
            ),
        };
        let e = &self.fit_errors;
        let _ = writeln!(
            s,
            "\nAJUSTE (con las mismas muestras que lo ajustaron: muy optimista en los árboles)"
        );
        let _ = writeln!(
            s,
            "  R² {:.3} · RMSE {} ({:.1} %) · sesgo {} · error absoluto medio {}",
            e.r2,
            fmt_g(e.rmse),
            e.rrmse,
            fmt_g(e.bias),
            fmt_g(e.mae)
        );
        let c = &self.cv_errors;
        let _ = writeln!(
            s,
            "\nVALIDACIÓN CRUZADA, {}",
            if self.folds == n {
                "una muestra fuera cada vez".to_string()
            } else {
                format!("en {} partes", self.folds)
            }
        );
        let _ = writeln!(
            s,
            "  Cada muestra se estima con un modelo que no la vio: es la medida de error que cabe esperar en muestras nuevas, y la que se compara con la del modelo lineal."
        );
        let _ = writeln!(
            s,
            "  RMSE {} ({:.1} %) · R² {:.3} · sesgo {} · error absoluto medio {}",
            fmt_g(c.rmse),
            c.rrmse,
            c.r2,
            fmt_g(c.bias),
            fmt_g(c.mae)
        );
        let _ = writeln!(
            s,
            "\nIMPORTANCIA DE LAS MÉTRICAS (reparto de la ganancia de las divisiones; entre métricas correlacionadas se reparte y engaña)"
        );
        for (name, v) in self.importance.iter().take(10) {
            let _ = writeln!(s, "  {name:<44} {v:>5.1} %");
        }
        let _ = writeln!(s, "\nNOTAS");
        for n in &self.notes {
            let _ = writeln!(s, "  {n}");
        }
        let _ = writeln!(
            s,
            "  Un modelo de árboles no extrapola: fuera del rango de las muestras estima el valor del extremo. No da coeficientes ni intervalo de predicción."
        );
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn datos(n: usize) -> Data {
        let mut rng = Rng(7);
        let a: Vec<f64> = (0..n).map(|_| rng.unit() * 30.0).collect();
        let ruido: Vec<f64> = (0..n).map(|_| rng.unit()).collect();
        let y = a.iter().map(|v| 4.0 * v + 10.0).collect();
        Data {
            response: "vol".into(),
            keys: (0..n).map(|i| format!("p{i}")).collect(),
            y,
            names: vec!["altura".into(), "ruido".into()],
            x: vec![a, ruido],
        }
    }

    #[test]
    fn el_bosque_y_el_boosting_ajustan_y_validan() {
        let d = datos(40);
        for engine in [Engine::Forest, Engine::Boost] {
            let spec = TreeSpec {
                engine,
                ..TreeSpec::default()
            };
            let f = fit(&d, &spec).unwrap();
            assert_eq!(f.rows.len(), 40);
            assert_eq!(f.folds, 40);
            assert_eq!(f.importance[0].0, "altura");
            assert!(f.cv_errors.r2 > 0.8, "{:?}: r2 {}", engine, f.cv_errors.r2);
            assert!(f.plots_csv().lines().count() == 41);
            assert!(f.report().contains("VALIDACIÓN CRUZADA"));
        }
    }

    #[test]
    fn se_rechazan_pocas_muestras() {
        assert!(fit(&datos(4), &TreeSpec::default()).is_err());
    }
}

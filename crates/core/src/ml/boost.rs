//! Gradient boosting de árboles (Friedman 2001) con la aproximación de segundo orden, los
//! histogramas y la dirección por defecto de los valores vacíos de XGBoost (Chen y Guestrin 2016).
//!
//! Cada variable se cuantiza una vez en como mucho 255 intervalos de igual frecuencia, de modo que
//! buscar la mejor división de un nodo es recorrer un histograma de gradientes y no ordenar las
//! muestras; el histograma del hijo mayor sale de restar el del menor al del padre. El coste de
//! entrenar crece de forma lineal con las muestras, que es lo que permite usar millones de ellas.

use rayon::prelude::*;

use super::Rng;
use super::bins::Binned;
use crate::json::Json;
use crate::{Error, Result, check_cancel};

/// Qué se predice y con qué pérdida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Objective {
    /// Valor continuo, pérdida cuadrática.
    Squared,
    /// Dos clases (0 y 1), pérdida logística.
    Logistic,
    /// `k` clases (0..k), pérdida softmax: un árbol por clase en cada ronda.
    Softmax(usize),
}

impl Objective {
    /// Número de árboles por ronda.
    pub fn outputs(self) -> usize {
        match self {
            Objective::Softmax(k) => k,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoostParams {
    pub rounds: usize,
    /// Tasa de aprendizaje: lo que aporta cada árbol.
    pub eta: f32,
    pub max_depth: usize,
    /// Regularización L2 de los pesos de las hojas.
    pub lambda: f32,
    /// Ganancia mínima para dividir un nodo.
    pub gamma: f32,
    /// Suma mínima de hessianos en cada hijo.
    pub min_child_weight: f32,
    /// Proporción de filas con la que se crece cada árbol.
    pub subsample: f32,
    /// Proporción de variables con la que se crece cada árbol.
    pub colsample: f32,
    /// Intervalos por variable (2 a 255).
    pub bins: usize,
    /// Rondas sin mejorar la validación tras las cuales se para; 0 la desactiva.
    pub early_stop: usize,
    pub seed: u64,
}

impl Default for BoostParams {
    fn default() -> Self {
        Self {
            rounds: 200,
            eta: 0.1,
            max_depth: 6,
            lambda: 1.0,
            gamma: 0.0,
            min_child_weight: 1.0,
            subsample: 1.0,
            colsample: 1.0,
            bins: 255,
            early_stop: 20,
            seed: 1,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Node {
    /// `u32::MAX` para una hoja.
    feature: u32,
    threshold: f32,
    /// Intervalo de la división, solo mientras se entrena (las filas no muestreadas recorren el
    /// árbol sobre los datos cuantizados).
    bin: u8,
    default_left: bool,
    left: u32,
    right: u32,
    /// Peso de la hoja, ya multiplicado por la tasa de aprendizaje.
    value: f32,
}

const LEAF: u32 = u32::MAX;

impl Node {
    fn leaf(value: f32) -> Self {
        Node {
            feature: LEAF,
            threshold: 0.0,
            bin: 0,
            default_left: false,
            left: 0,
            right: 0,
            value,
        }
    }
}

#[derive(Clone, Debug)]
struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    #[inline]
    fn predict(&self, row: &[f32]) -> f32 {
        let mut at = 0usize;
        loop {
            let n = self.nodes[at];
            if n.feature == LEAF {
                return n.value;
            }
            let v = row[n.feature as usize];
            let left = if v.is_nan() {
                n.default_left
            } else {
                v <= n.threshold
            };
            at = if left { n.left } else { n.right } as usize;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Gh {
    g: f64,
    h: f64,
}

/// Histograma de un nodo: `p` bloques de 256 intervalos.
type Hist = Vec<Gh>;

struct Split {
    gain: f64,
    feature: usize,
    bin: u8,
    default_left: bool,
    left: Gh,
}

struct Grower<'a> {
    b: &'a Binned,
    p: usize,
    g: &'a [f32],
    h: &'a [f32],
    prm: &'a BoostParams,
    features: &'a [usize],
    nodes: Vec<Node>,
    /// Suma de la ganancia de las divisiones, por variable.
    gain: Vec<f64>,
    /// Lo que suma cada hoja a la muestra, para actualizar las predicciones sin recorrer el árbol.
    margin: &'a mut [f32],
}

impl Grower<'_> {
    fn histogram(&self, rows: &[u32]) -> Hist {
        let mut hist: Hist = vec![Gh::default(); self.p * 256];
        hist.par_chunks_mut(256)
            .enumerate()
            .filter(|(f, _)| self.features.binary_search(f).is_ok())
            .for_each(|(f, h)| {
                let col = self.b.col(f);
                for &r in rows {
                    let e = &mut h[col[r as usize] as usize];
                    e.g += f64::from(self.g[r as usize]);
                    e.h += f64::from(self.h[r as usize]);
                }
            });
        hist
    }

    fn best_split(&self, hist: &Hist, total: Gh) -> Option<Split> {
        let lambda = f64::from(self.prm.lambda);
        let mcw = f64::from(self.prm.min_child_weight);
        let score = |s: Gh| s.g * s.g / (s.h + lambda);
        let parent = score(total);
        self.features
            .par_iter()
            .filter_map(|&f| {
                let h = &hist[f * 256..(f + 1) * 256];
                let nb = self.b.cuts[f].len() + 1;
                let miss = h[nb];
                let mut left = Gh::default();
                let mut best: Option<Split> = None;
                for b in 0..nb - 1 {
                    left.g += h[b].g;
                    left.h += h[b].h;
                    for default_left in [false, true] {
                        let l = if default_left {
                            Gh {
                                g: left.g + miss.g,
                                h: left.h + miss.h,
                            }
                        } else {
                            left
                        };
                        let r = Gh {
                            g: total.g - l.g,
                            h: total.h - l.h,
                        };
                        if l.h < mcw || r.h < mcw {
                            continue;
                        }
                        let gain = 0.5 * (score(l) + score(r) - parent) - f64::from(self.prm.gamma);
                        if gain > 1e-12 && best.as_ref().is_none_or(|s| gain > s.gain) {
                            best = Some(Split {
                                gain,
                                feature: f,
                                bin: b as u8,
                                default_left,
                                left: l,
                            });
                        }
                    }
                }
                best
            })
            .reduce_with(|a, b| {
                // a igualdad de ganancia manda la variable de menor índice: resultado reproducible
                if b.gain > a.gain || (b.gain == a.gain && b.feature < a.feature) {
                    b
                } else {
                    a
                }
            })
    }

    fn leaf_value(&self, s: Gh) -> f32 {
        (-s.g / (s.h + f64::from(self.prm.lambda)) * f64::from(self.prm.eta)) as f32
    }

    fn grow(&mut self, rows: &mut [u32], hist: Hist, total: Gh, depth: usize) -> u32 {
        let at = self.nodes.len();
        let value = self.leaf_value(total);
        self.nodes.push(Node::leaf(value));
        let split = if depth < self.prm.max_depth {
            self.best_split(&hist, total)
        } else {
            None
        };
        let Some(s) = split else {
            for &r in rows.iter() {
                self.margin[r as usize] += value;
            }
            return at as u32;
        };
        let col = self.b.col(s.feature);
        let miss = self.b.missing(s.feature);
        // partición estable: conserva el orden de las filas y con él la localidad de las lecturas;
        // los nodos grandes se reparten en trozos que se parten a la vez
        let goes_left = |r: u32| {
            let v = col[r as usize];
            if v == miss {
                s.default_left
            } else {
                v <= s.bin
            }
        };
        let mid = if rows.len() < 65_536 {
            let mut right_rows: Vec<u32> = Vec::with_capacity(rows.len() / 2);
            let mut mid = 0;
            for i in 0..rows.len() {
                let r = rows[i];
                if goes_left(r) {
                    rows[mid] = r;
                    mid += 1;
                } else {
                    right_rows.push(r);
                }
            }
            rows[mid..].copy_from_slice(&right_rows);
            mid
        } else {
            let parts: Vec<(Vec<u32>, Vec<u32>)> = rows
                .par_chunks(32_768)
                .map(|c| c.iter().partition(|&&r| goes_left(r)))
                .collect();
            let mut at = 0;
            for (l, _) in &parts {
                rows[at..at + l.len()].copy_from_slice(l);
                at += l.len();
            }
            let mid = at;
            for (_, r) in &parts {
                rows[at..at + r.len()].copy_from_slice(r);
                at += r.len();
            }
            mid
        };
        let right_total = Gh {
            g: total.g - s.left.g,
            h: total.h - s.left.h,
        };
        self.gain[s.feature] += s.gain;
        let (lrows, rrows) = rows.split_at_mut(mid);
        // se construye el histograma del hijo con menos filas y el otro sale por resta
        let (lh, rh) = if lrows.len() <= rrows.len() {
            let small = self.histogram(lrows);
            let big = subtract(&hist, &small);
            (small, big)
        } else {
            let small = self.histogram(rrows);
            let big = subtract(&hist, &small);
            (big, small)
        };
        drop(hist);
        let left = self.grow(lrows, lh, s.left, depth + 1);
        let right = self.grow(rrows, rh, right_total, depth + 1);
        let cut = self.b.cuts[s.feature][s.bin as usize];
        self.nodes[at] = Node {
            feature: s.feature as u32,
            threshold: cut,
            bin: s.bin,
            default_left: s.default_left,
            left,
            right,
            value: 0.0,
        };
        at as u32
    }
}

fn subtract(parent: &Hist, child: &Hist) -> Hist {
    parent
        .iter()
        .zip(child)
        .map(|(a, b)| Gh {
            g: a.g - b.g,
            h: a.h - b.h,
        })
        .collect()
}

/// Un modelo entrenado.
#[derive(Clone, Debug)]
pub struct Booster {
    pub objective: Objective,
    pub n_features: usize,
    /// Predicción inicial de cada salida (antes de los árboles).
    base: Vec<f32>,
    /// `trees[ronda * salidas + salida]`.
    trees: Vec<Tree>,
    /// Ganancia total aportada por cada variable, normalizada a suma 1.
    pub importance: Vec<f64>,
    /// Rondas conservadas (menos que las pedidas si paró la validación).
    pub rounds: usize,
    /// Pérdida de validación de cada ronda (vacía sin validación).
    pub history: Vec<f64>,
}

/// Datos de validación para parar a tiempo: filas en orden de fila, `p` variables por fila.
pub struct Valid<'a> {
    pub x: &'a [f32],
    pub y: &'a [f32],
}

fn sigmoid(z: f32) -> f32 {
    1.0 / (1.0 + (-z).exp())
}

fn softmax(m: &[f32], out: &mut [f32]) {
    let top = m.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut s = 0.0;
    for (o, &v) in out.iter_mut().zip(m) {
        *o = (v - top).exp();
        s += *o;
    }
    for o in out.iter_mut() {
        *o /= s;
    }
}

/// Pérdida media de una validación con los márgenes `m` (n × salidas).
fn loss(obj: Objective, m: &[f32], y: &[f32]) -> f64 {
    let k = obj.outputs();
    let n = y.len().max(1) as f64;
    match obj {
        Objective::Squared => (m
            .iter()
            .zip(y)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>()
            / n)
            .sqrt(),
        Objective::Logistic => {
            m.iter()
                .zip(y)
                .map(|(&z, &t)| {
                    let p = f64::from(sigmoid(z)).clamp(1e-15, 1.0 - 1e-15);
                    -(f64::from(t) * p.ln() + (1.0 - f64::from(t)) * (1.0 - p).ln())
                })
                .sum::<f64>()
                / n
        }
        Objective::Softmax(_) => {
            let mut pr = vec![0f32; k];
            let mut s = 0.0;
            for (i, &t) in y.iter().enumerate() {
                softmax(&m[i * k..(i + 1) * k], &mut pr);
                s -= f64::from(pr[t as usize]).max(1e-15).ln();
            }
            s / n
        }
    }
}

/// Entrena con `n` filas de `p` variables en `x` (por filas, los vacíos son NaN) y la respuesta `y`
/// (valor, o clase 0..k).
pub fn train(
    x: &[f32],
    y: &[f32],
    p: usize,
    obj: Objective,
    prm: &BoostParams,
    valid: Option<&Valid>,
) -> Result<Booster> {
    let n = y.len();
    if n < 2 || p == 0 || x.len() != n * p {
        return Err(Error::Param(
            "hacen falta al menos dos muestras y una variable".into(),
        ));
    }
    if !(2..=255).contains(&prm.bins) {
        return Err(Error::Param("los intervalos van de 2 a 255".into()));
    }
    if !(prm.subsample > 0.0 && prm.subsample <= 1.0 && prm.colsample > 0.0 && prm.colsample <= 1.0)
    {
        return Err(Error::Param(
            "el submuestreo de filas y de variables va de 0 (sin incluir) a 1".into(),
        ));
    }
    let k = obj.outputs();
    match obj {
        Objective::Logistic if y.iter().any(|&v| v != 0.0 && v != 1.0) => {
            return Err(Error::Param("con dos clases la respuesta es 0 o 1".into()));
        }
        Objective::Softmax(c) if c < 3 || y.iter().any(|&v| v < 0.0 || v as usize >= c) => {
            return Err(Error::Param(format!(
                "la respuesta debe ser una clase entre 0 y {}",
                c.saturating_sub(1)
            )));
        }
        _ => {}
    }
    let b = Binned::new(x, n, p, prm.bins);
    let base: Vec<f32> = match obj {
        Objective::Squared => {
            vec![(y.iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64) as f32]
        }
        _ => vec![0.0; k],
    };
    let mut margin: Vec<f32> = (0..n).flat_map(|_| base.iter().copied()).collect();
    let mut vmargin: Vec<f32> = valid
        .map(|v| (0..v.y.len()).flat_map(|_| base.iter().copied()).collect())
        .unwrap_or_default();
    let mut rng = Rng(prm.seed);
    let mut trees: Vec<Tree> = Vec::with_capacity(prm.rounds * k);
    let mut gain = vec![0f64; p];
    let mut history = Vec::new();
    let (mut best, mut best_round) = (f64::INFINITY, 0usize);
    let mut g = vec![0f32; n * k];
    let mut h = vec![0f32; n * k];
    for round in 0..prm.rounds.max(1) {
        check_cancel()?;
        match obj {
            Objective::Squared => {
                g.par_iter_mut()
                    .zip(h.par_iter_mut())
                    .zip(margin.par_iter().zip(y.par_iter()))
                    .for_each(|((g, h), (&m, &y))| {
                        *g = m - y;
                        *h = 1.0;
                    });
            }
            Objective::Logistic => {
                g.par_iter_mut()
                    .zip(h.par_iter_mut())
                    .zip(margin.par_iter().zip(y.par_iter()))
                    .for_each(|((g, h), (&m, &y))| {
                        let pr = sigmoid(m);
                        *g = pr - y;
                        *h = (pr * (1.0 - pr)).max(1e-6);
                    });
            }
            Objective::Softmax(_) => {
                g.par_chunks_mut(k)
                    .zip(h.par_chunks_mut(k))
                    .zip(margin.par_chunks(k).zip(y.par_iter()))
                    .for_each_init(
                        || vec![0f32; k],
                        |pr, ((g, h), (m, &y))| {
                            softmax(m, pr);
                            for c in 0..k {
                                let t = if y as usize == c { 1.0 } else { 0.0 };
                                g[c] = pr[c] - t;
                                h[c] = (2.0 * pr[c] * (1.0 - pr[c])).max(1e-6);
                            }
                        },
                    );
            }
        }
        let features: Vec<usize> = {
            let mut f: Vec<usize> = (0..p).collect();
            let keep = ((p as f32 * prm.colsample).ceil() as usize).clamp(1, p);
            for i in 0..keep {
                let j = i + rng.below(p - i);
                f.swap(i, j);
            }
            f.truncate(keep);
            f.sort_unstable();
            f
        };
        let mut rows: Vec<u32> = if prm.subsample < 1.0 {
            (0..n as u32)
                .filter(|_| rng.unit() < f64::from(prm.subsample))
                .collect()
        } else {
            (0..n as u32).collect()
        };
        if rows.len() < 2 {
            rows = (0..n as u32).collect();
        }
        let sampled_all = rows.len() == n;
        for c in 0..k {
            let gc: Vec<f32> = (0..n).map(|i| g[i * k + c]).collect();
            let hc: Vec<f32> = (0..n).map(|i| h[i * k + c]).collect();
            // cada árbol suma a un vector aparte; así las hojas actualizan solo las filas muestreadas
            let mut add = vec![0f32; n];
            let mut gr = Grower {
                b: &b,
                p,
                g: &gc,
                h: &hc,
                prm,
                features: &features,
                nodes: Vec::new(),
                gain: vec![0.0; p],
                margin: &mut add,
            };
            let mut mine = rows.clone();
            let total = mine.iter().fold(Gh::default(), |a, &r| Gh {
                g: a.g + f64::from(gc[r as usize]),
                h: a.h + f64::from(hc[r as usize]),
            });
            let hist = gr.histogram(&mine);
            gr.grow(&mut mine, hist, total, 0);
            let tree = Tree { nodes: gr.nodes };
            for (a, v) in gain.iter_mut().zip(&gr.gain) {
                *a += v;
            }
            if sampled_all {
                for i in 0..n {
                    margin[i * k + c] += add[i];
                }
            } else {
                // las filas fuera de la muestra recorren el árbol sobre los datos cuantizados
                let nodes = &tree.nodes;
                for i in 0..n {
                    let mut at = 0usize;
                    loop {
                        let nd = nodes[at];
                        if nd.feature == LEAF {
                            margin[i * k + c] += nd.value;
                            break;
                        }
                        let f = nd.feature as usize;
                        let v = b.col(f)[i];
                        let left = if v == b.missing(f) {
                            nd.default_left
                        } else {
                            v <= nd.bin
                        };
                        at = if left { nd.left } else { nd.right } as usize;
                    }
                }
            }
            trees.push(tree);
        }
        if let Some(v) = valid {
            let nv = v.y.len();
            for i in 0..nv {
                let row = &v.x[i * p..(i + 1) * p];
                for c in 0..k {
                    vmargin[i * k + c] += trees[round * k + c].predict(row);
                }
            }
            let l = loss(obj, &vmargin, v.y);
            history.push(l);
            if l < best - 1e-12 {
                best = l;
                best_round = round;
            } else if prm.early_stop > 0 && round - best_round >= prm.early_stop {
                break;
            }
        }
    }
    let rounds = if valid.is_some() && !history.is_empty() {
        best_round + 1
    } else {
        trees.len() / k
    };
    trees.truncate(rounds * k);
    let total: f64 = gain.iter().sum::<f64>().max(1e-300);
    Ok(Booster {
        objective: obj,
        n_features: p,
        base,
        trees,
        importance: gain.iter().map(|v| v / total).collect(),
        rounds,
        history,
    })
}

impl Booster {
    /// Valores de salida de una fila: el valor (regresión), la probabilidad de la clase 1 (dos
    /// clases) o la probabilidad de cada clase.
    pub fn predict_row(&self, row: &[f32], out: &mut [f32]) {
        let k = self.objective.outputs();
        let mut m: Vec<f32> = self.base.clone();
        for (i, t) in self.trees.iter().enumerate() {
            m[i % k] += t.predict(row);
        }
        match self.objective {
            Objective::Squared => out[0] = m[0],
            Objective::Logistic => out[0] = sigmoid(m[0]),
            Objective::Softmax(_) => softmax(&m, out),
        }
    }

    /// Salidas por fila.
    pub fn width(&self) -> usize {
        self.objective.outputs()
    }

    /// Predice todas las filas de `x` (por filas), en paralelo.
    pub fn predict(&self, x: &[f32]) -> Vec<f32> {
        let (p, w) = (self.n_features, self.width());
        let mut out = vec![0f32; x.len() / p.max(1) * w];
        out.par_chunks_mut(w)
            .zip(x.par_chunks(p))
            .for_each(|(o, row)| self.predict_row(row, o));
        out
    }

    pub fn to_json(&self) -> String {
        let obj = match self.objective {
            Objective::Squared => "\"squared\"".to_string(),
            Objective::Logistic => "\"logistic\"".to_string(),
            Objective::Softmax(k) => format!("\"softmax:{k}\""),
        };
        let f = |v: f32| format!("{v:?}");
        let list = |it: Vec<String>| format!("[{}]", it.join(","));
        let trees: Vec<String> = self
            .trees
            .iter()
            .map(|t| {
                let col = |g: &dyn Fn(&Node) -> String| list(t.nodes.iter().map(g).collect());
                format!(
                    "{{\"feature\":{},\"threshold\":{},\"left\":{},\"right\":{},\"default_left\":{},\"value\":{}}}",
                    col(&|n| if n.feature == LEAF { "-1".into() } else { n.feature.to_string() }),
                    col(&|n| f(n.threshold)),
                    col(&|n| n.left.to_string()),
                    col(&|n| n.right.to_string()),
                    col(&|n| u8::from(n.default_left).to_string()),
                    col(&|n| f(n.value)),
                )
            })
            .collect();
        format!(
            "{{\"objective\":{obj},\"features\":{},\"rounds\":{},\"base\":{},\"importance\":{},\"trees\":{}}}",
            self.n_features,
            self.rounds,
            list(self.base.iter().map(|&v| f(v)).collect()),
            list(self.importance.iter().map(|v| format!("{v:?}")).collect()),
            list(trees),
        )
    }

    pub fn from_json(j: &Json) -> Result<Self> {
        let bad = || Error::Format("el modelo de boosting está dañado".into());
        let num = |k: &str| j.get(k).and_then(Json::as_f64).ok_or_else(bad);
        let objective = match j.get("objective").and_then(Json::as_str).ok_or_else(bad)? {
            "squared" => Objective::Squared,
            "logistic" => Objective::Logistic,
            s => match s
                .strip_prefix("softmax:")
                .and_then(|k| k.parse::<usize>().ok())
            {
                Some(k) if k >= 3 => Objective::Softmax(k),
                _ => return Err(bad()),
            },
        };
        let floats = |v: &Json| -> Result<Vec<f32>> {
            v.as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| x.as_f64().map(|v| v as f32).ok_or_else(bad))
                .collect()
        };
        let mut trees = Vec::new();
        for t in j.get("trees").and_then(Json::as_array).ok_or_else(bad)? {
            let col = |k: &str| floats(t.get(k).ok_or_else(bad)?);
            let (feature, threshold, left, right, dl, value) = (
                col("feature")?,
                col("threshold")?,
                col("left")?,
                col("right")?,
                col("default_left")?,
                col("value")?,
            );
            let m = feature.len();
            if [
                threshold.len(),
                left.len(),
                right.len(),
                dl.len(),
                value.len(),
            ]
            .iter()
            .any(|&l| l != m)
                || m == 0
            {
                return Err(bad());
            }
            let nodes: Vec<Node> = (0..m)
                .map(|i| Node {
                    feature: if feature[i] < 0.0 {
                        LEAF
                    } else {
                        feature[i] as u32
                    },
                    threshold: threshold[i],
                    bin: 0,
                    default_left: dl[i] != 0.0,
                    left: left[i] as u32,
                    right: right[i] as u32,
                    value: value[i],
                })
                .collect();
            // un archivo hostil no puede mandar a un hijo fuera del árbol ni a una variable ajena
            let p = num("features")? as usize;
            if nodes.iter().any(|n| {
                n.feature != LEAF
                    && (n.feature as usize >= p || n.left as usize >= m || n.right as usize >= m)
            }) {
                return Err(bad());
            }
            trees.push(Tree { nodes });
        }
        let base = floats(j.get("base").ok_or_else(bad)?)?;
        let importance: Vec<f64> = floats(j.get("importance").ok_or_else(bad)?)?
            .into_iter()
            .map(f64::from)
            .collect();
        if base.len() != objective.outputs() || trees.len() % objective.outputs() != 0 {
            return Err(bad());
        }
        Ok(Booster {
            objective,
            n_features: num("features")? as usize,
            base,
            rounds: trees.len() / objective.outputs(),
            trees,
            importance,
            history: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: usize, seed: u64) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let mut r = Rng(seed);
        let p = 4;
        let mut x = Vec::with_capacity(n * p);
        let (mut yr, mut yc) = (Vec::new(), Vec::new());
        for _ in 0..n {
            let row: Vec<f32> = (0..p).map(|_| r.unit() as f32).collect();
            yr.push(row[0] * 4.0 + (row[1] * 6.0).sin() + (r.unit() as f32 - 0.5) * 0.1);
            yc.push(if row[0] + row[1] > 1.0 {
                if row[2] > 0.5 { 2.0 } else { 1.0 }
            } else {
                0.0
            });
            x.extend(row);
        }
        (x, yr, yc)
    }

    #[test]
    fn regression_fits_a_smooth_function() -> Result<()> {
        let (x, y, _) = data(4000, 3);
        let (xt, yt, _) = data(1000, 4);
        let prm = BoostParams {
            rounds: 150,
            ..Default::default()
        };
        let m = train(
            &x,
            &y,
            4,
            Objective::Squared,
            &prm,
            Some(&Valid { x: &xt, y: &yt }),
        )?;
        let pr = m.predict(&xt);
        let mse: f64 = pr
            .iter()
            .zip(&yt)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>()
            / 1000.0;
        assert!(mse < 0.05, "mse {mse}");
        assert!(m.importance[0] > m.importance[3]);
        Ok(())
    }

    #[test]
    fn softmax_separates_three_classes_and_missing_values_do_not_break_it() -> Result<()> {
        let (mut x, _, y) = data(4000, 5);
        for i in (0..x.len()).step_by(37) {
            x[i] = f32::NAN;
        }
        let m = train(
            &x,
            &y,
            4,
            Objective::Softmax(3),
            &BoostParams::default(),
            None,
        )?;
        let pr = m.predict(&x);
        let hits = (0..y.len())
            .filter(|&i| {
                let s = &pr[i * 3..i * 3 + 3];
                let best = (0..3).max_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap_or(0);
                best as f32 == y[i]
            })
            .count();
        assert!(hits as f64 / y.len() as f64 > 0.93, "{hits}");
        Ok(())
    }

    #[test]
    fn the_file_gives_back_the_same_predictions_and_same_seed_same_model() -> Result<()> {
        let (x, _, y) = data(2000, 6);
        let yb: Vec<f32> = y.iter().map(|&v| f32::from(v > 0.5)).collect();
        let prm = BoostParams {
            rounds: 30,
            subsample: 0.7,
            colsample: 0.75,
            ..Default::default()
        };
        let a = train(&x, &yb, 4, Objective::Logistic, &prm, None)?;
        let b = train(&x, &yb, 4, Objective::Logistic, &prm, None)?;
        assert_eq!(a.predict(&x), b.predict(&x));
        let back = Booster::from_json(&Json::parse(&a.to_json())?)?;
        assert_eq!(a.predict(&x), back.predict(&x));
        Ok(())
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let j = Json::parse(
            r#"{"objective":"logistic","features":1,"rounds":1,"base":[0],"importance":[1],"trees":[{"feature":[0],"threshold":[0],"left":[5],"right":[6],"default_left":[0],"value":[0]}]}"#,
        );
        assert!(j.is_ok_and(|j| Booster::from_json(&j).is_err()));
    }
}

#[cfg(test)]
mod speed {
    use super::*;

    #[test]
    #[ignore = "medida de velocidad: cargo test --release -- --ignored"]
    fn one_million_rows() -> Result<()> {
        let (n, p) = (1_000_000usize, 20usize);
        let mut r = Rng(12345);
        let x: Vec<f32> = (0..n * p).map(|_| r.unit() as f32).collect();
        let y: Vec<f32> = (0..n)
            .map(|i| {
                let z = x[i * p] + x[i * p + 1] * 2.0 - x[i * p + 2] * x[i * p + 3] * 3.0
                    + (r.unit() as f32 - 0.5) * 0.5;
                f32::from(z > 0.9)
            })
            .collect();
        let t = std::time::Instant::now();
        let _ = Binned::new(&x, n, p, 255);
        eprintln!("cuantizar {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let prm = BoostParams {
            rounds: 100,
            eta: 0.3,
            early_stop: 0,
            ..Default::default()
        };
        let m = train(&x, &y, p, Objective::Logistic, &prm, None)?;
        eprintln!("entrenar {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let pr = m.predict(&x);
        eprintln!("predecir {:?}", t.elapsed());
        let acc = pr
            .iter()
            .zip(&y)
            .filter(|(a, b)| (**a > 0.5) == (**b > 0.5))
            .count() as f64
            / n as f64;
        eprintln!("exactitud {acc}");
        Ok(())
    }
}

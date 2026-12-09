//! Bosque aleatorio (Breiman 2001) para clasificar y para estimar valores continuos.
//!
//! Cada árbol crece sobre un remuestreo con reposición de las muestras, y cada división se elige
//! entre unas pocas variables sacadas al azar en ese nodo. Las variables van cuantizadas (véase
//! [`Binned`](super::bins::Binned)), de modo que escoger la división de un nodo es recorrer un
//! histograma y no ordenar las muestras. Las muestras que un árbol no vio (fuera de la bolsa)
//! dan una estimación del error sin reservar datos de prueba.

use rayon::prelude::*;

use super::Rng;
use super::bins::Binned;
use crate::json::Json;
use crate::{Error, Result, check_cancel};

/// Qué estima el bosque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// `k` clases numeradas desde 0; criterio de Gini.
    Class(usize),
    /// Un valor continuo; criterio de varianza.
    Regress,
}

impl Task {
    /// Valores que da el bosque por fila: la probabilidad de cada clase, o el valor.
    pub fn width(self) -> usize {
        match self {
            Task::Class(k) => k,
            Task::Regress => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ForestParams {
    pub trees: usize,
    /// 0: sin límite (hasta 64 niveles).
    pub max_depth: usize,
    /// Menor número de muestras en una hoja.
    pub min_leaf: usize,
    /// Variables que se prueban en cada división; 0: la raíz del número de variables (clases) o un
    /// tercio (valores).
    pub mtry: usize,
    /// Muestras de cada remuestreo; 0: tantas como hay. Con millones de muestras, un tope acelera el
    /// entrenamiento sin perder casi nada.
    pub sample: usize,
    pub bins: usize,
    pub seed: u64,
}

impl Default for ForestParams {
    fn default() -> Self {
        Self {
            trees: 100,
            max_depth: 0,
            min_leaf: 1,
            mtry: 0,
            sample: 0,
            bins: 255,
            seed: 1,
        }
    }
}

const LEAF: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct Node {
    feature: u32,
    threshold: f32,
    /// En un nodo, el hijo izquierdo; en una hoja, dónde empiezan sus valores en `leaves`.
    left: u32,
    right: u32,
}

#[derive(Clone, Debug)]
struct Tree {
    nodes: Vec<Node>,
    /// Los valores de cada hoja: `width` por hoja.
    leaves: Vec<f32>,
}

impl Tree {
    #[inline]
    fn leaf_of(&self, row: &[f32]) -> usize {
        let mut at = 0usize;
        loop {
            let n = self.nodes[at];
            if n.feature == LEAF {
                return n.left as usize;
            }
            at = if row[n.feature as usize] <= n.threshold {
                n.left
            } else {
                n.right
            } as usize;
        }
    }
}

struct Builder<'a> {
    b: &'a Binned,
    y: &'a [f32],
    w: &'a [u8],
    task: Task,
    mtry: usize,
    max_depth: usize,
    min_leaf: f64,
    rng: Rng,
    nodes: Vec<Node>,
    leaves: Vec<f32>,
    importance: Vec<f64>,
    order: Vec<usize>,
    hist: Vec<f64>,
}

impl Builder<'_> {
    /// Estadísticos por intervalo: el peso de cada clase, o (peso, suma de y, suma de y²).
    fn stat(&self) -> usize {
        match self.task {
            Task::Class(k) => k,
            Task::Regress => 3,
        }
    }

    fn add(&self, acc: &mut [f64], r: usize) {
        let w = f64::from(self.w[r]);
        match self.task {
            Task::Class(_) => acc[self.y[r] as usize] += w,
            Task::Regress => {
                let y = f64::from(self.y[r]);
                acc[0] += w;
                acc[1] += w * y;
                acc[2] += w * y * y;
            }
        }
    }

    /// Cuánto se parece el grupo a sí mismo: mayor es mejor (suma de cuadrados de los pesos entre el
    /// peso, que maximiza el criterio de Gini; suma de y al cuadrado entre el peso, que minimiza la
    /// varianza). Devuelve también el peso.
    fn score(&self, s: &[f64]) -> (f64, f64) {
        match self.task {
            Task::Class(_) => {
                let n: f64 = s.iter().sum();
                if n > 0.0 {
                    (s.iter().map(|v| v * v).sum::<f64>() / n, n)
                } else {
                    (0.0, 0.0)
                }
            }
            Task::Regress => {
                if s[0] > 0.0 {
                    (s[1] * s[1] / s[0], s[0])
                } else {
                    (0.0, 0.0)
                }
            }
        }
    }

    fn make_leaf(&mut self, total: &[f64]) -> u32 {
        let at = self.leaves.len() as u32;
        match self.task {
            Task::Class(_) => {
                let n: f64 = total.iter().sum::<f64>().max(1e-12);
                self.leaves.extend(total.iter().map(|&v| (v / n) as f32));
            }
            Task::Regress => self.leaves.push((total[1] / total[0].max(1e-12)) as f32),
        }
        at
    }

    fn grow(&mut self, rows: &mut [u32], depth: usize) -> u32 {
        let at = self.nodes.len();
        self.nodes.push(Node {
            feature: LEAF,
            threshold: 0.0,
            left: 0,
            right: 0,
        });
        let st = self.stat();
        let mut total = vec![0f64; st];
        for &r in rows.iter() {
            self.add(&mut total, r as usize);
        }
        let (parent, weight) = self.score(&total);
        let pure = match self.task {
            Task::Class(_) => total.contains(&weight),
            Task::Regress => {
                (total[2] - total[1] * total[1] / weight.max(1e-12)).abs() < 1e-12 * weight.max(1.0)
            }
        };
        if pure || depth >= self.max_depth || weight < 2.0 * self.min_leaf {
            self.nodes[at].left = self.make_leaf(&total);
            return at as u32;
        }
        let p = self.b.cuts.len();
        for i in 0..self.mtry.min(p) {
            let j = i + self.rng.below(p - i);
            self.order.swap(i, j);
        }
        let mut best: Option<(f64, usize, u8)> = None;
        let mut left = vec![0f64; st];
        let mut right = vec![0f64; st];
        for t in 0..self.mtry.min(p) {
            let f = self.order[t];
            let nb = self.b.cuts[f].len() + 1;
            if nb < 2 {
                continue;
            }
            let col = self.b.col(f);
            self.hist[..nb * st].fill(0.0);
            for &r in rows.iter() {
                let b = col[r as usize] as usize;
                let w = f64::from(self.w[r as usize]);
                let h = &mut self.hist[b * st..(b + 1) * st];
                match self.task {
                    Task::Class(_) => h[self.y[r as usize] as usize] += w,
                    Task::Regress => {
                        let y = f64::from(self.y[r as usize]);
                        h[0] += w;
                        h[1] += w * y;
                        h[2] += w * y * y;
                    }
                }
            }
            left.fill(0.0);
            for b in 0..nb - 1 {
                for s in 0..st {
                    left[s] += self.hist[b * st + s];
                    right[s] = total[s] - left[s];
                }
                let (sl, nl) = self.score(&left);
                let (sr, nr) = self.score(&right);
                if nl < self.min_leaf || nr < self.min_leaf {
                    continue;
                }
                let gain = sl + sr - parent;
                if gain > 1e-12 && best.is_none_or(|x| gain > x.0) {
                    best = Some((gain, f, b as u8));
                }
            }
        }
        let Some((gain, f, bin)) = best else {
            self.nodes[at].left = self.make_leaf(&total);
            return at as u32;
        };
        self.importance[f] += gain;
        let col = self.b.col(f);
        let mut mid = 0;
        for i in 0..rows.len() {
            if col[rows[i] as usize] <= bin {
                rows.swap(i, mid);
                mid += 1;
            }
        }
        let (l, r) = rows.split_at_mut(mid);
        let left = self.grow(l, depth + 1);
        let right = self.grow(r, depth + 1);
        self.nodes[at] = Node {
            feature: f as u32,
            threshold: self.b.cuts[f][bin as usize],
            left,
            right,
        };
        at as u32
    }
}

/// Un bosque entrenado.
#[derive(Clone, Debug)]
pub struct Forest {
    pub task: Task,
    pub n_features: usize,
    trees: Vec<Tree>,
    /// Valor con que se sustituye un dato vacío: la media de la variable en el entrenamiento.
    fill: Vec<f32>,
    /// Reducción de impureza que aportó cada variable, normalizada a suma 1.
    pub importance: Vec<f64>,
}

/// Lo que da entrenar: el bosque y la estimación de cada muestra con los árboles que no la
/// vieron (n × `width`, NaN donde ningún árbol la dejó fuera).
pub struct Trained {
    pub forest: Forest,
    pub oob: Vec<f32>,
}

/// Entrena con `n` filas de `p` variables en `x` (por filas; los vacíos son NaN) y la respuesta `y`
/// (clase 0..k o valor).
pub fn train(x: &[f32], y: &[f32], p: usize, task: Task, prm: &ForestParams) -> Result<Trained> {
    let n = y.len();
    if n < 2 || p == 0 || x.len() != n * p {
        return Err(Error::Param(
            "hacen falta al menos dos muestras y una variable".into(),
        ));
    }
    if let Task::Class(k) = task {
        if k < 2 || y.iter().any(|&v| v < 0.0 || v as usize >= k) {
            return Err(Error::Param(format!(
                "la respuesta debe ser una clase entre 0 y {}",
                k.saturating_sub(1)
            )));
        }
        let mut seen = vec![false; k];
        for &v in y {
            seen[v as usize] = true;
        }
        if seen.iter().filter(|&&s| s).count() < 2 {
            return Err(Error::Param(
                "las muestras son de una sola clase: hacen falta al menos dos".into(),
            ));
        }
    }
    if !(2..=255).contains(&prm.bins) {
        return Err(Error::Param("los intervalos van de 2 a 255".into()));
    }
    let fill: Vec<f32> = (0..p)
        .map(|f| {
            let (s, c) = (0..n)
                .map(|r| x[r * p + f])
                .filter(|v| !v.is_nan())
                .fold((0f64, 0u64), |(s, c), v| (s + f64::from(v), c + 1));
            if c > 0 { (s / c as f64) as f32 } else { 0.0 }
        })
        .collect();
    let filled: Vec<f32>;
    let xs: &[f32] = if x.iter().any(|v| v.is_nan()) {
        filled = x
            .iter()
            .enumerate()
            .map(|(i, &v)| if v.is_nan() { fill[i % p] } else { v })
            .collect();
        &filled
    } else {
        x
    };
    let b = Binned::new(xs, n, p, prm.bins);
    let mtry = if prm.mtry > 0 {
        prm.mtry.min(p)
    } else {
        match task {
            Task::Class(_) => ((p as f64).sqrt().round() as usize).max(1),
            Task::Regress => (p / 3).max(1),
        }
    };
    let max_depth = if prm.max_depth == 0 {
        64
    } else {
        prm.max_depth
    };
    let width = task.width();
    let m = if prm.sample == 0 {
        n
    } else {
        prm.sample.min(n)
    };
    let grown: Vec<(Tree, Vec<bool>, Vec<f64>)> = (0..prm.trees.max(1))
        .into_par_iter()
        .map(|t| {
            let mut rng = Rng(prm
                .seed
                .wrapping_add((t as u64 + 1).wrapping_mul(0xD134_2543_DE82_EF95)));
            let mut w = vec![0u8; n];
            for _ in 0..m {
                let i = rng.below(n);
                w[i] = w[i].saturating_add(1);
            }
            let mut rows: Vec<u32> = (0..n as u32).filter(|&i| w[i as usize] > 0).collect();
            let in_bag: Vec<bool> = w.iter().map(|&c| c > 0).collect();
            let stat = match task {
                Task::Class(k) => k,
                Task::Regress => 3,
            };
            let mut bd = Builder {
                b: &b,
                y,
                w: &w,
                task,
                mtry,
                max_depth,
                min_leaf: prm.min_leaf.max(1) as f64,
                rng,
                nodes: Vec::new(),
                leaves: Vec::new(),
                importance: vec![0.0; p],
                order: (0..p).collect(),
                hist: vec![0.0; 256 * stat],
            };
            bd.grow(&mut rows, 0);
            (
                Tree {
                    nodes: bd.nodes,
                    leaves: bd.leaves,
                },
                in_bag,
                bd.importance,
            )
        })
        .collect();
    check_cancel()?;
    let mut oob = vec![0f32; n * width];
    let mut votes = vec![0u32; n];
    for (tree, in_bag, _) in &grown {
        for i in 0..n {
            if in_bag[i] {
                continue;
            }
            let row = &xs[i * p..(i + 1) * p];
            let leaf = tree.leaf_of(row);
            for c in 0..width {
                oob[i * width + c] += tree.leaves[leaf + c];
            }
            votes[i] += 1;
        }
    }
    for i in 0..n {
        for c in 0..width {
            oob[i * width + c] = if votes[i] > 0 {
                oob[i * width + c] / votes[i] as f32
            } else {
                f32::NAN
            };
        }
    }
    let mut importance = vec![0f64; p];
    for (_, _, imp) in &grown {
        for (a, v) in importance.iter_mut().zip(imp) {
            *a += v;
        }
    }
    let total = importance.iter().sum::<f64>().max(1e-300);
    for v in &mut importance {
        *v /= total;
    }
    Ok(Trained {
        forest: Forest {
            task,
            n_features: p,
            trees: grown.into_iter().map(|g| g.0).collect(),
            fill,
            importance,
        },
        oob,
    })
}

impl Forest {
    pub fn width(&self) -> usize {
        self.task.width()
    }

    /// Valores de una fila: la probabilidad de cada clase (la fracción del peso de las hojas) o el
    /// valor medio de los árboles.
    pub fn predict_row(&self, row: &[f32], out: &mut [f32]) {
        let w = self.width();
        out.fill(0.0);
        let mut filled;
        let row = if row.iter().any(|v| v.is_nan()) {
            filled = row.to_vec();
            for (v, &f) in filled.iter_mut().zip(&self.fill) {
                if v.is_nan() {
                    *v = f;
                }
            }
            &filled[..]
        } else {
            row
        };
        for t in &self.trees {
            let leaf = t.leaf_of(row);
            for c in 0..w {
                out[c] += t.leaves[leaf + c];
            }
        }
        let k = self.trees.len().max(1) as f32;
        for o in out.iter_mut() {
            *o /= k;
        }
    }

    pub fn predict(&self, x: &[f32]) -> Vec<f32> {
        let (p, w) = (self.n_features, self.width());
        let mut out = vec![0f32; x.len() / p.max(1) * w];
        out.par_chunks_mut(w)
            .zip(x.par_chunks(p))
            .for_each(|(o, row)| self.predict_row(row, o));
        out
    }

    pub fn to_json(&self) -> String {
        let f = |v: f32| format!("{v:?}");
        let list = |it: Vec<String>| format!("[{}]", it.join(","));
        let task = match self.task {
            Task::Class(k) => format!("\"class:{k}\""),
            Task::Regress => "\"regress\"".to_string(),
        };
        let trees: Vec<String> = self
            .trees
            .iter()
            .map(|t| {
                let col = |g: &dyn Fn(&Node) -> String| list(t.nodes.iter().map(g).collect());
                format!(
                    "{{\"feature\":{},\"threshold\":{},\"left\":{},\"right\":{},\"leaves\":{}}}",
                    col(&|n| if n.feature == LEAF {
                        "-1".into()
                    } else {
                        n.feature.to_string()
                    }),
                    col(&|n| f(n.threshold)),
                    col(&|n| n.left.to_string()),
                    col(&|n| n.right.to_string()),
                    list(t.leaves.iter().map(|&v| f(v)).collect()),
                )
            })
            .collect();
        format!(
            "{{\"task\":{task},\"features\":{},\"fill\":{},\"importance\":{},\"trees\":{}}}",
            self.n_features,
            list(self.fill.iter().map(|&v| f(v)).collect()),
            list(self.importance.iter().map(|v| format!("{v:?}")).collect()),
            list(trees),
        )
    }

    pub fn from_json(j: &Json) -> Result<Self> {
        let bad = || Error::Format("el modelo del bosque está dañado".into());
        let task = match j.get("task").and_then(Json::as_str).ok_or_else(bad)? {
            "regress" => Task::Regress,
            s => match s
                .strip_prefix("class:")
                .and_then(|k| k.parse::<usize>().ok())
            {
                Some(k) if k >= 2 => Task::Class(k),
                _ => return Err(bad()),
            },
        };
        let p = j.get("features").and_then(Json::as_f64).ok_or_else(bad)? as usize;
        let floats = |v: &Json| -> Result<Vec<f32>> {
            v.as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| x.as_f64().map(|v| v as f32).ok_or_else(bad))
                .collect()
        };
        let fill = floats(j.get("fill").ok_or_else(bad)?)?;
        let importance: Vec<f64> = floats(j.get("importance").ok_or_else(bad)?)?
            .into_iter()
            .map(f64::from)
            .collect();
        if fill.len() != p || importance.len() != p {
            return Err(bad());
        }
        let w = task.width();
        let mut trees = Vec::new();
        for t in j.get("trees").and_then(Json::as_array).ok_or_else(bad)? {
            let col = |k: &str| floats(t.get(k).ok_or_else(bad)?);
            let (feature, threshold, left, right, leaves) = (
                col("feature")?,
                col("threshold")?,
                col("left")?,
                col("right")?,
                col("leaves")?,
            );
            let m = feature.len();
            if m == 0
                || [threshold.len(), left.len(), right.len()]
                    .iter()
                    .any(|&l| l != m)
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
                    left: left[i] as u32,
                    right: right[i] as u32,
                })
                .collect();
            // un archivo hostil no puede mandar a un hijo ni a una hoja fuera de lo que hay
            if nodes.iter().any(|n| {
                if n.feature == LEAF {
                    n.left as usize + w > leaves.len()
                } else {
                    n.feature as usize >= p || n.left as usize >= m || n.right as usize >= m
                }
            }) {
                return Err(bad());
            }
            trees.push(Tree { nodes, leaves });
        }
        Ok(Forest {
            task,
            n_features: p,
            trees,
            fill,
            importance,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: usize, seed: u64) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let mut r = Rng(seed);
        let (mut x, mut yr, mut yc) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..n {
            let row: Vec<f32> = (0..4).map(|_| r.unit() as f32).collect();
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
    fn classifies_three_classes_and_oob_agrees_with_a_held_out_set() -> Result<()> {
        let (x, _, y) = data(4000, 1);
        let (xt, _, yt) = data(1000, 2);
        let t = train(&x, &y, 4, Task::Class(3), &ForestParams::default())?;
        let hit = |pr: &[f32], y: &[f32]| {
            (0..y.len())
                .filter(|&i| {
                    let s = &pr[i * 3..i * 3 + 3];
                    (0..3).max_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap_or(0) as f32 == y[i]
                })
                .count() as f64
                / y.len() as f64
        };
        let test = hit(&t.forest.predict(&xt), &yt);
        let oob = hit(&t.oob, &y);
        assert!(test > 0.95 && (test - oob).abs() < 0.03, "{test} {oob}");
        Ok(())
    }

    #[test]
    fn regresses_and_ranks_the_useful_variable_first() -> Result<()> {
        let (x, y, _) = data(4000, 3);
        let (xt, yt, _) = data(1000, 4);
        let t = train(&x, &y, 4, Task::Regress, &ForestParams::default())?;
        let pr = t.forest.predict(&xt);
        let mse: f64 = pr
            .iter()
            .zip(&yt)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>()
            / 1000.0;
        assert!(mse < 0.1, "{mse}");
        assert!(t.forest.importance[0] > t.forest.importance[3]);
        Ok(())
    }

    #[test]
    fn json_round_trip_keeps_predictions_and_the_seed_makes_it_repeatable() -> Result<()> {
        let (mut x, _, y) = data(1500, 5);
        x[7] = f32::NAN;
        let prm = ForestParams {
            trees: 20,
            ..Default::default()
        };
        let a = train(&x, &y, 4, Task::Class(3), &prm)?.forest;
        let b = train(&x, &y, 4, Task::Class(3), &prm)?.forest;
        assert_eq!(a.predict(&x), b.predict(&x));
        let back = Forest::from_json(&Json::parse(&a.to_json())?)?;
        assert_eq!(a.predict(&x), back.predict(&x));
        Ok(())
    }

    #[test]
    fn one_class_only_is_refused() {
        let x = vec![0.0f32; 8];
        assert!(
            train(
                &x,
                &[1.0, 1.0, 1.0, 1.0],
                2,
                Task::Class(2),
                &ForestParams::default()
            )
            .is_err()
        );
    }
}

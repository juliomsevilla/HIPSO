//! El archivo de un modelo: un JSON con todo lo necesario para aplicarlo a otras entradas (las
//! variables y su orden, las clases, la rejilla con que se entrenó, las métricas y los árboles o los
//! centros de los grupos), sin depender de ninguna biblioteca ni de la versión del programa.

use std::path::Path;

use rayon::prelude::*;

use super::boost::{Booster, Objective};
use super::cluster::{Clusters, Scaler};
use super::forest::{Forest, Task};
use crate::json::{Json, quote};
use crate::{Error, Result};

/// Versión del formato; un archivo con una mayor se rechaza en vez de leerlo mal.
pub const VERSION: u32 = 1;

pub enum Engine {
    Forest(Forest),
    Boost(Booster),
    Clusters { scaler: Scaler, clusters: Clusters },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Class,
    Regress,
    Cluster,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Class => "class",
            Kind::Regress => "regress",
            Kind::Cluster => "cluster",
        }
    }
}

pub struct Model {
    pub engine: Engine,
    pub kind: Kind,
    /// Todas las variables con las que se preparó el entrenamiento, en su orden.
    pub all_variables: Vec<String>,
    /// Posición en `all_variables` de las que usa el modelo (todas, salvo que se haya seleccionado
    /// por importancia).
    pub used: Vec<usize>,
    pub classes: Vec<String>,
    pub epsg: Option<u16>,
    pub cell: f64,
    /// El informe del entrenamiento: comprobaciones, reparto y métricas.
    pub report: String,
}

impl Model {
    pub fn used_names(&self) -> Vec<&str> {
        self.used
            .iter()
            .map(|&i| self.all_variables[i].as_str())
            .collect()
    }

    /// Qué da `predict` por fila: la probabilidad de cada clase, el valor, o la distancia a cada
    /// centro (no se usa: los grupos dan su número).
    pub fn width(&self) -> usize {
        match (&self.engine, self.kind) {
            (_, Kind::Class) => self.classes.len(),
            _ => 1,
        }
    }

    pub fn method(&self) -> &'static str {
        match &self.engine {
            Engine::Forest(_) => "bosque aleatorio",
            Engine::Boost(_) => "boosting",
            Engine::Clusters { .. } => "grupos",
        }
    }

    /// Predice las filas de `x` (n × variables usadas, por filas): las probabilidades de cada clase,
    /// el valor, o el grupo (desde 0).
    pub fn predict(&self, x: &[f32]) -> Vec<f32> {
        let p = self.used.len();
        match &self.engine {
            Engine::Forest(f) => f.predict(x),
            Engine::Boost(b) => {
                let out = b.predict(x);
                // con dos clases el boosting da la probabilidad de la segunda
                if b.objective == Objective::Logistic {
                    out.iter().flat_map(|&q| [1.0 - q, q]).collect()
                } else {
                    out
                }
            }
            Engine::Clusters { scaler, clusters } => x
                .par_chunks(p.max(1))
                .map_init(
                    || vec![0f32; p],
                    |buf, row| {
                        if row.iter().any(|v| v.is_nan()) {
                            return f32::NAN;
                        }
                        scaler.apply(row, buf);
                        clusters.nearest(buf).0 as f32
                    },
                )
                .collect(),
        }
    }

    pub fn to_json(&self) -> String {
        let strs = |v: &[String]| {
            format!(
                "[{}]",
                v.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",")
            )
        };
        let (name, body) = match &self.engine {
            Engine::Forest(f) => ("forest", f.to_json()),
            Engine::Boost(b) => ("boost", b.to_json()),
            Engine::Clusters { scaler, clusters } => (
                "clusters",
                format!(
                    "{{\"scaler\":{},\"clusters\":{}}}",
                    scaler.to_json(),
                    clusters.to_json()
                ),
            ),
        };
        format!(
            "{{\"format\":\"hipso-ml\",\"version\":{VERSION},\"engine\":\"{name}\",\"kind\":\"{}\",\"variables\":{},\"used\":[{}],\"classes\":{},\"epsg\":{},\"cell\":{:?},\"report\":{},\"model\":{body}}}",
            self.kind.tag(),
            strs(&self.all_variables),
            self.used
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(","),
            strs(&self.classes),
            self.epsg.map_or("null".to_string(), |e| e.to_string()),
            self.cell,
            quote(&self.report),
        )
    }

    pub fn from_json(text: &str) -> Result<Model> {
        let bad = || Error::Format("el archivo no es un modelo de HIPSO válido".into());
        let j = Json::parse(text)?;
        if j.get("format").and_then(Json::as_str) != Some("hipso-ml") {
            return Err(bad());
        }
        let version = j.get("version").and_then(Json::as_f64).ok_or_else(bad)? as u32;
        if version > VERSION {
            return Err(Error::Format(format!(
                "el modelo es de una versión más nueva del formato ({version}); esta versión de HIPSO lee hasta la {VERSION}"
            )));
        }
        let strs = |k: &str| -> Result<Vec<String>> {
            j.get(k)
                .and_then(Json::as_array)
                .ok_or_else(bad)?
                .iter()
                .map(|v| v.as_str().map(str::to_string).ok_or_else(bad))
                .collect()
        };
        let all_variables = strs("variables")?;
        let used: Vec<usize> = j
            .get("used")
            .and_then(Json::as_array)
            .ok_or_else(bad)?
            .iter()
            .map(|v| v.as_f64().map(|v| v as usize).ok_or_else(bad))
            .collect::<Result<_>>()?;
        if used.is_empty() || used.iter().any(|&i| i >= all_variables.len()) {
            return Err(bad());
        }
        let kind = match j.get("kind").and_then(Json::as_str).ok_or_else(bad)? {
            "class" => Kind::Class,
            "regress" => Kind::Regress,
            "cluster" => Kind::Cluster,
            _ => return Err(bad()),
        };
        let body = j.get("model").ok_or_else(bad)?;
        let engine = match j.get("engine").and_then(Json::as_str).ok_or_else(bad)? {
            "forest" => Engine::Forest(Forest::from_json(body)?),
            "boost" => Engine::Boost(Booster::from_json(body)?),
            "clusters" => Engine::Clusters {
                scaler: Scaler::from_json(body.get("scaler").ok_or_else(bad)?)?,
                clusters: Clusters::from_json(body.get("clusters").ok_or_else(bad)?)?,
            },
            _ => return Err(bad()),
        };
        let classes = strs("classes")?;
        let m = Model {
            engine,
            kind,
            all_variables,
            used,
            classes,
            epsg: j.get("epsg").and_then(Json::as_f64).map(|e| e as u16),
            cell: j.get("cell").and_then(Json::as_f64).unwrap_or(0.0),
            report: j
                .get("report")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
        };
        let inner = match &m.engine {
            Engine::Forest(f) => f.n_features,
            Engine::Boost(b) => b.n_features,
            Engine::Clusters { clusters, .. } => clusters.p,
        };
        let classes_ok = match (&m.engine, kind) {
            (Engine::Forest(f), Kind::Class) => f.task == Task::Class(m.classes.len()),
            (Engine::Boost(b), Kind::Class) => match b.objective {
                Objective::Logistic => m.classes.len() == 2,
                Objective::Softmax(k) => m.classes.len() == k,
                Objective::Squared => false,
            },
            _ => true,
        };
        if inner != m.used.len() || !classes_ok {
            return Err(bad());
        }
        Ok(m)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, self.to_json())?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Model> {
        Model::from_json(&std::fs::read_to_string(path)?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Rng;
    use super::super::forest::{ForestParams, train};
    use super::*;

    #[test]
    fn a_saved_model_predicts_the_same_and_a_newer_version_is_refused() -> Result<()> {
        let mut r = Rng(2);
        let x: Vec<f32> = (0..600).map(|_| r.unit() as f32).collect();
        let y: Vec<f32> = (0..200).map(|i| f32::from(x[i * 3] > 0.5)).collect();
        let f = train(
            &x,
            &y,
            3,
            Task::Class(2),
            &ForestParams {
                trees: 10,
                ..Default::default()
            },
        )?
        .forest;
        let m = Model {
            engine: Engine::Forest(f),
            kind: Kind::Class,
            all_variables: vec!["a".into(), "b\"x".into(), "c".into()],
            used: vec![0, 1, 2],
            classes: vec!["no".into(), "sí".into()],
            epsg: Some(25830),
            cell: 10.0,
            report: "línea 1\nlínea 2 «ñ»".into(),
        };
        let back = Model::from_json(&m.to_json())?;
        assert_eq!(m.predict(&x), back.predict(&x));
        assert_eq!(back.all_variables[1], "b\"x");
        assert_eq!(back.report, m.report);
        let newer = m.to_json().replace("\"version\":1", "\"version\":2");
        assert!(Model::from_json(&newer).is_err());
        assert!(Model::from_json("{}").is_err());
        Ok(())
    }
}

//! Muestras de entrenamiento: los píxeles de la rejilla común que cubren los puntos o los polígonos
//! de una capa y el valor de su campo objetivo (una clase o un número).

use std::path::PathBuf;

use super::Rng;
use super::frame::Stack;
use crate::vector::{Polygon, Region, Shape2};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    /// El campo nombra una clase (texto o número); cada valor distinto es una clase.
    Class,
    /// El campo es un número que se estima.
    Value,
}

#[derive(Clone, Debug)]
pub struct SampleSpec {
    pub layer: PathBuf,
    pub field: String,
    pub kind: TargetKind,
    /// Tope de muestras por clase (o en total con un valor continuo); 0, sin tope. Evita que un
    /// polígono enorme o una clase abundante decidan el modelo y que la memoria crezca sin medida.
    pub max_per_class: usize,
    /// Tope de píxeles de cada polígono; 0, sin tope.
    pub max_per_element: usize,
    pub seed: u64,
}

pub struct Samples {
    /// Fila y columna de cada muestra en la rejilla común.
    pub pixels: Vec<(usize, usize)>,
    /// Clase (0..k) o valor.
    pub target: Vec<f32>,
    /// El elemento de la capa del que sale cada muestra: los píxeles de un polígono comparten
    /// elemento, y con él el lado del reparto entrenamiento/prueba.
    pub element: Vec<u32>,
    /// Nombre de cada clase (vacío con un valor continuo).
    pub classes: Vec<String>,
    pub notes: Vec<String>,
}

/// Una reserva de tamaño fijo (algoritmo R de Vitter): cada elemento visto tiene la misma
/// probabilidad de quedarse sin saber de antemano cuántos habrá.
struct Reservoir {
    cap: usize,
    seen: u64,
    items: Vec<(u32, u32, u32)>,
}

impl Reservoir {
    fn push(&mut self, it: (u32, u32, u32), rng: &mut Rng) {
        self.seen += 1;
        if self.cap == 0 || self.items.len() < self.cap {
            self.items.push(it);
        } else {
            let j = (rng.next_u64() % self.seen) as usize;
            if j < self.cap {
                self.items[j] = it;
            }
        }
    }
}

fn field_of(fields: &[String], name: &str) -> Result<usize> {
    fields
        .iter()
        .position(|f| f.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            Error::Param(format!(
                "la capa no tiene el campo «{name}» (tiene: {})",
                fields.join(", ")
            ))
        })
}

/// Recoge las muestras de la capa sobre la rejilla de `stack`.
pub fn collect(stack: &Stack, spec: &SampleSpec) -> Result<Samples> {
    let (d, _, _) = crate::vecops::read_layer(&spec.layer)?;
    let col = field_of(&d.fields, &spec.field)?;
    let mut notes = Vec::new();
    // clase o valor de cada elemento
    let mut classes: Vec<String> = Vec::new();
    let mut code: Vec<Option<u32>> = vec![None; d.features.len()];
    let mut value: Vec<f32> = vec![f32::NAN; d.features.len()];
    match spec.kind {
        TargetKind::Class => {
            let mut names: Vec<String> = (0..d.features.len())
                .map(|i| d.text[i][col].trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            names.sort();
            names.dedup();
            // si todas son números, 2 va antes que 10
            if names.iter().all(|s| s.parse::<f64>().is_ok()) {
                names.sort_by(|a, b| {
                    a.parse::<f64>()
                        .unwrap_or(0.0)
                        .total_cmp(&b.parse::<f64>().unwrap_or(0.0))
                });
            }
            if names.len() < 2 {
                return Err(Error::Param(format!(
                    "el campo «{}» tiene {} clase(s): hacen falta al menos dos",
                    spec.field,
                    names.len()
                )));
            }
            for i in 0..d.features.len() {
                let t = d.text[i][col].trim();
                code[i] = names.iter().position(|n| n == t).map(|k| k as u32);
            }
            classes = names;
        }
        TargetKind::Value => {
            for i in 0..d.features.len() {
                let v = d.num[i][col];
                if v.is_finite() {
                    value[i] = v as f32;
                    code[i] = Some(0);
                }
            }
            if code.iter().all(Option::is_none) {
                return Err(Error::Param(format!(
                    "el campo «{}» no tiene ningún número",
                    spec.field
                )));
            }
        }
    }
    let skipped_empty = code.iter().filter(|c| c.is_none()).count();
    if skipped_empty > 0 {
        notes.push(format!(
            "{skipped_empty} elementos sin valor en «{}»: no se usan",
            spec.field
        ));
    }
    let slots = classes.len().max(1);
    let mut rng = Rng(spec.seed ^ 0x5851_F42D_4C95_7F2D);
    let mut res: Vec<Reservoir> = (0..slots)
        .map(|_| Reservoir {
            cap: spec.max_per_class,
            seen: 0,
            items: Vec::new(),
        })
        .collect();
    let (from, to) = (crate::crs::epsg_of(&spec.layer), stack.epsg);
    let moved = match (from, to) {
        (Some(a), Some(b)) if a != b => {
            notes.push(format!(
                "la capa estaba en EPSG:{a} y se lleva a EPSG:{b}, el de la rejilla"
            ));
            Some((a, b))
        }
        _ => None,
    };
    let mut outside = 0usize;
    if d.points && !d.polygons {
        let t = match moved {
            Some((a, b)) => Some(crate::reproject::transformer(a, b)?),
            None => None,
        };
        for (i, f) in d.features.iter().enumerate() {
            let Some(c) = code[i] else { continue };
            for v in f.parts.iter().flatten() {
                let at = match &t {
                    Some(t) => t.transform(v[0], v[1]).ok().map(|(x, y)| [x, y]),
                    None => Some(*v),
                };
                match at.and_then(|p| stack.pixel_of(p[0], p[1])) {
                    Some((r, cc)) => {
                        res[c as usize].push((r as u32, cc as u32, i as u32), &mut rng)
                    }
                    None => outside += 1,
                }
            }
        }
    } else {
        let mut regions: Vec<Region> = Vec::new();
        let mut owner: Vec<usize> = Vec::new();
        for (i, f) in d.features.iter().enumerate() {
            if code[i].is_none() || f.parts.is_empty() {
                continue;
            }
            regions.push(Region {
                name: String::new(),
                shape: Shape2::Polygon(Polygon::new(f.parts.clone())),
                attrs: Vec::new(),
            });
            owner.push(i);
        }
        if let Some((a, b)) = moved {
            regions = crate::reproject::regions(&regions, a, b)?;
        }
        let (cell, ext) = (stack.cell(), stack.extent());
        for (region, &i) in regions.iter().zip(&owner) {
            let Some(c) = code[i] else { continue };
            let b = region.bbox();
            let c0 = (((b[0] - ext[0]) / cell - 0.5).ceil().max(0.0)) as usize;
            let c1 = ((((b[2] - ext[0]) / cell - 0.5).floor()).max(-1.0) + 1.0) as usize;
            let r0 = (((ext[3] - b[3]) / cell - 0.5).ceil().max(0.0)) as usize;
            let r1 = ((((ext[3] - b[1]) / cell - 0.5).floor()).max(-1.0) + 1.0) as usize;
            let (c1, r1) = (c1.min(stack.cols()), r1.min(stack.rows()));
            let mut mine: Vec<(u32, u32)> = Vec::new();
            for r in r0..r1 {
                for cc in c0..c1 {
                    let (x, y) = stack.center(r, cc);
                    if region.contains(x, y) {
                        mine.push((r as u32, cc as u32));
                    }
                }
            }
            if mine.is_empty() {
                outside += 1;
                continue;
            }
            let cap = spec.max_per_element;
            if cap > 0 && mine.len() > cap {
                for k in 0..cap {
                    let j = k + rng.below(mine.len() - k);
                    mine.swap(k, j);
                }
                mine.truncate(cap);
            }
            for (r, cc) in mine {
                res[c as usize].push((r, cc, i as u32), &mut rng);
            }
        }
    }
    if outside > 0 {
        notes.push(format!(
            "{outside} elementos caen fuera de la rejilla común y no se usan"
        ));
    }
    let mut all: Vec<(u32, u32, u32, f32)> = Vec::new();
    for (c, r) in res.iter().enumerate() {
        if spec.kind == TargetKind::Class && r.seen as usize > r.items.len() {
            notes.push(format!(
                "«{}»: {} píxeles, se usan {} al azar",
                classes[c],
                r.seen,
                r.items.len()
            ));
        }
        for &(row, col, e) in &r.items {
            let t = match spec.kind {
                TargetKind::Class => c as f32,
                TargetKind::Value => value[e as usize],
            };
            all.push((row, col, e, t));
        }
    }
    // un píxel cubierto por dos elementos cuenta una vez, con el de menor número
    all.sort_by_key(|a| (a.0, a.1, a.2));
    let before = all.len();
    all.dedup_by_key(|a| (a.0, a.1));
    if all.len() < before {
        notes.push(format!(
            "{} píxeles repetidos (elementos que se solapan) se cuentan una vez",
            before - all.len()
        ));
    }
    all.sort_by_key(|a| (a.2, a.0, a.1));
    if all.len() < 2 {
        return Err(Error::Param(
            "ningún elemento de la capa cae sobre la rejilla común: comprueba el sistema y la extensión".into(),
        ));
    }
    Ok(Samples {
        pixels: all.iter().map(|a| (a.0 as usize, a.1 as usize)).collect(),
        target: all.iter().map(|a| a.3).collect(),
        element: all.iter().map(|a| a.2).collect(),
        classes,
        notes,
    })
}

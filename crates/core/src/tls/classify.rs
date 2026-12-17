//! `tls-classify`: suelo, ruido bajo, madera y hoja de una nube terrestre, más la altura sobre el
//! suelo de cada punto.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::knn::KdTree;
use crate::las::{ExtraAttr, ExtraKind, Reader, Writer, WriterOptions};
use crate::tls::reduce::reduce;
use crate::tls::terrain::{GroundParams, GroundSource, ground_by};
use crate::tls::volume::atomic_cloud;
use crate::tls::wood::{WoodParams, wood};
use crate::{Error, Result};

pub const GROUND: u8 = 2;
/// Hoja y matorral.
pub const LEAF: u8 = 5;
pub const NOISE: u8 = 7;
/// Madera: tronco y ramas, sin separar.
pub const WOOD: u8 = 65;
/// Un punto sin clase asignada (lo que no alcanzó a ningún punto reducido).
const UNCLASSIFIED: u8 = 1;

/// Hasta esta altura (m) sobre la superficie un punto es suelo.
const GROUND_BAND: f32 = 0.05;
/// Lado de las teselas de la madera y margen que se lee de más (m).
const TILE: f64 = 30.0;
const MARGIN: f64 = 5.0;
/// Teselas de madera que se procesan a la vez.
const TILES_AT_ONCE: usize = 2;
const HEIGHT_FIELD: &str = "altura";

#[derive(Clone, Debug)]
pub struct TlsClassifyJob {
    pub input: PathBuf,
    pub output: PathBuf,
    /// Detalle (m) con el que se separa madera de hoja.
    pub voxel: f64,
    /// Solo suelo, ruido y altura.
    pub ground_only: bool,
    /// Respeta la clase 2 que ya trae la nube.
    pub keep_ground: bool,
}

struct Cloud {
    /// Posición de cada punto analizado, relativa al mínimo del archivo.
    pts: Vec<[f32; 3]>,
    /// Su clase de entrada.
    class: Vec<u8>,
    /// Su posición en el archivo.
    at: Vec<u32>,
    min: [f64; 3],
    total: usize,
}

fn read_cloud(reader: &Reader) -> Result<Cloud> {
    let b = reader.header.bounds;
    let min = [b[0], b[1], b[2]];
    let rec_len = usize::from(reader.header.record_len);
    let cap = usize::try_from(reader.header.count).unwrap_or(0);
    let mut c = Cloud {
        pts: Vec::with_capacity(cap),
        class: Vec::with_capacity(cap),
        at: Vec::with_capacity(cap),
        min,
        total: 0,
    };
    let mut k = 0u32;
    reader.scan_raw(|bytes| {
        crate::check_cancel()?;
        for rec in bytes.chunks_exact(rec_len) {
            if let Some(p) = reader.decode(rec)
                && !p.is_noise()
                && p.x.is_finite()
                && p.y.is_finite()
                && p.z.is_finite()
            {
                c.pts.push([
                    (p.x - min[0]) as f32,
                    (p.y - min[1]) as f32,
                    (p.z - min[2]) as f32,
                ]);
                c.class.push(p.class);
                c.at.push(k);
            }
            k += 1;
        }
        Ok(())
    })?;
    c.total = k as usize;
    Ok(c)
}

/// Puntos candidatos a madera repartidos en teselas con margen: índices y si son propios.
fn tiles(pts: &[[f32; 3]], cand: &[u32]) -> BTreeMap<(i32, i32), Vec<(u32, bool)>> {
    let mut map: BTreeMap<(i32, i32), Vec<(u32, bool)>> = BTreeMap::new();
    for &i in cand {
        let q = pts[i as usize];
        let (x, y) = (f64::from(q[0]), f64::from(q[1]));
        let (hx, hy) = ((x / TILE).floor() as i32, (y / TILE).floor() as i32);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let (tx, ty) = (hx + dx, hy + dy);
                let home = dx == 0 && dy == 0;
                let (x0, y0) = (f64::from(tx) * TILE, f64::from(ty) * TILE);
                if home
                    || (x >= x0 - MARGIN
                        && x < x0 + TILE + MARGIN
                        && y >= y0 - MARGIN
                        && y < y0 + TILE + MARGIN)
                {
                    map.entry((tx, ty)).or_default().push((i, home));
                }
            }
        }
    }
    map
}

pub fn run(job: &TlsClassifyJob) -> Result<String> {
    if !(job.voxel > 0.0) {
        return Err(Error::Param("el vóxel debe ser positivo".into()));
    }
    let reader = Reader::open(&job.input)?;
    crate::paths::guard_output(&[&job.input], &job.output)?;
    let old_format = reader.header.format;
    // las clases por encima de 31 necesitan un byte de clase completo
    let template = if old_format < 6 {
        let n = crate::las::upgraded_format(old_format).ok_or_else(|| {
            Error::Unsupported(format!(
                "el formato de punto {old_format} no admite clases por encima de 31: convierte antes la nube"
            ))
        })?;
        Reader::open(&job.input)?.upgraded(n)
    } else {
        Reader::open(&job.input)?
    };
    let height_field = reader.extra_field(HEIGHT_FIELD);
    if let Some(f) = &height_field
        && f.code != 9
    {
        return Err(Error::Param(format!(
            "la nube ya tiene un atributo «{HEIGHT_FIELD}» que no es de coma flotante de 32 bits: renómbralo o bórralo antes"
        )));
    }
    let cloud = read_cloud(&reader)?;
    if cloud.pts.is_empty() {
        return Err(Error::Param(format!(
            "{} no tiene puntos que clasificar",
            job.input.display()
        )));
    }
    let m = cloud.pts.len();

    let classes: &[u8] = if job.keep_ground { &cloud.class } else { &[] };
    let origin = cloud.min;
    let ground_result = ground_by(
        m,
        &|i| {
            let q = cloud.pts[i];
            [
                f64::from(q[0]) + origin[0],
                f64::from(q[1]) + origin[1],
                f64::from(q[2]) + origin[2],
            ]
        },
        classes,
        &GroundParams::default(),
    )?;
    crate::check_cancel()?;
    let height: Vec<f32> = (0..m)
        .map(|i| {
            let q = cloud.pts[i];
            ground_result.height(
                f64::from(q[0]) + cloud.min[0],
                f64::from(q[1]) + cloud.min[1],
                f64::from(q[2]) + cloud.min[2],
            ) as f32
        })
        .collect();
    let mut class = vec![UNCLASSIFIED; m];
    let mut candidates: Vec<u32> = Vec::new();
    for i in 0..m {
        if ground_result.noise[i] {
            class[i] = NOISE;
        } else if height[i] <= GROUND_BAND {
            class[i] = GROUND;
        } else {
            candidates.push(i as u32);
        }
    }

    if !job.ground_only {
        let map = tiles(&cloud.pts, &candidates);
        crate::progress::begin(map.len() as u64);
        let voxel = job.voxel as f32;
        let tiles: Vec<&Vec<(u32, bool)>> = map.values().collect();
        let one = |n: usize, list: &Vec<(u32, bool)>| -> Vec<(u32, u8)> {
            let local: Vec<[f32; 3]> = list.iter().map(|(i, _)| cloud.pts[*i as usize]).collect();
            let kept = reduce(&local, voxel, 0.10, n as u64);
            let reduced: Vec<[f32; 3]> = kept.iter().map(|&k| local[k as usize]).collect();
            let reduced_h: Vec<f32> = kept
                .iter()
                .map(|&k| height[list[k as usize].0 as usize])
                .collect();
            let tree = KdTree::new(&reduced);
            let w = wood(&reduced, &reduced_h, &tree, &WoodParams::default());
            let mut hit = Vec::new();
            let mut out = Vec::new();
            for (i, own) in list {
                if !own {
                    continue;
                }
                tree.nearest(cloud.pts[*i as usize], 1, 2.0 * voxel, &mut hit);
                let c = match hit.first() {
                    Some(h) if w.is_wood[h.1 as usize] => WOOD,
                    Some(_) => LEAF,
                    None => UNCLASSIFIED,
                };
                out.push((*i, c));
            }
            out
        };
        // el camino más corto es secuencial: varias teselas a la vez ocupan los demás núcleos, con la
        // memoria acotada a unas pocas teselas
        for (g, group) in tiles.chunks(TILES_AT_ONCE).enumerate() {
            crate::check_cancel()?;
            let done: Vec<Vec<(u32, u8)>> = group
                .par_iter()
                .enumerate()
                .map(|(k, list)| one(g * TILES_AT_ONCE + k, list))
                .collect();
            for (i, c) in done.into_iter().flatten() {
                class[i as usize] = c;
            }
            crate::progress::advance(group.len() as u64);
        }
    }

    // escribe todos los puntos, en su orden, con la clase y la altura de los analizados
    let opts = WriterOptions {
        extra: if height_field.is_some() {
            Vec::new()
        } else {
            vec![ExtraAttr {
                name: HEIGHT_FIELD.into(),
                description: "height above ground".into(),
                kind: ExtraKind::F32,
            }]
        },
        ..WriterOptions::default()
    };
    let rec_len = usize::from(reader.header.record_len);
    atomic_cloud(&job.output, |tmp| {
        let mut w = Writer::create_with(tmp, &template, &opts)?;
        let mut rec_out: Vec<u8> = Vec::new();
        let (mut k, mut next) = (0usize, 0usize);
        reader.scan_raw(|bytes| {
            crate::check_cancel()?;
            for rec in bytes.chunks_exact(rec_len) {
                if old_format < 6 {
                    crate::las::upgrade_record(
                        old_format,
                        template.header.format,
                        rec,
                        &mut rec_out,
                    );
                } else {
                    rec_out.clear();
                    rec_out.extend_from_slice(rec);
                }
                let (c, h) = if next < cloud.at.len() && cloud.at[next] as usize == k {
                    next += 1;
                    (class[next - 1], height[next - 1])
                } else {
                    (0, f32::NAN)
                };
                k += 1;
                if c != 0 {
                    crate::las::set_class(template.header.format, &mut rec_out, c);
                }
                match &height_field {
                    Some(f) => {
                        if let Some(slot) = rec_out.get_mut(f.at..f.at + 4) {
                            slot.copy_from_slice(&h.to_le_bytes());
                        }
                        w.write(&rec_out)?;
                    }
                    None => w.write_with_extra(&rec_out, &h.to_le_bytes())?,
                }
            }
            Ok(())
        })?;
        w.finish()?;
        Ok(())
    })?;

    let count = |c: u8| class.iter().filter(|x| **x == c).count();
    let source = match ground_result.source {
        GroundSource::Classified => "el suelo ya clasificado de la nube",
        GroundSource::Filtered => "suelo hallado con el filtro",
        GroundSource::Assumed => "No hay suelo suficiente: se ha tomado la cota más baja",
    };
    let mut text = format!(
        "{} puntos: {} de suelo ({source}), {} de ruido bajo",
        cloud.total,
        count(GROUND),
        count(NOISE)
    );
    if !job.ground_only {
        text.push_str(&format!(
            ", {} de madera (clase {WOOD}) y {} de hoja o matorral (clase {LEAF})",
            count(WOOD),
            count(LEAF)
        ));
    }
    text.push_str(&format!(": {}", Path::new(&job.output).display()));
    Ok(text)
}

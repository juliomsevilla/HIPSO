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
/// Puntos (con el margen repetido) de las teselas de madera que se procesan a la vez: las grandes
/// van juntas, porque el camino más corto de cada una es secuencial y la más lenta marca el tiempo.
const POINTS_AT_ONCE: usize = 100_000_000;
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
    /// Puntos, con el margen, que se tienen a la vez en memoria; una nube mayor se reparte en teselas.
    pub tile_points: u64,
}

/// Puntos (con el margen incluido) que caben en una tesela de memoria.
pub const TILE_POINTS: u64 = 80_000_000;
/// Margen (m) con que se lee cada tesela grande: el filtro de suelo y la altura necesitan ver más
/// allá de su borde.
const OUTER_MARGIN: f64 = 6.0;
/// Bytes de cada punto en el volcado: posición en el archivo, x, y, z y clase.
const SPOOLED: usize = 17;

/// Los puntos de una tesela.
struct Cloud {
    /// Posición de cada punto analizado, relativa al mínimo del archivo.
    pts: Vec<[f32; 3]>,
    /// Su clase de entrada.
    class: Vec<u8>,
    /// Su posición en el archivo.
    at: Vec<u32>,
    /// Si es de la tesela y no de su margen.
    own: Vec<bool>,
    min: [f64; 3],
}

fn load_cloud(t: &crate::tls::spool::Loaded, min: [f64; 3]) -> Cloud {
    let n = t.len();
    let mut c = Cloud {
        pts: Vec::with_capacity(n),
        class: Vec::with_capacity(n),
        at: Vec::with_capacity(n),
        own: Vec::with_capacity(n),
        min,
    };
    let f = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    for i in 0..n {
        let (own, b) = t.get(i);
        c.at.push(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        c.pts.push([f(b, 4), f(b, 8), f(b, 12)]);
        c.class.push(b[16]);
        c.own.push(own);
    }
    c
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

/// Clasifica los puntos de una tesela y calcula su altura sobre el suelo.
fn classify_cloud(
    cloud: &Cloud,
    job: &TlsClassifyJob,
) -> Result<(Vec<u8>, Vec<f32>, GroundSource, Vec<[f64; 3]>)> {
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
    let mut at_risk: Vec<[f64; 3]> = Vec::new();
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
        let voxel = job.voxel as f32;
        let mut tiles: Vec<(&(i32, i32), &Vec<(u32, bool)>)> = map.iter().collect();
        tiles.sort_by_key(|(key, list)| (std::cmp::Reverse(list.len()), **key));
        // la semilla sale de la posición de la tesela y no de su orden, para que una misma tesela dé
        // lo mismo dentro de cualquier tesela mayor
        let one = |key: &(i32, i32), list: &Vec<(u32, bool)>| -> (Vec<(u32, u8)>, Vec<[f64; 3]>) {
            let n = (i64::from(key.0) << 32) ^ i64::from(key.1);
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
            let risk = w
                .at_risk
                .iter()
                .map(|r| {
                    [
                        f64::from(r.x) + cloud.min[0],
                        f64::from(r.y) + cloud.min[1],
                        f64::from(r.diameter),
                    ]
                })
                .collect();
            (out, risk)
        };
        // el camino más corto es secuencial: varias teselas a la vez ocupan los demás núcleos, con la
        // memoria acotada a unas pocas teselas
        let mut groups: Vec<&[(&(i32, i32), &Vec<(u32, bool)>)]> = Vec::new();
        let (mut from, mut points) = (0, 0usize);
        for (at, (_, list)) in tiles.iter().enumerate() {
            if at > from && points + list.len() > POINTS_AT_ONCE {
                groups.push(&tiles[from..at]);
                (from, points) = (at, 0);
            }
            points += list.len();
        }
        groups.push(&tiles[from..]);
        for group in groups {
            crate::check_cancel()?;
            let done: Vec<(Vec<(u32, u8)>, Vec<[f64; 3]>)> =
                group.par_iter().map(|(key, list)| one(key, list)).collect();
            for (classes, risk) in done {
                for (i, c) in classes {
                    class[i as usize] = c;
                }
                at_risk.extend(risk);
            }
        }
    }

    Ok((class, height, ground_result.source, at_risk))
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
    let b = reader.header.bounds;
    let min = [b[0], b[1], b[2]];
    let total = usize::try_from(reader.header.count).unwrap_or(usize::MAX);
    if total >= u32::MAX as usize {
        return Err(Error::Unsupported(
            "la nube tiene más de 4.000 millones de puntos: divídela antes".into(),
        ));
    }
    let layout = crate::tls::spool::layout_for(
        [b[0], b[1], b[3], b[4]],
        reader.header.count,
        job.tile_points,
        OUTER_MARGIN,
    )?;
    let mut spool = crate::tls::spool::Spool::new(layout, SPOOLED)?;
    let rec_len = usize::from(reader.header.record_len);
    let mut k = 0u32;
    let mut analysed = 0usize;
    crate::progress::begin(2 * reader.header.count);
    reader.scan_raw(|bytes| {
        crate::check_cancel()?;
        crate::progress::advance((bytes.len() / rec_len.max(1)) as u64);
        let mut rec = [0u8; SPOOLED];
        for r in bytes.chunks_exact(rec_len) {
            if let Some(p) = reader.decode(r)
                && !p.is_noise()
                && p.x.is_finite()
                && p.y.is_finite()
                && p.z.is_finite()
            {
                rec[..4].copy_from_slice(&k.to_le_bytes());
                for (d, v) in [p.x - min[0], p.y - min[1], p.z - min[2]].iter().enumerate() {
                    rec[4 + 4 * d..8 + 4 * d].copy_from_slice(&(*v as f32).to_le_bytes());
                }
                rec[16] = p.class;
                spool.push(p.x, p.y, &rec)?;
                analysed += 1;
            }
            k += 1;
        }
        Ok(())
    })?;
    spool.seal()?;
    if analysed == 0 {
        return Err(Error::Param(format!(
            "{} no tiene puntos que clasificar",
            job.input.display()
        )));
    }
    let mut class = vec![0u8; total];
    let mut height = vec![f32::NAN; total];
    let mut source = GroundSource::Classified;
    let mut at_risk: Vec<[f64; 3]> = Vec::new();
    for t in spool.tiles() {
        crate::check_cancel()?;
        let loaded = spool.load(t)?;
        let cloud = load_cloud(&loaded, min);
        drop(loaded);
        let (c, h, src, risk) = classify_cloud(&cloud, job)?;
        at_risk.extend(risk);
        source = match (source, src) {
            (GroundSource::Assumed, _) | (_, GroundSource::Assumed) => GroundSource::Assumed,
            (GroundSource::Filtered, _) | (_, GroundSource::Filtered) => GroundSource::Filtered,
            _ => GroundSource::Classified,
        };
        for (i, own) in cloud.own.iter().enumerate() {
            if *own {
                let at = cloud.at[i] as usize;
                class[at] = c[i];
                height[at] = h[i];
            }
        }
        crate::progress::advance(cloud.pts.len() as u64);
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
        let mut k = 0usize;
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
                let (c, h) = (class[k], height[k]);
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
    let source = match source {
        GroundSource::Classified => "el suelo ya clasificado de la nube",
        GroundSource::Filtered => "suelo hallado con el filtro",
        GroundSource::Assumed => "No hay suelo suficiente: se ha tomado la cota más baja",
    };
    let mut text = format!(
        "{} puntos: {} de suelo ({source}), {} de ruido bajo",
        total,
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
    // la franja de solape repite un brote en dos teselas
    at_risk.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut shown: Vec<[f64; 3]> = Vec::new();
    for r in at_risk {
        if !shown
            .iter()
            .any(|s| (s[0] - r[0]).hypot(s[1] - r[1]) < 0.15)
        {
            shown.push(r);
        }
    }
    if !job.ground_only && !shown.is_empty() {
        text.push_str(&format!(
            "\nAviso: {} brotes finos (de 7 a 20 cm a 1,3 m) están tan cerca de otro tronco que pueden haberse fundido con él y no salir como árbol propio en tls-trees; x, y y diámetro aproximado (cm):",
            shown.len()
        ));
        for r in shown {
            text.push_str(&format!(
                "\n  {:.2} {:.2} {:.0}",
                r[0],
                r[1],
                r[2] * 100.0
            ));
        }
    }
    Ok(text)
}

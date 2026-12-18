//! `tls-trees`: numera los árboles de una nube clasificada con `tls-classify`.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::knn::KdTree;
use crate::las::{ExtraAttr, ExtraKind, Reader, Writer, WriterOptions};
use crate::pointgraph::{Source, flow, knn_graph, shortest};
use crate::tls::classify::{GROUND, WOOD};
use crate::tls::reduce::reduce;
use crate::tls::seeds::{SeedKind, SeedParams, seeds};
use crate::tls::split::{SplitParams, edge_trees, split};
use crate::tls::volume::atomic_cloud;
use crate::vector::{ColKind, Table, Val};
use crate::{Error, Result};
use rayon::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub struct TreesParams {
    /// Detalle (m) de trabajo.
    pub voxel: f64,
    /// Detalle (m) con que se aclara la hoja.
    pub leaf_voxel: f64,
    pub stripe_low: f32,
    pub stripe_high: f32,
    /// Descarta los árboles pequeños.
    pub no_small: bool,
    /// Distancia (m) hasta la que un punto sin árbol toma el del punto con árbol más cercano; 0 lo
    /// desactiva.
    pub crown_reach: f32,
    /// Lado (m) de las teselas y margen (m) con que se leen.
    pub tile: f64,
    pub buffer: f64,
    /// Hasta tantos puntos la nube se procesa entera, sin teselas.
    pub whole_points: usize,
}

impl Default for TreesParams {
    fn default() -> Self {
        Self {
            voxel: 0.03,
            leaf_voxel: 0.08,
            stripe_low: 0.7,
            stripe_high: 3.5,
            no_small: false,
            crown_reach: 6.0,
            tile: 30.0,
            buffer: 12.0,
            whole_points: WHOLE_CLOUD_POINTS,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TlsTreesJob {
    pub input: PathBuf,
    /// Nube de salida, con el atributo `treeID`.
    pub output: PathBuf,
    /// Capa de puntos con un árbol por fila.
    pub layer: PathBuf,
    pub params: TreesParams,
}

/// Teselas que se procesan a la vez: la mayor parte del tiempo es un recorrido secuencial.
const TILES_AT_ONCE: usize = 2;
const TREE_FIELD: &str = "treeID";
const HEIGHT_FIELD: &str = "altura";
/// Valor por defecto de `whole_points`.
const WHOLE_CLOUD_POINTS: usize = 30_000_000;
/// Altura (m) sobre el suelo de un árbol pequeño.
const SMALL_HEIGHT: f32 = 4.0;
/// Puntos del contorno de la copa que se usan para su casco.
const HULL_SAMPLE: usize = 20_000;

/// Bytes de cada punto en el volcado: posición en el archivo, x, y, z, madera y altura.
const SPOOLED: usize = 21;

/// Los puntos de una tesela: los que no son suelo ni ruido.
struct TileCloud {
    /// Relativos al mínimo del archivo.
    pts: Vec<[f32; 3]>,
    height: Vec<f32>,
    wood: Vec<bool>,
    /// Posición en el archivo.
    at: Vec<u32>,
    own: Vec<bool>,
}

fn load_tile(t: &crate::tls::spool::Loaded) -> TileCloud {
    let n = t.len();
    let mut c = TileCloud {
        pts: Vec::with_capacity(n),
        height: Vec::with_capacity(n),
        wood: Vec::with_capacity(n),
        at: Vec::with_capacity(n),
        own: Vec::with_capacity(n),
    };
    let f = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    for i in 0..n {
        let (own, b) = t.get(i);
        c.at.push(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        c.pts.push([f(b, 4), f(b, 8), f(b, 12)]);
        c.wood.push(b[16] == 1);
        c.height.push(f(b, 17));
        c.own.push(own);
    }
    c
}

/// Lo que una tesela sabe de un tronco que ha sembrado.
struct SeedInfo {
    base: [f32; 2],
    owned: bool,
    /// Diámetro (m) a 1,3 m, si lo tiene.
    diameter: Option<f32>,
    small: bool,
}

struct TileOut {
    seeds: Vec<SeedInfo>,
    /// Índice del punto en la tesela y semilla local que se lo queda.
    labels: Vec<(u32, u32)>,
}

fn missing(what: &str) -> Error {
    Error::Param(format!(
        "la nube no tiene {what}: clasifícala antes con `tls-classify`"
    ))
}

/// Reparte en teselas los puntos que no son suelo ni ruido. Devuelve el reparto y cuántos puntos
/// hay en el archivo.
fn spool_cloud(reader: &Reader, p: &TreesParams) -> Result<(crate::tls::spool::Spool, usize, bool)> {
    let height_field = reader
        .extra_field(HEIGHT_FIELD)
        .ok_or_else(|| missing("el atributo altura"))?;
    let b = reader.header.bounds;
    let min = [b[0], b[1], b[2]];
    let whole = reader.header.count <= p.whole_points as u64;
    let layout = if whole {
        crate::tls::spool::layout_for([0.0, 0.0, b[3] - b[0], b[4] - b[1]], 0, 1, 0.0)?
    } else {
        crate::tile::Layout::new([0.0, 0.0, b[3] - b[0], b[4] - b[1]], p.tile, p.buffer, 1.0)?
    };
    let mut spool = crate::tls::spool::Spool::new(layout, SPOOLED)?;
    let rec_len = usize::from(reader.header.record_len);
    crate::progress::begin(2 * reader.header.count);
    let mut k = 0u32;
    reader.scan_raw(|bytes| {
        crate::check_cancel()?;
        crate::progress::advance((bytes.len() / rec_len.max(1)) as u64);
        let mut rec = [0u8; SPOOLED];
        for r in bytes.chunks_exact(rec_len) {
            if let Some(q) = reader.decode(r)
                && !q.is_noise()
                && q.class != GROUND
                && let Some(h) = height_field.get(r)
                && h.is_finite()
            {
                rec[..4].copy_from_slice(&k.to_le_bytes());
                for (d, v) in [q.x - min[0], q.y - min[1], q.z - min[2]].iter().enumerate() {
                    rec[4 + 4 * d..8 + 4 * d].copy_from_slice(&(*v as f32).to_le_bytes());
                }
                rec[16] = u8::from(q.class == WOOD);
                rec[17..21].copy_from_slice(&(h as f32).to_le_bytes());
                spool.push(q.x - min[0], q.y - min[1], &rec)?;
            }
            k += 1;
        }
        Ok(())
    })?;
    spool.seal()?;
    Ok((spool, k as usize, whole))
}

/// Cuánto cuelga de cada punto: los caminos más baratos desde el suelo, con un peso por celda de
/// 0,2 m.
fn flow_of(pts: &[[f32; 3]], height: &[f32], g: &crate::pointgraph::Graph) -> Vec<f32> {
    let sources: Vec<Source> = (0..pts.len() as u32)
        .filter(|&i| height[i as usize] < 0.3)
        .map(|i| Source {
            node: i,
            label: 0,
            cost: 0.0,
        })
        .collect();
    let paths = shortest(g, &sources, |_, _, l, _| l * l);
    let mut seen = std::collections::HashSet::new();
    let weight: Vec<f32> = pts
        .iter()
        .map(|q| {
            let k = (
                (q[0] / 0.2).floor() as i64,
                (q[1] / 0.2).floor() as i64,
                (q[2] / 0.2).floor() as i64,
            );
            f32::from(u8::from(seen.insert(k)))
        })
        .collect();
    flow(&paths, &weight)
}

fn process_tile(
    cloud: &TileCloud,
    core: [f64; 4],
    min: [f64; 2],
    whole: bool,
    p: &TreesParams,
) -> TileOut {
    let local: &[[f32; 3]] = &cloud.pts;
    let n = local.len();
    // la hoja solo sirve para conectar y cuesta mucho: se aclara más que la madera
    let mut kept: Vec<u32> = Vec::new();
    for want in [true, false] {
        let idx: Vec<u32> = (0..n as u32)
            .filter(|&k| cloud.wood[k as usize] == want)
            .collect();
        let sub: Vec<[f32; 3]> = idx.iter().map(|&k| local[k as usize]).collect();
        let voxel = if want { p.voxel } else { p.leaf_voxel } as f32;
        kept.extend(
            reduce(&sub, voxel, 0.10, 1)
                .into_iter()
                .map(|j| idx[j as usize]),
        );
    }
    kept.sort_unstable();
    let rp: Vec<[f32; 3]> = kept.iter().map(|&k| local[k as usize]).collect();
    let rh: Vec<f32> = kept.iter().map(|&k| cloud.height[k as usize]).collect();
    let rw: Vec<bool> = kept.iter().map(|&k| cloud.wood[k as usize]).collect();
    let tree = KdTree::new(&rp);
    let g = knn_graph(&rp, &tree, 16, 0.25);
    let fl = flow_of(&rp, &rh, &g);
    let sp = SeedParams {
        from: p.stripe_low,
        to: p.stripe_high,
        ..SeedParams::default()
    };
    let mut found = seeds(&rp, &rh, &rw, &fl, &sp);
    if p.no_small {
        found.retain(|s| s.kind == SeedKind::Stem);
    }
    let mut res = split(&rp, &rh, &rw, &found, &g, &SplitParams::default());
    if p.crown_reach > 0.0 {
        crate::tls::split::fill_crowns(&rp, &rw, &mut res.tree, &tree, p.crown_reach);
    }
    let info: Vec<SeedInfo> = found
        .iter()
        .map(|s| {
            let r = s
                .rings
                .iter()
                .min_by(|a, b| (a.h - 1.3).abs().total_cmp(&(b.h - 1.3).abs()));
            let base = r.map_or([0.0; 2], |r| r.center);
            let (x, y) = (f64::from(base[0]) + min[0], f64::from(base[1]) + min[1]);
            let owned = whole || (x >= core[0] && x < core[2] && y >= core[1] && y < core[3]);
            SeedInfo {
                base,
                owned,
                // más de un metro con un ajuste que no es bueno suele ser una cepa de varios brotes
                // o un matorral denso, no un tronco: es mejor dejar el diámetro vacío que dar uno
                // inventado (la cubicación mide cada brote por separado)
                diameter: r
                    .filter(|r| r.r > 0.0 && s.kind == SeedKind::Stem)
                    .filter(|r| r.r <= 0.5 || r.grade == crate::tls::section::Grade::Good)
                    .map(|r| 2.0 * r.r),
                small: s.kind == SeedKind::Small,
            }
        })
        .collect();
    let labels: Vec<(u32, u32)> = (0..n)
        .into_par_iter()
        .filter(|&i| cloud.own[i])
        .filter_map(|i| {
            let mut hit = Vec::new();
            let reach = if cloud.wood[i] { p.voxel } else { p.leaf_voxel };
            tree.nearest(cloud.pts[i], 1, 2.0 * reach as f32, &mut hit);
            let t = res.tree[hit.first()?.1 as usize];
            (t != 0).then_some((i as u32, t))
        })
        .collect();
    TileOut {
        seeds: info,
        labels,
    }
}

pub fn run(job: &TlsTreesJob) -> Result<String> {
    let p = &job.params;
    if !(p.voxel > 0.0) || !(p.tile > 0.0) || p.buffer < 0.0 {
        return Err(Error::Param(
            "el vóxel y la tesela deben ser positivos y el margen no negativo".into(),
        ));
    }
    let reader = Reader::open(&job.input)?;
    crate::paths::guard_output(&[&job.input], &job.output)?;
    crate::paths::guard_output(&[&job.input], &crate::paths::vector_path(&job.layer))?;
    let old_format = reader.header.format;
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
    let tree_field = reader.extra_field(TREE_FIELD);
    if let Some(f) = &tree_field
        && f.code != 5
    {
        return Err(Error::Param(format!(
            "la nube ya tiene un atributo «{TREE_FIELD}» que no es un entero de 32 bits sin signo: renómbralo o bórralo antes"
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
    let (spool, total, whole) = spool_cloud(&reader, p)?;

    // el árbol de cada punto del archivo, con un número provisional por semilla de cada tesela
    let mut tree_of = vec![0u32; total];
    struct Seen {
        base: [f32; 2],
        owned: bool,
        diameter: Option<f32>,
        small: bool,
    }
    #[derive(Clone, Default)]
    struct Acc {
        points: usize,
        top: f32,
        ground: (f64, usize),
    }
    let mut seen: Vec<Seen> = vec![Seen {
        base: [0.0; 2],
        owned: false,
        diameter: None,
        small: false,
    }];
    let mut acc: Vec<Acc> = vec![Acc::default()];
    // muestra de puntos propios con su semilla provisional (0: ninguna), para los bordes y las copas
    let stride = (total / 4_000_000).max(1);
    let mut sample: Vec<([f32; 2], u32)> = Vec::new();
    let tiles = spool.tiles();
    for group in tiles.chunks(TILES_AT_ONCE) {
        crate::check_cancel()?;
        let loaded: Vec<TileCloud> = group
            .iter()
            .map(|&t| spool.load(t).map(|l| load_tile(&l)))
            .collect::<Result<_>>()?;
        let outs: Vec<TileOut> = group
            .par_iter()
            .zip(&loaded)
            .map(|(&t, cloud)| {
                let core = if whole {
                    [f64::MIN, f64::MIN, f64::MAX, f64::MAX]
                } else {
                    spool.layout.core(t)
                };
                process_tile(cloud, core, [0.0, 0.0], whole, p)
            })
            .collect();
        for (cloud, out) in loaded.iter().zip(&outs) {
            let offset = seen.len() as u32 - 1;
            for sd in &out.seeds {
                seen.push(Seen {
                    base: sd.base,
                    owned: sd.owned,
                    diameter: sd.diameter,
                    small: sd.small,
                });
                acc.push(Acc::default());
            }
            let mut label = vec![0u32; cloud.pts.len()];
            for &(i, local) in &out.labels {
                label[i as usize] = offset + local;
            }
            for i in 0..cloud.pts.len() {
                if !cloud.own[i] {
                    continue;
                }
                let prov = label[i];
                tree_of[cloud.at[i] as usize] = prov;
                if (cloud.at[i] as usize).is_multiple_of(stride) {
                    sample.push(([cloud.pts[i][0], cloud.pts[i][1]], prov));
                }
                if prov != 0 {
                    let a = &mut acc[prov as usize];
                    a.points += 1;
                    a.top = a.top.max(cloud.height[i]);
                    if cloud.height[i] < 0.3 {
                        a.ground.0 +=
                            f64::from(cloud.pts[i][2]) + min[2] - f64::from(cloud.height[i]);
                        a.ground.1 += 1;
                    }
                }
            }
        }
        crate::progress::advance(
            loaded.iter().map(|c| c.pts.len() as u64).sum::<u64>() / 2,
        );
    }
    drop(spool);

    // identificadores finales por X y después por Y, desde 1
    let mut order: Vec<u32> = (1..seen.len() as u32)
        .filter(|&k| seen[k as usize].owned)
        .collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&seen[a as usize], &seen[b as usize]);
        a.base[0]
            .total_cmp(&b.base[0])
            .then(a.base[1].total_cmp(&b.base[1]))
    });
    let n_trees = order.len();
    let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    for (k, &prov) in order.iter().enumerate() {
        let g = &seen[prov as usize];
        grid.entry((g.base[0].floor() as i64, g.base[1].floor() as i64))
            .or_default()
            .push(k as u32);
    }
    // una semilla de otra tesela que no es propia se une al árbol propio que tiene a menos de 1 m
    let final_of = |base: [f32; 2]| -> u32 {
        let (cx, cy) = (base[0].floor() as i64, base[1].floor() as i64);
        let mut best: Option<(f32, u32)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &k in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    let g = &seen[order[k as usize] as usize];
                    let d = (g.base[0] - base[0]).hypot(g.base[1] - base[1]);
                    if d <= 1.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, k + 1));
                    }
                }
            }
        }
        best.map_or(0, |b| b.1)
    };
    let map: Vec<u32> = (0..seen.len() as u32)
        .map(|k| if k == 0 { 0 } else { final_of(seen[k as usize].base) })
        .collect();
    tree_of.par_iter_mut().for_each(|v| *v = map[*v as usize]);

    // estadísticas por árbol
    struct Stat {
        points: usize,
        top: f32,
        ground: (f64, usize),
        xy: Vec<[f64; 2]>,
    }
    let mut stats: Vec<Stat> = (0..n_trees)
        .map(|_| Stat {
            points: 0,
            top: 0.0,
            ground: (0.0, 0),
            xy: Vec::new(),
        })
        .collect();
    for (prov, a) in acc.iter().enumerate().skip(1) {
        let f = map[prov] as usize;
        if f == 0 {
            continue;
        }
        let s = &mut stats[f - 1];
        s.points += a.points;
        s.top = s.top.max(a.top);
        s.ground.0 += a.ground.0;
        s.ground.1 += a.ground.1;
    }
    let labelled = tree_of.iter().filter(|t| **t != 0).count();
    let (mut exy, mut etree) = (Vec::with_capacity(sample.len()), Vec::with_capacity(sample.len()));
    for (xy, prov) in &sample {
        exy.push(*xy);
        etree.push(map[*prov as usize]);
        if let Some(f) = map[*prov as usize].checked_sub(1).filter(|_| map[*prov as usize] != 0) {
            let s = &mut stats[f as usize];
            if s.xy.len() < HULL_SAMPLE {
                s.xy.push([f64::from(xy[0]) + min[0], f64::from(xy[1]) + min[1]]);
            }
        }
    }
    let edges = edge_trees(&exy, &etree, n_trees);
    let owned: Vec<&Seen> = order.iter().map(|&k| &seen[k as usize]).collect();

    // salidas: la nube y la capa
    let opts = WriterOptions {
        extra: if tree_field.is_some() {
            Vec::new()
        } else {
            vec![ExtraAttr {
                name: TREE_FIELD.into(),
                description: "tree id".into(),
                kind: ExtraKind::U32,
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
                let id = tree_of[k];
                k += 1;
                match &tree_field {
                    Some(f) => {
                        if let Some(slot) = rec_out.get_mut(f.at..f.at + 4) {
                            slot.copy_from_slice(&id.to_le_bytes());
                        }
                        w.write(&rec_out)?;
                    }
                    None => w.write_with_extra(&rec_out, &id.to_le_bytes())?,
                }
            }
            Ok(())
        })?;
        w.finish()?;
        Ok(())
    })?;

    let mut table = Table {
        columns: vec![
            ("TreeID".into(), ColKind::Num(8, 0)),
            ("X".into(), ColKind::Num(12, 3)),
            ("Y".into(), ColKind::Num(12, 3)),
            ("Z_SUELO".into(), ColKind::Num(9, 3)),
            ("DN_CM".into(), ColKind::Num(7, 1)),
            ("ALTURA_M".into(), ColKind::Num(7, 2)),
            ("DIAM_COPA".into(), ColKind::Num(7, 2)),
            ("PUNTOS".into(), ColKind::Num(10, 0)),
            ("AVISOS".into(), ColKind::Text(40)),
        ],
        rows: Vec::new(),
    };
    let mut pts_layer = Vec::new();
    let (mut n_edge, mut n_small) = (0usize, 0usize);
    for (k, g) in owned.iter().enumerate() {
        let s = &stats[k];
        let (x, y) = (f64::from(g.base[0]) + min[0], f64::from(g.base[1]) + min[1]);
        let z = if s.ground.1 > 0 {
            s.ground.0 / s.ground.1 as f64
        } else {
            f64::NAN
        };
        let crown = crown_diameter(&s.xy);
        let mut warn = Vec::new();
        if edges.get(k).is_some_and(|e| e.on_edge) {
            warn.push("BORDE");
            n_edge += 1;
        }
        if s.top < SMALL_HEIGHT || g.small {
            warn.push("PEQUENO");
            n_small += 1;
        }
        pts_layer.push([x, y, if z.is_finite() { z } else { 0.0 }]);
        table.rows.push(vec![
            Val::Int(k as i64 + 1),
            Val::Num(x),
            Val::Num(y),
            if z.is_finite() {
                Val::Num(z)
            } else {
                Val::Text(String::new())
            },
            g.diameter
                .map_or(Val::Text(String::new()), |d| Val::Num(f64::from(d) * 100.0)),
            Val::Num(f64::from(s.top)),
            crown.map_or(Val::Text(String::new()), Val::Num),
            Val::Int(s.points as i64),
            Val::Text(warn.join(";")),
        ]);
    }
    crate::paths::ensure_parent(&job.layer)?;
    let layer = crate::paths::vector_path(&job.layer);
    let prj = reader.header.epsg.and_then(crate::vector::prj_for_epsg);
    crate::vector::write_points(&layer, &pts_layer, true, &table, prj.as_deref())?;

    if n_trees == 0 {
        return Ok(format!(
            "No se halló ningún árbol: revisa que la nube tenga madera (clase 65) y la franja de {} a {} m. Capa vacía: {}",
            p.stripe_low,
            p.stripe_high,
            layer.display()
        ));
    }
    Ok(format!(
        "{n_trees} árboles ({n_edge} de borde, {n_small} pequeños), {labelled} de {} puntos con árbol: {} y {}",
        total,
        job.output.display(),
        layer.display()
    ))
}

/// Diámetro del círculo con el área del casco cóncavo de los puntos de la copa.
fn crown_diameter(xy: &[[f64; 2]]) -> Option<f64> {
    if xy.len() < 10 {
        return None;
    }
    let hull = crate::concavehull::concave_hull(xy, 0.3).ok()?;
    let area: f64 = hull
        .iter()
        .map(|r| crate::concavehull::ring_area(r).abs())
        .sum();
    (area > 0.0).then(|| 2.0 * (area / std::f64::consts::PI).sqrt())
}

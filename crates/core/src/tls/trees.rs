//! `tls-trees`: numera los árboles de una nube clasificada con `tls-classify`.

use std::collections::{BTreeMap, HashMap};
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

struct Cloud {
    pts: Vec<[f32; 3]>,
    height: Vec<f32>,
    wood: Vec<bool>,
    at: Vec<u32>,
    min: [f64; 3],
    total: usize,
}

/// Lo que una tesela sabe de un tronco que ha sembrado.
struct SeedInfo {
    local: u32,
    base: [f32; 2],
    owned: bool,
    /// Diámetro (m) a 1,3 m, si lo tiene.
    diameter: Option<f32>,
    small: bool,
}

struct TileOut {
    seeds: Vec<SeedInfo>,
    /// Punto de la nube y semilla local que se lo queda.
    labels: Vec<(u32, u32)>,
}

fn missing(what: &str) -> Error {
    Error::Param(format!(
        "la nube no tiene {what}: clasifícala antes con `tls-classify`"
    ))
}

fn read_cloud(reader: &Reader) -> Result<Cloud> {
    let height_field = reader
        .extra_field(HEIGHT_FIELD)
        .ok_or_else(|| missing("el atributo altura"))?;
    let b = reader.header.bounds;
    let min = [b[0], b[1], b[2]];
    let rec_len = usize::from(reader.header.record_len);
    let cap = usize::try_from(reader.header.count).unwrap_or(0);
    let mut c = Cloud {
        pts: Vec::with_capacity(cap),
        height: Vec::with_capacity(cap),
        wood: Vec::with_capacity(cap),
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
                && p.class != GROUND
                && let Some(h) = height_field.get(rec)
                && h.is_finite()
            {
                c.pts.push([
                    (p.x - min[0]) as f32,
                    (p.y - min[1]) as f32,
                    (p.z - min[2]) as f32,
                ]);
                c.height.push(h as f32);
                c.wood.push(p.class == WOOD);
                c.at.push(k);
            }
            k += 1;
        }
        Ok(())
    })?;
    c.total = k as usize;
    Ok(c)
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
    cloud: &Cloud,
    list: &[(u32, bool)],
    core: [f64; 4],
    whole: bool,
    p: &TreesParams,
) -> TileOut {
    let local: Vec<[f32; 3]> = list.iter().map(|(i, _)| cloud.pts[*i as usize]).collect();
    // la hoja solo sirve para conectar y cuesta mucho: se aclara más que la madera
    let mut kept: Vec<u32> = Vec::new();
    for want in [true, false] {
        let idx: Vec<u32> = (0..list.len() as u32)
            .filter(|&k| cloud.wood[list[k as usize].0 as usize] == want)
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
    let rh: Vec<f32> = kept
        .iter()
        .map(|&k| cloud.height[list[k as usize].0 as usize])
        .collect();
    let rw: Vec<bool> = kept
        .iter()
        .map(|&k| cloud.wood[list[k as usize].0 as usize])
        .collect();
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
    let res = split(&rp, &rh, &rw, &found, &g, &SplitParams::default());
    let info: Vec<SeedInfo> = found
        .iter()
        .map(|s| {
            let r = s
                .rings
                .iter()
                .min_by(|a, b| (a.h - 1.3).abs().total_cmp(&(b.h - 1.3).abs()));
            let base = r.map_or([0.0; 2], |r| r.center);
            let (x, y) = (f64::from(base[0]) + 0.0, f64::from(base[1]) + 0.0);
            let owned = whole || (x >= core[0] && x < core[2] && y >= core[1] && y < core[3]);
            SeedInfo {
                local: s.id,
                base,
                owned,
                diameter: r
                    .filter(|r| r.r > 0.0 && s.kind == SeedKind::Stem)
                    .map(|r| 2.0 * r.r),
                small: s.kind == SeedKind::Small,
            }
        })
        .collect();
    let labels: Vec<(u32, u32)> = list
        .par_iter()
        .filter(|(_, own)| *own)
        .filter_map(|(i, _)| {
            let mut hit = Vec::new();
            let reach = if cloud.wood[*i as usize] {
                p.voxel
            } else {
                p.leaf_voxel
            };
            tree.nearest(cloud.pts[*i as usize], 1, 2.0 * reach as f32, &mut hit);
            let t = res.tree[hit.first()?.1 as usize];
            (t != 0).then_some((*i, t))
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
    let cloud = read_cloud(&reader)?;
    let m = cloud.pts.len();

    // teselas: una sola si cabe
    let whole = m <= p.whole_points;
    let mut buckets: BTreeMap<(i32, i32), Vec<(u32, bool)>> = BTreeMap::new();
    if whole {
        buckets.insert((0, 0), (0..m as u32).map(|i| (i, true)).collect());
    } else {
        for (i, q) in cloud.pts.iter().enumerate() {
            let (x, y) = (f64::from(q[0]), f64::from(q[1]));
            let (hx, hy) = ((x / p.tile).floor() as i32, (y / p.tile).floor() as i32);
            let reach = (p.buffer / p.tile).ceil() as i32;
            for dx in -reach..=reach {
                for dy in -reach..=reach {
                    let (tx, ty) = (hx + dx, hy + dy);
                    let (x0, y0) = (f64::from(tx) * p.tile, f64::from(ty) * p.tile);
                    let home = dx == 0 && dy == 0;
                    if home
                        || (x >= x0 - p.buffer
                            && x < x0 + p.tile + p.buffer
                            && y >= y0 - p.buffer
                            && y < y0 + p.tile + p.buffer)
                    {
                        buckets.entry((tx, ty)).or_default().push((i as u32, home));
                    }
                }
            }
        }
    }
    crate::progress::begin(buckets.len() as u64);
    let jobs: Vec<([f64; 4], &Vec<(u32, bool)>)> = buckets
        .iter()
        .filter(|(_, list)| list.iter().any(|(_, own)| *own))
        .map(|(&(tx, ty), list)| {
            let core = if whole {
                [f64::MIN, f64::MIN, f64::MAX, f64::MAX]
            } else {
                [
                    f64::from(tx) * p.tile,
                    f64::from(ty) * p.tile,
                    f64::from(tx) * p.tile + p.tile,
                    f64::from(ty) * p.tile + p.tile,
                ]
            };
            (core, list)
        })
        .collect();
    let mut outs: Vec<TileOut> = Vec::new();
    for group in jobs.chunks(TILES_AT_ONCE) {
        crate::check_cancel()?;
        let done: Vec<TileOut> = group
            .par_iter()
            .map(|(core, list)| process_tile(&cloud, list, *core, whole, p))
            .collect();
        crate::progress::advance(group.len() as u64);
        outs.extend(done);
    }

    // identificadores finales por X y después por Y, desde 1
    struct Global {
        base: [f32; 2],
        diameter: Option<f32>,
        small: bool,
    }
    let mut owned: Vec<Global> = Vec::new();
    for o in &outs {
        for s in o.seeds.iter().filter(|s| s.owned) {
            owned.push(Global {
                base: s.base,
                diameter: s.diameter,
                small: s.small,
            });
        }
    }
    owned.sort_by(|a, b| {
        a.base[0]
            .total_cmp(&b.base[0])
            .then(a.base[1].total_cmp(&b.base[1]))
    });
    let n_trees = owned.len();
    let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    for (k, g) in owned.iter().enumerate() {
        grid.entry((g.base[0].floor() as i64, g.base[1].floor() as i64))
            .or_default()
            .push(k as u32);
    }
    let global_of = |base: [f32; 2]| -> Option<u32> {
        let (cx, cy) = (base[0].floor() as i64, base[1].floor() as i64);
        let mut best: Option<(f32, u32)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &k in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    let g = &owned[k as usize];
                    let d = (g.base[0] - base[0]).hypot(g.base[1] - base[1]);
                    if d <= 1.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, k + 1));
                    }
                }
            }
        }
        best.map(|b| b.1)
    };
    let mut tree_of = vec![0u32; m];
    for o in &outs {
        let map: HashMap<u32, u32> = o
            .seeds
            .iter()
            .filter_map(|s| global_of(s.base).map(|g| (s.local, g)))
            .collect();
        for &(i, local) in &o.labels {
            if let Some(&g) = map.get(&local) {
                tree_of[i as usize] = g;
            }
        }
    }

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
    let labelled = tree_of.iter().filter(|t| **t != 0).count();
    let stride = (labelled / (HULL_SAMPLE * n_trees.max(1)) + 1).max(1);
    for i in 0..m {
        let t = tree_of[i];
        if t == 0 {
            continue;
        }
        let s = &mut stats[t as usize - 1];
        s.points += 1;
        s.top = s.top.max(cloud.height[i]);
        if cloud.height[i] < 0.3 {
            s.ground.0 += f64::from(cloud.pts[i][2]) + cloud.min[2] - f64::from(cloud.height[i]);
            s.ground.1 += 1;
        }
        if s.points.is_multiple_of(stride) {
            s.xy.push([
                f64::from(cloud.pts[i][0]) + cloud.min[0],
                f64::from(cloud.pts[i][1]) + cloud.min[1],
            ]);
        }
    }
    let step = (labelled / 4_000_000).max(1);
    let (mut exy, mut etree) = (Vec::new(), Vec::new());
    for i in (0..m).step_by(step) {
        exy.push([cloud.pts[i][0], cloud.pts[i][1]]);
        etree.push(tree_of[i]);
    }
    let edges = edge_trees(&exy, &etree, n_trees);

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
        let (mut k, mut cursor) = (0u32, 0usize);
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
                let id = if cursor < m && cloud.at[cursor] == k {
                    cursor += 1;
                    tree_of[cursor - 1]
                } else {
                    0
                };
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
        let (x, y) = (
            f64::from(g.base[0]) + cloud.min[0],
            f64::from(g.base[1]) + cloud.min[1],
        );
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
        cloud.total,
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

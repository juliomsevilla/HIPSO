//! Cubicación de los árboles de una nube terrestre: de los puntos de un árbol al modelo.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::knn::KdTree;
use crate::las::{ExtraAttr, ExtraKind, Reader, Writer, WriterOptions};
use crate::paths::Formats;
use crate::pointgraph::NONE;
use crate::tls::model::{Flag, TreeModel};
use crate::tls::radii::{RadiusParams, RadiusSource, radii};
use crate::tls::reduce::reduce;
use crate::tls::skeleton::{SkeletonParams, bridge_stem, skeleton};
use crate::tls::stools::split_stems;
use crate::vector::{ColKind, Table, Val};
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct VolumeParams {
    /// Altura (m) donde empieza la primera troza.
    pub base_height: f64,
    /// Diámetro (m) en la punta delgada.
    pub top_diameter: f64,
    pub log_length: f64,
    /// Diámetro (m) desde el que la madera es gruesa.
    pub thick_diameter: f64,
    /// Altura (m) que separa brotes de bifurcados.
    pub fork_height: f64,
    pub stool_distance: f64,
    /// Lado (m) del vóxel al que se homogeneiza la nube de cada árbol.
    pub voxel: f32,
    /// Alto (m) sobre el punto más bajo cuyos puntos son la base del árbol.
    pub foot: f32,
}

impl Default for VolumeParams {
    fn default() -> Self {
        Self {
            base_height: 0.10,
            top_diameter: 0.07,
            log_length: 0.5,
            thick_diameter: 0.07,
            fork_height: 1.3,
            stool_distance: 0.6,
            voxel: 0.01,
            foot: 0.20,
        }
    }
}

/// Puntos de un archivo en coordenadas relativas a su mínimo, con ese mínimo. Solo las clases
/// `classes` si se dan; ninguna lista las acepta todas.
pub fn read_points(path: &Path, classes: &[u8]) -> Result<(Vec<[f32; 3]>, [f64; 3])> {
    let reader = Reader::open(path)?;
    let mut raw: Vec<[f64; 3]> = Vec::new();
    reader.scan(|p| {
        if !p.is_noise() && (classes.is_empty() || classes.contains(&p.class)) {
            raw.push([p.x, p.y, p.z]);
        }
    })?;
    if raw.is_empty() {
        return Err(Error::Param(format!(
            "{} no tiene puntos que medir",
            path.display()
        )));
    }
    let mut min = [f64::MAX; 3];
    for p in &raw {
        for d in 0..3 {
            min[d] = min[d].min(p[d]);
        }
    }
    let pts = raw
        .iter()
        .map(|p| {
            [
                (p[0] - min[0]) as f32,
                (p[1] - min[1]) as f32,
                (p[2] - min[2]) as f32,
            ]
        })
        .collect();
    Ok((pts, min))
}

/// Mide la nube de un árbol, o de varios troncos unidos por la base. `pts` está en coordenadas
/// relativas y su punto más bajo es el pie. Devuelve un modelo por tronco; vacío si no hay un
/// esqueleto que medir.
pub fn measure(id: u32, pts: &[[f32; 3]], p: &VolumeParams) -> Vec<TreeModel> {
    if pts.is_empty() {
        return Vec::new();
    }
    let kept = reduce(pts, p.voxel, 0.10, u64::from(id));
    let wood: Vec<[f32; 3]> = kept.iter().map(|&i| pts[i as usize]).collect();
    let low = wood.iter().map(|q| q[2]).fold(f32::MAX, f32::min);
    let foot: Vec<u32> = (0..wood.len() as u32)
        .filter(|&i| wood[i as usize][2] < low + p.foot)
        .collect();
    let params = SkeletonParams::default();
    let Some(mut sk) = skeleton(&wood, &foot, &params) else {
        return Vec::new();
    };
    let top = f64::from(wood.iter().map(|q| q[2]).fold(f32::MIN, f32::max));
    let tree = KdTree::new(&wood);
    bridge_stem(&mut sk, &wood, &tree, top, &params);
    let r = radii(&sk, &wood, &tree, top, &RadiusParams::default());
    let origin = sk.nodes[0].p;
    split_stems(
        TreeModel::new(id, origin, sk, r, top, pts.len()),
        p.fork_height,
    )
}

#[derive(Clone, Debug)]
pub struct VolumeJob {
    pub input: PathBuf,
    /// La capa de árboles; su nombre da el de las demás salidas.
    pub output: PathBuf,
    pub params: VolumeParams,
    pub formats: Formats,
    /// Escribe los ejes (líneas 3D) y los cilindros.
    pub axes: bool,
    pub model_cloud: bool,
    /// Escribe la nube de entrada con el tronco en la clase 64 y las ramas en la 65.
    pub stem_classes: bool,
    /// Toda la nube es un árbol: no hace falta `treeID`.
    pub single: bool,
}

impl VolumeJob {
    fn side(&self, suffix: &str, ext: &str) -> PathBuf {
        self.output.with_file_name(format!(
            "{}_{suffix}.{ext}",
            crate::paths::stem(&self.output)
        ))
    }

    fn cloud_ext(&self) -> String {
        self.input
            .extension()
            .map_or("las".to_string(), |e| e.to_string_lossy().into_owned())
    }
}

/// Los modelos de un `treeID` y el mínimo de sus puntos, origen de sus coordenadas relativas.
struct Measured {
    id: u32,
    min: [f64; 3],
    models: Vec<TreeModel>,
    wood_fallback: bool,
}

fn flag_text(f: Flag) -> &'static str {
    match f {
        Flag::Edge => "BORDE",
        Flag::Small => "PEQUENO",
        Flag::Estimated => "ESTIMADO",
        Flag::NoMeasure => "SIN_MEDIDA",
        Flag::WideBase => "BASE_ANCHA",
        Flag::AssumedGround => "SUELO_SUPUESTO",
        Flag::Forked => "BIFURCADO",
        Flag::Sprout => "BROTE",
        Flag::ShiftedDbh => "DN_DESPLAZADO",
    }
}

fn source_text(s: RadiusSource) -> &'static str {
    match s {
        RadiusSource::Measured => "medido",
        RadiusSource::Smoothed => "alisado",
        RadiusSource::Taper => "perfil",
        RadiusSource::Inferred => "tuberias",
    }
}

fn csv_text(t: &Table) -> String {
    let mut s = t
        .columns
        .iter()
        .map(|c| c.0.clone())
        .collect::<Vec<_>>()
        .join(",");
    s.push('\n');
    for row in &t.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| match v {
                Val::Text(x) => x.clone(),
                Val::Num(x) => format!("{x:.5}"),
                Val::Int(x) => x.to_string(),
            })
            .collect();
        s.push_str(&cells.join(","));
        s.push('\n');
    }
    s
}

fn num_or_empty(v: f64) -> Val {
    if v.is_finite() {
        Val::Num(v)
    } else {
        Val::Text(String::new())
    }
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn frustum(l: f64, r1: f64, r2: f64) -> f64 {
    std::f64::consts::PI * l / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

/// Un tramo del modelo: del nodo padre al nodo.
struct Segment {
    axis: u32,
    order: u8,
    a: [f64; 3],
    b: [f64; 3],
    r0: f64,
    r1: f64,
    source: RadiusSource,
    bridged: bool,
}

fn segments(m: &TreeModel, min: [f64; 3]) -> Vec<Segment> {
    let nodes = &m.skeleton.nodes;
    let abs = |p: [f64; 3]| [p[0] + min[0], p[1] + min[1], p[2] + min[2]];
    nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.parent != NONE)
        .map(|(i, n)| {
            let par = n.parent as usize;
            Segment {
                axis: n.axis,
                order: n.order,
                a: abs(nodes[par].p),
                b: abs(n.p),
                r0: f64::from(m.radius[par].r),
                r1: f64::from(m.radius[i].r),
                source: m.radius[i].source,
                bridged: n.bridged,
            }
        })
        .collect()
}

/// Reparte los puntos por `treeID`. Con `single`, todo es el árbol 1.
/// Los puntos de un árbol que se miden, en metros desde el mínimo de la nube.
struct TreePoints {
    id: u32,
    pts: Vec<[f32; 3]>,
    /// No tiene puntos de tronco ni de rama: se miden todos los suyos.
    fallback: bool,
}

/// Lee los árboles de la nube. Solo guarda la madera (clases 64 y 65), en `f32` desde el mínimo de
/// la nube, que es lo que cabe en memoria con cientos de millones de puntos; los árboles sin madera
/// piden una segunda pasada que recoge todos sus puntos.
fn load_trees(job: &VolumeJob) -> Result<([f64; 3], Vec<TreePoints>)> {
    let reader = Reader::open(&job.input)?;
    let field = reader.extra_field("treeID");
    if field.is_none() && !job.single {
        return Err(Error::Param(format!(
            "{} no tiene el atributo treeID: numera antes los árboles con `tls-trees`, o usa --single si toda la nube es un árbol",
            job.input.display()
        )));
    }
    let b = reader.header.bounds;
    let origin = [b[0], b[1], b[2]];
    let rec_len = usize::from(reader.header.record_len);
    let id_of = |rec: &[u8]| match (&field, job.single) {
        (_, true) => 1,
        (Some(f), false) => f.id(rec),
        (None, false) => 0,
    };
    let rel = |p: &crate::las::Point| {
        [
            (p.x - origin[0]) as f32,
            (p.y - origin[1]) as f32,
            (p.z - origin[2]) as f32,
        ]
    };
    let mut wood: BTreeMap<u32, Vec<[f32; 3]>> = BTreeMap::new();
    let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    reader.scan_raw(|bytes| {
        crate::check_cancel()?;
        for rec in bytes.chunks_exact(rec_len) {
            let Some(p) = reader.decode(rec) else {
                continue;
            };
            if p.is_noise() || p.class == 2 {
                continue;
            }
            let id = id_of(rec);
            if id == 0 {
                continue;
            }
            seen.insert(id);
            if p.class == crate::classes::STEM || p.class == crate::classes::BRANCH {
                wood.entry(id).or_default().push(rel(&p));
            }
        }
        Ok(())
    })?;
    if seen.is_empty() {
        return Err(Error::Param(format!(
            "{} no tiene ningún punto con treeID distinto de cero",
            job.input.display()
        )));
    }
    let bare: std::collections::HashSet<u32> =
        seen.iter().copied().filter(|id| !wood.contains_key(id)).collect();
    let mut all_points: BTreeMap<u32, Vec<[f32; 3]>> = BTreeMap::new();
    if !bare.is_empty() {
        reader.scan_raw(|bytes| {
            crate::check_cancel()?;
            for rec in bytes.chunks_exact(rec_len) {
                let Some(p) = reader.decode(rec) else {
                    continue;
                };
                if p.is_noise() || p.class == 2 {
                    continue;
                }
                let id = id_of(rec);
                if bare.contains(&id) {
                    all_points.entry(id).or_default().push(rel(&p));
                }
            }
            Ok(())
        })?;
    }
    let trees = seen
        .into_iter()
        .map(|id| match wood.remove(&id) {
            Some(pts) => TreePoints {
                id,
                pts,
                fallback: false,
            },
            None => TreePoints {
                id,
                pts: all_points.remove(&id).unwrap_or_default(),
                fallback: true,
            },
        })
        .collect();
    Ok((origin, trees))
}

fn measure_all(job: &VolumeJob, origin: [f64; 3], trees: Vec<TreePoints>) -> Result<Vec<Measured>> {
    let mut trees = trees;
    // los mayores primero: el último en acabar no es el mayor
    trees.sort_by_key(|t| std::cmp::Reverse(t.pts.len()));
    crate::progress::begin(trees.len() as u64);
    let out: Vec<Result<Measured>> = trees
        .par_iter()
        .map(|t| {
            crate::check_cancel()?;
            let mut low = [f32::MAX; 3];
            for p in &t.pts {
                for d in 0..3 {
                    low[d] = low[d].min(p[d]);
                }
            }
            let rel: Vec<[f32; 3]> = t
                .pts
                .iter()
                .map(|p| [p[0] - low[0], p[1] - low[1], p[2] - low[2]])
                .collect();
            let models = measure(t.id, &rel, &job.params);
            crate::progress::advance(1);
            Ok(Measured {
                id: t.id,
                min: [
                    origin[0] + f64::from(low[0]),
                    origin[1] + f64::from(low[1]),
                    origin[2] + f64::from(low[2]),
                ],
                models,
                wood_fallback: t.fallback,
            })
        })
        .collect();
    let mut all = out.into_iter().collect::<Result<Vec<_>>>()?;
    all.sort_by_key(|m| m.id);
    Ok(all)
}

fn tree_table(job: &VolumeJob, all: &[Measured]) -> (Vec<[f64; 3]>, Table) {
    let p = &job.params;
    let mut cols: Vec<(String, ColKind)> = vec![
        ("TreeID".into(), ColKind::Num(8, 0)),
        ("TALLO".into(), ColKind::Num(3, 0)),
        ("X".into(), ColKind::Num(12, 3)),
        ("Y".into(), ColKind::Num(12, 3)),
        ("Z_SUELO".into(), ColKind::Num(9, 3)),
        ("DN_CM".into(), ColKind::Num(7, 1)),
        ("H_DN".into(), ColKind::Num(6, 2)),
        ("ALTURA_M".into(), ColKind::Num(7, 2)),
        ("VOL_TOTAL".into(), ColKind::Num(10, 5)),
        ("VOL_FUSTE".into(), ColKind::Num(10, 5)),
        ("VOL_RAMAS".into(), ColKind::Num(10, 5)),
        ("VOL_GRUESO".into(), ColKind::Num(10, 5)),
        ("VOL_MEDIDO".into(), ColKind::Num(10, 5)),
        ("PCT_MEDIDO".into(), ColKind::Num(5, 0)),
        ("H_MEDIDA".into(), ColKind::Num(6, 2)),
        ("N_RAMAS".into(), ColKind::Num(6, 0)),
        ("N_TROZAS".into(), ColKind::Num(4, 0)),
        ("AB_M2".into(), ColKind::Num(8, 5)),
        ("INCLIN".into(), ColKind::Num(5, 1)),
        ("CEPA".into(), ColKind::Num(6, 0)),
        ("BROTES".into(), ColKind::Num(3, 0)),
        ("H_BIF".into(), ColKind::Num(6, 2)),
        ("PUNTOS".into(), ColKind::Num(10, 0)),
        ("AVISOS".into(), ColKind::Text(80)),
    ];
    cols.shrink_to_fit();
    let (mut pts, mut rows) = (Vec::new(), Vec::new());
    for t in all {
        for (k, m) in t.models.iter().enumerate() {
            let nodes = &m.skeleton.nodes;
            let v = m.volumes(p.thick_diameter);
            let origin = [m.origin[0] + t.min[0], m.origin[1] + t.min[1], t.min[2]];
            pts.push(origin);
            let dbh = m.dbh();
            let n_logs = m.logs(p.base_height, p.log_length, p.top_diameter).len();
            let n_branches = nodes
                .iter()
                .filter(|n| n.axis != 1)
                .map(|n| n.axis)
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let h_measured = nodes
                .iter()
                .enumerate()
                .filter(|(i, n)| {
                    n.axis == 1
                        && matches!(
                            m.radius[*i].source,
                            RadiusSource::Measured | RadiusSource::Smoothed
                        )
                })
                .map(|(_, n)| n.p[2] + m.root_offset)
                .fold(f64::NAN, f64::max);
            let tilt = {
                let trunk = m.trunk();
                let a = nodes[trunk[0]].p;
                trunk
                    .iter()
                    .map(|&i| nodes[i].p)
                    .find(|q| q[2] - a[2] >= 1.0)
                    .map_or(f64::NAN, |q| {
                        (q[0] - a[0])
                            .hypot(q[1] - a[1])
                            .atan2(q[2] - a[2])
                            .to_degrees()
                    })
            };
            let flags = m
                .flags
                .iter()
                .map(|f| flag_text(*f))
                .collect::<Vec<_>>()
                .join(";");
            rows.push(vec![
                Val::Int(i64::from(m.id)),
                Val::Int(k as i64 + 1),
                Val::Num(origin[0]),
                Val::Num(origin[1]),
                Val::Num(origin[2]),
                dbh.map_or(Val::Text(String::new()), |d| Val::Num(d.0 * 100.0)),
                dbh.map_or(Val::Text(String::new()), |d| Val::Num(d.1)),
                Val::Num(m.height),
                Val::Num(v.total),
                Val::Num(v.stem),
                Val::Num(v.branches),
                Val::Num(v.thick),
                Val::Num(v.measured_share * v.total),
                Val::Num((v.measured_share * 100.0).round()),
                num_or_empty(h_measured),
                Val::Int(n_branches as i64),
                Val::Int(n_logs as i64),
                dbh.map_or(Val::Text(String::new()), |d| {
                    Val::Num(std::f64::consts::PI * d.0 * d.0 / 4.0)
                }),
                num_or_empty(tilt),
                m.stool
                    .as_ref()
                    .map_or(Val::Text(String::new()), |s| Val::Int(i64::from(s.id))),
                m.stool
                    .as_ref()
                    .map_or(Val::Int(1), |s| Val::Int(i64::from(s.sprouts))),
                m.stool
                    .as_ref()
                    .and_then(|s| s.fork_height)
                    .map_or(Val::Text(String::new()), Val::Num),
                Val::Int(m.points as i64),
                Val::Text(flags),
            ]);
        }
    }
    (
        pts,
        Table {
            columns: cols,
            rows,
        },
    )
}

fn logs_table(job: &VolumeJob, all: &[Measured]) -> Table {
    let p = &job.params;
    let mut t = Table {
        columns: vec![
            ("TreeID".into(), ColKind::Num(8, 0)),
            ("TALLO".into(), ColKind::Num(3, 0)),
            ("EJE".into(), ColKind::Num(6, 0)),
            ("H0".into(), ColKind::Num(7, 2)),
            ("H1".into(), ColKind::Num(7, 2)),
            ("D0_CM".into(), ColKind::Num(7, 1)),
            ("D1_CM".into(), ColKind::Num(7, 1)),
            ("LONG_M".into(), ColKind::Num(6, 2)),
            ("VOL_M3".into(), ColKind::Num(9, 5)),
        ],
        rows: Vec::new(),
    };
    for tree in all {
        for (k, m) in tree.models.iter().enumerate() {
            for l in m.logs(p.base_height, p.log_length, p.top_diameter) {
                t.rows.push(vec![
                    Val::Int(i64::from(m.id)),
                    Val::Int(k as i64 + 1),
                    Val::Int(i64::from(l.axis)),
                    Val::Num(l.h0 + m.root_offset),
                    Val::Num(l.h1 + m.root_offset),
                    Val::Num(l.d0 * 100.0),
                    Val::Num(l.d1 * 100.0),
                    Val::Num(l.h1 - l.h0),
                    Val::Num(l.volume),
                ]);
            }
        }
    }
    t
}

fn cylinders_table(all: &[Measured]) -> Table {
    let mut t = Table {
        columns: vec![
            ("TreeID".into(), ColKind::Num(8, 0)),
            ("TALLO".into(), ColKind::Num(3, 0)),
            ("EJE".into(), ColKind::Num(6, 0)),
            ("ORDEN".into(), ColKind::Num(3, 0)),
            ("X0".into(), ColKind::Num(12, 3)),
            ("Y0".into(), ColKind::Num(12, 3)),
            ("Z0".into(), ColKind::Num(9, 3)),
            ("X1".into(), ColKind::Num(12, 3)),
            ("Y1".into(), ColKind::Num(12, 3)),
            ("Z1".into(), ColKind::Num(9, 3)),
            ("R0_M".into(), ColKind::Num(8, 4)),
            ("R1_M".into(), ColKind::Num(8, 4)),
            ("LONG_M".into(), ColKind::Num(8, 4)),
            ("VOL_M3".into(), ColKind::Num(10, 6)),
            ("ORIGEN".into(), ColKind::Text(10)),
            ("NOTA".into(), ColKind::Text(10)),
        ],
        rows: Vec::new(),
    };
    for tree in all {
        for (k, m) in tree.models.iter().enumerate() {
            for s in segments(m, tree.min) {
                let l = dist3(s.a, s.b);
                t.rows.push(vec![
                    Val::Int(i64::from(m.id)),
                    Val::Int(k as i64 + 1),
                    Val::Int(i64::from(s.axis)),
                    Val::Int(i64::from(s.order)),
                    Val::Num(s.a[0]),
                    Val::Num(s.a[1]),
                    Val::Num(s.a[2]),
                    Val::Num(s.b[0]),
                    Val::Num(s.b[1]),
                    Val::Num(s.b[2]),
                    Val::Num(s.r0),
                    Val::Num(s.r1),
                    Val::Num(l),
                    Val::Num(frustum(l, s.r0, s.r1)),
                    Val::Text(source_text(s.source).into()),
                    Val::Text(if s.bridged {
                        "puente".into()
                    } else {
                        String::new()
                    }),
                ]);
            }
        }
    }
    t
}

fn axes_layer(all: &[Measured]) -> (Vec<Vec<[f64; 3]>>, Table) {
    let mut t = Table {
        columns: vec![
            ("TreeID".into(), ColKind::Num(8, 0)),
            ("TALLO".into(), ColKind::Num(3, 0)),
            ("EJE".into(), ColKind::Num(6, 0)),
            ("ORDEN".into(), ColKind::Num(3, 0)),
            ("LONG_M".into(), ColKind::Num(8, 3)),
            ("D_INI_CM".into(), ColKind::Num(7, 1)),
            ("D_FIN_CM".into(), ColKind::Num(7, 1)),
            ("VOL_M3".into(), ColKind::Num(10, 6)),
            ("PCT_MED".into(), ColKind::Num(5, 0)),
        ],
        rows: Vec::new(),
    };
    let mut lines = Vec::new();
    for tree in all {
        for (k, m) in tree.models.iter().enumerate() {
            let nodes = &m.skeleton.nodes;
            let mut by: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (i, n) in nodes.iter().enumerate() {
                if n.parent != NONE {
                    by.entry(n.axis).or_default().push(i);
                }
            }
            for (axis, idx) in by {
                let abs =
                    |p: [f64; 3]| [p[0] + tree.min[0], p[1] + tree.min[1], p[2] + tree.min[2]];
                let first = idx[0];
                let mut line = vec![abs(nodes[nodes[first].parent as usize].p)];
                let (mut len, mut vol, mut measured) = (0.0, 0.0, 0.0);
                for &i in &idx {
                    line.push(abs(nodes[i].p));
                    let par = nodes[i].parent as usize;
                    let l = dist3(nodes[par].p, nodes[i].p);
                    let v = frustum(l, f64::from(m.radius[par].r), f64::from(m.radius[i].r));
                    len += l;
                    vol += v;
                    if matches!(
                        m.radius[i].source,
                        RadiusSource::Measured | RadiusSource::Smoothed
                    ) {
                        measured += v;
                    }
                }
                let d0 = 2.0 * f64::from(m.radius[nodes[first].parent as usize].r);
                let d1 = 2.0 * f64::from(m.radius[idx[idx.len() - 1]].r);
                t.rows.push(vec![
                    Val::Int(i64::from(m.id)),
                    Val::Int(k as i64 + 1),
                    Val::Int(i64::from(axis)),
                    Val::Int(i64::from(nodes[first].order)),
                    Val::Num(len),
                    Val::Num(d0 * 100.0),
                    Val::Num(d1 * 100.0),
                    Val::Num(vol),
                    Val::Num(if vol > 0.0 {
                        (100.0 * measured / vol).round()
                    } else {
                        0.0
                    }),
                ]);
                lines.push(line);
            }
        }
    }
    (lines, t)
}

/// Escribe en un archivo vecino y lo renombra al terminar: cancelar o fallar no deja uno a medias.
pub(crate) fn atomic_cloud(path: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    crate::paths::ensure_parent(path)?;
    let ext = path
        .extension()
        .map_or("las".to_string(), |e| e.to_string_lossy().into_owned());
    let tmp = path.with_extension(format!("parcial.{ext}"));
    let done = build(&tmp);
    match done {
        Ok(()) => std::fs::rename(&tmp, path).map_err(Error::from),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

const SURFACE_STEP: f64 = 0.02;

fn write_model_cloud(job: &VolumeJob, all: &[Measured], out: &Path) -> Result<u64> {
    let reader = Reader::open(&job.input)?;
    let opts = WriterOptions {
        extra: vec![
            ExtraAttr {
                name: "treeID".into(),
                description: "tree id".into(),
                kind: ExtraKind::U32,
            },
            ExtraAttr {
                name: "orden".into(),
                description: "branch order".into(),
                kind: ExtraKind::F32,
            },
            ExtraAttr {
                name: "radio".into(),
                description: "radius".into(),
                kind: ExtraKind::F32,
            },
        ],
        ..WriterOptions::default()
    };
    let h = reader.header.clone();
    let rec_len = usize::from(h.record_len);
    let mut count = 0u64;
    atomic_cloud(out, |tmp| {
        let mut w = Writer::create_with(tmp, &reader, &opts)?;
        let mut rec = vec![0u8; rec_len];
        for tree in all {
            crate::check_cancel()?;
            for m in &tree.models {
                for s in segments(m, tree.min) {
                    let l = dist3(s.a, s.b);
                    let axis = [
                        (s.b[0] - s.a[0]) / l.max(1e-9),
                        (s.b[1] - s.a[1]) / l.max(1e-9),
                        (s.b[2] - s.a[2]) / l.max(1e-9),
                    ];
                    // dos vectores perpendiculares al eje
                    let helper = if axis[2].abs() < 0.9 {
                        [0.0, 0.0, 1.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let u = cross(axis, helper);
                    let un = norm(u);
                    let u = [u[0] / un, u[1] / un, u[2] / un];
                    let v = cross(axis, u);
                    let steps = (l / SURFACE_STEP).ceil().max(1.0) as usize;
                    for k in 0..=steps {
                        let f = k as f64 / steps as f64;
                        let r = s.r0 + (s.r1 - s.r0) * f;
                        let c = [
                            s.a[0] + (s.b[0] - s.a[0]) * f,
                            s.a[1] + (s.b[1] - s.a[1]) * f,
                            s.a[2] + (s.b[2] - s.a[2]) * f,
                        ];
                        let around = (2.0 * std::f64::consts::PI * r / SURFACE_STEP)
                            .ceil()
                            .max(1.0) as usize;
                        for j in 0..around {
                            let a = 2.0 * std::f64::consts::PI * j as f64 / around as f64;
                            let q = [
                                c[0] + r * (a.cos() * u[0] + a.sin() * v[0]),
                                c[1] + r * (a.cos() * u[1] + a.sin() * v[1]),
                                c[2] + r * (a.cos() * u[2] + a.sin() * v[2]),
                            ];
                            rec.fill(0);
                            if !crate::las::set_xyz(&h, &mut rec, q[0], q[1], q[2]) {
                                continue;
                            }
                            crate::las::set_class(
                                h.format,
                                &mut rec,
                                if s.axis == 1 {
                                    crate::classes::STEM
                                } else {
                                    crate::classes::BRANCH
                                },
                            );
                            let mut extra = [0u8; 12];
                            extra[..4].copy_from_slice(&m.id.to_le_bytes());
                            extra[4..8].copy_from_slice(&(f32::from(s.order)).to_le_bytes());
                            extra[8..].copy_from_slice(&(r as f32).to_le_bytes());
                            w.write_with_extra(&rec, &extra)?;
                            count += 1;
                        }
                    }
                }
            }
        }
        w.finish()?;
        Ok(())
    })?;
    Ok(count)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-12)
}

/// Los tramos de un `treeID` con un índice para saber a cuál pertenece un punto.
struct TreeShape {
    min: [f64; 3],
    segs: Vec<Segment>,
    tree: KdTree,
    reach: f32,
    /// Para cada tramo, el índice de su nodo extremo en `tree`.
    owner: Vec<u32>,
}

fn shape_of(t: &Measured) -> TreeShape {
    let mut segs = Vec::new();
    for m in &t.models {
        segs.extend(segments(m, [0.0; 3]));
    }
    let mids: Vec<[f32; 3]> = segs
        .iter()
        .map(|s| {
            [
                ((s.a[0] + s.b[0]) / 2.0) as f32,
                ((s.a[1] + s.b[1]) / 2.0) as f32,
                ((s.a[2] + s.b[2]) / 2.0) as f32,
            ]
        })
        .collect();
    let reach = segs
        .iter()
        .map(|s| 0.5 * dist3(s.a, s.b) + s.r0.max(s.r1))
        .fold(0.0, f64::max) as f32
        + 0.03;
    let owner = (0..segs.len() as u32).collect();
    TreeShape {
        min: t.min,
        tree: KdTree::new(&mids),
        segs,
        reach,
        owner,
    }
}

impl TreeShape {
    /// 64 si el punto está sobre un tronco, 65 si sobre una rama, `None` si fuera del modelo.
    fn class_of(&self, p: [f64; 3]) -> Option<u8> {
        let q = [p[0] - self.min[0], p[1] - self.min[1], p[2] - self.min[2]];
        let mut hits = Vec::new();
        self.tree.within(
            [q[0] as f32, q[1] as f32, q[2] as f32],
            self.reach,
            &mut hits,
        );
        let mut best: Option<(f64, u32)> = None;
        for h in &hits {
            let s = &self.segs[self.owner[h.1 as usize] as usize];
            let ab = [s.b[0] - s.a[0], s.b[1] - s.a[1], s.b[2] - s.a[2]];
            let ap = [q[0] - s.a[0], q[1] - s.a[1], q[2] - s.a[2]];
            let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
            let f = if l2 > 1e-12 {
                ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let c = [s.a[0] + ab[0] * f, s.a[1] + ab[1] * f, s.a[2] + ab[2] * f];
            let r = s.r0 + (s.r1 - s.r0) * f;
            let off = dist3(q, c) - r;
            if off <= 0.02 && best.is_none_or(|b| off < b.0) {
                best = Some((off, h.1));
            }
        }
        best.map(|(_, k)| {
            if self.segs[self.owner[k as usize] as usize].axis == 1 {
                crate::classes::STEM
            } else {
                crate::classes::BRANCH
            }
        })
    }
}

fn write_stem_classes(job: &VolumeJob, all: &[Measured], out: &Path) -> Result<(u64, u64)> {
    let reader = Reader::open(&job.input)?;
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
    let field = reader.extra_field("treeID");
    let shapes: HashMap<u32, TreeShape> = all.iter().map(|t| (t.id, shape_of(t))).collect();
    let rec_len = usize::from(reader.header.record_len);
    let (mut stem, mut branch) = (0u64, 0u64);
    atomic_cloud(out, |tmp| {
        let mut w = Writer::create(tmp, &template)?;
        let mut rec_out: Vec<u8> = Vec::new();
        reader.scan_raw(|bytes| {
            crate::check_cancel()?;
            for rec in bytes.chunks_exact(rec_len) {
                let id = match (&field, job.single) {
                    (_, true) => 1,
                    (Some(f), false) => f.id(rec),
                    (None, false) => 0,
                };
                let class = reader.decode(rec).and_then(|p| {
                    if p.is_noise() {
                        return None;
                    }
                    shapes.get(&id)?.class_of([p.x, p.y, p.z])
                });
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
                if let Some(c) = class {
                    crate::las::set_class(template.header.format, &mut rec_out, c);
                    if c == crate::classes::STEM {
                        stem += 1;
                    } else {
                        branch += 1;
                    }
                }
                w.write(&rec_out)?;
            }
            Ok(())
        })?;
        w.finish()?;
        Ok(())
    })?;
    Ok((stem, branch))
}

pub fn run(job: &VolumeJob) -> Result<String> {
    let p = &job.params;
    if p.log_length <= 0.0 || p.top_diameter <= 0.0 || p.thick_diameter <= 0.0 {
        return Err(Error::Param(
            "la longitud de troza y los diámetros deben ser positivos".into(),
        ));
    }
    crate::paths::guard_output(&[&job.input], &job.output)?;
    let (origin, trees) = load_trees(job)?;
    let n_ids = trees.len();
    let all = measure_all(job, origin, trees)?;
    crate::check_cancel()?;
    let epsg = Reader::open(&job.input)?.header.epsg;
    crate::paths::ensure_parent(&job.output)?;
    let (pts, table) = tree_table(job, &all);
    let mut files: Vec<PathBuf> = Vec::new();
    if job.formats.vector {
        let shp = crate::paths::vector_path(&job.output);
        crate::paths::guard_output(&[&job.input], &shp)?;
        let prj = epsg.and_then(crate::vector::prj_for_epsg);
        let mut shp_table = table.clone();
        for (name, _) in &mut shp_table.columns {
            if name == "PCT_MEDIDO" {
                *name = "PCT_MED".into();
            }
        }
        crate::vector::write_points(&shp, &pts, true, &shp_table, prj.as_deref())?;
        files.push(shp);
    }
    if job.formats.csv {
        let csv = crate::paths::swap_ext(&job.output, "csv");
        std::fs::write(&csv, csv_text(&table))?;
        files.push(csv);
    }
    let logs = job.side("trozas", "csv");
    std::fs::write(&logs, csv_text(&logs_table(job, &all)))?;
    files.push(logs);
    if job.axes {
        let cyl = job.side("cilindros", "csv");
        std::fs::write(&cyl, csv_text(&cylinders_table(&all)))?;
        files.push(cyl);
        let (lines, t) = axes_layer(&all);
        let path = job.side("ejes", crate::paths::vector_ext());
        let prj = epsg.and_then(crate::vector::prj_for_epsg);
        crate::vector::write_polylines(&path, &lines, true, &t, prj.as_deref())?;
        files.push(path);
    }
    let mut extra = String::new();
    if job.model_cloud {
        let path = job.side("modelo", "laz");
        let n = write_model_cloud(job, &all, &path)?;
        extra.push_str(&format!(
            "\nNube del modelo ({n} puntos): {}",
            path.display()
        ));
        files.push(path);
    }
    if job.stem_classes {
        let path = job.side("troncos", &job.cloud_ext());
        let (s, b) = write_stem_classes(job, &all, &path)?;
        extra.push_str(&format!(
            "\nTroncos (clase {}): {s} puntos; ramas (clase {}): {b} puntos: {}",
            crate::classes::STEM,
            crate::classes::BRANCH,
            path.display()
        ));
        files.push(path);
    }
    let count = |f: Flag| {
        all.iter()
            .flat_map(|t| &t.models)
            .filter(|m| m.flags.contains(&f))
            .count()
    };
    let n_models: usize = all.iter().map(|t| t.models.len()).sum();
    let no_stem = all.iter().filter(|t| t.models.is_empty()).count();
    let fallback = if job.single {
        0
    } else {
        all.iter().filter(|t| t.wood_fallback).count()
    };
    let total: f64 = all
        .iter()
        .flat_map(|t| &t.models)
        .map(|m| m.volumes(p.thick_diameter).total)
        .sum();
    let mut text = format!(
        "{n_models} troncos de {n_ids} árboles, {total:.3} m³ en total: {} de borde, {} estimados, {} sin medida",
        count(Flag::Edge),
        count(Flag::Estimated),
        count(Flag::NoMeasure)
    );
    if no_stem > 0 {
        text.push_str(&format!(". {no_stem} árboles sin esqueleto que medir"));
    }
    if fallback > 0 {
        text.push_str(&format!(
            ". {fallback} árboles sin puntos de tronco ni de rama (clases 64 y 65): se usaron todos sus puntos"
        ));
    }
    text.push_str(&extra);
    for f in &files {
        text.push_str(&format!("\n{}", f.display()));
    }
    Ok(text)
}

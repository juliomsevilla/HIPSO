//! Métricas de cada árbol a partir de los puntos que ya llevan su número de árbol (`treeID`), el
//! que escriben `trees --cloud` y `trees3d`: altura, base de la copa, longitud y proporción de
//! copa, superficie y radio de la copa, y el volumen de la copa como envolvente convexa y como forma
//! alfa tridimensional (véase [`crate::alpha3d`]).
//!
//! La base de la copa es una definición sencilla y propia: al bajar desde la cima, la copa acaba
//! donde el salto vertical entre dos puntos consecutivos del árbol supera `gap`; los puntos por
//! debajo de `crown_min` (el tronco bajo, el suelo) no cuentan. Con nubes dispersas, un `gap` mayor
//! evita cortar la copa en un hueco entre ramas. La copa son los puntos desde esa base hasta la
//! cima.
//!
//! El DAP (diámetro a 1,3 m) sale de los puntos del árbol entre 1,2 y 1,4 m de altura: un círculo
//! ajustado por mínimos cuadrados (ajuste algebraico), repetido sin los puntos que se alejan de él
//! (follaje y ramas ajenas). Solo se da si hay puntos suficientes repartidos por buena parte de la
//! circunferencia; en nubes aéreas, donde el tronco no se ve, queda vacío.
//!
//! Los puntos de todos los árboles se guardan en memoria mientras se leen (24 bytes por punto de
//! árbol): para una zona grande, divídela en hojas.

use std::collections::HashMap;
use std::path::PathBuf;

use rayon::prelude::*;

use crate::alpha3d;
use crate::filter::Filter;
use crate::forest::{convex_hull, polygon_area};
use crate::grid::Grid;
use crate::las::Reader;
use crate::{Error, Result, paths};

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Salto vertical (m) que cierra la copa por abajo.
    pub gap: f64,
    /// Los puntos por debajo de esta altura (m) no cuentan para la copa.
    pub crown_min: f64,
    /// Radio alfa (m) de la forma alfa.
    pub alpha: f64,
    /// Los árboles con menos puntos no se miden.
    pub min_points: usize,
    /// Puntos de copa como mucho que se triangulan por árbol.
    pub max_triangulated: usize,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            gap: 2.0,
            crown_min: 1.3,
            alpha: 2.0,
            min_points: 20,
            max_triangulated: 2500,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeMetrics {
    pub id: u32,
    /// Posición y elevación de la cima.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Altura de la cima sobre el suelo.
    pub height: f64,
    pub points: usize,
    pub crown_points: usize,
    /// Altura de la base de la copa.
    pub cbh: f64,
    pub crown_length: f64,
    /// Longitud de la copa / altura.
    pub crown_ratio: f64,
    /// Superficie (m²) de la envolvente convexa de la copa en planta.
    pub crown_area: f64,
    /// Radio (m) del círculo de esa superficie.
    pub crown_radius: f64,
    pub volume_hull: f64,
    pub volume_alpha: f64,
    pub area_alpha: f64,
    /// Diámetro a 1,3 m (m); NaN si el tronco no se ve a esa altura.
    pub dbh: f64,
}

/// Altura (m) del diámetro normal y semiancho de la franja de puntos que se usa.
const DBH_HEIGHT: f64 = 1.3;
const DBH_BAND: f64 = 0.1;

/// Ajusta un círculo a los puntos `[x, y]` por mínimos cuadrados algebraicos: devuelve centro y
/// radio.
fn fit_circle(p: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    let n = p.len() as f64;
    let (mx, my) = (
        p.iter().map(|q| q[0]).sum::<f64>() / n,
        p.iter().map(|q| q[1]).sum::<f64>() / n,
    );
    let (mut suu, mut suv, mut svv, mut suuu, mut svvv, mut suvv, mut svuu) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let (u, v) = (q[0] - mx, q[1] - my);
        suu += u * u;
        suv += u * v;
        svv += v * v;
        suuu += u * u * u;
        svvv += v * v * v;
        suvv += u * v * v;
        svuu += v * u * u;
    }
    let det = suu * svv - suv * suv;
    if det.abs() < 1e-12 {
        return None;
    }
    let (b1, b2) = (0.5 * (suuu + suvv), 0.5 * (svvv + svuu));
    let (uc, vc) = ((b1 * svv - b2 * suv) / det, (b2 * suu - b1 * suv) / det);
    let r2 = uc * uc + vc * vc + (suu + svv) / n;
    (r2 > 0.0).then(|| ([uc + mx, vc + my], r2.sqrt()))
}

/// El diámetro a 1,3 m de un árbol (puntos `[x, y, z, altura]`), o NaN.
fn dbh(pts: &[[f64; 4]]) -> f64 {
    let mut band: Vec<[f64; 2]> = pts
        .iter()
        .filter(|q| (q[3] - DBH_HEIGHT).abs() <= DBH_BAND)
        .map(|q| [q[0], q[1]])
        .collect();
    let mut fit = None;
    for _ in 0..3 {
        if band.len() < 12 {
            return f64::NAN;
        }
        let Some((c, r)) = fit_circle(&band) else {
            return f64::NAN;
        };
        let d: Vec<f64> = band.iter().map(|q| (q[0] - c[0]).hypot(q[1] - c[1]) - r).collect();
        let rms = (d.iter().map(|e| e * e).sum::<f64>() / d.len() as f64).sqrt();
        fit = Some((c, r, rms));
        // fuera los puntos a más de tres veces el residuo (o 1 cm) del círculo
        let lim = (3.0 * rms).max(0.01);
        let keep: Vec<[f64; 2]> = band
            .iter()
            .zip(&d)
            .filter(|(_, e)| e.abs() <= lim)
            .map(|(q, _)| *q)
            .collect();
        if keep.len() == band.len() {
            break;
        }
        band = keep;
    }
    let Some((c, r, rms)) = fit else {
        return f64::NAN;
    };
    if band.len() < 12 || !(0.02..=0.6).contains(&r) || rms > 0.2 * r {
        return f64::NAN;
    }
    // los puntos han de rodear el tronco: ningún hueco de más de 200° entre ellos
    let mut ang: Vec<f64> = band.iter().map(|q| (q[1] - c[1]).atan2(q[0] - c[0])).collect();
    ang.sort_by(f64::total_cmp);
    let mut gap = ang[0] + std::f64::consts::TAU - ang[ang.len() - 1];
    for w in ang.windows(2) {
        gap = gap.max(w[1] - w[0]);
    }
    if gap > 200f64.to_radians() {
        return f64::NAN;
    }
    2.0 * r
}

/// Mide un árbol: cada punto es `[x, y, z, altura sobre el suelo]`.
pub fn measure(id: u32, pts: &[[f64; 4]], p: &Params) -> Option<TreeMetrics> {
    let top = pts
        .iter()
        .max_by(|a, b| a[3].total_cmp(&b[3]).then(b[0].total_cmp(&a[0])))?;
    let height = top[3];
    if !(height > 0.0) {
        return None;
    }
    // alturas de la cima hacia abajo; los puntos bajos no cuentan
    let mut hs: Vec<f64> = pts
        .iter()
        .map(|q| q[3])
        .filter(|h| *h >= p.crown_min)
        .collect();
    hs.sort_by(|a, b| b.total_cmp(a));
    let mut cbh = hs.last().copied().unwrap_or(height);
    for w in hs.windows(2) {
        if w[0] - w[1] > p.gap {
            cbh = w[0];
            break;
        }
    }
    let crown: Vec<&[f64; 4]> = pts.iter().filter(|q| q[3] >= cbh).collect();
    let flat: Vec<[f64; 2]> = crown
        .iter()
        .map(|q| [q[0] - top[0], q[1] - top[1]])
        .collect();
    let area = polygon_area(&convex_hull(flat));
    let rel: Vec<[f64; 3]> = crown
        .iter()
        .map(|q| [q[0] - top[0], q[1] - top[1], q[3]])
        .collect();
    let s = alpha3d::shape(&rel, p.alpha, p.max_triangulated);
    Some(TreeMetrics {
        id,
        x: top[0],
        y: top[1],
        z: top[2],
        height,
        points: pts.len(),
        crown_points: crown.len(),
        cbh,
        crown_length: height - cbh,
        crown_ratio: (height - cbh) / height,
        crown_area: area,
        crown_radius: (area / std::f64::consts::PI).sqrt(),
        volume_hull: s.hull_volume,
        volume_alpha: s.alpha_volume,
        area_alpha: s.alpha_area,
        dbh: dbh(pts),
    })
}

pub struct TreeMetricsJob {
    /// Nube con el atributo `treeID`.
    pub input: PathBuf,
    /// MDT para las alturas; sin él se busca el más reciente hecho con la nube y, si no hay, se
    /// exige `normalized`.
    pub dtm: Option<PathBuf>,
    /// La nube ya tiene alturas sobre el suelo.
    pub normalized: bool,
    pub params: Params,
    pub filter: Filter,
    pub output: PathBuf,
    pub shp: bool,
    /// El atributo adicional que lleva el número de individuo (`treeID` por defecto).
    pub dim: String,
}

impl TreeMetricsJob {
    pub fn new(input: PathBuf, output: PathBuf) -> Self {
        Self {
            input,
            dtm: None,
            normalized: false,
            params: Params::default(),
            filter: Filter {
                skip_noise: true,
                ..Filter::default()
            },
            output,
            shp: true,
            dim: "treeID".to_string(),
        }
    }
}

/// Un árbol de la tabla que escribe «Métricas por árbol», lo que hace falta para resumir los
/// árboles de una unidad (celda o muestra).
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub cbh: f64,
    pub crown_ratio: f64,
    pub crown_area: f64,
    pub crown_volume: f64,
    /// `NaN` cuando el árbol no tiene DAP (las nubes aéreas no ven el tronco).
    pub dbh: f64,
}

/// Lee la tabla de árboles (`<salida>.csv` de «Métricas por árbol»).
pub fn read_trees(path: &std::path::Path) -> Result<Vec<TreeRow>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::Param(format!("no se lee la tabla de árboles {}: {e}", path.display())))?;
    let mut lines = crate::text::lines(&text);
    let head: Vec<&str> = lines.next().unwrap_or("").split(',').map(str::trim).collect();
    let at = |n: &str| head.iter().position(|h| h.eq_ignore_ascii_case(n));
    let (Some(x), Some(y), Some(h)) = (at("X"), at("Y"), at("H")) else {
        return Err(Error::Param(format!(
            "{} no es la tabla de árboles de «Métricas por árbol» (le faltan X, Y y H)",
            path.display()
        )));
    };
    let (cbh, ratio, area, vol, dbh) = (at("CBH"), at("Prop_copa"), at("Area_copa"), at("Vol_alfa"), at("DAP"));
    let mut out = Vec::new();
    for l in lines.filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = l.split(',').collect();
        let g = |i: Option<usize>| i.and_then(|i| f.get(i)).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(f64::NAN);
        let (px, py, ph) = (g(Some(x)), g(Some(y)), g(Some(h)));
        if px.is_finite() && py.is_finite() && ph.is_finite() {
            out.push(TreeRow {
                x: px,
                y: py,
                height: ph,
                cbh: g(cbh),
                crown_ratio: g(ratio),
                crown_area: g(area),
                crown_volume: g(vol),
                dbh: g(dbh),
            });
        }
    }
    Ok(out)
}

/// Las columnas de métricas de árboles de una celda o muestra (el grupo «Árboles»).
pub const GROUP_COLUMNS: [&str; 10] = [
    "Arboles por ha",
    "Arboles altura media",
    "Arboles altura dominante",
    "Arboles altura maxima",
    "Arboles base copa media",
    "Arboles proporcion copa media",
    "Arboles area copa media",
    "Arboles cobertura copa",
    "Arboles volumen copa ha",
    "Arboles DAP medio",
];

pub fn group_columns() -> Vec<String> {
    GROUP_COLUMNS.iter().map(|c| (*c).to_string()).collect()
}

/// Resume los árboles cuya cima cae en una unidad de `area` m². Son densidades y medias, no
/// recuentos, para que un modelo ajustado con muestras de un tamaño sirva con celdas de otro. La
/// altura dominante es la media de los `100` árboles más altos por hectárea (al menos uno); la
/// cobertura de copa suma las áreas de copa sin descontar el solape, con tope de 1. Una unidad sin
/// árboles vale 0 en todo (sin árboles no hay altura, copa ni diámetro que medir, y un modelo
/// necesita un número); lo que sí falta es el DAP de una unidad con árboles medidos desde el aire.
pub fn group_row(trees: &[&TreeRow], area: f64) -> Vec<String> {
    let na = "-9999.0000".to_string();
    let f = |v: f64| if v.is_finite() { format!("{v:.4}") } else { na.clone() };
    let ha = area / 10_000.0;
    if !(ha > 0.0) {
        return vec![na; GROUP_COLUMNS.len()];
    }
    let n = trees.len() as f64;
    if trees.is_empty() {
        return vec!["0.0000".to_string(); GROUP_COLUMNS.len()];
    }
    let mean = |g: &dyn Fn(&TreeRow) -> f64| -> f64 {
        let v: Vec<f64> = trees.iter().map(|t| g(t)).filter(|v| v.is_finite()).collect();
        if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
    };
    let mut heights: Vec<f64> = trees.iter().map(|t| t.height).collect();
    heights.sort_by(|a, b| b.total_cmp(a));
    let dom_n = ((100.0 * ha).round() as usize).clamp(1, heights.len());
    let dominant = heights[..dom_n].iter().sum::<f64>() / dom_n as f64;
    let cover = (trees.iter().map(|t| t.crown_area).filter(|a| a.is_finite()).sum::<f64>() / area).min(1.0);
    let volume = trees.iter().map(|t| t.crown_volume).filter(|v| v.is_finite()).sum::<f64>() / ha;
    vec![
        f(n / ha),
        f(mean(&|t| t.height)),
        f(dominant),
        f(heights[0]),
        f(mean(&|t| t.cbh)),
        f(mean(&|t| t.crown_ratio)),
        f(mean(&|t| t.crown_area)),
        f(cover),
        f(volume),
        f(mean(&|t| t.dbh)),
    ]
}

pub fn measure_cloud(job: &TreeMetricsJob) -> Result<Vec<TreeMetrics>> {
    let p = &job.params;
    if !(p.gap > 0.0) || !(p.alpha > 0.0) || !(p.crown_min >= 0.0) {
        return Err(Error::Param(
            "el salto, el radio alfa y la altura mínima de copa deben ser positivos".into(),
        ));
    }
    let r = Reader::open(&job.input)?;
    let field = r.extra_field(&job.dim).ok_or_else(|| {
        Error::Param(format!(
            "la nube no tiene el atributo {}: segméntala antes con `trees --cloud`, `trees3d` o `stem-volume --tree-ids`, o indica con --dim el atributo que numera los individuos",
            job.dim
        ))
    })?;
    let dtm = if job.normalized {
        None
    } else {
        let path = job.dtm.clone().or_else(|| paths::find_dtm(&job.input)).ok_or_else(|| {
            Error::Param("no hay MDT: indica --dtm, haz antes `dtm` o, si las alturas ya son sobre el suelo, --normalized".into())
        })?;
        Some(Grid::read(&path)?)
    };
    let rec_len = usize::from(r.header.record_len);
    let mut by_tree: HashMap<u32, Vec<[f64; 4]>> = HashMap::new();
    r.scan_raw(|bytes| {
        for rec in bytes.chunks_exact(rec_len) {
            let id = field.id(rec);
            if id == 0 {
                continue;
            }
            let Some(q) = r.decode(rec) else { continue };
            if !job.filter.keeps(&q) {
                continue;
            }
            let h = match &dtm {
                Some(d) => match d.sample(q.x, q.y) {
                    Some(g) => q.z - f64::from(g),
                    None => continue,
                },
                None => q.z,
            };
            if h.is_finite() && h >= 0.0 && job.filter.z_ok(h) {
                by_tree.entry(id).or_default().push([q.x, q.y, q.z, h]);
            }
        }
        Ok(())
    })?;
    let mut ids: Vec<u32> = by_tree.keys().copied().collect();
    ids.sort_unstable();
    let out: Vec<TreeMetrics> = ids
        .par_iter()
        .filter_map(|id| {
            let pts = by_tree.get(id)?;
            if pts.len() < p.min_points {
                None
            } else {
                measure(*id, pts, p)
            }
        })
        .collect();
    Ok(out)
}

/// Mide los árboles y escribe la tabla y la capa de cimas; devuelve el resumen.
pub fn run(job: &TreeMetricsJob) -> Result<String> {
    let epsg = Reader::open(&job.input)?.header.epsg;
    let trees = measure_cloud(job)?;
    paths::ensure_parent(&job.output)?;
    let csv = paths::swap_ext(&job.output, "csv");
    let mut text = String::from(
        "treeID,X,Y,Z,H,Puntos,Puntos_copa,CBH,Long_copa,Prop_copa,Area_copa,Radio_copa,Vol_convexo,Vol_alfa,Sup_alfa,DAP\n",
    );
    for t in &trees {
        text.push_str(&format!(
            "{},{:.3},{:.3},{:.3},{:.3},{},{},{:.3},{:.3},{:.4},{:.3},{:.3},{:.3},{:.3},{:.3},{}\n",
            t.id,
            t.x,
            t.y,
            t.z,
            t.height,
            t.points,
            t.crown_points,
            t.cbh,
            t.crown_length,
            t.crown_ratio,
            t.crown_area,
            t.crown_radius,
            t.volume_hull,
            t.volume_alpha,
            t.area_alpha,
            if t.dbh.is_finite() { format!("{:.3}", t.dbh) } else { String::new() }
        ));
    }
    std::fs::write(&csv, text)?;
    let heights = if job.normalized {
        crate::metricrecipe::Heights::Normalized
    } else {
        crate::metricrecipe::Heights::Dtm
    };
    crate::metricrecipe::store_beside(
        &csv,
        &crate::metricrecipe::MetricRecipe::new("árbol", f64::NAN, &job.filter, heights, f64::NAN),
    )?;
    let n = trees.len().max(1) as f64;
    let mut lines = vec![format!(
        "{} árboles medidos (al menos {} puntos): altura media {:.2} m, base de copa media {:.2} m, proporción de copa media {:.2}, volumen de copa medio {:.1} m³ (alfa {} m) y {:.1} m³ (envolvente convexa)",
        trees.len(),
        job.params.min_points,
        trees.iter().map(|t| t.height).sum::<f64>() / n,
        trees.iter().map(|t| t.cbh).sum::<f64>() / n,
        trees.iter().map(|t| t.crown_ratio).sum::<f64>() / n,
        trees.iter().map(|t| t.volume_alpha).sum::<f64>() / n,
        job.params.alpha,
        trees.iter().map(|t| t.volume_hull).sum::<f64>() / n,
    )];
    lines.push(format!("  tabla: {}", csv.display()));
    if job.shp {
        use crate::view::{Feature, GeomKind, VectorData};
        let names = [
            "treeid",
            "z",
            "h",
            "puntos",
            "cbh",
            "long_copa",
            "prop_copa",
            "area_copa",
            "radio",
            "vol_conv",
            "vol_alfa",
            "sup_alfa",
            "dap",
        ];
        let mut d = VectorData {
            points: true,
            fields: names.map(String::from).to_vec(),
            bounds: [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            ..Default::default()
        };
        for t in &trees {
            d.bounds = [
                d.bounds[0].min(t.x),
                d.bounds[1].min(t.y),
                d.bounds[2].max(t.x),
                d.bounds[3].max(t.y),
            ];
            let v = [
                f64::from(t.id),
                t.z,
                t.height,
                t.points as f64,
                t.cbh,
                t.crown_length,
                t.crown_ratio,
                t.crown_area,
                t.crown_radius,
                t.volume_hull,
                t.volume_alpha,
                t.area_alpha,
                if t.dbh.is_finite() { t.dbh } else { 0.0 },
            ];
            d.text.push(v.iter().map(|x| format!("{x:.3}")).collect());
            d.num.push(v.to_vec());
            d.features.push(Feature {
                parts: vec![vec![[t.x, t.y]]],
            });
        }
        let p = paths::vector_path(&job.output);
        let prj = epsg.and_then(crate::vector::prj_for_epsg);
        crate::vector::write_layer(&p, &d, GeomKind::Point, prj.as_deref())?;
        lines.push(format!("  árboles (puntos): {}", p.display()));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_unit_with_trees_gets_densities_and_means_and_an_empty_one_gets_zeros() {
        let t = |x: f64, h: f64| TreeRow { x, y: 0.0, height: h, cbh: 2.0, crown_ratio: 0.5, crown_area: 10.0, crown_volume: 50.0, dbh: f64::NAN };
        let (a, b, c) = (t(0.0, 20.0), t(1.0, 10.0), t(2.0, 15.0));
        // 500 m² = 0,05 ha: 3 árboles son 60 por ha y la altura dominante son los 5 más altos (los 3)
        let r = group_row(&[&a, &b, &c], 500.0);
        assert_eq!(r.len(), GROUP_COLUMNS.len());
        assert_eq!((r[0].as_str(), r[1].as_str(), r[3].as_str()), ("60.0000", "15.0000", "20.0000"));
        assert_eq!(r[7], "0.0600");
        assert_eq!(r[8], "3000.0000");
        // sin DAP, sin dato; un tamaño de unidad distinto da la misma altura media
        assert_eq!(r[9], "-9999.0000");
        assert_eq!(group_row(&[&a, &b, &c], 5000.0)[1], "15.0000");
        let e = group_row(&[], 500.0);
        assert!(e.iter().all(|v| v == "0.0000"), "{e:?}");
    }

    use super::*;

    /// Un tronco de `trunk` m con puntos cada 0,5 m y, encima, una copa esférica de radio `r`.
    fn tree(trunk: f64, r: f64) -> Vec<[f64; 4]> {
        let mut v = Vec::new();
        let mut h = 0.5;
        while h < trunk {
            v.push([0.0, 0.0, 100.0 + h, h]);
            h += 0.5;
        }
        let golden = std::f64::consts::PI * (3.0 - 5.0f64.sqrt());
        let n = 400;
        for i in 0..n {
            let y = 1.0 - 2.0 * (f64::from(i) + 0.5) / f64::from(n);
            let rr = (1.0 - y * y).sqrt();
            let t = golden * f64::from(i);
            let (x, yy, z) = (r * rr * t.cos(), r * rr * t.sin(), trunk + r + r * y);
            v.push([x, yy, 100.0 + z, z]);
        }
        v
    }

    #[test]
    fn a_sphere_crown_has_its_volume_and_base() -> Result<()> {
        let pts = tree(6.0, 3.0);
        let m = measure(
            7,
            &pts,
            &Params {
                alpha: 100.0,
                ..Params::default()
            },
        );
        let m = m.ok_or_else(|| Error::Param("sin árbol".into()))?;
        assert_eq!(m.id, 7);
        assert!((m.height - 12.0).abs() < 0.1, "{}", m.height);
        // el tronco acaba en 5,5 y la copa empieza en 6: el salto de 0,5 no la corta, el de la
        // base de la esfera (6 frente a 5,5) tampoco; con el umbral por defecto la copa son todos
        assert!(m.cbh <= 6.0, "{}", m.cbh);
        let exact = 4.0 / 3.0 * std::f64::consts::PI * 27.0;
        assert!(
            m.volume_hull > 0.9 * exact * 0.9 && m.volume_hull < exact * 1.25,
            "{} {}",
            m.volume_hull,
            exact
        );
        assert!((m.crown_radius - 3.0).abs() < 0.4, "{}", m.crown_radius);
        Ok(())
    }

    #[test]
    fn a_vertical_gap_closes_the_crown() -> Result<()> {
        // tronco hasta 4 m, nada entre 4 y 8, copa de 8 a 14
        let mut pts: Vec<[f64; 4]> = (1..8)
            .map(|k| [0.0, 0.0, 100.0 + f64::from(k) * 0.5, f64::from(k) * 0.5])
            .collect();
        for k in 0..60 {
            let h = 8.0 + f64::from(k) * 0.1;
            let a = f64::from(k);
            pts.push([2.0 * a.cos(), 2.0 * a.sin(), 100.0 + h, h]);
        }
        let m = measure(1, &pts, &Params::default());
        let m = m.ok_or_else(|| Error::Param("sin árbol".into()))?;
        assert!((m.cbh - 8.0).abs() < 1e-9, "{}", m.cbh);
        assert!((m.crown_ratio - (m.height - 8.0) / m.height).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn no_height_no_tree() {
        assert!(measure(1, &[[0.0, 0.0, 5.0, 0.0]], &Params::default()).is_none());
    }

    /// Un tronco cilíndrico de radio `r` visto en anillos cada 10 cm, más follaje suelto cerca.
    fn trunk(r: f64) -> Vec<[f64; 4]> {
        let mut v = Vec::new();
        let mut h = 0.5;
        while h < 8.0 {
            for k in 0..60 {
                let a = f64::from(k) * std::f64::consts::TAU / 60.0;
                v.push([r * a.cos() + 3.0, r * a.sin() - 2.0, 100.0 + h, h]);
            }
            h += 0.02;
        }
        v
    }

    #[test]
    fn the_dbh_is_the_diameter_of_the_circle_at_one_point_three_metres() {
        let mut pts = trunk(0.17);
        // ramitas y follaje a 1,3 m que no son el tronco
        for k in 0..6 {
            let a = f64::from(k);
            pts.push([3.0 + 0.9 * a.cos(), -2.0 + 0.9 * a.sin(), 101.3, 1.3]);
        }
        let d = dbh(&pts);
        assert!((d - 0.34).abs() < 0.01, "{d}");
    }

    #[test]
    fn without_trunk_points_at_breast_height_there_is_no_dbh() {
        // solo copa: nada entre 1,2 y 1,4 m
        let pts: Vec<[f64; 4]> = (0..80)
            .map(|k| {
                let a = f64::from(k);
                [2.0 * a.cos(), 2.0 * a.sin(), 110.0, 10.0]
            })
            .collect();
        assert!(dbh(&pts).is_nan());
        // un arco de menos de 200° de tronco tampoco vale
        let arc: Vec<[f64; 4]> = (0..40)
            .map(|k| {
                let a = f64::from(k) * 0.05;
                [0.2 * a.cos(), 0.2 * a.sin(), 101.3, 1.3]
            })
            .collect();
        assert!(dbh(&arc).is_nan());
    }
}

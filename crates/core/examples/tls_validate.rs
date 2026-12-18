//! Banco de validación de la medición de árboles con escáner terrestre.
//!
//! Compara HIPSO con las medidas de apeo de dos conjuntos públicos y con los resultados de otros
//! dos programas, que se leen de las tablas ya calculadas para no depender de R. Los árboles sin
//! medida cuentan como fallo en una columna propia: nunca se descartan en silencio.
//!
//! Uso: `cargo run --release --example tls_validate -- --data <carpeta> --set demol|gonzalez|cepas|todos
//! [--csv salida.csv] [--reuse]`. Con `--reuse` se toman las columnas de HIPSO de la línea base en
//! vez de ejecutar el motor.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use hipso_core::ml::metrics::regression;
use hipso_core::tls::volume;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const NAN: f64 = f64::NAN;

/// Las marcas se hicieron a ojo sobre cortes de 4 cm: en un tronco de 6 cm, medio diámetro (3 cm)
/// es menos que el error de la marca.
const MIN_TOLERANCE: f64 = 0.10;

fn split_csv(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

struct Table {
    cols: HashMap<String, usize>,
    rows: Vec<Vec<String>>,
}

impl Table {
    fn read(path: &Path) -> Res<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }
    fn parse(text: &str) -> Res<Self> {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let head = split_csv(lines.next().ok_or("tabla vacía")?);
        let cols = head.into_iter().enumerate().map(|(i, c)| (c, i)).collect();
        Ok(Self {
            cols,
            rows: lines.map(split_csv).collect(),
        })
    }
    fn text(&self, row: usize, col: &str) -> Res<&str> {
        let i = *self
            .cols
            .get(col)
            .ok_or_else(|| format!("falta la columna {col}"))?;
        Ok(self.rows[row].get(i).map_or("", String::as_str))
    }
    fn num(&self, row: usize, col: &str) -> Res<f64> {
        let t = self.text(row, col)?.trim();
        Ok(t.parse().unwrap_or(NAN))
    }
}

/// Un árbol con su referencia y lo que mide cada programa; `NAN` donde no hay medida.
#[derive(Clone, Debug)]
struct Row {
    id: String,
    reference: [f64; 3],
    /// Diámetro (cm), volumen del tronco y volumen total (m³) de cada programa.
    hipso: [f64; 3],
    treeqsm: [f64; 3],
    arbor: [f64; 3],
}

/// `PSYLA-01` es `PSYLA1.laz`: se quita el cero de relleno del número.
fn demol_cloud_name(name: &str) -> String {
    match name.split_once('-') {
        Some((site, n)) => match n.parse::<u32>() {
            Ok(k) => format!("{site}{k}"),
            Err(_) => format!("{site}{n}"),
        },
        None => name.to_string(),
    }
}

/// Referencia de Demol: diámetro en cm y volúmenes en litros, que se pasan a m³.
fn demol_reference(t: &Table) -> Res<HashMap<String, [f64; 3]>> {
    let mut out = HashMap::new();
    for r in 0..t.rows.len() {
        let id = demol_cloud_name(t.text(r, "tree_name")?);
        let total = t.num(r, "Volume_total_tree_harvested")? / 1000.0;
        let stem = t.num(r, "Volume_stem_harvested")? / 1000.0;
        out.insert(id, [t.num(r, "DBH")?, stem, total]);
    }
    Ok(out)
}

fn rows_from_programs(t: &Table, demol: Option<&HashMap<String, [f64; 3]>>) -> Res<Vec<Row>> {
    let mut rows = Vec::new();
    for r in 0..t.rows.len() {
        let id = t.text(r, "id")?.to_string();
        let reference = match demol {
            Some(m) => match m.get(&id) {
                Some(v) => *v,
                None => continue,
            },
            None => [t.num(r, "dbh")?, t.num(r, "vtr")?, t.num(r, "vtot")?],
        };
        if reference[0].is_nan() && reference[1].is_nan() && reference[2].is_nan() {
            continue;
        }
        // la línea base escribe 0 cuando HIPSO no midió nada: es una medida ausente, no un volumen nulo
        let hv = Some(t.num(r, "hv")?).filter(|v| *v > 0.0).unwrap_or(NAN);
        let qsm = [t.num(r, "qd")?, t.num(r, "qs")?, t.num(r, "qt")?];
        let arbor = [t.num(r, "ad")? * 100.0, t.num(r, "as")?, t.num(r, "av")?];
        rows.push(Row {
            id,
            reference,
            hipso: [t.num(r, "hd")?, hv, hv],
            treeqsm: qsm,
            arbor,
        });
    }
    Ok(rows)
}

/// Motor nuevo: diámetro del tronco mayor y volúmenes de todos los troncos de la nube, con la parte
/// que les toca de la base común.
fn run_new(rows: &mut [Row], clouds: &Path) -> Res<()> {
    let params = volume::VolumeParams::default();
    use rayon::prelude::*;
    Ok(rows.par_iter_mut().try_for_each(|row| -> hipso_core::Result<()> {
        let path = clouds.join(format!("{}.laz", row.id));
        row.hipso = [NAN; 3];
        if !path.exists() {
            return Ok(());
        }
        let t0 = std::time::Instant::now();
        let (pts, _) = if std::env::var_os("TLS_CLASSIFY").is_some() {
            use hipso_core::tls::classify::{TlsClassifyJob, run};
            let tmp = std::env::temp_dir().join(format!("tlsval_{}_{}.laz", std::process::id(), row.id));
            let _ = std::fs::remove_file(&tmp);
            run(&TlsClassifyJob { input: path.clone(), output: tmp.clone(), voxel: 0.02, ground_only: false, keep_ground: false, tile_points: hipso_core::tls::classify::TILE_POINTS })?;
            let r = volume::read_points(&tmp, &[65]);
            let _ = std::fs::remove_file(&tmp);
            r?
        } else {
            volume::read_points(&path, &[])?
        };
        let models = volume::measure(1, &pts, &params);
        let vols: Vec<_> = models.iter().map(|m| m.volumes(params.thick_diameter)).collect();
        let shared = |m: &hipso_core::tls::model::TreeModel| m.stool.as_ref().map_or(0.0, |s| s.shared_volume);
        let total: f64 = models.iter().zip(&vols).map(|(m, v)| v.total + shared(m)).sum();
        let stem: f64 = models.iter().zip(&vols).map(|(m, v)| v.stem + shared(m)).sum();
        let big = models.iter().zip(&vols).max_by(|a, b| a.1.total.total_cmp(&b.1.total));
        if let Some((m, v)) = big {
            let d = m.dbh().map_or(NAN, |d| d.0 * 100.0);
            if total > 0.0 {
                row.hipso = [d, stem, total];
            }
            eprintln!(
                "{}: DAP {d:.1} tronco {stem:.3} ramas {:.3} medido {:.0} % avisos {:?} nodos {} {:.1} s",
                row.id,
                v.branches,
                100.0 * v.measured_share,
                m.flags,
                m.skeleton.nodes.len(),
                t0.elapsed().as_secs_f64()
            );
        }
        Ok(())
    })?)
}

#[derive(Clone, Debug, PartialEq)]
struct Score {
    n: u64,
    missing: u64,
    bias: f64,
    rmse: f64,
    rmse_pct: f64,
    r2: f64,
    median_abs: f64,
}

fn score(truth: &[f64], pred: &[f64]) -> Score {
    let t32: Vec<f32> = truth.iter().map(|&v| v as f32).collect();
    let p32: Vec<f32> = pred.iter().map(|&v| v as f32).collect();
    let m = regression(&t32, &p32);
    let missing = truth
        .iter()
        .zip(pred)
        .filter(|(t, p)| !t.is_nan() && p.is_nan())
        .count() as u64;
    let mut abs: Vec<f64> = truth
        .iter()
        .zip(pred)
        .filter(|(t, p)| !t.is_nan() && !p.is_nan())
        .map(|(t, p)| (t - p).abs())
        .collect();
    abs.sort_by(f64::total_cmp);
    let median_abs = match abs.len() {
        0 => NAN,
        n if n % 2 == 1 => abs[n / 2],
        n => (abs[n / 2 - 1] + abs[n / 2]) / 2.0,
    };
    Score {
        n: m.n,
        missing,
        bias: m.bias,
        rmse: m.rmse,
        rmse_pct: 100.0 * m.rrmse,
        r2: m.r2,
        median_abs,
    }
}

fn report(title: &str, rows: &[Row]) -> String {
    let mut s = format!("\n== {title}: {} árboles con referencia\n", rows.len());
    let quantities = [
        ("diámetro normal (cm)", 0),
        ("volumen del tronco (m³)", 1),
        ("volumen total (m³)", 2),
    ];
    let _ = writeln!(
        s,
        "{:<26}{:<10}{:>5}{:>7}{:>10}{:>10}{:>8}{:>8}{:>10}",
        "magnitud", "programa", "n", "sin", "sesgo", "RMSE", "RMSE%", "R²", "medianaAE"
    );
    for (name, q) in quantities {
        let truth: Vec<f64> = rows.iter().map(|r| r.reference[q]).collect();
        for (prog, get) in [
            ("HIPSO", (|r: &Row| r.hipso) as fn(&Row) -> [f64; 3]),
            ("TreeQSM", |r| r.treeqsm),
            ("ARBOR", |r| r.arbor),
        ] {
            let pred: Vec<f64> = rows.iter().map(|r| get(r)[q]).collect();
            let c = score(&truth, &pred);
            let _ = writeln!(
                s,
                "{name:<26}{prog:<10}{:>5}{:>7}{:>10.3}{:>10.3}{:>8.1}{:>8.3}{:>10.3}",
                c.n, c.missing, c.bias, c.rmse, c.rmse_pct, c.r2, c.median_abs
            );
        }
    }
    s
}

fn per_tree_csv(rows: &[Row]) -> String {
    let mut s = String::from(
        "id,ref_dbh,ref_tronco,ref_total,hipso_dbh,hipso_tronco,hipso_total,treeqsm_dbh,treeqsm_tronco,treeqsm_total,arbor_dbh,arbor_tronco,arbor_total\n",
    );
    for r in rows {
        let _ = writeln!(
            s,
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            r.id,
            r.reference[0],
            r.reference[1],
            r.reference[2],
            r.hipso[0],
            r.hipso[1],
            r.hipso[2],
            r.treeqsm[0],
            r.treeqsm[1],
            r.treeqsm[2],
            r.arbor[0],
            r.arbor[1],
            r.arbor[2]
        );
    }
    s
}

fn run_set(name: &str, data: &Path, reuse: bool) -> Res<(String, String)> {
    let base = data.join("linea_base_0.8.9");
    let (programs, reference, clouds) = match name {
        "demol" => (
            Table::read(&base.join("demol_tres_programas.csv"))?,
            Some(demol_reference(&Table::read(&data.join(
                "Demol_2021/referencia/Destructive_and_qsm_data_DEMOL.csv",
            ))?)?),
            data.join("Demol_2021/nubes_base0"),
        ),
        _ => (
            Table::read(&base.join("gonzalez_tres_programas.csv"))?,
            None,
            data.join("Gonzalez_de_Tanago_2018/nubes_base0"),
        ),
    };
    let mut rows = rows_from_programs(&programs, reference.as_ref())?;
    if let Ok(only) = std::env::var("TLS_ONLY") {
        let keep: Vec<&str> = only.split(',').collect();
        rows.retain(|r| keep.contains(&r.id.as_str()));
    }
    if !reuse {
        run_new(&mut rows, &clouds)?;
    }
    Ok((report(name, &rows), per_tree_csv(&rows)))
}

struct Truth {
    name: String,
    stool: String,
    x: f64,
    y: f64,
    dn_cm: f64,
}

fn read_truth(path: &Path) -> Res<Vec<Truth>> {
    let t = Table::read(path)?;
    (0..t.rows.len())
        .map(|r| {
            Ok(Truth {
                name: t.text(r, "TRONCO")?.into(),
                stool: t.text(r, "CEPA")?.into(),
                x: t.num(r, "X_130")?,
                y: t.num(r, "Y_130")?,
                dn_cm: t.num(r, "DN_APROX_CM")?,
            })
        })
        .collect()
}

#[derive(Debug, Default, PartialEq)]
struct StoolScore {
    found: usize,
    missed: usize,
    duplicated: usize,
    merged: usize,
    no_diameter: usize,
    extra: usize,
}

/// Un tronco está hallado si el eje medido pasa a menos de medio diámetro (y no menos de 10 cm)
/// de su centro a 1,3 m.
/// Duplicado: lo cubren varios árboles medidos. Fundido: un árbol medido cubre varios troncos.
fn match_stools(truth: &[Truth], axes: &[([f64; 2], bool)]) -> StoolScore {
    let hit = |t: &Truth, a: &[f64; 2]| {
        (t.x - a[0]).hypot(t.y - a[1]) < (t.dn_cm / 200.0).max(MIN_TOLERANCE)
    };
    let mut s = StoolScore::default();
    for t in truth {
        let cover: Vec<&([f64; 2], bool)> = axes.iter().filter(|a| hit(t, &a.0)).collect();
        match cover.len() {
            0 => s.missed += 1,
            n => {
                s.found += 1;
                s.duplicated += usize::from(n > 1);
                s.no_diameter += usize::from(cover.iter().all(|a| !a.1));
            }
        }
    }
    for a in axes {
        let covered = truth.iter().filter(|t| hit(t, &a.0)).count();
        s.merged += usize::from(covered > 1);
        s.extra += usize::from(covered == 0);
    }
    s
}

/// Las cepas pasan por las tres herramientas: la posición de cada tronco sale de la capa de
/// `tls-trees` y si tiene diámetro, de la tabla de `tls-volume`.
fn run_stools(data: &Path) -> Res<String> {
    use hipso_core::tls::{classify, trees};
    let dir = data.join("cepas_eucalipto");
    let truth = read_truth(&dir.join("verdad_14_troncos.csv"))?;
    let tmp = std::env::temp_dir().join(format!("tlsval_cepas_{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let (classed, numbered, layer, table) = (
        tmp.join("clases.laz"),
        tmp.join("arboles.laz"),
        tmp.join("arboles.gpkg"),
        tmp.join("volumen.gpkg"),
    );
    classify::run(&classify::TlsClassifyJob {
        input: dir.join("ventana_16x16.laz"),
        output: classed.clone(),
        voxel: 0.02,
        ground_only: false,
        keep_ground: false,
        tile_points: classify::TILE_POINTS,
    })?;
    trees::run(&trees::TlsTreesJob {
        input: classed,
        output: numbered.clone(),
        layer: layer.clone(),
        params: trees::TreesParams::default(),
    })?;
    volume::run(&volume::VolumeJob {
        input: numbered,
        output: table.clone(),
        params: volume::VolumeParams::default(),
        formats: hipso_core::paths::Formats { vector: false, csv: true },
        axes: false,
        model_cloud: false,
        stem_classes: false,
        single: false,
    })?;
    let volumes = Table::read(&table.with_extension("csv"))?;
    let measured: std::collections::HashSet<String> = (0..volumes.rows.len())
        .filter(|&r| volumes.num(r, "DN_CM").is_ok_and(|d| d.is_finite()))
        .filter_map(|r| volumes.text(r, "TreeID").ok().map(str::to_string))
        .collect();
    let regions = hipso_core::vector::read_regions(
        &layer,
        &hipso_core::vector::ReadOptions {
            radius: Some(0.1),
            ..Default::default()
        },
    )?;
    let attr = |r: &hipso_core::vector::Region, k: &str| {
        r.attrs.iter().find(|a| a.0 == k).map(|a| a.1.clone())
    };
    let axes: Vec<([f64; 2], bool)> = regions
        .iter()
        .filter_map(|r| match &r.shape {
            hipso_core::vector::Shape2::Circle { cx, cy, .. } => Some((
                [*cx, *cy],
                attr(r, "TreeID").is_some_and(|id| measured.contains(id.trim())),
            )),
            _ => None,
        })
        .collect();
    let _ = std::fs::remove_dir_all(&tmp);
    let s = match_stools(&truth, &axes);
    let stools: std::collections::BTreeSet<&str> = truth.iter().map(|t| t.stool.as_str()).collect();
    let names = truth
        .iter()
        .map(|t| t.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "\n== cepas: {} troncos marcados en {} cepas ({names})\nhallados {}  omitidos {}  duplicados {}  fundidos {}  sin diámetro {}  árboles medidos sin tronco marcado {}\n",
        truth.len(),
        stools.len(),
        s.found,
        s.missed,
        s.duplicated,
        s.merged,
        s.no_diameter,
        s.extra
    ))
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let data = PathBuf::from(get("--data").ok_or("falta --data <carpeta>")?);
    let set = get("--set").unwrap_or_else(|| "todos".into());
    let reuse = args.iter().any(|a| a == "--reuse");
    let wanted: Vec<&str> = match set.as_str() {
        "todos" => vec!["demol", "gonzalez", "cepas"],
        "demol" | "gonzalez" | "cepas" => vec![set.as_str()],
        _ => return Err("--set debe ser demol, gonzalez, cepas o todos".into()),
    };
    let (mut text, mut csv) = (String::new(), String::new());
    for w in wanted {
        if w == "cepas" {
            text += &run_stools(&data)?;
        } else {
            let (t, c) = run_set(w, &data, reuse)?;
            text += &t;
            csv += &format!("# {w}\n{c}");
        }
    }
    print!("{text}");
    if let Some(out) = get("--csv") {
        std::fs::write(out, csv)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_totals_match_the_published_tables() -> Res<()> {
        let demol = Table::parse(
            "\"site_name\",\"tree_name\",\"DBH\",\"Volume_total_tree_harvested\",\"Volume_stem_harvested\"\n\"PSYLA\",\"PSYLA-01\",26.10141067,661.091735669217,469.962636046292\n",
        )?;
        let r = demol_reference(&demol)?;
        let v = r.get("PSYLA1").ok_or("sin PSYLA1")?;
        assert!(
            (v[0] - 26.10141067).abs() < 1e-9
                && (v[1] - 0.469962636).abs() < 1e-8
                && (v[2] - 0.661091736).abs() < 1e-8
        );
        let g = Table::parse(
            "id,dbh,vtot,vtr,qt,qs,qd,ad,av,as,hd,hv\nGUY01_000,89.3,12.8873078580143,5.41938398672282,16.7,9.1,77.0,0.633,14.3,8.9,86.35,6.39\n",
        )?;
        let rows = rows_from_programs(&g, None)?;
        assert_eq!(
            rows[0].reference,
            [89.3, 5.41938398672282, 12.8873078580143]
        );
        assert!((rows[0].arbor[0] - 63.3).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn an_unmeasured_tree_is_reported_not_dropped() {
        let s = score(&[10.0, 20.0, 30.0], &[10.0, NAN, 33.0]);
        assert_eq!((s.n, s.missing), (2, 1));
        assert!((s.bias - 1.5).abs() < 1e-6);
    }

    #[test]
    fn stool_matching_counts_duplicates_and_merges() {
        let t = |x: f64| Truth {
            name: String::new(),
            stool: "A".into(),
            x,
            y: 0.0,
            dn_cm: 20.0,
        };
        let truth = [t(0.0), t(0.15), t(5.0)];
        // un eje cubre los dos primeros troncos; el tercero tiene dos ejes; uno sobra
        let axes = [
            ([0.07, 0.0], true),
            ([5.0, 0.0], true),
            ([5.02, 0.0], false),
            ([20.0, 0.0], true),
        ];
        if std::env::var_os("TLS_DEBUG").is_some() {
            for a in axes.iter().take(8) {
                eprintln!("{:?}", a);
            }
        }
        let s = match_stools(&truth, &axes);
        assert_eq!(
            s,
            StoolScore {
                found: 3,
                missed: 0,
                duplicated: 1,
                merged: 1,
                no_diameter: 0,
                extra: 1
            }
        );
    }
}

//! Los trabajos de aprendizaje automático de punta a punta: comprobar los datos, agrupar, entrenar
//! un modelo y aplicarlo. Cada uno devuelve el informe que va al registro.

use std::fmt::Write as _;
use std::path::PathBuf;

use super::Rng;
use super::boost::{self, BoostParams, Objective, Valid};
use super::checks;
use super::cluster::{self, IsodataParams, Scaler};
use super::forest::{self, ForestParams, Task};
use super::frame::{Stack, StackSpec};
use super::metrics;
use super::model::{Engine, Kind, Model};
use super::samples::{self, SampleSpec, TargetKind};
use super::select;
use super::split::{self, SplitBy};
use crate::rastertools::Dtype;
use crate::tiled::TiledWriter;
use crate::{Error, Result, check_cancel};

fn gather(x: &[f32], p: usize, rows: &[usize]) -> Vec<f32> {
    let mut out = Vec::with_capacity(rows.len() * p);
    for &r in rows {
        out.extend_from_slice(&x[r * p..(r + 1) * p]);
    }
    out
}

fn columns(x: &[f32], p: usize, cols: &[usize]) -> Vec<f32> {
    let mut out = Vec::with_capacity(x.len() / p.max(1) * cols.len());
    for row in x.chunks(p) {
        out.extend(cols.iter().map(|&c| row[c]));
    }
    out
}

fn names_of(all: &[String], idx: &[usize]) -> String {
    idx.iter()
        .map(|&i| all[i].as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Píxeles al azar de la pila (hasta `n`) leyendo muchas franjas delgadas repartidas por toda la
/// superficie; devuelve sus variables y su posición. Los píxeles con algún dato vacío se descartan.
///
/// Pocas franjas gruesas darían una muestra de unas pocas zonas, y los grupos aprendidos de ella no
/// representan el resto: con franjas de unas filas, repartidas a intervalos iguales, la muestra
/// cubre toda la superficie y cuesta lo mismo en píxeles leídos. Si la zona con datos es pequeña o
/// irregular, se vuelve a pasar con el doble de franjas, intercaladas, hasta reunir unos cuatro `n`
/// de píxeles con datos o agotar las filas. La muestra es un reservorio: cada píxel con datos de
/// las franjas leídas tiene la misma probabilidad de quedar.
fn random_pixels(stack: &Stack, n: usize, seed: u64) -> Result<(Vec<f32>, Vec<(usize, usize)>)> {
    let nv = stack.n_vars();
    let (rows, cols) = (stack.rows(), stack.cols().max(1));
    let mut rng = Rng(seed ^ 0xD6E8_FEB8_6659_FD93);
    let want_rows = (n * 4).div_ceil(cols).max(1);
    let mut strips = 64usize.min(want_rows);
    let strip_rows = want_rows.div_ceil(strips).min(stack.block_rows()).max(1);
    let (mut out, mut pix): (Vec<f32>, Vec<(usize, usize)>) = (Vec::new(), Vec::new());
    let mut seen = 0u64;
    let mut done: std::collections::HashSet<usize> = std::collections::HashSet::new();
    loop {
        let last = rows.saturating_sub(strip_rows);
        for k in 0..strips {
            check_cancel()?;
            if seen as usize >= n * 4 && pix.len() >= n {
                break;
            }
            let r0 = if strips > 1 { k * last / (strips - 1) } else { 0 };
            if !done.insert(r0) {
                continue;
            }
            let r1 = (r0 + strip_rows).min(rows);
            let block = stack.block(r0, r1)?;
            for (i, row) in block.chunks(nv).enumerate() {
                if row.iter().any(|v| v.is_nan()) {
                    continue;
                }
                seen += 1;
                let at = (r0 + i / cols, i % cols);
                if pix.len() < n {
                    out.extend_from_slice(row);
                    pix.push(at);
                } else {
                    let slot = (rng.unit() * seen as f64) as usize;
                    if slot < n {
                        out[slot * nv..(slot + 1) * nv].copy_from_slice(row);
                        pix[slot] = at;
                    }
                }
            }
        }
        if (seen as usize >= n * 4 && pix.len() >= n) || strips * strip_rows >= rows {
            break;
        }
        strips *= 2;
    }
    if pix.len() < 10 {
        return Err(Error::Param(
            "casi todos los píxeles de la rejilla tienen algún dato vacío: ninguna muestra".into(),
        ));
    }
    Ok((out, pix))
}

// ---------------------------------------------------------------------------------------------
// comprobar

pub struct CheckJob {
    pub stack: StackSpec,
    /// Con una capa de muestras se comprueba también la respuesta (equilibrio de clases y
    /// autocorrelación); sin ella, píxeles al azar.
    pub samples: Option<SampleSpec>,
    pub sample: usize,
    pub unsupervised: bool,
    pub seed: u64,
}

pub fn check(job: &CheckJob) -> Result<String> {
    let stack = Stack::open(&job.stack)?;
    let nv = stack.n_vars();
    let mut rep = String::new();
    for n in &stack.notes {
        let _ = writeln!(rep, "{n}");
    }
    let (x, target, classes, xy) = match &job.samples {
        Some(spec) => {
            let s = samples::collect(&stack, spec)?;
            let raw = stack.values_at(&s.pixels)?;
            let keep: Vec<usize> = (0..s.pixels.len())
                .filter(|&i| raw[i * nv..(i + 1) * nv].iter().all(|v| !v.is_nan()))
                .collect();
            let xy: Vec<(f64, f64)> = keep
                .iter()
                .map(|&i| stack.center(s.pixels[i].0, s.pixels[i].1))
                .collect();
            (
                gather(&raw, nv, &keep),
                keep.iter().map(|&i| s.target[i]).collect::<Vec<_>>(),
                s.classes,
                xy,
            )
        }
        None => {
            let (x, pix) = random_pixels(&stack, job.sample.max(1000), job.seed)?;
            let xy: Vec<(f64, f64)> = pix.iter().map(|&(r, c)| stack.center(r, c)).collect();
            let n = pix.len();
            (x, vec![0.0; n], Vec::new(), xy)
        }
    };
    let c = checks::check(&x, nv, &stack.names, &target, &classes, &xy, job.seed);
    rep.push_str(&c.report(job.unsupervised));
    Ok(rep)
}

// ---------------------------------------------------------------------------------------------
// agrupar

pub enum ClusterMethod {
    Kmeans { k: usize, starts: usize },
    Isodata(IsodataParams),
}

pub struct ClusterJob {
    pub stack: StackSpec,
    pub method: ClusterMethod,
    /// Píxeles con los que se aprenden los grupos.
    pub sample: usize,
    pub output: PathBuf,
    pub model: Option<PathBuf>,
    pub seed: u64,
}

pub fn cluster(job: &ClusterJob) -> Result<String> {
    let stack = Stack::open(&job.stack)?;
    let nv = stack.n_vars();
    let mut rep = String::new();
    for n in &stack.notes {
        let _ = writeln!(rep, "{n}");
    }
    let (x, pix) = random_pixels(&stack, job.sample.max(1000), job.seed)?;
    let _ = writeln!(rep, "{} píxeles de muestra con {nv} variables", pix.len());
    // la comprobación de los datos se hace aquí, con una parte de la muestra repartida por toda ella:
    // agrupar no lleva una orden de comprobación aparte
    let stride = (pix.len() / 20_000).max(1);
    let (mut cx, mut cxy) = (Vec::new(), Vec::new());
    for (i, row) in x.chunks(nv).enumerate().step_by(stride) {
        cx.extend_from_slice(row);
        cxy.push(stack.center(pix[i].0, pix[i].1));
    }
    let checked = checks::check(&cx, nv, &stack.names, &vec![0.0; cxy.len()], &[], &cxy, job.seed);
    rep.push_str(&checked.report(true));
    let scaler = Scaler::fit(&x, nv);
    let mut z = vec![0f32; x.len()];
    for (row, out) in x.chunks(nv).zip(z.chunks_mut(nv)) {
        scaler.apply(row, out);
    }
    let clusters = match &job.method {
        ClusterMethod::Kmeans { k, starts } => cluster::kmeans(&z, nv, *k, *starts, 100, job.seed)?,
        ClusterMethod::Isodata(p) => cluster::isodata(
            &z,
            nv,
            &IsodataParams {
                seed: job.seed,
                ..p.clone()
            },
        )?,
    };
    let k = clusters.k();
    let n = pix.len() as f64;
    let _ = writeln!(
        rep,
        "{}: {k} grupos, inercia {:.1}, silueta {:.3}, Calinski–Harabasz {:.1}",
        match job.method {
            ClusterMethod::Kmeans { .. } => "k-medias",
            ClusterMethod::Isodata(_) => "ISODATA",
        },
        clusters.inertia,
        cluster::silhouette(&z, nv, &clusters, 2000),
        cluster::calinski_harabasz(&z, nv, &clusters)
    );
    let model = Model {
        engine: Engine::Clusters {
            scaler,
            clusters: clusters.clone(),
        },
        kind: Kind::Cluster,
        all_variables: stack.names.clone(),
        used: (0..nv).collect(),
        classes: (1..=k).map(|g| format!("grupo {g}")).collect(),
        epsg: stack.epsg,
        cell: stack.cell(),
        report: String::new(),
    };
    let sizes = apply_to_raster(
        &stack,
        &model,
        &(0..nv).collect::<Vec<_>>(),
        &job.output,
        false,
    )?;
    let total: u64 = sizes.iter().sum::<u64>().max(1);
    for (g, s) in sizes.iter().enumerate() {
        let _ = writeln!(
            rep,
            "  grupo {}: {:.1} % de los píxeles ({:.1} % de la muestra)",
            g + 1,
            *s as f64 / total as f64 * 100.0,
            clusters.sizes[g] as f64 / n * 100.0
        );
    }
    let saved = Model {
        report: rep.clone(),
        ..model
    };
    let mut tail = format!(" -> {}", job.output.display());
    if let Some(m) = &job.model {
        saved.save(m)?;
        let _ = write!(tail, "\nmodelo guardado en {}", m.display());
    }
    Ok(format!("{rep}{tail}"))
}

// ---------------------------------------------------------------------------------------------
// aplicar

/// Escribe el ráster de resultados del modelo sobre la rejilla de `stack` usando las variables
/// `cols` de la pila (en el orden del modelo). Devuelve cuántos píxeles tiene cada clase o grupo.
/// Con `confidence`, escribe además `<salida>_confianza.tif`.
fn apply_to_raster(
    stack: &Stack,
    model: &Model,
    cols: &[usize],
    output: &std::path::Path,
    confidence: bool,
) -> Result<Vec<u64>> {
    let nv = stack.n_vars();
    let p = cols.len();
    let step = stack.block_rows();
    let k = model.classes.len();
    let (dtype, nodata, categorical) = match model.kind {
        Kind::Regress => (Dtype::F32, -9999.0, false),
        _ if k < 255 => (Dtype::U8, 0.0, true),
        _ => (Dtype::U16, 0.0, true),
    };
    let band = if model.kind == Kind::Regress {
        "valor"
    } else {
        "clase"
    };
    let mut w = TiledWriter::create(
        output,
        stack.out_spec(1, dtype, nodata, categorical, vec![band.into()]),
    )?;
    let conf_path = output.with_file_name(format!(
        "{}_confianza.tif",
        output
            .file_stem()
            .map_or("salida".into(), |s| s.to_string_lossy().into_owned())
    ));
    let mut wc = if confidence && model.kind == Kind::Class {
        Some(TiledWriter::create(
            &conf_path,
            stack.out_spec(1, Dtype::F32, -9999.0, false, vec!["confianza".into()]),
        )?)
    } else {
        None
    };
    let tolerant = !matches!(model.engine, Engine::Clusters { .. });
    let mut counts = vec![0u64; k.max(1)];
    let mut r = 0;
    while r < stack.rows() {
        check_cancel()?;
        let r1 = (r + step).min(stack.rows());
        let block = stack.block(r, r1)?;
        let n = (r1 - r) * stack.cols();
        let mut x = Vec::with_capacity(n * p);
        let mut valid = vec![false; n];
        for (i, row) in block.chunks(nv).enumerate() {
            valid[i] = if tolerant {
                let vars: Vec<f32> = cols.iter().map(|&c| row[c]).collect();
                enough_data(&vars)
            } else {
                cols.iter().all(|&c| !row[c].is_nan())
            };
            x.extend(cols.iter().map(|&c| row[c]));
        }
        let pred = model.predict(&x);
        let width = model.width();
        let mut out = vec![f32::NAN; n];
        let mut conf = vec![f32::NAN; n];
        for i in 0..n {
            if !valid[i] {
                continue;
            }
            match model.kind {
                Kind::Regress => {
                    out[i] = pred[i];
                    counts[0] += 1;
                }
                Kind::Cluster => {
                    out[i] = pred[i] + 1.0;
                    counts[pred[i] as usize] += 1;
                }
                Kind::Class => {
                    let pr = &pred[i * width..(i + 1) * width];
                    let best = (0..width)
                        .max_by(|&a, &b| pr[a].total_cmp(&pr[b]).then(b.cmp(&a)))
                        .unwrap_or(0);
                    out[i] = best as f32 + 1.0;
                    conf[i] = pr[best];
                    counts[best] += 1;
                }
            }
        }
        w.push(&out)?;
        if let Some(wc) = wc.as_mut() {
            wc.push(&conf)?;
        }
        r = r1;
    }
    w.finish()?;
    if let Some(wc) = wc {
        wc.finish()?;
    }
    if model.kind != Kind::Regress {
        let table: String = model
            .classes
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{},{}\n", i + 1, c))
            .collect();
        std::fs::write(
            output.with_extension("csv"),
            format!("valor,clase\n{table}"),
        )?;
    }
    Ok(counts)
}

pub struct ApplyJob {
    pub stack: StackSpec,
    pub model: PathBuf,
    pub output: PathBuf,
    pub confidence: bool,
}

pub fn apply(job: &ApplyJob) -> Result<String> {
    let model = Model::load(&job.model)?;
    let mut spec = job.stack.clone();
    // por defecto, las condiciones del entrenamiento: su sistema y su celda
    if spec.epsg.is_none() {
        spec.epsg = model.epsg;
    }
    if spec.cell == super::frame::CellChoice::Finest && model.cell > 0.0 {
        spec.cell = super::frame::CellChoice::Fixed(model.cell);
    }
    let stack = Stack::open(&spec)?;
    let mut rep = String::new();
    for n in &stack.notes {
        let _ = writeln!(rep, "{n}");
    }
    let (cols, by_name) = resolve_columns(&model, &stack.names)?;
    if !by_name {
        let _ = writeln!(
            rep,
            "aviso: los nombres de las variables no coinciden con los del entrenamiento; se usan por posición ({} variables)",
            stack.n_vars()
        );
    }
    if (stack.cell() - model.cell).abs() > model.cell * 1e-6 && model.cell > 0.0 {
        let _ = writeln!(
            rep,
            "aviso: la celda es de {} y el modelo se entrenó con {}: las variables pueden no ser comparables",
            crate::paths::num_sig(stack.cell()),
            crate::paths::num_sig(model.cell)
        );
    }
    let counts = apply_to_raster(&stack, &model, &cols, &job.output, job.confidence)?;
    let total: u64 = counts.iter().sum::<u64>().max(1);
    if model.kind != Kind::Regress {
        for (i, c) in model.classes.iter().enumerate() {
            let _ = writeln!(
                rep,
                "  {c}: {:.1} % de los píxeles",
                counts[i] as f64 / total as f64 * 100.0
            );
        }
    }
    let _ = write!(
        rep,
        "{} píxeles con {} -> {}",
        total,
        model.method(),
        job.output.display()
    );
    Ok(rep)
}

// ---------------------------------------------------------------------------------------------
// entrenar

pub enum Method {
    Forest(ForestParams),
    Boost(BoostParams),
}

pub struct TrainJob {
    pub stack: StackSpec,
    pub samples: SampleSpec,
    pub method: Method,
    pub split: SplitBy,
    pub test_fraction: f64,
    /// Lado, en píxeles, de los bloques del reparto por bloques.
    pub block: usize,
    /// Parte de la importancia por permutación que deben sumar las variables que se conservan
    /// (1: todas).
    pub importance_share: f64,
    pub repeats: usize,
    pub output: PathBuf,
    pub seed: u64,
}

struct Fitted {
    engine: Engine,
    /// Estimación de cada fila de entrenamiento con modelos que no la vieron (solo el bosque).
    oob: Option<Vec<f32>>,
}

#[allow(clippy::too_many_arguments)]
fn fit(
    job: &TrainJob,
    kind: Kind,
    k: usize,
    x: &[f32],
    p: usize,
    y: &[f32],
    class: Option<&[u32]>,
    elem: &[u32],
    pix: &[(usize, usize)],
) -> Result<Fitted> {
    match &job.method {
        Method::Forest(prm) => {
            let task = if kind == Kind::Class {
                Task::Class(k)
            } else {
                Task::Regress
            };
            let t = forest::train(
                x,
                y,
                p,
                task,
                &ForestParams {
                    seed: job.seed,
                    ..prm.clone()
                },
            )?;
            Ok(Fitted {
                engine: Engine::Forest(t.forest),
                oob: Some(t.oob),
            })
        }
        Method::Boost(prm) => {
            let obj = match (kind, k) {
                (Kind::Regress, _) => Objective::Squared,
                (_, 2) => Objective::Logistic,
                _ => Objective::Softmax(k),
            };
            let prm = BoostParams {
                seed: job.seed,
                ..prm.clone()
            };
            // la parada temprana mira una parte del entrenamiento que el árbol no usa
            let v = split::split(
                job.split,
                0.15,
                job.block,
                class,
                elem,
                pix,
                job.seed.wrapping_add(7),
            );
            let (tr, va): (Vec<usize>, Vec<usize>) = (0..y.len()).partition(|&i| !v.test[i]);
            let b = if va.is_empty() || prm.early_stop == 0 {
                boost::train(x, y, p, obj, &prm, None)?
            } else {
                let (xt, yt) = (
                    gather(x, p, &tr),
                    tr.iter().map(|&i| y[i]).collect::<Vec<_>>(),
                );
                let (xv, yv) = (
                    gather(x, p, &va),
                    va.iter().map(|&i| y[i]).collect::<Vec<_>>(),
                );
                boost::train(&xt, &yt, p, obj, &prm, Some(&Valid { x: &xv, y: &yv }))?
            };
            Ok(Fitted {
                engine: Engine::Boost(b),
                oob: None,
            })
        }
    }
}

pub fn train(job: &TrainJob) -> Result<String> {
    let stack = Stack::open(&job.stack)?;
    let nv = stack.n_vars();
    let kind = if job.samples.kind == TargetKind::Class {
        Kind::Class
    } else {
        Kind::Regress
    };
    let mut rep = String::new();
    for n in &stack.notes {
        let _ = writeln!(rep, "{n}");
    }
    let _ = writeln!(rep, "{nv} variables: {}", stack.names.join(", "));
    let s = samples::collect(
        &stack,
        &SampleSpec {
            seed: job.seed,
            ..job.samples.clone()
        },
    )?;
    for n in &s.notes {
        let _ = writeln!(rep, "{n}");
    }
    eprintln!("leyendo los valores de {} muestras", s.pixels.len());
    let raw = stack.values_at(&s.pixels)?;
    // los árboles saben qué hacer con un dato vacío (el bosque pone la media, el boosting una
    // dirección por defecto), y en las métricas LiDAR faltan estratos enteros en casi todas las
    // celdas: pedir todas las variables dejaría sin muestras
    let keep: Vec<usize> = (0..s.pixels.len())
        .filter(|&i| enough_data(&raw[i * nv..(i + 1) * nv]))
        .collect();
    if keep.len() < s.pixels.len() {
        let _ = writeln!(
            rep,
            "{} muestras con más de la mitad de las variables vacías no se usan",
            s.pixels.len() - keep.len()
        );
    }
    let holes = keep
        .iter()
        .filter(|&&i| raw[i * nv..(i + 1) * nv].iter().any(|v| v.is_nan()))
        .count();
    if holes > 0 {
        let _ = writeln!(
            rep,
            "{holes} muestras tienen alguna variable vacía; el modelo las trata como dato que falta"
        );
    }
    if keep.len() < 10 {
        return Err(Error::Param(format!(
            "quedan {} muestras con datos: son muy pocas para entrenar",
            keep.len()
        )));
    }
    if keep.len() < 50 {
        let _ = writeln!(
            rep,
            "solo {} muestras: las métricas de la prueba son poco fiables",
            keep.len()
        );
    }
    let x = gather(&raw, nv, &keep);
    drop(raw);
    let y: Vec<f32> = keep.iter().map(|&i| s.target[i]).collect();
    let elem: Vec<u32> = keep.iter().map(|&i| s.element[i]).collect();
    let pix: Vec<(usize, usize)> = keep.iter().map(|&i| s.pixels[i]).collect();
    let k = s.classes.len();
    let class: Option<Vec<u32>> =
        (kind == Kind::Class).then(|| y.iter().map(|&v| v as u32).collect());
    let xy: Vec<(f64, f64)> = pix.iter().map(|&(r, c)| stack.center(r, c)).collect();
    rep.push_str(&checks::check(&x, nv, &stack.names, &y, &s.classes, &xy, job.seed).report(false));
    // reparto
    let sp = split::split(
        job.split,
        job.test_fraction,
        job.block,
        class.as_deref(),
        &elem,
        &pix,
        job.seed,
    );
    for n in &sp.notes {
        let _ = writeln!(rep, "{n}");
    }
    let tr: Vec<usize> = (0..y.len()).filter(|&i| !sp.test[i]).collect();
    let te: Vec<usize> = (0..y.len()).filter(|&i| sp.test[i]).collect();
    let _ = writeln!(
        rep,
        "Reparto por {}: {} muestras de entrenamiento y {} de prueba",
        match job.split {
            SplitBy::Element => "elemento",
            SplitBy::Block => "bloques",
            SplitBy::Cell => "píxel",
        },
        tr.len(),
        te.len()
    );
    if kind == Kind::Class {
        for (c, name) in s.classes.iter().enumerate() {
            let (a, b) = (
                tr.iter().filter(|&&i| y[i] as usize == c).count(),
                te.iter().filter(|&&i| y[i] as usize == c).count(),
            );
            let _ = writeln!(rep, "  {name}: {a} entrenamiento, {b} prueba");
        }
        let present = (0..k)
            .filter(|&c| tr.iter().any(|&i| y[i] as usize == c))
            .count();
        if present < 2 {
            return Err(Error::Param("el entrenamiento se queda con una sola clase: baja la fracción de prueba o reparte por píxel".into()));
        }
    }
    let (xtr, ytr) = (
        gather(&x, nv, &tr),
        tr.iter().map(|&i| y[i]).collect::<Vec<_>>(),
    );
    let (xte, yte) = (
        gather(&x, nv, &te),
        te.iter().map(|&i| y[i]).collect::<Vec<_>>(),
    );
    let class_tr: Option<Vec<u32>> = class.as_ref().map(|c| tr.iter().map(|&i| c[i]).collect());
    let (elem_tr, pix_tr): (Vec<u32>, Vec<(usize, usize)>) = (
        tr.iter().map(|&i| elem[i]).collect(),
        tr.iter().map(|&i| pix[i]).collect(),
    );
    let all: Vec<usize> = (0..nv).collect();
    let model = |engine: Engine, used: Vec<usize>| Model {
        engine,
        kind,
        all_variables: stack.names.clone(),
        used,
        classes: s.classes.clone(),
        epsg: stack.epsg,
        cell: stack.cell(),
        report: String::new(),
    };
    eprintln!("entrenando con {} muestras", tr.len());
    let mut fitted = fit(
        job,
        kind,
        k,
        &xtr,
        nv,
        &ytr,
        class_tr.as_deref(),
        &elem_tr,
        &pix_tr,
    )?;
    let mut used = all.clone();
    // la calidad que mide la importancia: exactitud o R², mayor es mejor
    let quality = |m: &Model, x: &[f32], y: &[f32]| -> f64 {
        let pr = m.predict(x);
        if kind == Kind::Class {
            metrics::classification(y, &metrics::argmax(&pr, m.width()), k).overall
        } else {
            metrics::regression(y, &pr).r2
        }
    };
    if job.importance_share < 1.0 {
        if te.len() < 10 {
            let _ = writeln!(
                rep,
                "aviso: sin muestras de prueba no se puede medir la importancia por permutación: se usan todas las variables"
            );
        } else {
            let probe = model(fitted.engine, all.clone());
            let score = |xs: &[f32]| quality(&probe, xs, &yte);
            let imp =
                select::permutation_importance(&xte, nv, job.repeats.max(1), job.seed, &score);
            let own: Vec<f64> = match &probe.engine {
                Engine::Forest(f) => f.importance.clone(),
                Engine::Boost(b) => b.importance.clone(),
                Engine::Clusters { .. } => vec![0.0; nv],
            };
            let mut order: Vec<usize> = (0..nv).collect();
            order.sort_by(|&a, &b| imp[b].total_cmp(&imp[a]));
            rep.push_str("Importancia de las variables (pérdida de calidad en la prueba al desordenarlas / del modelo):\n");
            for &f in &order {
                let _ = writeln!(
                    rep,
                    "  {}: {:.4} / {:.1} %",
                    stack.names[f],
                    imp[f],
                    own[f] * 100.0
                );
            }
            used = select::keep_share(&imp, job.importance_share);
            let _ = writeln!(
                rep,
                "Se conservan {} de {nv} variables, las que suman el {:.0} % de la importancia: {}",
                used.len(),
                job.importance_share * 100.0,
                names_of(&stack.names, &used)
            );
            fitted = if used.len() < nv {
                eprintln!("reentrenando con {} variables", used.len());
                fit(
                    job,
                    kind,
                    k,
                    &columns(&xtr, nv, &used),
                    used.len(),
                    &ytr,
                    class_tr.as_deref(),
                    &elem_tr,
                    &pix_tr,
                )?
            } else {
                Fitted {
                    engine: probe.engine,
                    oob: fitted.oob,
                }
            };
        }
    }
    let oob = fitted.oob.take();
    let mut m = model(fitted.engine, used.clone());
    let p = used.len();
    let _ = writeln!(
        rep,
        "Modelo: {} ({}) con {p} variables",
        m.method(),
        if kind == Kind::Class {
            "clases"
        } else {
            "valor continuo"
        }
    );
    match (&m.engine, &job.method) {
        (Engine::Forest(_), Method::Forest(prm)) => {
            let _ = writeln!(
                rep,
                "  {} árboles, profundidad {}, hoja mínima {}",
                prm.trees,
                if prm.max_depth == 0 {
                    "sin límite".into()
                } else {
                    prm.max_depth.to_string()
                },
                prm.min_leaf
            );
        }
        (Engine::Boost(b), Method::Boost(prm)) => {
            let _ = writeln!(
                rep,
                "  {} rondas (de {} como máximo), tasa {}, profundidad {}",
                b.rounds, prm.rounds, prm.eta, prm.max_depth
            );
        }
        _ => {}
    }
    // con varios píxeles por elemento, los de un mismo polígono caen en árboles distintos y se
    // parecen entre sí: lo que un árbol «no vio» lo han visto sus vecinos, y la cifra sale inflada
    let clustered = {
        let mut seen: Vec<u32> = s.element.clone();
        seen.sort_unstable();
        seen.dedup();
        seen.len() < s.element.len()
    };
    let title = if oob.is_some() && clustered {
        "Entrenamiento (muestras que cada árbol no vio; optimista con polígonos, porque sus píxeles se parecen: fíate de la prueba)"
    } else if oob.is_some() {
        "Entrenamiento (muestras que cada árbol no vio)"
    } else {
        "Entrenamiento (ajuste sobre las propias muestras: optimista)"
    };
    let xtr_sel = columns(&xtr, nv, &used);
    let train_pred = oob.unwrap_or_else(|| m.predict(&xtr_sel));
    if kind == Kind::Class {
        rep.push_str(
            &metrics::classification(&ytr, &metrics::argmax(&train_pred, k), k)
                .report(title, &s.classes),
        );
    } else {
        rep.push_str(&metrics::regression(&ytr, &train_pred).report(title));
    }
    if te.is_empty() {
        rep.push_str("Sin muestras de prueba: solo hay métricas de entrenamiento.\n");
    } else {
        let pred = m.predict(&columns(&xte, nv, &used));
        if kind == Kind::Class {
            rep.push_str(
                &metrics::classification(&yte, &metrics::argmax(&pred, k), k)
                    .report("Prueba (muestras que el modelo no vio)", &s.classes),
            );
        } else {
            rep.push_str(
                &metrics::regression(&yte, &pred).report("Prueba (muestras que el modelo no vio)"),
            );
        }
    }
    m.report = rep.clone();
    m.save(&job.output)?;
    std::fs::write(job.output.with_extension("txt"), &rep)?;
    Ok(format!("{rep}modelo guardado en {}", job.output.display()))
}

/// Una fila sirve a un modelo de árboles si tiene datos en la mitad de las variables o más.
fn enough_data(row: &[f32]) -> bool {
    row.iter().filter(|v| !v.is_nan()).count() * 2 >= row.len()
}

/// Qué variable de la pila alimenta cada variable que usa el modelo: por nombre si están todas, y si
/// no por posición cuando la pila tiene el mismo número de variables que el entrenamiento. El
/// booleano dice si fue por nombre.
fn resolve_columns(model: &Model, names: &[String]) -> Result<(Vec<usize>, bool)> {
    let used = model.used_names();
    if used.iter().all(|n| names.iter().any(|s| s == n)) {
        let cols = used
            .iter()
            .filter_map(|n| names.iter().position(|s| s == n))
            .collect();
        Ok((cols, true))
    } else if names.len() == model.all_variables.len() {
        Ok((model.used.clone(), false))
    } else {
        Err(Error::Param(format!(
            "el modelo usa {} variables ({}) y los rásteres dan {} ({}): deben ser las mismas, en el mismo orden",
            model.all_variables.len(),
            model.all_variables.join(", "),
            names.len(),
            names.join(", ")
        )))
    }
}

/// Una fila de la tabla de correspondencia: la variable, el ráster y la banda de donde sale, y si el
/// modelo la usa.
pub struct VarRow {
    pub variable: String,
    pub raster: String,
    pub band: usize,
    pub used: bool,
}

/// Lo que se ve antes de ejecutar: la rejilla común, las variables y, con un modelo, cómo se unen.
pub struct Preview {
    pub notes: Vec<String>,
    pub rows: Vec<VarRow>,
}

fn rows_of(stack: &Stack, used: impl Fn(usize) -> bool) -> Vec<VarRow> {
    stack
        .names
        .iter()
        .zip(&stack.origins)
        .enumerate()
        .map(|(i, (n, (raster, band)))| VarRow {
            variable: n.clone(),
            raster: raster.clone(),
            band: *band,
            used: used(i),
        })
        .collect()
}

fn grid_notes(stack: &Stack) -> Vec<String> {
    let mut notes = stack.notes.clone();
    notes.push(format!(
        "{} x {} píxeles de {} · {} variables",
        stack.cols(),
        stack.rows(),
        crate::paths::num_sig(stack.cell()),
        stack.n_vars()
    ));
    notes
}

/// La rejilla y las variables que darían estos rásteres, sin leer ningún píxel.
pub fn preview_stack(spec: &StackSpec) -> Result<Preview> {
    let stack = Stack::open(spec)?;
    Ok(Preview {
        notes: grid_notes(&stack),
        rows: rows_of(&stack, |_| true),
    })
}

/// Cómo se unirían los rásteres a las variables de un modelo guardado, con las mismas reglas que
/// `apply`: la celda y el sistema del entrenamiento si no se piden otros, y las variables por nombre
/// o, si no coinciden, por posición.
pub fn preview_apply(spec: &StackSpec, model: &std::path::Path) -> Result<Preview> {
    let model = Model::load(model)?;
    let mut spec = spec.clone();
    if spec.epsg.is_none() {
        spec.epsg = model.epsg;
    }
    if spec.cell == super::frame::CellChoice::Finest && model.cell > 0.0 {
        spec.cell = super::frame::CellChoice::Fixed(model.cell);
    }
    let stack = Stack::open(&spec)?;
    let mut notes = grid_notes(&stack);
    notes.push(format!(
        "modelo: {} · {} variables ({} se usan)",
        model.method(),
        model.all_variables.len(),
        model.used.len()
    ));
    let (cols, by_name) = resolve_columns(&model, &stack.names)?;
    notes.push(if by_name {
        "las variables se unen por nombre".into()
    } else {
        "los nombres no coinciden con los del entrenamiento: se unen por posición".to_string()
    });
    if (stack.cell() - model.cell).abs() > model.cell * 1e-6 && model.cell > 0.0 {
        notes.push(format!(
            "aviso: la celda es de {} y el modelo se entrenó con {}",
            crate::paths::num_sig(stack.cell()),
            crate::paths::num_sig(model.cell)
        ));
    }
    let rows = rows_of(&stack, |i| cols.contains(&i));
    Ok(Preview { notes, rows })
}

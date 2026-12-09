//! Entrenar y aplicar modelos de principio a fin con rásteres y polígonos sintéticos.

use std::path::{Path, PathBuf};

use hipso_core::Result;
use hipso_core::grid::Grid;
use hipso_core::ml::boost::BoostParams;
use hipso_core::ml::forest::ForestParams;
use hipso_core::ml::frame::StackSpec;
use hipso_core::ml::job::{self, ApplyJob, CheckJob, ClusterJob, ClusterMethod, Method, TrainJob};
use hipso_core::ml::samples::{SampleSpec, TargetKind};
use hipso_core::ml::split::SplitBy;
use hipso_core::rastertools::Source;

struct Scene {
    dir: PathBuf,
    layers: Vec<Source>,
    polygons: PathBuf,
}

/// Tres rásteres de 100 × 100 píxeles (la clase es «alta» donde x > 500 m): una rampa en x, un ruido
/// sin información y una copia de la rampa en una celda de 20 m. Doce cuadrados de muestra.
fn scene(name: &str) -> Result<Scene> {
    let dir = std::env::temp_dir().join(format!("hipso_ml_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let (x0, y0) = (500_000.0, 4_600_000.0);
    let mut a = Grid::new(x0, y0, 10.0, 100, 100)?;
    let mut noise = Grid::new(x0, y0, 10.0, 100, 100)?;
    let mut seed = 7u64;
    for r in 0..100 {
        for c in 0..100 {
            a.data[r * 100 + c] = c as f32 / 100.0;
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            noise.data[r * 100 + c] = (seed >> 40) as f32 / (1u64 << 24) as f32;
        }
    }
    let mut coarse = Grid::new(x0, y0, 20.0, 50, 50)?;
    for r in 0..50 {
        for c in 0..50 {
            coarse.data[r * 50 + c] = c as f32 / 50.0 + 0.01;
        }
    }
    let mut layers = Vec::new();
    for (n, g) in [("rampa", &a), ("ruido", &noise), ("gruesa", &coarse)] {
        let p = dir.join(format!("{n}.tif"));
        g.write_tiff(&p, Some(25830))?;
        layers.push(Source {
            path: p,
            bands: Vec::new(),
        });
    }
    // seis cuadrados de 150 m en cada mitad, repartidos por filas
    let mut feats = Vec::new();
    for (class, xs) in [("baja", [50.0, 250.0]), ("alta", [650.0, 800.0])] {
        for (i, &x) in xs.iter().enumerate() {
            for j in 0..3 {
                let (xa, ya) = (x0 + x, y0 + 40.0 + j as f64 * 300.0 + i as f64 * 20.0);
                feats.push(format!(
                    r#"{{"type":"Feature","properties":{{"clase":"{class}","altura":{h}}},"geometry":{{"type":"Polygon","coordinates":[[[{xa},{ya}],[{xb},{ya}],[{xb},{yb}],[{xa},{yb}],[{xa},{ya}]]]}}}}"#,
                    xb = xa + 150.0,
                    yb = ya + 150.0,
                    h = if class == "alta" { 12.0 + j as f64 } else { 3.0 + j as f64 },
                ));
            }
        }
    }
    let polygons = dir.join("muestras.geojson");
    std::fs::write(
        &polygons,
        format!(
            r#"{{"type":"FeatureCollection","features":[{}]}}"#,
            feats.join(",")
        ),
    )?;
    Ok(Scene {
        dir,
        layers,
        polygons,
    })
}

fn train_job(s: &Scene, method: Method, kind: TargetKind, field: &str, out: &str) -> TrainJob {
    TrainJob {
        stack: StackSpec::new(s.layers.clone()),
        samples: SampleSpec {
            layer: s.polygons.clone(),
            field: field.into(),
            kind,
            max_per_class: 0,
            max_per_element: 0,
            seed: 1,
        },
        method,
        split: SplitBy::Element,
        test_fraction: 0.3,
        block: 10,
        importance_share: 1.0,
        repeats: 3,
        output: s.dir.join(out),
        seed: 1,
    }
}

fn accuracy(output: &Path) -> Result<f64> {
    let g = Grid::read(output)?;
    let (mut ok, mut n) = (0usize, 0usize);
    for r in 0..g.rows {
        for c in 0..g.cols {
            let v = g.data[r * g.cols + c];
            // entre las muestras de las dos clases hay un hueco (x de 400 a 650 m) donde cualquier corte
            // vale: no se juzga
            if v.is_nan() || v == 0.0 || (40..65).contains(&c) {
                continue;
            }
            n += 1;
            // la clase 1 es «alta» (orden alfabético: alta, baja) donde x > 500 m, es decir c ≥ 50
            let alta = c >= g.cols / 2;
            if (v == 1.0) == alta {
                ok += 1;
            }
        }
    }
    Ok(ok as f64 / n.max(1) as f64)
}

#[test]
fn forest_trains_selects_variables_saves_and_applies() -> Result<()> {
    let s = scene("forest")?;
    let mut job = train_job(
        &s,
        Method::Forest(ForestParams {
            trees: 50,
            ..Default::default()
        }),
        TargetKind::Class,
        "clase",
        "rf.json",
    );
    job.importance_share = 0.95;
    let report = job::train(&job)?;
    assert!(report.contains("Prueba"), "{report}");
    assert!(
        report.contains("exactitud 100.0 %") || report.contains("exactitud 9"),
        "{report}"
    );
    // el ruido no aporta: tras seleccionar por importancia no debe quedar
    assert!(report.contains("Se conservan"), "{report}");
    assert!(job.output.exists() && job.output.with_extension("txt").exists());
    let out = s.dir.join("mapa.tif");
    let msg = job::apply(&ApplyJob {
        stack: StackSpec::new(s.layers.clone()),
        model: job.output.clone(),
        output: out.clone(),
        confidence: true,
    })?;
    assert!(msg.contains("alta") && msg.contains("baja"), "{msg}");
    assert!(accuracy(&out)? > 0.97);
    assert!(s.dir.join("mapa_confianza.tif").exists() && s.dir.join("mapa.csv").exists());
    std::fs::remove_dir_all(&s.dir)?;
    Ok(())
}

#[test]
fn boosting_classifies_and_regresses() -> Result<()> {
    let s = scene("boost")?;
    let prm = BoostParams {
        rounds: 60,
        ..Default::default()
    };
    let job = train_job(
        &s,
        Method::Boost(prm.clone()),
        TargetKind::Class,
        "clase",
        "xgb.json",
    );
    let report = job::train(&job)?;
    assert!(report.contains("boosting"), "{report}");
    let out = s.dir.join("xgb.tif");
    job::apply(&ApplyJob {
        stack: StackSpec::new(s.layers.clone()),
        model: job.output.clone(),
        output: out.clone(),
        confidence: false,
    })?;
    assert!(accuracy(&out)? > 0.97);
    // un valor continuo: la altura depende de la clase
    let job = train_job(
        &s,
        Method::Boost(prm),
        TargetKind::Value,
        "altura",
        "alt.json",
    );
    let report = job::train(&job)?;
    assert!(report.contains("R²"), "{report}");
    std::fs::remove_dir_all(&s.dir)?;
    Ok(())
}

#[test]
fn clustering_check_and_a_model_applied_to_other_names() -> Result<()> {
    let s = scene("cluster")?;
    let out = s.dir.join("grupos.tif");
    let rep = job::cluster(&ClusterJob {
        stack: StackSpec::new(s.layers.clone()),
        method: ClusterMethod::Kmeans { k: 3, starts: 2 },
        sample: 5000,
        output: out.clone(),
        model: Some(s.dir.join("km.json")),
        seed: 1,
    })?;
    assert!(rep.contains("3 grupos"), "{rep}");
    let g = Grid::read(&out)?;
    assert!(g.data.iter().filter(|v| **v > 0.0).count() > 9000);
    let c = job::check(&CheckJob {
        stack: StackSpec::new(s.layers.clone()),
        samples: None,
        sample: 3000,
        unsupervised: true,
        seed: 1,
    })?;
    assert!(c.contains("VIF"), "{c}");
    // el modelo de grupos se aplica a las mismas capas con otros nombres, por posición
    let mut renamed = Vec::new();
    for (i, l) in s.layers.iter().enumerate() {
        let p = s.dir.join(format!("otra_{i}.tif"));
        std::fs::copy(&l.path, &p)?;
        renamed.push(Source {
            path: p,
            bands: Vec::new(),
        });
    }
    let view = job::preview_apply(&StackSpec::new(renamed.clone()), &s.dir.join("km.json"))?;
    assert_eq!(view.rows.len(), s.layers.len());
    assert!(view.rows.iter().all(|r| r.used && r.band == 1));
    assert!(
        view.notes.iter().any(|n| n.contains("por posición")),
        "{:?}",
        view.notes
    );
    let own = job::preview_stack(&StackSpec::new(s.layers.clone()))?;
    assert_eq!(own.rows.len(), s.layers.len());
    let again = s.dir.join("grupos2.tif");
    let msg = job::apply(&ApplyJob {
        stack: StackSpec::new(renamed),
        model: s.dir.join("km.json"),
        output: again.clone(),
        confidence: false,
    })?;
    assert!(msg.contains("por posición"), "{msg}");
    assert_eq!(Grid::read(&again)?.data, g.data);
    std::fs::remove_dir_all(&s.dir)?;
    Ok(())
}

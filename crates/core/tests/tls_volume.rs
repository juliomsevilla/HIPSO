mod common;

use std::path::{Path, PathBuf};

use common::forest;
use hipso_core::las::{ExtraAttr, ExtraKind, Reader, Writer, WriterOptions};
use hipso_core::paths::Formats;
use hipso_core::tls::volume::{VolumeJob, VolumeParams, run};

type Out = Result<(), Box<dyn std::error::Error>>;

fn work_dir(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let d = std::env::temp_dir().join(format!("hipso_tlsvol_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

fn job(input: &Path, dir: &Path) -> VolumeJob {
    VolumeJob {
        input: input.to_path_buf(),
        output: dir.join("salida.gpkg"),
        params: VolumeParams::default(),
        formats: Formats {
            vector: true,
            csv: true,
        },
        axes: true,
        model_cloud: false,
        stem_classes: false,
        single: false,
    }
}

fn rows(path: &Path) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .map(|l| l.split(',').map(str::to_string).collect())
        .collect())
}

fn column(table: &[Vec<String>], name: &str) -> Result<usize, Box<dyn std::error::Error>> {
    table[0]
        .iter()
        .position(|c| c == name)
        .ok_or_else(|| format!("falta la columna {name}").into())
}

/// Dos árboles del bosque limpio, solo madera, con un `treeID` por árbol.
fn two_trees(dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let s = forest::clean();
    let pts: Vec<([f64; 3], u32)> = s
        .points
        .iter()
        .filter(|p| p.wood && (p.tree == 1 || p.tree == 5))
        .map(|p| (p.xyz, p.tree))
        .collect();
    let xyz: Vec<[f64; 3]> = pts.iter().map(|p| p.0).collect();
    let plain = common::write_las(
        &format!(
            "tlsvol_plain_{}",
            dir.file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned())
        ),
        &xyz,
    )?;
    let out = dir.join("con_ids.las");
    let reader = Reader::open(&plain)?;
    let opts = WriterOptions {
        extra: vec![ExtraAttr {
            name: "treeID".into(),
            description: "tree id".into(),
            kind: ExtraKind::U32,
        }],
        ..WriterOptions::default()
    };
    let mut w = Writer::create_with(&out, &reader, &opts)?;
    let rec_len = usize::from(reader.header.record_len);
    let mut k = 0usize;
    reader.scan_raw(|bytes| {
        for rec in bytes.chunks_exact(rec_len) {
            w.write_with_extra(rec, &pts[k].1.to_le_bytes())?;
            k += 1;
        }
        Ok(())
    })?;
    w.finish()?;
    Ok(out)
}

#[test]
fn the_cylinders_add_up_to_the_total_volume() -> Out {
    let dir = work_dir("suma")?;
    let input = two_trees(&dir)?;
    let report = run(&job(&input, &dir))?;
    let table = rows(&dir.join("salida.csv"))?;
    assert_eq!(table.len(), 3, "dos árboles y la cabecera: {report}");
    let (id, vol) = (column(&table, "TreeID")?, column(&table, "VOL_TOTAL")?);
    let cyl = rows(&dir.join("salida_cilindros.csv"))?;
    let (cid, cvol) = (column(&cyl, "TreeID")?, column(&cyl, "VOL_M3")?);
    for row in &table[1..] {
        let total: f64 = row[vol].parse()?;
        let sum: f64 = cyl[1..]
            .iter()
            .filter(|c| c[cid] == row[id])
            .map(|c| c[cvol].parse::<f64>())
            .sum::<Result<f64, _>>()?;
        assert!(total > 0.0);
        assert!(
            ((sum - total) / total).abs() <= 0.001,
            "árbol {}: cilindros {sum}, total {total}",
            row[id]
        );
    }
    Ok(())
}

#[test]
fn the_model_cloud_lies_on_the_cylinders() -> Out {
    let dir = work_dir("modelo")?;
    let input = two_trees(&dir)?;
    let mut j = job(&input, &dir);
    j.model_cloud = true;
    run(&j)?;
    let cyl = rows(&dir.join("salida_cilindros.csv"))?;
    let c = |n: &str| column(&cyl, n);
    let (x0, y0, z0, x1, y1, z1, r0, r1) = (
        c("X0")?,
        c("Y0")?,
        c("Z0")?,
        c("X1")?,
        c("Y1")?,
        c("Z1")?,
        c("R0_M")?,
        c("R1_M")?,
    );
    let segs: Vec<([f64; 3], [f64; 3], f64, f64)> = cyl[1..]
        .iter()
        .map(|r| {
            let f = |k: usize| r[k].parse::<f64>();
            Ok((
                [f(x0)?, f(y0)?, f(z0)?],
                [f(x1)?, f(y1)?, f(z1)?],
                f(r0)?,
                f(r1)?,
            ))
        })
        .collect::<Result<_, std::num::ParseFloatError>>()?;
    let reader = Reader::open(&dir.join("salida_modelo.laz"))?;
    let mut n = 0usize;
    let mut worst = 0.0f64;
    reader.scan(|p| {
        n += 1;
        if !n.is_multiple_of(50) {
            return;
        }
        let q = [p.x, p.y, p.z];
        let best = segs
            .iter()
            .map(|(a, b, ra, rb)| {
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                let f = (((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1] + (q[2] - a[2]) * ab[2])
                    / l2.max(1e-12))
                .clamp(0.0, 1.0);
                let c = [a[0] + ab[0] * f, a[1] + ab[1] * f, a[2] + ab[2] * f];
                let d =
                    ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2) + (q[2] - c[2]).powi(2)).sqrt();
                (d - (ra + (rb - ra) * f)).abs()
            })
            .fold(f64::MAX, f64::min);
        worst = worst.max(best);
    })?;
    assert!(n > 1000, "{n} puntos");
    assert!(
        worst <= 0.01,
        "el punto más lejano está a {worst} m de los cilindros"
    );
    Ok(())
}

#[test]
fn a_cloud_without_tree_ids_names_the_tool_that_numbers_them() -> Out {
    let dir = work_dir("sin_ids")?;
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s
        .points
        .iter()
        .filter(|p| p.wood && p.tree == 1)
        .map(|p| p.xyz)
        .collect();
    let input = common::write_las("tlsvol_sin_ids", &xyz)?;
    let err = run(&job(&input, &dir)).err().ok_or("debía fallar")?;
    assert!(err.to_string().contains("tls-trees"), "{err}");
    let mut single = job(&input, &dir);
    single.single = true;
    single.axes = false;
    run(&single)?;
    Ok(())
}

#[test]
fn the_input_is_never_overwritten() -> Out {
    let dir = work_dir("entrada")?;
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s
        .points
        .iter()
        .filter(|p| p.wood && p.tree == 1)
        .map(|p| p.xyz)
        .collect();
    let input = common::write_las("tlsvol_entrada", &xyz)?;
    let before = std::fs::read(&input)?;
    let mut j = job(&input, &dir);
    j.single = true;
    j.output = input.clone();
    assert!(run(&j).is_err());
    assert_eq!(before, std::fs::read(&input)?);
    Ok(())
}

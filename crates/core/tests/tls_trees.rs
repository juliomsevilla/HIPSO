mod common;

use common::forest;
use hipso_core::las::Reader;
use hipso_core::tls::classify::{TILE_POINTS, TlsClassifyJob, run as classify};
use hipso_core::tls::trees::{TlsTreesJob, TreesParams, run};

type Out = Result<(), Box<dyn std::error::Error>>;

fn tmp(name: &str, ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("hipso_trees_{name}_{}.{ext}", std::process::id()))
}

fn classified(
    name: &str,
    s: &forest::SynthScene,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let xyz: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let input = common::write_las(&format!("trees_{name}"), &xyz)?;
    let out = tmp(&format!("{name}_cls"), "laz");
    classify(&TlsClassifyJob {
        input,
        output: out.clone(),
        voxel: 0.02,
        ground_only: false,
        keep_ground: false,
        tile_points: TILE_POINTS,
    })?;
    Ok(out)
}

fn job(input: &std::path::Path, name: &str, params: TreesParams) -> TlsTreesJob {
    TlsTreesJob {
        input: input.to_path_buf(),
        output: tmp(name, "laz"),
        layer: tmp(name, "gpkg"),
        params,
    }
}

fn ids(path: &std::path::Path) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
    let r = Reader::open(path)?;
    let f = r.extra_field("treeID").ok_or("falta treeID")?;
    let rec_len = usize::from(r.header.record_len);
    let mut out = Vec::new();
    r.scan_raw(|bytes| {
        for rec in bytes.chunks_exact(rec_len) {
            out.push(f.get(rec).unwrap_or(0.0) as u32);
        }
        Ok(())
    })?;
    Ok(out)
}

fn same_partition(a: &[u32], b: &[u32]) -> bool {
    let mut map = std::collections::HashMap::new();
    a.iter()
        .zip(b)
        .filter(|(x, _)| **x != 0)
        .all(|(x, y)| *map.entry(*x).or_insert(*y) == *y)
}

#[test]
fn numbers_every_tree_once_and_tiles_agree() -> Out {
    let s = forest::clean();
    let input = classified("nueve", &s)?;
    let whole = job(&input, "entera", TreesParams::default());
    let msg = run(&whole)?;
    let a = ids(&whole.output)?;
    assert_eq!(a.len(), s.points.len());
    let n = a.iter().copied().max().unwrap_or(0);
    assert_eq!(n, 9, "{msg}");

    let tiled = job(
        &input,
        "teselas",
        TreesParams {
            tile: 10.0,
            buffer: 12.0,
            whole_points: 0,
            ..TreesParams::default()
        },
    );
    run(&tiled)?;
    let b = ids(&tiled.output)?;
    assert_eq!(b.iter().copied().max().unwrap_or(0), 9);
    assert!(same_partition(&a, &b), "las teselas reparten distinto");
    Ok(())
}

#[test]
fn needs_a_classified_cloud() -> Out {
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let input = common::write_las("trees_sin", &xyz)?;
    let err = run(&job(&input, "sin", TreesParams::default()))
        .err()
        .ok_or("debía fallar")?;
    assert!(err.to_string().contains("tls-classify"), "{err}");
    Ok(())
}

#[test]
fn a_plot_without_trees_gives_an_empty_layer() -> Out {
    let s = forest::scene(&[], &forest::ScanParams::default());
    let input = classified("vacia", &s)?;
    let j = job(&input, "vacia", TreesParams::default());
    let m = run(&j)?;
    assert!(m.contains("ningún árbol"), "{m}");
    assert!(ids(&j.output)?.iter().all(|&t| t == 0));
    Ok(())
}

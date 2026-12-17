mod common;

use common::forest;
use hipso_core::las::Reader;
use hipso_core::tls::classify::{TlsClassifyJob, run};

type Out = Result<(), Box<dyn std::error::Error>>;

fn job(input: &std::path::Path, name: &str) -> TlsClassifyJob {
    TlsClassifyJob {
        input: input.to_path_buf(),
        output: std::env::temp_dir()
            .join(format!("hipso_clases_{name}_{}.laz", std::process::id())),
        voxel: 0.02,
        ground_only: false,
        keep_ground: false,
        tile_points: hipso_core::tls::classify::TILE_POINTS,
    }
}

fn read(path: &std::path::Path) -> Result<Vec<([f64; 3], u8, f64)>, Box<dyn std::error::Error>> {
    let r = Reader::open(path)?;
    let field = r.extra_field("altura").ok_or("falta altura")?;
    let rec_len = usize::from(r.header.record_len);
    let mut out = Vec::new();
    r.scan_raw(|bytes| {
        for rec in bytes.chunks_exact(rec_len) {
            if let Some(p) = r.decode(rec) {
                out.push(([p.x, p.y, p.z], p.class, field.get(rec).unwrap_or(f64::NAN)));
            }
        }
        Ok(())
    })?;
    Ok(out)
}

#[test]
fn points_keep_their_order_and_height_is_replaced() -> Out {
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let input = common::write_las("tlscls", &xyz)?;
    let first = job(&input, "uno");
    run(&first)?;
    let out = read(&first.output)?;
    assert_eq!(out.len(), xyz.len());
    for (o, p) in out.iter().zip(&xyz) {
        for d in 0..3 {
            assert!((o.0[d] - p[d]).abs() < 1.5e-3, "la Z o la posición cambió");
        }
    }
    // la salida ya tiene altura: otra pasada la sustituye sin añadir un segundo atributo
    let second = job(&first.output, "dos");
    run(&second)?;
    let again = read(&second.output)?;
    assert_eq!(again.len(), out.len());
    assert_eq!(
        Reader::open(&first.output)?.header.record_len,
        Reader::open(&second.output)?.header.record_len
    );
    Ok(())
}

#[test]
fn ground_and_wood_get_their_classes() -> Out {
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let input = common::write_las("tlscls_clases", &xyz)?;
    let j = job(&input, "clases");
    run(&j)?;
    let out = read(&j.output)?;
    let share = |keep: &dyn Fn(usize) -> bool, class: u8| {
        let ids: Vec<usize> = (0..out.len()).filter(|&i| keep(i)).collect();
        ids.iter().filter(|&&i| out[i].1 == class).count() as f64 / ids.len() as f64
    };
    let ground = share(&|i| s.points[i].tree == 0, 2);
    let wood = share(&|i| s.points[i].wood, 65);
    assert!(ground >= 0.95, "suelo {ground}");
    assert!(wood >= 0.85, "madera {wood}");
    Ok(())
}

#[test]
fn tiles_give_the_same_classes_as_one_piece() -> Out {
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let input = common::write_las("tlscls_teselas", &xyz)?;
    let whole = job(&input, "entera");
    run(&whole)?;
    let mut split = job(&input, "teselas");
    split.tile_points = (xyz.len() / 4) as u64;
    run(&split)?;
    let (a, b) = (read(&whole.output)?, read(&split.output)?);
    assert_eq!(a.len(), b.len());
    let differ = a.iter().zip(&b).filter(|(x, y)| x.1 != y.1).count();
    assert!(
        differ as f64 <= 0.01 * a.len() as f64,
        "{differ} de {} puntos cambian de clase",
        a.len()
    );
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.0, y.0, "el orden o la posición cambian");
    }
    Ok(())
}

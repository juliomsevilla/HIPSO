//! Registro con puntos de control: se recupera un movimiento conocido (con y sin escala), no se da
//! nunca un espejo, valen puntos coplanares, y el ajuste de nubes parte de ese movimiento.

mod common;

use common::{terrain_points, write_las};
use hipso_core::Result;
use hipso_core::cloudtools::{FitParams, FitReport, fit_cloud};
use hipso_core::las::Reader;
use std::path::PathBuf;

/// Giro de `deg` grados alrededor de z, luego de `deg / 2` alrededor de x, la escala `s` y `t`.
fn motion(p: [f64; 3], deg: f64, s: f64, t: [f64; 3]) -> [f64; 3] {
    let (sz, cz) = deg.to_radians().sin_cos();
    let (sx, cx) = (deg / 2.0).to_radians().sin_cos();
    let a = [cz * p[0] - sz * p[1], sz * p[0] + cz * p[1], p[2]];
    let b = [a[0], cx * a[1] - sx * a[2], sx * a[1] + cx * a[2]];
    [s * b[0] + t[0], s * b[1] + t[1], s * b[2] + t[2]]
}

fn tag(name: &str) -> String {
    format!("{name}_{}", std::process::id())
}

fn csv(name: &str, rows: &[([f64; 3], [f64; 3])]) -> Result<PathBuf> {
    let mut t = String::from("x,y,z,x_ref,y_ref,z_ref\n");
    for (a, b) in rows {
        t += &format!("{},{},{},{},{},{}\n", a[0], a[1], a[2], b[0], b[1], b[2]);
    }
    let p = std::env::temp_dir().join(format!("hipso_{}.csv", tag(name)));
    std::fs::write(&p, t)?;
    Ok(p)
}

fn read(path: &std::path::Path) -> Result<Vec<[f64; 3]>> {
    let mut v = Vec::new();
    Reader::open(path)?.scan(|q| v.push([q.x, q.y, q.z]))?;
    Ok(v)
}

/// Mueve la nube `src` con los puntos de control `rows`; devuelve el informe y la nube resultante.
fn fit(
    name: &str,
    src: &[[f64; 3]],
    rows: &[([f64; 3], [f64; 3])],
    scale: bool,
) -> Result<(FitReport, Vec<[f64; 3]>)> {
    let input = write_las(&tag(name), src)?;
    let table = csv(name, rows)?;
    let out = std::env::temp_dir().join(format!("hipso_{}_out.las", tag(name)));
    let rep = fit_cloud(
        &[],
        &input,
        &out,
        &FitParams {
            pairs: Some(table.clone()),
            scale,
            ..FitParams::default()
        },
    );
    let pts = rep.is_ok().then(|| read(&out)).transpose()?.unwrap_or_default();
    for f in [input, table, out] {
        let _ = std::fs::remove_file(f);
    }
    Ok((rep?, pts))
}

const CUBE: [[f64; 3]; 6] = [
    [0.0, 0.0, 0.0],
    [40.0, 0.0, 3.0],
    [0.0, 30.0, 8.0],
    [40.0, 30.0, 1.0],
    [20.0, 15.0, 12.0],
    [5.0, 25.0, 2.0],
];

#[test]
fn recovers_a_known_motion_with_scale() -> Result<()> {
    let t = [500_100.0, 4_200_050.0, 20.0];
    let rows: Vec<_> = CUBE.iter().map(|p| (*p, motion(*p, 25.0, 1.3, t))).collect();
    let (rep, out) = fit("pairs_known", &CUBE, &rows, true)?;
    let c = rep.control.clone().expect("informe de control");
    assert!(c.rms < 2e-3, "{c:?}");
    assert!((rep.scale - 1.3).abs() < 1e-6, "{rep:?}");
    for (p, o) in CUBE.iter().zip(&out) {
        let want = motion(*p, 25.0, 1.3, t);
        assert!((0..3).all(|k| (o[k] - want[k]).abs() < 2e-3), "{o:?} {want:?}");
    }
    // sin pedir escala, el factor se queda en 1
    let (rep, _) = fit("pairs_noscale", &CUBE, &rows, false)?;
    assert!((rep.scale - 1.0).abs() < 1e-9, "{rep:?}");
    Ok(())
}

#[test]
fn never_returns_a_mirror() -> Result<()> {
    let rows: Vec<_> = CUBE.iter().map(|p| (*p, [-p[0], p[1], p[2]])).collect();
    let (rep, out) = fit("pairs_mirror", &CUBE, &rows, false)?;
    assert!(rep.control.clone().expect("informe de control").rms > 1.0, "un espejo no se alcanza con un giro");
    let det = |q: &[[f64; 3]]| {
        let e = |i: usize| [q[i][0] - q[0][0], q[i][1] - q[0][1], q[i][2] - q[0][2]];
        let (a, b, c) = (e(1), e(2), e(4));
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    assert!(det(&CUBE) * det(&out) > 0.0, "la orientación se invirtió");
    Ok(())
}

#[test]
fn coplanar_points_are_enough() -> Result<()> {
    let flat = [[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 20.0, 0.0], [0.0, 20.0, 0.0]];
    let t = [10.0, -5.0, 2.0];
    let rows: Vec<_> = flat.iter().map(|p| (*p, motion(*p, 30.0, 1.0, t))).collect();
    let (rep, out) = fit("pairs_flat", &flat, &rows, false)?;
    assert!(rep.control.clone().expect("informe de control").rms < 2e-3, "{rep:?}");
    for (p, o) in flat.iter().zip(&out) {
        let want = motion(*p, 30.0, 1.0, t);
        assert!((0..3).all(|k| (o[k] - want[k]).abs() < 2e-3), "{o:?} {want:?}");
    }
    Ok(())
}

#[test]
fn too_few_or_aligned_points_are_refused() {
    let two: Vec<_> = CUBE[..2].iter().map(|p| (*p, *p)).collect();
    assert!(fit("pairs_two", &CUBE, &two, false).is_err());
    let line = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [35.0, 0.0, 0.0]];
    let rows: Vec<_> = line.iter().map(|p| (*p, *p)).collect();
    assert!(fit("pairs_line", &CUBE, &rows, false).is_err());
}

#[test]
fn the_worst_pair_is_the_misplaced_one() -> Result<()> {
    let t = [3.0, 4.0, 0.5];
    let mut rows: Vec<_> = CUBE.iter().map(|p| (*p, motion(*p, 5.0, 1.0, t))).collect();
    rows[3].1[0] += 0.6;
    let (rep, _) = fit("pairs_noise", &CUBE, &rows, false)?;
    let c = rep.control.clone().expect("informe de control");
    assert_eq!(c.worst, 4, "{c:?}");
    assert!(c.worst_residual > 0.3, "{c:?}");
    Ok(())
}

#[test]
fn control_points_start_the_cloud_fit_far_from_the_reference() -> Result<()> {
    let far = [14.0, -11.0, 1.0];
    let src: Vec<[f64; 3]> = terrain_points(56.0, 0.25, 2)
        .into_iter()
        .map(|p| [p[0] + far[0], p[1] + far[1], p[2] + far[2]])
        .collect();
    // tres dianas medidas con 5 cm de error
    let rows: Vec<_> = [[20.0, 5.0, 0.0], [40.0, 10.0, 0.0], [30.0, 30.0, 0.0]]
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let a = [p[0] + far[0], p[1] + far[1], p[2] + far[2]];
            (a, [p[0] + 0.05 * k as f64, p[1] - 0.05, p[2] + 0.05])
        })
        .collect();
    let reference = write_las(&tag("pairs_icp_ref"), &terrain_points(60.0, 0.25, 1))?;
    let input = write_las(&tag("pairs_icp"), &src)?;
    let table = csv("pairs_icp", &rows)?;
    let out = std::env::temp_dir().join(format!("hipso_{}_out.las", tag("pairs_icp")));
    let rep = fit_cloud(
        std::slice::from_ref(&reference),
        &input,
        &out,
        &FitParams {
            thin: 0.25,
            max_xy: 2.0,
            max_z: 1.5,
            max_iter: 60,
            stop_dist: 0.001,
            plane: true,
            pairs: Some(table.clone()),
            ..FitParams::default()
        },
    );
    for f in [reference, input, table, out] {
        let _ = std::fs::remove_file(f);
    }
    let rep = rep?;
    let e = (0..3).map(|k| (rep.shift[k] + far[k]).powi(2)).sum::<f64>().sqrt();
    assert!(e < 0.15, "error {e} {rep:?}");
    assert!(rep.pairs > 1000, "{rep:?}");
    Ok(())
}

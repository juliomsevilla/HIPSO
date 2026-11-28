//! De una nube LAS a una escena de Gaussian Splatting, en memoria y en un archivo `.splat`.

mod common;

use common::write_las;
use hipso_core::export::{splat_cloud, splat_scene};
use hipso_core::filter::Filter;
use hipso_core::splat;

/// Un plano de 30 × 30 puntos separados 0,5 m, en coordenadas de mapa.
fn plane() -> Vec<[f64; 3]> {
    let mut pts = Vec::new();
    for i in 0..30 {
        for j in 0..30 {
            pts.push([
                500_000.0 + f64::from(i) * 0.5,
                450_000.0 + f64::from(j) * 0.5,
                100.0 + f64::from(i + j) * 0.02,
            ]);
        }
    }
    pts
}

#[test]
fn una_nube_se_convierte_en_escena_sin_archivo() {
    let las = write_las("splat_cloud_a.las", &plane()).unwrap();
    let (cloud, taken, total) = splat_cloud(&las).unwrap();
    assert_eq!((taken, total, cloud.len()), (900, 900, 900));
    // el radio sigue al espaciado de 0,5 m: σ ≈ 0,45 m, σ² ≈ 0,2
    let var = cloud.splats[450].cov[0];
    assert!((0.1..0.35).contains(&var), "σ² = {var}");
    // la extensión se conserva al decímetro pese a las coordenadas de mapa (14,5 m de ancho)
    let width = cloud.bounds[1][0] - cloud.bounds[0][0];
    assert!((width - 14.5).abs() < 0.05, "ancho {width}");
    // sin color en el archivo: la rampa de elevación da colores distintos arriba y abajo
    let colours: std::collections::HashSet<[u8; 3]> = cloud
        .splats
        .iter()
        .map(|s| [s.rgba[0], s.rgba[1], s.rgba[2]])
        .collect();
    assert!(colours.len() > 10);
    let _ = std::fs::remove_file(las);
}

#[test]
fn la_escena_de_un_archivo_y_la_de_memoria_coinciden() {
    let las = write_las("splat_cloud_b.las", &plane()).unwrap();
    let out = std::env::temp_dir().join(format!("hipso_{}_b.splat", std::process::id()));
    let done = splat_scene(&las, &out, &Filter::default(), None).unwrap();
    assert_eq!(done.points, 900);
    let from_file = splat::read(&out).unwrap();
    let (from_memory, _, _) = splat_cloud(&las).unwrap();
    assert_eq!(from_file.len(), from_memory.len());
    let (a, b) = (&from_file.splats[123], &from_memory.splats[123]);
    assert!(a.pos.iter().zip(b.pos).all(|(x, y)| (x - y).abs() < 1e-4));
    assert!((a.cov[0] - b.cov[0]).abs() < 1e-3 * b.cov[0]);
    let _ = std::fs::remove_file(las);
    let _ = std::fs::remove_file(out);
}

/// Mide la conversión de una nube real: `HIPSO_SPLAT_CLOUD=ruta cargo test --release -p hipso-core
/// --test splat_cloud mide -- --ignored --nocapture`.
#[test]
#[ignore = "necesita una nube real"]
fn mide_la_conversion_de_una_nube_real() {
    let Ok(path) = std::env::var("HIPSO_SPLAT_CLOUD") else {
        return;
    };
    let t = std::time::Instant::now();
    let (cloud, taken, total) = splat_cloud(std::path::Path::new(&path)).unwrap();
    eprintln!(
        "{taken} de {total} puntos → {} gaussianas en {:?}",
        cloud.len(),
        t.elapsed()
    );
}

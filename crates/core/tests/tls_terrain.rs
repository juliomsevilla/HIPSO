mod common;

use common::forest::{self, ground_z};
use hipso_core::tls::terrain::{GroundParams, GroundSource, ground, low_noise};

type Out = Result<(), Box<dyn std::error::Error>>;

#[test]
fn on_a_slope_the_ground_is_within_three_centimetres() -> Out {
    let s = forest::slope();
    let pts: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let g = ground(&pts, &[], &GroundParams::default())?;
    assert_eq!(g.source, GroundSource::Filtered);
    let (mut sum, mut worst, mut n) = (0.0f64, 0.0f64, 0usize);
    for ix in -10..=10 {
        for iy in -10..=10 {
            let (x, y) = (f64::from(ix), f64::from(iy));
            let e = g.level(x, y) - ground_z(x, y, 0.4);
            sum += e * e;
            worst = worst.max(e.abs());
            n += 1;
        }
    }
    let rmse = (sum / n as f64).sqrt();
    assert!(rmse <= 0.03 && worst <= 0.10, "rmse {rmse}, máximo {worst}");
    Ok(())
}

#[test]
fn low_noise_is_found_without_touching_the_rest() -> Out {
    let s = forest::low_noise();
    let pts: Vec<[f64; 3]> = s.points.iter().map(|p| p.xyz).collect();
    let flags = low_noise(&pts, &GroundParams::default());
    let (mut noise, mut hit, mut rest, mut wrong) = (0usize, 0usize, 0usize, 0usize);
    for (p, f) in s.points.iter().zip(&flags) {
        let is_noise = p.tree == 0 && p.xyz[2] < ground_z(p.xyz[0], p.xyz[1], 0.0) - 0.5;
        if is_noise {
            noise += 1;
            hit += usize::from(*f);
        } else {
            rest += 1;
            wrong += usize::from(*f);
        }
    }
    assert!(noise > 20);
    assert!(hit as f64 >= 0.99 * noise as f64, "{hit} de {noise}");
    assert!(wrong as f64 <= 0.001 * rest as f64, "{wrong} de {rest}");
    Ok(())
}

#[test]
fn an_isolated_tree_without_ground_assumes_a_plane() -> Out {
    let s = forest::clean();
    let pts: Vec<[f64; 3]> = s
        .points
        .iter()
        .filter(|p| p.tree == 1 && p.wood)
        .map(|p| p.xyz)
        .collect();
    let g = ground(&pts, &[], &GroundParams::default())?;
    assert_eq!(g.source, GroundSource::Assumed);
    let low = pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    let level = g.level(pts[0][0], pts[0][1]);
    assert!((level - low).abs() < 1e-3, "{level} frente a {low}");
    Ok(())
}

#[test]
fn the_crown_of_a_tree_without_ground_is_not_ground() -> Out {
    let s = forest::clean();
    let pts: Vec<[f64; 3]> = s
        .points
        .iter()
        .filter(|p| p.tree == 5)
        .map(|p| p.xyz)
        .collect();
    let g = ground(&pts, &[], &GroundParams::default())?;
    let top = pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    let low = pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    let crown = pts.iter().find(|p| p[2] > top - 2.0).ok_or("sin copa")?;
    assert!(
        g.level(crown[0], crown[1]) < low + 1.0,
        "el suelo sube a {} bajo la copa",
        g.level(crown[0], crown[1])
    );
    Ok(())
}

mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::geom3::frame;
use hipso_core::tls::section::{Grade, SectionParams, Shape, fit_section, project};

type Out = Result<(), Box<dyn std::error::Error>>;

/// Ajusta la sección del árbol `i` (desde 0) a 1,3 m perpendicular a su eje verdadero.
fn section_of(s: &SynthScene, i: usize) -> Option<hipso_core::tls::section::Fit> {
    let t = &s.trees[i];
    let c = t.axis_at(1.3);
    let a = t.lean_deg.to_radians();
    let az = t.lean_azimuth.to_radians();
    let axis = [a.sin() * az.cos(), a.sin() * az.sin(), a.cos()];
    let f = frame([c[0], c[1], 1.3 + ground_z(c[0], c[1], 0.0)], axis);
    let pts: Vec<[f32; 3]> = s
        .points
        .iter()
        .filter(|p| p.tree == i as u32 + 1 && p.wood)
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect();
    let flat = project(&pts, &f, 0.05);
    fit_section(&flat, None, &SectionParams::default())
}

#[test]
fn a_leaning_stem_keeps_its_diameter() -> Out {
    let s = forest::leaning();
    for i in 0..9 {
        let fit = section_of(&s, i).ok_or("sin ajuste")?;
        let truth = s.truth[i].dbh;
        assert!(
            (2.0 * fit.r - truth).abs() <= 0.005,
            "árbol {i}: {} frente a {truth}",
            2.0 * fit.r
        );
    }
    Ok(())
}

#[test]
fn an_oval_stem_gets_its_equal_area_circle() -> Out {
    // el árbol de 10 cm queda fuera: la tolerancia mínima de 1,5 cm es el 30 % de su radio y el
    // círculo absorbe la elipse (error del 4 %)
    let s = forest::oval();
    for i in 1..9 {
        let fit = section_of(&s, i).ok_or("sin ajuste")?;
        let truth = s.truth[i].dbh * 0.75f64.sqrt();
        assert!(
            ((2.0 * fit.r - truth) / truth).abs() <= 0.02,
            "árbol {i}: {} frente a {truth}",
            2.0 * fit.r
        );
    }
    Ok(())
}

#[test]
fn a_noisy_circle_stays_a_circle() {
    let mut circles = 0;
    for seed in 0..100u64 {
        let mut st = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut rnd = || {
            st = st
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (st >> 11) as f64 / (1u64 << 53) as f64
        };
        let pts: Vec<[f32; 2]> = (0..300)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 300.0;
                let g = (-2.0 * rnd().max(1e-12).ln()).sqrt()
                    * (std::f64::consts::TAU * rnd()).cos()
                    * 0.01;
                [((0.15 + g) * a.cos()) as f32, ((0.15 + g) * a.sin()) as f32]
            })
            .collect();
        if let Some(f) = fit_section(&pts, None, &SectionParams::default()) {
            circles += usize::from(f.shape == Shape::Circle);
        }
    }
    assert!(circles >= 95, "{circles} círculos de 100");
}

#[test]
fn half_an_arc_is_never_good() -> Out {
    let s = forest::one_sided();
    for i in 0..9 {
        if let Some(f) = section_of(&s, i) {
            assert_ne!(f.grade, Grade::Good, "árbol {i}");
        }
    }
    Ok(())
}

#[test]
fn a_wall_is_not_a_stem() {
    let pts: Vec<[f32; 2]> = (0..200).map(|k| [k as f32 * 0.01, 0.0]).collect();
    assert!(fit_section(&pts, None, &SectionParams::default()).is_none());
}

#[test]
fn a_cut_profile_still_gives_the_volume() -> Out {
    use hipso_core::tls::taper::{TaperPoint, fit_taper};
    let t = forest::SynthTree::new(0.0, 0.0, 0.35, 20.0);
    let truth = t.stem_volume();
    // solo se midió el 40 % inferior del tronco
    let pts: Vec<TaperPoint> = (0..24)
        .map(|k| 1.5 + 0.28 * k as f64)
        .filter(|h| *h < 8.0)
        .map(|h| TaperPoint {
            h,
            d: t.diameter(h),
            weight: 1.0,
        })
        .collect();
    let fit = fit_taper(&pts, 20.0).ok_or("sin ajuste")?;
    let n = 4000;
    let vol: f64 = (0..n)
        .map(|i| {
            std::f64::consts::PI * (fit.d((i as f64 + 0.5) * 20.0 / n as f64) / 2.0).powi(2) * 20.0
                / n as f64
        })
        .sum();
    assert!(
        ((vol - truth) / truth).abs() <= 0.08,
        "{vol} frente a {truth}"
    );
    Ok(())
}

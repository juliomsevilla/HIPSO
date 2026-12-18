mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::tls::seeds::{SeedKind, SeedParams, seeds};

type Out = Result<(), Box<dyn std::error::Error>>;

fn count(s: &SynthScene, p: &SeedParams) -> (usize, usize) {
    let wood: Vec<bool> = s.points.iter().map(|p| p.wood).collect();
    let pts: Vec<[f32; 3]> = s
        .points
        .iter()
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect();
    let height: Vec<f32> = s
        .points
        .iter()
        .map(|p| (p.xyz[2] - ground_z(p.xyz[0], p.xyz[1], 0.0)) as f32)
        .collect();
    let flow = vec![100.0f32; pts.len()];
    let found = seeds(&pts, &height, &wood, &flow, p);
    let stems = found.iter().filter(|x| x.kind == SeedKind::Stem).count();
    (stems, found.len())
}

#[test]
fn separate_trees_give_one_seed_each() -> Out {
    for (name, s) in [
        ("clean", forest::clean()),
        ("leaning", forest::leaning()),
        ("slope", forest::slope()),
        ("low_noise", forest::low_noise()),
        ("one_sided", forest::one_sided()),
    ] {
        let (stems, all) = count(&s, &SeedParams::default());
        assert_eq!((stems, all), (9, 9), "{name}");
    }
    Ok(())
}

#[test]
fn touching_and_forked_trunks_give_two() -> Out {
    for (name, s) in [
        ("touching", forest::touching()),
        ("fork_low", forest::fork_low()),
        ("fork_breast", forest::fork_breast()),
        ("hidden_base", forest::hidden_base()),
        ("big_and_small", forest::big_and_small()),
    ] {
        let (stems, _) = count(&s, &SeedParams::default());
        assert_eq!(stems, 2, "{name}");
    }
    Ok(())
}

#[test]
fn a_coppice_gives_four() -> Out {
    assert_eq!(count(&forest::coppice(), &SeedParams::default()).0, 4);
    Ok(())
}

#[test]
fn a_high_fork_is_one_seed_or_two_with_a_taller_stripe() -> Out {
    let s = forest::fork_high();
    let low = count(&s, &SeedParams::default()).0;
    assert!(low == 1 || low == 2, "{low}");
    Ok(())
}

#[test]
fn leaf_spheres_are_not_stems() -> Out {
    let mut s = 7u64;
    let mut next = move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((s >> 33) as f64) / (1u64 << 31) as f64
    };
    let mut pts = Vec::new();
    for k in 0..5 {
        let (cx, cy) = (f64::from(k) * 4.0, 0.0);
        for _ in 0..4000 {
            let (a, b) = (next() * std::f64::consts::TAU, next() * 2.0 - 1.0);
            let r = (1.0 - b * b).sqrt();
            pts.push([
                (cx + 0.5 * r * a.cos()) as f32,
                (cy + 0.5 * r * a.sin()) as f32,
                (1.0 + 0.5 * b) as f32,
            ]);
        }
    }
    let height: Vec<f32> = pts.iter().map(|p| p[2]).collect();
    let wood = vec![false; pts.len()];
    let flow = vec![100.0; pts.len()];
    assert!(seeds(&pts, &height, &wood, &flow, &SeedParams::default()).is_empty());
    Ok(())
}

#[test]
fn every_stem_seed_owns_points_and_ids_follow_x() -> Out {
    let s = forest::clean();
    let wood: Vec<bool> = s.points.iter().map(|p| p.wood).collect();
    let pts: Vec<[f32; 3]> = s
        .points
        .iter()
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect();
    let height: Vec<f32> = s
        .points
        .iter()
        .map(|p| (p.xyz[2] - ground_z(p.xyz[0], p.xyz[1], 0.0)) as f32)
        .collect();
    let flow = vec![100.0f32; pts.len()];
    let found = seeds(&pts, &height, &wood, &flow, &SeedParams::default());
    for (k, f) in found.iter().enumerate() {
        assert_eq!(f.id, k as u32 + 1);
        assert!(
            f.points.len() > 200,
            "semilla {} con {} puntos",
            f.id,
            f.points.len()
        );
    }
    let xs: Vec<f32> = found.iter().map(|f| f.rings[0].center[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1] + 0.5));
    Ok(())
}

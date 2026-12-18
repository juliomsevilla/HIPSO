mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::knn::KdTree;
use hipso_core::tls::wood::{WoodParams, wood};

type Out = Result<(), Box<dyn std::error::Error>>;

fn run(s: &SynthScene) -> (Vec<bool>, Vec<bool>) {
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
    let tree = KdTree::new(&pts);
    let w = wood(&pts, &height, &tree, &WoodParams::default());
    (w.is_wood, s.points.iter().map(|p| p.wood).collect())
}

fn scores(found: &[bool], truth: &[bool]) -> (f64, f64) {
    let hit = found.iter().zip(truth).filter(|(f, t)| **f && **t).count() as f64;
    let found_n = found.iter().filter(|f| **f).count() as f64;
    let truth_n = truth.iter().filter(|t| **t).count() as f64;
    (hit / truth_n, hit / found_n.max(1.0))
}

#[test]
fn in_clean_and_crowns_the_wood_is_found() -> Out {
    for (name, s) in [("clean", forest::clean()), ("crowns", forest::crowns())] {
        let (found, truth) = run(&s);
        let (recall, precision) = scores(&found, &truth);
        assert!(recall >= 0.90, "{name}: exhaustividad {recall}");
        assert!(precision >= 0.85, "{name}: precisión {precision}");
    }
    Ok(())
}

#[test]
fn random_points_are_almost_never_wood() -> Out {
    let mut s = 12345u64;
    let mut next = move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((s >> 33) as f64) / (1u64 << 31) as f64
    };
    let pts: Vec<[f32; 3]> = (0..20000)
        .map(|_| {
            [
                (next() * 10.0) as f32,
                (next() * 10.0) as f32,
                (next() * 10.0) as f32,
            ]
        })
        .collect();
    let height: Vec<f32> = pts.iter().map(|p| p[2]).collect();
    let tree = KdTree::new(&pts);
    let w = wood(&pts, &height, &tree, &WoodParams::default());
    let share = w.is_wood.iter().filter(|x| **x).count() as f64 / pts.len() as f64;
    assert!(share <= 0.05, "{share}");
    Ok(())
}

#[test]
fn without_leaves_nearly_every_point_is_wood() -> Out {
    let mut s = forest::clean();
    s.points.retain(|p| p.wood);
    let (found, _) = run(&s);
    let share = found.iter().filter(|f| **f).count() as f64 / found.len() as f64;
    assert!(share >= 0.97, "{share}");
    Ok(())
}

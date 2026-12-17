mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::knn::KdTree;
use hipso_core::tls::radii::{NodeRadius, RadiusParams, RadiusSource, radii};
use hipso_core::tls::skeleton::{Skeleton, SkeletonParams, skeleton};

type Out = Result<(), Box<dyn std::error::Error>>;

struct Built {
    pts: Vec<[f32; 3]>,
    sk: Skeleton,
    top: f64,
}

fn build(s: &SynthScene, tree: u32) -> Result<Built, Box<dyn std::error::Error>> {
    let pts: Vec<[f32; 3]> = s
        .points
        .iter()
        .filter(|p| p.tree == tree && p.wood)
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect();
    let low = pts.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
    let base: Vec<u32> = (0..pts.len() as u32)
        .filter(|&i| pts[i as usize][2] < low + 0.03)
        .collect();
    let sk = skeleton(&pts, &base, &SkeletonParams::default()).ok_or("sin esqueleto")?;
    let top = f64::from(pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
    Ok(Built { pts, sk, top })
}

fn trunk(sk: &Skeleton) -> Vec<usize> {
    (0..sk.nodes.len())
        .filter(|&i| sk.nodes[i].axis == 1)
        .collect()
}

/// Radio a `s` metros a lo largo del eje desde la base, interpolado entre nodos.
fn radius_at(sk: &Skeleton, r: &[NodeRadius], s: f64) -> Option<f64> {
    let t = trunk(sk);
    let mut acc = 0.0;
    for w in t.windows(2) {
        let (a, b) = (sk.nodes[w[0]].p, sk.nodes[w[1]].p);
        let l = (0..3).map(|d| (a[d] - b[d]).powi(2)).sum::<f64>().sqrt();
        if acc + l >= s {
            let f = (s - acc) / l;
            return Some(f64::from(r[w[0]].r) * (1.0 - f) + f64::from(r[w[1]].r) * f);
        }
        acc += l;
    }
    None
}

fn rmse(scene: &SynthScene) -> Result<f64, Box<dyn std::error::Error>> {
    let mut sse = 0.0;
    for (i, t) in scene.trees.iter().enumerate() {
        let b = build(scene, i as u32 + 1)?;
        let tree = KdTree::new(&b.pts);
        let r = radii(&b.sk, &b.pts, &tree, b.top, &RadiusParams::default());
        let got = 2.0 * radius_at(&b.sk, &r, 1.3).ok_or("sin radio a 1,3 m")?;
        let truth = t.diameter(1.3 * t.lean_deg.to_radians().cos());
        sse += (got - truth).powi(2);
    }
    Ok((sse / scene.trees.len() as f64).sqrt())
}

#[test]
fn in_clean_the_breast_diameter_is_within_half_a_centimetre() -> Out {
    let e = rmse(&forest::clean())?;
    assert!(e <= 0.005, "RMSE {e}");
    Ok(())
}

#[test]
fn in_leaning_the_breast_diameter_is_within_seven_millimetres() -> Out {
    let e = rmse(&forest::leaning())?;
    assert!(e <= 0.007, "RMSE {e}");
    Ok(())
}

fn stem_volume(sk: &Skeleton, r: &[NodeRadius]) -> f64 {
    trunk(sk)
        .windows(2)
        .map(|w| {
            let (a, b) = (sk.nodes[w[0]].p, sk.nodes[w[1]].p);
            let l = (0..3).map(|d| (a[d] - b[d]).powi(2)).sum::<f64>().sqrt();
            let (r1, r2) = (f64::from(r[w[0]].r), f64::from(r[w[1]].r));
            std::f64::consts::PI * l / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
        })
        .sum()
}

#[test]
fn with_most_nodes_unmeasured_the_stem_volume_holds() -> Out {
    let s = forest::clean();
    let b = build(&s, 5)?;
    // se quitan los puntos de bandas de altura que suman el 60 %
    let base = b.sk.nodes[0].p[2];
    let kept: Vec<[f32; 3]> = b
        .pts
        .iter()
        .copied()
        .filter(|p| ((f64::from(p[2]) - base) % 2.0) < 0.8)
        .collect();
    let tree = KdTree::new(&kept);
    let r = radii(&b.sk, &kept, &tree, b.top, &RadiusParams::default());
    let measured = r
        .iter()
        .filter(|x| x.source == RadiusSource::Measured || x.source == RadiusSource::Smoothed)
        .count();
    assert!(
        measured * 10 < r.len() * 6,
        "se midió demasiado: {measured} de {}",
        r.len()
    );
    let truth = s.truth[4].stem_volume;
    let v = stem_volume(&b.sk, &r);
    assert!(((v - truth) / truth).abs() <= 0.08, "{v} frente a {truth}");
    Ok(())
}

#[test]
fn above_breast_height_the_radius_never_grows_towards_the_tip() -> Out {
    let s = forest::clean();
    for i in 0..9 {
        let b = build(&s, i + 1)?;
        let tree = KdTree::new(&b.pts);
        let r = radii(&b.sk, &b.pts, &tree, b.top, &RadiusParams::default());
        let base = b.sk.nodes[0].p[2];
        let up: Vec<f32> = trunk(&b.sk)
            .into_iter()
            .filter(|&n| b.sk.nodes[n].p[2] - base > 1.3)
            .map(|n| r[n].r)
            .collect();
        assert!(up.windows(2).all(|w| w[1] <= w[0] + 1e-6), "árbol {i}");
    }
    Ok(())
}

#[test]
fn without_measures_there_is_no_volume() -> Out {
    let s = forest::clean();
    let b = build(&s, 3)?;
    let far: Vec<[f32; 3]> = vec![[100.0, 100.0, 100.0]; 10];
    let tree = KdTree::new(&far);
    let r = radii(&b.sk, &far, &tree, b.top, &RadiusParams::default());
    assert!(r.iter().all(|x| x.r == 0.0));
    assert!(stem_volume(&b.sk, &r) == 0.0);
    let _ = ground_z(0.0, 0.0, 0.0);
    Ok(())
}

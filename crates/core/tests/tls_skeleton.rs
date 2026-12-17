mod common;

use common::forest::{self, ScanParams, SynthScene, SynthTree};
use hipso_core::knn::KdTree;
use hipso_core::pointgraph::NONE;
use hipso_core::tls::skeleton::{Skeleton, SkeletonParams, bridge_stem, skeleton};

/// Distancia del punto a la recta ajustada a los primeros nodos del eje `axis`: la inserción de una
/// rama es donde su recta corta al tronco, no donde caiga el primer anillo que la separa de él.
fn line_distance(sk: &Skeleton, axis: u32, at: [f64; 3]) -> f64 {
    let pts: Vec<[f64; 3]> = sk
        .nodes
        .iter()
        .filter(|n| n.axis == axis)
        .take(6)
        .map(|n| n.p)
        .collect();
    let (m, cov, _) = hipso_core::geom3::covariance(pts.iter().copied());
    let (_, d) = hipso_core::geom3::eigen(cov);
    let v = [at[0] - m[0], at[1] - m[1], at[2] - m[2]];
    let along = v[0] * d[0] + v[1] * d[1] + v[2] * d[2];
    let off = [
        v[0] - along * d[0],
        v[1] - along * d[1],
        v[2] - along * d[2],
    ];
    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt()
}

type Out = Result<(), Box<dyn std::error::Error>>;

fn wood(s: &SynthScene, tree: u32) -> Vec<[f32; 3]> {
    s.points
        .iter()
        .filter(|p| p.tree == tree && p.wood)
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect()
}

fn foot(pts: &[[f32; 3]]) -> Vec<u32> {
    let low = pts.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
    (0..pts.len() as u32)
        .filter(|&i| pts[i as usize][2] < low + 0.03)
        .collect()
}

fn build(
    trees: &[SynthTree],
    scan: &ScanParams,
) -> Result<(Vec<[f32; 3]>, Skeleton, f64), Box<dyn std::error::Error>> {
    let s = forest::scene(trees, scan);
    let pts = wood(&s, 1);
    let sk = skeleton(&pts, &foot(&pts), &SkeletonParams::default()).ok_or("sin esqueleto")?;
    let top = f64::from(pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
    Ok((pts, sk, top))
}

fn sound(sk: &Skeleton) {
    assert_eq!(sk.nodes[0].parent, NONE);
    for (i, n) in sk.nodes.iter().enumerate().skip(1) {
        assert!((n.parent as usize) < i, "el padre de {i} va después");
    }
    assert_eq!(sk.nodes.iter().filter(|n| n.parent == NONE).count(), 1);
}

#[test]
fn a_straight_pole_gives_one_axis_on_the_real_one() -> Out {
    let t = SynthTree::new(0.0, 0.0, 0.30, 14.0);
    let (_, sk, _) = build(std::slice::from_ref(&t), &ScanParams::default())?;
    sound(&sk);
    assert!(sk.nodes.iter().all(|n| n.axis == 1));
    for n in sk.nodes.iter().filter(|n| n.p[2] > 0.5 && n.p[2] < 12.0) {
        let c = t.axis_at(n.p[2] - common::forest::ground_z(0.0, 0.0, 0.0));
        assert!(
            (n.p[0] - c[0]).hypot(n.p[1] - c[1]) < 0.01,
            "nodo a z {}",
            n.p[2]
        );
    }
    Ok(())
}

#[test]
fn six_branches_give_six_axes_of_order_two() -> Out {
    let t = SynthTree::new(0.0, 0.0, 0.40, 16.0).crown(6, 0);
    let (_, sk, _) = build(std::slice::from_ref(&t), &ScanParams::default())?;
    sound(&sk);
    let mut axes: Vec<u32> = sk
        .nodes
        .iter()
        .filter(|n| n.order == 2)
        .map(|n| n.axis)
        .collect();
    axes.sort_unstable();
    axes.dedup();
    assert_eq!(axes.len(), 6, "{axes:?}");
    assert!(sk.nodes.iter().all(|n| n.order <= 2));
    let g = common::forest::ground_z(0.0, 0.0, 0.0);
    for b in 0..6 {
        let h = t.height * (0.4 + 0.5 * (b as f64 + 0.5) / 6.0);
        let c = t.axis_at(h);
        let at = [c[0], c[1], h + g];
        assert!(
            axes.iter().any(|&a| line_distance(&sk, a, at) < 0.15),
            "rama {b} sin inserción cerca"
        );
    }
    Ok(())
}

#[test]
fn a_gap_of_one_metre_is_bridged() -> Out {
    let t = SynthTree::new(0.0, 0.0, 0.30, 14.0);
    let scan = ScanParams {
        gaps: vec![(4.0, 5.0)],
        ..ScanParams::default()
    };
    let (pts, mut sk, top) = build(&[t], &scan)?;
    let before = sk.nodes.iter().map(|n| n.p[2]).fold(f64::MIN, f64::max);
    assert!(before < 5.0);
    let tree = KdTree::new(&pts);
    bridge_stem(&mut sk, &pts, &tree, top, &SkeletonParams::default());
    sound(&sk);
    assert!(sk.nodes.iter().any(|n| n.bridged));
    assert!(sk.nodes.iter().map(|n| n.p[2]).fold(f64::MIN, f64::max) > top - 1.5);
    Ok(())
}

#[test]
fn in_gappy_the_trunk_reaches_the_top() -> Out {
    let s = forest::gappy();
    let pts = wood(&s, 9);
    let sk = skeleton(&pts, &foot(&pts), &SkeletonParams::default()).ok_or("sin esqueleto")?;
    let mut sk = sk;
    let top = f64::from(pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
    let tree = KdTree::new(&pts);
    bridge_stem(&mut sk, &pts, &tree, top, &SkeletonParams::default());
    sound(&sk);
    let reach = sk.nodes.iter().map(|n| n.p[2]).fold(f64::MIN, f64::max);
    assert!(reach > top - 1.5, "llega a {reach} de {top}");
    Ok(())
}

#[test]
fn a_branch_at_45_degrees_after_the_gap_is_not_taken_for_the_stem() -> Out {
    let t = SynthTree::new(0.0, 0.0, 0.35, 14.0);
    let scan = ScanParams {
        gaps: vec![(4.0, 6.0)],
        ..ScanParams::default()
    };
    let s = forest::scene(&[t], &scan);
    let mut pts = wood(&s, 1);
    // una rama fina que sale a 45° justo tras el hueco
    let d = 0.707_f32;
    for k in 0..300 {
        let l = k as f32 * 0.01;
        for a in 0..12 {
            let ang = a as f32 * std::f32::consts::TAU / 12.0;
            pts.push([
                0.17 + d * l + 0.04 * ang.cos(),
                0.04 * ang.sin(),
                6.1 + d * l,
            ]);
        }
    }
    let mut sk = skeleton(&pts, &foot(&pts), &SkeletonParams::default()).ok_or("sin esqueleto")?;
    let tree = KdTree::new(&pts);
    bridge_stem(&mut sk, &pts, &tree, 14.0, &SkeletonParams::default());
    for n in sk.nodes.iter().filter(|n| n.axis == 1) {
        assert!(n.p[0].hypot(n.p[1]) < 0.3, "el eje 1 se desvía a {:?}", n.p);
    }
    Ok(())
}

#[test]
fn too_few_points_give_none() {
    let pts: Vec<[f32; 3]> = (0..40).map(|k| [0.0, 0.0, k as f32 * 0.01]).collect();
    assert!(skeleton(&pts, &[0], &SkeletonParams::default()).is_none());
}

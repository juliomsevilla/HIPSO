mod common;

use common::forest::{self, SynthScene};
use hipso_core::knn::KdTree;
use hipso_core::tls::model::TreeModel;
use hipso_core::tls::radii::{RadiusParams, radii};
use hipso_core::tls::skeleton::{SkeletonParams, bridge_stem, skeleton};

type Out = Result<(), Box<dyn std::error::Error>>;

fn model(s: &SynthScene, tree: u32, bridge: bool) -> Result<TreeModel, Box<dyn std::error::Error>> {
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
    let params = SkeletonParams::default();
    let mut sk = skeleton(&pts, &base, &params).ok_or("sin esqueleto")?;
    let top = f64::from(pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
    let tree_index = KdTree::new(&pts);
    if bridge {
        bridge_stem(&mut sk, &pts, &tree_index, top, &params);
    }
    let r = radii(&sk, &pts, &tree_index, top, &RadiusParams::default());
    Ok(TreeModel::new(tree, sk.nodes[0].p, sk, r, top, pts.len()))
}

#[test]
fn in_clean_the_total_volume_is_within_ten_percent() -> Out {
    let s = forest::clean();
    for i in 0..9 {
        let m = model(&s, i as u32 + 1, false)?;
        let truth = s.truth[i].stem_volume + s.truth[i].branch_volume;
        let v = m.volumes(0.07);
        assert!(
            ((v.total - truth) / truth).abs() <= 0.10,
            "árbol {i}: {} frente a {truth}",
            v.total
        );
        assert!(v.thick <= v.total && (v.total - v.stem - v.branches).abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn in_gappy_the_stem_volume_is_within_six_percent() -> Out {
    let s = forest::gappy();
    for i in [4usize, 6, 8] {
        let m = model(&s, i as u32 + 1, true)?;
        let truth = s.truth[i].stem_volume;
        let v = m.volumes(0.07);
        assert!(
            ((v.stem - truth) / truth).abs() <= 0.06,
            "árbol {i}: {} frente a {truth}",
            v.stem
        );
    }
    Ok(())
}

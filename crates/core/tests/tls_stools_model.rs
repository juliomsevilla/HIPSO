mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::knn::KdTree;
use hipso_core::tls::model::{Flag, TreeModel};
use hipso_core::tls::radii::{RadiusParams, radii};
use hipso_core::tls::skeleton::{SkeletonParams, skeleton};
use hipso_core::tls::stools::{split_stems, stools};

type Out = Result<(), Box<dyn std::error::Error>>;

fn model(s: &SynthScene, ids: &[u32]) -> Result<TreeModel, Box<dyn std::error::Error>> {
    model_where(s, ids, |_| true)
}

fn model_where(
    s: &SynthScene,
    ids: &[u32],
    keep: impl Fn(&[f64; 3]) -> bool,
) -> Result<TreeModel, Box<dyn std::error::Error>> {
    let pts: Vec<[f32; 3]> = s
        .points
        .iter()
        .filter(|p| ids.contains(&p.tree) && p.wood && keep(&p.xyz))
        .map(|p| [p.xyz[0] as f32, p.xyz[1] as f32, p.xyz[2] as f32])
        .collect();
    let low = pts.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
    let base: Vec<u32> = (0..pts.len() as u32)
        .filter(|&i| {
            let p = pts[i as usize];
            p[2] < ground_z(f64::from(p[0]), f64::from(p[1]), 0.0) as f32 + 0.05
                || p[2] < low + 0.03
        })
        .collect();
    let sk = skeleton(&pts, &base, &SkeletonParams::default()).ok_or("sin esqueleto")?;
    let top = f64::from(pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
    let tree = KdTree::new(&pts);
    let r = radii(&sk, &pts, &tree, top, &RadiusParams::default());
    Ok(TreeModel::new(ids[0], sk.nodes[0].p, sk, r, top, pts.len()))
}

fn total(trees: &[TreeModel]) -> f64 {
    trees
        .iter()
        .map(|t| t.volumes(0.07).total + t.stool.as_ref().map_or(0.0, |s| s.shared_volume))
        .sum()
}

fn dbhs(trees: &[TreeModel]) -> Vec<f64> {
    let mut d: Vec<f64> = trees.iter().filter_map(|t| t.dbh().map(|x| x.0)).collect();
    d.sort_by(f64::total_cmp);
    d
}

#[test]
fn a_coppice_is_four_trees_in_one_stool() -> Out {
    let s = forest::coppice();
    let ms: Vec<TreeModel> = (1..=4).map(|i| model(&s, &[i])).collect::<Result<_, _>>()?;
    let out = stools(ms, 0.6, 1.3);
    assert_eq!(out.len(), 4);
    let id = out[0].stool.as_ref().map(|s| s.id);
    assert!(id.is_some() && out.iter().all(|t| t.stool.as_ref().map(|s| s.id) == id));
    let mut truth: Vec<f64> = s.truth.iter().map(|t| t.dbh).collect();
    truth.sort_by(f64::total_cmp);
    for (g, t) in dbhs(&out).iter().zip(&truth) {
        assert!((g - t).abs() <= 0.01, "{g} frente a {t}");
    }
    let union: f64 = s.truth.iter().map(|t| t.stem_volume).sum();
    assert!(
        ((total(&out) - union) / union).abs() <= 0.06,
        "{} frente a {union}",
        total(&out)
    );
    Ok(())
}

fn fork_checks(s: &SynthScene) -> Out {
    let (a, b) = (model(s, &[1])?, model(s, &[2])?);
    let two = stools(vec![a, b], 0.6, 1.3);
    assert_eq!(two.len(), 2);
    assert!(two.iter().all(|t| t.stool.is_some()));
    let mut truth: Vec<f64> = s.truth.iter().map(|t| t.dbh).collect();
    truth.sort_by(f64::total_cmp);
    for (g, t) in dbhs(&two).iter().zip(&truth) {
        assert!((g - t).abs() <= 0.01, "{g} frente a {t}");
    }
    let union = s.unions.first().ok_or("sin unión")?.1;
    assert!(
        ((total(&two) - union) / union).abs() <= 0.06,
        "{} frente a {union}",
        total(&two)
    );

    // con un solo treeID sale lo mismo
    let one = split_stems(model(s, &[1, 2])?, 1.3);
    assert_eq!(one.len(), 2);
    for (g, t) in dbhs(&one).iter().zip(&truth) {
        assert!((g - t).abs() <= 0.01, "un treeID: {g} frente a {t}");
    }
    assert!(
        ((total(&one) - union) / union).abs() <= 0.06,
        "un treeID: {} frente a {union}",
        total(&one)
    );
    Ok(())
}

#[test]
fn a_low_fork_is_two_trees_with_the_base_counted_once() -> Out {
    fork_checks(&forest::fork_low())
}

#[test]
fn a_hidden_base_gives_the_same() -> Out {
    fork_checks(&forest::hidden_base())
}

#[test]
fn a_fork_at_breast_height_shifts_the_diameter() -> Out {
    let s = forest::fork_breast();
    let two = stools(vec![model(&s, &[1])?, model(&s, &[2])?], 0.6, 1.3);
    assert_eq!(two.len(), 2);
    assert!(two.iter().all(|t| t.flags.contains(&Flag::ShiftedDbh)));
    for (g, t) in dbhs(&two).iter().zip(s.truth.iter().map(|t| t.dbh)) {
        assert!((g - t).abs() <= 0.015, "{g} frente a {t}");
    }
    Ok(())
}

#[test]
fn a_high_fork_is_one_forked_tree() -> Out {
    let s = forest::fork_high();
    let t = split_stems(model(&s, &[1, 2, 3])?, 1.3);
    assert_eq!(t.len(), 1);
    assert!(t[0].flags.contains(&Flag::Forked));
    let d = t[0].dbh().ok_or("sin diámetro")?.0;
    assert!((d - s.truth[0].dbh).abs() <= 0.01, "{d}");
    Ok(())
}

#[test]
fn a_small_sprout_beside_a_big_trunk_stays_apart() -> Out {
    let s = forest::big_and_small();
    let out = stools(vec![model(&s, &[1])?, model(&s, &[2])?], 0.6, 1.3);
    assert_eq!(out.len(), 2);
    let big = out
        .iter()
        .filter_map(|t| t.dbh())
        .map(|d| d.0)
        .fold(0.0, f64::max);
    assert!((big - s.truth[0].dbh).abs() <= 0.01, "{big}");
    Ok(())
}

#[test]
fn a_stem_split_in_two_halves_is_one_tree() -> Out {
    let s = forest::scene(
        &[forest::SynthTree::new(0.0, 0.0, 0.30, 14.0)],
        &forest::ScanParams::default(),
    );
    let g = ground_z(0.0, 0.0, 0.0);
    let low = model_where(&s, &[1], |p| p[2] < g + 6.0)?;
    let high = model_where(&s, &[1], |p| p[2] > g + 7.0)?;
    let out = stools(vec![low, high], 0.6, 1.3);
    assert_eq!(out.len(), 1);
    let top = out[0]
        .skeleton
        .nodes
        .iter()
        .map(|n| n.p[2])
        .fold(f64::MIN, f64::max);
    assert!(top > g + 13.0, "{top}");
    Ok(())
}

#[test]
fn the_same_trunk_found_twice_is_counted_once() -> Out {
    let s = forest::scene(
        &[forest::SynthTree::new(0.0, 0.0, 0.30, 14.0)],
        &forest::ScanParams::default(),
    );
    let m = model(&s, &[1])?;
    let out = stools(vec![m.clone(), m], 0.6, 1.3);
    assert_eq!(out.len(), 1);
    assert!(out[0].stool.is_none());
    Ok(())
}

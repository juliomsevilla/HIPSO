mod common;

use common::forest::{self, SynthTree};

type Out = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_truth_of_a_cone_is_its_analytic_volume() {
    // Con exponente 0,7 no hay fórmula cerrada simple; se compara con una integral
    // de otra resolución para comprobar que la verdad numérica converge.
    let t = SynthTree::new(0.0, 0.0, 0.30, 15.0);
    let (h0, h1, n) = (0.0, 15.0, 200_000);
    let dh = (h1 - h0) / n as f64;
    let fine: f64 = (0..n)
        .map(|i| std::f64::consts::PI * (t.diameter((i as f64 + 0.5) * dh) / 2.0).powi(2) * dh)
        .sum();
    assert!((t.stem_volume() - fine).abs() / fine < 1e-3);
}

#[test]
fn a_clean_scene_has_wood_and_ground_for_each_tree() {
    let s = forest::clean();
    assert_eq!(s.truth.len(), 9);
    for id in 1..=9u32 {
        assert!(
            s.points.iter().filter(|p| p.tree == id && p.wood).count() > 1000,
            "árbol {id}"
        );
    }
    assert!(s.points.iter().any(|p| p.tree == 0));
}

#[test]
fn the_scene_is_deterministic() {
    let (a, b) = (forest::coppice(), forest::coppice());
    assert_eq!(a.points.len(), b.points.len());
    assert!(a.points.iter().zip(&b.points).all(|(p, q)| p.xyz == q.xyz));
}

#[test]
fn gaps_and_arcs_remove_points() {
    let full = forest::clean().points.len();
    assert!(forest::gappy().points.len() < full);
    assert!(forest::one_sided().points.len() < full);
}

#[test]
fn a_fork_counts_the_common_base_once() -> Out {
    let s = forest::fork_low();
    let sum: f64 = s.truth.iter().map(|t| t.stem_volume).sum();
    let (_, union) = s.unions.first().ok_or("sin grupo")?;
    assert!(*union < sum);
    Ok(())
}

#[test]
fn every_named_scene_builds() {
    for s in [
        forest::leaning(),
        forest::oval(),
        forest::slope(),
        forest::low_noise(),
        forest::touching(),
        forest::crowns(),
        forest::fork_breast(),
        forest::fork_high(),
        forest::big_and_small(),
        forest::hidden_base(),
    ] {
        assert!(!s.points.is_empty());
    }
}

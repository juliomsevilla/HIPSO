mod common;

use common::forest::{self, SynthScene, ground_z};
use hipso_core::knn::KdTree;
use hipso_core::pointgraph::knn_graph;
use hipso_core::tls::seeds::{SeedParams, seeds};
use hipso_core::tls::split::{SplitParams, edge_trees, split};

type Out = Result<(), Box<dyn std::error::Error>>;

struct Run {
    tree: Vec<u32>,
    merged: usize,
    n_seeds: usize,
}

fn run(s: &SynthScene) -> Run {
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
    let wood: Vec<bool> = s.points.iter().map(|p| p.wood).collect();
    let flow = vec![100.0f32; pts.len()];
    let found = seeds(&pts, &height, &wood, &flow, &SeedParams::default());
    let tree = KdTree::new(&pts);
    let g = knn_graph(&pts, &tree, 20, 0.25);
    let sp = split(&pts, &height, &wood, &found, &g, &SplitParams::default());
    Run {
        tree: sp.tree,
        merged: sp.merged.len(),
        n_seeds: found.len(),
    }
}

/// El árbol real que corresponde a cada identificador de semilla: el más frecuente entre su madera.
fn majority(s: &SynthScene, r: &Run) -> std::collections::HashMap<u32, u32> {
    let mut votes: std::collections::HashMap<u32, std::collections::HashMap<u32, usize>> =
        Default::default();
    for (p, &t) in s.points.iter().zip(&r.tree) {
        if p.wood && t != 0 {
            *votes.entry(t).or_default().entry(p.tree).or_default() += 1;
        }
    }
    votes
        .into_iter()
        .filter_map(|(t, v)| v.into_iter().max_by_key(|x| x.1).map(|m| (t, m.0)))
        .collect()
}

#[test]
fn crowns_are_shared_out_between_their_trees() -> Out {
    let s = forest::crowns();
    let r = run(&s);
    let owner = majority(&s, &r);
    let (mut wood_ok, mut wood_all, mut ok, mut all) = (0usize, 0usize, 0usize, 0usize);
    for (p, &t) in s.points.iter().zip(&r.tree) {
        if p.tree == 0 {
            continue;
        }
        all += 1;
        let right = owner.get(&t) == Some(&p.tree) && t != 0;
        ok += usize::from(right);
        if p.wood {
            wood_all += 1;
            wood_ok += usize::from(right);
        }
    }
    let (w, t) = (wood_ok as f64 / wood_all as f64, ok as f64 / all as f64);
    assert!(w >= 0.95, "madera {w}");
    assert!(t >= 0.85, "total {t}");
    // la altura de cada árbol repartido, frente a la real
    let mut top: std::collections::HashMap<u32, f64> = Default::default();
    for (p, &t) in s.points.iter().zip(&r.tree) {
        if t != 0 {
            let h = p.xyz[2] - ground_z(p.xyz[0], p.xyz[1], 0.0);
            let e = top.entry(t).or_insert(f64::MIN);
            *e = e.max(h);
        }
    }
    for (t, h) in top {
        let real = s.trees[owner[&t] as usize - 1].height;
        assert!((h - real).abs() <= 0.3, "árbol {t}: {h} frente a {real}");
    }
    Ok(())
}

#[test]
fn touching_trunks_keep_their_wood_apart() -> Out {
    let s = forest::touching();
    let r = run(&s);
    assert_eq!(r.merged, 0);
    let owner = majority(&s, &r);
    let (mut ok, mut all) = (0usize, 0usize);
    for (p, &t) in s.points.iter().zip(&r.tree) {
        if p.wood && p.tree != 0 && p.xyz[2] - ground_z(p.xyz[0], p.xyz[1], 0.0) < 4.0 {
            all += 1;
            ok += usize::from(owner.get(&t) == Some(&p.tree));
        }
    }
    assert!(ok as f64 / all as f64 >= 0.98, "{ok} de {all}");
    Ok(())
}

#[test]
fn real_pairs_are_never_merged() -> Out {
    for s in [
        forest::fork_low(),
        forest::fork_breast(),
        forest::touching(),
    ] {
        let r = run(&s);
        assert_eq!(r.merged, 0);
        assert_eq!(r.n_seeds, 2);
    }
    Ok(())
}

#[test]
fn edge_trees_are_flagged() {
    // una cuadrícula de 12 × 12 m con un árbol en el centro y otro en la esquina
    let mut xy = Vec::new();
    let mut tree = Vec::new();
    for i in 0..120 {
        for j in 0..120 {
            let (x, y) = (i as f32 * 0.1, j as f32 * 0.1);
            xy.push([x, y]);
            let t = if (x - 6.0).abs() < 1.0 && (y - 6.0).abs() < 1.0 {
                1
            } else if x < 1.5 && y < 1.5 {
                2
            } else {
                0
            };
            tree.push(t);
        }
    }
    let info = edge_trees(&xy, &tree, 2);
    assert!(!info[0].on_edge, "el del centro: {}", info[0].share);
    assert!(info[1].on_edge, "el de la esquina: {}", info[1].share);
}

#[test]
fn a_trunk_seeded_from_both_faces_is_joined() -> Out {
    let s = forest::clean();
    let idx: Vec<usize> = (0..s.points.len())
        .filter(|&i| s.points[i].tree == 5 && s.points[i].wood)
        .collect();
    let pts: Vec<[f32; 3]> = idx
        .iter()
        .map(|&i| {
            let p = s.points[i].xyz;
            [p[0] as f32, p[1] as f32, p[2] as f32]
        })
        .collect();
    let height: Vec<f32> = idx
        .iter()
        .map(|&i| {
            let p = s.points[i].xyz;
            (p[2] - ground_z(p[0], p[1], 0.0)) as f32
        })
        .collect();
    let wood = vec![true; pts.len()];
    let flow = vec![100.0f32; pts.len()];
    let one = seeds(&pts, &height, &wood, &flow, &SeedParams::default());
    assert_eq!(one.len(), 1);
    let cx = one[0].rings[0].center[0];
    let mut a = one[0].clone();
    let mut b = one[0].clone();
    (a.id, b.id) = (1, 2);
    a.points.retain(|&i| pts[i as usize][0] < cx);
    b.points.retain(|&i| pts[i as usize][0] >= cx);
    let tree = KdTree::new(&pts);
    let g = knn_graph(&pts, &tree, 20, 0.25);
    let sp = split(&pts, &height, &wood, &[a, b], &g, &SplitParams::default());
    assert_eq!(sp.merged, vec![(1, 2)]);
    assert!(sp.tree.iter().all(|&t| t == 1 || t == 0));
    Ok(())
}

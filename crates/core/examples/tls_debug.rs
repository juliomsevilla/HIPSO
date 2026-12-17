use hipso_core::tls::radii::RadiusSource;
use hipso_core::tls::volume::{self, VolumeParams};
use std::f64::consts::PI;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("ruta")?;
    let (pts, _) = volume::read_points(std::path::Path::new(&path), &[])?;
    let p = VolumeParams::default();
    if std::env::var_os("HIST").is_some() {
        let mut h = vec![0usize; 40];
        for q in &pts { let k = (q[2] / 0.25) as usize; if k < 40 { h[k] += 1; } }
        eprintln!("puntos por 25 cm de altura: {h:?}");
        for (lo, hi) in [(0.0, 0.2), (0.2, 0.5), (0.5, 1.0), (1.0, 1.5), (3.0, 3.5)] {
            let sel: Vec<&[f32; 3]> = pts.iter().filter(|q| q[2] >= lo && q[2] < hi).collect();
            let n = sel.len().max(1) as f32;
            let (mx, my) = (sel.iter().map(|q| q[0]).sum::<f32>() / n, sel.iter().map(|q| q[1]).sum::<f32>() / n);
            let sx = (sel.iter().map(|q| (q[0] - mx).powi(2)).sum::<f32>() / n).sqrt();
            eprintln!("z {lo}-{hi}: {} puntos centro ({mx:.2},{my:.2}) dispersión {sx:.3}", sel.len());
        }
    }
    let t0 = std::time::Instant::now();
    {
        use hipso_core::knn::KdTree;
        use hipso_core::tls::{radii::*, reduce::reduce, skeleton::*};
        let t = std::time::Instant::now();
        let kept = reduce(&pts, p.voxel, 0.10, 1);
        let wood: Vec<[f32; 3]> = kept.iter().map(|&i| pts[i as usize]).collect();
        eprintln!("reduce {} -> {} puntos {:.2}s", pts.len(), wood.len(), t.elapsed().as_secs_f64());
        let low = wood.iter().map(|q| q[2]).fold(f32::MAX, f32::min);
        let foot: Vec<u32> = (0..wood.len() as u32).filter(|&i| wood[i as usize][2] < low + p.foot).collect();
        let sp = SkeletonParams::default();
        let t = std::time::Instant::now();
        let mut sk = skeleton(&wood, &foot, &sp).ok_or("sin esqueleto")?;
        eprintln!("skeleton {} nodos {:.2}s", sk.nodes.len(), t.elapsed().as_secs_f64());
        let top = f64::from(wood.iter().map(|q| q[2]).fold(f32::MIN, f32::max));
        let tree = KdTree::new(&wood);
        let t = std::time::Instant::now();
        bridge_stem(&mut sk, &wood, &tree, top, &sp);
        eprintln!("bridge {:.2}s", t.elapsed().as_secs_f64());
        let t = std::time::Instant::now();
        let _ = radii(&sk, &wood, &tree, top, &RadiusParams::default());
        eprintln!("radii {:.2}s", t.elapsed().as_secs_f64());
    }
    let models = volume::measure(1, &pts, &p);
    eprintln!("{} modelos {:.1}s", models.len(), t0.elapsed().as_secs_f64());
    for m in &models {
        let nodes = &m.skeleton.nodes;
        let mut by: std::collections::BTreeMap<(u8, &str), (f64, usize)> = Default::default();
        for (i, n) in nodes.iter().enumerate().skip(1) {
            let par = n.parent as usize;
            let l = (0..3).map(|d| (n.p[d] - nodes[par].p[d]).powi(2)).sum::<f64>().sqrt();
            let (r1, r2) = (f64::from(m.radius[par].r), f64::from(m.radius[i].r));
            let v = PI * l / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
            let src = match m.radius[i].source { RadiusSource::Measured => "med", RadiusSource::Smoothed => "alis", RadiusSource::Taper => "taper", RadiusSource::Inferred => "inf" };
            let e = by.entry((n.order.min(4), src)).or_default();
            e.0 += v;
            e.1 += 1;
        }
        eprintln!("dbh {:?} flags {:?} nodos {} stool {:?}", m.dbh(), m.flags, nodes.len(), m.stool.as_ref().map(|s| (s.sprouts, s.base_height, s.shared_volume)));
        for ((o, s), (v, n)) in &by { eprintln!("  orden {o} {s:6} vol {v:.4} nodos {n}"); }
        for (i, n) in nodes.iter().enumerate() { if n.axis == 1 && (i % 6 == 0) { eprintln!("   tronco z {:.2} r {:.3} {:?} grado {:?}", n.p[2], m.radius[i].r, m.radius[i].source, m.radius[i].grade); } }
        // ejes largos
        let mut axes: std::collections::BTreeMap<u32, (usize, f64, f64, f64)> = Default::default();
        for n in nodes { let e = axes.entry(n.axis).or_insert((0, f64::MAX, f64::MIN, 0.0)); e.0 += 1; e.1 = e.1.min(n.p[2]); e.2 = e.2.max(n.p[2]); }
        let mut v: Vec<_> = axes.into_iter().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.1.0));
        for (a, (n, z0, z1, _)) in v.iter().take(6) { eprintln!("  eje {a} nodos {n} z {z0:.2}..{z1:.2}"); }
    }
    Ok(())
}

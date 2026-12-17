use hipso_core::knn::KdTree;
use hipso_core::las::Reader;
use hipso_core::tls::reduce::reduce;
use hipso_core::tls::wood::{WoodParams, wood};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("ruta")?;
    let voxel: f32 = std::env::args().nth(2).map_or(0.02, |v| v.parse().unwrap_or(0.02));
    let k: usize = std::env::args().nth(3).map_or(60, |v| v.parse().unwrap_or(60));
    let r = Reader::open(std::path::Path::new(&path))?;
    let b = r.header.bounds;
    let mut pts = Vec::new();
    r.scan(|p| pts.push([(p.x - b[0]) as f32, (p.y - b[1]) as f32, (p.z - b[2]) as f32]))?;
    let t = std::time::Instant::now();
    let kept = reduce(&pts, voxel, 0.10, 1);
    let red: Vec<[f32; 3]> = kept.iter().map(|&i| pts[i as usize]).collect();
    eprintln!("reduce {} -> {} {:.2}s", pts.len(), red.len(), t.elapsed().as_secs_f64());
    let h: Vec<f32> = red.iter().map(|q| q[2]).collect();
    let t = std::time::Instant::now();
    let tree = KdTree::new(&red);
    eprintln!("kd {:.2}s", t.elapsed().as_secs_f64());
    let t = std::time::Instant::now();
    let w = wood(&red, &h, &tree, &WoodParams { k_shape: k, ..WoodParams::default() });
    eprintln!("wood {:.2}s, {} madera", t.elapsed().as_secs_f64(), w.is_wood.iter().filter(|x| **x).count());
    Ok(())
}

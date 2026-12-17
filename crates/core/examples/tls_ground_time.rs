use hipso_core::las::Reader;
use hipso_core::tls::terrain::{GroundParams, ground};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("ruta")?;
    let r = Reader::open(std::path::Path::new(&path))?;
    let mut pts = Vec::new();
    r.scan(|p| if !p.is_noise() { pts.push([p.x, p.y, p.z]) })?;
    let t = std::time::Instant::now();
    let g = ground(&pts, &[], &GroundParams::default())?;
    eprintln!("{} puntos, {:?}, floor {:.2}, malla {}x{}, {:.1}s", pts.len(), g.source, g.floor, g.grid.cols, g.grid.rows, t.elapsed().as_secs_f64());
    Ok(())
}

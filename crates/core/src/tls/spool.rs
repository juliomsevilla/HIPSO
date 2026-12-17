//! Reparto de los puntos de una nube terrestre en teselas con margen, guardadas en archivos
//! temporales: una pasada por la nube y después una tesela cada vez en memoria, así que lo que
//! ocupa depende de la tesela y no de la nube.

use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;

use crate::tile::Layout;
use crate::{Error, Result};

/// Una carpeta temporal, borrada con todo lo que contiene al soltarla.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Bytes retenidos entre todas las teselas antes de añadirse a sus archivos.
const BUDGET: usize = 64 << 20;

/// Puntos de longitud fija repartidos en teselas.
pub struct Spool {
    pub layout: Layout,
    /// Bytes de cada punto, sin la marca de propio.
    rec: usize,
    counts: Vec<u64>,
    bufs: Vec<Vec<u8>>,
    flush_at: usize,
    dir: TempDir,
}

/// Una tesela cargada: los registros de sus puntos, cada uno con la marca de propio delante.
pub struct Loaded {
    pub index: usize,
    pub bytes: Vec<u8>,
    pub rec: usize,
}

impl Loaded {
    pub fn len(&self) -> usize {
        self.bytes.len() / (self.rec + 1)
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// El punto `i`: si es propio y sus bytes.
    pub fn get(&self, i: usize) -> (bool, &[u8]) {
        let at = i * (self.rec + 1);
        (self.bytes[at] == 1, &self.bytes[at + 1..at + 1 + self.rec])
    }
}

/// Teselas de `target` puntos como mucho (margen incluido) para una nube de `count` puntos en
/// `bounds`. Una nube que cabe entera es una sola tesela.
pub fn layout_for(bounds: [f64; 4], count: u64, target: u64, buffer: f64) -> Result<Layout> {
    let (w, h) = (
        (bounds[2] - bounds[0]).max(1.0),
        (bounds[3] - bounds[1]).max(1.0),
    );
    if count <= target {
        return Layout::new(bounds, w.max(h) + 1.0, 0.0, 1.0);
    }
    let density = count as f64 / (w * h);
    let side = ((target as f64 / density).sqrt() - 2.0 * buffer).max(20.0);
    Layout::new(bounds, side, buffer, 1.0)
}

impl Spool {
    pub fn new(layout: Layout, rec: usize) -> Result<Self> {
        static SPOOLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "hipso-tls-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
            SPOOLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let n = layout.len();
        Ok(Self {
            layout,
            rec,
            counts: vec![0; n],
            bufs: vec![Vec::new(); n],
            flush_at: (BUDGET / n.max(1)).clamp(64 << 10, 8 << 20),
            dir: TempDir(dir),
        })
    }

    fn path(&self, t: usize) -> PathBuf {
        self.dir.0.join(format!("{t}.bin"))
    }

    fn flush(&mut self, t: usize) -> Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(t))?;
        f.write_all(&self.bufs[t])?;
        self.bufs[t].clear();
        Ok(())
    }

    /// Añade un punto a su tesela y a las vecinas en cuyo margen cae.
    pub fn push(&mut self, x: f64, y: f64, payload: &[u8]) -> Result<()> {
        debug_assert_eq!(payload.len(), self.rec);
        let mut full: Vec<usize> = Vec::new();
        let (bufs, counts, flush_at) = (&mut self.bufs, &mut self.counts, self.flush_at);
        self.layout.visit(x, y, |t, home| {
            bufs[t].push(u8::from(home));
            bufs[t].extend_from_slice(payload);
            counts[t] += 1;
            if bufs[t].len() >= flush_at {
                full.push(t);
            }
        });
        for t in full {
            self.flush(t)?;
        }
        Ok(())
    }

    /// Vuelca lo que queda retenido; después solo se carga.
    pub fn seal(&mut self) -> Result<()> {
        for t in 0..self.bufs.len() {
            if !self.bufs[t].is_empty() {
                self.flush(t)?;
            }
        }
        Ok(())
    }

    /// Las teselas con algún punto propio o ajeno, en orden.
    pub fn tiles(&self) -> Vec<usize> {
        (0..self.counts.len())
            .filter(|&t| self.counts[t] > 0)
            .collect()
    }

    /// Carga una tesela y borra su archivo.
    pub fn load(&self, t: usize) -> Result<Loaded> {
        let n = self.counts.get(t).copied().unwrap_or(0) as usize;
        let mut bytes = vec![0u8; n * (self.rec + 1)];
        BufReader::new(File::open(self.path(t))?)
            .read_exact(&mut bytes)
            .map_err(|e| Error::Format(format!("tesela temporal: {e}")))?;
        let _ = std::fs::remove_file(self.path(t));
        Ok(Loaded {
            index: t,
            bytes,
            rec: self.rec,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_cloud_is_one_tile_and_a_big_one_is_split() -> Result<()> {
        let one = layout_for([0.0, 0.0, 100.0, 100.0], 1000, 5000, 6.0)?;
        assert_eq!(one.len(), 1);
        let many = layout_for([0.0, 0.0, 100.0, 100.0], 1_000_000, 50_000, 6.0)?;
        assert!(many.len() > 1);
        Ok(())
    }

    #[test]
    fn points_near_an_edge_are_kept_by_both_tiles() -> Result<()> {
        let layout = Layout::new([0.0, 0.0, 99.0, 49.0], 50.0, 5.0, 1.0)?;
        let mut s = Spool::new(layout, 4)?;
        s.push(49.0, 10.0, &[1, 0, 0, 0])?;
        s.push(10.0, 10.0, &[2, 0, 0, 0])?;
        s.seal()?;
        let a = s.load(0)?;
        let b = s.load(1)?;
        assert_eq!((a.len(), b.len()), (2, 1));
        assert!(a.get(0).0 && !b.get(0).0);
        Ok(())
    }
}

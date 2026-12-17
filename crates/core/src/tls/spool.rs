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

/// Bytes que preceden a cada punto en el archivo de su tesela: sus coordenadas.
const COORDS: usize = 16;

/// Puntos de longitud fija repartidos en teselas; la carga útil empieza con su índice de punto
/// (`u32`). Cada punto se guarda una sola vez, en el archivo
/// de su tesela; el margen se arma al cargar, leyendo las vecinas, para que el disco ocupe lo de la
/// nube y no varias veces eso.
pub struct Spool {
    pub layout: Layout,
    /// Bytes de cada punto, sin las coordenadas.
    rec: usize,
    counts: Vec<u64>,
    bufs: Vec<Vec<u8>>,
    flush_at: usize,
    /// Teselas que aún tienen que cargarse y necesitan el archivo de cada tesela.
    pending: Vec<std::sync::atomic::AtomicUsize>,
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
            pending: Vec::new(),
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

    /// Añade un punto al archivo de su tesela.
    pub fn push(&mut self, x: f64, y: f64, payload: &[u8]) -> Result<()> {
        debug_assert_eq!(payload.len(), self.rec);
        let mut home = None;
        self.layout.visit(x, y, |t, is_home| {
            if is_home {
                home = Some(t);
            }
        });
        let Some(t) = home else {
            return Ok(());
        };
        let b = &mut self.bufs[t];
        b.extend_from_slice(&x.to_le_bytes());
        b.extend_from_slice(&y.to_le_bytes());
        b.extend_from_slice(payload);
        self.counts[t] += 1;
        if self.bufs[t].len() >= self.flush_at {
            self.flush(t)?;
        }
        Ok(())
    }

    /// Las teselas vecinas de `t` (ella incluida) que tienen puntos, en orden.
    fn around(&self, t: usize) -> Vec<usize> {
        let (cols, rows) = (self.layout.cols, self.layout.rows);
        let (c, r) = (t % cols, t / cols);
        let mut out = Vec::with_capacity(9);
        for rr in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
            for cc in c.saturating_sub(1)..=(c + 1).min(cols - 1) {
                let n = rr * cols + cc;
                if self.counts[n] > 0 {
                    out.push(n);
                }
            }
        }
        out
    }

    /// Vuelca lo que queda retenido; después solo se carga.
    pub fn seal(&mut self) -> Result<()> {
        for t in 0..self.bufs.len() {
            if !self.bufs[t].is_empty() {
                self.flush(t)?;
            }
        }
        self.bufs = Vec::new();
        self.pending = (0..self.counts.len())
            .map(|t| {
                let users = if self.counts[t] > 0 {
                    self.around(t).len()
                } else {
                    0
                };
                std::sync::atomic::AtomicUsize::new(users)
            })
            .collect();
        Ok(())
    }

    /// Las teselas con algún punto propio, en orden.
    pub fn tiles(&self) -> Vec<usize> {
        (0..self.counts.len())
            .filter(|&t| self.counts[t] > 0)
            .collect()
    }

    /// Carga una tesela con su margen. El archivo de cada tesela se borra cuando la han cargado
    /// todas las que lo necesitan.
    pub fn load(&self, t: usize) -> Result<Loaded> {
        use std::sync::atomic::Ordering;
        let e = self.layout.core(t);
        let b = self.layout.buffer;
        let want = (e[0] - b, e[1] - b, e[2] + b, e[3] + b);
        let step = COORDS + self.rec;
        let mut bytes = Vec::new();
        let mut one = vec![0u8; step];
        let near = self.around(t);
        for &n in &near {
            let mut r = BufReader::with_capacity(1 << 20, File::open(self.path(n))?);
            for _ in 0..self.counts[n] {
                r.read_exact(&mut one)
                    .map_err(|e| Error::Format(format!("tesela temporal: {e}")))?;
                let own = n == t;
                if !own {
                    let (mut x, mut y) = ([0u8; 8], [0u8; 8]);
                    x.copy_from_slice(&one[..8]);
                    y.copy_from_slice(&one[8..16]);
                    let (x, y) = (f64::from_le_bytes(x), f64::from_le_bytes(y));
                    if !(x >= want.0 && x < want.2 && y >= want.1 && y < want.3) {
                        continue;
                    }
                }
                bytes.push(u8::from(own));
                bytes.extend_from_slice(&one[COORDS..]);
            }
        }
        if near.len() > 1 {
            bytes = in_file_order(&bytes, self.rec + 1);
        }
        for &n in &near {
            if self.pending[n].fetch_sub(1, Ordering::AcqRel) == 1 {
                let _ = std::fs::remove_file(self.path(n));
            }
        }
        Ok(Loaded {
            index: t,
            bytes,
            rec: self.rec,
        })
    }
}

/// Los registros ordenados por el índice de punto con que empieza cada carga útil, que es el orden
/// en que vinieron del archivo: así el resultado no depende de en qué tesela cayó cada vecino.
fn in_file_order(bytes: &[u8], step: usize) -> Vec<u8> {
    let key = |i: usize| {
        let mut k = [0u8; 4];
        k.copy_from_slice(&bytes[i * step + 1..i * step + 5]);
        u32::from_le_bytes(k)
    };
    let mut order: Vec<usize> = (0..bytes.len() / step).collect();
    order.sort_unstable_by_key(|&i| key(i));
    let mut out = Vec::with_capacity(bytes.len());
    for i in order {
        out.extend_from_slice(&bytes[i * step..(i + 1) * step]);
    }
    out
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
        s.push(70.0, 10.0, &[3, 0, 0, 0])?;
        s.seal()?;
        let a = s.load(0)?;
        let b = s.load(1)?;
        assert_eq!((a.len(), b.len()), (2, 2));
        assert!(a.get(0).0 && !b.get(0).0);
        Ok(())
    }
}

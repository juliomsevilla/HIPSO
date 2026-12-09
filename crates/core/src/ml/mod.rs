//! Aprendizaje automático sobre rásteres: bosque aleatorio y gradient boosting supervisados,
//! k-medias e ISODATA sin supervisar, comprobación de datos y modelos que se guardan en un archivo
//! para aplicarlos después a otras entradas.

mod bins;
pub mod boost;
pub mod checks;
pub mod cluster;
pub mod forest;
pub mod frame;
pub mod job;
pub mod metrics;
pub mod model;
pub mod plots;
pub mod samples;
pub mod select;
pub mod split;

/// Generador de números pseudoaleatorios (SplitMix64): reproducible con la misma semilla, sin
/// depender de ninguna biblioteca cuyo flujo pueda cambiar entre versiones.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }

    /// Uniforme en [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

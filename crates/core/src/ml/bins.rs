//! Variables cuantizadas en intervalos de igual frecuencia: la base de los histogramas del
//! boosting y del bosque.

use rayon::prelude::*;

/// Las variables cuantizadas por columnas y los cortes de cada una.
pub(crate) struct Binned {
    pub n: usize,
    pub cols: Vec<u8>,
    pub cuts: Vec<Vec<f32>>,
}

impl Binned {
    /// Los cortes salen de una muestra de filas; un valor `v` cae en el intervalo
    /// `#{cortes < v}`, de modo que `v <= corte[b]` equivale a `intervalo <= b`.
    pub(crate) fn new(x: &[f32], n: usize, p: usize, max_bins: usize) -> Self {
        let stride = (n / 200_000).max(1);
        let cuts: Vec<Vec<f32>> = (0..p)
            .into_par_iter()
            .map(|f| {
                let mut v: Vec<f32> = (0..n)
                    .step_by(stride)
                    .map(|r| x[r * p + f])
                    .filter(|v| !v.is_nan())
                    .collect();
                v.sort_unstable_by(f32::total_cmp);
                v.dedup();
                if v.len() <= max_bins {
                    v.pop();
                    return v;
                }
                // sin dedup previo los cuantiles se reparten por frecuencia, no por valor
                let mut all: Vec<f32> = (0..n)
                    .step_by(stride)
                    .map(|r| x[r * p + f])
                    .filter(|v| !v.is_nan())
                    .collect();
                all.sort_unstable_by(f32::total_cmp);
                let mut c: Vec<f32> = (1..max_bins)
                    .map(|i| all[(i * all.len() / max_bins).min(all.len() - 1)])
                    .collect();
                c.dedup();
                if let (Some(&last), Some(&top)) = (c.last(), all.last())
                    && last >= top
                {
                    c.pop();
                }
                c
            })
            .collect();
        let mut cols = vec![0u8; n * p];
        cols.par_chunks_mut(n.max(1))
            .enumerate()
            .for_each(|(f, col)| {
                let cut = &cuts[f];
                let missing = (cut.len() + 1) as u8;
                for (r, b) in col.iter_mut().enumerate() {
                    let v = x[r * p + f];
                    *b = if v.is_nan() {
                        missing
                    } else {
                        cut.partition_point(|&c| c < v) as u8
                    };
                }
            });
        Binned { n, cols, cuts }
    }

    #[inline]
    pub(crate) fn col(&self, f: usize) -> &[u8] {
        &self.cols[f * self.n..(f + 1) * self.n]
    }

    /// El intervalo que recoge los valores vacíos de la variable `f`.
    #[inline]
    pub(crate) fn missing(&self, f: usize) -> u8 {
        (self.cuts[f].len() + 1) as u8
    }
}

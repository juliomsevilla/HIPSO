//! Densidad de núcleo (mapa de calor): cada punto reparte su peso en un disco de radio `h` con un
//! núcleo que baja suavemente hasta cero en el borde, y el ráster suma lo que aporta cada punto.
//!
//! Los núcleos están normalizados para integrar 1 sobre el disco unidad, así que el ráster está en
//! peso por unidad de área y su integral es la suma de los pesos (salvo lo que cae fuera de la
//! extensión). Referencias: Silverman, B. W. (1986), *Density Estimation for Statistics and Data
//! Analysis*, Chapman & Hall (núcleos y regla del ancho de banda); Scott, D. W. (1992),
//! *Multivariate Density Estimation*, Wiley (la regla en dos dimensiones).

use rayon::prelude::*;

use crate::grid::Grid;
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// Bicuadrático: `3/π (1-u²)²`. El habitual en los mapas de calor.
    Quartic,
    /// `4/π (1-u²)³`: cae más deprisa en el borde.
    Triweight,
    /// `2/π (1-u²)`.
    Epanechnikov,
    /// `3/π (1-u)`: un cono.
    Triangular,
    /// `1/π`: el mismo peso en todo el disco.
    Uniform,
}

impl Kernel {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "quartic" | "cuartico" | "cuártico" | "biweight" => Ok(Kernel::Quartic),
            "triweight" => Ok(Kernel::Triweight),
            "epanechnikov" => Ok(Kernel::Epanechnikov),
            "triangular" => Ok(Kernel::Triangular),
            "uniform" | "uniforme" => Ok(Kernel::Uniform),
            other => Err(Error::Param(format!(
                "núcleo «{other}» desconocido: quartic, triweight, epanechnikov, triangular o uniform"
            ))),
        }
    }

    /// El valor del núcleo a `u` = distancia / radio (0 ≤ u < 1), sin dividir por `h²`.
    #[inline]
    fn at(self, u2: f64) -> f64 {
        use std::f64::consts::PI;
        match self {
            Kernel::Quartic => 3.0 / PI * (1.0 - u2).powi(2),
            Kernel::Triweight => 4.0 / PI * (1.0 - u2).powi(3),
            Kernel::Epanechnikov => 2.0 / PI * (1.0 - u2),
            Kernel::Triangular => 3.0 / PI * (1.0 - u2.sqrt()),
            Kernel::Uniform => 1.0 / PI,
        }
    }
}

pub struct KdeOptions {
    /// Radio del núcleo, en las unidades del mapa.
    pub radius: f64,
    pub cell: f64,
    pub kernel: Kernel,
    /// Extensión de la salida (x mínima, y mínima, x máxima, y máxima); por defecto la de los
    /// puntos ampliada en un radio.
    pub extent: Option<[f64; 4]>,
}

/// Un punto con peso.
pub type Weighted = (f64, f64, f64);

/// Los puntos de una capa de puntos, con el peso de un campo numérico o 1. Los que no tienen
/// coordenadas o peso finitos se dejan fuera; devuelve cuántos.
pub fn points_of(
    d: &VectorData,
    kind: GeomKind,
    weight: Option<usize>,
) -> Result<(Vec<Weighted>, usize)> {
    if kind != GeomKind::Point {
        return Err(Error::Param(
            "la capa tiene que ser de puntos: para líneas o polígonos usa antes «centroids»".into(),
        ));
    }
    let mut out = Vec::with_capacity(d.features.len());
    let mut skipped = 0;
    for (i, f) in d.features.iter().enumerate() {
        let Some(p) = f.parts.iter().flatten().next() else {
            skipped += 1;
            continue;
        };
        let w = match weight {
            Some(c) => d
                .num
                .get(i)
                .and_then(|r| r.get(c))
                .copied()
                .unwrap_or(f64::NAN),
            None => 1.0,
        };
        if p[0].is_finite() && p[1].is_finite() && w.is_finite() {
            out.push((p[0], p[1], w));
        } else {
            skipped += 1;
        }
    }
    Ok((out, skipped))
}

/// Los puntos de una nube LAS/LAZ (también COPC) con peso 1, sin ruido ni retenidos; con `class`,
/// solo los de esa clase.
pub fn cloud_points(path: &std::path::Path, class: Option<u8>) -> Result<Vec<Weighted>> {
    let mut out = Vec::new();
    crate::las::Reader::open(path)?.scan(|p| {
        if !p.is_noise() && class.is_none_or(|c| p.class == c) {
            out.push((p.x, p.y, 1.0));
        }
    })?;
    Ok(out)
}

/// El radio que da la regla de Scott en dos dimensiones: `σ · n^(-1/6)`, con σ la media de las
/// dispersiones robustas (la menor entre la desviación típica y el rango intercuartílico / 1,349)
/// en x y en y. Sirve de punto de partida: no sabe nada del fenómeno.
pub fn auto_radius(pts: &[Weighted]) -> Result<f64> {
    if pts.len() < 2 {
        return Err(Error::Param(
            "hacen falta al menos dos puntos para estimar el radio".into(),
        ));
    }
    let spread = |pick: fn(&Weighted) -> f64| -> f64 {
        let mut v: Vec<f64> = pts.iter().map(pick).collect();
        let n = v.len() as f64;
        let mean = v.iter().sum::<f64>() / n;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
        v.sort_by(f64::total_cmp);
        let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        let iqr = (q(0.75) - q(0.25)) / 1.349;
        if iqr > 0.0 { sd.min(iqr) } else { sd }
    };
    let s = (spread(|p| p.0) + spread(|p| p.1)) / 2.0;
    let h = s * (pts.len() as f64).powf(-1.0 / 6.0);
    if h > 0.0 && h.is_finite() {
        Ok(h)
    } else {
        Err(Error::Param(
            "los puntos coinciden todos: indica el radio".into(),
        ))
    }
}

/// El ráster de densidad.
pub fn kernel_density(pts: &[Weighted], o: &KdeOptions) -> Result<Grid> {
    if !(o.radius > 0.0) || !(o.cell > 0.0) {
        return Err(Error::Param(
            "el radio y la celda tienen que ser positivos".into(),
        ));
    }
    if pts.is_empty() {
        return Err(Error::Param(
            "no hay puntos con los que calcular la densidad".into(),
        ));
    }
    let b = o.extent.unwrap_or_else(|| {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in pts {
            b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
        }
        [
            b[0] - o.radius,
            b[1] - o.radius,
            b[2] + o.radius,
            b[3] + o.radius,
        ]
    });
    let mut g = Grid::covering(b, o.cell)?;
    let (cols, rows, cell) = (g.cols, g.rows, g.cell);
    let top = g.y0 + rows as f64 * cell;
    let mut sorted: Vec<Weighted> = pts.to_vec();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let ys: Vec<f64> = sorted.iter().map(|p| p.1).collect();
    let h2 = o.radius * o.radius;
    let x0 = g.x0;
    let kernel = o.kernel;
    g.data
        .par_chunks_mut(cols)
        .enumerate()
        .for_each(|(r, row)| {
            // la fila 0 es la más al norte
            let yc = top - (r as f64 + 0.5) * cell;
            let lo = ys.partition_point(|y| *y < yc - o.radius);
            let hi = ys.partition_point(|y| *y <= yc + o.radius);
            let mut acc = vec![0.0f64; cols];
            let mut any = false;
            for p in &sorted[lo..hi] {
                let dy = p.1 - yc;
                let half2 = h2 - dy * dy;
                if half2 <= 0.0 {
                    continue;
                }
                let half = half2.sqrt();
                let c0 = (((p.0 - half - x0) / cell) - 0.5).ceil().max(0.0) as usize;
                let c1 = ((((p.0 + half - x0) / cell) - 0.5).floor() as i64).min(cols as i64 - 1);
                if c1 < c0 as i64 {
                    continue;
                }
                any = true;
                for (c, a) in acc.iter_mut().enumerate().take(c1 as usize + 1).skip(c0) {
                    let dx = x0 + (c as f64 + 0.5) * cell - p.0;
                    let d2 = dx * dx + dy * dy;
                    if d2 < h2 {
                        *a += p.2 * kernel.at(d2 / h2);
                    }
                }
            }
            for (v, a) in row.iter_mut().zip(&acc) {
                *v = if any { (*a / h2) as f32 } else { 0.0 };
            }
        });
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(g: &Grid) -> f64 {
        g.data.iter().map(|v| f64::from(*v)).sum::<f64>() * g.cell * g.cell
    }

    #[test]
    fn every_kernel_integrates_to_the_weight() {
        for k in [
            Kernel::Quartic,
            Kernel::Triweight,
            Kernel::Epanechnikov,
            Kernel::Triangular,
            Kernel::Uniform,
        ] {
            let pts = [(10.3, 20.7, 1.0), (13.1, 19.2, 2.5)];
            let g = kernel_density(
                &pts,
                &KdeOptions {
                    radius: 6.0,
                    cell: 0.05,
                    kernel: k,
                    extent: None,
                },
            )
            .unwrap();
            let t = total(&g);
            assert!((t - 3.5).abs() < 3.5 * 0.01, "{k:?}: {t}");
        }
    }

    #[test]
    fn the_peak_is_at_the_point_and_nothing_beyond_the_radius() {
        let pts = [(0.0, 0.0, 1.0)];
        let g = kernel_density(
            &pts,
            &KdeOptions {
                radius: 10.0,
                cell: 1.0,
                kernel: Kernel::Quartic,
                extent: Some([-15.0, -15.0, 15.0, 15.0]),
            },
        )
        .unwrap();
        let at = |x: f64, y: f64| g.sample(x, y).map(f64::from).unwrap_or(f64::NAN);
        // el máximo del núcleo cuártico: 3/π / h²
        assert!((at(0.5, 0.5) - 3.0 / std::f64::consts::PI / 100.0).abs() < 2e-4);
        assert_eq!(at(12.5, 0.5), 0.0);
        assert!(at(0.5, 0.5) > at(5.5, 0.5));
    }

    #[test]
    fn a_grid_larger_than_the_points_is_zero_where_nothing_reaches() {
        let g = kernel_density(
            &[(0.0, 0.0, 1.0)],
            &KdeOptions {
                radius: 2.0,
                cell: 1.0,
                kernel: Kernel::Epanechnikov,
                extent: Some([-20.0, -20.0, 20.0, 20.0]),
            },
        )
        .unwrap();
        assert_eq!(g.sample(18.5, 18.5), Some(0.0));
    }

    #[test]
    fn the_automatic_radius_shrinks_with_more_points_and_follows_the_spread() {
        let grid = |n: usize, s: f64| -> Vec<Weighted> {
            (0..n)
                .map(|i| {
                    (
                        ((i * 7919) % 1000) as f64 * s,
                        ((i * 104_729) % 1000) as f64 * s,
                        1.0,
                    )
                })
                .collect()
        };
        let a = auto_radius(&grid(100, 1.0)).unwrap();
        let b = auto_radius(&grid(10_000, 1.0)).unwrap();
        let c = auto_radius(&grid(100, 2.0)).unwrap();
        assert!(b < a);
        assert!((c / a - 2.0).abs() < 1e-9);
        assert!(auto_radius(&[(1.0, 1.0, 1.0), (1.0, 1.0, 1.0)]).is_err());
    }

    #[test]
    fn only_point_layers_with_finite_weights_count() {
        let mut d = VectorData {
            points: true,
            fields: vec!["w".into()],
            ..VectorData::default()
        };
        for (x, w) in [(1.0, 2.0), (2.0, f64::NAN), (f64::NAN, 1.0)] {
            d.features.push(crate::view::Feature {
                parts: vec![vec![[x, 0.0]]],
            });
            d.text.push(vec![w.to_string()]);
            d.num.push(vec![w]);
        }
        let (p, skipped) = points_of(&d, GeomKind::Point, Some(0)).unwrap();
        assert_eq!((p.len(), skipped), (1, 2));
        assert!(points_of(&d, GeomKind::Polygon, None).is_err());
    }
}

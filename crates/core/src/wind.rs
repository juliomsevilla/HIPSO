//! Exposición al viento de un MDT o un modelo de superficie: el índice de pendiente de barlovento
//! de Winstral, Elder y Davis (2002), `Sx`. Para una dirección de la que sopla el viento, `Sx` es la
//! mayor pendiente, medida como arcotangente de `(altura − altura de la celda) / distancia`, hacia
//! los puntos del rayo que sale de la celda hacia el barlovento hasta una distancia máxima. Es
//! positivo cuando algo más alto la protege del viento (resguardo) y negativo cuando todo lo que
//! tiene a barlovento es más bajo (exposición). Como en el artículo, el valor de una dirección es el
//! promedio de los de varios rayos repartidos en un sector a cada lado. Los rayos se espacian al
//! alejarse, como en [`crate::solar`], y el ráster se trabaja por franjas con el margen de la
//! distancia máxima. Escrito a partir del método publicado.

use std::path::PathBuf;

use rayon::prelude::*;

use crate::grid::Grid;
use crate::{Error, Result};

#[derive(Clone, Debug)]
pub struct WindParams {
    /// De dónde sopla el viento, grados en el sentido de las agujas del reloj desde el norte.
    pub direction: f64,
    /// Medio ancho del sector que se promedia, grados.
    pub window: f64,
    /// Hasta dónde se busca a barlovento, unidades del mapa.
    pub radius: f64,
    /// Multiplica las alturas cuando no están en las unidades del mapa.
    pub z_factor: f64,
}

impl Default for WindParams {
    fn default() -> Self {
        Self {
            direction: 270.0,
            window: 15.0,
            radius: 300.0,
            z_factor: 1.0,
        }
    }
}

impl WindParams {
    fn check(&self, cell: f64) -> Result<()> {
        if !(cell > 1e-3) {
            return Err(Error::Param(
                "la celda mide menos de 1 mm: el ráster parece estar en grados; reproyéctalo a un sistema métrico (UTM)"
                    .into(),
            ));
        }
        if !self.direction.is_finite() || !(0.0..=45.0).contains(&self.window) {
            return Err(Error::Param(
                "la dirección debe ser un número y el medio ancho del sector va de 0 a 45 grados"
                    .into(),
            ));
        }
        if !(self.radius >= 2.0 * cell) || !(self.z_factor > 0.0) {
            return Err(Error::Param(
                "la distancia de búsqueda debe ser al menos dos celdas y el factor Z positivo"
                    .into(),
            ));
        }
        Ok(())
    }
}

/// Filas de margen que necesita una franja.
pub fn margin(p: &WindParams, cell: f64) -> usize {
    (p.radius / cell).ceil().max(1.0) as usize + 1
}

/// El índice `Sx` de cada celda, en grados. Una celda vacía queda vacía, y un rayo sin ninguna
/// celda (el borde del ráster) no cuenta; una celda sin ningún rayo queda vacía.
pub fn exposure(g: &Grid, p: &WindParams) -> Result<Grid> {
    p.check(g.cell)?;
    crate::check_cancel()?;
    // los rayos del sector: uno cada 5° (o uno solo si el sector es estrecho)
    let n = ((2.0 * p.window / 5.0).ceil() as usize).max(1) + usize::from(p.window > 0.0);
    let rays: Vec<Vec<(i32, i32, f32)>> = (0..n)
        .map(|k| {
            let az = if n == 1 {
                p.direction
            } else {
                p.direction - p.window + 2.0 * p.window * k as f64 / (n - 1) as f64
            };
            crate::solar::ray(g.cell, p.radius, (90.0 - az).to_radians())
        })
        .collect();
    let zf = p.z_factor as f32;
    let (cols, rows) = (g.cols as i32, g.rows as i32);
    let mut out = g.like();
    out.data
        .par_chunks_mut(g.cols)
        .enumerate()
        .for_each(|(r, row)| {
            for (c, o) in row.iter_mut().enumerate() {
                let z0 = g.data[r * g.cols + c];
                if z0.is_nan() {
                    continue;
                }
                let (mut sum, mut seen) = (0.0f64, 0u32);
                for ray in &rays {
                    let mut hi = f32::NEG_INFINITY;
                    for &(dc, dr, dist) in ray {
                        let (c2, r2) = (c as i32 + dc, r as i32 + dr);
                        if c2 < 0 || r2 < 0 || c2 >= cols || r2 >= rows {
                            break;
                        }
                        let v = g.data[r2 as usize * g.cols + c2 as usize];
                        if !v.is_nan() {
                            hi = hi.max((v - z0) * zf / dist);
                        }
                    }
                    if hi > f32::NEG_INFINITY {
                        sum += f64::from(hi).atan().to_degrees();
                        seen += 1;
                    }
                }
                if seen > 0 {
                    *o = (sum / f64::from(seen)) as f32;
                }
            }
        });
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct WindJob {
    pub input: PathBuf,
    pub output: PathBuf,
    pub params: WindParams,
}

/// Calcula `Sx` y lo escribe como GeoTIFF; devuelve el resumen.
pub fn run(job: &WindJob) -> Result<String> {
    crate::paths::guard_output(&[&job.input], &job.output)?;
    let pyr = crate::pyramid::Pyramid::open(&job.input)
        .ok()
        .filter(|p| p.bands == 1);
    let summary = |n: u64, lo: f32, hi: f32, extra: String| {
        if n == 0 {
            "Exposición al viento: sin celdas con valor".to_string()
        } else {
            format!(
                "Exposición al viento desde {:.0}°: {n} celdas, de {lo:.2}° a {hi:.2}°{extra} -> {}",
                job.params.direction,
                job.output.display()
            )
        }
    };
    if let Some(p) = &pyr {
        let e = p.extent();
        let cells = (((e[2] - e[0]) / p.cell) * ((e[3] - e[1]) / p.cell)) as u64;
        if crate::terrain::stream_wanted(cells) {
            job.params.check(p.cell)?;
            let s =
                crate::terrain::stream(p, &job.output, margin(&job.params, p.cell), &mut |g| {
                    exposure(g, &job.params)
                })?;
            return Ok(summary(
                s.n,
                s.lo,
                s.hi,
                format!(", por franjas de {} filas en {:.0} s", s.step, s.seconds),
            ));
        }
    }
    let g = Grid::read(&job.input)?;
    let out = exposure(&g, &job.params)?;
    crate::paths::ensure_parent(&job.output)?;
    out.write_tiff(&job.output, Grid::read_epsg(&job.input))?;
    let (mut lo, mut hi, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0u64);
    for v in out.data.iter().filter(|v| !v.is_nan()) {
        lo = lo.min(*v);
        hi = hi.max(*v);
        n += 1;
    }
    Ok(summary(n, lo, hi, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(cols: usize, rows: usize, f: impl Fn(f64, f64) -> f64) -> Grid {
        let mut g = Grid::new(0.0, 0.0, 1.0, cols, rows).unwrap();
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = g.center(c, r);
                g.data[r * cols + c] = f(x, y) as f32;
            }
        }
        g
    }

    fn at(g: &Grid, x: f64, y: f64) -> f32 {
        g.data[g.index(x, y).unwrap()]
    }

    #[test]
    fn a_ridge_upwind_shelters_and_downwind_exposes() {
        // un muro de 10 m en x = 30, de norte a sur, en un llano
        let g = surface(
            80,
            40,
            |x, _| if (29.5..30.5).contains(&x) { 10.0 } else { 0.0 },
        );
        let west = WindParams {
            direction: 270.0,
            window: 0.0,
            radius: 60.0,
            z_factor: 1.0,
        };
        let sx = exposure(&g, &west).unwrap();
        // a sotavento del muro (al este) el viento viene del oeste, sobre el muro: 10 m de altura a
        // 11 m de distancia entre centros de celda
        let lee = at(&sx, 40.5, 20.5);
        assert!(
            (f64::from(lee) - (10.0f64 / 11.0).atan().to_degrees()).abs() < 0.01,
            "{lee}"
        );
        // a barlovento (al oeste) no hay nada más alto a su oeste: Sx = 0 (todo llano)
        assert!(at(&sx, 10.5, 20.5).abs() < 1e-3);
        // con el viento del este sucede al revés
        let east = WindParams {
            direction: 90.0,
            ..west.clone()
        };
        let sx = exposure(&g, &east).unwrap();
        assert!(at(&sx, 20.5, 20.5) > 40.0);
        assert!(at(&sx, 40.5, 20.5).abs() < 1e-3);
    }

    #[test]
    fn a_summit_is_exposed_in_every_direction() {
        let g = surface(61, 61, |x, y| 30.0 - ((x - 30.5).hypot(y - 30.5)) * 0.5);
        for d in [0.0, 90.0, 180.0, 270.0] {
            let p = WindParams {
                direction: d,
                window: 15.0,
                radius: 25.0,
                z_factor: 1.0,
            };
            let sx = exposure(&g, &p).unwrap();
            assert!(at(&sx, 30.5, 30.5) < -20.0, "{d}: {}", at(&sx, 30.5, 30.5));
        }
    }

    #[test]
    fn bad_arguments_are_refused() {
        let g = surface(10, 10, |_, _| 0.0);
        for p in [
            WindParams {
                window: 60.0,
                ..WindParams::default()
            },
            WindParams {
                radius: 1.0,
                ..WindParams::default()
            },
            WindParams {
                z_factor: 0.0,
                ..WindParams::default()
            },
            WindParams {
                direction: f64::NAN,
                ..WindParams::default()
            },
        ] {
            assert!(exposure(&g, &p).is_err());
        }
    }

    #[test]
    fn strips_give_the_same_cells_as_the_whole_raster() {
        let g = surface(50, 300, |x, y| {
            8.0 * (x / 9.0).sin() + 6.0 * (y / 13.0).cos()
        });
        let dir = std::env::temp_dir().join(format!("hipso_wind_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (input, output) = (dir.join("mdt.tif"), dir.join("sx.tif"));
        g.write_tiff(&input, Some(25830)).unwrap();
        let p = WindParams {
            direction: 200.0,
            window: 15.0,
            radius: 6.0,
            z_factor: 1.0,
        };
        let whole = exposure(&Grid::read(&input).unwrap(), &p).unwrap();
        let pyr = crate::pyramid::Pyramid::open(&input).unwrap();
        crate::terrain::stream(&pyr, &output, margin(&p, 1.0), &mut |s| exposure(s, &p)).unwrap();
        let strips = Grid::read(&output).unwrap();
        for (a, b) in whole.data.iter().zip(&strips.data) {
            assert!(
                a.is_nan() && b.is_nan() || (a - b).abs() < 1e-4,
                "{a} frente a {b}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

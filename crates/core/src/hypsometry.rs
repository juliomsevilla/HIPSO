//! Curva hipsométrica de un MDT (o de las partes de él que cubre cada polígono): qué fracción del
//! área queda por encima de cada altura. Es la forma de resumir cómo se reparte la superficie de
//! una cuenca, una finca o un rodal entre sus cotas: una curva abombada dice que la mayor parte del
//! área está alta, una cóncava, que está baja. La integral hipsométrica (Strahler, 1952) es el
//! área bajo la curva con los ejes llevados a 0-1; sale de la media, la mínima y la máxima:
//! `(media − mínima) / (máxima − mínima)` (Pike y Wilson, 1971).
//!
//! Una celda pertenece a una zona cuando su centro está dentro del polígono (como en la estadística
//! zonal); las celdas vacías se omiten. Cada zona es independiente, de modo que se calculan en
//! paralelo.

use rayon::prelude::*;

use crate::grid::Grid;
use crate::vector::Region;
use crate::{Error, Result};

/// La curva de una zona.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub name: String,
    /// Celdas con valor dentro de la zona.
    pub cells: u64,
    /// Su área, en unidades del mapa al cuadrado.
    pub area: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    /// Integral hipsométrica, de 0 a 1 (NaN si la zona es llana o no tiene celdas).
    pub integral: f64,
    /// En cada altura `min + j·(max − min)/bins`, para `j` de 0 a `bins`: la fracción del área de
    /// la zona que está a esa altura o por encima.
    pub area_above: Vec<f64>,
}

impl Curve {
    /// La altura de cada punto de la curva.
    pub fn height(&self, j: usize) -> f64 {
        let bins = self.area_above.len().saturating_sub(1).max(1);
        self.min + (self.max - self.min) * j as f64 / bins as f64
    }
}

/// Las curvas de `g`: una por región, o una del ráster entero si no se dan regiones. `bins` son los
/// intervalos de altura (de 10 a 1 000); `z` multiplica las alturas.
pub fn hypsometry(g: &Grid, z: f64, regions: Option<&[Region]>, bins: usize) -> Result<Vec<Curve>> {
    if !(10..=1000).contains(&bins) {
        return Err(Error::Param(
            "los intervalos de la curva hipsométrica deben estar entre 10 y 1 000".into(),
        ));
    }
    if !(g.cell > 0.0) || !(z > 0.0) {
        return Err(Error::Param("la celda y el factor Z deben ser positivos".into()));
    }
    Ok(match regions {
        None => {
            let values: Vec<f64> = g
                .data
                .iter()
                .filter(|v| !v.is_nan())
                .map(|v| f64::from(*v) * z)
                .collect();
            vec![curve("todo el ráster", &values, g.cell, bins)]
        }
        Some(rs) => rs
            .par_iter()
            .map(|r| {
                let v: Vec<f64> = crate::zonal::cell_values(g, r).iter().map(|v| v * z).collect();
                curve(&r.name, &v, g.cell, bins)
            })
            .collect(),
    })
}

fn curve(name: &str, values: &[f64], cell: f64, bins: usize) -> Curve {
    let n = values.len();
    if n == 0 {
        return Curve {
            name: name.to_string(),
            cells: 0,
            area: 0.0,
            min: f64::NAN,
            max: f64::NAN,
            mean: f64::NAN,
            integral: f64::NAN,
            area_above: Vec::new(),
        };
    }
    let (mut min, mut max, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    for v in values {
        min = min.min(*v);
        max = max.max(*v);
        sum += v;
    }
    let mean = sum / n as f64;
    let span = max - min;
    let mut area_above = vec![0.0; bins + 1];
    if span > 0.0 {
        // histograma en `bins` intervalos; el máximo cae en el último
        let mut hist = vec![0u64; bins];
        for v in values {
            hist[(((v - min) / span * bins as f64) as usize).min(bins - 1)] += 1;
        }
        // por encima del borde inferior del intervalo j: los de j en adelante
        let mut above = 0u64;
        for j in (0..bins).rev() {
            above += hist[j];
            area_above[j] = above as f64 / n as f64;
        }
        // en la altura máxima solo queda lo que la iguala
        area_above[bins] = values.iter().filter(|v| **v >= max).count() as f64 / n as f64;
    } else {
        area_above.fill(1.0);
    }
    Curve {
        name: name.to_string(),
        cells: n as u64,
        area: n as f64 * cell * cell,
        min,
        max,
        mean,
        integral: if span > 0.0 { (mean - min) / span } else { f64::NAN },
        area_above,
    }
}

/// La tabla de curvas como CSV: una fila por zona y punto de curva.
pub fn write_csv(path: &std::path::Path, curves: &[Curve]) -> Result<()> {
    use std::fmt::Write;
    let mut s = String::from("Zona,Altura,Altura_rel,Area_rel_sobre,Area\n");
    for c in curves {
        if c.cells == 0 {
            continue;
        }
        let span = c.max - c.min;
        for (j, a) in c.area_above.iter().enumerate() {
            let rel = if span > 0.0 { j as f64 / (c.area_above.len() - 1) as f64 } else { 0.0 };
            let name = c.name.replace('"', "\"\"");
            let _ = writeln!(s, "\"{name}\",{:.3},{rel:.4},{a:.5},{:.2}", c.height(j), a * c.area);
        }
    }
    Ok(crate::paths::write_atomic(path, s)?)
}

/// Una línea por zona con lo esencial, para el informe.
pub fn describe(curves: &[Curve]) -> String {
    curves
        .iter()
        .map(|c| {
            if c.cells == 0 {
                format!("{}: sin celdas con valor", c.name)
            } else {
                format!(
                    "{}: {:.1} ha, alturas de {:.1} a {:.1} (media {:.1}), integral hipsométrica {}",
                    c.name,
                    c.area / 1e4,
                    c.min,
                    c.max,
                    c.mean,
                    if c.integral.is_nan() { "—".to_string() } else { format!("{:.3}", c.integral) }
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(cols: usize, rows: usize, f: impl Fn(usize, usize) -> f32) -> Result<Grid> {
        let mut g = Grid::new(0.0, 0.0, 10.0, cols, rows)?;
        for r in 0..rows {
            for c in 0..cols {
                g.data[r * cols + c] = f(c, r);
            }
        }
        Ok(g)
    }

    #[test]
    fn a_uniform_slope_has_a_straight_curve_and_integral_one_half() -> Result<()> {
        // 100 alturas repartidas por igual de 0 a 99: el área sobre una altura es lineal
        let g = ramp(100, 20, |c, _| c as f32)?;
        let curves = hypsometry(&g, 1.0, None, 100)?;
        let c = &curves[0];
        assert_eq!((c.cells, c.min, c.max), (2000, 0.0, 99.0));
        assert!((c.integral - 0.5).abs() < 1e-9, "{}", c.integral);
        assert!((c.area - 2000.0 * 100.0).abs() < 1e-6);
        // por encima de la mitad de la altura queda la mitad del área
        assert!((c.area_above[50] - 0.5).abs() < 0.02, "{}", c.area_above[50]);
        assert_eq!(c.area_above[0], 1.0);
        // la curva baja siempre
        assert!(c.area_above.windows(2).all(|w| w[1] <= w[0]));
        Ok(())
    }

    #[test]
    fn the_integral_is_the_area_under_the_curve() -> Result<()> {
        // un reparto sesgado: mucha superficie baja (valles) y poca alta
        let g = ramp(100, 20, |c, _| (c as f32 / 99.0).powi(3) * 100.0)?;
        let c = &hypsometry(&g, 1.0, None, 200)?[0];
        let bins = c.area_above.len() - 1;
        // regla del trapecio sobre la curva
        let area: f64 = c.area_above.windows(2).map(|w| (w[0] + w[1]) / 2.0).sum::<f64>() / bins as f64;
        assert!((area - c.integral).abs() < 0.01, "curva {area} fórmula {}", c.integral);
        assert!(c.integral < 0.4, "{}", c.integral);
        Ok(())
    }

    #[test]
    fn zones_are_curves_of_their_own_and_empty_cells_do_not_count() -> Result<()> {
        use crate::vector::{Polygon, Shape2};
        let mut g = ramp(100, 20, |c, _| c as f32)?;
        g.data[5] = f32::NAN;
        // x de 0 a 500 m (columnas 0 a 49) y de 500 a 1000 m
        let sq = |x0: f64, x1: f64, name: &str| Region {
            name: name.into(),
            shape: Shape2::Polygon(Polygon::new(vec![vec![[x0, 0.0], [x1, 0.0], [x1, 200.0], [x0, 200.0]]])),
            attrs: Vec::new(),
        };
        let rs = [sq(0.0, 500.0, "baja"), sq(500.0, 1000.0, "alta")];
        let cs = hypsometry(&g, 1.0, Some(&rs), 50)?;
        assert_eq!(cs[0].name, "baja");
        assert_eq!(cs[0].cells, 50 * 20 - 1, "50 columnas de 20 celdas, menos la vacía");
        assert!(cs[1].min >= 50.0 && cs[0].max < 50.0);
        assert!((cs[0].integral - 0.5).abs() < 0.01 && (cs[1].integral - 0.5).abs() < 0.01);
        Ok(())
    }

    #[test]
    fn a_flat_zone_has_no_integral_and_bad_arguments_are_refused() -> Result<()> {
        let g = ramp(10, 10, |_, _| 7.0)?;
        let c = &hypsometry(&g, 1.0, None, 20)?[0];
        assert!(c.integral.is_nan() && c.area_above.iter().all(|a| *a == 1.0));
        assert!(hypsometry(&g, 1.0, None, 5).is_err());
        assert!(hypsometry(&g, 0.0, None, 20).is_err());
        Ok(())
    }

    #[test]
    fn the_z_factor_scales_the_heights() -> Result<()> {
        let g = ramp(10, 10, |c, _| c as f32)?;
        let a = &hypsometry(&g, 1.0, None, 10)?[0];
        let b = &hypsometry(&g, 100.0, None, 10)?[0];
        assert_eq!(b.max, a.max * 100.0);
        assert!((a.integral - b.integral).abs() < 1e-12);
        Ok(())
    }
}

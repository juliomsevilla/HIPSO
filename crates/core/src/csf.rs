//! Filtro de simulación de tela para puntos de suelo (Zhang et al. 2016, «An Easy-to-Use Airborne
//! LiDAR Data Filtering Method Based on Cloth Simulation»; constantes como en la biblioteca CSF de
//! los autores, Apache-2.0).
//!
//! La nube se pone boca abajo y una tela de partículas cae sobre ella bajo la gravedad, sujeta por
//! muelles cuya rigidez es la rigidez; las partículas se detienen donde encuentran los puntos
//! (invertidos). Los puntos a menos de `threshold` de la tela asentada son suelo. Funciona en
//! memoria: ejecútese sobre teselas de tamaño acotado.

use crate::las::Point;
use crate::{Error, Result};

/// Máximo de partículas que puede tener la tela (8 bytes de altura y otros 8 de posición cada una).
const MAX_PARTICLES: f64 = (1u64 << 27) as f64;

#[derive(Clone, Debug, PartialEq)]
pub struct CsfParams {
    /// Distancia entre las partículas de la tela.
    pub resolution: f64,
    /// 1 (blanda, terreno empinado) a 3 (rígida, terreno llano).
    pub rigidness: u8,
    /// Altura sobre la tela hasta la que los puntos son suelo.
    pub threshold: f64,
    pub time_step: f64,
    pub iterations: u32,
}

impl Default for CsfParams {
    fn default() -> Self {
        Self {
            resolution: 0.5,
            rigidness: 1,
            threshold: 0.5,
            time_step: 0.65,
            iterations: 500,
        }
    }
}

/// Cuánto mueve una restricción una partícula libre, y cada una de dos, según la rigidez.
const SINGLE_MOVE: [f64; 4] = [0.0, 0.3, 0.51, 0.657];
const DOUBLE_MOVE: [f64; 4] = [0.0, 0.3, 0.42, 0.468];
const GRAVITY: f64 = 0.2;
const DAMPING: f64 = 0.01;
/// La tela se ha asentado cuando ninguna partícula se mueve más que esto en un paso.
const SETTLED: f64 = 0.005;

/// Qué puntos son suelo. El ruido y los puntos retenidos nunca son suelo y no participan. Una tela
/// demasiado fina para la extensión de la nube es un error, no un resultado vacío.
pub fn ground(pts: &[Point], p: &CsfParams) -> Result<Vec<bool>> {
    if !(1..=3).contains(&p.rigidness) {
        return Err(Error::Param(format!(
            "la rigidez de la tela es 1, 2 o 3, no {}",
            p.rigidness
        )));
    }
    let mut out = vec![false; pts.len()];
    let valid: Vec<usize> = (0..pts.len()).filter(|&i| !pts[i].is_noise()).collect();
    if valid.is_empty() {
        return Ok(out);
    }
    if !(p.resolution > 0.0) {
        return Err(Error::Param(
            "la resolución de la tela debe ser positiva".into(),
        ));
    }
    let (mut x0, mut y0, mut x1, mut y1, mut top) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for &i in &valid {
        let q = &pts[i];
        (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
        top = top.max(-q.z);
    }
    // Una tela dos partículas más ancha que la nube por cada lado.
    let r = p.resolution;
    let (ox, oy) = (x0 - 2.0 * r, y0 - 2.0 * r);
    // contado primero en coma flotante: una extensión enorme sobre una resolución diminuta
    // desbordaría el producto entero y daría una tela pequeña y errónea
    let (cols_f, rows_f) = (((x1 - ox) / r).ceil() + 3.0, ((y1 - oy) / r).ceil() + 3.0);
    if !(cols_f * rows_f <= MAX_PARTICLES) {
        return Err(Error::Param(format!(
            "una resolución de tela de {r} m es demasiado fina para esta zona ({cols_f} x {rows_f} partículas): usa una resolución mayor o teselas más pequeñas"
        )));
    }
    let (cols, rows) = (cols_f as usize, rows_f as usize);
    let n = cols * rows;
    // La altura de colisión de cada partícula: el punto invertido más alto (el punto más bajo) que
    // se redondea a ella.
    let mut ihv = vec![f64::NEG_INFINITY; n];
    for &i in &valid {
        let q = &pts[i];
        let c = ((((q.x - ox) / r).round()).max(0.0) as usize).min(cols - 1);
        let rr = ((((q.y - oy) / r).round()).max(0.0) as usize).min(rows - 1);
        let k = rr * cols + c;
        ihv[k] = ihv[k].max(-q.z);
    }
    fill_scanline(&mut ihv, cols, rows);

    // Tela: posiciones ahora y antes, libres o fijas.
    let start = top + 1.0;
    let mut z = vec![start; n];
    let mut old = vec![start; n];
    let mut free = vec![true; n];
    let rig = usize::from(p.rigidness);
    // La biblioteca de los autores escala la fuerza por el cuadrado del paso de tiempo cuando la
    // añade y otra vez cuando la integra: la tela cae g·dt⁴ por paso.
    let dt2 = p.time_step * p.time_step;
    let accel = -GRAVITY * dt2 * dt2;
    for _ in 0..p.iterations {
        let mut moved = 0.0f64;
        for k in 0..n {
            if !free[k] {
                continue;
            }
            let now = z[k];
            z[k] = now + (now - old[k]) * (1.0 - DAMPING) + accel;
            old[k] = now;
        }
        // Muelles entre los 8 vecinos (los 4 más cercanos y las 4 diagonales, como en la biblioteca
        // de los autores): cada partícula tira de cada vecina una vez, de modo que cada muelle se
        // relaja desde ambos extremos; las tablas de movimiento ya representan `rigidness`
        // repeticiones de la restricción.
        for rr in 0..rows {
            for c in 0..cols {
                let k = rr * cols + c;
                for j in [
                    (c > 0).then(|| k - 1),
                    (c + 1 < cols).then(|| k + 1),
                    (rr > 0).then(|| k - cols),
                    (rr + 1 < rows).then(|| k + cols),
                    (c > 0 && rr > 0).then(|| k - cols - 1),
                    (c + 1 < cols && rr > 0).then(|| k - cols + 1),
                    (c > 0 && rr + 1 < rows).then(|| k + cols - 1),
                    (c + 1 < cols && rr + 1 < rows).then(|| k + cols + 1),
                ]
                .into_iter()
                .flatten()
                {
                    let d = z[j] - z[k];
                    match (free[k], free[j]) {
                        (true, true) => {
                            z[k] += d * DOUBLE_MOVE[rig];
                            z[j] -= d * DOUBLE_MOVE[rig];
                        }
                        (true, false) => z[k] += d * SINGLE_MOVE[rig],
                        (false, true) => z[j] -= d * SINGLE_MOVE[rig],
                        (false, false) => {}
                    }
                }
            }
        }
        for k in 0..n {
            if free[k] {
                if z[k] < ihv[k] {
                    z[k] = ihv[k];
                    free[k] = false;
                }
                moved = moved.max((z[k] - old[k]).abs());
            }
        }
        if moved < SETTLED {
            break;
        }
    }

    // Suelo: a menos del umbral de la tela, interpolado bajo el punto.
    for &i in &valid {
        let q = &pts[i];
        let (fx, fy) = ((q.x - ox) / r, (q.y - oy) / r);
        let (c, rr) = (fx.floor() as usize, fy.floor() as usize);
        if c + 1 >= cols || rr + 1 >= rows {
            continue;
        }
        let (tx, ty) = (fx - c as f64, fy - rr as f64);
        let at = |c: usize, r: usize| z[r * cols + c];
        let s = (at(c, rr) * (1.0 - tx) + at(c + 1, rr) * tx) * (1.0 - ty)
            + (at(c, rr + 1) * (1.0 - tx) + at(c + 1, rr + 1) * tx) * ty;
        out[i] = (s - -q.z).abs() < p.threshold;
    }
    Ok(out)
}

/// Da a las partículas sin punto la altura de colisión más cercana a lo largo de su fila o columna,
/// como hace CSF (búsqueda por líneas de barrido) y, si no, la más baja.
fn fill_scanline(v: &mut [f64], cols: usize, rows: usize) {
    let src = v.to_vec();
    let low = src
        .iter()
        .copied()
        .filter(|h| h.is_finite())
        .fold(f64::INFINITY, f64::min);
    for r in 0..rows {
        for c in 0..cols {
            let k = r * cols + c;
            if src[k].is_finite() {
                continue;
            }
            let mut best: Option<(usize, f64)> = None;
            let mut look = |d: usize, h: f64| {
                if h.is_finite() && best.is_none_or(|b| d < b.0) {
                    best = Some((d, h));
                }
            };
            if let Some(d) = (1..=c).find(|d| src[k - d].is_finite()) {
                look(d, src[k - d]);
            }
            if let Some(d) = (1..cols - c).find(|d| src[k + d].is_finite()) {
                look(d, src[k + d]);
            }
            if let Some(d) = (1..=r).find(|d| src[k - d * cols].is_finite()) {
                look(d, src[k - d * cols]);
            }
            if let Some(d) = (1..rows - r).find(|d| src[k + d * cols].is_finite()) {
                look(d, src[k + d * cols]);
            }
            v[k] = best.map_or(low, |b| b.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64, z: f64) -> Point {
        Point {
            x,
            y,
            z,
            ..Default::default()
        }
    }

    #[test]
    fn a_cloth_too_fine_for_the_area_is_an_error_not_an_empty_result() {
        // 20 km de lado a 1 cm: 4·10¹² partículas
        let pts = [pt(0.0, 0.0, 1.0), pt(20_000.0, 20_000.0, 1.0)];
        let p = CsfParams {
            resolution: 0.01,
            ..CsfParams::default()
        };
        assert!(matches!(ground(&pts, &p), Err(Error::Param(_))));
        // una extensión tan grande que el número de partículas ni siquiera puede ser un entero
        let far = [pt(0.0, 0.0, 1.0), pt(1e300, 1e300, 1.0)];
        let p = CsfParams {
            resolution: 1e-6,
            ..CsfParams::default()
        };
        assert!(matches!(ground(&far, &p), Err(Error::Param(_))));
    }

    #[test]
    fn a_resolution_that_is_not_positive_is_an_error() {
        let pts = [pt(0.0, 0.0, 1.0)];
        for r in [0.0, -1.0, f64::NAN] {
            let p = CsfParams {
                resolution: r,
                ..CsfParams::default()
            };
            assert!(matches!(ground(&pts, &p), Err(Error::Param(_))), "{r}");
        }
        // sin puntos no participan: nada de lo que quejarse
        assert!(
            ground(
                &[],
                &CsfParams {
                    resolution: 0.0,
                    ..CsfParams::default()
                }
            )
            .is_ok()
        );
    }

    #[test]
    fn a_cloth_settles_on_the_ground_under_a_tree() -> Result<()> {
        let mut pts = Vec::new();
        for i in 0..60 {
            for j in 0..60 {
                pts.push(Point {
                    x: f64::from(i) * 0.5,
                    y: f64::from(j) * 0.5,
                    z: 50.0 + 0.02 * f64::from(i),
                    ..Default::default()
                });
            }
        }
        for i in 0..10 {
            for j in 0..10 {
                pts.push(Point {
                    x: 12.0 + f64::from(i) * 0.5,
                    y: 12.0 + f64::from(j) * 0.5,
                    z: 62.0,
                    ..Default::default()
                });
            }
        }
        let g = ground(&pts, &CsfParams::default())?;
        assert!(g[..3600].iter().filter(|g| **g).count() > 3500);
        assert!(g[3600..].iter().all(|g| !g));
        Ok(())
    }

    #[test]
    fn a_soft_cloth_does_not_sink_into_a_wide_roof() -> Result<()> {
        // terreno ondulado con un tejado plano de 15 x 12 m a 7 m sobre él: los muelles hacia sus 8
        // vecinos (los de cizalladura entre ellos) sostienen la tela a lo ancho del tejado, como en
        // la biblioteca de los autores; con solo los 4 más cercanos se hunde en el medio del tejado
        let terrain = |x: f64, y: f64| 100.0 + 6.0 * (x / 30.0).sin() + 4.0 * (y / 25.0).cos();
        let mut pts = Vec::new();
        let mut roof = Vec::new();
        for i in 0..286 {
            for j in 0..286 {
                let (x, y) = (f64::from(i) * 0.7, f64::from(j) * 0.7);
                let on_roof = (60.0..75.0).contains(&x) && (60.0..72.0).contains(&y);
                roof.push(on_roof);
                pts.push(pt(x, y, terrain(x, y) + if on_roof { 7.0 } else { 0.0 }));
            }
        }
        let g = ground(&pts, &CsfParams::default())?;
        let (mut roof_taken, mut roof_n, mut ground_lost, mut ground_n) = (0, 0, 0, 0);
        for (k, on_roof) in roof.iter().enumerate() {
            if *on_roof {
                roof_n += 1;
                roof_taken += usize::from(g[k]);
            } else {
                ground_n += 1;
                ground_lost += usize::from(!g[k]);
            }
        }
        assert!(
            roof_taken * 100 <= roof_n,
            "{roof_taken} of {roof_n} roof points taken"
        );
        assert!(
            ground_lost * 100 <= ground_n,
            "{ground_lost} of {ground_n} ground points lost"
        );
        Ok(())
    }
}

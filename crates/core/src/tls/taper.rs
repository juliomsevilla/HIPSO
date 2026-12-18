//! Curva de perfil del tronco (Kozak, Munro y Smith, 1969): con `x = h / H`,
//! `d² / D² = b1 · (x − 1) + b2 · (x² − 1)`. Vale cero en la punta por construcción, de modo que un
//! tronco medido solo en su parte baja se completa hasta la cima sin inventar un diámetro de punta.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaperPoint {
    pub h: f64,
    pub d: f64,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Taper {
    pub b1: f64,
    pub b2: f64,
    /// Diámetro de la curva a 1,3 m.
    pub dbh: f64,
    pub height: f64,
    pub rmse: f64,
}

const BREAST: f64 = 1.3;
/// Residuo (m) a partir del cual una sección pierde peso en el ajuste.
const HUBER: f64 = 0.02;

impl Taper {
    fn square(&self, h: f64) -> f64 {
        let x = h / self.height;
        (self.dbh * self.dbh * (self.b1 * (x - 1.0) + self.b2 * (x * x - 1.0))).max(0.0)
    }

    /// Diámetro (m) a la altura `h`; cero por encima de la punta.
    pub fn d(&self, h: f64) -> f64 {
        if h >= self.height {
            0.0
        } else {
            self.square(h).sqrt()
        }
    }

    /// Altura (m) a la que el tronco baja hasta el diámetro `d`, por encima de 1,3 m; la punta si
    /// la curva no llega a ese diámetro.
    pub fn height_at(&self, d: f64) -> f64 {
        if d >= self.d(BREAST) {
            return BREAST;
        }
        let (mut lo, mut hi) = (BREAST, self.height);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if self.d(mid) > d { lo = mid } else { hi = mid }
        }
        0.5 * (lo + hi)
    }
}

/// Ajusta la curva por mínimos cuadrados ponderados sobre `d²`, que es lineal en los dos
/// coeficientes, y repite cinco rondas con pesos de Huber para que una sección mala no doble la
/// curva. Solo cuentan las secciones por encima de 1 m, donde el tronco ya no tiene contrafuertes.
pub fn fit_taper(pts: &[TaperPoint], height: f64) -> Option<Taper> {
    let used: Vec<&TaperPoint> = pts
        .iter()
        .filter(|p| p.h > 1.0 && p.h < height && p.d > 0.0 && p.weight > 0.0)
        .collect();
    if used.len() < 6 || !(height > BREAST) {
        return None;
    }
    let (h_min, h_max) = used
        .iter()
        .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.h), a.1.max(p.h)));
    if (h_max - h_min) / height < 0.20 {
        return None;
    }
    let mut robust = vec![1.0; used.len()];
    let mut coef = [0.0; 2];
    for _ in 0..5 {
        let (mut s11, mut s12, mut s22, mut t1, mut t2) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (p, r) in used.iter().zip(&robust) {
            let x = p.h / height;
            let (a, b, y) = (x - 1.0, x * x - 1.0, p.d * p.d);
            let w = p.weight * r;
            s11 += w * a * a;
            s12 += w * a * b;
            s22 += w * b * b;
            t1 += w * a * y;
            t2 += w * b * y;
        }
        let det = s11 * s22 - s12 * s12;
        if det.abs() < 1e-12 {
            return None;
        }
        coef = [(t1 * s22 - t2 * s12) / det, (t2 * s11 - t1 * s12) / det];
        for (p, r) in used.iter().zip(robust.iter_mut()) {
            let x = p.h / height;
            let pred = (coef[0] * (x - 1.0) + coef[1] * (x * x - 1.0))
                .max(0.0)
                .sqrt();
            let res = (p.d - pred).abs();
            *r = if res <= HUBER { 1.0 } else { HUBER / res };
        }
    }
    let x0 = BREAST / height;
    let dbh2 = coef[0] * (x0 - 1.0) + coef[1] * (x0 * x0 - 1.0);
    if !(dbh2 > 0.0) {
        return None;
    }
    let dbh = dbh2.sqrt();
    let mut taper = Taper {
        b1: coef[0] / dbh2,
        b2: coef[1] / dbh2,
        dbh,
        height,
        rmse: 0.0,
    };
    let sse: f64 = used
        .iter()
        .map(|p| (p.d - taper.d(p.h)).powi(2) * p.weight)
        .sum();
    let wsum: f64 = used.iter().map(|p| p.weight).sum();
    taper.rmse = (sse / wsum).sqrt();
    // un tronco no engorda al subir: una curva que crece entre 1,3 m y la punta es un ajuste malo
    let grows = (0..200).any(|k| {
        let (a, b) = (
            BREAST + (height - BREAST) * k as f64 / 200.0,
            BREAST + (height - BREAST) * (k + 1) as f64 / 200.0,
        );
        taper.d(b) > taper.d(a) + 1e-9
    });
    (!grows).then_some(taper)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(d: f64, h: f64, b1: f64, b2: f64, hs: &[f64]) -> Vec<TaperPoint> {
        let t = Taper {
            b1,
            b2,
            dbh: d,
            height: h,
            rmse: 0.0,
        };
        hs.iter()
            .map(|&z| TaperPoint {
                h: z,
                d: t.d(z),
                weight: 1.0,
            })
            .collect()
    }

    /// Coeficientes que cumplen `b1 (x0 − 1) + b2 (x0² − 1) = 1` para `x0 = 1,3 / 20`.
    fn consistent_b() -> (f64, f64) {
        let x0 = 1.3 / 20.0;
        let b1 = -0.5;
        (b1, (1.0 - b1 * (x0 - 1.0)) / (x0 * x0 - 1.0))
    }

    #[test]
    fn the_taper_recovers_a_known_profile() -> Result<(), String> {
        let (b1, b2) = consistent_b();
        let hs: Vec<f64> = (0..30).map(|k| 1.5 + 0.55 * k as f64).collect();
        let pts = profile(0.30, 20.0, b1, b2, &hs);
        let fit = fit_taper(&pts, 20.0).ok_or("sin ajuste")?;
        let truth = Taper {
            b1,
            b2,
            dbh: 0.30,
            height: 20.0,
            rmse: 0.0,
        };
        for &h in &[1.3, 5.0, 10.0, 15.0, 19.0] {
            assert!((fit.d(h) - truth.d(h)).abs() <= 0.001, "h {h}");
        }
        assert!((fit.height_at(0.10) - truth.height_at(0.10)).abs() < 0.05);
        Ok(())
    }

    #[test]
    fn one_wild_section_does_not_bend_the_curve() -> Result<(), String> {
        let (b1, b2) = consistent_b();
        let hs: Vec<f64> = (0..30).map(|k| 1.5 + 0.55 * k as f64).collect();
        let mut pts = profile(0.30, 20.0, b1, b2, &hs);
        pts[10].d += 0.15;
        let fit = fit_taper(&pts, 20.0).ok_or("sin ajuste")?;
        let truth = Taper {
            b1,
            b2,
            dbh: 0.30,
            height: 20.0,
            rmse: 0.0,
        };
        assert!((fit.d(10.0) - truth.d(10.0)).abs() <= 0.01);
        Ok(())
    }

    #[test]
    fn five_sections_are_not_enough() {
        let (b1, b2) = consistent_b();
        let pts = profile(0.30, 20.0, b1, b2, &[2.0, 4.0, 6.0, 8.0, 10.0]);
        assert!(fit_taper(&pts, 20.0).is_none());
    }

    #[test]
    fn a_profile_that_grows_is_rejected() {
        let pts: Vec<TaperPoint> = (0..10)
            .map(|k| TaperPoint {
                h: 2.0 + k as f64,
                d: 0.1 + 0.02 * k as f64,
                weight: 1.0,
            })
            .collect();
        assert!(fit_taper(&pts, 20.0).is_none());
    }
}

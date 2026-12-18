//! Sección transversal de un tronco: círculo robusto y, si el arco visible lo permite, elipse.
//!
//! La sección se toma perpendicular al eje del tronco, no horizontal: un corte horizontal de un
//! tronco inclinado ensancha uno de los ejes. El radio que se devuelve es siempre el del círculo
//! de igual área, que es lo que conserva el volumen.

use crate::geom3::Frame;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Circle,
    /// `ratio` es el eje corto entre el largo; `angle` el del eje largo respecto a `u`, en radianes.
    Ellipse {
        ratio: f32,
        angle: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Poor,
    Fair,
    Good,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub center: [f64; 2],
    /// Radio del círculo de igual área; en una elipse, √(a·b).
    pub r: f64,
    pub shape: Shape,
    /// Proporción de los puntos que concuerdan con la forma.
    pub inliers: f32,
    /// Grados ocupados de 36 sectores de 10°.
    pub arc_deg: f32,
    pub rms: f32,
    pub grade: Grade,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectionParams {
    pub min_points: usize,
    /// Mayor tolerancia (m) a la que un punto concuerda con la forma.
    pub tol_max: f64,
    pub r_min: f64,
    pub r_max: f64,
}

impl Default for SectionParams {
    fn default() -> Self {
        Self {
            min_points: 25,
            tol_max: 0.04,
            r_min: 0.02,
            r_max: 1.5,
        }
    }
}

/// Puntos a menos de `half` del plano perpendicular al eje que pasa por el origen del marco, en
/// las coordenadas `u`, `v` del plano.
pub fn project(pts: &[[f32; 3]], f: &Frame, half: f64) -> Vec<[f32; 2]> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    pts.iter()
        .filter_map(|p| {
            let d = [
                f64::from(p[0]) - f.origin[0],
                f64::from(p[1]) - f.origin[1],
                f64::from(p[2]) - f.origin[2],
            ];
            (dot(d, f.axis).abs() <= half).then(|| [dot(d, f.u) as f32, dot(d, f.v) as f32])
        })
        .collect()
}

fn tolerance(r: f64, p: &SectionParams) -> f64 {
    (0.06 * r).clamp(0.015, p.tol_max.max(0.015))
}

fn circumcircle(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<([f64; 2], f64)> {
    let (ax, ay) = (f64::from(a[0]), f64::from(a[1]));
    let (bx, by) = (f64::from(b[0]) - ax, f64::from(b[1]) - ay);
    let (cx, cy) = (f64::from(c[0]) - ax, f64::from(c[1]) - ay);
    let d = 2.0 * (bx * cy - by * cx);
    if d.abs() < 1e-9 {
        return None;
    }
    let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
    let (ux, uy) = ((cy * b2 - by * c2) / d, (bx * c2 - cx * b2) / d);
    Some(([ax + ux, ay + uy], ux.hypot(uy)))
}

/// Círculo por mínimos cuadrados: Gauss-Newton sobre las distancias geométricas desde `start`.
fn refine_circle(pts: &[[f32; 2]], start: ([f64; 2], f64)) -> Option<([f64; 2], f64)> {
    let ([mut cx, mut cy], mut r) = start;
    for _ in 0..12 {
        let (mut a, mut b, mut c, mut g1, mut g2, mut g3, mut d, mut e, mut f) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for q in pts {
            let (u, v) = (f64::from(q[0]) - cx, f64::from(q[1]) - cy);
            let dist = u.hypot(v).max(1e-12);
            let res = dist - r;
            let j = [-u / dist, -v / dist, -1.0];
            a += j[0] * j[0];
            b += j[0] * j[1];
            c += j[1] * j[1];
            d += j[0] * j[2];
            e += j[1] * j[2];
            f += j[2] * j[2];
            g1 += j[0] * res;
            g2 += j[1] * res;
            g3 += j[2] * res;
        }
        let step = solve(
            &[vec![a, b, d], vec![b, c, e], vec![d, e, f]],
            &[g1, g2, g3],
        )?;
        cx -= step[0];
        cy -= step[1];
        r -= step[2];
        if step.iter().all(|s| s.abs() < 1e-7) {
            break;
        }
    }
    (r.is_finite() && r > 0.0).then_some(([cx, cy], r))
}

/// Resuelve un sistema pequeño por eliminación con pivote parcial.
fn solve(m: &[Vec<f64>], rhs: &[f64]) -> Option<Vec<f64>> {
    let n = rhs.len();
    let mut a: Vec<Vec<f64>> = m
        .iter()
        .zip(rhs)
        .map(|(row, &b)| row.iter().copied().chain([b]).collect())
        .collect();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, piv);
        for row in col + 1..n {
            let k = a[row][col] / a[col][col];
            for c in col..=n {
                a[row][c] -= k * a[col][c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|c| a[row][c] * x[c]).sum();
        x[row] = (a[row][n] - s) / a[row][row];
    }
    Some(x)
}

/// Círculo cuya circunferencia queda más cubierta de puntos concordantes. Los tripletes salen de
/// un generador propio con semilla fija para que el resultado no cambie de una vez a otra.
fn ransac_circle(
    pts: &[[f32; 2]],
    r_lo: f64,
    r_hi: f64,
    p: &SectionParams,
) -> Option<([f64; 2], f64)> {
    let n = pts.len();
    let mut state = 0x2545_F491_4F6C_DD1Du64 ^ (n as u64);
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let (mut best, mut best_score) = (None, 0usize);
    for _ in 0..1500 {
        let (i, j, k) = (next(), next(), next());
        if i == j || j == k || i == k {
            continue;
        }
        let Some((c, r)) = circumcircle(pts[i], pts[j], pts[k]) else {
            continue;
        };
        if r < r_lo || r > r_hi {
            continue;
        }
        let tol = tolerance(r, p);
        let mut sectors = [false; 36];
        let mut inliers = 0usize;
        for q in pts {
            let (u, v) = (f64::from(q[0]) - c[0], f64::from(q[1]) - c[1]);
            if (u.hypot(v) - r).abs() <= tol {
                inliers += 1;
                sectors[sector(u, v)] = true;
            }
        }
        // cuenta la cobertura de la circunferencia antes que el número de puntos: un círculo ancho
        // que roza varios troncos junta tantos puntos como uno verdadero, pero solo en tramos
        let covered = sectors.iter().filter(|s| **s).count();
        let score = covered * 100_000 + inliers;
        if score > best_score {
            (best, best_score) = (Some((c, r)), score);
        }
        // un círculo que ya cubre la circunferencia entera con casi todos los puntos no mejora
        if covered == 36 && inliers * 10 >= n * 9 {
            break;
        }
    }
    best
}

fn sector(u: f64, v: f64) -> usize {
    let a = v.atan2(u).rem_euclid(std::f64::consts::TAU);
    ((a / std::f64::consts::TAU * 36.0) as usize).min(35)
}

fn arc_degrees<'a>(pts: impl Iterator<Item = &'a [f32; 2]>, c: [f64; 2]) -> f32 {
    let mut sectors = [false; 36];
    for q in pts {
        sectors[sector(f64::from(q[0]) - c[0], f64::from(q[1]) - c[1])] = true;
    }
    sectors.iter().filter(|s| **s).count() as f32 * 10.0
}

#[derive(Clone, Copy)]
struct Ellipse {
    c: [f64; 2],
    a: f64,
    b: f64,
    theta: f64,
}

impl Ellipse {
    /// Distancia aproximada de Sampson de un punto a la elipse.
    fn sampson(&self, q: &[f32; 2]) -> f64 {
        let (u, v) = (f64::from(q[0]) - self.c[0], f64::from(q[1]) - self.c[1]);
        let (s, c) = self.theta.sin_cos();
        let (x, y) = (c * u + s * v, -s * u + c * v);
        let f = (x / self.a).powi(2) + (y / self.b).powi(2) - 1.0;
        let (gx, gy) = (2.0 * x / (self.a * self.a), 2.0 * y / (self.b * self.b));
        let (gu, gv) = (c * gx - s * gy, s * gx + c * gy);
        f / gu.hypot(gv).max(1e-12)
    }
    fn params(&self) -> [f64; 5] {
        [self.c[0], self.c[1], self.a, self.b, self.theta]
    }
    fn from(p: [f64; 5]) -> Self {
        Self {
            c: [p[0], p[1]],
            a: p[2],
            b: p[3],
            theta: p[4],
        }
    }
}

/// Elipse por Gauss-Newton sobre la distancia de Sampson (Taubin, 1991), desde el círculo.
fn refine_ellipse(pts: &[[f32; 2]], c: [f64; 2], r: f64) -> Option<Ellipse> {
    let mut e = Ellipse {
        c,
        a: r,
        b: r * 0.999,
        theta: 0.0,
    };
    let cost = |e: &Ellipse| pts.iter().map(|q| e.sampson(q).powi(2)).sum::<f64>();
    let mut lambda = 1e-3;
    let mut current = cost(&e);
    for _ in 0..15 {
        let base = e.params();
        let res: Vec<f64> = pts.iter().map(|q| e.sampson(q)).collect();
        let mut jac = vec![[0.0f64; 5]; pts.len()];
        for k in 0..5 {
            let h = 1e-6 * base[k].abs().max(1e-3);
            let mut shifted = base;
            shifted[k] += h;
            let es = Ellipse::from(shifted);
            for (i, (row, q)) in jac.iter_mut().zip(pts).enumerate() {
                row[k] = (es.sampson(q) - res[i]) / h;
            }
        }
        let mut jtj = vec![vec![0.0; 5]; 5];
        let mut jtr = vec![0.0; 5];
        for (row, &r_i) in jac.iter().zip(&res) {
            for i in 0..5 {
                jtr[i] += row[i] * r_i;
                for j in 0..5 {
                    jtj[i][j] += row[i] * row[j];
                }
            }
        }
        let mut improved = false;
        for _ in 0..6 {
            let mut m = jtj.clone();
            for (i, row) in m.iter_mut().enumerate() {
                row[i] *= 1.0 + lambda;
                row[i] += 1e-12;
            }
            let Some(step) = solve(&m, &jtr) else {
                lambda *= 10.0;
                continue;
            };
            let mut p = base;
            for i in 0..5 {
                p[i] -= step[i];
            }
            let cand = Ellipse::from(p);
            if cand.a > 0.0 && cand.b > 0.0 && cost(&cand) < current {
                current = cost(&cand);
                e = cand;
                lambda = (lambda * 0.3).max(1e-9);
                improved = true;
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    (e.a.is_finite() && e.b.is_finite()).then_some(e)
}

/// Ajusta la sección de un tronco a los puntos proyectados con [`project`]. `expected` es el
/// radio esperado (de la sección de debajo, por ejemplo): quien lo conoce evita los círculos
/// falsos, y por eso es lo único que permite aceptar un círculo con puntos en el interior.
pub fn fit_section(pts: &[[f32; 2]], expected: Option<f64>, p: &SectionParams) -> Option<Fit> {
    if pts.len() < p.min_points {
        return None;
    }
    let (mut lo, mut hi) = (p.r_min, p.r_max);
    if let Some(e) = expected {
        lo = lo.max(0.5 * e);
        hi = hi.min(1.6 * e);
    }
    if lo >= hi {
        return None;
    }
    // los tripletes se puntúan sobre una muestra regular: con miles de puntos en la rebanada el
    // coste de 1.500 candidatos domina y el círculo sale igual
    let stride = pts.len() / 600 + 1;
    let sample: Vec<[f32; 2]> = pts.iter().step_by(stride).copied().collect();
    let (c0, r0) = ransac_circle(&sample, lo, hi, p)?;
    let tol0 = tolerance(r0, p);
    let near: Vec<[f32; 2]> = pts
        .iter()
        .copied()
        .filter(|q| {
            (f64::from(q[0]) - c0[0]).hypot(f64::from(q[1]) - c0[1]) - r0 <= 1.5 * tol0
                && r0 - (f64::from(q[0]) - c0[0]).hypot(f64::from(q[1]) - c0[1]) <= 1.5 * tol0
        })
        .collect();
    let (c, r) = refine_circle(&near, (c0, r0))?;
    if r < lo || r > hi {
        return None;
    }
    let tol = tolerance(r, p);
    let dist = |q: &[f32; 2]| (f64::from(q[0]) - c[0]).hypot(f64::from(q[1]) - c[1]);
    let inside = pts.iter().filter(|q| dist(q) < 0.6 * r).count();
    let confirmed = expected.is_some_and(|e| (r - e).abs() <= 0.2 * e);
    if inside as f64 > 0.15 * pts.len() as f64 && !confirmed {
        return None;
    }
    let on: Vec<&[f32; 2]> = pts.iter().filter(|q| (dist(q) - r).abs() <= tol).collect();
    let arc = arc_degrees(on.iter().copied(), c);
    if arc < 60.0 {
        return None;
    }
    let share = on.len() as f32 / pts.len() as f32;
    let rms = (on.iter().map(|q| (dist(q) - r).powi(2)).sum::<f64>() / on.len().max(1) as f64)
        .sqrt() as f32;
    let mut fit = Fit {
        center: c,
        r,
        shape: Shape::Circle,
        inliers: share,
        arc_deg: arc,
        rms,
        grade: grade(arc, share),
    };

    if arc > 200.0 {
        let ring: Vec<[f32; 2]> = pts
            .iter()
            .copied()
            .filter(|q| (dist(q) - r).abs() <= 0.3 * r)
            .collect();
        if let Some(e) = refine_ellipse(&ring, c, r) {
            let (a, b) = (e.a.max(e.b), e.a.min(e.b));
            let theta = if e.a >= e.b {
                e.theta
            } else {
                e.theta + std::f64::consts::FRAC_PI_2
            };
            let req = (a * b).sqrt();
            let tol_e = tolerance(req, p);
            let on_e: Vec<&[f32; 2]> = pts.iter().filter(|q| e.sampson(q).abs() <= tol_e).collect();
            let share_e = on_e.len() as f32 / pts.len() as f32;
            if share_e >= share + 0.10 && b / a >= 0.5 && req >= lo && req <= hi {
                let arc_e = arc_degrees(on_e.iter().copied(), e.c);
                let rms_e = (on_e.iter().map(|q| e.sampson(q).powi(2)).sum::<f64>()
                    / on_e.len().max(1) as f64)
                    .sqrt() as f32;
                fit = Fit {
                    center: e.c,
                    r: req,
                    shape: Shape::Ellipse {
                        ratio: (b / a) as f32,
                        angle: theta.rem_euclid(std::f64::consts::PI) as f32,
                    },
                    inliers: share_e,
                    arc_deg: arc_e,
                    rms: rms_e,
                    grade: grade(arc_e, share_e),
                };
            }
        }
    }
    Some(fit)
}

fn grade(arc: f32, share: f32) -> Grade {
    if arc >= 300.0 && share >= 0.70 {
        Grade::Good
    } else if arc >= 180.0 && share >= 0.30 {
        Grade::Fair
    } else {
        Grade::Poor
    }
}

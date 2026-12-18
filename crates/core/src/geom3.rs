//! Geometría de nubes de puntos compartida: autovalores, covarianza y marcos perpendiculares a un eje.

/// Autovalores (el mayor primero) y autovector del mayor, por rotaciones de Jacobi.
pub fn eigen(m: [[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..12 {
        let (mut p, mut q, mut big) = (0, 1, a[0][1].abs());
        for (i, j) in [(0, 2), (1, 2)] {
            if a[i][j].abs() > big {
                (p, q, big) = (i, j, a[i][j].abs());
            }
        }
        if big < 1e-14 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let (c, s) = (1.0 / (t * t + 1.0).sqrt(), t / (t * t + 1.0).sqrt());
        for k in 0..3 {
            let (akp, akq) = (a[k][p], a[k][q]);
            a[k][p] = c * akp - s * akq;
            a[k][q] = s * akp + c * akq;
        }
        for k in 0..3 {
            let (apk, aqk) = (a[p][k], a[q][k]);
            a[p][k] = c * apk - s * aqk;
            a[q][k] = s * apk + c * aqk;
        }
        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);
            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }
    let mut vals = [a[0][0], a[1][1], a[2][2]];
    let k = (0..3)
        .max_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))
        .unwrap_or(0);
    vals.sort_by(|x, y| y.total_cmp(x));
    (vals, [v[0][k], v[1][k], v[2][k]])
}

pub fn covariance(pts: impl Iterator<Item = [f64; 3]> + Clone) -> ([f64; 3], [[f64; 3]; 3], usize) {
    let (mut n, mut m) = (0usize, [0.0; 3]);
    for p in pts.clone() {
        n += 1;
        for k in 0..3 {
            m[k] += p[k];
        }
    }
    if n == 0 {
        return (m, [[0.0; 3]; 3], 0);
    }
    for v in &mut m {
        *v /= n as f64;
    }
    let mut c = [[0.0; 3]; 3];
    for p in pts {
        let d = [p[0] - m[0], p[1] - m[1], p[2] - m[2]];
        for i in 0..3 {
            for j in 0..3 {
                c[i][j] += d[i] * d[j];
            }
        }
    }
    for row in &mut c {
        for v in row {
            *v /= n as f64;
        }
    }
    (m, c, n)
}

/// Marco ortonormal con `axis` normalizado y dos vectores `u`, `v` perpendiculares a él.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub axis: [f64; 3],
}

/// Marco en `origin` cuyo plano `u`-`v` es perpendicular a `axis`; con un eje nulo se toma la vertical.
pub fn frame(origin: [f64; 3], axis: [f64; 3]) -> Frame {
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let a = if n < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [axis[0] / n, axis[1] / n, axis[2] / n]
    };
    // el eje de coordenadas menos alineado con `a` evita un producto vectorial casi nulo
    let k = if a[0].abs() <= a[1].abs() && a[0].abs() <= a[2].abs() {
        0
    } else if a[1].abs() <= a[2].abs() {
        1
    } else {
        2
    };
    let mut e = [0.0; 3];
    e[k] = 1.0;
    let cross = |p: [f64; 3], q: [f64; 3]| {
        [
            p[1] * q[2] - p[2] * q[1],
            p[2] * q[0] - p[0] * q[2],
            p[0] * q[1] - p[1] * q[0],
        ]
    };
    let u0 = cross(a, e);
    let m = (u0[0] * u0[0] + u0[1] * u0[1] + u0[2] * u0[2]).sqrt();
    let u = [u0[0] / m, u0[1] / m, u0[2] / m];
    let v = cross(a, u);
    Frame {
        origin,
        u,
        v,
        axis: a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    #[test]
    fn a_frame_is_orthonormal_for_any_axis() {
        let axes = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.3, -0.5, 0.8],
            [0.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
        ];
        for ax in axes {
            let f = frame([1.0, 2.0, 3.0], ax);
            for (p, q, want) in [
                (f.u, f.u, 1.0),
                (f.v, f.v, 1.0),
                (f.axis, f.axis, 1.0),
                (f.u, f.v, 0.0),
                (f.u, f.axis, 0.0),
                (f.v, f.axis, 0.0),
            ] {
                assert!((dot(p, q) - want).abs() < 1e-9, "{ax:?}");
            }
        }
    }
}

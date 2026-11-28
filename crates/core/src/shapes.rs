//! Formas regulares para digitalizar: rectángulo, rectángulo girado y círculo, como anillos cerrados
//! que se añaden a una capa de líneas o de polígonos.

/// Cuántos lados tiene el polígono que aproxima un círculo.
pub const CIRCLE_SIDES: usize = 96;

/// El rectángulo de lados paralelos a los ejes que tiene `a` y `b` en esquinas opuestas.
pub fn rectangle(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    vec![a, [b[0], a[1]], b, [a[0], b[1]], a]
}

/// El rectángulo girado cuyo primer lado va de `a` a `b` y cuyo ancho llega hasta el punto `c`
/// (la distancia de `c` a la recta `ab`, del lado en que esté). Sin ancho, no hay rectángulo.
pub fn rotated_rectangle(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<Vec<[f64; 2]>> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return None;
    }
    // la normal unitaria y la distancia con signo de c a la recta
    let n = [-dy / len, dx / len];
    let w = (c[0] - a[0]) * n[0] + (c[1] - a[1]) * n[1];
    if w == 0.0 {
        return None;
    }
    let off = [n[0] * w, n[1] * w];
    Some(vec![a, b, [b[0] + off[0], b[1] + off[1]], [a[0] + off[0], a[1] + off[1]], a])
}

/// Un círculo de centro `c` que pasa por `p`, como un polígono de [`CIRCLE_SIDES`] lados con sus
/// vértices sobre la circunferencia (el primero, en `p`). Sin radio, no hay círculo.
pub fn circle(c: [f64; 2], p: [f64; 2]) -> Option<Vec<[f64; 2]>> {
    let r = (p[0] - c[0]).hypot(p[1] - c[1]);
    if r == 0.0 {
        return None;
    }
    let phase = (p[1] - c[1]).atan2(p[0] - c[0]);
    let mut ring: Vec<[f64; 2]> = (0..CIRCLE_SIDES)
        .map(|k| {
            let t = phase + std::f64::consts::TAU * k as f64 / CIRCLE_SIDES as f64;
            [c[0] + r * t.cos(), c[1] + r * t.sin()]
        })
        .collect();
    ring.push(ring[0]);
    Some(ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(r: &[[f64; 2]]) -> f64 {
        r.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0
    }

    #[test]
    fn rectangle_is_closed_with_the_given_corners() {
        let r = rectangle([1.0, 2.0], [4.0, 6.0]);
        assert_eq!((r.len(), r[0], r[2], r[4]), (5, [1.0, 2.0], [4.0, 6.0], [1.0, 2.0]));
        assert!((area(&r) - 12.0).abs() < 1e-12);
    }

    #[test]
    fn rotated_rectangle_keeps_right_angles_and_takes_its_width_from_the_third_point() {
        // un lado inclinado a 45°: 10 de largo y 4 de ancho
        let a = [0.0, 0.0];
        let b = [10.0 / 2f64.sqrt(), 10.0 / 2f64.sqrt()];
        let side = [-1.0 / 2f64.sqrt(), 1.0 / 2f64.sqrt()];
        let c = [b[0] + side[0] * 4.0, b[1] + side[1] * 4.0];
        let r = rotated_rectangle(a, b, c).unwrap_or_default();
        assert_eq!(r.len(), 5);
        assert!((area(&r) - 40.0).abs() < 1e-9, "{}", area(&r));
        // el otro lado de la recta da el rectángulo del otro lado, con la misma área
        let c2 = [b[0] - side[0] * 4.0, b[1] - side[1] * 4.0];
        let r2 = rotated_rectangle(a, b, c2).unwrap_or_default();
        assert!((area(&r2) - 40.0).abs() < 1e-9);
        assert!(rotated_rectangle(a, a, c).is_none() && rotated_rectangle(a, b, [b[0] / 2.0, b[1] / 2.0]).is_none());
    }

    #[test]
    fn circle_passes_through_the_point_and_its_area_is_close_to_pi_r2() {
        let ring = circle([10.0, 20.0], [15.0, 20.0]).unwrap_or_default();
        assert_eq!(ring.len(), CIRCLE_SIDES + 1);
        assert_eq!(ring[0], [15.0, 20.0]);
        assert_eq!(ring[0], ring[CIRCLE_SIDES]);
        assert!(ring.iter().all(|p| ((p[0] - 10.0).hypot(p[1] - 20.0) - 5.0).abs() < 1e-9));
        let a = area(&ring);
        assert!((a - std::f64::consts::PI * 25.0).abs() / (std::f64::consts::PI * 25.0) < 0.001, "{a}");
        assert!(circle([1.0, 1.0], [1.0, 1.0]).is_none());
    }
}

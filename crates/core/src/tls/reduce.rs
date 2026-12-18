//! Homogeneización de una nube de escáner terrestre: la densidad cae con el cuadrado de la
//! distancia al escáner, y los pasos siguientes (anisotropía, grafos) se estabilizan si el
//! reparto de puntos es parejo.

use rayon::prelude::*;

/// Mezcla de 64 bits (splitmix64): da un azar que solo depende del índice y la semilla, no de
/// cuántos hilos reparten el trabajo.
fn mix(index: u64, seed: u64) -> u64 {
    let mut z = index
        .wrapping_add(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn cell(p: &[f32; 3], voxel: f32) -> [i32; 3] {
    [
        (p[0] / voxel).floor() as i32,
        (p[1] / voxel).floor() as i32,
        (p[2] / voxel).floor() as i32,
    ]
}

/// Índices, en orden ascendente, de los puntos que se conservan: el más cercano al baricentro de
/// cada vóxel de lado `voxel`, y después puntos descartados elegidos al azar hasta sumar
/// `give_back` veces los conservados (0 no devuelve ninguno).
///
/// Devolver una parte evita dejar huecos en vóxeles que tenían un solo punto de una rama fina.
/// El resultado no depende del número de hilos.
pub fn reduce(pts: &[[f32; 3]], voxel: f32, give_back: f32, seed: u64) -> Vec<u32> {
    if pts.is_empty() || !(voxel > 0.0) {
        return Vec::new();
    }
    let mut order: Vec<([i32; 3], u32)> = pts
        .par_iter()
        .enumerate()
        .map(|(i, p)| (cell(p, voxel), i as u32))
        .collect();
    // la clave incluye el índice: orden total, sin empates que dependan del algoritmo
    order.par_sort_unstable();

    let mut starts = vec![0usize];
    starts.extend((1..order.len()).filter(|&k| order[k].0 != order[k - 1].0));
    starts.push(order.len());

    let mut kept: Vec<u32> = starts
        .par_windows(2)
        .map(|w| {
            let group = &order[w[0]..w[1]];
            let n = group.len() as f64;
            let mut c = [0.0f64; 3];
            for &(_, i) in group {
                for (a, v) in c.iter_mut().zip(pts[i as usize]) {
                    *a += f64::from(v);
                }
            }
            c.iter_mut().for_each(|a| *a /= n);
            let dist = |i: u32| {
                let p = pts[i as usize];
                (0..3)
                    .map(|d| (f64::from(p[d]) - c[d]).powi(2))
                    .sum::<f64>()
            };
            // los índices del grupo ya van ascendentes: ante un empate gana el menor
            group
                .iter()
                .map(|&(_, i)| i)
                .min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
                .unwrap_or(group[0].1)
        })
        .collect();

    let extra = (give_back.max(0.0) * kept.len() as f32).round() as usize;
    if extra > 0 {
        kept.par_sort_unstable();
        let mut rest: Vec<u32> = (0..pts.len() as u32)
            .filter(|i| kept.binary_search(i).is_err())
            .collect();
        rest.par_sort_unstable_by_key(|&i| (mix(u64::from(i), seed), i));
        rest.truncate(extra);
        kept.extend(rest);
    }
    kept.par_sort_unstable();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(s: &mut u64) -> f32 {
        *s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*s >> 40) as f32 / (1u64 << 24) as f32
    }

    fn cloud(n: usize) -> Vec<[f32; 3]> {
        let mut s = 7;
        (0..n)
            .map(|_| [lcg(&mut s) * 2.0, lcg(&mut s) * 2.0, lcg(&mut s) * 2.0])
            .collect()
    }

    #[test]
    fn one_point_per_voxel_without_give_back() {
        let pts = cloud(20_000);
        let kept = reduce(&pts, 0.1, 0.0, 1);
        let mut cells: Vec<[i32; 3]> = pts.iter().map(|p| cell(p, 0.1)).collect();
        cells.sort_unstable();
        cells.dedup();
        assert_eq!(kept.len(), cells.len());
        let mut kept_cells: Vec<[i32; 3]> =
            kept.iter().map(|&i| cell(&pts[i as usize], 0.1)).collect();
        kept_cells.sort_unstable();
        kept_cells.dedup();
        assert_eq!(kept_cells.len(), kept.len());
        assert!(kept.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn the_point_closest_to_the_barycentre_is_kept() {
        let pts = [
            [0.01, 0.01, 0.01],
            [0.05, 0.05, 0.05],
            [0.09, 0.09, 0.09],
            [0.02, 0.01, 0.01],
        ];
        assert_eq!(reduce(&pts, 1.0, 0.0, 0), vec![1]);
    }

    #[test]
    fn give_back_adds_the_requested_share() {
        let pts = cloud(20_000);
        let base = reduce(&pts, 0.1, 0.0, 1).len();
        let with = reduce(&pts, 0.1, 0.10, 1);
        assert_eq!(with.len(), base + (base as f32 * 0.10).round() as usize);
        let mut sorted = with.clone();
        sorted.dedup();
        assert_eq!(sorted.len(), with.len());
    }

    #[test]
    fn the_result_does_not_depend_on_the_thread_count() -> Result<(), rayon::ThreadPoolBuildError> {
        let pts = cloud(50_000);
        let run = |n: usize| -> Result<Vec<u32>, rayon::ThreadPoolBuildError> {
            Ok(rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()?
                .install(|| reduce(&pts, 0.05, 0.10, 9)))
        };
        assert_eq!(run(1)?, run(10)?);
        Ok(())
    }

    #[test]
    fn a_noisy_cylinder_keeps_its_radial_spread_within_a_fifth() {
        let mut s = 3;
        let pts: Vec<[f32; 3]> = (0..60_000)
            .map(|_| {
                let (a, z) = (lcg(&mut s) * std::f32::consts::TAU, lcg(&mut s) * 3.0);
                let r = 0.15 + 0.01 * (lcg(&mut s) + lcg(&mut s) + lcg(&mut s) - 1.5) * 2.0;
                [r * a.cos(), r * a.sin(), z]
            })
            .collect();
        let spread = |idx: &mut dyn Iterator<Item = usize>| {
            let r: Vec<f64> = idx
                .map(|i| f64::from(pts[i][0]).hypot(f64::from(pts[i][1])))
                .collect();
            let m = r.iter().sum::<f64>() / r.len() as f64;
            (r.iter().map(|v| (v - m).powi(2)).sum::<f64>() / r.len() as f64).sqrt()
        };
        let before = spread(&mut (0..pts.len()));
        let kept = reduce(&pts, 0.05, 0.10, 1);
        let after = spread(&mut kept.iter().map(|&i| i as usize));
        // un vóxel reparte por igual los puntos de la cola y del centro, así que la dispersión puede
        // crecer algo; no debe pasar de un quinto
        assert!(after <= before * 1.2, "{after} frente a {before}");
    }
}

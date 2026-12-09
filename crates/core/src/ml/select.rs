//! Importancia por permutación y selección de las variables que suman una parte de ella.
//!
//! La importancia de impureza de los árboles favorece a las variables continuas y a las de muchos
//! valores distintos (Strobl et al. 2007); la de permutación mide cuánto empeora el modelo con datos
//! que no vio cuando se desordenan los valores de una variable (Breiman 2001), así que sirve para
//! cualquier modelo.

use rayon::prelude::*;

use super::Rng;

/// Cuánto empeora la medida de calidad al desordenar cada variable. `score(x)` evalúa el modelo
/// sobre las filas `x` (por filas) y devuelve una calidad: mayor es mejor. Se repite `repeats`
/// veces por variable y se promedia.
pub fn permutation_importance(
    x: &[f32],
    p: usize,
    repeats: usize,
    seed: u64,
    score: &(dyn Fn(&[f32]) -> f64 + Sync),
) -> Vec<f64> {
    let base = score(x);
    let n = x.len() / p.max(1);
    (0..p)
        .into_par_iter()
        .map(|f| {
            let mut rng =
                Rng(seed.wrapping_add((f as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
            let mut work = x.to_vec();
            let mut drop = 0.0;
            for _ in 0..repeats.max(1) {
                let mut perm: Vec<usize> = (0..n).collect();
                for i in (1..n).rev() {
                    perm.swap(i, rng.below(i + 1));
                }
                for (i, &j) in perm.iter().enumerate() {
                    work[i * p + f] = x[j * p + f];
                }
                drop += base - score(&work);
            }
            drop / repeats.max(1) as f64
        })
        .collect()
}

/// Las variables, de más a menos importantes, hasta que suman `share` (0 a 1) de la importancia
/// total. Una importancia negativa (la variable estorba) cuenta como cero. Siempre queda al menos
/// una. Devuelve los índices ordenados de menor a mayor.
pub fn keep_share(importance: &[f64], share: f64) -> Vec<usize> {
    let pos: Vec<f64> = importance.iter().map(|&v| v.max(0.0)).collect();
    let total: f64 = pos.iter().sum();
    let mut order: Vec<usize> = (0..pos.len()).collect();
    order.sort_by(|&a, &b| pos[b].total_cmp(&pos[a]).then(a.cmp(&b)));
    if total <= 0.0 || share >= 1.0 {
        return (0..pos.len()).collect();
    }
    let mut acc = 0.0;
    let mut kept = Vec::new();
    for &f in &order {
        kept.push(f);
        acc += pos[f] / total;
        if acc >= share - 1e-12 {
            break;
        }
    }
    kept.sort_unstable();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_variable_the_model_uses_matters_and_the_share_keeps_it() {
        let mut r = Rng(3);
        let n = 500;
        let x: Vec<f32> = (0..n * 3).map(|_| r.unit() as f32).collect();
        // el "modelo" acierta cuando mira la variable 1
        let y: Vec<f32> = (0..n).map(|i| f32::from(x[i * 3 + 1] > 0.5)).collect();
        let score = |x: &[f32]| -> f64 {
            let hits = (0..n)
                .filter(|&i| f32::from(x[i * 3 + 1] > 0.5) == y[i])
                .count();
            hits as f64 / n as f64
        };
        let imp = permutation_importance(&x, 3, 5, 1, &score);
        assert!(
            imp[1] > 0.3 && imp[0].abs() < 1e-9 && imp[2].abs() < 1e-9,
            "{imp:?}"
        );
        assert_eq!(keep_share(&imp, 0.9), vec![1]);
    }

    #[test]
    fn share_walks_down_the_ranking() {
        let imp = [0.5, 0.3, 0.15, 0.05, -0.1];
        assert_eq!(keep_share(&imp, 0.7), vec![0, 1]);
        assert_eq!(keep_share(&imp, 0.9), vec![0, 1, 2]);
        assert_eq!(keep_share(&imp, 1.0), vec![0, 1, 2, 3, 4]);
    }
}

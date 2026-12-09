//! Reparto de las muestras entre entrenamiento y prueba.
//!
//! Los píxeles vecinos se parecen, así que repartir píxel a píxel mete en la prueba muestras casi
//! idénticas a las del entrenamiento y la exactitud sale inflada (Roberts et al. 2017). Por eso el
//! reparto por defecto es por elemento: todos los píxeles de un polígono van al mismo lado.

use std::collections::BTreeMap;

use super::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitBy {
    /// Todos los píxeles de un elemento de la capa van al mismo lado.
    Element,
    /// Bloques cuadrados de la rejilla (de `block` píxeles de lado) enteros a un lado.
    Block,
    /// Píxel a píxel al azar: solo para puntos aislados.
    Cell,
}

pub struct Split {
    /// `true` para las muestras de prueba.
    pub test: Vec<bool>,
    pub notes: Vec<String>,
}

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        v.swap(i, rng.below(i + 1));
    }
}

/// Reparte las muestras. `class` es la clase de cada una (o `None` con un valor continuo, sin
/// estratificar), `element` su elemento y `pixel` su fila y columna. `fraction` es la parte que va a
/// la prueba.
pub fn split(
    by: SplitBy,
    fraction: f64,
    block: usize,
    class: Option<&[u32]>,
    element: &[u32],
    pixel: &[(usize, usize)],
    seed: u64,
) -> Split {
    let n = element.len();
    let mut rng = Rng(seed ^ 0xA076_1D64_78BD_642F);
    let mut test = vec![false; n];
    let mut notes = Vec::new();
    let strata: BTreeMap<u32, Vec<usize>> = {
        let mut m: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for i in 0..n {
            m.entry(class.map_or(0, |c| c[i])).or_default().push(i);
        }
        m
    };
    for (cl, idx) in &strata {
        // la unidad que se reparte entera: el elemento, el bloque o la muestra
        let key = |i: usize| -> u64 {
            match by {
                SplitBy::Element => u64::from(element[i]),
                SplitBy::Block => {
                    let b = block.max(1);
                    ((pixel[i].0 / b) as u64) << 32 | (pixel[i].1 / b) as u64
                }
                SplitBy::Cell => i as u64,
            }
        };
        let mut units: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for &i in idx {
            units.entry(key(i)).or_default().push(i);
        }
        let mut order: Vec<u64> = units.keys().copied().collect();
        if order.len() < 2 {
            notes.push(format!(
                "la clase {cl} tiene un solo {}: va entera al entrenamiento y no se puede probar",
                match by {
                    SplitBy::Element => "elemento",
                    SplitBy::Block => "bloque",
                    SplitBy::Cell => "píxel",
                }
            ));
            continue;
        }
        shuffle(&mut order, &mut rng);
        let want = (idx.len() as f64 * fraction).ceil() as usize;
        let mut got = 0;
        for (taken, u) in order.iter().enumerate() {
            // siempre queda al menos una unidad para entrenar
            if got >= want || taken + 1 == order.len() {
                break;
            }
            for &i in &units[u] {
                test[i] = true;
            }
            got += units[u].len();
        }
    }
    Split { test, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_never_straddles_the_two_sides_and_each_class_is_tested() {
        // 2 clases × 10 polígonos de 50 píxeles
        let mut class = Vec::new();
        let mut element = Vec::new();
        let mut pixel = Vec::new();
        for e in 0..20u32 {
            for k in 0..50 {
                class.push(e / 10);
                element.push(e);
                pixel.push((e as usize, k));
            }
        }
        let s = split(SplitBy::Element, 0.3, 0, Some(&class), &element, &pixel, 4);
        for e in 0..20u32 {
            let sides: Vec<bool> = (0..element.len())
                .filter(|&i| element[i] == e)
                .map(|i| s.test[i])
                .collect();
            assert!(sides.iter().all(|&v| v == sides[0]));
        }
        for c in 0..2u32 {
            let t = (0..class.len())
                .filter(|&i| class[i] == c && s.test[i])
                .count();
            assert_eq!(t, 3 * 50, "clase {c}");
        }
        // misma semilla, mismo reparto
        let again = split(SplitBy::Element, 0.3, 0, Some(&class), &element, &pixel, 4);
        assert_eq!(s.test, again.test);
    }

    #[test]
    fn a_class_with_one_element_is_not_split() {
        let class = [0u32, 0, 1, 1, 1, 1];
        let element = [0u32, 0, 1, 1, 2, 2];
        let pixel = [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)];
        let s = split(SplitBy::Element, 0.5, 0, Some(&class), &element, &pixel, 1);
        assert!(!s.test[0] && !s.test[1]);
        assert!(!s.notes.is_empty());
    }
}

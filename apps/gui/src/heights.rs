//! Las alturas de una capa 3D (PolyLineZ, PolygonZ, PointZ de un archivo de CAD, por ejemplo). El
//! editor trabaja en planta, así que las alturas se guardan aparte, por posición, y se devuelven al
//! escribir la capa: un vértice que no se ha tocado recupera la suya y uno movido o insertado toma la
//! del vértice original más cercano.

use std::collections::HashMap;

pub struct HeightIndex {
    exact: HashMap<(u64, u64), f64>,
    cell: f64,
    grid: HashMap<(i64, i64), Vec<([f64; 2], f64)>>,
}

impl HeightIndex {
    pub fn new(points: &[([f64; 2], f64)]) -> Self {
        let finite: Vec<&([f64; 2], f64)> = points.iter().filter(|(p, z)| p[0].is_finite() && p[1].is_finite() && z.is_finite()).collect();
        let b = finite.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, (p, _)| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        });
        let n = finite.len().max(1) as f64;
        // una celda con unos cuantos vértices de media, para que la búsqueda del más cercano sea corta
        let diagonal = (b[2] - b[0]).hypot(b[3] - b[1]);
        let cell = (((b[2] - b[0]) * (b[3] - b[1])).abs() / n).sqrt().max(diagonal / n).max(1e-3) * 2.0;
        let mut me = Self { exact: HashMap::new(), cell, grid: HashMap::new() };
        for (p, z) in finite {
            me.exact.insert((p[0].to_bits(), p[1].to_bits()), *z);
            me.grid.entry(me.key(*p)).or_default().push((*p, *z));
        }
        me
    }

    fn key(&self, p: [f64; 2]) -> (i64, i64) {
        ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64)
    }

    /// La altura en `(x, y)`: la del vértice que estaba ahí o la del más cercano en unas pocas celdas a la redonda;
    /// `NaN` si no hay ninguno cerca (un vértice dibujado lejos de la capa original).
    pub fn at(&self, x: f64, y: f64) -> f64 {
        if let Some(z) = self.exact.get(&(x.to_bits(), y.to_bits())) {
            return *z;
        }
        let (cx, cy) = self.key([x, y]);
        let mut best = (f64::INFINITY, f64::NAN);
        for dx in -6..=6 {
            for dy in -6..=6 {
                for (p, z) in self.grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    let d = (p[0] - x).hypot(p[1] - y);
                    if d < best.0 {
                        best = (d, *z);
                    }
                }
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_vertex_gets_its_height_and_a_moved_one_the_nearest() {
        let idx = HeightIndex::new(&[([0.0, 0.0], 10.0), ([100.0, 0.0], 20.0), ([200.0, 0.0], 30.0)]);
        assert_eq!(idx.at(100.0, 0.0), 20.0);
        assert_eq!(idx.at(100.0, 5.0), 20.0, "movido 5 m: su altura");
        assert_eq!(idx.at(190.0, 0.0), 30.0);
        assert!(idx.at(1.0e6, 1.0e6).is_nan(), "lejos de todo no hay altura");
    }
}

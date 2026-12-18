//! Suelo de una nube terrestre: ruido bajo, filtro de suelo y malla de alturas.

use std::collections::HashMap;

use crate::axelsson::{self, AxelssonParams};
use crate::grid::Grid;
use crate::las::Point;
use crate::tin;
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct GroundParams {
    /// Lado (m) de la celda donde se busca el ruido bajo.
    pub noise_cell: f64,
    /// Un punto es ruido si queda más de esto (m) bajo el suelo vecino.
    pub noise_drop: f64,
    /// Lado (m) de la celda de la que sale un candidato a suelo.
    pub thin_cell: f64,
    pub seed_cell: f64,
    pub angle: f64,
    pub dist: f64,
    /// Lado (m) de la malla de suelo.
    pub grid: f64,
}

impl Default for GroundParams {
    fn default() -> Self {
        Self {
            noise_cell: 0.5,
            noise_drop: 0.5,
            thin_cell: 0.10,
            seed_cell: 5.0,
            angle: 30.0,
            dist: 1.0,
            grid: 0.25,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundSource {
    /// Puntos de la clase 2 que ya traía la nube.
    Classified,
    Filtered,
    /// Sin suelo suficiente: plano a la cota más baja sin ruido.
    Assumed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub grid: Grid,
    pub source: GroundSource,
    /// Cota del plano de reserva.
    pub floor: f64,
    /// Qué puntos de la entrada son ruido bajo.
    pub noise: Vec<bool>,
}

impl Ground {
    /// Cota del suelo en `(x, y)`.
    pub fn level(&self, x: f64, y: f64) -> f64 {
        self.grid.sample(x, y).map_or(self.floor, f64::from)
    }

    /// Altura de `z` sobre el suelo de `(x, y)`. La `z` original no se toca: en una ladera, una
    /// nube normalizada doblaría los troncos inclinados.
    pub fn height(&self, x: f64, y: f64, z: f64) -> f64 {
        z - self.level(x, y)
    }
}

fn cell_key(x: f64, y: f64, side: f64) -> (i64, i64) {
    ((x / side).floor() as i64, (y / side).floor() as i64)
}

/// Marca los puntos que quedan más de `noise_drop` por debajo del suelo de su entorno: el percentil
/// 1 de cada celda, comparado con la mediana de las 5 × 5 celdas vecinas con datos.
pub fn low_noise(pts: &[[f64; 3]], p: &GroundParams) -> Vec<bool> {
    low_noise_by(pts.len(), &|i| pts[i], p)
}

/// [`low_noise`] sobre `n` puntos que da `at`, sin exigir que estén en memoria como `f64`.
pub fn low_noise_by(
    n: usize,
    at: &(dyn Fn(usize) -> [f64; 3] + Sync),
    p: &GroundParams,
) -> Vec<bool> {
    // las cotas en `f32` bastan para un umbral de decímetros y reparten la memoria por la mitad
    let base = at(0)[2];
    let mut cells: HashMap<(i64, i64), Vec<f32>> = HashMap::new();
    for i in 0..n {
        let q = at(i);
        if q[2].is_finite() {
            cells
                .entry(cell_key(q[0], q[1], p.noise_cell))
                .or_default()
                .push((q[2] - base) as f32);
        }
    }
    let low: HashMap<(i64, i64), f64> = cells
        .into_iter()
        .map(|(k, mut z)| {
            z.sort_by(f32::total_cmp);
            (k, f64::from(z[(z.len() as f64 * 0.01) as usize]) + base)
        })
        .collect();
    let reference: HashMap<(i64, i64), f64> = low
        .keys()
        .map(|&(cx, cy)| {
            let mut near: Vec<f64> = (-2..=2)
                .flat_map(|dx| (-2..=2).map(move |dy| (cx + dx, cy + dy)))
                .filter_map(|k| low.get(&k).copied())
                .collect();
            near.sort_by(f64::total_cmp);
            ((cx, cy), near[near.len() / 2])
        })
        .collect();
    (0..n)
        .map(|i| {
            let q = at(i);
            reference
                .get(&cell_key(q[0], q[1], p.noise_cell))
                .is_some_and(|r| q[2] < r - p.noise_drop)
        })
        .collect()
}

fn point(q: [f64; 3]) -> Point {
    Point {
        x: q[0],
        y: q[1],
        z: q[2],
        intensity: 0,
        return_number: 1,
        number_of_returns: 1,
        class: 1,
        withheld: false,
        scan_angle: 0.0,
        source_id: 0,
    }
}

/// Mínima cobertura de suelo, en celdas de 1 m con puntos, para fiarse de él.
const MIN_COVER: f64 = 0.10;

/// Celdas de 1 m con suelo que hacen falta, además de la proporción: el pie de un árbol aislado no
/// es un suelo.
const MIN_CELLS: usize = 4;

/// Lado (m) de la celda con que se compara la altura de un candidato a suelo con su entorno.
const RELIEF_CELL: f64 = 5.0;
/// Mayor subida (m) del suelo dentro de ese entorno.
const MAX_RISE: f64 = 4.0;

/// Celdas de 1 m con puntos.
type Cells = std::collections::HashSet<(i64, i64)>;

/// Proporción de las celdas de 1 m con puntos que tienen suelo, o 0 si son menos de `MIN_CELLS`.
fn cover(ground: &[[f64; 3]], cells: &Cells) -> f64 {
    let with: Cells = ground
        .iter()
        .map(|q| cell_key(q[0], q[1], 1.0))
        .filter(|k| cells.contains(k))
        .collect();
    if with.len() < MIN_CELLS {
        return 0.0;
    }
    with.len() as f64 / cells.len().max(1) as f64
}

fn surface(ground: &[[f64; 3]], bounds: [f64; 4], side: f64) -> Result<Grid> {
    let mut grid = Grid::covering(bounds, side)?;
    tin::rasterize(ground, &mut grid);
    grid.fill_holes();
    Ok(grid)
}

/// Suelo de la nube. `class` trae las clases de la nube, o nada si no se quiere conservar el suelo
/// que ya tenía.
pub fn ground(pts: &[[f64; 3]], class: &[u8], p: &GroundParams) -> Result<Ground> {
    ground_by(pts.len(), &|i| pts[i], class, p)
}

/// [`ground`] sobre `n` puntos que da `at`: una nube de decenas de millones no necesita una copia
/// en `f64`.
pub fn ground_by(
    n: usize,
    at: &(dyn Fn(usize) -> [f64; 3] + Sync),
    class: &[u8],
    p: &GroundParams,
) -> Result<Ground> {
    if n == 0 {
        return Err(Error::Param("la nube no tiene puntos".into()));
    }
    let mut noise = low_noise_by(n, at, p);
    // el ruido bajo es raro: si parece más del 5 %, no hay suelo con que compararlo (un árbol solo,
    // cuyas celdas vecinas son copa) y se deja todo
    if noise.iter().filter(|x| **x).count() as f64 > 0.05 * n as f64 {
        noise.fill(false);
    }
    let mut cells = Cells::new();
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut floor = f64::MAX;
    // el más bajo de cada celda fina: sin él, un tronco y su follaje cuentan como suelo
    let mut lowest: HashMap<(i64, i64), [f64; 3]> = HashMap::new();
    for i in (0..n).filter(|&i| !noise[i]) {
        let q = at(i);
        cells.insert(cell_key(q[0], q[1], 1.0));
        bounds = [
            bounds[0].min(q[0]),
            bounds[1].min(q[1]),
            bounds[2].max(q[0]),
            bounds[3].max(q[1]),
        ];
        floor = floor.min(q[2]);
        lowest
            .entry(cell_key(q[0], q[1], p.thin_cell))
            .and_modify(|c| {
                if q[2] < c[2] {
                    *c = q;
                }
            })
            .or_insert(q);
    }
    let assumed = |noise: Vec<bool>| -> Result<Ground> {
        let mut grid = Grid::covering(bounds, p.grid)?;
        grid.data.fill(floor as f32);
        Ok(Ground {
            grid,
            source: GroundSource::Assumed,
            floor,
            noise,
        })
    };
    if class.len() == n {
        let known: Vec<[f64; 3]> = (0..n)
            .filter(|&i| class[i] == 2 && !noise[i])
            .map(at)
            .collect();
        if cover(&known, &cells) >= MIN_COVER {
            return Ok(Ground {
                grid: surface(&known, bounds, p.grid)?,
                source: GroundSource::Classified,
                floor,
                noise,
            });
        }
    }
    let mut cand: Vec<[f64; 3]> = lowest.into_values().collect();
    // un suelo no se eleva más de `MAX_RISE` en 5 m: lo que queda más alto que el punto más bajo de
    // su vecindad es copa o tronco de un árbol sin suelo debajo
    let mut floor_of: HashMap<(i64, i64), f64> = HashMap::new();
    for q in &cand {
        let e = floor_of
            .entry(cell_key(q[0], q[1], RELIEF_CELL))
            .or_insert(q[2]);
        *e = e.min(q[2]);
    }
    cand.retain(|q| {
        let (cx, cy) = cell_key(q[0], q[1], RELIEF_CELL);
        let low = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
            .filter_map(|k| floor_of.get(&k))
            .fold(f64::MAX, |a, b| a.min(*b));
        q[2] <= low + MAX_RISE
    });
    cand.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cloud: Vec<Point> = cand.iter().map(|q| point(*q)).collect();
    let flags = axelsson::ground(
        &cloud,
        &AxelssonParams {
            seed_cell: p.seed_cell,
            iter_angle: p.angle,
            iter_dist: p.dist,
            reduce_edge: 0.0,
            min_edge: p.thin_cell,
            ..AxelssonParams::default()
        },
    )?;
    let found: Vec<[f64; 3]> = cand
        .iter()
        .zip(&flags)
        .filter(|(_, g)| **g)
        .map(|(q, _)| *q)
        .collect();
    if cover(&found, &cells) < MIN_COVER {
        return assumed(noise);
    }
    Ok(Ground {
        grid: surface(&found, bounds, p.grid)?,
        source: GroundSource::Filtered,
        floor,
        noise,
    })
}

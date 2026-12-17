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
    let mut cells: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
    for q in pts.iter().filter(|q| q[2].is_finite()) {
        cells
            .entry(cell_key(q[0], q[1], p.noise_cell))
            .or_default()
            .push(q[2]);
    }
    let low: HashMap<(i64, i64), f64> = cells
        .into_iter()
        .map(|(k, mut z)| {
            z.sort_by(f64::total_cmp);
            (k, z[(z.len() as f64 * 0.01) as usize])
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
    pts.iter()
        .map(|q| {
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

/// Proporción de las celdas de 1 m con puntos que tienen suelo, o 0 si son menos de `MIN_CELLS`.
fn cover(ground: &[[f64; 3]], all: &[[f64; 3]]) -> f64 {
    let mut seen: HashMap<(i64, i64), bool> = HashMap::new();
    for q in all {
        seen.entry(cell_key(q[0], q[1], 1.0)).or_insert(false);
    }
    for q in ground {
        if let Some(v) = seen.get_mut(&cell_key(q[0], q[1], 1.0)) {
            *v = true;
        }
    }
    let with = seen.values().filter(|v| **v).count();
    if with < MIN_CELLS {
        return 0.0;
    }
    with as f64 / seen.len().max(1) as f64
}

fn surface(ground: &[[f64; 3]], all: &[[f64; 3]], side: f64) -> Result<Grid> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for q in all {
        b = [
            b[0].min(q[0]),
            b[1].min(q[1]),
            b[2].max(q[0]),
            b[3].max(q[1]),
        ];
    }
    let mut grid = Grid::covering(b, side)?;
    tin::rasterize(ground, &mut grid);
    grid.fill_holes();
    Ok(grid)
}

/// Suelo de la nube. `class` trae las clases de la nube, o nada si no se quiere conservar el suelo
/// que ya tenía.
pub fn ground(pts: &[[f64; 3]], class: &[u8], p: &GroundParams) -> Result<Ground> {
    if pts.is_empty() {
        return Err(Error::Param("la nube no tiene puntos".into()));
    }
    let mut noise = low_noise(pts, p);
    // el ruido bajo es raro: si parece más del 5 %, no hay suelo con que compararlo (un árbol solo,
    // cuyas celdas vecinas son copa) y se deja todo
    if noise.iter().filter(|n| **n).count() as f64 > 0.05 * pts.len() as f64 {
        noise.fill(false);
    }
    let clean: Vec<[f64; 3]> = pts
        .iter()
        .zip(&noise)
        .filter(|(_, n)| !**n)
        .map(|(q, _)| *q)
        .collect();
    let floor = clean.iter().map(|q| q[2]).fold(f64::MAX, f64::min);
    let assumed = |all: &[[f64; 3]]| -> Result<Ground> {
        let mut grid = Grid::covering(
            all.iter()
                .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, q| {
                    [
                        b[0].min(q[0]),
                        b[1].min(q[1]),
                        b[2].max(q[0]),
                        b[3].max(q[1]),
                    ]
                }),
            p.grid,
        )?;
        grid.data.fill(floor as f32);
        Ok(Ground {
            grid,
            source: GroundSource::Assumed,
            floor,
        })
    };
    if class.len() == pts.len() {
        let known: Vec<[f64; 3]> = pts
            .iter()
            .zip(class)
            .zip(&noise)
            .filter(|((_, c), n)| **c == 2 && !**n)
            .map(|((q, _), _)| *q)
            .collect();
        if cover(&known, &clean) >= MIN_COVER {
            return Ok(Ground {
                grid: surface(&known, &clean, p.grid)?,
                source: GroundSource::Classified,
                floor,
            });
        }
    }
    // el más bajo de cada celda fina: sin él, un tronco y su follaje cuentan como suelo
    let mut lowest: HashMap<(i64, i64), [f64; 3]> = HashMap::new();
    for q in &clean {
        lowest
            .entry(cell_key(q[0], q[1], p.thin_cell))
            .and_modify(|c| {
                if q[2] < c[2] {
                    *c = *q;
                }
            })
            .or_insert(*q);
    }
    let mut cand: Vec<[f64; 3]> = lowest.into_values().collect();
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
    if cover(&found, &clean) < MIN_COVER {
        return assumed(&clean);
    }
    Ok(Ground {
        grid: surface(&found, &clean, p.grid)?,
        source: GroundSource::Filtered,
        floor,
    })
}

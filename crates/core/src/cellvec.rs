//! Celdas de un ráster a puntos o a polígonos: una entidad por celda con valor, con el valor y la
//! posición de la celda (columna y fila desde la esquina superior izquierda, empezando en 0) como
//! atributos. Los puntos van en el centro de cada celda y los polígonos son los cuadrados de las
//! celdas. Sirve para muestrear en parcelas o llevar un ráster pequeño a otro programa; para agrupar
//! las celdas por clase es `vectorize`.

use std::path::Path;

use crate::fieldtype::FieldType;
use crate::grid::Grid;
use crate::view::{Feature, GeomKind, VectorData};
use crate::{Error, Result};

/// Las celdas más que esto se rechazan: una entidad por celda de un ráster grande es una capa que
/// ningún programa abre. Se acota con un rango de valores o recortando antes.
pub const MAX_CELLS: usize = 20_000_000;

/// Qué celdas pasan a ser entidades.
#[derive(Debug, Clone, Copy, Default)]
pub struct CellFilter {
    /// Solo las celdas con valor mayor o igual que este.
    pub min: Option<f64>,
    /// Solo las celdas con valor menor o igual que este.
    pub max: Option<f64>,
}

impl CellFilter {
    fn keeps(&self, v: f32) -> bool {
        !v.is_nan()
            && self.min.is_none_or(|m| f64::from(v) >= m)
            && self.max.is_none_or(|m| f64::from(v) <= m)
    }
}

/// Una entidad por celda que pasa el filtro: puntos en el centro o los cuadrados de las celdas.
pub fn cells_to_layer(g: &Grid, polygons: bool, filter: CellFilter) -> Result<VectorData> {
    let n = g.data.iter().filter(|v| filter.keeps(**v)).count();
    if n > MAX_CELLS {
        return Err(Error::Param(format!(
            "{n} celdas son demasiadas para una entidad por celda (el máximo es {MAX_CELLS}): limita los valores con --min y --max o recorta el ráster antes"
        )));
    }
    let mut d = VectorData {
        points: !polygons,
        polygons,
        fields: vec!["value".into(), "col".into(), "row".into()],
        ..VectorData::default()
    };
    d.features.reserve(n);
    d.text.reserve(n);
    d.num.reserve(n);
    let h = g.cell / 2.0;
    for row in 0..g.rows {
        for col in 0..g.cols {
            let v = g.data[row * g.cols + col];
            if !filter.keeps(v) {
                continue;
            }
            let (x, y) = g.center(col, row);
            let parts = if polygons {
                vec![vec![[x - h, y - h], [x - h, y + h], [x + h, y + h], [x + h, y - h], [x - h, y - h]]]
            } else {
                vec![vec![[x, y]]]
            };
            d.features.push(Feature { parts });
            d.text.push(vec![f32_text(v), col.to_string(), row.to_string()]);
            d.num.push(vec![f64::from(v), col as f64, row as f64]);
        }
    }
    d.types = vec![FieldType::Real, FieldType::Integer, FieldType::Integer];
    d.bounds = if polygons {
        [g.x0, g.y0, g.x0 + g.cols as f64 * g.cell, g.y0 + g.rows as f64 * g.cell]
    } else {
        [g.x0 + h, g.y0 + h, g.x0 + g.cols as f64 * g.cell - h, g.y0 + g.rows as f64 * g.cell - h]
    };
    Ok(d)
}

/// El valor de una celda como texto, sin los ceros que sobran.
fn f32_text(v: f32) -> String {
    format!("{v}")
}

/// Lee `raster`, convierte sus celdas y escribe la capa en `output` (shapefile, GeoPackage, GeoJSON o
/// KML). Devuelve cuántas entidades hay.
pub fn run(raster: &Path, output: &Path, polygons: bool, filter: CellFilter) -> Result<usize> {
    crate::paths::guard_output(&[raster], output)?;
    let g = Grid::read(raster)?;
    let d = cells_to_layer(&g, polygons, filter)?;
    if d.features.is_empty() {
        return Err(Error::Param("ninguna celda tiene valor en ese rango".into()));
    }
    crate::paths::ensure_parent(output)?;
    let prj = Grid::read_epsg(raster).and_then(crate::vector::prj_for_epsg);
    let kind = if polygons { GeomKind::Polygon } else { GeomKind::Point };
    crate::vector::write_layer(output, &d, kind, prj.as_deref())?;
    Ok(d.features.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Result<Grid> {
        let mut g = Grid::new(100.0, 200.0, 2.0, 3, 2)?;
        // fila 0 (norte): 1, vacía, 3; fila 1: 4, 5, 6
        g.data = vec![1.0, f32::NAN, 3.0, 4.0, 5.0, 6.0];
        Ok(g)
    }

    #[test]
    fn each_cell_with_a_value_becomes_a_point_at_its_centre() -> Result<()> {
        let d = cells_to_layer(&grid()?, false, CellFilter::default())?;
        assert_eq!(d.features.len(), 5);
        // la primera celda: columna 0, fila 0 (norte): centro en x = 101, y = 200 + 4 − 1 = 203
        assert_eq!(d.features[0].parts[0][0], [101.0, 203.0]);
        assert_eq!(d.text[0], vec!["1", "0", "0"]);
        // la vacía no está: la siguiente es la columna 2
        assert_eq!(d.text[1], vec!["3", "2", "0"]);
        Ok(())
    }

    #[test]
    fn polygons_are_the_cell_squares_and_the_filter_limits_the_values() -> Result<()> {
        let d = cells_to_layer(&grid()?, true, CellFilter { min: Some(4.0), max: Some(5.0) })?;
        assert_eq!(d.features.len(), 2);
        let sq = &d.features[0].parts[0];
        assert_eq!((sq[0], sq[2]), ([100.0, 200.0], [102.0, 202.0]));
        let area: f64 = d.features.iter().map(|f| {
            let r = &f.parts[0];
            (r[2][0] - r[0][0]) * (r[2][1] - r[0][1])
        }).sum();
        assert_eq!(area, 8.0);
        assert!(cells_to_layer(&grid()?, true, CellFilter { min: Some(99.0), max: None })?.features.is_empty());
        Ok(())
    }
}

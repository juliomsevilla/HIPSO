//! Poner altura a una capa: cada vértice de los puntos, las líneas o los polígonos toma el valor de
//! un ráster (un MDT, por ejemplo) en su posición, interpolado entre los cuatro centros de celda más
//! cercanos (o, con la opción, el de la celda que lo contiene). La capa se escribe como shapefile 3D (`PointZ`, `PolyLineZ` o `PolygonZ`); un vértice
//! fuera del ráster o sobre una celda vacía queda sin dato.

use std::path::Path;

use crate::grid::Grid;
use crate::vecops::read_layer;
use crate::vector::write_layer_z;
use crate::{Error, Result};

/// Lo que resultó de poner altura a una capa.
#[derive(Debug, Clone, PartialEq)]
pub struct DrapeReport {
    pub vertices: usize,
    /// Vértices sin valor: fuera del ráster o sobre una celda vacía.
    pub without_value: usize,
}

/// Escribe `input` en `output` (un shapefile) con la altura de `raster` más `offset` en cada vértice:
/// interpolada entre los cuatro centros de celda más próximos o, con `nearest`, la de la celda que
/// contiene el vértice.
pub fn drape(
    input: &Path,
    raster: &Path,
    offset: f64,
    nearest: bool,
    output: &Path,
) -> Result<DrapeReport> {
    crate::paths::guard_output(&[input, raster], output)?;
    let (d, kind, prj) = read_layer(input)?;
    let g = Grid::read(raster)?;
    let at = |g: &Grid, x: f64, y: f64| {
        if nearest {
            g.index(x, y).and_then(|i| g.data.get(i).copied()).filter(|v| !v.is_nan())
        } else {
            g.sample(x, y)
        }
    };
    let mut vertices = 0usize;
    let mut without_value = 0usize;
    for f in &d.features {
        for p in f.parts.iter().flatten() {
            vertices += 1;
            if at(&g, p[0], p[1]).is_none() {
                without_value += 1;
            }
        }
    }
    if vertices == 0 {
        return Err(Error::Param("la capa no tiene vértices".into()));
    }
    let z = move |x: f64, y: f64| at(&g, x, y).map_or(f64::NAN, |v| f64::from(v) + offset);
    write_layer_z(output, &d, kind, prj.as_deref(), Some(&z))?;
    Ok(DrapeReport { vertices, without_value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Feature, GeomKind, VectorData};

    #[test]
    fn vertices_take_the_height_of_the_raster_and_the_offset() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("hipso_drape_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // un plano que sube un metro por metro hacia el este: z = x
        let mut g = Grid::new(0.0, 0.0, 1.0, 10, 10)?;
        for r in 0..10 {
            for c in 0..10 {
                g.data[r * 10 + c] = c as f32 + 0.5;
            }
        }
        let ras = dir.join("plano.tif");
        g.write_tiff(&ras, Some(25830))?;
        let mut d = VectorData { points: true, fields: vec!["id".into()], ..VectorData::default() };
        d.features.push(Feature { parts: vec![vec![[4.0, 5.0]]] });
        d.features.push(Feature { parts: vec![vec![[50.0, 5.0]]] });
        d.text = vec![vec!["1".into()], vec!["2".into()]];
        d.num = vec![vec![1.0], vec![2.0]];
        let capa = dir.join("puntos.shp");
        crate::vector::write_layer(&capa, &d, GeomKind::Point, None)?;
        let out = dir.join("puntos_3d.shp");
        let r = drape(&capa, &ras, 2.0, false, &out)?;
        assert_eq!((r.vertices, r.without_value), (2, 1));
        let shapes = shapefile::read_shapes_as::<_, shapefile::PointZ>(&out).unwrap();
        // x = 4 está en el borde entre dos celdas: z = 4 más el desplazamiento de 2
        assert!((shapes[0].z - 6.0).abs() < 1e-5, "{}", shapes[0].z);
        // fuera del ráster no hay dato
        assert!(shapes[1].z < -1e38, "{}", shapes[1].z);
        // solo el shapefile guarda alturas
        assert!(drape(&capa, &ras, 0.0, false, &dir.join("p.geojson")).is_err());
        // la celda que contiene el punto: x = 4 cae en la columna 4, de valor 4,5, más el desplazamiento
        let cerca = dir.join("cerca.shp");
        drape(&capa, &ras, 2.0, true, &cerca)?;
        let z = shapefile::read_shapes_as::<_, shapefile::PointZ>(&cerca).unwrap();
        assert!((z[0].z - 6.5).abs() < 1e-5, "{}", z[0].z);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

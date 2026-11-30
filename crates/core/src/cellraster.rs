//! Las tablas de métricas por celda como un ráster multibanda: una banda por métrica, con el nombre
//! de la métrica como descripción de la banda. Así las métricas de una nube entran tal cual en un
//! modelo de aprendizaje automático (cada píxel es una celda, cada banda una variable) o en
//! cualquier programa que lea GeoTIFF.
//!
//! Cada grupo de métricas (elevación, intensidad, estratos, estructura) es un ráster aparte, igual
//! que con la capa vectorial: así ninguno lleva más bandas de las que un programa maneja con
//! comodidad, y cada uno se lleva a un modelo por separado o se apilan los que se necesiten.
//!
//! Las tablas son las que escribe [`crate::metrics`]: cada fila nombra su celda por `row` y `col` y
//! la primera tabla lleva además `center X` y `center Y`, de donde salen la posición y el sentido
//! del ráster. En las tablas de las métricas la fila 0 es la más al sur, mientras que un ráster
//! empieza por el norte; el sentido se lee de las propias coordenadas, no se da por supuesto. Las columnas que no son números (la fecha) no son
//! bandas, y una celda sin métricas queda con el valor de «sin datos».

use std::io::BufRead;
use std::path::Path;

use crate::rastertools::Dtype;
use crate::tiled::{Compression, Spec};
use crate::{Error, Result};

/// El valor de las celdas sin métricas.
pub const NODATA: f32 = -9999.0;

/// Más bandas que esto no tienen sentido: cada tesela del archivo guarda todas.
pub const MAX_BANDS: usize = 512;

/// Lo máximo que se reserva en memoria para el ráster, en bytes.
const MAX_BYTES: usize = 4 << 30;

/// Columnas que sitúan la celda y no son una métrica.
const POSITION: [&str; 4] = ["row", "col", "center X", "center Y"];

/// Lo que se escribió.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub bands: usize,
    pub cols: usize,
    pub rows: usize,
    /// Celdas con al menos un valor.
    pub filled: usize,
    pub names: Vec<String>,
}

/// Las columnas de métricas de una tabla: su posición y su nombre.
fn metric_columns(header: &[String]) -> Vec<(usize, String)> {
    header
        .iter()
        .enumerate()
        .filter(|(_, h)| !POSITION.contains(&h.as_str()) && h.as_str() != "Date")
        .map(|(i, h)| (i, h.clone()))
        .collect()
}

/// Lee una tabla: su cabecera y sus filas ya partidas.
fn read_table(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let mut lines = std::io::BufReader::new(std::fs::File::open(path)?).lines();
    let header: Vec<String> = match lines.next() {
        Some(l) => l?.split(',').map(str::to_string).collect(),
        None => return Err(Error::Param(format!("{} está vacía", path.display()))),
    };
    let mut rows = Vec::new();
    for l in lines {
        let l = l?;
        if !l.is_empty() {
            rows.push(l.split(',').map(str::to_string).collect());
        }
    }
    Ok((header, rows))
}

/// Escribe en `out` la tabla `table` como un GeoTIFF multibanda de celdas de lado `cell`, en el
/// sistema `epsg` cuando se conoce. `positions` es la tabla que lleva `center X` y `center Y` (la de
/// elevación; las de estratos no las tienen), y puede ser la misma `table`.
pub fn metrics_to_raster(positions: &Path, table: &Path, out: &Path, cell: f64, epsg: Option<u16>) -> Result<Report> {
    let (pheader, prows) = read_table(positions)?;
    let at = |h: &[String], n: &str| h.iter().position(|x| x == n);
    let (ir, ic, ix, iy) = (
        at(&pheader, "row"),
        at(&pheader, "col"),
        at(&pheader, "center X"),
        at(&pheader, "center Y"),
    );
    let (Some(ir), Some(ic), Some(ix), Some(iy)) = (ir, ic, ix, iy) else {
        return Err(Error::Param(
            "la tabla de métricas no tiene las columnas row, col, center X y center Y".into(),
        ));
    };
    let cell_of = |r: &[String]| -> Option<(usize, usize)> {
        Some((r.get(ir)?.parse().ok()?, r.get(ic)?.parse().ok()?))
    };
    let (mut nrows, mut ncols) = (0usize, 0usize);
    // una fila de la tabla (su número, el borde oeste de la tabla y su centro Y) y el sentido en que
    // crece el centro Y con el número de fila
    let mut sample: Option<(usize, f64, f64)> = None;
    let mut slope: Option<f64> = None;
    for r in &prows {
        let Some((row, col)) = cell_of(r) else {
            continue;
        };
        nrows = nrows.max(row + 1);
        ncols = ncols.max(col + 1);
        if let (Some(x), Some(y)) = (
            r.get(ix).and_then(|v| v.parse::<f64>().ok()),
            r.get(iy).and_then(|v| v.parse::<f64>().ok()),
        ) {
            match sample {
                None => sample = Some((row, x - cell * (col as f64 + 0.5), y)),
                Some((r0, _, y0)) if row != r0 && slope.is_none() => {
                    slope = Some((y - y0) / (row as f64 - r0 as f64));
                }
                _ => {}
            }
        }
    }
    let Some((r0, x0, y0)) = sample else {
        return Err(Error::Param("ninguna celda tiene métricas".into()));
    };
    // en las tablas de métricas la fila 0 es la más al sur y el número crece hacia el norte; el
    // sentido contrario también se entiende
    let north_up = slope.is_none_or(|s| s > 0.0);
    let y_row0 = if north_up { y0 - cell * r0 as f64 } else { y0 + cell * r0 as f64 };
    let top = if north_up {
        y_row0 + cell * (nrows as f64 - 0.5)
    } else {
        y_row0 + cell / 2.0
    };
    // la fila del ráster de la fila `row` de la tabla: un ráster empieza por el norte
    let raster_row = |row: usize| if north_up { nrows - 1 - row } else { row };

    let (header, rows) = if table == positions {
        (pheader, prows)
    } else {
        read_table(table)?
    };
    let columns = metric_columns(&header);
    let names: Vec<String> = columns.iter().map(|(_, n)| n.clone()).collect();
    let nb = names.len();
    if nb == 0 || nb > MAX_BANDS {
        return Err(Error::Param(format!(
            "{nb} bandas: un ráster de métricas tiene de 1 a {MAX_BANDS}"
        )));
    }
    let cells = nrows * ncols;
    if cells.saturating_mul(nb).saturating_mul(4) > MAX_BYTES {
        return Err(Error::Param(format!(
            "{ncols} x {nrows} celdas con {nb} bandas no caben en memoria: usa celdas mayores"
        )));
    }
    let (jr, jc) = (at(&header, "row"), at(&header, "col"));
    let (Some(jr), Some(jc)) = (jr, jc) else {
        return Err(Error::Param("una tabla de métricas no tiene row y col".into()));
    };
    let mut data = vec![f32::NAN; cells * nb];
    let mut filled = vec![false; cells];
    for r in &rows {
        let (Some(row), Some(col)) = (
            r.get(jr).and_then(|v| v.parse::<usize>().ok()),
            r.get(jc).and_then(|v| v.parse::<usize>().ok()),
        ) else {
            continue;
        };
        if row >= nrows || col >= ncols {
            continue;
        }
        let i = raster_row(row) * ncols + col;
        for (b, (src, _)) in columns.iter().enumerate() {
            // «NA», vacío o cualquier texto que no sea un número: sin dato
            if let Some(v) = r.get(*src).and_then(|v| v.trim().parse::<f32>().ok())
                && v.is_finite()
            {
                data[i * nb + b] = v;
                filled[i] = true;
            }
        }
    }

    let spec = Spec {
        cols: ncols,
        rows: nrows,
        bands: nb,
        dtype: Dtype::F32,
        cell,
        x0,
        top,
        epsg,
        nodata: NODATA,
        compression: Compression::Deflate,
        nearest: false,
        bigtiff: false,
        band_names: names.clone(),
    };
    let step = 256;
    crate::tiled::write(out, spec, step, |r0, r1| Ok(data[r0 * ncols * nb..r1 * ncols * nb].to_vec()))?;
    Ok(Report {
        bands: nb,
        cols: ncols,
        rows: nrows,
        filled: filled.iter().filter(|f| **f).count(),
        names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hipso_cellraster_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn each_group_is_its_own_raster_with_named_bands_and_empty_cells_are_nodata() -> Result<()> {
        let d = dir("bandas");
        let main = d.join("m.csv");
        let strata = d.join("m_strata.csv");
        // 2 filas x 2 columnas de celdas de 10 m con la fila 0 al sur, como las tablas de métricas;
        // la celda (fila 1, columna 1) no tiene métricas
        std::fs::write(
            &main,
            "row,col,center X,center Y,Total return count,Elev mean,Date\n\
             1,0,105,195,30,NA,2020-01-01\n\
             0,0,105,185,10,3.5,2020-01-01\n\
             0,1,115,185,20,4.5,2020-01-01\n",
        )?;
        std::fs::write(&strata, "row,col,Elev strata (a) count,Date\n1,0,9,2020\n0,0,7,2020\n")?;
        let (t1, t2) = (d.join("m.tif"), d.join("m_strata.tif"));
        let a = metrics_to_raster(&main, &main, &t1, 10.0, Some(25830))?;
        let b = metrics_to_raster(&main, &strata, &t2, 10.0, Some(25830))?;
        assert_eq!((a.cols, a.rows, a.bands), (2, 2, 2));
        assert_eq!(a.names, ["Total return count", "Elev mean"]);
        assert_eq!((b.bands, b.names.clone()), (1, vec!["Elev strata (a) count".to_string()]));
        let read = |p: &std::path::Path| -> Result<(String, Vec<f32>, Vec<f64>)> {
            let mut dec = tiff::decoder::Decoder::new(std::io::BufReader::new(std::fs::File::open(p)?))
                .map_err(|e| Error::Param(e.to_string()))?;
            let meta = dec
                .get_tag_ascii_string(tiff::tags::Tag::Unknown(42112))
                .map_err(|e| Error::Param(e.to_string()))?;
            let tie = dec
                .get_tag_f64_vec(tiff::tags::Tag::ModelTiepointTag)
                .map_err(|e| Error::Param(e.to_string()))?;
            let tiff::decoder::DecodingResult::F32(v) = dec.read_image().map_err(|e| Error::Param(e.to_string()))? else {
                return Err(Error::Param("se esperaban muestras f32".into()));
            };
            Ok((meta, v, tie))
        };
        let (meta, v, tie) = read(&t1)?;
        assert!(meta.contains("Elev mean") && meta.contains("sample=\"1\""), "{meta}");
        // el ráster empieza por el norte: arriba va la fila 1 de la tabla y abajo la fila 0 (al sur)
        assert_eq!((tie[3], tie[4]), (100.0, 200.0), "esquina superior izquierda");
        // intercaladas por píxel: arriba = fila 1 de la tabla (30 | sin datos), abajo = fila 0 (10 | 20)
        assert_eq!(v, [30.0, NODATA, NODATA, NODATA, 10.0, 3.5, 20.0, 4.5]);
        // el ráster de estratos se sitúa con las posiciones de la tabla principal
        let (_, w, tie2) = read(&t2)?;
        assert_eq!((tie2[3], tie2[4]), (100.0, 200.0));
        assert_eq!(w, [9.0, NODATA, 7.0, NODATA]);
        std::fs::remove_dir_all(&d).ok();
        Ok(())
    }
}

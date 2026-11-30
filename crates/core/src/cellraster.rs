//! Las tablas de métricas por celda como un ráster multibanda: una banda por métrica, con el nombre
//! de la métrica como descripción de la banda. Así las métricas de una nube entran tal cual en un
//! modelo de aprendizaje automático (cada píxel es una celda, cada banda una variable) o en
//! cualquier programa que lea GeoTIFF.
//!
//! Las tablas son las que escribe [`crate::metrics`]: cada fila nombra su celda por `row` y `col`
//! (la fila 0 es la más al norte) y la primera tabla lleva además `center X` y `center Y`, de donde
//! salen el origen y la posición del ráster. Las columnas que no son números (la fecha) no son
//! bandas, y una celda sin métricas queda con el valor de «sin datos».

use std::collections::HashMap;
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

/// Une las tablas `csvs` (la primera lleva las posiciones) en un GeoTIFF multibanda de celdas de
/// lado `cell`, en el sistema `epsg` cuando se conoce.
pub fn metrics_to_raster(csvs: &[&Path], out: &Path, cell: f64, epsg: Option<u16>) -> Result<Report> {
    let first = csvs
        .first()
        .ok_or_else(|| Error::Param("no hay ninguna tabla de métricas".into()))?;
    let (header, rows) = read_table(first)?;
    let at = |h: &[String], n: &str| h.iter().position(|x| x == n);
    let (ir, ic, ix, iy) = (
        at(&header, "row"),
        at(&header, "col"),
        at(&header, "center X"),
        at(&header, "center Y"),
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
    let mut origin: Option<(f64, f64)> = None;
    for r in &rows {
        let Some((row, col)) = cell_of(r) else {
            continue;
        };
        nrows = nrows.max(row + 1);
        ncols = ncols.max(col + 1);
        if origin.is_none()
            && let (Some(x), Some(y)) = (
                r.get(ix).and_then(|v| v.parse::<f64>().ok()),
                r.get(iy).and_then(|v| v.parse::<f64>().ok()),
            )
        {
            // la columna 0 está en la esquina oeste y la fila 0 en la norte
            origin = Some((x - cell * (col as f64 + 0.5), y + cell * (row as f64 + 0.5)));
        }
    }
    let Some((x0, top)) = origin else {
        return Err(Error::Param("ninguna celda tiene métricas".into()));
    };

    // las bandas: las columnas numéricas de cada tabla, con un sufijo cuando un nombre se repite
    let mut tables = vec![(header, rows)];
    for p in &csvs[1..] {
        tables.push(read_table(p)?);
    }
    let mut names: Vec<String> = Vec::new();
    let mut plan: Vec<Vec<(usize, usize)>> = Vec::new();
    for (h, _) in &tables {
        let mut cols = Vec::new();
        for (i, n) in metric_columns(h) {
            let mut name = n.clone();
            let mut k = 2;
            while names.contains(&name) {
                name = format!("{n} ({k})");
                k += 1;
            }
            cols.push((i, names.len()));
            names.push(name);
        }
        plan.push(cols);
    }
    let nb = names.len();
    if nb == 0 || nb > MAX_BANDS {
        return Err(Error::Param(format!(
            "{nb} bandas: un ráster de métricas tiene de 1 a {MAX_BANDS}"
        )));
    }
    let cells = nrows * ncols;
    if cells.saturating_mul(nb).saturating_mul(4) > MAX_BYTES {
        return Err(Error::Param(format!(
            "{ncols} x {nrows} celdas con {nb} bandas no caben en memoria: usa celdas mayores o menos métricas"
        )));
    }

    let mut data = vec![f32::NAN; cells * nb];
    let mut seen: HashMap<usize, ()> = HashMap::new();
    for ((h, rows), cols) in tables.iter().zip(&plan) {
        let (jr, jc) = (at(h, "row"), at(h, "col"));
        let (Some(jr), Some(jc)) = (jr, jc) else {
            return Err(Error::Param("una tabla de métricas no tiene row y col".into()));
        };
        for r in rows {
            let (Some(row), Some(col)) = (
                r.get(jr).and_then(|v| v.parse::<usize>().ok()),
                r.get(jc).and_then(|v| v.parse::<usize>().ok()),
            ) else {
                continue;
            };
            if row >= nrows || col >= ncols {
                continue;
            }
            let i = row * ncols + col;
            for &(src, band) in cols {
                // «NA», vacío o cualquier texto que no sea un número: sin dato
                if let Some(v) = r.get(src).and_then(|v| v.trim().parse::<f32>().ok())
                    && v.is_finite()
                {
                    data[i * nb + band] = v;
                    seen.insert(i, ());
                }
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
    Ok(Report { bands: nb, cols: ncols, rows: nrows, filled: seen.len(), names })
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
    fn each_metric_becomes_a_named_band_and_empty_cells_are_nodata() -> Result<()> {
        let d = dir("bandas");
        let main = d.join("m.csv");
        let strata = d.join("m_strata.csv");
        // 2 filas x 2 columnas de celdas de 10 m; la celda (1, 1) no tiene métricas
        std::fs::write(
            &main,
            "row,col,center X,center Y,Total return count,Elev mean,Date\n\
             0,0,105,195,10,3.5,2020-01-01\n\
             0,1,115,195,20,4.5,2020-01-01\n\
             1,0,105,185,30,NA,2020-01-01\n",
        )?;
        std::fs::write(&strata, "row,col,Elev strata (a) count,Date\n0,0,7,2020\n1,0,9,2020\n")?;
        let tif = d.join("m.tif");
        let rep = metrics_to_raster(&[&main, &strata], &tif, 10.0, Some(25830))?;
        assert_eq!((rep.cols, rep.rows, rep.bands), (2, 2, 3));
        assert_eq!(rep.names, ["Total return count", "Elev mean", "Elev strata (a) count"]);
        assert_eq!(rep.filled, 3);
        // el archivo se lee de nuevo con el decodificador de TIFF y trae los nombres de banda
        let mut dec = tiff::decoder::Decoder::new(std::io::BufReader::new(std::fs::File::open(&tif)?))
            .map_err(|e| Error::Param(e.to_string()))?;
        assert_eq!(dec.dimensions().map_err(|e| Error::Param(e.to_string()))?, (2, 2));
        let meta = dec
            .get_tag_ascii_string(tiff::tags::Tag::Unknown(42112))
            .map_err(|e| Error::Param(e.to_string()))?;
        assert!(meta.contains("Elev mean") && meta.contains("sample=\"2\""), "{meta}");
        let img = dec.read_image().map_err(|e| Error::Param(e.to_string()))?;
        let tiff::decoder::DecodingResult::F32(v) = img else {
            return Err(Error::Param("se esperaban muestras f32".into()));
        };
        // intercaladas por píxel: celda (0,0) = 10, 3.5, 7; celda (1,1) sin datos
        assert_eq!(&v[0..3], &[10.0, 3.5, 7.0]);
        assert_eq!(&v[3..6], &[20.0, 4.5, NODATA]);
        assert_eq!(&v[6..9], &[30.0, NODATA, 9.0]);
        assert_eq!(&v[9..12], &[NODATA, NODATA, NODATA]);
        std::fs::remove_dir_all(&d).ok();
        Ok(())
    }
}

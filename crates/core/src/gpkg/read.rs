//! Lectura de las capas de un GeoPackage: la geometría de cada elemento y sus atributos como texto,
//! tal como los muestra la tabla.

use std::path::Path;

use rusqlite::Connection;
use rusqlite::types::ValueRef;

use super::db::{open_read, quote, sql_err};
use crate::fieldtype::FieldType;
use crate::geojson::{Feat, Layer};
use crate::view::GeomKind;
use crate::{Error, Result};

#[derive(Clone, Debug)]
pub struct LayerInfo {
    pub table: String,
    pub geometry_column: String,
    pub srs_id: i64,
    pub geometry_type: String,
    /// Lo que dice la tabla de columnas sobre las alturas y las medidas: 0 sin ellas, 1
    /// obligatorias, 2 opcionales.
    pub z: i64,
    pub m: i64,
}

#[derive(Clone, Debug)]
pub(super) struct Column {
    pub name: String,
    /// El tipo declarado en SQL, en mayúsculas.
    pub declared: String,
    pub pk: bool,
}

pub(super) fn columns(con: &Connection, table: &str) -> rusqlite::Result<Vec<Column>> {
    let mut st = con.prepare(&format!("PRAGMA table_info({})", quote(table)))?;
    st.query_map([], |r| {
        Ok(Column {
            name: r.get(1)?,
            declared: r.get::<_, String>(2)?.to_uppercase(),
            pk: r.get::<_, i64>(5)? == 1,
        })
    })?
    .collect()
}

/// El tipo de campo que corresponde a un tipo declarado en SQL; `None` si no dice cuál.
pub(super) fn field_type_of(declared: &str) -> Option<FieldType> {
    let d = declared;
    Some(if d.contains("HYPERLINK") {
        FieldType::Link
    } else if d.contains("BOOL") {
        FieldType::Bool
    } else if d.contains("DATE") {
        FieldType::Date
    } else if d.contains("INT") {
        FieldType::Integer
    } else if d.contains("REAL") || d.contains("FLOA") || d.contains("DOUB") {
        FieldType::Real
    } else if d.contains("TEXT") || d.contains("CHAR") {
        FieldType::Text
    } else {
        return None;
    })
}

/// Un valor como el texto que muestra la tabla.
pub(super) fn display(v: ValueRef, ty: Option<FieldType>) -> String {
    let shown = match v {
        ValueRef::Null => String::new(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Blob(b) => format!("<{} bytes>", b.len()),
    };
    match ty {
        Some(FieldType::Bool) => match shown.as_str() {
            "1" | "true" => "Sí".to_string(),
            "0" | "false" => "No".to_string(),
            _ => shown,
        },
        Some(FieldType::Date) => crate::fieldtype::parse_date(&shown).map_or(shown, crate::fieldtype::format_date),
        _ => shown,
    }
}

pub(super) fn layers_in(con: &Connection) -> rusqlite::Result<Vec<LayerInfo>> {
    let mut st = con.prepare(
        "SELECT table_name, column_name, srs_id, geometry_type_name, z, m FROM gpkg_geometry_columns ORDER BY rowid",
    )?;
    st.query_map([], |r| {
        Ok(LayerInfo {
            table: r.get(0)?,
            geometry_column: r.get(1)?,
            srs_id: r.get(2)?,
            geometry_type: r.get::<_, String>(3)?.to_ascii_uppercase(),
            z: r.get(4)?,
            m: r.get(5)?,
        })
    })?
    .collect()
}

/// La capa `table`, o la primera cuando no se nombra ninguna.
pub(super) fn info_of(con: &Connection, path: &Path, table: Option<&str>) -> Result<LayerInfo> {
    let all = layers_in(con).map_err(|e| sql_err(path, e))?;
    let layer_names: Vec<String> = all.iter().map(|l| l.table.clone()).collect();
    if table.is_none() && layer_names.len() > 1 {
        eprintln!(
            "aviso: {} tiene {} capas ({}); se usa la primera, «{}». Elige otra con archivo.gpkg:capa",
            crate::paths::stem(path),
            layer_names.len(),
            layer_names.join(", "),
            layer_names[0]
        );
    }
    let found = match table {
        Some(t) => all.into_iter().find(|l| l.table.eq_ignore_ascii_case(t)),
        None => all.into_iter().next(),
    };
    found.ok_or_else(|| {
        Error::Format(match table {
            Some(t) => {
                let plain = table_names(path).unwrap_or_default().iter().any(|n| n.eq_ignore_ascii_case(t));
                if plain {
                    format!(
                        "{}: «{t}» es una tabla sin geometría, no una capa de elementos: úsala como tabla (join-table, query)",
                        path.display()
                    )
                } else {
                    format!(
                        "{}: el GeoPackage no tiene la capa «{t}». Capas: {}",
                        path.display(),
                        layer_names.join(", ")
                    )
                }
            }
            None => format!("{}: el GeoPackage no tiene capas de objetos", path.display()),
        })
    })
}

/// Las tablas de elementos de un GeoPackage, en el orden en que las lista el archivo.
pub fn layers(path: &Path) -> Result<Vec<LayerInfo>> {
    layers_in(&open_read(path)?).map_err(|e| sql_err(path, e))
}

/// Los nombres de todas las tablas y vistas del archivo, también las que no son capas.
pub fn table_names(path: &Path) -> Result<Vec<String>> {
    let con = open_read(path)?;
    let names = |con: &Connection| -> rusqlite::Result<Vec<String>> {
        let mut st = con.prepare("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') ORDER BY name")?;
        st.query_map([], |r| r.get(0))?.collect()
    };
    names(&con).map_err(|e| sql_err(path, e))
}

/// La columna identificadora de una capa (la que numera sus filas).
pub fn primary_key(path: &Path, table: &str) -> Result<String> {
    let con = open_read(path)?;
    columns(&con, table)
        .map_err(|e| sql_err(path, e))?
        .into_iter()
        .find(|c| c.pk)
        .map(|c| c.name)
        .ok_or_else(|| Error::Format(format!("{}: la tabla «{table}» no tiene columna identificadora", path.display())))
}

/// El código EPSG de un identificador de sistema de referencia espacial del archivo, cuando lo es.
pub(super) fn epsg_of_srs(con: &Connection, srs_id: i64) -> Option<u16> {
    if srs_id <= 0 {
        return None;
    }
    let row: rusqlite::Result<(String, i64, String)> = con.query_row(
        "SELECT organization, organization_coordsys_id, definition FROM gpkg_spatial_ref_sys WHERE srs_id = ?1",
        [srs_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    );
    let Ok((org, code, def)) = row else {
        return (srs_id == 4326).then_some(4326);
    };
    if org.eq_ignore_ascii_case("EPSG")
        && let Ok(c) = u16::try_from(code)
    {
        return Some(c);
    }
    // un sistema con su propio identificador (las extracciones de OpenStreetMap usan 100000 para
    // «WGS 84 (CRS84)») se distingue por su definición
    if def.contains("CRS84") || def.starts_with("GEOGCS[\"WGS 84\"") {
        return Some(4326);
    }
    // la parte horizontal de un sistema compuesto
    crate::las::epsg_from_wkt(&def)
}

/// El código EPSG que declara la primera tabla de elementos de un GeoPackage.
pub fn epsg_hint(path: &Path) -> Option<u16> {
    let con = open_read(path).ok()?;
    let first = layers_in(&con).ok()?.into_iter().next()?;
    epsg_of_srs(&con, first.srs_id)
}

/// El código EPSG que declara una tabla de elementos, cuando lo es.
pub fn epsg_of_table(path: &Path, table: &str) -> Option<u16> {
    let con = open_read(path).ok()?;
    let l = info_of(&con, path, Some(table)).ok()?;
    epsg_of_srs(&con, l.srs_id)
}

/// Una tabla de elementos como capa; la primera cuando `table` es `None`. Las filas sin geometría
/// o de otro tipo que la primera se cuentan en `skipped` (y guardar la capa no las borra).
pub(crate) fn read_layer(path: &Path, table: Option<&str>) -> Result<Layer> {
    read_layer_where(path, table, None)
}

fn clause(condition: Option<&str>) -> String {
    // el salto de línea impide que un comentario de la condición se coma el paréntesis
    condition.map_or_else(String::new, |c| format!(" WHERE ({c}\n)"))
}

fn read_layer_where(path: &Path, table: Option<&str>, condition: Option<&str>) -> Result<Layer> {
    let con = open_read(path)?;
    let info = info_of(&con, path, table)?;
    let all = columns(&con, &info.table).map_err(|e| sql_err(path, e))?;
    if !all.iter().any(|c| c.name.eq_ignore_ascii_case(&info.geometry_column)) {
        return Err(Error::Format(format!("«{}» no tiene columna de geometría", info.table)));
    }
    let fields: Vec<&Column> = all.iter().filter(|c| !c.name.eq_ignore_ascii_case(&info.geometry_column)).collect();
    let types: Vec<Option<FieldType>> = fields.iter().map(|c| field_type_of(&c.declared)).collect();
    let mut layer = Layer {
        kind: declared_kind(&info.geometry_type),
        feats: Vec::new(),
        epsg: epsg_of_srs(&con, info.srs_id),
        skipped: 0,
        types: fields.iter().zip(&types).filter_map(|(c, t)| Some((c.name.clone(), (*t)?))).collect(),
        fields: fields.iter().map(|c| c.name.clone()).collect(),
    };
    let list: String = std::iter::once(&info.geometry_column)
        .chain(fields.iter().map(|c| &c.name))
        .map(|n| quote(n))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {list} FROM {}{}", quote(&info.table), clause(condition));
    let mut st = con.prepare(&sql).map_err(|e| sql_err(path, e))?;
    let mut rows = st.query([]).map_err(|e| sql_err(path, e))?;
    let mut first = true;
    let mut read = 0usize;
    while let Some(row) = rows.next().map_err(|e| sql_err(path, e))? {
        read += 1;
        if read.is_multiple_of(100_000) {
            crate::check_cancel()?;
        }
        let blob = row.get_ref(0).map_err(|e| sql_err(path, e))?;
        let Some((kind, parts)) = blob.as_blob().ok().and_then(super::geom::decode) else {
            layer.skipped += 1;
            continue;
        };
        if first {
            (layer.kind, first) = (kind, false);
        }
        if kind != layer.kind {
            layer.skipped += 1;
            continue;
        }
        let mut props: Vec<(String, String)> = Vec::with_capacity(fields.len());
        for (k, (c, ty)) in fields.iter().zip(&types).enumerate() {
            let v = row.get_ref(k + 1).map_err(|e| sql_err(path, e))?;
            props.push((c.name.clone(), display(v, *ty)));
        }
        if kind == GeomKind::Point && parts.len() > 1 {
            // un multipunto se muestra punto a punto; al guardar, los de un mismo identificador
            // vuelven a formar uno
            for p in parts {
                layer.feats.push(Feat { parts: vec![p], props: props.clone() });
            }
        } else {
            layer.feats.push(Feat { parts, props });
        }
    }
    Ok(layer)
}

/// Los vértices de una tabla de elementos con sus alturas; la primera cuando `table` es `None`.
pub(crate) fn drawing(path: &Path, table: Option<&str>) -> Result<crate::vector::Drawing> {
    drawing_where(path, table, None)
}

/// Como [`drawing`], solo con las filas que cumplen la condición.
pub fn drawing_where(path: &Path, table: Option<&str>, condition: Option<&str>) -> Result<crate::vector::Drawing> {
    let con = open_read(path)?;
    let info = info_of(&con, path, table)?;
    let sql = format!("SELECT {} FROM {}{}", quote(&info.geometry_column), quote(&info.table), clause(condition));
    let mut st = con.prepare(&sql).map_err(|e| sql_err(path, e))?;
    let mut rows = st.query([]).map_err(|e| sql_err(path, e))?;
    let mut d = crate::vector::Drawing::default();
    let mut read = 0usize;
    while let Some(row) = rows.next().map_err(|e| sql_err(path, e))? {
        read += 1;
        if read.is_multiple_of(100_000) {
            crate::check_cancel()?;
        }
        let blob = row.get_ref(0).map_err(|e| sql_err(path, e))?;
        let Ok(blob) = blob.as_blob() else { continue };
        for (kind, part) in super::geom::parts_xyz(blob) {
            d.has_z |= part.iter().any(|p| p[2].is_finite());
            match kind {
                GeomKind::Point => d.points.extend(part),
                GeomKind::Line => d.lines.push((part, false)),
                GeomKind::Polygon => d.lines.push((part, true)),
            }
        }
    }
    Ok(d)
}

/// El tipo que declara una tabla, para una que está vacía.
fn declared_kind(name: &str) -> GeomKind {
    if name.contains("POLYGON") || name.contains("SURFACE") {
        GeomKind::Polygon
    } else if name.contains("LINE") || name.contains("CURVE") {
        GeomKind::Line
    } else {
        GeomKind::Point
    }
}

/// Una tabla de elementos como los datos que dibuja el visor; la primera cuando `table` es `None`.
pub fn read_vector(path: &Path, table: Option<&str>) -> Result<crate::view::VectorData> {
    read_layer(path, table).map(|l| crate::geojson::vector_of(l).0)
}

/// Como [`read_vector`], solo con las filas que cumplen la condición: las demás no se leen.
pub fn read_vector_where(path: &Path, table: Option<&str>, condition: &str) -> Result<crate::view::VectorData> {
    read_layer_where(path, table, Some(condition)).map(|l| crate::geojson::vector_of(l).0)
}

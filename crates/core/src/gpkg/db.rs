//! La conexión con el archivo: cómo se abre, las funciones que piden los disparadores del índice
//! espacial, las tablas obligatorias y los sistemas de coordenadas.

use std::path::Path;
use std::time::Duration;

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::{Error, Result};

/// Cuánto se espera a que otro programa suelte el archivo antes de desistir.
const BUSY: Duration = Duration::from_secs(5);

/// Un error de SQLite dicho para quien usa el programa.
pub(super) fn sql_err(path: &Path, e: rusqlite::Error) -> Error {
    use rusqlite::ErrorCode;
    let what = match e.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
            "otro programa tiene el archivo bloqueado (¿está abierto en edición en otro SIG?)".to_string()
        }
        Some(ErrorCode::ReadOnly) => "el archivo o su carpeta son de solo lectura".to_string(),
        Some(ErrorCode::NotADatabase) => "no es un GeoPackage (no es una base de datos SQLite)".to_string(),
        Some(ErrorCode::DatabaseCorrupt) => "el archivo está dañado".to_string(),
        Some(ErrorCode::DiskFull) => "no queda espacio en el disco".to_string(),
        _ => e.to_string(),
    };
    Error::Format(format!("{}: {what}", path.display()))
}

/// Abre un archivo solo para leerlo.
///
/// Si un guardado quedó cortado, junto al archivo hay un diario que hay que deshacer antes de leer,
/// y eso pide escribir: entonces se abre para escritura, lo justo para que SQLite lo recupere.
pub(super) fn open_read(path: &Path) -> Result<Connection> {
    // un archivo que no existe debe decirlo así, no como un error de SQLite
    std::fs::metadata(path)?;
    let probe = |flags: OpenFlags| -> rusqlite::Result<Connection> {
        let con = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        con.busy_timeout(BUSY)?;
        con.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))?;
        register(&con)?;
        Ok(con)
    };
    match probe(OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly) => probe(OpenFlags::SQLITE_OPEN_READ_WRITE),
        other => other,
    }
    .map_err(|e| sql_err(path, e))
}

/// Abre un archivo existente para modificarlo, sin cambiar su modo de diario.
pub(super) fn open_write(path: &Path) -> Result<Connection> {
    std::fs::metadata(path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let con = Connection::open_with_flags(path, flags).map_err(|e| sql_err(path, e))?;
    con.busy_timeout(BUSY).map_err(|e| sql_err(path, e))?;
    // 64 MiB de páginas en memoria: con los 2 MiB de serie, un guardado grande va y viene al disco
    con.execute_batch("PRAGMA cache_size = -65536").map_err(|e| sql_err(path, e))?;
    register(&con).map_err(|e| sql_err(path, e))?;
    Ok(con)
}

/// Las funciones `ST_IsEmpty`, `ST_MinX`, `ST_MaxX`, `ST_MinY` y `ST_MaxY` que usan los
/// disparadores de la extensión del índice espacial: sin ellas, cambiar una fila de una tabla
/// indexada falla.
pub(super) fn register(con: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    con.create_scalar_function("ST_IsEmpty", 1, flags, |c| {
        let blob = c.get_raw(0).as_blob_or_null()?;
        Ok(blob.map(|b| i64::from(super::geom::envelope(b).is_none())))
    })?;
    for (name, k) in [("ST_MinX", 0usize), ("ST_MaxX", 2), ("ST_MinY", 1), ("ST_MaxY", 3)] {
        con.create_scalar_function(name, 1, flags, move |c| {
            let blob = c.get_raw(0).as_blob_or_null()?;
            Ok(blob.and_then(super::geom::envelope).map(|e| e[k]))
        })?;
    }
    Ok(())
}

pub(super) fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// El instante actual como lo pide `gpkg_contents.last_change`.
pub(super) fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = crate::fieldtype::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Crea las tablas obligatorias que falten y marca el archivo como GeoPackage.
pub(super) fn ensure_core(con: &Connection) -> rusqlite::Result<()> {
    con.execute_batch(
        "CREATE TABLE IF NOT EXISTS gpkg_spatial_ref_sys (srs_name TEXT NOT NULL, srs_id INTEGER PRIMARY KEY, organization TEXT NOT NULL, organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
         CREATE TABLE IF NOT EXISTS gpkg_contents (table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE, description TEXT DEFAULT '', last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER, CONSTRAINT fk_gc_r_srs_id FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys(srs_id));
         CREATE TABLE IF NOT EXISTS gpkg_geometry_columns (table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL, srs_id INTEGER NOT NULL, z TINYINT NOT NULL, m TINYINT NOT NULL, CONSTRAINT pk_geom_cols PRIMARY KEY (table_name, column_name), CONSTRAINT uk_gc_table_name UNIQUE (table_name), CONSTRAINT fk_gc_tn FOREIGN KEY (table_name) REFERENCES gpkg_contents(table_name), CONSTRAINT fk_gc_srs FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys (srs_id));
         CREATE TABLE IF NOT EXISTS gpkg_extensions (table_name TEXT, column_name TEXT, extension_name TEXT NOT NULL, definition TEXT NOT NULL, scope TEXT NOT NULL, CONSTRAINT ge_tce UNIQUE (table_name, column_name, extension_name));",
    )?;
    for code in [-1i64, 0, 4326] {
        let there: Option<i64> = con
            .query_row("SELECT 1 FROM gpkg_spatial_ref_sys WHERE srs_id = ?1", [code], |r| r.get(0))
            .optional()?;
        if there.is_none() {
            insert_srs(con, code, code)?;
        }
    }
    Ok(())
}

/// Escribe la fila de un sistema (`-1` y `0` son los indefinidos de la norma) con el identificador
/// `id`.
fn insert_srs(con: &Connection, id: i64, epsg: i64) -> rusqlite::Result<()> {
    let (name, org, definition, desc) = match epsg {
        -1 => ("Undefined Cartesian SRS".to_string(), "NONE", "undefined".to_string(), "undefined Cartesian coordinate reference system"),
        0 => ("Undefined geographic SRS".to_string(), "NONE", "undefined".to_string(), "undefined geographic coordinate reference system"),
        e => {
            let code = u16::try_from(e).ok();
            let system = hipso_crs::SpatialRef::from_epsg(e as u32).ok();
            (
                system.as_ref().and_then(|s| s.name()).unwrap_or_else(|| format!("EPSG:{e}")),
                "EPSG",
                code.and_then(crate::vector::prj_for_epsg)
                    .or_else(|| system.and_then(|s| s.to_wkt()))
                    .unwrap_or_else(|| "undefined".into()),
                "",
            )
        }
    };
    con.execute(
        "INSERT INTO gpkg_spatial_ref_sys (srs_name, srs_id, organization, organization_coordsys_id, definition, description) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, id, org, epsg, definition, desc],
    )?;
    Ok(())
}

/// El identificador con que el archivo nombra un código EPSG, añadiéndolo si no lo tiene.
pub(super) fn ensure_srs(con: &Connection, epsg: Option<u16>) -> rusqlite::Result<i64> {
    let Some(code) = epsg.map(i64::from) else {
        return Ok(-1);
    };
    let there: Option<i64> = con
        .query_row(
            "SELECT srs_id FROM gpkg_spatial_ref_sys WHERE upper(organization) = 'EPSG' AND organization_coordsys_id = ?1 ORDER BY srs_id = ?1 DESC LIMIT 1",
            [code],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = there {
        return Ok(id);
    }
    let taken: Option<i64> = con
        .query_row("SELECT 1 FROM gpkg_spatial_ref_sys WHERE srs_id = ?1", [code], |r| r.get(0))
        .optional()?;
    let id = if taken.is_none() {
        code
    } else {
        con.query_row("SELECT max(srs_id) + 1 FROM gpkg_spatial_ref_sys", [], |r| r.get(0))?
    };
    insert_srs(con, id, code)?;
    Ok(id)
}

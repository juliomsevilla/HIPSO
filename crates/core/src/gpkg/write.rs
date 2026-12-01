//! Archivos y tablas nuevos, y el renombrado y borrado de tablas.

use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};

use super::db::{ensure_core, ensure_srs, now_iso, open_write, quote, register, sql_err};
use super::geom::{Form, extent, pieces};
use super::read::layers_in;
use crate::fieldtype::FieldType;
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result, check_cancel};

/// Una tabla de elementos que escribir.
pub struct Table<'a> {
    pub name: &'a str,
    pub data: &'a VectorData,
    pub kind: GeomKind,
    pub epsg: Option<u16>,
}

/// Qué hacer cuando el archivo ya tiene una tabla con ese nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Put {
    /// Es un error: no se pierde nada sin pedirlo.
    Add,
    /// Se sustituye esa tabla y solo esa.
    Replace,
}

/// El nombre de tabla que corresponde a un texto (el nombre de un archivo o de una capa).
pub fn safe_name(name: &str) -> String {
    let mut s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() {
        s = "capa".into();
    }
    // los prefijos reservados de SQLite y de GeoPackage
    let low = s.to_ascii_lowercase();
    if low.starts_with("sqlite_") || low.starts_with("gpkg_") || low.starts_with("rtree_") {
        s.insert_str(0, "capa_");
    }
    s
}

/// El tipo de columna con que se guarda un campo.
pub(super) fn sql_type(t: FieldType) -> &'static str {
    match t {
        FieldType::Integer => "INTEGER",
        FieldType::Real => "REAL",
        FieldType::Text => "TEXT",
        FieldType::Bool => "BOOLEAN",
        FieldType::Date => "DATE",
        FieldType::Link => "TEXT_HYPERLINK",
    }
}

/// El valor SQL de un texto de la tabla en un campo de tipo `t`. Lo que no es del tipo se conserva
/// como texto: nunca se pierde un valor.
pub(super) fn sql_value(text: &str, t: FieldType) -> Value {
    let s = text.trim();
    if s.is_empty() {
        return Value::Null;
    }
    match t {
        FieldType::Integer => match s.parse::<i64>() {
            Ok(v) => Value::Integer(v),
            Err(_) => s.parse::<f64>().map_or_else(|_| Value::Text(s.into()), Value::Real),
        },
        FieldType::Real => s.parse::<f64>().map_or_else(|_| Value::Text(s.into()), Value::Real),
        FieldType::Bool => match FieldType::Bool.parse(s) {
            Ok((_, v)) if v.is_finite() => Value::Integer(v as i64),
            _ => Value::Text(s.into()),
        },
        FieldType::Date => Value::Text(crate::fieldtype::parse_date(s).map_or_else(|| s.into(), crate::fieldtype::format_date)),
        FieldType::Text | FieldType::Link => Value::Text(text.into()),
    }
}

/// Escribe las tablas en un GeoPackage. Si el archivo no existe (o está vacío) se crea, escrito
/// aparte para que ocupe su sitio solo cuando está completo; si existe, se sustituyen o añaden esas
/// tablas en una sola transacción y todo lo demás se queda como estaba.
pub fn write(path: &Path, tables: &[Table]) -> Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 0) {
        return put(path, tables, Put::Replace);
    }
    create(path, tables)
}

/// Añade o sustituye una tabla de un GeoPackage sin tocar las demás; si el archivo no existe, se
/// crea.
pub fn put_table(path: &Path, table: &Table, mode: Put) -> Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 0) {
        return put(path, std::slice::from_ref(table), mode);
    }
    create(path, std::slice::from_ref(table))
}

/// Los identificadores con que [`write`] guarda los elementos de una capa nueva: los de su campo
/// `fid` de números enteros positivos sin repetir o, si no, 1, 2, 3…
pub fn new_fids(d: &VectorData) -> Vec<i64> {
    let own = fid_field(d).and_then(|c| {
        let mut seen = std::collections::HashSet::new();
        (0..d.features.len())
            .map(|i| {
                let v: i64 = d.text.get(i)?.get(c)?.trim().parse().ok()?;
                (v > 0 && seen.insert(v)).then_some(v)
            })
            .collect::<Option<Vec<i64>>>()
    });
    own.unwrap_or_else(|| (1..=d.features.len() as i64).collect())
}

fn fid_field(d: &VectorData) -> Option<usize> {
    (0..d.fields.len()).find(|&c| d.fields[c].trim().eq_ignore_ascii_case("fid") && d.field_type(c) == FieldType::Integer)
}

fn create(path: &Path, tables: &[Table]) -> Result<()> {
    crate::paths::ensure_parent(path)?;
    crate::paths::replace_atomic(path, |tmp| -> Result<()> {
        // un resto de una ejecución anterior interrumpida no forma parte del archivo nuevo
        let _ = std::fs::remove_file(tmp);
        let mut con = Connection::open(tmp).map_err(|e| sql_err(path, e))?;
        // el archivo es nuevo y no ocupa su sitio hasta estar completo: sin diario se escribe
        // mucho más deprisa y no se arriesga nada
        con.execute_batch(
            "PRAGMA page_size = 8192; PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA application_id = 1196444487; PRAGMA user_version = 10400;",
        )
        .map_err(|e| sql_err(path, e))?;
        register(&con).map_err(|e| sql_err(path, e))?;
        let tx = con.transaction().map_err(|e| sql_err(path, e))?;
        ensure_core(&tx).map_err(|e| sql_err(path, e))?;
        for t in tables {
            create_table(&tx, path, t)?;
        }
        tx.commit().map_err(|e| sql_err(path, e))?;
        con.close().map_err(|(_, e)| sql_err(path, e))?;
        std::fs::OpenOptions::new().write(true).open(tmp)?.sync_all()?;
        Ok(())
    })
}

fn put(path: &Path, tables: &[Table], mode: Put) -> Result<()> {
    let mut con = open_write(path)?;
    let tx = con
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| sql_err(path, e))?;
    // una base de datos que no es un GeoPackage no se convierte en uno sin pedirlo
    if object(&tx, "gpkg_contents").map_err(|e| sql_err(path, e))?.is_none() {
        return Err(Error::Param(format!("{} es una base de datos pero no un GeoPackage: elige otro archivo", path.display())));
    }
    ensure_core(&tx).map_err(|e| sql_err(path, e))?;
    for table in tables {
        if let Some((name, kind)) = object(&tx, table.name).map_err(|e| sql_err(path, e))? {
            let is_layer = layers_in(&tx).map_err(|e| sql_err(path, e))?.iter().any(|l| l.table.eq_ignore_ascii_case(&name));
            match mode {
                Put::Replace if is_layer && kind == "table" => remove_table(&tx, &name, true).map_err(|e| sql_err(path, e))?,
                _ => {
                    return Err(Error::Param(format!(
                        "{} ya tiene una tabla «{name}»{}",
                        path.display(),
                        if is_layer { ": elige otro nombre o pide sustituirla" } else { " que no es una capa: elige otro nombre" }
                    )));
                }
            }
        }
        create_table(&tx, path, table)?;
    }
    tx.commit().map_err(|e| sql_err(path, e))
}

/// El nombre exacto y la clase (tabla o vista) de un objeto del archivo.
fn object(con: &Connection, name: &str) -> rusqlite::Result<Option<(String, String)>> {
    use rusqlite::OptionalExtension;
    con.query_row(
        "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name = ?1 COLLATE NOCASE",
        [name],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Los nombres de columna de una tabla nueva: nunca vacíos, repetidos ni los reservados `fid` y
/// `geom`.
fn column_names(fields: &[&String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for f in fields {
        let mut n = f.trim().to_string();
        if n.is_empty() {
            n = "campo".into();
        }
        let base = n.clone();
        let mut k = 1;
        while names.iter().any(|o| o.eq_ignore_ascii_case(&n)) || n.eq_ignore_ascii_case("fid") || n.eq_ignore_ascii_case("geom") {
            n = format!("{base}_{k}");
            k += 1;
        }
        names.push(n);
    }
    names
}

fn create_table(con: &Connection, path: &Path, t: &Table) -> Result<()> {
    let err = |e| sql_err(path, e);
    let d = t.data;
    let srs = ensure_srs(con, t.epsg).map_err(err)?;
    // un campo `fid` de números enteros es el identificador, no una columna más
    let fid_field = fid_field(d);
    let fids = new_fids(d);
    let source: Vec<usize> = (0..d.fields.len()).filter(|&c| Some(c) != fid_field).collect();
    let names = column_names(&source.iter().map(|&c| &d.fields[c]).collect::<Vec<_>>());
    let types: Vec<FieldType> = source.iter().map(|&c| d.field_type(c)).collect();
    let q = quote(t.name);
    let mut sql = format!("CREATE TABLE {q} (fid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, geom BLOB");
    for (n, ty) in names.iter().zip(&types) {
        sql += &format!(", {} {}", quote(n), sql_type(*ty));
    }
    sql.push(')');
    con.execute(&sql, []).map_err(err)?;

    // la tabla declara «Multi» en cuanto un elemento lo pide, y entonces todos se escriben así
    let multi = d.features.iter().any(|f| pieces(&f.parts, t.kind) > 1);
    let form = Form { multi, ..Form::flat(t.kind, srs as i32) };
    let marks = vec!["?"; source.len() + 2].join(", ");
    let mut insert = con.prepare(&format!("INSERT INTO {q} VALUES ({marks})")).map_err(err)?;
    let mut boxes: Vec<(i64, [f64; 4])> = Vec::with_capacity(d.features.len());
    let mut row: Vec<Value> = Vec::with_capacity(source.len() + 2);
    for (i, f) in d.features.iter().enumerate() {
        if i % 100_000 == 99_999 {
            check_cancel()?;
        }
        let fid = fids[i];
        let blob = form.encode(&f.parts);
        if blob.is_some()
            && let Some(e) = extent(f.parts.iter().flatten())
        {
            boxes.push((fid, e));
        }
        row.clear();
        row.push(Value::Integer(fid));
        row.push(blob.map_or(Value::Null, Value::Blob));
        for (&c, &ty) in source.iter().zip(&types) {
            let text = d.text.get(i).and_then(|r| r.get(c)).map_or("", String::as_str);
            row.push(sql_value(text, ty));
        }
        insert.execute(params_from_iter(row.iter())).map_err(err)?;
    }

    let total = boxes.iter().fold(None, |acc: Option<[f64; 4]>, (_, e)| {
        Some(acc.map_or(*e, |a| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])]))
    });
    con.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change, min_x, min_y, max_x, max_y, srs_id) VALUES (?1, 'features', ?1, '', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![t.name, now_iso(), total.map(|e| e[0]), total.map(|e| e[1]), total.map(|e| e[2]), total.map(|e| e[3]), srs],
    )
    .map_err(err)?;
    let kind = match (t.kind, multi) {
        (GeomKind::Point, false) => "POINT",
        (GeomKind::Point, true) => "MULTIPOINT",
        (GeomKind::Line, false) => "LINESTRING",
        (GeomKind::Line, true) => "MULTILINESTRING",
        (GeomKind::Polygon, false) => "POLYGON",
        (GeomKind::Polygon, true) => "MULTIPOLYGON",
    };
    con.execute(
        "INSERT INTO gpkg_geometry_columns (table_name, column_name, geometry_type_name, srs_id, z, m) VALUES (?1, 'geom', ?2, ?3, 0, 0)",
        params![t.name, kind, srs],
    )
    .map_err(err)?;
    spatial_index(con, t.name, "geom", "fid", &boxes).map_err(err)
}

/// Crea el índice espacial de la extensión `gpkg_rtree_index` y sus disparadores. Se llena antes
/// de crearlos, de una vez.
fn spatial_index(con: &Connection, table: &str, geom: &str, pk: &str, boxes: &[(i64, [f64; 4])]) -> rusqlite::Result<()> {
    let tree = format!("rtree_{table}_{geom}");
    let rq = quote(&tree);
    con.execute(&format!("CREATE VIRTUAL TABLE {rq} USING rtree(id, minx, maxx, miny, maxy)"), [])?;
    let mut put = con.prepare(&format!("INSERT INTO {rq} VALUES (?1, ?2, ?3, ?4, ?5)"))?;
    for (id, e) in boxes {
        put.execute(params![id, e[0], e[2], e[1], e[3]])?;
    }
    for sql in triggers(table, &tree, geom, pk) {
        con.execute(&sql, [])?;
    }
    con.execute(
        "INSERT OR REPLACE INTO gpkg_extensions (table_name, column_name, extension_name, definition, scope) VALUES (?1, ?2, 'gpkg_rtree_index', 'http://www.geopackage.org/spec120/#extension_rtree', 'write-only')",
        params![table, geom],
    )?;
    Ok(())
}

/// Los seis disparadores que pide la extensión, que mantienen el índice al ritmo de la tabla.
fn triggers(table: &str, tree: &str, geom: &str, pk: &str) -> Vec<String> {
    let (t, r, g, f) = (quote(table), quote(tree), quote(geom), quote(pk));
    let put = format!(
        "INSERT OR REPLACE INTO {r} VALUES (NEW.{f}, ST_MinX(NEW.{g}), ST_MaxX(NEW.{g}), ST_MinY(NEW.{g}), ST_MaxY(NEW.{g}))"
    );
    let name = |s: &str| quote(&format!("{tree}_{s}"));
    let full = format!("(NEW.{g} NOTNULL AND NOT ST_IsEmpty(NEW.{g}))");
    let empty = format!("(NEW.{g} IS NULL OR ST_IsEmpty(NEW.{g}))");
    vec![
        format!("CREATE TRIGGER {} AFTER INSERT ON {t} WHEN {full} BEGIN {put}; END", name("insert")),
        format!("CREATE TRIGGER {} AFTER UPDATE OF {g} ON {t} WHEN OLD.{f} = NEW.{f} AND {full} BEGIN {put}; END", name("update1")),
        format!("CREATE TRIGGER {} AFTER UPDATE OF {g} ON {t} WHEN OLD.{f} = NEW.{f} AND {empty} BEGIN DELETE FROM {r} WHERE id = OLD.{f}; END", name("update2")),
        format!("CREATE TRIGGER {} AFTER UPDATE ON {t} WHEN OLD.{f} != NEW.{f} AND {full} BEGIN DELETE FROM {r} WHERE id = OLD.{f}; {put}; END", name("update3")),
        format!("CREATE TRIGGER {} AFTER UPDATE ON {t} WHEN OLD.{f} != NEW.{f} AND {empty} BEGIN DELETE FROM {r} WHERE id IN (OLD.{f}, NEW.{f}); END", name("update4")),
        format!("CREATE TRIGGER {} AFTER DELETE ON {t} WHEN OLD.{g} NOT NULL BEGIN DELETE FROM {r} WHERE id = OLD.{f}; END", name("delete")),
    ]
}

/// Si el archivo tiene una tabla con ese nombre.
fn exists(con: &Connection, name: &str) -> rusqlite::Result<bool> {
    Ok(object(con, name)?.is_some())
}

/// Las tablas de metadatos que nombran capas y la columna con la que las nombran.
const REFERENCES: [(&str, &str); 7] = [
    ("gpkg_geometry_columns", "table_name"),
    ("gpkg_extensions", "table_name"),
    ("gpkg_data_columns", "table_name"),
    ("gpkg_metadata_reference", "table_name"),
    ("gpkg_ogr_contents", "table_name"),
    ("layer_styles", "f_table_name"),
    // la última: las demás la referencian
    ("gpkg_contents", "table_name"),
];

/// Borra una tabla, su índice espacial y lo que los metadatos dicen de ella. Con `keep_styles`
/// (se va a volver a crear) sus estilos guardados se quedan.
fn remove_table(con: &Connection, table: &str, keep_styles: bool) -> rusqlite::Result<()> {
    for l in layers_in(con)?.iter().filter(|l| l.table.eq_ignore_ascii_case(table)) {
        con.execute(&format!("DROP TABLE IF EXISTS {}", quote(&format!("rtree_{}_{}", l.table, l.geometry_column))), [])?;
    }
    con.execute(&format!("DROP TABLE {}", quote(table)), [])?;
    for (t, c) in REFERENCES {
        if keep_styles && t == "layer_styles" {
            continue;
        }
        if exists(con, t)? {
            con.execute(&format!("DELETE FROM {} WHERE {} = ?1 COLLATE NOCASE", quote(t), quote(c)), [table])?;
        }
    }
    Ok(())
}

/// Borra una capa de un GeoPackage.
pub fn drop_table(path: &Path, table: &str) -> Result<()> {
    let mut con = open_write(path)?;
    let tx = con
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| sql_err(path, e))?;
    let info = super::read::info_of(&tx, path, Some(table))?;
    remove_table(&tx, &info.table, false).map_err(|e| sql_err(path, e))?;
    tx.commit().map_err(|e| sql_err(path, e))
}

/// Cambia el nombre de una capa, con su índice espacial, sus estilos y sus metadatos.
pub fn rename_table(path: &Path, table: &str, to: &str) -> Result<()> {
    let to = to.trim();
    if to.is_empty() || safe_name(to) != to {
        return Err(Error::Param(format!("«{to}» no vale como nombre de tabla: usa letras, cifras y «_»")));
    }
    let mut con = open_write(path)?;
    let tx = con
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| sql_err(path, e))?;
    let info = super::read::info_of(&tx, path, Some(table))?;
    let same = info.table.eq_ignore_ascii_case(to);
    if !same && exists(&tx, to).map_err(|e| sql_err(path, e))? {
        return Err(Error::Param(format!("{} ya tiene una tabla «{to}»", path.display())));
    }
    let run = |con: &Connection| -> rusqlite::Result<()> {
        let old = &info.table;
        let (geom, tree) = (&info.geometry_column, format!("rtree_{old}_{}", info.geometry_column));
        let indexed = exists(con, &tree)?;
        let mut boxes = Vec::new();
        let pk = super::read::columns(con, old)?.into_iter().find(|c| c.pk).map(|c| c.name);
        if indexed {
            // el índice se rehace con el nombre nuevo
            let mut st = con.prepare(&format!("SELECT id, minx, miny, maxx, maxy FROM {}", quote(&tree)))?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])))?;
            boxes = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            let mut names = con.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?1 AND name LIKE 'rtree%'")?;
            let old_triggers: Vec<String> = names.query_map([old], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for t in old_triggers {
                con.execute(&format!("DROP TRIGGER {}", quote(&t)), [])?;
            }
            con.execute(&format!("DROP TABLE {}", quote(&tree)), [])?;
            con.execute("DELETE FROM gpkg_extensions WHERE table_name = ?1 AND extension_name = 'gpkg_rtree_index'", [old])?;
        }
        con.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        con.execute(&format!("ALTER TABLE {} RENAME TO {}", quote(old), quote(to)), [])?;
        con.execute("UPDATE gpkg_contents SET identifier = ?2 WHERE table_name = ?1 AND identifier = ?1", [old.as_str(), to])?;
        for (t, c) in REFERENCES {
            if exists(con, t)? {
                con.execute(&format!("UPDATE {} SET {c} = ?2 WHERE {c} = ?1", quote(t), c = quote(c)), [old.as_str(), to])?;
            }
        }
        if indexed && let Some(pk) = pk {
            spatial_index(con, to, geom, &pk, &boxes)?;
        }
        Ok(())
    };
    run(&tx).map_err(|e| sql_err(path, e))?;
    tx.commit().map_err(|e| sql_err(path, e))
}

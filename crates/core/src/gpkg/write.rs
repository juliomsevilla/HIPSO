//! Archivos y tablas nuevos, y el renombrado y borrado de tablas.

use std::path::{Path, PathBuf};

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

/// Cómo se prepara un archivo nuevo: no ocupa su sitio hasta estar completo, así que sin diario se
/// escribe mucho más deprisa y no se arriesga nada.
const NEW_FILE: &str = "PRAGMA page_size = 8192; PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA cache_size = -65536; PRAGMA application_id = 1196444487; PRAGMA user_version = 10400;";

/// El archivo y la tabla que nombra una salida: la tabla indicada tras `:` o, si no, el nombre del
/// archivo.
pub fn target(output: &Path) -> (PathBuf, String) {
    match crate::paths::gpkg_table(output) {
        Some((file, table)) => (file, safe_name(&table)),
        None => (output.to_path_buf(), safe_name(&crate::paths::stem(output))),
    }
}

/// Deja libre el nombre `table` para crearla: según `mode`, quita la capa que lo ocupa o falla.
fn make_room(con: &Connection, path: &Path, table: &str, mode: Put) -> Result<()> {
    let err = |e| sql_err(path, e);
    let Some((name, kind)) = object(con, table).map_err(err)? else {
        return Ok(());
    };
    let is_layer = layers_in(con).map_err(err)?.iter().any(|l| l.table.eq_ignore_ascii_case(&name));
    if mode == Put::Replace && is_layer && kind == "table" {
        return remove_table(con, &name, true).map_err(err);
    }
    Err(Error::Param(format!(
        "{} ya tiene una tabla «{name}»{}",
        path.display(),
        if is_layer { ": elige otro nombre o pide sustituirla" } else { " que no es una capa: elige otro nombre" }
    )))
}

/// El sistema de una tabla a partir de su texto WKT: el de su código EPSG o, si no tiene, una fila
/// propia con la definición.
fn srs_of_text(con: &Connection, prj: Option<&str>) -> rusqlite::Result<i64> {
    use rusqlite::OptionalExtension;
    let Some(text) = prj.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(-1);
    };
    if let Some(code) = crate::vector::epsg_from_prj(text) {
        return ensure_srs(con, Some(code));
    }
    let there: Option<i64> = con
        .query_row("SELECT srs_id FROM gpkg_spatial_ref_sys WHERE definition = ?1", [text], |r| r.get(0))
        .optional()?;
    if let Some(id) = there {
        return Ok(id);
    }
    let id: i64 = con.query_row("SELECT max(100000, max(srs_id) + 1) FROM gpkg_spatial_ref_sys", [], |r| r.get(0))?;
    con.execute(
        "INSERT INTO gpkg_spatial_ref_sys (srs_name, srs_id, organization, organization_coordsys_id, definition, description) VALUES ('Sistema propio', ?1, 'NONE', ?1, ?2, '')",
        params![id, text],
    )?;
    Ok(id)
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
        con.execute_batch(NEW_FILE).map_err(|e| sql_err(path, e))?;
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
        make_room(&tx, path, table.name, mode)?;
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
    let d = t.data;
    let srs = ensure_srs(con, t.epsg).map_err(|e| sql_err(path, e))?;
    // un campo `fid` de números enteros es el identificador, no una columna más
    let fid_field = fid_field(d);
    let fids = new_fids(d);
    let source: Vec<usize> = (0..d.fields.len()).filter(|&c| Some(c) != fid_field).collect();
    let types: Vec<FieldType> = source.iter().map(|&c| d.field_type(c)).collect();
    let columns: Vec<(String, FieldType)> = source.iter().zip(&types).map(|(&c, &ty)| (d.fields[c].clone(), ty)).collect();
    define(con, path, t.name, &columns)?;
    // la tabla declara «Multi» en cuanto un elemento lo pide, y entonces todos se escriben así
    let multi = d.features.iter().any(|f| pieces(&f.parts, t.kind) > 1);
    let form = Form { multi, ..Form::flat(t.kind, srs as i32) };
    let mut rows = Rows::new(columns.len());
    for (i, f) in d.features.iter().enumerate() {
        if i % 100_000 == 99_999 {
            check_cancel()?;
        }
        let blob = form.encode(&f.parts);
        let extent = blob.as_ref().and(extent(f.parts.iter().flatten()));
        let values = source.iter().zip(&types).map(|(&c, &ty)| sql_value(d.text.get(i).and_then(|r| r.get(c)).map_or("", String::as_str), ty));
        rows.insert(con, path, t.name, fids[i], blob.zip(extent), values)?;
    }
    let kind = declared(t.kind, if multi { Shapes::Multi } else { Shapes::Single });
    register_table(con, path, t.name, kind, srs, false, &rows.boxes)
}

/// Crea la tabla vacía: `fid`, `geom` y las columnas.
fn define(con: &Connection, path: &Path, name: &str, columns: &[(String, FieldType)]) -> Result<()> {
    let names = column_names(&columns.iter().map(|c| &c.0).collect::<Vec<_>>());
    let mut sql = format!("CREATE TABLE {} (fid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, geom BLOB", quote(name));
    for (n, (_, ty)) in names.iter().zip(columns) {
        sql += &format!(", {} {}", quote(n), sql_type(*ty));
    }
    sql.push(')');
    con.execute(&sql, []).map_err(|e| sql_err(path, e))?;
    Ok(())
}

/// Las filas que se van metiendo y la caja de cada una, para el índice.
struct Rows {
    marks: usize,
    boxes: Vec<(i64, [f64; 4])>,
    row: Vec<Value>,
}

impl Rows {
    fn new(columns: usize) -> Self {
        Self { marks: columns + 2, boxes: Vec::new(), row: Vec::with_capacity(columns + 2) }
    }

    fn insert(
        &mut self,
        con: &Connection,
        path: &Path,
        table: &str,
        fid: i64,
        geometry: Option<(Vec<u8>, [f64; 4])>,
        values: impl Iterator<Item = Value>,
    ) -> Result<()> {
        self.row.clear();
        self.row.push(Value::Integer(fid));
        match geometry {
            Some((blob, e)) => {
                self.boxes.push((fid, e));
                self.row.push(Value::Blob(blob));
            }
            None => self.row.push(Value::Null),
        }
        self.row.extend(values);
        self.row.resize(self.marks, Value::Null);
        let sql = format!("INSERT INTO {} VALUES ({})", quote(table), vec!["?"; self.marks].join(", "));
        con.prepare_cached(&sql)
            .and_then(|mut st| st.execute(params_from_iter(self.row.iter())))
            .map_err(|e| sql_err(path, e))?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shapes {
    Single,
    Multi,
    Mixed,
}

fn declared(kind: GeomKind, shapes: Shapes) -> &'static str {
    match (kind, shapes) {
        (_, Shapes::Mixed) => "GEOMETRY",
        (GeomKind::Point, Shapes::Single) => "POINT",
        (GeomKind::Point, Shapes::Multi) => "MULTIPOINT",
        (GeomKind::Line, Shapes::Single) => "LINESTRING",
        (GeomKind::Line, Shapes::Multi) => "MULTILINESTRING",
        (GeomKind::Polygon, Shapes::Single) => "POLYGON",
        (GeomKind::Polygon, Shapes::Multi) => "MULTIPOLYGON",
    }
}

/// Apunta una tabla ya llena en los metadatos y le crea el índice espacial.
fn register_table(con: &Connection, path: &Path, name: &str, geometry: &str, srs: i64, z: bool, boxes: &[(i64, [f64; 4])]) -> Result<()> {
    let err = |e| sql_err(path, e);
    let total = boxes.iter().fold(None, |acc: Option<[f64; 4]>, (_, e)| {
        Some(acc.map_or(*e, |a| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])]))
    });
    con.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change, min_x, min_y, max_x, max_y, srs_id) VALUES (?1, 'features', ?1, '', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![name, now_iso(), total.map(|e| e[0]), total.map(|e| e[1]), total.map(|e| e[2]), total.map(|e| e[3]), srs],
    )
    .map_err(err)?;
    con.execute(
        "INSERT INTO gpkg_geometry_columns (table_name, column_name, geometry_type_name, srs_id, z, m) VALUES (?1, 'geom', ?2, ?3, ?4, 0)",
        params![name, geometry, srs, i64::from(z)],
    )
    .map_err(err)?;
    spatial_index(con, name, "geom", "fid", boxes).map_err(err)
}

/// Escribe una tabla fila a fila, sin tener la capa entera en memoria. Nada queda en el archivo
/// hasta [`Stream::finish`]; si se abandona antes, el archivo se queda como estaba.
pub struct Stream {
    /// El archivo de destino.
    path: PathBuf,
    /// Dónde se escribe un archivo nuevo antes de que ocupe su sitio.
    temp: Option<PathBuf>,
    con: Option<Connection>,
    table: String,
    kind: GeomKind,
    srs: i64,
    types: Vec<FieldType>,
    z: bool,
    rows: Rows,
    count: i64,
    /// La columna `fid` de números enteros que traen los datos: es el identificador de la fila,
    /// no una columna más.
    ident: Option<usize>,
    /// El último identificador usado.
    last: i64,
    single: bool,
    multi: bool,
}

impl Stream {
    /// Empieza una tabla en `output` (`archivo.gpkg` o `archivo.gpkg:tabla`). Si el archivo existe,
    /// se añade o sustituye solo esa tabla. `prj` es el sistema de coordenadas como texto WKT y
    /// `z` dice si las geometrías llevan alturas.
    pub fn create(output: &Path, kind: GeomKind, prj: Option<&str>, columns: &[(String, FieldType)], z: bool) -> Result<Self> {
        let (path, table) = target(output);
        crate::paths::ensure_parent(&path)?;
        let fresh = !std::fs::metadata(&path).is_ok_and(|m| m.len() > 0);
        let temp = fresh.then(|| crate::paths::temp_sibling(&path));
        let con = match &temp {
            Some(tmp) => {
                let _ = std::fs::remove_file(tmp);
                let con = Connection::open(tmp).map_err(|e| sql_err(&path, e))?;
                con.execute_batch(NEW_FILE).map_err(|e| sql_err(&path, e))?;
                register(&con).map_err(|e| sql_err(&path, e))?;
                con
            }
            None => open_write(&path)?,
        };
        let mut out = Self {
            path,
            temp,
            con: Some(con),
            table,
            kind,
            srs: -1,
            types: columns.iter().map(|c| c.1).collect(),
            z,
            rows: Rows::new(columns.len()),
            count: 0,
            ident: columns.iter().position(|(n, t)| n.trim().eq_ignore_ascii_case("fid") && *t == FieldType::Integer),
            last: 0,
            single: false,
            multi: false,
        };
        let Some(con) = &out.con else {
            return Ok(out);
        };
        con.execute_batch("BEGIN IMMEDIATE").map_err(|e| sql_err(&out.path, e))?;
        if out.temp.is_none() && object(con, "gpkg_contents").map_err(|e| sql_err(&out.path, e))?.is_none() {
            return Err(Error::Param(format!("{} es una base de datos pero no un GeoPackage: elige otro archivo", out.path.display())));
        }
        ensure_core(con).map_err(|e| sql_err(&out.path, e))?;
        make_room(con, &out.path, &out.table, Put::Replace)?;
        out.srs = srs_of_text(con, prj).map_err(|e| sql_err(&out.path, e))?;
        let own: Vec<(String, FieldType)> = columns.iter().enumerate().filter(|(k, _)| Some(*k) != out.ident).map(|(_, c)| c.clone()).collect();
        out.rows = Rows::new(own.len());
        define(con, &out.path, &out.table, &own)?;
        Ok(out)
    }

    /// Añade un elemento: sus partes (los anillos exteriores en el sentido de las agujas del reloj
    /// y cada hueco detrás del suyo) y el texto de cada columna.
    pub fn push<S: AsRef<str>>(&mut self, parts: &[Vec<[f64; 2]>], row: &[S]) -> Result<()> {
        let blob = Form::flat(self.kind, self.srs as i32).encode(parts);
        let n = pieces(parts, self.kind);
        let geometry = blob.zip(extent(parts.iter().flatten()));
        let values: Vec<Value> = self.types.iter().enumerate().map(|(k, &t)| sql_value(row.get(k).map_or("", |v| v.as_ref()), t)).collect();
        self.add(geometry, n, values)
    }

    /// Añade un punto (un vértice) o una línea con sus alturas; la tabla ha de haberse creado con
    /// `z`.
    pub fn push_xyz<S: AsRef<str>>(&mut self, points: &[[f64; 3]], row: &[S]) -> Result<()> {
        let blob = super::geom::encode_xyz(self.kind, self.srs as i32, points);
        let flat: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1]]).collect();
        let geometry = blob.zip(extent(flat.iter()));
        let values: Vec<Value> = self.types.iter().enumerate().map(|(k, &t)| sql_value(row.get(k).map_or("", |v| v.as_ref()), t)).collect();
        self.add(geometry, 1, values)
    }

    /// Añade un elemento cuyas alturas da `height` según la posición.
    pub fn push_draped<S: AsRef<str>>(&mut self, parts: &[Vec<[f64; 2]>], height: &dyn Fn([f64; 2]) -> f64, row: &[S]) -> Result<()> {
        let form = Form { z: Some(height), ..Form::flat(self.kind, self.srs as i32) };
        let n = pieces(parts, self.kind);
        let geometry = form.encode(parts).zip(extent(parts.iter().flatten()));
        let values: Vec<Value> = self.types.iter().enumerate().map(|(k, &t)| sql_value(row.get(k).map_or("", |v| v.as_ref()), t)).collect();
        self.add(geometry, n, values)
    }

    fn add(&mut self, geometry: Option<(Vec<u8>, [f64; 4])>, shapes: usize, mut values: Vec<Value>) -> Result<()> {
        let Some(con) = &self.con else {
            return Ok(());
        };
        if geometry.is_some() {
            self.single |= shapes == 1;
            self.multi |= shapes > 1;
        }
        self.count += 1;
        if self.count % 100_000 == 0 {
            check_cancel()?;
        }
        // el identificador que traen los datos se respeta mientras crezca; uno repetido o que
        // falte (un elemento partido en varios, uno nuevo) toma el siguiente libre
        let own = self.ident.map(|k| values.remove(k));
        self.last = match own {
            Some(Value::Integer(v)) if v > self.last => v,
            _ => self.last + 1,
        };
        self.rows.insert(con, &self.path, &self.table, self.last, geometry, values.into_iter())
    }

    /// Cierra la tabla: metadatos, índice y confirmación.
    pub fn finish(mut self) -> Result<()> {
        let Some(con) = self.con.take() else {
            return Ok(());
        };
        let shapes = match (self.single, self.multi) {
            (true, true) => Shapes::Mixed,
            (false, true) => Shapes::Multi,
            _ => Shapes::Single,
        };
        register_table(&con, &self.path, &self.table, declared(self.kind, shapes), self.srs, self.z, &self.rows.boxes)?;
        con.execute_batch("COMMIT").map_err(|e| sql_err(&self.path, e))?;
        con.close().map_err(|(_, e)| sql_err(&self.path, e))?;
        if let Some(tmp) = self.temp.take() {
            std::fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
            std::fs::rename(&tmp, &self.path)?;
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // sin `finish`: la transacción abierta se deshace al cerrar y el archivo nuevo sobra
        drop(self.con.take());
        if let Some(tmp) = self.temp.take() {
            let _ = std::fs::remove_file(tmp);
        }
    }
}

/// Crea el índice espacial de la extensión `gpkg_rtree_index` y sus disparadores. Se llena antes
/// de crearlos, de una vez.
fn spatial_index(con: &Connection, table: &str, geom: &str, pk: &str, boxes: &[(i64, [f64; 4])]) -> rusqlite::Result<()> {
    let tree = format!("rtree_{table}_{geom}");
    let rq = quote(&tree);
    con.execute(&format!("CREATE VIRTUAL TABLE {rq} USING rtree(id, minx, maxx, miny, maxy)"), [])?;
    super::rtree::bulk_load(con, &tree, boxes)?;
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
const REFERENCES: [(&str, &str); 8] = [
    ("gpkg_geometry_columns", "table_name"),
    ("gpkg_extensions", "table_name"),
    ("gpkg_data_columns", "table_name"),
    ("gpkg_metadata_reference", "table_name"),
    ("gpkg_ogr_contents", "table_name"),
    ("layer_styles", "f_table_name"),
    ("hipso_styles", "table_name"),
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
        if keep_styles && t.ends_with("_styles") {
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

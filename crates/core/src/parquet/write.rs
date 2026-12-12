//! Escritura de GeoParquet: sin compresión y con codificación plana, que cualquier lector admite.
//!
//! Cada campo es una columna opcional (los vacíos son nulos) y la geometría va en WKB en la
//! columna `geometry`, descrita en el metadato `geo`. Las filas se reparten en grupos de
//! [`ROWS_PER_GROUP`] para que los lectores puedan decodificarlos en paralelo.

use std::path::Path;

use crate::fieldtype::FieldType;
use crate::gpkg::geom::Form;
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

const ROWS_PER_GROUP: usize = 131_072;

// tipos físicos de Parquet
const BOOLEAN: i32 = 0;
const INT32: i32 = 1;
const INT64: i32 = 2;
const DOUBLE: i32 = 5;
const BYTE_ARRAY: i32 = 6;

// tipos de campo del protocolo compacto de Thrift
const T_I32: u8 = 5;
const T_I64: u8 = 6;
const T_BINARY: u8 = 8;
const T_LIST: u8 = 9;
const T_STRUCT: u8 = 12;

/// Un escritor del protocolo compacto de Thrift.
struct Tw {
    b: Vec<u8>,
    last: i16,
    stack: Vec<i16>,
}

impl Tw {
    fn new() -> Self {
        Self {
            b: Vec::new(),
            last: 0,
            stack: Vec::new(),
        }
    }

    fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.b.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.b.push(v as u8);
    }

    fn zigzag(&mut self, v: i64) {
        self.varint(((v << 1) ^ (v >> 63)) as u64);
    }

    fn header(&mut self, id: i16, ty: u8) {
        let delta = id - self.last;
        if (1..=15).contains(&delta) {
            self.b.push(((delta as u8) << 4) | ty);
        } else {
            self.b.push(ty);
            self.zigzag(i64::from(id));
        }
        self.last = id;
    }

    fn i32(&mut self, id: i16, v: i32) {
        self.header(id, T_I32);
        self.zigzag(i64::from(v));
    }

    fn i64(&mut self, id: i16, v: i64) {
        self.header(id, T_I64);
        self.zigzag(v);
    }

    fn bin(&mut self, id: i16, v: &[u8]) {
        self.header(id, T_BINARY);
        self.varint(v.len() as u64);
        self.b.extend_from_slice(v);
    }

    fn list(&mut self, id: i16, ty: u8, n: usize) {
        self.header(id, T_LIST);
        self.list_head(ty, n);
    }

    fn list_head(&mut self, ty: u8, n: usize) {
        if n < 15 {
            self.b.push(((n as u8) << 4) | ty);
        } else {
            self.b.push(0xF0 | ty);
            self.varint(n as u64);
        }
    }

    /// Abre una estructura como campo de otra.
    fn field_struct(&mut self, id: i16) {
        self.header(id, T_STRUCT);
        self.begin();
    }

    fn begin(&mut self) {
        self.stack.push(self.last);
        self.last = 0;
    }

    fn end(&mut self) {
        self.b.push(0);
        self.last = self.stack.pop().unwrap_or(0);
    }
}

/// Una columna lista para escribir: su nombre, su tipo y cómo se saca el valor de cada fila.
struct Col {
    name: String,
    physical: i32,
    /// `ConvertedType` de Parquet (0 = UTF8, 6 = DATE), si tiene.
    converted: Option<i32>,
    /// Posición del campo en la capa; `None` para la geometría.
    field: Option<usize>,
    ty: FieldType,
}

fn columns(d: &VectorData) -> Vec<Col> {
    let mut out = Vec::new();
    let mut taken: Vec<String> = vec!["geometry".into()];
    for (c, name) in d.fields.iter().enumerate() {
        let mut n = if name.is_empty() {
            format!("campo_{}", c + 1)
        } else {
            name.clone()
        };
        while taken.iter().any(|t| t.eq_ignore_ascii_case(&n)) {
            n.push('_');
        }
        taken.push(n.clone());
        let ty = d.field_type(c);
        let (physical, converted) = match ty {
            FieldType::Integer => (INT64, None),
            FieldType::Real => (DOUBLE, None),
            FieldType::Bool => (BOOLEAN, None),
            FieldType::Date => (INT32, Some(6)),
            FieldType::Text | FieldType::Link => (BYTE_ARRAY, Some(0)),
        };
        out.push(Col {
            name: n,
            physical,
            converted,
            field: Some(c),
            ty,
        });
    }
    out.push(Col {
        name: "geometry".into(),
        physical: BYTE_ARRAY,
        converted: None,
        field: None,
        ty: FieldType::Text,
    });
    out
}

/// Los valores presentes de una columna en un tramo de filas, ya en PLAIN, y qué filas los tienen.
fn encode_column(
    d: &VectorData,
    col: &Col,
    rows: std::ops::Range<usize>,
    wkb: &[Option<Vec<u8>>],
) -> (Vec<bool>, Vec<u8>) {
    let n = rows.len();
    let mut valid = Vec::with_capacity(n);
    let mut out = Vec::new();
    let mut bits: Vec<bool> = Vec::new();
    for i in rows {
        let (text, num) = match col.field {
            Some(c) => (
                d.text
                    .get(i)
                    .and_then(|r| r.get(c))
                    .map_or("", String::as_str),
                d.num
                    .get(i)
                    .and_then(|r| r.get(c))
                    .copied()
                    .unwrap_or(f64::NAN),
            ),
            None => ("", f64::NAN),
        };
        let present = match (col.field, col.ty) {
            (None, _) => match wkb.get(i).and_then(Option::as_ref) {
                Some(w) => {
                    out.extend((w.len() as u32).to_le_bytes());
                    out.extend_from_slice(w);
                    true
                }
                None => false,
            },
            (_, FieldType::Integer) if num.is_finite() => {
                out.extend((num as i64).to_le_bytes());
                true
            }
            (_, FieldType::Real) if num.is_finite() => {
                out.extend(num.to_le_bytes());
                true
            }
            (_, FieldType::Bool) if num.is_finite() => {
                bits.push(num != 0.0);
                true
            }
            (_, FieldType::Date) if num.is_finite() => {
                out.extend((num as i32).to_le_bytes());
                true
            }
            (_, FieldType::Text | FieldType::Link) if !text.is_empty() => {
                out.extend((text.len() as u32).to_le_bytes());
                out.extend_from_slice(text.as_bytes());
                true
            }
            _ => false,
        };
        valid.push(present);
    }
    if col.physical == BOOLEAN {
        out = bits
            .chunks(8)
            .map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0u8, |a, (k, b)| a | (u8::from(*b) << k))
            })
            .collect();
    }
    (valid, out)
}

/// Los niveles de definición (1 si hay valor, 0 si es nulo) como una sola racha empaquetada.
fn levels(valid: &[bool]) -> Vec<u8> {
    let groups = valid.len().div_ceil(8);
    let mut body = Vec::with_capacity(groups + 6);
    let mut w = Tw::new();
    w.varint(((groups as u64) << 1) | 1);
    body.extend(w.b);
    body.extend(valid.chunks(8).map(|c| {
        c.iter()
            .enumerate()
            .fold(0u8, |a, (k, v)| a | (u8::from(*v) << k))
    }));
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend(body);
    out
}

struct Chunk {
    offset: u64,
    bytes: u64,
    values: usize,
}

fn write_chunk(
    file: &mut Vec<u8>,
    d: &VectorData,
    col: &Col,
    rows: std::ops::Range<usize>,
    wkb: &[Option<Vec<u8>>],
) -> Chunk {
    let values = rows.len();
    let (valid, plain) = encode_column(d, col, rows, wkb);
    let mut page = levels(&valid);
    page.extend(plain);
    let mut h = Tw::new();
    h.i32(1, 0);
    h.i32(2, page.len() as i32);
    h.i32(3, page.len() as i32);
    h.field_struct(5);
    h.i32(1, values as i32);
    h.i32(2, 0);
    h.i32(3, 3);
    h.i32(4, 3);
    h.end();
    h.end_top();
    let offset = file.len() as u64;
    file.extend(h.b);
    file.extend(page);
    Chunk {
        offset,
        bytes: file.len() as u64 - offset,
        values,
    }
}

impl Tw {
    /// Cierra la estructura de nivel superior (no hay campo que la abra).
    fn end_top(&mut self) {
        self.b.push(0);
    }
}

/// Datos de un datum para escribir su PROJJSON: código del sistema geográfico, nombre del sistema,
/// nombre del datum, elipsoide con sus semiejes y aplanamiento inverso.
struct Datum {
    geographic: u16,
    name: &'static str,
    datum: &'static str,
    ellipsoid: &'static str,
    a: f64,
    inv_f: f64,
}

const ETRS89: Datum = Datum {
    geographic: 4258,
    name: "ETRS89",
    datum: "European Terrestrial Reference System 1989",
    ellipsoid: "GRS 1980",
    a: 6378137.0,
    inv_f: 298.257222101,
};
const WGS84: Datum = Datum {
    geographic: 4326,
    name: "WGS 84",
    datum: "World Geodetic System 1984",
    ellipsoid: "WGS 84",
    a: 6378137.0,
    inv_f: 298.257223563,
};
const ED50: Datum = Datum {
    geographic: 4230,
    name: "ED50",
    datum: "European Datum 1950",
    ellipsoid: "International 1924",
    a: 6378388.0,
    inv_f: 297.0,
};

fn geographic_cs() -> &'static str {
    "{\"subtype\":\"ellipsoidal\",\"axis\":[{\"name\":\"Geodetic latitude\",\"abbreviation\":\"Lat\",\"direction\":\"north\",\"unit\":\"degree\"},{\"name\":\"Geodetic longitude\",\"abbreviation\":\"Lon\",\"direction\":\"east\",\"unit\":\"degree\"}]}"
}

fn geographic_json(d: &Datum) -> String {
    format!(
        "{{\"type\":\"GeographicCRS\",\"name\":\"{}\",\"datum\":{{\"type\":\"GeodeticReferenceFrame\",\"name\":\"{}\",\"ellipsoid\":{{\"name\":\"{}\",\"semi_major_axis\":{},\"inverse_flattening\":{}}}}},\"coordinate_system\":{},\"id\":{{\"authority\":\"EPSG\",\"code\":{}}}}}",
        d.name,
        d.datum,
        d.ellipsoid,
        d.a,
        d.inv_f,
        geographic_cs(),
        d.geographic
    )
}

fn utm_json(epsg: u16, d: &Datum, zone: u16, south: bool) -> String {
    let hemi = if south { 'S' } else { 'N' };
    let param = |name: &str, value: f64, unit: &str, code: u32| {
        format!(
            "{{\"name\":\"{name}\",\"value\":{value},\"unit\":\"{unit}\",\"id\":{{\"authority\":\"EPSG\",\"code\":{code}}}}}"
        )
    };
    let base = geographic_json(d).replacen("{\"type\":\"GeographicCRS\",", "{", 1);
    format!(
        "{{\"type\":\"ProjectedCRS\",\"name\":\"{} / UTM zone {zone}{hemi}\",\"base_crs\":{base},\"conversion\":{{\"name\":\"UTM zone {zone}{hemi}\",\"method\":{{\"name\":\"Transverse Mercator\",\"id\":{{\"authority\":\"EPSG\",\"code\":9807}}}},\"parameters\":[{},{},{},{},{}]}},\"coordinate_system\":{{\"subtype\":\"Cartesian\",\"axis\":[{{\"name\":\"Easting\",\"abbreviation\":\"E\",\"direction\":\"east\",\"unit\":\"metre\"}},{{\"name\":\"Northing\",\"abbreviation\":\"N\",\"direction\":\"north\",\"unit\":\"metre\"}}]}},\"id\":{{\"authority\":\"EPSG\",\"code\":{epsg}}}}}",
        d.name,
        param("Latitude of natural origin", 0.0, "degree", 8801),
        param(
            "Longitude of natural origin",
            f64::from(zone) * 6.0 - 183.0,
            "degree",
            8802
        ),
        param("Scale factor at natural origin", 0.9996, "unity", 8805),
        param("False easting", 500000.0, "metre", 8806),
        param(
            "False northing",
            if south { 10_000_000.0 } else { 0.0 },
            "metre",
            8807
        ),
    )
}

/// El PROJJSON del sistema de coordenadas, para los que se saben escribir entero: los geográficos
/// ETRS89 y ED50 y las zonas UTM de ETRS89, WGS 84 y ED50. Para el resto, `None`.
fn projjson(epsg: u16) -> Option<String> {
    Some(match epsg {
        4258 => geographic_json(&ETRS89),
        4230 => geographic_json(&ED50),
        25828..=25838 => utm_json(epsg, &ETRS89, epsg - 25800, false),
        23028..=23038 => utm_json(epsg, &ED50, epsg - 23000, false),
        32601..=32660 => utm_json(epsg, &WGS84, epsg - 32600, false),
        32701..=32760 => utm_json(epsg, &WGS84, epsg - 32700, true),
        _ => return None,
    })
}

/// El sistema de coordenadas como claves de la columna en `geo`. WGS 84 se omite (es el que
/// GeoParquet da por supuesto). Si no se sabe escribir el PROJJSON, `crs` queda en `null` (sistema
/// desconocido, para que ningún lector tropiece) y el código se guarda en una clave propia que HIPSO
/// recupera al leer.
fn crs_json(epsg: u16) -> String {
    if epsg == 4326 {
        return String::new();
    }
    match projjson(epsg) {
        Some(j) => format!(",\"crs\":{j}"),
        None => format!(",\"crs\":null,\"hipso_epsg\":{epsg}"),
    }
}

pub fn write_vector(path: &Path, d: &VectorData, kind: GeomKind, epsg: Option<u16>) -> Result<()> {
    if d.features.len() > i32::MAX as usize {
        return Err(Error::Param(
            "demasiados elementos para un archivo Parquet".into(),
        ));
    }
    let form = Form::flat(kind, epsg.map_or(0, i32::from));
    let wkb: Vec<Option<Vec<u8>>> = d
        .features
        .iter()
        .map(|f| form.encode_wkb(&f.parts))
        .collect();
    let cols = columns(d);
    let n = d.features.len();
    let mut file = b"PAR1".to_vec();
    let mut groups: Vec<(Vec<Chunk>, usize)> = Vec::new();
    let mut start = 0;
    loop {
        let end = (start + ROWS_PER_GROUP).min(n);
        let chunks = cols
            .iter()
            .map(|c| write_chunk(&mut file, d, c, start..end, &wkb))
            .collect();
        groups.push((chunks, end - start));
        start = end;
        if start >= n {
            break;
        }
    }
    let kinds = match kind {
        GeomKind::Point => "Point",
        GeomKind::Line => "LineString",
        GeomKind::Polygon => "Polygon",
    };
    let bbox = if n > 0 && d.bounds.iter().all(|v| v.is_finite()) {
        format!(
            ",\"bbox\":[{:?},{:?},{:?},{:?}]",
            d.bounds[0], d.bounds[1], d.bounds[2], d.bounds[3]
        )
    } else {
        String::new()
    };
    let geo = format!(
        "{{\"version\":\"1.0.0\",\"primary_column\":\"geometry\",\"columns\":{{\"geometry\":{{\"encoding\":\"WKB\",\"geometry_types\":[\"{kinds}\"]{}{bbox}}}}}}}",
        epsg.map(crs_json).unwrap_or_default()
    );
    let mut m = Tw::new();
    m.i32(1, 1);
    m.list(2, T_STRUCT, cols.len() + 1);
    m.begin();
    m.bin(4, b"schema");
    m.i32(5, cols.len() as i32);
    m.end();
    for c in &cols {
        m.begin();
        m.i32(1, c.physical);
        m.i32(3, 1);
        m.bin(4, c.name.as_bytes());
        if let Some(ct) = c.converted {
            m.i32(6, ct);
        }
        m.end();
    }
    m.i64(3, n as i64);
    m.list(4, T_STRUCT, groups.len());
    for (chunks, rows) in &groups {
        m.begin();
        m.list(1, T_STRUCT, chunks.len());
        for (c, ch) in cols.iter().zip(chunks) {
            m.begin();
            m.i64(2, ch.offset as i64);
            m.field_struct(3);
            m.i32(1, c.physical);
            m.list(2, T_I32, 2);
            m.zigzag(0);
            m.zigzag(3);
            m.list(3, T_BINARY, 1);
            m.varint(c.name.len() as u64);
            m.b.extend_from_slice(c.name.as_bytes());
            m.i32(4, 0);
            m.i64(5, ch.values as i64);
            m.i64(6, ch.bytes as i64);
            m.i64(7, ch.bytes as i64);
            m.i64(9, ch.offset as i64);
            m.end();
            m.end();
        }
        m.i64(2, chunks.iter().map(|c| c.bytes as i64).sum());
        m.i64(3, *rows as i64);
        m.end();
    }
    m.list(5, T_STRUCT, 1);
    m.begin();
    m.bin(1, b"geo");
    m.bin(2, geo.as_bytes());
    m.end();
    m.bin(6, b"HIPSO");
    m.end_top();
    file.extend_from_slice(&m.b);
    file.extend((m.b.len() as u32).to_le_bytes());
    file.extend_from_slice(b"PAR1");
    std::fs::write(path, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> VectorData {
        let mut d = VectorData {
            polygons: true,
            fields: vec![
                "id".into(),
                "area".into(),
                "nombre".into(),
                "ok".into(),
                "dia".into(),
            ],
            ..Default::default()
        };
        d.types = vec![
            FieldType::Integer,
            FieldType::Real,
            FieldType::Text,
            FieldType::Bool,
            FieldType::Date,
        ];
        let rows = [
            (
                "1",
                "2.5",
                "uno",
                "Sí",
                "2024-02-29",
                "1",
                "2.5",
                "uno",
                "1",
                "19782",
            ),
            ("2", "", "", "No", "", "2", "nan", "", "0", "nan"),
        ];
        for (k, r) in rows.iter().enumerate() {
            let off = k as f64 * 10.0;
            d.features.push(crate::view::Feature {
                parts: vec![
                    vec![
                        [off, 0.0],
                        [off, 4.0],
                        [off + 4.0, 4.0],
                        [off + 4.0, 0.0],
                        [off, 0.0],
                    ],
                    vec![
                        [off + 1.0, 1.0],
                        [off + 2.0, 1.0],
                        [off + 2.0, 2.0],
                        [off + 1.0, 2.0],
                        [off + 1.0, 1.0],
                    ],
                ],
            });
            d.text.push(vec![
                r.0.into(),
                r.1.into(),
                r.2.into(),
                r.3.into(),
                r.4.into(),
            ]);
            let n = |t: &str| t.parse::<f64>().unwrap_or(f64::NAN);
            d.num.push(vec![n(r.5), n(r.6), f64::NAN, n(r.8), n(r.9)]);
        }
        d.bounds = [0.0, 0.0, 14.0, 4.0];
        d
    }

    #[test]
    fn a_written_layer_reads_back_with_its_holes_types_and_nulls() {
        let dir = std::env::temp_dir().join(format!("hipso_pq_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.parquet");
        write_vector(&path, &sample(), GeomKind::Polygon, Some(25830)).unwrap();
        let (d, kind, epsg, skipped) = super::super::read_vector(&path).unwrap();
        assert_eq!((kind, skipped), (GeomKind::Polygon, 0));
        assert_eq!(epsg, Some(25830));
        assert_eq!(d.features.len(), 2);
        assert_eq!(d.features[0].parts.len(), 2);
        assert_eq!(d.fields, ["id", "area", "nombre", "ok", "dia"]);
        assert_eq!(d.text[0], ["1", "2.5", "uno", "Sí", "2024-02-29"]);
        assert_eq!(d.text[1][0], "2");
        assert!(d.text[1][1].is_empty() && d.text[1][2].is_empty() && d.text[1][4].is_empty());
        assert_eq!(d.text[1][3], "No");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_crs_without_projjson_is_kept_in_the_own_key() {
        let dir = std::env::temp_dir().join(format!("hipso_pq3_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("e.parquet");
        write_vector(&path, &sample(), GeomKind::Polygon, Some(3035)).unwrap();
        assert_eq!(super::super::epsg_hint(&path), Some(3035));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_layer_still_writes_a_readable_file() {
        let dir = std::env::temp_dir().join(format!("hipso_pq0_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v.parquet");
        let d = VectorData {
            points: true,
            ..Default::default()
        };
        write_vector(&path, &d, GeomKind::Point, Some(4326)).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"PAR1"));
        std::fs::remove_dir_all(&dir).ok();
    }
}

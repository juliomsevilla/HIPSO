//! Capas GeoParquet (`.parquet`, `.geoparquet`), con lector y escritor propios.
//!
//! Un archivo Parquet termina en un pie de página (metadatos en Thrift compacto) que dice dónde está
//! cada columna de cada grupo de filas; cada columna es una sucesión de páginas, a veces con un
//! diccionario por delante, comprimidas por separado. Se leen las columnas planas (sin listas ni
//! estructuras) de tipo booleano, entero, decimal, texto, fecha y marca de tiempo; la geometría va
//! en WKB en la columna que nombra el metadato `geo` de GeoParquet (o en una llamada `geometry`).
//! Las columnas anidadas se dejan fuera, y la geometría nativa de GeoParquet 1.1 (estructuras de
//! coordenadas) no se lee. Compresión: sin ella, Snappy, Gzip y Zstandard. Codificaciones: plana,
//! diccionario y RLE.
//!
//! Los grupos de filas se decodifican en paralelo. Referencias: Apache Parquet, formato de
//! archivo (parquet.apache.org/docs/file-format) y especificación GeoParquet 1.1
//! (geoparquet.org).

use std::io::Read;
use std::path::Path;

use rayon::prelude::*;

mod write;
pub use write::write_vector;

use crate::fieldtype::FieldType;
use crate::geojson::{Feat, Layer};
use crate::json::Json;
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

const MAGIC: &[u8; 4] = b"PAR1";
/// El mayor Parquet que se lee entero en memoria.
const MAX_BYTES: u64 = 4 << 30;
const MAX_FOOTER: usize = 256 << 20;

fn bad(what: &str) -> Error {
    Error::Format(format!("Parquet no válido ({what})"))
}

fn unsupported(what: String) -> Error {
    Error::Unsupported(format!("Parquet: {what}"))
}

// --- Thrift compacto ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum T {
    Int(i64),
    Bool(bool),
    Double,
    Bin(Vec<u8>),
    List(Vec<T>),
    Struct(Vec<(i16, T)>),
}

impl T {
    fn int(&self) -> Option<i64> {
        match self {
            T::Int(i) => Some(*i),
            _ => None,
        }
    }

    fn list(&self) -> &[T] {
        match self {
            T::List(l) => l,
            _ => &[],
        }
    }

    fn string(&self) -> Option<String> {
        match self {
            T::Bin(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }

    fn field(&self, id: i16) -> Option<&T> {
        match self {
            T::Struct(f) => f.iter().find(|(i, _)| *i == id).map(|(_, v)| v),
            _ => None,
        }
    }

    fn get_int(&self, id: i16) -> Option<i64> {
        self.field(id).and_then(T::int)
    }
}

struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl Rd<'_> {
    fn byte(&mut self) -> Option<u8> {
        let v = *self.b.get(self.at)?;
        self.at += 1;
        Some(v)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..70).step_by(7) {
            let b = self.byte()?;
            v |= u64::from(b & 0x7F).checked_shl(shift)?;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn zigzag(&mut self) -> Option<i64> {
        let v = self.varint()?;
        Some(((v >> 1) as i64) ^ -((v & 1) as i64))
    }

    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn value(&mut self, ty: u8, depth: usize) -> Option<T> {
        if depth > 24 {
            return None;
        }
        Some(match ty {
            1 => T::Bool(true),
            2 => T::Bool(false),
            3 => T::Int(i64::from(self.byte()? as i8)),
            4..=6 => T::Int(self.zigzag()?),
            7 => {
                self.take(8)?;
                T::Double
            }
            8 => {
                let n = usize::try_from(self.varint()?).ok()?;
                T::Bin(self.take(n)?.to_vec())
            }
            9 | 10 => {
                let h = self.byte()?;
                let et = h & 0x0F;
                let mut n = usize::from(h >> 4);
                if n == 15 {
                    n = usize::try_from(self.varint()?).ok()?;
                }
                // cada elemento ocupa al menos un byte
                if n > self.b.len().saturating_sub(self.at) {
                    return None;
                }
                let mut out = Vec::with_capacity(n);
                for _ in 0..n {
                    out.push(if et == 1 || et == 2 {
                        T::Bool(self.byte()? == 1)
                    } else {
                        self.value(et, depth + 1)?
                    });
                }
                T::List(out)
            }
            12 => T::Struct(self.record(depth + 1)?),
            _ => return None,
        })
    }

    fn record(&mut self, depth: usize) -> Option<Vec<(i16, T)>> {
        let mut out = Vec::new();
        let mut last = 0i16;
        loop {
            let h = self.byte()?;
            if h == 0 {
                return Some(out);
            }
            let id = if h >> 4 == 0 {
                i16::try_from(self.zigzag()?).ok()?
            } else {
                last.checked_add(i16::from(h >> 4))?
            };
            last = id;
            out.push((id, self.value(h & 0x0F, depth)?));
        }
    }
}

// --- compresión --------------------------------------------------------------------------------

/// Descomprime un bloque Snappy sin marco (el que usa Parquet).
fn snappy(src: &[u8], expected: usize) -> Option<Vec<u8>> {
    let mut r = Rd { b: src, at: 0 };
    let n = usize::try_from(r.varint()?).ok()?;
    if n != expected {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(n);
    while out.len() < n {
        let tag = r.byte()?;
        match tag & 3 {
            0 => {
                let mut len = usize::from(tag >> 2);
                if len >= 60 {
                    let extra = len - 59;
                    let mut v = 0usize;
                    for (k, b) in r.take(extra)?.iter().enumerate() {
                        v |= usize::from(*b) << (8 * k);
                    }
                    len = v;
                }
                out.extend_from_slice(r.take(len.checked_add(1)?)?);
            }
            kind => {
                let (len, off) = match kind {
                    1 => (
                        4 + usize::from((tag >> 2) & 7),
                        (usize::from(tag >> 5) << 8) | usize::from(r.byte()?),
                    ),
                    2 => (
                        1 + usize::from(tag >> 2),
                        usize::from(u16::from_le_bytes(r.take(2)?.try_into().ok()?)),
                    ),
                    _ => (
                        1 + usize::from(tag >> 2),
                        u32::from_le_bytes(r.take(4)?.try_into().ok()?) as usize,
                    ),
                };
                if off == 0 || off > out.len() || out.len() + len > n {
                    return None;
                }
                // la copia puede solaparse con lo que va escribiendo
                let from = out.len() - off;
                for k in 0..len {
                    let b = out[from + k];
                    out.push(b);
                }
            }
        }
    }
    (out.len() == n).then_some(out)
}

fn decompress(codec: i64, data: &[u8], size: usize) -> Result<Vec<u8>> {
    // una página no descomprime a más de lo que el formato admite: se acota contra tamaños falsos
    if size > 1 << 31 {
        return Err(bad("página demasiado grande"));
    }
    match codec {
        0 => Ok(data.to_vec()),
        1 => snappy(data, size).ok_or_else(|| bad("bloque Snappy corrupto")),
        2 => {
            let mut out = Vec::with_capacity(size);
            flate2::read::GzDecoder::new(data)
                .take(size as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|_| bad("bloque Gzip corrupto"))?;
            Ok(out)
        }
        6 => {
            let mut out = Vec::with_capacity(size);
            let mut d = ruzstd::decoding::StreamingDecoder::new(data)
                .map_err(|_| bad("bloque Zstandard corrupto"))?;
            (&mut d)
                .take(size as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|_| bad("bloque Zstandard corrupto"))?;
            Ok(out)
        }
        c => Err(unsupported(format!(
            "compresión {} no admitida; guárdalo con Snappy, Gzip, Zstandard o sin comprimir",
            match c {
                3 => "LZO",
                4 => "Brotli",
                5 | 7 => "LZ4",
                _ => "desconocida",
            }
        ))),
    }
}

// --- niveles y valores -------------------------------------------------------------------------

/// Decodifica `count` valores del híbrido RLE / empaquetado de bits que usan los niveles y los
/// índices de diccionario.
fn hybrid(buf: &[u8], bit_width: u32, count: usize) -> Option<Vec<u32>> {
    if bit_width > 32 {
        return None;
    }
    let mut out: Vec<u32> = Vec::with_capacity(count.min(1 << 20));
    let mut r = Rd { b: buf, at: 0 };
    let bytes = (bit_width as usize).div_ceil(8);
    while out.len() < count {
        let h = r.varint()?;
        if h & 1 == 0 {
            let run = usize::try_from(h >> 1).ok()?;
            let mut v = 0u32;
            for (k, b) in r.take(bytes)?.iter().enumerate() {
                v |= u32::from(*b) << (8 * k);
            }
            let take = run.min(count - out.len());
            out.resize(out.len() + take, v);
        } else {
            let groups = usize::try_from(h >> 1).ok()?;
            let n = groups.checked_mul(8)?;
            let data = r.take(groups.checked_mul(bit_width as usize)?)?;
            let take = n.min(count - out.len());
            let mut bit = 0usize;
            for _ in 0..take {
                let mut v = 0u64;
                for k in 0..bit_width as usize {
                    let p = bit + k;
                    v |= u64::from((data[p / 8] >> (p % 8)) & 1) << k;
                }
                bit += bit_width as usize;
                out.push(v as u32);
            }
        }
    }
    Some(out)
}

enum Vals {
    Bool(Vec<bool>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
    Bin { data: Vec<u8>, ends: Vec<usize> },
}

impl Vals {
    fn new(physical: i64) -> Option<Vals> {
        Some(match physical {
            0 => Vals::Bool(Vec::new()),
            1 => Vals::I32(Vec::new()),
            2 => Vals::I64(Vec::new()),
            4 => Vals::F32(Vec::new()),
            5 => Vals::F64(Vec::new()),
            6 => Vals::Bin {
                data: Vec::new(),
                ends: Vec::new(),
            },
            _ => return None,
        })
    }

    fn len(&self) -> usize {
        match self {
            Vals::Bool(v) => v.len(),
            Vals::I32(v) => v.len(),
            Vals::I64(v) => v.len(),
            Vals::F32(v) => v.len(),
            Vals::F64(v) => v.len(),
            Vals::Bin { ends, .. } => ends.len(),
        }
    }

    /// Añade `n` valores en codificación plana.
    fn plain(&mut self, buf: &[u8], n: usize) -> Option<()> {
        macro_rules! fixed {
            ($v:expr, $t:ty) => {{
                let w = std::mem::size_of::<$t>();
                let bytes = buf.get(..n.checked_mul(w)?)?;
                $v.extend(
                    bytes
                        .chunks_exact(w)
                        .map(|c| <$t>::from_le_bytes(c.try_into().unwrap_or_default())),
                );
            }};
        }
        match self {
            Vals::Bool(v) => {
                let bytes = buf.get(..n.div_ceil(8))?;
                v.extend((0..n).map(|i| bytes[i / 8] >> (i % 8) & 1 == 1));
            }
            Vals::I32(v) => fixed!(v, i32),
            Vals::I64(v) => fixed!(v, i64),
            Vals::F32(v) => fixed!(v, f32),
            Vals::F64(v) => fixed!(v, f64),
            Vals::Bin { data, ends } => {
                let mut at = 0usize;
                for _ in 0..n {
                    let len = u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?) as usize;
                    at += 4;
                    data.extend_from_slice(buf.get(at..at.checked_add(len)?)?);
                    at += len;
                    ends.push(data.len());
                }
            }
        }
        Some(())
    }

    /// Añade los valores del diccionario que señalan los índices.
    fn gather(&mut self, dict: &Vals, idx: &[u32]) -> Option<()> {
        macro_rules! pick {
            ($v:expr, $d:expr) => {{
                for i in idx {
                    $v.push(*$d.get(*i as usize)?);
                }
            }};
        }
        match (self, dict) {
            (Vals::Bool(v), Vals::Bool(d)) => pick!(v, d),
            (Vals::I32(v), Vals::I32(d)) => pick!(v, d),
            (Vals::I64(v), Vals::I64(d)) => pick!(v, d),
            (Vals::F32(v), Vals::F32(d)) => pick!(v, d),
            (Vals::F64(v), Vals::F64(d)) => pick!(v, d),
            (Vals::Bin { data, ends }, Vals::Bin { data: dd, ends: de }) => {
                for i in idx {
                    let k = *i as usize;
                    let end = *de.get(k)?;
                    let start = if k == 0 { 0 } else { de[k - 1] };
                    data.extend_from_slice(dd.get(start..end)?);
                    ends.push(data.len());
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn bytes(&self, i: usize) -> Option<&[u8]> {
        match self {
            Vals::Bin { data, ends } => {
                let end = *ends.get(i)?;
                data.get(if i == 0 { 0 } else { ends[i - 1] }..end)
            }
            _ => None,
        }
    }
}

// --- esquema -----------------------------------------------------------------------------------

/// Cómo se muestra un valor.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sem {
    Plain,
    Text,
    Date,
    /// Marca de tiempo; los valores por segundo.
    Stamp(i64),
    Decimal(i32),
}

struct Leaf {
    name: String,
    physical: i64,
    optional: bool,
    /// Plana: hija directa de la raíz y sin repetición.
    flat: bool,
    sem: Sem,
}

fn semantics(el: &T) -> Sem {
    if let Some(l) = el.field(10)
        && let T::Struct(f) = l
        && let Some((id, v)) = f.first()
    {
        return match id {
            1 | 4 | 12 => Sem::Text,
            5 => Sem::Decimal(v.get_int(1).unwrap_or(0) as i32),
            6 => Sem::Date,
            8 => match v.field(2).and_then(|u| match u {
                T::Struct(f) => f.first().map(|(k, _)| *k),
                _ => None,
            }) {
                Some(1) => Sem::Stamp(1_000),
                Some(2) => Sem::Stamp(1_000_000),
                Some(3) => Sem::Stamp(1_000_000_000),
                _ => Sem::Plain,
            },
            _ => Sem::Plain,
        };
    }
    match el.get_int(6) {
        Some(0 | 4) => Sem::Text,
        Some(5) => Sem::Decimal(el.get_int(7).unwrap_or(0) as i32),
        Some(6) => Sem::Date,
        Some(9) => Sem::Stamp(1_000),
        Some(10) => Sem::Stamp(1_000_000),
        _ => Sem::Plain,
    }
}

/// Las hojas del esquema en el orden de las columnas de cada grupo de filas.
fn leaves(schema: &[T]) -> Option<Vec<Leaf>> {
    fn walk(
        schema: &[T],
        at: &mut usize,
        depth: usize,
        repeated: bool,
        out: &mut Vec<Leaf>,
    ) -> Option<()> {
        let el = schema.get(*at)?;
        *at += 1;
        let children = el.get_int(5).unwrap_or(0);
        let rep = el.get_int(3).unwrap_or(0);
        if children > 0 {
            for _ in 0..children {
                walk(schema, at, depth + 1, repeated || rep == 2, out)?;
            }
        } else {
            out.push(Leaf {
                name: el.field(4).and_then(T::string)?,
                physical: el.get_int(1)?,
                optional: rep == 1,
                flat: depth == 1 && !repeated && rep != 2,
                sem: semantics(el),
            });
        }
        Some(())
    }
    let root = schema.first()?;
    let n = root.get_int(5).unwrap_or(0);
    let mut at = 1usize;
    let mut out = Vec::new();
    for _ in 0..n {
        walk(schema, &mut at, 1, false, &mut out)?;
    }
    Some(out)
}

// --- lectura de un archivo ---------------------------------------------------------------------

struct Footer {
    schema: Vec<T>,
    row_groups: Vec<T>,
    geo: Option<Json>,
}

fn footer(file: &[u8]) -> Result<Footer> {
    if file.len() < 12 || &file[..4] != MAGIC || &file[file.len() - 4..] != MAGIC {
        return Err(bad("no lleva la firma «PAR1»"));
    }
    let n = u32::from_le_bytes(
        file[file.len() - 8..file.len() - 4]
            .try_into()
            .map_err(|_| bad("pie"))?,
    ) as usize;
    let end = file.len() - 8;
    let start = end
        .checked_sub(n)
        .filter(|s| *s >= 4)
        .ok_or_else(|| bad("pie fuera del archivo"))?;
    parse_footer(&file[start..end])
}

fn parse_footer(bytes: &[u8]) -> Result<Footer> {
    let mut r = Rd { b: bytes, at: 0 };
    let meta = T::Struct(r.record(0).ok_or_else(|| bad("pie ilegible"))?);
    let schema = meta.field(2).map(|s| s.list().to_vec()).unwrap_or_default();
    let row_groups = meta.field(4).map(|s| s.list().to_vec()).unwrap_or_default();
    let geo = meta
        .field(5)
        .map(T::list)
        .unwrap_or_default()
        .iter()
        .find(|kv| kv.field(1).and_then(T::string).as_deref() == Some("geo"))
        .and_then(|kv| kv.field(2).and_then(T::string))
        .and_then(|j| Json::parse(&j).ok());
    Ok(Footer {
        schema,
        row_groups,
        geo,
    })
}

/// El sistema de coordenadas de una columna de geometría según su metadato `geo`. `None` si no
/// consta; GeoParquet da WGS 84 (longitud, latitud) cuando falta la clave `crs`.
fn epsg_of_geo(col: Option<&Json>) -> Option<u16> {
    let Some(col) = col else { return Some(4326) };
    let Some(crs) = col.get("crs") else {
        return Some(4326);
    };
    if *crs == Json::Null
        && let Some(code) = col.get("hipso_epsg").and_then(Json::as_f64)
        && (1.0..=65_535.0).contains(&code)
    {
        return Some(code as u16);
    }
    let id = crs.get("id")?;
    let auth = id.get("authority").and_then(Json::as_str)?;
    let code = id.get("code");
    let num = code
        .and_then(Json::as_f64)
        .map(|c| c as i64)
        .or_else(|| code.and_then(Json::as_str).and_then(|s| s.parse().ok()));
    match (auth.to_ascii_uppercase().as_str(), num) {
        ("EPSG", Some(c)) if (1..=65_535).contains(&c) => Some(c as u16),
        ("OGC", None)
            if code
                .and_then(Json::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("CRS84")) =>
        {
            Some(4326)
        }
        _ => None,
    }
}

struct Chunk {
    vals: Vals,
    /// Una entrada por fila: si tiene valor.
    valid: Vec<bool>,
}

fn read_chunk(file: &[u8], cc: &T, leaf: &Leaf) -> Result<Chunk> {
    let md = cc.field(3).ok_or_else(|| bad("columna sin metadatos"))?;
    let codec = md.get_int(4).unwrap_or(0);
    let rows = usize::try_from(md.get_int(5).unwrap_or(0)).map_err(|_| bad("recuento negativo"))?;
    let mut start = md.get_int(9).unwrap_or(0);
    if let Some(d) = md.get_int(11).filter(|d| *d > 0 && *d < start) {
        start = d;
    }
    let mut at = usize::try_from(start).map_err(|_| bad("página fuera del archivo"))?;
    let mut vals = Vals::new(leaf.physical).ok_or_else(|| {
        unsupported(format!(
            "columna «{}» de un tipo físico no admitido",
            leaf.name
        ))
    })?;
    let mut dict: Option<Vals> = None;
    let mut valid: Vec<bool> = Vec::with_capacity(rows.min(1 << 24));
    let max_def = u32::from(leaf.optional);
    while valid.len() < rows {
        let mut r = Rd {
            b: file
                .get(at..)
                .ok_or_else(|| bad("página fuera del archivo"))?,
            at: 0,
        };
        let h = T::Struct(
            r.record(0)
                .ok_or_else(|| bad("cabecera de página ilegible"))?,
        );
        let body = at + r.at;
        let comp =
            usize::try_from(h.get_int(3).unwrap_or(-1)).map_err(|_| bad("tamaño de página"))?;
        let uncomp =
            usize::try_from(h.get_int(2).unwrap_or(-1)).map_err(|_| bad("tamaño de página"))?;
        let raw = file
            .get(body..body.checked_add(comp).ok_or_else(|| bad("página"))?)
            .ok_or_else(|| bad("página truncada"))?;
        at = body + comp;
        match h.get_int(1) {
            Some(2) => {
                let n = h.field(7).and_then(|d| d.get_int(1)).unwrap_or(0) as usize;
                let buf = decompress(codec, raw, uncomp)?;
                let mut d = Vals::new(leaf.physical).ok_or_else(|| bad("diccionario"))?;
                d.plain(&buf, n)
                    .ok_or_else(|| bad("diccionario truncado"))?;
                dict = Some(d);
            }
            Some(t @ (0 | 3)) => {
                let v2 = t == 3;
                let ph = h
                    .field(if v2 { 8 } else { 5 })
                    .ok_or_else(|| bad("página sin cabecera de datos"))?;
                let n = usize::try_from(ph.get_int(1).unwrap_or(0))
                    .map_err(|_| bad("recuento de página"))?;
                let encoding = ph.get_int(if v2 { 4 } else { 2 }).unwrap_or(0);
                let (levels, values): (Option<Vec<u32>>, Vec<u8>) = if v2 {
                    let (rl, dl) = (
                        ph.get_int(6).unwrap_or(0) as usize,
                        ph.get_int(5).unwrap_or(0) as usize,
                    );
                    if rl != 0 {
                        return Err(unsupported(format!("columna «{}» repetida", leaf.name)));
                    }
                    let lev = raw.get(..dl).ok_or_else(|| bad("niveles truncados"))?;
                    let rest = &raw[dl..];
                    let compressed = !matches!(ph.field(7), Some(T::Bool(false)));
                    let values = if compressed {
                        decompress(codec, rest, uncomp.saturating_sub(dl))?
                    } else {
                        rest.to_vec()
                    };
                    let levels = if max_def > 0 {
                        Some(hybrid(lev, 1, n).ok_or_else(|| bad("niveles ilegibles"))?)
                    } else {
                        None
                    };
                    (levels, values)
                } else {
                    let buf = decompress(codec, raw, uncomp)?;
                    if max_def > 0 {
                        let len = u32::from_le_bytes(
                            buf.get(..4)
                                .ok_or_else(|| bad("niveles"))?
                                .try_into()
                                .map_err(|_| bad("niveles"))?,
                        ) as usize;
                        let lev = buf
                            .get(4..4 + len)
                            .ok_or_else(|| bad("niveles truncados"))?;
                        let levels = hybrid(lev, 1, n).ok_or_else(|| bad("niveles ilegibles"))?;
                        (Some(levels), buf[4 + len..].to_vec())
                    } else {
                        (None, buf)
                    }
                };
                let present = levels
                    .as_ref()
                    .map_or(n, |l| l.iter().filter(|v| **v == max_def).count());
                match &levels {
                    Some(l) => valid.extend(l.iter().map(|v| *v == max_def)),
                    None => valid.extend(std::iter::repeat_n(true, n)),
                }
                let before = vals.len();
                match encoding {
                    0 => vals
                        .plain(&values, present)
                        .ok_or_else(|| bad("valores truncados"))?,
                    2 | 8 => {
                        let d = dict
                            .as_ref()
                            .ok_or_else(|| bad("índices sin diccionario"))?;
                        let bw = u32::from(*values.first().ok_or_else(|| bad("índices"))?);
                        let idx = hybrid(&values[1..], bw, present)
                            .ok_or_else(|| bad("índices ilegibles"))?;
                        vals.gather(d, &idx)
                            .ok_or_else(|| bad("índice fuera del diccionario"))?;
                    }
                    3 if matches!(vals, Vals::Bool(_)) => {
                        let (len, body) = if v2 {
                            (values.len(), &values[..])
                        } else {
                            let l = u32::from_le_bytes(
                                values
                                    .get(..4)
                                    .ok_or_else(|| bad("booleanos"))?
                                    .try_into()
                                    .map_err(|_| bad("booleanos"))?,
                            ) as usize;
                            (l, &values[4..])
                        };
                        let bits = hybrid(
                            body.get(..len.min(body.len())).unwrap_or_default(),
                            1,
                            present,
                        )
                        .ok_or_else(|| bad("booleanos ilegibles"))?;
                        if let Vals::Bool(v) = &mut vals {
                            v.extend(bits.iter().map(|b| *b == 1));
                        }
                    }
                    e => {
                        return Err(unsupported(format!(
                            "la columna «{}» usa la codificación {} (solo se leen la plana, el diccionario y RLE)",
                            leaf.name,
                            match e {
                                5 => "DELTA_BINARY_PACKED",
                                6 => "DELTA_LENGTH_BYTE_ARRAY",
                                7 => "DELTA_BYTE_ARRAY",
                                9 => "BYTE_STREAM_SPLIT",
                                _ => "desconocida",
                            }
                        )));
                    }
                }
                if vals.len() - before != present {
                    return Err(bad("faltan valores en una página"));
                }
            }
            _ => {}
        }
    }
    Ok(Chunk { vals, valid })
}

/// Fecha civil `(año, mes, día)` de un día contado desde 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn show(chunk: &Chunk, leaf: &Leaf, slot: usize) -> Option<String> {
    Some(match (&chunk.vals, leaf.sem) {
        (Vals::Bool(v), _) => if *v.get(slot)? { "Sí" } else { "No" }.to_string(),
        (Vals::I32(v), Sem::Date) => {
            let (y, m, d) = civil(i64::from(*v.get(slot)?));
            format!("{y:04}-{m:02}-{d:02}")
        }
        (Vals::I32(v), Sem::Decimal(s)) => decimal(i64::from(*v.get(slot)?), s),
        (Vals::I32(v), _) => v.get(slot)?.to_string(),
        (Vals::I64(v), Sem::Stamp(per)) => {
            let t = *v.get(slot)?;
            let (days, secs) = (
                t.div_euclid(per * 86_400),
                t.div_euclid(per).rem_euclid(86_400),
            );
            let (y, m, d) = civil(days);
            format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
                secs / 3_600,
                secs / 60 % 60,
                secs % 60
            )
        }
        (Vals::I64(v), Sem::Decimal(s)) => decimal(*v.get(slot)?, s),
        (Vals::I64(v), _) => v.get(slot)?.to_string(),
        (Vals::F32(v), _) => v.get(slot)?.to_string(),
        (Vals::F64(v), _) => v.get(slot)?.to_string(),
        (Vals::Bin { .. }, _) => String::from_utf8(chunk.vals.bytes(slot)?.to_vec()).ok()?,
    })
}

fn decimal(v: i64, scale: i32) -> String {
    if scale <= 0 {
        return v.to_string();
    }
    (v as f64 / 10f64.powi(scale)).to_string()
}

/// El tipo que se declara para una columna, si se sabe.
fn declared(leaf: &Leaf) -> Option<FieldType> {
    match (leaf.physical, leaf.sem) {
        (0, _) => Some(FieldType::Bool),
        (1, Sem::Date) => Some(FieldType::Date),
        (1 | 2, Sem::Decimal(s)) if s > 0 => Some(FieldType::Real),
        (1 | 2, Sem::Plain | Sem::Decimal(_)) => Some(FieldType::Integer),
        (4 | 5, _) => Some(FieldType::Real),
        _ => None,
    }
}

type Row = (
    Option<(GeomKind, Vec<Vec<[f64; 2]>>)>,
    Vec<(String, String)>,
);

pub(crate) fn read_layer(path: &Path) -> Result<Layer> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(Error::Format(format!(
            "{}: Parquet demasiado grande",
            path.display()
        )));
    }
    let file = std::fs::read(path)?;
    let foot = footer(&file).map_err(|e| Error::Format(format!("{}: {e}", path.display())))?;
    let leaves = leaves(&foot.schema).ok_or_else(|| bad("esquema ilegible"))?;
    let geo_cols = foot.geo.as_ref().and_then(|g| g.get("columns"));
    let primary = foot
        .geo
        .as_ref()
        .and_then(|g| g.get("primary_column"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or_else(|| {
            leaves
                .iter()
                .find(|l| {
                    l.physical == 6
                        && l.flat
                        && ["geometry", "geom", "wkb_geometry", "the_geom"]
                            .contains(&l.name.to_lowercase().as_str())
                })
                .map(|l| l.name.clone())
        })
        .ok_or_else(|| {
            Error::Format(format!(
                "{}: Parquet sin columna de geometría (no es GeoParquet)",
                path.display()
            ))
        })?;
    let g = leaves
        .iter()
        .position(|l| l.name == primary && l.physical == 6 && l.flat)
        .ok_or_else(|| Error::Unsupported(format!("{}: la columna de geometría «{primary}» no es WKB; la geometría nativa de GeoParquet 1.1 no se lee", path.display())))?;
    let col_meta = geo_cols.and_then(|c| c.get(&primary));
    if let Some(enc) = col_meta
        .and_then(|m| m.get("encoding"))
        .and_then(Json::as_str)
        && !enc.eq_ignore_ascii_case("WKB")
    {
        return Err(Error::Unsupported(format!(
            "{}: geometría «{enc}» de GeoParquet; solo se lee WKB",
            path.display()
        )));
    }
    let attrs: Vec<usize> = (0..leaves.len())
        .filter(|i| *i != g && leaves[*i].flat)
        .collect();
    let groups: Vec<Result<Vec<Row>>> = foot
        .row_groups
        .par_iter()
        .map(|rg| {
            let chunks = rg.field(1).map(T::list).unwrap_or_default();
            if chunks.len() != leaves.len() {
                return Err(bad(
                    "el grupo de filas no tiene una columna por hoja del esquema",
                ));
            }
            let geom = read_chunk(&file, &chunks[g], &leaves[g])?;
            let cols: Vec<(usize, Chunk)> = attrs
                .par_iter()
                .map(|i| read_chunk(&file, &chunks[*i], &leaves[*i]).map(|c| (*i, c)))
                .collect::<Result<_>>()?;
            // posición de cada fila entre los valores presentes de su columna
            let slots = |c: &Chunk| -> Vec<usize> {
                let mut n = 0;
                c.valid
                    .iter()
                    .map(|v| {
                        let s = n;
                        n += usize::from(*v);
                        s
                    })
                    .collect()
            };
            let gslots = slots(&geom);
            let cslots: Vec<Vec<usize>> = cols.iter().map(|(_, c)| slots(c)).collect();
            let mut out = Vec::with_capacity(geom.valid.len());
            for r in 0..geom.valid.len() {
                let shape = if geom.valid[r] {
                    geom.vals
                        .bytes(gslots[r])
                        .and_then(crate::gpkg::geom::decode_wkb)
                } else {
                    None
                };
                let mut props = Vec::new();
                for ((i, c), s) in cols.iter().zip(&cslots) {
                    if c.valid.get(r).copied().unwrap_or(false)
                        && let Some(t) = show(c, &leaves[*i], s[r])
                        && !t.is_empty()
                    {
                        props.push((leaves[*i].name.clone(), t));
                    }
                }
                out.push((shape, props));
            }
            Ok(out)
        })
        .collect();
    let mut kind: Option<GeomKind> = None;
    let mut feats = Vec::new();
    let mut skipped = 0usize;
    for rows in groups {
        for (shape, props) in rows? {
            match shape {
                Some((k, parts)) if !parts.is_empty() && *kind.get_or_insert(k) == k => {
                    feats.push(Feat { parts, props })
                }
                _ => skipped += 1,
            }
        }
    }
    Ok(Layer {
        kind: kind.unwrap_or(GeomKind::Point),
        feats,
        epsg: epsg_of_geo(col_meta),
        skipped,
        types: attrs
            .iter()
            .filter_map(|i| declared(&leaves[*i]).map(|t| (leaves[*i].name.clone(), t)))
            .chain(
                attrs
                    .iter()
                    .filter(|i| leaves[**i].physical == 6)
                    .map(|i| (leaves[*i].name.clone(), FieldType::Text)),
            )
            .collect(),
        fields: attrs.iter().map(|i| leaves[*i].name.clone()).collect(),
    })
}

pub fn read_vector(path: &Path) -> Result<(VectorData, GeomKind, Option<u16>, usize)> {
    Ok(crate::geojson::vector_of(read_layer(path)?))
}

pub fn read_regions(
    path: &Path,
    opts: &crate::vector::ReadOptions,
) -> Result<Vec<crate::vector::Region>> {
    crate::geojson::regions_of(&read_layer(path)?, opts)
}

/// El sistema de coordenadas que declara el archivo, leyendo solo su pie.
pub fn epsg_hint(path: &Path) -> Option<u16> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 12 {
        return None;
    }
    f.seek(SeekFrom::End(-8)).ok()?;
    let mut tail = [0u8; 8];
    f.read_exact(&mut tail).ok()?;
    if &tail[4..] != MAGIC {
        return None;
    }
    let n = u32::from_le_bytes(tail[..4].try_into().ok()?) as usize;
    if n > MAX_FOOTER || n as u64 + 8 > len {
        return None;
    }
    f.seek(SeekFrom::End(-8 - n as i64)).ok()?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).ok()?;
    let foot = parse_footer(&buf).ok()?;
    let primary = foot
        .geo
        .as_ref()?
        .get("primary_column")
        .and_then(Json::as_str)?
        .to_string();
    epsg_of_geo(
        foot.geo
            .as_ref()?
            .get("columns")
            .and_then(|c| c.get(&primary)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snappy_decodes_literals_and_overlapping_copies() {
        // «abcabcabcabc»: literal de 3 bytes y una copia de 9 desde 3 atrás (solapada)
        let block = [
            12u8,
            0b0000_1000,
            b'a',
            b'b',
            b'c',
            ((9 - 1) << 2) | 2,
            3,
            0,
        ];
        assert_eq!(snappy(&block, 12).unwrap(), b"abcabcabcabc");
        assert!(snappy(&block, 11).is_none());
        // una copia que apunta antes del principio
        assert!(snappy(&[4, 0b0000_0100, b'x', b'y', ((2 - 1) << 2) | 2, 9, 0], 4).is_none());
        // un bloque truncado
        assert!(snappy(&block[..5], 12).is_none());
    }

    #[test]
    fn the_rle_bit_packed_hybrid_reads_both_run_kinds() {
        // una racha RLE de cinco unos y un grupo empaquetado de 8 valores de 3 bits (0..8)
        let packed = [0b1000_1000u8, 0b1100_0110, 0b1111_1010];
        let mut buf = vec![5 << 1, 1];
        buf.push((1 << 1) | 1);
        buf.extend(packed);
        let v = hybrid(&buf, 3, 13).unwrap();
        assert_eq!(&v[..5], &[1, 1, 1, 1, 1]);
        assert_eq!(&v[5..], &[0, 1, 2, 3, 4, 5, 6, 7]);
        assert!(hybrid(&[1 << 1 | 1], 3, 8).is_none());
        assert_eq!(hybrid(&[0, 0], 0, 0).unwrap(), Vec::<u32>::new());
    }

    #[test]
    fn thrift_compact_structures_lists_and_strings_parse() {
        // struct { 1: i32 = 5, 2: list<i32> [1, -1], 3: binary "ab", 5: bool true }
        let b = [
            0x15, 0x0A, 0x19, 0x25, 0x02, 0x01, 0x18, 0x02, b'a', b'b', 0x21, 0x00,
        ];
        let mut r = Rd { b: &b, at: 0 };
        // el cuarto campo (id 5 tras el 3) con delta 2 y tipo «cierto» = 0x21
        let t = T::Struct(r.record(0).unwrap());
        assert_eq!(t.get_int(1), Some(5));
        assert_eq!(
            t.field(2)
                .unwrap()
                .list()
                .iter()
                .filter_map(T::int)
                .collect::<Vec<_>>(),
            vec![1, -1]
        );
        assert_eq!(t.field(3).and_then(T::string).as_deref(), Some("ab"));
        assert!(matches!(t.field(5), Some(T::Bool(true))));
        // se corta en cualquier punto sin entrar en pánico
        for cut in 0..b.len() - 1 {
            let _ = Rd {
                b: &b[..cut],
                at: 0,
            }
            .record(0);
        }
    }

    #[test]
    fn civil_dates_match_known_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_783), (2024, 3, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    #[test]
    fn crs_comes_from_the_geo_metadata() {
        let j = |s: &str| Json::parse(s).unwrap();
        assert_eq!(
            epsg_of_geo(Some(&j(
                r#"{"crs":{"id":{"authority":"EPSG","code":25830}}}"#
            ))),
            Some(25830)
        );
        assert_eq!(epsg_of_geo(Some(&j(r#"{"encoding":"WKB"}"#))), Some(4326));
        assert_eq!(epsg_of_geo(Some(&j(r#"{"crs":null}"#))), None);
        assert_eq!(
            epsg_of_geo(Some(&j(
                r#"{"crs":{"id":{"authority":"OGC","code":"CRS84"}}}"#
            ))),
            Some(4326)
        );
    }
}

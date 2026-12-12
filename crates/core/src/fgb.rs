//! Capas FlatGeobuf (`.fgb`): leídas para mostrar y como regiones, y escritas con su índice espacial.
//!
//! Formato (flatgeobuf.org, especificación 3): ocho bytes de firma, el tamaño y el búfer
//! FlatBuffers de la cabecera (nombre, extensión, tipo de geometría, columnas, número de elementos,
//! tamaño de nodo del índice y sistema de coordenadas), el índice (un árbol R empaquetado de
//! Hilbert, de nodos de 40 bytes: caja y desplazamiento) y los elementos, cada uno un búfer
//! FlatBuffers con su tamaño por delante.
//!
//! El índice no hace falta para leer: se salta. Las alturas y las medidas se ignoran; las
//! geometrías curvas y los poliedros no se leen. Se escribe sin comprimir, con un nodo de índice de
//! 16, como el resto de lectores esperan.

use std::path::Path;

use crate::fieldtype::FieldType;
use crate::flatbuf::{Builder, Table};
use crate::geojson::{Feat, Layer, orient_rings, polygons_of};
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

const MAGIC: [u8; 8] = [0x66, 0x67, 0x62, 0x03, 0x66, 0x67, 0x62, 0x00];
const NODE_SIZE: u16 = 16;
const NODE_BYTES: u64 = 40;
/// El mayor FlatGeobuf que se lee entero en memoria.
const MAX_BYTES: u64 = 4 << 30;

mod gt {
    pub const UNKNOWN: u8 = 0;
    pub const POINT: u8 = 1;
    pub const LINESTRING: u8 = 2;
    pub const POLYGON: u8 = 3;
    pub const MULTIPOINT: u8 = 4;
    pub const MULTILINESTRING: u8 = 5;
    pub const MULTIPOLYGON: u8 = 6;
    pub const COLLECTION: u8 = 7;
}

mod ct {
    pub const BYTE: u8 = 0;
    pub const UBYTE: u8 = 1;
    pub const BOOL: u8 = 2;
    pub const SHORT: u8 = 3;
    pub const USHORT: u8 = 4;
    pub const INT: u8 = 5;
    pub const UINT: u8 = 6;
    pub const LONG: u8 = 7;
    pub const ULONG: u8 = 8;
    pub const FLOAT: u8 = 9;
    pub const DOUBLE: u8 = 10;
    pub const STRING: u8 = 11;
    pub const JSON: u8 = 12;
    pub const DATETIME: u8 = 13;
    pub const BINARY: u8 = 14;
}

struct Column {
    name: String,
    ty: u8,
}

fn bad(path: &Path, what: &str) -> Error {
    Error::Format(format!("{}: FlatGeobuf no válido ({what})", path.display()))
}

/// Bytes que ocupa el índice para `n` elementos y nodos de `node_size`.
fn index_bytes(n: u64, node_size: u16) -> Option<u64> {
    let node_size = u64::from(node_size.max(2));
    let mut level = n;
    let mut nodes = n;
    while level > 1 {
        level = level.div_ceil(node_size);
        nodes = nodes.checked_add(level)?;
    }
    nodes.checked_mul(NODE_BYTES)
}

fn kind_of_type(t: u8) -> Option<GeomKind> {
    match t {
        gt::POINT | gt::MULTIPOINT => Some(GeomKind::Point),
        gt::LINESTRING | gt::MULTILINESTRING => Some(GeomKind::Line),
        gt::POLYGON | gt::MULTIPOLYGON => Some(GeomKind::Polygon),
        _ => None,
    }
}

/// Los vértices planos `x, y` de una geometría, partidos por sus `ends` (índices de vértice).
fn runs(g: &Table) -> Option<Vec<Vec<[f64; 2]>>> {
    let xy = match g.vector(1) {
        Some(v) => v.f64s()?,
        None => return Some(Vec::new()),
    };
    let n = xy.len() / 2;
    let pts: Vec<[f64; 2]> = (0..n).map(|i| [xy[2 * i], xy[2 * i + 1]]).collect();
    let ends = match g.vector(0) {
        Some(v) => v.u32s()?,
        None => Vec::new(),
    };
    if ends.is_empty() {
        return Some(vec![pts]);
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut from = 0usize;
    for e in ends {
        let e = e as usize;
        if e < from || e > n {
            return None;
        }
        out.push(pts[from..e].to_vec());
        from = e;
    }
    Some(out)
}

/// Las partes de una geometría en el modelo de HIPSO, o `None` si no es de la clase pedida.
fn parts_of(g: &Table, ty: u8, kind: GeomKind, out: &mut Vec<Vec<[f64; 2]>>) -> Option<bool> {
    match (ty, kind) {
        (gt::POINT | gt::MULTIPOINT, GeomKind::Point) => {
            for r in runs(g)? {
                out.extend(r.into_iter().map(|p| vec![p]));
            }
            Some(true)
        }
        (gt::LINESTRING | gt::MULTILINESTRING, GeomKind::Line) => {
            out.extend(runs(g)?.into_iter().filter(|l| l.len() >= 2));
            Some(true)
        }
        (gt::POLYGON, GeomKind::Polygon) => {
            out.extend(orient_rings(
                runs(g)?.into_iter().filter(|r| r.len() >= 3).collect(),
            ));
            Some(true)
        }
        (gt::MULTIPOLYGON, GeomKind::Polygon) => {
            let parts = g.vector(7)?;
            for i in 0..parts.len() {
                let p = parts.table_at(i)?;
                out.extend(orient_rings(
                    runs(&p)?.into_iter().filter(|r| r.len() >= 3).collect(),
                ));
            }
            Some(true)
        }
        (gt::COLLECTION, _) => {
            // una colección aporta lo que tenga de la clase de la capa
            let parts = g.vector(7)?;
            let mut any = false;
            for i in 0..parts.len() {
                let p = parts.table_at(i)?;
                any |= parts_of(&p, p.u8(6, gt::UNKNOWN), kind, out).unwrap_or(false);
            }
            Some(any)
        }
        _ => Some(false),
    }
}

fn column_type(ty: u8) -> Option<FieldType> {
    match ty {
        ct::BYTE
        | ct::UBYTE
        | ct::SHORT
        | ct::USHORT
        | ct::INT
        | ct::UINT
        | ct::LONG
        | ct::ULONG => Some(FieldType::Integer),
        ct::FLOAT | ct::DOUBLE => Some(FieldType::Real),
        ct::BOOL => Some(FieldType::Bool),
        _ => None,
    }
}

fn read_columns(t: &Table) -> Vec<Column> {
    let Some(v) = t.vector(7).or_else(|| t.vector(2)) else {
        return Vec::new();
    };
    (0..v.len())
        .filter_map(|i| {
            let c = v.table_at(i)?;
            Some(Column {
                name: c.string(0)?.to_string(),
                ty: c.u8(1, ct::STRING),
            })
        })
        .collect()
}

/// Decodifica los valores de un elemento: pares (columna, valor) como texto.
fn properties(bytes: &[u8], cols: &[Column]) -> Option<Vec<(usize, String)>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    let take = |at: &mut usize, n: usize| -> Option<&[u8]> {
        let s = bytes.get(*at..at.checked_add(n)?)?;
        *at += n;
        Some(s)
    };
    while at < bytes.len() {
        let idx = u16::from_le_bytes(take(&mut at, 2)?.try_into().ok()?) as usize;
        let col = cols.get(idx)?;
        let text = match col.ty {
            ct::BYTE => i8::from_le_bytes(take(&mut at, 1)?.try_into().ok()?).to_string(),
            ct::UBYTE => take(&mut at, 1)?[0].to_string(),
            ct::BOOL => if take(&mut at, 1)?[0] != 0 {
                "Sí"
            } else {
                "No"
            }
            .to_string(),
            ct::SHORT => i16::from_le_bytes(take(&mut at, 2)?.try_into().ok()?).to_string(),
            ct::USHORT => u16::from_le_bytes(take(&mut at, 2)?.try_into().ok()?).to_string(),
            ct::INT => i32::from_le_bytes(take(&mut at, 4)?.try_into().ok()?).to_string(),
            ct::UINT => u32::from_le_bytes(take(&mut at, 4)?.try_into().ok()?).to_string(),
            ct::LONG => i64::from_le_bytes(take(&mut at, 8)?.try_into().ok()?).to_string(),
            ct::ULONG => u64::from_le_bytes(take(&mut at, 8)?.try_into().ok()?).to_string(),
            ct::FLOAT => f32::from_le_bytes(take(&mut at, 4)?.try_into().ok()?).to_string(),
            ct::DOUBLE => f64::from_le_bytes(take(&mut at, 8)?.try_into().ok()?).to_string(),
            ct::STRING | ct::JSON | ct::DATETIME | ct::BINARY => {
                let n = u32::from_le_bytes(take(&mut at, 4)?.try_into().ok()?) as usize;
                let raw = take(&mut at, n)?;
                if col.ty == ct::BINARY {
                    String::new()
                } else {
                    String::from_utf8_lossy(raw).into_owned()
                }
            }
            _ => return None,
        };
        if !text.is_empty() {
            out.push((idx, text));
        }
    }
    Some(out)
}

pub(crate) fn read_layer(path: &Path) -> Result<Layer> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(Error::Format(format!(
            "{}: FlatGeobuf demasiado grande",
            path.display()
        )));
    }
    let b = std::fs::read(path)?;
    if b.len() < 12 || b[..3] != MAGIC[..3] {
        return Err(bad(path, "no lleva la firma «fgb»"));
    }
    if b[3] != 3 {
        return Err(Error::Unsupported(format!(
            "{}: FlatGeobuf de la versión {}, y aquí se leen los de la 3",
            path.display(),
            b[3]
        )));
    }
    let hsize = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
    let header = b
        .get(12..12 + hsize)
        .ok_or_else(|| bad(path, "cabecera truncada"))?;
    let h = Table::root(header).ok_or_else(|| bad(path, "cabecera ilegible"))?;
    let header_type = h.u8(2, gt::UNKNOWN);
    let columns = read_columns(&h);
    let count = h.u64(8, 0);
    let node_size = h.u16(9, NODE_SIZE);
    let epsg = h.table(10).and_then(|c| {
        let org = c.string(0).unwrap_or("EPSG");
        let code = c.i32(1, 0);
        if org.eq_ignore_ascii_case("EPSG") && (1..=65_535).contains(&code) {
            Some(code as u16)
        } else {
            c.string(4).and_then(crate::vector::epsg_from_prj)
        }
    });
    let mut pos = 12 + hsize;
    if node_size > 0 && count > 0 {
        let skip = index_bytes(count, node_size).ok_or_else(|| bad(path, "índice absurdo"))?;
        pos = usize::try_from(skip)
            .ok()
            .and_then(|s| pos.checked_add(s))
            .filter(|p| *p <= b.len())
            .ok_or_else(|| bad(path, "índice truncado"))?;
    }
    if !matches!(header_type, gt::UNKNOWN | gt::COLLECTION) && kind_of_type(header_type).is_none() {
        return Err(Error::Unsupported(format!(
            "{}: FlatGeobuf con geometrías curvas o poliédricas, que no se leen",
            path.display()
        )));
    }
    let mut kind = kind_of_type(header_type);
    let mut feats: Vec<Feat> = Vec::new();
    let mut skipped = 0usize;
    let mut seen = 0u64;
    while pos + 4 <= b.len() && (count == 0 || seen < count) {
        let size = u32::from_le_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]]) as usize;
        let Some(buf) = b.get(pos + 4..pos + 4 + size) else {
            return Err(bad(path, "elemento truncado"));
        };
        pos += 4 + size;
        seen += 1;
        let Some(f) = Table::root(buf) else {
            skipped += 1;
            continue;
        };
        let geometry = f.table(0);
        let ty = match (header_type, &geometry) {
            (gt::UNKNOWN | gt::COLLECTION, Some(g)) => g.u8(6, gt::UNKNOWN),
            (t, _) => t,
        };
        if kind.is_none() {
            kind = kind_of_type(ty).or_else(|| {
                // una colección decide su clase por su primera parte
                geometry
                    .as_ref()
                    .and_then(|g| g.vector(7))
                    .and_then(|v| v.table_at(0))
                    .and_then(|p| kind_of_type(p.u8(6, gt::UNKNOWN)))
            });
        }
        let Some(k) = kind else {
            skipped += 1;
            continue;
        };
        let mut parts = Vec::new();
        let ok = geometry
            .as_ref()
            .and_then(|g| parts_of(g, ty, k, &mut parts))
            .unwrap_or(false);
        if !ok || parts.is_empty() {
            skipped += 1;
            continue;
        }
        // las columnas propias del elemento mandan sobre las de la cabecera
        let own = read_columns(&f);
        let cols = if own.is_empty() { &columns } else { &own };
        let props = f
            .vector(1)
            .and_then(|v| v.bytes())
            .map(|raw| properties(raw, cols).ok_or_else(|| bad(path, "valores ilegibles")))
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .map(|(i, t)| (cols[i].name.clone(), t))
            .collect();
        feats.push(Feat { parts, props });
    }
    let types = columns
        .iter()
        .filter_map(|c| column_type(c.ty).map(|t| (c.name.clone(), t)))
        .collect();
    Ok(Layer {
        kind: kind.unwrap_or(GeomKind::Point),
        feats,
        epsg,
        skipped,
        types,
        fields: columns.iter().map(|c| c.name.clone()).collect(),
    })
}

/// Una capa FlatGeobuf para mostrar, con el número de elementos dejados fuera.
pub fn read_vector(path: &Path) -> Result<(VectorData, GeomKind, Option<u16>, usize)> {
    Ok(crate::geojson::vector_of(read_layer(path)?))
}

pub fn read_regions(
    path: &Path,
    opts: &crate::vector::ReadOptions,
) -> Result<Vec<crate::vector::Region>> {
    crate::geojson::regions_of(&read_layer(path)?, opts)
}

/// El sistema de coordenadas que declara la cabecera, sin leer los elementos.
pub fn epsg_hint(path: &Path) -> Option<u16> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ok()?;
    if head[..3] != MAGIC[..3] {
        return None;
    }
    let hsize = u32::from_le_bytes([head[8], head[9], head[10], head[11]]) as usize;
    if hsize > 16 << 20 {
        return None;
    }
    let mut buf = vec![0u8; hsize];
    f.read_exact(&mut buf).ok()?;
    let c = Table::root(&buf)?.table(10)?;
    let code = c.i32(1, 0);
    if c.string(0).unwrap_or("EPSG").eq_ignore_ascii_case("EPSG") && (1..=65_535).contains(&code) {
        Some(code as u16)
    } else {
        c.string(4).and_then(crate::vector::epsg_from_prj)
    }
}

// --- escritura ---------------------------------------------------------------------------------

/// El orden de Hilbert de un punto de una malla de 65 536 x 65 536.
fn hilbert(mut x: u32, mut y: u32) -> u64 {
    const N: u32 = 1 << 16;
    let mut d = 0u64;
    let mut s = N / 2;
    while s > 0 {
        let rx = u32::from(x & s > 0);
        let ry = u32::from(y & s > 0);
        d += u64::from(s) * u64::from(s) * u64::from((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = N - 1 - x;
                y = N - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

fn envelope(parts: &[Vec<[f64; 2]>]) -> Option<[f64; 4]> {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in parts.iter().flatten() {
        if !(p[0].is_finite() && p[1].is_finite()) {
            return None;
        }
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    b[0].is_finite().then_some(b)
}

fn column_for(t: FieldType) -> u8 {
    match t {
        FieldType::Integer => ct::LONG,
        FieldType::Real => ct::DOUBLE,
        FieldType::Bool => ct::BOOL,
        FieldType::Date => ct::DATETIME,
        FieldType::Text | FieldType::Link => ct::STRING,
    }
}

/// Los bytes de los valores de la fila `i`: una columna vacía no se escribe.
fn row_properties(d: &VectorData, i: usize, types: &[FieldType]) -> Vec<u8> {
    let mut out = Vec::new();
    for (c, t) in types.iter().enumerate() {
        let text = d
            .text
            .get(i)
            .and_then(|r| r.get(c))
            .map_or("", String::as_str);
        let num = d
            .num
            .get(i)
            .and_then(|r| r.get(c))
            .copied()
            .unwrap_or(f64::NAN);
        if text.trim().is_empty() {
            continue;
        }
        let idx = (c as u16).to_le_bytes();
        match t {
            FieldType::Integer if num.is_finite() => {
                out.extend(idx);
                out.extend((num as i64).to_le_bytes());
            }
            FieldType::Real if num.is_finite() => {
                out.extend(idx);
                out.extend(num.to_le_bytes());
            }
            FieldType::Bool if num.is_finite() => {
                out.extend(idx);
                out.push(u8::from(num != 0.0));
            }
            FieldType::Integer | FieldType::Real | FieldType::Bool => {}
            _ => {
                out.extend(idx);
                out.extend((text.len() as u32).to_le_bytes());
                out.extend(text.as_bytes());
            }
        }
    }
    out
}

/// El búfer (con su tamaño delante) de un elemento.
fn feature_bytes(parts: &[Vec<[f64; 2]>], kind: GeomKind, multi: bool, props: &[u8]) -> Vec<u8> {
    let mut b = Builder::new();
    let flat = |rings: &[&Vec<[f64; 2]>]| -> (Vec<f64>, Vec<u32>) {
        let mut xy = Vec::new();
        let mut ends = Vec::new();
        let mut n = 0u32;
        for r in rings {
            for p in r.iter() {
                xy.extend_from_slice(p);
            }
            n += r.len() as u32;
            ends.push(n);
        }
        (xy, ends)
    };
    let geometry = match kind {
        GeomKind::Point => {
            let pts: Vec<[f64; 2]> = parts.iter().flatten().copied().collect();
            let xy: Vec<f64> = pts.iter().flatten().copied().collect();
            let v = b.vec_f64(&xy);
            b.start_table();
            b.add_offset(1, v);
            b.add_u8(
                6,
                if multi { gt::MULTIPOINT } else { gt::POINT },
                gt::UNKNOWN,
            );
            b.end_table()
        }
        GeomKind::Line => {
            let lines: Vec<&Vec<[f64; 2]>> = parts.iter().filter(|l| l.len() >= 2).collect();
            let (xy, ends) = flat(&lines);
            let ev = (multi && lines.len() > 1).then(|| b.vec_u32(&ends));
            let v = b.vec_f64(&xy);
            b.start_table();
            if let Some(e) = ev {
                b.add_offset(0, e);
            }
            b.add_offset(1, v);
            b.add_u8(
                6,
                if multi {
                    gt::MULTILINESTRING
                } else {
                    gt::LINESTRING
                },
                gt::UNKNOWN,
            );
            b.end_table()
        }
        GeomKind::Polygon => {
            let polygons = polygons_of(parts);
            let one = |b: &mut Builder, rings: &Vec<Vec<[f64; 2]>>, with_type: bool| -> usize {
                let refs: Vec<&Vec<[f64; 2]>> = rings.iter().collect();
                let (xy, ends) = flat(&refs);
                let ev = (rings.len() > 1).then(|| b.vec_u32(&ends));
                let v = b.vec_f64(&xy);
                b.start_table();
                if let Some(e) = ev {
                    b.add_offset(0, e);
                }
                b.add_offset(1, v);
                if with_type {
                    b.add_u8(6, gt::POLYGON, gt::UNKNOWN);
                }
                b.end_table()
            };
            if multi {
                let kids: Vec<usize> = polygons.iter().map(|p| one(&mut b, p, true)).collect();
                let pv = b.vec_offsets(&kids);
                b.start_table();
                b.add_offset(7, pv);
                b.add_u8(6, gt::MULTIPOLYGON, gt::UNKNOWN);
                b.end_table()
            } else {
                one(&mut b, &polygons[0], true)
            }
        }
    };
    let pv = (!props.is_empty()).then(|| b.vec_u8(props));
    b.start_table();
    b.add_offset(0, geometry);
    if let Some(p) = pv {
        b.add_offset(1, p);
    }
    let t = b.end_table();
    b.finish_prefixed(t)
}

/// El árbol R empaquetado de Hilbert: de la raíz a las hojas, nodos de `caja + desplazamiento`.
fn packed_index(boxes: &[[f64; 4]], offsets: &[u64], node_size: usize) -> Vec<u8> {
    let n = boxes.len();
    let mut levels: Vec<Vec<([f64; 4], u64)>> =
        vec![boxes.iter().copied().zip(offsets.iter().copied()).collect()];
    while levels.last().is_some_and(|l| l.len() > 1) {
        levels.push(Vec::new());
        let sizes: Vec<usize> = {
            let mut s = Vec::new();
            let mut c = n;
            while c > 1 {
                c = c.div_ceil(node_size);
                s.push(c);
            }
            s
        };
        // dónde empieza cada nivel en el árbol serializado (la raíz va primero)
        let total: usize = n + sizes.iter().sum::<usize>();
        let mut start = vec![0usize; sizes.len() + 1];
        start[0] = total - n;
        let mut above = 0usize;
        for k in (1..=sizes.len()).rev() {
            start[k] = above;
            above += sizes[k - 1];
        }
        let li = levels.len() - 1;
        let child_start = start[li - 1];
        let children = levels[li - 1].clone();
        let parents: Vec<([f64; 4], u64)> = children
            .chunks(node_size)
            .enumerate()
            .map(|(i, ch)| {
                let mut bx = ch[0].0;
                for c in ch {
                    bx = [
                        bx[0].min(c.0[0]),
                        bx[1].min(c.0[1]),
                        bx[2].max(c.0[2]),
                        bx[3].max(c.0[3]),
                    ];
                }
                (bx, (child_start + i * node_size) as u64)
            })
            .collect();
        levels[li] = parents;
    }
    let mut out =
        Vec::with_capacity(levels.iter().map(Vec::len).sum::<usize>() * NODE_BYTES as usize);
    for level in levels.iter().rev() {
        for (bx, off) in level {
            for v in bx {
                out.extend(v.to_le_bytes());
            }
            out.extend(off.to_le_bytes());
        }
    }
    out
}

/// Escribe una capa como FlatGeobuf. `epsg` es el sistema de sus vértices.
pub fn write_vector(path: &Path, d: &VectorData, kind: GeomKind, epsg: Option<u16>) -> Result<()> {
    let types: Vec<FieldType> = (0..d.fields.len()).map(|c| d.field_type(c)).collect();
    // un elemento con geometría vacía o no finita no se escribe
    let rows: Vec<(usize, [f64; 4])> = d
        .features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| envelope(&f.parts).map(|e| (i, e)))
        .collect();
    let multi = match kind {
        GeomKind::Point => d
            .features
            .iter()
            .any(|f| f.parts.iter().map(Vec::len).sum::<usize>() > 1),
        GeomKind::Line => d
            .features
            .iter()
            .any(|f| f.parts.iter().filter(|l| l.len() >= 2).count() > 1),
        GeomKind::Polygon => d.features.iter().any(|f| polygons_of(&f.parts).len() > 1),
    };
    let rows: Vec<(usize, [f64; 4])> = rows
        .into_iter()
        .filter(|(i, _)| match kind {
            GeomKind::Polygon => !polygons_of(&d.features[*i].parts).is_empty(),
            GeomKind::Line => d.features[*i].parts.iter().any(|l| l.len() >= 2),
            GeomKind::Point => true,
        })
        .collect();
    let mut all = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (_, e) in &rows {
        all = [
            all[0].min(e[0]),
            all[1].min(e[1]),
            all[2].max(e[2]),
            all[3].max(e[3]),
        ];
    }
    // en el orden de Hilbert del centro de cada caja, para que el índice sirva
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if rows.len() > 1 {
        let (w, h) = (
            (all[2] - all[0]).max(f64::MIN_POSITIVE),
            (all[3] - all[1]).max(f64::MIN_POSITIVE),
        );
        let key = |e: &[f64; 4]| {
            let x = (65_535.0 * ((e[0] + e[2]) / 2.0 - all[0]) / w).clamp(0.0, 65_535.0) as u32;
            let y = (65_535.0 * ((e[1] + e[3]) / 2.0 - all[1]) / h).clamp(0.0, 65_535.0) as u32;
            hilbert(x, y)
        };
        let keys: Vec<u64> = rows.iter().map(|(_, e)| key(e)).collect();
        order.sort_by_key(|i| keys[*i]);
    }
    let mut body: Vec<u8> = Vec::new();
    let mut offsets: Vec<u64> = Vec::with_capacity(rows.len());
    let mut boxes: Vec<[f64; 4]> = Vec::with_capacity(rows.len());
    for k in order {
        let (i, e) = rows[k];
        offsets.push(body.len() as u64);
        boxes.push(e);
        let props = row_properties(d, i, &types);
        body.extend(feature_bytes(&d.features[i].parts, kind, multi, &props));
    }
    let n = rows.len();

    let mut b = Builder::new();
    let cols: Vec<usize> = d
        .fields
        .iter()
        .zip(&types)
        .map(|(name, t)| {
            let s = b.string(name);
            b.start_table();
            b.add_offset(0, s);
            b.add_u8(1, column_for(*t), 0);
            b.end_table()
        })
        .collect();
    let name = b.string(&crate::paths::stem(path));
    let env = (n > 0).then(|| b.vec_f64(&all));
    let colv = (!cols.is_empty()).then(|| b.vec_offsets(&cols));
    let crs = epsg.map(|e| {
        let org = b.string("EPSG");
        b.start_table();
        b.add_offset(0, org);
        b.add_i32(1, i32::from(e), 0);
        b.end_table()
    });
    b.start_table();
    b.add_offset(0, name);
    if let Some(e) = env {
        b.add_offset(1, e);
    }
    let gtype = match (kind, multi) {
        (GeomKind::Point, false) => gt::POINT,
        (GeomKind::Point, true) => gt::MULTIPOINT,
        (GeomKind::Line, false) => gt::LINESTRING,
        (GeomKind::Line, true) => gt::MULTILINESTRING,
        (GeomKind::Polygon, false) => gt::POLYGON,
        (GeomKind::Polygon, true) => gt::MULTIPOLYGON,
    };
    b.add_u8(2, gtype, gt::UNKNOWN);
    if let Some(c) = colv {
        b.add_offset(7, c);
    }
    b.add_u64(8, n as u64, 0);
    b.add_u16(9, if n > 1 { NODE_SIZE } else { 0 }, NODE_SIZE);
    if let Some(c) = crs {
        b.add_offset(10, c);
    }
    let t = b.end_table();
    let header = b.finish_prefixed(t);

    let index = if n > 1 {
        packed_index(&boxes, &offsets, usize::from(NODE_SIZE))
    } else {
        Vec::new()
    };
    crate::paths::ensure_parent(path)?;
    crate::paths::replace_atomic(path, |tmp| {
        use std::io::Write;
        let mut w = std::io::BufWriter::new(std::fs::File::create(tmp)?);
        w.write_all(&MAGIC)?;
        w.write_all(&header)?;
        w.write_all(&index)?;
        w.write_all(&body)?;
        w.flush()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Feature;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("hipso_fgb_{}_{name}", std::process::id()))
    }

    fn points(n: usize) -> VectorData {
        let mut d = VectorData {
            points: true,
            fields: vec![
                "id".into(),
                "altura".into(),
                "especie".into(),
                "vivo".into(),
            ],
            ..VectorData::default()
        };
        for i in 0..n {
            let (x, y) = (
                440_000.0 + (i * 37 % 1000) as f64,
                4_470_000.0 + (i * 91 % 1000) as f64,
            );
            d.features.push(Feature {
                parts: vec![vec![[x, y]]],
            });
            let sp = ["Pinus pinaster", "Quercus ilex ñ", ""][i % 3];
            d.text.push(vec![
                i.to_string(),
                format!("{}.5", i),
                sp.into(),
                if i % 2 == 0 { "Sí" } else { "No" }.into(),
            ]);
            d.num.push(vec![
                i as f64,
                i as f64 + 0.5,
                f64::NAN,
                if i % 2 == 0 { 1.0 } else { 0.0 },
            ]);
        }
        d.types = vec![
            FieldType::Integer,
            FieldType::Real,
            FieldType::Text,
            FieldType::Bool,
        ];
        d.bounds = [440_000.0, 4_470_000.0, 441_000.0, 4_471_000.0];
        d
    }

    #[test]
    fn points_with_attributes_round_trip_with_an_index() {
        let d = points(40);
        let p = temp("p.fgb");
        write_vector(&p, &d, GeomKind::Point, Some(25830)).unwrap();
        let (back, kind, epsg, skipped) = read_vector(&p).unwrap();
        assert_eq!(
            (kind, epsg, skipped, back.features.len()),
            (GeomKind::Point, Some(25830), 0, 40)
        );
        assert_eq!(back.fields, d.fields);
        assert_eq!(back.types, d.types);
        // los elementos salen en orden de Hilbert: se comparan por id
        let id = |r: usize| back.text[r][0].parse::<usize>().unwrap();
        for r in 0..back.features.len() {
            let i = id(r);
            assert_eq!(back.features[r].parts, d.features[i].parts);
            assert_eq!(back.text[r][1], d.text[i][1]);
            assert_eq!(back.text[r][2], d.text[i][2]);
            assert_eq!(back.text[r][3], d.text[i][3]);
        }
        let raw = std::fs::read(&p).unwrap();
        assert_eq!(&raw[..8], &MAGIC);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn lines_and_polygons_with_holes_and_several_parts_round_trip() {
        let mut l = VectorData::default();
        l.features.push(Feature {
            parts: vec![vec![[0.0, 0.0], [1.0, 1.0]]],
        });
        l.features.push(Feature {
            parts: vec![
                vec![[5.0, 5.0], [6.0, 6.0], [7.0, 5.0]],
                vec![[8.0, 8.0], [9.0, 9.0]],
            ],
        });
        l.text = vec![vec![], vec![]];
        l.num = vec![vec![], vec![]];
        let p = temp("l.fgb");
        write_vector(&p, &l, GeomKind::Line, None).unwrap();
        let (back, kind, epsg, _) = read_vector(&p).unwrap();
        assert_eq!((kind, epsg, back.features.len()), (GeomKind::Line, None, 2));
        let mut sizes: Vec<usize> = back.features.iter().map(|f| f.parts.len()).collect();
        sizes.sort();
        assert_eq!(sizes, vec![1, 2]);

        // un cuadrado con un hueco y, aparte, otro polígono en el mismo elemento
        let outer = vec![
            [0.0, 0.0],
            [0.0, 10.0],
            [10.0, 10.0],
            [10.0, 0.0],
            [0.0, 0.0],
        ];
        let hole = vec![[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0], [2.0, 2.0]];
        let second = vec![
            [20.0, 0.0],
            [20.0, 5.0],
            [25.0, 5.0],
            [25.0, 0.0],
            [20.0, 0.0],
        ];
        let mut g = VectorData {
            polygons: true,
            ..VectorData::default()
        };
        g.features.push(Feature {
            parts: vec![outer.clone(), hole.clone(), second.clone()],
        });
        g.features.push(Feature {
            parts: vec![second.clone()],
        });
        g.text = vec![vec![], vec![]];
        g.num = vec![vec![], vec![]];
        let q = temp("g.fgb");
        write_vector(&q, &g, GeomKind::Polygon, Some(4326)).unwrap();
        let (gb, kind, _, skipped) = read_vector(&q).unwrap();
        assert_eq!(
            (kind, skipped, gb.features.len()),
            (GeomKind::Polygon, 0, 2)
        );
        let big = gb.features.iter().find(|f| f.parts.len() == 3).unwrap();
        // el hueco sigue siendo un hueco: gira al revés que su exterior
        let area = |r: &Vec<[f64; 2]>| crate::geojson::signed_area(r);
        assert!(area(&big.parts[0]) * area(&big.parts[1]) < 0.0);
        assert!(area(&big.parts[0]) * area(&big.parts[2]) > 0.0);
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&q).ok();
    }

    #[test]
    fn the_spatial_index_describes_the_features() {
        let d = points(100);
        let p = temp("i.fgb");
        write_vector(&p, &d, GeomKind::Point, Some(25830)).unwrap();
        let raw = std::fs::read(&p).unwrap();
        let hsize = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
        let h = Table::root(&raw[12..12 + hsize]).unwrap();
        assert_eq!(h.u64(8, 0), 100);
        assert_eq!(h.u16(9, 16), 16);
        let idx = 12 + hsize;
        let size = index_bytes(100, 16).unwrap() as usize;
        // la raíz abarca todo
        let f =
            |k: usize| f64::from_le_bytes(raw[idx + 8 * k..idx + 8 * k + 8].try_into().unwrap());
        let (minx, miny, maxx, maxy) = (f(0), f(1), f(2), f(3));
        assert_eq!((minx, miny), (440_000.0, 4_470_000.0));
        assert!(maxx <= 441_000.0 && maxy <= 4_471_000.0);
        // cada hoja apunta al principio de un elemento
        let body = &raw[idx + size..];
        let leaves = 100;
        let nodes = size / 40;
        for k in 0..leaves {
            let at = idx + (nodes - leaves + k) * 40 + 32;
            let off = u64::from_le_bytes(raw[at..at + 8].try_into().unwrap()) as usize;
            let sz = u32::from_le_bytes(body[off..off + 4].try_into().unwrap()) as usize;
            assert!(off + 4 + sz <= body.len());
            assert!(Table::root(&body[off + 4..off + 4 + sz]).is_some());
        }
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn hostile_files_are_refused_without_panicking() {
        let d = points(20);
        let p = temp("h.fgb");
        write_vector(&p, &d, GeomKind::Point, None).unwrap();
        let raw = std::fs::read(&p).unwrap();
        let q = temp("h2.fgb");
        for cut in (0..raw.len()).step_by(7) {
            std::fs::write(&q, &raw[..cut]).unwrap();
            let _ = read_vector(&q);
        }
        let mut junk = raw.clone();
        for k in (8..junk.len().min(400)).step_by(3) {
            let keep = junk[k];
            junk[k] = 0xFF;
            std::fs::write(&q, &junk).unwrap();
            let _ = read_vector(&q);
            junk[k] = keep;
        }
        std::fs::write(&q, b"no es un fgb en absoluto").unwrap();
        assert!(read_vector(&q).is_err());
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&q).ok();
    }

    #[test]
    fn an_empty_layer_and_a_single_feature_have_no_index() {
        let d = VectorData {
            points: true,
            ..VectorData::default()
        };
        let p = temp("e.fgb");
        write_vector(&p, &d, GeomKind::Point, Some(4326)).unwrap();
        let (back, _, epsg, _) = read_vector(&p).unwrap();
        assert_eq!((back.features.len(), epsg), (0, Some(4326)));
        let one = points(1);
        write_vector(&p, &one, GeomKind::Point, None).unwrap();
        assert_eq!(read_vector(&p).unwrap().0.features.len(), 1);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn hilbert_keeps_neighbours_close() {
        assert_eq!(hilbert(0, 0), 0);
        assert_ne!(hilbert(0, 1), hilbert(1, 0));
        let a = hilbert(100, 100);
        let b = hilbert(101, 100);
        let c = hilbert(60_000, 60_000);
        assert!(a.abs_diff(b) < a.abs_diff(c));
    }
}

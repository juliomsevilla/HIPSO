//! La geometría en binario de GeoPackage: una pequeña cabecera y WKB estándar. Las coordenadas Z
//! y M se leen para poder conservarlas al reescribir una geometría editada.

use crate::geojson::{orient_rings, signed_area};
use crate::view::GeomKind;

/// Altura y medida de un vértice; `NaN` cuando no las tiene.
pub(crate) type Zm = ([f64; 2], f64, f64);

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
    le: bool,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn u32(&mut self) -> Option<u32> {
        let s: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })
    }

    fn f64(&mut self) -> Option<f64> {
        let s: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(if self.le { f64::from_le_bytes(s) } else { f64::from_be_bytes(s) })
    }
}

#[derive(Default)]
struct Read {
    parts: Vec<(GeomKind, Vec<Vec<[f64; 2]>>)>,
    zm: Vec<Zm>,
}

/// Lee una geometría WKB: un anillo o una línea por parte, un solo vértice por punto.
fn wkb(c: &mut Cursor, out: &mut Read, depth: usize) -> Option<()> {
    if depth > 8 {
        return None;
    }
    c.le = *c.take(1)?.first()? == 1;
    let raw = c.u32()?;
    // los códigos ISO suman 1000 para Z, 2000 para M y 3000 para ambos; EWKB fija bits
    // indicadores en su lugar
    let (flags, iso) = (raw & 0xE000_0000, raw & 0x1FFF_FFFF);
    let has_z = flags & 0x8000_0000 != 0 || matches!(iso / 1000, 1 | 3);
    let has_m = flags & 0x4000_0000 != 0 || matches!(iso / 1000, 2 | 3);
    let kind = iso % 1000;
    fn vertex(c: &mut Cursor, z: bool, m: bool, zm: &mut Vec<Zm>) -> Option<[f64; 2]> {
        let p = [c.f64()?, c.f64()?];
        let h = if z { c.f64()? } else { f64::NAN };
        let w = if m { c.f64()? } else { f64::NAN };
        if z || m {
            zm.push((p, h, w));
        }
        Some(p)
    }
    fn line(c: &mut Cursor, z: bool, m: bool, zm: &mut Vec<Zm>) -> Option<Vec<[f64; 2]>> {
        let n = c.u32()? as usize;
        // ningún vértice ocupa menos de 16 bytes: un recuento mayor que el resto es falso
        if n > c.b.len().saturating_sub(c.at) / 16 {
            return None;
        }
        (0..n).map(|_| vertex(c, z, m, zm)).collect()
    }
    match kind {
        1 => {
            let v = vertex(c, has_z, has_m, &mut out.zm)?;
            if v[0].is_finite() && v[1].is_finite() {
                out.parts.push((GeomKind::Point, vec![vec![v]]));
            }
        }
        2 => {
            let l = line(c, has_z, has_m, &mut out.zm)?;
            out.parts.push((GeomKind::Line, vec![l]));
        }
        3 => {
            let n = c.u32()? as usize;
            if n > c.b.len().saturating_sub(c.at) / 4 {
                return None;
            }
            let rings: Vec<Vec<[f64; 2]>> = (0..n).map(|_| line(c, has_z, has_m, &mut out.zm)).collect::<Option<_>>()?;
            out.parts.push((GeomKind::Polygon, orient_rings(rings)));
        }
        4..=7 => {
            let n = c.u32()?;
            for _ in 0..n {
                wkb(c, out, depth + 1)?;
            }
        }
        _ => return None,
    }
    Some(())
}

/// Dónde empieza el WKB de un blob; `None` cuando no es de GeoPackage o está vacío.
fn body(blob: &[u8]) -> Option<usize> {
    if blob.len() < 8 || &blob[..2] != b"GP" {
        return None;
    }
    let flags = blob[3];
    if flags & 0x10 != 0 {
        return None;
    }
    let envelope = match (flags >> 1) & 7 {
        0 => 0,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return None,
    };
    Some(8 + envelope)
}

fn parse(blob: &[u8]) -> Option<Read> {
    let mut c = Cursor { b: blob, at: body(blob)?, le: true };
    let mut out = Read::default();
    wkb(&mut c, &mut out, 0)?;
    Some(out)
}

/// Las partes de una geometría en WKB puro (sin la cabecera de GeoPackage), como la guarda
/// GeoParquet.
pub(crate) fn decode_wkb(wkb_bytes: &[u8]) -> Option<(GeomKind, Vec<Vec<[f64; 2]>>)> {
    let mut c = Cursor { b: wkb_bytes, at: 0, le: true };
    let mut out = Read::default();
    wkb(&mut c, &mut out, 0)?;
    let kind = out.parts.first()?.0;
    let all = out.parts.into_iter().filter(|(k, _)| *k == kind).flat_map(|(_, p)| p).collect();
    Some((kind, all))
}

/// Las partes de la geometría de un blob; `None` cuando está vacío o es de un tipo no admitido.
pub(crate) fn decode(blob: &[u8]) -> Option<(GeomKind, Vec<Vec<[f64; 2]>>)> {
    let read = parse(blob)?;
    let kind = read.parts.first()?.0;
    let all = read.parts.into_iter().filter(|(k, _)| *k == kind).flat_map(|(_, p)| p).collect();
    Some((kind, all))
}

/// Los vértices con altura o medida de una geometría (vacío si es plana).
pub(crate) fn heights(blob: &[u8]) -> Vec<Zm> {
    parse(blob).map_or_else(Vec::new, |r| r.zm)
}

/// Cada parte de una geometría con la altura de sus vértices (`NaN` cuando no la tiene).
pub(crate) fn parts_xyz(blob: &[u8]) -> Vec<(GeomKind, Vec<[f64; 3]>)> {
    let Some(read) = parse(blob) else { return Vec::new() };
    // la altura se busca por la posición del vértice porque los anillos pueden haberse invertido
    let z: std::collections::HashMap<[u64; 2], f64> =
        read.zm.iter().map(|(p, h, _)| ([p[0].to_bits(), p[1].to_bits()], *h)).collect();
    let height = |p: [f64; 2]| z.get(&[p[0].to_bits(), p[1].to_bits()]).copied().unwrap_or(f64::NAN);
    read.parts
        .into_iter()
        .flat_map(|(kind, parts)| parts.into_iter().map(move |p| (kind, p)))
        .map(|(kind, p)| (kind, p.into_iter().map(|q| [q[0], q[1], height(q)]).collect()))
        .collect()
}

/// La extensión (x mínima, y mínima, x máxima, y máxima); `None` para una geometría vacía.
pub(crate) fn envelope(blob: &[u8]) -> Option<[f64; 4]> {
    let read = parse(blob)?;
    extent(read.parts.iter().flat_map(|(_, p)| p.iter().flatten()))
}

pub(crate) fn extent<'a>(pts: impl Iterator<Item = &'a [f64; 2]>) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// Los polígonos de un elemento: cada anillo exterior (en el sentido de las agujas del reloj en el
/// convenio del programa) abre uno y los huecos que le siguen le pertenecen.
fn polygons(parts: &[Vec<[f64; 2]>]) -> Vec<Vec<&Vec<[f64; 2]>>> {
    let mut out: Vec<Vec<&Vec<[f64; 2]>>> = Vec::new();
    for r in parts.iter().filter(|r| r.len() >= 3) {
        if signed_area(r) <= 0.0 || out.is_empty() {
            out.push(vec![r]);
        } else if let Some(last) = out.last_mut() {
            last.push(r);
        }
    }
    out
}

/// Cuántas geometrías simples forman un elemento: más de una pide un tipo «Multi».
pub(crate) fn pieces(parts: &[Vec<[f64; 2]>], kind: GeomKind) -> usize {
    match kind {
        GeomKind::Point => parts.iter().filter(|p| !p.is_empty()).count(),
        GeomKind::Line => parts.iter().filter(|p| p.len() >= 2).count(),
        GeomKind::Polygon => polygons(parts).len(),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Form<'a> {
    pub kind: GeomKind,
    pub srs: i32,
    /// Escribir como «Multi» aunque sea una sola (la tabla lo declara así).
    pub multi: bool,
    /// Altura y medida de cada vértice, cuando la tabla las lleva.
    pub z: Option<&'a dyn Fn([f64; 2]) -> f64>,
    pub m: Option<&'a dyn Fn([f64; 2]) -> f64>,
}

impl Form<'_> {
    pub(crate) fn flat(kind: GeomKind, srs: i32) -> Self {
        Self { kind, srs, multi: false, z: None, m: None }
    }

    fn head(&self, out: &mut Vec<u8>, ty: u32) {
        out.push(1);
        let ty = ty + 1000 * u32::from(self.z.is_some()) + 2000 * u32::from(self.m.is_some());
        out.extend(ty.to_le_bytes());
    }

    fn vertex(&self, out: &mut Vec<u8>, p: [f64; 2]) {
        out.extend(p[0].to_le_bytes());
        out.extend(p[1].to_le_bytes());
        for f in [self.z, self.m].into_iter().flatten() {
            out.extend(f(p).to_le_bytes());
        }
    }

    fn line(&self, out: &mut Vec<u8>, l: &[[f64; 2]]) {
        out.extend((l.len() as u32).to_le_bytes());
        for p in l {
            self.vertex(out, *p);
        }
    }

    /// Un anillo cerrado y girado: OGC quiere el exterior antihorario y los huecos horarios, al
    /// revés que el convenio del programa.
    fn ring(&self, out: &mut Vec<u8>, r: &[[f64; 2]]) {
        let closed = r.first() == r.last();
        out.extend((r.len() as u32 + u32::from(!closed)).to_le_bytes());
        for p in r.iter().rev() {
            self.vertex(out, *p);
        }
        if !closed && let Some(p) = r.last() {
            self.vertex(out, *p);
        }
    }

    /// La geometría de un elemento en WKB puro (sin la cabecera de GeoPackage), como la guarda
    /// GeoParquet.
    pub(crate) fn encode_wkb(&self, parts: &[Vec<[f64; 2]>]) -> Option<Vec<u8>> {
        let blob = self.encode(parts)?;
        let at = body(&blob)?;
        Some(blob[at..].to_vec())
    }

    /// La geometría de un elemento como blob; `None` si no le queda nada que escribir.
    pub(crate) fn encode(&self, parts: &[Vec<[f64; 2]>]) -> Option<Vec<u8>> {
        let n = pieces(parts, self.kind);
        if n == 0 {
            return None;
        }
        let mut b = vec![b'G', b'P', 0, 0b0000_0001];
        b.extend(self.srs.to_le_bytes());
        // las líneas y las áreas llevan su envolvente, que ahorra a los lectores recorrerlas
        if self.kind != GeomKind::Point
            && let Some(e) = extent(parts.iter().flatten())
        {
            b[3] = 0b0000_0011;
            for v in [e[0], e[2], e[1], e[3]] {
                b.extend(v.to_le_bytes());
            }
        }
        let multi = self.multi || n > 1;
        match self.kind {
            GeomKind::Point => {
                let pts = parts.iter().filter_map(|p| p.first());
                if multi {
                    self.head(&mut b, 4);
                    b.extend((n as u32).to_le_bytes());
                }
                for p in pts {
                    self.head(&mut b, 1);
                    self.vertex(&mut b, *p);
                }
            }
            GeomKind::Line => {
                if multi {
                    self.head(&mut b, 5);
                    b.extend((n as u32).to_le_bytes());
                }
                for l in parts.iter().filter(|p| p.len() >= 2) {
                    self.head(&mut b, 2);
                    self.line(&mut b, l);
                }
            }
            GeomKind::Polygon => {
                if multi {
                    self.head(&mut b, 6);
                    b.extend((n as u32).to_le_bytes());
                }
                for p in polygons(parts) {
                    self.head(&mut b, 3);
                    b.extend((p.len() as u32).to_le_bytes());
                    for r in p {
                        self.ring(&mut b, r);
                    }
                }
            }
        }
        Some(b)
    }
}

/// Puntos o una línea con sus alturas; `None` si no quedan vértices suficientes. Con `Point`, solo
/// cuenta el primero.
pub(crate) fn encode_xyz(kind: GeomKind, srs: i32, points: &[[f64; 3]]) -> Option<Vec<u8>> {
    let line = kind != GeomKind::Point;
    if points.is_empty() || (line && points.len() < 2) {
        return None;
    }
    let mut b = vec![b'G', b'P', 0, 0b0000_0001];
    b.extend(srs.to_le_bytes());
    if line
        && let Some(e) = extent(points.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>().iter())
    {
        b[3] = 0b0000_0011;
        for v in [e[0], e[2], e[1], e[3]] {
            b.extend(v.to_le_bytes());
        }
    }
    b.push(1);
    b.extend((if line { 1002u32 } else { 1001 }).to_le_bytes());
    if line {
        b.extend((points.len() as u32).to_le_bytes());
    }
    for p in points.iter().take(if line { points.len() } else { 1 }) {
        for v in p {
            b.extend(v.to_le_bytes());
        }
    }
    Some(b)
}

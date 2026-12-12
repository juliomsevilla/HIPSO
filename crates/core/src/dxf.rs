//! Capas DXF ASCII (`.dxf`): lo dibujado en el modelo se pasa a una capa de puntos, de líneas o de
//! polígonos, y una capa se escribe como un dibujo con esas mismas figuras.
//!
//! Un DXF mezcla de todo en un solo dibujo y HIPSO guarda un tipo de geometría por capa, así que se
//! queda con el que más pesa (polígonos si dominan las figuras cerradas, líneas, o puntos) y cuenta
//! como dejado fuera el resto. Se leen puntos, líneas, polilíneas (con sus arcos), círculos, arcos,
//! elipses, caras 3D, sólidos y textos; los bloques se expanden donde se insertan, con su escala,
//! giro y desplazamiento. Las alturas se ignoran. Las curvas se pasan a segmentos de unos pocos
//! grados. Las splines, los rellenos y las cotas no se leen. El DXF no declara su sistema de
//! coordenadas: lo pregunta quien lo abre.
//!
//! Formato: referencia del DXF de Autodesk (pares de código de grupo y valor, en líneas
//! alternas).

use std::collections::HashMap;
use std::path::Path;

use crate::fieldtype::FieldType;
use crate::geojson::{Feat, Layer, orient_rings};
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

const MAX_BYTES: u64 = 2 << 30;
/// Profundidad máxima de bloques dentro de bloques, contra los que se citan a sí mismos.
const MAX_DEPTH: usize = 8;
/// Paso angular con el que se parten las curvas, en radianes (5°).
const STEP: f64 = std::f64::consts::PI / 36.0;

type Pair = (i32, String);

#[derive(Default, Clone)]
struct Ent {
    ty: String,
    g: Vec<Pair>,
    verts: Vec<Ent>,
}

impl Ent {
    fn text(&self, code: i32) -> Option<&str> {
        self.g.iter().find(|p| p.0 == code).map(|p| p.1.as_str())
    }

    fn num(&self, code: i32) -> Option<f64> {
        self.text(code)
            .and_then(|t| t.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    }

    fn xy(&self, k: i32) -> Option<[f64; 2]> {
        Some([self.num(10 + k)?, self.num(20 + k)?])
    }
}

/// Una transformación afín del plano: `x' = a·x + c·y + tx`, `y' = b·x + d·y + ty`.
#[derive(Clone, Copy)]
struct Xf {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Xf {
    const ID: Xf = Xf {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.a * p[0] + self.c * p[1] + self.tx,
            self.b * p[0] + self.d * p[1] + self.ty,
        ]
    }

    /// `self` aplicada después de `inner`.
    fn after(&self, inner: &Xf) -> Xf {
        let t = self.apply([inner.tx, inner.ty]);
        Xf {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: t[0],
            ty: t[1],
        }
    }
}

struct Shape {
    parts: Vec<Vec<[f64; 2]>>,
    point: bool,
    closed: bool,
    props: Vec<(String, String)>,
}

struct Block {
    base: [f64; 2],
    ents: Vec<Ent>,
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // los DXF anteriores a AutoCAD 2007 vienen en la página de códigos del dibujo, casi siempre
        // la 1252, que en lo que se usa aquí coincide con Latin-1
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

fn pairs_of(text: &str) -> Result<Vec<Pair>> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(code) = lines.next() {
        if code.trim().is_empty() && out.is_empty() {
            continue;
        }
        let Some(value) = lines.next() else { break };
        let code = code.trim().parse::<i32>().map_err(|_| {
            Error::Format("DXF no válido: un código de grupo no es un número".into())
        })?;
        out.push((code, value.trim_end_matches('\r').trim().to_string()));
    }
    Ok(out)
}

/// Parte una lista de pares en entidades (un código 0 abre cada una) y cuelga los vértices de las
/// polilíneas antiguas de la suya.
fn entities(pairs: &[Pair]) -> Vec<Ent> {
    let mut flat: Vec<Ent> = Vec::new();
    for p in pairs {
        if p.0 == 0 {
            flat.push(Ent {
                ty: p.1.to_uppercase(),
                ..Ent::default()
            });
        } else if let Some(e) = flat.last_mut() {
            e.g.push(p.clone());
        }
    }
    let mut out: Vec<Ent> = Vec::new();
    let mut open = false;
    for e in flat {
        match e.ty.as_str() {
            "POLYLINE" => {
                open = true;
                out.push(e);
            }
            "VERTEX" if open => {
                if let Some(last) = out.last_mut() {
                    last.verts.push(e);
                }
            }
            "SEQEND" => open = false,
            _ => {
                open = false;
                out.push(e);
            }
        }
    }
    out
}

struct Parsed {
    ents: Vec<Ent>,
    blocks: HashMap<String, Block>,
}

fn parse(text: &str) -> Result<Parsed> {
    let pairs = pairs_of(text)?;
    let mut ents = Vec::new();
    let mut blocks = HashMap::new();
    let mut i = 0;
    let mut saw_section = false;
    while i < pairs.len() {
        if pairs[i].0 == 0 && pairs[i].1.eq_ignore_ascii_case("SECTION") {
            saw_section = true;
            let name = pairs
                .get(i + 1)
                .filter(|p| p.0 == 2)
                .map(|p| p.1.to_uppercase())
                .unwrap_or_default();
            let start = (i + 2).min(pairs.len());
            let mut end = start;
            while end < pairs.len()
                && !(pairs[end].0 == 0 && pairs[end].1.eq_ignore_ascii_case("ENDSEC"))
            {
                end += 1;
            }
            let body = &pairs[start..end];
            match name.as_str() {
                "ENTITIES" => ents.extend(entities(body)),
                "BLOCKS" => {
                    let mut cur: Option<(String, [f64; 2], Vec<Pair>)> = None;
                    let flush =
                        |c: Option<(String, [f64; 2], Vec<Pair>)>,
                         blocks: &mut HashMap<String, Block>| {
                            if let Some((n, base, body)) = c {
                                blocks.insert(
                                    n,
                                    Block {
                                        base,
                                        ents: entities(&body),
                                    },
                                );
                            }
                        };
                    let mut k = 0;
                    while k < body.len() {
                        if body[k].0 == 0 && body[k].1.eq_ignore_ascii_case("BLOCK") {
                            flush(cur.take(), &mut blocks);
                            let mut e = Ent::default();
                            let mut j = k + 1;
                            while j < body.len() && body[j].0 != 0 {
                                e.g.push(body[j].clone());
                                j += 1;
                            }
                            let name = e.text(2).unwrap_or_default().to_string();
                            cur = Some((name, e.xy(0).unwrap_or([0.0, 0.0]), Vec::new()));
                            k = j;
                        } else if body[k].0 == 0 && body[k].1.eq_ignore_ascii_case("ENDBLK") {
                            flush(cur.take(), &mut blocks);
                            k += 1;
                        } else {
                            if let Some(c) = cur.as_mut() {
                                c.2.push(body[k].clone());
                            }
                            k += 1;
                        }
                    }
                    flush(cur.take(), &mut blocks);
                }
                _ => {}
            }
            i = end + 1;
        } else {
            i += 1;
        }
    }
    if !saw_section {
        return Err(Error::Format("DXF no válido: no tiene secciones".into()));
    }
    Ok(Parsed { ents, blocks })
}

/// Los puntos de un arco de la polilínea entre `p` y `q` con la panza `bulge` (tangente de un
/// cuarto del ángulo abarcado), sin incluir `p` y con `q`.
fn bulge_arc(p: [f64; 2], q: [f64; 2], bulge: f64, out: &mut Vec<[f64; 2]>) {
    let chord = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
    if bulge.abs() < 1e-12 || chord < 1e-12 || !bulge.is_finite() {
        out.push(q);
        return;
    }
    let theta = 4.0 * bulge.atan();
    let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    let left = [-(q[1] - p[1]) / chord, (q[0] - p[0]) / chord];
    let off = (chord / 2.0) / (theta / 2.0).tan();
    let centre = [mid[0] + left[0] * off, mid[1] + left[1] * off];
    let r = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
    let a0 = (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let n = (theta.abs() / STEP).ceil().max(1.0) as usize;
    for k in 1..n {
        let a = a0 + theta * k as f64 / n as f64;
        out.push([centre[0] + r * a.cos(), centre[1] + r * a.sin()]);
    }
    out.push(q);
}

fn polyline_path(verts: &[([f64; 2], f64)], closed: bool) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(verts.len() + 1);
    let Some(first) = verts.first() else {
        return out;
    };
    out.push(first.0);
    for w in verts.windows(2) {
        bulge_arc(w[0].0, w[1].0, w[0].1, &mut out);
    }
    if closed && let (Some(last), Some(f)) = (verts.last(), verts.first()) {
        bulge_arc(last.0, f.0, last.1, &mut out);
    }
    out
}

/// Los anillos de contorno de un relleno: cada trayecto es una polilínea o una cadena de lados
/// (rectas y arcos). Las elipses y las splines del contorno no se leen y dejan fuera ese anillo.
fn hatch_rings(e: &Ent) -> Vec<Vec<[f64; 2]>> {
    let mut paths: Vec<(bool, Vec<Pair>)> = Vec::new();
    let mut cur: Option<(bool, Vec<Pair>)> = None;
    for (c, v) in &e.g {
        match *c {
            92 => {
                cur = Some((
                    v.trim().parse::<i64>().is_ok_and(|f| f & 2 != 0),
                    Vec::new(),
                ))
            }
            97 => paths.extend(cur.take()),
            _ => {
                if let Some(p) = cur.as_mut() {
                    p.1.push((*c, v.clone()));
                }
            }
        }
    }
    paths.extend(cur.take());
    let num = |v: &str| v.trim().parse::<f64>().ok().filter(|x| x.is_finite());
    let mut rings = Vec::new();
    for (poly, pairs) in paths {
        let mut pts: Vec<[f64; 2]> = Vec::new();
        if poly {
            let mut verts: Vec<([f64; 2], f64)> = Vec::new();
            let mut x = None;
            for (c, v) in &pairs {
                match (*c, num(v)) {
                    (10, Some(n)) => x = Some(n),
                    (20, Some(y)) => {
                        if let Some(x) = x.take() {
                            verts.push(([x, y], 0.0));
                        }
                    }
                    (42, Some(b)) => {
                        if let Some(l) = verts.last_mut() {
                            l.1 = b;
                        }
                    }
                    _ => {}
                }
            }
            pts = polyline_path(&verts, true);
        } else {
            let mut edges: Vec<(i64, Vec<Pair>)> = Vec::new();
            for (c, v) in &pairs {
                if *c == 72 {
                    edges.push((v.trim().parse().unwrap_or(0), Vec::new()));
                } else if let Some(e) = edges.last_mut() {
                    e.1.push((*c, v.clone()));
                }
            }
            let mut ok = !edges.is_empty();
            for (ty, g) in edges {
                let get = |code: i32| g.iter().find(|p| p.0 == code).and_then(|p| num(&p.1));
                let piece: Vec<[f64; 2]> = match ty {
                    1 => match (get(10), get(20), get(11), get(21)) {
                        (Some(a), Some(b), Some(c), Some(d)) => vec![[a, b], [c, d]],
                        _ => Vec::new(),
                    },
                    2 => match (get(10), get(20), get(40), get(50), get(51)) {
                        (Some(cx), Some(cy), Some(r), Some(a0), Some(a1)) if r > 0.0 => {
                            let ccw = get(73).is_none_or(|f| f != 0.0);
                            let mut sweep = (a1 - a0).to_radians();
                            if ccw && sweep <= 0.0 {
                                sweep += std::f64::consts::TAU;
                            } else if !ccw && sweep >= 0.0 {
                                sweep -= std::f64::consts::TAU;
                            }
                            arc_points([cx, cy], r, a0.to_radians(), sweep)
                        }
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                if piece.len() < 2 {
                    ok = false;
                    break;
                }
                // el lado empieza donde acabó el anterior
                let skip = usize::from(pts.last().is_some_and(|l| {
                    (l[0] - piece[0][0]).abs() < 1e-9 && (l[1] - piece[0][1]).abs() < 1e-9
                }));
                pts.extend(piece.into_iter().skip(skip));
            }
            if !ok {
                pts.clear();
            }
        }
        if pts.len() >= 3 {
            if pts.first() != pts.last() {
                let first = pts[0];
                pts.push(first);
            }
            rings.push(pts);
        }
    }
    rings
}

fn arc_points(c: [f64; 2], r: f64, a0: f64, sweep: f64) -> Vec<[f64; 2]> {
    let n = (sweep.abs() / STEP).ceil().max(2.0) as usize;
    (0..=n)
        .map(|k| {
            let a = a0 + sweep * k as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// El texto de un MTEXT sin sus códigos de formato.
fn plain_text(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' | '}' => {}
            '\\' => match it.next() {
                Some('P' | 'p') => out.push(' '),
                Some('~') => out.push(' '),
                Some('U') if it.peek() == Some(&'+') => {
                    it.next();
                    let hex: String = (0..4).filter_map(|_| it.next()).collect();
                    if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(ch);
                    }
                }
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'N' | 'n') => {}
                Some('f' | 'F' | 'H' | 'W' | 'Q' | 'T' | 'C' | 'c' | 'A' | 'S' | 's') => {
                    for d in it.by_ref() {
                        if d == ';' {
                            break;
                        }
                    }
                }
                Some(other) => out.push(other),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

fn props_of(e: &Ent, text: Option<String>) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if let Some(l) = e.text(8) {
        v.push(("Layer".to_string(), l.to_string()));
    }
    if let Some(c) = e.num(62) {
        v.push(("Color".to_string(), (c as i64).to_string()));
    }
    if let Some(t) = e.text(6) {
        v.push(("Linetype".to_string(), t.to_string()));
    }
    if let Some(t) = text.filter(|t| !t.is_empty()) {
        v.push(("Text".to_string(), t));
    }
    v
}

/// Pasa una entidad a figuras en coordenadas del dibujo (o de un bloque, si va dentro de uno).
fn shapes_of(e: &Ent, out: &mut Vec<Shape>, skipped: &mut usize) {
    let mirror = e.num(230).is_some_and(|z| z < 0.0);
    let fix = |mut pts: Vec<[f64; 2]>| {
        if mirror {
            for p in &mut pts {
                p[0] = -p[0];
            }
        }
        pts
    };
    let line = |pts: Vec<[f64; 2]>, closed: bool, out: &mut Vec<Shape>| {
        if pts.len() >= 2 && pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            out.push(Shape {
                parts: vec![fix(pts)],
                point: false,
                closed,
                props: props_of(e, None),
            });
        }
    };
    match e.ty.as_str() {
        "POINT" => {
            if let Some(p) = e.xy(0) {
                out.push(Shape {
                    parts: vec![fix(vec![p])],
                    point: true,
                    closed: false,
                    props: props_of(e, None),
                });
            }
        }
        "TEXT" | "MTEXT" => {
            if let Some(p) = e.xy(0) {
                let mut t = String::new();
                for (c, v) in &e.g {
                    if *c == 3 || *c == 1 {
                        t.push_str(v);
                    }
                }
                let t = if e.ty == "MTEXT" {
                    plain_text(&t)
                } else {
                    t.trim().to_string()
                };
                out.push(Shape {
                    parts: vec![fix(vec![p])],
                    point: true,
                    closed: false,
                    props: props_of(e, Some(t)),
                });
            }
        }
        "LINE" => {
            if let (Some(a), Some(b)) = (e.xy(0), e.xy(1)) {
                line(vec![a, b], false, out);
            }
        }
        "LWPOLYLINE" => {
            let mut verts: Vec<([f64; 2], f64)> = Vec::new();
            let mut x: Option<f64> = None;
            for (c, v) in &e.g {
                let n = v.trim().parse::<f64>().ok();
                match (*c, n) {
                    (10, Some(n)) => x = Some(n),
                    (20, Some(y)) => {
                        if let Some(x) = x.take() {
                            verts.push(([x, y], 0.0));
                        }
                    }
                    (42, Some(b)) => {
                        if let Some(l) = verts.last_mut() {
                            l.1 = b;
                        }
                    }
                    _ => {}
                }
            }
            let closed = e.num(70).is_some_and(|f| (f as i64) & 1 == 1);
            let path = polyline_path(&verts, closed);
            line(path, closed, out);
        }
        "POLYLINE" => {
            let flags = e.num(70).map_or(0, |f| f as i64);
            // las mallas y las caras de polilínea no son líneas
            if flags & (16 | 32 | 64) != 0 {
                *skipped += 1;
                return;
            }
            let verts: Vec<([f64; 2], f64)> = e
                .verts
                .iter()
                .filter(|v| v.num(70).is_none_or(|f| (f as i64) & 16 == 0))
                .filter_map(|v| Some((v.xy(0)?, v.num(42).unwrap_or(0.0))))
                .collect();
            let closed = flags & 1 == 1;
            line(polyline_path(&verts, closed), closed, out);
        }
        "CIRCLE" => {
            if let (Some(c), Some(r)) = (e.xy(0), e.num(40))
                && r > 0.0
            {
                line(arc_points(c, r, 0.0, std::f64::consts::TAU), true, out);
            }
        }
        "ARC" => {
            if let (Some(c), Some(r), Some(a0), Some(a1)) =
                (e.xy(0), e.num(40), e.num(50), e.num(51))
            {
                let mut sweep = (a1 - a0).to_radians();
                if sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                if r > 0.0 {
                    line(arc_points(c, r, a0.to_radians(), sweep), false, out);
                }
            }
        }
        "ELLIPSE" => {
            if let (Some(c), Some(m), Some(ratio)) = (e.xy(0), e.xy(1), e.num(40)) {
                let (t0, mut t1) = (
                    e.num(41).unwrap_or(0.0),
                    e.num(42).unwrap_or(std::f64::consts::TAU),
                );
                if t1 <= t0 {
                    t1 += std::f64::consts::TAU;
                }
                let n = ((t1 - t0) / STEP).ceil().max(2.0) as usize;
                let minor = [-m[1] * ratio, m[0] * ratio];
                let pts: Vec<[f64; 2]> = (0..=n)
                    .map(|k| {
                        let t = t0 + (t1 - t0) * k as f64 / n as f64;
                        [
                            c[0] + m[0] * t.cos() + minor[0] * t.sin(),
                            c[1] + m[1] * t.cos() + minor[1] * t.sin(),
                        ]
                    })
                    .collect();
                let closed = (t1 - t0) >= std::f64::consts::TAU - 1e-9;
                line(pts, closed, out);
            }
        }
        "3DFACE" | "SOLID" | "TRACE" => {
            let mut c: Vec<[f64; 2]> = (0..4).filter_map(|k| e.xy(k)).collect();
            // en un SOLID el cuarto vértice va antes que el tercero
            if e.ty != "3DFACE" && c.len() == 4 {
                c.swap(2, 3);
            }
            c.dedup();
            if c.len() >= 3 {
                let first = c[0];
                c.push(first);
                line(c, true, out);
            }
        }
        "HATCH" => {
            let mut rings = hatch_rings(e);
            if rings.is_empty() {
                *skipped += 1;
            } else {
                // el contorno es el anillo mayor; los demás se tratan como huecos
                rings.sort_by(|a, b| {
                    crate::geojson::signed_area(b)
                        .abs()
                        .total_cmp(&crate::geojson::signed_area(a).abs())
                });
                let parts = rings.into_iter().map(&fix).collect();
                out.push(Shape {
                    parts,
                    point: false,
                    closed: true,
                    props: props_of(e, None),
                });
            }
        }
        "INSERT" => {}
        _ => *skipped += 1,
    }
}

fn expand(
    e: &Ent,
    xf: &Xf,
    blocks: &HashMap<String, Block>,
    depth: usize,
    out: &mut Vec<Shape>,
    skipped: &mut usize,
) {
    if e.ty != "INSERT" {
        let from = out.len();
        shapes_of(e, out, skipped);
        for s in &mut out[from..] {
            for part in &mut s.parts {
                for p in part.iter_mut() {
                    *p = xf.apply(*p);
                }
            }
        }
        return;
    }
    let Some(block) = e.text(2).and_then(|n| blocks.get(n)) else {
        *skipped += 1;
        return;
    };
    if depth >= MAX_DEPTH {
        *skipped += 1;
        return;
    }
    let ins = e.xy(0).unwrap_or([0.0, 0.0]);
    let (sx, sy) = (e.num(41).unwrap_or(1.0), e.num(42).unwrap_or(1.0));
    let rot = e.num(50).unwrap_or(0.0).to_radians();
    let (s, c) = rot.sin_cos();
    // se lleva el punto base del bloque al de inserción, con escala y giro
    let local = Xf {
        a: c * sx,
        b: s * sx,
        c: -s * sy,
        d: c * sy,
        tx: ins[0] - (c * sx * block.base[0] - s * sy * block.base[1]),
        ty: ins[1] - (s * sx * block.base[0] + c * sy * block.base[1]),
    };
    let full = xf.after(&local);
    for inner in &block.ents {
        expand(inner, &full, blocks, depth + 1, out, skipped);
    }
}

pub(crate) fn read_layer(path: &Path) -> Result<Layer> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(Error::Format(format!(
            "{}: DXF demasiado grande",
            path.display()
        )));
    }
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err(Error::Unsupported(format!(
            "{}: DXF binario; guárdalo como DXF ASCII desde el programa de dibujo, o conviértelo a GeoPackage",
            path.display()
        )));
    }
    let parsed = parse(&decode(&bytes))?;
    let mut shapes = Vec::new();
    let mut skipped = 0usize;
    for e in &parsed.ents {
        expand(e, &Xf::ID, &parsed.blocks, 0, &mut shapes, &mut skipped);
    }
    let points = shapes.iter().filter(|s| s.point).count();
    let closed = shapes.iter().filter(|s| !s.point && s.closed).count();
    let open = shapes.iter().filter(|s| !s.point && !s.closed).count();
    // las figuras cerradas pasan a líneas cuando mandan las abiertas, y no al revés
    let kind = if closed > open && closed >= points {
        GeomKind::Polygon
    } else if open + closed >= points {
        GeomKind::Line
    } else {
        GeomKind::Point
    };
    let mut feats = Vec::new();
    for s in shapes {
        let fits = match kind {
            GeomKind::Point => s.point,
            GeomKind::Line => !s.point,
            GeomKind::Polygon => !s.point && s.closed,
        };
        if fits {
            let parts = if kind == GeomKind::Polygon {
                orient_rings(s.parts)
            } else {
                s.parts
            };
            feats.push(Feat {
                parts,
                props: s.props,
            });
        } else {
            skipped += 1;
        }
    }
    Ok(Layer {
        kind,
        feats,
        epsg: None,
        skipped,
        types: ["Layer", "Linetype", "Text"]
            .map(|n| (n.to_string(), FieldType::Text))
            .to_vec(),
        fields: ["Layer", "Color", "Linetype", "Text"]
            .map(String::from)
            .to_vec(),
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

/// El nombre de una capa DXF: sin los caracteres que el formato prohíbe y solo ASCII, porque la
/// cabecera declara una página de códigos de un byte.
fn layer_name(raw: &str) -> String {
    let n: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_ascii() && !"<>/\\\":;?*|=`".contains(c) && !c.is_control() { c } else { '_' })
        .take(255)
        .collect();
    if n.is_empty() { "0".into() } else { n }
}

/// Escribe una capa como DXF ASCII (AutoCAD 2000): puntos como POINT, líneas como LWPOLYLINE y
/// polígonos como HATCH sólido con un camino por anillo (así los huecos siguen siéndolo al volver
/// a leerlo). El campo `Layer`, si existe, da la capa del dibujo de cada elemento y `Color` (1 a
/// 255) su color; los demás atributos no caben en un DXF. Las coordenadas van tal cual: el formato
/// no guarda sistema de coordenadas.
pub fn write_vector(path: &Path, d: &VectorData, kind: GeomKind) -> Result<()> {
    use std::fmt::Write as _;
    let field = |name: &str| d.fields.iter().position(|f| f.eq_ignore_ascii_case(name));
    let (layer_col, color_col) = (field("Layer"), field("Color"));
    let layer_of = |i: usize| match layer_col {
        Some(c) => layer_name(d.text.get(i).and_then(|r| r.get(c)).map_or("", String::as_str)),
        None => "0".to_string(),
    };
    let color_of = |i: usize| {
        color_col
            .and_then(|c| d.num.get(i).and_then(|r| r.get(c)).copied())
            .filter(|v| v.is_finite() && (1.0..=255.0).contains(v))
            .map(|v| v as u32)
    };
    let mut layers: Vec<String> = vec!["0".into()];
    for i in 0..d.features.len() {
        let l = layer_of(i);
        if !layers.contains(&l) {
            layers.push(l);
        }
    }
    let mut ext = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in d.features.iter().flat_map(|f| f.parts.iter().flatten()) {
        ext = [ext[0].min(p[0]), ext[1].min(p[1]), ext[2].max(p[0]), ext[3].max(p[1])];
    }
    if !ext[0].is_finite() {
        ext = [0.0; 4];
    }
    let mut o = String::new();
    let mut pair = |o: &mut String, code: i32, v: &dyn std::fmt::Display| {
        let _ = write!(o, "{code:>3}\n{v}\n");
    };
    pair(&mut o, 0, &"SECTION");
    pair(&mut o, 2, &"HEADER");
    pair(&mut o, 9, &"$ACADVER");
    pair(&mut o, 1, &"AC1015");
    pair(&mut o, 9, &"$DWGCODEPAGE");
    pair(&mut o, 3, &"ANSI_1252");
    pair(&mut o, 9, &"$EXTMIN");
    pair(&mut o, 10, &ext[0]);
    pair(&mut o, 20, &ext[1]);
    pair(&mut o, 9, &"$EXTMAX");
    pair(&mut o, 10, &ext[2]);
    pair(&mut o, 20, &ext[3]);
    pair(&mut o, 0, &"ENDSEC");
    pair(&mut o, 0, &"SECTION");
    pair(&mut o, 2, &"TABLES");
    pair(&mut o, 0, &"TABLE");
    pair(&mut o, 2, &"LAYER");
    pair(&mut o, 70, &layers.len());
    for l in &layers {
        pair(&mut o, 0, &"LAYER");
        pair(&mut o, 2, l);
        pair(&mut o, 70, &0);
        pair(&mut o, 62, &7);
        pair(&mut o, 6, &"CONTINUOUS");
    }
    pair(&mut o, 0, &"ENDTAB");
    pair(&mut o, 0, &"ENDSEC");
    pair(&mut o, 0, &"SECTION");
    pair(&mut o, 2, &"ENTITIES");
    for (i, f) in d.features.iter().enumerate() {
        let layer = layer_of(i);
        let head = |o: &mut String, pair: &mut dyn FnMut(&mut String, i32, &dyn std::fmt::Display), name: &str| {
            pair(o, 0, &name);
            pair(o, 100, &"AcDbEntity");
            pair(o, 8, &layer);
            if let Some(c) = color_of(i) {
                pair(o, 62, &c);
            }
        };
        match kind {
            GeomKind::Point => {
                for p in f.parts.iter().flatten() {
                    head(&mut o, &mut pair, "POINT");
                    pair(&mut o, 100, &"AcDbPoint");
                    pair(&mut o, 10, &p[0]);
                    pair(&mut o, 20, &p[1]);
                    pair(&mut o, 30, &0);
                }
            }
            GeomKind::Line => {
                for part in f.parts.iter().filter(|p| p.len() >= 2) {
                    head(&mut o, &mut pair, "LWPOLYLINE");
                    pair(&mut o, 100, &"AcDbPolyline");
                    pair(&mut o, 90, &part.len());
                    pair(&mut o, 70, &0);
                    for p in part {
                        pair(&mut o, 10, &p[0]);
                        pair(&mut o, 20, &p[1]);
                    }
                }
            }
            GeomKind::Polygon => {
                let rings: Vec<&Vec<[f64; 2]>> = f.parts.iter().filter(|r| r.len() >= 3).collect();
                if rings.is_empty() {
                    continue;
                }
                head(&mut o, &mut pair, "HATCH");
                pair(&mut o, 100, &"AcDbHatch");
                for (c, v) in [(10, 0), (20, 0), (30, 0), (210, 0), (220, 0), (230, 1)] {
                    pair(&mut o, c, &v);
                }
                pair(&mut o, 2, &"SOLID");
                pair(&mut o, 70, &1);
                pair(&mut o, 71, &0);
                pair(&mut o, 91, &rings.len());
                for (k, ring) in rings.iter().enumerate() {
                    let mut pts: Vec<[f64; 2]> = ring.to_vec();
                    if pts.len() > 1 && pts.first() == pts.last() {
                        pts.pop();
                    }
                    // la primera parte es el anillo exterior; las demás, huecos
                    pair(&mut o, 92, &(if k == 0 { 3 } else { 2 }));
                    pair(&mut o, 72, &0);
                    pair(&mut o, 73, &1);
                    pair(&mut o, 93, &pts.len());
                    for p in &pts {
                        pair(&mut o, 10, &p[0]);
                        pair(&mut o, 20, &p[1]);
                    }
                    pair(&mut o, 97, &0);
                }
                pair(&mut o, 75, &0);
                pair(&mut o, 76, &1);
                pair(&mut o, 98, &0);
            }
        }
    }
    pair(&mut o, 0, &"ENDSEC");
    pair(&mut o, 0, &"EOF");
    std::fs::write(path, o)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dxf(body: &str, blocks: &str) -> String {
        let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n0\nENDSEC\n");
        s.push_str("0\nSECTION\n2\nBLOCKS\n");
        s.push_str(blocks);
        s.push_str("0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        s.push_str(body);
        s.push_str("0\nENDSEC\n0\nEOF\n");
        s
    }

    fn read(text: &str) -> Layer {
        let p = std::env::temp_dir().join(format!(
            "hipso_dxf_{}_{}.dxf",
            std::process::id(),
            text.len()
        ));
        std::fs::write(&p, text).unwrap();
        let l = read_layer(&p);
        std::fs::remove_file(&p).ok();
        l.unwrap()
    }

    #[test]
    fn open_polylines_and_lines_make_a_line_layer_with_their_attributes() {
        let l = read(&dxf(
            "0\nLINE\n8\nCAMINOS\n62\n3\n10\n0.0\n20\n0.0\n11\n10.0\n21\n0.0\n\
             0\nLWPOLYLINE\n8\nCAMINOS\n90\n3\n70\n0\n10\n0\n20\n5\n10\n10\n20\n5\n10\n10\n20\n15\n\
             0\nPOINT\n8\nPUNTOS\n10\n1\n20\n1\n",
            "",
        ));
        assert_eq!(l.kind, GeomKind::Line);
        assert_eq!(l.feats.len(), 2);
        assert_eq!(l.skipped, 1);
        assert_eq!(l.feats[0].parts[0], vec![[0.0, 0.0], [10.0, 0.0]]);
        assert!(
            l.feats[0]
                .props
                .contains(&("Layer".into(), "CAMINOS".into()))
        );
        assert!(l.feats[0].props.contains(&("Color".into(), "3".into())));
        assert_eq!(l.feats[1].parts[0].len(), 3);
    }

    #[test]
    fn closed_figures_become_polygons_and_a_bulge_is_an_arc() {
        // un cuadrado de 10 con un lado en semicírculo (bulge 1)
        let l = read(&dxf(
            "0\nLWPOLYLINE\n8\nP\n90\n4\n70\n1\n10\n0\n20\n0\n42\n1\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n\
             0\nCIRCLE\n8\nP\n10\n50\n20\n50\n40\n5\n",
            "",
        ));
        assert_eq!(l.kind, GeomKind::Polygon);
        assert_eq!(l.feats.len(), 2);
        let sq = &l.feats[0].parts[0];
        assert!(sq.len() > 8, "el arco se parte en segmentos: {}", sq.len());
        // el semicírculo sale de (0,0) a (10,0) por debajo y su punto medio está a 5 de la cuerda
        let low = sq.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        assert!((low + 5.0).abs() < 0.05, "{low}");
        // el círculo: todos sus vértices a su radio
        let c = &l.feats[1].parts[0];
        assert!(
            c.iter().all(
                |p| (((p[0] - 50.0).powi(2) + (p[1] - 50.0).powi(2)).sqrt() - 5.0).abs() < 1e-9
            )
        );
        assert_eq!(c.first(), c.last());
    }

    #[test]
    fn old_style_polylines_collect_their_vertices() {
        let l = read(&dxf(
            "0\nPOLYLINE\n8\nL\n66\n1\n70\n0\n0\nVERTEX\n8\nL\n10\n0\n20\n0\n0\nVERTEX\n8\nL\n10\n3\n20\n4\n\
             0\nVERTEX\n8\nL\n10\n6\n20\n0\n0\nSEQEND\n8\nL\n",
            "",
        ));
        assert_eq!(l.kind, GeomKind::Line);
        assert_eq!(
            l.feats[0].parts[0],
            vec![[0.0, 0.0], [3.0, 4.0], [6.0, 0.0]]
        );
    }

    #[test]
    fn inserted_blocks_are_expanded_with_scale_rotation_and_base_point() {
        let blocks = "0\nBLOCK\n2\nCRUZ\n10\n1\n20\n1\n0\nLINE\n8\n0\n10\n1\n20\n1\n11\n3\n21\n1\n0\nENDBLK\n";
        let l = read(&dxf(
            "0\nINSERT\n8\nA\n2\nCRUZ\n10\n100\n20\n200\n41\n2\n42\n2\n50\n90\n\
             0\nINSERT\n8\nA\n2\nNOEXISTE\n10\n0\n20\n0\n",
            blocks,
        ));
        assert_eq!(l.feats.len(), 1);
        // el punto base (1,1) cae en la inserción; el otro extremo, a 2·2 = 4 de largo y girado 90°
        let p = &l.feats[0].parts[0];
        assert!(
            (p[0][0] - 100.0).abs() < 1e-9 && (p[0][1] - 200.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!(
            (p[1][0] - 100.0).abs() < 1e-9 && (p[1][1] - 204.0).abs() < 1e-9,
            "{p:?}"
        );
        assert_eq!(l.skipped, 1);
    }

    #[test]
    fn texts_become_points_with_their_content() {
        let l = read(&dxf(
            "0\nTEXT\n8\nT\n10\n5\n20\n6\n1\nPinus\n0\nMTEXT\n8\nT\n10\n7\n20\n8\n1\n{\\fArial|b1;Quercus}\\Pilex\n\
             0\nTEXT\n8\nT\n10\n9\n20\n9\n1\nAbies\n",
            "",
        ));
        assert_eq!(l.kind, GeomKind::Point);
        let t = |i: usize| {
            l.feats[i]
                .props
                .iter()
                .find(|p| p.0 == "Text")
                .map(|p| p.1.clone())
        };
        assert_eq!(t(0).as_deref(), Some("Pinus"));
        assert_eq!(t(1).as_deref(), Some("Quercus ilex"));
    }

    #[test]
    fn arcs_ellipses_and_faces_are_densified() {
        let l = read(&dxf(
            "0\nARC\n8\nA\n10\n0\n20\n0\n40\n10\n50\n0\n51\n90\n\
             0\nELLIPSE\n8\nA\n10\n0\n20\n0\n11\n10\n21\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n\
             0\n3DFACE\n8\nA\n10\n0\n20\n0\n11\n1\n21\n0\n12\n1\n22\n1\n13\n1\n23\n1\n",
            "",
        ));
        // las tres figuras se pueden ver: la elipse y la cara cerradas, el arco abierto
        assert_eq!(l.kind, GeomKind::Polygon);
        assert_eq!(l.feats.len(), 2);
        assert_eq!(l.skipped, 1);
        let e = &l.feats[0].parts[0];
        let miny = e.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        assert!((miny + 5.0).abs() < 0.05, "{miny}");
        // una cara con el tercer y el cuarto vértices iguales es un triángulo
        assert_eq!(l.feats[1].parts[0].len(), 4);
    }

    #[test]
    fn hatches_give_polygons_with_holes_from_polyline_and_edge_paths() {
        let l = read(&dxf(
            "0\nHATCH\n8\nH\n10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n2\n\
             92\n7\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n97\n0\n\
             92\n1\n93\n4\n72\n1\n10\n2\n20\n2\n11\n4\n21\n2\n72\n1\n10\n4\n20\n2\n11\n4\n21\n4\n\
             72\n1\n10\n4\n20\n4\n11\n2\n21\n4\n72\n1\n10\n2\n20\n4\n11\n2\n21\n2\n97\n0\n75\n0\n76\n1\n",
            "",
        ));
        assert_eq!(l.kind, GeomKind::Polygon);
        let f = &l.feats[0];
        assert_eq!(f.parts.len(), 2);
        let area = |r: &Vec<[f64; 2]>| crate::geojson::signed_area(r);
        assert!((area(&f.parts[0]).abs() - 100.0).abs() < 1e-9);
        assert!((area(&f.parts[1]).abs() - 4.0).abs() < 1e-9);
        // contorno en sentido horario y hueco al revés
        assert!(area(&f.parts[0]) < 0.0 && area(&f.parts[1]) > 0.0);
    }

    #[test]
    fn binary_and_broken_files_are_refused_not_panicked_on() {
        let p = std::env::temp_dir().join(format!("hipso_dxf_bin_{}.dxf", std::process::id()));
        std::fs::write(&p, b"AutoCAD Binary DXF\r\n\x1a\0rest").unwrap();
        assert!(matches!(read_layer(&p), Err(Error::Unsupported(_))));
        std::fs::write(&p, "esto no es\nun dxf\n").unwrap();
        assert!(read_layer(&p).is_err());
        let ok = dxf("0\nLINE\n8\nA\n10\n0\n20\n0\n11\n1\n21\n1\n", "");
        for cut in (0..ok.len()).step_by(5) {
            std::fs::write(&p, &ok[..cut]).unwrap();
            let _ = read_layer(&p);
        }
        // un bloque que se cita a sí mismo no se expande sin fin
        let rec = dxf(
            "0\nINSERT\n8\nA\n2\nB\n10\n0\n20\n0\n",
            "0\nBLOCK\n2\nB\n10\n0\n20\n0\n0\nINSERT\n8\nA\n2\nB\n10\n1\n20\n1\n0\nLINE\n8\nA\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDBLK\n",
        );
        std::fs::write(&p, rec).unwrap();
        let l = read_layer(&p).unwrap();
        assert!(l.feats.len() <= MAX_DEPTH + 1);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn written_layers_read_back_with_their_holes_and_layer_names() {
        let dir = std::env::temp_dir().join(format!("hipso_dxfw_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = VectorData { polygons: true, fields: vec!["Layer".into()], ..Default::default() };
        d.features.push(crate::view::Feature {
            parts: vec![
                vec![[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0], [0.0, 0.0]],
                vec![[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0], [2.0, 2.0]],
            ],
        });
        d.text.push(vec!["parcelas ñ".into()]);
        d.num.push(vec![f64::NAN]);
        let path = dir.join("p.dxf");
        write_vector(&path, &d, GeomKind::Polygon).unwrap();
        let l = read_layer(&path).unwrap();
        assert_eq!(l.kind, GeomKind::Polygon);
        assert_eq!(l.feats.len(), 1);
        assert_eq!(l.feats[0].parts.len(), 2);
        assert!(l.feats[0].props.iter().any(|(k, v)| k == "Layer" && v == "parcelas _"));

        let mut pts = VectorData { points: true, ..Default::default() };
        pts.features.push(crate::view::Feature { parts: vec![vec![[1.5, 2.5]]] });
        pts.text.push(Vec::new());
        pts.num.push(Vec::new());
        write_vector(&path, &pts, GeomKind::Point).unwrap();
        let l = read_layer(&path).unwrap();
        assert_eq!((l.kind, l.feats[0].parts[0][0]), (GeomKind::Point, [1.5, 2.5]));
        std::fs::remove_dir_all(&dir).ok();
    }
}

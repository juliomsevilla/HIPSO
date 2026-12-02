//! Construcción y conversión de capas vectoriales: crear una malla, pasar una tabla con
//! coordenadas a puntos, la envolvente mínima, de polígonos a líneas y de líneas a polígonos,
//! dividir polígonos con líneas, vértices a puntos, quitar huecos y suavizar líneas y contornos.
//!
//! Todas trabajan sobre los datos que tiene el visor ([`VectorData`]: partes de coordenadas y una
//! tabla de atributos como texto y números), de modo que conservan los campos de la capa de
//! origen y escriben una capa nueva. Los polígonos son anillos sueltos: un anillo es un hueco
//! cuando otro lo contiene (véase [`crate::geomops::multipolygon_of`]), sea cual sea el sentido en
//! que se dibujó.
//!
//! De líneas a polígonos y la división de polígonos comparten un mismo poligonizador: las líneas se
//! parten en todos sus cruces, se quitan los cabos sueltos y se recorren las caras del grafo plano
//! que quedan.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use geo::{Contains, Coord, InteriorPoint, Intersects, LineString, Point, Polygon as GPoly};

use crate::geomops::multipolygon_of;
use crate::view::{Feature, GeomKind, VectorData};
use crate::{Error, Result};

type P = [f64; 2];

fn number(t: &str) -> f64 {
    t.trim().parse().unwrap_or(f64::NAN)
}

fn layer(kind: GeomKind, fields: Vec<String>) -> VectorData {
    VectorData {
        points: kind == GeomKind::Point,
        polygons: kind == GeomKind::Polygon,
        fields,
        ..VectorData::default()
    }
}

/// Añade un elemento con sus valores de texto (los números salen de ellos).
fn push(d: &mut VectorData, parts: Vec<Vec<P>>, text: Vec<String>) {
    d.num.push(text.iter().map(|t| number(t)).collect());
    d.text.push(text);
    d.features.push(Feature { parts });
}

fn set_bounds(d: &mut VectorData) {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in d.features.iter().flat_map(|f| f.parts.iter().flatten()) {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    d.bounds = if b[0].is_finite() { b } else { [0.0; 4] };
}

/// La capa con los mismos campos y tipos que `d` y ningún elemento.
fn like(d: &VectorData, kind: GeomKind) -> VectorData {
    let mut out = layer(kind, d.fields.clone());
    out.types = d.types.clone();
    out
}

fn closed(mut ring: Vec<P>) -> Vec<P> {
    if ring.first() != ring.last()
        && let Some(f) = ring.first().copied()
    {
        ring.push(f);
    }
    ring
}

fn ring_area(r: &[P]) -> f64 {
    let n = r.len();
    (0..n)
        .map(|i| {
            let (a, b) = (r[i], r[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn coords(l: &LineString<f64>) -> Vec<P> {
    l.0.iter().map(|c| [c.x, c.y]).collect()
}

fn bbox_of(parts: &[Vec<P>]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in parts.iter().flatten() {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    b
}

fn line(r: &[P]) -> LineString<f64> {
    LineString::new(r.iter().map(|p| Coord { x: p[0], y: p[1] }).collect())
}

/// La forma de las celdas de una malla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridShape {
    /// Rectángulos (cuadrados si no se da otra altura).
    Square,
    /// Hexágonos con una punta hacia el norte, sin huecos entre ellos.
    Hexagon,
    /// Hexágonos con un lado plano hacia el norte, como los de QGIS: las columnas impares van media
    /// celda más abajo.
    HexagonFlat,
}

#[derive(Clone, Copy, Debug)]
pub struct GridOpts {
    pub shape: GridShape,
    /// Lado del rectángulo (ancho) o distancia entre los centros de hexágonos vecinos de una fila
    /// (la anchura del hexágono de lado a lado).
    pub cell: f64,
    /// Altura del rectángulo; sin ella, la misma que el ancho. No cuenta en los hexágonos.
    pub cell_y: Option<f64>,
    /// Con una capa de recorte: conservar las celdas que la tocan, en lugar de las de centro dentro.
    pub touch: bool,
}

/// Cuántas celdas admite una malla: de ahí en adelante no cabe en la tabla ni en el mapa.
pub const MAX_GRID_CELLS: usize = 5_000_000;

struct Lattice {
    shape: GridShape,
    x0: f64,
    y_top: f64,
    dx: f64,
    dy: f64,
    rows: usize,
    cols: usize,
}

impl Lattice {
    /// La anchura del hexágono es `dx`; su lado, `dx / √3`.
    fn side(&self) -> f64 {
        self.dx / 3f64.sqrt()
    }

    fn centre(&self, r: usize, c: usize) -> P {
        match self.shape {
            GridShape::Square => [
                self.x0 + (c as f64 + 0.5) * self.dx,
                self.y_top - (r as f64 + 0.5) * self.dy,
            ],
            // las filas impares van media celda a la izquierda: así la malla cubre el borde oeste
            GridShape::Hexagon => [
                self.x0 + self.dx / 2.0 + c as f64 * self.dx - (r % 2) as f64 * self.dx / 2.0,
                // la primera fila queda con su centro media arista bajo el borde norte, de modo
                // que la malla coincide con la de las herramientas de uso general
                self.y_top - self.side() / 2.0 - r as f64 * 1.5 * self.side(),
            ],
            // con el lado plano arriba, la celda mide `dx` de alto y las columnas van de a 1,5 lados;
            // las impares bajan media celda
            GridShape::HexagonFlat => [
                self.x0 + self.side() + c as f64 * 1.5 * self.side(),
                self.y_top - self.dx / 2.0 - r as f64 * self.dx - (c % 2) as f64 * self.dx / 2.0,
            ],
        }
    }

    fn ring(&self, r: usize, c: usize) -> Vec<P> {
        let [cx, cy] = self.centre(r, c);
        match self.shape {
            GridShape::Square => {
                let (hx, hy) = (self.dx / 2.0, self.dy / 2.0);
                vec![[cx - hx, cy - hy], [cx + hx, cy - hy], [cx + hx, cy + hy], [cx - hx, cy + hy], [cx - hx, cy - hy]]
            }
            GridShape::Hexagon => {
                let a = self.side();
                (0..=6)
                    .map(|k| {
                        let t = (30.0 + 60.0 * (k % 6) as f64).to_radians();
                        [cx + a * t.cos(), cy + a * t.sin()]
                    })
                    .collect()
            }
            // empezando por el vértice oeste y siguiendo las agujas del reloj
            GridShape::HexagonFlat => {
                let a = self.side();
                (0..=6)
                    .map(|k| {
                        let t = (180.0 - 60.0 * (k % 6) as f64).to_radians();
                        [cx + a * t.cos(), cy + a * t.sin()]
                    })
                    .collect()
            }
        }
    }

    /// Las celdas (fila, columna) que pueden tocar una caja.
    fn in_box(&self, b: [f64; 4]) -> Vec<(usize, usize)> {
        let (r0, r1, c0, c1) = match self.shape {
            GridShape::Square => (
                ((self.y_top - b[3]) / self.dy).floor() as i64 - 1,
                ((self.y_top - b[1]) / self.dy).ceil() as i64 + 1,
                ((b[0] - self.x0) / self.dx).floor() as i64 - 1,
                ((b[2] - self.x0) / self.dx).ceil() as i64 + 1,
            ),
            GridShape::Hexagon => {
                let step = 1.5 * self.side();
                (
                    ((self.y_top - b[3]) / step).floor() as i64 - 2,
                    ((self.y_top - b[1]) / step).ceil() as i64 + 1,
                    ((b[0] - self.x0) / self.dx).floor() as i64 - 2,
                    ((b[2] - self.x0) / self.dx).ceil() as i64 + 1,
                )
            }
            GridShape::HexagonFlat => {
                let step = 1.5 * self.side();
                (
                    ((self.y_top - b[3]) / self.dx).floor() as i64 - 2,
                    ((self.y_top - b[1]) / self.dx).ceil() as i64 + 1,
                    ((b[0] - self.x0) / step).floor() as i64 - 2,
                    ((b[2] - self.x0) / step).ceil() as i64 + 1,
                )
            }
        };
        let (r0, r1) = (r0.max(0), r1.min(self.rows as i64 - 1));
        let (c0, c1) = (c0.max(0), c1.min(self.cols as i64 - 1));
        let mut v = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                v.push((r as usize, c as usize));
            }
        }
        v
    }
}

/// Una malla de celdas que cubre una extensión `[xmin, ymin, xmax, ymax]`, con los campos `ID`,
/// `COLUMNA`, `FILA` (desde el norte y el oeste) y `X`, `Y` del centro de cada celda. Con una capa
/// de polígonos de recorte, solo las celdas cuyo centro cae dentro de alguno (o, con `touch`, las
/// que lo tocan). Los hexágonos se alternan por filas (o por columnas, con el lado plano arriba) para
/// que no queden huecos.
pub fn make_grid(extent: [f64; 4], o: &GridOpts, clip: Option<&VectorData>) -> Result<VectorData> {
    if !(o.cell > 0.0) || o.cell_y.is_some_and(|y| !(y > 0.0)) {
        return Err(Error::Param("el tamaño de la celda de la malla debe ser positivo".into()));
    }
    if !(extent[2] > extent[0]) || !(extent[3] > extent[1]) || extent.iter().any(|v| !v.is_finite()) {
        return Err(Error::Param("la extensión de la malla no tiene área".into()));
    }
    let dy = if o.shape == GridShape::Square { o.cell_y.unwrap_or(o.cell) } else { o.cell };
    let (w, h) = (extent[2] - extent[0], extent[3] - extent[1]);
    let (rows, cols) = match o.shape {
        GridShape::Square => ((h / dy).ceil().max(1.0), (w / o.cell).ceil().max(1.0)),
        GridShape::Hexagon => {
            let a = o.cell / 3f64.sqrt();
            // filas hasta que el vértice sur de la última pase del borde sur; columnas hasta que
            // la última de las filas desplazadas pase del borde este
            ((h / (1.5 * a)).ceil().max(1.0), (w / o.cell + 0.5).ceil().max(1.0))
        }
        // las columnas hasta que el vértice oeste de la última pase del borde este
        GridShape::HexagonFlat => ((h / o.cell).ceil().max(1.0), (w / (1.5 * o.cell / 3f64.sqrt())).ceil().max(1.0)),
    };
    if rows * cols > MAX_GRID_CELLS as f64 {
        return Err(Error::Param(format!(
            "la malla tendría {:.0} celdas y el máximo es {MAX_GRID_CELLS}: usa celdas mayores o una extensión menor",
            rows * cols
        )));
    }
    let lat = Lattice {
        shape: o.shape,
        x0: extent[0],
        y_top: extent[3],
        dx: o.cell,
        dy,
        rows: rows as usize,
        cols: cols as usize,
    };
    // qué celdas se quedan: todas, o las que el recorte conserva
    let wanted: Option<Vec<(usize, usize)>> = match clip {
        None => None,
        Some(c) => {
            if !c.polygons {
                return Err(Error::Param("la capa de recorte de la malla debe ser de polígonos".into()));
            }
            let mut keep: HashSet<(usize, usize)> = HashSet::new();
            for f in &c.features {
                let b = bbox_of(&f.parts);
                if !b[0].is_finite() {
                    continue;
                }
                let mp = multipolygon_of(&f.parts);
                let poly = crate::vector::Polygon::new(f.parts.clone());
                for (r, col) in lat.in_box(b) {
                    if keep.contains(&(r, col)) {
                        continue;
                    }
                    let hit = if o.touch {
                        GPoly::new(line(&lat.ring(r, col)), vec![]).intersects(&mp)
                    } else {
                        let [x, y] = lat.centre(r, col);
                        poly.contains_exact(x, y)
                    };
                    if hit {
                        keep.insert((r, col));
                    }
                }
            }
            let mut v: Vec<_> = keep.into_iter().collect();
            v.sort_unstable();
            Some(v)
        }
    };
    let all = || (0..lat.rows).flat_map(|r| (0..lat.cols).map(move |c| (r, c)));
    let cells: Vec<(usize, usize)> = wanted.unwrap_or_else(|| all().collect());
    let mut out = layer(
        GeomKind::Polygon,
        ["ID", "COLUMNA", "FILA", "X", "Y"].iter().map(|s| (*s).to_string()).collect(),
    );
    for (n, (r, c)) in cells.iter().enumerate() {
        let [x, y] = lat.centre(*r, *c);
        push(
            &mut out,
            vec![lat.ring(*r, *c)],
            vec![
                (n + 1).to_string(),
                (c + 1).to_string(),
                (r + 1).to_string(),
                format!("{x:.3}"),
                format!("{y:.3}"),
            ],
        );
    }
    if out.features.is_empty() {
        return Err(Error::Param("ninguna celda de la malla cae en la capa de recorte".into()));
    }
    set_bounds(&mut out);
    Ok(out)
}

/// Los nombres de columna que se toman por la X y por la Y, sin distinguir mayúsculas.
const X_NAMES: [&str; 11] = [
    "x", "coord_x", "coordx", "x_coord", "xcoord", "este", "easting", "lon", "long", "longitude", "longitud",
];
const Y_NAMES: [&str; 11] = [
    "y", "coord_y", "coordy", "y_coord", "ycoord", "norte", "northing", "lat", "latitude", "latitud", "ny",
];

/// Un nombre de columna sin mayúsculas ni signos: `X_UTM` y `x utm` son `xutm`.
fn squash(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Si la columna lleva la X (`axis` = `x`) o la Y: los nombres habituales, y los que añaden el
/// sistema o la palabra coordenada (`X_UTM`, `UTM_X`, `X_ETRS89`, `Coord_X`).
fn is_axis(name: &str, axis: char, plain: &[&str]) -> bool {
    const TAILS: [&str; 8] = ["utm", "etrs89", "etrs", "wgs84", "ed50", "m", "metros", "coordenada"];
    let n = squash(name);
    let a = axis.to_string();
    plain.iter().any(|p| squash(p) == n)
        || n.strip_prefix(&a).is_some_and(|r| TAILS.contains(&r))
        || n.strip_suffix(&a).is_some_and(|r| ["utm", "coord", "coordenada", "etrs89", "geo"].contains(&r))
}

/// Grados, minutos y segundos (`40º25'30,5"N`, `3° 42' 13.9" W`, `40 25 30.5 S`) como grados decimales:
/// el hemisferio S u O (W) cambia el signo.
fn degrees_minutes_seconds(t: &str) -> Option<f64> {
    let up = t.trim().to_uppercase();
    let hemi = up.chars().rev().find(|c| c.is_alphabetic());
    if matches!(hemi, Some(h) if !"NSEWO".contains(h)) {
        return None;
    }
    let mut nums = Vec::new();
    let mut cur = String::new();
    for c in up.chars() {
        if c.is_ascii_digit() || c == '.' {
            cur.push(c);
        } else if c == ',' && !cur.is_empty() {
            cur.push('.');
        } else if !cur.is_empty() {
            nums.push(cur.parse::<f64>().ok()?);
            cur.clear();
        }
    }
    if !cur.is_empty() {
        nums.push(cur.parse().ok()?);
    }
    if nums.is_empty() || nums.len() > 3 {
        return None;
    }
    let deg = nums.iter().zip([1.0, 60.0, 3600.0]).map(|(v, d)| v / d).sum::<f64>();
    let negative = up.trim_start().starts_with('-') || matches!(hemi, Some('S' | 'W' | 'O'));
    Some(if negative { -deg } else { deg })
}

/// Una coordenada con coma o punto decimal; con las dos (`1.234,5`), la última es la decimal.
/// También se leen los grados, minutos y segundos.
fn coordinate(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    let marked = t.chars().any(|c| matches!(c, 'º' | '°' | '\'' | '"' | '′' | '″'))
        || t.chars().last().is_some_and(|c| "NSEWOnsewo".contains(c))
        || t.split_whitespace().count() > 1;
    if marked {
        return degrees_minutes_seconds(t);
    }
    let v: f64 = match (t.rfind(','), t.rfind('.')) {
        (Some(c), Some(p)) if c > p => t.replace('.', "").replace(',', ".").parse().ok()?,
        (Some(_), Some(_)) => t.replace(',', "").parse().ok()?,
        (Some(_), None) => t.replace(',', ".").parse().ok()?,
        _ => t.parse().ok()?,
    };
    v.is_finite().then_some(v)
}

pub struct TablePoints {
    pub data: VectorData,
    /// Las columnas que dieron la X y la Y.
    pub x: String,
    pub y: String,
    /// Filas que se dejan fuera por no tener las dos coordenadas.
    pub skipped: usize,
}

/// Lo que delata unas coordenadas que no caben en el sistema que se dice, p. ej. una X que vale
/// 4 474 000 en UTM (es un norte) o una latitud mayor de 90°. `None` si parecen razonables.
pub fn coordinate_problem(epsg: Option<u16>, bounds: [f64; 4]) -> Option<String> {
    let epsg = epsg?;
    let swapped = |hint: bool| {
        if hint {
            " ¿Están cambiadas la X y la Y? Indica con --x y --y la columna del este y la del norte."
        } else {
            ""
        }
    };
    if crate::crs::is_geographic(epsg) {
        if bounds[0].abs() > 180.0 || bounds[2].abs() > 180.0 || bounds[1].abs() > 90.0 || bounds[3].abs() > 90.0 {
            let hint = bounds[1].abs() <= 180.0 && bounds[3].abs() <= 180.0 && bounds[0].abs() <= 90.0 && bounds[2].abs() <= 90.0;
            return Some(format!(
                "las coordenadas ({:.5} a {:.5} en X, {:.5} a {:.5} en Y) no caben en grados (EPSG:{epsg}).{}",
                bounds[0], bounds[2], bounds[1], bounds[3], swapped(hint)
            ));
        }
        return None;
    }
    let utm = (25828..=25838).contains(&epsg)
        || (32601..=32660).contains(&epsg)
        || (32701..=32760).contains(&epsg)
        || (23028..=23031).contains(&epsg);
    // un este UTM cabe en ±1 000 000 m aun en un huso extendido; un norte es el que pasa de eso
    if utm && (bounds[0].abs() > 2_000_000.0 || bounds[2].abs() > 2_000_000.0) {
        let hint = bounds[1].abs() <= 2_000_000.0 && bounds[3].abs() <= 2_000_000.0;
        return Some(format!(
            "la X llega a {:.2}, que no es un este UTM válido (EPSG:{epsg}).{}",
            bounds[0].abs().max(bounds[2].abs()),
            swapped(hint)
        ));
    }
    None
}

/// Una tabla (CSV, texto o Excel) como capa de puntos: cada fila con su X y su Y es un punto con
/// todas las columnas como atributos. Las columnas de coordenadas se dan por su nombre o, si no, se
/// buscan entre los habituales (`x`, `este`, `lon`…; `y`, `norte`, `lat`…). Admiten coma o punto
/// decimal. El sistema de coordenadas no lo dice la tabla: lo pone quien la usa.
pub fn table_to_points(path: &Path, x: Option<&str>, y: Option<&str>) -> Result<TablePoints> {
    let d = crate::view::read_table(path)?;
    let find = |wanted: Option<&str>, names: &[&str], what: &str| -> Result<usize> {
        let norm = |s: &str| s.trim().to_lowercase();
        let hit = match wanted {
            Some(w) => d.fields.iter().position(|f| norm(f) == norm(w)),
            None => d.fields.iter().position(|f| is_axis(f, if what == "la X" { 'x' } else { 'y' }, names)),
        };
        hit.ok_or_else(|| {
            Error::Param(format!(
                "no encuentro la columna de {what} en «{}»: indícala con --{}. Columnas: {}",
                path.display(),
                if what == "la X" { "x" } else { "y" },
                d.fields.join(", ")
            ))
        })
    };
    let (cx, cy) = (find(x, &X_NAMES, "la X")?, find(y, &Y_NAMES, "la Y")?);
    if cx == cy {
        return Err(Error::Param("la X y la Y no pueden ser la misma columna".into()));
    }
    let mut out = like(&d, GeomKind::Point);
    let mut skipped = 0;
    for (i, row) in d.text.iter().enumerate() {
        match (
            row.get(cx).and_then(|t| coordinate(t)),
            row.get(cy).and_then(|t| coordinate(t)),
        ) {
            (Some(px), Some(py)) => {
                out.features.push(Feature { parts: vec![vec![[px, py]]] });
                out.text.push(row.clone());
                out.num.push(d.num[i].clone());
            }
            _ => skipped += 1,
        }
    }
    if out.features.is_empty() {
        return Err(Error::Param(format!(
            "ninguna fila de «{}» tiene coordenadas válidas en «{}» y «{}»",
            path.display(),
            d.fields[cx],
            d.fields[cy]
        )));
    }
    set_bounds(&mut out);
    Ok(TablePoints {
        x: d.fields[cx].clone(),
        y: d.fields[cy].clone(),
        data: out,
        skipped,
    })
}

/// Qué envolvente se calcula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// El polígono convexo más pequeño que contiene los puntos.
    Hull,
    /// El rectángulo girado de menor área.
    Rectangle,
    /// El círculo más pequeño.
    Circle,
    /// El rectángulo alineado con los ejes (la caja).
    Envelope,
}

/// El círculo mínimo que contiene los puntos (algoritmo incremental aleatorizado de Welzl, con un
/// orden fijo): centro y radio.
fn min_circle(points: &[P]) -> Option<(P, f64)> {
    let mut p: Vec<P> = points.to_vec();
    if p.is_empty() {
        return None;
    }
    // un orden mezclado y repetible: el esperado lineal del algoritmo sin depender del azar
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for i in (1..p.len()).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        p.swap(i, (seed >> 33) as usize % (i + 1));
    }
    let dist = |a: &P, b: &P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let from2 = |a: &P, b: &P| ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], dist(a, b) / 2.0);
    let from3 = |a: &P, b: &P, c: &P| -> ([f64; 2], f64) {
        let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
        let d = 2.0 * (bx * cy - by * cx);
        if d.abs() < 1e-18 {
            // alineados: el círculo de los dos más lejanos
            let mut best = from2(a, b);
            for (u, v) in [(a, c), (b, c)] {
                let t = from2(u, v);
                if t.1 > best.1 {
                    best = t;
                }
            }
            return best;
        }
        let ux = (cy * (bx * bx + by * by) - by * (cx * cx + cy * cy)) / d;
        let uy = (bx * (cx * cx + cy * cy) - cx * (bx * bx + by * by)) / d;
        ([a[0] + ux, a[1] + uy], ux.hypot(uy))
    };
    let (mut c, mut r) = (p[0], 0.0);
    let inside = |c: &P, r: f64, q: &P| dist(c, q) <= r * (1.0 + 1e-12) + 1e-12;
    for i in 1..p.len() {
        if inside(&c, r, &p[i]) {
            continue;
        }
        (c, r) = (p[i], 0.0);
        for j in 0..i {
            if inside(&c, r, &p[j]) {
                continue;
            }
            (c, r) = from2(&p[i], &p[j]);
            for k in 0..j {
                if !inside(&c, r, &p[k]) {
                    (c, r) = from3(&p[i], &p[j], &p[k]);
                }
            }
        }
    }
    Some((c, r))
}

/// El anillo de la envolvente de unos puntos, o `None` si degenera (menos de tres puntos
/// distintos para la convexa y el rectángulo, ninguna extensión para la caja y el círculo).
fn bound_ring(points: &[P], shape: Bound) -> Option<Vec<P>> {
    if points.is_empty() {
        return None;
    }
    match shape {
        Bound::Hull => {
            let h = crate::shapemetrics::convex_hull(points);
            (h.len() >= 3).then(|| closed(h))
        }
        Bound::Rectangle => {
            crate::shapemetrics::min_rectangle_corners(points).map(|(c, _, _)| closed(c.to_vec()))
        }
        Bound::Envelope => {
            let b = bbox_of(&[points.to_vec()]);
            (b[2] > b[0] && b[3] > b[1])
                .then(|| vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]], [b[0], b[1]]])
        }
        Bound::Circle => {
            let hull = crate::shapemetrics::convex_hull(points);
            let (c, r) = min_circle(if hull.len() >= 2 { &hull } else { points })?;
            (r > 0.0).then(|| {
                (0..=128)
                    .map(|k| {
                        let t = std::f64::consts::TAU * (k % 128) as f64 / 128.0;
                        [c[0] + r * t.cos(), c[1] + r * t.sin()]
                    })
                    .collect()
            })
        }
    }
}

/// La envolvente mínima de una capa (cualquier tipo): una para toda ella, con el número de
/// elementos y el área, o una por elemento, con sus atributos. Los elementos que no tienen
/// envolvente (un punto suelto, o tres puntos alineados) se dejan fuera. Devuelve la capa y
/// cuántos elementos faltan.
pub fn bounding(d: &VectorData, shape: Bound, by_feature: bool) -> Result<(VectorData, usize)> {
    if by_feature {
        let mut out = like(d, GeomKind::Polygon);
        let mut left_out = 0;
        for (i, f) in d.features.iter().enumerate() {
            let pts: Vec<P> = f.parts.iter().flatten().copied().collect();
            match bound_ring(&pts, shape) {
                Some(r) => {
                    out.features.push(Feature { parts: vec![r] });
                    out.text.push(d.text[i].clone());
                    out.num.push(d.num[i].clone());
                }
                None => left_out += 1,
            }
        }
        if out.features.is_empty() {
            return Err(Error::Param("ningún elemento tiene envolvente".into()));
        }
        set_bounds(&mut out);
        return Ok((out, left_out));
    }
    let pts: Vec<P> = d.features.iter().flat_map(|f| f.parts.iter().flatten()).copied().collect();
    let ring = bound_ring(&pts, shape).ok_or_else(|| Error::Param("la capa no tiene extensión suficiente para una envolvente".into()))?;
    let mut out = layer(GeomKind::Polygon, vec!["N".into(), "AREA_M2".into()]);
    let area = ring_area(&ring).abs();
    push(&mut out, vec![ring], vec![d.features.len().to_string(), format!("{area:.2}")]);
    set_bounds(&mut out);
    Ok((out, 0))
}

/// Los contornos de una capa de polígonos como líneas: cada anillo es una línea cerrada, con los
/// atributos de su polígono y el campo `HUECO` (0 el contorno exterior, 1 el de un hueco).
pub fn polygons_to_lines(d: &VectorData) -> Result<VectorData> {
    if !d.polygons {
        return Err(Error::Param("la capa de entrada debe ser de polígonos".into()));
    }
    let mut fields = d.fields.clone();
    fields.push("HUECO".into());
    let mut out = layer(GeomKind::Line, fields);
    out.types = d.types.clone();
    for (i, f) in d.features.iter().enumerate() {
        for gp in multipolygon_of(&f.parts).0 {
            let mut rings = vec![(closed(coords(gp.exterior())), "0")];
            rings.extend(gp.interiors().iter().map(|h| (closed(coords(h)), "1")));
            for (ring, hole) in rings {
                let mut text = d.text[i].clone();
                text.resize(d.fields.len(), String::new());
                text.push(hole.to_string());
                push(&mut out, vec![ring], text);
            }
        }
    }
    set_bounds(&mut out);
    Ok(out)
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// La posición (de 0 a 1) del punto de `c`–`d` más cercano a `e` y su distancia a él.
fn along(e: P, c: P, d: P) -> (f64, f64) {
    let s = sub(d, c);
    let ls2 = dot(s, s);
    let u = if ls2 > 0.0 { (dot(sub(e, c), s) / ls2).clamp(0.0, 1.0) } else { 0.0 };
    let q = [c[0] + u * s[0], c[1] + u * s[1]];
    (u, (e[0] - q[0]).hypot(e[1] - q[1]))
}

/// Los puntos donde se cortan o se tocan dos segmentos, con su posición (de 0 a 1) en cada uno.
/// Un cruce a menos de `tol` de un extremo se toma en el extremo, de modo que los dos segmentos se
/// parten en el mismo punto. Además, un extremo de un segmento que queda a menos de `tol` del otro
/// parte a este en el extremo: así dos bordes casi coincidentes (los de dos parcelas vecinas
/// dibujadas por separado, que difieren en milímetros) acaban con los mismos nodos y no dejan una
/// cuña estrecha entre ellos.
fn touches(a: P, b: P, c: P, d: P, tol: f64) -> Vec<(f64, f64, P)> {
    let (r, s) = (sub(b, a), sub(d, c));
    let (lr, ls) = (r[0].hypot(r[1]), s[0].hypot(s[1]));
    if lr == 0.0 || ls == 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let denom = cross(r, s);
    if denom.abs() > 1e-12 * lr * ls {
        let qp = sub(c, a);
        let (t, u) = (cross(qp, s) / denom, cross(qp, r) / denom);
        let (et, eu) = (tol / lr, tol / ls);
        if t >= -et && t <= 1.0 + et && u >= -eu && u <= 1.0 + eu {
            let point = if t <= et {
                a
            } else if t >= 1.0 - et {
                b
            } else if u <= eu {
                c
            } else if u >= 1.0 - eu {
                d
            } else {
                [a[0] + t * r[0], a[1] + t * r[1]]
            };
            out.push((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0), point));
        }
    }
    // los extremos de cada uno que caen sobre el otro (cubre los alineados y los casi alineados)
    for (e, t) in [(a, 0.0), (b, 1.0)] {
        let (u, dist) = along(e, c, d);
        if dist <= tol {
            out.push((t, u, e));
        }
    }
    for (e, u) in [(c, 0.0), (d, 1.0)] {
        let (t, dist) = along(e, a, b);
        if dist <= tol {
            out.push((t, u, e));
        }
    }
    out
}

/// Parte los segmentos en todos sus cruces y contactos (con una rejilla para no comparar cada par).
fn node(segs: &[(P, P)], tol: f64) -> Vec<(P, P)> {
    let n = segs.len();
    if n == 0 {
        return Vec::new();
    }
    let mut all = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (a, b) in segs {
        for p in [a, b] {
            all = [all[0].min(p[0]), all[1].min(p[1]), all[2].max(p[0]), all[3].max(p[1])];
        }
    }
    let cs = (((all[2] - all[0]) * (all[3] - all[1]) / n as f64).sqrt())
        .max((all[2] - all[0]).max(all[3] - all[1]) / 4096.0)
        .max(tol * 10.0);
    let cell = |v: f64, o: f64| ((v - o) / cs).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        for cx in cell(x0 - tol, all[0])..=cell(x1 + tol, all[0]) {
            for cy in cell(y0 - tol, all[1])..=cell(y1 + tol, all[1]) {
                grid.entry((cx, cy)).or_default().push(i as u32);
            }
        }
    }
    let mut splits: Vec<Vec<(f64, P)>> = vec![Vec::new(); n];
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    for ids in grid.values() {
        for (k, &i) in ids.iter().enumerate() {
            for &j in &ids[k + 1..] {
                let key = (i.min(j), i.max(j));
                if !seen.insert(key) {
                    continue;
                }
                let ((a, b), (c, d)) = (segs[key.0 as usize], segs[key.1 as usize]);
                for (t, u, p) in touches(a, b, c, d, tol) {
                    splits[key.0 as usize].push((t, p));
                    splits[key.1 as usize].push((u, p));
                }
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for (i, (a, b)) in segs.iter().enumerate() {
        let mut v = std::mem::take(&mut splits[i]);
        v.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut prev = *a;
        for (_, p) in v.into_iter().chain([(1.0, *b)]) {
            if (p[0] - prev[0]).hypot(p[1] - prev[1]) > tol {
                out.push((prev, p));
                prev = p;
            }
        }
    }
    out
}

fn in_ring(ring: &[P], p: P) -> bool {
    let mut inside = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Los polígonos que forman unas líneas: se parten en sus cruces, se quitan los cabos sueltos y
/// cada recinto cerrado que queda es un polígono (con sus huecos, si dentro hay otro grupo de
/// líneas sin tocarlo). `tol` es la distancia por debajo de la cual dos puntos son el mismo.
/// Devuelve, por polígono, sus anillos cerrados: el exterior primero.
pub(crate) fn polygonize(lines: &[Vec<P>], tol: f64) -> Vec<Vec<Vec<P>>> {
    let mut segs: Vec<(P, P)> = Vec::new();
    for l in lines {
        for w in l.windows(2) {
            if w[0] != w[1] {
                segs.push((w[0], w[1]));
            }
        }
    }
    let noded = node(&segs, tol);
    // los nodos: puntos a menos de `tol` son uno. Se busca en las nueve celdas de alrededor, no solo
    // en la propia, para que dos puntos juntos que caen a lados distintos del límite de una celda
    // (un anillo cuyo último punto difiere una décima de milímetro del primero) sigan siendo uno
    let mut buckets: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    let mut pos: Vec<P> = Vec::new();
    let mut id_of = |p: P| -> u32 {
        let (cx, cy) = ((p[0] / tol).floor() as i64, (p[1] / tol).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = buckets.get(&(cx + dx, cy + dy)) {
                    for &i in v {
                        let q = pos[i as usize];
                        if (q[0] - p[0]).hypot(q[1] - p[1]) <= tol {
                            return i;
                        }
                    }
                }
            }
        }
        pos.push(p);
        let id = (pos.len() - 1) as u32;
        buckets.entry((cx, cy)).or_default().push(id);
        id
    };
    let mut edges: HashSet<(u32, u32)> = HashSet::new();
    for (a, b) in &noded {
        let (u, v) = (id_of(*a), id_of(*b));
        if u != v {
            edges.insert((u.min(v), u.max(v)));
        }
    }
    let n = pos.len();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(u, v) in &edges {
        adj[u as usize].push(v);
        adj[v as usize].push(u);
    }
    // sin cabos sueltos: se quitan los nodos de grado 1 hasta que no queden
    let mut stack: Vec<u32> = (0..n as u32).filter(|&i| adj[i as usize].len() == 1).collect();
    while let Some(u) = stack.pop() {
        if adj[u as usize].len() != 1 {
            continue;
        }
        let v = adj[u as usize][0];
        adj[u as usize].clear();
        adj[v as usize].retain(|&w| w != u);
        if adj[v as usize].len() == 1 {
            stack.push(v);
        }
    }
    // en cada nodo, los vecinos por ángulo creciente
    for (u, a) in adj.iter_mut().enumerate() {
        let o = pos[u];
        let angle = |v: u32| (pos[v as usize][1] - o[1]).atan2(pos[v as usize][0] - o[0]);
        a.sort_by(|&x, &y| angle(x).total_cmp(&angle(y)));
    }
    // componente de cada nodo, para no confundir un grupo con sus propios recintos
    let mut comp: Vec<u32> = (0..n as u32).collect();
    fn root(c: &mut [u32], mut i: u32) -> u32 {
        while c[i as usize] != i {
            c[i as usize] = c[c[i as usize] as usize];
            i = c[i as usize];
        }
        i
    }
    for (u, a) in adj.iter().enumerate() {
        for &v in a {
            let (ru, rv) = (root(&mut comp, u as u32), root(&mut comp, v));
            comp[ru as usize] = rv;
        }
    }
    // los recorridos de cada arista dirigida: la cara a su izquierda
    let mut done: HashSet<(u32, u32)> = HashSet::new();
    let mut faces: Vec<(Vec<P>, f64, u32)> = Vec::new();
    for u0 in 0..n as u32 {
        for &v0 in &adj[u0 as usize] {
            if done.contains(&(u0, v0)) {
                continue;
            }
            let (mut u, mut v) = (u0, v0);
            let mut ring: Vec<P> = Vec::new();
            for _ in 0..=edges.len() * 2 {
                done.insert((u, v));
                ring.push(pos[u as usize]);
                let a = &adj[v as usize];
                let Some(k) = a.iter().position(|&w| w == u) else { break };
                let w = a[(k + a.len() - 1) % a.len()];
                (u, v) = (v, w);
                if (u, v) == (u0, v0) {
                    break;
                }
            }
            if ring.len() >= 3 {
                let area = ring_area(&ring);
                if area.abs() > tol * tol {
                    let c = root(&mut comp, u0);
                    faces.push((closed(ring), area, c));
                }
            }
        }
    }
    // las caras de área positiva son recintos; las negativas, el contorno exterior de cada grupo,
    // que es un hueco del recinto más pequeño de otro grupo que lo contenga
    let inner: Vec<usize> = (0..faces.len()).filter(|&i| faces[i].1 > 0.0).collect();
    let mut out: Vec<Vec<Vec<P>>> = inner.iter().map(|&i| vec![faces[i].0.clone()]).collect();
    for f in faces.iter().filter(|f| f.1 < 0.0) {
        let probe = f.0[0];
        let mut best: Option<(usize, f64)> = None;
        for (k, &i) in inner.iter().enumerate() {
            let g = &faces[i];
            if g.2 == f.2 {
                continue;
            }
            if in_ring(&g.0, probe) && best.is_none_or(|b| g.1 < b.1) {
                best = Some((k, g.1));
            }
        }
        if let Some((k, _)) = best {
            out[k].push(f.0.clone());
        }
    }
    // con el convenio del resto del programa (el del shapefile): el exterior a derechas y los
    // huecos a izquierdas; de otro modo, un escritor toma el hueco por otro polígono
    out.into_iter().map(crate::geojson::orient_rings).collect()
}

/// Los polígonos que forman las líneas de una capa. Los atributos de las líneas no pasan a los
/// polígonos (un recinto lo forman varias): la capa nueva tiene `ID` y `AREA_M2`. Devuelve también
/// cuántas líneas se usaron.
pub fn lines_to_polygons(d: &VectorData, tol: f64) -> Result<VectorData> {
    if d.polygons || d.points {
        return Err(Error::Param("la capa de entrada debe ser de líneas".into()));
    }
    if !(tol > 0.0) {
        return Err(Error::Param("la tolerancia debe ser positiva".into()));
    }
    let lines: Vec<Vec<P>> = d.features.iter().flat_map(|f| f.parts.iter().cloned()).collect();
    let polys = polygonize(&lines, tol);
    if polys.is_empty() {
        return Err(Error::Param("las líneas no cierran ningún recinto".into()));
    }
    let mut out = layer(GeomKind::Polygon, vec!["ID".into(), "AREA_M2".into()]);
    for (i, rings) in polys.into_iter().enumerate() {
        let area = ring_area(&rings[0]).abs() - rings[1..].iter().map(|r| ring_area(r).abs()).sum::<f64>();
        push(&mut out, rings, vec![(i + 1).to_string(), format!("{area:.2}")]);
    }
    set_bounds(&mut out);
    Ok(out)
}

pub struct Split {
    pub data: VectorData,
    /// Polígonos que alguna línea partió.
    pub divided: usize,
}

/// Divide cada polígono de `polys` por donde lo cruzan las líneas de `lines`: cada trozo es un
/// elemento nuevo con los atributos del polígono y el campo `PARTE` (1 a n dentro de su polígono).
/// Una línea que no llega a cruzar el polígono de lado a lado (un cabo) no lo divide, y un
/// polígono que ninguna línea cruza se queda entero. Los huecos del polígono siguen siéndolo.
pub fn split_polygons(polys: &VectorData, lines: &VectorData, tol: f64) -> Result<Split> {
    if !polys.polygons {
        return Err(Error::Param("la capa que se divide debe ser de polígonos".into()));
    }
    if lines.polygons || lines.points {
        return Err(Error::Param("la capa con la que se divide debe ser de líneas".into()));
    }
    if !(tol > 0.0) {
        return Err(Error::Param("la tolerancia debe ser positiva".into()));
    }
    let all_lines: Vec<(Vec<P>, [f64; 4])> = lines
        .features
        .iter()
        .flat_map(|f| f.parts.iter())
        .map(|l| (l.clone(), bbox_of(std::slice::from_ref(l))))
        .collect();
    let mut fields = polys.fields.clone();
    fields.push("PARTE".into());
    let mut out = layer(GeomKind::Polygon, fields);
    out.types = polys.types.clone();
    let mut divided = 0;
    for (i, f) in polys.features.iter().enumerate() {
        let b = bbox_of(&f.parts);
        // las líneas se aplican una a una, cada una a todos los trozos que ya hay, como hacen los
        // programas de SIG al dividir con líneas: una línea parte un trozo si lo cruza de lado a
        // lado, y dos líneas que solo juntas encerrarían un recinto no lo parten
        let mut pieces: Vec<Vec<Vec<P>>> = vec![f.parts.iter().map(|r| closed(r.clone())).collect()];
        for (l, lb) in all_lines.iter().filter(|(_, lb)| lb[0] <= b[2] && lb[2] >= b[0] && lb[1] <= b[3] && lb[3] >= b[1]) {
            let mut next: Vec<Vec<Vec<P>>> = Vec::with_capacity(pieces.len() + 1);
            for piece in pieces {
                let pb = bbox_of(&piece);
                if !(lb[0] <= pb[2] && lb[2] >= pb[0] && lb[1] <= pb[3] && lb[3] >= pb[1]) {
                    next.push(piece);
                    continue;
                }
                let mp = multipolygon_of(&piece);
                let mut work = piece.clone();
                work.push(l.clone());
                let faces: Vec<Vec<Vec<P>>> = polygonize(&work, tol)
                    .into_iter()
                    .filter(|rings| {
                        // el recinto está en el trozo (y no en uno de sus huecos) si su punto
                        // interior lo está
                        let gp = GPoly::new(line(&rings[0]), rings[1..].iter().map(|h| line(h)).collect());
                        gp.interior_point().is_some_and(|p| mp.contains(&Point::new(p.x(), p.y())))
                    })
                    .collect();
                // un trozo de varias partes que solo se separa en sus partes no se ha dividido
                if faces.len() > mp.0.len() {
                    next.extend(faces);
                } else {
                    next.push(piece);
                }
            }
            pieces = next;
        }
        if pieces.len() > 1 {
            divided += 1;
        }
        for (k, rings) in pieces.into_iter().enumerate() {
            let mut text = polys.text[i].clone();
            text.resize(polys.fields.len(), String::new());
            text.push((k + 1).to_string());
            push(&mut out, rings, text);
        }
    }
    set_bounds(&mut out);
    Ok(Split { data: out, divided })
}

/// Los vértices de una capa de líneas o de polígonos como puntos, con los atributos del elemento y
/// los campos `PARTE` y `ORDEN` (de 1, dentro de la parte). En un polígono no se repite el vértice
/// que cierra el anillo. Con `ends_only`, solo el primero y el último de cada línea.
pub fn vertices(d: &VectorData, ends_only: bool) -> Result<VectorData> {
    if d.points {
        return Err(Error::Param("la capa de entrada debe ser de líneas o de polígonos".into()));
    }
    if ends_only && d.polygons {
        return Err(Error::Param("un polígono no tiene extremos: pide todos los vértices".into()));
    }
    let mut fields = d.fields.clone();
    fields.extend(["PARTE".to_string(), "ORDEN".to_string()]);
    let mut out = layer(GeomKind::Point, fields);
    out.types = d.types.clone();
    for (i, f) in d.features.iter().enumerate() {
        for (pn, part) in f.parts.iter().enumerate() {
            let mut pts: Vec<P> = part.clone();
            if d.polygons && pts.len() > 1 && pts.first() == pts.last() {
                pts.pop();
            }
            let keep: Vec<(usize, P)> = if ends_only {
                let n = pts.len();
                match n {
                    0 => Vec::new(),
                    1 => vec![(1, pts[0])],
                    _ => vec![(1, pts[0]), (n, pts[n - 1])],
                }
            } else {
                pts.iter().enumerate().map(|(k, p)| (k + 1, *p)).collect()
            };
            for (order, p) in keep {
                let mut text = d.text[i].clone();
                text.resize(d.fields.len(), String::new());
                text.extend([(pn + 1).to_string(), order.to_string()]);
                push(&mut out, vec![vec![p]], text);
            }
        }
    }
    if out.features.is_empty() {
        return Err(Error::Param("la capa no tiene vértices".into()));
    }
    set_bounds(&mut out);
    Ok(out)
}

/// Quita los huecos de los polígonos: todos, o los de área menor o igual que `max_area` si es
/// positiva. Devuelve la capa y cuántos huecos se quitaron.
pub fn remove_holes(d: &VectorData, max_area: f64) -> Result<(VectorData, usize)> {
    if !d.polygons {
        return Err(Error::Param("la capa de entrada debe ser de polígonos".into()));
    }
    if !(max_area >= 0.0) || !max_area.is_finite() {
        return Err(Error::Param("el área máxima de los huecos no puede ser negativa".into()));
    }
    let mut out = d.clone();
    let mut removed = 0;
    for f in &mut out.features {
        let mut parts: Vec<Vec<P>> = Vec::new();
        for gp in multipolygon_of(&f.parts).0 {
            parts.push(coords(gp.exterior()));
            for h in gp.interiors() {
                let ring = coords(h);
                if max_area > 0.0 && ring_area(&ring).abs() > max_area {
                    parts.push(ring);
                } else {
                    removed += 1;
                }
            }
        }
        if !parts.is_empty() {
            f.parts = parts;
        }
    }
    set_bounds(&mut out);
    Ok((out, removed))
}

/// Suaviza líneas y contornos cortando esquinas (Chaikin, 1974): en cada pasada, cada segmento se
/// sustituye por los puntos a un cuarto y a tres cuartos de su longitud, de modo que el número de
/// vértices casi se duplica y el trazo converge a una curva suave. Las líneas conservan sus dos
/// extremos (y sus segmentos de los extremos aportan solo el punto del lado del interior, como en
/// QGIS); los anillos de un polígono se suavizan cerrados (el polígono encoge un poco, porque la
/// curva queda dentro del contorno original). Pasadas de 1 a 8.
pub fn smooth(d: &VectorData, iterations: u8) -> Result<VectorData> {
    if d.points {
        return Err(Error::Param("solo se suavizan líneas y polígonos".into()));
    }
    if !(1..=8).contains(&iterations) {
        return Err(Error::Param("las pasadas del suavizado deben estar entre 1 y 8".into()));
    }
    let mut out = d.clone();
    for f in &mut out.features {
        for part in &mut f.parts {
            *part = if d.polygons { chaikin_ring(part, iterations) } else { chaikin_line(part, iterations) };
        }
    }
    set_bounds(&mut out);
    Ok(out)
}

fn cut(a: P, b: P) -> [P; 2] {
    [
        [0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]],
        [0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]],
    ]
}

fn chaikin_line(pts: &[P], passes: u8) -> Vec<P> {
    let mut v = pts.to_vec();
    for _ in 0..passes {
        if v.len() < 3 {
            break;
        }
        // los extremos se conservan, y los segmentos de los extremos aportan solo el punto del lado
        // del interior (el que está a tres cuartos del extremo): así el trazo no se acorta, como lo
        // suavizan QGIS y otros programas
        let mut n = vec![v[0]];
        let last = v.len() - 2;
        for (k, w) in v.windows(2).enumerate() {
            let [first, second] = cut(w[0], w[1]);
            if k > 0 {
                n.push(first);
            }
            if k < last {
                n.push(second);
            }
        }
        n.push(v[v.len() - 1]);
        v = n;
    }
    v
}

fn chaikin_ring(ring: &[P], passes: u8) -> Vec<P> {
    let mut v: Vec<P> = ring.to_vec();
    if v.len() > 1 && v.first() == v.last() {
        v.pop();
    }
    for _ in 0..passes {
        if v.len() < 3 {
            break;
        }
        let n = v.len();
        v = (0..n).flat_map(|i| cut(v[i], v[(i + 1) % n])).collect();
    }
    closed(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polys(rings: &[&[P]]) -> VectorData {
        let mut d = layer(GeomKind::Polygon, vec!["ID".into(), "esp".into()]);
        push(&mut d, rings.iter().map(|r| r.to_vec()).collect(), vec!["7".into(), "pino".into()]);
        set_bounds(&mut d);
        d
    }

    fn square(x: f64, y: f64, s: f64) -> Vec<P> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]
    }

    fn lines(ls: &[&[P]]) -> VectorData {
        let mut d = layer(GeomKind::Line, vec!["ID".into()]);
        for (i, l) in ls.iter().enumerate() {
            push(&mut d, vec![l.to_vec()], vec![i.to_string()]);
        }
        set_bounds(&mut d);
        d
    }

    fn area(d: &VectorData, i: usize) -> f64 {
        let mp = multipolygon_of(&d.features[i].parts);
        mp.0.iter()
            .map(|p| ring_area(&coords(p.exterior())).abs() - p.interiors().iter().map(|h| ring_area(&coords(h)).abs()).sum::<f64>())
            .sum()
    }

    #[test]
    fn a_square_grid_covers_the_extent_with_ordered_ids() {
        let g = make_grid(
            [100.0, 200.0, 150.0, 220.0],
            &GridOpts { shape: GridShape::Square, cell: 10.0, cell_y: None, touch: false },
            None,
        )
        .unwrap();
        assert_eq!(g.features.len(), 10, "5 columnas de 2 filas");
        assert_eq!(g.fields, ["ID", "COLUMNA", "FILA", "X", "Y"]);
        // la primera celda es la del noroeste: columna 1, fila 1, centro (105, 215)
        assert_eq!(g.text[0], ["1", "1", "1", "105.000", "215.000"]);
        assert_eq!(g.text[9][..3], ["10".to_string(), "5".to_string(), "2".to_string()]);
        assert!((area(&g, 3) - 100.0).abs() < 1e-9);
        assert_eq!(g.bounds, [100.0, 200.0, 150.0, 220.0]);
        // un rectángulo: 20 de ancho y 5 de alto
        let r = make_grid(
            [0.0, 0.0, 40.0, 10.0],
            &GridOpts { shape: GridShape::Square, cell: 20.0, cell_y: Some(5.0), touch: false },
            None,
        )
        .unwrap();
        assert_eq!(r.features.len(), 4);
        assert!((area(&r, 0) - 100.0).abs() < 1e-9);
        // una extensión que no es múltiplo se cubre entera (la última celda sobresale)
        let e = make_grid(
            [0.0, 0.0, 25.0, 25.0],
            &GridOpts { shape: GridShape::Square, cell: 10.0, cell_y: None, touch: false },
            None,
        )
        .unwrap();
        assert_eq!(e.features.len(), 9);
    }

    #[test]
    fn a_flat_top_hexagon_grid_has_the_cells_and_the_origin_of_the_gis_programs() -> Result<()> {
        // 720 x 720 con celdas de 60 de alto: 14 columnas de 12 filas, y las impares bajan media celda
        let g = make_grid([0.0, 0.0, 720.0, 720.0], &GridOpts { shape: GridShape::HexagonFlat, cell: 60.0, cell_y: None, touch: false }, None)?;
        assert_eq!(g.features.len(), 168);
        let a = 60.0 / 3f64.sqrt();
        let first = &g.features[0].parts[0];
        // el vértice oeste en el borde oeste y la primera fila bajo el borde norte
        assert!((first[0][0] - 0.0).abs() < 1e-9 && (first[0][1] - 690.0).abs() < 1e-9, "{first:?}");
        assert!((first[1][0] - a / 2.0).abs() < 1e-9 && (first[1][1] - 720.0).abs() < 1e-9, "{first:?}");
        // cada celda mide (3√3 / 2)·a²
        let area = ring_area(first).abs();
        assert!((area - 1.5 * 3f64.sqrt() * a * a).abs() < 1e-6, "{area}");
        // la segunda columna está a 1,5 lados y media celda más abajo
        let second = &g.features[1].parts[0];
        let cx = second.iter().take(6).map(|p| p[0]).sum::<f64>() / 6.0;
        let cy = second.iter().take(6).map(|p| p[1]).sum::<f64>() / 6.0;
        assert!((cx - (a + 1.5 * a)).abs() < 1e-9 && (cy - 660.0).abs() < 1e-9, "{cx} {cy}");
        Ok(())
    }

    #[test]
    fn a_hexagon_grid_tiles_without_gaps_or_overlaps() {
        let d = 10.0;
        let g = make_grid(
            [0.0, 0.0, 100.0, 100.0],
            &GridOpts { shape: GridShape::Hexagon, cell: d, cell_y: None, touch: false },
            None,
        )
        .unwrap();
        // cada hexágono mide (√3 / 2)·d²
        let want = 3f64.sqrt() / 2.0 * d * d;
        for i in [0, 5, g.features.len() - 1] {
            assert!((area(&g, i) - want).abs() < 1e-6, "{} {want}", area(&g, i));
        }
        // sin huecos: un punto cualquiera de la extensión cae en algún hexágono y solo en uno
        let polys: Vec<_> = g.features.iter().map(|f| crate::vector::Polygon::new(f.parts.clone())).collect();
        for (x, y) in [(1.0, 1.0), (50.0, 50.0), (99.0, 3.0), (7.3, 88.1), (63.2, 41.7)] {
            let n = polys.iter().filter(|p| p.contains_exact(x, y)).count();
            assert_eq!(n, 1, "({x}, {y}) cae en {n}");
        }
        // los vecinos de una fila están a `cell` entre centros, y las filas se desplazan media celda
        let c = |k: usize| [g.num[k][3], g.num[k][4]];
        assert!((c(1)[0] - c(0)[0] - d).abs() < 1e-3);
        assert!((c(0)[0] - c(g.num.iter().position(|r| r[2] == 2.0).unwrap())[0]).abs() > 1.0);
    }

    #[test]
    fn a_clip_keeps_cells_by_their_centre_or_by_touching() {
        let clip = polys(&[&square(0.0, 0.0, 25.0)]);
        let o = GridOpts { shape: GridShape::Square, cell: 10.0, cell_y: None, touch: false };
        let centre = make_grid([0.0, 0.0, 100.0, 100.0], &o, Some(&clip)).unwrap();
        // los centros en 5 y 15 caen dentro (el de 25 no): 2 × 2
        assert_eq!(centre.features.len(), 4);
        let touch = make_grid([0.0, 0.0, 100.0, 100.0], &GridOpts { touch: true, ..o }, Some(&clip)).unwrap();
        assert_eq!(touch.features.len(), 9, "las celdas que rozan el cuadrado de 25");
        // un recorte que no toca la malla es un error claro
        let far = polys(&[&square(500.0, 500.0, 5.0)]);
        assert!(make_grid([0.0, 0.0, 100.0, 100.0], &o, Some(&far)).is_err());
    }

    #[test]
    fn a_grid_refuses_unusable_requests() {
        let o = GridOpts { shape: GridShape::Square, cell: 10.0, cell_y: None, touch: false };
        assert!(make_grid([0.0, 0.0, 10.0, 10.0], &GridOpts { cell: 0.0, ..o }, None).is_err());
        assert!(make_grid([0.0, 0.0, 0.0, 10.0], &o, None).is_err());
        // 100 000 × 100 000 celdas no caben
        assert!(make_grid([0.0, 0.0, 1.0e6, 1.0e6], &GridOpts { cell: 10.0, ..o }, None).is_err());
        let lines_layer = lines(&[&[[0.0, 0.0], [1.0, 1.0]]]);
        assert!(make_grid([0.0, 0.0, 10.0, 10.0], &o, Some(&lines_layer)).is_err());
    }

    #[test]
    fn a_table_with_decimal_commas_becomes_points_and_bad_rows_are_counted() {
        let p = std::env::temp_dir().join(format!("hipso_{}_tabla.csv", std::process::id()));
        std::fs::write(
            &p,
            "id;Este;NORTE;especie\n1;500000,5;4500000,25;pino\n2;;4500010;roble\n3;500020,75;4500030;haya\n4;abc;4500040;pino\n",
        )
        .unwrap();
        let t = table_to_points(&p, None, None).unwrap();
        assert_eq!((t.x.as_str(), t.y.as_str()), ("Este", "NORTE"));
        assert_eq!(t.skipped, 2, "una fila sin X y otra con texto");
        assert_eq!(t.data.features.len(), 2);
        assert!(t.data.points);
        assert_eq!(t.data.features[0].parts, vec![vec![[500000.5, 4500000.25]]]);
        assert_eq!(t.data.features[1].parts, vec![vec![[500020.75, 4500030.0]]]);
        // los atributos acompañan al punto (la tercera fila es la segunda de las que quedan)
        assert_eq!(t.data.text[1][3], "haya");
        // las columnas se piden por su nombre aunque no sean de las habituales
        std::fs::write(&p, "a,b,c\n1,2,3\n4,5,6\n").unwrap();
        let t = table_to_points(&p, Some("B"), Some("c")).unwrap();
        assert_eq!(t.data.features[1].parts, vec![vec![[5.0, 6.0]]]);
        // sin columnas de coordenadas, un error que nombra las que hay
        let e = table_to_points(&p, None, None).err().unwrap().to_string();
        assert!(e.contains("a, b, c"), "{e}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn coordinates_accept_both_decimal_marks() {
        assert_eq!(coordinate("12.5"), Some(12.5));
        assert_eq!(coordinate("12,5"), Some(12.5));
        assert_eq!(coordinate("1.234,5"), Some(1234.5));
        assert_eq!(coordinate("1,234.5"), Some(1234.5));
        assert_eq!(coordinate(" -3 "), Some(-3.0));
        assert_eq!(coordinate(""), None);
        assert_eq!(coordinate("abc"), None);
        assert_eq!(coordinate("inf"), None);
    }

    fn cloud(pts: &[P]) -> VectorData {
        let mut d = layer(GeomKind::Point, vec!["ID".into()]);
        for (i, p) in pts.iter().enumerate() {
            push(&mut d, vec![vec![*p]], vec![i.to_string()]);
        }
        set_bounds(&mut d);
        d
    }

    #[test]
    fn the_bounding_shapes_of_a_known_cloud_are_exact() {
        let d = cloud(&[[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [2.0, 1.5]]);
        let area_of = |shape| {
            let (b, _) = bounding(&d, shape, false).unwrap();
            assert_eq!(b.text[0][0], "5", "cuenta los elementos");
            area(&b, 0)
        };
        assert!((area_of(Bound::Hull) - 12.0).abs() < 1e-9);
        assert!((area_of(Bound::Rectangle) - 12.0).abs() < 1e-9);
        assert!((area_of(Bound::Envelope) - 12.0).abs() < 1e-9);
        // el círculo mínimo de un rectángulo de 4 × 3 pasa por sus esquinas: radio 2,5
        let c = area_of(Bound::Circle);
        assert!((c - std::f64::consts::PI * 6.25).abs() < 0.2, "{c}");
    }

    #[test]
    fn the_minimum_circle_contains_everything_and_touches_the_extremes() {
        // puntos repartidos sobre una elipse girada
        let pts: Vec<P> = (0..50)
            .map(|k| {
                let t = std::f64::consts::TAU * f64::from(k) / 50.0;
                let (x, y) = (30.0 * t.cos(), 10.0 * t.sin());
                [100.0 + x * 0.6 - y * 0.8, 200.0 + x * 0.8 + y * 0.6]
            })
            .collect();
        let (c, r) = min_circle(&pts).unwrap();
        assert!(pts.iter().all(|p| (p[0] - c[0]).hypot(p[1] - c[1]) <= r + 1e-9));
        // la elipse tiene su eje mayor de 60: el círculo mínimo mide 30 de radio
        assert!((r - 30.0).abs() < 0.2, "{r}");
        assert!((c[0] - 100.0).abs() < 0.2 && (c[1] - 200.0).abs() < 0.2);
        // dos puntos: el círculo de su diámetro
        let (c2, r2) = min_circle(&[[0.0, 0.0], [6.0, 8.0]]).unwrap();
        assert!((r2 - 5.0).abs() < 1e-9 && (c2[0] - 3.0).abs() < 1e-9 && (c2[1] - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_tilted_rectangle_is_found_and_degenerate_features_are_left_out() {
        // un segmento girado de 10 × 2: la envolvente convexa y el rectángulo lo envuelven
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let pts: Vec<P> = [[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [0.0, 2.0]]
            .iter()
            .map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c])
            .collect();
        let d = cloud(&pts);
        let (b, _) = bounding(&d, Bound::Rectangle, false).unwrap();
        assert!((area(&b, 0) - 20.0).abs() < 1e-9);
        // la caja alineada con los ejes es mayor
        let (e, _) = bounding(&d, Bound::Envelope, false).unwrap();
        assert!(area(&e, 0) > 20.0 + 1.0);
        // por elemento: un punto suelto y dos puntos no tienen envolvente convexa
        let mut many = layer(GeomKind::Line, vec!["ID".into()]);
        push(&mut many, vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]], vec!["a".into()]);
        push(&mut many, vec![vec![[0.0, 0.0], [1.0, 1.0]]], vec!["b".into()]);
        let (h, left) = bounding(&many, Bound::Hull, true).unwrap();
        assert_eq!((h.features.len(), left), (1, 1));
        assert_eq!(h.text[0], ["a"]);
        assert!((area(&h, 0) - 8.0).abs() < 1e-9);
    }

    #[test]
    fn polygon_outlines_become_lines_with_their_attributes_and_the_hole_flag() {
        let d = polys(&[&square(0.0, 0.0, 20.0), &square(5.0, 5.0, 4.0)]);
        let l = polygons_to_lines(&d).unwrap();
        assert!(!l.polygons && !l.points);
        assert_eq!(l.fields, ["ID", "esp", "HUECO"]);
        assert_eq!(l.features.len(), 2);
        assert_eq!(l.text[0], ["7", "pino", "0"]);
        assert_eq!(l.text[1], ["7", "pino", "1"]);
        // las líneas son cerradas
        assert!(l.features.iter().all(|f| f.parts[0].first() == f.parts[0].last()));
        assert!(polygons_to_lines(&lines(&[&[[0.0, 0.0], [1.0, 0.0]]])).is_err());
    }

    fn areas(rings: &[Vec<Vec<P>>]) -> Vec<f64> {
        let mut v: Vec<f64> = rings
            .iter()
            .map(|r| ring_area(&r[0]).abs() - r[1..].iter().map(|h| ring_area(h).abs()).sum::<f64>())
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }

    #[test]
    fn lines_close_a_polygon_and_crossings_make_more() {
        // cuatro líneas sueltas que forman un cuadrado de 10
        let sq = polygonize(
            &[
                vec![[0.0, 0.0], [10.0, 0.0]],
                vec![[10.0, 0.0], [10.0, 10.0]],
                vec![[10.0, 10.0], [0.0, 10.0]],
                vec![[0.0, 10.0], [0.0, 0.0]],
            ],
            1e-6,
        );
        assert_eq!(areas(&sq), vec![100.0]);
        // el cuadrado con sus dos diagonales: cuatro triángulos de 25, con el cruce en el centro
        let x = polygonize(
            &[
                square(0.0, 0.0, 10.0),
                vec![[0.0, 0.0], [10.0, 10.0]],
                vec![[0.0, 10.0], [10.0, 0.0]],
            ],
            1e-6,
        );
        let a = areas(&x);
        assert_eq!(a.len(), 4);
        assert!(a.iter().all(|v| (v - 25.0).abs() < 1e-9), "{a:?}");
    }

    #[test]
    fn a_dangle_is_ignored_and_a_t_junction_is_noded() {
        // un cuadrado con un cabo que sale hacia fuera y otro hacia dentro
        let d = polygonize(
            &[square(0.0, 0.0, 10.0), vec![[10.0, 5.0], [15.0, 5.0]], vec![[0.0, 5.0], [3.0, 5.0]]],
            1e-6,
        );
        assert_eq!(areas(&d), vec![100.0]);
        // una línea que acaba justo sobre el lado de otra (en T) parte ese lado en el contacto
        let t = polygonize(&[square(0.0, 0.0, 10.0), vec![[0.0, 5.0], [10.0, 5.0]]], 1e-6);
        assert_eq!(areas(&t), vec![50.0, 50.0]);
    }

    #[test]
    fn neighbours_drawn_apart_do_not_leave_slivers_between_them() {
        // dos parcelas de 100 × 100 con un borde común dibujado dos veces, con vértices distintos y
        // 0,3 mm de diferencia, y unidas arriba y abajo por las líneas de la finca
        let net = |gap: f64| -> Vec<Vec<P>> {
            vec![
                vec![[0.0, 0.0], [200.0, 0.0]],
                vec![[0.0, 100.0], [200.0, 100.0]],
                vec![[0.0, 0.0], [0.0, 100.0]],
                vec![[200.0, 0.0], [200.0, 100.0]],
                vec![[100.0, 0.0], [100.0, 40.0], [100.0, 100.0]],
                vec![[100.0 + gap, 0.0], [100.0 + gap * 1.3, 60.0], [100.0 + gap, 100.0]],
            ]
        };
        let faces = polygonize(&net(3e-4), 1e-3);
        let a = areas(&faces);
        assert_eq!(a.len(), 2, "{a:?}");
        assert!((a[0] - 10_000.0).abs() < 0.1 && (a[1] - 10_000.0).abs() < 0.1, "{a:?}");
        // con una tolerancia menor que la diferencia, la cuña entre los dos bordes es un recinto más
        let thin = polygonize(&net(3e-4), 1e-6);
        assert_eq!(thin.len(), 3, "{:?}", areas(&thin));
        let sliver = areas(&thin)[0];
        assert!(sliver < 0.1, "{sliver}");
    }

    #[test]
    fn a_ring_that_misses_closing_by_a_tenth_of_a_millimetre_still_closes() {
        // el último punto difiere del primero en 0,1 mm, a cada lado del límite de una celda de 1 mm
        let ring: Vec<P> = vec![
            [660_000.000_49, 4_374_000.000_49],
            [660_100.0, 4_374_000.0],
            [660_100.0, 4_374_100.0],
            [660_000.0, 4_374_100.0],
            [660_000.000_51, 4_374_000.000_51],
        ];
        let faces = polygonize(&[ring], 1e-3);
        assert_eq!(areas(&faces).len(), 1);
        assert!((areas(&faces)[0] - 10_000.0).abs() < 0.1);
    }

    #[test]
    fn a_face_with_a_hole_is_written_and_read_back_as_one_polygon() -> Result<()> {
        // un cuadrado de 100 con un hueco de 25 x 20, como líneas
        let d = lines(&[&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0], [0.0, 0.0]], &[[30.0, 30.0], [30.0, 50.0], [55.0, 50.0], [55.0, 30.0], [30.0, 30.0]]]);
        let out = lines_to_polygons(&d, 1e-6)?;
        let path = std::env::temp_dir().join(format!("hipso_hole_{}.geojson", std::process::id()));
        crate::geojson::write_vector(&path, &out, GeomKind::Polygon, None)?;
        let text = std::fs::read_to_string(&path)?;
        let _ = std::fs::remove_file(&path);
        // el recinto con hueco es un Polígono de dos anillos, no dos polígonos
        assert!(text.contains("\"type\":\"Polygon\""), "{text}");
        assert!(!text.contains("MultiPolygon"), "{text}");
        let two_rings = text.lines().find(|l| l.contains("Polygon") && l.matches("[[[").count() == 1 && l.matches("]],[[").count() == 1);
        assert!(two_rings.is_some(), "{text}");
        Ok(())
    }

    #[test]
    fn an_island_of_lines_inside_a_polygon_is_a_hole() {
        let d = polygonize(&[square(0.0, 0.0, 20.0), square(5.0, 5.0, 4.0)], 1e-6);
        // el recinto exterior con el cuadrado interior como hueco, y el cuadrado interior solo
        assert_eq!(areas(&d), vec![16.0, 400.0 - 16.0]);
        let with_hole = d.iter().find(|r| r.len() == 2).expect("un polígono con hueco");
        assert!((ring_area(&with_hole[1]).abs() - 16.0).abs() < 1e-9);
    }

    #[test]
    fn a_net_of_lines_gives_every_cell_and_scales() {
        // una red de 60 × 40 celdas de 2 m: las líneas se tocan en T en los bordes y se cruzan dentro
        let (nx, ny, s) = (60usize, 40usize, 2.0);
        let mut ls: Vec<Vec<P>> = Vec::new();
        for j in 0..=ny {
            ls.push(vec![[0.0, j as f64 * s], [nx as f64 * s, j as f64 * s]]);
        }
        for i in 0..=nx {
            ls.push(vec![[i as f64 * s, 0.0], [i as f64 * s, ny as f64 * s]]);
        }
        let started = std::time::Instant::now();
        let cells = polygonize(&ls, 1e-6);
        assert_eq!(cells.len(), nx * ny);
        assert!(areas(&cells).iter().all(|a| (a - 4.0).abs() < 1e-9));
        assert!(started.elapsed().as_secs_f64() < 5.0, "{:?}", started.elapsed());
    }

    #[test]
    fn lines_to_polygons_writes_a_layer_and_refuses_open_lines() {
        let l = lines(&[&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], &[[10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]]);
        let p = lines_to_polygons(&l, 1e-6).unwrap();
        assert!(p.polygons);
        assert_eq!(p.fields, ["ID", "AREA_M2"]);
        assert_eq!(p.text[0], ["1", "100.00"]);
        let open = lines(&[&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]);
        assert!(lines_to_polygons(&open, 1e-6).is_err());
        assert!(lines_to_polygons(&polys(&[&square(0.0, 0.0, 1.0)]), 1e-6).is_err());
    }

    #[test]
    fn a_line_crossing_a_polygon_splits_it_and_keeps_the_attributes() {
        let d = polys(&[&square(0.0, 0.0, 10.0)]);
        // la línea vertical sobresale por arriba y por abajo del polígono
        let l = lines(&[&[[4.0, -5.0], [4.0, 15.0]]]);
        let s = split_polygons(&d, &l, 1e-6).unwrap();
        assert_eq!(s.divided, 1);
        assert_eq!(s.data.features.len(), 2);
        assert_eq!(s.data.fields, ["ID", "esp", "PARTE"]);
        let mut a: Vec<f64> = (0..2).map(|i| area(&s.data, i)).collect();
        a.sort_by(f64::total_cmp);
        assert!((a[0] - 40.0).abs() < 1e-9 && (a[1] - 60.0).abs() < 1e-9, "{a:?}");
        assert!(s.data.text.iter().all(|t| t[0] == "7" && t[1] == "pino"));
        let mut parte: Vec<&str> = s.data.text.iter().map(|t| t[2].as_str()).collect();
        parte.sort_unstable();
        assert_eq!(parte, ["1", "2"]);
    }

    #[test]
    fn a_dangle_or_a_distant_line_does_not_split_and_holes_stay_holes() {
        let d = polys(&[&square(0.0, 0.0, 10.0)]);
        // un cabo que entra pero no cruza, y una línea lejana
        let l = lines(&[&[[5.0, -3.0], [5.0, 4.0]], &[[100.0, 0.0], [100.0, 10.0]]]);
        let s = split_polygons(&d, &l, 1e-6).unwrap();
        assert_eq!((s.divided, s.data.features.len()), (0, 1));
        assert!((area(&s.data, 0) - 100.0).abs() < 1e-9);
        // un polígono con un hueco de 4 × 4 partido por una línea que cruza el hueco: la superficie
        // total es la del polígono menos el hueco
        let holed = polys(&[&square(0.0, 0.0, 10.0), &square(3.0, 3.0, 4.0)]);
        let cut = lines(&[&[[5.0, -1.0], [5.0, 11.0]]]);
        let s = split_polygons(&holed, &cut, 1e-6).unwrap();
        let total: f64 = (0..s.data.features.len()).map(|i| area(&s.data, i)).sum();
        assert!((total - 84.0).abs() < 1e-6, "{total}");
        assert_eq!(s.data.features.len(), 2);
        assert!(split_polygons(&l, &l, 1e-6).is_err());
        assert!(split_polygons(&d, &d, 1e-6).is_err());
    }

    #[test]
    fn vertices_become_points_without_repeating_the_closing_one() {
        let d = polys(&[&square(0.0, 0.0, 10.0)]);
        let v = vertices(&d, false).unwrap();
        assert!(v.points);
        assert_eq!(v.features.len(), 4, "el cierre no se repite");
        assert_eq!(v.fields, ["ID", "esp", "PARTE", "ORDEN"]);
        assert_eq!(v.text[2], ["7", "pino", "1", "3"]);
        assert_eq!(v.features[2].parts, vec![vec![[10.0, 10.0]]]);
        // los extremos de unas líneas
        let l = lines(&[&[[0.0, 0.0], [1.0, 0.0], [2.0, 5.0]], &[[9.0, 9.0], [8.0, 8.0]]]);
        let e = vertices(&l, true).unwrap();
        assert_eq!(e.features.len(), 4);
        assert_eq!(e.text[1], ["0", "1", "3"], "el último de la primera línea es el tercero");
        assert!(vertices(&d, true).is_err(), "un polígono no tiene extremos");
        assert!(vertices(&cloud(&[[0.0, 0.0]]), false).is_err());
    }

    #[test]
    fn holes_are_removed_all_or_only_the_small_ones() {
        let d = polys(&[&square(0.0, 0.0, 30.0), &square(2.0, 2.0, 2.0), &square(10.0, 10.0, 5.0)]);
        let (all, n) = remove_holes(&d, 0.0).unwrap();
        assert_eq!(n, 2);
        assert_eq!(all.features[0].parts.len(), 1);
        assert!((area(&all, 0) - 900.0).abs() < 1e-9);
        // solo los de 4 m² o menos
        let (small, n) = remove_holes(&d, 4.0).unwrap();
        assert_eq!(n, 1);
        assert_eq!(small.features[0].parts.len(), 2);
        assert!((area(&small, 0) - 875.0).abs() < 1e-9);
        // los atributos se conservan y un polígono sin huecos no cambia
        assert_eq!(small.text, d.text);
        let (same, none) = remove_holes(&polys(&[&square(0.0, 0.0, 5.0)]), 0.0).unwrap();
        assert_eq!(none, 0);
        assert!((area(&same, 0) - 25.0).abs() < 1e-9);
        assert!(remove_holes(&lines(&[&[[0.0, 0.0], [1.0, 1.0]]]), 0.0).is_err());
        assert!(remove_holes(&d, -1.0).is_err());
    }

    #[test]
    fn smoothing_a_line_keeps_its_ends_and_cuts_its_corners() {
        let l = lines(&[&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]);
        let s = smooth(&l, 1).unwrap();
        let p = &s.features[0].parts[0];
        assert_eq!(p.len(), 4, "los extremos y un solo punto de los segmentos de los extremos");
        assert_eq!(p[0], [0.0, 0.0]);
        assert_eq!(p[3], [10.0, 10.0]);
        assert_eq!(p[1], [7.5, 0.0]);
        assert_eq!(p[2], [10.0, 2.5]);
        // el vértice de la esquina ya no está
        assert!(!p.contains(&[10.0, 0.0]));
        // más pasadas, más vértices y siempre dentro de la quebrada original
        let s3 = smooth(&l, 3).unwrap();
        assert!(s3.features[0].parts[0].len() > 8);
        assert!(s3.features[0].parts[0].iter().all(|q| q[0] <= 10.0 + 1e-12 && q[1] >= -1e-12));
    }

    #[test]
    fn smoothing_a_polygon_closes_the_ring_and_shrinks_it_a_little() {
        let d = polys(&[&square(0.0, 0.0, 10.0)]);
        let s = smooth(&d, 2).unwrap();
        let ring = &s.features[0].parts[0];
        assert_eq!(ring.first(), ring.last());
        assert_eq!(ring.len(), 4 * 4 + 1);
        let a = area(&s, 0);
        assert!(a < 100.0 && a > 80.0, "{a}");
        assert_eq!(s.text, d.text);
        assert!(smooth(&d, 0).is_err() && smooth(&d, 9).is_err());
        assert!(smooth(&cloud(&[[0.0, 0.0]]), 1).is_err());
    }
    #[test]
    fn utm_column_names_and_degrees_minutes_seconds_are_understood() {
        for (name, axis, plain) in [("X_UTM", 'x', &X_NAMES[..]), ("UTM_Y", 'y', &Y_NAMES[..]), ("Coord_X", 'x', &X_NAMES[..]), ("Este", 'x', &X_NAMES[..])] {
            assert!(is_axis(name, axis, plain), "{name}");
        }
        assert!(!is_axis("PARCELA", 'x', &X_NAMES) && !is_axis("VOL (m3/ha)", 'y', &Y_NAMES));
        let near = |t: &str, want: f64| coordinate(t).is_some_and(|v| (v - want).abs() < 1e-9);
        assert!(near("40º25'30,5\"N", 40.0 + 25.0 / 60.0 + 30.5 / 3600.0));
        assert!(near("3° 42' 13.9\" W", -(3.0 + 42.0 / 60.0 + 13.9 / 3600.0)));
        assert!(near("440123,45", 440_123.45) && near("1.234,5", 1234.5) && near("1e5", 100_000.0));
        assert!(coordinate("abc").is_none());
    }

    #[test]
    fn swapped_or_out_of_range_coordinates_are_reported() {
        let utm = coordinate_problem(Some(25830), [4_474_005.0, 440_123.0, 4_474_120.0, 440_310.0]);
        assert!(utm.is_some_and(|m| m.contains("cambiadas")));
        assert!(coordinate_problem(Some(25830), [440_000.0, 4_474_000.0, 440_300.0, 4_474_200.0]).is_none());
        assert!(coordinate_problem(Some(25829), [-29_883.0, 4_781_359.0, -29_883.0, 4_781_359.0]).is_none(), "huso extendido");
        assert!(coordinate_problem(Some(4258), [4_474_000.0, 440_000.0, 4_474_000.0, 440_000.0]).is_some());
        assert!(coordinate_problem(Some(4258), [-3.7, 40.4, -3.7, 40.4]).is_none());
        assert!(coordinate_problem(None, [4.0e6, 4.0e6, 4.0e6, 4.0e6]).is_none());
    }
}

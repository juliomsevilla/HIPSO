//! Capas GPX (GPS Exchange Format 1.1, Topografix): leídas para mostrar y como regiones, y escritas
//! a partir de capas de puntos y de líneas.
//!
//! GPX está siempre en longitud/latitud (WGS 84, EPSG:4326). Un archivo mezcla puntos de interés
//! (`wpt`), rutas (`rte`) y trazas (`trk`), y una capa de HIPSO tiene un solo tipo de geometría:
//! se lee el tipo que más pesa (trazas, si las hay; si no, rutas; si no, puntos) y los elementos de
//! los otros tipos se cuentan como dejados fuera. Con [`read_layer_of`] se elige otro. Una traza
//! con varios segmentos es un elemento con varias partes. Las altitudes (`ele`) se leen como campo
//! y no como tercera coordenada.

use std::path::Path;

use crate::fieldtype::FieldType;
use crate::geojson::{Feat, Layer};
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

/// El mayor GPX que se acepta (los archivos son hostiles mientras no se demuestre lo contrario).
const MAX_BYTES: u64 = 1 << 30;

/// Qué parte de un GPX se lee como capa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Waypoints,
    Routes,
    Tracks,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Part::Waypoints => "waypoints",
            Part::Routes => "routes",
            Part::Tracks => "tracks",
        }
    }

    pub fn parse(s: &str) -> Option<Part> {
        match s.trim().to_ascii_lowercase().as_str() {
            "waypoints" | "wpt" | "puntos" => Some(Part::Waypoints),
            "routes" | "rte" | "rutas" => Some(Part::Routes),
            "tracks" | "trk" | "trazas" => Some(Part::Tracks),
            _ => None,
        }
    }

    fn kind(self) -> GeomKind {
        match self {
            Part::Waypoints => GeomKind::Point,
            Part::Routes | Part::Tracks => GeomKind::Line,
        }
    }
}

/// Los campos de texto que GPX da a un punto, una ruta o una traza, en el orden en que salen.
const TEXT_FIELDS: [&str; 7] = ["name", "cmt", "desc", "src", "type", "sym", "number"];

fn local<'a>(n: roxmltree::Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn child_text(n: roxmltree::Node, tag: &str) -> Option<String> {
    n.children()
        .find(|c| c.is_element() && local(*c) == tag)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn point(n: roxmltree::Node) -> Option<[f64; 2]> {
    let lat: f64 = n.attribute("lat")?.trim().parse().ok()?;
    let lon: f64 = n.attribute("lon")?.trim().parse().ok()?;
    (lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon))
    .then_some([lon, lat])
}

fn props_of(n: roxmltree::Node, with_point_fields: bool) -> Vec<(String, String)> {
    let mut props = Vec::new();
    for tag in TEXT_FIELDS {
        if let Some(t) = child_text(n, tag) {
            props.push((tag.to_string(), t));
        }
    }
    if with_point_fields {
        for tag in ["ele", "time"] {
            if let Some(t) = child_text(n, tag) {
                props.push((tag.to_string(), t));
            }
        }
    }
    props
}

struct Counts {
    waypoints: usize,
    routes: usize,
    tracks: usize,
}

fn counts(doc: &roxmltree::Document) -> Counts {
    let root = doc.root_element();
    let n = |tag: &str| {
        root.children()
            .filter(|c| c.is_element() && local(*c) == tag)
            .count()
    };
    Counts {
        waypoints: n("wpt"),
        routes: n("rte"),
        tracks: n("trk"),
    }
}

fn parse_doc(path: &Path) -> Result<String> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_BYTES {
        return Err(Error::Format(format!(
            "{}: GPX demasiado grande",
            path.display()
        )));
    }
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Lo que más pesa en un GPX: trazas, si las hay; si no, rutas; si no, puntos.
fn dominant(c: &Counts) -> Part {
    if c.tracks > 0 {
        Part::Tracks
    } else if c.routes > 0 {
        Part::Routes
    } else {
        Part::Waypoints
    }
}

pub(crate) fn read_layer(path: &Path) -> Result<Layer> {
    read_layer_of(path, None)
}

/// Lee un tipo de elemento del GPX, o el dominante si es `None`.
pub(crate) fn read_layer_of(path: &Path, part: Option<Part>) -> Result<Layer> {
    let text = parse_doc(path)?;
    let doc = roxmltree::Document::parse_with_options(
        &text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .map_err(|e| Error::Format(format!("{}: no es un GPX válido ({e})", path.display())))?;
    let root = doc.root_element();
    if local(root) != "gpx" {
        return Err(Error::Format(format!("{}: no es un GPX", path.display())));
    }
    let c = counts(&doc);
    let part = part.unwrap_or_else(|| dominant(&c));
    let total = c.waypoints + c.routes + c.tracks;
    let mut feats: Vec<Feat> = Vec::new();
    let mut bad = 0usize;
    for n in root.children().filter(|c| c.is_element()) {
        match (part, local(n)) {
            (Part::Waypoints, "wpt") => match point(n) {
                Some(p) => feats.push(Feat {
                    parts: vec![vec![p]],
                    props: props_of(n, true),
                }),
                None => bad += 1,
            },
            (Part::Routes, "rte") => {
                let line: Vec<[f64; 2]> = n
                    .children()
                    .filter(|c| c.is_element() && local(*c) == "rtept")
                    .filter_map(point)
                    .collect();
                if line.len() >= 2 {
                    feats.push(Feat {
                        parts: vec![line],
                        props: props_of(n, false),
                    });
                } else {
                    bad += 1;
                }
            }
            (Part::Tracks, "trk") => {
                let parts: Vec<Vec<[f64; 2]>> = n
                    .children()
                    .filter(|c| c.is_element() && local(*c) == "trkseg")
                    .map(|seg| {
                        seg.children()
                            .filter(|c| c.is_element() && local(*c) == "trkpt")
                            .filter_map(point)
                            .collect::<Vec<_>>()
                    })
                    .filter(|l| l.len() >= 2)
                    .collect();
                if parts.is_empty() {
                    bad += 1;
                } else {
                    feats.push(Feat {
                        parts,
                        props: props_of(n, false),
                    });
                }
            }
            _ => {}
        }
    }
    let used = match part {
        Part::Waypoints => c.waypoints,
        Part::Routes => c.routes,
        Part::Tracks => c.tracks,
    };
    Ok(Layer {
        kind: part.kind(),
        feats,
        epsg: Some(4326),
        skipped: (total - used) + bad,
        types: vec![
            ("ele".into(), FieldType::Real),
            ("number".into(), FieldType::Integer),
        ],
        fields: Vec::new(),
    })
}

/// Cuántos elementos de cada tipo tiene un GPX: puntos, rutas y trazas.
pub fn parts_in(path: &Path) -> Result<Vec<(Part, usize)>> {
    let text = parse_doc(path)?;
    let doc = roxmltree::Document::parse_with_options(
        &text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .map_err(|e| Error::Format(format!("{}: no es un GPX válido ({e})", path.display())))?;
    let c = counts(&doc);
    Ok([
        (Part::Waypoints, c.waypoints),
        (Part::Routes, c.routes),
        (Part::Tracks, c.tracks),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .collect())
}

/// Una capa GPX para mostrar (siempre en EPSG:4326), con el número de elementos dejados fuera.
pub fn read_vector(path: &Path) -> Result<(VectorData, GeomKind, Option<u16>, usize)> {
    Ok(crate::geojson::vector_of(read_layer(path)?))
}

pub fn read_regions(
    path: &Path,
    opts: &crate::vector::ReadOptions,
) -> Result<Vec<crate::vector::Region>> {
    crate::geojson::regions_of(&read_layer(path)?, opts)
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

/// Escribe puntos como `wpt` y líneas como `trk` (una `trkseg` por parte). GPX no guarda
/// polígonos ni campos ajenos al formato: de los atributos se conservan `name`, `cmt`, `desc`,
/// `src`, `type`, `sym`, `ele` y `time` (y `number` en trazas) cuando la capa tiene un campo así
/// llamado, sin distinguir mayúsculas. `epsg` es el sistema de los vértices: se llevan a
/// longitud/latitud; sin él deben parecerlo ya.
pub fn write_vector(path: &Path, d: &VectorData, kind: GeomKind, epsg: Option<u16>) -> Result<()> {
    if kind == GeomKind::Polygon {
        return Err(Error::Param(
            "GPX no guarda polígonos: conviértelos antes a líneas con «Polígonos a líneas»".into(),
        ));
    }
    let moved;
    let data = match epsg {
        Some(4326) => d,
        Some(e) => {
            let mut c = d.clone();
            crate::reproject::vector_data(&mut c, e, 4326)?;
            moved = c;
            &moved
        }
        None => {
            let b = d.bounds;
            let inside = b.iter().all(|v| v.is_finite())
                && b[0] >= -180.0
                && b[2] <= 180.0
                && b[1] >= -90.0
                && b[3] <= 90.0;
            if !d.features.is_empty() && !inside {
                return Err(Error::Param(
                    "la capa no declara su sistema de coordenadas y GPX necesita longitud y latitud; guárdala como GeoPackage o asígnale uno".into(),
                ));
            }
            d
        }
    };
    let col = |name: &str| {
        data.fields
            .iter()
            .position(|f| f.trim().eq_ignore_ascii_case(name))
    };
    let value = |i: usize, c: Option<usize>| -> Option<String> {
        let t = data.text.get(i)?.get(c?)?.trim();
        (!t.is_empty()).then(|| t.to_string())
    };
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(
        "<gpx version=\"1.1\" creator=\"HIPSO\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
    );
    let tags: Vec<(&str, Option<usize>)> = TEXT_FIELDS.iter().map(|t| (*t, col(t))).collect();
    let (ele, time) = (col("ele"), col("time"));
    for (i, f) in data.features.iter().enumerate() {
        let mut head = String::new();
        // el orden de los hijos lo fija el esquema de GPX: name, cmt, desc, src, link, sym, type
        for tag in ["name", "cmt", "desc", "src", "sym", "type", "number"] {
            if kind == GeomKind::Point && tag == "number" {
                continue;
            }
            if let Some((_, c)) = tags.iter().find(|(t, _)| *t == tag)
                && let Some(v) = value(i, *c)
            {
                head.push_str(&format!("<{tag}>{}</{tag}>", esc(&v)));
            }
        }
        match kind {
            GeomKind::Point => {
                for p in f.parts.iter().flatten() {
                    let mut body = String::new();
                    if let Some(v) =
                        value(i, ele).and_then(|v| v.replace(',', ".").parse::<f64>().ok())
                    {
                        body.push_str(&format!("<ele>{v}</ele>"));
                    }
                    if let Some(v) = value(i, time) {
                        body.push_str(&format!("<time>{}</time>", esc(&v)));
                    }
                    // en wpt, ele y time van antes que name
                    out.push_str(&format!(
                        "<wpt lat=\"{}\" lon=\"{}\">{body}{head}</wpt>\n",
                        p[1], p[0]
                    ));
                }
            }
            _ => {
                let segs: Vec<String> = f
                    .parts
                    .iter()
                    .filter(|l| l.len() >= 2)
                    .map(|l| {
                        let pts: String = l
                            .iter()
                            .map(|p| format!("<trkpt lat=\"{}\" lon=\"{}\"/>", p[1], p[0]))
                            .collect();
                        format!("<trkseg>{pts}</trkseg>")
                    })
                    .collect();
                if !segs.is_empty() {
                    out.push_str(&format!("<trk>{head}{}</trk>\n", segs.concat()));
                }
            }
        }
    }
    out.push_str("</gpx>\n");
    crate::paths::ensure_parent(path)?;
    crate::paths::write_atomic(path, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Feature;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("hipso_gpx_{}_{name}", std::process::id()))
    }

    const SAMPLE: &str = r#"<?xml version="1.0"?>
<gpx version="1.1" creator="x" xmlns="http://www.topografix.com/GPX/1/1">
  <wpt lat="40.5" lon="-3.7"><ele>650.5</ele><time>2024-05-01T10:00:00Z</time><name>Cima &amp; vértice</name></wpt>
  <wpt lat="40.6" lon="-3.8"><name>Fuente</name></wpt>
  <rte><name>Ruta 1</name><rtept lat="40.0" lon="-3.0"/><rtept lat="40.1" lon="-3.1"/></rte>
  <trk><name>Traza A</name><number>7</number>
    <trkseg><trkpt lat="41.0" lon="-4.0"/><trkpt lat="41.1" lon="-4.1"/><trkpt lat="41.2" lon="-4.2"/></trkseg>
    <trkseg><trkpt lat="42.0" lon="-5.0"/><trkpt lat="42.1" lon="-5.1"/></trkseg>
  </trk>
</gpx>"#;

    #[test]
    fn the_heaviest_kind_is_read_and_the_rest_is_counted() {
        let p = temp("a.gpx");
        std::fs::write(&p, SAMPLE).unwrap();
        let (d, kind, epsg, skipped) = read_vector(&p).unwrap();
        assert_eq!((kind, epsg, skipped), (GeomKind::Line, Some(4326), 3));
        assert_eq!(d.features.len(), 1);
        assert_eq!(d.features[0].parts.len(), 2);
        assert_eq!(d.features[0].parts[0][0], [-4.0, 41.0]);
        assert_eq!(d.fields, vec!["name", "number"]);
        assert_eq!(d.text[0], vec!["Traza A", "7"]);
        let w = read_layer_of(&p, Some(Part::Waypoints)).unwrap();
        assert_eq!((w.kind, w.feats.len(), w.skipped), (GeomKind::Point, 2, 2));
        assert_eq!(
            w.feats[0].props[0],
            ("name".to_string(), "Cima & vértice".to_string())
        );
        let parts = parts_in(&p).unwrap();
        assert_eq!(
            parts,
            vec![(Part::Waypoints, 2), (Part::Routes, 1), (Part::Tracks, 1)]
        );
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn waypoints_and_tracks_round_trip() {
        let mut d = VectorData {
            points: true,
            fields: vec!["name".into(), "ele".into()],
            ..VectorData::default()
        };
        for (x, y, n, e) in [(-3.7, 40.5, "A <1>", "650.5"), (-3.8, 40.6, "B", "")] {
            d.features.push(Feature {
                parts: vec![vec![[x, y]]],
            });
            d.text.push(vec![n.into(), e.into()]);
            d.num.push(vec![f64::NAN, e.parse().unwrap_or(f64::NAN)]);
        }
        let p = temp("w.gpx");
        write_vector(&p, &d, GeomKind::Point, Some(4326)).unwrap();
        let (back, kind, epsg, skipped) = read_vector(&p).unwrap();
        assert_eq!((kind, epsg, skipped), (GeomKind::Point, Some(4326), 0));
        assert_eq!(back.features.len(), 2);
        assert_eq!(back.features[0].parts[0][0], [-3.7, 40.5]);
        let name = back.fields.iter().position(|f| f == "name").unwrap();
        assert_eq!(back.text[0][name], "A <1>");
        let ele = back.fields.iter().position(|f| f == "ele").unwrap();
        assert_eq!(back.num[0][ele], 650.5);
        assert_eq!(back.text[1][ele], "");

        let mut l = VectorData::default();
        l.features.push(Feature {
            parts: vec![
                vec![[-4.0, 41.0], [-4.1, 41.1]],
                vec![[-5.0, 42.0], [-5.1, 42.1]],
            ],
        });
        l.text.push(vec![]);
        l.num.push(vec![]);
        let q = temp("t.gpx");
        write_vector(&q, &l, GeomKind::Line, Some(4326)).unwrap();
        let (lb, kind, _, _) = read_vector(&q).unwrap();
        assert_eq!(kind, GeomKind::Line);
        assert_eq!(lb.features[0].parts.len(), 2);
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&q).ok();
    }

    #[test]
    fn polygons_and_unlocated_layers_are_refused() {
        let d = VectorData::default();
        assert!(write_vector(&temp("p.gpx"), &d, GeomKind::Polygon, Some(4326)).is_err());
        let mut m = VectorData::default();
        m.features.push(Feature {
            parts: vec![vec![[440_000.0, 4_470_000.0]]],
        });
        m.text.push(vec![]);
        m.num.push(vec![]);
        m.bounds = [440_000.0, 4_470_000.0, 440_000.0, 4_470_000.0];
        assert!(write_vector(&temp("m.gpx"), &m, GeomKind::Point, None).is_err());
    }

    #[test]
    fn a_file_that_is_not_gpx_is_refused() {
        let p = temp("x.gpx");
        std::fs::write(&p, "<kml></kml>").unwrap();
        assert!(read_vector(&p).is_err());
        std::fs::write(&p, "esto no es xml").unwrap();
        assert!(read_vector(&p).is_err());
        std::fs::remove_file(&p).ok();
    }
}

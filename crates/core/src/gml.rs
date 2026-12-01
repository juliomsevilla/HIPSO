//! Capas GML: lo que devuelven los servicios WFS (que en su mayoría solo hablan GML) y los archivos
//! `.gml`. Se lee GML 2 y GML 3 (3.1 y 3.2, el de INSPIRE): colecciones de elementos con sus
//! atributos simples y su geometría, en las formas habituales: punto, línea, polígono con huecos,
//! curva y superficie de segmentos rectos, y sus colecciones.
//!
//! Dos cosas del GML dan problemas a quien lo lee, y se tratan aquí:
//! - **El orden de los ejes.** Con un sistema de coordenadas nombrado como `urn:ogc:def:crs:EPSG::4258`
//!   o `http://www.opengis.net/def/crs/EPSG/0/4258`, las coordenadas geográficas van latitud y
//!   longitud (el orden que fija EPSG), no al revés. Con el nombre corto `EPSG:4326`, los servicios
//!   las dan longitud y latitud. Los sistemas proyectados van este y norte, salvo unos pocos que
//!   EPSG define norte y este.
//! - **Los atributos anidados.** Una propiedad con hijos (`<ad:name><ad:text>…`) se aplana en un
//!   campo por hoja, con el nombre de la propiedad y el de la hoja unidos por un guion bajo.
//!
//! Las curvas con arcos y las superficies con parches que no son planos se leen por sus vértices.

use std::path::Path;

use roxmltree::{Document, Node};

use crate::geojson::{Feat, Layer, orient_rings};
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

/// Lo más grande que se lee de un GML (los archivos son hostiles mientras no se demuestre lo contrario).
const MAX_GML: u64 = 1 << 30;

/// Los sistemas proyectados cuyo orden de ejes en EPSG es norte y este.
const NORTH_FIRST: &[u16] = &[3034, 3035];

fn local<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn is(n: &Node, name: &str) -> bool {
    n.is_element() && local(n).eq_ignore_ascii_case(name)
}

fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// El código EPSG que nombra un `srsName`, y si viene en una forma con el orden de ejes de EPSG
/// (`urn:` o dirección de `opengis.net`, donde las coordenadas geográficas van latitud y longitud).
fn epsg_of(name: &str) -> Option<(u16, bool)> {
    let lower = name.trim().to_ascii_lowercase();
    let at = lower.rfind("epsg")?;
    let tail = &lower[at + 4..];
    let digits: String = tail
        .rsplit(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())?
        .to_string();
    let code: u16 = digits.parse().ok()?;
    let authority_order = lower.starts_with("urn:") || lower.contains("opengis.net/def/crs");
    Some((code, authority_order))
}

/// Si las coordenadas de un `srsName` vienen como (y, x) en lugar de (x, y).
fn swaps(code: u16, authority_order: bool) -> bool {
    if !authority_order {
        return false;
    }
    match hipso_crs::SpatialRef::from_epsg(u32::from(code)) {
        Ok(s) if s.is_geographic() => true,
        Ok(_) => NORTH_FIRST.contains(&code),
        Err(_) => false,
    }
}

/// El sistema de una geometría: el suyo, o el del primer ancestro o `boundedBy` que lo nombre.
fn srs_of(n: Node) -> Option<String> {
    n.ancestors()
        .find_map(|a| a.attribute("srsName").map(str::to_string))
}

/// Las posiciones de un texto de coordenadas: `posList` o `pos` (números separados por espacios, de
/// `dim` en `dim`) o `coordinates` de GML 2 (`x,y x,y`).
fn numbers(text: &str, dim: usize) -> Vec<[f64; 2]> {
    let v: Vec<f64> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(number)
        .collect();
    v.chunks_exact(dim.max(2)).map(|c| [c[0], c[1]]).collect()
}

/// Las posiciones de un elemento que contiene `posList`, `pos`, `pointProperty`… o `coordinates`.
fn positions(n: Node, swap: bool) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    let dim = |e: Node| -> usize {
        e.attribute("srsDimension")
            .or_else(|| n.attribute("srsDimension"))
            .and_then(|d| d.parse().ok())
            .unwrap_or(2)
    };
    for e in n.descendants() {
        if is(&e, "posList") {
            let d = dim(e);
            out.extend(numbers(e.text().unwrap_or(""), d));
        } else if is(&e, "pos") {
            let d = dim(e);
            out.extend(numbers(e.text().unwrap_or(""), d).into_iter().take(1));
        } else if is(&e, "coordinates") {
            let ts = e.attribute("ts").and_then(|t| t.chars().next()).unwrap_or(' ');
            let cs = e.attribute("cs").and_then(|t| t.chars().next()).unwrap_or(',');
            for tuple in e.text().unwrap_or("").split(|c: char| c == ts || (ts == ' ' && c.is_whitespace())) {
                let v: Vec<f64> = tuple.split(cs).filter_map(|s| number(s.trim())).collect();
                if v.len() >= 2 {
                    out.push([v[0], v[1]]);
                }
            }
        }
    }
    if swap {
        for p in &mut out {
            p.swap(0, 1);
        }
    }
    out
}

/// Una geometría ya leída: su clase y sus partes (los anillos con el exterior primero, para los
/// polígonos).
type Geom = (GeomKind, Vec<Vec<[f64; 2]>>);

/// Lee una geometría GML (el elemento `Point`, `Polygon`, `MultiSurface`…) y deja en `out` lo que
/// contiene. El sistema se anota en `epsg` la primera vez que se conoce.
fn geometry(n: Node, epsg: &mut Option<u16>, out: &mut Vec<Geom>) {
    let name = local(&n).to_ascii_lowercase();
    let (code, swap) = match srs_of(n).as_deref().and_then(epsg_of) {
        Some((c, auth)) => (Some(c), swaps(c, auth)),
        None => (None, false),
    };
    if epsg.is_none() {
        *epsg = code;
    }
    match name.as_str() {
        "point" => {
            if let Some(p) = positions(n, swap).first() {
                out.push((GeomKind::Point, vec![vec![*p]]));
            }
        }
        "linestring" | "curve" | "linestringsegment" | "linearring" => {
            let pts = positions(n, swap);
            if pts.len() >= 2 {
                out.push((GeomKind::Line, vec![pts]));
            }
        }
        "polygon" | "surface" | "polygonpatch" | "triangle" | "rectangle" => {
            let mut rings: Vec<Vec<[f64; 2]>> = Vec::new();
            // el anillo exterior es el primero que se encuentra; los huecos, los `interior`
            for e in n.descendants().filter(|e| is(e, "exterior") || is(e, "outerBoundaryIs") || is(e, "interior") || is(e, "innerBoundaryIs")) {
                let pts = positions(e, swap);
                if pts.len() >= 3 {
                    if is(&e, "exterior") || is(&e, "outerBoundaryIs") {
                        rings.insert(0, pts);
                    } else {
                        rings.push(pts);
                    }
                }
            }
            if !rings.is_empty() {
                out.push((GeomKind::Polygon, orient_rings(rings)));
            }
        }
        "multipoint" | "multicurve" | "multilinestring" | "multisurface" | "multipolygon" | "multigeometry" | "geometrycollection" | "compositecurve" | "compositesurface" => {
            for m in n.children().filter(Node::is_element) {
                // `pointMember`, `curveMembers`, `surfaceMember`… envuelven la geometría
                for g in m.children().filter(Node::is_element) {
                    if is_geometry(&g) {
                        geometry(g, epsg, out);
                    } else {
                        for h in g.children().filter(Node::is_element) {
                            if is_geometry(&h) {
                                geometry(h, epsg, out);
                            }
                        }
                    }
                }
                if is_geometry(&m) {
                    geometry(m, epsg, out);
                }
            }
        }
        _ => {}
    }
}

fn is_geometry(n: &Node) -> bool {
    matches!(
        local(n).to_ascii_lowercase().as_str(),
        "point" | "linestring" | "curve" | "polygon" | "surface" | "multipoint" | "multicurve" | "multilinestring" | "multisurface" | "multipolygon" | "multigeometry" | "geometrycollection" | "compositecurve" | "compositesurface" | "linearring"
    )
}

/// La primera geometría que contiene un elemento de propiedad, si la tiene.
fn geometry_in<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    n.descendants().skip(1).find(is_geometry)
}

/// Añade los atributos de una propiedad: texto simple, o las hojas de una propiedad anidada.
fn attributes(prop: Node, prefix: &str, depth: usize, out: &mut Vec<(String, String)>) {
    let name = if prefix.is_empty() { local(&prop).to_string() } else { format!("{prefix}_{}", local(&prop)) };
    let kids: Vec<Node> = prop.children().filter(Node::is_element).collect();
    if kids.is_empty() {
        let t = prop.text().map(str::trim).filter(|t| !t.is_empty());
        let href = prop.attributes().find(|a| a.name() == "href").map(|a| a.value());
        if let Some(v) = t.or(href) {
            out.push((name, v.to_string()));
        }
    } else if depth < 3 {
        for k in kids {
            attributes(k, &name, depth + 1, out);
        }
    }
}

/// Los elementos (en sentido de GML) de un documento: los hijos de cada `member`/`featureMember`
/// y de `featureMembers`.
fn features<'a, 'i>(doc: &'a Document<'i>) -> Vec<Node<'a, 'i>> {
    let mut out = Vec::new();
    for m in doc.descendants().filter(|n| n.is_element()) {
        let ln = local(&m).to_ascii_lowercase();
        if ln == "featuremember" || ln == "member" {
            if let Some(f) = m.children().find(Node::is_element) {
                out.push(f);
            }
        } else if ln == "featuremembers" {
            out.extend(m.children().filter(Node::is_element));
        }
    }
    out
}

/// Lee un texto GML como una capa.
pub(crate) fn parse(text: &str) -> Result<Layer> {
    let doc = Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| Error::Format(format!("no es un GML válido: {e}")))?;
    let members = features(&doc);
    if members.is_empty() {
        return Err(Error::Format("el GML no contiene elementos (featureMember)".into()));
    }
    let mut layer = Layer { kind: GeomKind::Point, feats: Vec::new(), epsg: None, skipped: 0, types: Vec::new(), fields: Vec::new() };
    let mut first = true;
    for f in members {
        let mut props: Vec<(String, String)> = Vec::new();
        if let Some(id) = f.attributes().find(|a| a.name() == "id").map(|a| a.value()) {
            props.push(("gml_id".into(), id.to_string()));
        }
        let mut geoms: Vec<Geom> = Vec::new();
        for p in f.children().filter(Node::is_element) {
            let ln = local(&p).to_ascii_lowercase();
            if ln == "boundedby" {
                continue;
            }
            if is_geometry(&p) {
                geometry(p, &mut layer.epsg, &mut geoms);
            } else if let Some(g) = geometry_in(p) {
                geometry(g, &mut layer.epsg, &mut geoms);
            } else {
                attributes(p, "", 0, &mut props);
            }
        }
        let Some(kind) = geoms.first().map(|g| g.0) else {
            layer.skipped += 1;
            continue;
        };
        let mut parts: Vec<Vec<[f64; 2]>> = Vec::new();
        for (k, p) in geoms {
            if k == kind {
                parts.extend(p);
            } else {
                layer.skipped += 1;
            }
        }
        if first {
            (layer.kind, first) = (kind, false);
        }
        if kind != layer.kind {
            layer.skipped += 1;
            continue;
        }
        if kind == GeomKind::Point {
            for p in parts {
                layer.feats.push(Feat { parts: vec![p], props: props.clone() });
            }
        } else {
            layer.feats.push(Feat { parts, props });
        }
    }
    Ok(layer)
}

/// El texto de un archivo GML.
fn text_of_file(path: &Path) -> Result<String> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_GML {
        return Err(Error::Format(format!("{}: GML de más de 1 GiB, demasiado grande para leerlo entero", path.display())));
    }
    let bytes = std::fs::read(path)?;
    Ok(match std::str::from_utf8(&bytes) {
        Ok(s) => s.to_string(),
        // el GML declara a veces iso-8859-1: cada byte es el carácter de ese número
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    })
}

pub(crate) fn read_layer(path: &Path) -> Result<Layer> {
    parse(&text_of_file(path)?)
}

/// Una capa GML para mostrar, con su sistema de coordenadas si lo declara y el número de elementos
/// que se dejaron fuera.
pub fn read_vector(path: &Path) -> Result<(VectorData, GeomKind, Option<u16>, usize)> {
    Ok(crate::geojson::vector_of(read_layer(path)?))
}

/// Los polígonos de un GML como regiones.
pub fn read_regions(path: &Path, opts: &crate::vector::ReadOptions) -> Result<Vec<crate::vector::Region>> {
    crate::geojson::regions_of(&read_layer(path)?, opts)
}

/// El sistema que declara un GML, leyendo lo mínimo.
pub fn epsg_hint(path: &Path) -> Option<u16> {
    read_layer(path).ok().and_then(|l| l.epsg)
}

/// El texto con los caracteres reservados de XML escapados y sin los que XML no admite.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

/// Los nombres de los campos como nombres de elemento XML, sin repetir. Un campo que se llamara
/// como una geometría (`point`, `polygon`…) se leería como tal: lleva un guion bajo detrás.
fn element_names(fields: &[String]) -> Vec<String> {
    let mut used: std::collections::HashSet<String> = ["geometria".to_string()].into();
    fields
        .iter()
        .map(|f| {
            let mut n: String = f
                .chars()
                .map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' })
                .collect();
            if !n.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                n.insert(0, '_');
            }
            let lower = n.to_ascii_lowercase();
            let geometry = matches!(
                lower.as_str(),
                "point" | "linestring" | "curve" | "polygon" | "surface" | "multipoint" | "multicurve" | "multilinestring" | "multisurface" | "multipolygon" | "multigeometry" | "geometrycollection" | "compositecurve" | "compositesurface" | "linearring" | "boundedby"
            );
            if geometry || lower.starts_with("xml") {
                n.push('_');
            }
            let base = n.clone();
            let mut k = 2;
            while !used.insert(n.clone()) {
                n = format!("{base}_{k}");
                k += 1;
            }
            n
        })
        .collect()
}

/// La geometría de un elemento; `srs` es el atributo `srsName` ya formado.
fn geometry_text(parts: &[Vec<[f64; 2]>], kind: GeomKind, srs: &str) -> String {
    let list = |l: &[[f64; 2]]| l.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(" ");
    let (items, multi, member): (Vec<String>, &str, &str) = match kind {
        GeomKind::Point => (
            parts.iter().flatten().map(|p| format!("<gml:pos>{} {}</gml:pos>", p[0], p[1])).collect(),
            "MultiPoint",
            "pointMember",
        ),
        GeomKind::Line => (
            parts.iter().filter(|l| l.len() >= 2).map(|l| format!("<gml:posList>{}</gml:posList>", list(l))).collect(),
            "MultiCurve",
            "curveMember",
        ),
        GeomKind::Polygon => (
            crate::geojson::polygons_of(parts)
                .iter()
                .map(|poly| {
                    poly.iter()
                        .enumerate()
                        .map(|(k, r)| {
                            let side = if k == 0 { "exterior" } else { "interior" };
                            format!("<gml:{side}><gml:LinearRing><gml:posList>{}</gml:posList></gml:LinearRing></gml:{side}>", list(r))
                        })
                        .collect()
                })
                .collect(),
            "MultiSurface",
            "surfaceMember",
        ),
    };
    let tag = match kind {
        GeomKind::Point => "Point",
        GeomKind::Line => "LineString",
        GeomKind::Polygon => "Polygon",
    };
    match items.as_slice() {
        [] => String::new(),
        [one] => format!("<gml:{tag}{srs}>{one}</gml:{tag}>"),
        many => {
            let members: String = many.iter().map(|g| format!("<gml:{member}><gml:{tag}>{g}</gml:{tag}></gml:{member}>")).collect();
            format!("<gml:{multi}{srs}>{members}</gml:{multi}>")
        }
    }
}

/// Escribe una capa como GML 3.2. El sistema se nombra en la forma corta (`EPSG:25830`), con las
/// coordenadas en el orden este y norte (o longitud y latitud). El campo `gml_id`, si está, da el
/// identificador de cada elemento en lugar de escribirse como atributo.
pub fn write_vector(path: &Path, d: &VectorData, kind: GeomKind, epsg: Option<u16>) -> Result<()> {
    use std::io::Write;
    crate::paths::ensure_parent(path)?;
    crate::paths::replace_atomic(path, |tmp| -> Result<()> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(tmp)?);
        writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
        writeln!(out, "<gml:FeatureCollection xmlns:gml=\"http://www.opengis.net/gml/3.2\" xmlns:h=\"urn:hipso\" gml:id=\"capa\">")?;
        let srs = epsg.map_or(String::new(), |e| format!(" srsName=\"EPSG:{e}\""));
        let names = element_names(&d.fields);
        let id_col = d.fields.iter().position(|f| f == "gml_id");
        let layer = element_names(&[crate::paths::stem(path)]).remove(0);
        let mut ids = std::collections::HashSet::new();
        for (i, f) in d.features.iter().enumerate() {
            let value = |c: usize| d.text.get(i).and_then(|r| r.get(c)).map_or("", String::as_str);
            let geometry = geometry_text(&f.parts, kind, &srs);
            if geometry.is_empty() {
                continue;
            }
            // el identificador debe ser un nombre XML y no repetirse
            let mut id = id_col
                .map(value)
                .filter(|v| !v.is_empty())
                .map(|v| element_names(&[v.to_string()]).remove(0))
                .unwrap_or_else(|| format!("{layer}.{}", i + 1));
            while !ids.insert(id.clone()) {
                id.push('_');
            }
            write!(out, "<gml:featureMember><h:{layer} gml:id=\"{}\"><h:geometria>{geometry}</h:geometria>", esc(&id))?;
            for (c, name) in names.iter().enumerate() {
                let v = value(c);
                if Some(c) != id_col && !v.is_empty() {
                    write!(out, "<h:{name}>{}</h:{name}>", esc(v))?;
                }
            }
            writeln!(out, "</h:{layer}></gml:featureMember>")?;
        }
        writeln!(out, "</gml:FeatureCollection>")?;
        out.flush()?;
        Ok(())
    })
}

/// Convierte un texto GML (la respuesta de un WFS) en un archivo GeoJSON con su sistema de
/// coordenadas, y devuelve cuántos elementos tiene y cuántos se dejaron fuera.
pub fn write_geojson(text: &str, path: &Path) -> Result<(usize, usize)> {
    let layer = parse(text)?;
    let (d, kind, epsg, skipped) = crate::geojson::vector_of(layer);
    let n = d.features.len();
    crate::geojson::write_vector(path, &d, kind, epsg)?;
    Ok((n, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GML32: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<wfs:FeatureCollection xmlns:wfs="http://www.opengis.net/wfs/2.0" xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:au="urn:x-inspire:specification:gmlas:AdministrativeUnits:3.0" numberReturned="2">
 <wfs:member><au:AdministrativeUnit gml:id="AU.1">
   <au:geometry><gml:MultiSurface srsName="urn:ogc:def:crs:EPSG::4258" srsDimension="2"><gml:surfaceMember><gml:Polygon>
     <gml:exterior><gml:LinearRing><gml:posList>40.0 -4.0 40.0 -3.0 41.0 -3.0 41.0 -4.0 40.0 -4.0</gml:posList></gml:LinearRing></gml:exterior>
     <gml:interior><gml:LinearRing><gml:posList>40.4 -3.6 40.6 -3.6 40.6 -3.4 40.4 -3.4 40.4 -3.6</gml:posList></gml:LinearRing></gml:interior>
   </gml:Polygon></gml:surfaceMember></gml:MultiSurface></au:geometry>
   <au:name><au:GeographicalName><au:text>Madrid</au:text></au:GeographicalName></au:name>
   <au:level>3rdOrder</au:level>
 </au:AdministrativeUnit></wfs:member>
 <wfs:member><au:AdministrativeUnit gml:id="AU.2">
   <au:geometry><gml:MultiSurface srsName="urn:ogc:def:crs:EPSG::4258"><gml:surfaceMember><gml:Polygon>
     <gml:exterior><gml:LinearRing><gml:posList>42.0 -4.0 42.0 -3.0 43.0 -3.0 42.0 -4.0</gml:posList></gml:LinearRing></gml:exterior>
   </gml:Polygon></gml:surfaceMember></gml:MultiSurface></au:geometry>
   <au:level>2ndOrder</au:level>
 </au:AdministrativeUnit></wfs:member>
</wfs:FeatureCollection>"#;

    #[test]
    fn gml32_inspire_swaps_lat_lon_flattens_names_and_keeps_holes() -> Result<()> {
        let l = parse(GML32)?;
        assert_eq!((l.kind, l.epsg, l.feats.len(), l.skipped), (GeomKind::Polygon, Some(4258), 2, 0));
        // el urn de EPSG da latitud y longitud: la primera x es una longitud, -4
        let first = &l.feats[0].parts[0][0];
        assert_eq!(*first, [-4.0, 40.0]);
        // un anillo exterior y un hueco en el primero
        assert_eq!(l.feats[0].parts.len(), 2);
        let props: std::collections::HashMap<_, _> = l.feats[0].props.iter().cloned().collect();
        assert_eq!(props.get("name_GeographicalName_text").map(String::as_str), Some("Madrid"));
        assert_eq!(props.get("level").map(String::as_str), Some("3rdOrder"));
        assert_eq!(props.get("gml_id").map(String::as_str), Some("AU.1"));
        Ok(())
    }

    #[test]
    fn short_epsg_name_and_projected_systems_keep_xy_order() -> Result<()> {
        let xml = r#"<wfs:FeatureCollection xmlns:wfs="http://www.opengis.net/wfs" xmlns:gml="http://www.opengis.net/gml">
 <gml:featureMember><t:P xmlns:t="t" fid="P.1"><t:the_geom><gml:Point srsName="EPSG:4326"><gml:coordinates>-3.7,40.4</gml:coordinates></gml:Point></t:the_geom><t:n>7</t:n></t:P></gml:featureMember>
 <gml:featureMember><t:P xmlns:t="t"><t:the_geom><gml:Point srsName="urn:ogc:def:crs:EPSG::25830"><gml:pos>440000 4474000</gml:pos></gml:Point></t:the_geom><t:n>8</t:n></t:P></gml:featureMember>
</wfs:FeatureCollection>"#;
        let l = parse(xml)?;
        assert_eq!((l.kind, l.epsg, l.feats.len()), (GeomKind::Point, Some(4326), 2));
        assert_eq!(l.feats[0].parts[0][0], [-3.7, 40.4]);
        // un sistema proyectado va este y norte aunque el nombre sea un urn
        assert_eq!(l.feats[1].parts[0][0], [440000.0, 4474000.0]);
        Ok(())
    }

    #[test]
    fn lines_curves_and_gml2_boundaries() -> Result<()> {
        let xml = r#"<gml:FeatureCollection xmlns:gml="http://www.opengis.net/gml">
 <gml:featureMember><r:R xmlns:r="r"><r:g><gml:LineString srsName="EPSG:25830"><gml:coordinates>0,0 10,0 10,10</gml:coordinates></gml:LineString></r:g></r:R></gml:featureMember>
 <gml:featureMember><r:R xmlns:r="r"><r:g><gml:MultiLineString srsName="EPSG:25830"><gml:lineStringMember><gml:LineString><gml:coordinates>1,1 2,2</gml:coordinates></gml:LineString></gml:lineStringMember><gml:lineStringMember><gml:LineString><gml:coordinates>3,3 4,4</gml:coordinates></gml:LineString></gml:lineStringMember></gml:MultiLineString></r:g></r:R></gml:featureMember>
</gml:FeatureCollection>"#;
        let l = parse(xml)?;
        assert_eq!((l.kind, l.epsg, l.feats.len()), (GeomKind::Line, Some(25830), 2));
        assert_eq!(l.feats[0].parts, vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]);
        assert_eq!(l.feats[1].parts.len(), 2);
        Ok(())
    }

    #[test]
    fn a_service_error_or_empty_collection_is_reported() {
        assert!(parse("<wfs:FeatureCollection xmlns:wfs=\"http://www.opengis.net/wfs/2.0\"/>").is_err());
        assert!(parse("no es xml").is_err());
    }

    #[test]
    fn a_written_layer_reads_back_with_its_system_fields_and_holes() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("hipso_gml_write_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let first = dir.join("in.geojson");
        write_geojson(GML32, &first)?;
        let (mut d, kind, epsg, _) = crate::geojson::read_vector(&first)?;
        // un nombre que se leería como geometría, y caracteres reservados
        d.fields.push("polygon".into());
        d.types.push(crate::fieldtype::FieldType::Text);
        for k in 0..d.text.len() {
            d.text[k].push("a < b & c".into());
            d.num[k].push(f64::NAN);
        }
        let out = dir.join("2 capa.gml");
        write_vector(&out, &d, kind, epsg)?;
        let (v, k2, e2, skipped) = read_vector(&out)?;
        assert_eq!((k2, e2, skipped, v.features.len()), (kind, epsg, 0, d.features.len()));
        for (a, b) in v.features.iter().zip(&d.features) {
            assert_eq!(a.parts, b.parts);
        }
        let c = v.fields.iter().position(|f| f == "polygon_");
        assert_eq!(c.map(|c| v.text[0][c].as_str()), Some("a < b & c"));
        assert!(v.fields.iter().any(|f| f == "level"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn writes_a_geojson_that_reads_back_with_its_system() -> Result<()> {
        let dir = std::env::temp_dir().join("hipso_gml_test");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("out.geojson");
        let (n, skipped) = write_geojson(GML32, &out)?;
        assert_eq!((n, skipped), (2, 0));
        let (v, kind, epsg, _) = crate::geojson::read_vector(&out)?;
        assert_eq!((kind, epsg, v.features.len()), (GeomKind::Polygon, Some(4258), 2));
        Ok(())
    }
}

//! Servicios de mapas en la red del Open Geospatial Consortium: WMS, WMTS y WFS. Esto lee la
//! respuesta de `GetCapabilities` (qué capas ofrece el servicio, en qué sistemas, formatos y estilos)
//! y construye las direcciones de las peticiones. No descarga nada: la red es cosa de la
//! aplicación, que pasa aquí el texto que recibe.
//!
//! WMS y WMTS se muestran como teselas de Web Mercator (EPSG:3857), igual que los mapas base de
//! las páginas web: una dirección con `{z}`, `{x}`, `{y}` (WMTS) o con `{bbox}` (WMS, donde cada
//! tesela es una petición `GetMap` con la extensión de esa tesela). WFS devuelve elementos, que se
//! descargan como GeoJSON y se abren como una capa vectorial más.
//!
//! Las normas son el WMS 1.1.1 y 1.3.0 (OGC 06-042), el WMTS 1.0.0 (OGC 07-057r7) y el WFS 1.1.0 y
//! 2.0.0 (OGC 09-025r2). La lectura ignora los espacios de nombres y busca por el nombre local, de
//! modo que vale para las variantes que escriben los servidores.

use roxmltree::{Document, Node};

use crate::{Error, Result};

/// Qué clase de servicio es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wms,
    Wmts,
    Wfs,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Wms => "WMS",
            Kind::Wmts => "WMTS",
            Kind::Wfs => "WFS",
        }
    }

    fn service(self) -> &'static str {
        self.label()
    }
}

/// Un conjunto de teselas de un WMTS que se puede servir en Web Mercator.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixSet {
    pub id: String,
    /// El texto que va antes del número de zoom en el identificador de cada nivel (`""`,
    /// `"EPSG:3857:"`, `"GoogleMapsCompatible:"`…).
    pub prefix: String,
    /// El zoom más grueso y el más fino del conjunto.
    pub zooms: (u8, u8),
}

/// Una capa (WMS, WMTS) o un tipo de elemento (WFS) del servicio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    /// El nombre con el que se pide al servicio.
    pub name: String,
    pub title: String,
    pub summary: String,
    /// Los sistemas de coordenadas que admite (`EPSG:3857`…).
    pub crs: Vec<String>,
    /// Longitud y latitud mínimas y máximas, cuando el servicio las da.
    pub bbox: Option<[f64; 4]>,
    pub styles: Vec<String>,
    pub formats: Vec<String>,
    /// Los conjuntos de teselas que ofrece la capa (WMTS): sus identificadores.
    pub matrix_sets: Vec<String>,
    /// La dirección de una tesela de un WMTS que se pide por ruta (`ResourceURL`), con sus huecos.
    pub resource: Option<String>,
}

/// Lo que dice un servicio de sí mismo.
#[derive(Clone, Debug, PartialEq)]
pub struct Capabilities {
    pub kind: Kind,
    pub version: String,
    pub title: String,
    /// La dirección a la que se envían las peticiones de mapa, tesela o elementos.
    pub endpoint: String,
    pub layers: Vec<Layer>,
    /// Los formatos de imagen del servicio (WMS) o de salida de elementos (WFS).
    pub formats: Vec<String>,
    /// Los conjuntos de teselas utilizables (WMTS).
    pub matrix_sets: Vec<MatrixSet>,
}

/// Una fuente de teselas lista para dibujar.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    /// La dirección de una tesela, con `{z}`, `{x}`, `{y}` o `{bbox}`.
    pub template: String,
    pub credit: String,
    pub max_zoom: u8,
}

fn name_is(n: &Node, local: &str) -> bool {
    n.is_element() && n.tag_name().name().eq_ignore_ascii_case(local)
}

fn children<'a, 'i>(n: Node<'a, 'i>, local: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| name_is(c, local))
}

fn child<'a, 'i>(n: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| name_is(c, local))
}

fn text_of(n: Node, local: &str) -> String {
    child(n, local)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

fn texts(n: Node, local: &str) -> Vec<String> {
    children(n, local)
        .filter_map(|c| c.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// El valor de un atributo por su nombre local (`href` vale para `xlink:href`).
fn attr<'a>(n: Node<'a, '_>, local: &str) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name().eq_ignore_ascii_case(local))
        .map(|a| a.value())
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn pair(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace();
    Some((number(it.next()?)?, number(it.next()?)?))
}

/// La dirección base de una petición: la dada sin los parámetros del servicio que se van a repetir.
fn clean_base(url: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, q),
        None => return url.to_string(),
    };
    let keep: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let k = p.split('=').next().unwrap_or("").to_ascii_lowercase();
            !matches!(
                k.as_str(),
                "service" | "request" | "version" | "layers" | "layer" | "styles" | "style"
                    | "format" | "bbox" | "width" | "height" | "crs" | "srs" | "transparent"
                    | "typename" | "typenames" | "outputformat" | "tilematrixset" | "tilematrix"
                    | "tilerow" | "tilecol" | "count" | "maxfeatures" | "srsname"
            ) && !p.is_empty()
        })
        .collect();
    if keep.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", keep.join("&"))
    }
}

/// Une una dirección base y parámetros sin duplicar `?` ni `&`.
fn with_query(base: &str, query: &str) -> String {
    let base = clean_base(base);
    let sep = if base.contains('?') {
        if base.ends_with('?') || base.ends_with('&') { "" } else { "&" }
    } else {
        "?"
    };
    format!("{base}{sep}{query}")
}

/// Codifica un valor para una dirección (todo salvo letras, cifras y `-_.~`; los dos puntos y la
/// coma se dejan, que los servidores los esperan tal cual en `LAYERS` y `BBOX`).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' | b',' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// La dirección para pedir las capacidades de un servicio. Si el usuario ya pegó una con
/// `GetCapabilities`, se respeta.
pub fn capabilities_url(base: &str, kind: Kind) -> String {
    let b = base.trim();
    if b.to_ascii_lowercase().contains("request=getcapabilities") {
        return b.to_string();
    }
    with_query(b, &format!("SERVICE={}&REQUEST=GetCapabilities", kind.service()))
}

/// Deduce de un texto de capacidades qué servicio es, para no obligar al usuario a elegirlo.
pub fn detect(xml: &str) -> Option<Kind> {
    let doc = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .ok()?;
    let root = doc.root_element().tag_name().name().to_ascii_lowercase();
    if root.contains("wms") || root.contains("wmt_ms") {
        Some(Kind::Wms)
    } else if root.contains("wfs") {
        Some(Kind::Wfs)
    } else if root == "capabilities" {
        // el WMTS llama a su raíz «Capabilities» en el espacio de nombres wmts
        let ns = doc.root_element().tag_name().namespace().unwrap_or("");
        (ns.contains("wmts") || doc.descendants().any(|n| name_is(&n, "TileMatrixSet")))
            .then_some(Kind::Wmts)
    } else {
        None
    }
}

/// Lee las capacidades de un servicio.
pub fn parse_capabilities(xml: &str) -> Result<Capabilities> {
    let doc = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| Error::Format(format!("la respuesta del servicio no es XML válido: {e}")))?;
    let root = doc.root_element();
    let rn = root.tag_name().name();
    if rn.eq_ignore_ascii_case("ServiceExceptionReport") || rn.eq_ignore_ascii_case("ExceptionReport") {
        let msg = doc
            .descendants()
            .find(|n| name_is(n, "ServiceException") || name_is(n, "ExceptionText"))
            .and_then(|n| n.text())
            .unwrap_or("el servicio devolvió un error")
            .trim()
            .to_string();
        return Err(Error::Format(format!("el servicio respondió con un error: {msg}")));
    }
    match detect(xml) {
        Some(Kind::Wms) => parse_wms(&doc),
        Some(Kind::Wmts) => parse_wmts(&doc),
        Some(Kind::Wfs) => parse_wfs(&doc),
        None => Err(Error::Format(
            "la respuesta no es de un servicio WMS, WMTS ni WFS (comprueba la dirección)".into(),
        )),
    }
}

fn parse_wms(doc: &Document) -> Result<Capabilities> {
    let root = doc.root_element();
    let version = attr(root, "version").unwrap_or("1.3.0").to_string();
    let title = child(root, "Service")
        .map(|s| text_of(s, "Title"))
        .unwrap_or_default();
    let capability = child(root, "Capability")
        .ok_or_else(|| Error::Format("el WMS no trae el apartado Capability".into()))?;
    let get_map = child(capability, "Request").and_then(|r| child(r, "GetMap"));
    let endpoint = get_map
        .and_then(|g| {
            g.descendants()
                .find(|n| name_is(n, "OnlineResource") && n.ancestors().any(|a| name_is(&a, "Get")))
        })
        .and_then(|n| attr(n, "href"))
        .unwrap_or("")
        .to_string();
    let formats = get_map.map(|g| texts(g, "Format")).unwrap_or_default();
    let mut layers = Vec::new();
    if let Some(top) = child(capability, "Layer") {
        walk_wms_layer(top, &[], None, &[], &mut layers);
    }
    Ok(Capabilities {
        kind: Kind::Wms,
        version,
        title,
        endpoint,
        layers,
        formats,
        matrix_sets: Vec::new(),
    })
}

/// Las capas de un WMS heredan de las que las contienen los sistemas, la extensión y los estilos.
fn walk_wms_layer(
    n: Node,
    crs_in: &[String],
    bbox_in: Option<[f64; 4]>,
    styles_in: &[String],
    out: &mut Vec<Layer>,
) {
    let mut crs = crs_in.to_vec();
    for c in texts(n, "CRS").into_iter().chain(texts(n, "SRS")) {
        // el WMS 1.1.1 junta varios en un solo elemento SRS separados por espacios
        for part in c.split_whitespace() {
            if !crs.iter().any(|x| x.eq_ignore_ascii_case(part)) {
                crs.push(part.to_string());
            }
        }
    }
    let mut bbox = bbox_in;
    if let Some(g) = child(n, "EX_GeographicBoundingBox") {
        let v = |k: &str| number(&text_of(g, k));
        if let (Some(w), Some(e), Some(s), Some(nn)) = (
            v("westBoundLongitude"),
            v("eastBoundLongitude"),
            v("southBoundLatitude"),
            v("northBoundLatitude"),
        ) {
            bbox = Some([w, s, e, nn]);
        }
    } else if let Some(b) = child(n, "LatLonBoundingBox") {
        let v = |k: &str| attr(b, k).and_then(number);
        if let (Some(w), Some(s), Some(e), Some(nn)) = (v("minx"), v("miny"), v("maxx"), v("maxy")) {
            bbox = Some([w, s, e, nn]);
        }
    }
    let mut styles = styles_in.to_vec();
    for s in children(n, "Style") {
        let name = text_of(s, "Name");
        if !name.is_empty() && !styles.contains(&name) {
            styles.push(name);
        }
    }
    let name = text_of(n, "Name");
    if !name.is_empty() {
        out.push(Layer {
            name,
            title: text_of(n, "Title"),
            summary: text_of(n, "Abstract"),
            crs: crs.clone(),
            bbox,
            styles: styles.clone(),
            ..Default::default()
        });
    }
    for sub in children(n, "Layer") {
        walk_wms_layer(sub, &crs, bbox, &styles, out);
    }
}

fn parse_wmts(doc: &Document) -> Result<Capabilities> {
    let root = doc.root_element();
    let version = attr(root, "version").unwrap_or("1.0.0").to_string();
    let title = child(root, "ServiceIdentification")
        .map(|s| text_of(s, "Title"))
        .unwrap_or_default();
    // la dirección de GetTile está en OperationsMetadata
    let endpoint = doc
        .descendants()
        .filter(|n| name_is(n, "Operation") && attr(*n, "name").is_some_and(|v| v.eq_ignore_ascii_case("GetTile")))
        .find_map(|op| {
            op.descendants()
                .find(|n| name_is(n, "Get") && attr(*n, "href").is_some())
                .and_then(|g| attr(g, "href"))
        })
        .unwrap_or("")
        .to_string();
    let contents = child(root, "Contents")
        .ok_or_else(|| Error::Format("el WMTS no trae el apartado Contents".into()))?;
    let mut sets = Vec::new();
    for s in children(contents, "TileMatrixSet") {
        if let Some(m) = web_mercator_set(s) {
            sets.push(m);
        }
    }
    let mut layers = Vec::new();
    for l in children(contents, "Layer") {
        let mut layer = Layer {
            name: text_of(l, "Identifier"),
            title: text_of(l, "Title"),
            summary: text_of(l, "Abstract"),
            formats: texts(l, "Format"),
            ..Default::default()
        };
        for s in children(l, "Style") {
            let id = text_of(s, "Identifier");
            if !id.is_empty() {
                layer.styles.push(id);
            }
        }
        for link in children(l, "TileMatrixSetLink") {
            let id = text_of(link, "TileMatrixSet");
            if !id.is_empty() {
                layer.matrix_sets.push(id);
            }
        }
        if let Some(b) = child(l, "WGS84BoundingBox")
            && let (Some(lo), Some(hi)) = (pair(&text_of(b, "LowerCorner")), pair(&text_of(b, "UpperCorner")))
        {
            layer.bbox = Some([lo.0, lo.1, hi.0, hi.1]);
        }
        layer.resource = children(l, "ResourceURL")
            .find(|r| attr(*r, "resourceType").is_none_or(|t| t.eq_ignore_ascii_case("tile")))
            .and_then(|r| attr(r, "template"))
            .map(str::to_string);
        if !layer.name.is_empty() {
            layers.push(layer);
        }
    }
    let formats = {
        let mut f: Vec<String> = layers.iter().flat_map(|l| l.formats.clone()).collect();
        f.sort();
        f.dedup();
        f
    };
    Ok(Capabilities {
        kind: Kind::Wmts,
        version,
        title,
        endpoint,
        layers,
        formats,
        matrix_sets: sets,
    })
}

/// La escala del nivel 0 de Web Mercator con píxeles de 0,28 mm, como la fija el WMTS.
const SCALE_Z0: f64 = 559_082_264.028_717_8;

/// Un conjunto de teselas es utilizable aquí si está en Web Mercator con teselas de 256 píxeles
/// y niveles que son los zooms habituales (cada uno con la mitad de escala que el anterior).
fn web_mercator_set(s: Node) -> Option<MatrixSet> {
    let id = text_of(s, "Identifier");
    let crs = text_of(s, "SupportedCRS").to_ascii_lowercase();
    if !(crs.contains("3857") || crs.contains("900913") || crs.contains("3785") || crs.contains("102100")) {
        return None;
    }
    let mut levels: Vec<(u8, String)> = Vec::new();
    for m in children(s, "TileMatrix") {
        let mid = text_of(m, "Identifier");
        let scale = number(&text_of(m, "ScaleDenominator"))?;
        let (tw, th) = (number(&text_of(m, "TileWidth"))?, number(&text_of(m, "TileHeight"))?);
        if (tw - 256.0).abs() > 0.5 || (th - 256.0).abs() > 0.5 {
            return None;
        }
        let z = (SCALE_Z0 / scale).log2();
        if (z - z.round()).abs() > 0.02 || !(0.0..=30.0).contains(&z.round()) {
            return None;
        }
        levels.push((z.round() as u8, mid));
    }
    levels.sort_by_key(|l| l.0);
    let (z0, first) = levels.first()?.clone();
    // el identificador de cada nivel es «prefijo + número de zoom»
    let prefix = first.strip_suffix(&z0.to_string())?.to_string();
    if !levels.iter().all(|(z, m)| *m == format!("{prefix}{z}")) {
        return None;
    }
    Some(MatrixSet {
        id,
        prefix,
        zooms: (z0, levels.last()?.0),
    })
}

fn parse_wfs(doc: &Document) -> Result<Capabilities> {
    let root = doc.root_element();
    let version = attr(root, "version").unwrap_or("2.0.0").to_string();
    let title = doc
        .descendants()
        .find(|n| name_is(n, "ServiceIdentification") || name_is(n, "Service"))
        .map(|s| text_of(s, "Title"))
        .unwrap_or_default();
    let endpoint = doc
        .descendants()
        .filter(|n| name_is(n, "Operation") && attr(*n, "name").is_some_and(|v| v.eq_ignore_ascii_case("GetFeature")))
        .find_map(|op| {
            op.descendants()
                .find(|n| name_is(n, "Get") && attr(*n, "href").is_some())
                .and_then(|g| attr(g, "href"))
        })
        // el WFS 1.0.0 lo pone en Capability/Request/GetFeature/DCPType/HTTP/Get/@onlineResource
        .or_else(|| {
            doc.descendants()
                .find(|n| name_is(n, "GetFeature") && n.parent().is_some_and(|p| name_is(&p, "Request")))
                .and_then(|g| g.descendants().find(|n| name_is(n, "Get")))
                .and_then(|g| attr(g, "onlineResource"))
        })
        .unwrap_or("")
        .to_string();
    // los formatos de salida que acepta GetFeature (WFS 1.1/2.0)
    let mut formats = Vec::new();
    for op in doc
        .descendants()
        .filter(|n| name_is(n, "Operation") && attr(*n, "name").is_some_and(|v| v.eq_ignore_ascii_case("GetFeature")))
    {
        for p in op.descendants().filter(|n| name_is(n, "Parameter") && attr(*n, "name").is_some_and(|v| v.eq_ignore_ascii_case("outputFormat"))) {
            for v in p.descendants().filter(|n| name_is(n, "Value")) {
                if let Some(t) = v.text() {
                    formats.push(t.trim().to_string());
                }
            }
        }
    }
    let mut layers = Vec::new();
    for ft in doc.descendants().filter(|n| name_is(n, "FeatureType")) {
        let name = text_of(ft, "Name");
        if name.is_empty() {
            continue;
        }
        let mut crs = texts(ft, "DefaultCRS");
        crs.extend(texts(ft, "DefaultSRS"));
        crs.extend(texts(ft, "OtherCRS"));
        crs.extend(texts(ft, "OtherSRS"));
        let mut layer = Layer {
            name,
            title: text_of(ft, "Title"),
            summary: text_of(ft, "Abstract"),
            crs,
            ..Default::default()
        };
        if let Some(b) = child(ft, "WGS84BoundingBox")
            && let (Some(lo), Some(hi)) = (pair(&text_of(b, "LowerCorner")), pair(&text_of(b, "UpperCorner")))
        {
            layer.bbox = Some([lo.0, lo.1, hi.0, hi.1]);
        } else if let Some(b) = child(ft, "LatLongBoundingBox") {
            let v = |k: &str| attr(b, k).and_then(number);
            if let (Some(w), Some(s), Some(e), Some(nn)) = (v("minx"), v("miny"), v("maxx"), v("maxy")) {
                layer.bbox = Some([w, s, e, nn]);
            }
        }
        layers.push(layer);
    }
    Ok(Capabilities {
        kind: Kind::Wfs,
        version,
        title,
        endpoint,
        layers,
        formats,
        matrix_sets: Vec::new(),
    })
}

fn is_web_mercator(code: &str) -> bool {
    let c = code.to_ascii_uppercase();
    c.ends_with(":3857") || c.ends_with("::3857") || c.ends_with(":900913") || c.ends_with(":3785") || c.ends_with(":102100") || c.ends_with(":102113")
}

/// El mejor formato de imagen: PNG si lo hay (admite transparencia), después JPEG.
fn best_image_format(formats: &[String]) -> String {
    let find = |needle: &str| {
        formats
            .iter()
            .find(|f| f.to_ascii_lowercase().contains(needle))
            .cloned()
    };
    find("png")
        .or_else(|| find("jpeg"))
        .or_else(|| find("jpg"))
        .or_else(|| formats.first().cloned())
        .unwrap_or_else(|| "image/png".into())
}

/// La fuente de teselas de una capa WMS.
///
/// Cada tesela es una petición `GetMap` de 256×256 píxeles en EPSG:3857 con la extensión de la
/// tesela en `{bbox}`. Para el WMS 1.3.0 el orden de los ejes de EPSG:3857 es este-norte, así que
/// la extensión va como en las teselas.
pub fn wms_source(c: &Capabilities, layer: &Layer, base_url: &str, style: &str, format: Option<&str>) -> Result<Source> {
    let code = layer
        .crs
        .iter()
        .find(|x| is_web_mercator(x))
        .cloned()
        .ok_or_else(|| {
            Error::Unsupported(format!(
                "la capa «{}» no ofrece Web Mercator (EPSG:3857), que es lo que necesita el mapa; ofrece: {}",
                layer.name,
                if layer.crs.is_empty() { "ninguno".to_string() } else { layer.crs.join(", ") }
            ))
        })?;
    let format = match format {
        Some(f) => f.to_string(),
        None => best_image_format(&c.formats),
    };
    let transparent = if format.to_ascii_lowercase().contains("png") || format.to_ascii_lowercase().contains("gif") {
        "&TRANSPARENT=TRUE"
    } else {
        ""
    };
    let v13 = c.version.starts_with("1.3");
    let crs_key = if v13 { "CRS" } else { "SRS" };
    let base = if c.endpoint.is_empty() { base_url } else { &c.endpoint };
    let query = format!(
        "SERVICE=WMS&VERSION={}&REQUEST=GetMap&LAYERS={}&STYLES={}&FORMAT={}{transparent}&{crs_key}={}&WIDTH=256&HEIGHT=256&BBOX={{bbox}}",
        if v13 { "1.3.0" } else { "1.1.1" },
        encode(&layer.name),
        encode(style),
        encode(&format),
        encode(&code),
    );
    Ok(Source {
        name: if layer.title.is_empty() { layer.name.clone() } else { layer.title.clone() },
        template: with_query(base, &query),
        credit: if c.title.is_empty() { "servicio WMS".into() } else { format!("{} (WMS)", c.title) },
        max_zoom: 19,
    })
}

/// La fuente de teselas de una capa WMTS en un conjunto de teselas de Web Mercator.
pub fn wmts_source(c: &Capabilities, layer: &Layer, set: &str, style: &str, format: Option<&str>, base_url: &str) -> Result<Source> {
    let m = c
        .matrix_sets
        .iter()
        .find(|m| m.id == set)
        .ok_or_else(|| {
            Error::Unsupported(format!(
                "el conjunto de teselas «{set}» no está en Web Mercator con teselas de 256 píxeles; el mapa solo las muestra así"
            ))
        })?;
    let format = match format {
        Some(f) => f.to_string(),
        None => best_image_format(&layer.formats),
    };
    let template = if let Some(r) = &layer.resource {
        r.replace("{TileMatrixSet}", &m.id)
            .replace("{Style}", style)
            .replace("{style}", style)
            .replace("{TileMatrix}", &format!("{}{{z}}", m.prefix))
            .replace("{TileCol}", "{x}")
            .replace("{TileRow}", "{y}")
    } else {
        let base = if c.endpoint.is_empty() { base_url } else { &c.endpoint };
        with_query(
            base,
            &format!(
                "SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER={}&STYLE={}&TILEMATRIXSET={}&TILEMATRIX={}{{z}}&TILEROW={{y}}&TILECOL={{x}}&FORMAT={}",
                encode(&layer.name),
                encode(style),
                encode(&m.id),
                encode(&m.prefix),
                encode(&format),
            ),
        )
    };
    Ok(Source {
        name: if layer.title.is_empty() { layer.name.clone() } else { layer.title.clone() },
        template,
        credit: if c.title.is_empty() { "servicio WMTS".into() } else { format!("{} (WMTS)", c.title) },
        max_zoom: m.zooms.1.min(22),
    })
}

/// Los formatos de respuesta que se prueban, por orden, al preguntar a un WMS qué hay en un punto.
pub const INFO_FORMATS: [&str; 4] = ["text/plain", "application/json", "text/html", "application/vnd.ogc.gml"];

/// La búsqueda de `clave=` sin distinguir mayúsculas; devuelve la posición del valor.
fn param_at(url: &str, key: &str) -> Option<usize> {
    let lower = url.to_ascii_lowercase();
    let pat = format!("{}=", key.to_ascii_lowercase());
    let mut from = 0;
    while let Some(i) = lower[from..].find(&pat) {
        let at = from + i;
        if at == 0 || matches!(lower.as_bytes()[at - 1], b'?' | b'&') {
            return Some(at + pat.len());
        }
        from = at + pat.len();
    }
    None
}

/// El valor de un parámetro de una dirección.
fn param_value<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let at = param_at(url, key)?;
    Some(url[at..].split('&').next().unwrap_or(""))
}

/// La petición `GetFeatureInfo` que corresponde a una capa WMS dibujada con la plantilla
/// `template` (la de `wms_source`): pregunta por el punto (`x`, `y`, en metros de Web Mercator) en
/// una ventana de 256×256 píxeles de `metres_per_px` metros, con el punto en su centro, y pide la
/// respuesta en `format`. `None` si la plantilla no es de un WMS.
pub fn feature_info_url(template: &str, x: f64, y: f64, metres_per_px: f64, format: &str) -> Option<String> {
    if !template.contains("{bbox}") || param_value(template, "request")?.to_ascii_lowercase() != "getmap" {
        return None;
    }
    let layers = param_value(template, "layers")?.to_string();
    let v13 = param_value(template, "version").is_some_and(|v| v.starts_with("1.3"));
    let half = 128.0 * metres_per_px;
    let bbox = format!("{:.6},{:.6},{:.6},{:.6}", x - half, y - half, x + half, y + half);
    let at = param_at(template, "request")?;
    let end = at + template[at..].find('&').unwrap_or(template.len() - at);
    let mut url = format!("{}GetFeatureInfo{}", &template[..at], &template[end..]).replace("{bbox}", &bbox);
    let pixel = if v13 { "I=128&J=128" } else { "X=128&Y=128" };
    url.push_str(&format!("&QUERY_LAYERS={layers}&INFO_FORMAT={}&FEATURE_COUNT=5&{pixel}", encode(format)));
    Some(url)
}

/// Las líneas de texto de la respuesta de un `GetFeatureInfo`: texto plano tal cual, y de HTML, GML o
/// JSON lo que queda al quitar las etiquetas. Vacío si el servidor contestó con un error o sin
/// elementos.
pub fn feature_info_lines(body: &str) -> Vec<String> {
    let t = body.trim();
    if t.is_empty() || t.contains("ServiceException") || t.contains("ExceptionReport") {
        return Vec::new();
    }
    let mut text = String::new();
    if t.starts_with('{') || t.starts_with('[') {
        // JSON: cada propiedad en su línea, sin la geometría
        for part in t.replace(['{', '}', '[', ']'], "\n").split(['\n', ',']) {
            let p = part.trim();
            let low = p.to_ascii_lowercase();
            if p.is_empty()
                || low.starts_with("\"type\"")
                || low.starts_with("\"geometry\"")
                || low.starts_with("\"coordinates\"")
                || low.starts_with("\"crs\"")
                || low.starts_with("\"bbox\"")
                || low.starts_with("\"features\"")
                || low.starts_with("\"properties\"")
                || low.starts_with("\"name\"")
                || p.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-')
            {
                continue;
            }
            text.push_str(&p.replace('"', "").replacen(':', " = ", 1));
            text.push('\n');
        }
    } else {
        // marcado: se quitan las etiquetas, y los bloques de estilos y guiones con su contenido
        let mut skip: Option<&str> = None;
        let mut rest = t;
        while let Some(i) = rest.find('<') {
            if skip.is_none() {
                text.push_str(&rest[..i]);
            }
            let Some(j) = rest[i..].find('>') else {
                break;
            };
            let tag = rest[i + 1..i + j].trim().to_ascii_lowercase();
            let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
            match skip {
                Some(s) if tag.starts_with('/') && name == s => skip = None,
                None if matches!(name, "style" | "script") && !tag.starts_with('/') => {
                    skip = Some(if name == "style" { "style" } else { "script" })
                }
                None if matches!(name, "br" | "p" | "tr" | "div" | "li" | "table" | "h1" | "h2" | "h3" | "td" | "th") => {
                    text.push(if matches!(name, "td" | "th") { '\t' } else { '\n' })
                }
                // GML: cada etiqueta de campo con espacio de nombres abre línea nueva
                None if !tag.starts_with('/') && tag.contains(':') => text.push('\n'),
                _ => {}
            }
            rest = &rest[i + j + 1..];
        }
        if skip.is_none() {
            text.push_str(rest);
        }
    }
    let text = text.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() || out.last() == Some(&l) {
            continue;
        }
        out.push(l.chars().take(160).collect());
        if out.len() == 24 {
            break;
        }
    }
    out
}

/// Una fuente a partir de una dirección con `{z}`, `{x}` y `{y}` (XYZ), o con `{bbox}` (WMS ya
/// armado por el usuario). Devuelve un error con lo que falta cuando no sirve.
pub fn xyz_source(name: &str, template: &str) -> Result<Source> {
    let t = template.trim();
    let tiles = t.contains("{z}") && t.contains("{x}") && t.contains("{y}");
    if !tiles && !t.contains("{bbox}") {
        return Err(Error::Format(
            "la dirección debe llevar {z}, {x} y {y} (teselas XYZ) o {bbox} (una petición WMS por tesela)".into(),
        ));
    }
    if !(t.starts_with("http://") || t.starts_with("https://")) {
        return Err(Error::Format("la dirección debe empezar por http:// o https://".into()));
    }
    Ok(Source {
        name: name.to_string(),
        template: t.to_string(),
        credit: "servicio web".into(),
        max_zoom: 19,
    })
}


/// Lo más que se lee de la respuesta de un servicio: las capacidades de un servicio grande pasan
/// de varios megabytes, pero no de esto.
const MAX_BODY: u64 = 64 << 20;

/// El texto de una respuesta: UTF-8 y, si no lo es (el WMS del Catastro declara `iso-8859-1`),
/// Latin-1, donde cada byte es el carácter de ese número.
pub fn decode_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Descarga el texto de una dirección (capacidades de un servicio, elementos de un WFS), con un
/// tiempo límite de 45 s y sin pasar de 64 MiB. Se identifica con el nombre del programa y su
/// versión, como piden las condiciones de los servicios públicos.
pub fn fetch_text(url: &str) -> Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("HIPSO/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(45)))
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(c) => Error::Format(format!("el servidor respondió con el estado {c} ({url})")),
        e => Error::Format(format!("no se pudo conectar con el servicio: {e}")),
    })?;
    let bytes = r
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| Error::Format(format!("no se pudo leer la respuesta del servicio: {e}")))?;
    Ok(decode_text(&bytes))
}

/// Qué servicio es una dirección y qué ofrece: pide las capacidades (probando WMS, WMTS y WFS según
/// lo que la dirección sugiera, y los otros si el primero no responde un servicio) y las lee.
pub fn connect(url: &str) -> Result<(Capabilities, String)> {
    let url = {
        let u = url.trim();
        if u.starts_with("http://") || u.starts_with("https://") { u.to_string() } else { format!("https://{u}") }
    };
    let lower = url.to_ascii_lowercase();
    let guess = if lower.contains("service=wmts") || lower.contains("/wmts") {
        Kind::Wmts
    } else if lower.contains("service=wfs") || lower.contains("/wfs") {
        Kind::Wfs
    } else {
        Kind::Wms
    };
    let mut order = vec![guess];
    order.extend([Kind::Wms, Kind::Wmts, Kind::Wfs].into_iter().filter(|k| *k != guess));
    let mut last = None;
    for kind in order {
        match fetch_text(&capabilities_url(&url, kind)).and_then(|t| parse_capabilities(&t)) {
            Ok(c) => return Ok((c, url)),
            Err(e) => last = last.or(Some(e)),
        }
    }
    Err(last.unwrap_or_else(|| Error::Format("no se pudo conectar con el servicio".into())))
}

/// Un cuadro de longitud y latitud (oeste, sur, este, norte) para limitar los elementos de un WFS.
pub type LonLatBox = [f64; 4];

/// Si el servicio ofrece GeoJSON como formato de salida.
fn json_format(c: &Capabilities) -> Option<String> {
    c.formats
        .iter()
        .find(|f| {
            let l = f.to_ascii_lowercase();
            l.contains("json") && !l.contains("jsonp")
        })
        .cloned()
}

/// La dirección para descargar elementos de un WFS.
///
/// Se pide GeoJSON si el servicio lo ofrece, en longitud y latitud; si no, GML, que todos los
/// servicios dan (los de INSPIRE solo hablan GML), en el sistema propio de la capa. El WFS 2.0
/// llama `typeNames` y `count` a lo que el 1.x llama `typeName` y `maxFeatures`.
///
/// El cuadro lleva un orden de ejes que depende de cómo se nombre el sistema: con `EPSG:4326`,
/// los servicios de GeoJSON lo toman como longitud y latitud; con el `urn:ogc:def:crs:EPSG::4326`
/// que exige la norma para GML, como latitud y longitud.
pub fn wfs_url(c: &Capabilities, layer: &Layer, base_url: &str, bbox: Option<LonLatBox>, max_features: Option<u32>) -> String {
    let v2 = c.version.starts_with('2');
    let json = json_format(c);
    let mut q = format!(
        "SERVICE=WFS&VERSION={}&REQUEST=GetFeature&{}={}",
        if v2 { "2.0.0" } else { "1.1.0" },
        if v2 { "TYPENAMES" } else { "TYPENAME" },
        encode(&layer.name),
    );
    if let Some(f) = &json {
        q.push_str(&format!("&OUTPUTFORMAT={}&SRSNAME=EPSG:4326", encode(f)));
    }
    if let Some(n) = max_features {
        q.push_str(&format!("&{}={n}", if v2 { "COUNT" } else { "MAXFEATURES" }));
    }
    if let Some(b) = bbox {
        if json.is_some() {
            q.push_str(&format!("&BBOX={},{},{},{},EPSG:4326", b[0], b[1], b[2], b[3]));
        } else {
            q.push_str(&format!("&BBOX={},{},{},{},urn:ogc:def:crs:EPSG::4326", b[1], b[0], b[3], b[2]));
        }
    }
    let base = if c.endpoint.is_empty() { base_url } else { &c.endpoint };
    with_query(base, &q)
}

/// Guarda la respuesta de un WFS (GeoJSON o GML) como un archivo GeoJSON que HIPSO abre, y
/// devuelve cuántos elementos tiene.
pub fn wfs_save(body: &str, path: &std::path::Path) -> Result<usize> {
    let t = body.trim_start();
    if t.starts_with('<') && (t.contains("FeatureCollection") || t.contains("featureMember")) && !t.contains("ExceptionReport") {
        // una colección vacía (nada en esa zona) no es un error del servicio
        if !t.contains("member") {
            return Ok(0);
        }
        let (n, _) = crate::gml::write_geojson(t, path)?;
        return Ok(n);
    }
    let json = wfs_to_geojson(body)?;
    crate::paths::write_atomic(path, &json)?;
    Ok(json.matches("\"Feature\"").count().saturating_sub(1))
}

/// Pasa la respuesta de un WFS a un GeoJSON que HIPSO sabe abrir: si no declara sistema de
/// coordenadas, es longitud y latitud (WGS 84, RFC 7946), y se anota para que no se pregunte.
/// Falla con el mensaje del servicio cuando lo que llegó es un informe de excepción.
pub fn wfs_to_geojson(body: &str) -> Result<String> {
    let t = body.trim_start();
    if t.starts_with('<') {
        let msg = Document::parse(t)
            .ok()
            .and_then(|d| {
                d.descendants()
                    .find(|n| name_is(n, "ExceptionText") || name_is(n, "ServiceException"))
                    .and_then(|n| n.text().map(|s| s.trim().to_string()))
            })
            .unwrap_or_else(|| "el servicio no devolvió GeoJSON (¿no admite ese formato de salida?)".into());
        return Err(Error::Format(format!("el servicio respondió con un error: {msg}")));
    }
    if !t.starts_with('{') || !t.contains("\"features\"") {
        return Err(Error::Format("la respuesta del servicio no es una colección GeoJSON".into()));
    }
    if t.contains("\"crs\"") {
        return Ok(t.to_string());
    }
    // se añade el miembro crs justo tras la llave de apertura de la colección
    let at = t.find('{').map_or(0, |i| i + 1);
    Ok(format!(
        "{}\"crs\":{{\"type\":\"name\",\"properties\":{{\"name\":\"urn:ogc:def:crs:EPSG::4326\"}}}},{}",
        &t[..at],
        &t[at..]
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wms_tile_template_becomes_a_feature_info_request() {
        let tpl = "https://w/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=a:b&STYLES=&FORMAT=image/png&TRANSPARENT=TRUE&CRS=EPSG:3857&WIDTH=256&HEIGHT=256&BBOX={bbox}";
        let u = feature_info_url(tpl, 1000.0, 2000.0, 2.0, "text/plain").unwrap();
        assert!(u.contains("REQUEST=GetFeatureInfo&LAYERS=a:b"), "{u}");
        assert!(u.contains("BBOX=744.000000,1744.000000,1256.000000,2256.000000"), "{u}");
        assert!(u.contains("QUERY_LAYERS=a:b") && u.contains("I=128&J=128") && u.contains("INFO_FORMAT=text/plain"), "{u}");
        let old = tpl.replace("1.3.0", "1.1.1").replace("CRS=", "SRS=");
        assert!(feature_info_url(&old, 0.0, 0.0, 1.0, "text/html").unwrap().contains("X=128&Y=128"));
        assert!(feature_info_url("https://t/{z}/{x}/{y}.png", 0.0, 0.0, 1.0, "text/plain").is_none());
    }

    #[test]
    fn feature_info_answers_become_lines() {
        assert_eq!(feature_info_lines("Results\n  parcela = 12\n  uso = olivar"), vec!["Results", "parcela = 12", "uso = olivar"]);
        let html = "<html><style>p{}</style><body><table><tr><td>uso</td><td>olivar</td></tr></table></body></html>";
        assert_eq!(feature_info_lines(html), vec!["uso olivar"]);
        let json = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]},"properties":{"uso":"olivar","area":12}}]}"#;
        assert_eq!(feature_info_lines(json), vec!["uso = olivar", "area = 12"]);
        assert!(feature_info_lines("<ServiceExceptionReport><ServiceException>x</ServiceException></ServiceExceptionReport>").is_empty());
        assert!(feature_info_lines("  ").is_empty());
    }

    use super::*;

    const WMS_130: &str = r#"<?xml version="1.0"?>
<WMS_Capabilities version="1.3.0" xmlns="http://www.opengis.net/wms" xmlns:xlink="http://www.w3.org/1999/xlink">
 <Service><Name>WMS</Name><Title>Servicio de prueba</Title></Service>
 <Capability>
  <Request>
   <GetMap><Format>image/jpeg</Format><Format>image/png</Format>
    <DCPType><HTTP><Get><OnlineResource xlink:href="https://ejemplo.es/wms?"/></Get></HTTP></DCPType></GetMap>
  </Request>
  <Layer>
   <Title>Raíz</Title><CRS>EPSG:4326</CRS><CRS>EPSG:3857</CRS>
   <EX_GeographicBoundingBox><westBoundLongitude>-10</westBoundLongitude><eastBoundLongitude>4</eastBoundLongitude><southBoundLatitude>35</southBoundLatitude><northBoundLatitude>44</northBoundLatitude></EX_GeographicBoundingBox>
   <Layer queryable="1"><Name>orto</Name><Title>Ortofoto</Title><Abstract>Ortofoto de España</Abstract><Style><Name>default</Name><Title>Por defecto</Title></Style></Layer>
   <Layer><Name>solo4326</Name><Title>Otra</Title><CRS>EPSG:25830</CRS></Layer>
   <Layer><Title>Carpeta sin nombre</Title><Layer><Name>hija</Name><Title>Hija</Title></Layer></Layer>
  </Layer>
 </Capability>
</WMS_Capabilities>"#;

    #[test]
    fn wms_130_layers_inherit_and_build_a_getmap_template() -> Result<()> {
        let c = parse_capabilities(WMS_130)?;
        assert_eq!((c.kind, c.version.as_str(), c.title.as_str()), (Kind::Wms, "1.3.0", "Servicio de prueba"));
        assert_eq!(c.endpoint, "https://ejemplo.es/wms?");
        let names: Vec<&str> = c.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["orto", "solo4326", "hija"]);
        let orto = &c.layers[0];
        assert!(orto.crs.contains(&"EPSG:3857".to_string()));
        assert_eq!(orto.bbox, Some([-10.0, 35.0, 4.0, 44.0]));
        assert_eq!(orto.styles, ["default"]);
        let s = wms_source(&c, orto, "https://ejemplo.es/wms", "default", None)?;
        assert_eq!(
            s.template,
            "https://ejemplo.es/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=orto&STYLES=default&FORMAT=image/png&TRANSPARENT=TRUE&CRS=EPSG:3857&WIDTH=256&HEIGHT=256&BBOX={bbox}"
        );
        // una capa heredada de una carpeta sin nombre también hereda sus sistemas
        assert!(c.layers[2].crs.contains(&"EPSG:3857".to_string()));
        Ok(())
    }

    #[test]
    fn a_layer_without_web_mercator_is_refused_with_the_reason() -> Result<()> {
        let c = parse_capabilities(
            r#"<WMT_MS_Capabilities version="1.1.1"><Service><Title>S</Title></Service><Capability>
            <Request><GetMap><Format>image/png</Format><DCPType><HTTP><Get><OnlineResource xlink:href="http://x/wms" xmlns:xlink="http://www.w3.org/1999/xlink"/></Get></HTTP></DCPType></GetMap></Request>
            <Layer><Name>a</Name><Title>A</Title><SRS>EPSG:4326 EPSG:25830</SRS><LatLonBoundingBox minx="-9" miny="36" maxx="3" maxy="43"/></Layer></Capability></WMT_MS_Capabilities>"#,
        )?;
        assert_eq!(c.layers[0].crs, ["EPSG:4326", "EPSG:25830"]);
        assert_eq!(c.layers[0].bbox, Some([-9.0, 36.0, 3.0, 43.0]));
        let err = wms_source(&c, &c.layers[0], "http://x/wms", "", None);
        assert!(matches!(err, Err(Error::Unsupported(m)) if m.contains("EPSG:3857") && m.contains("EPSG:25830")));
        Ok(())
    }

    #[test]
    fn wms_111_uses_srs_and_the_old_version() -> Result<()> {
        let c = parse_capabilities(
            r#"<WMT_MS_Capabilities version="1.1.1"><Service><Title>S</Title></Service><Capability>
            <Request><GetMap><Format>image/jpeg</Format><DCPType><HTTP><Get><OnlineResource xlink:href="http://x/wms?map=a" xmlns:xlink="http://www.w3.org/1999/xlink"/></Get></HTTP></DCPType></GetMap></Request>
            <Layer><Name>a b</Name><Title>A</Title><SRS>EPSG:900913</SRS></Layer></Capability></WMT_MS_Capabilities>"#,
        )?;
        let s = wms_source(&c, &c.layers[0], "", "", None)?;
        assert!(s.template.starts_with("http://x/wms?map=a&SERVICE=WMS&VERSION=1.1.1&REQUEST=GetMap&LAYERS=a%20b"), "{}", s.template);
        assert!(s.template.contains("&SRS=EPSG:900913&") && !s.template.contains("TRANSPARENT"), "{}", s.template);
        Ok(())
    }

    const WMTS: &str = r#"<?xml version="1.0"?>
<Capabilities xmlns="http://www.opengis.net/wmts/1.0" xmlns:ows="http://www.opengis.net/ows/1.1" xmlns:xlink="http://www.w3.org/1999/xlink" version="1.0.0">
 <ows:ServiceIdentification><ows:Title>WMTS de prueba</ows:Title></ows:ServiceIdentification>
 <ows:OperationsMetadata><ows:Operation name="GetTile"><ows:DCP><ows:HTTP><ows:Get xlink:href="https://t.es/wmts?"/></ows:HTTP></ows:DCP></ows:Operation></ows:OperationsMetadata>
 <Contents>
  <Layer><ows:Title>Mapa</ows:Title><ows:Identifier>base</ows:Identifier>
   <ows:WGS84BoundingBox><ows:LowerCorner>-10 35</ows:LowerCorner><ows:UpperCorner>5 44</ows:UpperCorner></ows:WGS84BoundingBox>
   <Style isDefault="true"><ows:Identifier>default</ows:Identifier></Style>
   <Format>image/jpeg</Format><Format>image/png</Format>
   <TileMatrixSetLink><TileMatrixSet>GoogleMapsCompatible</TileMatrixSet></TileMatrixSetLink>
   <TileMatrixSetLink><TileMatrixSet>Propia</TileMatrixSet></TileMatrixSetLink></Layer>
  <TileMatrixSet><ows:Identifier>GoogleMapsCompatible</ows:Identifier><ows:SupportedCRS>urn:ogc:def:crs:EPSG:6.18:3:3857</ows:SupportedCRS>
   <TileMatrix><ows:Identifier>0</ows:Identifier><ScaleDenominator>559082264.0287178</ScaleDenominator><TileWidth>256</TileWidth><TileHeight>256</TileHeight></TileMatrix>
   <TileMatrix><ows:Identifier>1</ows:Identifier><ScaleDenominator>279541132.0143589</ScaleDenominator><TileWidth>256</TileWidth><TileHeight>256</TileHeight></TileMatrix>
   <TileMatrix><ows:Identifier>2</ows:Identifier><ScaleDenominator>139770566.00717944</ScaleDenominator><TileWidth>256</TileWidth><TileHeight>256</TileHeight></TileMatrix></TileMatrixSet>
  <TileMatrixSet><ows:Identifier>Propia</ows:Identifier><ows:SupportedCRS>urn:ogc:def:crs:EPSG::25830</ows:SupportedCRS>
   <TileMatrix><ows:Identifier>0</ows:Identifier><ScaleDenominator>1000000</ScaleDenominator><TileWidth>256</TileWidth><TileHeight>256</TileHeight></TileMatrix></TileMatrixSet>
 </Contents>
</Capabilities>"#;

    #[test]
    fn wmts_keeps_only_web_mercator_sets_and_builds_a_kvp_template() -> Result<()> {
        let c = parse_capabilities(WMTS)?;
        assert_eq!((c.kind, c.title.as_str(), c.endpoint.as_str()), (Kind::Wmts, "WMTS de prueba", "https://t.es/wmts?"));
        // el conjunto en EPSG:25830 no se puede mostrar en el mapa
        assert_eq!(c.matrix_sets, [MatrixSet { id: "GoogleMapsCompatible".into(), prefix: String::new(), zooms: (0, 2) }]);
        let l = &c.layers[0];
        assert_eq!((l.name.as_str(), l.styles.clone(), l.bbox), ("base", vec!["default".to_string()], Some([-10.0, 35.0, 5.0, 44.0])));
        let s = wmts_source(&c, l, "GoogleMapsCompatible", "default", None, "")?;
        assert_eq!(
            s.template,
            "https://t.es/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=base&STYLE=default&TILEMATRIXSET=GoogleMapsCompatible&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&FORMAT=image/png"
        );
        assert_eq!(s.max_zoom, 2);
        assert!(matches!(wmts_source(&c, l, "Propia", "default", None, ""), Err(Error::Unsupported(_))));
        // la plantilla se rellena como cualquier tesela XYZ
        assert!(crate::tilemap::url(&s.template, 1, 0, 1).contains("TILEMATRIX=1&TILEROW=1&TILECOL=0"));
        Ok(())
    }

    #[test]
    fn wmts_by_path_with_a_prefixed_matrix_identifier() -> Result<()> {
        let xml = WMTS
            .replace("<ows:Identifier>0</ows:Identifier><ScaleDenominator>559", "<ows:Identifier>EPSG:3857:0</ows:Identifier><ScaleDenominator>559")
            .replace("<ows:Identifier>1</ows:Identifier>", "<ows:Identifier>EPSG:3857:1</ows:Identifier>")
            .replace("<ows:Identifier>2</ows:Identifier>", "<ows:Identifier>EPSG:3857:2</ows:Identifier>")
            .replace(
                "<Format>image/jpeg</Format>",
                "<Format>image/jpeg</Format><ResourceURL format=\"image/jpeg\" resourceType=\"tile\" template=\"https://r.es/{Style}/{TileMatrixSet}/{TileMatrix}/{TileCol}/{TileRow}.jpg\"/>",
            );
        let c = parse_capabilities(&xml)?;
        assert_eq!(c.matrix_sets[0].prefix, "EPSG:3857:");
        let s = wmts_source(&c, &c.layers[0], "GoogleMapsCompatible", "default", None, "")?;
        assert_eq!(s.template, "https://r.es/default/GoogleMapsCompatible/EPSG:3857:{z}/{x}/{y}.jpg");
        Ok(())
    }

    #[test]
    fn wfs_20_lists_feature_types_and_builds_a_geojson_request() -> Result<()> {
        let xml = r#"<wfs:WFS_Capabilities version="2.0.0" xmlns:wfs="http://www.opengis.net/wfs/2.0" xmlns:ows="http://www.opengis.net/ows/1.1" xmlns:xlink="http://www.w3.org/1999/xlink">
 <ows:ServiceIdentification><ows:Title>Catastro de prueba</ows:Title></ows:ServiceIdentification>
 <ows:OperationsMetadata>
  <ows:Operation name="GetFeature"><ows:DCP><ows:HTTP><ows:Get xlink:href="https://w.es/wfs?"/></ows:HTTP></ows:DCP>
   <ows:Parameter name="outputFormat"><ows:AllowedValues><ows:Value>application/gml+xml; version=3.2</ows:Value><ows:Value>application/json</ows:Value></ows:AllowedValues></ows:Parameter></ows:Operation>
 </ows:OperationsMetadata>
 <wfs:FeatureTypeList>
  <wfs:FeatureType><wfs:Name>cp:CadastralParcel</wfs:Name><wfs:Title>Parcelas</wfs:Title><wfs:DefaultCRS>urn:ogc:def:crs:EPSG::25830</wfs:DefaultCRS>
   <ows:WGS84BoundingBox><ows:LowerCorner>-9 36</ows:LowerCorner><ows:UpperCorner>3 43</ows:UpperCorner></ows:WGS84BoundingBox></wfs:FeatureType>
 </wfs:FeatureTypeList></wfs:WFS_Capabilities>"#;
        let c = parse_capabilities(xml)?;
        assert_eq!((c.kind, c.endpoint.as_str()), (Kind::Wfs, "https://w.es/wfs?"));
        assert!(c.formats.contains(&"application/json".to_string()));
        let l = &c.layers[0];
        assert_eq!((l.name.as_str(), l.title.as_str()), ("cp:CadastralParcel", "Parcelas"));
        let url = wfs_url(&c, l, "https://w.es/wfs", Some([-3.8, 40.3, -3.6, 40.5]), Some(5000));
        assert_eq!(
            url,
            "https://w.es/wfs?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=cp:CadastralParcel&OUTPUTFORMAT=application/json&SRSNAME=EPSG:4326&COUNT=5000&BBOX=-3.8,40.3,-3.6,40.5,EPSG:4326"
        );
        // sin GeoJSON entre sus formatos, se pide GML y el cuadro va como latitud y longitud
        let mut gml = c.clone();
        gml.formats = vec!["application/gml+xml; version=3.2".into()];
        assert_eq!(
            wfs_url(&gml, l, "https://w.es/wfs", Some([-3.8, 40.3, -3.6, 40.5]), None),
            "https://w.es/wfs?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=cp:CadastralParcel&BBOX=40.3,-3.8,40.5,-3.6,urn:ogc:def:crs:EPSG::4326"
        );
        Ok(())
    }

    #[test]
    fn wfs_geojson_gets_a_crs_and_exceptions_become_errors() -> Result<()> {
        let g = wfs_to_geojson("{\"type\":\"FeatureCollection\",\"features\":[]}")?;
        assert!(g.starts_with("{\"crs\":{\"type\":\"name\"") && g.contains("EPSG::4326") && g.ends_with("\"features\":[]}"), "{g}");
        let kept = wfs_to_geojson("{\"type\":\"FeatureCollection\",\"crs\":{},\"features\":[]}")?;
        assert_eq!(kept.matches("crs").count(), 1);
        let e = wfs_to_geojson("<ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/1.1\"><ows:Exception><ows:ExceptionText>formato no admitido</ows:ExceptionText></ows:Exception></ows:ExceptionReport>");
        assert!(matches!(e, Err(Error::Format(m)) if m.contains("formato no admitido")));
        Ok(())
    }

    #[test]
    fn urls_and_detection() -> Result<()> {
        assert_eq!(
            capabilities_url("https://a.es/wms", Kind::Wms),
            "https://a.es/wms?SERVICE=WMS&REQUEST=GetCapabilities"
        );
        assert_eq!(
            capabilities_url("https://a.es/cgi?map=x&SERVICE=WMS&REQUEST=GetMap&LAYERS=q", Kind::Wms),
            "https://a.es/cgi?map=x&SERVICE=WMS&REQUEST=GetCapabilities"
        );
        assert_eq!(
            capabilities_url("https://a.es/wms?request=GetCapabilities&service=WMS", Kind::Wms),
            "https://a.es/wms?request=GetCapabilities&service=WMS"
        );
        assert_eq!(detect(WMS_130), Some(Kind::Wms));
        assert_eq!(detect(WMTS), Some(Kind::Wmts));
        assert_eq!(detect("<html/>"), None);
        assert!(parse_capabilities("<html><body/></html>").is_err());
        assert!(parse_capabilities("<ServiceExceptionReport><ServiceException>capa desconocida</ServiceException></ServiceExceptionReport>")
            .is_err_and(|e| e.to_string().contains("capa desconocida")));
        let s = xyz_source("OSM", "https://t.es/{z}/{x}/{y}.png")?;
        assert_eq!(s.max_zoom, 19);
        assert!(xyz_source("x", "https://t.es/mapa.png").is_err() && xyz_source("x", "ftp://t/{z}/{x}/{y}").is_err());
        Ok(())
    }
}

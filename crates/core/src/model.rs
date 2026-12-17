//! Modelos de flujo: un grafo con las herramientas de `hipso` que se guarda como archivo y se
//! ejecuta sin el lienzo. Un nodo es una entrada (un archivo o una carpeta) o una herramienta (una
//! orden de `hipso` con sus opciones); un hilo envía los productos de un nodo a una opción de
//! archivo de otro. El motor ejecuta el ejecutable `hipso` una vez por nodo, de modo que lo que
//! hace un modelo es exactamente lo que harían las mismas órdenes escritas una tras otra.
//!
//! Las opciones de cada orden salen de un esquema que escribe la propia línea de comandos (`hipso
//! schema`), así que una orden que se añada allí está disponible para los modelos sin más trabajo.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering, AtomicUsize};
use std::sync::mpsc;

use crate::json::{Json, quote};
use crate::{Error, Result};

/// Qué es un archivo, para conectar nodos: una herramienta toma de lo que recibe los archivos de su
/// tipo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Any,
    Cloud,
    Raster,
    Vector,
    Table,
}

impl Kind {
    /// Las extensiones de los archivos principales de este tipo (los acompañantes, como `.dbf`, no
    /// figuran).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Any => &[],
            Kind::Cloud => &["las", "laz"],
            Kind::Raster => &["tif", "tiff", "jp2", "img", "hgt", "asc", "vrt"],
            Kind::Vector => &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet"],
            Kind::Table => &["csv", "txt", "xlsx", "xls"],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Any => "archivo",
            Kind::Cloud => "nube",
            Kind::Raster => "ráster",
            Kind::Vector => "vector",
            Kind::Table => "tabla",
        }
    }

    /// Si el archivo es de este tipo (todos lo son para `Any`, salvo los acompañantes).
    pub fn accepts(self, p: &Path) -> bool {
        let p = &crate::paths::file_of(p);
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match self {
            Kind::Any => is_main(&ext),
            k => k.extensions().contains(&ext.as_str()),
        }
    }

    /// Si lo que produce un nodo (`made`) puede alimentar una opción que pide `self`.
    pub fn takes(self, made: &[Kind]) -> bool {
        self == Kind::Any
            || made.is_empty()
            || made.iter().any(|m| *m == Kind::Any || *m == self)
    }
}

/// Un archivo que es un producto y no el acompañante de otro (`.dbf`, `.prj`, archivos de
/// georreferencia...).
fn is_main(ext: &str) -> bool {
    [Kind::Cloud, Kind::Raster, Kind::Vector, Kind::Table]
        .iter()
        .any(|k| k.extensions().contains(&ext))
        || matches!(ext, "png" | "jpg" | "jpeg" | "pdf" | "html")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArgSpec {
    pub id: String,
    pub long: Option<String>,
    pub short: Option<char>,
    pub help: String,
    pub positional: bool,
    /// Una opción que no lleva valor.
    pub flag: bool,
    pub multiple: bool,
    pub required: bool,
    /// El valor es un archivo o una carpeta.
    pub path: bool,
    /// Los valores que admite, cuando es una lista de nombres.
    pub values: Vec<String>,
    pub default: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub about: String,
    pub args: Vec<ArgSpec>,
}

impl ToolSpec {
    pub fn arg(&self, id: &str) -> Option<&ArgSpec> {
        self.args.iter().find(|a| a.id == id)
    }

    /// La opción que da nombre al archivo de salida, cuando la orden la tiene.
    pub fn output_arg(&self) -> Option<&ArgSpec> {
        self.args
            .iter()
            .find(|a| a.id == "output" && a.path && !a.positional)
    }
}

/// De qué depende que una opción se muestre: una opción de método solo importa con ese método.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gate {
    /// La casilla `id` está marcada.
    Flag(&'static str),
    /// La opción `id` vale uno de estos nombres; si no se ha dado ni tiene valor por defecto, vale
    /// `implicit`.
    Is(&'static str, &'static [&'static str], Option<&'static str>),
    /// La opción numérica `id` no es cero.
    Nonzero(&'static str),
    /// La opción `id` tiene valor (por ejemplo, un archivo).
    Set(&'static str),
}

/// La condición para mostrar la opción `id` de la orden `tool`, o `None` si se muestra siempre. Es lo
/// que hace que, como en las ventanas del programa, al elegir un método solo salgan sus parámetros.
pub fn gate(tool: &str, id: &str) -> Option<Gate> {
    let has = |p: &str| id.starts_with(p);
    // el filtro de suelo: la clasificación usa Kraus-Pfeifer si no se elige otro; el MDT usa la
    // clase 2 que ya trae la nube
    if matches!(tool, "classify" | "dtm") {
        let implicit = if tool == "classify" { Some("kraus") } else { None };
        if matches!(id, "filter_cell" | "iterations" | "g" | "w" | "a" | "b" | "tolerance") {
            return Some(Gate::Is("ground", &["kraus"], implicit));
        }
        if has("mcc_") {
            return Some(Gate::Is("ground", &["mcc"], implicit));
        }
        if has("csf_") {
            return Some(Gate::Is("ground", &["csf"], implicit));
        }
        if has("pmf_") {
            return Some(Gate::Is("ground", &["pmf"], implicit));
        }
        if has("smrf_") {
            return Some(Gate::Is("ground", &["smrf"], implicit));
        }
        if has("axelsson_") {
            return Some(Gate::Is("ground", &["axelsson"], implicit));
        }
    }
    match tool {
        "classify" => {
            if id == "overlap_cell" {
                return Some(Gate::Flag("overlap"));
            }
            if matches!(id, "sor_k" | "sor_m") {
                return Some(Gate::Is("noise", &["sor"], None));
            }
            if matches!(id, "noise_step" | "noise_step_z" | "isolated") {
                return Some(Gate::Is("noise", &["isolated"], None));
            }
            if has("elm_") {
                return Some(Gate::Is("noise", &["elm"], None));
            }
            if has("wire_") {
                return Some(Gate::Flag("wires"));
            }
            if has("pole_") {
                return Some(Gate::Flag("poles"));
            }
            if has("building_") {
                return Some(Gate::Flag("buildings"));
            }
        }
        "chm" => {
            if matches!(id, "max_edge" | "tile" | "threads") {
                return Some(Gate::Is("method", &["pitfree"], None));
            }
            if id == "no_fill" {
                return Some(Gate::Is("method", &["max"], None));
            }
            if id == "smoothing" {
                return Some(Gate::Nonzero("smooth"));
            }
        }
        "dsm" => {
            if id == "no_fill" {
                return Some(Gate::Is("method", &["max"], None));
            }
            if matches!(id, "tile" | "threads") {
                return Some(Gate::Is("method", &["tin", "idw"], None));
            }
            if id == "smoothing" {
                return Some(Gate::Nonzero("smooth"));
            }
        }
        "ml-train" => {
            if matches!(id, "trees" | "max_depth" | "min_leaf" | "mtry" | "tree_sample") {
                return Some(Gate::Is("method", &["forest"], Some("forest")));
            }
            if matches!(
                id,
                "rounds" | "eta" | "depth" | "lambda" | "gamma" | "min_child_weight" | "subsample" | "colsample" | "early_stop"
            ) {
                return Some(Gate::Is("method", &["boost"], None));
            }
            if id == "block" {
                return Some(Gate::Is("split", &["block"], None));
            }
        }
        "ml-cluster" => {
            if matches!(id, "min_groups" | "max_groups" | "min_size" | "split_std" | "merge_dist") {
                return Some(Gate::Is("method", &["isodata"], None));
            }
            if id == "starts" {
                return Some(Gate::Is("method", &["kmeans"], Some("kmeans")));
            }
        }
        "dtm" => {
            if id == "smoothing" {
                return Some(Gate::Nonzero("smooth"));
            }
        }
        "trees" => {
            if matches!(id, "th_seed" | "th_cr" | "max_cr") {
                return Some(Gate::Is("method", &["dalponte"], None));
            }
            if matches!(id, "max_cr_factor" | "exclusion") {
                return Some(Gate::Is("method", &["silva"], None));
            }
            if matches!(id, "tolerance" | "ext") {
                return Some(Gate::Is("method", &["watershed"], None));
            }
            if id == "smoothing" {
                return Some(Gate::Nonzero("smooth"));
            }
            if matches!(
                id,
                "field_x" | "field_y" | "field_h" | "field_plot" | "plot_x" | "plot_y" | "plot_radius" | "match_dist"
            ) {
                return Some(Gate::Set("field"));
            }
        }
        "solar" => {
            // el índice de carga de calor solo mira la latitud, la pendiente y la orientación
            if matches!(id, "from" | "to" | "day_step" | "step_min" | "linke" | "clear") {
                return Some(Gate::Is(
                    "product",
                    &["total", "direct", "diffuse", "reflected", "hours"],
                    Some("total"),
                ));
            }
            if matches!(id, "radius" | "directions") {
                return Some(Gate::Is("product", &["total", "direct", "diffuse", "hours"], Some("total")));
            }
            if id == "albedo" {
                return Some(Gate::Is("product", &["total", "reflected"], Some("total")));
            }
        }
        "grid" => {
            if id == "touch" {
                return Some(Gate::Set("clip"));
            }
        }
        "terrain" => {
            if matches!(id, "azimuth" | "altitude") {
                return Some(Gate::Is("product", &["hillshade"], None));
            }
            if id == "radius" {
                return Some(Gate::Is(
                    "product",
                    &["tpi", "openness-positive", "openness-negative", "sky-view"],
                    None,
                ));
            }
            if id == "directions" {
                return Some(Gate::Is(
                    "product",
                    &["openness-positive", "openness-negative", "sky-view"],
                    None,
                ));
            }
            if id == "multidirectional" {
                return Some(Gate::Is("product", &["flow-accumulation", "twi"], None));
            }
            if id == "exponent" {
                return Some(Gate::Flag("multidirectional"));
            }
            if id == "breach" {
                return Some(Gate::Is(
                    "product",
                    &["flow-accumulation", "twi", "streams", "subbasins", "hand", "breached"],
                    None,
                ));
            }
            if matches!(id, "breach_depth" | "breach_length") {
                return Some(Gate::Flag("breach"));
            }
            if id == "percent" {
                return Some(Gate::Is("product", &["slope"], None));
            }
            if matches!(id, "observer" | "eye" | "target" | "max_distance") {
                return Some(Gate::Is("product", &["viewshed"], None));
            }
        }
        "render" => {
            if matches!(id, "yaw" | "pitch") {
                return Some(Gate::Is("view", &["3d"], None));
            }
            if matches!(id, "shade" | "contours") {
                return Some(Gate::Is("view", &["plan"], None));
            }
        }
        "stem-volume" => {
            if matches!(id, "crown_voxel" | "crown_reach") {
                return Some(Gate::Flag("crowns"));
            }
        }
        _ => {}
    }
    None
}

impl ToolSpec {
    /// Si hay que mostrar la opción `a` con los valores `args` ya puestos (los que no están, valen su
    /// valor por defecto): una opción de método o de casilla sale solo cuando se usa.
    pub fn shown(&self, a: &ArgSpec, args: &std::collections::BTreeMap<String, Vec<String>>) -> bool {
        let Some(g) = gate(&self.name, &a.id) else {
            return true;
        };
        let value = |id: &str| -> Option<String> {
            args.get(id)
                .and_then(|v| v.first().cloned())
                .or_else(|| self.arg(id).and_then(|s| s.default.clone()))
                .filter(|v| !v.is_empty())
        };
        match g {
            Gate::Flag(id) => value(id).is_some_and(|v| v == "true"),
            Gate::Is(id, names, implicit) => value(id)
                .or_else(|| implicit.map(str::to_string))
                .is_some_and(|v| names.iter().any(|n| v.eq_ignore_ascii_case(n))),
            Gate::Nonzero(id) => value(id)
                .and_then(|v| v.replace(',', ".").parse::<f64>().ok())
                .is_some_and(|v| v != 0.0),
            Gate::Set(id) => value(id).is_some(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    pub tools: Vec<ToolSpec>,
}

fn json_str(v: &Json, key: &str) -> String {
    v.get(key).and_then(Json::as_str).unwrap_or_default().to_string()
}

fn json_bool(v: &Json, key: &str) -> bool {
    matches!(v.get(key), Some(Json::Bool(true)))
}

impl Schema {
    pub fn tool(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.iter().find(|t| t.name == name)
    }

    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"hipso_esquema\":1,\"tools\":[");
        for (i, t) in self.tools.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":{},\"about\":{},\"args\":[",
                quote(&t.name),
                quote(&t.about)
            ));
            for (k, a) in t.args.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"id\":{},\"long\":{},\"short\":{},\"help\":{},\"positional\":{},\"flag\":{},\"multiple\":{},\"required\":{},\"path\":{},\"values\":[{}],\"default\":{}}}",
                    quote(&a.id),
                    a.long.as_deref().map_or("null".into(), quote),
                    a.short.map_or("null".into(), |c| quote(&c.to_string())),
                    quote(&a.help),
                    a.positional,
                    a.flag,
                    a.multiple,
                    a.required,
                    a.path,
                    a.values.iter().map(|v| quote(v)).collect::<Vec<_>>().join(","),
                    a.default.as_deref().map_or("null".into(), quote),
                ));
            }
            out.push_str("]}");
        }
        out.push_str("]}");
        out
    }

    pub fn from_json(text: &str) -> Result<Schema> {
        let j = Json::parse(text)?;
        let tools = j
            .get("tools")
            .and_then(Json::as_array)
            .ok_or_else(|| Error::Format("el esquema no tiene «tools»".into()))?;
        let mut s = Schema::default();
        for t in tools {
            let mut tool = ToolSpec {
                name: json_str(t, "name"),
                about: json_str(t, "about"),
                args: Vec::new(),
            };
            for a in t.get("args").and_then(Json::as_array).unwrap_or(&[]) {
                tool.args.push(ArgSpec {
                    id: json_str(a, "id"),
                    long: a.get("long").and_then(Json::as_str).map(str::to_string),
                    short: a
                        .get("short")
                        .and_then(Json::as_str)
                        .and_then(|c| c.chars().next()),
                    help: json_str(a, "help"),
                    positional: json_bool(a, "positional"),
                    flag: json_bool(a, "flag"),
                    multiple: json_bool(a, "multiple"),
                    required: json_bool(a, "required"),
                    path: json_bool(a, "path"),
                    values: a
                        .get("values")
                        .and_then(Json::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect(),
                    default: a.get("default").and_then(Json::as_str).map(str::to_string),
                });
            }
            s.tools.push(tool);
        }
        Ok(s)
    }
}

/// Lo que el esquema no puede decir de una orden.
pub struct Entry {
    pub tool: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    /// Lo que admiten sus opciones de archivo.
    pub takes: Kind,
    /// Lo que escribe.
    pub makes: &'static [Kind],
    /// La extensión de la salida que se le pide cuando necesita una.
    pub ext: &'static str,
}

const C: Kind = Kind::Cloud;
const R: Kind = Kind::Raster;
const V: Kind = Kind::Vector;
const T: Kind = Kind::Table;
const A: Kind = Kind::Any;

const fn e(
    tool: &'static str,
    group: &'static str,
    title: &'static str,
    takes: Kind,
    makes: &'static [Kind],
    ext: &'static str,
) -> Entry {
    Entry {
        tool,
        group,
        title,
        takes,
        makes,
        ext,
    }
}

/// Las órdenes que tienen sentido como nodos, agrupadas como las agrupa la cinta.
pub const CATALOG: &[Entry] = &[
    e("info", "Nubes", "Información de nubes", C, &[], "txt"),
    e("catalog", "Nubes", "Revisar entrega de hojas", C, &[], "txt"),
    e("classify", "Preparar", "Clasificar", C, &[C], "laz"),
    e("filter", "Preparar", "Filtrar y unir nubes", C, &[C], "laz"),
    e("thin", "Preparar", "Adelgazar nube", C, &[C], "laz"),
    e("tile", "Preparar", "Dividir en teselas", C, &[C], "laz"),
    e("clip", "Preparar", "Recortar con polígonos", C, &[C, V, T], "laz"),
    e("edit", "Preparar", "Editar puntos con polígonos", C, &[C], "laz"),
    e("apply-edits", "Preparar", "Aplicar ediciones guardadas", C, &[C], "laz"),
    e("propagate-class", "Preparar", "Propagar clase a nube completa", C, &[C], "laz"),
    e("crs", "Preparar", "Asignar proyección", C, &[C], "laz"),
    e("dedup", "Preparar", "Quitar duplicados", C, &[C], "laz"),
    e("merge-clouds", "Preparar", "Unir nubes", C, &[C], "laz"),
    e("hag", "Preparar", "Altura sobre el suelo", C, &[C], "laz"),
    e("colorize", "Preparar", "Colorear con una ortofoto", C, &[C], "laz"),
    e("intensity", "Preparar", "Normalizar intensidad", C, &[C], "laz"),
    e("import", "Preparar", "Importar PLY o E57", A, &[C], "laz"),
    e("copc", "Preparar", "Escribir COPC", C, &[C], "laz"),
    e("fit", "Preparar", "Ajustar una nube a otra", C, &[C], "laz"),
    e("export", "Preparar", "Exportar puntos", C, &[C, T], "laz"),
    e("reproject", "Preparar", "Reproyectar", A, &[C, R, V], "tif"),
    e("dtm", "Superficies", "Modelo digital del terreno", C, &[R], "tif"),
    e("chm", "Superficies", "Modelo de altura de copas", C, &[R], "tif"),
    e("dsm", "Superficies", "Modelo digital de superficie", C, &[R], "tif"),
    e("dtm-validate", "Superficies", "Validar un MDT con puntos de suelo", R, &[T, V], "csv"),
    e("raster", "Superficies", "Ráster de una estadística", C, &[R], "tif"),
    e("hillshade", "Superficies", "Sombreado", R, &[A], "png"),
    e("contour", "Superficies", "Curvas de nivel", R, &[V], "gpkg"),
    e("render", "Nubes", "Dibujar una nube en PNG", C, &[A], "png"),
    e("trees", "Inventario", "Árboles individuales", R, &[R, V, T], "gpkg"),
    e("obia", "Inventario", "Análisis por objetos", R, &[V, T], "gpkg"),
    e("metrics", "Inventario", "Métricas por celda", C, &[V, T, R], "gpkg"),
    e("model", "Inventario", "Modelo lineal por área", A, &[T, R], "csv"),
    e("change", "Inventario", "Cambio forestal", R, &[R, V, T], "tif"),
    e("corridor", "Inventario", "Corredor eléctrico", C, &[V, T], "gpkg"),
    e("stem-volume", "Inventario", "Medición de troncos", C, &[V, T], "gpkg"),
    e("tls-classify", "TLS", "Suelo y madera", C, &[C], "laz"),
    e("tls-trees", "TLS", "Separar árboles", C, &[C, V], "laz"),
    e("tls-volume", "TLS", "Cubicar árboles", C, &[V, T], "gpkg"),
    e("flightlines", "Inventario", "Líneas de vuelo", C, &[T, C], "csv"),
    e("swath", "Inventario", "Diferencia entre pasadas", C, &[R], "tif"),
    e("compare", "Inventario", "Comparar nubes", C, &[C], "laz"),
    e("voronoi-density", "Inventario", "Densidad por Voronoi", C, &[R, T], "tif"),
    e("canopy-gaps", "Inventario", "Huecos del dosel", R, &[V, T, R], "gpkg"),
    e("voxel-metrics", "Inventario", "Métricas de vóxeles", C, &[R], "tif"),
    e("trees3d", "Inventario", "Segmentar con puntos", C, &[C, V, T], "laz"),
    e("tree-metrics", "Inventario", "Métricas de cada árbol", C, &[V, T], "csv"),
    e("terrain", "Terreno", "Análisis de terreno", R, &[R, V], "tif"),
    e("hypsometry", "Terreno", "Curva hipsométrica", R, &[T], "csv"),
    e("solar", "Terreno", "Radiación solar", R, &[R], "tif"),
    e("solar-roofs", "Terreno", "Tejados solares", C, &[V, R], "gpkg"),
    e("wind-exposure", "Terreno", "Exposición al viento", R, &[R], "tif"),
    e("flood", "Terreno", "Inundación", R, &[R, T], "tif"),
    e("ridges", "Terreno", "Crestas y vaguadas", R, &[V], "gpkg"),
    e("leastcost", "Terreno", "Ruta de menor coste", R, &[V], "gpkg"),
    e("piles", "Terreno", "Volumen de acopios", A, &[V, T], "gpkg"),
    e("cutfill", "Terreno", "Desmonte y terraplén", R, &[R, T], "tif"),
    e("ponds", "Terreno", "Balsas", R, &[R, V], "tif"),
    e("align", "Ráster", "Igualar rásteres", R, &[R], "tif"),
    e("mosaic", "Ráster", "Mosaico", R, &[R], "tif"),
    e("stack", "Ráster", "Crear multibanda", R, &[R], "tif"),
    e("vrt", "Ráster", "Mosaico virtual", R, &[R], "vrt"),
    e("ml-check", "Ráster", "Comprobar datos", R, &[], "txt"),
    e("ml-cluster", "Ráster", "Agrupación", R, &[R, A], "tif"),
    e("ml-train", "Ráster", "Clasificación/regresión", R, &[A], "json"),
    e("ml-apply", "Ráster", "Aplicar modelos", R, &[R], "tif"),
    e("calc", "Ráster", "Calculadora ráster", R, &[R], "tif"),
    e("reclass", "Ráster", "Reclasificar", R, &[R], "tif"),
    e("clip-raster", "Ráster", "Cortar por máscara", A, &[R], "tif"),
    e("sieve", "Ráster", "Tamizar", R, &[R], "tif"),
    e("proximity", "Ráster", "Proximidad", R, &[R], "tif"),
    e("fill-nodata", "Ráster", "Rellenar huecos", R, &[R], "tif"),
    e("cog", "Ráster", "Escribir COG", R, &[R], "tif"),
    e("vectorize", "Ráster", "Vectorizar", R, &[V], "gpkg"),
    e("zonal", "Vectorial", "Estadística zonal", A, &[V], "gpkg"),
    e("drape", "Vectorial", "Poner altura a una capa", A, &[V], "gpkg"),
    e("cells-to-points", "Ráster", "Celdas a puntos", R, &[V], "gpkg"),
    e("cells-to-polygons", "Ráster", "Celdas a polígonos", R, &[V], "gpkg"),
    e("concave-hull", "Vectorial", "Casco cóncavo", V, &[V], "gpkg"),
    e("is-valid", "Vectorial", "Comprobar validez", V, &[], "txt"),
    e("make-valid", "Vectorial", "Reparar geometrías", V, &[V], "gpkg"),
    e("buffer", "Vectorial", "Búfer", V, &[V], "gpkg"),
    e("dissolve", "Vectorial", "Disolver", V, &[V], "gpkg"),
    e("union", "Vectorial", "Unión", V, &[V], "gpkg"),
    e("intersect", "Vectorial", "Intersección", V, &[V], "gpkg"),
    e("difference", "Vectorial", "Diferencia", V, &[V], "gpkg"),
    e("sym-difference", "Vectorial", "Diferencia simétrica", V, &[V], "gpkg"),
    e("centroids", "Vectorial", "Centroides", V, &[V], "gpkg"),
    e("surface-points", "Vectorial", "Puntos en la superficie", V, &[V], "gpkg"),
    e("spatial-join", "Vectorial", "Unir por localización", V, &[V], "gpkg"),
    e("select-by-location", "Vectorial", "Extraer por localización", V, &[V], "gpkg"),
    e("explode", "Vectorial", "Separar partes", V, &[V], "gpkg"),
    e("random-points", "Vectorial", "Puntos aleatorios", V, &[V], "gpkg"),
    e("regular-points", "Vectorial", "Puntos regulares", V, &[V], "gpkg"),
    e("dbscan", "Vectorial", "Grupos por densidad (DBSCAN)", A, &[V], "gpkg"),
    e("voronoi", "Vectorial", "Voronoi", V, &[V], "gpkg"),
    e("extract", "Vectorial", "Extraer valores de un ráster", V, &[V], "gpkg"),
    e("join-table", "Vectorial", "Unir una tabla o una capa a una capa", V, &[V], "gpkg"),
    e("merge", "Vectorial", "Combinar capas", V, &[V], "gpkg"),
    e("split", "Vectorial", "Dividir por un campo", V, &[V], "gpkg"),
    e("clip-vector", "Vectorial", "Recortar o borrar con polígonos", V, &[V], "gpkg"),
    e("near", "Vectorial", "Cercanía", V, &[V], "gpkg"),
    e("summary", "Vectorial", "Estadísticas de resumen", A, &[T], "csv"),
    e("topology", "Vectorial", "Comprobar topología", A, &[V], "csv"),
    e("fix-topology", "Vectorial", "Reparar topología", V, &[V], "gpkg"),
    e("shape-metrics", "Vectorial", "Métricas de forma", V, &[V], "gpkg"),
    e("simplify", "Vectorial", "Simplificar", V, &[V], "gpkg"),
    e("field-calc", "Vectorial", "Calculadora de campos", V, &[V], "gpkg"),
    e("transform-features", "Vectorial", "Mover, girar y escalar", V, &[V], "gpkg"),
    e("select-expression", "Vectorial", "Seleccionar por expresión", V, &[V], "gpkg"),
    e("query", "Vectorial", "Consulta SQL", V, &[T], "csv"),
    e("group-stats", "Vectorial", "Estadísticas por grupos", V, &[T], "csv"),
    e("pivot", "Vectorial", "Tabla dinámica", V, &[T], "csv"),
    e("grids", "Preparar", "Rejillas de una transformación", A, &[], "txt"),
    e("web-layers", "Vectorial", "Capas de un servicio web", A, &[], "txt"),
    e("wfs-download", "Vectorial", "Descargar de un servicio WFS", A, &[V], "geojson"),
    e("grid", "Vectorial", "Crear malla", A, &[V], "gpkg"),
    e("table-to-points", "Vectorial", "Tabla a puntos", T, &[V], "gpkg"),
    e("bounding", "Vectorial", "Envolvente mínima", V, &[V], "gpkg"),
    e("polygons-to-lines", "Vectorial", "Polígonos a líneas", V, &[V], "gpkg"),
    e("lines-to-polygons", "Vectorial", "Líneas a polígonos", V, &[V], "gpkg"),
    e("split-polygons", "Vectorial", "Dividir polígonos con líneas", V, &[V], "gpkg"),
    e("vertices", "Vectorial", "Vértices a puntos", V, &[V], "gpkg"),
    e("remove-holes", "Vectorial", "Quitar huecos", V, &[V], "gpkg"),
    e("smooth", "Vectorial", "Suavizar líneas", V, &[V], "gpkg"),
    e("parallel", "Vectorial", "Paralela", V, &[V], "gpkg"),
    e("fields", "Vectorial", "Quitar y renombrar campos", V, &[V], "gpkg"),
    e("rasterize", "Ráster", "Rasterizar una capa", V, &[R], "tif"),
    e("kernel-density", "Ráster", "Densidad de núcleo", A, &[R], "tif"),
    e("focal", "Ráster", "Filtro focal", R, &[R], "tif"),
    e("rstats", "Ráster", "Estadísticas de un ráster", R, &[T], "csv"),
    e("tabulate", "Ráster", "Tabular áreas por clases", R, &[T], "csv"),
    e("geojson", "Vectorial", "Convertir shapefile y GeoJSON", V, &[V], "geojson"),
];

/// El tipo de archivo que admite una opción cuando no es la entrada principal de la orden.
const ARG_KINDS: &[(&str, &str, Kind)] = &[
    ("trees", "around", C),
    ("trees", "cloud", C),
    ("trees", "tops_file", V),
    ("trees", "field", V),
    ("obia", "cloud", C),
    ("obia", "samples", V),
    ("obia", "rules", A),
    ("change", "stands", V),
    ("colorize", "image", R),
    ("intensity", "trajectory", T),
    ("clip", "regions", V),
    ("clip", "dtm", R),
    ("dtm", "breaklines", V),
    ("chm", "dtm", R),
    ("voxel-metrics", "dtm", R),
    ("trees3d", "dtm", R),
    ("tree-metrics", "dtm", R),
    ("dtm-validate", "reference", A),
    ("corridor", "dtm", R),
    ("filter", "dtm", R),
    ("export", "dtm", R),
    ("metrics", "dtm", R),
    ("metrics", "trees", A),
    ("metrics", "same_as", A),
    ("clip", "trees", A),
    ("clip", "same_as", A),
    ("edit", "regions", V),
    ("apply-edits", "edits", A),
    ("propagate-class", "reference", C),
    ("model", "plots", V),
    ("model", "field", T),
    ("model", "cells", A),
    ("piles", "piles", V),
    ("cutfill", "regions", V),
    ("cutfill", "design", R),
    ("leastcost", "barriers", V),
    ("leastcost", "prefer", V),
    ("zonal", "regions", V),
    ("clip-raster", "mask", A),
    ("reclass", "rules_file", T),
    ("reproject", "reference", A),
    ("compare", "reference", C),
    ("fit", "reference", C),
    ("align", "reference", R),
    ("ml-check", "samples", V),
    ("ml-train", "samples", V),
    ("ml-apply", "model", A),
    ("extract", "raster", R),
    ("join-table", "table", T),
    ("clip-vector", "mask", V),
    ("near", "to", V),
    ("rasterize", "reference", R),
    ("hypsometry", "zones", V),
    ("grid", "clip", V),
    ("split-polygons", "lines", V),
    ("tabulate", "values", R),
    ("classify", "recipe", A),
    ("dtm", "recipe", A),
];

/// Las opciones que nombran las tablas, para comprobar que existen.
pub fn named_args() -> impl Iterator<Item = (&'static str, &'static str)> {
    ARG_KINDS
        .iter()
        .map(|(t, a, _)| (*t, *a))
        .chain(OUTPUT_ARGS.iter().copied())
}

/// Las opciones que llevan una ruta pero la escriben.
const OUTPUT_ARGS: &[(&str, &str)] = &[("clip", "layout"), ("clip", "metrics"), ("split", "dir"), ("ml-cluster", "model"), ("tls-trees", "layer")];

/// Las opciones que nombran un campo de una capa (o una columna de una tabla): la herramienta, la
/// opción, la opción de archivo cuya tabla ofrece los campos y si solo valen los numéricos. Las
/// ventanas las dibujan como listas desplegables con los campos reales, en lugar de un cuadro de
/// texto donde escribirlos.
const FIELD_ARGS: &[(&str, &str, &str, bool)] = &[
    ("dissolve", "field", "input", false),
    ("split", "field", "input", false),
    ("rasterize", "field", "layer", true),
    ("near", "carry", "to", false),
    ("summary", "by", "input", false),
    ("summary", "fields", "input", true),
    ("join-table", "layer_key", "layer", false),
    ("join-table", "table_key", "table", false),
    ("fields", "drop", "input", false),
    ("fields", "rename", "input", false),
    ("group-stats", "by", "input", false),
    ("group-stats", "values", "input", true),
    ("pivot", "rows", "input", false),
    ("pivot", "cols", "input", false),
    ("pivot", "value", "input", true),
    ("hypsometry", "name_field", "zones", false),
    ("table-to-points", "x", "input", false),
    ("table-to-points", "y", "input", false),
    ("obia", "class_field", "samples", false),
    ("ml-check", "field", "samples", false),
    ("ml-train", "field", "samples", false),
    ("change", "stand_field", "stands", false),
    ("model", "response", "field", true),
    ("model", "plot_key", "plots", false),
    ("model", "field_key", "field", false),
    ("model", "predictors", "plots", true),
    ("model", "candidates", "plots", true),
    ("trees", "field_x", "field", true),
    ("trees", "field_y", "field", true),
    ("trees", "field_h", "field", true),
    ("trees", "field_plot", "field", false),
    ("trees", "plot_x", "field", true),
    ("trees", "plot_y", "field", true),
    ("clip", "name_field", "regions", false),
    ("clip", "side_x_field", "regions", true),
    ("clip", "side_y_field", "regions", true),
    ("clip", "radius_field", "regions", true),
    ("dtm-validate", "z_field", "reference", true),
    ("dtm-validate", "x_field", "reference", true),
    ("dtm-validate", "y_field", "reference", true),
];

/// De dónde salen los valores de una opción que nombra un campo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldSource {
    /// La opción de archivo cuya tabla tiene los campos.
    pub source: &'static str,
    /// Solo valen los campos numéricos.
    pub numeric: bool,
}

/// Todas las opciones que nombran un campo: herramienta, opción y de dónde salen.
pub fn field_args() -> impl Iterator<Item = (&'static str, &'static str, FieldSource)> {
    FIELD_ARGS
        .iter()
        .map(|(t, a, source, numeric)| (*t, *a, FieldSource { source, numeric: *numeric }))
}

/// Si la opción `arg` de `tool` nombra un campo, de qué opción de archivo salen.
pub fn field_source(tool: &str, arg: &str) -> Option<FieldSource> {
    FIELD_ARGS
        .iter()
        .find(|(t, a, _, _)| *t == tool && *a == arg)
        .map(|(_, _, source, numeric)| FieldSource { source, numeric: *numeric })
}

/// El tipo de archivo que admite la opción `arg` de `tool`.
pub fn arg_kind(tool: &str, arg: &str) -> Kind {
    ARG_KINDS
        .iter()
        .find(|(t, a, _)| *t == tool && *a == arg)
        .map(|(_, _, k)| *k)
        .or_else(|| entry(tool).map(|e| e.takes))
        .unwrap_or(Kind::Any)
}

/// Si la opción admite un archivo que otro nodo puede enviarle.
pub fn wirable(tool: &str, a: &ArgSpec) -> bool {
    a.path
        && a.id != "output"
        && a.id != "results_dir"
        && !OUTPUT_ARGS.iter().any(|(t, i)| *t == tool && *i == a.id)
}

pub fn entry(tool: &str) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.tool == tool)
}

#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    /// Un archivo o una carpeta de archivos.
    Input { path: String },
    /// Una orden de `hipso`; `args` asigna a cada identificador de argumento sus valores.
    Tool {
        tool: String,
        args: BTreeMap<String, Vec<String>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub kind: NodeKind,
    /// Los productos se guardan en la carpeta de resultados (si no, se borran cuando nada los
    /// necesita).
    pub keep: bool,
    pub x: f32,
    pub y: f32,
}

/// Los productos de `from` van a la opción de archivo `port` de `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub port: String,
}

/// Una opción de un nodo expuesta como parámetro del flujo: se cambia sin abrir el nodo, y las que
/// comparten nombre cambian a la vez (la celda del MDT y la del CHM, por ejemplo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub node: String,
    pub arg: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Las opciones expuestas como parámetros.
    pub params: Vec<Param>,
    /// Adónde van los productos conservados (vacío: una carpeta junto al modelo).
    pub results: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub node: Option<String>,
    pub text: String,
}

impl Model {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Un identificador que no usa ningún nodo.
    pub fn new_id(&self) -> String {
        let mut k = self.nodes.len() + 1;
        loop {
            let id = format!("n{k}");
            if self.node(&id).is_none() {
                return id;
            }
            k += 1;
        }
    }

    pub fn to_json(&self) -> String {
        let mut out = format!(
            "{{\"hipso_modelo\":1,\"results\":{},\"nodes\":[",
            quote(&self.results)
        );
        for (i, n) in self.nodes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"id\":{},\"label\":{},\"keep\":{},\"x\":{},\"y\":{},",
                quote(&n.id),
                quote(&n.label),
                n.keep,
                n.x,
                n.y
            ));
            match &n.kind {
                NodeKind::Input { path } => {
                    out.push_str(&format!("\"type\":\"input\",\"path\":{}}}", quote(path)));
                }
                NodeKind::Tool { tool, args } => {
                    out.push_str(&format!("\"type\":\"tool\",\"tool\":{},\"args\":{{", quote(tool)));
                    for (k, (id, vals)) in args.iter().enumerate() {
                        if k > 0 {
                            out.push(',');
                        }
                        out.push_str(&format!(
                            "{}:[{}]",
                            quote(id),
                            vals.iter().map(|v| quote(v)).collect::<Vec<_>>().join(",")
                        ));
                    }
                    out.push_str("}}");
                }
            }
        }
        out.push_str("],\"edges\":[");
        for (i, e) in self.edges.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"from\":{},\"to\":{},\"port\":{}}}",
                quote(&e.from),
                quote(&e.to),
                quote(&e.port)
            ));
        }
        out.push(']');
        // los de nodos que ya no existen no se guardan
        let params: Vec<String> = self
            .params
            .iter()
            .filter(|p| self.node(&p.node).is_some())
            .map(|p| {
                format!(
                    "{{\"name\":{},\"node\":{},\"arg\":{}}}",
                    quote(&p.name),
                    quote(&p.node),
                    quote(&p.arg)
                )
            })
            .collect();
        if !params.is_empty() {
            out.push_str(&format!(",\"params\":[{}]", params.join(",")));
        }
        out.push('}');
        out
    }

    pub fn from_json(text: &str) -> Result<Model> {
        let j = Json::parse(text)?;
        if j.get("hipso_modelo").is_none() {
            return Err(Error::Format("no es un modelo de flujo de HIPSO".into()));
        }
        let mut m = Model {
            results: json_str(&j, "results"),
            ..Model::default()
        };
        for n in j.get("nodes").and_then(Json::as_array).unwrap_or(&[]) {
            let kind = match json_str(n, "type").as_str() {
                "input" => NodeKind::Input {
                    path: json_str(n, "path"),
                },
                "tool" => {
                    let mut args = BTreeMap::new();
                    if let Some(Json::Obj(members)) = n.get("args") {
                        for (k, v) in members {
                            let vals = v
                                .as_array()
                                .unwrap_or(&[])
                                .iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect();
                            args.insert(k.clone(), vals);
                        }
                    }
                    NodeKind::Tool {
                        tool: json_str(n, "tool"),
                        args,
                    }
                }
                other => return Err(Error::Format(format!("nodo de tipo desconocido: «{other}»"))),
            };
            m.nodes.push(Node {
                id: json_str(n, "id"),
                label: json_str(n, "label"),
                kind,
                keep: json_bool(n, "keep"),
                x: n.get("x").and_then(Json::as_f64).unwrap_or(0.0) as f32,
                y: n.get("y").and_then(Json::as_f64).unwrap_or(0.0) as f32,
            });
        }
        for p in j.get("params").and_then(Json::as_array).unwrap_or(&[]) {
            m.params.push(Param {
                name: json_str(p, "name"),
                node: json_str(p, "node"),
                arg: json_str(p, "arg"),
            });
        }
        for e in j.get("edges").and_then(Json::as_array).unwrap_or(&[]) {
            m.edges.push(Edge {
                from: json_str(e, "from"),
                to: json_str(e, "to"),
                port: json_str(e, "port"),
            });
        }
        Ok(m)
    }

    /// Los nodos en un orden en el que cada uno va después de los que lo alimentan; `None` cuando
    /// hay un bucle.
    pub fn order(&self) -> Option<Vec<usize>> {
        let index: HashMap<&str, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut depth = vec![0usize; self.nodes.len()];
        let mut indeg = vec![0usize; self.nodes.len()];
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for e in &self.edges {
            if let (Some(&a), Some(&b)) = (index.get(e.from.as_str()), index.get(e.to.as_str())) {
                indeg[b] += 1;
                out[a].push(b);
            }
        }
        let mut ready: Vec<usize> = (0..self.nodes.len()).filter(|i| indeg[*i] == 0).collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        // entre los que están listos va primero el que antes se añadió al flujo
        while !ready.is_empty() {
            let first = ready.iter().enumerate().min_by_key(|(_, i)| **i).map_or(0, |(k, _)| k);
            let i = ready.swap_remove(first);
            order.push(i);
            for &b in &out[i] {
                depth[b] = depth[b].max(depth[i] + 1);
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    ready.push(b);
                }
            }
        }
        (order.len() == self.nodes.len()).then_some(order)
    }

    /// A cuántos pasos de las entradas está cada nodo (0 para una entrada), para colocar el lienzo
    /// en columnas. Un nodo dentro de un bucle recibe 0.
    pub fn depths(&self) -> Vec<usize> {
        let mut depth = vec![0usize; self.nodes.len()];
        if let Some(order) = self.order() {
            let index: HashMap<&str, usize> = self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.id.as_str(), i))
                .collect();
            for i in order {
                for e in self.edges.iter().filter(|e| e.to == self.nodes[i].id) {
                    if let Some(&a) = index.get(e.from.as_str()) {
                        depth[i] = depth[i].max(depth[a] + 1);
                    }
                }
            }
        }
        depth
    }

    /// Todo lo que impide ejecutar el modelo, con las palabras que muestra el lienzo.
    pub fn problems(&self, schema: &Schema) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut add = |node: Option<&str>, text: String| {
            out.push(Problem {
                node: node.map(str::to_string),
                text,
            });
        };
        if self.nodes.is_empty() {
            add(None, "El flujo está vacío.".into());
            return out;
        }
        if self.order().is_none() {
            add(None, "Hay un bucle: un nodo depende de su propio resultado.".into());
        }
        let mut ids = HashSet::new();
        for n in &self.nodes {
            if !valid_id(&n.id) {
                add(Some(&n.id), format!("El identificador «{}» no vale: solo letras sin tilde, cifras, «-» y «_».", n.id));
            }
            if !ids.insert(folder_name(&n.id).to_lowercase()) {
                add(Some(&n.id), format!("El identificador «{}» está repetido.", n.id));
            }
        }
        for e in &self.edges {
            if self.node(&e.from).is_none() || self.node(&e.to).is_none() {
                add(None, format!("Un hilo une nodos que no existen ({} → {}).", e.from, e.to));
            }
        }
        for n in &self.nodes {
            match &n.kind {
                NodeKind::Input { path } => {
                    if path.trim().is_empty() {
                        add(Some(&n.id), format!("«{}» no tiene archivo ni carpeta.", self.name(n)));
                    } else if !Path::new(path).exists() {
                        add(Some(&n.id), format!("«{}»: no existe {path}.", self.name(n)));
                    }
                }
                NodeKind::Tool { tool, args } => {
                    let Some(spec) = schema.tool(tool) else {
                        add(Some(&n.id), format!("«{tool}» no es una herramienta de HIPSO."));
                        continue;
                    };
                    for a in &spec.args {
                        if a.id == "results_dir" || a.id == "output" {
                            continue;
                        }
                        let takes = arg_kind(tool, &a.id);
                        let wired: Vec<&Edge> = self
                            .edges
                            .iter()
                            .filter(|e| e.to == n.id && e.port == a.id)
                            .collect();
                        let typed = args.get(&a.id).is_some_and(|v| v.iter().any(|s| !s.trim().is_empty()));
                        for e in &wired {
                            if let Some(src) = self.node(&e.from)
                                && !takes_from(src, takes)
                            {
                                add(
                                    Some(&n.id),
                                    format!(
                                        "«{}» no puede recibir lo que produce «{}».",
                                        self.name(n),
                                        self.name(src)
                                    ),
                                );
                            }
                        }
                        for e in &wired {
                            if let Some(src) = self.node(&e.from)
                                && let NodeKind::Input { path } = &src.kind
                                && Path::new(path).exists()
                                && !brings(Path::new(path), takes)
                            {
                                add(
                                    Some(&n.id),
                                    format!(
                                        "«{}» necesita archivos de tipo {} y «{}» no trae ninguno.",
                                        self.name(n),
                                        takes.name(),
                                        self.name(src)
                                    ),
                                );
                            }
                        }
                        if a.required && !a.flag && a.default.is_none() && wired.is_empty() && !typed {
                            let what = a.long.as_deref().map_or(a.id.clone(), |l| format!("--{l}"));
                            add(
                                Some(&n.id),
                                format!("«{}»: falta {} ({}).", self.name(n), what, first_line(&a.help)),
                            );
                        }
                    }
                    // opciones que la herramienta no tiene y valores fuera de los que admite
                    for (k, vs) in args {
                        let Some(a) = spec.arg(k) else {
                            add(Some(&n.id), format!("«{}»: la herramienta {tool} no tiene la opción «{k}».", self.name(n)));
                            continue;
                        };
                        if a.values.is_empty() {
                            continue;
                        }
                        for v in vs.iter().filter(|v| !v.trim().is_empty() && !v.starts_with(['$', '{'])) {
                            if !a.values.iter().any(|ok| ok == v) {
                                add(
                                    Some(&n.id),
                                    format!(
                                        "«{}»: «{v}» no es un valor de --{} (admite: {}).",
                                        self.name(n),
                                        a.long.as_deref().unwrap_or(&a.id),
                                        a.values.join(", ")
                                    ),
                                );
                            }
                        }
                    }
                    for e in self.edges.iter().filter(|e| e.to == n.id) {
                        if spec.arg(&e.port).is_none_or(|a| !a.path) {
                            add(
                                Some(&n.id),
                                format!("«{}» no tiene la entrada «{}».", self.name(n), e.port),
                            );
                        }
                    }
                }
            }
        }
        out
    }

    /// Los nombres de los parámetros de los nodos que existen, en el orden en que se expusieron.
    pub fn parameter_names(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for p in &self.params {
            if self.node(&p.node).is_some() && !out.contains(&p.name.as_str()) {
                out.push(&p.name);
            }
        }
        out
    }

    /// Las opciones que cambia el parámetro `name`: nodo y opción.
    pub fn parameter_targets<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (&'a Node, &'a str)> + 'a {
        self.params
            .iter()
            .filter(move |p| p.name == name)
            .filter_map(|p| self.node(&p.node).map(|n| (n, p.arg.as_str())))
    }

    /// El valor de una opción de un nodo de herramienta, si se ha fijado.
    pub fn value(&self, node: &str, arg: &str) -> Option<&str> {
        match &self.node(node)?.kind {
            NodeKind::Tool { args, .. } => args.get(arg).and_then(|v| v.first()).map(String::as_str),
            NodeKind::Input { .. } => None,
        }
    }

    /// El nombre del parámetro que expone una opción.
    pub fn parameter_of(&self, node: &str, arg: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|p| p.node == node && p.arg == arg)
            .map(|p| p.name.as_str())
    }

    fn put(&mut self, node: &str, arg: &str, value: Option<Vec<String>>) {
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == node)
            && let NodeKind::Tool { args, .. } = &mut n.kind
        {
            match value {
                Some(v) => {
                    args.insert(arg.to_string(), v);
                }
                None => {
                    args.remove(arg);
                }
            }
        }
    }

    /// Expone una opción como el parámetro `name`. Si ya existe, la opción toma su valor.
    pub fn expose(&mut self, node: &str, arg: &str, name: &str) {
        self.unexpose(node, arg);
        let shared = self.parameter_targets(name).next().map(|(n, a)| match &n.kind {
            NodeKind::Tool { args, .. } => args.get(a).cloned(),
            NodeKind::Input { .. } => None,
        });
        if let Some(value) = shared {
            self.put(node, arg, value);
        }
        self.params.push(Param {
            name: name.to_string(),
            node: node.to_string(),
            arg: arg.to_string(),
        });
    }

    pub fn unexpose(&mut self, node: &str, arg: &str) {
        self.params.retain(|p| p.node != node || p.arg != arg);
    }

    /// Lleva el valor de la opción `arg` de `node` a las que comparten su parámetro.
    pub fn share(&mut self, node: &str, arg: &str) {
        let Some(name) = self.parameter_of(node, arg).map(str::to_string) else { return };
        let value = match self.node(node).map(|n| &n.kind) {
            Some(NodeKind::Tool { args, .. }) => args.get(arg).cloned(),
            _ => return,
        };
        let others: Vec<(String, String)> = self
            .parameter_targets(&name)
            .map(|(n, a)| (n.id.clone(), a.to_string()))
            .collect();
        for (n, a) in others {
            self.put(&n, &a, value.clone());
        }
    }

    /// Da valor a un parámetro, o a una opción nombrada como `nodo.opción`. Un valor vacío devuelve
    /// la opción a su valor por defecto.
    pub fn set_parameter(&mut self, schema: &Schema, name: &str, value: &str) -> Result<()> {
        let value = value.trim();
        let new = (!value.is_empty()).then(|| vec![value.to_string()]);
        let mut targets: Vec<(String, String)> = self
            .parameter_targets(name)
            .map(|(n, a)| (n.id.clone(), a.to_string()))
            .collect();
        if targets.is_empty()
            && let Some((node, option)) = name.rsplit_once('.')
        {
            for n in self.nodes.iter().filter(|n| n.id == node || self.name(n) == node) {
                let NodeKind::Tool { tool, .. } = &n.kind else { continue };
                let found = schema.tool(tool).and_then(|s| {
                    s.args
                        .iter()
                        .find(|a| a.id == option || a.long.as_deref() == Some(option))
                });
                if let Some(a) = found {
                    targets.push((n.id.clone(), a.id.clone()));
                }
            }
        }
        if targets.is_empty() {
            let known = self.parameter_names().join(", ");
            return Err(Error::Param(if known.is_empty() {
                format!("el flujo no tiene el parámetro «{name}»; una opción se nombra como nodo.opción")
            } else {
                format!("el flujo no tiene el parámetro «{name}»; tiene: {known}")
            }));
        }
        for (n, a) in targets {
            self.put(&n, &a, new.clone());
        }
        Ok(())
    }

    /// El trozo del flujo que hace falta para llegar al nodo `target` (por identificador o nombre):
    /// él y todo lo que lo alimenta. En él es un resultado final y por eso se guarda.
    pub fn upto(&self, target: &str) -> Result<Model> {
        let id = match self.node(target) {
            Some(n) => n.id.clone(),
            None => {
                let named: Vec<&Node> = self.nodes.iter().filter(|n| self.name(n) == target).collect();
                match named.as_slice() {
                    [one] => one.id.clone(),
                    [] => return Err(Error::Param(format!("el flujo no tiene ningún nodo «{target}»"))),
                    _ => {
                        return Err(Error::Param(format!(
                            "hay varios nodos «{target}»: indica su identificador"
                        )));
                    }
                }
            }
        };
        let mut wanted = HashSet::from([id]);
        loop {
            let before = wanted.len();
            for e in &self.edges {
                if wanted.contains(&e.to) {
                    wanted.insert(e.from.clone());
                }
            }
            if wanted.len() == before {
                break;
            }
        }
        let mut part = self.clone();
        part.nodes.retain(|n| wanted.contains(&n.id));
        part.edges.retain(|e| wanted.contains(&e.from) && wanted.contains(&e.to));
        part.params.retain(|p| wanted.contains(&p.node));
        Ok(part)
    }

    /// Si los productos del nodo se guardan: los marcados y los finales (aquellos de los que no
    /// sale ningún hilo), que son el resultado del flujo.
    pub fn kept(&self, n: &Node) -> bool {
        n.keep || !self.edges.iter().any(|e| e.from == n.id)
    }

    /// Lo que no impide ejecutar el flujo pero probablemente no es lo que se quería.
    pub fn warnings(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        for name in self.parameter_names() {
            let mut values = self.parameter_targets(name).map(|(n, a)| self.value(&n.id, a));
            let first = values.next();
            if values.any(|v| Some(v) != first) {
                out.push(Problem {
                    node: None,
                    text: format!("El parámetro «{name}» tiene valores distintos en sus nodos."),
                });
            }
        }
        for n in &self.nodes {
            let NodeKind::Tool { tool, .. } = &n.kind else { continue };
            let fed = |port: &str| -> Vec<&Node> {
                self.edges
                    .iter()
                    .filter(|e| e.to == n.id && e.port == port)
                    .filter_map(|e| self.node(&e.from))
                    .collect()
            };
            let canopy = match tool.as_str() {
                "canopy-gaps" => "input",
                "trees" => "chm",
                _ => "",
            };
            for src in fed(canopy) {
                if matches!(&src.kind, NodeKind::Tool { tool, .. } if tool == "dtm" || tool == "dsm") {
                    out.push(Problem {
                        node: Some(n.id.clone()),
                        text: format!(
                            "«{}» espera alturas de la vegetación (un CHM) y recibe «{}», que da elevaciones.",
                            self.name(n),
                            self.name(src)
                        ),
                    });
                }
            }
            if matches!(tool.as_str(), "chm" | "metrics") && fed("dtm").is_empty() {
                let typed = matches!(&n.kind, NodeKind::Tool { args, .. } if args.contains_key("dtm"));
                if !typed {
                    out.push(Problem {
                        node: Some(n.id.clone()),
                        text: format!(
                            "«{}» no recibe ningún MDT: usará el que haya junto a cada nube y fallará si no lo hay.",
                            self.name(n)
                        ),
                    });
                }
            }
        }
        out
    }

    pub fn name(&self, n: &Node) -> String {
        if !n.label.trim().is_empty() {
            return n.label.clone();
        }
        match &n.kind {
            NodeKind::Input { path } => Path::new(path)
                .file_name()
                .map_or("Entrada".into(), |f| f.to_string_lossy().into_owned()),
            NodeKind::Tool { tool, .. } => entry(tool).map_or(tool.clone(), |e| e.title.to_string()),
        }
    }
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

/// Si lo que produce el nodo `src` puede ir a la opción `arg` de `tool`.
pub fn can_feed(src: &Node, tool: &str, arg: &str) -> bool {
    takes_from(src, arg_kind(tool, arg))
}

/// Si el nodo `src` puede alimentar una opción que admite archivos del tipo `want`.
fn takes_from(src: &Node, want: Kind) -> bool {
    match &src.kind {
        NodeKind::Input { .. } => true,
        NodeKind::Tool { tool, .. } => want.takes(entry(tool).map_or(&[], |e| e.makes)),
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub folder: PathBuf,
    /// Cuántas unidades (teselas o pasos) han fallado; la lista está en `errores.csv`.
    pub failed: usize,
    /// El motivo del primer fallo.
    pub first_error: String,
    /// Los productos conservados: el nodo y los archivos que ha producido ahora en la carpeta de
    /// resultados.
    pub outputs: Vec<(String, Vec<PathBuf>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
    Done,
    Failed,
}

pub struct Run<'a> {
    pub exe: &'a Path,
    pub schema: &'a Schema,
    /// Adónde van los resultados; la carpeta del propio modelo si está vacío.
    pub results: &'a Path,
    /// Valores para los nodos de entrada, por nombre o identificador, que sustituyen a los
    /// guardados en el modelo.
    pub inputs: &'a HashMap<String, String>,
    pub cancel: &'a AtomicBool,
    /// Seguir la última ejecución sin terminar de este flujo en lugar de empezar otra.
    pub resume: bool,
    /// Cuántas teselas tratar a la vez; 0, las que admitan los núcleos y la memoria.
    pub jobs: usize,
}

/// Un archivo oculto: los que crean los sistemas de archivos (`._nombre` en discos externos)
/// no son productos.
pub(crate) use crate::paths::is_hidden;

pub(crate) fn files_of(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_dir() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(path)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && !is_hidden(p))
            .collect();
        v.sort();
        Ok(v)
    } else {
        Ok(vec![path.to_path_buf()])
    }
}

/// Si la entrada trae algún archivo del tipo `want`. Se para en el primero: la interfaz lo pregunta
/// en cada fotograma y una carpeta puede tener cientos de miles de teselas.
fn brings(path: &Path, want: Kind) -> bool {
    if path.is_dir() {
        std::fs::read_dir(path).is_ok_and(|d| d.flatten().any(|e| !is_hidden(&e.path()) && want.accepts(&e.path())))
    } else {
        want.accepts(path)
    }
}

/// Si `id` sirve como identificador de un nodo: nombra su carpeta de trabajo, así que no admite
/// rutas (`..`, separadores ni unidades de disco).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Un nombre que sirve como nombre de carpeta.
pub(crate) fn folder_name(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let t = t.trim_matches('_').to_string();
    if t.is_empty() { "resultado".into() } else { t }
}

/// Un nombre de carpeta que todavía no existe en `base`.
pub(crate) fn free_name(base: &Path, name: &str) -> PathBuf {
    let first = base.join(name);
    if !first.exists() {
        return first;
    }
    let mut k = 2;
    loop {
        let p = base.join(format!("{name}_{k}"));
        if !p.exists() {
            return p;
        }
        k += 1;
    }
}

/// La línea de órdenes de un nodo de herramienta: las opciones que ha fijado, los archivos que
/// recibió y `-o` cuando la herramienta no puede elegir el nombre de su salida.
pub(crate) fn command_line(
    spec: &ToolSpec,
    node: &Node,
    args: &BTreeMap<String, Vec<String>>,
    sent: &HashMap<String, Vec<PathBuf>>,
    output: Option<&Path>,
) -> Vec<String> {
    let mut opts = Vec::new();
    let mut positional = Vec::new();
    let _ = node;
    for a in &spec.args {
        if a.id == "results_dir" {
            continue;
        }
        if a.id == "output" && !a.positional {
            if let (Some(out), Some(l)) = (output, &a.long) {
                opts.push(format!("--{l}"));
                opts.push(out.display().to_string());
            }
            continue;
        }
        let named = spec.name == "calc" && a.id == "inputs";
        let values: Vec<String> = match sent.get(&a.id) {
            // los rásteres de la calculadora se llaman A, B, C... en el orden en que se enviaron
            Some(files) if named && files.len() > 1 => files
                .iter()
                .zip('A'..='Z')
                .map(|(f, c)| format!("{c}={}", f.display()))
                .collect(),
            Some(files) if !files.is_empty() => files.iter().map(|f| f.display().to_string()).collect(),
            _ => args
                .get(&a.id)
                .map(|v| v.iter().filter(|s| !s.trim().is_empty()).cloned().collect())
                .unwrap_or_default(),
        };
        if values.is_empty() {
            continue;
        }
        if a.positional {
            positional.extend(values);
        } else if let Some(l) = &a.long {
            if a.flag {
                if values[0] == "true" {
                    opts.push(format!("--{l}"));
                }
            } else if a.multiple {
                for v in values {
                    opts.push(format!("--{l}"));
                    opts.push(v);
                }
            } else {
                opts.push(format!("--{l}"));
                opts.push(values[0].clone());
            }
        }
    }
    let mut line = opts;
    line.extend(positional);
    line
}

/// Ejecuta `exe` con `argv`, pasa sus líneas de salida a `log` y lo detiene cuando `cancel` está
/// activado.
/// La línea de órdenes de una herramienta con las opciones dadas (sin archivos enviados por
/// hilos), la misma que escribe el constructor de flujos.
pub fn tool_argv(spec: &ToolSpec, args: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let node = Node {
        id: String::new(),
        label: String::new(),
        kind: NodeKind::Input { path: String::new() },
        keep: false,
        x: 0.0,
        y: 0.0,
    };
    // `command_line` omite la carpeta de resultados (los flujos la ponen ellos); sin esto, la
    // carpeta elegida en una ventana o en un lote no llegaría a la orden
    let mut v = Vec::new();
    if let Some(dir) = args.get("results_dir").and_then(|d| d.first()).filter(|d| !d.trim().is_empty()) {
        v.push("--results-dir".to_string());
        v.push(dir.clone());
    }
    v.push(spec.name.clone());
    v.extend(command_line(spec, &node, args, &HashMap::new(), None));
    v
}

/// El programa se está cerrando: las órdenes en marcha se detienen.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// Cuántas órdenes y flujos están en marcha.
static BUSY: AtomicUsize = AtomicUsize::new(0);

/// Cuenta un trabajo en marcha mientras vive.
struct Busy;

impl Busy {
    fn new() -> Self {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Para el cierre del programa: detiene las órdenes en marcha y espera, como mucho `wait`, a que
/// terminen de borrar lo que dejaban a medias. Sin esto seguirían escribiendo tras cerrar.
pub fn shutdown(wait: std::time::Duration) {
    CLOSING.store(true, Ordering::SeqCst);
    let from = std::time::Instant::now();
    while BUSY.load(Ordering::SeqCst) > 0 && from.elapsed() < wait {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// La longitud de línea de órdenes a partir de la cual los argumentos van en un archivo.
const MAX_COMMAND: usize = 30_000;
/// La opción con la que `hipso` lee sus argumentos de un archivo, uno por línea.
pub const ARGS_FILE: &str = "--args-file";

/// El archivo temporal con los argumentos de una orden; se borra al soltarlo.
struct ArgsFile(PathBuf);

impl ArgsFile {
    fn write(argv: &[String]) -> std::io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "hipso_args_{}_{}.txt",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, argv.join("\n"))?;
        Ok(Self(path))
    }
}

impl Drop for ArgsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Las esperas entre intentos de lanzar un proceso al que se le ha denegado el acceso (ms).
const RETRY_MS: [u64; 6] = [100, 250, 500, 1000, 2000, 4000];

/// Arranca el proceso. En Windows un antivirus puede retener el ejecutable unos instantes cuando se
/// lanza muchas veces seguidas, y el sistema responde «Acceso denegado»: se reintenta antes de dar
/// la orden por fallida.
fn start(
    command: &mut std::process::Command,
    cancel: &AtomicBool,
    log: &mut dyn FnMut(&str),
) -> std::io::Result<std::process::Child> {
    for wait in RETRY_MS {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                if cancel.load(Ordering::Relaxed) || CLOSING.load(Ordering::SeqCst) {
                    return Err(e);
                }
                log(&format!("el sistema ha denegado el lanzamiento; se reintenta en {wait} ms"));
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
            other => return other,
        }
    }
    command.spawn()
}

/// Lanza `exe` con `argv` y entrega a `log` lo que escribe. Si se cancela, el proceso se detiene y
/// se borran los productos que había anunciado.
pub fn spawn(exe: &Path, argv: &[String], cancel: &AtomicBool, log: &mut dyn FnMut(&str)) -> Result<()> {
    spawn_with(exe, argv, &[], cancel, log, &mut |_| {})
}

/// Como [`spawn`], con variables de entorno y recibiendo en `announced` cada producto que la orden
/// dice que va a crear. Lo anunciado antes de que la orden dé una hoja por terminada ya está
/// entero y no se borra al cancelar.
pub fn spawn_with(
    exe: &Path,
    argv: &[String],
    env: &[(&str, PathBuf)],
    cancel: &AtomicBool,
    log: &mut dyn FnMut(&str),
    announced: &mut dyn FnMut(&Path),
) -> Result<()> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let _busy = Busy::new();
    let mut created: Vec<PathBuf> = Vec::new();
    // Windows no admite líneas de órdenes de más de 32767 caracteres (cientos de hojas): las
    // largas van en un archivo
    let list = if argv.iter().map(|a| a.len() + 3).sum::<usize>() > MAX_COMMAND {
        Some(ArgsFile::write(argv)?)
    } else {
        None
    };
    let mut command = Command::new(exe);
    match &list {
        Some(f) => command.arg(ARGS_FILE).arg(&f.0),
        None => command.args(argv),
    };
    command
        .env(crate::paths::ANNOUNCE_ENV, "1")
        .envs(env.iter().map(|(k, v)| (*k, v.as_os_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = start(&mut command, cancel, log)
        .map_err(|e| Error::Param(format!("no se pudo lanzar {}: {e}", exe.display())))?;
    let (tx, rx) = mpsc::channel::<String>();
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for l in BufReader::new(o).lines().map_while(std::result::Result::ok) {
                let _ = tx.send(l);
            }
        }));
    }
    if let Some(o) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for l in BufReader::new(o).lines().map_while(std::result::Result::ok) {
                let _ = tx.send(l);
            }
        }));
    }
    drop(tx);
    let mut last_error = String::new();
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(l) => {
                if let Some(p) = l.strip_prefix(crate::paths::ANNOUNCE) {
                    announced(Path::new(p));
                    created.push(PathBuf::from(p));
                    continue;
                }
                if l.starts_with(crate::sheets::DONE) {
                    created.clear();
                }
                if l.starts_with("error") {
                    last_error = l.clone();
                }
                log(&l);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if cancel.load(Ordering::Relaxed) || CLOSING.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            for r in readers {
                let _ = r.join();
            }
            // lo anunciado que aún no se había leído
            for l in rx.try_iter() {
                if let Some(p) = l.strip_prefix(crate::paths::ANNOUNCE) {
                    created.push(PathBuf::from(p));
                }
            }
            for p in &created {
                crate::paths::remove_partial(p);
            }
            return Err(Error::Param("cancelado".into()));
        }
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else if last_error.is_empty() {
        Err(Error::Param(format!("la orden terminó con {status}")))
    } else {
        Err(Error::Param(last_error))
    }
}

impl Model {
    /// Ejecuta el modelo, cada nodo como órdenes de `hipso` (véase [`crate::flowrun`]). Cada
    /// ejecución escribe en una carpeta propia dentro de la de resultados (`ejecucion`,
    /// `ejecucion_2`…), de modo que nunca toca lo que ya había. Lo que falla se anota y lo demás
    /// sigue; si se detiene, se puede reanudar.
    pub fn run(
        &self,
        r: &Run,
        state: &mut dyn FnMut(&str, State),
        log: &mut dyn FnMut(&str),
    ) -> Result<Report> {
        // los nodos de entrada sustituidos al ejecutar cuentan ya para comprobar el modelo
        let mut replaced = self.clone();
        for n in &mut replaced.nodes {
            if let NodeKind::Input { path } = &mut n.kind
                && let Some(p) = r.inputs.get(&n.label).or_else(|| r.inputs.get(&n.id))
            {
                *path = p.clone();
            }
        }
        let _busy = Busy::new();
        if let Some(p) = replaced.problems(r.schema).first() {
            return Err(Error::Param(p.text.clone()));
        }
        crate::flowrun::execute(&replaced, r, state, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        let p = |id: &str, positional: bool, required: bool, path: bool| ArgSpec {
            id: id.into(),
            long: (!positional).then(|| id.replace('_', "-")),
            positional,
            required,
            path,
            ..ArgSpec::default()
        };
        Schema {
            tools: vec![
                ToolSpec {
                    name: "chm".into(),
                    about: "x".into(),
                    args: vec![p("inputs", true, true, true), p("output", false, false, true)],
                },
                ToolSpec {
                    name: "zonal".into(),
                    about: "x".into(),
                    args: vec![p("raster", true, true, true), p("regions", false, true, true)],
                },
            ],
        }
    }

    #[test]
    fn the_folder_chosen_in_a_window_reaches_the_command() {
        let s = schema();
        let chm = s.tool("chm").unwrap();
        let mut args = BTreeMap::new();
        args.insert("inputs".to_string(), vec!["a.laz".to_string()]);
        assert_eq!(tool_argv(chm, &args), ["chm", "a.laz"]);
        args.insert("results_dir".to_string(), vec!["/salida".to_string()]);
        assert_eq!(tool_argv(chm, &args), ["--results-dir", "/salida", "chm", "a.laz"]);
        args.insert("results_dir".to_string(), vec!["  ".to_string()]);
        assert_eq!(tool_argv(chm, &args), ["chm", "a.laz"]);
    }

    fn tool(id: &str, name: &str, keep: bool) -> Node {
        Node {
            id: id.into(),
            label: String::new(),
            kind: NodeKind::Tool {
                tool: name.into(),
                args: BTreeMap::new(),
            },
            keep,
            x: 0.0,
            y: 0.0,
        }
    }

    fn input(id: &str, path: &str) -> Node {
        Node {
            id: id.into(),
            label: String::new(),
            kind: NodeKind::Input { path: path.into() },
            keep: false,
            x: 0.0,
            y: 0.0,
        }
    }

    #[test]
    fn the_schema_and_the_model_survive_their_text() -> Result<()> {
        let s = schema();
        assert_eq!(Schema::from_json(&s.to_json())?, s);
        let mut m = Model::default();
        m.nodes.push(input("n1", "/tmp/a \"b\".las"));
        let mut t = tool("n2", "chm", true);
        if let NodeKind::Tool { args, .. } = &mut t.kind {
            args.insert("cell".into(), vec!["0.5".into()]);
        }
        m.nodes.push(t);
        m.edges.push(Edge {
            from: "n1".into(),
            to: "n2".into(),
            port: "inputs".into(),
        });
        m.results = "res".into();
        assert_eq!(Model::from_json(&m.to_json())?, m);
        Ok(())
    }

    #[test]
    fn order_puts_each_node_after_its_sources_and_finds_loops() {
        let mut m = Model::default();
        m.nodes = vec![tool("b", "zonal", true), input("a", "x"), tool("c", "chm", false)];
        m.edges = vec![
            Edge { from: "a".into(), to: "c".into(), port: "inputs".into() },
            Edge { from: "c".into(), to: "b".into(), port: "raster".into() },
        ];
        let order = m.order().unwrap_or_default();
        let pos = |id: &str| order.iter().position(|&i| m.nodes[i].id == id);
        assert!(pos("a") < pos("c") && pos("c") < pos("b"));
        assert_eq!(m.depths(), vec![2, 0, 1]);
        m.edges.push(Edge { from: "b".into(), to: "c".into(), port: "inputs".into() });
        assert!(m.order().is_none());
        assert!(m.problems(&schema()).iter().any(|p| p.text.contains("bucle")));
    }

    #[test]
    fn a_node_id_cannot_name_a_path() {
        for bad in ["..", "", "a/b", "a\\b", "C:", "/tmp", "."] {
            assert!(!valid_id(bad), "{bad}");
            let mut m = Model::default();
            m.nodes = vec![input(bad, "x"), tool("c", "chm", true)];
            assert!(m.problems(&schema()).iter().any(|p| p.text.contains("no vale")), "{bad}");
        }
        assert!(valid_id("n1") && valid_id("mdt_1-a"));
    }

    #[test]
    fn problems_say_what_is_missing_and_what_cannot_be_connected() {
        let s = schema();
        let mut m = Model::default();
        m.nodes = vec![input("a", ""), tool("b", "zonal", false), tool("c", "nada", true)];
        let texts: Vec<String> = m.problems(&s).into_iter().map(|p| p.text).collect();
        assert!(texts.iter().any(|t| t.contains("no tiene archivo")));
        assert!(texts.iter().any(|t| t.contains("falta")));
        assert!(texts.iter().any(|t| t.contains("no es una herramienta")));
        // una herramienta ráster no puede recibir lo que produce una herramienta vectorial
        let mut m = Model::default();
        m.nodes = vec![tool("v", "buffer", false), tool("z", "chm", true)];
        m.edges = vec![Edge { from: "v".into(), to: "z".into(), port: "inputs".into() }];
        assert!(m.problems(&s).iter().any(|p| p.text.contains("no puede recibir")));
    }

    #[test]
    fn kinds_pick_main_files_and_skip_sidecars() {
        assert!(Kind::Vector.accepts(Path::new("a.SHP")));
        assert!(!Kind::Vector.accepts(Path::new("a.dbf")));
        assert!(Kind::Any.accepts(Path::new("a.laz")) && !Kind::Any.accepts(Path::new("a.prj")));
        assert!(Kind::Raster.takes(&[Kind::Cloud, Kind::Raster]) && !Kind::Raster.takes(&[Kind::Vector]));
    }

    #[test]
    fn final_nodes_are_always_kept() {
        let mut m = Model::default();
        m.nodes = vec![tool("a", "chm", false), tool("b", "chm", false)];
        m.edges = vec![Edge { from: "a".into(), to: "b".into(), port: "inputs".into() }];
        assert!(!m.kept(&m.nodes[0]) && m.kept(&m.nodes[1]));
    }

    /// Un modelo de dos pasos ejecutado con un sustituto de `hipso` (un guion de shell que escribe
    /// un archivo con el nombre de su orden) y después un fallo que no deja nada atrás.
    #[cfg(unix)]
    #[test]
    fn runs_in_order_keeps_the_marked_and_cleans_up_on_failure() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("hipso_model_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base)?;
        let exe = base.join("fake.sh");
        // argumentos: --results-dir DIR herramienta ...; la herramienta «chm» escribe DIR/chm.tif y
        // «zonal» falla
        std::fs::write(
            &exe,
            "#!/bin/sh\ndir=$2\ntool=$3\nif [ \"$tool\" = zonal ]; then echo 'error: no va' >&2; exit 1; fi\necho \"$@\" > \"$dir/$tool.tif\"\n",
        )?;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
        let las = base.join("a.las");
        crate::hag::tests::write_las(&las, &[(0.0, 0.0, 1.0, 2), (1.0, 1.0, 2.0, 2)])?;
        let s = schema();
        let mut m = Model::default();
        m.nodes = vec![input("n1", &las.display().to_string()), tool("n2", "chm", true)];
        m.edges = vec![Edge { from: "n1".into(), to: "n2".into(), port: "inputs".into() }];
        let results = base.join("res");
        let cancel = AtomicBool::new(false);
        let inputs = HashMap::new();
        let run = Run { exe: &exe, schema: &s, results: &results, inputs: &inputs, cancel: &cancel, resume: false, jobs: 0 };
        let mut states = Vec::new();
        let report = m.run(&run, &mut |id, st| states.push((id.to_string(), st)), &mut |_| {})?;
        assert_eq!(report.outputs.len(), 1);
        let made = &report.outputs[0].1;
        assert_eq!(made.len(), 1);
        assert!(made[0].is_file());
        assert!(std::fs::read_to_string(&made[0])?.contains(&las.display().to_string()));
        assert!(states.contains(&("n2".to_string(), State::Done)));
        // en la carpeta de la ejecución quedan la del nodo conservado y los papeles de la ejecución
        assert_eq!(report.folder, results.join("ejecucion"));
        assert!(report.folder.join("flujo.estado").is_file());
        assert_eq!(std::fs::read_dir(&report.folder)?.flatten().filter(|e| e.path().is_dir()).count(), 1);
        // una segunda ejecución no sobrescribe la primera
        m.run(&run, &mut |_, _| {}, &mut |_| {})?;
        assert_eq!(std::fs::read_dir(&results)?.flatten().count(), 2);
        // un paso que falla se anota, conserva lo ya terminado y deja la ejecución abierta
        m.nodes.push(tool("n3", "zonal", true));
        m.edges.push(Edge { from: "n2".into(), to: "n3".into(), port: "raster".into() });
        if let NodeKind::Tool { args, .. } = &mut m.nodes[2].kind {
            args.insert("regions".into(), vec!["r.shp".into()]);
        }
        let r = m.run(&run, &mut |_, _| {}, &mut |_| {})?;
        assert_eq!(r.failed, 1);
        assert!(r.first_error.contains("no va"));
        assert!(r.folder.join("errores.csv").is_file() && made[0].is_file());
        assert_eq!(crate::flowrun::resumable(&m, &results), Some(r.folder.clone()));
        let _ = std::fs::remove_dir_all(&base);
        Ok(())
    }

    #[test]
    fn parameters_change_their_nodes_together_and_a_flow_can_stop_at_a_node() -> Result<()> {
        let mut m = Model::from_json(
            r#"{"hipso_modelo":1,"nodes":[
                {"id":"n1","type":"input","path":"a.laz"},
                {"id":"n2","label":"MDT","type":"tool","tool":"dtm","args":{"cell":["2"]}},
                {"id":"n3","label":"CHM","type":"tool","tool":"chm","args":{}},
                {"id":"n4","label":"Otro","type":"tool","tool":"dsm","args":{}}],
              "edges":[{"from":"n1","to":"n2","port":"inputs"},{"from":"n2","to":"n3","port":"dtm"},
                       {"from":"n1","to":"n4","port":"inputs"}]}"#,
        )?;
        let schema = Schema::default();
        m.expose("n2", "cell", "celda");
        // la segunda opción toma el valor del parámetro
        m.expose("n3", "cell", "celda");
        assert_eq!(m.value("n3", "cell"), Some("2"));
        m.set_parameter(&schema, "celda", "5")?;
        assert_eq!((m.value("n2", "cell"), m.value("n3", "cell")), (Some("5"), Some("5")));
        assert!(m.set_parameter(&schema, "nada", "1").is_err());
        assert_eq!(Model::from_json(&m.to_json())?, m);
        let part = m.upto("CHM")?;
        assert_eq!(part.nodes.len(), 3);
        assert!(part.node("n3").is_some_and(|n| part.kept(n)));
        assert_eq!(m.upto("n2")?.parameter_names(), ["celda"]);
        assert!(m.upto("ninguno").is_err());
        Ok(())
    }

    #[test]
    fn metrics_outputs_can_feed_same_as_and_the_model_whatever_their_format() {
        let node = |tool: &str| Node {
            id: "x".into(),
            label: String::new(),
            kind: NodeKind::Tool { tool: tool.into(), args: Default::default() },
            keep: false,
            x: 0.0,
            y: 0.0,
        };
        let clip = node("clip");
        let metrics = node("metrics");
        assert!(can_feed(&clip, "metrics", "same_as"));
        assert!(can_feed(&metrics, "clip", "same_as"));
        assert!(can_feed(&metrics, "model", "cells"));
        assert!(entry("metrics").is_some_and(|e| e.makes.contains(&Kind::Raster)));
    }
}

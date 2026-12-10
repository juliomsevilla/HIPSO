//! La receta de unas métricas: con qué opciones se calcularon (qué puntos se usaron, sobre qué
//! alturas, con qué cortes). Se guarda junto a cada salida para que quien la use después, como
//! «Modelos de transición», pueda comprobar que las métricas de las muestras y las de las celdas
//! se midieron igual: un modelo ajustado con la media de la vegetación por encima de 2 m no vale
//! para un mapa de la media de todos los puntos.
//!
//! Dónde se guarda: dentro del archivo en un GeoPackage (tabla estándar `gpkg_metadata`) y en un
//! GeoTIFF (metadato del conjunto de datos), y en `<salida>_receta.json` junto a la tabla en los
//! demás formatos (CSV, Shapefile).

use std::path::{Path, PathBuf};

use crate::filter::{ClassSel, Filter, ReturnSel};
use crate::json::Json;
use crate::metrics::{MetricParams, StructureParams};
use crate::{Error, Result};

/// Nombre del metadato del GeoTIFF y de la fila de `gpkg_metadata` donde va la receta.
pub const KEY: &str = "HIPSO_RECETA";

/// De dónde salen las alturas de los puntos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heights {
    /// La cota de cada punto menos el MDT de su nube.
    #[default]
    Dtm,
    /// La nube ya trae alturas sobre el suelo.
    Normalized,
    /// Las cotas originales.
    Raw,
}

impl Heights {
    pub fn text(self) -> &'static str {
        match self {
            Heights::Dtm => "mdt",
            Heights::Normalized => "normalizadas",
            Heights::Raw => "originales",
        }
    }

    fn parse(s: &str) -> Heights {
        match s {
            "normalizadas" => Heights::Normalized,
            "originales" => Heights::Raw,
            _ => Heights::Dtm,
        }
    }
}

/// Las clases de un filtro en una forma única: `todas`, `2,3,5` o `~7,18`.
pub fn classes_text(c: &ClassSel) -> String {
    let allowed: Vec<u8> = (0..=255u8).filter(|&k| c.allows(k)).collect();
    let join = |v: &[u8]| v.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    if allowed.len() == 256 {
        "todas".into()
    } else if allowed.len() > 128 {
        let out: Vec<u8> = (0..=255u8).filter(|&k| !c.allows(k)).collect();
        format!("~{}", join(&out))
    } else {
        join(&allowed)
    }
}

/// Los retornos de un filtro en una forma única: `A`, o `F`, `L` y los números.
pub fn returns_text(r: &ReturnSel) -> String {
    use crate::filter::ReturnKind::{First, Intermediate, Last, Single};
    if r.kinds.iter().all(|k| *k) {
        return "A".into();
    }
    let mut s = String::new();
    if r.kinds[Single.index()] && r.kinds[First.index()] {
        s.push('F');
    }
    if r.kinds[Intermediate.index()] {
        s.push('I');
    }
    if r.kinds[Last.index()] {
        s.push('L');
    }
    for n in 1..=9 {
        if (r.numbers >> n) & 1 == 1 {
            s.push_str(&n.to_string());
        }
    }
    if s.is_empty() { "ninguno".into() } else { s }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricRecipe {
    /// `celda` o `muestra`.
    pub unit: String,
    /// Superficie de la unidad (m²): la de la celda o la media de las muestras.
    pub area: f64,
    pub classes: String,
    pub returns: String,
    pub zmin: Option<f64>,
    pub zmax: Option<f64>,
    pub noise_skipped: bool,
    pub heights: Heights,
    pub min_height: Option<f64>,
    pub heightbreak: f64,
    /// Estratos de altura y de intensidad; vacío: no se calcularon.
    pub strata: Vec<f64>,
    pub int_strata: Vec<f64>,
    /// Capa, altura, hueco, k, base de copa mínima y proporción; vacío: sin estructura.
    pub structure: Vec<f64>,
    /// Grosor de capa, altura máxima, puntos por vóxel, suelo y extinción; vacío: sin vóxeles.
    pub voxel: Vec<f64>,
    /// Lo que añade cada herramienta (la tabla de árboles, el grosor de capa del vóxel…).
    pub extra: Vec<(String, String)>,
}

impl MetricRecipe {
    pub fn new(unit: &str, area: f64, filter: &Filter, heights: Heights, heightbreak: f64) -> Self {
        Self {
            unit: unit.into(),
            area,
            classes: classes_text(&filter.classes),
            returns: returns_text(&filter.returns),
            zmin: filter.zmin,
            zmax: filter.zmax,
            noise_skipped: filter.skip_noise,
            heights,
            min_height: None,
            heightbreak,
            strata: Vec::new(),
            int_strata: Vec::new(),
            structure: Vec::new(),
            voxel: Vec::new(),
            extra: Vec::new(),
        }
    }

    /// La receta de unas métricas por celda.
    pub fn of_cells(p: &MetricParams, strata: bool) -> Self {
        let mut r = Self::new(
            "celda",
            p.cell * p.cell,
            &p.filter,
            p.heights,
            p.heightbreak,
        );
        r.min_height = p.min_height.is_finite().then_some(p.min_height);
        if strata {
            r.strata = p.strata.clone();
            r.int_strata = p.int_strata.clone();
        }
        r.structure = p
            .structure
            .as_ref()
            .map(structure_values)
            .unwrap_or_default();
        r.voxel = p.voxel.as_ref().map(voxel_values).unwrap_or_default();
        if let Some(t) = &p.trees {
            r = r.with("arboles", t.display().to_string());
        }
        r
    }

    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.extra.retain(|(k, _)| k != key);
        self.extra.push((key.into(), value.into()));
        self
    }

    pub fn extra(&self, key: &str) -> Option<&str> {
        self.extra
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// El filtro de puntos que describe la receta.
    pub fn filter(&self) -> Result<Filter> {
        Ok(Filter {
            classes: if self.classes == "todas" {
                ClassSel::all()
            } else {
                ClassSel::parse(&self.classes)?
            },
            returns: if self.returns == "A" {
                ReturnSel::all()
            } else {
                ReturnSel::parse(&self.returns.replace('I', ""))?
            },
            zmin: self.zmin,
            zmax: self.zmax,
            decimate: 1,
            skip_noise: self.noise_skipped,
        })
    }

    pub fn to_json(&self) -> String {
        let num = |v: f64| {
            if v.is_finite() {
                format!("{v}")
            } else {
                "null".into()
            }
        };
        let opt = |v: Option<f64>| v.map_or("null".into(), num);
        let list = |v: &[f64]| {
            format!(
                "[{}]",
                v.iter().map(|x| num(*x)).collect::<Vec<_>>().join(",")
            )
        };
        let extra = self
            .extra
            .iter()
            .map(|(k, v)| format!("{}:{}", quote(k), quote(v)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"unit\":{},\"area\":{},\"classes\":{},\"returns\":{},\"zmin\":{},\"zmax\":{},\"noise_skipped\":{},\"heights\":{},\"min_height\":{},\"heightbreak\":{},\"strata\":{},\"int_strata\":{},\"structure\":{},\"voxel\":{},\"extra\":{{{extra}}}}}",
            quote(&self.unit),
            num(self.area),
            quote(&self.classes),
            quote(&self.returns),
            opt(self.zmin),
            opt(self.zmax),
            self.noise_skipped,
            quote(self.heights.text()),
            opt(self.min_height),
            num(self.heightbreak),
            list(&self.strata),
            list(&self.int_strata),
            list(&self.structure),
            list(&self.voxel),
        )
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let j = Json::parse(text)?;
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let f = |k: &str| j.get(k).and_then(Json::as_f64);
        let list = |k: &str| -> Vec<f64> {
            j.get(k)
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(Json::as_f64).collect())
                .unwrap_or_default()
        };
        if j.get("classes").is_none() {
            return Err(Error::Param("no es una receta de métricas".into()));
        }
        let extra = match j.get("extra") {
            Some(Json::Obj(m)) => m
                .iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self {
            unit: s("unit"),
            area: f("area").unwrap_or(f64::NAN),
            classes: s("classes"),
            returns: s("returns"),
            zmin: f("zmin"),
            zmax: f("zmax"),
            noise_skipped: matches!(j.get("noise_skipped"), Some(Json::Bool(true))),
            heights: Heights::parse(&s("heights")),
            min_height: f("min_height"),
            heightbreak: f("heightbreak").unwrap_or(f64::NAN),
            strata: list("strata"),
            int_strata: list("int_strata"),
            structure: list("structure"),
            voxel: list("voxel"),
            extra,
        })
    }

    /// Compara esta receta (la de las muestras con que se ajustó un modelo) con la de las celdas
    /// donde se aplica. `Err`: no se calcularon igual y el mapa saldría mal; el `Ok` lleva los
    /// avisos (lo que difiere sin invalidar el modelo).
    pub fn check(&self, cells: &MetricRecipe) -> std::result::Result<Vec<String>, String> {
        let mut errors: Vec<String> = Vec::new();
        let mut diff = |what: &str, a: String, b: String| {
            if a != b {
                errors.push(format!("{what}: {a} en las muestras y {b} en las celdas"));
            }
        };
        diff("clases", self.classes.clone(), cells.classes.clone());
        diff("retornos", self.returns.clone(), cells.returns.clone());
        diff("Z mínima", opt_text(self.zmin), opt_text(cells.zmin));
        diff("Z máxima", opt_text(self.zmax), opt_text(cells.zmax));
        diff(
            "ruido y puntos retenidos",
            noise_text(self.noise_skipped),
            noise_text(cells.noise_skipped),
        );
        diff(
            "alturas",
            self.heights.text().into(),
            cells.heights.text().into(),
        );
        diff(
            "altura mínima",
            opt_text(self.min_height),
            opt_text(cells.min_height),
        );
        diff(
            "altura de corte de la cobertura",
            num_text(self.heightbreak),
            num_text(cells.heightbreak),
        );
        // los grupos que las celdas no calcularon no están entre las candidatas, así que solo
        // importa que los que están en las dos se hicieran igual
        if !self.strata.is_empty() && !cells.strata.is_empty() {
            diff(
                "estratos de altura",
                list_text(&self.strata),
                list_text(&cells.strata),
            );
            diff(
                "estratos de intensidad",
                list_text(&self.int_strata),
                list_text(&cells.int_strata),
            );
        }
        if !self.structure.is_empty() && !cells.structure.is_empty() {
            diff(
                "parámetros de estructura",
                list_text(&self.structure),
                list_text(&cells.structure),
            );
        }
        if !self.voxel.is_empty() && !cells.voxel.is_empty() {
            diff(
                "parámetros de vóxel",
                list_text(&self.voxel),
                list_text(&cells.voxel),
            );
        }
        for (k, v) in &self.extra {
            if let Some(o) = cells.extra(k) {
                diff(k, v.clone(), o.to_string());
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        let mut notes = Vec::new();
        let (a, b) = (self.area, cells.area);
        if a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 && (a / b).max(b / a) > 2.0 {
            notes.push(format!(
                "las muestras miden {a:.0} m² y las celdas {b:.0} m²: las métricas que dependen de la superficie (recuentos, desviación) no se corresponden. Usa celdas de un tamaño parecido al de las muestras"
            ));
        }
        Ok(notes)
    }
}

fn noise_text(skipped: bool) -> String {
    if skipped { "excluidos" } else { "incluidos" }.into()
}

fn num_text(v: f64) -> String {
    format!("{v}")
}

fn opt_text(v: Option<f64>) -> String {
    v.map_or("ninguna".into(), num_text)
}

fn list_text(v: &[f64]) -> String {
    v.iter()
        .map(|x| num_text(*x))
        .collect::<Vec<_>>()
        .join(", ")
}

fn voxel_values(v: &crate::voxelmetrics::VoxelParams) -> Vec<f64> {
    vec![v.dz, v.max_height, f64::from(v.min_points), v.ground_h, v.k]
}

/// Los valores de los parámetros de vóxel de una receta, de vuelta a sus parámetros.
pub fn voxel_params(v: &[f64]) -> Option<crate::voxelmetrics::VoxelParams> {
    let [dz, max_height, min_points, ground_h, k] = v else {
        return None;
    };
    Some(crate::voxelmetrics::VoxelParams {
        dz: *dz,
        max_height: *max_height,
        min_points: *min_points as u32,
        ground_h: *ground_h,
        k: *k,
    })
}

pub fn voxel_of(v: &crate::voxelmetrics::VoxelParams) -> Vec<f64> {
    voxel_values(v)
}

fn structure_values(s: &StructureParams) -> Vec<f64> {
    vec![s.layer, s.top, s.gap_height, s.k, s.cbh_floor, s.cbh_share]
}

/// Los valores de los parámetros de estructura de una receta, de vuelta a sus parámetros.
pub fn structure_params(v: &[f64]) -> Option<StructureParams> {
    let [layer, top, gap_height, k, cbh_floor, cbh_share] = v else {
        return None;
    };
    Some(StructureParams {
        layer: *layer,
        top: *top,
        gap_height: *gap_height,
        k: *k,
        cbh_floor: *cbh_floor,
        cbh_share: *cbh_share,
    })
}

pub fn structure_of(s: &StructureParams) -> Vec<f64> {
    structure_values(s)
}

fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// El archivo `.json` que acompaña a una tabla que no puede llevar la receta dentro.
pub fn sidecar(table: &Path) -> PathBuf {
    let stem = table
        .file_stem()
        .map_or(String::new(), |s| s.to_string_lossy().into_owned());
    // las tablas de un grupo (`_intensity`, `_strata`, `_estructura`) comparten la de su tabla
    // principal
    let stem = ["_intensity", "_strata", "_estructura", "_voxel", "_arboles"]
        .iter()
        .find_map(|g| stem.strip_suffix(g))
        .map_or(stem.clone(), str::to_string);
    table.with_file_name(format!("{stem}_receta.json"))
}

fn is_tiff(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

/// Guarda la receta de la salida `output`: dentro del archivo si es un GeoPackage (en la tabla
/// `table`), en el `.json` de al lado si no. Los GeoTIFF la llevan desde que se escriben (véase
/// [`KEY`]), así que aquí no se tocan.
pub fn store(output: &Path, recipe: &MetricRecipe) -> Result<()> {
    if is_tiff(output) {
        return Ok(());
    }
    if crate::paths::is_gpkg(output) {
        let (file, table) = crate::gpkg::target(output);
        return store_gpkg(&file, &table, recipe);
    }
    std::fs::write(sidecar(output), recipe.to_json())?;
    Ok(())
}

/// Escribe la receta en su `.json` de al lado aunque la salida sea de un formato que podría
/// llevarla dentro (los rásteres de un solo dato por archivo, como los de vóxeles).
pub fn store_beside(output: &Path, recipe: &MetricRecipe) -> Result<()> {
    std::fs::write(sidecar(output), recipe.to_json())?;
    Ok(())
}

fn store_gpkg(file: &Path, table: &str, recipe: &MetricRecipe) -> Result<()> {
    let con = rusqlite::Connection::open(file)
        .map_err(|e| Error::Param(format!("{}: {e}", file.display())))?;
    let sql = |e: rusqlite::Error| Error::Param(format!("{}: {e}", file.display()));
    con.execute_batch(
        "CREATE TABLE IF NOT EXISTS gpkg_metadata (id INTEGER CONSTRAINT m_pk PRIMARY KEY ASC NOT NULL, md_scope TEXT NOT NULL DEFAULT 'dataset', md_standard_uri TEXT NOT NULL, mime_type TEXT NOT NULL DEFAULT 'text/xml', metadata TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS gpkg_metadata_reference (reference_scope TEXT NOT NULL, table_name TEXT, column_name TEXT, row_id_value INTEGER, timestamp DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), md_file_id INTEGER NOT NULL, md_parent_id INTEGER, CONSTRAINT crmr_mfi_fk FOREIGN KEY (md_file_id) REFERENCES gpkg_metadata(id));",
    )
    .map_err(sql)?;
    // el estándar pide registrar las dos tablas de metadatos como extensión
    let has_ext: bool = con
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'gpkg_extensions'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(sql)?
        > 0;
    if has_ext {
        for t in ["gpkg_metadata", "gpkg_metadata_reference"] {
            con.execute(
                "INSERT INTO gpkg_extensions (table_name, column_name, extension_name, definition, scope) SELECT ?1, NULL, 'gpkg_metadata', 'http://www.geopackage.org/spec121/#extension_metadata', 'read-write' WHERE NOT EXISTS (SELECT 1 FROM gpkg_extensions WHERE table_name = ?1 AND extension_name = 'gpkg_metadata')",
                [t],
            )
            .map_err(sql)?;
        }
    }
    // la receta anterior de esta tabla, si la había: primero su referencia y luego el metadato
    con.execute(
        "DELETE FROM gpkg_metadata_reference WHERE table_name = ?2 AND md_file_id IN (SELECT id FROM gpkg_metadata WHERE md_standard_uri = ?1)",
        rusqlite::params![KEY, table],
    )
    .map_err(sql)?;
    con.execute(
        "DELETE FROM gpkg_metadata WHERE md_standard_uri = ?1 AND id NOT IN (SELECT md_file_id FROM gpkg_metadata_reference)",
        [KEY],
    )
    .map_err(sql)?;
    con.execute(
        "INSERT INTO gpkg_metadata (md_scope, md_standard_uri, mime_type, metadata) VALUES ('dataset', ?1, 'application/json', ?2)",
        rusqlite::params![KEY, recipe.to_json()],
    )
    .map_err(sql)?;
    let id = con.last_insert_rowid();
    con.execute(
        "INSERT INTO gpkg_metadata_reference (reference_scope, table_name, md_file_id) VALUES ('table', ?1, ?2)",
        rusqlite::params![table, id],
    )
    .map_err(sql)?;
    Ok(())
}

/// La receta de una salida de métricas, si la tiene: la del GeoPackage (de la tabla indicada o de
/// la primera que la lleve), la del GeoTIFF o la del `.json` de al lado. `Ok(None)`: una salida
/// anterior a las recetas.
pub fn load(path: &Path) -> Result<Option<MetricRecipe>> {
    if is_tiff(path) {
        let Ok(f) = std::fs::File::open(path) else {
            return Ok(None);
        };
        let Ok(mut dec) = tiff::decoder::Decoder::new(std::io::BufReader::new(f)) else {
            return Ok(None);
        };
        let Ok(xml) = dec.get_tag_ascii_string(tiff::tags::Tag::Unknown(42112)) else {
            return Ok(None);
        };
        return recipe_in_gdal_xml(&xml);
    }
    if crate::paths::is_gpkg(path) {
        let (file, table) = crate::gpkg::target(path);
        let Ok(con) = rusqlite::Connection::open_with_flags(
            &file,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ) else {
            return Ok(None);
        };
        let q = "SELECT m.metadata FROM gpkg_metadata m JOIN gpkg_metadata_reference r ON r.md_file_id = m.id WHERE m.md_standard_uri = ?1 AND (?2 = '' OR r.table_name = ?2) ORDER BY m.id DESC LIMIT 1";
        let found: Option<String> = con
            .query_row(q, rusqlite::params![KEY, table], |r| r.get(0))
            .ok();
        return found.map(|t| MetricRecipe::from_json(&t)).transpose();
    }
    let side = sidecar(path);
    if side.is_file() {
        return MetricRecipe::from_json(&std::fs::read_to_string(side)?).map(Some);
    }
    Ok(None)
}

/// El texto de la receta dentro del XML `GDALMetadata` de un GeoTIFF.
pub fn recipe_in_gdal_xml(xml: &str) -> Result<Option<MetricRecipe>> {
    let Ok(doc) = roxmltree::Document::parse(xml.trim_end_matches('\0')) else {
        return Ok(None);
    };
    doc.descendants()
        .find(|n| n.has_tag_name("Item") && n.attribute("name") == Some(KEY))
        .and_then(|n| n.text())
        .map(MetricRecipe::from_json)
        .transpose()
}

/// El ítem de metadato del conjunto de datos que lleva la receta, listo para el XML de un GeoTIFF.
pub fn gdal_item(recipe: &MetricRecipe) -> String {
    format!(
        "  <Item name=\"{KEY}\">{}</Item>\n",
        xml_escape(&recipe.to_json())
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MetricRecipe {
        let f = Filter {
            classes: ClassSel::parse("3,4,5").unwrap(),
            returns: ReturnSel::parse("F").unwrap(),
            zmin: Some(2.0),
            skip_noise: true,
            ..Filter::default()
        };
        let mut r = MetricRecipe::new("muestra", 706.0, &f, Heights::Dtm, 2.0);
        r.min_height = Some(2.0);
        r.strata = vec![0.15, 1.37, 5.0];
        r.with("arboles", "a \"b\".csv")
    }

    #[test]
    fn json_round_trips_and_describes_the_filter() {
        let r = sample();
        assert_eq!((r.classes.as_str(), r.returns.as_str()), ("3,4,5", "F"));
        let back = MetricRecipe::from_json(&r.to_json()).unwrap();
        assert_eq!(back, r);
        let f = back.filter().unwrap();
        assert!(f.classes.allows(4) && !f.classes.allows(2));
        assert_eq!(
            MetricRecipe::new("celda", 1.0, &Filter::default(), Heights::Dtm, 2.0).classes,
            "todas"
        );
        assert_eq!(classes_text(&ClassSel::parse("~7,18").unwrap()), "~7,18");
    }

    #[test]
    fn different_filters_are_an_error_and_different_areas_a_warning() {
        let samples = sample();
        let mut cells = samples.clone();
        cells.unit = "celda".into();
        assert_eq!(samples.check(&cells), Ok(vec![]));
        cells.classes = "todas".into();
        cells.min_height = None;
        let e = samples.check(&cells).unwrap_err();
        assert!(
            e.contains("clases: 3,4,5 en las muestras y todas en las celdas"),
            "{e}"
        );
        assert!(e.contains("altura mínima"), "{e}");
        let mut big = samples.clone();
        big.area = 10_000.0;
        let notes = samples.check(&big).unwrap();
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn it_is_stored_in_a_sidecar_next_to_a_csv_and_shared_by_the_group_tables() {
        let d = std::env::temp_dir().join(format!("hipso_receta_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (main, strata) = (d.join("h.csv"), d.join("h_strata.csv"));
        store(&main, &sample()).unwrap();
        assert_eq!(load(&main).unwrap(), Some(sample()));
        assert_eq!(load(&strata).unwrap(), Some(sample()));
        assert_eq!(load(&d.join("otra.csv")).unwrap(), None);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn it_travels_inside_a_geotiff_and_a_geopackage() {
        let d = std::env::temp_dir().join(format!("hipso_receta_dentro_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let csv = d.join("m.csv");
        std::fs::write(
            &csv,
            "row,col,center X,center Y,Elev mean,Date\n0,0,5,5,3.5,2020\n",
        )
        .unwrap();
        let tif = d.join("m.tif");
        crate::cellraster::metrics_to_raster(&csv, &csv, &tif, 10.0, Some(25830), Some(&sample()))
            .unwrap();
        assert_eq!(load(&tif).unwrap(), Some(sample()));
        // las bandas siguen con su nombre
        assert_eq!(
            crate::pyramid::Pyramid::open(&tif).unwrap().band_names,
            ["Elev mean"]
        );
        let gpkg = d.join("m.gpkg");
        rusqlite::Connection::open(&gpkg)
            .unwrap()
            .execute_batch("CREATE TABLE t (a INTEGER)")
            .unwrap();
        let mut other = sample();
        other.classes = "todas".into();
        store(&gpkg, &sample()).unwrap();
        store(&gpkg, &other).unwrap();
        assert_eq!(load(&gpkg).unwrap(), Some(other));
        std::fs::remove_dir_all(&d).ok();
    }
}

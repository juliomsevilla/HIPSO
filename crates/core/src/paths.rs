//! Adónde van los resultados. La ruta de un producto se calcula a partir de la entrada de la que se
//! hace y de los ajustes que lo configuran, de modo que una ejecución nunca hereda la ruta de una
//! ejecución anterior o de otra herramienta, y dos ajustes de la misma herramienta nunca se
//! sobrescriben.
//!
//! Salvo que el usuario elija una carpeta, los productos se escriben junto a la entrada de la que
//! proceden, con otro nombre.

use std::path::{Path, PathBuf};

static OUTPUT_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Envía todo producto a `dir` (la elección del usuario) en lugar de a la carpeta calculada a
/// partir de su entrada; `None` vuelve a la de por defecto.
pub fn set_output_dir(dir: Option<PathBuf>) {
    if let Ok(mut d) = OUTPUT_DIR.write() {
        *d = dir;
    }
}

/// La carpeta que eligió el usuario para los resultados, si la hay.
pub fn output_dir() -> Option<PathBuf> {
    OUTPUT_DIR.read().ok().and_then(|d| d.clone())
}

/// La carpeta adonde van los productos de `input`.
pub fn results_dir(input: &Path) -> PathBuf {
    output_dir().unwrap_or_else(|| default_results_dir(input))
}

/// La carpeta adonde van los productos de `input` cuando el usuario no ha elegido: la carpeta de la
/// propia entrada, de modo que no se crea ninguna carpeta a espaldas del usuario.
pub fn default_results_dir(input: &Path) -> PathBuf {
    match input.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// El nombre de una entrada sin su extensión, seguro como nombre de archivo.
pub fn stem(input: &Path) -> String {
    // la tabla de un GeoPackage forma parte del nombre de lo que sale de ella
    if let Some((file, table)) = gpkg_table(input) {
        return format!("{}_{table}", stem(&file));
    }
    input
        .file_stem()
        .map_or("datos".into(), |s| s.to_string_lossy().into_owned())
}

/// `<results>/<stem>_<tag>.<ext>`.
pub fn product(input: &Path, tag: &str, ext: &str) -> PathBuf {
    results_dir(input).join(format!(
        "{}_{}.{}",
        stem(input),
        tag,
        ext.trim_start_matches('.')
    ))
}

/// Crea la carpeta en la que se escribe un producto.
pub fn ensure_parent(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => std::fs::create_dir_all(d),
        _ => Ok(()),
    }
}

/// La variable de entorno con la que un proceso `hipso` anuncia lo que va a crear.
pub const ANNOUNCE_ENV: &str = "HIPSO_ANUNCIA_SALIDAS";
/// Cómo empieza la línea que lo anuncia.
pub const ANNOUNCE: &str = "» creará: ";

/// Dice qué archivo nuevo se va a escribir, si quien lanzó el proceso lo pidió: así, si lo detiene,
/// sabe qué productos a medias debe borrar.
pub fn announce(path: &Path) {
    if std::env::var_os(ANNOUNCE_ENV).is_some() && !path.exists() {
        println!("{ANNOUNCE}{}", path.display());
    }
}

/// Borra un producto a medias, con los archivos que acompañan a un shapefile.
pub fn remove_partial(path: &Path) {
    let _ = std::fs::remove_file(path);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) {
        for ext in ["shx", "dbf", "prj", "cpg"] {
            let _ = std::fs::remove_file(path.with_extension(ext));
        }
    }
}

/// Si dos rutas nombran el mismo archivo, aunque se escriban de otra forma (`a.las` y `./a.las`,
/// relativa y absoluta, enlaces, o mayúsculas donde el disco no las distingue).
pub fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return x.dev() == y.dev() && x.ino() == y.ino();
        }
    }
    // un archivo que aún no existe se identifica por su carpeta ya resuelta y su nombre
    let full = |p: &Path| -> Option<PathBuf> {
        std::fs::canonicalize(p).ok().or_else(|| {
            let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            Some(std::fs::canonicalize(dir).ok()?.join(p.file_name()?))
        })
    };
    match (full(a), full(b)) {
        (Some(x), Some(y)) if cfg!(windows) => {
            x.to_string_lossy().to_lowercase() == y.to_string_lossy().to_lowercase()
        }
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Se niega a escribir `output` si es alguna de las entradas: el original nunca se modifica.
pub fn guard_output<P: AsRef<Path>>(inputs: &[P], output: &Path) -> crate::Result<()> {
    if inputs.iter().any(|i| same_file(&file_of(i.as_ref()), &file_of(output)) && !other_table(i.as_ref(), output)) {
        return Err(crate::Error::Param(format!(
            "la salida «{}» es uno de los archivos de entrada: el original no se sobrescribe",
            output.display()
        )));
    }
    Ok(())
}

/// Si el archivo está oculto: empieza por punto. Entran aquí los `._<nombre>` que macOS crea en los
/// discos sin atributos extendidos (exFAT, FAT, unidades de red), que no son datos.
pub fn is_hidden(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Pasa a la carpeta `to` los archivos que se han escrito en la carpeta temporal `from`,
/// sustituyendo a los que hubiera.
///
/// Los `._<nombre>` de macOS no se mueven por su cuenta: el sistema los lleva con su archivo al
/// renombrarlo, y buscarlos después daba «no existe el archivo» con la capa a medio guardar.
pub fn move_contents(from: &Path, to: &Path) -> std::io::Result<()> {
    // la lista se toma entera antes de renombrar: renombrar mientras se recorre la carpeta puede
    // saltarse entradas
    let mut files = Vec::new();
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if !e.file_name().to_string_lossy().starts_with("._") {
            files.push(e);
        }
    }
    for e in files {
        std::fs::rename(e.path(), to.join(e.file_name()))?;
    }
    Ok(())
}

/// En un mismo GeoPackage, si `output` escribe una tabla distinta de la que se lee de `input`: esa
/// escritura no toca los datos de entrada. Una entrada que no nombra tabla lee la primera.
fn other_table(input: &Path, output: &Path) -> bool {
    if !is_gpkg(input) || !is_gpkg(output) {
        return false;
    }
    let read = match gpkg_table(input) {
        Some((_, t)) => t,
        None => match crate::gpkg::layers(input).ok().and_then(|l| l.into_iter().next()) {
            Some(l) => l.table,
            None => return false,
        },
    };
    // sin `:tabla`, solo vale si se pidió añadir a un archivo que ya existe (lo decide quien llama)
    gpkg_table(output).is_some() && !crate::gpkg::target(output).1.eq_ignore_ascii_case(&read)
}

/// El nombre temporal hermano de `path` con el que se escribe antes de renombrar.
pub fn temp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.{}.tmp", std::process::id()))
}

/// Escribe `bytes` en `path` de una sola vez: en un temporal hermano que después se renombra, de
/// modo que un fallo a mitad de escritura conserva la versión anterior.
pub fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    replace_atomic(path, |tmp| {
        let mut f = std::fs::File::create(tmp)?;
        // el temporal hereda los permisos del archivo que va a sustituir
        if let Ok(m) = std::fs::metadata(path) {
            f.set_permissions(m.permissions())?;
        }
        f.write_all(bytes.as_ref())?;
        f.sync_all()
    })
}

/// Como [`write_atomic`] para lo que se escribe poco a poco: `write` recibe el temporal, que
/// sustituye a `path` solo si todo ha ido bien.
pub fn replace_atomic<E: From<std::io::Error>>(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), E> {
    // un enlace simbólico sigue siéndolo: se sustituye el archivo al que apunta
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = temp_sibling(&path);
    let done = write(&tmp).and_then(|()| std::fs::rename(&tmp, &path).map_err(E::from));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Los formatos en que se escribe un resultado de tabla: una capa vectorial (shapefile), una tabla
/// de texto o ambos. Las tablas de texto siguen disponibles porque las ejecuciones muy grandes
/// hacen lenta de escribir y de abrir una tabla con un polígono por celda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formats {
    pub vector: bool,
    pub csv: bool,
}

impl Default for Formats {
    fn default() -> Self {
        Self {
            vector: true,
            csv: false,
        }
    }
}

impl Formats {
    /// A partir de una ruta: `.csv` significa solo tabla de texto, cualquier otra cosa una capa
    /// vectorial.
    pub fn from_path(p: &Path) -> Self {
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            Self {
                vector: false,
                csv: true,
            }
        } else {
            Self::default()
        }
    }

    /// Siempre se escribe al menos un formato.
    pub fn fixed(self) -> Self {
        if self.vector || self.csv {
            self
        } else {
            Self::default()
        }
    }
}

/// Si las capas que no piden formato se escriben como shapefile (`--shp`).
static SHAPEFILE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Pide que los resultados vectoriales sin formato explícito sean shapefile en vez de GeoPackage.
pub fn set_shapefile_default(on: bool) {
    SHAPEFILE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// La extensión de los resultados vectoriales que no piden otra: `gpkg`, o `shp` si se ha pedido.
pub fn vector_ext() -> &'static str {
    if SHAPEFILE.load(std::sync::atomic::Ordering::Relaxed) { "shp" } else { "gpkg" }
}

/// La salida de una tabla de resultados: la que se da si ya es un GeoPackage o un shapefile; si no,
/// la misma con la extensión por defecto.
pub fn vector_path(path: &Path) -> PathBuf {
    if gpkg_table(path).is_some() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg") || e.eq_ignore_ascii_case("shp")) {
        path.to_path_buf()
    } else {
        swap_ext(path, vector_ext())
    }
}

/// Separa `archivo.gpkg:tabla` en el archivo y la tabla; `None` para cualquier otra ruta.
pub fn gpkg_table(path: &Path) -> Option<(PathBuf, String)> {
    let text = path.to_str()?;
    let (file, table) = text.rsplit_once(':')?;
    let ok = file.to_ascii_lowercase().ends_with(".gpkg") && !table.is_empty() && !table.contains(['/', '\\']);
    // un archivo que se llame así de verdad manda
    (ok && !path.exists()).then(|| (PathBuf::from(file), table.to_string()))
}

/// El archivo que nombra una ruta, sin la tabla que pueda llevar detrás.
pub fn file_of(path: &Path) -> PathBuf {
    gpkg_table(path).map_or_else(|| path.to_path_buf(), |s| s.0)
}

/// Si la ruta nombra un GeoPackage (o una tabla de uno).
pub fn is_gpkg(path: &Path) -> bool {
    gpkg_table(path).is_some() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg"))
}

/// `path` con su extensión `.shp`, `.csv`, `.tif`, `.tiff` o `.gpkg` (si la tiene) sustituida por
/// `ext`; cualquier otro punto del nombre (`chm_0.5m`) se conserva.
pub fn swap_ext(path: &Path, ext: &str) -> PathBuf {
    let path = &file_of(path);
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let lower = name.to_ascii_lowercase();
    let stem = [".shp", ".csv", ".tif", ".gpkg", ".tiff"]
        .iter()
        .find(|e| lower.ends_with(**e))
        .map_or(&name[..], |e| &name[..name.len() - e.len()]);
    path.with_file_name(format!("{stem}.{ext}"))
}

/// Un número en un nombre de archivo: `1` para 1,0, `0.5` para 0,5.
/// Como [`num`], pero con cuatro cifras significativas: una celda de 0,00009 grados no sale «0».
pub fn num_sig(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return num(v);
    }
    let decimals = (3 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

pub fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// La primera ruta como `path` que está libre: `a.tif`, luego `a_2.tif`, `a_3.tif`…
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        announce(path);
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    for n in 2..10_000 {
        let name = match &ext {
            Some(e) => format!("{stem}_{n}.{e}"),
            None => format!("{stem}_{n}"),
        };
        let p = path.with_file_name(name);
        if !p.exists() {
            announce(&p);
            return p;
        }
    }
    path.to_path_buf()
}

/// Como [`unique`], para un producto escrito con acompañantes a su lado (`<nombre>_<sufijo>.<ext>`,
/// como el informe y la tabla de un modelo): el primer nombre para el que no existen ni el producto
/// ni ningún acompañante, de modo que una ejecución nueva nunca sobrescribe los archivos de una
/// anterior.
pub fn unique_with(path: &Path, companions: &[(&str, &str)]) -> PathBuf {
    let free = |p: &Path| {
        let stem = p
            .file_stem()
            .map_or(String::new(), |s| s.to_string_lossy().into_owned());
        !p.exists()
            && companions
                .iter()
                .all(|(suffix, ext)| !p.with_file_name(format!("{stem}_{suffix}.{ext}")).exists())
    };
    if free(path) {
        announce(path);
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    for n in 2..10_000 {
        let name = match &ext {
            Some(e) => format!("{stem}_{n}.{e}"),
            None => format!("{stem}_{n}"),
        };
        let p = path.with_file_name(name);
        if free(&p) {
            announce(&p);
            return p;
        }
    }
    path.to_path_buf()
}

/// Palabras que marcan un ráster derivado de un MDT, CHM o MDS (productos del terreno, copas de
/// árboles): el nombre del origen empieza el nombre de su producto, pero el producto no es el
/// origen. Un ráster de copas guarda identificadores de árbol, así que tomarlo por un CHM hizo
/// alturas de cientos de miles de metros.
const DERIVED: &[&str] = &[
    "arboles",
    "copas",
    "individuos",
    "apices",
    "pendiente",
    "orientacion",
    "sombreado",
    "curv",
    "curvatura",
    "rugosidad",
    "tri",
    "tpi",
    "depresiones",
    "acumulacion",
    "twi",
    "drenaje",
    "subcuencas",
    "visibilidad",
    "volumen",
];

fn is_derived(name: &str) -> bool {
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .split('_')
        .any(|w| DERIVED.contains(&w))
}

/// Dónde más buscar los productos de una nube (MDT, CHM, MDS) además de la carpeta de resultados y
/// la de la propia nube: las carpetas que ha dado el usuario y los rásteres que tiene cargados.
#[derive(Default)]
struct Search {
    dirs: Vec<PathBuf>,
    loaded: Vec<PathBuf>,
}

static SEARCH: std::sync::RwLock<Search> = std::sync::RwLock::new(Search { dirs: Vec::new(), loaded: Vec::new() });

/// Fija las carpetas extra donde buscar los productos de las nubes.
pub fn set_search_dirs(dirs: Vec<PathBuf>) {
    if let Ok(mut s) = SEARCH.write() {
        s.dirs = dirs;
    }
}

/// Las carpetas extra donde se buscan los productos de las nubes.
pub fn search_dirs() -> Vec<PathBuf> {
    SEARCH.read().map(|s| s.dirs.clone()).unwrap_or_default()
}

/// Fija los rásteres cargados que también cuentan como candidatos a producto de una nube, estén
/// donde estén. Devuelve si cambió la lista, para quien la renueva a cada fotograma.
pub fn set_loaded_rasters(files: Vec<PathBuf>) -> bool {
    match SEARCH.write() {
        Ok(mut s) if s.loaded != files => {
            s.loaded = files;
            true
        }
        _ => false,
    }
}

/// El ráster `<nombre>_<etiqueta>…` más reciente hecho a partir de `input`, si lo hay: nunca uno de
/// otra entrada. Se busca en la carpeta de resultados, en la de la entrada, en las carpetas extra y
/// entre los rásteres cargados.
fn find_raster(input: &Path, tag: &str) -> Option<PathBuf> {
    let prefix = format!("{}_{tag}", stem(input)).to_lowercase();
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut dirs = vec![results_dir(input)];
    let default = default_results_dir(input);
    if !dirs.contains(&default) {
        dirs.push(default);
    }
    let (extra, loaded) = SEARCH.read().map(|s| (s.dirs.clone(), s.loaded.clone())).unwrap_or_default();
    for d in extra {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    let mut consider = |path: PathBuf| {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let ok = name.starts_with(&prefix)
            && !is_derived(name.strip_prefix(&prefix).unwrap_or(&name))
            && (name.ends_with(".tif") || name.ends_with(".tiff") || name.ends_with(".asc"));
        if !ok {
            return;
        }
        let Some(t) = std::fs::metadata(&path).and_then(|m| m.modified()).ok() else { return };
        if best.as_ref().is_none_or(|b| t > b.0) {
            best = Some((t, path));
        }
    };
    for e in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
        consider(e.path());
    }
    for f in loaded {
        consider(f);
    }
    best.map(|b| b.1)
}

/// El MDT más reciente hecho a partir de `input`, si lo hay: el que debe usar por defecto una
/// ejecución de CHM o de métricas, nunca un MDT de otra entrada.
pub fn find_dtm(input: &Path) -> Option<PathBuf> {
    find_raster(input, "mdt")
}

/// El CHM más reciente hecho a partir de `input`, si lo hay.
pub fn find_chm(input: &Path) -> Option<PathBuf> {
    find_raster(input, "chm")
}

/// El MDS más reciente hecho a partir de `input`, si lo hay.
pub fn find_dsm(input: &Path) -> Option<PathBuf> {
    find_raster(input, "mds")
}

/// Las etiquetas con las que empieza lo que las órdenes añaden al nombre de su entrada.
const PRODUCT_TAGS: &[&str] = &["mdt", "mds", "chm", "metricas"];

/// El nombre de un archivo sin las etiquetas que añaden las órdenes: `hoja_chm_1m` es de `hoja`.
fn sheet_name(p: &Path) -> String {
    let full = stem(p).to_lowercase();
    let cut = PRODUCT_TAGS
        .iter()
        .filter_map(|t| {
            let mark = format!("_{t}");
            full.match_indices(&mark)
                .find(|(k, _)| matches!(full.as_bytes().get(k + mark.len()), None | Some(b'_')))
                .map(|(k, _)| k)
        })
        .filter(|&k| k > 0)
        .min();
    cut.map_or(full.clone(), |k| full[..k].to_string())
}

/// Los principios de `name` que terminan donde empieza una parte separada por `_`, del más largo al
/// más corto.
fn heads(name: &str) -> impl Iterator<Item = &str> {
    name.rmatch_indices('_').map(|(k, _)| &name[..k]).filter(|h| !h.is_empty())
}

/// Los candidatos entre los que cada entrada busca el suyo (un MDT por hoja), ordenados por nombre
/// una sola vez: con cientos de miles de teselas no se puede comparar cada una con todas.
pub struct NameIndex<'a> {
    /// Por su nombre de hoja.
    exact: std::collections::HashMap<String, Vec<&'a PathBuf>>,
    /// Por los principios de su nombre, con su longitud.
    longer: std::collections::HashMap<String, Vec<&'a PathBuf>>,
}

impl<'a> NameIndex<'a> {
    pub fn new(candidates: &'a [PathBuf]) -> Self {
        let mut exact: std::collections::HashMap<String, Vec<&PathBuf>> = Default::default();
        let mut longer: std::collections::HashMap<String, Vec<&PathBuf>> = Default::default();
        for c in candidates {
            let name = sheet_name(c);
            for h in heads(&name) {
                let list = longer.entry(h.to_string()).or_default();
                // dos bastan para saber que no se puede elegir
                if list.len() < 2 {
                    list.push(c);
                }
            }
            let list = exact.entry(name).or_default();
            if list.len() < 2 {
                list.push(c);
            }
        }
        Self { exact, longer }
    }

    /// El candidato hecho a partir de `input`: el de su mismo nombre de hoja; si no, el de la hoja
    /// de la que deriva (`hoja_clas` con el MDT de `hoja`) o el de una derivada de ella. `None` si
    /// ninguno corresponde o si dos corresponden por igual, porque elegir a ciegas daría alturas
    /// sobre el terreno de otra hoja.
    pub fn pair(&self, input: &Path) -> Option<&'a PathBuf> {
        let name = sheet_name(input);
        let found = self
            .exact
            .get(&name)
            .or_else(|| heads(&name).find_map(|h| self.exact.get(h)))
            .or_else(|| self.longer.get(&name))?;
        match found.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }
}

/// [`NameIndex::pair`] para una sola búsqueda.
pub fn pair_by_name<'a>(candidates: &'a [PathBuf], input: &Path) -> Option<&'a PathBuf> {
    NameIndex::new(candidates).pair(input)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_product_is_found_in_a_search_folder_or_among_the_loaded_rasters() {
        let root = std::env::temp_dir().join(format!("hipso_busca_producto_{}", std::process::id()));
        let (clouds, products) = (root.join("nubes"), root.join("productos"));
        std::fs::create_dir_all(&clouds).unwrap();
        std::fs::create_dir_all(&products).unwrap();
        let cloud = clouds.join("hojabusca7.laz");
        let dtm = products.join("hojabusca7_mdt_1m.tif");
        std::fs::write(&dtm, b"x").unwrap();
        // el de otra nube no vale aunque esté en la carpeta
        std::fs::write(products.join("otrabusca8_mdt_1m.tif"), b"x").unwrap();
        assert_eq!(find_dtm(&cloud), None);

        set_search_dirs(vec![products.clone()]);
        assert_eq!(find_dtm(&cloud), Some(dtm.clone()));
        assert_eq!(find_dtm(&clouds.join("nadabusca9.laz")), None);
        set_search_dirs(Vec::new());
        assert_eq!(find_dtm(&cloud), None);

        assert!(set_loaded_rasters(vec![dtm.clone()]));
        assert!(!set_loaded_rasters(vec![dtm.clone()]));
        assert_eq!(find_dtm(&cloud), Some(dtm));
        set_loaded_rasters(Vec::new());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn small_numbers_keep_their_significant_digits() {
        assert_eq!(num_sig(0.0000900), "0.00009");
        assert_eq!(num_sig(0.003), "0.003");
        assert_eq!(num_sig(10.0), "10");
        assert_eq!(num_sig(12.3456), "12.35");
        assert_eq!(num_sig(0.0), "0");
    }

    #[test]
    fn each_sheet_takes_the_model_made_from_it() {
        let dtms: Vec<PathBuf> = ["r/h_1_mdt_1m_tin.tif", "r/h_10_mdt_1m_tin.tif", "r/h_2_mdt_1m_tin.tif"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let of = |n: &str| pair_by_name(&dtms, Path::new(n)).map(PathBuf::as_path);
        assert_eq!(of("d/h_1.laz"), Some(Path::new("r/h_1_mdt_1m_tin.tif")));
        assert_eq!(of("d/H_10.laz"), Some(Path::new("r/h_10_mdt_1m_tin.tif")));
        assert_eq!(of("d/h_2_clas.laz"), Some(Path::new("r/h_2_mdt_1m_tin.tif")));
        assert_eq!(of("d/h_3.laz"), None);
        // dos productos de la misma hoja se corresponden entre sí
        assert_eq!(of("d/h_2_chm_1m_pitfree.tif"), Some(Path::new("r/h_2_mdt_1m_tin.tif")));
        // dos modelos de la misma hoja: no se elige
        let two = [PathBuf::from("a/x_mdt_1m.tif"), PathBuf::from("b/x_mdt_2m.tif")];
        assert_eq!(pair_by_name(&two, Path::new("x.laz")), None);
    }

    #[test]
    fn swapping_an_extension_replaces_the_known_ones_only() {
        // se comparan como rutas, no como texto: Windows escribe «\» donde aquí hay «/»
        let sw = |p: &str, e: &str| swap_ext(Path::new(p), e);
        assert_eq!(sw("a/chm_0.5m.shp", "csv"), Path::new("a/chm_0.5m.csv"));
        assert_eq!(sw("a/x_vdensidad.tif", "csv"), Path::new("a/x_vdensidad.csv"));
        assert_eq!(sw("a/x_vdensidad.TIF", "tif"), Path::new("a/x_vdensidad.tif"));
        assert_eq!(sw("a/x.gpkg", "shp"), Path::new("a/x.shp"));
        // un punto que no es una extensión se queda
        assert_eq!(sw("a/chm_0.5m", "tif"), Path::new("a/chm_0.5m.tif"));
    }

    use super::*;

    #[test]
    fn a_product_made_from_a_chm_is_not_a_chm() {
        assert!(is_derived("_0.5m_arboles_dalponte_copas.tif"));
        assert!(is_derived("_1m_pendiente_2.tif"));
        assert!(!is_derived("_0.5m.tif"));
        assert!(!is_derived("_1m_tin_2.tif"));
    }

    #[test]
    fn products_are_named_from_the_input_and_tag() {
        let p = product(Path::new("C:/x/datos_1.las"), "mdt_1m", "tif");
        assert_eq!(p, Path::new("C:/x/datos_1_mdt_1m.tif"));
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(num(0.125), "0.125");
    }

    #[test]
    fn the_same_file_is_recognised_however_it_is_written() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("rl_same_{}", std::process::id()));
        std::fs::create_dir_all(root.join("d"))?;
        let a = root.join("d/a.las");
        std::fs::write(&a, b"x")?;
        assert!(same_file(&a, &root.join("d/./a.las")));
        assert!(same_file(&a, &root.join("d/../d/a.las")));
        assert!(!same_file(&a, &root.join("d/b.las")));
        assert!(same_file(&root.join("d/nuevo.las"), &root.join("d/./nuevo.las")));
        assert!(guard_output(std::slice::from_ref(&a), &root.join("d/./a.las")).is_err());
        write_atomic(&a, b"yz")?;
        assert_eq!(std::fs::read(&a)?, b"yz");
        assert_eq!(std::fs::read_dir(root.join("d"))?.count(), 1);
        std::fs::remove_dir_all(&root)
    }

    #[test]
    fn products_go_next_to_the_input() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("rl_paths_{}", std::process::id()));
        std::fs::create_dir_all(root.join("data/LiDAR"))?;
        std::fs::create_dir_all(root.join("results"))?;
        let input = root.join("data/LiDAR/a.las");
        assert_eq!(results_dir(&input), root.join("data/LiDAR"));
        let first = root.join("data/LiDAR/a_mdt.tif");
        std::fs::write(&first, b"x")?;
        assert_eq!(unique(&first), root.join("data/LiDAR/a_mdt_2.tif"));
        assert_eq!(find_dtm(&input), Some(first));
        assert_eq!(find_dtm(&root.join("data/LiDAR/other.las")), None);
        std::fs::remove_dir_all(&root)
    }
}

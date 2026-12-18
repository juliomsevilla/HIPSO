//! Lo que necesita un visor de nubes de puntos, sin ventana: un almacén compacto en memoria de
//! puntos (diezmados), coloreado y filtros, y visualizadores en la CPU para las vistas de planta,
//! 3D y perfil. La interfaz pinta las imágenes que estos hacen; `hipso render` las escribe como
//! PNG.

use std::sync::Arc;
use std::path::{Path, PathBuf};

use crate::classes::ClassSet;
use crate::grid::Grid;
use crate::las::Reader;
use crate::{Error, Result};

/// Qué archivos de una nube se dibujan: un bit por número de archivo, tantos como caben en
/// [`PointStore::file`] (256; del 255 en adelante todos comparten número y se ven o se ocultan a la
/// vez). Un número fuera de ese rango se dibuja siempre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileSet([u64; 4]);

impl FileSet {
    pub const ALL: FileSet = FileSet([u64::MAX; 4]);
    pub const NONE: FileSet = FileSet([0; 4]);
    const CAPACITY: usize = 256;

    /// Solo el archivo `k`.
    pub fn only(k: usize) -> Self {
        let mut s = Self::NONE;
        s.set(k, true);
        s
    }

    /// Los 64 primeros archivos según los bits de `bits` (el bit 0 es el archivo 0).
    pub fn from_bits(bits: u64) -> Self {
        FileSet([bits, 0, 0, 0])
    }

    pub fn contains(&self, k: usize) -> bool {
        k >= Self::CAPACITY || self.0[k / 64] >> (k % 64) & 1 == 1
    }

    pub fn set(&mut self, k: usize, on: bool) {
        if k < Self::CAPACITY {
            let bit = 1u64 << (k % 64);
            if on {
                self.0[k / 64] |= bit;
            } else {
                self.0[k / 64] &= !bit;
            }
        }
    }

    pub fn toggle(&mut self, k: usize) {
        let on = self.contains(k);
        self.set(k, !on);
    }

    /// Entra un archivo nuevo al principio de la lista, a la vista; los demás pasan un puesto más.
    pub fn insert_front(&mut self) {
        let w = self.0;
        self.0 = [w[0] << 1 | 1, w[1] << 1 | w[0] >> 63, w[2] << 1 | w[1] >> 63, w[3] << 1 | w[2] >> 63];
    }

    /// Sale el archivo `k`; los siguientes pasan un puesto antes.
    pub fn remove(&mut self, k: usize) {
        if k >= Self::CAPACITY {
            return;
        }
        let (word, bit) = (k / 64, k % 64);
        let low = self.0[word] & ((1u64 << bit) - 1);
        let high = if bit == 63 { 0 } else { self.0[word] >> (bit + 1) << bit };
        self.0[word] = low | high;
        for w in word..3 {
            self.0[w] |= self.0[w + 1] << 63;
            self.0[w + 1] >>= 1;
        }
    }
}


/// Puntos guardados en memoria, 21 bytes cada uno, con coordenadas relativas a `origin` en f32.
#[derive(Clone, Debug, Default)]
pub struct PointStore {
    pub origin: [f64; 3],
    /// x mínima, y mínima, z mínima, x máxima, y máxima, z máxima de los puntos guardados.
    pub bounds: [f64; 6],
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub z: Vec<f32>,
    pub class: Vec<u8>,
    pub intensity: Vec<u16>,
    /// Número de retorno en el cuarteto bajo y número de retornos en el alto.
    pub ret: Vec<u8>,
    pub src: Vec<u16>,
    /// Ángulo de barrido en décimas de grado (0 cuando el archivo no lo tiene).
    pub scan: Vec<i16>,
    pub file: Vec<u8>,
    /// Vacío cuando ningún archivo trae color.
    pub rgb: Vec<[u8; 3]>,
    /// El número de copa (`treeID`) de cada punto; vacío cuando ningún archivo trae uno.
    pub tree: Vec<u32>,
    /// Nivel del octree del que viene cada punto (vacío cuando el almacén no se leyó por niveles).
    /// Con él la vista 3D da a cada punto el tamaño de su nivel: los puntos de niveles gruesos
    /// (lejanos) más grandes y los de niveles finos (cercanos) más pequeños.
    pub lvl: Vec<u8>,
    /// Espaciado entre puntos del nivel 0 (se divide entre dos en cada nivel); solo vale con `lvl`.
    pub lvl_spacing0: f64,
    pub files: Vec<String>,
    /// Puntos seleccionados (vacío: ninguno seleccionado) y puntos eliminados por ediciones (vacío:
    /// ninguno).
    pub selected: Vec<bool>,
    pub deleted: Vec<bool>,
    /// Puntos que quedan fuera del foco de la edición (vacío: no hay foco); no se dibujan.
    pub outside: Vec<bool>,
    /// Altura de cada punto sobre el suelo clasificado de este mismo almacén (vacío: sin calcular).
    /// Es una aproximación para colorear, no se guarda en ningún archivo; véase `compute_hag`.
    pub hag: Vec<f32>,
    /// Con qué revisión de las clases se calculó `hag` (lo fija quien llama a `compute_hag`).
    pub hag_rev: u64,
    /// Superficie que cubren los archivos (la suma de sus extensiones), en unidades del mapa al
    /// cuadrado; 0 cuando se desconoce. Fija el tamaño del punto: las nubes muy separadas no deben
    /// contar el terreno vacío que hay entre ellas.
    pub area: f64,
    /// La extensión de cada archivo (x mínima, y mínima, z mínima, x máxima, y máxima, z máxima),
    /// en el orden de `files`; vacía cuando un archivo no tiene cabecera (ASCII).
    pub file_bounds: Vec<[f64; 6]>,
    /// Puntos de los archivos, y uno conservado de cada `stride`.
    pub total: u64,
    pub stride: u64,
    /// Dónde tiene puntos cada archivo; se calcula la primera vez que hace falta (véase
    /// [`PointStore::shadows`]).
    pub footprints: std::sync::OnceLock<Vec<Option<Arc<Footprint>>>>,
    /// El sistema de coordenadas de la primera nube como texto `.prj` (para archivos hechos a
    /// partir de ella).
    pub prj: Option<String>,
}

/// Las celdas en planta que un archivo cubre con una densidad apreciable.
#[derive(Debug, PartialEq)]
pub struct Footprint {
    x0: f64,
    y0: f64,
    cell: f64,
    cols: usize,
    rows: usize,
    /// Hasta dónde llega el archivo: la última celda puede sobresalir.
    x1: f64,
    y1: f64,
    bits: Vec<u64>,
}

impl Footprint {
    /// Si el archivo cubre la celda de `(x, y)`, en coordenadas del mapa.
    pub fn covers(&self, x: f64, y: f64) -> bool {
        if !(x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1) {
            return false;
        }
        let (c, r) = ((x - self.x0) / self.cell, (y - self.y0) / self.cell);
        let (c, r) = ((c as usize).min(self.cols - 1), (r as usize).min(self.rows - 1));
        let k = r * self.cols + c;
        self.bits[k / 64] & (1 << (k % 64)) != 0
    }
}

/// El lado mínimo de una celda de huella, en unidades del mapa.
const FOOTPRINT_CELL: f64 = 2.0;
/// Los puntos que debería tener de media una celda: con menos, la muestra en memoria dejaría vacías
/// celdas en las que el archivo sí tiene puntos.
const FOOTPRINT_POINTS: f64 = 8.0;
/// Una celda cuenta como cubierta cuando tiene al menos esta parte de los puntos de la celda
/// mediana: en el borde de un vuelo quedan puntos sueltos que no deben tapar a la nube de debajo.
const FOOTPRINT_SHARE: f64 = 0.25;
/// Las celdas que puede tener como mucho una huella (medio megabyte).
const FOOTPRINT_CELLS: f64 = 4.0e6;

/// La huella de cada archivo del almacén, a partir de los puntos que guarda.
fn footprints(s: &PointStore) -> Vec<Option<Arc<Footprint>>> {
    let mut n = vec![0u64; s.files.len()];
    for &f in &s.file {
        if let Some(c) = n.get_mut(usize::from(f)) {
            *c += 1;
        }
    }
    let mut grids: Vec<Option<Footprint>> = (0..s.files.len())
        .map(|k| {
            let b = s
                .file_bounds
                .get(k)
                .filter(|b| b[3] >= b[0] && b[4] >= b[1])?;
            let (w, h) = ((b[3] - b[0]).max(1e-3), (b[4] - b[1]).max(1e-3));
            let cell = FOOTPRINT_CELL
                .max((w * h * FOOTPRINT_POINTS / n[k].max(1) as f64).sqrt())
                .max((w * h / FOOTPRINT_CELLS).sqrt());
            let (cols, rows) = ((w / cell) as usize + 1, (h / cell) as usize + 1);
            Some(Footprint {
                x0: b[0],
                y0: b[1],
                cell,
                cols,
                rows,
                x1: b[3],
                y1: b[4],
                bits: vec![0; (cols * rows).div_ceil(64)],
            })
        })
        .collect();
    let mut counts: Vec<Vec<u32>> = grids
        .iter()
        .map(|g| g.as_ref().map_or_else(Vec::new, |g| vec![0; g.cols * g.rows]))
        .collect();
    for i in 0..s.len() {
        let f = usize::from(s.file[i]);
        let Some(g) = grids.get(f).and_then(Option::as_ref) else {
            continue;
        };
        let x = s.origin[0] + f64::from(s.x[i]) - g.x0;
        let y = s.origin[1] + f64::from(s.y[i]) - g.y0;
        // las coordenadas en memoria son de precisión simple: un punto del borde puede quedar una
        // fracción fuera
        let c = ((x / g.cell).max(0.0) as usize).min(g.cols - 1);
        let r = ((y / g.cell).max(0.0) as usize).min(g.rows - 1);
        counts[f][r * g.cols + c] += 1;
    }
    for (g, n) in grids.iter_mut().zip(&counts) {
        let Some(g) = g else { continue };
        let mut occupied: Vec<u32> = n.iter().copied().filter(|&v| v > 0).collect();
        if occupied.is_empty() {
            continue;
        }
        let mid = occupied.len() / 2;
        let median = *occupied.select_nth_unstable(mid).1;
        let least = ((f64::from(median) * FOOTPRINT_SHARE) as u32).max(1);
        for (k, _) in n.iter().enumerate().filter(|(_, v)| **v >= least) {
            g.bits[k / 64] |= 1 << (k % 64);
        }
    }
    grids.into_iter().map(|g| g.map(Arc::new)).collect()
}

impl PointStore {
    pub fn len(&self) -> usize {
        self.x.len()
    }

    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    /// Para cada archivo, las huellas (en planta) de los archivos que van antes en la lista y están
    /// a la vista según el bit correspondiente de `visible` (los de la posición 64 en adelante
    /// siempre lo están). Es lo que usa [`Style::shadows`]: la nube de arriba tapa a las de abajo
    /// donde se solapan, es decir, donde ella tiene puntos y no en todo el rectángulo que la
    /// envuelve. Un archivo sin extensión conocida (ASCII) ni tapa ni se tapa.
    pub fn shadows(&self, visible: FileSet) -> Vec<Vec<Arc<Footprint>>> {
        let order: Vec<usize> = (0..self.files.len()).collect();
        self.shadows_in(&order, visible)
    }

    /// Como [`PointStore::shadows`], con el orden de dibujo dado: los números de archivo desde el
    /// de arriba hasta el de abajo.
    pub fn shadows_in(&self, order: &[usize], visible: FileSet) -> Vec<Vec<Arc<Footprint>>> {
        let on = |k: usize| visible.contains(k);
        let huellas = self.footprints.get_or_init(|| footprints(self));
        let huella = |k: usize| huellas.get(k).and_then(Option::as_ref);
        (0..self.files.len())
            .map(|k| {
                if huella(k).is_none() {
                    return Vec::new();
                }
                order
                    .iter()
                    .copied()
                    .take_while(|&j| j != k)
                    .filter(|&j| on(j))
                    .filter_map(huella)
                    .cloned()
                    .collect()
            })
            .collect()
    }

    /// Altura sobre el suelo que deja el 1 % de los puntos más altos fuera de la rampa (mínimo 2):
    /// un extremo de rampa que sigue a los datos, sin que un pájaro o un cable lo estire. Usa una
    /// muestra de unos 200 000 puntos. Sin `hag` calculado devuelve 30.
    pub fn hag_range(&self) -> f64 {
        if self.hag.is_empty() {
            return 30.0;
        }
        let step = (self.hag.len() / 200_000).max(1);
        let mut v: Vec<f32> = self.hag.iter().step_by(step).copied().collect();
        let k = ((v.len() as f64 * 0.99) as usize).min(v.len() - 1);
        let (_, p, _) = v.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
        f64::from(*p).max(2.0)
    }

    /// Calcula `hag`: la altura de cada punto sobre una superficie de suelo hecha con los puntos de
    /// clase 2 que no están borrados. Es solo para colorear: el suelo es el mínimo de cada celda de
    /// una rejilla de lado `cell` (o mayor, si la rejilla pasaría de unos cuatro millones de celdas),
    /// los huecos se rellenan con la media de los vecinos ya conocidos, de fuera adentro, y cada
    /// punto toma el suelo por interpolación bilineal entre centros de celda. Devuelve `false`, sin
    /// calcular nada, si no hay puntos de suelo.
    pub fn compute_hag(&mut self, cell: f64) -> bool {
        self.hag.clear();
        let Some(grid) = self.ground_grid(cell) else {
            return false;
        };
        self.hag = (0..self.len())
            .map(|i| grid.height_above(self.x[i], self.y[i], self.z[i]))
            .collect();
        true
    }

    /// La superficie de suelo con que se calcula `hag`, para medir con ella puntos de otros
    /// almacenes de la misma nube (los nodos del detalle por vista no traen suelo suficiente). Las
    /// coordenadas son las del propio almacén; `None` si no hay puntos de suelo.
    pub fn ground_grid(&self, cell: f64) -> Option<GroundGrid> {
        let n = self.len();
        let live = |s: &Self, i: usize| !s.deleted.get(i).copied().unwrap_or(false);
        let ground = |s: &Self, i: usize| s.class[i] == 2 && live(s, i);
        if !(0..n).any(|i| ground(self, i)) {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for i in 0..n {
            x0 = x0.min(self.x[i]);
            x1 = x1.max(self.x[i]);
            y0 = y0.min(self.y[i]);
            y1 = y1.max(self.y[i]);
        }
        let (w, h) = (f64::from(x1 - x0).max(1e-3), f64::from(y1 - y0).max(1e-3));
        let cell = cell.max((w * h / 4.0e6).sqrt()).max(1e-3);
        let (cols, rows) = ((w / cell) as usize + 2, (h / cell) as usize + 2);
        let mut g = vec![f32::NAN; cols * rows];
        for i in 0..n {
            if ground(self, i) {
                let u = f64::from(self.x[i] - x0) / cell;
                let v = f64::from(self.y[i] - y0) / cell;
                let k = (v as usize).min(rows - 1) * cols + (u as usize).min(cols - 1);
                if g[k].is_nan() || self.z[i] < g[k] {
                    g[k] = self.z[i];
                }
            }
        }
        fill_from_edges(&mut g, cols, rows);
        Some(GroundGrid {
            origin: self.origin,
            x0,
            y0,
            cell,
            cols,
            rows,
            g,
        })
    }

    /// Las líneas de texto que describen el punto `i`: coordenadas, clase, intensidad, retorno y
    /// fuente, y lo que el almacén sepa además (ángulo de barrido, altura sobre el suelo si está
    /// calculada, copa y archivo cuando hay varios).
    pub fn describe(&self, i: usize, class_name: &str) -> Vec<String> {
        let p = self.xyz(i);
        let class = self.class[i];
        let mut lines = vec![
            format!("X {:.2}   Y {:.2}   Z {:.2}", p[0], p[1], p[2]),
            format!("Clase {class} · {class_name}"),
            format!(
                "Intensidad {}   Retorno {} de {}   Fuente {}",
                self.intensity[i],
                self.ret[i] & 15,
                self.ret[i] >> 4,
                self.src.get(i).copied().unwrap_or(0)
            ),
        ];
        let mut more = Vec::new();
        if let Some(s) = self.scan.get(i).filter(|s| **s != 0) {
            more.push(format!("Barrido {:+.1}°", f64::from(*s) / 10.0));
        }
        if let Some(h) = self.hag.get(i).filter(|h| h.is_finite()) {
            more.push(format!("Sobre el suelo {h:.2} m"));
        }
        if !more.is_empty() {
            lines.push(more.join("   "));
        }
        let mut which = Vec::new();
        if let Some(t) = self.tree.get(i).filter(|t| **t != 0) {
            which.push(format!("Copa {t}"));
        }
        if self.files.len() > 1
            && let Some(f) = self.files.get(usize::from(self.file[i]))
        {
            which.push(format!("Archivo {f}"));
        }
        if !which.is_empty() {
            lines.push(which.join("   "));
        }
        lines
    }

    pub fn xyz(&self, i: usize) -> [f64; 3] {
        [
            self.origin[0] + f64::from(self.x[i]),
            self.origin[1] + f64::from(self.y[i]),
            self.origin[2] + f64::from(self.z[i]),
        ]
    }

    /// Si los puntos proceden de un avión o un dron: algunos tienen ángulo de barrido. Los huecos
    /// de una pasada (puntos cercanos a lo largo de la pasada y separados entre pasadas) son lo que
    /// cierra el relleno; un escaneo terrestre no los tiene, y rellenar sus puntos dispersos solo
    /// hace bloques.
    pub fn airborne(&self) -> bool {
        let step = (self.scan.len() / 4096).max(1);
        self.scan.iter().step_by(step).any(|a| *a != 0)
    }

    /// Conserva los puntos de posiciones pares (el 1.º, el 3.º, ...): la mitad, repartidos por
    /// igual.
    fn keep_every_other(&mut self) {
        fn half<T: Copy>(v: &mut Vec<T>) {
            let mut k = 0;
            v.retain(|_| {
                k += 1;
                k % 2 == 1
            });
        }
        half(&mut self.x);
        half(&mut self.y);
        half(&mut self.z);
        half(&mut self.intensity);
        half(&mut self.ret);
        half(&mut self.class);
        half(&mut self.src);
        half(&mut self.scan);
        half(&mut self.file);
        half(&mut self.rgb);
        half(&mut self.tree);
    }

    /// El almacén sin los puntos del archivo `k`, o `None` cuando es el único. Los demás archivos
    /// conservan sus puntos tal como se leyeron, de modo que no se vuelve a leer nada del disco.
    pub fn without_file(&self, k: usize) -> Option<PointStore> {
        if self.files.len() < 2 || k >= self.files.len() {
            return None;
        }
        let keep: Vec<usize> = (0..self.len())
            .filter(|&i| usize::from(self.file[i]) != k)
            .collect();
        let pick = |v: &Vec<f32>| keep.iter().map(|&i| v[i]).collect::<Vec<_>>();
        let mut s = PointStore {
            origin: self.origin,
            bounds: self.bounds,
            x: pick(&self.x),
            y: pick(&self.y),
            z: pick(&self.z),
            class: keep.iter().map(|&i| self.class[i]).collect(),
            intensity: keep.iter().map(|&i| self.intensity[i]).collect(),
            ret: keep.iter().map(|&i| self.ret[i]).collect(),
            src: keep.iter().map(|&i| self.src[i]).collect(),
            scan: keep.iter().map(|&i| self.scan[i]).collect(),
            file: keep
                .iter()
                .map(|&i| self.file[i] - u8::from(usize::from(self.file[i]) > k))
                .collect(),
            rgb: if self.rgb.is_empty() {
                Vec::new()
            } else {
                keep.iter().map(|&i| self.rgb[i]).collect()
            },
            tree: if self.tree.is_empty() {
                Vec::new()
            } else {
                keep.iter().map(|&i| self.tree[i]).collect()
            },
            lvl: if self.lvl.is_empty() {
                Vec::new()
            } else {
                keep.iter().map(|&i| self.lvl[i]).collect()
            },
            lvl_spacing0: self.lvl_spacing0,
            files: self.files.clone(),
            selected: Vec::new(),
            deleted: Vec::new(),
            outside: Vec::new(),
            hag: Vec::new(),
            hag_rev: 0,
            area: self.area,
            file_bounds: self.file_bounds.clone(),
            total: self.total,
            stride: self.stride,
            footprints: Default::default(),
            prj: self.prj.clone(),
        };
        s.files.remove(k);
        if k < s.file_bounds.len() {
            let gone = s.file_bounds.remove(k);
            let side = |b: &[f64; 6]| (b[3] - b[0]) * (b[4] - b[1]);
            s.area = (s.area - side(&gone)).max(0.0);
        }
        // el total cuenta los puntos de los archivos, así que va la parte del eliminado
        s.total = s.total * s.len() as u64 / self.len().max(1) as u64;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for i in 0..s.len() {
            let p = [f64::from(s.x[i]), f64::from(s.y[i]), f64::from(s.z[i])];
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        s.bounds = [
            lo[0] + s.origin[0],
            lo[1] + s.origin[1],
            lo[2] + s.origin[2],
            hi[0] + s.origin[0],
            hi[1] + s.origin[1],
            hi[2] + s.origin[2],
        ];
        Some(s)
    }

    pub fn intensity_max(&self) -> u16 {
        let mut v: Vec<u16> = self
            .intensity
            .iter()
            .step_by((self.len() / 50_000).max(1))
            .copied()
            .collect();
        v.sort_unstable();
        v.get(v.len() * 99 / 100).copied().unwrap_or(1).max(1)
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

/// x, y, z, intensidad, byte de retorno, clase, identificador de fuente, identificador de archivo,
/// color.
type Staged = (f64, f64, f64, u16, u8, u8, u16, u8, Option<[u8; 3]>, i16, u32);

/// Lee archivos LAS/LAZ (y ASCII `x y z [intensidad [clase]]`) conservando unos `max_points`
/// puntos: uno de cada `stride`, de modo que las nubes grandes caben en memoria.
pub fn load(paths: &[PathBuf], max_points: usize) -> Result<PointStore> {
    load_from(paths, paths, max_points)
}

/// Como [`load`], leyendo cada nube de `read[i]` (una copia COPC de ella, que da la muestra sin
/// descomprimir el resto) mientras el almacén conserva los nombres de `paths[i]`.
pub fn load_from(paths: &[PathBuf], read: &[PathBuf], max_points: usize) -> Result<PointStore> {
    let mut readers = Vec::new();
    let mut names = Vec::new();
    let mut ascii = Vec::new();
    let mut total = 0u64;
    for (p, rp) in paths.iter().zip(read) {
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "las" || ext == "laz" {
            let r = Reader::open(rp)?;
            total += r.header.count;
            readers.push(r);
            names.push(p.clone());
        } else {
            let size = std::fs::metadata(p)?.len();
            total += size / 28;
            ascii.push(p.clone());
        }
    }
    if total == 0 {
        return Err(Error::Param("no hay puntos que mostrar".into()));
    }
    let stride = total.div_ceil(max_points.max(1) as u64).max(1);
    crate::progress::begin(total);
    // el terreno que cubren las nubes: sus propias extensiones, para que las nubes muy separadas no
    // cuenten el hueco
    let area = if ascii.is_empty() {
        readers
            .iter()
            .map(|r| {
                let b = r.header.bounds;
                ((b[3] - b[0]) * (b[4] - b[1])).max(0.0)
            })
            .sum()
    } else {
        0.0
    };
    let mut s = PointStore {
        stride,
        total,
        area,
        file_bounds: if ascii.is_empty() {
            readers.iter().map(|r| r.header.bounds).collect()
        } else {
            Vec::new()
        },
        ..PointStore::default()
    };
    s.prj = readers.first().and_then(|r| {
        r.header
            .epsg
            .and_then(crate::vector::prj_for_epsg)
            .or_else(|| {
                r.meta
                    .wkt
                    .clone()
                    .filter(|w| w.starts_with("PROJCS") || w.starts_with("GEOGCS"))
            })
    });
    let first = readers.first().map(|r| r.header.bounds);
    s.origin = first.map_or([0.0; 3], |b| {
        [(b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0, b[2]]
    });
    let mut n = 0u64;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let has_rgb = readers
        .iter()
        .any(|r| matches!(r.header.format, 2 | 3 | 5 | 7 | 8 | 10));
    let has_tree = readers.iter().any(|r| r.extra_field("treeID").is_some());
    let mut push = |s: &mut PointStore, p: Staged| {
        if lo[0].is_infinite() && s.origin == [0.0; 3] {
            s.origin = [p.0, p.1, p.2];
        }
        s.x.push((p.0 - s.origin[0]) as f32);
        s.y.push((p.1 - s.origin[1]) as f32);
        s.z.push((p.2 - s.origin[2]) as f32);
        s.intensity.push(p.3);
        s.ret.push(p.4);
        s.class.push(p.5);
        s.src.push(p.6);
        s.scan.push(p.9);
        s.file.push(p.7);
        if has_rgb {
            s.rgb.push(p.8.unwrap_or([150, 150, 150]));
        }
        if has_tree {
            s.tree.push(p.10);
        }
        for k in 0..3 {
            let v = [p.0, p.1, p.2][k];
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    };
    for (fi, r) in readers.iter().enumerate() {
        let h = &r.header;
        let rec_len = usize::from(h.record_len);
        let (src_at, rgb_at) = (
            if h.format >= 6 { 20 } else { 18 },
            match h.format {
                2 => Some(20),
                3 | 5 => Some(28),
                7 | 8 | 10 => Some(30),
                _ => None,
            },
        );
        s.files.push(
            names[fi]
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
        );
        let file_id = fi.min(255) as u8;
        let tree_field = r.extra_field("treeID");
        // Un archivo COPC que hay que adelgazar da sus primeros niveles (una muestra uniforme de
        // toda la nube) sin descomprimir el resto. (un archivo que dice ser COPC pero no se puede
        // leer como tal se lee como un LAZ normal)
        let copc = if stride > 1 {
            match crate::copc::Copc::open(r.path()).ok().flatten() {
                Some(c) => {
                    let share = (max_points as u64).saturating_mul(h.count) / total.max(1);
                    c.overview(share.max(1)).ok().and_then(|nodes| {
                        let taken: u64 = nodes.iter().map(|n| u64::from(n.points)).sum();
                        (taken.saturating_mul(10) < h.count.saturating_mul(9)).then_some((c, nodes))
                    })
                }
                None => None,
            }
        } else {
            None
        };
        let take_all = copc.is_some();
        let mut body = |bytes: &[u8]| -> Result<()> {
            crate::progress::advance((bytes.len() / rec_len.max(1)) as u64);
            for rec in bytes.chunks_exact(rec_len) {
                n += 1;
                if !take_all && !(n - 1).is_multiple_of(stride) {
                    continue;
                }
                let Some(p) = r.decode(rec) else { continue };
                let rgb = rgb_at.map(|a| {
                    let c = |k: usize| (u16_at(rec, a + 2 * k) >> 8) as u8;
                    [c(0), c(1), c(2)]
                });
                push(
                    &mut s,
                    (
                        p.x,
                        p.y,
                        p.z,
                        p.intensity,
                        p.return_number | (p.number_of_returns << 4),
                        p.class,
                        u16_at(rec, src_at),
                        file_id,
                        rgb,
                        (r.decode_extra(rec).scan_angle * 10.0).round() as i16,
                        tree_field.map_or(0, |f| f.id(rec)),
                    ),
                );
            }
            Ok(())
        };
        match &copc {
            Some((c, nodes)) => c.read_raw(nodes, &mut body)?,
            None => r.scan_raw(&mut body)?,
        };
    }
    for (fi, p) in ascii.iter().enumerate() {
        let id = (readers.len() + fi).min(255) as u8;
        s.files.push(
            p.file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
        );
        let text = std::fs::read_to_string(p)?;
        crate::progress::advance(std::fs::metadata(p).map_or(0, |m| m.len() / 28));
        for line in crate::text::lines(&text) {
            let f: Vec<f64> = line
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .map_while(|t| t.parse().ok())
                .collect();
            if f.len() < 3 {
                continue;
            }
            n += 1;
            if !(n - 1).is_multiple_of(stride) {
                continue;
            }
            push(
                &mut s,
                (
                    f[0],
                    f[1],
                    f[2],
                    f.get(3).map_or(0, |v| *v as u16),
                    0x11,
                    f.get(4).map_or(0, |v| *v as u8),
                    0,
                    id,
                    None,
                    0,
                    0,
                ),
            );
        }
    }
    if s.is_empty() {
        return Err(Error::Param("no hay puntos que mostrar".into()));
    }
    s.bounds = [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]];
    Ok(s)
}

/// Los puntos de `paths` dentro del rectángulo `region` `[x0, y0, x1, y1]`, con sus identificadores
/// de archivo, colores y sistema de coordenadas dispuestos como en `like` (el almacén de las mismas
/// nubes), de modo que los estilos y ediciones del visor funcionan sobre él sin cambios. Se guardan
/// como mucho unos `cap` puntos: por debajo de eso llegan todos los puntos, por encima, uno de cada
/// pocos. Es lo que dibuja un perfil, así que no se adelgaza como se adelgaza la nube entera. Un
/// archivo COPC se lee por los nodos que toca la región; cualquier otro archivo se recorre entero,
/// saltándose aquellos cuya extensión no alcanza la región.
pub fn load_region(
    paths: &[PathBuf],
    region: [f64; 4],
    cap: usize,
    like: &PointStore,
) -> Result<PointStore> {
    load_slab(paths, region, None, cap, like)
}

/// Como [`load_region`], conservando solo los puntos dentro de `slab` (una caja orientada dentro de
/// `region`): un perfil lee la franja alrededor de su caja, no el rectángulo que la contiene, de
/// modo que hay que adelgazar muchos menos puntos para ajustarse a `cap`. Los archivos se leen con
/// todos los núcleos.
pub fn load_slab(
    paths: &[PathBuf],
    region: [f64; 4],
    slab: Option<&ProfileBox>,
    cap: usize,
    like: &PointStore,
) -> Result<PointStore> {
    use rayon::prelude::*;
    let mut readers = Vec::new();
    for p in paths {
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "las" && ext != "laz" {
            return Err(Error::Unsupported(
                "solo las nubes LAS y LAZ se pueden leer por zonas".into(),
            ));
        }
        readers.push(Reader::open(p)?);
    }
    let overlap = |b: &[f64; 6]| -> f64 {
        let w = (region[2].min(b[3]) - region[0].max(b[0])).max(0.0);
        let h = (region[3].min(b[4]) - region[1].max(b[1])).max(0.0);
        let area = ((b[3] - b[0]) * (b[4] - b[1])).max(1e-9);
        (w * h / area).min(1.0)
    };
    // los puntos que se esperan dentro, si cada archivo fuera uniforme: fija cuánto adelgazar
    let slab_share = slab.map_or(1.0, |b| {
        let area = (region[2] - region[0]).max(1e-9) * (region[3] - region[1]).max(1e-9);
        (b.length() * b.width / area).min(1.0)
    });
    let expected: f64 = readers
        .iter()
        .map(|r| r.header.count as f64 * overlap(&r.header.bounds) * slab_share)
        .sum();
    // una franja se lee entera y se adelgaza solo si supera `cap` (la estimación por área es para
    // regiones, y una nube nunca es uniforme)
    let mut stride = if slab.is_some() {
        1
    } else {
        ((expected / cap.max(1) as f64).ceil() as u64).max(1)
    };
    let mut s = PointStore {
        origin: like.origin,
        files: like.files.clone(),
        total: like.total,
        stride,
        prj: like.prj.clone(),
        ..PointStore::default()
    };
    let has_rgb = readers
        .iter()
        .any(|r| matches!(r.header.format, 2 | 3 | 5 | 7 | 8 | 10));
    let has_tree = readers.iter().any(|r| r.extra_field("treeID").is_some());
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut n = 0u64;
    for (fi, r) in readers.iter().enumerate() {
        if overlap(&r.header.bounds) <= 0.0 {
            continue;
        }
        let h = &r.header;
        let rec_len = usize::from(h.record_len);
        let (src_at, rgb_at) = (
            if h.format >= 6 { 20 } else { 18 },
            match h.format {
                2 => Some(20),
                3 | 5 => Some(28),
                7 | 8 | 10 => Some(30),
                _ => None,
            },
        );
        let file_id = fi.min(255) as u8;
        let tree_field = r.extra_field("treeID");
        let mut body = |bytes: &[u8]| -> Result<()> {
            // decodificar es lo lento: cada núcleo toma una parte de los registros
            let rows: Vec<Vec<(crate::las::Point, usize)>> = bytes
                .par_chunks(rec_len * 16_384)
                .enumerate()
                .map(|(c, block)| {
                    block
                        .chunks_exact(rec_len)
                        .enumerate()
                        .filter_map(|(k, rec)| {
                            let p = r.decode(rec)?;
                            if p.x < region[0]
                                || p.x > region[2]
                                || p.y < region[1]
                                || p.y > region[3]
                            {
                                return None;
                            }
                            if let Some(b) = slab {
                                let (u, t) = b.local(p.x, p.y);
                                if u < 0.0 || u > b.length() || t.abs() > b.width / 2.0 {
                                    return None;
                                }
                            }
                            Some((p, c * 16_384 + k))
                        })
                        .collect()
                })
                .collect();
            for (p, at) in rows.into_iter().flatten() {
                let rec = &bytes[at * rec_len..(at + 1) * rec_len];
                n += 1;
                if !(n - 1).is_multiple_of(stride) {
                    continue;
                }
                s.x.push((p.x - s.origin[0]) as f32);
                s.y.push((p.y - s.origin[1]) as f32);
                s.z.push((p.z - s.origin[2]) as f32);
                s.intensity.push(p.intensity);
                s.ret.push(p.return_number | (p.number_of_returns << 4));
                s.class.push(p.class);
                s.src.push(u16_at(rec, src_at));
                s.scan
                    .push((r.decode_extra(rec).scan_angle * 10.0).round() as i16);
                s.file.push(file_id);
                if has_rgb {
                    s.rgb.push(rgb_at.map_or([150, 150, 150], |a| {
                        let c = |k: usize| (u16_at(rec, a + 2 * k) >> 8) as u8;
                        [c(0), c(1), c(2)]
                    }));
                }
                if has_tree {
                    s.tree.push(tree_field.map_or(0, |f| f.id(rec)));
                }
                for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                    lo[k] = lo[k].min(v);
                    hi[k] = hi[k].max(v);
                }
                if slab.is_some() && s.len() > cap {
                    s.keep_every_other();
                    stride *= 2;
                }
            }
            Ok(())
        };
        match crate::copc::Copc::open(r.path())? {
            Some(c) => {
                // cada nivel de los nodos que tocan la región: todos sus puntos
                let nodes = c.nodes(Some(region), None)?;
                c.read_raw(&nodes, &mut body)?;
            }
            None => {
                r.scan_raw(&mut body)?;
            }
        }
    }
    s.stride = stride;
    if s.is_empty() {
        s.bounds = [0.0; 6];
    } else {
        s.bounds = [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]];
    }
    Ok(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorBy {
    Elevation,
    ElevationEarth,
    /// La rampa viridis (del morado al amarillo), muy usada en nubes terrestres.
    ElevationViridis,
    Class,
    Intensity,
    Return,
    Source,
    File,
    Rgb,
    /// El número de copa de cada punto (el atributo `treeID`).
    Tree,
    /// Altura sobre el suelo clasificado (clase 2) del propio almacén; véase `PointStore::compute_hag`.
    HeightAboveGround,
    /// Ángulo de barrido, con signo: azul a un lado de la pasada, rojo al otro.
    ScanAngle,
    /// El color de la clase, más claro o más oscuro según la intensidad.
    ClassIntensity,
    /// La rampa de elevación, más clara o más oscura según la intensidad.
    ElevationIntensity,
}

/// Ángulo de barrido (en grados, a cada lado del nadir) que llega al extremo de la rampa.
pub const SCAN_ANGLE_MAX: f32 = 30.0;

/// El color de los puntos seleccionados.
pub const HIGHLIGHT: [u8; 3] = [0, 255, 255];

/// En qué bit del filtro de retornos cae un byte de retorno (número abajo, cuenta arriba): 1
/// primero, 2 intermedio, 4 último, 8 único.
pub fn return_bit(ret: u8) -> u8 {
    let (n, t) = (ret & 15, ret >> 4);
    if t <= 1 && n <= 1 {
        8
    } else if n <= 1 {
        1
    } else if n >= t {
        4
    } else {
        2
    }
}

/// El color de la rampa de elevación en `t` (0 abajo, 1 arriba), con la rampa de tierra si `earth`.
pub fn ramp_color(t: f32, earth: bool) -> [u8; 3] {
    ramp(t, earth)
}

/// La rampa de elevación que corresponde al modo de color `by`.
fn ramp_for(t: f32, by: ColorBy) -> [u8; 3] {
    if by == ColorBy::ElevationViridis {
        // viridis en nueve paradas
        const VIRIDIS: [[f32; 3]; 9] = [
            [68.0, 1.0, 84.0],
            [71.0, 44.0, 122.0],
            [59.0, 81.0, 139.0],
            [44.0, 113.0, 142.0],
            [33.0, 144.0, 141.0],
            [39.0, 173.0, 129.0],
            [92.0, 200.0, 99.0],
            [170.0, 220.0, 50.0],
            [253.0, 231.0, 37.0],
        ];
        let t = t.clamp(0.0, 1.0) * 8.0;
        let i = (t.floor() as usize).min(7);
        let f = t - i as f32;
        let c = |k: usize| (VIRIDIS[i][k] + (VIRIDIS[i + 1][k] - VIRIDIS[i][k]) * f) as u8;
        return [c(0), c(1), c(2)];
    }
    ramp(t, by == ColorBy::ElevationEarth)
}

fn ramp(t: f32, earth: bool) -> [u8; 3] {
    const BLUE_RED: [[f32; 3]; 5] = [
        [40.0, 60.0, 220.0],
        [30.0, 190.0, 230.0],
        [70.0, 210.0, 70.0],
        [250.0, 220.0, 40.0],
        [225.0, 40.0, 30.0],
    ];
    const EARTH: [[f32; 3]; 5] = [
        [40.0, 90.0, 60.0],
        [120.0, 150.0, 70.0],
        [200.0, 180.0, 100.0],
        [160.0, 110.0, 70.0],
        [250.0, 250.0, 250.0],
    ];
    let st = if earth { &EARTH } else { &BLUE_RED };
    let t = t.clamp(0.0, 1.0) * 4.0;
    let i = (t.floor() as usize).min(3);
    let f = t - i as f32;
    let c = |k: usize| (st[i][k] + (st[i + 1][k] - st[i][k]) * f) as u8;
    [c(0), c(1), c(2)]
}

/// Nombre y color de cada tipo de retorno al colorear por retorno (también es la leyenda).
pub const RETURN_COLORS: [(&str, [u8; 3]); 4] = [
    ("Único", [240, 240, 240]),
    ("Primero", [60, 200, 60]),
    ("Último", [230, 60, 60]),
    ("Intermedio", [240, 200, 40]),
];

/// Cómo se colorean los puntos y cuáles se dibujan.
#[derive(Clone, Debug)]
pub struct Style {
    pub color_by: ColorBy,
    /// Rango de elevaciones de la rampa de color.
    pub zmin: f64,
    pub zmax: f64,
    pub intensity_max: u16,
    /// Altura sobre el suelo que llega al extremo de la rampa al colorear por altura.
    pub hag_max: f64,
    /// Tamaño mínimo en píxeles de un punto de la planta y el 3D.
    pub point_size: usize,
    /// Factor del tamaño con que se dibujan los puntos de la planta y el 3D (1: el que dan el
    /// espaciado y el tope del 3D). Se aplica al final, sobre el tamaño ya acotado, de modo que
    /// cada paso del botón *Puntos* se nota aunque el espaciado, y no el mínimo, mande en el tamaño.
    pub dot_scale: f32,
    /// Tamaño en píxeles de los puntos del perfil, aparte de `point_size` de la planta y el 3D.
    pub profile_size: usize,
    /// Las clases que se dibujan.
    pub classes: ClassSet,
    pub class_colors: [[u8; 3]; 256],
    /// Bits: se dibujan los retornos 1 primero, 2 intermedio, 4 último, 8 único.
    pub returns: u8,
    /// Solo se dibujan los puntos con la cota absoluta entre estos dos valores (`None`: todos). Es
    /// un filtro de vista, no el reparto de la rampa de color (`zmin` y `zmax`).
    pub zlim: Option<[f64; 2]>,
    /// Por archivo: las huellas de las nubes que van por encima de él en la lista y están a la
    /// vista. Un punto del archivo `k` donde una de ellas tiene puntos no se dibuja: donde dos nubes
    /// se solapan prevalece la de arriba. Véase [`PointStore::shadows`].
    pub shadows: Vec<Vec<Arc<Footprint>>>,
    /// Qué archivos se dibujan.
    pub files: FileSet,
    pub background: [u8; 3],
    /// Dibuja solo uno de cada `thin` puntos (rápido, mientras la vista se mueve).
    pub thin: usize,
    /// Deja el fondo transparente (para pintar la nube sobre capas de referencia).
    pub transparent: bool,
    /// Distancia típica entre los puntos mostrados, en unidades del mapa: los puntos se dibujan tan
    /// grandes como esto al acercar, de modo que la superficie nunca se convierte en motas sueltas.
    pub spacing: f64,
    /// Vista en planta: rellena los huecos entre puntos (de unos pocos píxeles de ancho, tantos
    /// como diga el espaciado de los puntos) con el punto más cercano, para que las líneas de
    /// barrido y el suelo disperso se lean como una superficie.
    pub fill: bool,
    /// Solo de la vista 3D (la planta y el perfil no la usan). Iluminación de cúpula de ojo (eye-dome lighting): oscurece los píxeles que quedan detrás de
    /// sus vecinos, lo que da profundidad y bordes a un coloreado plano. 0 es apagado; 0,4 es la
    /// intensidad habitual.
    pub edl: f32,
    /// Tamaño máximo en píxeles de un punto en la vista 3D. Al acercarse los puntos crecen con la
    /// perspectiva (con la nube densa llega a hacerlos bloques); este tope los mantiene unidos y
    /// pequeños. Nunca baja de `point_size`.
    pub max_dot3: usize,
    /// Píxeles de la imagen por punto de pantalla en el 3D (2 en una pantalla de alta densidad):
    /// los tamaños de punto se dan en puntos de pantalla y los huecos se cierran a la misma escala.
    pub pixel_ratio: usize,
    /// Forma de los puntos de 3 píxeles o más en la vista 3D: redondos (por defecto) o cuadrados.
    /// La planta y el perfil siempre los dibujan redondos.
    pub round_dots: bool,
    /// Dibuja solo los puntos dentro de este rectángulo `[xmin, ymin, xmax, ymax]` (vista 3D).
    pub window: Option<[f64; 4]>,
    /// Omite los puntos dentro de este rectángulo `[xmin, ymin, xmax, ymax]` (vista 3D: lo que
    /// sustituye un almacén más denso dibujado encima).
    pub hole: Option<[f64; 4]>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color_by: ColorBy::Elevation,
            zmin: 0.0,
            zmax: 1.0,
            intensity_max: 255,
            hag_max: 30.0,
            point_size: 1,
            dot_scale: 1.0,
            profile_size: 2,
            classes: ClassSet::all(),
            class_colors: crate::classes::default_colors(),
            returns: 15,
            zlim: None,
            shadows: Vec::new(),
            files: FileSet::ALL,
            background: [18, 21, 26],
            thin: 1,
            transparent: false,
            window: None,
            hole: None,
            spacing: 0.0,
            fill: true,
            edl: 0.0,
            max_dot3: 1,
            pixel_ratio: 1,
            round_dots: true,
        }
    }
}

impl Style {
    /// Un estilo cuyas rampas abarcan el almacén.
    pub fn fit(s: &PointStore) -> Self {
        let extent = ((s.bounds[3] - s.bounds[0]) * (s.bounds[4] - s.bounds[1])).max(1.0);
        // el área que cubren los archivos, nunca más que la caja que los rodea
        let covered = if s.area > 0.0 {
            s.area.min(extent)
        } else {
            extent
        };
        let area = covered.max(1.0) * 0.5;
        Self {
            spacing: (area / s.len().max(1) as f64).sqrt(),
            zmin: s.bounds[2],
            zmax: s.bounds[5],
            intensity_max: s.intensity_max(),
            color_by: if s.rgb.is_empty() {
                ColorBy::Elevation
            } else {
                ColorBy::Rgb
            },
            ..Self::default()
        }
    }

    pub fn visible(&self, s: &PointStore, i: usize) -> bool {
        if s.deleted.get(i).copied().unwrap_or(false) || s.outside.get(i).copied().unwrap_or(false)
        {
            return false;
        }
        if !self.files.contains(usize::from(s.file[i])) {
            return false;
        }
        if !self.classes.contains(s.class[i]) {
            return false;
        }
        if let Some(over) = self.shadows.get(usize::from(s.file[i])).filter(|o| !o.is_empty()) {
            let (x, y) = (
                s.origin[0] + f64::from(s.x[i]),
                s.origin[1] + f64::from(s.y[i]),
            );
            if over
                .iter()
                .any(|h| h.covers(x, y))
            {
                return false;
            }
        }
        if let Some([lo, hi]) = self.zlim {
            let z = s.origin[2] + f64::from(s.z[i]);
            if z < lo || z > hi {
                return false;
            }
        }
        self.returns & return_bit(s.ret[i]) != 0
    }

    /// Si algún filtro de clase, retorno o cota deja puntos fuera.
    pub fn filtered(&self) -> bool {
        self.returns != 15 || self.classes != ClassSet::all() || self.zlim.is_some()
    }

    /// Si los filtros quitan puntos pero dejan al menos la mitad, medido sobre una muestra.
    fn filters_thin_out(&self, s: &PointStore) -> bool {
        if !self.filtered() {
            return false;
        }
        let step = (s.len() / 65_536).max(1);
        let (mut seen, mut kept) = (0usize, 0usize);
        for i in (0..s.len()).step_by(step) {
            let z = s.origin[2] + f64::from(s.z[i]);
            seen += 1;
            kept += usize::from(
                self.classes.contains(s.class[i])
                    && self.returns & return_bit(s.ret[i]) != 0
                    && self.zlim.is_none_or(|[lo, hi]| z >= lo && z <= hi),
            );
        }
        kept * 2 >= seen
    }

    pub fn color(&self, s: &PointStore, i: usize) -> [u8; 3] {
        if s.selected.get(i).copied().unwrap_or(false) {
            return HIGHLIGHT;
        }
        match self.color_by {
            ColorBy::Elevation | ColorBy::ElevationEarth | ColorBy::ElevationViridis => {
                let z = s.origin[2] + f64::from(s.z[i]);
                ramp_for(
                    ((z - self.zmin) / (self.zmax - self.zmin).max(1e-9)) as f32,
                    self.color_by,
                )
            }
            ColorBy::Class => self.class_colors[usize::from(s.class[i])],
            ColorBy::Intensity => {
                let g = (f32::from(s.intensity[i]) / f32::from(self.intensity_max.max(1)))
                    .clamp(0.0, 1.0);
                let v = (g * 255.0) as u8;
                [v, v, v]
            }
            ColorBy::Return => match (s.ret[i] & 15, s.ret[i] >> 4) {
                (1, 1) => RETURN_COLORS[0].1,
                (1, _) => RETURN_COLORS[1].1,
                (n, t) if n >= t => RETURN_COLORS[2].1,
                _ => RETURN_COLORS[3].1,
            },
            ColorBy::Source => hash_color(u32::from(s.src[i])),
            ColorBy::File => hash_color(u32::from(s.file[i]) + 7),
            ColorBy::Rgb => s.rgb.get(i).copied().unwrap_or([200, 200, 200]),
            ColorBy::Tree => match s.tree.get(i).copied().unwrap_or(0) {
                0 => [120, 120, 120],
                t => hash_color(t),
            },
            ColorBy::HeightAboveGround => match s.hag.get(i) {
                Some(h) => ramp((f64::from(*h) / self.hag_max.max(1e-6)) as f32, false),
                None => [120, 120, 120],
            },
            ColorBy::ScanAngle => {
                let a = f32::from(s.scan[i]) / 10.0;
                ramp(0.5 + a / (2.0 * SCAN_ANGLE_MAX), false)
            }
            ColorBy::ClassIntensity => {
                dim(self.class_colors[usize::from(s.class[i])], self.brightness(s, i))
            }
            ColorBy::ElevationIntensity => {
                let z = s.origin[2] + f64::from(s.z[i]);
                let base = ramp(((z - self.zmin) / (self.zmax - self.zmin).max(1e-9)) as f32, false);
                dim(base, self.brightness(s, i))
            }
        }
    }
}

/// Cuánto aclara u oscurece la intensidad del punto `i` un color base: de 0,3 a 1.
impl Style {
    fn brightness(&self, s: &PointStore, i: usize) -> f32 {
        let g = (f32::from(s.intensity[i]) / f32::from(self.intensity_max.max(1))).clamp(0.0, 1.0);
        0.3 + 0.7 * g
    }
}

fn dim(c: [u8; 3], k: f32) -> [u8; 3] {
    [
        (f32::from(c[0]) * k) as u8,
        (f32::from(c[1]) * k) as u8,
        (f32::from(c[2]) * k) as u8,
    ]
}

/// El suelo de una nube como rejilla de alturas; véase `PointStore::ground_grid`.
#[derive(Clone, Debug)]
pub struct GroundGrid {
    origin: [f64; 3],
    x0: f32,
    y0: f32,
    cell: f64,
    cols: usize,
    rows: usize,
    g: Vec<f32>,
}

impl GroundGrid {
    /// Altura sobre el suelo de un punto dado en coordenadas de su almacén, que puede tener otro
    /// origen que el de la rejilla (`origin` es el del almacén del punto).
    pub fn height_above_from(&self, x: f32, y: f32, z: f32, origin: [f64; 3]) -> f32 {
        let dx = (origin[0] - self.origin[0]) as f32;
        let dy = (origin[1] - self.origin[1]) as f32;
        let dz = (origin[2] - self.origin[2]) as f32;
        self.height_above(x + dx, y + dy, z + dz)
    }

    /// Altura sobre el suelo de un punto dado en las coordenadas del almacén de la rejilla.
    pub fn height_above(&self, x: f32, y: f32, z: f32) -> f32 {
        let (cols, rows) = (self.cols, self.rows);
        // los valores están en el centro de cada celda
        let u = f64::from(x - self.x0) / self.cell - 0.5;
        let v = f64::from(y - self.y0) / self.cell - 0.5;
        let c0 = (u.floor().max(0.0) as usize).min(cols - 1);
        let r0 = (v.floor().max(0.0) as usize).min(rows - 1);
        let (c1, r1) = ((c0 + 1).min(cols - 1), (r0 + 1).min(rows - 1));
        let fu = (u - c0 as f64).clamp(0.0, 1.0) as f32;
        let fv = (v - r0 as f64).clamp(0.0, 1.0) as f32;
        let g = &self.g;
        let top = g[r0 * cols + c0] * (1.0 - fu) + g[r0 * cols + c1] * fu;
        let bot = g[r1 * cols + c0] * (1.0 - fu) + g[r1 * cols + c1] * fu;
        (z - (top * (1.0 - fv) + bot * fv)).max(0.0)
    }
}

/// Rellena las celdas vacías (NaN) de una rejilla con la media de sus vecinos ya conocidos, capa a
/// capa desde las celdas conocidas hacia fuera; cada celda se rellena una vez, así que el coste es
/// lineal. Si no hay ninguna celda conocida no hace nada.
fn fill_from_edges(g: &mut [f32], cols: usize, rows: usize) {
    let mut front: Vec<usize> = Vec::new();
    let neighbours = |k: usize| {
        let (c, r) = ((k % cols) as isize, (k / cols) as isize);
        (-1isize..=1)
            .flat_map(move |dr| (-1isize..=1).map(move |dc| (dc, dr)))
            .filter(|d| *d != (0, 0))
            .filter_map(move |(dc, dr)| {
                let (cc, rr) = (c + dc, r + dr);
                (cc >= 0 && rr >= 0 && (cc as usize) < cols && (rr as usize) < rows)
                    .then(|| rr as usize * cols + cc as usize)
            })
    };
    for k in 0..g.len() {
        if g[k].is_nan() && neighbours(k).any(|j| !g[j].is_nan()) {
            front.push(k);
        }
    }
    while !front.is_empty() {
        let vals: Vec<f32> = front
            .iter()
            .map(|&k| {
                let (s, n) = neighbours(k)
                    .filter(|&j| !g[j].is_nan())
                    .fold((0.0f32, 0u32), |a, j| (a.0 + g[j], a.1 + 1));
                s / n as f32
            })
            .collect();
        for (&k, v) in front.iter().zip(&vals) {
            g[k] = *v;
        }
        let mut next = Vec::new();
        for &k in &front {
            for j in neighbours(k) {
                if g[j].is_nan() {
                    next.push(j);
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        front = next;
    }
}

fn hash_color(k: u32) -> [u8; 3] {
    let h = (k.wrapping_mul(2654435761) >> 8) as f32 / 16777216.0;
    let (r, g, b) = hsv(h, 0.65, 0.95);
    [r, g, b]
}

fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Una imagen renderizada, RGBA8, fila 0 arriba.
#[derive(Clone, Debug)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn filled(w: usize, h: usize, c: [u8; 3]) -> Self {
        let mut rgba = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h {
            rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        Self { w, h, rgba }
    }

    pub fn set(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 4;
            self.rgba[i..i + 3].copy_from_slice(&c);
        }
    }

    pub fn write_png(&self, path: &Path) -> Result<()> {
        let f = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut enc = png::Encoder::new(f, self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc
            .write_header()
            .map_err(|e| Error::Format(e.to_string()))?;
        w.write_image_data(&self.rgba)
            .map_err(|e| Error::Format(e.to_string()))
    }
}

/// La vista en planta: centro del mapa y píxeles por unidad del mapa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub cx: f64,
    pub cy: f64,
    pub scale: f64,
}

impl Plan {
    /// La vista que muestra `b` (x mínima, y mínima, ..., x máxima, y máxima) en una ventana de `w`
    /// x `h`.
    pub fn fit(b: [f64; 6], w: usize, h: usize) -> Self {
        let (dx, dy) = ((b[3] - b[0]).max(1e-6), (b[4] - b[1]).max(1e-6));
        Self {
            cx: (b[0] + b[3]) / 2.0,
            cy: (b[1] + b[4]) / 2.0,
            scale: (w as f64 / dx).min(h as f64 / dy) * 0.96,
        }
    }

    pub fn to_screen(&self, x: f64, y: f64, w: usize, h: usize) -> (f64, f64) {
        (
            (x - self.cx) * self.scale + w as f64 / 2.0,
            (self.cy - y) * self.scale + h as f64 / 2.0,
        )
    }

    pub fn to_map(&self, px: f64, py: f64, w: usize, h: usize) -> (f64, f64) {
        (
            self.cx + (px - w as f64 / 2.0) / self.scale,
            self.cy - (py - h as f64 / 2.0) / self.scale,
        )
    }

    /// Hace zoom de `k` manteniendo fijo el punto del mapa que hay bajo el píxel `(px, py)`.
    pub fn zoom_at(&mut self, k: f64, px: f64, py: f64, w: usize, h: usize) {
        let (mx, my) = self.to_map(px, py, w, h);
        self.scale *= k;
        let (nx, ny) = self.to_map(px, py, w, h);
        self.cx += mx - nx;
        self.cy += my - ny;
    }
}

/// El punto más cercano por píxel y su color, compartido por todos los hilos de un renderizado:
/// cada píxel es una palabra atómica que guarda la profundidad (en una forma que conserva el orden)
/// sobre el color, de modo que el punto más cercano gana con un solo `fetch_min` y ningún hilo
/// guarda un lienzo propio.
struct Layer {
    w: usize,
    h: usize,
    cells: Vec<std::sync::atomic::AtomicU64>,
}

const EMPTY: u64 = u64::MAX;

impl Layer {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            cells: (0..w * h)
                .map(|_| std::sync::atomic::AtomicU64::new(EMPTY))
                .collect(),
        }
    }

    #[inline]
    fn depth_key(d: f32) -> u64 {
        let b = d.to_bits();
        u64::from(if b & 0x8000_0000 != 0 {
            !b
        } else {
            b | 0x8000_0000
        })
    }

    /// Un triángulo de color plano de posiciones de pantalla y profundidades.
    fn tri(&self, v: [(f64, f64, f64); 3], c: [u8; 3]) {
        use std::sync::atomic::Ordering::Relaxed;
        let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[2].0 - v[0].0) * (v[1].1 - v[0].1);
        if area.abs() < 1e-9 {
            return;
        }
        let x0 = v.iter().map(|p| p.0).fold(f64::INFINITY, f64::min).floor().max(0.0) as i64;
        let x1 = (v.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max).ceil())
            .min(self.w as f64 - 1.0) as i64;
        let y0 = v.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor().max(0.0) as i64;
        let y1 = (v.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil())
            .min(self.h as f64 - 1.0) as i64;
        let inv = 1.0 / area;
        let rgb = u64::from(c[0]) << 16 | u64::from(c[1]) << 8 | u64::from(c[2]);
        for y in y0..=y1 {
            let py = y as f64 + 0.5;
            for x in x0..=x1 {
                let px = x as f64 + 0.5;
                let w0 = ((v[1].0 - px) * (v[2].1 - py) - (v[2].0 - px) * (v[1].1 - py)) * inv;
                let w1 = ((v[2].0 - px) * (v[0].1 - py) - (v[0].0 - px) * (v[2].1 - py)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                    continue;
                }
                let d = (w0 * v[0].2 + w1 * v[1].2 + w2 * v[2].2) as f32;
                let packed = Self::depth_key(d) << 24 | rgb;
                let cell = &self.cells[y as usize * self.w + x as usize];
                if packed < cell.load(Relaxed) {
                    cell.fetch_min(packed, Relaxed);
                }
            }
        }
    }

    fn splat(&self, x: i64, y: i64, d: f32, size: i64, c: [u8; 3], round: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        let packed = Self::depth_key(d) << 24
            | u64::from(c[0]) << 16
            | u64::from(c[1]) << 8
            | u64::from(c[2]);
        let r0 = (size - 1) / 2;
        // los puntos a partir de 3 píxeles son redondos (o cuadrados, si el estilo lo pide)
        let (mid, rad2) = ((size as f64 - 1.0) / 2.0, (size as f64 / 2.0).powi(2));
        for yy in (y - r0).max(0)..(y - r0 + size).min(self.h as i64) {
            for xx in (x - r0).max(0)..(x - r0 + size).min(self.w as i64) {
                if size >= 3 && round {
                    let (dx, dy) = ((xx - (x - r0)) as f64 - mid, (yy - (y - r0)) as f64 - mid);
                    if dx * dx + dy * dy > rad2 {
                        continue;
                    }
                }
                let cell = &self.cells[yy as usize * self.w + xx as usize];
                if packed < cell.load(Relaxed) {
                    cell.fetch_min(packed, Relaxed);
                }
            }
        }
    }

    /// Cierra los huecos entre celdas alcanzadas: una celda vacía toma la más cercana de las celdas
    /// alcanzadas a ambos lados dentro de `r` píxeles a lo largo de su fila y luego de su columna,
    /// pero solo cuando las dos están a casi la misma profundidad (dentro del 4 % del rango de
    /// profundidad de la imagen). Así se cierra el hueco entre dos líneas de barrido, mientras que
    /// el espacio entre un tronco y el dosel que hay detrás, o el borde de una nube, se deja como
    /// está. Lineal en los píxeles.
    fn fill_gaps(&mut self, r: usize, any_depth: bool) {
        use rayon::prelude::*;
        use std::sync::atomic::Ordering::Relaxed;
        fn depth(v: u64) -> f32 {
            let k = (v >> 24) as u32;
            f32::from_bits(if k & 0x8000_0000 != 0 {
                k & 0x7fff_ffff
            } else {
                !k
            })
        }
        fn rows(buf: &mut [u64], w: usize, r: usize, tol: f32) {
            buf.par_chunks_mut(w).for_each(|row| {
                let src = row.to_vec();
                let mut left = vec![usize::MAX; w];
                let mut last = usize::MAX;
                for (x, v) in src.iter().enumerate() {
                    if *v != EMPTY {
                        last = x;
                    }
                    left[x] = last;
                }
                let mut right = usize::MAX;
                for x in (0..w).rev() {
                    if src[x] != EMPTY {
                        right = x;
                        continue;
                    }
                    if left[x] == usize::MAX || right == usize::MAX {
                        continue;
                    }
                    let (dl, dr) = (x - left[x], right - x);
                    if dl <= r && dr <= r && (depth(src[left[x]]) - depth(src[right])).abs() <= tol
                    {
                        row[x] = if dl <= dr { src[left[x]] } else { src[right] };
                    }
                }
            });
        }
        let (w, h) = (self.w, self.h);
        let mut buf: Vec<u64> = self.cells.iter().map(|c| c.load(Relaxed)).collect();
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &v in buf.iter().filter(|v| **v != EMPTY) {
            let d = depth(v);
            lo = lo.min(d);
            hi = hi.max(d);
        }
        if !(hi > lo) {
            return;
        }
        // `any_depth`: los puntos son más escasos que los píxeles (una muestra, o un zoom más allá
        // del detalle), así que los huecos vienen del muestreo, no de la escena: se cierran sea
        // cual sea la profundidad, tomando el lado más alto
        let tol = if any_depth { f32::INFINITY } else { (hi - lo) * 0.04 };
        rows(&mut buf, w, r, tol);
        let mut t = vec![EMPTY; w * h];
        for y in 0..h {
            for x in 0..w {
                t[x * h + y] = buf[y * w + x];
            }
        }
        rows(&mut t, h, r, tol);
        for y in 0..h {
            for x in 0..w {
                self.cells[y * w + x].store(t[x * h + y], Relaxed);
            }
        }
    }

    /// Iluminación de cúpula de ojo: cada píxel se oscurece según cuánto quedan delante de él sus
    /// vecinos. Con profundidades positivas (la vista 3D, donde es la distancia al plano de la
    /// cámara) la diferencia se mide en logaritmo de la profundidad con los cuatro vecinos
    /// contiguos, de modo que un mismo escalón oscurece igual cerca que lejos y la intensidad no
    /// depende del rango de la imagen: `strength` 0,4 es el valor habitual. Con profundidades que
    /// pueden ser negativas (la planta) se mide, a uno y dos píxeles, como proporción del rango de
    /// profundidad de la imagen.
    /// `step` es la distancia en píxeles a los vecinos que se comparan: la escala de la pantalla.
    fn shade_edl(&mut self, strength: f32, step: usize) {
        use rayon::prelude::*;
        use std::sync::atomic::Ordering::Relaxed;
        let (w, h) = (self.w, self.h);
        let src: Vec<u64> = self.cells.iter().map(|c| c.load(Relaxed)).collect();
        let depth = |v: u64| {
            let k = (v >> 24) as u32;
            f32::from_bits(if k & 0x8000_0000 != 0 {
                k & 0x7fff_ffff
            } else {
                !k
            })
        };
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &v in src.iter().filter(|v| **v != EMPTY) {
            let d = depth(v);
            lo = lo.min(d);
            hi = hi.max(d);
        }
        if !(hi > lo) {
            return;
        }
        let range = hi - lo;
        let logarithmic = lo > 1e-6;
        let out: Vec<u64> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let v = src[i];
                if v == EMPTY {
                    return v;
                }
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                let d = depth(v);
                let mut obscure = 0.0f32;
                let near: &[(i64, i64)] = if logarithmic {
                    &[(-1, 0), (1, 0), (0, -1), (0, 1)]
                } else {
                    &[(-1, 0), (1, 0), (0, -1), (0, 1), (-2, 0), (2, 0), (0, -2), (0, 2)]
                };
                for &(dx, dy) in near {
                    let (nx, ny) = (x + dx * step as i64, y + dy * step as i64);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let n = src[ny as usize * w + nx as usize];
                    if n != EMPTY {
                        // un vecino más cercano (menor profundidad) sombrea a este
                        obscure += if logarithmic {
                            (d.log2() - depth(n).log2()).max(0.0)
                        } else {
                            ((d - depth(n)) / range).max(0.0)
                        };
                    }
                }
                let f = if logarithmic {
                    // nunca más oscuro que un tercio del color: un escalón grande de profundidad
                    // (otra capa del dosel) no debe dejar píxeles negros
                    (-strength * obscure * 0.25 * 300.0).exp().max(0.33)
                } else {
                    (-strength * obscure * 60.0).exp()
                };
                let c = |sh: u32| (((v >> sh) & 0xff) as f32 * f) as u64;
                (v & !0xff_ffff) | c(16) << 16 | c(8) << 8 | c(0)
            })
            .collect();
        for (c, v) in self.cells.iter().zip(out) {
            c.store(v, Relaxed);
        }
    }

    /// Pinta los píxeles alcanzados sobre `img`.
    fn paint_into(&self, img: &mut Image) {
        use rayon::prelude::*;
        img.rgba
            .par_chunks_mut(4)
            .zip(self.cells.par_iter())
            .for_each(|(px, cell)| {
                let v = cell.load(std::sync::atomic::Ordering::Relaxed);
                if v != EMPTY {
                    px[0] = (v >> 16) as u8;
                    px[1] = (v >> 8) as u8;
                    px[2] = v as u8;
                    px[3] = 255;
                }
            });
    }
}

/// Ejecuta `f(capa, índice de punto)` sobre cada `step`-ésimo punto en todos los núcleos y pinta
/// los puntos más cercanos sobre `img`.
fn par_points(
    img: &mut Image,
    n: usize,
    step: usize,
    fill: usize,
    any_depth: bool,
    edl: f32,
    f: impl Fn(&Layer, usize) + Sync + Send,
) {
    use rayon::prelude::*;
    let step = step.max(1);
    let mut layer = Layer::new(img.w, img.h);
    (0..n / step)
        .into_par_iter()
        .with_min_len(8192)
        .for_each(|k| f(&layer, k * step));
    if fill > 0 {
        layer.fill_gaps(fill, any_depth);
    }
    if edl > 0.0 {
        layer.shade_edl(edl, 1);
    }
    layer.paint_into(img);
}

fn canvas(w: usize, h: usize, st: &Style) -> Image {
    if st.transparent {
        Image {
            w,
            h,
            rgba: vec![0; w * h * 4],
        }
    } else {
        Image::filled(w, h, st.background)
    }
}

/// La intensidad de cúpula de ojo de un estilo, apagada mientras la vista se mueve (adelgazada).
fn edl_of(st: &Style) -> f32 {
    if st.thin <= 1 { st.edl.max(0.0) } else { 0.0 }
}

/// Tamaño del punto en píxeles: al menos el elegido, y tan grande como parece el espaciado entre
/// puntos en pantalla (`px_per_unit` píxeles por unidad del mapa).
fn dot(st: &Style, px_per_unit: f64) -> i64 {
    scaled(st, unscaled_dot(st, px_per_unit))
}

/// Como [`dot`], sin el factor `dot_scale` (el 3D lo aplica después del tope).
fn unscaled_dot(st: &Style, px_per_unit: f64) -> i64 {
    let ratio = st.pixel_ratio.max(1);
    ((st.spacing * px_per_unit * 0.9).ceil() as i64).clamp((st.point_size.max(1) * ratio) as i64, (24 * ratio) as i64)
}

/// Un tamaño de punto multiplicado por el factor del estilo (`dot_scale`), en píxeles enteros y sin
/// bajar de uno: redondeado hacia arriba, para que un punto no desaparezca al reducirlo.
fn scaled(st: &Style, size: i64) -> i64 {
    ((size as f64 * f64::from(st.dot_scale)).ceil() as i64).clamp(1, (32 * st.pixel_ratio.max(1)) as i64)
}

/// El tamaño del punto en el 3D: la mitad del que da el cálculo, porque con el de la planta la nube
/// en perspectiva queda empastada. Con la nube diezmada no se reduce: los puntos están tan
/// separados que a la mitad dejarían ver el fondo entre ellos.
fn scaled3(st: &Style, size: i64, diezmada: bool) -> i64 {
    let k = if diezmada { 1.0 } else { 0.5 };
    ((size as f64 * f64::from(st.dot_scale) * k).ceil() as i64).clamp(1, (32 * st.pixel_ratio.max(1)) as i64)
}

/// Espaciado medio, en píxeles, a partir del cual la vista en planta toma los huecos por huecos de
/// muestreo.
const SPARSE_PX: f64 = 0.5;

/// El alcance mínimo del relleno, en píxeles, cuando un filtro deja huecos que sin él no habría.
const FILTERED_FILL: usize = 8;

/// Separación en pantalla, en píxeles, desde la que una nube con todos sus puntos se dibuja punto a
/// punto.
const POINTS_PX: f64 = 2.5;
/// Lado mínimo, en píxeles, de un punto dibujado así: uno solo no se ve.
const POINT_MIN: i64 = 3;

/// La vista en planta, con el punto más alto encima.
pub fn render_plan(s: &PointStore, v: &Plan, w: usize, h: usize, st: &Style) -> Image {
    let mut img = canvas(w, h, st);
    // Tan cerca, rellenar entre puntos los estira en barras que no están en el dato. Una muestra no
    // cuenta: sus huecos son de muestreo y se siguen cerrando
    let near = s.stride == 1 && st.spacing * v.scale >= POINTS_PX && s.airborne();
    let size = if near {
        dot(st, v.scale).max(POINT_MIN * st.pixel_ratio.max(1) as i64)
    } else {
        dot(st, v.scale)
    };
    // los huecos se cierran hasta el doble del espaciado de los puntos en pantalla (al menos 2
    // píxeles: el espaciado medio oculta las líneas de barrido y los solapes, donde los puntos
    // están lejos en una dirección), salvo que los puntos sean mucho más densos que los píxeles
    let gap_px = st.spacing * v.scale;
    let fill = if !near && st.fill && st.thin <= 1 && gap_px >= 0.3 && s.airborne() {
        // el espaciado medio oculta las partes finas (solapes de franjas, sombras): cuando los
        // puntos son más escasos que los píxeles el alcance es mayor, pues los huecos no son todos
        // del tamaño medio
        let k = if gap_px >= SPARSE_PX { 4.0 } else { 2.0 };
        (gap_px * k).ceil().clamp(2.0, 8.0) as usize
    } else {
        0
    };
    // el espaciado cuenta todos los puntos: al ocultar parte, el relleno se queda corto o se apaga.
    // Si lo que queda es la minoría, sus huecos dicen dónde no hay y se dejan
    let fill = if !near && st.fill && st.thin <= 1 && s.airborne() && st.filters_thin_out(s) {
        fill.max(FILTERED_FILL)
    } else {
        fill
    };
    par_points(
        &mut img,
        s.len(),
        st.thin.max(1),
        fill,
        gap_px >= SPARSE_PX,
        0.0,
        |l, i| {
            let px = ((f64::from(s.x[i]) + s.origin[0] - v.cx) * v.scale + w as f64 / 2.0).floor();
            let py =
                ((v.cy - (f64::from(s.y[i]) + s.origin[1])) * v.scale + h as f64 / 2.0).floor();
            if px < -size as f64
                || py < -size as f64
                || px >= (w as i64 + size) as f64
                || py >= (h as i64 + size) as f64
                || !st.visible(s, i)
            {
                return;
            }
            l.splat(px as i64, py as i64, -s.z[i], size, st.color(s, i), true);
        },
    );
    img
}

/// A perspective camera orbiting a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: [f64; 3],
    /// Rotación alrededor del eje vertical, en radianes (0: mirando al norte).
    pub yaw: f64,
    /// Elevación sobre el horizonte, en radianes.
    pub pitch: f64,
    pub dist: f64,
    pub exaggeration: f64,
}

impl Orbit {
    /// La vista que muestra lo que se cargó. Cuando los archivos están muy separados (una nube en
    /// Albacete y otra en Galicia) la caja que rodea a todos no mostraría ninguno, así que encuadra
    /// el primer archivo: los demás están a un clic (zoom a una capa).
    pub fn fit_scene(s: &PointStore) -> Self {
        let diag = |b: &[f64; 6]| ((b[3] - b[0]).hypot(b[4] - b[1])).max(1.0);
        let biggest = s.file_bounds.iter().map(diag).fold(0.0, f64::max);
        match s.file_bounds.first() {
            Some(first) if s.file_bounds.len() > 1 && diag(&s.bounds) > 4.0 * biggest => {
                Self::fit(*first)
            }
            _ => Self::fit(s.bounds),
        }
    }

    /// La vista que encuadra un área del mapa (x mínima, y mínima, x máxima, y máxima): las alturas
    /// son las de los archivos que la tocan, y se conservan la dirección y la exageración.
    pub fn fit_area(&self, s: &PointStore, b: [f64; 4]) -> Self {
        let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for f in &s.file_bounds {
            if f[0] <= b[2] && f[3] >= b[0] && f[1] <= b[3] && f[4] >= b[1] {
                zmin = zmin.min(f[2]);
                zmax = zmax.max(f[5]);
            }
        }
        if !zmin.is_finite() {
            (zmin, zmax) = (s.bounds[2], s.bounds[5]);
        }
        Self {
            yaw: self.yaw,
            pitch: self.pitch,
            exaggeration: self.exaggeration,
            ..Self::fit([b[0], b[1], zmin, b[2], b[3], zmax])
        }
    }

    pub fn fit(b: [f64; 6]) -> Self {
        let d = ((b[3] - b[0]).powi(2) + (b[4] - b[1]).powi(2) + (b[5] - b[2]).powi(2))
            .sqrt()
            .max(1.0);
        Self {
            target: [
                (b[0] + b[3]) / 2.0,
                (b[1] + b[4]) / 2.0,
                (b[2] + b[5]) / 2.0,
            ],
            yaw: 0.0,
            pitch: 0.6,
            dist: d * 1.1,
            exaggeration: 1.0,
        }
    }
}

/// Un [`Orbit`] listo para proyectar puntos en una vista: véase [`Orbit::projector`].
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    target: [f64; 3],
    ex: f64,
    dist: f64,
    sy: f64,
    cy: f64,
    sp: f64,
    cp: f64,
    f: f64,
    hw: f64,
    hh: f64,
}

impl Projector {
    /// Los doce números de la cámara, en el orden que lee [`Projector::from_array`]: así se guarda
    /// la cámara de una selección dibujada en la vista 3D.
    pub fn to_array(&self) -> [f64; 12] {
        [
            self.target[0],
            self.target[1],
            self.target[2],
            self.ex,
            self.dist,
            self.sy,
            self.cy,
            self.sp,
            self.cp,
            self.f,
            self.hw,
            self.hh,
        ]
    }

    pub fn from_array(a: [f64; 12]) -> Self {
        Self {
            target: [a[0], a[1], a[2]],
            ex: a[3],
            dist: a[4],
            sy: a[5],
            cy: a[6],
            sp: a[7],
            cp: a[8],
            f: a[9],
            hw: a[10],
            hh: a[11],
        }
    }

    /// Posición en píxeles y distancia al plano de la cámara de un punto del mapa, o `None` si está
    /// detrás.
    #[inline]
    pub fn apply(&self, p: [f64; 3]) -> Option<(f64, f64, f64)> {
        let (dx, dy, dz) = (
            p[0] - self.target[0],
            p[1] - self.target[1],
            (p[2] - self.target[2]) * self.ex,
        );
        let (x1, y1) = (dx * self.cy - dy * self.sy, dx * self.sy + dy * self.cy);
        let depth = y1 * self.cp - dz * self.sp + self.dist;
        if depth < 1e-3 {
            return None;
        }
        Some((
            x1 * self.f / depth + self.hw,
            -(y1 * self.sp + dz * self.cp) * self.f / depth + self.hh,
            depth,
        ))
    }
}

impl Orbit {
    /// Distancia focal en píxeles de una vista `w`×`h`.
    pub fn focal(w: usize, h: usize) -> f64 {
        h.min(w) as f64 * 1.1
    }

    /// Dónde cae un punto del mapa en una vista `w`×`h`, o `None` si está detrás de la cámara.
    pub fn project(&self, p: [f64; 3], w: usize, h: usize) -> Option<(f64, f64)> {
        self.projector(w, h).apply(p).map(|(x, y, _)| (x, y))
    }

    /// La cámara con su trigonometría ya hecha, para proyectar muchos puntos.
    pub fn projector(&self, w: usize, h: usize) -> Projector {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Projector {
            target: self.target,
            ex: self.exaggeration,
            dist: self.dist,
            sy,
            cy,
            sp,
            cp,
            f: Self::focal(w, h),
            hw: w as f64 / 2.0,
            hh: h as f64 / 2.0,
        }
    }

    /// La distancia de la cámara de vuelo a su objetivo: tan corta que el ojo y el objetivo casi
    /// coinciden, y girar alrededor del objetivo es girar la cabeza.
    pub const FLY_DIST: f64 = 0.5;

    /// Dónde está el ojo de la cámara, en coordenadas del mapa.
    pub fn eye(&self) -> [f64; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            self.target[0] - self.dist * cp * sy,
            self.target[1] - self.dist * cp * cy,
            self.target[2] + self.dist * sp / self.exaggeration.max(1e-6),
        ]
    }

    /// La cámara de vuelo: el ojo en `eye`, mirando según `yaw` y `pitch`. Es una `Orbit` con
    /// distancia corta, de modo que la proyección y la selección en 3D no cambian.
    pub fn fly_to(eye: [f64; 3], yaw: f64, pitch: f64) -> Self {
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        Self {
            target: [
                eye[0] + Self::FLY_DIST * cp * sy,
                eye[1] + Self::FLY_DIST * cp * cy,
                eye[2] - Self::FLY_DIST * sp,
            ],
            yaw,
            pitch,
            dist: Self::FLY_DIST,
            exaggeration: 1.0,
        }
    }

    /// Mueve el ojo `forward` metros hacia donde mira, `right` a su derecha y `up` en vertical.
    pub fn step(&mut self, forward: f64, right: f64, up: f64) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let f = [cp * sy, cp * cy, -sp];
        let r = [cy, -sy, 0.0];
        for k in 0..3 {
            self.target[k] += f[k] * forward + r[k] * right;
        }
        self.target[2] += up;
    }

    /// Acerca o aleja (`factor` < 1 acerca) fijando lo que hay bajo el píxel `(px, py)`: el objetivo
    /// se mueve hacia ese punto, así se llega a cualquier rincón de la escena y no solo al centro.
    /// Al acercarse, la distancia no baja de `floor`: a partir de ahí la cámara avanza por el rayo
    /// del cursor, que si no la rueda dejaría de hacer nada cuando el objetivo queda a pocos metros.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64, w: usize, h: usize, floor: f64) {
        let (cx, cy) = (px - w as f64 / 2.0, py - h as f64 / 2.0);
        if factor < 1.0 && self.dist <= floor * (1.0 + 1e-9) {
            let f = Self::focal(w, h);
            let (sy, cy_) = self.yaw.sin_cos();
            let (sp, cp) = self.pitch.sin_cos();
            // en coordenadas con la exageración aplicada: el rayo por el píxel
            let fwd = [cp * sy, cp * cy_, -sp];
            let right = [cy_, -sy, 0.0];
            let up = [sy * sp, cy_ * sp, cp];
            let mut d = [0.0; 3];
            for i in 0..3 {
                d[i] = fwd[i] + cx / f * right[i] - cy / f * up[i];
            }
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let step = floor * 25.0 * (1.0 - factor);
            let ex = self.exaggeration.max(1e-6);
            self.target[0] += d[0] / n * step;
            self.target[1] += d[1] / n * step;
            self.target[2] += d[2] / n * step / ex;
            return;
        }
        let k = 1.0 - factor;
        self.pan_px(-cx * k, -cy * k, w, h);
        let d = self.dist * factor;
        self.dist = if factor < 1.0 { d.max(floor) } else { d.max(0.02) };
    }

    /// Arrastra la escena `(dx, dy)` píxeles en el plano de la pantalla: lo que está a la distancia
    /// del objetivo sigue al cursor exactamente.
    pub fn pan_px(&mut self, dx: f64, dy: f64, w: usize, h: usize) {
        let k = self.dist / Self::focal(w, h);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let right = [cy, -sy, 0.0];
        let up = [sy * sp, cy * sp, cp / self.exaggeration.max(1e-6)];
        for i in 0..3 {
            self.target[i] += (-dx * right[i] + dy * up[i]) * k;
        }
    }
}

pub fn render_3d(s: &PointStore, o: &Orbit, w: usize, h: usize, st: &Style) -> Image {
    render_3d_with(s, st, None, o, w, h)
}

/// La vista 3D de `s` y de `over` (un almacén más denso de una parte de la misma nube, con su
/// propio estilo) en el mismo búfer de profundidad.
pub fn render_3d_with(
    s: &PointStore,
    st: &Style,
    over: Option<(&PointStore, &Style)>,
    o: &Orbit,
    w: usize,
    h: usize,
) -> Image {
    render_3d_surface(s, st, over, None, o, w, h)
}

/// Un ráster visto como superficie en 3D: alturas de `grid`, colores de `color` (un píxel por
/// celda, alfa 0 donde la celda está vacía).
#[derive(Clone, Copy)]
pub struct Surface<'a> {
    pub grid: &'a Grid,
    pub color: &'a Image,
    /// Máximo de cuadriláteros dibujados: la rejilla se adelgaza (una celda de cada n) para quedar
    /// por debajo.
    pub max_quads: usize,
    /// Ilumina el relieve (los colores no lo llevan ya).
    pub shade: bool,
}

impl Surface<'_> {
    /// Extensión como x mínima, y mínima, z mínima, x máxima, y máxima, z máxima.
    pub fn bounds(&self) -> [f64; 6] {
        let g = self.grid;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for v in g.data.iter().filter(|v| v.is_finite()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        if lo > hi {
            (lo, hi) = (0.0, 0.0);
        }
        [
            g.x0,
            g.y0,
            f64::from(lo),
            g.x0 + g.cols as f64 * g.cell,
            g.y0 + g.rows as f64 * g.cell,
            f64::from(hi),
        ]
    }

    /// Cada `step`-ésima celda es un vértice.
    fn step(&self) -> usize {
        let n = (self.grid.cols * self.grid.rows) as f64;
        (n / self.max_quads.max(1) as f64).sqrt().ceil().max(1.0) as usize
    }

    fn draw(&self, layer: &Layer, o: &Orbit) {
        use rayon::prelude::*;
        let g = self.grid;
        let step = self.step();
        if g.cols < step + 1 || g.rows < step + 1 || self.color.w != g.cols || self.color.h != g.rows
        {
            return;
        }
        let (nc, nr) = ((g.cols - 1) / step, (g.rows - 1) / step);
        let proj = o.projector(layer.w, layer.h);
        let (wf, hf) = (layer.w as f64, layer.h as f64);
        let span = step as f64 * g.cell;
        let ex = o.exaggeration;
        // luz desde el noroeste, a 45 grados de altura
        let l = [-0.5f64, 0.5, std::f64::consts::FRAC_1_SQRT_2];
        (0..nr).into_par_iter().for_each(|qr| {
            let (r0, r1) = (qr * step, qr * step + step);
            let row = |r: usize| -> Vec<Option<(f64, f64, f64)>> {
                (0..=nc)
                    .map(|qc| {
                        let c = qc * step;
                        let z = g.data[r * g.cols + c];
                        if !z.is_finite() {
                            return None;
                        }
                        let (x, y) = g.center(c, r);
                        proj.apply([x, y, f64::from(z)])
                    })
                    .collect()
            };
            let (a, b) = (row(r0), row(r1));
            for qc in 0..nc {
                let (Some(v00), Some(v10), Some(v01), Some(v11)) =
                    (a[qc], a[qc + 1], b[qc], b[qc + 1])
                else {
                    continue;
                };
                let (xmin, xmax) = (
                    v00.0.min(v10.0).min(v01.0).min(v11.0),
                    v00.0.max(v10.0).max(v01.0).max(v11.0),
                );
                let (ymin, ymax) = (
                    v00.1.min(v10.1).min(v01.1).min(v11.1),
                    v00.1.max(v10.1).max(v01.1).max(v11.1),
                );
                if xmax < 0.0 || ymax < 0.0 || xmin >= wf || ymin >= hf {
                    continue;
                }
                let (c0, rm) = (qc * step, r0 + step / 2);
                let px = self.color.rgba[(rm * g.cols + c0 + step / 2) * 4..][..4].to_vec();
                if px[3] == 0 {
                    continue;
                }
                let mut rgb = [px[0], px[1], px[2]];
                if self.shade {
                    let z = |r: usize, c: usize| f64::from(g.data[r * g.cols + c]);
                    let (z00, z10) = (z(r0, c0), z(r0, c0 + step));
                    let (z01, z11) = (z(r1, c0), z(r1, c0 + step));
                    let dzdx = (z10 + z11 - z00 - z01) / (2.0 * span) * ex;
                    let dzdn = (z00 + z10 - z01 - z11) / (2.0 * span) * ex;
                    let k = 1.0 / (dzdx * dzdx + dzdn * dzdn + 1.0).sqrt();
                    let dot = (-dzdx * l[0] - dzdn * l[1] + l[2]) * k;
                    let f = 0.35 + 0.65 * dot.clamp(0.0, 1.0);
                    for ch in &mut rgb {
                        *ch = (f64::from(*ch) * f).round().min(255.0) as u8;
                    }
                }
                layer.tri([v00, v10, v01], rgb);
                layer.tri([v10, v11, v01], rgb);
            }
        });
    }
}

/// [`render_3d_with`] con una superficie ráster bajo los puntos.
pub fn render_3d_surface(
    s: &PointStore,
    st: &Style,
    over: Option<(&PointStore, &Style)>,
    surface: Option<&Surface>,
    o: &Orbit,
    w: usize,
    h: usize,
) -> Image {
    use rayon::prelude::*;
    let mut img = canvas(w, h, st);
    let (sy, cy) = o.yaw.sin_cos();
    let (sp, cp) = o.pitch.sin_cos();
    let f = Orbit::focal(w, h);
    let mut layer = Layer::new(w, h);
    if let Some(sf) = surface {
        sf.draw(&layer, o);
    }
    let (mut gap_px, mut thin) = (0.0f64, 1);
    let airborne = s.airborne() || over.is_some_and(|(d, _)| d.airborne());
    let ratio = st.pixel_ratio.max(1);
    // una nube aérea es rala: de cerca sus puntos necesitan cubrir toda la separación entre ellos
    // (el espaciado del estilo supone el doble de densidad) y crecer más que los de un escáner
    // terrestre, o la superficie se abre en huecos
    let (cover, reach) = if airborne { (1.6, 3) } else { (1.0, 1) };
    for (s, st) in std::iter::once((s, st)).chain(over) {
        gap_px = gap_px.max(st.spacing * f / o.dist.max(1e-9));
        thin = thin.max(st.thin);
        let step = st.thin.max(1);
        (0..s.len() / step)
            .into_par_iter()
            .with_min_len(8192)
            .for_each(|k| {
                let i = k * step;
                if !st.visible(s, i) {
                    return;
                }
                let p = s.xyz(i);
                if let Some(w3) = st.window
                    && (p[0] < w3[0] || p[0] > w3[2] || p[1] < w3[1] || p[1] > w3[3])
                {
                    return;
                }
                if let Some(hl) = st.hole
                    && p[0] >= hl[0]
                    && p[0] <= hl[2]
                    && p[1] >= hl[1]
                    && p[1] <= hl[3]
                {
                    return;
                }
                let (dx, dy, dz) = (
                    p[0] - o.target[0],
                    p[1] - o.target[1],
                    (p[2] - o.target[2]) * o.exaggeration,
                );
                // giro alrededor de z y luego inclinación alrededor de x; la cámara se sitúa a
                // o.dist detrás de +y girado
                let (x1, y1) = (dx * cy - dy * sy, dx * sy + dy * cy);
                let depth_axis = y1 * cp - dz * sp + o.dist;
                let up = y1 * sp + dz * cp;
                if depth_axis < 1e-3 {
                    return;
                }
                let px = (x1 * f / depth_axis + w as f64 / 2.0).floor();
                let py = (-up * f / depth_axis + h as f64 / 2.0).floor();
                if px < 0.0 || py < 0.0 || px >= w as f64 || py >= h as f64 {
                    return;
                }
                // los puntos más cercanos parecen mayores: el tamaño sigue la perspectiva
                let natural = if s.lvl.is_empty() {
                    unscaled_dot(st, cover * f / depth_axis)
                } else {
                    // el tamaño del nivel del punto, no uno común a toda la nube
                    let sp = s.lvl_spacing0 / f64::from(1u32 << u32::from(s.lvl[i]).min(30));
                    ((sp * f / depth_axis * 0.9).ceil() as i64).clamp((st.point_size.max(1) * ratio) as i64, (24 * ratio) as i64)
                };
                // en una nube terrestre por niveles, al acercarse el espaciado de su nivel supera el
                // tope de «Punto máx.» y la nube se abre en huecos: aquí manda el espaciado, con un tope
                // de 6 px para que no se vea como baldosas
                layer.splat(
                    px as i64,
                    py as i64,
                    depth_axis as f32,
                    scaled3(
                        st,
                        natural.min(if !s.lvl.is_empty() && !airborne {
                            (6 * ratio) as i64
                        } else {
                            (st.max_dot3.max(st.point_size).max(1) * ratio * reach) as i64
                        }),
                        st.thin > 1 || s.stride > 1,
                    ),
                    st.color(s, i),
                    st.round_dots,
                );
            });
    }
    // como en la vista en planta: los huecos entre puntos se cierran hasta el doble de su espaciado
    // en pantalla
    if st.fill && thin <= 1 && gap_px >= 0.3 && airborne {
        // de cerca los huecos son mayores que los puntos y rellenarlos deja bloques rectangulares:
        // el relleno no pasa del ancho de un punto pequeño
        layer.fill_gaps((gap_px * 2.0).ceil().clamp(2.0, 4.0 * ratio as f64) as usize, false);
    }
    if edl_of(st) > 0.0 && thin <= 1 {
        layer.shade_edl(st.edl, ratio);
    }
    layer.paint_into(&mut img);
    img
}

/// Una rebanada de perfil: la franja de `width` unidades del mapa a lo largo de a→b.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileBox {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub width: f64,
}

impl ProfileBox {
    pub fn length(&self) -> f64 {
        ((self.b[0] - self.a[0]).powi(2) + (self.b[1] - self.a[1]).powi(2)).sqrt()
    }

    /// (distancia a lo largo, distancia a lo ancho) de un punto del mapa.
    pub fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let l = self.length().max(1e-9);
        let (ux, uy) = ((self.b[0] - self.a[0]) / l, (self.b[1] - self.a[1]) / l);
        let (dx, dy) = (x - self.a[0], y - self.a[1]);
        (dx * ux + dy * uy, -dx * uy + dy * ux)
    }

    /// La misma caja con otro largo, manteniendo el centro y la orientación.
    pub fn with_length(&self, len: f64) -> Self {
        let l = self.length().max(1e-9);
        let (ux, uy) = ((self.b[0] - self.a[0]) / l, (self.b[1] - self.a[1]) / l);
        let (cx, cy) = ((self.a[0] + self.b[0]) / 2.0, (self.a[1] + self.b[1]) / 2.0);
        let h = len.max(1e-6) / 2.0;
        Self {
            a: [cx - ux * h, cy - uy * h],
            b: [cx + ux * h, cy + uy * h],
            width: self.width,
        }
    }

    /// Mueve la caja a lo ancho de sí misma (positivo: a la izquierda de a→b).
    pub fn shifted(&self, d: f64) -> Self {
        let l = self.length().max(1e-9);
        let (nx, ny) = (
            -(self.b[1] - self.a[1]) / l * d,
            (self.b[0] - self.a[0]) / l * d,
        );
        Self {
            a: [self.a[0] + nx, self.a[1] + ny],
            b: [self.b[0] + nx, self.b[1] + ny],
            width: self.width,
        }
    }
}

/// El largo de una polilínea.
pub fn axis_length(axis: &[[f64; 2]]) -> f64 {
    axis.windows(2)
        .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
        .sum()
}

/// La caja de perfil de la estación `s` (metros desde el principio, limitada al eje) de un eje
/// curvo: centrada en el eje, perpendicular a su dirección en ese punto, de `length` de largo (a
/// través del eje) y `width` de ancho (a lo largo del eje). Avanzar por el eje es [`ProfileBox::shifted`]
/// con distancia positiva: el sentido a→b deja a su izquierda el sentido del eje. Devuelve también la
/// estación usada.
pub fn axis_section(axis: &[[f64; 2]], s: f64, length: f64, width: f64) -> Option<(ProfileBox, f64)> {
    let total = axis_length(axis);
    if axis.len() < 2 || total <= 0.0 {
        return None;
    }
    let s = s.clamp(0.0, total);
    let mut left = s;
    let mut seg = axis.windows(2).filter(|w| w[0] != w[1]).peekable();
    while let Some(w) = seg.next() {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= l || seg.peek().is_none() {
            let t = (left / l).min(1.0);
            let p = [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])];
            let (tx, ty) = ((w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l);
            // a→b a la derecha del eje, de modo que el eje queda a su izquierda
            let (dx, dy) = (ty * length / 2.0, -tx * length / 2.0);
            return Some((
                ProfileBox {
                    a: [p[0] - dx, p[1] - dy],
                    b: [p[0] + dx, p[1] + dy],
                    width,
                },
                s,
            ));
        }
        left -= l;
    }
    None
}

/// El perfil: distancia a lo largo en el eje horizontal, elevación en el vertical. Devuelve la
/// imagen y el rango de elevación mostrado. `extra` es un rango de elevación (p. ej. el de un
/// modelo del terreno dibujado sobre el perfil) que el eje vertical también debe cubrir.
pub fn render_profile(
    s: &PointStore,
    bx: &ProfileBox,
    w: usize,
    h: usize,
    st: &Style,
    extra: Option<(f64, f64)>,
) -> (Image, f64, f64, usize) {
    use rayon::prelude::*;
    let mut img = Image::filled(w, h, st.background);
    let len = bx.length().max(1e-9);
    let half = bx.width / 2.0;
    let inside: Vec<(usize, f64, f64, f64)> = (0..s.len())
        .into_par_iter()
        .filter_map(|i| {
            let p = s.xyz(i);
            let (u, t) = bx.local(p[0], p[1]);
            (u >= 0.0 && u <= len && t.abs() <= half && st.visible(s, i)).then_some((
                i,
                u,
                p[2],
                t.abs(),
            ))
        })
        .collect();
    if inside.is_empty() && extra.is_none() {
        return (img, 0.0, 1.0, 0);
    }
    let n_inside = inside.len();
    let (zlo, zhi) = inside
        .par_iter()
        .fold(
            || (f64::INFINITY, f64::NEG_INFINITY),
            |a, p| (a.0.min(p.2), a.1.max(p.2)),
        )
        .reduce(
            || (f64::INFINITY, f64::NEG_INFINITY),
            |a, b| (a.0.min(b.0), a.1.max(b.1)),
        );
    let (zlo, zhi) = extra.map_or((zlo, zhi), |e| (zlo.min(e.0), zhi.max(e.1)));
    let pad = (zhi - zlo).max(1.0) * 0.05;
    let (zlo, zhi) = (zlo - pad, zhi + pad);
    // escala igual en ambos ejes, centrado
    let k = (w as f64 / len).min(h as f64 / (zhi - zlo));
    let (ox, oy) = (
        (w as f64 - len * k) / 2.0,
        (h as f64 - (zhi - zlo) * k) / 2.0,
    );
    let size = (st.profile_size as i64).clamp(1, 24);
    let layer = Layer::new(w, h);
    inside.into_par_iter().for_each(|(i, u, z, t)| {
        let px = (ox + u * k).floor() as i64;
        let py = (h as f64 - oy - (z - zlo) * k).floor() as i64;
        layer.splat(px, py, t as f32, size, st.color(s, i), true);
    });
    layer.paint_into(&mut img);
    (img, zlo, zhi, n_inside)
}

/// Índice del punto más cercano a `(x, y)` en planta, a menos de `tol` unidades del mapa, el más
/// alto primero entre los que están casi igual de cerca. Busca en todos los núcleos.
pub fn nearest_point(s: &PointStore, st: &Style, x: f64, y: f64, tol: f64) -> Option<usize> {
    use rayon::prelude::*;
    let dist = |i: usize| {
        let p = s.xyz(i);
        (p[0] - x).hypot(p[1] - y)
    };
    let dmin = (0..s.len())
        .into_par_iter()
        .filter(|&i| st.visible(s, i))
        .map(dist)
        .filter(|d| *d <= tol)
        .reduce(|| f64::INFINITY, f64::min);
    if !dmin.is_finite() {
        return None;
    }
    // entre los casi igual de cerca, el más alto; a igualdad, el de índice menor
    (0..s.len())
        .into_par_iter()
        .filter(|&i| st.visible(s, i) && dist(i) <= dmin + tol * 0.2)
        .map(|i| (i, s.z[i]))
        .reduce_with(|a, b| {
            if b.1 > a.1 || (b.1 == a.1 && b.0 < a.0) {
                b
            } else {
                a
            }
        })
        .map(|b| b.0)
}

/// El menor de dos candidatos `(índice, clave)`: la clave más pequeña, y a igualdad el índice menor.
fn lesser(a: (usize, [f64; 3]), b: (usize, [f64; 3])) -> (usize, [f64; 3]) {
    for k in 0..3 {
        if b.1[k] < a.1[k] {
            return b;
        }
        if b.1[k] > a.1[k] {
            return a;
        }
    }
    if b.0 < a.0 { b } else { a }
}

/// El punto del perfil más cercano a un píxel `(px, py)` de la imagen de `render_profile` (de `w` por
/// `h` píxeles y con el rango de elevación `zlo`–`zhi` que devolvió), a menos de `tol` píxeles. Usa la
/// misma transformación que `render_profile`. A igual distancia, el más cercano al eje de la caja.
pub fn nearest_in_profile(
    s: &PointStore,
    st: &Style,
    bx: &ProfileBox,
    size: (usize, usize),
    z_range: (f64, f64),
    pixel: (f64, f64),
    tol: f64,
) -> Option<usize> {
    use rayon::prelude::*;
    let ((w, h), (zlo, zhi), (px, py)) = (size, z_range, pixel);
    let len = bx.length().max(1e-9);
    let half = bx.width / 2.0;
    let k = (w as f64 / len).min(h as f64 / (zhi - zlo).max(1e-12));
    let (ox, oy) = (
        (w as f64 - len * k) / 2.0,
        (h as f64 - (zhi - zlo) * k) / 2.0,
    );
    (0..s.len())
        .into_par_iter()
        .filter_map(|i| {
            let p = s.xyz(i);
            let (u, t) = bx.local(p[0], p[1]);
            if u < 0.0 || u > len || t.abs() > half || !st.visible(s, i) {
                return None;
            }
            let (qx, qy) = (ox + u * k, h as f64 - oy - (p[2] - zlo) * k);
            let d = (qx - px).hypot(qy - py);
            (d <= tol).then_some((i, [d, t.abs(), 0.0]))
        })
        .reduce_with(lesser)
        .map(|b| b.0)
}

/// El punto más cercano a la cámara entre los que caen a menos de `tol` píxeles de `(px, py)` en una
/// vista 3D con la cámara `cam`: lo que el usuario ve delante.
pub fn nearest_in_view(
    s: &PointStore,
    st: &Style,
    cam: &Projector,
    pixel: (f64, f64),
    tol: f64,
) -> Option<usize> {
    use rayon::prelude::*;
    let (px, py) = pixel;
    (0..s.len())
        .into_par_iter()
        .filter_map(|i| {
            if !st.visible(s, i) {
                return None;
            }
            let (x, y, depth) = cam.apply(s.xyz(i))?;
            let d = (x - px).hypot(y - py);
            (d <= tol).then_some((i, [depth, d, 0.0]))
        })
        .reduce_with(lesser)
        .map(|b| b.0)
}

/// Puntos por unidad del mapa cuadrada dentro del rectángulo `[x0, y0, x1, y1]`: (puntos, área,
/// densidad) como los cuenta el almacén, reescalados por el diezmado.
pub fn density(s: &PointStore, st: &Style, r: [f64; 4]) -> (u64, f64, f64) {
    let n = (0..s.len())
        .filter(|&i| {
            let p = s.xyz(i);
            p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3] && st.visible(s, i)
        })
        .count() as u64
        * s.stride;
    let area = (r[2] - r[0]).abs() * (r[3] - r[1]).abs();
    (n, area, if area > 0.0 { n as f64 / area } else { 0.0 })
}

/// Una rejilla de superficie a partir de los puntos cuya clase está en `classes`: el TIN de esos
/// puntos, rasterizado a unas `cells` celdas a lo largo del lado más largo.
pub fn surface(s: &PointStore, classes: ClassSet, cells: usize) -> Result<Grid> {
    let b = s.bounds;
    let cell = ((b[3] - b[0]).max(b[4] - b[1]) / cells.max(16) as f64).max(1e-6);
    let mut g = Grid::covering([b[0], b[1], b[3], b[4]], cell)?;
    let pts: Vec<[f64; 3]> = (0..s.len())
        .filter(|&i| classes.contains(s.class[i]))
        .map(|i| s.xyz(i))
        .collect();
    crate::tin::rasterize_with(&pts, &mut g, cell * 60.0, crate::tin::Thin::Nearest);
    Ok(g)
}

/// La superficie sombreada desde una dirección y coloreada por elevación, gris o gris sin
/// intensidad: píxeles RGBA a la resolución de la rejilla más un indicador por modo de color.
pub fn shade(g: &Grid, st: &Style, azimuth_deg: f64, altitude_deg: f64, tint: bool) -> Image {
    let mut img = Image {
        w: g.cols,
        h: g.rows,
        rgba: vec![0; g.cols * g.rows * 4],
    };
    let (az, alt) = (azimuth_deg.to_radians(), altitude_deg.to_radians());
    let l = [az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin()];
    let at = |c: isize, r: isize| -> f32 {
        let (c, r) = (
            c.clamp(0, g.cols as isize - 1) as usize,
            r.clamp(0, g.rows as isize - 1) as usize,
        );
        g.data[r * g.cols + c]
    };
    for r in 0..g.rows {
        for c in 0..g.cols {
            let z = g.data[r * g.cols + c];
            if z.is_nan() {
                continue;
            }
            let (ci, ri) = (c as isize, r as isize);
            let (dzdx, dzdy) = (
                f64::from(at(ci + 1, ri) - at(ci - 1, ri)) / (2.0 * g.cell),
                f64::from(at(ci, ri - 1) - at(ci, ri + 1)) / (2.0 * g.cell),
            );
            let n = {
                let m = (dzdx * dzdx + dzdy * dzdy + 1.0).sqrt();
                [-dzdx / m, -dzdy / m, 1.0 / m]
            };
            let lam = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).clamp(0.0, 1.0);
            let base = if tint {
                ramp_for(
                    ((f64::from(z) - st.zmin) / (st.zmax - st.zmin).max(1e-9)) as f32,
                    st.color_by,
                )
            } else {
                [255, 255, 255]
            };
            let k = (0.25 + 0.75 * lam) as f32;
            let i = (r * g.cols + c) * 4;
            for (q, b) in base.iter().enumerate() {
                img.rgba[i + q] = (f32::from(*b) * k) as u8;
            }
            img.rgba[i + 3] = 255;
        }
    }
    img
}

/// Segmentos de curvas de nivel `(x1, y1, x2, y2, nivel)` de la rejilla cada `interval`.
pub fn contours(g: &Grid, interval: f64) -> Vec<[f64; 5]> {
    let mut out = Vec::new();
    if !(interval > 0.0) || g.cols < 2 || g.rows < 2 {
        return out;
    }
    // Un intervalo diminuto sobre una superficie alta produciría millones de segmentos: se
    // engruesa.
    let (zlo, zhi) = g
        .data
        .iter()
        .filter(|v| !v.is_nan())
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    if !zlo.is_finite() {
        return out;
    }
    let interval = interval.max(f64::from(zhi - zlo) / 1000.0);
    if interval <= 0.0 {
        return out;
    }
    for r in 0..g.rows - 1 {
        for c in 0..g.cols - 1 {
            let q = [
                g.data[r * g.cols + c],
                g.data[r * g.cols + c + 1],
                g.data[(r + 1) * g.cols + c + 1],
                g.data[(r + 1) * g.cols + c],
            ];
            if q.iter().any(|v| v.is_nan()) {
                continue;
            }
            let (lo, hi) = (
                q.iter().copied().fold(f32::INFINITY, f32::min),
                q.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            );
            let first = (f64::from(lo) / interval).ceil() as i64;
            let last = (f64::from(hi) / interval).floor() as i64;
            for k in first..=last {
                let level = k as f64 * interval;
                let (x0, y0) = g.center(c, r);
                // esquinas: 0 (x0,y0) 1 (x0+celda,y0) 2 (x0+celda,y0-celda) 3 (x0,y0-celda)
                let pos = [
                    (x0, y0),
                    (x0 + g.cell, y0),
                    (x0 + g.cell, y0 - g.cell),
                    (x0, y0 - g.cell),
                ];
                let mut pts = Vec::new();
                for e in 0..4 {
                    let (a, b) = (e, (e + 1) % 4);
                    let (va, vb) = (f64::from(q[a]), f64::from(q[b]));
                    if (va < level) != (vb < level) {
                        let t = (level - va) / (vb - va);
                        pts.push((
                            pos[a].0 + (pos[b].0 - pos[a].0) * t,
                            pos[a].1 + (pos[b].1 - pos[a].1) * t,
                        ));
                    }
                }
                if pts.len() >= 2 {
                    out.push([pts[0].0, pts[0].1, pts[1].0, pts[1].1, level]);
                    if pts.len() == 4 {
                        out.push([pts[2].0, pts[2].1, pts[3].0, pts[3].1, level]);
                    }
                }
            }
        }
    }
    out
}

/// Dibuja una rejilla (un MDT, un CHM o cualquier ráster) como una imagen con la rampa de
/// elevación.
pub fn raster_image(g: &Grid, st: &Style) -> Image {
    let mut img = Image {
        w: g.cols,
        h: g.rows,
        rgba: vec![0; g.cols * g.rows * 4],
    };
    for (i, v) in g.data.iter().enumerate() {
        if !v.is_nan() {
            let t = ((f64::from(*v) - st.zmin) / (st.zmax - st.zmin).max(1e-9)) as f32;
            let c = if st.color_by == ColorBy::Intensity {
                let g = (t.clamp(0.0, 1.0) * 255.0) as u8;
                [g, g, g]
            } else {
                ramp_for(t, st.color_by)
            };
            img.rgba[i * 4..i * 4 + 3].copy_from_slice(&c);
            img.rgba[i * 4 + 3] = 255;
        }
    }
    img
}

/// Lo que guarda una capa vectorial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeomKind {
    #[default]
    Point,
    Line,
    Polygon,
}

/// Un elemento de una capa vectorial: sus partes (líneas, anillos de polígonos o un solo punto).
#[derive(Clone, Debug, Default)]
pub struct Feature {
    pub parts: Vec<Vec<[f64; 2]>>,
}

/// Un shapefile leído para mostrarlo: geometría más tabla de atributos.
#[derive(Clone, Debug, Default)]
pub struct VectorData {
    pub features: Vec<Feature>,
    pub polygons: bool,
    pub points: bool,
    pub fields: Vec<String>,
    /// El tipo que se dio a cada campo (mismo orden que `fields`); un campo más allá del final no
    /// tiene ninguno declarado y se tipifica por sus valores (véase [`VectorData::field_type`]).
    pub types: Vec<crate::fieldtype::FieldType>,
    /// Por elemento, por campo: el valor como texto y como número (NaN cuando no lo es).
    pub text: Vec<Vec<String>>,
    pub num: Vec<Vec<f64>>,
    /// min x, min y, max x, max y.
    pub bounds: [f64; 4],
}

impl VectorData {
    /// El tipo del campo `c`: el declarado o, si no, lo que digan sus valores.
    pub fn field_type(&self, c: usize) -> crate::fieldtype::FieldType {
        self.types.get(c).copied().unwrap_or_else(|| {
            crate::fieldtype::FieldType::infer(
                self.text.iter().map(|r| r.get(c).map_or("", String::as_str)),
            )
        })
    }

    /// Declara el tipo de cada campo (incluidos los inferidos hasta ahora), de modo que se conserve
    /// al añadir o quitar un campo.
    pub fn fix_types(&mut self) {
        self.types = (0..self.fields.len()).map(|c| self.field_type(c)).collect();
    }

    /// Añade un campo vacío de un tipo; cada elemento recibe un valor vacío. Devuelve su índice.
    pub fn add_field(&mut self, name: &str, ty: crate::fieldtype::FieldType) -> usize {
        self.fix_types();
        self.fields.push(name.to_string());
        self.types.push(ty);
        for r in &mut self.text {
            r.push(String::new());
        }
        for r in &mut self.num {
            r.push(f64::NAN);
        }
        self.fields.len() - 1
    }

    /// Quita el campo `c` y su columna en todas las filas. Devuelve `false` si no existe.
    pub fn remove_field(&mut self, c: usize) -> bool {
        if c >= self.fields.len() {
            return false;
        }
        self.fix_types();
        self.fields.remove(c);
        self.types.remove(c);
        for r in &mut self.text {
            if c < r.len() {
                r.remove(c);
            }
        }
        for r in &mut self.num {
            if c < r.len() {
                r.remove(c);
            }
        }
        true
    }

    /// Cambia el nombre del campo `c`. El nombre se recorta de espacios y no puede estar vacío ni
    /// repetir el de otro campo (sin distinguir mayúsculas); los valores y el tipo no cambian.
    pub fn rename_field(&mut self, c: usize, name: &str) -> std::result::Result<(), String> {
        let name = name.trim();
        if c >= self.fields.len() {
            return Err("el campo no existe".into());
        }
        if name.is_empty() {
            return Err("el nombre del campo no puede estar vacío".into());
        }
        if self.fields.iter().enumerate().any(|(k, f)| k != c && f.trim().eq_ignore_ascii_case(name)) {
            return Err(format!("ya hay un campo llamado «{name}»"));
        }
        self.fields[c] = name.to_string();
        Ok(())
    }

    /// Fija un valor comprobándolo contra el tipo de su campo: se guardan el texto canónico y el
    /// número. Si hay un error no cambia nada y el mensaje dice qué se esperaba.
    pub fn set_value(&mut self, row: usize, col: usize, raw: &str) -> std::result::Result<(), String> {
        let ty = self.field_type(col);
        let (t, n) = ty.parse(raw)?;
        // el texto y los enlaces conservan un número cuando lo parecen (símbolos graduados,
        // ordenación)
        let n = if n.is_nan() && !ty.is_numeric() && ty == crate::fieldtype::FieldType::Text {
            t.trim().parse().unwrap_or(f64::NAN)
        } else {
            n
        };
        if let Some(r) = self.text.get_mut(row)
            && let Some(c) = r.get_mut(col)
        {
            *c = t;
        }
        if let Some(r) = self.num.get_mut(row)
            && let Some(c) = r.get_mut(col)
        {
            *c = n;
        }
        Ok(())
    }
}

/// El archivo junto a un shapefile que dice cuáles de sus campos de texto son hipervínculos.
pub fn types_sidecar(path: &Path) -> std::path::PathBuf {
    let stem = path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    path.with_file_name(format!("{stem}_tipos.txt"))
}

/// Lee una tabla sin geometría (CSV, TSV con cualquier separador habitual o la primera hoja de un
/// `.xlsx`) como una capa de puntos situados en el origen: así la tabla, las consultas, las
/// selecciones y los gráficos funcionan igual que con cualquier capa. Cada columna tiene el tipo
/// que dicen sus valores; una columna de números con coma decimal («12,5») es numérica.
pub fn read_table(path: &Path) -> Result<VectorData> {
    use crate::fieldtype::FieldType;
    let t = crate::aba::Table::read(path)?;
    let n = t.len();
    let mut d = VectorData {
        points: true,
        bounds: [0.0, 0.0, 0.0, 0.0],
        ..VectorData::default()
    };
    d.features = vec![Feature { parts: vec![vec![[0.0, 0.0]]] }; n];
    d.text = vec![Vec::new(); n];
    d.num = vec![Vec::new(); n];
    for (c, name) in t.names.iter().enumerate() {
        // los números con coma decimal pasan a punto antes de tipificar la columna
        let comma = (0..n).any(|r| t.text(r, c).contains(','));
        let values: Vec<String> = (0..n)
            .map(|r| {
                let v = t.text(r, c).trim();
                if comma && v.replace(',', ".").parse::<f64>().is_ok_and(f64::is_finite) {
                    v.replace(',', ".")
                } else {
                    v.to_string()
                }
            })
            .collect();
        let ty = FieldType::infer(values.iter().map(String::as_str));
        let col = d.add_field(name, ty);
        for (r, v) in values.iter().enumerate() {
            if d.set_value(r, col, v).is_err() {
                // un valor que no encaja en el tipo de su columna queda vacío
                let _ = d.set_value(r, col, "");
            }
        }
    }
    Ok(d)
}

/// Lee un shapefile con sus atributos.
pub fn read_vector(path: &Path) -> Result<VectorData> {
    if let Some((file, table)) = crate::paths::gpkg_table(path) {
        return crate::gpkg::read_vector(&file, Some(&table));
    }
    crate::check_vector_format(path)?;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("geojson") || e.eq_ignore_ascii_case("json"))
    {
        return crate::geojson::read_vector(path).map(|r| r.0);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kml") || e.eq_ignore_ascii_case("kmz"))
    {
        return crate::kml::read_vector(path).map(|r| r.0);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gml"))
    {
        return crate::gml::read_vector(path).map(|r| r.0);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gpkg"))
    {
        return crate::gpkg::read_layer(path, None).map(|l| crate::geojson::vector_of(l).0);
    }
    match crate::vector::lower_ext(path).as_str() {
        "gpx" => return crate::gpx::read_vector(path).map(|r| r.0),
        "fgb" => return crate::fgb::read_vector(path).map(|r| r.0),
        "dxf" => return crate::dxf::read_vector(path).map(|r| r.0),
        "parquet" | "geoparquet" => return crate::parquet::read_vector(path).map(|r| r.0),
        _ => {}
    }
    use shapefile::Shape;
    use shapefile::dbase::FieldValue;
    let mut rd =
        shapefile::ShapeReader::from_path(path).map_err(|e| Error::Format(e.to_string()))?;
    let mut v = VectorData {
        bounds: [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        ..VectorData::default()
    };
    for shape in rd.iter_shapes() {
        let shape = shape.map_err(|e| Error::Format(e.to_string()))?;
        let is_polygon = matches!(shape, Shape::Polygon(_) | Shape::PolygonZ(_) | Shape::PolygonM(_));
        let parts: Vec<Vec<[f64; 2]>> = match shape {
            Shape::Point(p) => vec![vec![[p.x, p.y]]],
            Shape::PointZ(p) => vec![vec![[p.x, p.y]]],
            Shape::PointM(p) => vec![vec![[p.x, p.y]]],
            Shape::Polyline(p) => p
                .parts()
                .iter()
                .map(|l| l.iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::PolylineZ(p) => p
                .parts()
                .iter()
                .map(|l| l.iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::PolylineM(p) => p
                .parts()
                .iter()
                .map(|l| l.iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::Polygon(p) => p
                .rings()
                .iter()
                .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::PolygonZ(p) => p
                .rings()
                .iter()
                .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::PolygonM(p) => p
                .rings()
                .iter()
                .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect())
                .collect(),
            Shape::NullShape => Vec::new(),
            _ => Vec::new(),
        };
        v.points |= parts.len() == 1 && parts[0].len() == 1;
        // por el tipo de la forma: una línea que se cierra sobre sí misma no es un polígono
        v.polygons |= is_polygon;
        for q in parts.iter().flatten() {
            v.bounds = [
                v.bounds[0].min(q[0]),
                v.bounds[1].min(q[1]),
                v.bounds[2].max(q[0]),
                v.bounds[3].max(q[1]),
            ];
        }
        v.features.push(Feature { parts });
    }
    // la tabla de atributos, cuando la hay
    if let Ok(mut dbf) = crate::dbfenc::reader(&path.with_extension("dbf")) {
        v.fields = dbf.fields().iter().map(|f| f.name().to_string()).collect();
        {
            use crate::fieldtype::FieldType;
            use shapefile::dbase::FieldType as Dbf;
            v.types = dbf
                .fields()
                .iter()
                .map(|f| match f.field_type() {
                    Dbf::Character | Dbf::Memo => FieldType::Text,
                    // entero o decimal: lo deciden los valores, abajo
                    Dbf::Numeric | Dbf::Float | Dbf::Double | Dbf::Currency => FieldType::Real,
                    Dbf::Integer => FieldType::Integer,
                    Dbf::Logical => FieldType::Bool,
                    Dbf::Date | Dbf::DateTime => FieldType::Date,
                })
                .collect();
        }
        if let Ok(records) = dbf.read() {
            for rec in records {
                let mut text = Vec::new();
                let mut num = Vec::new();
                for f in &v.fields {
                    let (t, n) = match rec.get(f) {
                        Some(FieldValue::Numeric(Some(x))) => (format!("{x}"), *x),
                        Some(FieldValue::Float(Some(x))) => (format!("{x}"), f64::from(*x)),
                        Some(FieldValue::Double(x)) => (format!("{x}"), *x),
                        Some(FieldValue::Integer(x)) => (format!("{x}"), f64::from(*x)),
                        Some(FieldValue::Character(Some(t))) => {
                            (t.trim().to_string(), t.trim().parse().unwrap_or(f64::NAN))
                        }
                        Some(FieldValue::Date(Some(d))) => {
                            let days = crate::fieldtype::days_from_civil(
                                i64::from(d.year()),
                                i64::from(d.month()),
                                i64::from(d.day()),
                            ) as f64;
                            (crate::fieldtype::format_date(days), days)
                        }
                        Some(FieldValue::Logical(Some(b))) => {
                            (if *b { "Sí" } else { "No" }.to_string(), f64::from(u8::from(*b)))
                        }
                        _ => (String::new(), f64::NAN),
                    };
                    text.push(t);
                    num.push(n);
                }
                v.text.push(text);
                v.num.push(num);
            }
        }
        if let Ok(t) = std::fs::read_to_string(types_sidecar(path))
            && t.lines().next().is_some_and(|l| l.trim() == "hipervinculo")
        {
            for name in t.lines().skip(1) {
                if let Some(c) = v.fields.iter().position(|f| f == name.trim())
                    && v.types[c] == crate::fieldtype::FieldType::Text
                {
                    v.types[c] = crate::fieldtype::FieldType::Link;
                }
            }
        }
        for c in 0..v.types.len() {
            if v.types[c] == crate::fieldtype::FieldType::Real {
                v.types[c] = crate::fieldtype::FieldType::infer(
                    v.text.iter().map(|r| r.get(c).map_or("", String::as_str)),
                );
                if v.types[c] == crate::fieldtype::FieldType::Text {
                    v.types[c] = crate::fieldtype::FieldType::Real;
                }
            }
        }
    }
    Ok(v)
}

/// Vértices de las formas de un shapefile (líneas, anillos de polígonos y puntos), para dibujarlos
/// sobre la nube.
pub fn read_overlay(path: &Path) -> Result<Vec<Vec<[f64; 2]>>> {
    use shapefile::Shape;
    let mut rd =
        shapefile::ShapeReader::from_path(path).map_err(|e| Error::Format(e.to_string()))?;
    let mut out = Vec::new();
    for shape in rd.iter_shapes() {
        let shape = shape.map_err(|e| Error::Format(e.to_string()))?;
        match shape {
            Shape::Point(p) => out.push(vec![[p.x, p.y]]),
            Shape::PointZ(p) => out.push(vec![[p.x, p.y]]),
            Shape::PointM(p) => out.push(vec![[p.x, p.y]]),
            Shape::Polyline(p) => out.extend(
                p.parts()
                    .iter()
                    .map(|l| l.iter().map(|q| [q.x, q.y]).collect()),
            ),
            Shape::PolylineZ(p) => out.extend(
                p.parts()
                    .iter()
                    .map(|l| l.iter().map(|q| [q.x, q.y]).collect()),
            ),
            Shape::PolylineM(p) => out.extend(
                p.parts()
                    .iter()
                    .map(|l| l.iter().map(|q| [q.x, q.y]).collect()),
            ),
            Shape::Polygon(p) => out.extend(
                p.rings()
                    .iter()
                    .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect()),
            ),
            Shape::PolygonZ(p) => out.extend(
                p.rings()
                    .iter()
                    .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect()),
            ),
            Shape::PolygonM(p) => out.extend(
                p.rings()
                    .iter()
                    .map(|l| l.points().iter().map(|q| [q.x, q.y]).collect()),
            ),
            _ => {}
        }
    }
    Ok(out)
}

/// Pinta una superficie sombreada (de [`shade`]) en una ventana de la vista en planta, bajo lo que
/// se dibuje a continuación; los píxeles fuera de la superficie conservan `img`.
pub fn paint_surface(img: &mut Image, g: &Grid, shaded: &Image, v: &Plan) {
    let (w, h) = (img.w, img.h);
    for py in 0..h {
        for px in 0..w {
            let (x, y) = v.to_map(px as f64 + 0.5, py as f64 + 0.5, w, h);
            let (c, r) = (((x - g.x0) / g.cell).floor(), ((y - g.y0) / g.cell).floor());
            if c < 0.0 || r < 0.0 || c >= g.cols as f64 || r >= g.rows as f64 {
                continue;
            }
            let k = (g.rows - 1 - r as usize) * g.cols + c as usize;
            if shaded.rgba[k * 4 + 3] != 0 {
                let o = (py * w + px) * 4;
                img.rgba[o..o + 3].copy_from_slice(&shaded.rgba[k * 4..k * 4 + 3]);
            }
        }
    }
}

/// Dibuja segmentos de curvas de nivel de [`contours`] sobre una vista en planta; cada nivel
/// `index`-ésimo más grueso.
pub fn paint_contours(img: &mut Image, segs: &[[f64; 5]], v: &Plan, color: [u8; 3]) {
    let (w, h) = (img.w, img.h);
    for s in segs {
        let a = v.to_screen(s[0], s[1], w, h);
        let b = v.to_screen(s[2], s[3], w, h);
        draw_line(img, a, b, color);
    }
}

pub fn draw_line(img: &mut Image, a: (f64, f64), b: (f64, f64), c: [u8; 3]) {
    let (mut x0, mut y0, x1, y1) = (
        a.0.round() as i64,
        a.1.round() as i64,
        b.0.round() as i64,
        b.1.round() as i64,
    );
    if (x0 - x1).abs() + (y0 - y1).abs() > 20_000 {
        return;
    }
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    loop {
        img.set(x0, y0, c);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_set_holds_every_id_and_shifts_across_words() {
        let mut s = FileSet::ALL;
        s.set(70, false);
        s.set(200, false);
        assert!(!s.contains(70) && !s.contains(200) && s.contains(69) && s.contains(300));
        s.toggle(70);
        assert!(s.contains(70));
        s.insert_front();
        assert!(s.contains(0) && s.contains(1) && !s.contains(201) && s.contains(200));
        s.remove(1);
        assert!(!s.contains(200) && s.contains(201));
        let mut t = FileSet::only(64);
        t.remove(63);
        assert!(t.contains(63) && !t.contains(64));
        t.remove(0);
        assert!(t.contains(62) && !t.contains(63));
        assert_eq!(FileSet::only(3), FileSet::from_bits(0b1000));
    }

    #[test]
    fn axis_sections_follow_the_bends() {
        let axis = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert!((axis_length(&axis) - 20.0).abs() < 1e-9);
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
        let (bx, s) = axis_section(&axis, 5.0, 4.0, 2.0).unwrap();
        assert_eq!(s, 5.0);
        // perpendicular al primer tramo, centrada en (5, 0), con el eje a la izquierda de a→b
        assert!(near(bx.a, [5.0, 2.0]) && near(bx.b, [5.0, -2.0]), "{bx:?}");
        let (bx, _) = axis_section(&axis, 15.0, 4.0, 2.0).unwrap();
        assert!(near(bx.a, [8.0, 5.0]) && near(bx.b, [12.0, 5.0]), "{bx:?}");
        assert!((bx.length() - 4.0).abs() < 1e-9 && bx.width == 2.0);
        let (a, _) = axis_section(&axis, 3.0, 4.0, 2.0).unwrap();
        let (b, _) = axis_section(&axis, 5.0, 4.0, 2.0).unwrap();
        let moved = a.shifted(2.0);
        assert!(near(moved.a, b.a) && near(moved.b, b.b));
        assert_eq!(axis_section(&axis, -3.0, 4.0, 2.0).unwrap().1, 0.0);
        assert_eq!(axis_section(&axis, 99.0, 4.0, 2.0).unwrap().1, 20.0);
        assert!(axis_section(&axis[..1], 0.0, 4.0, 2.0).is_none());
        let longer = bx.with_length(10.0);
        assert!((longer.length() - 10.0).abs() < 1e-9);
        assert!(near(
            [(longer.a[0] + longer.b[0]) / 2.0, (longer.a[1] + longer.b[1]) / 2.0],
            [(bx.a[0] + bx.b[0]) / 2.0, (bx.a[1] + bx.b[1]) / 2.0]
        ));
    }

    fn store() -> PointStore {
        let mut s = PointStore {
            stride: 1,
            total: 4,
            origin: [100.0, 200.0, 0.0],
            ..PointStore::default()
        };
        for (x, y, z, c) in [
            (0.0f32, 0.0f32, 1.0f32, 2u8),
            (10.0, 0.0, 5.0, 5),
            (10.0, 10.0, 9.0, 5),
            (0.0, 10.0, 3.0, 2),
        ] {
            s.x.push(x);
            s.y.push(y);
            s.z.push(z);
            s.class.push(c);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.file.push(0);
        }
        s.bounds = [100.0, 200.0, 1.0, 110.0, 210.0, 9.0];
        s
    }

    /// Un archivo LAS 1.2 de formato 1 con los puntos (x, y, z) dados en una rejilla de 0,01.
    fn write_las(path: &Path, pts: &[[f64; 3]]) -> Result<()> {
        let mut h = vec![0u8; 227];
        h[..4].copy_from_slice(b"LASF");
        h[24] = 1;
        h[25] = 2;
        h[94..96].copy_from_slice(&227u16.to_le_bytes());
        h[96..100].copy_from_slice(&227u32.to_le_bytes());
        h[104] = 1;
        h[105..107].copy_from_slice(&28u16.to_le_bytes());
        h[107..111].copy_from_slice(&(pts.len() as u32).to_le_bytes());
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        for (at, v) in [(131, 0.01), (139, 0.01), (147, 0.01)] {
            h[at..at + 8].copy_from_slice(&f64::to_le_bytes(v));
        }
        for (at, v) in [
            (179, hi[0]),
            (187, lo[0]),
            (195, hi[1]),
            (203, lo[1]),
            (211, hi[2]),
            (219, lo[2]),
        ] {
            h[at..at + 8].copy_from_slice(&f64::to_le_bytes(v));
        }
        let mut bytes = h;
        for p in pts {
            let mut rec = [0u8; 28];
            for (k, v) in p.iter().enumerate() {
                rec[4 * k..4 * k + 4].copy_from_slice(&((v / 0.01).round() as i32).to_le_bytes());
            }
            rec[14] = 1 | (1 << 3);
            rec[15] = 2;
            bytes.extend_from_slice(&rec);
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }

    #[test]
    fn a_region_comes_at_full_density_while_the_view_is_thinned() -> Result<()> {
        let path = std::env::temp_dir().join(format!("rl_region_{}.las", std::process::id()));
        let mut pts = Vec::new();
        for i in 0..100 {
            for j in 0..100 {
                pts.push([f64::from(i), f64::from(j), 5.0]);
            }
        }
        write_las(&path, &pts)?;
        let files = vec![path.clone()];
        let thinned = load(&files, 1000)?;
        assert_eq!(thinned.stride, 10);
        let region = [10.0, 10.0, 19.5, 19.5];
        let inside = |s: &PointStore| {
            (0..s.len())
                .filter(|&i| {
                    let p = s.xyz(i);
                    p[0] >= region[0] && p[0] <= region[2] && p[1] >= region[1] && p[1] <= region[3]
                })
                .count()
        };
        let full = load_region(&files, region, 100_000, &thinned)?;
        // todos los puntos de la región, 10 x 10, frente a una décima parte de ellos en la vista
        assert_eq!(full.len(), 100);
        assert_eq!(inside(&full), 100);
        assert!(inside(&thinned) < 30, "{}", inside(&thinned));
        // un tope adelgaza lo que llega
        let capped = load_region(&files, region, 50, &thinned)?;
        assert!(capped.len() <= 60 && capped.len() >= 25, "{}", capped.len());
        // una franja llega entera y se adelgaza por mitades solo cuando supera el tope
        let strip = ProfileBox {
            a: [10.0, 15.0],
            b: [19.0, 15.0],
            width: 10.0,
        };
        let whole = load_slab(&files, region, Some(&strip), 100_000, &thinned)?;
        assert_eq!((whole.len(), whole.stride), (100, 1));
        let halved = load_slab(&files, region, Some(&strip), 40, &thinned)?;
        assert!(
            halved.stride > 1 && halved.len() <= 40 && halved.len() >= 20,
            "{} {}",
            halved.len(),
            halved.stride
        );
        assert_eq!(halved.x.len(), halved.rgb.len().max(halved.x.len()));
        // una región fuera de la nube está vacía, no es un error
        let none = load_region(&files, [500.0, 500.0, 600.0, 600.0], 100, &thinned)?;
        assert!(none.is_empty());
        let _ = std::fs::remove_file(&path);
        Ok(())
    }

    #[test]
    fn sparse_points_leave_no_holes_whatever_their_height() {
        // una muestra regular, con dosel y suelo alternando a 30 m de altura: los puntos (2 px)
        // están a 6 px, y los huecos deben cerrarse aunque las alturas estén lejos
        let mut s = PointStore {
            origin: [0.0; 3],
            area: 60.0 * 60.0,
            ..PointStore::default()
        };
        for i in 0..20 {
            for j in 0..20 {
                s.x.push(i as f32 * 3.0);
                s.y.push(j as f32 * 3.0);
                s.z.push(if (i + j) % 2 == 0 { 0.0 } else { 30.0 });
                s.intensity.push(0);
                s.ret.push(1);
                s.class.push(1);
                s.src.push(0);
                s.scan.push(5);
                s.file.push(0);
            }
        }
        let mut st = Style::fit(&s);
        st.fill = true;
        st.spacing = 3.0;
        let v = Plan { cx: 28.0, cy: 28.0, scale: 2.0 };
        let img = render_plan(&s, &v, 80, 80, &st);
        let bg = [st.background[0], st.background[1], st.background[2]];
        let empty = (20..60)
            .flat_map(|y| (20..60).map(move |x| (x, y)))
            .filter(|&(x, y)| img.rgba[(y * 80 + x) * 4 + 3] == 0 || img.rgba[(y * 80 + x) * 4..(y * 80 + x) * 4 + 3] == bg)
            .count();
        assert_eq!(empty, 0);
    }

    #[test]
    fn plan_puts_points_where_the_map_says() {
        let s = store();
        let v = Plan {
            cx: 105.0,
            cy: 205.0,
            scale: 8.0,
        };
        let img = render_plan(&s, &v, 100, 100, &Style::fit(&s));
        // (100, 200) es la esquina inferior izquierda de la vista de 100x100 centrada en (105, 205)
        let at = |x: usize, y: usize| img.rgba[(y * 100 + x) * 4..(y * 100 + x) * 4 + 3].to_vec();
        assert_ne!(at(10, 90), vec![18, 21, 26]);
        assert_eq!(at(50, 50), vec![18, 21, 26]);
        let mut hidden = Style::fit(&s);
        hidden.classes = ClassSet::from_bits(1 << 5);
        let img = render_plan(&s, &v, 100, 100, &hidden);
        assert_eq!(
            &img.rgba[(90 * 100 + 10) * 4..(90 * 100 + 10) * 4 + 3],
            &[18, 21, 26]
        );
    }

    #[test]
    fn profile_keeps_only_the_strip() {
        let s = store();
        let bx = ProfileBox {
            a: [100.0, 200.0],
            b: [110.0, 200.0],
            width: 2.0,
        };
        let (_, lo, hi, _) = render_profile(&s, &bx, 80, 40, &Style::fit(&s), None);
        assert!(lo < 1.0 && hi > 5.0 && hi < 9.0, "{lo} {hi}");
        // un rango de terreno fuera de los puntos ensancha el eje vertical
        let (_, lo, hi, _) = render_profile(&s, &bx, 80, 40, &Style::fit(&s), Some((-50.0, 500.0)));
        assert!(lo < -50.0 && hi > 500.0, "{lo} {hi}");
    }

    #[test]
    fn contour_crosses_a_ramp_once_per_row() -> Result<()> {
        let mut g = Grid::new(0.0, 0.0, 1.0, 10, 4)?;
        for r in 0..4 {
            for c in 0..10 {
                g.data[r * 10 + c] = c as f32;
            }
        }
        assert_eq!(contours(&g, 5.0 / 2.0).len(), 9);
        Ok(())
    }

    #[test]
    fn pan_moves_the_scene_with_the_cursor() {
        // mirando hacia abajo, inclinado, girado y con exageración: un punto a la profundidad del
        // objetivo debe moverse exactamente lo mismo que el cursor
        for (yaw, pitch, ex) in [(0.0, 0.6, 1.0), (2.1, 0.2, 3.0), (-1.0, -0.8, 1.5)] {
            let mut o = Orbit {
                target: [10.0, 20.0, 5.0],
                yaw,
                pitch,
                dist: 80.0,
                exaggeration: ex,
            };
            let q = [10.0, 20.0, 5.0];
            let (x0, y0) = o.project(q, 800, 600).unwrap_or_default();
            o.pan_px(40.0, -25.0, 800, 600);
            let (x1, y1) = o.project(q, 800, 600).unwrap_or_default();
            assert!((x1 - x0 - 40.0).abs() < 1e-6, "{yaw} {x1} {x0}");
            assert!((y1 - y0 + 25.0).abs() < 1e-6, "{yaw} {y1} {y0}");
        }
    }

    #[test]
    fn a_copc_cloud_is_thinned_by_levels_not_by_reading_it_all() -> Result<()> {
        let path =
            std::env::temp_dir().join(format!("rl_view_copc_{}.copc.laz", std::process::id()));
        crate::copc::tests::build(&path)?;
        // sitio para todo: los 400 puntos
        assert_eq!(load(std::slice::from_ref(&path), 1000)?.len(), 400);
        // sitio para 100: solo el nivel raíz (100 puntos) en lugar de uno de cada cuatro de todos
        let thin = load(std::slice::from_ref(&path), 100)?;
        let _ = std::fs::remove_file(&path);
        assert_eq!(thin.len(), 100);
        assert_eq!(thin.total, 400);
        Ok(())
    }

    #[test]
    fn a_point_is_described_with_what_the_store_knows() {
        let mut s = store();
        let plain = s.describe(1, "Vegetación alta");
        assert_eq!(plain.len(), 3);
        assert!(plain[0].starts_with("X 110.00   Y 200.00   Z 5.00"));
        assert!(plain[1].contains("Clase 5") && plain[1].contains("Vegetación alta"));
        assert!(plain[2].contains("Retorno 1 de 1"));
        // con ángulo de barrido, altura sobre el suelo, copa y varios archivos salen sus líneas
        s.scan = vec![0, -123, 0, 0];
        s.hag = vec![0.0, 4.25, 0.0, 0.0];
        s.tree = vec![0, 17, 0, 0];
        s.files = vec!["a".into(), "b".into()];
        let full = s.describe(1, "x");
        assert_eq!(full.len(), 5);
        assert!(full[3].contains("-12.3°") && full[3].contains("4.25 m"));
        assert!(full[4].contains("Copa 17") && full[4].contains("Archivo a"));
        // un punto sin ángulo de barrido ni copa no los menciona
        let p0 = s.describe(0, "x");
        assert!(!p0.iter().any(|l| l.contains("Barrido") || l.contains("Copa")));
    }

    #[test]
    fn the_nearest_point_in_plan_is_the_closest_and_then_the_highest() {
        let st = Style::default();
        let s = store();
        assert_eq!(nearest_point(&s, &st, 110.2, 200.1, 1.0), Some(1));
        assert_eq!(nearest_point(&s, &st, 105.0, 205.0, 1.0), None);
        // dos puntos en el mismo sitio: el más alto
        let mut two = store();
        two.x.push(0.0);
        two.y.push(0.0);
        two.z.push(40.0);
        two.class.push(2);
        two.intensity.push(1);
        two.ret.push(0x11);
        two.src.push(0);
        two.file.push(0);
        assert_eq!(nearest_point(&two, &st, 100.0, 200.0, 1.0), Some(4));
    }

    #[test]
    fn a_click_on_the_profile_picks_the_point_drawn_there() {
        let st = Style::default();
        let s = store();
        let bx = ProfileBox {
            a: [100.0, 200.0],
            b: [110.0, 200.0],
            width: 2.0,
        };
        let (w, h) = (200usize, 100usize);
        let (_, zlo, zhi, _) = render_profile(&s, &bx, w, h, &st, None);
        // el píxel de un punto, con la transformación de `render_profile`
        let at = |u: f64, z: f64| {
            let len = bx.length();
            let k = (w as f64 / len).min(h as f64 / (zhi - zlo));
            let (ox, oy) = (
                (w as f64 - len * k) / 2.0,
                (h as f64 - (zhi - zlo) * k) / 2.0,
            );
            (ox + u * k, h as f64 - oy - (z - zlo) * k)
        };
        let pick = |px: (f64, f64)| {
            nearest_in_profile(&s, &st, &bx, (w, h), (zlo, zhi), (px.0 + 1.0, px.1 - 1.0), 6.0)
        };
        assert_eq!(pick(at(0.0, 1.0)), Some(0));
        assert_eq!(pick(at(10.0, 5.0)), Some(1));
        // los puntos fuera de la caja (y = 210) no están en el perfil
        assert_eq!(pick(at(10.0, 9.0)), None);
        assert_eq!(pick((100.0, 3.0)), None);
    }

    #[test]
    fn a_click_in_3d_picks_what_is_in_front() {
        let st = Style::default();
        // dos puntos en la misma línea de visión, el de y = 2 listado primero
        let mut s = PointStore {
            stride: 1,
            total: 2,
            ..PointStore::default()
        };
        for y in [2.0f32, 0.0] {
            s.x.push(0.0);
            s.y.push(y);
            s.z.push(0.0);
            s.class.push(2);
            s.intensity.push(1);
            s.ret.push(0x11);
            s.src.push(0);
            s.file.push(0);
        }
        let cam = Orbit {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            dist: 20.0,
            exaggeration: 1.0,
        }
        .projector(100, 100);
        // mirando al norte, la profundidad es 20 + y: el de y = 0 está más cerca
        assert_eq!(nearest_in_view(&s, &st, &cam, (50.0, 50.0), 3.0), Some(1));
        assert_eq!(nearest_in_view(&s, &st, &cam, (90.0, 50.0), 3.0), None);
    }
}

#[cfg(test)]
mod scattered_tests {
    use super::*;

    /// Dos nubes de 1 km, a 600 km una de otra, de 100 000 puntos cada una.
    fn two_far_clouds() -> PointStore {
        PointStore {
            bounds: [0.0, 0.0, 100.0, 601_000.0, 400_000.0, 900.0],
            file_bounds: vec![
                [0.0, 0.0, 100.0, 1000.0, 1000.0, 130.0],
                [600_000.0, 399_000.0, 800.0, 601_000.0, 400_000.0, 900.0],
            ],
            area: 2.0e6,
            x: vec![0.0; 200_000],
            ..PointStore::default()
        }
    }

    #[test]
    fn dots_follow_the_land_the_clouds_cover_not_the_gap_between_them() {
        let s = two_far_clouds();
        let st = Style::fit(&s);
        // 2 km² sobre 200 000 puntos: unos pocos metros entre puntos, no cientos
        assert!(st.spacing < 5.0, "{}", st.spacing);
        assert!(dot(&st, 0.5) <= 3, "{}", dot(&st, 0.5));
    }

    /// Una nube de 63 × 63 puntos separados 1,6 m, para medir el tamaño de los puntos dibujados.
    fn grid_cloud() -> PointStore {
        let n = 63usize * 63;
        let mut s = PointStore {
            stride: 1,
            bounds: [0.0, 0.0, 0.0, 100.0, 100.0, 30.0],
            ..PointStore::default()
        };
        for i in 0..n {
            s.x.push((i % 63) as f32 * 1.6);
            s.y.push((i / 63) as f32 * 1.6);
            s.z.push(((i % 63) / 5) as f32);
            s.class.push(1);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        }
        s.total = n as u64;
        s
    }

    fn lit(img: &Image, bg: [u8; 3]) -> usize {
        img.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[..3] != bg)
            .count()
    }

    #[test]
    fn each_step_of_the_dot_scale_changes_the_drawn_size_in_the_plan_and_the_3d() {
        let s = grid_cloud();
        let (w, h) = (800, 600);
        let v = Plan::fit(s.bounds, w, h);
        let o = Orbit::fit(s.bounds);
        let scales = [0.4f32, 1.0, 1.4, 2.0, 3.0];
        // el tamaño lo manda el espaciado, no el mínimo `point_size`; sin rellenar los huecos de la
        // planta, que taparían la diferencia
        let mut st = Style::fit(&s);
        st.fill = false;
        // el tope de «Punto máx.» no debe esconder el cambio de tamaño
        st.max_dot3 = 24;
        for (what, spacing) in [("planta", 0.4), ("3D", 0.6)] {
            st.spacing = spacing;
            let mut last = 0;
            for scale in scales {
                // el 3D dibuja a la mitad: el doble de factor para los mismos tamaños
                st.dot_scale = if what == "planta" { scale } else { scale * 2.0 };
                let img = if what == "planta" {
                    render_plan(&s, &v, w, h, &st)
                } else {
                    render_3d(&s, &o, w, h, &st)
                };
                let n = lit(&img, st.background);
                assert!(
                    n > last,
                    "{what}: con el factor {scale} se iluminan {n} píxeles, y con el anterior {last}"
                );
                last = n;
            }
        }
    }

    #[test]
    fn a_dot_scale_of_one_leaves_the_size_as_it_was() {
        let st = Style::fit(&grid_cloud());
        assert_eq!(st.dot_scale, 1.0);
        assert_eq!(dot(&st, 3.0), unscaled_dot(&st, 3.0));
    }

    #[test]
    fn the_3d_draws_at_100_percent_half_of_the_computed_dot() {
        let mut st = Style::fit(&grid_cloud());
        assert_eq!(scaled3(&st, 4, false), 2);
        assert_eq!(scaled3(&st, 1, false), 1);
        assert_eq!(scaled3(&st, 4, true), 4);
        st.dot_scale = 2.0;
        assert_eq!(scaled3(&st, 4, false), 4);
    }

    #[test]
    fn the_plan_ignores_the_options_that_belong_to_the_3d_view() {
        let n = 4000usize;
        let mut s = PointStore {
            stride: 1,
            bounds: [0.0, 0.0, 0.0, 100.0, 100.0, 30.0],
            ..PointStore::default()
        };
        for i in 0..n {
            s.x.push((i % 63) as f32 * 1.6);
            s.y.push((i / 63) as f32 * 1.6);
            s.z.push((i % 29) as f32);
            s.class.push(1);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        }
        s.total = n as u64;
        let v = Plan::fit(s.bounds, 200, 150);
        let base = Style::fit(&s);
        let mut only3d = base.clone();
        only3d.edl = 0.4;
        only3d.round_dots = false;
        only3d.max_dot3 = 2;
        let a = render_plan(&s, &v, 200, 150, &base);
        let b = render_plan(&s, &v, 200, 150, &only3d);
        assert_eq!(a.rgba, b.rgba, "la planta no debe cambiar con el relieve, la forma ni el tope del 3D");
    }

    #[test]
    fn the_3d_view_frames_a_cloud_not_the_empty_land_between() {
        let s = two_far_clouds();
        let o = Orbit::fit_scene(&s);
        assert!(
            o.target[0] < 1000.0 && o.dist < 5000.0,
            "{:?} {}",
            o.target,
            o.dist
        );
        // ir a la otra nube toma también sus alturas
        let o2 = o.fit_area(&s, [600_000.0, 399_000.0, 601_000.0, 400_000.0]);
        assert!((o2.target[2] - 850.0).abs() < 1.0 && o2.target[0] > 599_000.0);
        // una nube, o nubes que se tocan: la caja entera
        let mut near = two_far_clouds();
        near.file_bounds[1] = [1000.0, 0.0, 100.0, 2000.0, 1000.0, 130.0];
        near.bounds = [0.0, 0.0, 100.0, 2000.0, 1000.0, 130.0];
        assert!(Orbit::fit_scene(&near).target[0] > 900.0);
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    #[test]
    fn surface_draws_and_skips_empty_cells() {
        let mut g = Grid::new(0.0, 0.0, 1.0, 40, 40).unwrap();
        for (i, v) in g.data.iter_mut().enumerate() {
            *v = (i % 40) as f32 * 0.1;
        }
        g.data[20 * 40 + 20] = f32::NAN;
        let color = Image::filled(40, 40, [200, 100, 50]);
        let mut rgba = color.rgba.clone();
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let color = Image { rgba, ..color };
        let sf = Surface { grid: &g, color: &color, max_quads: 10_000, shade: true };
        let img = render_3d_surface(
            &PointStore::default(),
            &Style::default(),
            None,
            Some(&sf),
            &Orbit::fit(sf.bounds()),
            200,
            150,
        );
        let bg = Style::default().background;
        let drawn = img.rgba.as_chunks::<4>().0.iter().filter(|p| [p[0], p[1], p[2]] != bg).count();
        assert!(drawn > 2000, "{drawn}");
    }

    /// Un almacén con un suelo plano a cota 10 (clase 2) y un punto de copa a cota 25.
    fn flat_ground_with_a_crown() -> PointStore {
        let mut s = PointStore {
            stride: 1,
            ..PointStore::default()
        };
        let mut add = |x: f32, y: f32, z: f32, c: u8| {
            s.x.push(x);
            s.y.push(y);
            s.z.push(z);
            s.class.push(c);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        };
        for i in 0..10 {
            for j in 0..10 {
                add(i as f32, j as f32, 10.0, 2);
            }
        }
        add(5.2, 5.2, 25.0, 5);
        s
    }

    #[test]
    fn height_above_ground_is_measured_from_the_class_2_surface() {
        let mut s = flat_ground_with_a_crown();
        assert!(s.compute_hag(1.0));
        assert_eq!(s.hag.len(), s.len());
        assert!(s.hag[..100].iter().all(|h| h.abs() < 1e-4));
        assert!((s.hag[100] - 15.0).abs() < 1e-3, "{}", s.hag[100]);
    }

    #[test]
    fn ground_grid_measures_points_of_another_store() {
        let s = flat_ground_with_a_crown();
        let g = s.ground_grid(1.0).expect("hay suelo");
        assert!((g.height_above(5.0, 5.0, 25.0) - 15.0).abs() < 1e-3);
        assert_eq!(g.height_above(5.0, 5.0, 5.0), 0.0);
        // otro almacén con el origen 100 m más al este: su x = -95 es la x = 5 de la rejilla
        let o = [s.origin[0] + 100.0, s.origin[1], s.origin[2]];
        let h = g.height_above_from(-95.0, 5.0, 25.0, o);
        assert!((h - 15.0).abs() < 1e-3, "{h}");
    }

    #[test]
    fn ground_grid_says_none_without_ground() {
        let mut s = flat_ground_with_a_crown();
        s.class.iter_mut().for_each(|c| *c = 1);
        assert!(s.ground_grid(1.0).is_none());
    }

    #[test]
    fn height_above_ground_fills_the_gaps_in_the_ground() {
        // el suelo solo cubre la mitad de la zona; la copa queda sobre el hueco
        let mut s = flat_ground_with_a_crown();
        s.class.iter_mut().zip(&s.x).for_each(|(c, x)| {
            if *x > 4.5 && *c == 2 {
                *c = 1;
            }
        });
        assert!(s.compute_hag(1.0));
        assert!((s.hag[100] - 15.0).abs() < 1e-3, "{}", s.hag[100]);
    }

    #[test]
    fn height_above_ground_says_no_when_there_is_no_ground() {
        let mut s = flat_ground_with_a_crown();
        s.class.iter_mut().for_each(|c| *c = 1);
        assert!(!s.compute_hag(1.0));
        assert!(s.hag.is_empty());
    }

    #[test]
    fn deleted_ground_does_not_count_as_ground() {
        let mut s = flat_ground_with_a_crown();
        s.deleted = vec![false; s.len()];
        // se borra todo el suelo menos una esquina que está a otra cota
        for i in 0..100 {
            s.deleted[i] = i != 0;
        }
        s.z[0] = 20.0;
        assert!(s.compute_hag(1.0));
        assert!((s.hag[100] - 5.0).abs() < 1e-3, "{}", s.hag[100]);
    }

    #[test]
    fn the_new_color_modes_follow_scan_angle_and_intensity() {
        let mut s = flat_ground_with_a_crown();
        s.scan[0] = -300;
        s.scan[1] = 300;
        s.scan[2] = 0;
        let st = Style {
            color_by: ColorBy::ScanAngle,
            ..Style::default()
        };
        let (a, b, c) = (st.color(&s, 0), st.color(&s, 1), st.color(&s, 2));
        assert!(a != b && a != c && b != c);
        // la intensidad oscurece el color de la clase
        s.intensity[0] = 0;
        s.intensity[1] = 255;
        let st = Style {
            color_by: ColorBy::ClassIntensity,
            intensity_max: 255,
            ..Style::default()
        };
        let (dark, light) = (st.color(&s, 0), st.color(&s, 1));
        assert!(dark.iter().map(|v| u32::from(*v)).sum::<u32>() < light.iter().map(|v| u32::from(*v)).sum::<u32>());
        let st = Style {
            color_by: ColorBy::ElevationIntensity,
            zmin: 0.0,
            zmax: 30.0,
            intensity_max: 255,
            ..Style::default()
        };
        assert!(st.color(&s, 0) != st.color(&s, 1));
    }

    #[test]
    fn where_two_clouds_overlap_the_one_on_top_of_the_list_prevails() {
        // archivo 0 (arriba): x de 0 a 10; archivo 1 (abajo): x de 0 a 20
        let mut s = PointStore {
            stride: 1,
            files: vec!["arriba.laz".into(), "abajo.laz".into()],
            file_bounds: vec![[0.0, 0.0, 0.0, 10.0, 10.0, 5.0], [0.0, 0.0, 0.0, 20.0, 10.0, 5.0]],
            ..PointStore::default()
        };
        for (x, f) in [(5.0f32, 0u8), (5.0, 1), (15.0, 1)] {
            s.x.push(x);
            s.y.push(5.0);
            s.z.push(1.0);
            s.class.push(1);
            s.intensity.push(0);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(f);
        }
        let mut st = Style::default();
        st.shadows = s.shadows(FileSet::ALL);
        assert!(st.visible(&s, 0), "la de arriba se ve");
        assert!(!st.visible(&s, 1), "la de abajo, tapada donde se solapa");
        assert!(st.visible(&s, 2), "y se ve donde no hay nada encima");
        // una nube de arriba oculta no tapa a las de abajo
        st.shadows = s.shadows(FileSet::from_bits(0b10));
        assert!(st.visible(&s, 1));
        // sin extensión conocida no tapa ni se tapa
        s.file_bounds.clear();
        s.footprints = Default::default();
        assert!(s.shadows(FileSet::ALL).iter().all(Vec::is_empty));
    }

    #[test]
    fn a_tilted_cloud_hides_only_where_it_has_points() {
        // archivo 0 (arriba): una franja en diagonal, cuyo rectángulo envolvente es todo el cuadrado;
        // archivo 1 (abajo): el cuadrado entero
        let mut s = PointStore {
            stride: 1,
            files: vec!["franja.laz".into(), "cuadrado.laz".into()],
            file_bounds: vec![[0.0, 0.0, 0.0, 100.0, 100.0, 1.0]; 2],
            ..PointStore::default()
        };
        for f in 0..2u8 {
            for i in 0..=200u32 {
                for j in 0..=200u32 {
                    let (x, y) = (i as f32 * 0.5, j as f32 * 0.5);
                    if f == 0 && (x - y).abs() > 5.0 {
                        continue;
                    }
                    s.x.push(x);
                    s.y.push(y);
                    s.z.push(0.0);
                    s.class.push(1);
                    s.intensity.push(0);
                    s.ret.push(0x11);
                    s.src.push(0);
                    s.scan.push(0);
                    s.file.push(f);
                }
            }
        }
        let mut st = Style::default();
        st.shadows = s.shadows(FileSet::ALL);
        let abajo = |x: f32, y: f32| {
            (0..s.len())
                .find(|&i| s.file[i] == 1 && s.x[i] == x && s.y[i] == y)
                .map(|i| st.visible(&s, i))
        };
        assert_eq!(abajo(50.0, 50.0), Some(false), "bajo la franja, tapado");
        assert_eq!(abajo(90.0, 10.0), Some(true), "en el rectángulo pero sin franja, a la vista");
        assert_eq!(abajo(10.0, 90.0), Some(true));
        assert_eq!(abajo(70.0, 50.0), Some(true), "junto a la franja, más allá de una celda");
        // un punto suelto de la nube de arriba no tapa a la de abajo
        s.x.push(90.0);
        s.y.push(10.0);
        s.z.push(0.0);
        s.class.push(1);
        s.intensity.push(0);
        s.ret.push(0x11);
        s.src.push(0);
        s.scan.push(0);
        s.file.push(0);
        s.footprints = Default::default();
        st.shadows = s.shadows(FileSet::ALL);
        let i = (0..s.len()).find(|&i| s.file[i] == 1 && s.x[i] == 90.0 && s.y[i] == 10.0);
        assert_eq!(i.map(|i| st.visible(&s, i)), Some(true), "bajo un punto suelto, a la vista");
    }
}

#[cfg(test)]
mod field_ops_tests {
    use super::*;
    use crate::fieldtype::FieldType;

    fn layer() -> VectorData {
        let mut d = VectorData { points: true, ..VectorData::default() };
        d.features = vec![Feature { parts: vec![vec![[0.0, 0.0]]] }, Feature { parts: vec![vec![[1.0, 1.0]]] }];
        d.text = vec![Vec::new(); 2];
        d.num = vec![Vec::new(); 2];
        let a = d.add_field("especie", FieldType::Text);
        let b = d.add_field("altura", FieldType::Real);
        d.set_value(0, a, "pino").unwrap();
        d.set_value(1, a, "encina").unwrap();
        d.set_value(0, b, "12.5").unwrap();
        d.set_value(1, b, "8").unwrap();
        d
    }

    #[test]
    fn removing_a_field_drops_its_column_and_keeps_the_others_with_their_types() {
        let mut d = layer();
        assert!(d.remove_field(0));
        assert_eq!(d.fields, vec!["altura".to_string()]);
        assert_eq!(d.text[0], vec!["12.5".to_string()]);
        assert_eq!(d.num[1], vec![8.0]);
        assert_eq!(d.field_type(0), FieldType::Real);
        assert!(!d.remove_field(5));
    }

    #[test]
    fn renaming_keeps_values_and_refuses_empty_or_repeated_names() {
        let mut d = layer();
        d.rename_field(1, "  alt_m ").unwrap();
        assert_eq!(d.fields[1], "alt_m");
        assert_eq!(d.text[0][1], "12.5");
        assert!(d.rename_field(1, "").is_err());
        assert!(d.rename_field(1, "ESPECIE").is_err());
        // el mismo nombre en el mismo campo, con otras mayúsculas, sí vale
        assert!(d.rename_field(0, "Especie").is_ok());
        assert!(d.rename_field(9, "x").is_err());
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;
    use crate::fieldtype::FieldType;

    #[test]
    fn a_csv_table_becomes_a_layer_with_typed_columns_and_comma_decimals() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("hipso_csvtable_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let p = dir.join("parcelas.csv");
        std::fs::write(&p, "parcela;especie;altura;n\n1;pino;12,5;40\n2;encina;8,25;\n3;pino;;12\n")?;
        let d = read_table(&p)?;
        assert_eq!(d.features.len(), 3);
        assert_eq!(d.fields, vec!["parcela", "especie", "altura", "n"]);
        assert_eq!(d.field_type(0), FieldType::Integer);
        assert_eq!(d.field_type(1), FieldType::Text);
        assert_eq!(d.field_type(2), FieldType::Real);
        assert_eq!(d.num[0][2], 12.5);
        assert_eq!(d.num[1][2], 8.25);
        assert!(d.num[2][2].is_nan());
        assert!(d.num[1][3].is_nan());
        assert_eq!(d.text[1][1], "encina");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn close_up_the_points_are_drawn_as_points_and_a_sample_is_still_filled() {
        // una malla de un punto por metro vista a 8 píxeles por metro
        let n = 20 * 20;
        let mut s = PointStore {
            x: (0..n).map(|k| (k % 20) as f32).collect(),
            y: (0..n).map(|k| (k / 20) as f32).collect(),
            z: (0..n).map(|k| (k % 7) as f32 * 0.01).collect(),
            scan: vec![1; n],
            class: vec![2; n],
            ret: vec![0x11; n],
            intensity: vec![0; n],
            src: vec![0; n],
            file: vec![0; n],
            stride: 1,
            ..PointStore::default()
        };
        let mut st = Style::fit(&s);
        st.spacing = 1.0;
        st.dot_scale = 0.2;
        st.transparent = true;
        let plan = Plan { cx: 9.5, cy: 9.5, scale: 8.0 };
        let drawn = |s: &PointStore| render_plan(s, &plan, 160, 160, &st).rgba.chunks(4).filter(|p| p[3] != 0).count();
        let points = drawn(&s);
        assert!(points > n && points <= n * 9, "{points}");
        s.stride = 10;
        assert!(drawn(&s) > points);
    }

    #[test]
    fn a_filter_that_removes_a_few_points_leaves_no_holes() {
        // una fila de puntos cada metro, en la que uno de cada tres es de solape
        let mut s = PointStore {
            stride: 1,
            total: 30,
            ..PointStore::default()
        };
        // y uno alto aparte: sin rango de cotas no se rellena nada
        for k in 0..=30u8 {
            s.x.push(f32::from(k.min(29)));
            s.y.push(if k == 30 { 2.0 } else { 0.0 });
            s.z.push(if k == 30 { 10.0 } else { 0.0 });
            s.class.push(if k % 3 == 1 { 12 } else { 2 });
            s.intensity.push(1);
            s.ret.push(0x11);
            s.src.push(0);
            s.file.push(0);
            s.scan.push(10);
        }
        let v = Plan { cx: 15.0, cy: 0.0, scale: 1.0 };
        // un espaciado pequeño, como el que sale de contar muchos puntos: sin relleno propio
        let mut st = Style { spacing: 0.1, point_size: 1, transparent: true, fill: true, ..Style::default() };
        let drawn = |st: &Style| render_plan(&s, &v, 40, 5, st).rgba.chunks(4).filter(|p| p[3] > 0).count();
        let all = drawn(&st);
        st.classes = ClassSet::from_bits(!(1 << 12));
        assert_eq!(drawn(&st), all);
        // si queda la minoría no se rellena
        st.classes = ClassSet::from_bits(1 << 12);
        assert_eq!(drawn(&st), 10);
    }

    #[test]
    fn eye_then_fly_to_roundtrip() {
        let o = Orbit { target: [10.0, 20.0, 30.0], yaw: 0.7, pitch: 0.3, dist: 5.0, exaggeration: 1.0 };
        let eye = o.eye();
        let f = Orbit::fly_to(eye, o.yaw, o.pitch);
        for k in 0..3 {
            assert!((f.eye()[k] - eye[k]).abs() < 1e-9);
        }
        assert_eq!(f.dist, Orbit::FLY_DIST);
    }

    #[test]
    fn step_forward_moves_along_view_dir() {
        let mut o = Orbit::fly_to([0.0, 0.0, 5.0], 0.0, 0.0);
        o.step(2.0, 0.0, 0.0);
        let e = o.eye();
        assert!((e[1] - 2.0).abs() < 1e-9 && e[0].abs() < 1e-9 && (e[2] - 5.0).abs() < 1e-9);
        o.step(0.0, 1.0, 1.0);
        let e = o.eye();
        assert!((e[0] - 1.0).abs() < 1e-9 && (e[2] - 6.0).abs() < 1e-9);
    }

    #[test]
    fn step_keeps_projector_consistent() {
        let mut o = Orbit::fly_to([100.0, 200.0, 30.0], 0.9, -0.2);
        o.step(3.0, -1.0, 0.5);
        let (sy, cy) = o.yaw.sin_cos();
        let (sp, cp) = o.pitch.sin_cos();
        let e = o.eye();
        let p = [e[0] + 10.0 * cp * sy, e[1] + 10.0 * cp * cy, e[2] - 10.0 * sp];
        let (x, y) = o.project(p, 400, 300).expect("delante de la cámara");
        assert!((x - 200.0).abs() < 1e-6 && (y - 150.0).abs() < 1e-6, "{x},{y}");
    }

    #[test]
    fn zoom_at_keeps_the_point_under_the_cursor_fixed() {
        let mut o = Orbit {
            target: [10.0, 20.0, 5.0],
            yaw: 0.6,
            pitch: 0.7,
            dist: 100.0,
            exaggeration: 1.0,
        };
        let (w, h) = (800, 600);
        let (px, py) = (600.0, 200.0);
        // el punto del plano del objetivo que está bajo el cursor
        let k = o.dist / Orbit::focal(w, h);
        let (sy, cy) = o.yaw.sin_cos();
        let (sp, cp) = o.pitch.sin_cos();
        let (dx, dy) = (px - 400.0, py - 300.0);
        let p = [
            o.target[0] + (dx * cy - dy * sy * sp) * k,
            o.target[1] + (-dx * sy - dy * cy * sp) * k,
            o.target[2] - dy * cp * k,
        ];
        let before = o.project(p, w, h).unwrap();
        o.zoom_at(0.8, px, py, w, h, 0.5);
        let after = o.project(p, w, h).unwrap();
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");
        assert!((o.dist - 80.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_at_keeps_moving_forward_once_the_floor_is_reached() {
        let mut o = Orbit {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            dist: 2.0,
            exaggeration: 1.0,
        };
        for _ in 0..10 {
            o.zoom_at(0.9, 400.0, 300.0, 800, 600, 2.0);
        }
        assert!((o.dist - 2.0).abs() < 1e-9);
        // mirando al norte (+y) con el cursor en el centro, avanza en y
        assert!(o.target[1] > 1.0 && o.target[0].abs() < 1e-9, "{:?}", o.target);
    }
}

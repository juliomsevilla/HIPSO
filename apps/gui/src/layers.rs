//! Capas en el mapa: capas vectoriales (su geometría, dibujo, simbología y etiquetas), el panel de
//! capas, la identificación de lo que hay bajo un clic y el vínculo entre la planta y la vista 3D.
//! Las herramientas de edición, la tabla de atributos y las pestañas contextuales de la cinta están
//! en `vecedit.rs` y `layer_tabs.rs`.

use super::*;
use crate::symbology::{Labels, SymKind, Symbology};

/// Los triángulos de un polígono (anillo exterior y sus huecos), para rellenarlo.
pub struct Tri {
    pub verts: Vec<[f64; 2]>,
    pub idx: Vec<u32>,
}

/// Lo que se calcula una vez a partir de la geometría y se reutiliza en cada fotograma.
#[derive(Default)]
pub struct Geom {
    pub bbox: Vec<[f64; 4]>,
    /// Dónde va la etiqueta de cada elemento.
    pub anchor: Vec<[f64; 2]>,
    /// Triángulos de relleno de cada elemento, calculados la primera vez que se dibuja: una capa de
    /// millones de vértices tardaría si no minutos y gigabytes en abrirse.
    pub tris: Vec<std::sync::OnceLock<Vec<Tri>>>,
    /// Qué elementos caen en una ventana, calculado la primera vez que se pide.
    pub index: std::sync::OnceLock<hipso_core::rtree::RTree>,
    pub nverts: usize,
}

/// Una capa vectorial: sus elementos y atributos, cómo se dibujan y el estado de edición.
pub struct VecLayer {
    pub data: view::VectorData,
    pub kind: view::GeomKind,
    /// Color del contorno de líneas y polígonos, color de los puntos.
    pub color: [u8; 3],
    pub fill: [u8; 3],
    pub fill_alpha: f32,
    pub width: f32,
    pub point_size: f32,
    pub sym: Symbology,
    pub labels: Labels,
    pub selected: HashSet<usize>,
    /// Cambiada desde que se leyó o se guardó.
    pub dirty: bool,
    pub undo: Vec<view::VectorData>,
    pub redo: Vec<view::VectorData>,
    /// La capa está en edición.
    pub editing: bool,
    /// Los datos de la capa en edición tal como estaban al empezar o en el último guardado, y si
    /// `dirty` estaba fijado entonces: a lo que vuelve el descarte de los cambios.
    pub edit_base: Option<(view::VectorData, bool)>,
    /// La edición termina en cuanto la capa quede guardada.
    pub stop_pending: bool,
    /// Ya se ha aceptado reescribir su archivo (KML o GML) solo con lo que la capa contiene.
    pub rewrite_ok: bool,
    /// La tabla del GeoPackage de la que se leyó la capa: al guardar se escribe sobre esa tabla.
    pub table: Option<String>,
    /// Los identificadores de las filas que se leyeron de la tabla: al guardar, solo se borran de
    /// ella las que están aquí y ya no están en la capa.
    pub gpkg_fids: HashSet<i64>,
    /// Su GeoPackage tiene más capas: las herramientas han de nombrar la tabla.
    pub gpkg_shared: bool,
    /// El sistema en que estaba el archivo antes de llevar la capa al del trabajo, que es en el que
    /// se vuelve a escribir cuando se guarda sobre su propia tabla.
    pub file_epsg: Option<u16>,
    /// La condición que cumplen los registros cargados, si la capa está filtrada.
    pub filter: Option<String>,
    /// La copia con solo esos registros, que es la que leen las herramientas.
    pub filtered: Option<PathBuf>,
    pub geom: Geom,
    /// Las alturas de los vértices cuando el archivo es 3D: se devuelven al guardar.
    pub heights: Option<std::sync::Arc<crate::heights::HeightIndex>>,
    /// Cambia con la geometría: aquello para lo que se hace una imagen de la capa.
    pub rev: u64,
    /// La imagen de una capa grande.
    pub raster: std::sync::Mutex<crate::vecraster::Cache>,
}

impl RefLayer {
    /// Lo que se da a una herramienta para que lea esta capa: su archivo o, en un GeoPackage con
    /// varias capas, `archivo.gpkg:tabla`.
    pub fn source(&self) -> PathBuf {
        match &self.kind {
            RefKind::Vector(v) if v.filtered.is_some() => v.filtered.clone().unwrap_or_else(|| self.path.clone()),
            RefKind::Vector(v) if v.gpkg_shared => match &v.table {
                Some(t) => {
                    let mut s = self.path.clone().into_os_string();
                    s.push(format!(":{t}"));
                    PathBuf::from(s)
                }
                None => self.path.clone(),
            },
            _ => self.path.clone(),
        }
    }
}

/// Los colores con que entran las capas vectoriales. No hay turquesas ni cianes: ese color se
/// reserva para lo seleccionado.
const LAYER_COLORS: [[u8; 3]; 12] = [
    [230, 60, 60],
    [255, 145, 30],
    [250, 205, 30],
    [150, 200, 40],
    [45, 160, 70],
    [65, 105, 225],
    [135, 90, 220],
    [205, 80, 200],
    [240, 100, 150],
    [165, 105, 60],
    [255, 140, 110],
    [150, 160, 255],
];

/// El color de una capa nueva: se empieza por uno al azar y se avanza por la lista a saltos que la
/// recorren entera, de modo que dos capas seguidas nunca se parezcan ni se repita un color antes de
/// usarlos todos.
fn next_color() -> [u8; 3] {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static START: OnceLock<usize> = OnceLock::new();
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let start = *START.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as usize / 1000)
    });
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    // 5 es primo con 12
    LAYER_COLORS[(start % LAYER_COLORS.len() + n * 5) % LAYER_COLORS.len()]
}

fn ring_area_centroid(r: &[[f64; 2]]) -> ([f64; 2], f64) {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        let c = p[0] * q[1] - q[0] * p[1];
        a += c;
        cx += (p[0] + q[0]) * c;
        cy += (p[1] + q[1]) * c;
    }
    if a.abs() < 1e-12 {
        let n = r.len().max(1) as f64;
        return (
            [
                r.iter().map(|p| p[0]).sum::<f64>() / n,
                r.iter().map(|p| p[1]).sum::<f64>() / n,
            ],
            0.0,
        );
    }
    ([cx / (3.0 * a), cy / (3.0 * a)], a.abs() / 2.0)
}

/// Triángulos de las partes poligonales de un elemento: los anillos dentro de un número impar de
/// otros son huecos.
fn triangulate(parts: &[Vec<[f64; 2]>]) -> Vec<Tri> {
    let rings: Vec<Vec<[f64; 2]>> = parts
        .iter()
        .map(|p| {
            let mut r = p.clone();
            if r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
            r
        })
        .filter(|r| r.len() >= 3)
        .collect();
    let depth: Vec<usize> = if rings.len() > 40 {
        vec![0; rings.len()]
    } else {
        (0..rings.len())
            .map(|i| {
                (0..rings.len())
                    .filter(|&j| j != i && in_ring(&rings[j], rings[i][0][0], rings[i][0][1]))
                    .count()
            })
            .collect()
    };
    let mut out = Vec::new();
    for o in (0..rings.len()).filter(|&i| depth[i].is_multiple_of(2)) {
        let mut flat: Vec<f64> = rings[o].iter().flat_map(|p| *p).collect();
        let mut verts = rings[o].clone();
        let mut holes = Vec::new();
        for h in (0..rings.len()).filter(|&j| depth[j] % 2 == 1) {
            // el anillo exterior más interno que contiene el hueco es su dueño
            let owner = (0..rings.len())
                .filter(|&i| {
                    depth[i].is_multiple_of(2) && in_ring(&rings[i], rings[h][0][0], rings[h][0][1])
                })
                .max_by_key(|&i| depth[i]);
            if owner == Some(o) {
                holes.push(verts.len());
                flat.extend(rings[h].iter().flat_map(|p| *p));
                verts.extend(rings[h].iter().copied());
            }
        }
        if let Ok(idx) = earcutr::earcut(&flat, &holes, 2) {
            out.push(Tri {
                verts,
                idx: idx.into_iter().map(|i| i as u32).collect(),
            });
        }
    }
    out
}

impl VecLayer {
    pub fn new(data: view::VectorData, kind: view::GeomKind) -> Self {
        let color = next_color();
        let mut l = Self {
            data,
            kind,
            color,
            fill: color,
            fill_alpha: 0.25,
            width: 1.5,
            point_size: 4.0,
            sym: Symbology::default(),
            labels: Labels::default(),
            selected: HashSet::new(),
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            editing: false,
            edit_base: None,
            stop_pending: false,
            rewrite_ok: false,
            table: None,
            gpkg_fids: HashSet::new(),
            gpkg_shared: false,
            file_epsg: None,
            filter: None,
            filtered: None,
            geom: Geom::default(),
            heights: None,
            rev: 0,
            raster: Default::default(),
        };
        l.rebuild();
        l
    }

    /// La extensión, el lugar de la etiqueta y los triángulos de relleno de un elemento.
    fn geom_of(&self, f: &view::Feature) -> ([f64; 4], [f64; 2]) {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for q in f.parts.iter().flatten() {
            b = [
                b[0].min(q[0]),
                b[1].min(q[1]),
                b[2].max(q[0]),
                b[3].max(q[1]),
            ];
        }
        let anchor = match (self.kind, f.parts.first()) {
            (view::GeomKind::Polygon, Some(_)) => {
                let best = f
                    .parts
                    .iter()
                    .filter(|p| p.len() >= 3)
                    .map(|p| ring_area_centroid(p))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                best.map_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], |r| r.0)
            }
            (view::GeomKind::Line, Some(p)) if p.len() >= 2 => {
                let total: f64 = p
                    .windows(2)
                    .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
                    .sum();
                let (mut run, mut at) = (0.0, p[0]);
                for s in p.windows(2) {
                    let l = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                    if run + l >= total / 2.0 && l > 0.0 {
                        let t = (total / 2.0 - run) / l;
                        at = [
                            s[0][0] + (s[1][0] - s[0][0]) * t,
                            s[0][1] + (s[1][1] - s[0][1]) * t,
                        ];
                        break;
                    }
                    run += l;
                }
                at
            }
            (_, Some(p)) if !p.is_empty() => p[0],
            _ => [0.0, 0.0],
        };
        (b, anchor)
    }

    /// Los elementos a la vista en una ventana: sin los de las categorías ocultas, que no se
    /// dibujan ni se pueden pulsar.
    pub fn in_window(&self, w: [f64; 4]) -> Vec<usize> {
        let mut found = self
            .geom
            .index
            .get_or_init(|| hipso_core::rtree::RTree::new(&self.geom.bbox))
            .query(w);
        if self.sym.hides() {
            found.retain(|&i| !self.sym.is_hidden(&self.data, i));
        }
        found
    }

    pub fn shows(&self, i: usize) -> bool {
        !self.sym.hides() || !self.sym.is_hidden(&self.data, i)
    }

    /// Al ocultar, lo que deja de verse sale de la selección: Supr no debe borrar lo que no se ve.
    pub fn deselect_hidden(&mut self) {
        if self.sym.hides() {
            self.selected.retain(|&i| !self.sym.is_hidden(&self.data, i));
        }
    }

    /// Los triángulos de relleno del elemento `i`, calculados la primera vez que se piden.
    pub fn tris(&self, i: usize) -> &[Tri] {
        if self.kind != view::GeomKind::Polygon {
            return &[];
        }
        self.geom.tris[i].get_or_init(|| triangulate(&self.data.features[i].parts))
    }

    /// Recalcula lo que depende de la geometría (extensiones, lugares de etiqueta; los triángulos
    /// de relleno esperan a que se dibuje el elemento).
    pub fn rebuild(&mut self) {
        use rayon::prelude::*;
        let per: Vec<([f64; 4], [f64; 2])> = self
            .data
            .features
            .par_iter()
            .map(|f| self.geom_of(f))
            .collect();
        let mut g = Geom::default();
        for (b, a) in per {
            g.bbox.push(b);
            g.anchor.push(a);
            g.tris.push(Default::default());
        }
        self.geom = g;
        self.refresh_bounds();
        self.selected.retain(|i| *i < self.data.features.len());
    }

    /// La extensión de la capa, a partir de las extensiones de sus elementos.
    pub fn refresh_bounds(&mut self) {
        self.rev += 1;
        self.geom.nverts = self
            .data
            .features
            .iter()
            .map(|f| f.parts.iter().map(Vec::len).sum::<usize>())
            .sum();
        self.data.bounds = self.geom.bbox.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            },
        );
    }

    pub fn update_feature(&mut self, i: usize) {
        let Some(f) = self.data.features.get(i) else {
            return;
        };
        let (b, a) = self.geom_of(f);
        self.geom.bbox[i] = b;
        self.geom.anchor[i] = a;
        self.geom.tris[i] = Default::default();
        self.geom.index = Default::default();
        self.refresh_bounds();
        self.dirty = true;
        self.reclassify_if_data();
    }

    /// Añade un elemento cuyo primer campo recibe un número correlativo; devuelve su índice.
    pub fn push_feature(&mut self, parts: Vec<Vec<[f64; 2]>>) -> usize {
        let n = self.data.features.len() + 1;
        self.data.features.push(view::Feature { parts });
        // el primer campo recibe el número correlativo cuando puede contenerlo
        let first_takes = !self.data.fields.is_empty()
            && matches!(
                self.data.field_type(0),
                hipso_core::fieldtype::FieldType::Text
                    | hipso_core::fieldtype::FieldType::Integer
                    | hipso_core::fieldtype::FieldType::Real
            );
        // se fija antes de que exista la fila: el tipo de una columna sin tipo sigue a sus valores
        self.data.fix_types();
        let row: Vec<String> = (0..self.data.fields.len())
            .map(|c| if c == 0 && first_takes { n.to_string() } else { String::new() })
            .collect();
        self.data
            .num
            .push(row.iter().map(|t| t.parse().unwrap_or(f64::NAN)).collect());
        self.data.text.push(row);
        let (b, a) = self.geom_of(&self.data.features[n - 1]);
        self.geom.bbox.push(b);
        self.geom.anchor.push(a);
        self.geom.tris.push(Default::default());
        self.geom.index = Default::default();
        self.refresh_bounds();
        self.dirty = true;
        self.reclassify_if_data();
        n - 1
    }

    pub fn remove_features(&mut self, which: &HashSet<usize>) {
        let mut k = 0;
        self.data.features.retain(|_| {
            k += 1;
            !which.contains(&(k - 1))
        });
        let mut k = 0;
        self.data.text.retain(|_| {
            k += 1;
            !which.contains(&(k - 1))
        });
        let mut k = 0;
        self.data.num.retain(|_| {
            k += 1;
            !which.contains(&(k - 1))
        });
        self.selected.clear();
        self.dirty = true;
        self.rebuild();
        self.reclassify_if_data();
    }

    /// Las clases que siguen a los datos se vuelven a calcular después de que estos cambien.
    pub fn reclassify_if_data(&mut self) {
        if self.sym.kind != SymKind::Single {
            self.reclassify();
        }
    }

    /// Pone al día la simbología y las etiquetas, que guardan su campo como índice, tras quitar el
    /// campo `removed` (los siguientes se corren una posición y el que lo usaba se queda sin
    /// campo) o, con `None`, tras deshacer o rehacer, que pueden dejar un índice fuera de la tabla.
    pub fn fix_field_refs(&mut self, removed: Option<usize>) {
        let n = self.data.fields.len();
        let shift = |f: &mut Option<usize>| match (*f, removed) {
            (Some(c), Some(r)) if c == r => *f = None,
            (Some(c), Some(r)) if c > r => *f = Some(c - 1),
            (Some(c), _) if c >= n => *f = None,
            _ => {}
        };
        shift(&mut self.sym.field);
        shift(&mut self.labels.field);
        shift(&mut self.labels.priority);
        if self.sym.field.is_none() {
            self.sym.breaks.clear();
            self.sym.reset_classes();
        }
    }

    /// Vuelve a clasificar después de que cambie la simbología o los datos.
    pub fn reclassify(&mut self) {
        self.sym.classify(&self.data);
    }

    pub fn start_editing(&mut self) {
        if !self.editing {
            self.editing = true;
            self.edit_base = Some((self.data.clone(), self.dirty));
        }
        self.stop_pending = false;
    }

    pub fn finish_editing(&mut self) {
        self.editing = false;
        self.edit_base = None;
        self.stop_pending = false;
    }

    /// La capa acaba de quedar guardada: no hay cambios pendientes y, si se esperaba a ello, la
    /// edición termina.
    pub fn saved(&mut self) {
        self.dirty = false;
        if self.stop_pending {
            self.finish_editing();
        } else if self.editing {
            self.edit_base = Some((self.data.clone(), false));
        }
    }

    /// Recuerda los datos antes de un cambio, para poder deshacerlo.
    pub fn push_undo(&mut self) {
        // cualquier cambio abre la edición de la capa, con lo que había antes como punto de vuelta
        self.start_editing();
        // cada paso guarda una copia de la capa: pocos en las enormes y muchos en las pequeñas, donde
        // cincuenta ediciones seguidas siguen siendo deshacibles
        let keep = match self.data.features.len() {
            n if n > 50_000 => 3,
            n if n > 5_000 => 40,
            _ => 200,
        };
        self.undo.push(self.data.clone());
        if self.undo.len() > keep {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.data, prev));
        self.dirty = true;
        self.fix_field_refs(None);
        self.rebuild();
        self.reclassify();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.data, next));
        self.dirty = true;
        self.fix_field_refs(None);
        self.rebuild();
        self.reclassify();
        true
    }

    /// El primer elemento en un punto del mapa (a menos de `tol` para puntos y líneas).
    pub fn feature_at(&self, x: f64, y: f64, tol: f64) -> Option<usize> {
        self.features_at(x, y, tol).next()
    }

    /// Los elementos que hay en un punto, empezando por el que está encima (el último dibujado).
    pub fn features_at(&self, x: f64, y: f64, tol: f64) -> impl Iterator<Item = usize> + '_ {
        self.in_window([x - tol, y - tol, x + tol, y + tol])
            .into_iter()
            .rev()
            .filter(move |&i| {
                let near =
                    |b: &[f64; 4]| x >= b[0] - tol && x <= b[2] + tol && y >= b[1] - tol && y <= b[3] + tol;
                near(&self.geom.bbox[i])
                    && self.data.features[i].parts.iter().any(|p| {
                        if p.len() == 1 {
                            (p[0][0] - x).hypot(p[0][1] - y) <= tol
                        } else if self.kind == view::GeomKind::Polygon {
                            p.len() >= 4 && in_ring(p, x, y)
                                || p.windows(2)
                                    .any(|s| dist_to_segment([x, y], s[0], s[1]) <= tol)
                        } else {
                            p.windows(2)
                                .any(|s| dist_to_segment([x, y], s[0], s[1]) <= tol)
                        }
                    })
            })
    }

    pub fn selection_bounds(&self) -> Option<[f64; 4]> {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for &i in &self.selected {
            if let Some(f) = self.geom.bbox.get(i) {
                b = [
                    b[0].min(f[0]),
                    b[1].min(f[1]),
                    b[2].max(f[2]),
                    b[3].max(f[3]),
                ];
            }
        }
        b.iter().all(|v| v.is_finite()).then_some(b)
    }
}

pub fn in_ring(ring: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn dist_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

#[derive(Default)]
pub struct NewLayerDlg {
    pub name: String,
    pub kind: view::GeomKind,
    pub fields: Vec<(String, hipso_core::fieldtype::FieldType)>,
    pub new_field: String,
    pub new_type: hipso_core::fieldtype::FieldType,
    /// El GeoPackage en el que se crea la capa; sin él, el archivo se elige al guardarla.
    pub file: Option<PathBuf>,
}

fn alpha(c: [u8; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Del mapa a la pantalla para un fotograma.
/// El punto de una polilínea a la distancia `d` de su principio y el ángulo del trazo ahí, de modo
/// que un texto escrito con él se lea siempre de izquierda a derecha.
/// Cuántos elementos de una capa se listan como mucho en una consulta.
const MAX_IDENTIFIED: usize = 100;

/// Cuántas etiquetas se prueban como mucho en cada capa y fotograma.
const MAX_LABELS: usize = 6000;

fn path_length(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

/// El tramo continuo más largo de la polilínea que cae dentro de `rect`, con los segmentos que lo
/// cruzan recortados en el borde.
fn visible_run(pts: &[Pos2], rect: Rect) -> Vec<Pos2> {
    let (mut best, mut run): (Vec<Pos2>, Vec<Pos2>) = Default::default();
    let mut best_len = -1.0;
    let mut close = |run: &mut Vec<Pos2>| {
        let l = path_length(run);
        if run.len() > 1 && l > best_len {
            best_len = l;
            std::mem::swap(&mut best, run);
        }
        run.clear();
    };
    for w in pts.windows(2) {
        // recorte de Liang-Barsky
        let (a, d) = (w[0], w[1] - w[0]);
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let inside = [
            (-d.x, a.x - rect.left()),
            (d.x, rect.right() - a.x),
            (-d.y, a.y - rect.top()),
            (d.y, rect.bottom() - a.y),
        ]
        .into_iter()
        .all(|(p, q)| {
            if p == 0.0 {
                return q >= 0.0;
            }
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            t0 <= t1
        });
        if !inside {
            close(&mut run);
            continue;
        }
        if t0 > 0.0 {
            close(&mut run);
        }
        if run.is_empty() {
            run.push(a + d * t0);
        }
        run.push(a + d * t1);
        if t1 < 1.0 {
            close(&mut run);
        }
    }
    close(&mut run);
    best
}

fn along(pts: &[Pos2], d: f32) -> Option<(Pos2, f32)> {
    let mut left = d;
    for w in pts.windows(2) {
        let l = (w[1] - w[0]).length();
        if l > 0.0 && left <= l {
            let p = w[0] + (w[1] - w[0]) * (left / l);
            let mut a = (w[1].y - w[0].y).atan2(w[1].x - w[0].x);
            if a > std::f32::consts::FRAC_PI_2 {
                a -= std::f32::consts::PI;
            } else if a < -std::f32::consts::FRAC_PI_2 {
                a += std::f32::consts::PI;
            }
            return Some((p, a));
        }
        left -= l;
    }
    None
}

struct Xf {
    plan: Plan,
    w: usize,
    h: usize,
    origin: Vec2,
}

impl Xf {
    fn s(&self, p: &[f64; 2]) -> Pos2 {
        let s = self.plan.to_screen(p[0], p[1], self.w, self.h);
        Pos2::new(s.0 as f32, s.1 as f32) + self.origin
    }

    /// La polilínea en pantalla, omitiendo los vértices a menos de un píxel del anterior.
    fn path(&self, part: &[[f64; 2]], min_d2: f32, heavy: bool) -> Vec<Pos2> {
        let mut out = Vec::with_capacity(part.len().min(1024));
        let mut last = Pos2::new(f32::NAN, f32::NAN);
        for (i, p) in part.iter().enumerate() {
            let s = self.s(p);
            if i == 0 || i + 1 == part.len() || (s - last).length_sq() >= min_d2 {
                out.push(s);
                last = s;
            }
        }
        if heavy && out.len() > 4 {
            // un contorno pequeño necesita pocos puntos: cada triángulo enviado a la pantalla
            // cuesta memoria
            let (mut lo, mut hi) = (out[0], out[0]);
            for p in &out {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            if (hi - lo).max_elem() < 1.5 {
                return Vec::new();
            }
            let keep = (((hi - lo).max_elem()) as usize).clamp(4, 64);
            if out.len() > keep {
                let n = out.len();
                out = (0..keep).map(|k| out[k * (n - 1) / (keep - 1)]).collect();
            }
        }
        out
    }
}

/// Una polilínea como un cuadrilátero por segmento en una malla (sin uniones ni suavizado: para los
/// muchos contornos finos de una capa grande, donde una forma por parte costaría gigabytes).
fn line_quads(mesh: &mut egui::Mesh, pts: &[Pos2], width: f32, col: Color32) {
    for s in pts.windows(2) {
        let d = s[1] - s[0];
        let len = d.length();
        if len < 1e-3 {
            continue;
        }
        let n = Vec2::new(-d.y, d.x) / len * (width / 2.0);
        let base = mesh.vertices.len() as u32;
        for p in [s[0] + n, s[0] - n, s[1] - n, s[1] + n] {
            mesh.colored_vertex(p, col);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
}

fn flush(mesh: &mut egui::Mesh, clip: &egui::Painter) {
    if !mesh.is_empty() {
        clip.add(egui::Shape::mesh(std::mem::take(mesh)));
    }
}

impl App {
    /// El sistema del que y al que hay que mover una capa, cuando no es el del trabajo: `(desde,
    /// hasta)`. Una capa abierta antes que ninguna nube espera en `pending_conform` hasta que la
    /// primera nube fija el sistema del trabajo.
    pub fn crs_move(&mut self, p: &Path) -> Option<(u16, u16)> {
        let from = self.crs_of(p);
        self.crs_move_from(p, from)
    }

    /// [`Self::crs_move`] para una capa cuyo sistema ya se conoce (una tabla de un GeoPackage).
    pub fn crs_move_from(&mut self, _p: &Path, from: Option<u16>) -> Option<(u16, u16)> {
        let from = from?;
        match self.project_crs() {
            Some(to)
                if hipso_core::crs::relation(to, from) == hipso_core::crs::Relation::Different =>
            {
                Some((from, to))
            }
            Some(_) => None,
            None => {
                // la primera capa fija el sistema del trabajo hasta que una nube diga otra cosa
                if self.clouds.is_empty() {
                    self.work_crs = Some(from);
                }
                None
            }
        }
    }

    /// Vuelve a cargar una capa que no está en el sistema del trabajo. De un GeoPackage se recargan
    /// las tablas que estaban abiertas, cada una como se encontraba.
    pub fn conform_layer(&mut self, ctx: &egui::Context, path: PathBuf) {
        let tables: Vec<(String, bool, f32)> = self
            .refs
            .iter()
            .filter(|r| r.path == path && matches!(r.kind, RefKind::Vector(_)))
            .filter_map(|r| {
                let (_, table) = r.name.split_once(" · ")?;
                Some((table.to_string(), r.visible, r.opacity))
            })
            .collect();
        let own = tables
            .iter()
            .find_map(|t| hipso_core::gpkg::epsg_of_table(&path, &t.0));
        let from = own.or_else(|| self.crs_of(&path));
        if self.crs_move_from(&path, from).is_none() {
            return;
        }
        self.log(format!(
            "«{}» se vuelve a cargar en el sistema de la nube.",
            path.display()
        ));
        if tables.is_empty() {
            self.open_path(ctx, path);
            return;
        }
        self.remove_paths(&path);
        for (table, visible, opacity) in tables {
            let before = self.refs.len();
            self.add_vector_table(&path, Some(&table));
            if self.refs.len() > before
                && let Some(r) = self.refs.last_mut()
            {
                (r.visible, r.opacity) = (visible, opacity);
            }
        }
    }

    /// Los sistemas que se prueban para una nube que no declara ninguno: las zonas UTM de ETRS89
    /// (Europa) y luego las de WGS 84, norte y sur.
    fn guess_list() -> Vec<u16> {
        (25828..=25838).chain(32601..=32660).chain(32701..=32760).collect()
    }

    /// Una nube que no declara sistema y una capa que sí lo hace y que no cae donde está la nube:
    /// el sistema en el que probablemente está la nube, juzgado por dónde caería la capa.
    pub fn assume_move(&mut self, from: Option<u16>, bounds: [f64; 4], cloud: [f64; 6]) -> Option<(u16, u16)> {
        let from = from?;
        if self.clouds.is_empty() || self.project_crs().is_some() {
            return None;
        }
        let b = cloud;
        let to = hipso_core::reproject::guess_system(bounds, from, [b[0], b[1], b[3], b[4]], &Self::guess_list())?;
        (hipso_core::crs::relation(from, to) == hipso_core::crs::Relation::Different)
            .then_some((from, to))
    }

    /// Las capas abiertas antes que una nube que no declara sistema siguen la misma conjetura.
    pub fn conform_to_undeclared_cloud(&mut self, cloud: [f64; 6]) {
        if self.project_crs().is_some() {
            return;
        }
        let mut found = None;
        for k in 0..self.refs.len() {
            let path = self.refs[k].path.clone();
            let RefKind::Vector(v) = &self.refs[k].kind else { continue };
            let bounds = v.data.bounds;
            let from = self.crs_of(&path);
            if let Some((from, to)) = self.assume_move(from, bounds, cloud) {
                let name = self.refs[k].name.clone();
                let RefKind::Vector(v) = &mut self.refs[k].kind else { continue };
                if hipso_core::reproject::vector_data(&mut v.data, from, to).is_ok() {
                    v.rebuild();
                    found = Some(to);
                    self.plan_fit = true;
                    self.log(format!(
                        "La nube no declara su sistema de coordenadas: «{name}» (EPSG:{from}) se ha pasado a EPSG:{to}, que es donde cae sobre la nube. Si no es el de la nube, asígnaselo en LiDAR > Asignar proyección."
                    ));
                }
            }
        }
        if let Some(code) = found {
            self.give_clouds_crs(code);
        }
    }

    pub fn add_vector(&mut self, p: &Path) {
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gpkg"))
            && let Ok(t) = hipso_core::gpkg::layers(p)
            && t.len() > 1
        {
            let first = t.first().map(|l| l.table.clone());
            self.gpkg_pick.push((
                p.to_path_buf(),
                t.into_iter()
                    .map(|l| (l.table.clone(), Some(&l.table) == first.as_ref()))
                    .collect(),
            ));
            return;
        }
        self.add_vector_table(p, None);
    }

    /// Abre todas las tablas de un GeoPackage como capas, sin preguntar.
    pub fn add_vector_all_tables(&mut self, p: &Path) {
        match hipso_core::gpkg::layers(p) {
            Ok(t) if t.len() > 1 => {
                for l in t {
                    self.add_vector_table(p, Some(&l.table));
                }
            }
            _ => self.add_vector_table(p, None),
        }
    }

    /// Pregunta qué tablas de un GeoPackage abrir como capas; con varios GeoPackage, uno tras otro.
    pub fn gpkg_window(&mut self, ctx: &egui::Context) {
        if self.gpkg_pick.is_empty() {
            return;
        }
        let (path, mut tables) = self.gpkg_pick.remove(0);
        let (mut open, mut load) = (true, false);
        egui::Window::new("Tablas del GeoPackage")
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} tiene varias tablas. ¿Cuáles se abren?",
                    path.display()
                ));
                for (name, on) in &mut tables {
                    ui.checkbox(on, name.as_str());
                }
                load = ui.button("Abrir").clicked();
            });
        if load {
            for (name, _) in tables.iter().filter(|t| t.1) {
                self.add_vector_table(&path, Some(name));
            }
        } else if open {
            self.gpkg_pick.insert(0, (path, tables));
        }
    }

    pub fn add_vector_table(&mut self, p: &Path, table: Option<&str>) {
        self.add_vector_filtered(p, table, None);
    }

    /// Como [`Self::add_vector_table`], con la capa ya filtrada: en un GeoPackage, los registros que
    /// no cumplen la condición ni siquiera se leen.
    pub fn add_vector_filtered(&mut self, p: &Path, table: Option<&str>, filter: Option<&str>) {
        let in_gpkg = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg"));
        let pushed = filter.filter(|_| in_gpkg);
        let read = match (pushed, table) {
            (Some(c), _) => hipso_core::gpkg::read_vector_where(p, table, c),
            (None, Some(t)) => hipso_core::gpkg::read_vector(p, Some(t)),
            (None, None) => view::read_vector(p),
        };
        match read {
            Ok(mut data) => {
                let own = table.and_then(|t| hipso_core::gpkg::epsg_of_table(p, t));
                let layer_crs = own.or_else(|| self.crs_of(p));
                let gpkg_path = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg"));
                let mut moved = if own.is_some() {
                    self.crs_move_from(p, own)
                } else {
                    self.crs_move(p)
                };
                if moved.is_none() {
                    let cloud = self.store.as_ref().map(|s| s.bounds);
                    moved = cloud.and_then(|c| self.assume_move(layer_crs, data.bounds, c));
                    if let Some((from, to)) = moved {
                        self.give_clouds_crs(to);
                        self.log(format!(
                            "La nube no declara su sistema de coordenadas: «{}» está en EPSG:{from} y no cae sobre ella; se pasa a EPSG:{to}, donde sí cae. Si no es el de la nube, asígnaselo en LiDAR > Asignar proyección.",
                            p.display()
                        ));
                    }
                }
                if let Some((from, to)) = moved {
                    let started = std::time::Instant::now();
                    self.log(format!(
                        "«{}» está en {}, distinto del de la nube ({}): se pasa a él al cargar.",
                        p.display(),
                        hipso_core::crs::name(from),
                        hipso_core::crs::name(to)
                    ));
                    match hipso_core::reproject::vector_data(&mut data, from, to) {
                        Ok(()) => self.log(format!(
                            "  convertida en {:.1} s",
                            started.elapsed().as_secs_f64()
                        )),
                        Err(e) => {
                            self.fail(format!(
                                "No se pudo pasar {} al sistema de la nube: {e}",
                                p.display()
                            ));
                            return;
                        }
                    }
                }
                if table.is_none() {
                    self.remove_paths(p);
                }
                let mut style_notes: Vec<String> = Vec::new();
                let n = data.features.len();
                let kind = if data.points {
                    view::GeomKind::Point
                } else if data.polygons {
                    view::GeomKind::Polygon
                } else {
                    view::GeomKind::Line
                };
                self.add_ref(
                    RefLayer {
                        name: {
                            let f = p
                                .file_name()
                                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                            table.map_or(f.clone(), |t| format!("{f} · {t}"))
                        },
                        path: p.to_path_buf(),
                        kind: RefKind::Vector(Box::new({
                            let mut vl = VecLayer::new(data, kind);
                            vl.table = table.map(str::to_string).or_else(|| {
                                gpkg_path
                                    .then(|| hipso_core::gpkg::layers(p).ok().and_then(|l| l.into_iter().next()))
                                    .flatten()
                                    .map(|l| l.table)
                            });
                            vl.file_epsg = layer_crs;
                            // un archivo 3D conserva las alturas de sus vértices al guardarlo
                            let source = match table {
                                Some(t) => PathBuf::from(format!("{}:{t}", p.display())),
                                None => p.to_path_buf(),
                            };
                            // la tabla de un GeoPackage dice si lleva alturas: si no, no hay que volver a leerla
                            let z_capable = if gpkg_path {
                                hipso_core::gpkg::layers(p).is_ok_and(|l| {
                                    l.iter()
                                        .find(|l| table.is_none_or(|t| l.table.eq_ignore_ascii_case(t)))
                                        .is_some_and(|l| l.z != 0)
                                })
                            } else {
                                p.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp"))
                            };
                            if z_capable
                                && let Ok(dr) = match pushed {
                                    Some(c) => hipso_core::gpkg::drawing_where(p, table, Some(c)),
                                    None => hipso_core::vector::read_drawing(&source),
                                }
                                && dr.has_z
                            {
                                let zs: Vec<f64> = if kind == view::GeomKind::Point {
                                    dr.points.iter().map(|q| q[2]).collect()
                                } else {
                                    dr.lines.iter().flat_map(|(l, _)| l.iter().map(|q| q[2])).collect()
                                };
                                let at: Vec<[f64; 2]> = vl.data.features.iter().flat_map(|f| f.parts.iter().flatten().copied()).collect();
                                if zs.len() == at.len() {
                                    let pairs: Vec<([f64; 2], f64)> = at.into_iter().zip(zs).collect();
                                    vl.heights = Some(std::sync::Arc::new(crate::heights::HeightIndex::new(&pairs)));
                                }
                            }
                            if let Some(t) = &vl.table {
                                vl.gpkg_fids = hipso_core::gpkg::fids(p, t, &vl.data).unwrap_or_default();
                                vl.gpkg_shared = gpkg_path && hipso_core::gpkg::layers(p).is_ok_and(|l| l.len() > 1);
                                if let Ok(Some(style)) = hipso_core::gpkg::style(p, t) {
                                    style_notes = crate::style_copy::apply_saved(&mut vl, &style);
                                }
                            }
                            vl
                        })),
                        visible: true,
                        opacity: 1.0,
                    },
                    false,
                );
                let k = self.refs.len() - 1;
                self.sel_layer = Some(k);
                self.active = Some(k);
                self.log(format!("Capa cargada: {} ({n} elementos)", p.display()));
                if let Some(c) = filter
                    && let Err(e) = self.set_filter(k, Some(c.to_string()))
                {
                    self.fail(format!("No se pudo aplicar el filtro a {}: {e}", p.display()));
                }
                for note in style_notes {
                    self.log(format!("Simbología de «{}»: {note}", p.display()));
                }
                let name = p.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
                let system = layer_crs.map_or("sistema sin declarar".to_string(), hipso_core::crs::name);
                self.announce(
                    name,
                    format!("{n} {} · {system}", if n == 1 { "elemento" } else { "elementos" }),
                    vec![
                        ("Cambiar simbología", Action::ShowSide(Side::Symbology)),
                        ("Abrir tabla", Action::LayerTable),
                        ("Zoom a la capa", Action::ZoomLayer),
                    ],
                    false,
                );
                if self.store.is_none() && !self.hold_view {
                    self.plan_fit = true;
                }
            }
            Err(e) => self.fail(format!("No se pudo abrir {}: {e}", p.display())),
        }
    }

    /// Abre una tabla sin geometría (CSV, TSV o XLSX) como una capa que no se dibuja: se ve en la
    /// tabla de atributos, se consulta y se grafica como cualquier capa.
    pub fn add_table(&mut self, p: &Path) {
        match view::read_table(p) {
            Ok(data) => {
                let n = data.features.len();
                let fields = data.fields.len();
                self.add_ref(
                    RefLayer {
                        name: p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()),
                        path: p.to_path_buf(),
                        kind: RefKind::Vector(Box::new(VecLayer::new(data, view::GeomKind::Point))),
                        visible: false,
                        opacity: 1.0,
                    },
                    false,
                );
                let k = self.refs.len() - 1;
                self.sel_layer = Some(k);
                self.active = Some(k);
                self.table_layer = Some(k);
                let name = self.refs[k].name.clone();
                self.announce(name, format!("{n} filas, {fields} columnas"), vec![("Abrir tabla", Action::LayerTable)], false);
                self.log(format!("Tabla cargada: {} ({n} filas, {fields} columnas). Tiene la tabla de atributos y los gráficos, pero no se dibuja en el mapa.", p.display()));
            }
            Err(e) => self.fail(format!("No se pudo abrir {}: {e}", p.display())),
        }
    }

    /// La extensión de una capa: x mínima, y mínima, x máxima, y máxima.
    pub fn layer_extent(&self, k: usize) -> Option<[f64; 4]> {
        let b = match &self.refs.get(k)?.kind {
            RefKind::Raster { grid, .. } => [
                grid.x0,
                grid.y0,
                grid.x0 + grid.cols as f64 * grid.cell,
                grid.y0 + grid.rows as f64 * grid.cell,
            ],
            RefKind::Vector(v) => v.data.bounds,
            RefKind::Image(il) => il.display_extent(),
            // una escena no tiene lugar en el mapa
            RefKind::Splat(_) => return None,
        };
        b.iter().all(|v| v.is_finite()).then_some(b)
    }

    pub fn refs_bounds(&self) -> Option<[f64; 4]> {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for k in (0..self.refs.len()).filter(|&k| self.refs[k].visible) {
            if let Some(e) = self.layer_extent(k) {
                b = [
                    b[0].min(e[0]),
                    b[1].min(e[1]),
                    b[2].max(e[2]),
                    b[3].max(e[3]),
                ];
            }
        }
        b.iter().all(|v| v.is_finite()).then_some(b)
    }

    /// Hace zoom de la planta a una extensión (un punto recibe una ventana de 40 m).
    pub fn zoom_to_bounds(&mut self, b: [f64; 4]) {
        let pad = if (b[2] - b[0]).max(b[3] - b[1]) < 1e-6 {
            20.0
        } else {
            0.0
        };
        let (w, h) = self.plan_px;
        let p = Plan::fit(
            [b[0] - pad, b[1] - pad, 0.0, b[2] + pad, b[3] + pad, 0.0],
            w.max(8),
            h.max(8),
        );
        self.zoom_to(p);
        // la vista 3D va donde fue la planta: con nubes muy separadas no mostraría ninguna
        if let Some(s) = self.store.clone() {
            self.orbit = self
                .orbit
                .fit_area(&s, [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]);
            self.touch();
        }
    }

    /// Hace zoom a los puntos seleccionados o, si no hay, a los elementos seleccionados de la capa
    /// vectorial activa.
    pub fn zoom_selection(&mut self) {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        if let Some(s) = &self.store {
            for (i, on) in s.selected.iter().enumerate() {
                if *on {
                    let (x, y) = (
                        s.origin[0] + f64::from(s.x[i]),
                        s.origin[1] + f64::from(s.y[i]),
                    );
                    b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                }
            }
        }
        if !b[0].is_finite()
            && let Some(k) = self.active
            && let Some(RefKind::Vector(v)) = self.refs.get(k).map(|r| &r.kind)
        {
            for &i in &v.selected {
                if let Some(e) = v.geom.bbox.get(i) {
                    b = [
                        b[0].min(e[0]),
                        b[1].min(e[1]),
                        b[2].max(e[2]),
                        b[3].max(e[3]),
                    ];
                }
            }
        }
        if b.iter().all(|v| v.is_finite()) {
            self.zoom_to_bounds(b);
        } else {
            self.log(
                "No hay nada seleccionado que encuadrar (puntos o elementos de la capa activa).",
            );
        }
    }

    /// Solo con la planta y el 3D a la vez, sin enlazar y con una nube, hay algo que encuadrar.
    pub fn can_frame_3d(&self) -> bool {
        self.layout == Layout::All && !self.follow_plan && self.store.is_some()
    }

    /// Encuadra la vista 3D en lo que muestra ahora la planta, conservando su dirección.
    pub fn relink_3d(&mut self) {
        let Some(s) = self.store.clone() else { return };
        let (w, h) = (self.plan_px.0.max(8), self.plan_px.1.max(8));
        let (lo, hi) = (
            self.plan.to_map(0.0, h as f64, w, h),
            self.plan.to_map(w as f64, 0.0, w, h),
        );
        self.orbit = self.orbit.fit_area(&s, [lo.0, lo.1, hi.0, hi.1]);
        self.touch();
    }

    pub fn zoom_to_layer(&mut self, k: usize) {
        // una escena no tiene lugar en el mapa: «zoom» es abrir su ventana
        if matches!(self.refs.get(k).map(|r| &r.kind), Some(RefKind::Splat(_))) {
            self.splat_win = Some(self.refs[k].path.clone());
            return;
        }
        if let Some(b) = self.layer_extent(k) {
            self.zoom_to_bounds(b);
        }
    }

    pub fn paint_vectors(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        w: usize,
        h: usize,
        range: std::ops::Range<usize>,
    ) {
        let clip = painter.with_clip_rect(rect);
        let xf = Xf {
            plan: self.plan,
            w,
            h,
            origin: rect.min.to_vec2(),
        };
        let (lo, hi) = (
            self.plan.to_map(0.0, h as f64, w, h),
            self.plan.to_map(w as f64, 0.0, w, h),
        );
        let view = [lo.0, lo.1, hi.0, hi.1];
        for (_, r) in self
            .refs
            .iter()
            .enumerate()
            .filter(|(k, r)| r.visible && range.contains(k))
        {
            let RefKind::Vector(v) = &r.kind else {
                continue;
            };
            let op = r.opacity.clamp(0.0, 1.0);
            if v.is_heavy() {
                self.paint_raster(&clip, v, rect, w, h, op);
                continue;
            }
            // un elemento bajo un píxel es un punto: su contorno y su relleno solo costarían tiempo
            let tiny = |i: usize| {
                let b = &v.geom.bbox[i];
                (b[2] - b[0]).max(b[3] - b[1]) * self.plan.scale < 1.0
            };
            let visible: Vec<usize> = v.in_window(view);
            // cuantos más vértices hay a la vista, más gruesos se dibujan y menos áreas pequeñas se
            // rellenan: millones de ellos teselados en cada fotograma tardan segundos y gigabytes
            let nv: usize = visible
                .iter()
                .map(|&i| v.data.features[i].parts.iter().map(Vec::len).sum::<usize>())
                .sum();
            let min_d2 = match nv {
                0..=200_000 => 0.7,
                200_001..=1_000_000 => 2.5,
                _ => 9.0,
            };
            let scale = self.plan.scale;
            // los rellenos comparten un presupuesto de vértices (sus triángulos cuestan memoria en
            // el renderizador): las áreas más pequeñas pierden el suyo primero
            let fill_min = if v.kind == view::GeomKind::Polygon && nv > 150_000 {
                const STEPS: [f64; 6] = [1.0, 4.0, 8.0, 16.0, 32.0, 64.0];
                let mut cost = [0usize; 6];
                for &i in &visible {
                    let b = &v.geom.bbox[i];
                    let px = (b[2] - b[0]).max(b[3] - b[1]) * scale;
                    let n: usize = v.data.features[i].parts.iter().map(Vec::len).sum();
                    for (k, s) in STEPS.iter().enumerate() {
                        if px >= *s {
                            cost[k] += n;
                        }
                    }
                }
                let k = cost.iter().position(|c| *c <= 150_000).unwrap_or(5);
                STEPS[k]
            } else {
                1.0
            };
            let tiny_fill = |i: usize| {
                let b = &v.geom.bbox[i];
                (b[2] - b[0]).max(b[3] - b[1]) * scale < fill_min
            };
            // lo mismo para los contornos: lo que es demasiado pequeño para su parte de segmentos
            // se dibuja como un punto
            let line_min = if v.kind != view::GeomKind::Point && nv > 150_000 {
                const STEPS: [f64; 7] = [1.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0];
                let mut cost = [0usize; 7];
                for &i in &visible {
                    let b = &v.geom.bbox[i];
                    let px = (b[2] - b[0]).max(b[3] - b[1]) * scale;
                    let n: usize = v.data.features[i].parts.iter().map(Vec::len).sum();
                    let segs = n.min(px as usize + 1);
                    for (k, s) in STEPS.iter().enumerate() {
                        if px >= *s {
                            cost[k] += segs;
                        }
                    }
                }
                let k = cost.iter().position(|c| *c <= 150_000).unwrap_or(6);
                STEPS[k]
            } else {
                1.0
            };
            if v.kind == view::GeomKind::Polygon {
                use rayon::prelude::*;
                visible
                    .par_iter()
                    .filter(|&&i| !tiny_fill(i))
                    .for_each(|&i| {
                        v.tris(i);
                    });
            }
            if v.kind == view::GeomKind::Polygon {
                let mut mesh = egui::Mesh::default();
                for &i in &visible {
                    if tiny_fill(i) {
                        continue;
                    }
                    let c = v.sym.color_of(&v.data, i, v.fill);
                    let col = alpha(c, v.fill_alpha * op);
                    for t in v.tris(i) {
                        let base = mesh.vertices.len() as u32;
                        for p in &t.verts {
                            mesh.colored_vertex(xf.s(p), col);
                        }
                        for tri in t.idx.as_chunks::<3>().0 {
                            mesh.add_triangle(base + tri[0], base + tri[1], base + tri[2]);
                        }
                        if mesh.vertices.len() > 50_000 {
                            flush(&mut mesh, &clip);
                        }
                    }
                }
                flush(&mut mesh, &clip);
            }
            let mut lines = egui::Mesh::default();
            // un punto por cuadrado de 3 px: los puntos que caen unos sobre otros cuestan
            // triángulos para nada
            let mut seen: HashSet<(i32, i32)> = HashSet::new();
            let mut fresh = |p: Pos2| seen.insert(((p.x / 3.0) as i32, (p.y / 3.0) as i32));
            for &i in &visible {
                let small = |i: usize| {
                    let b = &v.geom.bbox[i];
                    (b[2] - b[0]).max(b[3] - b[1]) * scale < line_min
                };
                if v.kind != view::GeomKind::Point && (tiny(i) || small(i)) {
                    let c = v.sym.color_of(&v.data, i, v.color);
                    let p = xf.s(&v.geom.anchor[i]);
                    if fresh(p) {
                        disc(&mut lines, p, 0.8, 4, alpha(c, op));
                        if lines.vertices.len() > 50_000 {
                            flush(&mut lines, &clip);
                        }
                    }
                    continue;
                }
                let f = &v.data.features[i];
                let c = v.sym.color_of(&v.data, i, v.color);
                let col = alpha(c, op);
                let outline = if v.kind == view::GeomKind::Polygon && v.sym.kind != SymKind::Single
                {
                    alpha([c[0] / 2, c[1] / 2, c[2] / 2], op.max(0.6))
                } else {
                    col
                };
                for part in &f.parts {
                    if v.kind == view::GeomKind::Point || part.len() == 1 {
                        let size = v.sym.size_of(&v.data, i, v.point_size);
                        if visible.len() > 2000 {
                            // miles de círculos como formas cuestan gigabytes: una malla en su
                            // lugar
                            let p = xf.s(&part[0]);
                            if fresh(p) {
                                disc(&mut lines, p, size, 6, col);
                                if lines.vertices.len() > 50_000 {
                                    flush(&mut lines, &clip);
                                }
                            }
                            continue;
                        }
                        clip.circle(
                            xf.s(&part[0]),
                            size,
                            col,
                            Stroke::new(1.0, Color32::from_black_alpha(150)),
                        );
                        continue;
                    }
                    let mut pts = xf.path(part, min_d2, nv > 200_000);
                    if v.kind == view::GeomKind::Polygon
                        && part.first() != part.last()
                        && let Some(f0) = pts.first().copied()
                    {
                        pts.push(f0);
                    }
                    if v.kind != view::GeomKind::Polygon || v.width > 0.0 {
                        if nv > 200_000 {
                            // una forma por parte cuesta unos 5 KB en egui: 200 000 partes son un
                            // gigabyte
                            line_quads(&mut lines, &pts, v.width.max(1.0), outline);
                            if lines.vertices.len() > 50_000 {
                                flush(&mut lines, &clip);
                            }
                        } else {
                            clip.add(egui::Shape::line(pts, Stroke::new(v.width, outline)));
                        }
                    }
                }
            }
            flush(&mut lines, &clip);
        }
    }

    /// Dibuja las etiquetas de las capas vectoriales de `range`; se hace tras cada capa para que
    /// ninguna capa de encima las oculte.
    pub fn paint_vector_labels(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        w: usize,
        h: usize,
        range: std::ops::Range<usize>,
    ) {
        let clip = painter.with_clip_rect(rect);
        let xf = Xf {
            plan: self.plan,
            w,
            h,
            origin: rect.min.to_vec2(),
        };
        let (lo, hi) = (
            self.plan.to_map(0.0, h as f64, w, h),
            self.plan.to_map(w as f64, 0.0, w, h),
        );
        let view = [lo.0, lo.1, hi.0, hi.1];
        // de arriba abajo: cuando dos capas compiten por un sitio gana la que está encima
        for r in self
            .refs
            .iter()
            .enumerate()
            .rev()
            .filter(|(k, r)| r.visible && range.contains(k))
            .map(|(_, r)| r)
        {
            let RefKind::Vector(v) = &r.kind else {
                continue;
            };
            if !v.labels.active() {
                continue;
            }
            let visible: Vec<usize> = v.in_window(view);
            if self.swipe.holds(&r.path) {
                self.paint_labels(&clip.with_clip_rect(self.swipe.open_side(rect)), v, &visible, &xf, rect);
            } else {
                self.paint_labels(&clip, v, &visible, &xf, rect);
            }
        }
    }

    /// Las etiquetas de una capa, con las reglas de solape de esa capa. Las cajas ya ocupadas se
    /// comparten entre las capas del mismo fotograma, de modo que las etiquetas de una capa no
    /// tapan las de otra que se dibujó antes.
    fn paint_labels(&self, clip: &egui::Painter, v: &VecLayer, visible: &[usize], xf: &Xf, rect: Rect) {
        use crate::symbology::Overlap;
        let lb = &v.labels;
        if !lb.active() {
            return;
        }
        let font = FontId::proportional(lb.size);
        let mut order: Vec<usize> = visible.to_vec();
        let key = |i: usize| -> f64 {
            if let Some(c) = lb.priority {
                return v.data.num.get(i).and_then(|r| r.get(c)).copied().filter(|x| x.is_finite()).unwrap_or(f64::NEG_INFINITY);
            }
            if lb.largest_first && v.kind == view::GeomKind::Polygon {
                let b = v.geom.bbox[i];
                return (b[2] - b[0]) * (b[3] - b[1]);
            }
            0.0
        };
        if lb.priority.is_some() || (lb.largest_first && v.kind == view::GeomKind::Polygon) {
            order.sort_by(|&a, &b| key(b).total_cmp(&key(a)));
        }
        // no se prueban más de MAX_LABELS por capa: sin prioridad se toman repartidos por toda la
        // capa, no los primeros, para que no quede una zona entera sin etiquetas
        if order.len() > MAX_LABELS {
            if lb.priority.is_some() || (lb.largest_first && v.kind == view::GeomKind::Polygon) {
                order.truncate(MAX_LABELS);
            } else {
                let step = order.len().div_ceil(MAX_LABELS);
                order = order.into_iter().step_by(step).collect();
            }
        }
        let texts: std::collections::HashMap<usize, String> = if lb.expr.trim().is_empty() {
            let Some(c) = lb.field else { return };
            order
                .iter()
                .filter_map(|&i| v.data.text.get(i).and_then(|r| r.get(c)).filter(|t| !t.is_empty()).map(|t| (i, t.clone())))
                .collect()
        } else {
            let only: std::collections::HashSet<usize> = order.iter().copied().collect();
            hipso_core::fieldcalc::evaluate(&v.data, v.kind, lb.expr.trim(), Some(&only))
                .map(|r| r.into_iter().filter(|(_, t)| !t.is_empty()).collect())
                .unwrap_or_default()
        };
        let frame = clip.ctx().cumulative_pass_nr();
        let mut boxes = self.label_boxes.borrow_mut();
        if boxes.0 != frame {
            *boxes = (frame, Vec::new());
        }
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for &i in &order {
            let Some(text) = texts.get(&i) else { continue };
            if lb.unique && !seen.insert(text.as_str()) {
                continue;
            }
            let galley = clip.layout_no_wrap(text.clone(), font.clone(), color32(lb.color));
            let size = galley.size();
            let mut spots: Vec<(Pos2, f32)> = Vec::new();
            let at = xf.s(&v.geom.anchor[i]);
            match v.kind {
                view::GeomKind::Point => {
                    // la primera posición es la esquina superior derecha, pegada al símbolo
                    let r = v.sym.size_of(&v.data, i, v.point_size) * 0.7;
                    let (dx, dy) = (r + size.x / 2.0, r + size.y / 2.0);
                    for (ox, oy) in [(dx, -dy), (-dx, -dy), (dx, dy), (-dx, dy), (dx, 0.0), (-dx, 0.0), (0.0, -dy), (0.0, dy)] {
                        spots.push((at + Vec2::new(ox, oy), 0.0));
                    }
                }
                view::GeomKind::Line => {
                    // en el tramo visible más largo: el punto medio de la línea puede quedar fuera
                    // de la vista al acercarse
                    let pts: Vec<Pos2> = v.data.features[i]
                        .parts
                        .iter()
                        .map(|p| visible_run(&p.iter().map(|q| xf.s(q)).collect::<Vec<_>>(), rect))
                        .max_by(|a, b| path_length(a).total_cmp(&path_length(b)))
                        .unwrap_or_default();
                    let total = path_length(&pts);
                    // el texto se apoya en la línea
                    let lift = size.y / 2.0 + v.width / 2.0;
                    for f in [0.5, 0.35, 0.65, 0.2, 0.8] {
                        if let Some((p, a)) = along(&pts, total * f) {
                            let angle = if lb.follow_line && total >= size.x * 0.8 { a } else { 0.0 };
                            spots.push((p + Vec2::new(angle.sin(), -angle.cos()) * lift, angle));
                        }
                    }
                }
                view::GeomKind::Polygon => {
                    if lb.fit_polygon {
                        let b = v.geom.bbox[i];
                        let (p0, p1) = (xf.s(&[b[0], b[1]]), xf.s(&[b[2], b[3]]));
                        if (p1.x - p0.x).abs() < size.x || (p1.y - p0.y).abs() < size.y {
                            continue;
                        }
                    }
                    spots.push((at, 0.0));
                    spots.push((at + Vec2::new(0.0, -size.y * 1.1), 0.0));
                    spots.push((at + Vec2::new(0.0, size.y * 1.1), 0.0));
                }
            }
            if lb.overlap != Overlap::Reposition {
                spots.truncate(1);
            }
            let mut placed = None;
            for (c, angle) in spots {
                if !rect.contains(c) {
                    continue;
                }
                let (s, co) = (angle.sin().abs(), angle.cos().abs());
                let r = Rect::from_center_size(c, Vec2::new(size.x * co + size.y * s, size.x * s + size.y * co)).expand(2.0);
                if lb.overlap == Overlap::Allow || !boxes.1.iter().any(|p| p.intersects(r)) {
                    placed = Some((c, angle, r));
                    break;
                }
            }
            let Some((c, angle, r)) = placed else { continue };
            boxes.1.push(r);
            // `TextShape` sitúa el texto por su esquina superior izquierda: se le resta el centro
            // para que, girado o no, quede centrado en `pos`
            let centre = galley.rect.center().to_vec2();
            let shape = |pos: Pos2, color: Color32| {
                egui::epaint::TextShape::new(pos - centre, galley.clone(), color).with_angle_and_anchor(angle, egui::Align2::CENTER_CENTER)
            };
            if lb.halo && !crate::halo::is_dark() {
                let dark = clip.layout_no_wrap(text.clone(), font.clone(), Color32::from_black_alpha(220));
                for d in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    clip.add(egui::epaint::TextShape::new(c + Vec2::new(d.0, d.1) - centre, dark.clone(), Color32::BLACK).with_angle_and_anchor(angle, egui::Align2::CENTER_CENTER));
                }
            }
            clip.add(shape(c, Color32::WHITE));
        }
    }

    /// Lo que hay en un punto del mapa, de la capa de arriba a la de abajo: cada elemento
    /// vectorial a menos de `tol` y el valor de cada ráster.
    pub fn identify(&self, x: f64, y: f64, tol: f64) -> Vec<crate::identify::Found> {
        use crate::identify::Found;
        let mut out = Vec::new();
        for r in self.refs.iter().rev().filter(|r| r.visible) {
            match &r.kind {
                RefKind::Raster { grid, full, .. } => {
                    let grid = full.as_deref().unwrap_or(grid);
                    if let Some(v) = grid
                        .index(x, y)
                        .and_then(|i| grid.data.get(i))
                        .filter(|v| !v.is_nan())
                    {
                        out.push(Found { title: r.name.clone(), lines: vec![format!("Valor = {v:.3}")] });
                    }
                }
                RefKind::Image(il) => {
                    if let Some(vals) = il.values_at(x, y) {
                        out.push(Found { title: r.name.clone(), lines: vec![format!("Valores = {vals}")] });
                    }
                }
                RefKind::Vector(v) => {
                    // una capa densa vista desde lejos pondría miles de elementos bajo el cursor
                    let mut under = v.features_at(x, y, tol);
                    for k in under.by_ref().take(MAX_IDENTIFIED) {
                        let lines = v.data.text.get(k).map_or_else(Vec::new, |row| {
                            v.data.fields.iter().zip(row).map(|(name, val)| format!("{name} = {val}")).collect()
                        });
                        out.push(Found { title: format!("{} · elemento {}", r.name, k + 1), lines });
                    }
                    let more = under.count();
                    if more > 0 {
                        let note = format!("Hay {more} elementos más bajo el cursor: acerca la vista para consultarlos.");
                        out.push(Found { title: format!("{} · … y {more} más", r.name), lines: vec![note] });
                    }
                }
                // una escena no tiene lugar en el mapa
                RefKind::Splat(_) => {}
            }
        }
        out
    }

    /// Lo que se sabe de cada capa que no es una nube: tipo, tamaño, sistema y extensión.
    pub fn layers_report(&mut self) -> String {
        let mut out = Vec::new();
        for k in 0..self.refs.len() {
            let path = self.refs[k].path.clone();
            let system = self
                .crs_of(&path)
                .map_or("sin declarar".to_string(), hipso_core::crs::name);
            let r = &self.refs[k];
            let mut l = vec![r.name.to_string()];
            let ext = |b: [f64; 4]| format!("X {:.2} a {:.2} · Y {:.2} a {:.2}", b[0], b[2], b[1], b[3]);
            match &r.kind {
                RefKind::Vector(v) => {
                    let kind = match v.kind {
                        view::GeomKind::Point => "puntos",
                        view::GeomKind::Line => "líneas",
                        view::GeomKind::Polygon => "polígonos",
                    };
                    l.push(format!("  Capa vectorial de {kind} · {} elementos · {} vértices", v.data.features.len(), v.geom.nverts));
                    l.push(format!("  Campos: {}", if v.data.fields.is_empty() { "ninguno".to_string() } else { v.data.fields.join(", ") }));
                    l.push(format!("  Extensión: {}", ext(v.data.bounds)));
                }
                RefKind::Raster { grid, .. } => {
                    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                    for v in grid.data.iter().filter(|v| v.is_finite()) {
                        lo = lo.min(*v);
                        hi = hi.max(*v);
                    }
                    l.push(format!("  Ráster de una banda · {} × {} celdas de {} m", grid.cols, grid.rows, grid.cell));
                    l.push(format!("  Valores: {lo:.3} a {hi:.3}"));
                    l.push(format!(
                        "  Extensión: {}",
                        ext([grid.x0, grid.y0, grid.x0 + grid.cols as f64 * grid.cell, grid.y0 + grid.rows as f64 * grid.cell])
                    ));
                }
                RefKind::Image(il) => {
                    if let Some(f) = il.pyr.levels.first() {
                        l.push(format!("  Imagen de {} bandas · {} × {} píxeles de {} m", il.pyr.bands, f.cols, f.rows, il.pyr.cell));
                        for (b, name) in il.pyr.band_names.iter().enumerate() {
                            if !name.is_empty() {
                                l.push(format!("    Banda {}: {name}", b + 1));
                            }
                        }
                        l.push(format!(
                            "  Extensión: {}",
                            ext([il.pyr.x0, il.pyr.y_top - f64::from(f.rows) * il.pyr.cell, il.pyr.x0 + f64::from(f.cols) * il.pyr.cell, il.pyr.y_top])
                        ));
                    }
                }
                RefKind::Splat(s) => {
                    l.push(format!("  Escena de Gaussian Splatting · {} gaussianas", s.cloud.len()));
                }
            }
            l.push(format!("  Sistema: {system}"));
            if !r.path.as_os_str().is_empty() {
                l.push(format!("  Archivo: {}", r.path.display()));
            }
            out.push(l.join("\n"));
        }
        out.join("\n\n")
    }

    /// Los polígonos de las capas de polígonos visibles, para las herramientas que cortan con
    /// polígonos.
    pub fn polygon_aois(&self) -> Vec<Aoi> {
        let mut out = Vec::new();
        for r in self.refs.iter().filter(|r| r.visible) {
            let RefKind::Vector(v) = &r.kind else {
                continue;
            };
            if v.kind != view::GeomKind::Polygon {
                continue;
            }
            for (i, f) in v.data.features.iter().enumerate().filter(|(i, _)| v.shows(*i)) {
                if let Some(ring) = f.parts.first() {
                    let mut points = ring.clone();
                    if points.len() > 1 && points.first() == points.last() {
                        points.pop();
                    }
                    out.push(Aoi {
                        name: format!("{} {}", r.name, i + 1),
                        color: v.color,
                        comment: String::new(),
                        points,
                    });
                }
            }
        }
        out
    }

    pub fn polygon_aois_cached(&mut self) -> std::sync::Arc<Vec<Aoi>> {
        let key = hash_of(
            self.refs
                .iter()
                .filter_map(|r| match &r.kind {
                    RefKind::Vector(v) if r.visible && v.kind == view::GeomKind::Polygon => {
                        Some((&r.name, v.rev, v.color, v.sym.field, &v.sym.hidden, v.sym.rest_hidden))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
        if self.aoi_cache.0 != key || self.aoi_cache.1.is_empty() {
            self.aoi_cache = (key, std::sync::Arc::new(self.polygon_aois()));
        }
        self.aoi_cache.1.clone()
    }

    /// El orden de dibujo, desde abajo: las capas bajo las nubes de puntos, las nubes como un solo
    /// elemento y las capas encima.
    pub fn order_items(&self) -> Vec<Item> {
        let n = self.refs.len();
        let slot = self.cloud_slot.min(n);
        let mut v: Vec<Item> = (0..slot).map(Item::Layer).collect();
        v.push(Item::Clouds);
        v.extend((slot..n).map(Item::Layer));
        v
    }

    /// Pone las capas (y las nubes) en el orden dado, desde abajo; la selección y los demás índices
    /// de capas siguen a su capa.
    pub fn apply_order(&mut self, items: &[Item]) {
        let n = self.refs.len();
        let layers: Vec<usize> = items
            .iter()
            .filter_map(|i| match i {
                Item::Layer(k) if *k < n => Some(*k),
                _ => None,
            })
            .collect();
        if layers.len() != n {
            return;
        }
        let mut to_new = vec![0usize; n];
        for (new, old) in layers.iter().enumerate() {
            to_new[*old] = new;
        }
        let mut taken: Vec<Option<RefLayer>> = std::mem::take(&mut self.refs)
            .into_iter()
            .map(Some)
            .collect();
        self.refs = layers.iter().filter_map(|k| taken[*k].take()).collect();
        self.cloud_slot =
            items
                .iter()
                .position(|i| *i == Item::Clouds)
                .map_or(self.cloud_slot, |p| {
                    items[..p]
                        .iter()
                        .filter(|i| matches!(i, Item::Layer(_)))
                        .count()
                });
        let fix = |o: &mut Option<usize>| {
            if let Some(i) = *o {
                *o = to_new.get(i).copied();
            }
        };
        fix(&mut self.sel_layer);
        fix(&mut self.active);
        fix(&mut self.table_layer);
        if let Some(c) = &mut self.categories
            && let Some(i) = to_new.get(c.layer)
        {
            c.layer = *i;
        }
        self.sel_layers = self
            .sel_layers
            .iter()
            .filter_map(|i| to_new.get(*i).copied())
            .collect();
        if let Some(i) = to_new.get(self.rs.layer) {
            self.rs.layer = *i;
        }
    }

    /// Añade una capa: un vector va sobre todo, un ráster o una imagen bajo las nubes de puntos
    /// (una imagen del terreno las ocultaría si no). Devuelve su índice.
    pub fn add_ref(&mut self, layer: RefLayer, under_clouds: bool) -> usize {
        if !under_clouds {
            self.refs.push(layer);
            return self.refs.len() - 1;
        }
        self.refs.insert(0, layer);
        self.cloud_slot += 1;
        for i in [&mut self.sel_layer, &mut self.active, &mut self.table_layer]
            .into_iter()
            .flatten()
        {
            *i += 1;
        }
        self.rs.layer += 1;
        if let Some(c) = &mut self.categories {
            c.layer += 1;
        }
        self.sel_layers = self.sel_layers.iter().map(|i| i + 1).collect();
        0
    }

    /// Quita una capa y mantiene correctos los índices que apuntan a capas.
    pub fn remove_ref(&mut self, k: usize) {
        if k >= self.refs.len() {
            return;
        }
        self.refs.remove(k);
        if k < self.cloud_slot {
            self.cloud_slot -= 1;
        }
        let fix = |o: &mut Option<usize>| match *o {
            Some(i) if i == k => *o = None,
            Some(i) if i > k => *o = Some(i - 1),
            _ => {}
        };
        fix(&mut self.sel_layer);
        fix(&mut self.active);
        fix(&mut self.table_layer);
        if self.categories.as_ref().is_some_and(|c| c.layer == k) {
            self.categories = None;
        } else if let Some(c) = &mut self.categories
            && c.layer > k
        {
            c.layer -= 1;
        }
        self.sel_layers = self
            .sel_layers
            .iter()
            .filter(|i| **i != k)
            .map(|i| if *i > k { i - 1 } else { *i })
            .collect();
        if self.rs.layer > k {
            self.rs.layer -= 1;
        }
        self.dig_draft.clear();
    }

    /// Quita las capas hechas a partir de un archivo (se está cargando de nuevo).
    pub fn remove_paths(&mut self, p: &Path) {
        while let Some(k) = self.refs.iter().position(|r| r.path == p) {
            self.remove_ref(k);
        }
    }

    /// Mueve una capa, o las nubes, un lugar arriba o abajo en el orden de dibujo.
    pub fn step_item(&mut self, item: Item, up: bool) {
        let mut v = self.order_items();
        let Some(at) = v.iter().position(|i| *i == item) else {
            return;
        };
        let to = if up { at + 1 } else { at.wrapping_sub(1) };
        if to < v.len() {
            v.swap(at, to);
            self.apply_order(&v);
        }
    }

    /// Lo que pueden hacer como grupo las capas seleccionadas a la vez.
    pub fn group_command(&mut self, ctx: &egui::Context, c: GroupCmd) {
        let sel: Vec<usize> = self
            .sel_layers
            .iter()
            .copied()
            .filter(|k| *k < self.refs.len())
            .collect();
        if sel.is_empty() {
            return;
        }
        match c {
            GroupCmd::Group => self.group_selected_layers(),
            GroupCmd::Batch => {
                let files: Vec<PathBuf> = sel
                    .iter()
                    .filter(|k| !matches!(self.refs[**k].kind, RefKind::Splat(_)))
                    .map(|k| self.refs[*k].source())
                    .collect();
                let title = self
                    .groups
                    .iter()
                    .find(|g| !g.cloud && self.group_layers(g.id) == sel)
                    .map_or_else(|| "selección".to_string(), |g| g.name.clone());
                self.open_batch(title, files);
            }
            GroupCmd::Leave => self.leave_group_layers(),
            GroupCmd::Show | GroupCmd::Hide => {
                for k in sel {
                    self.refs[k].visible = c == GroupCmd::Show;
                }
            }
            GroupCmd::Zoom => {
                let b = sel
                    .iter()
                    .filter_map(|k| self.layer_extent(*k))
                    .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
                if let Some(b) = b {
                    self.zoom_to_bounds(b);
                }
            }
            GroupCmd::Up | GroupCmd::Down => {
                // el bloque se mueve un lugar, conservando las capas su orden entre sí; una capa
                // que tiene el borde u otra capa seleccionada por encima se queda
                let mut v = self.order_items();
                let chosen = |i: &Item| matches!(i, Item::Layer(k) if sel.contains(k));
                if c == GroupCmd::Up {
                    for at in (0..v.len().saturating_sub(1)).rev() {
                        if chosen(&v[at]) && !chosen(&v[at + 1]) {
                            v.swap(at, at + 1);
                        }
                    }
                } else {
                    for at in 1..v.len() {
                        if chosen(&v[at]) && !chosen(&v[at - 1]) {
                            v.swap(at - 1, at);
                        }
                    }
                }
                self.apply_order(&v);
            }
            GroupCmd::PasteStyle(values) => self.paste_style(ctx, &sel, values),
            GroupCmd::Remove => {
                for k in sel.into_iter().rev() {
                    self.remove_ref(k);
                }
                self.sel_layers.clear();
                self.prune_groups();
            }
        }
    }

    /// Selecciona una capa; una vectorial pasa a ser la activa. Una herramienta de edición no se
    /// lleva a una capa que no está en edición.
    pub fn pick_layer(&mut self, k: usize) {
        self.sel_layer = Some(k);
        let Some(RefKind::Vector(v)) = self.refs.get(k).map(|r| &r.kind) else {
            return;
        };
        let editing = v.editing;
        if self.active != Some(k) {
            self.dig_draft.clear();
            if !editing && matches!(self.nav, Nav::Digitize | Nav::VecVertex | Nav::VecMove) {
                self.nav = Nav::Zoom;
            }
        }
        self.active = Some(k);
    }

    pub fn layer_command(&mut self, ctx: &egui::Context, k: usize, c: LayerCmd) {
        if k >= self.refs.len() {
            return;
        }
        match c {
            LayerCmd::Select => self.pick_layer(k),
            LayerCmd::Zoom => self.zoom_to_layer(k),
            LayerCmd::GpkgTables => {
                let path = self.refs[k].path.clone();
                self.manage_gpkg(path);
            }
            LayerCmd::Table => {
                self.pick_layer(k);
                self.table_layer = Some(k);
            }
            LayerCmd::Edit => {
                self.pick_layer(k);
                self.side = Side::Edit;
                self.toggle_editing(k);
            }
            LayerCmd::Save => self.partial_save(k),
            LayerCmd::SaveAs => self.save_layer(k, true),
            LayerCmd::Filter => self.ask_filter(k),
            LayerCmd::Bands => {
                self.rs.open = true;
                self.rs.layer = k;
            }
            LayerCmd::Rename => self.ask_layer_rename(k),
            LayerCmd::LeaveGroup => {
                let keep = std::mem::replace(&mut self.sel_layers, [k].into_iter().collect());
                self.leave_group_layers();
                self.sel_layers = keep;
            }
            LayerCmd::CopyStyle => self.copy_style(k),
            LayerCmd::PasteStyle(values) => self.paste_style(ctx, &[k], values),
            LayerCmd::Up | LayerCmd::Down => self.step_item(Item::Layer(k), c == LayerCmd::Up),
            LayerCmd::Remove => {
                self.remove_ref(k);
                self.prune_groups();
            }
        }
    }

    /// Si una herramienta de edición vectorial es la actual.
    pub fn edit_layer_on(&self) -> bool {
        matches!(
            self.nav,
            Nav::Digitize | Nav::VecSelect | Nav::VecVertex | Nav::VecMove
        )
    }

    /// Mantiene la planta y la vista 3D sobre el mismo terreno: la que se haya ampliado o
    /// desplazado en este fotograma mueve a la otra.
    pub fn sync_views(&mut self) {
        let has3d = self.layout == Layout::All;
        if !self.follow_plan || !has3d || self.store.is_none() {
            self.snap_plan = None;
            self.snap_orbit = None;
            return;
        }
        let (w, h) = self.plan_px;
        let diag_px = (w as f64).hypot(h as f64).max(1.0);
        let cur_plan = (self.plan.cx, self.plan.cy, self.plan.scale);
        let cur_orb = (self.orbit.target[0], self.orbit.target[1], self.orbit.dist);
        let plan_changed = self.snap_plan.is_none_or(|s| s != cur_plan);
        let orbit_changed = self.snap_orbit.is_some_and(|s| s != cur_orb);
        if orbit_changed && !plan_changed {
            self.plan.cx = self.orbit.target[0];
            self.plan.cy = self.orbit.target[1];
            self.plan.scale = diag_px / (self.orbit.dist / 1.2).max(1e-6);
        } else {
            self.orbit.target[0] = self.plan.cx;
            self.orbit.target[1] = self.plan.cy;
            self.orbit.dist = (1.2 * diag_px / self.plan.scale.max(1e-9)).max(1.0);
        }
        self.snap_plan = Some((self.plan.cx, self.plan.cy, self.plan.scale));
        self.snap_orbit = Some((self.orbit.target[0], self.orbit.target[1], self.orbit.dist));
        let (hw, hh) = (
            w as f64 / 2.0 / self.plan.scale,
            h as f64 / 2.0 / self.plan.scale,
        );
        self.style.window = Some([
            self.plan.cx - hw,
            self.plan.cy - hh,
            self.plan.cx + hw,
            self.plan.cy + hh,
        ]);
    }

    pub fn new_layer_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.new_layer.take() else {
            return;
        };
        if d.fields.is_empty() && d.name.is_empty() {
            d.name = format!("Capa {}", self.refs.len() + 1);
            d.fields = vec![("Nombre".to_string(), hipso_core::fieldtype::FieldType::Text)];
        }
        let (mut open, mut create) = (true, false);
        egui::Window::new("Nueva capa vectorial")
            .open(&mut open)
            .collapsible(false)
            .default_width(320.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(200.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Tipo");
                    ui.radio_value(&mut d.kind, view::GeomKind::Point, "Puntos");
                    ui.radio_value(&mut d.kind, view::GeomKind::Line, "Líneas");
                    ui.radio_value(&mut d.kind, view::GeomKind::Polygon, "Polígonos");
                });
                ui.label("Campos de la tabla");
                let mut remove = None;
                for (k, (f, ty)) in d.fields.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(f).desired_width(140.0));
                        egui::ComboBox::from_id_salt(("nl_type", k))
                            .width(120.0)
                            .selected_text(ty.name())
                            .show_ui(ui, |ui| {
                                for t in hipso_core::fieldtype::FieldType::ALL {
                                    ui.selectable_value(ty, t, t.name()).on_hover_text(t.help());
                                }
                            });
                        if ui
                            .small_button("✖")
                            .on_hover_text("Quitar este campo de la tabla")
                            .clicked()
                        {
                            remove = Some(k);
                        }
                    });
                }
                if let Some(k) = remove {
                    d.fields.remove(k);
                }
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut d.new_field)
                            .hint_text("nuevo campo")
                            .desired_width(140.0),
                    );
                    egui::ComboBox::from_id_salt("nl_new_type")
                        .width(120.0)
                        .selected_text(d.new_type.name())
                        .show_ui(ui, |ui| {
                            for t in hipso_core::fieldtype::FieldType::ALL {
                                ui.selectable_value(&mut d.new_type, t, t.name()).on_hover_text(t.help());
                            }
                        });
                    let dup = d.fields.iter().any(|(f, _)| f.trim().eq_ignore_ascii_case(d.new_field.trim()));
                    if ui.add_enabled(!dup, egui::Button::new("Añadir campo")).clicked() && !d.new_field.trim().is_empty() {
                        let f = d.new_field.trim().to_string();
                        let t = d.new_type;
                        d.fields.push((f, t));
                        d.new_field.clear();
                    }
                });
                ui.label(egui::RichText::new(format!("{}: {}", d.new_type.name(), d.new_type.help())).size(11.0).weak());
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label("GeoPackage");
                    match &d.file {
                        Some(p) => ui.label(p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())).on_hover_text(p.display().to_string()),
                        None => ui.label(egui::RichText::new("se elige al guardar").weak()),
                    };
                    if ui.button("Elegir…").on_hover_text("Crear la capa ya dentro de un GeoPackage, nuevo o existente").clicked()
                        && let Some(mut p) = crate::prefs::dialog().add_filter("GeoPackage", &["gpkg"]).set_file_name("capas.gpkg").save_file()
                    {
                        if !has_ext(&p, "gpkg") {
                            p.as_mut_os_string().push(".gpkg");
                        }
                        d.file = Some(p);
                    }
                    if d.file.is_some() && ui.button("Quitar").clicked() {
                        d.file = None;
                    }
                });
                if ui.button("Crear").clicked() {
                    create = true;
                }
            });
        if create {
            let data = view::VectorData {
                fields: d.fields.iter().map(|f| f.0.clone()).collect(),
                types: d.fields.iter().map(|f| f.1).collect(),
                polygons: d.kind == view::GeomKind::Polygon,
                points: d.kind == view::GeomKind::Point,
                ..view::VectorData::default()
            };
            let mut layer = VecLayer::new(data, d.kind);
            layer.dirty = true;
            self.add_ref(
                RefLayer {
                    name: d.name.trim().to_string(),
                    path: PathBuf::new(),
                    kind: RefKind::Vector(Box::new(layer)),
                    visible: true,
                    opacity: 1.0,
                },
                false,
            );
            let k = self.refs.len() - 1;
            self.active = Some(k);
            self.sel_layer = Some(k);
            // una capa vacía no tiene extensión que ajustar: la vista se queda donde está
            self.plan_fit = self.plan_fit && self.refs.len() > 1;
            if let Some(RefKind::Vector(v)) = self.refs.get_mut(k).map(|r| &mut r.kind) {
                v.start_editing();
            }
            self.nav = Nav::Digitize;
            self.side = Side::Edit;
            if let Some(file) = &d.file {
                let table = hipso_core::gpkg::safe_name(d.name.trim());
                self.write_gpkg_table(k, file.clone(), &table, hipso_core::gpkg::Put::Add);
            }
            self.log(format!(
                "Capa «{}» creada: digitaliza sobre la planta.",
                d.name
            ));
        } else if open {
            self.new_layer = Some(d);
        }
    }

    /// La proyección de la nube o, si no, la de una imagen del mapa.
    pub(crate) fn work_prj(&self) -> Option<String> {
        self.store.as_ref().and_then(|s| s.prj.clone()).or_else(|| {
            self.refs.iter().find_map(|r| match &r.kind {
                RefKind::Image(il) => il.pyr.epsg.and_then(hipso_core::vector::prj_for_epsg),
                _ => None,
            })
        })
        .or_else(|| {
            self.work_crs
                .or_else(|| self.clouds.iter().find_map(|p| self.crs_given.get(p).copied()))
                .and_then(hipso_core::vector::prj_for_epsg)
        })
    }

    /// Guarda una capa sobre su propia tabla de su GeoPackage, en el sistema en que estaba la
    /// tabla: solo se escriben las filas y las columnas que han cambiado.
    pub fn save_gpkg_over(&mut self, k: usize) {
        let (work, prj) = (self.project_crs(), self.work_prj());
        let work = work.or_else(|| prj.as_deref().and_then(hipso_core::vector::epsg_from_prj));
        let Some(r) = self.refs.get_mut(k) else { return };
        let RefKind::Vector(v) = &mut r.kind else { return };
        let Some(table) = v.table.clone() else { return };
        let target = v.file_epsg.or(work);
        let moved = match (work, target) {
            (Some(w), Some(t)) if hipso_core::crs::relation(w, t) == hipso_core::crs::Relation::Different => {
                let mut d = v.data.clone();
                match hipso_core::reproject::vector_data(&mut d, w, t) {
                    Ok(()) => Some(d),
                    Err(e) => {
                        v.stop_pending = false;
                        let msg = format!("No se pudo devolver la capa al sistema EPSG:{t} de la tabla: {e}");
                        self.log(msg);
                        return;
                    }
                }
            }
            _ => None,
        };
        let res = hipso_core::gpkg::save_layer(&r.path, &table, moved.as_ref().unwrap_or(&v.data), v.kind, &v.gpkg_fids);
        let msg = match res {
            Ok(done) => {
                if let Ok(pk) = hipso_core::gpkg::primary_key(&r.path, &table) {
                    set_fids(&mut v.data, &pk, &done.fids);
                }
                v.gpkg_fids = done.fids.iter().copied().collect();
                v.saved();
                let mut msg = format!(
                    "Capa guardada en la tabla «{table}» de {}: {} filas nuevas, {} cambiadas y {} borradas",
                    r.path.display(),
                    done.inserted,
                    done.updated,
                    done.deleted
                );
                if !done.columns.is_empty() {
                    msg.push_str(&format!(" ({})", done.columns.join(", ")));
                }
                msg
            }
            Err(e) => {
                v.stop_pending = false;
                format!("No se pudo guardar sobre la tabla «{table}»: {e}")
            }
        };
        self.log(msg);
        self.refresh_filtered_copy(k);
    }

    /// Guarda una capa vectorial con la proyección de la nube: sobre su archivo (o su tabla) si
    /// tiene uno y `ask` es falso; si no, pregunta antes el formato y el nombre.
    pub fn save_layer(&mut self, k: usize, ask: bool) {
        let Some(RefLayer { path, kind: RefKind::Vector(v), .. }) = self.refs.get(k) else {
            return;
        };
        let format = SAVE_FORMATS.iter().position(|f| has_ext(path, f.1) || (f.1 == "geojson" && has_ext(path, "json")));
        let (Some(format), false) = (format, ask || !path.is_file() && v.table.is_some()) else {
            self.vm.save_as = Some((k, format.unwrap_or(0)));
            return;
        };
        match SAVE_FORMATS[format].1 {
            // una capa leída de un GeoPackage se guarda sobre su propia tabla, conservando las
            // otras tablas
            "gpkg" if v.table.is_some() => self.save_gpkg_over(k),
            "kml" | "kmz" | "gml" | "gpx" | "dxf" if !v.rewrite_ok => self.vm.rewrite_loss = Some(k),
            _ => {
                let path = path.clone();
                self.write_layer_to(k, path);
            }
        }
    }

    /// Pide el nombre del archivo para el formato elegido en «Guardar como» y escribe la capa.
    pub fn save_layer_dialog(&mut self, k: usize, format: usize) {
        let (name, ext) = SAVE_FORMATS[format.min(SAVE_FORMATS.len() - 1)];
        let dir = self
            .clouds
            .first()
            .map_or_else(|| PathBuf::from("."), |c| hipso_core::paths::results_dir(c));
        let Some(RefLayer { path, name: layer, kind: RefKind::Vector(v), .. }) = self.refs.get(k) else {
            return;
        };
        let stem = v.table.clone().unwrap_or_else(|| hipso_core::paths::stem(Path::new(layer)));
        let chosen = crate::prefs::dialog()
            .add_filter(name, &[ext])
            .set_directory(match path.parent().filter(|p| p.is_dir()) {
                Some(p) => p.to_path_buf(),
                None => dir,
            })
            .set_file_name(format!("{stem}.{ext}"))
            .save_file();
        match chosen {
            Some(mut p) => {
                if !has_ext(&p, ext) {
                    p.as_mut_os_string().push(format!(".{ext}"));
                }
                // en un GeoPackage que ya existe se elige la tabla: el resto no se toca
                if ext == "gpkg" && p.is_file() {
                    let tables = hipso_core::gpkg::layers(&p).map(|l| l.into_iter().map(|l| l.table).collect()).unwrap_or_default();
                    let name = hipso_core::gpkg::safe_name(&stem);
                    self.vm.gpkg_target = Some(crate::vecmore::GpkgTarget { layer: k, path: p, tables, name });
                } else if ext == "gpkg" {
                    let name = hipso_core::gpkg::safe_name(&hipso_core::paths::stem(&p));
                    self.write_gpkg_table(k, p, &name, hipso_core::gpkg::Put::Add);
                } else {
                    self.write_layer_to(k, p);
                }
            }
            None => {
                if let Some(RefKind::Vector(v)) = self.refs.get_mut(k).map(|r| &mut r.kind) {
                    v.stop_pending = false;
                }
            }
        }
    }

    /// Escribe la capa como la tabla `table` de un GeoPackage, que pasa a ser la suya.
    pub fn write_gpkg_table(&mut self, k: usize, path: PathBuf, table: &str, mode: hipso_core::gpkg::Put) {
        let prj = self.work_prj();
        let epsg = prj.as_deref().and_then(hipso_core::vector::epsg_from_prj);
        let Some(r) = self.refs.get_mut(k) else { return };
        let RefKind::Vector(v) = &mut r.kind else { return };
        if v.filter.is_some()
            && mode == hipso_core::gpkg::Put::Replace
            && path == r.path
            && v.table.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(table))
        {
            v.stop_pending = false;
            self.fail("La capa está filtrada: sustituir su tabla borraría los registros ocultos".to_string());
            return;
        }
        let fids = hipso_core::gpkg::new_fids(&v.data);
        let res = hipso_core::gpkg::put_table(&path, &hipso_core::gpkg::Table { name: table, data: &v.data, kind: v.kind, epsg }, mode);
        let msg = match res {
            Ok(()) => {
                set_fids(&mut v.data, "fid", &fids);
                v.gpkg_fids = fids.into_iter().collect();
                v.table = Some(table.to_string());
                v.filter = None;
                v.filtered = None;
                v.gpkg_shared = hipso_core::gpkg::layers(&path).is_ok_and(|l| l.len() > 1);
                v.file_epsg = epsg;
                v.saved();
                r.path = path.clone();
                r.name = path.file_name().map_or(r.name.clone(), |n| n.to_string_lossy().into_owned());
                if v.gpkg_shared {
                    r.name = format!("{} · {table}", r.name);
                }
                format!("Capa guardada en la tabla «{table}» de {}", path.display())
            }
            Err(e) => {
                v.stop_pending = false;
                format!("No se pudo guardar la capa: {e}")
            }
        };
        let saved = msg.starts_with("Capa guardada");
        self.log(msg);
        if saved {
            self.save_gpkg_style(k, false);
        }
    }

    /// Guarda la simbología de la capa `k` dentro de su GeoPackage.
    pub fn save_gpkg_style(&mut self, k: usize, say: bool) {
        let style = self.style_json(k);
        let Some(r) = self.refs.get(k) else { return };
        let RefKind::Vector(v) = &r.kind else { return };
        let (Some(table), Some(style)) = (v.table.clone(), style) else { return };
        match hipso_core::gpkg::set_style(&r.path, &table, &style) {
            Ok(()) => {
                if say {
                    self.log(format!("Simbología guardada en la tabla «{table}» de {}", self.refs[k].path.display()));
                }
            }
            Err(e) => self.log(format!("No se pudo guardar la simbología: {e}")),
        }
    }

    fn write_layer_to(&mut self, k: usize, path: PathBuf) {
        let prj = self.work_prj();
        let Some(r) = self.refs.get_mut(k) else {
            return;
        };
        let RefKind::Vector(v) = &mut r.kind else {
            return;
        };
        if v.filter.is_some() && path == r.path {
            v.stop_pending = false;
            self.fail("La capa está filtrada: guardarla sobre su archivo borraría los registros ocultos. Guárdala con otro nombre o quita el filtro".to_string());
            return;
        }
        let keeps_z = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) || hipso_core::paths::is_gpkg(&path);
        let res = match (&v.heights, keeps_z) {
            (Some(h), true) => {
                let h = h.clone();
                hipso_core::vector::write_layer_z(&path, &v.data, v.kind, prj.as_deref(), Some(&move |x, y| h.at(x, y)))
            }
            _ => hipso_core::vector::write_layer(&path, &v.data, v.kind, prj.as_deref()),
        };
        match res {
            Ok(()) => {
                r.path = path.clone();
                r.name = path
                    .file_name()
                    .map_or(r.name.clone(), |n| n.to_string_lossy().into_owned());
                v.saved();
                v.rewrite_ok = true;
                v.table = None;
                v.filter = None;
                v.filtered = None;
                v.gpkg_fids.clear();
                v.file_epsg = prj.as_deref().and_then(hipso_core::vector::epsg_from_prj);
                // un campo de más de 10 caracteres no cabe en un .dbf: se avisa de cómo ha quedado
                let shortened: Vec<String> = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) {
                    hipso_core::vector::dbf_names(&v.data.fields)
                        .into_iter()
                        .filter(|(short, long)| short != long)
                        .map(|(short, long)| format!("{long} → {short}"))
                        .collect()
                } else {
                    Vec::new()
                };
                if !shortened.is_empty() {
                    self.log(format!(
                        "Nombres de campo recortados a los 10 caracteres del shapefile ({}); los largos quedan en el archivo _campos.txt.",
                        shortened.join(", ")
                    ));
                }
                let msg = if prj.is_some() {
                    format!("Capa guardada: {}", path.display())
                } else {
                    format!(
                        "Capa guardada sin sistema de coordenadas (la nube no declara el suyo): {}",
                        path.display()
                    )
                };
                self.log(msg);
            }
            Err(e) => {
                v.stop_pending = false;
                self.log(format!("No se pudo guardar la capa: {e}"));
            }
        }
    }
}

/// Los formatos en los que se guarda una capa vectorial (nombre y extensión): los mismos que se
/// leen.
pub const SAVE_FORMATS: [(&str, &str); 10] = [
    ("GeoPackage", "gpkg"),
    ("Shapefile", "shp"),
    ("GeoJSON", "geojson"),
    ("GML", "gml"),
    ("KML", "kml"),
    ("KMZ", "kmz"),
    ("FlatGeobuf", "fgb"),
    ("GPX", "gpx"),
    ("DXF", "dxf"),
    ("GeoParquet", "parquet"),
];

/// Deja en el campo identificador `pk` de la capa (que se añade si no lo tiene) los
/// identificadores con que ha quedado guardada.
fn set_fids(data: &mut view::VectorData, pk: &str, fids: &[i64]) {
    let c = match data.fields.iter().position(|f| f.trim().eq_ignore_ascii_case(pk)) {
        Some(c) => c,
        None => data.add_field(pk, hipso_core::fieldtype::FieldType::Integer),
    };
    for (i, id) in fids.iter().enumerate() {
        if let Some(t) = data.text.get_mut(i).and_then(|r| r.get_mut(c)) {
            *t = id.to_string();
        }
        if let Some(n) = data.num.get_mut(i).and_then(|r| r.get_mut(c)) {
            *n = *id as f64;
        }
    }
}

fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Un elemento del orden de dibujo: una capa o las nubes de puntos juntas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Layer(usize),
    Clouds,
}

/// Órdenes para las capas seleccionadas a la vez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupCmd {
    /// Procesarlas por lotes con una herramienta.
    Batch,
    /// Reunirlas en un grupo nuevo.
    Group,
    /// Sacarlas del grupo en que estén.
    Leave,
    Show,
    Hide,
    Zoom,
    Up,
    Down,
    PasteStyle(crate::style_copy::Values),
    Remove,
}

/// Lo que pide el panel de capas a una capa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerCmd {
    Select,
    Zoom,
    Table,
    /// La ventana de las tablas de su GeoPackage.
    GpkgTables,
    Filter,
    Edit,
    Save,
    SaveAs,
    Bands,
    Rename,
    /// Sacarla del grupo en que está.
    LeaveGroup,
    CopyStyle,
    PasteStyle(crate::style_copy::Values),
    Up,
    Down,
    Remove,
}

/// Un polígono regular relleno (un punto) como abanico de triángulos en una malla.
fn disc(mesh: &mut egui::Mesh, c: Pos2, r: f32, sides: u32, col: Color32) {
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, col);
    for k in 0..sides {
        let a = std::f32::consts::TAU * k as f32 / sides as f32;
        mesh.colored_vertex(c + Vec2::new(a.cos(), a.sin()) * r, col);
    }
    for k in 0..sides {
        mesh.add_triangle(base, base + 1 + k, base + 1 + (k + 1) % sides);
    }
}



// ------------------------------------------------------------------------ Gaussian Splatting

pub struct SplatJob {
    path: PathBuf,
    /// La escena y, si salió de una nube de puntos, la nota de cuántos puntos se tomaron.
    rx: std::sync::mpsc::Receiver<Result<(hipso_core::splat::SplatCloud, String), String>>,
    started: std::time::Instant,
}

impl App {
    /// Abre una escena de Gaussian Splatting como capa y su ventana. La lectura va en un hilo. Una
    /// nube de puntos (LAS o LAZ) se convierte en el momento, sin escribir ningún archivo.
    pub fn add_splat(&mut self, ctx: &egui::Context, p: PathBuf) {
        if !crate::splat_view::ready() {
            self.log("Las escenas de Gaussian Splatting se dibujan con la tarjeta gráfica y necesitan el renderizador wgpu. Arranca con HIPSO_RENDERER=wgpu, o cámbialo en Ajustes.");
            return;
        }
        if self.splat_loading.iter().any(|j| j.path == p) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (src, repaint) = (p.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("splat-read".into())
            .spawn(move || {
                let cloud_file = src.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz")
                });
                let r = if cloud_file {
                    hipso_core::export::splat_cloud(&src).map(|(c, taken, total)| {
                        let note = if taken < total {
                            format!(" (un punto de cada {}: {taken} de {total})", total.div_ceil(taken.max(1)))
                        } else {
                            String::new()
                        };
                        (c, note)
                    })
                } else {
                    hipso_core::splat::read(&src).map(|c| (c, String::new()))
                };
                let _ = tx.send(r.map_err(|e| e.to_string()));
                repaint.request_repaint();
            });
        if spawned.is_err() {
            self.log(format!("No se pudo leer {}", p.display()));
            return;
        }
        let is_cloud = p.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz")
        });
        self.log(if is_cloud {
            format!("Convirtiendo la nube {} en escena…", p.display())
        } else {
            format!("Leyendo la escena {}…", p.display())
        });
        self.splat_loading.push(SplatJob {
            path: p,
            rx,
            started: std::time::Instant::now(),
        });
    }

    /// Recoge las escenas que terminaron de leerse y las añade como capas.
    pub fn poll_splats(&mut self, ctx: &egui::Context) {
        if self.splat_loading.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        for (k, j) in self.splat_loading.iter().enumerate() {
            if let Ok(r) = j.rx.try_recv() {
                finished.push((k, r));
            }
        }
        for (k, r) in finished.into_iter().rev() {
            let job = self.splat_loading.remove(k);
            match r {
                Ok((cloud, note)) => {
                    let n = cloud.len();
                    if n > crate::splat_view::capacity() {
                        self.log(format!(
                            "La escena {} tiene {n} gaussianas y la tarjeta gráfica admite {}: no se abre.",
                            job.path.display(),
                            crate::splat_view::capacity()
                        ));
                        continue;
                    }
                    self.remove_paths(&job.path);
                    let name = job
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut layer = crate::splat_view::SplatLayer::new(cloud, ctx);
                    // si la escena viene de un proyecto, con sus ajustes; si no, la ventana se abre
                    let (mut visible, mut window) = (true, true);
                    if let Some((j, vis)) = self.splat_restore.remove(&job.path) {
                        let s = crate::splat_view::Settings::from_json(&j, &layer);
                        layer.apply(&s);
                        (visible, window) = (vis, s.window);
                    }
                    let at = self.add_ref(
                        RefLayer {
                            opacity: 1.0,
                            name,
                            path: job.path.clone(),
                            kind: RefKind::Splat(Box::new(layer)),
                            visible,
                        },
                        false,
                    );
                    self.sel_layer = Some(at);
                    if window {
                        self.splat_win = Some(job.path.clone());
                    }
                    self.log(format!(
                        "Escena abierta: {} gaussianas{note} en {:.1} s.",
                        n,
                        job.started.elapsed().as_secs_f64()
                    ));
                }
                Err(e) => self.fail(format!("No se pudo abrir {}: {e}", job.path.display())),
            }
        }
        if !self.splat_loading.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// La ventana aparte con la escena abierta: comparte el contexto y el renderizador del
    /// programa, de modo que sigue su tema y se cierra con él.
    pub fn splat_window(&mut self, ctx: &egui::Context) {
        let Some(path) = self.splat_win.clone() else {
            return;
        };
        let Some(k) = self
            .refs
            .iter()
            .position(|r| r.path == path && matches!(r.kind, RefKind::Splat(_)))
        else {
            self.splat_win = None;
            return;
        };
        let background = color32(self.style.background);
        let title = format!("{} · {}", crate::brand::NAME, self.refs[k].name);
        let name = self.refs[k].name.clone();
        let visible = self.refs[k].visible;
        let RefKind::Splat(layer) = &mut self.refs[k].kind else {
            return;
        };
        // `--splat-bench`: gira la cámara sin parar; a los 4 s cuenta los fotogramas de 8 s, los
        // imprime y sale
        let mut bench = self.splat_bench.take();
        if let Some((start, frames)) = &mut bench {
            ctx.request_repaint();
            let t = start.elapsed().as_secs_f64();
            if t >= 4.0 {
                *frames += 1;
            }
            if t >= 12.0 {
                eprintln!(
                    "Visor de splats ({}, {} gaussianas): {} fotogramas en 8 s = {:.1} por segundo",
                    crate::RENDERER.get().copied().unwrap_or("?"),
                    layer.cloud.len(),
                    frames,
                    *frames as f64 / 8.0
                );
                std::process::exit(0);
            }
            layer.orbit.yaw += 0.01;
        }
        let mut close = false;
        let mut body = |ui: &mut egui::Ui| {
            egui::Panel::top("splat_controls").show(ui, |ui| {
                crate::splat_view::controls(ui, layer);
            });
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ui, |ui| {
                    crate::splat_view::show(ui, layer, background, &name, visible);
                });
        };
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("hipso_splat_viewer"),
            egui::ViewportBuilder::default()
                .with_title(title)
                .with_icon(crate::brand::app_icon())
                .with_inner_size([1100.0, 720.0])
                .with_min_inner_size([480.0, 320.0]),
            |ctx, _class| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, &mut body);
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            },
        );
        self.splat_bench = bench;
        if close {
            self.splat_win = None;
        }
    }

    /// El botón *Visor de splats*: cierra la ventana si está abierta; si no, abre la de la escena
    /// seleccionada o de la primera que haya, y sin ninguna pide el archivo.
    pub fn toggle_splat(&mut self, ctx: &egui::Context) {
        if self.splat_win.take().is_some() {
            return;
        }
        let is_splat = |r: &RefLayer| matches!(r.kind, RefKind::Splat(_));
        let at = self
            .sel_layer
            .filter(|k| self.refs.get(*k).is_some_and(is_splat))
            .or_else(|| self.refs.iter().position(is_splat));
        if let Some(k) = at {
            self.splat_win = Some(self.refs[k].path.clone());
            return;
        }
        let files = crate::prefs::dialog()
            .add_filter("Escenas y nubes de puntos", &["ply", "splat", "las", "laz"])
            .pick_files()
            .unwrap_or_default();
        for f in files {
            self.add_splat(ctx, f);
        }
    }

    pub fn splat_tab(&mut self, ui: &mut egui::Ui, k: usize) {
        if let RefKind::Splat(l) = &mut self.refs[k].kind {
            crate::splat_view::controls(ui, l);
        }
        if ui.button("Abrir el visor").clicked() {
            self.splat_win = Some(self.refs[k].path.clone());
        }
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    fn layer(name: &str) -> RefLayer {
        RefLayer {
            name: name.to_string(),
            path: PathBuf::from(format!("/tmp/{name}.shp")),
            kind: RefKind::Vector(Box::new(VecLayer::new(
                view::VectorData::default(),
                view::GeomKind::Polygon,
            ))),
            visible: true,
            opacity: 1.0,
        }
    }

    fn names(a: &App) -> Vec<String> {
        a.order_items()
            .iter()
            .map(|i| match i {
                Item::Layer(k) => a.refs[*k].name.clone(),
                Item::Clouds => "NUBES".to_string(),
            })
            .collect()
    }

    #[test]
    fn the_clouds_move_through_the_layers_as_one_item() {
        let mut a = App::default();
        for n in ["a", "b", "c"] {
            a.add_ref(layer(n), false);
        }
        assert_eq!(names(&a), ["NUBES", "a", "b", "c"]);
        a.step_item(Item::Clouds, true);
        a.step_item(Item::Clouds, true);
        assert_eq!(names(&a), ["a", "b", "NUBES", "c"]);
        assert_eq!(a.cloud_slot, 2);
        a.sel_layer = Some(1);
        a.step_item(Item::Layer(1), true);
        assert_eq!(names(&a), ["a", "NUBES", "b", "c"]);
        assert_eq!(a.refs[a.sel_layer.unwrap_or(99)].name, "b");
        a.step_item(Item::Clouds, true);
        a.step_item(Item::Clouds, true);
        assert_eq!(names(&a), ["a", "b", "c", "NUBES"]);
        a.step_item(Item::Clouds, true);
        assert_eq!(names(&a), ["a", "b", "c", "NUBES"]);
    }

    #[test]
    fn layers_selected_together_hide_move_and_go_as_a_group() {
        let mut a = App::default();
        for n in ["a", "b", "c", "d", "e"] {
            a.add_ref(layer(n), false);
        }
        a.sel_layer = Some(3);
        a.sel_layers = [1, 3].into_iter().collect();
        a.group_command(&egui::Context::default(), GroupCmd::Hide);
        let vis: Vec<bool> = a.refs.iter().map(|r| r.visible).collect();
        assert_eq!(vis, [true, false, true, false, true]);
        a.group_command(&egui::Context::default(), GroupCmd::Show);
        assert!(a.refs.iter().all(|r| r.visible));
        // subir: el bloque sube un lugar, conservando su orden; la selección sigue a sus capas
        a.group_command(&egui::Context::default(), GroupCmd::Up);
        assert_eq!(names(&a), ["NUBES", "a", "c", "b", "e", "d"]);
        assert_eq!(a.sel_layers.len(), 2);
        assert!(a.sel_layers.iter().all(|k| ["b", "d"].contains(&a.refs[*k].name.as_str())));
        // arriba del todo una capa se queda mientras las otras todavía suben
        a.group_command(&egui::Context::default(), GroupCmd::Up);
        assert_eq!(names(&a), ["NUBES", "a", "c", "e", "b", "d"]);
        a.group_command(&egui::Context::default(), GroupCmd::Down);
        assert_eq!(names(&a), ["NUBES", "a", "c", "b", "d", "e"]);
        a.group_command(&egui::Context::default(), GroupCmd::Remove);
        assert_eq!(names(&a), ["NUBES", "a", "c", "e"]);
        assert!(a.sel_layers.is_empty());
    }

    #[test]
    fn a_new_raster_goes_under_the_clouds_and_a_vector_over_them() {
        let mut a = App::default();
        a.add_ref(layer("v1"), false);
        a.sel_layer = Some(0);
        let k = a.add_ref(layer("ortofoto"), true);
        assert_eq!(k, 0);
        assert_eq!(a.refs[a.sel_layer.unwrap_or(99)].name, "v1");
        a.add_ref(layer("v2"), false);
        assert_eq!(names(&a), ["ortofoto", "NUBES", "v1", "v2"]);
    }

    #[test]
    fn removing_and_dragging_keep_the_slot_right() {
        let mut a = App::default();
        a.add_ref(layer("r1"), true);
        a.add_ref(layer("r2"), true);
        a.add_ref(layer("v1"), false);
        assert_eq!(names(&a), ["r2", "r1", "NUBES", "v1"]);
        a.remove_ref(0);
        assert_eq!(names(&a), ["r1", "NUBES", "v1"]);
        // todo el orden de una vez, como hace un arrastre: v1 al fondo
        let items = vec![Item::Layer(1), Item::Layer(0), Item::Clouds];
        a.apply_order(&items);
        assert_eq!(names(&a), ["v1", "r1", "NUBES"]);
        assert_eq!(a.cloud_slot, 2);
    }
}

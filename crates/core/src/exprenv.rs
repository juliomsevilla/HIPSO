//! El entorno de las expresiones de campo (`fieldcalc`): las demás capas cargadas y las relaciones
//! entre tablas, para que una expresión pueda preguntar por lo que hay en otra capa (qué parcelas
//! cruza una línea, a qué distancia está el punto más cercano, cuántas filas hijas tiene un
//! elemento). Guarda lo caro de calcular (el índice espacial de cada capa, la geometría de cada
//! elemento, las claves de una relación) la primera vez que una expresión lo pide.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use geo::{Distance, Euclidean, Geometry};

use crate::rtree::RTree;
use crate::vecops::{bbox, geometry_of};
use crate::view::{GeomKind, VectorData};

#[derive(Clone, Copy)]
pub struct Layer<'a> {
    pub name: &'a str,
    pub data: &'a VectorData,
    pub kind: GeomKind,
}

/// Una relación de uno a muchos entre dos capas: cada elemento de `parent` tiene como hijos los
/// elementos de `child` cuyo `child_field` vale lo que su `parent_field`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub name: String,
    pub parent: String,
    pub parent_field: String,
    pub child: String,
    pub child_field: String,
}

struct SpatialCache {
    boxes: Vec<[f64; 4]>,
    tree: RTree,
    geoms: Vec<OnceCell<Option<Geometry<f64>>>>,
}

/// Las capas y las relaciones que ven las expresiones, y la capa que se está evaluando.
pub struct Env<'a> {
    /// El nombre de la capa en la que se evalúa (las relaciones se buscan por él).
    pub current: &'a str,
    pub layers: Vec<Layer<'a>>,
    pub links: Vec<Link>,
    /// Con capas en grados, las superficies, longitudes y distancias se miden en metros.
    pub metric: Option<Rc<crate::metric::Metric>>,
    spatial: RefCell<HashMap<usize, Rc<SpatialCache>>>,
    keys: RefCell<HashMap<(usize, String), Rc<HashMap<String, Vec<usize>>>>>,
}

/// El nombre de una capa tal como se compara: sin mayúsculas, sin espacios sobrantes y sin el
/// « · tabla» que añade un GeoPackage.
fn plain(name: &str) -> String {
    let base = name.split(" · ").next().unwrap_or(name).trim().to_lowercase();
    // y sin la extensión del archivo (`parcelas.geojson` se llama también `parcelas`)
    match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=7).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem.to_string(),
        _ => base,
    }
}

/// Si dos nombres son el de la misma capa: iguales sin mayúsculas, sin la extensión del archivo y
/// sin el « · tabla» de un GeoPackage.
pub fn same_layer(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim()) || plain(a) == plain(b)
}

/// La clave con la que se emparejan los valores de una relación: el texto sin espacios, y un
/// número como número (de modo que `1` y `1.0` sean la misma clave).
pub fn key_of(text: &str) -> String {
    let t = text.trim();
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() => crate::vecops::nice(x),
        _ => t.to_lowercase(),
    }
}

impl<'a> Env<'a> {
    pub fn new(current: &'a str, layers: Vec<Layer<'a>>, links: Vec<Link>) -> Self {
        Self { current, layers, links, metric: None, spatial: RefCell::default(), keys: RefCell::default() }
    }

    pub fn with_metric(mut self, metric: Option<crate::metric::Metric>) -> Self {
        self.metric = metric.map(Rc::new);
        self
    }

    /// Los anillos tal como se miden.
    pub fn measured<'p>(&self, parts: &'p [Vec<[f64; 2]>]) -> Cow<'p, [Vec<[f64; 2]>]> {
        match &self.metric {
            Some(m) => m.parts(parts),
            None => Cow::Borrowed(parts),
        }
    }

    /// Un entorno sin otras capas ni relaciones.
    pub fn empty() -> Self {
        Self::new("", Vec::new(), Vec::new())
    }

    pub fn layer_index(&self, name: &str) -> Option<usize> {
        let want = plain(name);
        self.layers.iter().position(|l| l.name.trim().eq_ignore_ascii_case(name.trim())).or_else(|| self.layers.iter().position(|l| plain(l.name) == want))
    }

    pub fn link(&self, name: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.name.trim().eq_ignore_ascii_case(name.trim()))
    }

    fn spatial(&self, i: usize) -> Rc<SpatialCache> {
        if let Some(c) = self.spatial.borrow().get(&i) {
            return c.clone();
        }
        let l = self.layers[i];
        let boxes: Vec<[f64; 4]> = l.data.features.iter().map(|f| bbox(&self.measured(&f.parts))).collect();
        let c = Rc::new(SpatialCache {
            tree: RTree::new(&boxes),
            geoms: (0..boxes.len()).map(|_| OnceCell::new()).collect(),
            boxes,
        });
        self.spatial.borrow_mut().insert(i, c.clone());
        c
    }

    /// Los elementos de la capa `i` cuya caja toca `b`, en el orden de la capa.
    pub fn candidates(&self, i: usize, b: [f64; 4]) -> Vec<usize> {
        if b.iter().any(|v| !v.is_finite()) {
            return Vec::new();
        }
        let mut hits = self.spatial(i).tree.query(b);
        hits.sort_unstable();
        hits
    }

    pub fn geometry(&self, i: usize, row: usize) -> Option<Geometry<f64>> {
        let c = self.spatial(i);
        c.geoms.get(row)?.get_or_init(|| geometry_of(&self.measured(&self.layers[i].data.features[row].parts), self.layers[i].kind)).clone()
    }

    /// La distancia del elemento más cercano de la capa `i` a `g`, y cuál es. Se busca por ventanas
    /// cada vez mayores, y una vez hallado un elemento se comprueba lo que cabe a menos de su
    /// distancia.
    pub fn nearest(&self, i: usize, g: &Geometry<f64>, b: [f64; 4]) -> Option<(usize, f64)> {
        let c = self.spatial(i);
        if c.boxes.is_empty() || b.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let all = c.boxes.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |a, x| {
            if x.iter().all(|v| v.is_finite()) { [a[0].min(x[0]), a[1].min(x[1]), a[2].max(x[2]), a[3].max(x[3])] } else { a }
        });
        let span = (all[2].max(b[2]) - all[0].min(b[0])).max(all[3].max(b[3]) - all[1].min(b[1])).max(1e-9);
        let mut r = ((b[2] - b[0]).max(b[3] - b[1]) / 2.0).max(span / 1e4);
        let best = |rows: &[usize]| -> Option<(usize, f64)> {
            rows.iter()
                .filter_map(|&k| self.geometry(i, k).map(|h| (k, Euclidean.distance(g, &h))))
                .min_by(|x, y| x.1.total_cmp(&y.1))
        };
        loop {
            let win = [b[0] - r, b[1] - r, b[2] + r, b[3] + r];
            let rows = self.candidates(i, win);
            if let Some((k, d)) = best(&rows) {
                // el más cercano de todos cabe a menos de d de la caja: se revisa esa ventana
                let win2 = [b[0] - d, b[1] - d, b[2] + d, b[3] + d];
                if d <= r {
                    return Some((k, d));
                }
                return best(&self.candidates(i, win2));
            }
            if r > span * 2.0 {
                return None;
            }
            r *= 4.0;
        }
    }

    /// Los elementos de la capa `i` por clave de su campo `field`: cada clave con sus filas.
    pub fn index(&self, i: usize, field: &str) -> Option<Rc<HashMap<String, Vec<usize>>>> {
        let id = (i, field.trim().to_lowercase());
        if let Some(m) = self.keys.borrow().get(&id) {
            return Some(m.clone());
        }
        let d = self.layers[i].data;
        let c = d.fields.iter().position(|f| f.trim().eq_ignore_ascii_case(field.trim()))?;
        let mut m: HashMap<String, Vec<usize>> = HashMap::new();
        for (row, r) in d.text.iter().enumerate() {
            let t = r.get(c).map_or("", String::as_str);
            if !t.trim().is_empty() {
                m.entry(key_of(t)).or_default().push(row);
            }
        }
        let m = Rc::new(m);
        self.keys.borrow_mut().insert(id, m.clone());
        Some(m)
    }
}

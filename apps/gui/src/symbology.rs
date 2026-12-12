//! Simbología de las capas, al estilo de un SIG de escritorio: rampas de color y, para los
//! vectores, los cuatro visualizadores (símbolo único, valores únicos, colores graduados, símbolos
//! proporcionales) y las etiquetas.

use hipso_core::view::VectorData;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Tope de categorías: los valores que no caben se dibujan como «resto».
pub const MAX_CATEGORIES: usize = 10_000;

/// Orden de las categorías: los números por su valor (2 antes que 10) y delante del texto.
pub fn cmp_values(a: &str, b: &str) -> Ordering {
    cmp_keyed((sort_key(a), a), (sort_key(b), b))
}

fn sort_key(s: &str) -> (u8, f64) {
    // el vacío va delante, como en el orden alfabético
    match s.parse::<f64>() {
        Ok(x) => (1, x),
        Err(_) => (if s.is_empty() { 0 } else { 2 }, 0.0),
    }
}

fn cmp_keyed((ka, a): ((u8, f64), &str), (kb, b): ((u8, f64), &str)) -> Ordering {
    ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then_with(|| a.cmp(b))
}

/// Una entrada de la leyenda de valores únicos: una categoría o un grupo de ellas.
pub struct Entry {
    pub members: Vec<usize>,
}

/// Rampas de color con nombre de cinco paradas, de bajo a alto.
pub const RAMPS: [(&str, [[u8; 3]; 5]); 8] = [
    (
        "Azul–rojo",
        [
            [40, 60, 220],
            [30, 190, 230],
            [70, 210, 70],
            [250, 220, 40],
            [225, 40, 30],
        ],
    ),
    (
        "Viridis",
        [
            [68, 1, 84],
            [59, 82, 139],
            [33, 145, 140],
            [94, 201, 98],
            [253, 231, 37],
        ],
    ),
    (
        "Rojo–amarillo–verde",
        [
            [215, 25, 28],
            [253, 174, 97],
            [255, 255, 191],
            [166, 217, 106],
            [26, 150, 65],
        ],
    ),
    (
        "Amarillo–marrón",
        [
            [255, 255, 204],
            [254, 217, 118],
            [254, 153, 41],
            [217, 95, 14],
            [102, 37, 6],
        ],
    ),
    (
        "Blancos–azules",
        [
            [239, 243, 255],
            [189, 215, 231],
            [107, 174, 214],
            [49, 130, 189],
            [8, 81, 156],
        ],
    ),
    (
        "Tierra",
        [
            [40, 90, 60],
            [120, 150, 70],
            [200, 180, 100],
            [160, 110, 70],
            [250, 250, 250],
        ],
    ),
    (
        "Espectral",
        [
            [43, 131, 186],
            [171, 221, 164],
            [255, 255, 191],
            [253, 174, 97],
            [215, 25, 28],
        ],
    ),
    (
        "Grises",
        [
            [0, 0, 0],
            [64, 64, 64],
            [128, 128, 128],
            [192, 192, 192],
            [255, 255, 255],
        ],
    ),
];

/// El lugar de la rampa de grises en `RAMPS`: la del pseudocolor por defecto.
pub const GREYS: usize = RAMPS.len() - 1;

/// Colores distintos para categorías.
pub const PALETTE: [[u8; 3]; 12] = [
    [141, 211, 199],
    [255, 255, 179],
    [190, 186, 218],
    [251, 128, 114],
    [128, 177, 211],
    [253, 180, 98],
    [179, 222, 105],
    [252, 205, 229],
    [188, 128, 189],
    [204, 235, 197],
    [255, 237, 111],
    [217, 217, 217],
];

/// El valor de `ramp` con el que los valores únicos toman los colores distintos de [`PALETTE`]
/// en vez de repartirse por una rampa.
pub const CATEGORICAL: usize = RAMPS.len();

/// El color de la paleta `ramp` en `t` de 0…1 (invertida cuando `invert`).
pub fn ramp_rgb(ramp: usize, t: f64, invert: bool) -> [u8; 3] {
    crate::palettes::interpolate(&crate::palettes::get(ramp).colors, t, invert)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SymKind {
    #[default]
    Single,
    Unique,
    Graduated,
    Proportional,
}

impl SymKind {
    pub const ALL: [SymKind; 4] = [
        SymKind::Single,
        SymKind::Unique,
        SymKind::Graduated,
        SymKind::Proportional,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SymKind::Single => "Símbolo único",
            SymKind::Unique => "Valores únicos",
            SymKind::Graduated => "Colores graduados",
            SymKind::Proportional => "Tamaño proporcional",
        }
    }
}

/// Cómo se distinguen los elementos de una capa.
#[derive(Clone, Debug)]
pub struct Symbology {
    pub kind: SymKind,
    pub field: Option<usize>,
    pub ramp: usize,
    pub invert: bool,
    pub classes: usize,
    pub method: hipso_core::classify::Method,
    /// Desviación típica: ancho del intervalo, en desviaciones típicas.
    pub sd_step: f64,
    /// Graduado: `clases + 1` límites de clase.
    pub breaks: Vec<f64>,
    /// Graduado: un color por clase. Único: uno por categoría.
    pub colors: Vec<[u8; 3]>,
    /// Único: los valores distintos, ordenados.
    pub categories: Vec<String>,
    /// La clave de orden de cada categoría: calcularla en cada comparación triplicaba lo que
    /// cuesta dar color a un elemento.
    keys: Vec<(u8, f64)>,
    /// Único: el nombre en la leyenda de cada categoría (vacío, su valor). Las que comparten uno
    /// forman un grupo, con un solo color.
    pub labels: Vec<String>,
    /// Único: cuántos elementos tiene cada categoría, y cuántos no están en ninguna.
    pub counts: Vec<usize>,
    pub rest: usize,
    pub rest_color: [u8; 3],
    /// Único: las categorías que no se dibujan ni se pueden pulsar en el mapa.
    pub hidden: Vec<bool>,
    pub rest_hidden: bool,
    /// Único: valores distintos que pasan del tope.
    pub omitted: usize,
    /// El color y el nombre de las categorías que se quedaron sin elementos: deshacer un borrado
    /// no debe perderlos.
    forgotten: HashMap<String, ([u8; 3], String, bool)>,
    /// Proporcional: radio en píxeles en el menor y el mayor valor, y esos valores.
    pub size: (f32, f32),
    pub range: (f64, f64),
}

impl Default for Symbology {
    fn default() -> Self {
        Self {
            kind: SymKind::Single,
            field: None,
            ramp: 0,
            invert: false,
            classes: 5,
            method: hipso_core::classify::Method::Equal,
            sd_step: 1.0,
            breaks: Vec::new(),
            colors: Vec::new(),
            categories: Vec::new(),
            keys: Vec::new(),
            labels: Vec::new(),
            counts: Vec::new(),
            rest: 0,
            rest_color: GREY,
            hidden: Vec::new(),
            rest_hidden: false,
            omitted: 0,
            forgotten: HashMap::new(),
            size: (3.0, 14.0),
            range: (0.0, 1.0),
        }
    }
}

const GREY: [u8; 3] = [150, 150, 150];

impl Symbology {
    pub fn numeric_fields(data: &VectorData) -> Vec<usize> {
        (0..data.fields.len())
            .filter(|&c| {
                // los números y las fechas (por su día) se pueden graduar; el texto no, aunque sus
                // valores parezcan números
                matches!(
                    data.field_type(c),
                    hipso_core::fieldtype::FieldType::Integer
                        | hipso_core::fieldtype::FieldType::Real
                        | hipso_core::fieldtype::FieldType::Date
                ) && data
                    .num
                    .iter()
                    .any(|row| row.get(c).is_some_and(|x| x.is_finite()))
            })
            .collect()
    }

    fn values(&self, data: &VectorData) -> Vec<f64> {
        let Some(c) = self.field else {
            return Vec::new();
        };
        data.num
            .iter()
            .filter_map(|row| row.get(c))
            .copied()
            .filter(|x| x.is_finite())
            .collect()
    }

    /// Calcula las clases (límites, categorías y sus colores) a partir de los datos.
    /// En valores únicos, las categorías que ya había conservan su color y su nombre: para partir
    /// de cero (otro campo, otro visualizador) hay que llamar antes a [`Self::reset_classes`].
    pub fn classify(&mut self, data: &VectorData) {
        let mut kept = std::mem::take(&mut self.forgotten);
        let old = self.categories.drain(..).zip(self.colors.drain(..)).zip(self.labels.drain(..)).zip(self.hidden.drain(..));
        for (((name, color), label), hidden) in old {
            kept.insert(name, (color, label, hidden));
        }
        let old_breaks = std::mem::take(&mut self.breaks);
        self.colors.clear();
        self.counts.clear();
        self.rest = 0;
        self.omitted = 0;
        let Some(c) = self.field else {
            return;
        };
        match self.kind {
            SymKind::Single => {}
            SymKind::Graduated => {
                let mut v = self.values(data);
                if v.is_empty() {
                    return;
                }
                v.sort_by(f64::total_cmp);
                use hipso_core::classify::{self, Method};
                // los límites escritos a mano se conservan: solo se recalculan si no hay ninguno
                self.breaks = if self.method == Method::Manual && old_breaks.len() >= 3 {
                    old_breaks
                } else {
                    let m = if self.method == Method::Manual { Method::Equal } else { self.method };
                    classify::breaks(m, &v, self.classes, self.sd_step)
                };
                if self.breaks.len() < 2 {
                    return;
                }
                let n = self.breaks.len() - 1;
                if self.method != Method::Manual && !self.method.sets_own_count() {
                    self.classes = n.clamp(2, classify::MAX_CLASSES);
                }
                self.colors = vec![GREY; n];
                self.recolor();
            }
            SymKind::Unique => {
                let distinct: HashSet<&str> = data.text.iter().filter_map(|row| row.get(c)).map(String::as_str).collect();
                let mut cats: Vec<&str> = distinct.into_iter().collect();
                cats.sort_by(|a, b| cmp_values(a, b));
                self.omitted = cats.len().saturating_sub(MAX_CATEGORIES);
                cats.truncate(MAX_CATEGORIES);
                self.categories = cats.into_iter().map(str::to_string).collect();
                self.keys = self.categories.iter().map(|c| sort_key(c)).collect();
                self.counts = vec![0; self.categories.len()];
                for row in &data.text {
                    match row.get(c).and_then(|t| self.position(t)) {
                        Some(k) => self.counts[k] += 1,
                        None => self.rest += 1,
                    }
                }
                self.colors = vec![GREY; self.categories.len()];
                self.labels = self
                    .categories
                    .iter()
                    .map(|n| kept.get(n).map_or(String::new(), |k| k.1.clone()))
                    .collect();
                self.hidden = self.categories.iter().map(|n| kept.get(n).is_some_and(|k| k.2)).collect();
                self.recolor();
                for (name, color) in self.categories.iter().zip(&mut self.colors) {
                    if let Some(k) = kept.remove(name) {
                        *color = k.0;
                    }
                }
                self.unify_groups();
                self.forgotten = kept;
            }
            SymKind::Proportional => {
                let v = self.values(data);
                self.range = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| {
                    (a.0.min(*x), a.1.max(*x))
                });
                if !self.range.0.is_finite() {
                    self.range = (0.0, 1.0);
                }
            }
        }
    }

    pub fn reset_classes(&mut self) {
        self.categories.clear();
        self.keys.clear();
        self.labels.clear();
        self.colors.clear();
        self.counts.clear();
        self.hidden.clear();
        self.rest_hidden = false;
        self.forgotten.clear();
    }

    /// Vuelve a dar color a las clases que ya hay, sin recalcular sus límites.
    pub fn recolor(&mut self) {
        match self.kind {
            SymKind::Unique => {
                let entries = self.entries();
                let all: Vec<&Entry> = entries.iter().collect();
                self.paint(&all, self.ramp);
            }
            SymKind::Graduated => {
                let n = self.colors.len();
                let palette = crate::palettes::get(self.ramp);
                for (k, c) in self.colors.iter_mut().enumerate() {
                    // cada clase toma el centro de su tramo
                    *c = crate::palettes::interpolate(&palette.colors, (k as f64 + 0.5) / n as f64, self.invert);
                }
            }
            _ => {}
        }
    }

    /// Reparte la paleta `ramp` entre `entries`, un color por entrada.
    fn paint(&mut self, entries: &[&Entry], ramp: usize) {
        let n = entries.len();
        let palette = crate::palettes::get(ramp);
        for (k, e) in entries.iter().enumerate() {
            let color = if palette.discrete {
                let k = if self.invert { n - 1 - k } else { k };
                palette.colors[k % palette.colors.len()]
            } else {
                // la última entrada cae en el extremo de la rampa
                crate::palettes::interpolate(&palette.colors, k as f64 / (n - 1).max(1) as f64, self.invert)
            };
            for &m in &e.members {
                self.colors[m] = color;
            }
        }
    }

    /// Reparte una paleta solo entre las entradas con alguna de las categorías `chosen`.
    pub fn paint_chosen(&mut self, chosen: &[usize], ramp: usize) {
        let entries = self.entries();
        let chosen: HashSet<usize> = chosen.iter().copied().collect();
        let which: Vec<&Entry> = entries.iter().filter(|e| e.members.iter().any(|m| chosen.contains(m))).collect();
        self.paint(&which, ramp);
    }

    /// Si hay algo que no se dibuja: quien recorre muchos elementos lo pregunta una sola vez.
    pub fn hides(&self) -> bool {
        self.kind == SymKind::Unique && self.field.is_some() && (self.rest_hidden || self.hidden.contains(&true))
    }

    pub fn is_hidden(&self, data: &VectorData, i: usize) -> bool {
        if self.kind != SymKind::Unique {
            return false;
        }
        let Some(c) = self.field else {
            return false;
        };
        match data.text.get(i).and_then(|r| r.get(c)).and_then(|t| self.position(t)) {
            Some(k) => self.hidden.get(k).copied().unwrap_or(false),
            None => self.rest_hidden,
        }
    }

    /// Oculta o muestra las categorías `chosen` y las demás de sus grupos.
    pub fn set_hidden(&mut self, chosen: &[usize], hidden: bool) {
        let chosen: HashSet<usize> = chosen.iter().copied().collect();
        for e in self.entries() {
            if e.members.iter().any(|m| chosen.contains(m)) {
                for m in e.members {
                    self.hidden[m] = hidden;
                }
            }
        }
    }

    /// Qué filas de [`Self::legend`] están ocultas, en su mismo orden.
    pub fn legend_hidden(&self) -> Vec<bool> {
        if self.kind != SymKind::Unique {
            return Vec::new();
        }
        let mut out: Vec<bool> = self.entries().iter().map(|e| self.hidden[e.members[0]]).collect();
        if self.rest > 0 {
            out.push(self.rest_hidden);
        }
        out
    }

    /// Oculta o muestra la fila `n` de la leyenda.
    pub fn toggle_legend(&mut self, n: usize) {
        match self.entries().get(n) {
            Some(e) => {
                let hide = !self.hidden[e.members[0]];
                self.set_hidden(&e.members, hide);
            }
            None => self.rest_hidden = !self.rest_hidden,
        }
    }

    pub fn position(&self, value: &str) -> Option<usize> {
        let key = sort_key(value);
        let (mut lo, mut hi) = (0, self.categories.len().min(self.keys.len()));
        while lo < hi {
            let mid = lo.midpoint(hi);
            match cmp_keyed((self.keys[mid], &self.categories[mid]), (key, value)) {
                Ordering::Less => lo = mid + 1,
                Ordering::Greater => hi = mid,
                Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    /// Las entradas de la leyenda, en el orden de su primera categoría.
    pub fn entries(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = Vec::new();
        let mut groups: HashMap<&str, usize> = HashMap::new();
        for k in 0..self.categories.len() {
            let label = self.labels.get(k).map_or("", String::as_str);
            match groups.get(label) {
                Some(&e) => out[e].members.push(k),
                None => {
                    if !label.is_empty() {
                        groups.insert(label, out.len());
                    }
                    out.push(Entry { members: vec![k] });
                }
            }
        }
        out
    }

    /// El nombre en la leyenda de la entrada de la categoría `k`.
    pub fn title(&self, k: usize) -> &str {
        match (self.labels.get(k), self.categories.get(k)) {
            (Some(l), _) if !l.is_empty() => l,
            (_, Some(v)) if !v.is_empty() => v,
            _ => "(vacío)",
        }
    }

    fn unify_groups(&mut self) {
        for e in self.entries() {
            let (first, hidden) = (self.colors[e.members[0]], self.hidden[e.members[0]]);
            for &m in &e.members[1..] {
                self.colors[m] = first;
                self.hidden[m] = hidden;
            }
        }
    }

    /// Da color a las categorías `chosen` y a las demás de sus grupos.
    pub fn set_color(&mut self, chosen: &[usize], color: [u8; 3]) {
        let names: HashSet<&str> = chosen
            .iter()
            .filter_map(|&k| self.labels.get(k))
            .filter(|l| !l.is_empty())
            .map(String::as_str)
            .collect();
        for (c, l) in self.colors.iter_mut().zip(&self.labels) {
            if names.contains(l.as_str()) {
                *c = color;
            }
        }
        for &k in chosen {
            if let Some(c) = self.colors.get_mut(k) {
                *c = color;
            }
        }
    }

    /// Reúne las categorías `chosen`, y los grupos a los que pertenezcan, en una entrada. Toma el
    /// nombre y el color del primer grupo que haya entre ellas o, si no hay, de la primera.
    pub fn group(&mut self, chosen: &[usize]) -> Option<String> {
        let chosen: std::collections::BTreeSet<usize> = chosen.iter().copied().filter(|&k| k < self.categories.len()).collect();
        if chosen.len() < 2 {
            return None;
        }
        let grouped = chosen.iter().copied().find(|&k| !self.labels[k].is_empty());
        let lead = grouped.unwrap_or(*chosen.first()?);
        let (color, hidden) = (self.colors[lead], self.hidden[lead]);
        let name = self.title(lead).to_string();
        let old: HashSet<String> = chosen.iter().map(|&k| self.labels[k].clone()).filter(|l| !l.is_empty()).collect();
        for k in 0..self.categories.len() {
            let l = &self.labels[k];
            if chosen.contains(&k) || old.contains(l) || *l == name {
                self.labels[k] = name.clone();
                self.colors[k] = color;
                self.hidden[k] = hidden;
            }
        }
        Some(name)
    }

    /// Saca las categorías `chosen` de sus grupos.
    pub fn ungroup(&mut self, chosen: &[usize]) {
        for &k in chosen {
            if let Some(l) = self.labels.get_mut(k) {
                l.clear();
            }
        }
    }

    /// Cambia el nombre en la leyenda de la entrada de `k`; con el de otro grupo, se une a él.
    pub fn rename(&mut self, k: usize, name: &str) {
        let Some(members) = self.entries().into_iter().find(|e| e.members.contains(&k)).map(|e| e.members) else {
            return;
        };
        let name = name.trim();
        // el propio valor no es un nombre puesto a mano
        let name = if members.len() == 1 && name == self.categories[k] { "" } else { name };
        // un grupo sin nombre dejaría de serlo
        if name.is_empty() && members.len() > 1 {
            return;
        }
        let joined = (!name.is_empty())
            .then(|| (0..self.labels.len()).find(|j| self.labels[*j] == name && !members.contains(j)))
            .flatten()
            .map(|j| (self.colors[j], self.hidden[j]));
        for m in members {
            self.labels[m] = name.to_string();
            if let Some((c, hidden)) = joined {
                self.colors[m] = c;
                self.hidden[m] = hidden;
            }
        }
    }

    /// El color del elemento `i`, o `base` cuando la simbología no colorea.
    pub fn color_of(&self, data: &VectorData, i: usize, base: [u8; 3]) -> [u8; 3] {
        let Some(c) = self.field else {
            return base;
        };
        match self.kind {
            SymKind::Graduated if self.breaks.len() > 2 => {
                let Some(v) = data
                    .num
                    .get(i)
                    .and_then(|r| r.get(c))
                    .copied()
                    .filter(|x| x.is_finite())
                else {
                    return GREY;
                };
                let inner = &self.breaks[1..self.breaks.len() - 1];
                let k = inner.partition_point(|b| *b <= v);
                self.colors.get(k).copied().unwrap_or(GREY)
            }
            SymKind::Unique => data
                .text
                .get(i)
                .and_then(|r| r.get(c))
                .and_then(|t| self.position(t))
                .and_then(|k| self.colors.get(k).copied())
                .unwrap_or(self.rest_color),
            _ => base,
        }
    }

    /// El radio del punto del elemento `i` (el propio de la capa salvo que sea proporcional).
    pub fn size_of(&self, data: &VectorData, i: usize, base: f32) -> f32 {
        let (Some(c), SymKind::Proportional) = (self.field, self.kind) else {
            return base;
        };
        let Some(v) = data
            .num
            .get(i)
            .and_then(|r| r.get(c))
            .copied()
            .filter(|x| x.is_finite())
        else {
            return self.size.0;
        };
        let t = ((v - self.range.0) / (self.range.1 - self.range.0).max(1e-12)).clamp(0.0, 1.0);
        self.size.0 + (self.size.1 - self.size.0) * t.sqrt() as f32
    }

    /// La leyenda: una etiqueta y un color por entrada.
    pub fn legend(&self, base: [u8; 3]) -> Vec<(String, [u8; 3])> {
        match self.kind {
            SymKind::Graduated if self.breaks.len() > 1 => self
                .colors
                .iter()
                .enumerate()
                .map(|(k, c)| {
                    (
                        format!("{} – {}", fmt(self.breaks[k]), fmt(self.breaks[k + 1])),
                        *c,
                    )
                })
                .collect(),
            SymKind::Unique => {
                let mut out: Vec<(String, [u8; 3])> = self
                    .entries()
                    .iter()
                    .map(|e| (self.title(e.members[0]).to_string(), self.colors[e.members[0]]))
                    .collect();
                if self.rest > 0 {
                    out.push(("(resto)".to_string(), self.rest_color));
                }
                out
            }
            _ => vec![(String::new(), base)],
        }
    }
}

/// Un límite de clase para editarlo: seis decimales como mucho y sin ceros de relleno.
pub(crate) fn fmt_break(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn fmt(v: f64) -> String {
    if v.abs() >= 1000.0 || v == v.trunc() {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

/// Qué se hace cuando una etiqueta cubriría otra ya colocada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlap {
    /// Se deja fuera la etiqueta que estorba (la que se coloca después).
    #[default]
    Hide,
    /// Se prueban otras posiciones: alrededor de un punto, a lo largo de una línea, algo más
    /// arriba o abajo en un polígono; si ninguna está libre, se deja fuera.
    Reposition,
    /// Se dibujan todas, aunque se pisen.
    Allow,
}

impl Overlap {
    pub const ALL: [Overlap; 3] = [Overlap::Hide, Overlap::Reposition, Overlap::Allow];

    pub fn label(self) -> &'static str {
        match self {
            Overlap::Hide => "Ocultar las que se pisan",
            Overlap::Reposition => "Probar otras posiciones",
            Overlap::Allow => "Permitir que se pisen",
        }
    }
}

/// Cómo se etiquetan los elementos.
#[derive(Clone, Debug)]
pub struct Labels {
    pub field: Option<usize>,
    /// Una expresión (la de la calculadora de campos) que da el texto en lugar del campo.
    pub expr: String,
    pub size: f32,
    pub color: [u8; 3],
    pub halo: bool,
    pub overlap: Overlap,
    /// Un campo numérico que ordena las etiquetas: las de mayor valor se colocan primero y son
    /// las que se quedan cuando hay conflicto.
    pub priority: Option<usize>,
    /// En capas de polígonos, colocar primero los más grandes.
    pub largest_first: bool,
    /// No repetir un texto ya puesto en la capa.
    pub unique: bool,
    /// En capas de líneas, escribir girada siguiendo el trazo.
    pub follow_line: bool,
    /// En capas de polígonos, etiquetar solo los que son tan anchos como el texto.
    pub fit_polygon: bool,
}

impl Default for Labels {
    fn default() -> Self {
        Self {
            field: None,
            expr: String::new(),
            size: 12.0,
            color: [255, 255, 255],
            halo: true,
            overlap: Overlap::Hide,
            priority: None,
            largest_first: false,
            unique: false,
            follow_line: true,
            fit_polygon: false,
        }
    }
}

impl Labels {
    pub fn active(&self) -> bool {
        self.field.is_some() || !self.expr.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> VectorData {
        let vals = [1.0, 2.0, 3.0, 4.0, 10.0];
        VectorData {
            fields: vec!["v".into()],
            text: vals.iter().map(|v| vec![v.to_string()]).collect(),
            num: vals.iter().map(|v| vec![*v]).collect(),
            ..VectorData::default()
        }
    }

    #[test]
    fn graduated_puts_values_in_their_class() {
        let d = data();
        let mut s = Symbology {
            kind: SymKind::Graduated,
            field: Some(0),
            classes: 3,
            ..Symbology::default()
        };
        s.classify(&d);
        assert_eq!(s.breaks.len(), 4);
        let low = s.color_of(&d, 0, [0; 3]);
        let high = s.color_of(&d, 4, [0; 3]);
        assert_eq!(low, s.colors[0]);
        assert_eq!(high, s.colors[2]);
    }

    #[test]
    fn unique_gives_each_value_its_colour() {
        let d = data();
        let mut s = Symbology {
            kind: SymKind::Unique,
            field: Some(0),
            ..Symbology::default()
        };
        s.classify(&d);
        assert_eq!(s.categories.len(), 5);
        assert_ne!(s.color_of(&d, 0, [0; 3]), s.color_of(&d, 1, [0; 3]));
    }

    fn texts(values: &[&str]) -> VectorData {
        VectorData {
            fields: vec!["v".into()],
            text: values.iter().map(|v| vec![v.to_string()]).collect(),
            num: values.iter().map(|_| vec![f64::NAN]).collect(),
            ..VectorData::default()
        }
    }

    fn unique(d: &VectorData) -> Symbology {
        let mut s = Symbology {
            kind: SymKind::Unique,
            field: Some(0),
            ramp: CATEGORICAL,
            ..Symbology::default()
        };
        s.classify(d);
        s
    }

    #[test]
    fn numbers_sort_by_value_and_are_found() {
        let s = unique(&texts(&["10", "b", "2", "", "a", "2"]));
        assert_eq!(s.categories, ["", "2", "10", "a", "b"]);
        assert_eq!(s.counts, [1, 2, 1, 1, 1]);
        for (k, name) in s.categories.iter().enumerate() {
            assert_eq!(s.position(name), Some(k));
        }
    }

    #[test]
    fn manual_colours_and_groups_survive_data_changes() {
        let full = texts(&["a", "b", "c"]);
        let mut s = unique(&full);
        s.set_color(&[0], [1, 2, 3]);
        assert_eq!(s.group(&[1, 2]).as_deref(), Some("b"));
        s.set_color(&[2], [4, 5, 6]);
        assert_eq!(s.colors, [[1, 2, 3], [4, 5, 6], [4, 5, 6]]);
        // se borran todos los «a» y se deshace
        s.classify(&texts(&["b", "c", "d"]));
        s.classify(&full);
        assert_eq!(s.colors, [[1, 2, 3], [4, 5, 6], [4, 5, 6]]);
        assert_eq!(s.labels, ["", "b", "b"]);
        s.reset_classes();
        s.classify(&full);
        assert_ne!(s.colors[0], [1, 2, 3]);
        assert_eq!(s.labels, ["", "", ""]);
    }

    #[test]
    fn hidden_categories_follow_their_group_and_survive_data_changes() {
        let full = texts(&["a", "b", "c"]);
        let mut s = unique(&full);
        assert!(!s.hides());
        s.group(&[0, 2]);
        s.set_hidden(&[2], true);
        assert_eq!(s.hidden, [true, false, true]);
        assert_eq!(s.legend_hidden(), [true, false]);
        assert!(s.is_hidden(&full, 0) && !s.is_hidden(&full, 1));
        s.classify(&texts(&["b"]));
        s.classify(&full);
        assert_eq!(s.hidden, [true, false, true]);
        s.toggle_legend(0);
        assert!(!s.hides());
        s.toggle_legend(1);
        // lo que se muestra de otra manera no oculta nada
        s.kind = SymKind::Single;
        assert!(!s.hides() && !s.is_hidden(&full, 1));
    }

    #[test]
    fn a_group_is_one_legend_entry() {
        let mut s = unique(&texts(&["a", "b", "c", "d"]));
        s.group(&[0, 2]);
        s.rename(0, "Pistas");
        let names: Vec<String> = s.legend([0; 3]).into_iter().map(|e| e.0).collect();
        assert_eq!(names, ["Pistas", "b", "d"]);
        // la paleta reparte un color por entrada
        s.recolor();
        assert_eq!(s.colors[0], s.colors[2]);
        assert_eq!(s.colors[1], PALETTE[1]);
        // llamar a otra entrada como un grupo la une a él
        s.rename(3, "Pistas");
        assert_eq!(s.entries().len(), 2);
        assert_eq!(s.colors[3], s.colors[0]);
        s.ungroup(&[0, 2, 3]);
        assert_eq!(s.entries().len(), 4);
    }
}

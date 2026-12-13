//! La simbología de una capa como texto JSON, para guardarla en el proyecto y para copiarla de una
//! capa a otras. Las bandas de una imagen y los campos de una capa vectorial se buscan por su
//! nombre, de modo que el estilo vale para otra capa aunque las tenga en otro orden.

use super::*;
use crate::rs::{GridMode, ImageLayer, Stretch, render_grid};
use crate::palettes;
use crate::symbology::{GREYS, Overlap, SymKind};
use hipso_core::json::{Json, quote};

/// Qué se hace con los valores (cortes, mínimo y máximo) al aplicar un estilo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Values {
    /// La capa queda tal como se guardó (abrir un proyecto).
    Saved,
    /// Los mismos valores que la capa de origen: sus colores se pueden comparar.
    Same,
    /// El mismo estilo, con los valores calculados sobre los datos de cada capa.
    Own,
}

fn num(v: f64) -> String {
    if v.is_finite() {
        format!("{v:?}")
    } else {
        "null".to_string()
    }
}

fn list<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    format!("[{}]", items.iter().map(f).collect::<Vec<_>>().join(","))
}

fn rgb(c: &[u8; 3]) -> String {
    format!("[{},{},{}]", c[0], c[1], c[2])
}

fn get_f32(j: &Json, key: &str, into: &mut f32) {
    if let Some(v) = j.get(key).and_then(Json::as_f64) {
        *into = v as f32;
    }
}

fn get_usize(j: &Json, key: &str, into: &mut usize) {
    if let Some(v) = j.get(key).and_then(Json::as_f64) {
        *into = v.max(0.0) as usize;
    }
}

fn get_bool(j: &Json, key: &str, into: &mut bool) {
    if let Some(Json::Bool(v)) = j.get(key) {
        *into = *v;
    }
}

fn get_str<'a>(j: &'a Json, key: &str) -> Option<&'a str> {
    j.get(key).and_then(Json::as_str)
}

fn get_array<'a>(j: &'a Json, key: &str) -> &'a [Json] {
    j.get(key).and_then(Json::as_array).unwrap_or_default()
}

fn numbers(j: &Json) -> Vec<f64> {
    j.as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(Json::as_f64)
        .collect()
}

fn colour(j: &Json) -> Option<[u8; 3]> {
    match numbers(j)[..] {
        [r, g, b] => Some([r as u8, g as u8, b as u8]),
        _ => None,
    }
}

fn get_colour(j: &Json, key: &str, into: &mut [u8; 3]) {
    if let Some(c) = j.get(key).and_then(colour) {
        *into = c;
    }
}

/// La paleta entera, para que un estilo guardado valga en otro equipo.
fn palette_json(ramp: usize) -> String {
    let p = palettes::get(ramp);
    format!(
        "\"palette\":{{\"name\":{},\"discrete\":{},\"colors\":{}}}",
        quote(&p.name),
        p.discrete,
        list(&p.colors, rgb),
    )
}

/// La paleta que nombra un estilo, que se añade si aquí no está; en un estilo antiguo, la del
/// número `fallback`. Una paleta local del mismo nombre manda sobre la guardada.
fn palette_of(j: &Json, fallback: usize) -> usize {
    if let Some(p) = j.get("palette")
        && let Some(name) = get_str(p, "name")
    {
        if let Some(i) = palettes::find(name) {
            return i;
        }
        let colors: Vec<[u8; 3]> = get_array(p, "colors").iter().filter_map(colour).collect();
        if !colors.is_empty() {
            let discrete = p.get("discrete") == Some(&Json::Bool(true));
            return palettes::add(palettes::Palette::new(name, colors, discrete));
        }
    }
    if palettes::exists(fallback) { fallback } else { 0 }
}

fn ramp_of(j: &Json, key: &str, into: &mut usize) {
    get_usize(j, key, into);
    *into = palette_of(j, *into);
}

fn image_json(il: &ImageLayer) -> String {
    let st = il.style();
    let name = |b: &usize| quote(il.pyr.band_names.get(*b).map_or("", String::as_str));
    let pseudo = il.pseudo.map_or("null".to_string(), |(ramp, invert)| {
        format!("[{ramp},{invert}]")
    });
    let palette = il.pseudo.map_or(String::new(), |(ramp, _)| format!(",{}", palette_json(ramp)));
    format!(
        "\"kind\":\"image\",\"bands\":{},\"band_names\":{},\"stretch\":{},\"manual\":{},\"fixed\":{},\
         \"lo\":{},\"hi\":{},\"brightness\":{},\"contrast\":{},\"gamma\":{},\"balance\":{},\"pseudo\":{pseudo}{palette}",
        list(&il.bands, usize::to_string),
        list(&il.bands, name),
        quote(il.stretch.name()),
        list(&il.manual, |v| num(f64::from(*v))),
        list(&il.fixed, |p| list(p, |v| num(f64::from(*v)))),
        list(&st.lo, |v| num(f64::from(*v))),
        list(&st.hi, |v| num(f64::from(*v))),
        num(f64::from(il.brightness)),
        num(f64::from(il.contrast)),
        num(f64::from(il.gamma)),
        il.balance,
    )
}

fn grid_json(s: &rs::GridStyle) -> String {
    format!(
        "\"kind\":\"grid\",\"mode\":{},\"ramp\":{},\"invert\":{},\"lo\":{},\"hi\":{},\"classes\":{},\"method\":{},\"sd_step\":{},\"breaks\":{},\
         \"azimuth\":{},\"altitude\":{},\"zfactor\":{},\"blend\":{},\"equalize\":{},{}",
        quote(s.mode.name()),
        s.ramp,
        s.invert,
        num(f64::from(s.lo)),
        num(f64::from(s.hi)),
        s.classes,
        quote(s.method.key()),
        num(s.sd_step),
        list(&s.breaks, |v| num(*v)),
        num(f64::from(s.azimuth)),
        num(f64::from(s.altitude)),
        num(f64::from(s.zfactor)),
        num(f64::from(s.blend)),
        s.equalize.is_some(),
        palette_json(s.ramp),
    )
}

fn vector_json(v: &layers::VecLayer) -> String {
    let field = |f: Option<usize>| {
        f.and_then(|c| v.data.fields.get(c))
            .map_or("null".to_string(), |n| quote(n))
    };
    let s = &v.sym;
    let l = &v.labels;
    let labels = format!(
        "{{\"field\":{},\"expr\":{},\"size\":{},\"color\":{},\"halo\":{},\"overlap\":{},\"priority\":{},\
         \"largest_first\":{},\"unique\":{},\"follow_line\":{},\"fit_polygon\":{}}}",
        field(l.field),
        quote(&l.expr),
        num(f64::from(l.size)),
        rgb(&l.color),
        l.halo,
        quote(l.overlap.label()),
        field(l.priority),
        l.largest_first,
        l.unique,
        l.follow_line,
        l.fit_polygon,
    );
    format!(
        "\"kind\":\"vector\",\"symbol\":{},\"field\":{},\"ramp\":{},\"invert\":{},\"classes\":{},\
         \"method\":{},\"sd_step\":{},\"breaks\":{},\"colors\":{},\"categories\":{},\"labels\":{},\"rest_color\":{},\"hidden\":{},\"rest_hidden\":{},\"size\":{},\"range\":{},\
         \"color\":{},\"fill\":{},\"fill_alpha\":{},\"width\":{},\"point_size\":{},\"labels\":{labels},{}",
        quote(s.kind.name()),
        field(s.field),
        s.ramp,
        s.invert,
        s.classes,
        quote(s.method.key()),
        num(s.sd_step),
        list(&s.breaks, |v| num(*v)),
        list(&s.colors, rgb),
        list(&s.categories, |c| quote(c)),
        list(&s.labels, |l| quote(l)),
        rgb(&s.rest_color),
        list(&s.hidden, bool::to_string),
        s.rest_hidden,
        list(&[s.size.0, s.size.1], |v| num(f64::from(*v))),
        list(&[s.range.0, s.range.1], |v| num(*v)),
        rgb(&v.color),
        rgb(&v.fill),
        num(f64::from(v.fill_alpha)),
        num(f64::from(v.width)),
        num(f64::from(v.point_size)),
        palette_json(s.ramp),
    )
}

/// Aplica a una imagen el estilo de otra imagen o la rampa de un ráster de una banda.
fn apply_image(il: &mut ImageLayer, j: &Json, values: Values, notes: &mut Vec<String>) {
    let nb = il.work.bands.len();
    if get_str(j, "kind") == Some("grid") {
        let (mut ramp, mut invert) = (GREYS, false);
        ramp_of(j, "ramp", &mut ramp);
        get_bool(j, "invert", &mut invert);
        il.pseudo = Some((ramp, invert));
        if values == Values::Own {
            il.stretch = Stretch::Percent;
        } else {
            il.stretch = Stretch::Manual;
            get_f32(j, "lo", &mut il.manual[0]);
            get_f32(j, "hi", &mut il.manual[1]);
        }
        return;
    }
    let names = get_array(j, "band_names");
    let saved: Vec<usize> = j
        .get("bands")
        .map(numbers)
        .unwrap_or_default()
        .iter()
        .map(|b| *b as usize)
        .collect();
    il.pseudo = j.get("pseudo").and_then(Json::as_array).and_then(|p| {
        let ramp = p.first()?.as_f64()? as usize;
        Some((palette_of(j, ramp), p.get(1) == Some(&Json::Bool(true))))
    });
    if nb == 1 && il.pseudo.is_none() {
        il.pseudo = Some((GREYS, false));
    }
    // en pseudocolor solo cuenta la primera banda
    let used = if il.pseudo.is_some() { 1 } else { 3 };
    for (c, &old) in saved.iter().enumerate().take(3) {
        let name = names.get(c).and_then(Json::as_str).unwrap_or_default();
        let by_name = (!name.is_empty())
            .then(|| il.pyr.band_names.iter().position(|n| n == name))
            .flatten()
            .filter(|b| *b < nb);
        match by_name {
            Some(b) => il.bands[c] = b,
            None => {
                if old < nb {
                    il.bands[c] = old;
                }
                if c < used && !name.is_empty() {
                    let note = format!(
                        "no tiene la banda «{name}»: se usa {}",
                        il.pyr.band_label(il.bands[c])
                    );
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                } else if c < used && old >= nb {
                    notes.push(format!("no tiene la banda {}", old + 1));
                }
            }
        }
    }
    get_f32(j, "brightness", &mut il.brightness);
    get_f32(j, "contrast", &mut il.contrast);
    get_f32(j, "gamma", &mut il.gamma);
    get_bool(j, "balance", &mut il.balance);
    if let Some(m) = j.get("manual").map(numbers)
        && let [a, b] = m[..]
    {
        il.manual = [a as f32, b as f32];
    }
    for (c, pair) in get_array(j, "fixed").iter().enumerate().take(3) {
        if let [a, b] = numbers(pair)[..] {
            il.fixed[c] = [a as f32, b as f32];
        }
    }
    let stretch = get_str(j, "stretch")
        .and_then(|n| {
            Stretch::ALL
                .into_iter()
                .chain([Stretch::Fixed])
                .find(|s| s.name() == n)
        })
        .unwrap_or(il.stretch);
    il.stretch = match values {
        Values::Saved => stretch,
        // sin estirar, una foto de 8 bits ya usa el mismo rango en todas las capas
        Values::Same if stretch == Stretch::None && il.pyr.bits == 8 => stretch,
        Values::Same => {
            let lo = j.get("lo").map(numbers).unwrap_or_default();
            let hi = j.get("hi").map(numbers).unwrap_or_default();
            match (&lo[..], &hi[..]) {
                (&[l0, l1, l2], &[h0, h1, h2]) => {
                    if il.pseudo.is_some() || stretch == Stretch::Manual {
                        il.manual = [l0 as f32, h0 as f32];
                        Stretch::Manual
                    } else {
                        il.fixed = [
                            [l0 as f32, h0 as f32],
                            [l1 as f32, h1 as f32],
                            [l2 as f32, h2 as f32],
                        ];
                        Stretch::Fixed
                    }
                }
                _ => stretch,
            }
        }
        // los límites escritos a mano son valores de la capa de origen
        Values::Own if matches!(stretch, Stretch::Manual | Stretch::Fixed) => Stretch::Percent,
        Values::Own => stretch,
    };
}

/// Aplica a un ráster de una banda el estilo de otro o la rampa de una imagen en pseudocolor.
fn apply_grid(grid: &Grid, s: &mut rs::GridStyle, j: &Json, values: Values, notes: &mut Vec<String>) {
    if get_str(j, "kind") == Some("image") {
        let Some(p) = j.get("pseudo").and_then(Json::as_array) else {
            notes.push("un compuesto de tres bandas no vale para un ráster de una banda".into());
            return;
        };
        if let Some(r) = p.first().and_then(Json::as_f64) {
            s.ramp = palette_of(j, r as usize);
        }
        s.invert = p.get(1) == Some(&Json::Bool(true));
        let first = |key: &str| j.get(key).map(numbers).and_then(|v| v.first().copied());
        if values != Values::Own
            && let (Some(lo), Some(hi)) = (first("lo"), first("hi"))
        {
            (s.lo, s.hi) = (lo as f32, hi as f32);
        }
    } else {
        if let Some(m) = get_str(j, "mode").and_then(|n| GridMode::ALL.into_iter().find(|m| m.name() == n)) {
            s.mode = m;
        }
        ramp_of(j, "ramp", &mut s.ramp);
        get_bool(j, "invert", &mut s.invert);
        get_usize(j, "classes", &mut s.classes);
        s.classes = s.classes.clamp(2, 20);
        if let Some(m) = get_str(j, "method").and_then(hipso_core::classify::Method::from_key) {
            s.method = m;
        }
        if let Some(x) = j.get("sd_step").and_then(Json::as_f64) {
            s.sd_step = x;
        }
        s.breaks = j.get("breaks").map(numbers).unwrap_or_default();
        get_f32(j, "azimuth", &mut s.azimuth);
        get_f32(j, "altitude", &mut s.altitude);
        get_f32(j, "zfactor", &mut s.zfactor);
        get_f32(j, "blend", &mut s.blend);
        let mut equalize = s.equalize.is_some();
        get_bool(j, "equalize", &mut equalize);
        s.set_equalize(equalize, grid);
        if values != Values::Own {
            get_f32(j, "lo", &mut s.lo);
            get_f32(j, "hi", &mut s.hi);
        }
    }
    if values == Values::Own {
        (s.lo, s.hi) = hipso_core::raster::stretch(&grid.data);
    }
    if s.mode == GridMode::Unique {
        s.collect_uniques(grid, &std::collections::BTreeMap::new());
    }
}

fn apply_vector(v: &mut layers::VecLayer, j: &Json, values: Values, notes: &mut Vec<String>) {
    get_colour(j, "color", &mut v.color);
    get_colour(j, "fill", &mut v.fill);
    get_f32(j, "fill_alpha", &mut v.fill_alpha);
    get_f32(j, "width", &mut v.width);
    get_f32(j, "point_size", &mut v.point_size);
    let fields = v.data.fields.clone();
    let mut find = |name: Option<&str>| {
        let name = name?;
        let at = fields.iter().position(|f| f == name);
        if at.is_none() {
            let note = format!("no tiene el campo «{name}»");
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        at
    };
    let field = find(get_str(j, "field"));
    if let Some(l) = j.get("labels") {
        let t = &mut v.labels;
        t.field = find(get_str(l, "field"));
        t.priority = find(get_str(l, "priority"));
        if let Some(e) = get_str(l, "expr") {
            t.expr = e.to_string();
        }
        get_f32(l, "size", &mut t.size);
        get_colour(l, "color", &mut t.color);
        get_bool(l, "halo", &mut t.halo);
        if let Some(o) = get_str(l, "overlap").and_then(|n| Overlap::ALL.into_iter().find(|o| o.label() == n)) {
            t.overlap = o;
        }
        get_bool(l, "largest_first", &mut t.largest_first);
        get_bool(l, "unique", &mut t.unique);
        get_bool(l, "follow_line", &mut t.follow_line);
        get_bool(l, "fit_polygon", &mut t.fit_polygon);
    }
    let points = v.kind == view::GeomKind::Point;
    let s = &mut v.sym;
    s.kind = get_str(j, "symbol")
        .and_then(|n| SymKind::ALL.into_iter().find(|k| k.name() == n))
        .unwrap_or_default();
    // sin su campo, o con símbolos proporcionales fuera de una capa de puntos, queda el único
    if (s.kind != SymKind::Single && field.is_none()) || (s.kind == SymKind::Proportional && !points) {
        s.kind = SymKind::Single;
    }
    s.field = field;
    // una capa vectorial admite además la paleta de categorías
    ramp_of(j, "ramp", &mut s.ramp);
    if s.kind != SymKind::Unique && palettes::get(s.ramp).discrete {
        s.ramp = 0;
    }
    get_bool(j, "invert", &mut s.invert);
    get_usize(j, "classes", &mut s.classes);
    // los proyectos antiguos solo sabían de cuantiles
    let mut quantile = false;
    get_bool(j, "quantile", &mut quantile);
    if quantile {
        s.method = hipso_core::classify::Method::Quantile;
    }
    if let Some(m) = j.get("method").and_then(|m| m.as_str()).and_then(hipso_core::classify::Method::from_key) {
        s.method = m;
    }
    if let Some(x) = j.get("sd_step").and_then(|x| x.as_f64()) {
        s.sd_step = x;
    }
    if let Some(m) = j.get("size").map(numbers)
        && let [a, b] = m[..]
    {
        s.size = (a as f32, b as f32);
    }
    s.reset_classes();
    get_colour(j, "rest_color", &mut s.rest_color);
    s.classify(&v.data);
    get_bool(j, "rest_hidden", &mut s.rest_hidden);
    let colors: Vec<[u8; 3]> = get_array(j, "colors").iter().filter_map(colour).collect();
    match s.kind {
        SymKind::Graduated => {
            let breaks = j.get("breaks").map(numbers).unwrap_or_default();
            if values != Values::Own && breaks.len() == colors.len() + 1 {
                s.breaks = breaks;
                s.colors = colors;
            } else if colors.len() == s.colors.len() {
                s.colors = colors;
            }
        }
        // cada categoría conserva el color que tenía en la capa de origen
        SymKind::Unique => {
            let labels = get_array(j, "labels");
            let hidden = get_array(j, "hidden");
            for (i, (name, c)) in get_array(j, "categories").iter().zip(colors).enumerate() {
                if let Some(k) = name.as_str().and_then(|n| s.position(n)) {
                    s.colors[k] = c;
                    if let Some(l) = labels.get(i).and_then(Json::as_str) {
                        s.labels[k] = l.to_string();
                    }
                    s.hidden[k] = hidden.get(i) == Some(&Json::Bool(true));
                }
            }
        }
        SymKind::Proportional => {
            if values != Values::Own
                && let Some(m) = j.get("range").map(numbers)
                && let [a, b] = m[..]
            {
                s.range = (a, b);
            }
        }
        SymKind::Single => {}
    }
    v.deselect_hidden();
}

/// Aplica a una capa vectorial recién abierta la simbología que lleva guardada su archivo.
pub fn apply_saved(v: &mut layers::VecLayer, text: &str) -> Vec<String> {
    let mut notes = Vec::new();
    match Json::parse(text) {
        Ok(j) if get_str(&j, "kind") == Some("vector") => apply_vector(v, &j, Values::Saved, &mut notes),
        _ => notes.push("el estilo guardado en el archivo no se entiende".into()),
    }
    notes
}

impl App {
    /// La simbología de la capa `k` como objeto JSON (con su opacidad); `None` en las escenas, que
    /// guardan sus ajustes aparte.
    pub fn style_json(&self, k: usize) -> Option<String> {
        let r = self.refs.get(k)?;
        let body = match &r.kind {
            RefKind::Image(il) => image_json(il),
            RefKind::Raster { style, .. } => grid_json(style),
            RefKind::Vector(v) => vector_json(v),
            RefKind::Splat(_) => return None,
        };
        Some(format!("{{{body},\"opacity\":{}}}", num(f64::from(r.opacity))))
    }

    /// Aplica un estilo a la capa `k` y devuelve lo que no se pudo aplicar.
    pub fn apply_style(&mut self, ctx: &egui::Context, k: usize, j: &Json, values: Values) -> Vec<String> {
        let mut notes = Vec::new();
        let Some(r) = self.refs.get_mut(k) else {
            return notes;
        };
        let raster = matches!(get_str(j, "kind"), Some("image" | "grid"));
        let name = r.name.clone();
        match &mut r.kind {
            RefKind::Image(il) if raster => {
                apply_image(il, j, values, &mut notes);
                il.restyle(ctx, &name);
            }
            RefKind::Raster { grid, tex, style, .. } if raster => {
                apply_grid(grid, style, j, values, &mut notes);
                *tex = to_texture(ctx, &format!("ref-{name}"), &render_grid(grid, style), GRID_TEXTURE);
            }
            RefKind::Vector(v) if get_str(j, "kind") == Some("vector") => {
                apply_vector(v, j, values, &mut notes);
            }
            _ => {
                notes.push("su tipo de capa no admite este estilo".into());
                return notes;
            }
        }
        get_f32(j, "opacity", &mut r.opacity);
        notes
    }

    /// Recuerda la simbología de la capa `k` para pegarla en otras.
    pub fn copy_style(&mut self, k: usize) {
        if let Some(s) = self.style_json(k) {
            let name = self.refs[k].name.clone();
            self.log(format!("Simbología copiada de «{name}»"));
            self.style_clip = Some(s);
        }
    }

    pub fn paste_style(&mut self, ctx: &egui::Context, targets: &[usize], values: Values) {
        let Some(j) = self.style_clip.as_deref().and_then(|s| Json::parse(s).ok()) else {
            return;
        };
        let mut problems = 0;
        for &k in targets {
            let Some(name) = self.refs.get(k).map(|r| r.name.clone()) else {
                continue;
            };
            for note in self.apply_style(ctx, k, &j, values) {
                self.log(format!("Simbología en «{name}»: {note}"));
                problems += 1;
            }
        }
        let n = targets.len();
        self.log(format!(
            "Simbología pegada en {n} {}{}",
            if n == 1 { "capa" } else { "capas" },
            if problems > 0 { ", con avisos (arriba)" } else { "" }
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(fields: &[&str], values: &[&[f64]]) -> layers::VecLayer {
        let data = view::VectorData {
            fields: fields.iter().map(|f| (*f).to_string()).collect(),
            text: values.iter().map(|r| r.iter().map(ToString::to_string).collect()).collect(),
            num: values.iter().map(|r| r.to_vec()).collect(),
            ..view::VectorData::default()
        };
        layers::VecLayer::new(data, view::GeomKind::Polygon)
    }

    #[test]
    fn a_vector_style_follows_the_field_by_name() {
        let mut a = layer(&["alto", "id"], &[&[1.0, 1.0], &[5.0, 2.0], &[9.0, 3.0]]);
        a.sym.kind = SymKind::Graduated;
        a.sym.field = Some(0);
        a.sym.classes = 2;
        a.reclassify();
        a.sym.colors[0] = [1, 2, 3];
        let j = Json::parse(&format!("{{{}}}", vector_json(&a))).unwrap();
        // en la otra capa el campo está en otra posición y los valores son distintos
        let mut b = layer(&["id", "alto"], &[&[1.0, 20.0], &[2.0, 40.0]]);
        let mut notes = Vec::new();
        apply_vector(&mut b, &j, Values::Same, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(b.sym.field, Some(1));
        assert_eq!(b.sym.breaks, a.sym.breaks);
        assert_eq!(b.sym.colors, a.sym.colors);
        apply_vector(&mut b, &j, Values::Own, &mut notes);
        assert_eq!(b.sym.breaks, [20.0, 30.0, 40.0]);
        assert_eq!(b.sym.colors[0], [1, 2, 3]);
        // sin el campo queda el símbolo único y se avisa
        let mut c = layer(&["otro"], &[&[1.0]]);
        apply_vector(&mut c, &j, Values::Same, &mut notes);
        assert_eq!(c.sym.kind, SymKind::Single);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_style_carries_groups_and_their_names() {
        let mut a = layer(&["id"], &[&[1.0], &[2.0], &[3.0]]);
        (a.sym.kind, a.sym.field) = (SymKind::Unique, Some(0));
        a.reclassify();
        a.sym.group(&[0, 2]);
        a.sym.rename(0, "Extremos");
        a.sym.rest_color = [7, 8, 9];
        a.sym.set_hidden(&[1], true);
        a.sym.rest_hidden = true;
        let text = format!("{{{}}}", vector_json(&a));
        let mut b = layer(&["id"], &[&[1.0], &[2.0], &[3.0]]);
        apply_vector(&mut b, &Json::parse(&text).unwrap(), Values::Saved, &mut Vec::new());
        assert_eq!(b.sym.labels, a.sym.labels);
        assert_eq!(b.sym.colors, a.sym.colors);
        assert_eq!(b.sym.rest_color, [7, 8, 9]);
        assert_eq!(b.sym.hidden, [false, true, false]);
        assert!(b.sym.rest_hidden);
    }

    #[test]
    fn a_style_carries_its_own_palette() {
        let colors = vec![[9, 8, 7], [1, 2, 3], [4, 5, 6]];
        let mine = palettes::add(palettes::Palette::new("De la capa", colors.clone(), true));
        let mut a = layer(&["id"], &[&[1.0], &[2.0]]);
        (a.sym.kind, a.sym.field, a.sym.ramp) = (SymKind::Unique, Some(0), mine);
        a.reclassify();
        assert_eq!(a.sym.colors, colors[..2]);
        let text = format!("{{{}}}", vector_json(&a));
        // en otro equipo la paleta no existe: llega con el estilo
        let text = text.replace("De la capa", "De otro equipo");
        let mut b = layer(&["id"], &[&[1.0], &[2.0]]);
        apply_vector(&mut b, &Json::parse(&text).unwrap(), Values::Same, &mut Vec::new());
        let arrived = palettes::get(b.sym.ramp);
        assert_eq!((arrived.name.as_str(), arrived.discrete, arrived.colors), ("De otro equipo", true, colors));
        // un estilo anterior solo trae el número
        let old = Json::parse(r#"{"kind":"grid","ramp":3}"#).unwrap();
        let g = Grid::new(0.0, 0.0, 1.0, 2, 2).unwrap();
        let mut s = rs::GridStyle::new(&g);
        apply_grid(&g, &mut s, &old, Values::Same, &mut Vec::new());
        assert_eq!(s.ramp, 3);
    }

    #[test]
    fn classification_methods_and_manual_breaks_survive_saving() {
        use hipso_core::classify::Method;
        let mut a = layer(&["x"], &[&[1.0], &[1.2], &[0.9], &[10.0], &[10.5], &[9.8], &[50.0], &[51.0]]);
        a.sym.kind = SymKind::Graduated;
        a.sym.field = Some(0);
        a.sym.classes = 3;
        a.sym.method = Method::Jenks;
        a.reclassify();
        assert_eq!(a.sym.breaks, vec![0.9, 9.8, 50.0, 51.0]);
        a.sym.method = Method::Manual;
        a.sym.breaks = vec![0.0, 5.0, 100.0];
        a.reclassify();
        assert_eq!(a.sym.breaks, vec![0.0, 5.0, 100.0]);
        assert_eq!(a.sym.colors.len(), 2);
        let j = Json::parse(&format!("{{{}}}", vector_json(&a))).unwrap();
        let mut b = layer(&["x"], &[&[1.0], &[2.0]]);
        apply_vector(&mut b, &j, Values::Same, &mut Vec::new());
        assert_eq!((b.sym.method, b.sym.breaks.clone()), (Method::Manual, vec![0.0, 5.0, 100.0]));
        // un proyecto anterior solo tenía la casilla de cuantiles
        let old = Json::parse(r#"{"kind":"vector","symbol":"Colores graduados","field":"x","quantile":true,"classes":3}"#).unwrap();
        let mut c = layer(&["x"], &[&[1.0], &[2.0], &[3.0]]);
        apply_vector(&mut c, &old, Values::Own, &mut Vec::new());
        assert_eq!(c.sym.method, Method::Quantile);
    }

    #[test]
    fn a_grid_classified_by_jenks_keeps_its_breaks() {
        use hipso_core::classify::Method;
        let mut g = Grid::new(0.0, 0.0, 1.0, 10, 10).unwrap();
        for (i, v) in g.data.iter_mut().enumerate() {
            *v = if i < 50 { (i % 5) as f32 } else { 100.0 + (i % 5) as f32 };
        }
        let mut a = rs::GridStyle::new(&g);
        (a.mode, a.method, a.classes) = (GridMode::Classified, Method::Jenks, 2);
        a.reclassify(&g);
        assert_eq!(a.class_breaks(), vec![0.0, 100.0, 104.0]);
        let j = Json::parse(&format!("{{{}}}", grid_json(&a))).unwrap();
        let mut b = rs::GridStyle::new(&g);
        apply_grid(&g, &mut b, &j, Values::Same, &mut Vec::new());
        assert_eq!((b.method, b.class_breaks()), (Method::Jenks, vec![0.0, 100.0, 104.0]));
    }

    #[test]
    fn a_grid_style_keeps_or_recomputes_its_range() {
        let mut g = Grid::new(0.0, 0.0, 1.0, 10, 10).unwrap();
        for (i, v) in g.data.iter_mut().enumerate() {
            *v = i as f32;
        }
        let mut a = rs::GridStyle::new(&g);
        (a.mode, a.ramp, a.lo, a.hi) = (GridMode::Classified, 2, -5.0, 500.0);
        let j = Json::parse(&format!("{{{}}}", grid_json(&a))).unwrap();
        let mut b = rs::GridStyle::new(&g);
        let mut notes = Vec::new();
        apply_grid(&g, &mut b, &j, Values::Same, &mut notes);
        assert_eq!((b.mode, b.ramp, b.lo, b.hi), (GridMode::Classified, 2, -5.0, 500.0));
        apply_grid(&g, &mut b, &j, Values::Own, &mut notes);
        assert_eq!((b.lo, b.hi), hipso_core::raster::stretch(&g.data));
    }
}

//! Las paletas de color: las que trae el programa, con los cambios del usuario, y las que el
//! usuario crea. Se guardan en `paletas.txt`, en la carpeta de configuración, y se editan en la
//! ventana *Paletas de color*.

use std::path::PathBuf;
use std::sync::RwLock;

use super::*;
use crate::colour::{parse_hex, to_hex};
use crate::symbology::{CATEGORICAL, PALETTE, RAMPS};

/// Colores como mucho en una paleta.
const MAX_COLORS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<[u8; 3]>,
    /// Colores sueltos que se reparten entre categorías, sin mezclarse entre sí.
    pub discrete: bool,
    /// Una paleta borrada conserva su lugar: las capas la señalan por su número.
    removed: bool,
}

impl Palette {
    pub fn new(name: impl Into<String>, colors: Vec<[u8; 3]>, discrete: bool) -> Self {
        Self {
            name: name.into(),
            colors,
            discrete,
            removed: false,
        }
    }
}

struct Library {
    all: Vec<Palette>,
    /// El número de cada paleta cambiada, en orden. Solo crece: cada ventana de la aplicación
    /// recuerda hasta dónde ha leído y no le quita los cambios a otra.
    changes: Vec<usize>,
}

static LIBRARY: RwLock<Option<Library>> = RwLock::new(None);

fn built_in() -> Vec<Palette> {
    RAMPS
        .iter()
        .map(|(name, c)| Palette::new(*name, c.to_vec(), false))
        .chain([Palette::new("Categorías", PALETTE.to_vec(), true)])
        .collect()
}

/// Si la paleta viene con el programa: se puede cambiar y restaurar, pero no borrar ni renombrar.
pub fn is_built_in(i: usize) -> bool {
    i <= CATEGORICAL
}

fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(prefs::config_dir()?.join("paletas.txt"))
}

fn line(p: &Palette) -> String {
    let colors: Vec<String> = p.colors.iter().map(|c| to_hex(*c)).collect();
    format!("{};{};{}\n", p.name, u8::from(p.discrete), colors.join(","))
}

fn parse_line(text: &str) -> Option<Palette> {
    let mut it = text.rsplitn(3, ';');
    let (colors, discrete, name) = (it.next()?, it.next()?, it.next()?.trim());
    let colors: Vec<[u8; 3]> = colors.split(',').filter_map(parse_hex).take(MAX_COLORS).collect();
    (!name.is_empty() && !colors.is_empty()).then(|| Palette::new(name, colors, discrete.trim() == "1"))
}

fn merge(all: &mut Vec<Palette>, text: &str) {
    for p in text.lines().filter_map(parse_line) {
        match all.iter().position(|q| q.name == p.name) {
            Some(i) if is_built_in(i) => all[i].colors = p.colors,
            Some(i) => all[i] = p,
            None => all.push(p),
        }
    }
}

/// Solo lo que difiere de lo que trae el programa, para que una versión posterior pueda mejorar
/// las paletas que el usuario no ha tocado.
fn serialise(all: &[Palette]) -> String {
    let original = built_in();
    all.iter()
        .enumerate()
        .filter(|(i, p)| !p.removed && original.get(*i) != Some(*p))
        .map(|(_, p)| line(p))
        .collect()
}

fn with<R>(f: impl FnOnce(&mut Library) -> R) -> R {
    let mut guard = LIBRARY.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let lib = guard.get_or_insert_with(|| {
        let mut all = built_in();
        if let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) {
            merge(&mut all, &text);
        }
        Library { all, changes: Vec::new() }
    });
    f(lib)
}

/// La paleta `i`; la primera si no existe o se borró.
pub fn get(i: usize) -> Palette {
    with(|l| match l.all.get(i) {
        Some(p) if !p.removed => p.clone(),
        _ => l.all[0].clone(),
    })
}

pub fn name(i: usize) -> String {
    get(i).name
}

pub fn exists(i: usize) -> bool {
    with(|l| l.all.get(i).is_some_and(|p| !p.removed))
}

pub fn find(name: &str) -> Option<usize> {
    with(|l| l.all.iter().position(|p| !p.removed && p.name == name))
}

/// Las paletas que se ofrecen; las de colores sueltos solo donde hay categorías.
pub fn listed(discrete_too: bool) -> Vec<(usize, String)> {
    with(|l| {
        l.all
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.removed && (discrete_too || !p.discrete))
            .map(|(i, p)| (i, p.name.clone()))
            .collect()
    })
}

pub fn add(p: Palette) -> usize {
    with(|l| {
        l.all.push(p);
        l.all.len() - 1
    })
}

pub fn set(i: usize, p: Palette) {
    with(|l| {
        if let Some(old) = l.all.get_mut(i)
            && *old != p
        {
            *old = p;
            l.changes.push(i);
        }
    });
}

pub fn remove(i: usize) {
    if is_built_in(i) {
        return;
    }
    with(|l| {
        if let Some(p) = l.all.get_mut(i) {
            p.removed = true;
            l.changes.push(i);
        }
    });
}

pub fn restore(i: usize) {
    if let Some(p) = built_in().into_iter().nth(i) {
        set(i, p);
    }
}

/// `base`, o `base 2`, `base 3`… hasta dar con un nombre libre.
pub fn free_name(base: &str) -> String {
    if find(base).is_none() {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| find(n).is_none())
        .unwrap_or_default()
}

/// Las paletas cambiadas desde la lectura número `seen`, que se pone al día.
pub fn changes_since(seen: &mut usize) -> Vec<usize> {
    with(|l| {
        let new = l.changes.get(*seen..).unwrap_or_default().to_vec();
        *seen = l.changes.len();
        new
    })
}

pub fn save() {
    let Some(f) = file() else { return };
    let text = with(|l| serialise(&l.all));
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = hipso_core::paths::write_atomic(&f, text);
}

/// El color en `t` (de 0 a 1) de una paleta recorrida de forma continua.
pub fn interpolate(colors: &[[u8; 3]], t: f64, invert: bool) -> [u8; 3] {
    let last = colors.len().saturating_sub(1);
    let t = if invert { 1.0 - t } else { t };
    let t = t.clamp(0.0, 1.0) * last as f64;
    let i = (t.floor() as usize).min(last.saturating_sub(1));
    let f = t - i as f64;
    let a = colors.get(i).copied().unwrap_or_default();
    let b = colors.get(i + 1).copied().unwrap_or(a);
    std::array::from_fn(|k| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * f) as u8)
}

fn strip(ui: &mut egui::Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(320.0, 18.0), egui::Sense::hover());
    let n = if p.discrete { p.colors.len() } else { 64 };
    let w = rect.width() / n.max(1) as f32;
    for k in 0..n {
        let c = if p.discrete {
            p.colors[k]
        } else {
            interpolate(&p.colors, (k as f64 + 0.5) / n as f64, false)
        };
        let cell = Rect::from_min_size(rect.min + Vec2::new(w * k as f32, 0.0), Vec2::new(w + 0.5, rect.height()));
        ui.painter().rect_filled(cell, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
    }
}

/// Lo que la ventana recuerda entre fotogramas.
pub struct Editor {
    pub selected: usize,
    /// El nombre mientras se escribe; se aplica al salir del cuadro.
    name: Option<String>,
    confirm_delete: bool,
    unsaved: bool,
}

impl Editor {
    pub fn new(selected: usize) -> Self {
        Self {
            selected,
            name: None,
            confirm_delete: false,
            unsaved: false,
        }
    }

    fn select(&mut self, i: usize) {
        self.selected = i;
        self.name = None;
        self.confirm_delete = false;
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        if !exists(self.selected) {
            self.select(0);
        }
        let mut chosen = self.selected;
        ui.horizontal(|ui| {
            ui.label("Paleta");
            egui::ComboBox::from_id_salt("palette_pick")
                .width(220.0)
                .selected_text(name(chosen))
                .show_ui(ui, |ui| {
                    for (i, n) in listed(true) {
                        ui.selectable_value(&mut chosen, i, n);
                    }
                });
        });
        if chosen != self.selected {
            self.select(chosen);
        }
        let i = self.selected;
        let own = !is_built_in(i);
        let mut p = get(i);
        ui.horizontal(|ui| {
            ui.label("Nombre");
            let mut text = self.name.clone().unwrap_or_else(|| p.name.clone());
            let edit = ui.add_enabled(own, egui::TextEdit::singleline(&mut text).desired_width(220.0));
            if edit.changed() {
                // el punto y coma separa los campos en el archivo de paletas
                self.name = Some(text.replace([';', '\n'], " "));
            }
            if edit.lost_focus()
                && let Some(new) = self.name.take()
            {
                let new = new.trim();
                if !new.is_empty() && new != p.name {
                    p.name = free_name(new);
                }
            }
        });
        ui.add_enabled(own, egui::Checkbox::new(&mut p.discrete, "Colores sueltos (para categorías)"))
            .on_hover_text("Sin mezclar: cada categoría toma el color siguiente");
        strip(ui, &p);
        let fewest = if p.discrete { 1 } else { 2 };
        let mut remove_at = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(320.0);
            let many = p.colors.len() > fewest;
            for (k, c) in p.colors.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    crate::colour::button(ui, c);
                    if ui.add_enabled(many, egui::Button::new("×").small()).on_hover_text("Quitar este color").clicked() {
                        remove_at = Some(k);
                    }
                });
            }
        });
        if let Some(k) = remove_at {
            p.colors.remove(k);
        }
        if ui.add_enabled(p.colors.len() < MAX_COLORS, egui::Button::new("Añadir color")).clicked()
            && let Some(last) = p.colors.last().copied()
        {
            p.colors.push(last);
        }
        while p.colors.len() < fewest {
            let c = p.colors.last().copied().unwrap_or_default();
            p.colors.push(c);
        }
        if p != get(i) {
            set(i, p.clone());
            self.unsaved = true;
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Nueva paleta").clicked() {
                let new = Palette::new(free_name("Paleta nueva"), vec![[255, 255, 255], [40, 90, 160]], false);
                self.select(add(new));
                self.unsaved = true;
            }
            if ui.button("Duplicar").clicked() {
                let mut copy = p.clone();
                copy.name = free_name(&p.name);
                self.select(add(copy));
                self.unsaved = true;
            }
            if own {
                let label = if self.confirm_delete { "Confirmar el borrado" } else { "Borrar" };
                if ui.button(label).clicked() {
                    if self.confirm_delete {
                        remove(i);
                        self.select(0);
                        self.unsaved = true;
                    } else {
                        self.confirm_delete = true;
                    }
                }
            } else {
                let changed = built_in().get(i) != Some(&p);
                if ui.add_enabled(changed, egui::Button::new("Restaurar")).on_hover_text("Los colores que trae el programa").clicked() {
                    restore(i);
                    self.unsaved = true;
                }
            }
        });
        // se escribe al soltar el ratón, no en cada fotograma de un arrastre por el selector
        if self.unsaved && !ui.input(|s| s.pointer.any_down()) {
            save();
            self.unsaved = false;
        }
    }
}

impl App {
    pub fn palettes_window(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.palette_editor.take() else { return };
        let mut open = true;
        egui::Window::new("Paletas de color")
            .id(egui::Id::new("palette_editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| editor.ui(ui));
        if open {
            self.palette_editor = Some(editor);
        } else {
            save();
        }
    }

    /// Repinta las capas que usan una paleta que ha cambiado.
    pub fn apply_palette_changes(&mut self, ctx: &egui::Context) {
        let changed = changes_since(&mut self.palettes_seen);
        if changed.is_empty() {
            return;
        }
        for r in &mut self.refs {
            match &mut r.kind {
                // las demás capas no se tocan: perderían los colores cambiados uno a uno
                RefKind::Vector(v) if changed.contains(&v.sym.ramp) => v.sym.recolor(),
                RefKind::Raster { grid, tex, style } if changed.contains(&style.ramp) => {
                    *tex = to_texture(ctx, &format!("ref-{}", r.name), &rs::render_grid(grid, style), GRID_TEXTURE);
                }
                RefKind::Image(il) if il.pseudo.is_some_and(|p| changed.contains(&p.0)) => {
                    il.restyle(ctx, &r.name);
                }
                _ => {}
            }
        }
        self.surf3 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_stops_interpolate_as_the_built_in_ramps_always_did() {
        let stops = RAMPS[1].1;
        assert_eq!(interpolate(&stops, 0.0, false), stops[0]);
        assert_eq!(interpolate(&stops, 0.5, false), stops[2]);
        assert_eq!(interpolate(&stops, 1.0, false), stops[4]);
        assert_eq!(interpolate(&stops, 0.0, true), stops[4]);
        assert_eq!(interpolate(&[[10, 20, 30]], 0.7, false), [10, 20, 30]);
        assert_eq!(interpolate(&[[0, 0, 0], [100, 200, 50]], 0.5, false), [50, 100, 25]);
    }

    #[test]
    fn only_what_the_user_changed_is_written_and_read_back() {
        let mut all = built_in();
        assert_eq!(serialise(&all), "");
        all[1].colors[0] = [1, 2, 3];
        all.push(Palette::new("Mía; con punto y coma", vec![[255, 0, 0], [0, 0, 255]], true));
        let text = serialise(&all);
        assert_eq!(text.lines().count(), 2, "{text}");
        let mut back = built_in();
        merge(&mut back, &text);
        assert_eq!(back, all);
        merge(&mut back, "sin campos\n;1;#000000\nvacía;0;\n");
        assert_eq!(back, all);
    }
}

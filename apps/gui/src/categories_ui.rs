//! La ventana de las categorías de una capa con valores únicos: una fila por entrada de la leyenda,
//! con selección múltiple para dar color, agrupar y repartir una paleta.

use super::*;
use crate::symbology::{Entry, MAX_CATEGORIES, SymKind, Symbology, cmp_values};
use egui::{Align2, Rect, Sense, UiBuilder};
use std::collections::HashSet;

const ROW_H: f32 = 22.0;
const CHECK_X: f32 = 20.0;
const SWATCH_X: f32 = 42.0;
const VALUE_X: f32 = 92.0;
const COUNT_W: f32 = 80.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Column {
    #[default]
    Value,
    Legend,
    Count,
}

/// Lo que la ventana recuerda entre fotogramas. Las categorías se guardan por su valor: al volver a
/// clasificar cambian de sitio.
pub struct CategoriesWindow {
    pub layer: usize,
    /// La última pulsación fue en la ventana: las teclas son suyas y no del mapa.
    pub focused: bool,
    selected: HashSet<String>,
    /// La categoría pulsada la última vez: la que da el color a copiar.
    active: Option<String>,
    /// Desde dónde se extiende la selección con ⇧.
    anchor: Option<String>,
    search: String,
    /// Grupos desplegados, por su nombre.
    open: HashSet<String>,
    sort: Column,
    descending: bool,
    /// El nombre de leyenda que se está escribiendo: la categoría, el texto y si falta darle el foco.
    renaming: Option<(String, String, bool)>,
    /// La entrada a la que hay que llevar la lista al abrirla.
    reveal: Option<usize>,
}

/// Una fila de la lista: una entrada o, dentro de un grupo desplegado, una de sus categorías.
struct Row {
    entry: usize,
    member: Option<usize>,
}

enum Do {
    Colour(Vec<usize>, [u8; 3]),
    Hide(Vec<usize>, bool),
    Group,
    Ungroup,
    Palette(usize),
    Copy,
    Paste,
}

impl CategoriesWindow {
    pub fn new(layer: usize, reveal: Option<usize>) -> Self {
        Self {
            layer,
            focused: true,
            selected: HashSet::new(),
            active: None,
            anchor: None,
            search: String::new(),
            open: HashSet::new(),
            sort: Column::Value,
            descending: false,
            renaming: None,
            reveal,
        }
    }

    fn chosen(&self, s: &Symbology) -> Vec<usize> {
        let mut out: Vec<usize> = self.selected.iter().filter_map(|n| s.position(n)).collect();
        out.sort_unstable();
        out
    }

    fn rows(&self, s: &Symbology, entries: &[Entry]) -> Vec<Row> {
        let needle = self.search.trim().to_lowercase();
        let mut shown: Vec<usize> = (0..entries.len())
            .filter(|&e| {
                needle.is_empty()
                    || entries[e].members.iter().any(|&m| {
                        s.title(m).to_lowercase().contains(&needle)
                            || s.categories[m].to_lowercase().contains(&needle)
                    })
            })
            .collect();
        let count = |e: usize| {
            entries[e]
                .members
                .iter()
                .map(|&m| s.counts.get(m).copied().unwrap_or(0))
                .sum::<usize>()
        };
        match self.sort {
            Column::Value => {}
            Column::Legend => shown.sort_by(|&a, &b| {
                cmp_values(
                    s.title(entries[a].members[0]),
                    s.title(entries[b].members[0]),
                )
            }),
            Column::Count => shown.sort_by_cached_key(|&e| count(e)),
        }
        if self.descending {
            shown.reverse();
        }
        let mut rows = Vec::with_capacity(shown.len());
        for e in shown {
            rows.push(Row {
                entry: e,
                member: None,
            });
            let members = &entries[e].members;
            if members.len() > 1 && self.open.contains(s.title(members[0])) {
                rows.extend(members.iter().map(|&m| Row {
                    entry: e,
                    member: Some(m),
                }));
            }
        }
        rows
    }

    fn members<'a>(entries: &'a [Entry], row: &'a Row) -> &'a [usize] {
        match &row.member {
            Some(m) => std::slice::from_ref(m),
            None => &entries[row.entry].members,
        }
    }

    fn is_selected(&self, s: &Symbology, members: &[usize]) -> bool {
        members
            .iter()
            .all(|&m| self.selected.contains(&s.categories[m]))
    }

    fn click(
        &mut self,
        s: &Symbology,
        entries: &[Entry],
        rows: &[Row],
        at: usize,
        modifiers: egui::Modifiers,
    ) {
        let members = Self::members(entries, &rows[at]);
        let from = self.anchor.as_ref().and_then(|a| {
            rows.iter().position(|r| {
                Self::members(entries, r)
                    .first()
                    .is_some_and(|&m| s.categories[m] == *a)
            })
        });
        match from {
            Some(from) if modifiers.shift => {
                if !modifiers.command {
                    self.selected.clear();
                }
                for r in &rows[from.min(at)..=from.max(at)] {
                    self.selected.extend(
                        Self::members(entries, r)
                            .iter()
                            .map(|&m| s.categories[m].clone()),
                    );
                }
            }
            _ => {
                let was = self.is_selected(s, members);
                if !modifiers.command {
                    self.selected.clear();
                }
                for &m in members {
                    if modifiers.command && was {
                        self.selected.remove(&s.categories[m]);
                    } else {
                        self.selected.insert(s.categories[m].clone());
                    }
                }
                self.anchor = Some(s.categories[members[0]].clone());
            }
        }
        self.active = Some(s.categories[members[0]].clone());
    }

    fn select_shown(&mut self, s: &Symbology, entries: &[Entry], rows: &[Row]) {
        self.selected = rows
            .iter()
            .flat_map(|r| Self::members(entries, r))
            .map(|&m| s.categories[m].clone())
            .collect();
    }

    /// El color de la categoría activa o, si ya no está elegida, el de la primera elegida.
    fn source_colour(&self, s: &Symbology) -> Option<[u8; 3]> {
        let active = self
            .active
            .as_ref()
            .filter(|a| self.selected.contains(*a))
            .and_then(|a| s.position(a));
        active
            .or_else(|| self.chosen(s).first().copied())
            .map(|k| s.colors[k])
    }

    fn apply(&mut self, ctx: &egui::Context, s: &mut Symbology, what: Do) {
        let chosen = self.chosen(s);
        match what {
            Do::Colour(which, c) => s.set_color(&which, c),
            Do::Hide(which, hidden) => s.set_hidden(&which, hidden),
            Do::Group => {
                s.group(&chosen);
            }
            Do::Ungroup => s.ungroup(&chosen),
            Do::Palette(ramp) => s.paint_chosen(&chosen, ramp),
            Do::Copy => {
                if let Some(c) = self.source_colour(s) {
                    crate::colour::copy(ctx, c);
                }
            }
            Do::Paste => {
                if let Some(c) = crate::colour::copied(ctx) {
                    s.set_color(&chosen, c);
                }
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context, s: &mut Symbology) {
        if !self.focused || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (all, escape, copy, paste) = ctx.input(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            });
            (
                i.modifiers.command && i.key_pressed(egui::Key::A),
                i.key_pressed(egui::Key::Escape),
                copy,
                paste,
            )
        });
        if all {
            let entries = s.entries();
            let rows = self.rows(s, &entries);
            self.select_shown(s, &entries, &rows);
        }
        if escape {
            self.selected.clear();
        }
        if copy {
            self.apply(ctx, s, Do::Copy);
        }
        // un color copiado fuera del programa vale igual
        if let Some(text) = paste
            && let Some(c) = crate::colour::parse_hex(&text)
        {
            let chosen = self.chosen(s);
            s.set_color(&chosen, c);
        }
    }

    fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        s: &Symbology,
        entries: &[Entry],
        rows: &[Row],
        todo: &mut Option<Do>,
    ) {
        ui.horizontal(|ui| {
            let found = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Buscar…")
                    .desired_width(200.0),
            );
            let entered = found.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .button("Seleccionar todo")
                .on_hover_text("Todo lo que muestra la lista (⌘A, o Intro al buscar)")
                .clicked()
                || entered
            {
                self.select_shown(s, entries, rows);
            }
        });
        let chosen = self.chosen(s);
        let in_groups = chosen.iter().any(|&k| !s.labels[k].is_empty());
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!chosen.is_empty(), |ui| {
                ui.label("Color");
                let mut c = self.source_colour(s).unwrap_or(s.rest_color);
                if crate::colour::button(ui, &mut c).changed() {
                    *todo = Some(Do::Colour(chosen.clone(), c));
                }
                if ui.button("Copiar").on_hover_text("⌘C").clicked() {
                    *todo = Some(Do::Copy);
                }
                if ui
                    .button("Pegar")
                    .on_hover_text("⌘V: el color copiado, a todo lo elegido")
                    .clicked()
                {
                    *todo = Some(Do::Paste);
                }
            });
            ui.separator();
            if ui
                .add_enabled(chosen.len() > 1, egui::Button::new("Agrupar"))
                .on_hover_text("Un solo color y una sola entrada en la leyenda")
                .clicked()
            {
                *todo = Some(Do::Group);
            }
            if ui
                .add_enabled(in_groups, egui::Button::new("Separar"))
                .clicked()
            {
                *todo = Some(Do::Ungroup);
            }
            ui.add_enabled_ui(!chosen.is_empty(), |ui| {
                egui::ComboBox::from_id_salt("cats_palette")
                    .width(130.0)
                    .selected_text("Aplicar paleta")
                    .show_ui(ui, |ui| {
                        for (ramp, name) in crate::palettes::listed(true) {
                            if ui.selectable_label(false, name).clicked() {
                                *todo = Some(Do::Palette(ramp));
                            }
                        }
                    });
            });
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::hover());
        let legend_x = legend_x(rect);
        for (column, title, x0, x1) in [
            (Column::Value, "Valor", rect.left() + VALUE_X, legend_x),
            (Column::Legend, "Leyenda", legend_x, rect.right() - COUNT_W),
            (
                Column::Count,
                "Elementos",
                rect.right() - COUNT_W,
                rect.right(),
            ),
        ] {
            let cell = Rect::from_x_y_ranges(x0..=x1, rect.y_range());
            let r = ui.interact(cell, ui.id().with(("cats_head", title)), Sense::click());
            let arrow = match (self.sort == column, self.descending) {
                (false, _) => "",
                (true, false) => " ⏶",
                (true, true) => " ⏷",
            };
            ui.painter().text(
                cell.left_center(),
                Align2::LEFT_CENTER,
                format!("{title}{arrow}"),
                egui::TextStyle::Button.resolve(ui.style()),
                ui.visuals().strong_text_color(),
            );
            if r.clicked() {
                self.descending = self.sort == column && !self.descending;
                self.sort = column;
            }
        }
        ui.separator();
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        s: &mut Symbology,
        entries: &[Entry],
        rows: &[Row],
        at: usize,
        todo: &mut Option<Do>,
    ) {
        let row = &rows[at];
        let members = Self::members(entries, row);
        let first = members[0];
        let name = s.categories[first].clone();
        let group = row.member.is_none() && members.len() > 1;
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::hover());
        let r = ui.interact(
            rect,
            ui.id().with(("cats_row", &name, row.member.is_some())),
            Sense::click(),
        );
        let selected = self.is_selected(s, members);
        let visuals = ui.visuals();
        let text = if selected {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        if selected {
            ui.painter()
                .rect_filled(rect, 2.0, visuals.selection.bg_fill);
        } else if r.hovered() {
            ui.painter()
                .rect_filled(rect, 2.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let legend_x = legend_x(rect);
        let indent = if row.member.is_some() { 16.0 } else { 0.0 };
        let cell = |ui: &egui::Ui, x0: f32, x1: f32, t: &str| {
            let clip = Rect::from_x_y_ranges(x0..=x1 - 6.0, rect.y_range());
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .text(
                    clip.left_center(),
                    Align2::LEFT_CENTER,
                    t,
                    font.clone(),
                    text,
                );
        };
        let value = if group {
            format!("{} valores", members.len())
        } else if name.is_empty() {
            "(vacío)".to_string()
        } else {
            name.clone()
        };
        cell(ui, rect.left() + VALUE_X + indent, legend_x, &value);
        let count: usize = members
            .iter()
            .map(|&m| s.counts.get(m).copied().unwrap_or(0))
            .sum();
        cell(ui, rect.right() - COUNT_W, rect.right(), &count.to_string());

        let renaming = row.member.is_none() && self.renaming.as_ref().is_some_and(|x| x.0 == name);
        if renaming {
            let area =
                Rect::from_x_y_ranges(legend_x..=rect.right() - COUNT_W - 6.0, rect.y_range());
            if let Some((_, buffer, focus)) = &mut self.renaming {
                let edit = ui.put(area, egui::TextEdit::singleline(buffer));
                if std::mem::take(focus) {
                    edit.request_focus();
                } else if edit.lost_focus() {
                    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let new = std::mem::take(buffer);
                    self.renaming = None;
                    if !escape {
                        // el grupo desplegado sigue así con su nombre nuevo
                        if self.open.remove(s.title(first)) {
                            self.open.insert(new.trim().to_string());
                        }
                        s.rename(first, &new);
                    }
                }
            }
        } else if row.member.is_none() {
            cell(ui, legend_x, rect.right() - COUNT_W, s.title(first));
        }

        if group {
            let title = s.title(first).to_string();
            let open = self.open.contains(&title);
            let arrow = Rect::from_min_size(rect.min, egui::vec2(CHECK_X - 2.0, ROW_H));
            let a = ui.interact(arrow, r.id.with("arrow"), Sense::click());
            ui.painter().text(
                arrow.center(),
                Align2::CENTER_CENTER,
                if open { "⏷" } else { "⏵" },
                font.clone(),
                text,
            );
            if a.clicked() && !self.open.remove(&title) {
                self.open.insert(title);
            }
        }

        if row.member.is_none() {
            let area = Rect::from_x_y_ranges(rect.left() + CHECK_X..=rect.left() + SWATCH_X - 4.0, rect.y_range());
            let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt(("cats_check", &name)));
            let mut shown = !s.hidden[first];
            if child.add(egui::Checkbox::without_text(&mut shown)).on_hover_text("Se ve en el mapa").changed() {
                let which = if selected { self.chosen(s) } else { members.to_vec() };
                *todo = Some(Do::Hide(which, !shown));
            }
            let size = ui.spacing().interact_size;
            let swatch = Rect::from_min_size(
                egui::pos2(rect.left() + SWATCH_X, rect.center().y - size.y / 2.0),
                size,
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(swatch)
                    .id_salt(("cats_swatch", &name)),
            );
            let mut c = s.colors[first];
            if crate::colour::button(&mut child, &mut c).changed() {
                let which = if selected {
                    self.chosen(s)
                } else {
                    members.to_vec()
                };
                *todo = Some(Do::Colour(which, c));
            }
        }

        if r.clicked() {
            let modifiers = ui.input(|i| i.modifiers);
            self.click(s, entries, rows, at, modifiers);
        }
        if r.secondary_clicked() && !selected {
            self.click(s, entries, rows, at, egui::Modifiers::NONE);
        }
        let rename = |w: &mut Self, s: &Symbology| {
            w.renaming = Some((name.clone(), s.title(first).to_string(), true));
        };
        if r.double_clicked() && row.member.is_none() {
            rename(self, s);
        }
        r.context_menu(|ui| {
            for (label, what) in [
                ("Copiar color", Do::Copy),
                ("Pegar color", Do::Paste),
                ("Agrupar", Do::Group),
                ("Separar", Do::Ungroup),
                ("Ocultar en el mapa", Do::Hide(self.chosen(s), true)),
                ("Mostrar en el mapa", Do::Hide(self.chosen(s), false)),
            ] {
                if ui.button(label).clicked() {
                    *todo = Some(what);
                    ui.close();
                }
            }
            if row.member.is_none() && ui.button("Cambiar el nombre en la leyenda").clicked() {
                rename(self, s);
                ui.close();
            }
        });
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, s: &mut Symbology) {
        let ctx = ui.ctx().clone();
        self.keys(&ctx, s);
        let entries = s.entries();
        if let Some(e) = self.reveal
            && let Some(entry) = entries.get(e)
        {
            self.selected = entry
                .members
                .iter()
                .map(|&m| s.categories[m].clone())
                .collect();
        }
        let rows = self.rows(s, &entries);
        let mut todo = None;
        self.toolbar(ui, s, &entries, &rows, &mut todo);
        ui.add_space(4.0);
        self.header(ui);
        let footer = ROW_H * if s.omitted > 0 { 3.0 } else { 2.0 };
        let height = (ui.available_height() - footer).max(ROW_H * 4.0);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("cats_list")
            .auto_shrink([false, false])
            .max_height(height);
        if let Some(e) = self.reveal.take()
            && let Some(at) = rows.iter().position(|r| r.entry == e)
        {
            area = area.vertical_scroll_offset(at as f32 * (ROW_H + ui.spacing().item_spacing.y));
        }
        area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for at in range {
                self.row(ui, s, &entries, &rows, at, &mut todo);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(format!(
                "Categorías: {} · elegidas: {}",
                s.categories.len(),
                self.selected.len()
            ));
            ui.separator();
            ui.label(format!("Resto ({})", s.rest))
                .on_hover_text("Los elementos cuyo valor no está en la lista");
            crate::colour::button(ui, &mut s.rest_color);
            let mut shown = !s.rest_hidden;
            if ui.checkbox(&mut shown, "Visible").changed() {
                s.rest_hidden = !shown;
            }
        });
        if s.omitted > 0 {
            ui.label(format!(
                "El campo tiene {} valores más de los {MAX_CATEGORIES} que se listan: se dibujan como «resto».",
                s.omitted
            ));
        }
        if let Some(what) = todo {
            self.apply(&ctx, s, what);
        }
    }
}

fn legend_x(rect: Rect) -> f32 {
    let free = (rect.width() - VALUE_X - COUNT_W).max(0.0);
    rect.left() + VALUE_X + free * 0.5
}

impl App {
    pub fn categories_window(&mut self, ctx: &egui::Context) {
        if let Some((layer, reveal)) = ctx
            .data_mut(|d| d.remove_temp::<(usize, Option<usize>)>(egui::Id::new("open_categories")))
        {
            self.categories = Some(CategoriesWindow::new(layer, reveal));
        }
        let Some(mut window) = self.categories.take() else {
            return;
        };
        let Some(RefLayer {
            name,
            kind: RefKind::Vector(v),
            ..
        }) = self.refs.get_mut(window.layer)
        else {
            return;
        };
        if v.sym.kind != SymKind::Unique || v.sym.categories.is_empty() {
            return;
        }
        let field = v
            .sym
            .field
            .and_then(|c| v.data.fields.get(c))
            .map_or("", String::as_str);
        let title = format!("Categorías — {name} · {field}");
        let mut open = true;
        let shown = egui::Window::new(title)
            .id(egui::Id::new("categories_window"))
            .open(&mut open)
            .collapsible(false)
            .default_size([560.0, 460.0])
            .default_pos([440.0, 200.0])
            .min_width(480.0)
            .show(ctx, |ui| window.ui(ui, &mut v.sym));
        v.deselect_hidden();
        // el selector de color y el menú de una fila quedan fuera de la ventana pero son de ella
        if let Some(pos) = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        }) && !egui::Popup::is_any_open(ctx)
        {
            window.focused =
                shown.is_some_and(|w| ctx.layer_id_at(pos) == Some(w.response.layer_id));
        }
        if open {
            self.categories = Some(window);
        }
    }
}

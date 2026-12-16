//! Elementos de cinta al estilo de una cinta de opciones: una tira de pestañas, grupos con un
//! título, botones grandes (icono sobre la etiqueta) y pequeños (icono junto a la etiqueta).

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Response, Sense, Stroke, Ui, Vec2};

use crate::theme::Tokens;

fn fill(t: &Tokens, r: &Response, selected: bool) -> Color32 {
    if selected {
        t.selection
    } else if r.is_pointer_button_down_on() {
        t.border
    } else if r.hovered() {
        t.hover
    } else {
        Color32::TRANSPARENT
    }
}

pub fn big_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, selected: bool) -> Response {
    let r = big_button_body(ui, t, icon, label, selected);
    match crate::tips::tip(label) {
        Some(tip) => r.on_hover_text(tip),
        None => r,
    }
}

pub fn big_button_body(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, selected: bool) -> Response {
    let lines: Vec<&str> = label.split('\n').collect();
    let w = big_width(ui, label);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 66.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, 4.0, fill(t, &r, selected));
        if selected {
            p.rect_stroke(
                rect,
                4.0,
                Stroke::new(1.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }
        draw_icon(
            p,
            Pos2::new(rect.center().x, rect.top() + 21.0),
            26.0,
            icon,
            if selected { t.accent } else { t.text },
        );
        for (k, l) in lines.iter().enumerate() {
            p.text(
                Pos2::new(rect.center().x, rect.top() + 43.0 + k as f32 * 12.0),
                Align2::CENTER_CENTER,
                *l,
                FontId::proportional(11.5),
                t.text,
            );
        }
    }
    r
}

/// Un icono de 18 px junto a una etiqueta, en una fila de 22 px.
pub fn small_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, selected: bool) -> Response {
    small_button_on(ui, t, icon, label, selected, true)
}

/// Un botón pequeño que se puede desactivar: se dibuja atenuado y no responde a los clics.
pub fn small_button_on(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, selected: bool, enabled: bool) -> Response {
    let r = small_button_body(ui, t, icon, label, selected, enabled);
    match crate::tips::tip(label) {
        Some(tip) => r.on_hover_text(tip),
        None => r,
    }
}

fn small_button_body(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, selected: bool, enabled: bool) -> Response {
    let w = small_width(ui, label);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 22.0), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let ink = if enabled { t.text } else { t.weak };
        p.rect_filled(rect, 4.0, if enabled { fill(t, &r, selected) } else { Color32::TRANSPARENT });
        draw_icon(
            p,
            Pos2::new(rect.left() + 12.0, rect.center().y),
            15.0,
            icon,
            if selected { t.accent } else { ink },
        );
        p.text(
            Pos2::new(rect.left() + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            ink,
        );
    }
    r
}

/// Un botón con icono para la barra de estado, que es más baja que la cinta (cabe en 18 px).
pub fn status_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str) -> Response {
    let w = text_width(ui, label, 11.5) + 30.0;
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, 4.0, fill(t, &r, false));
        draw_icon(p, Pos2::new(rect.left() + 11.0, rect.center().y), 13.0, icon, t.text);
        p.text(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.5),
            t.weak,
        );
    }
    match crate::tips::tip(label) {
        Some(tip) => r.on_hover_text(tip),
        None => r,
    }
}

/// Un botón pequeño que abre un menú debajo, dibujado como [`small_button`] con un ▾ tras la
/// etiqueta, de modo que los menús quedan en la cinta como las demás órdenes.
pub fn small_menu(
    ui: &mut Ui,
    t: &Tokens,
    icon: &str,
    label: &str,
    enabled: bool,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let text = format!("{label}  ▾");
    // dentro del menú emergente de un grupo plegado, un menú emergente propio cerraría el primero
    // antes de que se pudiera elegir nada: tiene que ser un submenú
    if in_folded_popup(ui.ctx()) {
        return ui
            .add_enabled_ui(enabled, |ui| ui.menu_button(text, add).response)
            .inner;
    }
    let r = ui
        .add_enabled_ui(enabled, |ui| small_button_body(ui, t, icon, &text, false, true))
        .inner;
    egui::Popup::menu(&r).show(add);
    r
}

/// Una orden de un grupo de la cinta: su icono y etiqueta, si su ventana está abierta y lo que hace
/// un clic.
pub struct Item<A> {
    pub icon: &'static str,
    pub label: &'static str,
    pub on: bool,
    pub action: A,
}

/// Un botón grande que abre un menú de órdenes.
pub struct Menu<A> {
    pub icon: &'static str,
    pub label: &'static str,
    pub items: Vec<Item<A>>,
}

/// Un grupo de la cinta descrito como datos, para poder dibujarlo entero o plegado en un botón.
pub struct Group<A> {
    pub caption: &'static str,
    /// El icono del grupo cuando está plegado.
    pub icon: &'static str,
    /// Botones grandes, luego botones grandes de menú y luego columnas de hasta tres pequeños.
    pub big: Vec<Item<A>>,
    pub menus: Vec<Menu<A>>,
    pub columns: Vec<Vec<Item<A>>>,
}

impl<A> Group<A> {
    /// Cada orden del grupo, en el orden en que se dibujan.
    fn items(&self) -> impl Iterator<Item = &Item<A>> {
        self.big
            .iter()
            .chain(self.menus.iter().flat_map(|m| m.items.iter()))
            .chain(self.columns.iter().flatten())
    }
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

fn big_width(ui: &Ui, label: &str) -> f32 {
    let w = label
        .split('\n')
        .map(|l| text_width(ui, l, 11.5))
        .fold(0.0, f32::max);
    (w + 16.0).max(52.0)
}

fn small_width(ui: &Ui, label: &str) -> f32 {
    (text_width(ui, label, 12.0) + 34.0).max(60.0)
}

impl<A> Group<A> {
    fn width(&self, ui: &Ui) -> f32 {
        let big: f32 = self
            .big
            .iter()
            .map(|i| big_width(ui, i.label) + 2.0)
            .sum::<f32>()
            + self
                .menus
                .iter()
                .map(|m| big_width(ui, &format!("{} ▾", m.label)) + 2.0)
                .sum::<f32>();
        let cols: f32 = self
            .columns
            .iter()
            .map(|c| {
                c.iter()
                    .map(|i| small_width(ui, i.label))
                    .fold(0.0, f32::max)
                    + 2.0
            })
            .sum();
        (big + cols).max(text_width(ui, self.caption, 11.0)) + 12.0
    }

    fn folded_width(&self, ui: &Ui) -> f32 {
        big_width(ui, &format!("{} ▾", self.caption)) + 12.0
    }
}

/// Dibuja un botón; si `reason` dice por qué no se puede usar ahora, queda atenuado, no responde y
/// su ayuda emergente explica el motivo en lugar de desaparecer.
pub fn gated(ui: &mut Ui, reason: Option<&'static str>, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    match reason {
        None => add(ui),
        Some(why) => ui.add_enabled_ui(false, add).inner.on_disabled_hover_text(why),
    }
}

/// Dibuja los grupos enteros cuando caben en el ancho de la cinta; cuando no, los grupos de la
/// derecha se pliegan, cada uno en un botón grande con un menú de sus órdenes, de modo que toda
/// orden queda a un clic sea cual sea el tamaño de la ventana.
pub fn adaptive_groups<A: Copy>(
    ui: &mut Ui,
    t: &Tokens,
    groups: &[Group<A>],
    block: impl Fn(A) -> Option<&'static str>,
    mut act: impl FnMut(A),
) {
    let avail = ui.available_width() - 24.0;
    let mut folded = vec![false; groups.len()];
    let mut total: f32 = groups.iter().map(|g| g.width(ui)).sum();
    // desde la derecha, y solo donde plegar ahorra sitio
    for k in (0..groups.len()).rev() {
        if total <= avail {
            break;
        }
        let saved = groups[k].width(ui) - groups[k].folded_width(ui);
        if saved > 0.0 {
            total -= saved;
            folded[k] = true;
        }
    }
    for (g, fold) in groups.iter().zip(folded) {
        if fold {
            group(ui, t, g.caption, |ui| {
                let any_on = g.items().any(|i| i.on);
                let label = format!("{} ▾", g.caption);
                let r = big_button_body(ui, t, g.icon, &label, any_on);
                egui::Popup::menu(&r).show(|ui| {
                    for i in g.items() {
                        if gated(ui, block(i.action), |ui| small_button(ui, t, i.icon, &i.label.replace('\n', " "), i.on)).clicked() {
                            act(i.action);
                        }
                    }
                });
            });
            continue;
        }
        group(ui, t, g.caption, |ui| {
            for i in &g.big {
                if gated(ui, block(i.action), |ui| big_button(ui, t, i.icon, i.label, i.on)).clicked() {
                    act(i.action);
                }
            }
            for m in &g.menus {
                let on = m.items.iter().any(|i| i.on);
                let r = big_button_body(ui, t, m.icon, &format!("{} ▾", m.label), on);
                egui::Popup::menu(&r).show(|ui| {
                    for i in &m.items {
                        if gated(ui, block(i.action), |ui| small_button(ui, t, i.icon, &i.label.replace('\n', " "), i.on)).clicked() {
                            act(i.action);
                        }
                    }
                });
            }
            for col in &g.columns {
                ui.vertical(|ui| {
                    for i in col {
                        if gated(ui, block(i.action), |ui| small_button(ui, t, i.icon, i.label, i.on)).clicked() {
                            act(i.action);
                        }
                    }
                });
            }
        });
    }
}

/// Empieza una fila de la cinta cuyos [`fold_group`] comparten `avail` píxeles.
pub fn fold_begin(ctx: &egui::Context, avail: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("rf_avail"), avail);
        d.insert_temp(egui::Id::new("rf_used"), 0.0f32);
    });
}

/// Un [`group`] que se pliega en un botón con un menú que contiene sus controles cuando los grupos
/// anteriores no le dejan sitio a él y a los `after` grupos que le siguen. Su ancho se mide la
/// primera vez que se dibuja entero, así que el primer fotograma nunca se pliega.
pub fn fold_group(
    ui: &mut Ui,
    t: &Tokens,
    caption: &str,
    icon: &str,
    after: usize,
    add: impl FnOnce(&mut Ui),
) {
    let ctx = ui.ctx().clone();
    let (wid, avail_id, used_id) = (
        egui::Id::new(("rf_w", caption)),
        egui::Id::new("rf_avail"),
        egui::Id::new("rf_used"),
    );
    let (full, avail, used) = ctx.data(|d| {
        (
            d.get_temp::<f32>(wid),
            d.get_temp::<f32>(avail_id).unwrap_or(f32::MAX),
            d.get_temp::<f32>(used_id).unwrap_or(0.0),
        )
    });
    let label = format!("{caption} ▾");
    let folded_w = big_width(ui, &label) + 24.0;
    if full.is_some_and(|w| used + w + after as f32 * folded_w > avail) {
        group(ui, t, caption, |ui| {
            let r = big_button_body(ui, t, icon, &label, false);
            egui::Popup::menu(&r)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    // los controles dicen que están en un menú emergente: un menú dentro de él
                    // tiene que ser un submenú
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rf_in_popup"), true));
                    ui.horizontal(add);
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rf_in_popup"), false));
                });
        });
        ctx.data_mut(|d| d.insert_temp(used_id, used + folded_w));
        return;
    }
    let x0 = ui.cursor().min.x;
    group(ui, t, caption, add);
    let w = ui.cursor().min.x - x0;
    ctx.data_mut(|d| {
        d.insert_temp(wid, w);
        d.insert_temp(used_id, used + w);
    });
}

/// Si los controles que se dibujan están en el menú emergente de un grupo plegado, donde un menú
/// tiene que ser un submenú (`ui.menu_button`) y no un menú emergente propio, que cerraría el
/// primero.
pub fn in_folded_popup(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new("rf_in_popup")))
        .unwrap_or(false)
}

/// El espaciado de los controles de formulario dentro de un grupo de la cinta: tres filas caben en
/// la altura de un grupo, todo control tiene la misma altura y las filas se alinean entre grupos.
pub fn compact(ui: &mut Ui) {
    let s = ui.spacing_mut();
    s.interact_size.y = 20.0;
    s.button_padding = Vec2::new(6.0, 1.0);
    s.item_spacing = Vec2::new(6.0, 3.0);
}

/// Un botón − y uno + lado a lado, con sus ayudas emergentes; `step(-1)` o `step(1)` en un clic.
pub fn stepper(ui: &mut Ui, less: &str, more: &str, mut step: impl FnMut(i32)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if ui
            .add(egui::Button::new("−").min_size(Vec2::new(26.0, 20.0)))
            .on_hover_text(less)
            .clicked()
        {
            step(-1);
        }
        if ui
            .add(egui::Button::new("+").min_size(Vec2::new(26.0, 20.0)))
            .on_hover_text(more)
            .clicked()
        {
            step(1);
        }
    });
}

/// Un botón de icono cuadrado de 28 px para paneles, iluminado cuando `selected`, con su nombre
/// como ayuda emergente.
/// Un botón de herramienta cuadrado; con `enabled` falso se pinta apagado y no responde. No usa
/// `add_enabled_ui`, que abre un subárea y rompe el salto de línea de un `horizontal_wrapped`:
/// la fila dejaría de plegarse y el panel ya no podría hacerse más estrecho.
pub fn tool_button_on(ui: &mut Ui, t: &Tokens, icon: &str, tip: &str, selected: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(Vec2::new(30.0, 28.0), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if !enabled {
            draw_icon(p, rect.center(), 18.0, icon, t.weak);
            // los iconos de color no cambian con el tinte: se velan con el fondo del panel
            let v = t.pane;
            p.rect_filled(rect, 4.0, Color32::from_rgba_unmultiplied(v.r(), v.g(), v.b(), 190));
            return r;
        }
        p.rect_filled(rect, 4.0, fill(t, &r, selected));
        if selected {
            p.rect_stroke(
                rect,
                4.0,
                Stroke::new(1.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }
        draw_icon(
            p,
            rect.center(),
            18.0,
            icon,
            if selected { t.accent } else { t.text },
        );
    }
    r.on_hover_text(tip)
}

/// Hace que [`group`] dibuje sus controles como una sección plegable de un panel vertical (lo que
/// necesita el panel lateral) en lugar de como un grupo de la cinta; actívese antes del panel y
/// desactívese después.
pub fn panel_groups(ui: &Ui, on: bool) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("panel_groups"), on));
}

/// Un grupo de controles con su título centrado debajo y una línea después.
pub fn group(ui: &mut Ui, t: &Tokens, caption: &str, add: impl FnOnce(&mut Ui)) {
    if ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new("panel_groups"))).unwrap_or(false) {
        egui::CollapsingHeader::new(egui::RichText::new(caption).strong())
            .id_salt(("panel_group", caption))
            .default_open(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                add(ui);
            });
        return;
    }
    let r = ui
        .vertical(|ui| {
            // los controles empiezan arriba del grupo, como en toda cinta: las filas de distintos
            // grupos se alinean y un grupo más alto nunca empuja su título fuera de la cinta
            let inner = ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                ui.set_min_height(70.0);
                ui.set_max_height(70.0);
                add(ui);
            });
            let w = inner
                .response
                .rect
                .width()
                .max(caption.chars().count() as f32 * 6.0);
            ui.allocate_ui_with_layout(
                Vec2::new(w, 14.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.label(egui::RichText::new(caption).size(11.0).color(t.weak));
                },
            );
        })
        .response;
    let x = r.rect.right() + 4.0;
    ui.painter().line_segment(
        [
            Pos2::new(x, r.rect.top() + 4.0),
            Pos2::new(x, r.rect.bottom() - 2.0),
        ],
        Stroke::new(1.0, t.border_strong),
    );
    ui.add_space(8.0);
}

/// La tira de pestañas: texto plano, la abierta en negrita con una línea de color debajo. La primera
/// (la del proyecto) no cambia de vista. Devuelve la pestaña pulsada (0 la del proyecto), también
/// cuando ya era la activa: así un clic en «Mapa» cierra el menú de proyecto.
pub fn tab_strip(
    ui: &mut Ui,
    t: &Tokens,
    tabs: &[&str],
    contextual_from: usize,
    active: &mut usize,
    project_open: bool,
) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (k, name) in tabs.iter().enumerate() {
            let on = if k == 0 { project_open } else { !project_open && *active == k - 1 };
            let font = FontId::proportional(13.0);
            let color = if k > contextual_from { t.accent } else { t.text };
            let galley = ui.painter().layout_no_wrap(name.to_string(), font.clone(), color);
            let w = galley.size().x + 24.0;
            let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
            let color = if r.hovered() && !on { t.accent } else { color };
            let text = if on {
                // un semi-negrita: dos trazos desplazados 0,3 puntos en total
                for dx in [-0.15, 0.15] {
                    ui.painter().text(rect.center() + Vec2::new(dx, 0.0), Align2::CENTER_CENTER, *name, font.clone(), color);
                }
                None
            } else {
                Some(color)
            };
            if let Some(c) = text {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, *name, font, c);
            }
            if on {
                let half = galley.size().x / 2.0;
                let y = rect.bottom() - 2.0;
                ui.painter().line_segment(
                    [Pos2::new(rect.center().x - half, y), Pos2::new(rect.center().x + half, y)],
                    Stroke::new(3.0, t.accent),
                );
            }
            if r.clicked() {
                clicked = Some(k);
                if k > 0 {
                    *active = k - 1;
                }
            }
        }
    });
    clicked
}

type Line = (Vec<[f32; 2]>, bool);

/// Los iconos dibujados (nombres que empiezan por `@`), como polilíneas en un cuadrado unidad más
/// puntos.
fn icon_shapes(name: &str) -> (Vec<Line>, Vec<[f32; 2]>) {
    let rect: Vec<[f32; 2]> = vec![[0.1, 0.15], [0.9, 0.15], [0.9, 0.85], [0.1, 0.85]];
    let open = |v: &[[f32; 2]]| (v.to_vec(), false);
    match name {
        "classify" => (
            vec![open(&[
                [0.05, 0.78],
                [0.3, 0.62],
                [0.55, 0.74],
                [0.95, 0.52],
            ])],
            vec![
                [0.2, 0.3],
                [0.45, 0.2],
                [0.7, 0.3],
                [0.4, 0.42],
                [0.85, 0.2],
            ],
        ),
        "dtm" => (
            vec![open(&[
                [0.05, 0.85],
                [0.3, 0.35],
                [0.5, 0.62],
                [0.72, 0.2],
                [0.95, 0.85],
            ])],
            vec![],
        ),
        "terrain" => (
            vec![
                open(&[
                    [0.05, 0.85],
                    [0.35, 0.3],
                    [0.55, 0.6],
                    [0.75, 0.15],
                    [0.95, 0.85],
                ]),
                open(&[[0.15, 0.7], [0.4, 0.85], [0.65, 0.7], [0.85, 0.85]]),
            ],
            vec![],
        ),
        "chm" => (
            vec![
                (vec![[0.5, 0.08], [0.88, 0.66], [0.12, 0.66]], true),
                open(&[[0.5, 0.66], [0.5, 0.92]]),
            ],
            vec![],
        ),
        "plan" => (vec![(rect, true)], vec![]),
        "pp" => (
            vec![(rect, true), open(&[[0.1, 0.58], [0.9, 0.58]])],
            vec![],
        ),
        "p3" => (
            vec![(rect, true), open(&[[0.5, 0.15], [0.5, 0.85]])],
            vec![],
        ),
        "all" => (
            vec![
                (rect, true),
                open(&[[0.58, 0.15], [0.58, 0.85]]),
                open(&[[0.58, 0.5], [0.9, 0.5]]),
            ],
            vec![],
        ),
        "shape" => (
            vec![(
                vec![
                    [0.5, 0.08],
                    [0.9, 0.3],
                    [0.9, 0.7],
                    [0.5, 0.92],
                    [0.1, 0.7],
                    [0.1, 0.3],
                ],
                true,
            )],
            vec![],
        ),
        "tin" => (
            vec![
                (vec![[0.08, 0.82], [0.5, 0.12], [0.92, 0.82]], true),
                open(&[[0.5, 0.12], [0.5, 0.82]]),
                open(&[[0.08, 0.82], [0.5, 0.5], [0.92, 0.82]]),
            ],
            vec![],
        ),
        "aoi" => (
            vec![(
                vec![
                    [0.5, 0.1],
                    [0.9, 0.4],
                    [0.75, 0.88],
                    [0.25, 0.88],
                    [0.1, 0.4],
                ],
                true,
            )],
            vec![
                [0.5, 0.1],
                [0.9, 0.4],
                [0.75, 0.88],
                [0.25, 0.88],
                [0.1, 0.4],
            ],
        ),
        "density" => (
            vec![],
            (0..9)
                .map(|k| [0.2 + 0.3 * (k % 3) as f32, 0.2 + 0.3 * (k / 3) as f32])
                .collect(),
        ),
        "full" => (
            vec![
                open(&[[0.1, 0.35], [0.1, 0.1], [0.35, 0.1]]),
                open(&[[0.65, 0.1], [0.9, 0.1], [0.9, 0.35]]),
                open(&[[0.9, 0.65], [0.9, 0.9], [0.65, 0.9]]),
                open(&[[0.35, 0.9], [0.1, 0.9], [0.1, 0.65]]),
            ],
            vec![],
        ),
        "relink" => (
            vec![
                open(&[[0.12, 0.5], [0.12, 0.2], [0.42, 0.2]]),
                open(&[[0.88, 0.5], [0.88, 0.8], [0.58, 0.8]]),
                open(&[[0.3, 0.5], [0.5, 0.35], [0.7, 0.5], [0.5, 0.65], [0.3, 0.5]]),
            ],
            vec![],
        ),
        "prev" => (
            vec![
                open(&[
                    [0.85, 0.35],
                    [0.55, 0.22],
                    [0.25, 0.4],
                    [0.2, 0.68],
                    [0.5, 0.85],
                ]),
                open(&[[0.4, 0.08], [0.55, 0.22], [0.4, 0.34]]),
            ],
            vec![],
        ),
        "clear" => (
            vec![
                open(&[[0.2, 0.2], [0.8, 0.8]]),
                open(&[[0.8, 0.2], [0.2, 0.8]]),
            ],
            vec![],
        ),
        "north" => (
            vec![
                open(&[[0.5, 0.92], [0.5, 0.12]]),
                open(&[[0.28, 0.36], [0.5, 0.1], [0.72, 0.36]]),
            ],
            vec![],
        ),
        "exup" => (
            vec![
                open(&[[0.5, 0.9], [0.5, 0.1]]),
                open(&[[0.3, 0.3], [0.5, 0.1], [0.7, 0.3]]),
                open(&[[0.3, 0.7], [0.5, 0.9], [0.7, 0.7]]),
            ],
            vec![],
        ),
        "exdn" => (
            vec![
                open(&[[0.5, 0.9], [0.5, 0.1]]),
                open(&[[0.3, 0.1], [0.5, 0.3], [0.7, 0.1]]),
                open(&[[0.3, 0.9], [0.5, 0.7], [0.7, 0.9]]),
            ],
            vec![],
        ),
        "selrect" => (
            vec![(
                vec![[0.12, 0.2], [0.88, 0.2], [0.88, 0.8], [0.12, 0.8]],
                true,
            )],
            vec![
                [0.12, 0.2],
                [0.88, 0.2],
                [0.88, 0.8],
                [0.12, 0.8],
                [0.5, 0.5],
            ],
        ),
        "lasso" => (
            vec![
                (
                    vec![
                        [0.2, 0.55],
                        [0.12, 0.3],
                        [0.35, 0.12],
                        [0.7, 0.15],
                        [0.9, 0.38],
                        [0.75, 0.62],
                        [0.45, 0.68],
                        [0.3, 0.6],
                    ],
                    true,
                ),
                open(&[[0.3, 0.62], [0.28, 0.82], [0.4, 0.92]]),
            ],
            vec![],
        ),
        "circle" => (vec![(circle_pts(), true)], vec![[0.5, 0.5]]),
        "selall" => (
            vec![
                (rect, true),
                open(&[[0.25, 0.3], [0.75, 0.3]]),
                open(&[[0.25, 0.5], [0.75, 0.5]]),
                open(&[[0.25, 0.7], [0.75, 0.7]]),
            ],
            vec![],
        ),
        "invert" => (
            vec![
                (rect.clone(), true),
                (
                    vec![[0.1, 0.15], [0.5, 0.15], [0.5, 0.85], [0.1, 0.85]],
                    true,
                ),
            ],
            vec![],
        ),
        "trash" => (
            vec![
                (
                    vec![[0.22, 0.28], [0.78, 0.28], [0.7, 0.9], [0.3, 0.9]],
                    true,
                ),
                open(&[[0.12, 0.28], [0.88, 0.28]]),
                open(&[[0.38, 0.28], [0.4, 0.12], [0.6, 0.12], [0.62, 0.28]]),
                open(&[[0.42, 0.42], [0.43, 0.78]]),
                open(&[[0.58, 0.42], [0.57, 0.78]]),
            ],
            vec![],
        ),
        "reclass" => (
            vec![
                open(&[[0.1, 0.3], [0.78, 0.3]]),
                open(&[[0.62, 0.12], [0.8, 0.3], [0.62, 0.48]]),
                open(&[[0.9, 0.7], [0.22, 0.7]]),
                open(&[[0.38, 0.52], [0.2, 0.7], [0.38, 0.88]]),
            ],
            vec![],
        ),
        "redo" => (
            vec![
                open(&[
                    [0.15, 0.35],
                    [0.45, 0.22],
                    [0.75, 0.4],
                    [0.8, 0.68],
                    [0.5, 0.85],
                ]),
                open(&[[0.6, 0.08], [0.45, 0.22], [0.6, 0.34]]),
            ],
            vec![],
        ),
        "save" => (
            vec![
                (
                    vec![
                        [0.12, 0.12],
                        [0.78, 0.12],
                        [0.9, 0.24],
                        [0.9, 0.9],
                        [0.12, 0.9],
                    ],
                    true,
                ),
                (
                    vec![[0.28, 0.12], [0.28, 0.38], [0.7, 0.38], [0.7, 0.12]],
                    false,
                ),
                (
                    vec![[0.25, 0.9], [0.25, 0.62], [0.75, 0.62], [0.75, 0.9]],
                    false,
                ),
            ],
            vec![],
        ),
        "crs" => (
            vec![
                (circle_pts(), true),
                open(&[[0.1, 0.5], [0.9, 0.5]]),
                open(&[[0.5, 0.1], [0.5, 0.9]]),
                open(&[[0.5, 0.1], [0.3, 0.5], [0.5, 0.9]]),
                open(&[[0.5, 0.1], [0.7, 0.5], [0.5, 0.9]]),
            ],
            vec![],
        ),
        "newlayer" => (
            vec![
                (
                    vec![[0.1, 0.25], [0.6, 0.15], [0.7, 0.55], [0.25, 0.7]],
                    true,
                ),
                open(&[[0.78, 0.55], [0.78, 0.95]]),
                open(&[[0.58, 0.75], [0.98, 0.75]]),
            ],
            vec![],
        ),
        "pencil" => (
            vec![
                (
                    vec![[0.15, 0.85], [0.2, 0.6], [0.7, 0.1], [0.9, 0.3], [0.4, 0.8]],
                    true,
                ),
                open(&[[0.6, 0.2], [0.8, 0.4]]),
            ],
            vec![],
        ),
        "table" => (
            vec![
                (
                    vec![[0.1, 0.15], [0.9, 0.15], [0.9, 0.85], [0.1, 0.85]],
                    true,
                ),
                open(&[[0.1, 0.4], [0.9, 0.4]]),
                open(&[[0.1, 0.62], [0.9, 0.62]]),
                open(&[[0.42, 0.15], [0.42, 0.85]]),
            ],
            vec![],
        ),
        "rs" => (
            vec![
                (
                    vec![[0.08, 0.15], [0.92, 0.15], [0.92, 0.85], [0.08, 0.85]],
                    true,
                ),
                open(&[
                    [0.08, 0.7],
                    [0.35, 0.4],
                    [0.55, 0.62],
                    [0.72, 0.45],
                    [0.92, 0.7],
                ]),
            ],
            vec![[0.75, 0.3]],
        ),
        "bands" => (
            vec![
                open(&[[0.1, 0.25], [0.9, 0.25]]),
                open(&[[0.1, 0.5], [0.9, 0.5]]),
                open(&[[0.1, 0.75], [0.9, 0.75]]),
            ],
            vec![[0.3, 0.25], [0.6, 0.5], [0.45, 0.75]],
        ),
        "lpoint" => (vec![], vec![[0.5, 0.5]]),
        "lline" => (
            vec![open(&[[0.1, 0.85], [0.4, 0.3], [0.65, 0.65], [0.92, 0.12]])],
            vec![],
        ),
        "lpoly" => (
            vec![(
                vec![[0.12, 0.25], [0.7, 0.1], [0.92, 0.6], [0.4, 0.9]],
                true,
            )],
            vec![],
        ),
        "lraster" => (
            vec![
                (rect.clone(), true),
                open(&[[0.1, 0.5], [0.9, 0.5]]),
                open(&[[0.5, 0.15], [0.5, 0.85]]),
            ],
            vec![],
        ),
        "vertex" => (
            vec![open(&[[0.1, 0.8], [0.4, 0.3], [0.7, 0.6], [0.92, 0.15]])],
            vec![[0.1, 0.8], [0.4, 0.3], [0.7, 0.6], [0.92, 0.15]],
        ),
        "move" => (
            vec![
                open(&[[0.5, 0.08], [0.5, 0.92]]),
                open(&[[0.08, 0.5], [0.92, 0.5]]),
                open(&[[0.4, 0.2], [0.5, 0.08], [0.6, 0.2]]),
                open(&[[0.4, 0.8], [0.5, 0.92], [0.6, 0.8]]),
                open(&[[0.2, 0.4], [0.08, 0.5], [0.2, 0.6]]),
                open(&[[0.8, 0.4], [0.92, 0.5], [0.8, 0.6]]),
            ],
            vec![],
        ),
        "open" => (
            vec![(
                vec![
                    [0.08, 0.25],
                    [0.38, 0.25],
                    [0.48, 0.38],
                    [0.92, 0.38],
                    [0.92, 0.82],
                    [0.08, 0.82],
                ],
                true,
            )],
            vec![],
        ),
        "manual" => (
            vec![
                (
                    vec![[0.15, 0.1], [0.85, 0.1], [0.85, 0.9], [0.15, 0.9]],
                    true,
                ),
                open(&[[0.3, 0.3], [0.7, 0.3]]),
                open(&[[0.3, 0.5], [0.7, 0.5]]),
                open(&[[0.3, 0.7], [0.55, 0.7]]),
            ],
            vec![],
        ),
        "dsm" => (
            vec![
                open(&[
                    [0.05, 0.85],
                    [0.2, 0.55],
                    [0.3, 0.7],
                    [0.45, 0.25],
                    [0.6, 0.6],
                    [0.72, 0.4],
                    [0.95, 0.85],
                ]),
                open(&[[0.05, 0.85], [0.95, 0.85]]),
            ],
            vec![],
        ),
        "thin" => (
            vec![
                open(&[[0.08, 0.9], [0.92, 0.9]]),
                open(&[[0.08, 0.1], [0.08, 0.9]]),
            ],
            vec![
                [0.2, 0.2],
                [0.2, 0.45],
                [0.2, 0.7],
                [0.4, 0.3],
                [0.4, 0.6],
                [0.6, 0.2],
                [0.6, 0.45],
                [0.6, 0.7],
                [0.8, 0.3],
                [0.8, 0.6],
            ],
        ),
        "tree" => (
            vec![
                open(&[[0.5, 0.95], [0.5, 0.5]]),
                (vec![[0.5, 0.08], [0.22, 0.5], [0.78, 0.5]], true),
                (vec![[0.5, 0.3], [0.15, 0.78], [0.85, 0.78]], true),
            ],
            vec![],
        ),
        "volume" => (
            vec![
                open(&[
                    [0.05, 0.85],
                    [0.25, 0.5],
                    [0.5, 0.2],
                    [0.75, 0.5],
                    [0.95, 0.85],
                ]),
                open(&[[0.05, 0.85], [0.95, 0.85]]),
                open(&[[0.3, 0.85], [0.3, 0.5]]),
                open(&[[0.5, 0.85], [0.5, 0.25]]),
                open(&[[0.7, 0.85], [0.7, 0.5]]),
            ],
            vec![],
        ),
        "hist" => (
            vec![
                open(&[[0.08, 0.9], [0.92, 0.9]]),
                open(&[[0.08, 0.1], [0.08, 0.9]]),
                open(&[[0.18, 0.9], [0.18, 0.6], [0.34, 0.6], [0.34, 0.9]]),
                open(&[[0.4, 0.9], [0.4, 0.25], [0.56, 0.25], [0.56, 0.9]]),
                open(&[[0.62, 0.9], [0.62, 0.5], [0.78, 0.5], [0.78, 0.9]]),
            ],
            vec![],
        ),
        "dups" => (
            vec![
                (
                    vec![[0.1, 0.1], [0.62, 0.1], [0.62, 0.62], [0.1, 0.62]],
                    true,
                ),
                (
                    vec![[0.38, 0.38], [0.9, 0.38], [0.9, 0.9], [0.38, 0.9]],
                    true,
                ),
            ],
            vec![],
        ),
        "merge" => (
            vec![
                (
                    vec![[0.05, 0.1], [0.4, 0.1], [0.4, 0.4], [0.05, 0.4]],
                    true,
                ),
                (
                    vec![[0.05, 0.6], [0.4, 0.6], [0.4, 0.9], [0.05, 0.9]],
                    true,
                ),
                open(&[[0.4, 0.25], [0.6, 0.25], [0.6, 0.75], [0.4, 0.75]]),
                open(&[[0.6, 0.5], [0.95, 0.5]]),
                open(&[[0.82, 0.38], [0.95, 0.5], [0.82, 0.62]]),
            ],
            vec![],
        ),
        "compare" => (
            vec![
                open(&[[0.05, 0.7], [0.3, 0.55], [0.55, 0.65], [0.95, 0.45]]),
                open(&[[0.05, 0.4], [0.3, 0.2], [0.55, 0.3], [0.95, 0.1]]),
            ],
            vec![[0.7, 0.75], [0.85, 0.85]],
        ),
        "fit" => (
            vec![
                open(&[[0.05, 0.6], [0.4, 0.4], [0.7, 0.5], [0.95, 0.3]]),
                open(&[[0.2, 0.9], [0.5, 0.65]]),
                open(&[[0.5, 0.65], [0.38, 0.68]]),
                open(&[[0.5, 0.65], [0.47, 0.78]]),
            ],
            vec![],
        ),
        "swath" => (
            vec![
                (
                    vec![[0.05, 0.2], [0.65, 0.2], [0.65, 0.6], [0.05, 0.6]],
                    true,
                ),
                (
                    vec![[0.35, 0.4], [0.95, 0.4], [0.95, 0.8], [0.35, 0.8]],
                    true,
                ),
            ],
            vec![],
        ),
        "stack" => (
            vec![
                (vec![[0.1, 0.25], [0.5, 0.1], [0.9, 0.25], [0.5, 0.4]], true),
                open(&[[0.1, 0.5], [0.5, 0.65], [0.9, 0.5]]),
                open(&[[0.1, 0.75], [0.5, 0.9], [0.9, 0.75]]),
            ],
            vec![],
        ),
        // dos hojas sueltas, a trazos: se juntan sin copiarse
        "vrt" => (
            vec![
                (vec![[0.1, 0.1], [0.55, 0.1], [0.55, 0.55], [0.1, 0.55]], true),
                (vec![[0.45, 0.45], [0.9, 0.45], [0.9, 0.9], [0.45, 0.9]], true),
            ],
            vec![[0.75, 0.2], [0.25, 0.8]],
        ),
        "mosaic" => (
            vec![
                (vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]], true),
                open(&[[0.5, 0.1], [0.5, 0.9]]),
                open(&[[0.1, 0.5], [0.9, 0.5]]),
            ],
            vec![[0.3, 0.3], [0.7, 0.7]],
        ),
        // un ojo tachado: el punto sigue ahí pero no cuenta
        "withhold" => (
            vec![
                (vec![[0.05, 0.5], [0.3, 0.25], [0.7, 0.25], [0.95, 0.5], [0.7, 0.75], [0.3, 0.75]], true),
                open(&[[0.15, 0.9], [0.85, 0.1]]),
            ],
            vec![[0.5, 0.5]],
        ),
        // una nube clara que reparte su clase a otra más densa
        "propagate" => (
            vec![
                open(&[[0.1, 0.5], [0.5, 0.5], [0.4, 0.35]]),
                open(&[[0.5, 0.5], [0.4, 0.65]]),
                open(&[[0.7, 0.2], [0.9, 0.2], [0.9, 0.8], [0.7, 0.8]]),
            ],
            vec![[0.2, 0.25], [0.2, 0.75], [0.8, 0.35], [0.8, 0.65]],
        ),
        // una línea con una banda de puntos a cada lado
        "editlines" => (
            vec![
                open(&[[0.05, 0.8], [0.4, 0.5], [0.6, 0.5], [0.95, 0.2]]),
                open(&[[0.05, 0.6], [0.4, 0.3], [0.6, 0.3], [0.95, 0.0]]),
                open(&[[0.05, 1.0], [0.4, 0.7], [0.6, 0.7], [0.95, 0.4]]),
            ],
            vec![],
        ),
        _ => (vec![], vec![]),
    }
}

/// Un icono: uno dibujado cuando `icon` empieza por `@` o, si no, un glifo.
pub fn draw_icon(p: &egui::Painter, c: Pos2, size: f32, icon: &str, color: Color32) {
    if let Some(name) = crate::icons::resolve(icon)
        && crate::icons::paint(p, c, size, name, color)
    {
        return;
    }
    let Some(name) = icon.strip_prefix('@') else {
        p.text(
            c,
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(size),
            color,
        );
        return;
    };
    let (lines, dots) = icon_shapes(name);
    if lines.is_empty() && dots.is_empty() && crate::icons::paint(p, c, size, "missing", color) {
        return;
    }
    let s = size * 0.9;
    let at = |q: &[f32; 2]| Pos2::new(c.x + (q[0] - 0.5) * s, c.y + (q[1] - 0.5) * s);
    let stroke = Stroke::new((size / 14.0).max(1.3), color);
    for (pts, closed) in lines {
        let mut v: Vec<Pos2> = pts.iter().map(&at).collect();
        if closed && let Some(f) = v.first().copied() {
            v.push(f);
        }
        p.add(egui::Shape::line(v, stroke));
    }
    for d in dots {
        p.circle_filled(at(&d), (size / 12.0).max(1.4), color);
    }
}

/// Un pequeño botón de icono cuadrado para la cabecera.
pub fn icon_button(ui: &mut Ui, t: &Tokens, icon: &str, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    draw_icon(ui.painter(), rect.center(), 15.0, icon, t.text);
    r.on_hover_text(tip)
}

/// Un botón de icono que se queda marcado mientras su herramienta está activa.
pub fn icon_button_on(ui: &mut Ui, t: &Tokens, icon: &str, tip: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, 4.0, t.selection);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    draw_icon(ui.painter(), rect.center(), 15.0, icon, if on { t.accent } else { t.text });
    r.on_hover_text(tip)
}

/// Un icono de pestaña: la abierta se marca con una línea de color bajo el botón, sin relleno.
pub fn tab_icon(ui: &mut Ui, t: &Tokens, icon: &str, tip: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    if !on && r.hovered() {
        ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 2.0)), 4.0, t.hover);
    }
    draw_icon(ui.painter(), rect.center() - Vec2::new(0.0, 1.0), 15.0, icon, if on { t.accent } else { t.text });
    if on {
        let y = rect.bottom() - 1.0;
        ui.painter().line_segment(
            [Pos2::new(rect.left() + 3.0, y), Pos2::new(rect.right() - 3.0, y)],
            Stroke::new(2.5, t.accent),
        );
    }
    r.on_hover_text(tip)
}

fn circle_pts() -> Vec<[f32; 2]> {
    (0..16)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            [0.5 + 0.4 * a.cos(), 0.5 + 0.4 * a.sin()]
        })
        .collect()
}

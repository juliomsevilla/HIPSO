//! El panel de contenido: el mapa con sus capas en orden de dibujo y las nubes de puntos, como
//! árbol al estilo de una tabla de contenido de un SIG. Cada fila tiene una flecha de despliegue,
//! una casilla de visibilidad, el símbolo de la capa y su nombre; las acciones de una fila aparecen
//! cuando el puntero está sobre ella, y una capa se puede arrastrar a otro lugar del orden de
//! dibujo.

use super::*;
use crate::layers::{GroupCmd, Item, LayerCmd};
use crate::style_copy::Values;

/// Las dos maneras de pegar una simbología: texto del menú, explicación y qué pasa con los valores.
const PASTE_STYLE: [(&str, &str, Values); 2] = [
    (
        "Pegar simbología (mismos valores)",
        "Con los mismos cortes, mínimos y máximos que la capa de origen: los colores se pueden comparar",
        Values::Same,
    ),
    (
        "Pegar simbología (rango propio)",
        "El mismo estilo, con los valores calculados sobre los datos de cada capa",
        Values::Own,
    ),
];
use crate::symbology::SymKind;
use eframe::egui::Response;

/// Lo que se dibuja en la lista de capas: una capa (con su sangría), el encabezado de un grupo
/// (su número y su capa más alta) o las nubes.
#[derive(Clone, Copy)]
enum Disp {
    Layer(usize, usize),
    Head(usize, usize),
    Clouds,
}

const ROW_H: f32 = 23.0;
const INDENT: f32 = 16.0;

/// Casilla de visibilidad de una fila: todo, parte o nada de lo que contiene.
#[derive(Clone, Copy, PartialEq)]
enum Check {
    On,
    Off,
    Mixed,
}

struct RowSpec<'a> {
    depth: usize,
    /// `Some(open)`: la fila tiene hijos y muestra una flecha.
    arrow: Option<bool>,
    check: Option<Check>,
    icon: Option<(&'a str, Color32)>,
    /// Un icono pequeño tras el nombre, con su color (el lápiz de una capa en edición).
    badge: Option<(&'a str, Color32)>,
    /// Una muestra de color en lugar de un icono (las clases de una simbología).
    swatch: Option<Color32>,
    label: String,
    bold: bool,
    selected: bool,
    dim: bool,
    /// Acciones que se muestran a la derecha mientras el puntero está en la fila: (glifo, ayuda
    /// emergente).
    actions: &'a [(&'a str, &'a str)],
}

#[derive(Default)]
struct RowOut {
    row: Option<Response>,
    arrow: bool,
    check: bool,
    action: Option<usize>,
    /// El botón «…»: un clic abre el menú de la fila, sin tener que saber del botón derecho.
    more: Option<Response>,
}

fn draw_check(p: &egui::Painter, r: Rect, c: Check, t: &Tokens) {
    let b = Rect::from_center_size(r.center(), Vec2::splat(14.0));
    p.rect_stroke(b, 3.0, Stroke::new(1.2, t.weak), egui::StrokeKind::Inside);
    match c {
        Check::On => {
            p.rect_filled(b, 3.0, t.accent);
            let (a, m, e) = (
                Pos2::new(b.left() + 3.0, b.center().y + 0.5),
                Pos2::new(b.center().x - 0.8, b.bottom() - 3.5),
                Pos2::new(b.right() - 3.0, b.top() + 3.5),
            );
            let s = Stroke::new(1.8, Color32::WHITE);
            p.line_segment([a, m], s);
            p.line_segment([m, e], s);
        }
        Check::Mixed => {
            p.rect_filled(b.shrink(4.0), 1.5, t.accent);
        }
        Check::Off => {}
    }
}

fn draw_arrow(p: &egui::Painter, r: Rect, open: bool, t: &Tokens) {
    let c = r.center();
    let pts = if open {
        vec![
            Pos2::new(c.x - 4.0, c.y - 2.0),
            Pos2::new(c.x + 4.0, c.y - 2.0),
            Pos2::new(c.x, c.y + 3.0),
        ]
    } else {
        vec![
            Pos2::new(c.x - 2.0, c.y - 4.0),
            Pos2::new(c.x - 2.0, c.y + 4.0),
            Pos2::new(c.x + 3.0, c.y),
        ]
    };
    p.add(egui::Shape::convex_polygon(pts, t.weak, Stroke::NONE));
}

fn row(ui: &mut egui::Ui, t: &Tokens, id: egui::Id, s: &RowSpec) -> RowOut {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
    let mut out = RowOut::default();
    let main = ui.interact(rect, id, Sense::click_and_drag());
    let hovered = main.hovered() || ui.rect_contains_pointer(rect);
    let p = ui.painter();
    if s.selected {
        p.rect_filled(rect, 3.0, t.selection);
    } else if hovered {
        p.rect_filled(rect, 3.0, t.hover);
    }
    let mut x = rect.left() + 2.0 + s.depth as f32 * INDENT;
    let slot = |x: f32, w: f32| Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, ROW_H));
    // la flecha mantiene su sitio aunque la fila no tenga ninguna, de modo que las casillas se
    // alinean
    let ar = slot(x, 16.0);
    if let Some(open) = s.arrow {
        draw_arrow(p, ar, open, t);
        out.arrow = ui.interact(ar, id.with("arrow"), Sense::click()).clicked();
    }
    x += 16.0;
    if let Some(c) = s.check {
        let cr = slot(x, 20.0);
        draw_check(ui.painter(), cr, c, t);
        out.check = ui.interact(cr, id.with("check"), Sense::click()).clicked();
        x += 20.0;
    }
    let ir = slot(x, 20.0);
    if let Some((icon, tint)) = s.icon {
        ribbon::draw_icon(ui.painter(), ir.center(), 15.0, icon, tint);
        x += 20.0;
    } else if let Some(c) = s.swatch {
        let sw = Rect::from_center_size(ir.center(), Vec2::splat(11.0));
        ui.painter().rect_filled(sw, 2.0, c);
        ui.painter().rect_stroke(
            sw,
            2.0,
            Stroke::new(0.8, t.border),
            egui::StrokeKind::Inside,
        );
        x += 20.0;
    }
    let mut right = rect.right() - 4.0;
    let show_actions = hovered || s.selected;
    {
        for (i, (glyph, tip)) in s.actions.iter().enumerate().rev() {
            // el «…» se ve siempre: es la forma de llegar al menú de la fila
            if !show_actions && *glyph != "…" {
                continue;
            }
            let ar =
                Rect::from_min_size(Pos2::new(right - 20.0, rect.top()), Vec2::new(20.0, ROW_H));
            let r = ui.interact(ar, id.with(("action", i)), Sense::click());
            if r.hovered() {
                ui.painter()
                    .rect_filled(ar.shrink2(Vec2::new(1.0, 2.0)), 3.0, t.border);
            }
            let ink = if r.hovered() { t.text } else { t.weak };
            if *glyph == "…" {
                let ink = if r.hovered() { t.text } else { t.text.gamma_multiply(0.7) };
                for dy in [-5.0, 0.0, 5.0] {
                    ui.painter().circle_filled(ar.center() + Vec2::new(0.0, dy), 1.7, ink);
                }
            } else if *glyph == "solo" {
                ui.painter()
                    .circle_stroke(ar.center(), 5.5, Stroke::new(1.4, ink));
                ui.painter().circle_filled(ar.center(), 2.0, ink);
            } else {
                ribbon::draw_icon(ui.painter(), ar.center(), 14.0, glyph, ink);
            }
            let r = r.on_hover_text(*tip);
            if *glyph == "…" {
                out.more = Some(r);
            } else if r.clicked() {
                out.action = Some(i);
            }
            right -= 20.0;
        }
    }
    let badge_w = if s.badge.is_some() { 20.0 } else { 0.0 };
    let width = (right - x - 4.0 - badge_w).max(20.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        s.label.clone(),
        if s.bold {
            FontId::proportional(13.0)
        } else {
            FontId::proportional(12.5)
        },
        t.text,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let color = if s.dim { t.weak } else { t.text };
    let galley = ui.painter().layout_job(job);
    let name_w = galley.size().x;
    ui.painter().galley(
        Pos2::new(x + 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if let Some((icon, tint)) = s.badge {
        let at = Pos2::new(x + 2.0 + name_w + 12.0, rect.center().y);
        ribbon::draw_icon(ui.painter(), at, 13.0, icon, tint);
    }
    out.row = Some(main);
    out
}

/// Una línea fina de encabezado para el filtro y las herramientas sobre el árbol.
/// Pliega o despliega la leyenda de cada capa de `layers` (el estado de cada una está en la
/// memoria de la ventana, con el mismo identificador que usa su fila).
pub(crate) fn set_legends(ctx: &egui::Context, layers: &[usize], open: bool) {
    ctx.data_mut(|d| {
        for k in layers {
            d.insert_temp(egui::Id::new(("contents_layer", *k)).with("open"), open);
        }
    });
}

fn memory_flag(ui: &egui::Ui, id: egui::Id, default: bool) -> bool {
    ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, default))
}

fn set_flag(ui: &egui::Ui, id: egui::Id, v: bool) {
    ui.ctx().data_mut(|d| d.insert_temp(id, v));
}

impl App {
    pub fn contents_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        let filter_id = egui::Id::new("contents_filter");
        let mut filter: String = ui
            .ctx()
            .data_mut(|d| d.get_temp::<String>(filter_id))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 136.0).max(60.0);
            ui.add(
                egui::TextEdit::singleline(&mut filter)
                    .hint_text("Buscar en el contenido")
                    .desired_width(w),
            );
            if ribbon::icon_button(ui, &t, "@add", "Abrir nubes, rásteres o capas vectoriales")
                .clicked()
            {
                self.act(ctx, Action::Open);
            }
            // un solo par de botones: con varias capas seleccionadas actúa sobre ellas; si no, sobre todas
            let several = self.sel_layers.len() > 1 && self.sel_layer.is_some_and(|k| self.sel_layers.contains(&k));
            let (target, which): (Vec<usize>, &str) = if several {
                (self.sel_layers.iter().copied().collect(), "las capas seleccionadas")
            } else {
                ((0..self.refs.len()).collect(), "todas las capas")
            };
            if ribbon::icon_button(ui, &t, "−", &format!("Plegar las leyendas de {which}")).clicked() {
                set_legends(ui.ctx(), &target, false);
            }
            if ribbon::icon_button(ui, &t, "+", &format!("Desplegar las leyendas de {which}")).clicked() {
                set_legends(ui.ctx(), &target, true);
            }
            if ribbon::icon_button(ui, &t, "@selall", "Mostrar todo").clicked() {
                self.style.files = FileSet::ALL;
                self.show_points = true;
                for r in &mut self.refs {
                    r.visible = true;
                }
            }
        });
        ui.ctx()
            .data_mut(|d| d.insert_temp(filter_id, filter.clone()));
        let needle = filter.trim().to_lowercase();
        let matches = |name: &str| needle.is_empty() || name.to_lowercase().contains(&needle);
        // el grupo solo cuenta mientras contiene la capa que está seleccionada
        if self.sel_layer.is_none_or(|k| !self.sel_layers.contains(&k)) {
            self.sel_layers.clear();
        }
        let mut group: Option<GroupCmd> = None;
        let mut cloud_group_new = false;
        let mut ungroup: Option<u32> = None;
        let mut cloud_group_zoom: Option<u32> = None;
        let mut cloud_group_close: Option<u32> = None;
        let mut cloud_group_solo: Option<u32> = None;
        let mut cloud_leave: Option<PathBuf> = None;
        let mut cloud_batch = false;
        let mut cloud_group_batch: Option<u32> = None;
        let lgroup = crate::groups::layer_groups(&self.groups, &self.refs);
        if self.sel_layers.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} capas seleccionadas", self.sel_layers.len()))
                        .size(11.5)
                        .color(t.weak),
                );
                for (icon, tip, c) in [
                    ("@stack", "Agrupar las capas seleccionadas", GroupCmd::Group),
                    ("@run", "Procesar por lotes las capas seleccionadas", GroupCmd::Batch),
                    ("@selall", "Mostrar las capas seleccionadas", GroupCmd::Show),
                    ("@deselect", "Ocultar las capas seleccionadas", GroupCmd::Hide),
                    ("@full", "Zoom a las capas seleccionadas", GroupCmd::Zoom),
                    ("@above", "Subir las capas seleccionadas en el orden de dibujo", GroupCmd::Up),
                    ("@below", "Bajar las capas seleccionadas en el orden de dibujo", GroupCmd::Down),
                    ("@close", "Quitar las capas seleccionadas", GroupCmd::Remove),
                ] {
                    if ribbon::icon_button(ui, &t, icon, tip).clicked() {
                        group = Some(c);
                    }
                }
            });
        }
        self.sel_clouds.retain(|p| self.clouds.contains(p));
        if self.sel_clouds.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} nubes seleccionadas", self.sel_clouds.len()))
                        .size(11.5)
                        .color(t.weak),
                );
                if ribbon::icon_button(ui, &t, "@stack", "Agrupar las nubes seleccionadas").clicked() {
                    cloud_group_new = true;
                }
                if ribbon::icon_button(ui, &t, "@run", "Procesar por lotes las nubes seleccionadas").clicked() {
                    cloud_batch = true;
                }
            });
        }
        ui.add_space(2.0);
        let n_clouds = self.clouds.len();
        let n_layers = self.refs.len();
        let items: Vec<Item> = self.order_items();
        let on_top_first: Vec<Item> = items.iter().rev().copied().collect();
        let drag_id = egui::Id::new("contents_drag");
        let mut rows: Vec<(Item, Rect, f32)> = Vec::new();
        let mut reorder: Option<Vec<Item>> = None;
        let mut act: Vec<(usize, LayerCmd)> = Vec::new();
        let mut cloud_solo: Option<usize> = None;
        let mut cloud_rename: Option<usize> = None;
        let mut cloud_splat: Option<usize> = None;
        let mut cloud_zoom: Option<usize> = None;
        let mut cloud_remove: Option<usize> = None;
        let mut clouds_zoom = false;
        let mut clouds_batch = false;
        let mut clouds_group_all = false;
        let mut clouds_remove_all = false;
        let mut clouds_step: Option<bool> = None;
        let stack = self.cloud_stack();
        let mut cloud_rows: Vec<(usize, Rect)> = Vec::new();
        let mut cloud_move: Option<(usize, usize)> = None;
        let sel_cloud_id = egui::Id::new("contents_sel_cloud");
        let mut sel_cloud: Option<usize> = ui.ctx().data_mut(|d| d.get_temp::<usize>(sel_cloud_id));
        // las nubes en otro sistema que la primera caerían en otro sitio
        let cloud_crs: Vec<Option<u16>> =
            self.clouds.clone().iter().map(|p| self.crs_of(p)).collect();
        let first_crs = cloud_crs.first().copied().flatten();
        let project_crs = self.project_crs();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let map_id = egui::Id::new("contents_map");
                let map_open = memory_flag(ui, map_id, true);
                let all_vis = self.show_points && self.refs.iter().all(|r| r.visible);
                let any_vis = self.show_points || self.refs.iter().any(|r| r.visible);
                let m = row(
                    ui,
                    &t,
                    map_id.with("row"),
                    &RowSpec {
                        depth: 0,
                        arrow: Some(map_open),
                        check: Some(if all_vis {
                            Check::On
                        } else if any_vis {
                            Check::Mixed
                        } else {
                            Check::Off
                        }),
                        icon: Some(("@layers", t.accent)),
                        badge: None,
                        swatch: None,
                        label: "Mapa".to_string(),
                        bold: true,
                        selected: false,
                        dim: false,
                        actions: &[],
                    },
                );
                if m.arrow || m.row.as_ref().is_some_and(|r| r.double_clicked()) {
                    set_flag(ui, map_id, !map_open);
                }
                if let Some(r) = &m.row {
                    r.context_menu(|ui| {
                        if ui.button("Cambiar el sistema de coordenadas de la vista…").clicked() {
                            self.act(ctx, Action::ViewCrs);
                            ui.close();
                        }
                    });
                }
                if m.check {
                    let on = !all_vis;
                    self.show_points = on;
                    for r in &mut self.refs {
                        r.visible = on;
                    }
                }
                if !map_open {
                    // los servicios web y el mapa base no forman parte del grupo: se quedan cuando
                    // este se pliega
                    ui.add_space(4.0);
                    self.basemap_row(ui, ctx, &t);
                    return;
                }
                if n_layers == 0 && n_clouds == 0 && !self.img_jobs.is_empty() {
                    ui.add_space(6.0);
                    for j in &self.img_jobs {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            let name = j.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                            ui.label(egui::RichText::new(format!("abriendo {name}… {:.0} s", j.started.elapsed().as_secs_f64())).color(t.weak).size(12.0));
                        });
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                } else if n_layers == 0 && n_clouds == 0 {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Nada abierto. Usa «Abrir», o arrastra archivos a la ventana.",
                        )
                        .color(t.weak)
                        .size(12.0),
                    );
                }
                let mut disp: Vec<Disp> = Vec::new();
                let mut emitted = vec![false; self.groups.len()];
                for item in &on_top_first {
                    match *item {
                        Item::Clouds => disp.push(Disp::Clouds),
                        Item::Layer(k) => match lgroup.get(k).copied().flatten() {
                            None => disp.push(Disp::Layer(k, 1)),
                            Some(g) if !emitted[g] => {
                                emitted[g] = true;
                                disp.push(Disp::Head(g, k));
                                if memory_flag(ui, egui::Id::new(("contents_group", self.groups[g].id)), true) {
                                    disp.extend(on_top_first.iter().filter_map(|i| match i {
                                        Item::Layer(j) if lgroup[*j] == Some(g) => Some(Disp::Layer(*j, 2)),
                                        _ => None,
                                    }));
                                }
                            }
                            Some(_) => {}
                        },
                    }
                }
                for d in &disp {
                    match *d {
                        Disp::Head(g, lead) => {
                            let gid = self.groups[g].id;
                            let gname = self.groups[g].name.clone();
                            let members = self.group_layers(gid);
                            if !needle.is_empty()
                                && !matches(&gname)
                                && !members.iter().any(|j| matches(&self.refs[*j].name))
                            {
                                continue;
                            }
                            let hid = egui::Id::new(("contents_group", gid));
                            let open = memory_flag(ui, hid, true);
                            let shown = members.iter().filter(|j| self.refs[**j].visible).count();
                            let state = if shown == 0 {
                                Check::Off
                            } else if shown == members.len() {
                                Check::On
                            } else {
                                Check::Mixed
                            };
                            let o = row(
                                ui,
                                &t,
                                hid.with("row"),
                                &RowSpec {
                                    depth: 1,
                                    arrow: Some(open),
                                    check: Some(state),
                                    icon: Some(("@stack", t.accent)),
                                    badge: None,
                                    swatch: None,
                                    label: format!("{gname} ({})", members.len()),
                                    bold: true,
                                    selected: !members.is_empty()
                                        && members.iter().all(|j| self.sel_layers.contains(j)),
                                    dim: false,
                                    actions: &[
                                        ("@pencil", "Cambiar el nombre del grupo"),
                                        ("@full", "Zoom al grupo"),
                                        ("@close", "Quitar las capas del grupo"),
                                        ("…", "Más acciones"),
                                    ],
                                },
                            );
                            if o.arrow {
                                set_flag(ui, hid, !open);
                            }
                            if o.check {
                                let on = state != Check::On;
                                for j in &members {
                                    self.refs[*j].visible = on;
                                }
                            }
                            match o.action {
                                Some(0) => self.group_rename = Some((gid, gname.clone())),
                                Some(1) => {
                                    self.select_group(gid);
                                    group = Some(GroupCmd::Zoom);
                                }
                                Some(_) => {
                                    self.select_group(gid);
                                    group = Some(GroupCmd::Remove);
                                }
                                None => {}
                            }
                            let header = o.row.as_ref().map(|r| r.rect);
                            if let Some(rr) = o.row {
                                if rr.clicked() {
                                    sel_cloud = None;
                                    self.sel_clouds.clear();
                                    self.select_group(gid);
                                }
                                if rr.double_clicked() {
                                    self.group_rename = Some((gid, gname.clone()));
                                }
                                if rr.drag_started() && needle.is_empty() {
                                    ui.ctx().data_mut(|d| d.insert_temp(drag_id, (3u8, lead)));
                                }
                                let mut menu = |ui: &mut egui::Ui| {
                                    if ui.button("Cambiar el nombre…").clicked() {
                                        self.group_rename = Some((gid, gname.clone()));
                                        ui.close();
                                    }
                                    if ui.button("Procesar por lotes…").on_hover_text("Aplica una herramienta, con las mismas opciones, a cada capa del grupo").clicked() {
                                        self.select_group(gid);
                                        group = Some(GroupCmd::Batch);
                                        ui.close();
                                    }
                                    ui.separator();
                                    for (text, c) in [
                                        ("Mostrar el grupo", GroupCmd::Show),
                                        ("Ocultar el grupo", GroupCmd::Hide),
                                        ("Zoom al grupo", GroupCmd::Zoom),
                                        ("Subir en el orden de dibujo", GroupCmd::Up),
                                        ("Bajar en el orden de dibujo", GroupCmd::Down),
                                    ] {
                                        if ui.button(text).clicked() {
                                            self.select_group(gid);
                                            group = Some(c);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("Deshacer el grupo").on_hover_text("Las capas se quedan abiertas, sin agrupar").clicked() {
                                        ungroup = Some(gid);
                                        ui.close();
                                    }
                                    if ui.button("Quitar las capas del grupo").clicked() {
                                        self.select_group(gid);
                                        group = Some(GroupCmd::Remove);
                                        ui.close();
                                    }
                                };
                                rr.context_menu(&mut menu);
                                if let Some(m) = &o.more {
                                    egui::Popup::menu(m).show(&mut menu);
                                }
                                if let Some(h) = header {
                                    rows.push((Item::Layer(lead), h, h.bottom()));
                                }
                            }
                        }
                        Disp::Layer(k, depth) => {
                            let (name, icon, tint, legend, visible, is_vec) = {
                                let r = &self.refs[k];
                                let (icon, tint, legend) = match &r.kind {
                                    RefKind::Vector(v) => (
                                        match v.kind {
                                            view::GeomKind::Point => "@lpoint",
                                            view::GeomKind::Line => "@lline",
                                            view::GeomKind::Polygon => "@lpoly",
                                        },
                                        color32(if v.kind == view::GeomKind::Polygon {
                                            v.fill
                                        } else {
                                            v.color
                                        }),
                                        if v.sym.kind == SymKind::Single {
                                            Vec::new()
                                        } else {
                                            v.sym.legend(v.color)
                                        },
                                    ),
                                    RefKind::Splat(_) => ("@lsplat", t.text, Vec::new()),
                                    RefKind::Image(il) => ("@lraster", t.text, il.legend()),
                                    RefKind::Raster { style, .. } => ("@lraster", t.text, style.legend()),
                                };
                                (
                                    r.name.clone(),
                                    icon,
                                    tint,
                                    legend,
                                    r.visible,
                                    matches!(r.kind, RefKind::Vector(_)),
                                )
                            };
                            if !matches(&name) {
                                continue;
                            }
                            let own_path = self.refs[k].path.clone();
                            let layer_crs = self.crs_of(&own_path);
                            let mismatch = match (layer_crs, project_crs) {
                                (Some(a), Some(b)) => {
                                    hipso_core::crs::relation(a, b)
                                        == hipso_core::crs::Relation::Different
                                }
                                _ => false,
                            };
                            let tip = format!(
                                "{}{}",
                                if own_path.as_os_str().is_empty() {
                                    name.clone()
                                } else {
                                    own_path.display().to_string()
                                },
                                match (layer_crs, project_crs) {
                                    (Some(a), Some(b)) if mismatch => format!(
                                        "\n⚠ Está en {}, y la nube en {}: no coinciden en el mapa. Las herramientas la pasarán al sistema de la nube al combinarlas (solo X e Y).",
                                        hipso_core::crs::name(a),
                                        hipso_core::crs::name(b)
                                    ),
                                    (Some(a), _) => format!("\n{}", hipso_core::crs::name(a)),
                                    _ => String::new(),
                                }
                            );
                            let lid = egui::Id::new(("contents_layer", k));
                            let open = memory_flag(ui, lid.with("open"), true);
                            let (editing, dirty) = match &self.refs[k].kind {
                                RefKind::Vector(v) => (v.editing, v.dirty),
                                _ => (false, false),
                            };
                            let is_splat = matches!(self.refs[k].kind, RefKind::Splat(_));
                            let actions: &[(&str, &str)] = if is_vec {
                                &[
                                    ("@table", "Tabla de atributos"),
                                    ("@full", "Zoom a la capa"),
                                    ("@close", "Quitar la capa"),
                                    ("…", "Más acciones"),
                                ]
                            } else if is_splat {
                                &[("@full", "Abrir el visor"), ("@close", "Quitar la capa"), ("…", "Más acciones")]
                            } else {
                                &[("@full", "Zoom a la capa"), ("@close", "Quitar la capa"), ("…", "Más acciones")]
                            };
                            let o = row(
                                ui,
                                &t,
                                lid,
                                &RowSpec {
                                    depth,
                                    arrow: (!legend.is_empty()).then_some(open),
                                    check: Some(if visible { Check::On } else { Check::Off }),
                                    icon: Some((icon, tint)),
                                    badge: (editing || dirty).then_some((
                                        "@pencil",
                                        if dirty { Color32::from_rgb(230, 80, 40) } else { t.weak },
                                    )),
                                    swatch: None,
                                    label: format!("{}{}", if mismatch { "⚠ " } else { "" }, name),
                                    bold: false,
                                    selected: self.sel_layer == Some(k) || self.sel_layers.contains(&k),
                                    dim: !visible,
                                    actions,
                                },
                            );
                            let mut bottom = o.row.as_ref().map_or(0.0, |r| r.rect.bottom());
                            if o.arrow {
                                set_flag(ui, lid.with("open"), !open);
                            }
                            if o.check {
                                if self.sel_layers.len() > 1 && self.sel_layers.contains(&k) {
                                    for j in self.sel_layers.clone() {
                                        if let Some(r) = self.refs.get_mut(j) {
                                            r.visible = !visible;
                                        }
                                    }
                                } else {
                                    self.refs[k].visible = !visible;
                                }
                            }
                            if let Some(i) = o.action {
                                let cmd = match (is_vec, i) {
                                    (true, 0) => LayerCmd::Table,
                                    (true, 1) | (false, 0) => LayerCmd::Zoom,
                                    _ => LayerCmd::Remove,
                                };
                                act.push((k, cmd));
                            }
                            if let Some(rr) = o.row {
                                if depth == 1 {
                                    rows.push((Item::Layer(k), rr.rect, 0.0));
                                }
                                let rr = rr.on_hover_text(tip);
                                if rr.clicked() {
                                    sel_cloud = None;
                                    self.sel_clouds.clear();
                                    let m = ui.input(|i| i.modifiers);
                                    if m.command {
                                        if let Some(p) = self.sel_layer
                                            && self.sel_layers.is_empty()
                                        {
                                            self.sel_layers.insert(p);
                                        }
                                        if !self.sel_layers.remove(&k) {
                                            self.sel_layers.insert(k);
                                            self.sel_layer = Some(k);
                                        } else if self.sel_layer == Some(k) {
                                            self.sel_layer = self.sel_layers.iter().next_back().copied();
                                        }
                                    } else if m.shift && self.sel_layer.is_some() {
                                        let shown: Vec<usize> = on_top_first
                                            .iter()
                                            .filter_map(|i| match i {
                                                Item::Layer(j) => Some(*j),
                                                Item::Clouds => None,
                                            })
                                            .collect();
                                        let a = shown.iter().position(|j| Some(*j) == self.sel_layer);
                                        let b = shown.iter().position(|j| *j == k);
                                        if let (Some(a), Some(b)) = (a, b) {
                                            self.sel_layers.extend(shown[a.min(b)..=a.max(b)].iter().copied());
                                        }
                                        self.sel_layer = Some(k);
                                    } else {
                                        self.sel_layers.clear();
                                        self.sel_layers.insert(k);
                                        act.push((k, LayerCmd::Select));
                                    }
                                }
                                if rr.double_clicked() {
                                    act.push((k, LayerCmd::Zoom));
                                }
                                if rr.drag_started() && needle.is_empty() && depth == 1 {
                                    ui.ctx().data_mut(|d| d.insert_temp(drag_id, (0u8, k)));
                                }
                                let is_img = matches!(self.refs[k].kind, RefKind::Image(_));
                                let can_paste = self.style_clip.is_some();
                                let n = self.sel_layers.len();
                                let multi = n > 1 && self.sel_layers.contains(&k);
                                let mut pasted = None;
                                let more_resp = o.more.clone();
                                let mut menu = |ui: &mut egui::Ui| {
                                    if multi {
                                        for (text, c) in [
                                            (format!("Agrupar las {n} capas"), GroupCmd::Group),
                                            (format!("Procesar por lotes las {n} capas…"), GroupCmd::Batch),
                                            (format!("Sacar las {n} capas de su grupo"), GroupCmd::Leave),
                                            (format!("Mostrar las {n} capas"), GroupCmd::Show),
                                            (format!("Ocultar las {n} capas"), GroupCmd::Hide),
                                            ("Zoom a las capas".to_string(), GroupCmd::Zoom),
                                            ("Subir en el orden de dibujo".to_string(), GroupCmd::Up),
                                            ("Bajar en el orden de dibujo".to_string(), GroupCmd::Down),
                                            (format!("Quitar las {n} capas"), GroupCmd::Remove),
                                        ] {
                                            if ui.button(text).clicked() {
                                                group = Some(c);
                                                ui.close();
                                            }
                                        }
                                        ui.separator();
                                        for (text, tip, values) in PASTE_STYLE {
                                            if ui.add_enabled(can_paste, egui::Button::new(format!("{text} en las {n}")))
                                                .on_hover_text(tip)
                                                .on_disabled_hover_text("Copia antes la simbología de una capa")
                                                .clicked()
                                            {
                                                group = Some(GroupCmd::PasteStyle(values));
                                                ui.close();
                                            }
                                        }
                                    } else {
                                    let mut item = |ui: &mut egui::Ui, text: &str, c: LayerCmd| {
                                        if ui.button(text).clicked() {
                                            act.push((k, c));
                                            ui.close();
                                        }
                                    };
                                    if is_splat {
                                        item(ui, "Abrir el visor", LayerCmd::Zoom);
                                    } else {
                                        item(ui, "Zoom a la capa", LayerCmd::Zoom);
                                    }
                                    if is_vec {
                                        item(ui, "Tabla de atributos", LayerCmd::Table);
                                        if own_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg")) && own_path.is_file() {
                                            item(ui, "Tablas del GeoPackage…", LayerCmd::GpkgTables);
                                        }
                                        item(ui, if editing { "Parar edición" } else { "Editar" }, LayerCmd::Edit);
                                        item(ui, "Guardar cambios", LayerCmd::Save);
                                        item(ui, "Guardar como…", LayerCmd::SaveAs);
                                    }
                                    if is_img {
                                        item(ui, "Bandas e índices…", LayerCmd::Bands);
                                    }
                                    if !is_splat {
                                        ui.separator();
                                        item(ui, "Copiar simbología", LayerCmd::CopyStyle);
                                        for (text, tip, values) in PASTE_STYLE {
                                            if ui.add_enabled(can_paste, egui::Button::new(text))
                                                .on_hover_text(tip)
                                                .on_disabled_hover_text("Copia antes la simbología de una capa")
                                                .clicked()
                                            {
                                                pasted = Some(values);
                                                ui.close();
                                            }
                                        }
                                    }
                                    item(ui, "Cambiar el nombre…", LayerCmd::Rename);
                                    if depth == 2 {
                                        item(ui, "Sacar del grupo", LayerCmd::LeaveGroup);
                                    }
                                    ui.separator();
                                    item(ui, "Subir en el orden de dibujo", LayerCmd::Up);
                                    item(ui, "Bajar en el orden de dibujo", LayerCmd::Down);
                                    item(ui, "Quitar", LayerCmd::Remove);
                                }
                                };
                                rr.context_menu(&mut menu);
                                if let Some(m) = &more_resp {
                                    egui::Popup::menu(m).show(&mut menu);
                                }
                                if let Some(values) = pasted {
                                    act.push((k, LayerCmd::PasteStyle(values)));
                                }
                            }
                            if open {
                                for (n, (text, c)) in legend.iter().take(14).enumerate() {
                                    let r = row(
                                        ui,
                                        &t,
                                        lid.with(("class", n)),
                                        &RowSpec {
                                            depth: depth + 1,
                                            arrow: None,
                                            check: None,
                                            icon: None,
                                            badge: None,
                                            swatch: Some(color32(*c)),
                                            label: text.clone(),
                                            bold: false,
                                            selected: false,
                                            dim: !visible,
                                            actions: &[],
                                        },
                                    );
                                    bottom = r.row.map_or(bottom, |r| r.rect.bottom());
                                }
                                if legend.len() > 14 {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "        … {} más",
                                            legend.len() - 14
                                        ))
                                        .size(11.0)
                                        .color(t.weak),
                                    );
                                    bottom = ui.min_rect().bottom();
                                }
                            }
                            if let Some(last) = rows.last_mut() {
                                last.2 = bottom;
                            }
                        }
                        Disp::Clouds => {
                            if n_clouds == 0 {
                                continue;
                            }
                            let cid = egui::Id::new("contents_clouds");
                            let open = memory_flag(ui, cid, true);
                            let bits = self.style.files;
                            let files_on = move |k: usize| bits.contains(k);
                            let on_count = (0..n_clouds).filter(|k| files_on(*k)).count();
                            let state = if !self.show_points || on_count == 0 {
                                Check::Off
                            } else if on_count == n_clouds {
                                Check::On
                            } else {
                                Check::Mixed
                            };
                            let g = row(
                                ui,
                                &t,
                                cid.with("row"),
                                &RowSpec {
                                    depth: 1,
                                    arrow: Some(open),
                                    check: Some(state),
                                    icon: Some(("@lcloud", t.accent)),
                                    badge: None,
                                    swatch: None,
                                    label: format!("Nubes de puntos ({n_clouds})"),
                                    bold: true,
                                    selected: false,
                                    dim: false,
                                    actions: &[
                                        ("@full", "Zoom a todas las nubes"),
                                        ("@close", "Cerrar todas las nubes"),
                                        ("…", "Más acciones"),
                                    ],
                                },
                            );
                            if g.arrow || g.row.as_ref().is_some_and(|r| r.double_clicked()) {
                                set_flag(ui, cid, !open);
                            }
                            if g.check {
                                let on = state != Check::On;
                                self.style.files = if on { FileSet::ALL } else { FileSet::NONE };
                                self.show_points = on;
                            }
                            match g.action {
                                Some(0) => clouds_zoom = true,
                                Some(_) => clouds_remove_all = true,
                                None => {}
                            }
                            let header = g.row.as_ref().map(|r| r.rect);
                            if let Some(rr) = g.row {
                                if rr.drag_started() && needle.is_empty() {
                                    ui.ctx().data_mut(|d| d.insert_temp(drag_id, (1u8, 0usize)));
                                }
                                let mut menu = |ui: &mut egui::Ui| {
                                    if ui.button("Subir en el orden de dibujo").clicked() {
                                        clouds_step = Some(true);
                                        ui.close();
                                    }
                                    if ui.button("Bajar en el orden de dibujo").clicked() {
                                        clouds_step = Some(false);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Ver todas").clicked() {
                                        self.style.files = FileSet::ALL;
                                        self.show_points = true;
                                        ui.close();
                                    }
                                    if ui.button("Zoom a todas las nubes").clicked() {
                                        clouds_zoom = true;
                                        ui.close();
                                    }
                                    ui.separator();
                                    if n_clouds > 1 && ui.button("Procesar por lotes todas las nubes…").clicked() {
                                        clouds_batch = true;
                                        ui.close();
                                    }
                                    if n_clouds > 1 && ui.button("Agrupar todas las nubes").clicked() {
                                        clouds_group_all = true;
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Cerrar todas las nubes").clicked() {
                                        clouds_remove_all = true;
                                        ui.close();
                                    }
                                };
                                rr.context_menu(&mut menu);
                                if let Some(m) = &g.more {
                                    egui::Popup::menu(m).show(&mut menu);
                                }
                            }
                            let mut bottom = header.map_or(0.0, |r| r.bottom());
                            // la leyenda es de todas las nubes: va encima de la pila y se pliega
                            // aparte, de modo que cientos de teselas plegadas no la esconden
                            let legend = if self.show_points { self.cloud_legend() } else { Vec::new() };
                            if !legend.is_empty() {
                                let lid = egui::Id::new("contents_cloud_legend");
                                let legend_open = memory_flag(ui, lid, true);
                                let l = row(
                                    ui,
                                    &t,
                                    lid.with("row"),
                                    &RowSpec {
                                        depth: 2,
                                        arrow: Some(legend_open),
                                        check: None,
                                        icon: None,
                                        badge: None,
                                        swatch: None,
                                        label: format!("Leyenda · {}", colormodes::title(self.style.color_by)),
                                        bold: false,
                                        selected: false,
                                        dim: false,
                                        actions: &[],
                                    },
                                );
                                bottom = l.row.as_ref().map_or(bottom, |r| r.rect.bottom());
                                if l.arrow || l.row.as_ref().is_some_and(|r| r.clicked()) {
                                    set_flag(ui, lid, !legend_open);
                                }
                                if legend_open {
                                    for (n, (text, c)) in legend.into_iter().enumerate() {
                                        let r = row(
                                            ui,
                                            &t,
                                            lid.with(n),
                                            &RowSpec {
                                                depth: 3,
                                                arrow: None,
                                                check: None,
                                                icon: None,
                                                badge: None,
                                                swatch: Some(color32(c)),
                                                label: text,
                                                bold: false,
                                                selected: false,
                                                dim: false,
                                                actions: &[],
                                            },
                                        );
                                        bottom = r.row.map_or(bottom, |r| r.rect.bottom());
                                    }
                                }
                            }
                            if open {
                                let mut cur_group: Option<usize> = None;
                                for (place, &k) in stack.iter().enumerate() {
                                    let p = self.clouds[k].clone();
                                    let name = p
                                        .file_name()
                                        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                                    let group_here = self.group_of_cloud(&p);
                                    if group_here != cur_group {
                                        cur_group = group_here;
                                        if let Some(g) = group_here {
                                            let gid = self.groups[g].id;
                                            let gname = self.groups[g].name.clone();
                                            let members = self.group_clouds(gid);
                                            let hid = egui::Id::new(("contents_cloud_group", gid));
                                            let gopen = memory_flag(ui, hid, true);
                                            let on_n = members.iter().filter(|j| files_on(**j)).count();
                                            let state = if !self.show_points || on_n == 0 {
                                                Check::Off
                                            } else if on_n == members.len() {
                                                Check::On
                                            } else {
                                                Check::Mixed
                                            };
                                            let h = row(
                                                ui,
                                                &t,
                                                hid.with("row"),
                                                &RowSpec {
                                                    depth: 2,
                                                    arrow: Some(gopen),
                                                    check: Some(state),
                                                    icon: Some(("@stack", t.accent)),
                                                    badge: None,
                                                    swatch: None,
                                                    label: format!("{gname} ({})", members.len()),
                                                    bold: true,
                                                    selected: !members.is_empty()
                                                        && members.iter().all(|j| self.sel_clouds.contains(&self.clouds[*j])),
                                                    dim: false,
                                                    actions: &[
                                                        ("@pencil", "Cambiar el nombre del grupo"),
                                                        ("@full", "Zoom al grupo"),
                                                        ("@close", "Cerrar las nubes del grupo"),
                                                        ("…", "Más acciones"),
                                                    ],
                                                },
                                            );
                                            if h.arrow {
                                                set_flag(ui, hid, !gopen);
                                            }
                                            if h.check {
                                                let on = state != Check::On;
                                                for j in &members {
                                                    self.style.files.set(*j, on);
                                                }
                                                if on {
                                                    self.show_points = true;
                                                }
                                            }
                                            match h.action {
                                                Some(0) => self.group_rename = Some((gid, gname.clone())),
                                                Some(1) => cloud_group_zoom = Some(gid),
                                                Some(_) => cloud_group_close = Some(gid),
                                                None => {}
                                            }
                                            if let Some(rr) = h.row {
                                                bottom = rr.rect.bottom();
                                                if rr.clicked() {
                                                    self.sel_layer = None;
                                                    self.sel_clouds = members.iter().map(|j| self.clouds[*j].clone()).collect();
                                                    sel_cloud = members.first().copied();
                                                }
                                                if rr.double_clicked() {
                                                    self.group_rename = Some((gid, gname.clone()));
                                                }
                                                let mut menu = |ui: &mut egui::Ui| {
                                                    if ui.button("Cambiar el nombre…").clicked() {
                                                        self.group_rename = Some((gid, gname.clone()));
                                                        ui.close();
                                                    }
                                                    if ui.button("Procesar por lotes…").on_hover_text("Aplica una herramienta, con las mismas opciones, a cada nube del grupo").clicked() {
                                                        cloud_group_batch = Some(gid);
                                                        ui.close();
                                                    }
                                                    ui.separator();
                                                    if ui.button("Ver solo este grupo").clicked() {
                                                        cloud_group_solo = Some(gid);
                                                        ui.close();
                                                    }
                                                    if ui.button("Zoom al grupo").clicked() {
                                                        cloud_group_zoom = Some(gid);
                                                        ui.close();
                                                    }
                                                    ui.separator();
                                                    if ui.button("Deshacer el grupo").on_hover_text("Las nubes se quedan abiertas, sin agrupar").clicked() {
                                                        ungroup = Some(gid);
                                                        ui.close();
                                                    }
                                                    if ui.button("Cerrar las nubes del grupo").clicked() {
                                                        cloud_group_close = Some(gid);
                                                        ui.close();
                                                    }
                                                };
                                                rr.context_menu(&mut menu);
                                                if let Some(m) = &h.more {
                                                    egui::Popup::menu(m).show(&mut menu);
                                                }
                                            }
                                        }
                                    }
                                    if let Some(g) = group_here
                                        && !memory_flag(ui, egui::Id::new(("contents_cloud_group", self.groups[g].id)), true)
                                    {
                                        continue;
                                    }
                                    if !matches(&name) {
                                        continue;
                                    }
                                    let row_depth = if group_here.is_some() { 3 } else { 2 };
                                    let warn = (|| {
                                        let (a, b) =
                                            (cloud_crs.get(k).copied().flatten()?, first_crs?);
                                        (hipso_core::crs::relation(a, b)
                                            == hipso_core::crs::Relation::Different)
                                            .then(|| {
                                                format!(
                                                    "⚠ Está en {}, y la primera nube en {}: al mezclarlas los puntos quedarían en coordenadas incompatibles.",
                                                    hipso_core::crs::name(a),
                                                    hipso_core::crs::name(b)
                                                )
                                            })
                                    })();
                                    let on = files_on(k);
                                    let o = row(
                                        ui,
                                        &t,
                                        egui::Id::new(("contents_cloud", k)),
                                        &RowSpec {
                                            depth: row_depth,
                                            arrow: None,
                                            check: Some(if on { Check::On } else { Check::Off }),
                                            icon: Some(("@lcloud", t.accent)),
                                            badge: None,
                                            swatch: None,
                                            label: format!(
                                                "{}{}",
                                                if warn.is_some() { "⚠ " } else { "" },
                                                name
                                            ),
                                            bold: false,
                                            selected: sel_cloud == Some(k) || self.sel_clouds.contains(&p),
                                            dim: !on || !self.show_points,
                                            actions: &[
                                                ("@full", "Zoom a esta tesela"),
                                                ("@close", "Cerrar esta nube"),
                                                ("…", "Más acciones"),
                                            ],
                                        },
                                    );
                                    if o.check {
                                        self.style.files.toggle(k);
                                    }
                                    match o.action {
                                        Some(0) => cloud_zoom = Some(k),
                                        Some(_) => cloud_remove = Some(k),
                                        None => {}
                                    }
                                    if let Some(rr) = o.row {
                                        bottom = rr.rect.bottom();
                                        cloud_rows.push((k, rr.rect));
                                        if rr.drag_started() && needle.is_empty() {
                                            ui.ctx().data_mut(|d| d.insert_temp(drag_id, (2u8, k)));
                                        }
                                        let rr = rr.on_hover_text(match &warn {
                                            Some(w) => format!("{}\n{w}", p.display()),
                                            None => p.display().to_string(),
                                        });
                                        if rr.clicked() {
                                            self.sel_layer = None;
                                            let m = ui.input(|i| i.modifiers);
                                            if m.command {
                                                if self.sel_clouds.is_empty()
                                                    && let Some(prev) = sel_cloud.and_then(|j| self.clouds.get(j))
                                                {
                                                    self.sel_clouds.insert(prev.clone());
                                                }
                                                if !self.sel_clouds.remove(&p) {
                                                    self.sel_clouds.insert(p.clone());
                                                }
                                            } else if m.shift && sel_cloud.is_some() {
                                                let a = stack.iter().position(|j| Some(*j) == sel_cloud);
                                                if let Some(a) = a {
                                                    for j in &stack[a.min(place)..=a.max(place)] {
                                                        self.sel_clouds.insert(self.clouds[*j].clone());
                                                    }
                                                }
                                            } else {
                                                self.sel_clouds.clear();
                                                self.sel_clouds.insert(p.clone());
                                            }
                                            sel_cloud = Some(k);
                                        }
                                        if rr.double_clicked() {
                                            cloud_zoom = Some(k);
                                        }
                                        let mut menu = |ui: &mut egui::Ui| {
                                            if self.sel_clouds.len() > 1 && self.sel_clouds.contains(&p) {
                                                if ui.button(format!("Agrupar las {} nubes", self.sel_clouds.len())).clicked() {
                                                    cloud_group_new = true;
                                                    ui.close();
                                                }
                                                if ui.button(format!("Procesar por lotes las {} nubes…", self.sel_clouds.len())).clicked() {
                                                    cloud_batch = true;
                                                    ui.close();
                                                }
                                                ui.separator();
                                            }
                                            if group_here.is_some() && ui.button("Sacar del grupo").clicked() {
                                                cloud_leave = Some(p.clone());
                                                ui.close();
                                            }
                                            if ui.button("Zoom a esta tesela").clicked() {
                                                cloud_zoom = Some(k);
                                                ui.close();
                                            }
                                            if ui.button("Ver solo esta nube").clicked() {
                                                cloud_solo = Some(k);
                                                ui.close();
                                            }
                                            let las = p.extension().is_some_and(|e| {
                                                e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz")
                                            });
                                            if ui
                                                .add_enabled(las, egui::Button::new("Ver en el visor de splats"))
                                                .on_disabled_hover_text("Solo se convierten las nubes LAS y LAZ.")
                                                .on_hover_text("Convierte la nube en una escena de Gaussian Splatting (una gaussiana por punto, con uno de cada tantos si pasa de 6 millones) y la abre en la ventana del visor.")
                                                .clicked()
                                            {
                                                cloud_splat = Some(k);
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.add_enabled(place > 0, egui::Button::new("Subir en el orden de dibujo")).clicked() {
                                                cloud_move = Some((k, place - 1));
                                                ui.close();
                                            }
                                            if ui.add_enabled(place + 1 < n_clouds, egui::Button::new("Bajar en el orden de dibujo")).clicked() {
                                                cloud_move = Some((k, place + 1));
                                                ui.close();
                                            }
                                            if ui.button("Cambiar el nombre…").clicked() {
                                                cloud_rename = Some(k);
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Cerrar esta nube").clicked() {
                                                cloud_remove = Some(k);
                                                ui.close();
                                            }
                                        };
                                        rr.context_menu(&mut menu);
                                        if let Some(m) = &o.more {
                                            egui::Popup::menu(m).show(&mut menu);
                                        }
                                    }
                                }
                                if let Some((_, st)) = &self.loading {
                                    ui.horizontal(|ui| {
                                        ui.add_space(46.0);
                                        ui.spinner();
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "cargando… {:.0} s{}",
                                                st.elapsed().as_secs_f64(),
                                                progress_text(*st)
                                                    .map_or(String::new(), |p| format!(" · {p}"))
                                            ))
                                            .size(11.5)
                                            .color(t.weak),
                                        );
                                    });
                                    bottom = ui.min_rect().bottom();
                                }
                            }
                            if let Some(h) = header {
                                rows.push((Item::Clouds, h, bottom));
                            }
                        }
                    }
                }
                let dragging: Option<(u8, usize)> =
                    ui.ctx().data_mut(|d| d.get_temp::<(u8, usize)>(drag_id));
                if let Some((2, k)) = dragging {
                    let ptr = ui.input(|i| i.pointer.interact_pos());
                    if let (Some(p), Some(first), Some(last)) = (ptr, cloud_rows.first(), cloud_rows.last()) {
                        let slot = cloud_rows.iter().filter(|(_, r)| r.center().y < p.y).count();
                        let y = cloud_rows.get(slot).map_or(last.1.bottom(), |(_, r)| r.top());
                        ui.painter().line_segment(
                            [Pos2::new(first.1.left(), y), Pos2::new(first.1.right(), y)],
                            Stroke::new(2.0, t.accent),
                        );
                        if ui.input(|i| i.pointer.any_released())
                            && let Some(from) = cloud_rows.iter().position(|(j, _)| *j == k)
                        {
                            let to = if slot > from { slot - 1 } else { slot };
                            if to != from {
                                cloud_move = Some((k, to));
                            }
                        }
                    }
                    if ui.input(|i| i.pointer.any_released()) {
                        ui.ctx().data_mut(|d| d.remove::<(u8, usize)>(drag_id));
                    } else {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                } else if let Some((kind, k)) = dragging {
                    let from = if kind == 1 { Item::Clouds } else { Item::Layer(k) };
                    let ptr = ui.input(|i| i.pointer.interact_pos());
                    if let (Some(p), false) = (ptr, rows.is_empty()) {
                        let slot = rows.iter().filter(|(_, r, _)| r.center().y < p.y).count();
                        let y = if slot < rows.len() {
                            rows[slot].1.top()
                        } else {
                            rows[rows.len() - 1].2.max(rows[rows.len() - 1].1.bottom())
                        };
                        let (x0, x1) = (rows[0].1.left(), rows[0].1.right());
                        ui.painter().line_segment(
                            [Pos2::new(x0, y), Pos2::new(x1, y)],
                            Stroke::new(2.0, t.accent),
                        );
                        if ui.input(|i| i.pointer.any_released()) {
                            // se mueve sobre la lista completa, con los grupos como bloque: la
                            // fila de destino es la de arriba de todo el grupo
                            let mut full = on_top_first.clone();
                            let moving: Vec<Item> = if kind == 3 {
                                let g = lgroup.get(k).copied().flatten();
                                full.iter()
                                    .copied()
                                    .filter(|i| matches!(i, Item::Layer(j) if lgroup[*j] == g))
                                    .collect()
                            } else if kind == 0 && self.sel_layers.len() > 1 && self.sel_layers.contains(&k) {
                                full.iter()
                                    .copied()
                                    .filter(|i| matches!(i, Item::Layer(j) if self.sel_layers.contains(j)))
                                    .collect()
                            } else {
                                vec![from]
                            };
                            if full.contains(&from) {
                                let before = rows
                                    .get(slot)
                                    .and_then(|r| full.iter().position(|i| *i == r.0))
                                    .unwrap_or(full.len());
                                let above = full.iter().take(before).filter(|i| moving.contains(i)).count();
                                full.retain(|i| !moving.contains(i));
                                let dest = before - above;
                                for (n, item) in moving.into_iter().enumerate() {
                                    full.insert((dest + n).min(full.len()), item);
                                }
                                let bottom_up: Vec<Item> = full.into_iter().rev().collect();
                                if bottom_up != items {
                                    reorder = Some(bottom_up);
                                }
                            }
                        }
                    }
                    if ui.input(|i| i.pointer.any_released()) {
                        ui.ctx().data_mut(|d| d.remove::<(u8, usize)>(drag_id));
                    } else {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                }
                ui.add_space(4.0);
                self.basemap_row(ui, ctx, &t);
            });
        ui.ctx().data_mut(|d| {
            match sel_cloud {
                Some(k) => {
                    d.insert_temp(sel_cloud_id, k);
                }
                None => {
                    d.remove::<usize>(sel_cloud_id);
                }
            };
        });
        for (k, c) in act {
            self.layer_command(ctx, k, c);
        }
        if let Some(c) = group {
            self.group_command(ctx, c);
        }
        if let Some(order) = reorder {
            self.apply_order(&order);
        }
        if cloud_group_new {
            self.group_selected_clouds();
        }
        if cloud_batch {
            let files: Vec<PathBuf> = stack
                .iter()
                .map(|k| self.clouds[*k].clone())
                .filter(|p| self.sel_clouds.contains(p))
                .collect();
            self.open_batch("nubes seleccionadas".into(), files);
        }
        if clouds_batch {
            let files = self.clouds.clone();
            self.open_batch("todas las nubes".into(), files);
        }
        if clouds_group_all {
            self.group_all_clouds();
        }
        if let Some(id) = cloud_group_batch {
            let name = self.groups.iter().find(|g| g.id == id).map_or_else(String::new, |g| g.name.clone());
            let files: Vec<PathBuf> = self.group_clouds(id).into_iter().map(|k| self.clouds[k].clone()).collect();
            self.open_batch(name, files);
        }
        if let Some(id) = ungroup {
            self.ungroup(id);
        }
        if let Some(p) = cloud_leave {
            self.leave_group_cloud(&p);
        }
        if let Some(id) = cloud_group_solo {
            let mut bits = FileSet::NONE;
            for k in self.group_clouds(id) {
                bits.set(k, true);
            }
            self.style.files = bits;
            self.show_points = true;
        }
        if let Some(id) = cloud_group_zoom {
            let b = self
                .group_clouds(id)
                .into_iter()
                .filter_map(|k| hipso_core::las::Reader::open(&self.clouds[k]).ok())
                .map(|r| r.header.bounds)
                .map(|b| [b[0], b[1], b[3], b[4]])
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
            if let Some(b) = b {
                self.zoom_to_bounds(b);
            }
        }
        if let Some(id) = cloud_group_close {
            let mut reload = false;
            for k in self.group_clouds(id).into_iter().rev() {
                if !reload && self.clouds.len() > 1 && self.drop_cloud_in_memory(ctx, k) {
                    continue;
                }
                self.drop_cloud(k);
                reload = true;
            }
            self.groups.retain(|g| g.id != id);
            if self.clouds.is_empty() {
                self.act(ctx, Action::CloseAll);
            } else if reload {
                self.reload(ctx);
            }
        }
        if let Some(up) = clouds_step {
            self.step_item(Item::Clouds, up);
        }
        if let Some((k, to)) = cloud_move {
            self.move_cloud(k, to);
        }
        if let Some(k) = cloud_splat {
            let path = self.clouds[k].clone();
            self.add_splat(ctx, path);
        }
        if let Some(k) = cloud_rename {
            self.ask_cloud_rename(k);
        }
        if let Some(k) = cloud_solo {
            self.style.files = FileSet::only(k);
            self.show_points = true;
        }
        if let Some(k) = cloud_zoom
            && let Ok(r) = hipso_core::las::Reader::open(&self.clouds[k])
        {
            let b = r.header.bounds;
            self.zoom_to_bounds([b[0], b[1], b[3], b[4]]);
        }
        if clouds_zoom {
            self.plan_fit = true;
        }
        if clouds_remove_all {
            self.act(ctx, Action::CloseAll);
        } else if let Some(k) = cloud_remove {
            if self.clouds.len() > 1 && self.drop_cloud_in_memory(ctx, k) {
                // las demás se quedan como están: no se vuelve a leer nada
            } else {
                self.drop_cloud(k);
                if self.clouds.is_empty() {
                    self.act(ctx, Action::CloseAll);
                } else {
                    self.reload(ctx);
                }
            }
            self.prune_groups();
        }
    }

    /// El mapa base como última fila de la lista: una casilla lo activa y desactiva, y mientras
    /// está activado su origen y opacidad se muestran debajo.
    /// Las últimas filas del explorador: las capas de servicios web y, la última de todas, el mapa
    /// base si se ha cargado (se elige en la primera pestaña de la ventana de servicios web), con
    /// su casilla y un botón para quitarlo.
    fn basemap_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Tokens) {
        self.web_rows(ui, t);
        let loaded = self.basemap.as_ref().is_some_and(|b| b.loaded);
        if loaded {
            let (on, name) = self.basemap.as_ref().map_or((false, String::new()), |b| {
                (
                    b.on,
                    basemap::PROVIDERS
                        .get(b.provider)
                        .map_or("dirección propia", |p| p.name)
                        .to_string(),
                )
            });
            let r = row(
                ui,
                t,
                egui::Id::new("contents_basemap").with("row"),
                &RowSpec {
                    depth: 0,
                    arrow: None,
                    check: Some(if on { Check::On } else { Check::Off }),
                    icon: Some(("@basemap", t.accent)),
                    badge: None,
                    swatch: None,
                    label: format!("Mapa base: {name}"),
                    bold: false,
                    selected: false,
                    dim: !on,
                    actions: &[("@close", "Quitar el mapa base")],
                },
            );
            if r.check || r.row.as_ref().is_some_and(|x| x.double_clicked()) {
                self.act(ctx, Action::ToggleBasemap);
            }
            if r.action == Some(0)
                && let Some(bm) = self.basemap.as_mut()
            {
                bm.on = false;
                bm.loaded = false;
            }
        }
    }
    /// Las filas de las capas de servicios web: casilla, nombre, opacidad y quitar, y un botón para
    /// añadir otra.
    fn web_rows(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        let mut remove: Option<usize> = None;
        let mut up: Option<usize> = None;
        if let Some(bm) = self.basemap.as_mut() {
            for k in 0..bm.web.len() {
                let id = egui::Id::new(("contents_web", k));
                let on = bm.web[k].on;
                let o = row(
                    ui,
                    t,
                    id,
                    &RowSpec {
                        depth: 0,
                        arrow: None,
                        check: Some(if on { Check::On } else { Check::Off }),
                        icon: Some(("@basemap", t.accent)),
                        badge: None,
                        swatch: None,
                        label: bm.web[k].name.clone(),
                        bold: false,
                        selected: false,
                        dim: !on,
                        actions: &[("@above", "Subir en el orden de dibujo"), ("@close", "Quitar el servicio web")],
                    },
                );
                if o.check {
                    bm.web[k].on = !on;
                }
                match o.action {
                    Some(0) => up = Some(k),
                    Some(1) => remove = Some(k),
                    _ => {}
                }
                if on {
                    ui.horizontal(|ui| {
                        ui.add_space(INDENT * 2.0 + 24.0);
                        ui.label(egui::RichText::new("Opacidad").color(t.weak).size(11.0));
                        ui.add(egui::Slider::new(&mut bm.web[k].opacity, 0.0..=1.0).show_value(false));
                    });
                    if let Some(e) = bm.error_of(&bm.web[k]) {
                        ui.horizontal(|ui| {
                            ui.add_space(INDENT * 2.0 + 24.0);
                            ui.add(egui::Label::new(egui::RichText::new(e).color(Color32::from_rgb(220, 90, 80)).size(11.0)).wrap());
                        });
                    }
                }
            }
            if let Some(k) = remove
                && k < bm.web.len()
            {
                bm.web.remove(k);
            }
            if let Some(k) = up
                && k + 1 < bm.web.len()
            {
                bm.web.swap(k, k + 1);
            }
        }
    }

}

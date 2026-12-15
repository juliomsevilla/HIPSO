//! El panel de geoprocesamiento: todas las herramientas de LiDAR, vectorial y ráster en un árbol
//! con buscador, a la derecha del mapa. Se alimenta de los mismos grupos de datos que la cinta
//! (`lidar_groups`, `vector_groups`, `raster_groups`), de modo que hay una sola lista de
//! herramientas. La ventana de cada herramienta flota y se mueve como siempre, de modo que el panel
//! se puede ocultar mientras se trabaja con ella.

use super::*;

/// Una herramienta tal como la ofrece el árbol.
pub struct Entry {
    pub family: &'static str,
    pub group: &'static str,
    /// El subgrupo (el menú de la antigua cinta) en el que está, si lo tiene.
    pub menu: Option<String>,
    pub icon: &'static str,
    pub label: String,
    pub on: bool,
    pub action: Action,
}

#[derive(Default)]
pub struct GeoPanel {
    pub open: bool,
    pub(crate) query: String,
    recent: Vec<Action>,
}

impl GeoPanel {
    pub fn new() -> Self {
        Self { open: true, ..Default::default() }
    }
}

const RECENT_MAX: usize = 6;

/// Un grupo con más herramientas que estas se parte en sus subgrupos; los demás se muestran seguidos.
const SPLIT_OVER: usize = 12;

impl App {
    /// Cada herramienta de los grupos de la cinta, con la familia a la que pertenece.
    pub(crate) fn tool_entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for (family, groups) in [
            ("LiDAR", self.lidar_groups()),
            ("Vectorial", self.vector_groups()),
            ("Ráster", self.raster_groups()),
        ] {
            for g in &groups {
                let plain = g.big.iter().chain(g.columns.iter().flatten()).map(|i| (None, i));
                let menus = g
                    .menus
                    .iter()
                    .flat_map(|m| m.items.iter().map(move |i| (Some(m.label.replace('\n', " ")), i)));
                for (menu, i) in plain.chain(menus) {
                    out.push(Entry {
                        family,
                        group: g.caption,
                        menu,
                        icon: i.icon,
                        label: i.label.replace('\n', " "),
                        on: i.on,
                        action: i.action,
                    });
                }
            }
        }
        out
    }

    pub(crate) fn geo_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.geo.open {
            return;
        }
        let t = self.tokens();
        let entries = self.tool_entries();
        let gate = self.gate();
        let mut chosen = None;
        let mut close = false;
        egui::Panel::right("geo")
            .default_size(250.0)
            .size_range(200.0..=560.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(t.pane).inner_margin(egui::Margin::same(8)).outer_margin(egui::Margin::same(3)).stroke(Stroke::new(1.0, t.border)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Geoprocesamiento");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Cerrar el panel").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.geo.query)
                        .hint_text("Buscar herramienta…")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let needle: Vec<String> = fold(&self.geo.query).split_whitespace().map(str::to_string).collect();
                    let mut row = |ui: &mut egui::Ui, e: &Entry, suffix: bool| {
                        let text = if suffix {
                            format!("{}   · {} › {}", e.label, e.family, e.group)
                        } else {
                            e.label.clone()
                        };
                        let r = ribbon::gated(ui, gate.block(e.action), |ui| {
                            ribbon::small_button(ui, &t, e.icon, &text, e.on)
                        });
                        if r.clicked() {
                            chosen = Some(e.action);
                        }
                    };
                    if !needle.is_empty() {
                        let mut any = false;
                        for e in &entries {
                            let hay = fold(&format!("{} {} {} {}", e.label, e.menu.as_deref().unwrap_or(""), e.group, e.family));
                            if needle.iter().all(|w| hay.contains(w.as_str())) {
                                any = true;
                                row(ui, e, true);
                            }
                        }
                        if !any {
                            ui.weak("Ninguna herramienta coincide.");
                        }
                        return;
                    }
                    let recents: Vec<&Entry> =
                        self.geo.recent.iter().filter_map(|a| entries.iter().find(|e| e.action == *a)).collect();
                    if !recents.is_empty() {
                        egui::CollapsingHeader::new("Recientes").default_open(true).show(ui, |ui| {
                            for e in recents {
                                row(ui, e, false);
                            }
                        });
                    }
                    for family in ["LiDAR", "Vectorial", "Ráster"] {
                        egui::CollapsingHeader::new(egui::RichText::new(family).strong())
                            .id_salt(("geo_family", family))
                            .default_open(true)
                            .show(ui, |ui| {
                                let mut groups: Vec<&str> = Vec::new();
                                for e in entries.iter().filter(|e| e.family == family) {
                                    if !groups.contains(&e.group) {
                                        groups.push(e.group);
                                    }
                                }
                                for g in groups {
                                    egui::CollapsingHeader::new(egui::RichText::new(g).size(12.0).color(t.weak))
                                        .id_salt(("geo_group", family, g))
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            let in_group = |e: &&Entry| e.family == family && e.group == g;
                                            let total = entries.iter().filter(in_group).count();
                                            if total <= SPLIT_OVER {
                                                for e in entries.iter().filter(in_group) {
                                                    row(ui, e, false);
                                                }
                                                return;
                                            }
                                            for e in entries.iter().filter(in_group).filter(|e| e.menu.is_none()) {
                                                row(ui, e, false);
                                            }
                                            let mut menus: Vec<&str> = Vec::new();
                                            for m in entries.iter().filter(in_group).filter_map(|e| e.menu.as_deref()) {
                                                if !menus.contains(&m) {
                                                    menus.push(m);
                                                }
                                            }
                                            for m in menus {
                                                egui::CollapsingHeader::new(egui::RichText::new(m).size(12.0).italics().color(t.weak))
                                                    .id_salt(("geo_menu", family, g, m))
                                                    .default_open(false)
                                                    .show(ui, |ui| {
                                                        for e in entries.iter().filter(in_group).filter(|e| e.menu.as_deref() == Some(m)) {
                                                            row(ui, e, false);
                                                        }
                                                    });
                                            }
                                        });
                                }
                            });
                    }
                });
            });
        if close {
            self.geo.open = false;
        }
        if let Some(a) = chosen {
            self.geo.recent.retain(|r| *r != a);
            self.geo.recent.insert(0, a);
            self.geo.recent.truncate(RECENT_MAX);
            self.act(ctx, a);
        }
    }
}

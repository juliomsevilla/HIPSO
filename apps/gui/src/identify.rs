//! La ventana de «Consultar punto»: un elemento por página, con flechas para pasar de uno a otro,
//! los campos repartidos en páginas cuando son muchos y el texto seleccionable.

use super::*;

/// Cuántos campos se ven de una vez.
const ROWS: usize = 20;

/// Un elemento encontrado bajo el cursor: un punto de la nube, un elemento vectorial, el valor de un
/// ráster o la respuesta de un servicio web.
pub struct Found {
    pub title: String,
    pub lines: Vec<String>,
}

/// Lo que se encontró en la última consulta.
#[derive(Default)]
pub struct Results {
    pub items: Vec<Found>,
    at: usize,
    page: usize,
    /// Cambia con cada consulta, para que la selección de texto de una no pase a la siguiente.
    query: u64,
}

impl Results {
    pub fn set(&mut self, items: Vec<Found>) {
        self.items = items;
        (self.at, self.page) = (0, 0);
        self.query += 1;
    }

    pub fn clear(&mut self) {
        self.set(Vec::new());
    }

    fn go(&mut self, at: usize) {
        (self.at, self.page) = (at, 0);
    }
}

impl App {
    /// Borra la consulta: la ventana y la marca del punto en las vistas.
    pub fn clear_query(&mut self) {
        self.query = None;
        self.query_mark = None;
        self.ident.clear();
        self.ident_web.clear();
    }

    pub fn identify_window(&mut self, ctx: &egui::Context) {
        self.poll_web_info();
        let found = &mut self.ident;
        let Some(item) = found.items.get(found.at) else {
            return;
        };
        let (n, at) = (found.items.len(), found.at);
        let pages = item.lines.len().div_ceil(ROWS).max(1);
        let page = found.page.min(pages - 1);
        let shown = item.lines.iter().skip(page * ROWS).take(ROWS).cloned().collect::<Vec<_>>().join("\n");
        let title = item.title.clone();
        let all = format!("{title}\n{}", item.lines.join("\n"));
        let key = format!("ident-{}-{at}-{page}", found.query);
        let (mut open, mut go, mut turn) = (true, None, None);
        // el sitio de partida: abajo a la izquierda de las vistas, donde tapa menos
        let start = self.views_rect.map_or(Pos2::new(300.0, 300.0), |r| {
            Pos2::new(r.left() + 12.0, (r.bottom() - 360.0).max(r.top() + 8.0))
        });
        egui::Window::new("Información del punto")
            .open(&mut open)
            .default_pos(start)
            .default_width(360.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add_enabled(at > 0, egui::Button::new("‹ Anterior")).clicked() {
                        go = Some(at - 1);
                    }
                    ui.label(format!("Elemento {} de {n}", at + 1));
                    if ui.add_enabled(at + 1 < n, egui::Button::new("Siguiente ›")).clicked() {
                        go = Some(at + 1);
                    }
                });
                ui.separator();
                ui.add(egui::Label::new(egui::RichText::new(&title).strong()).wrap());
                egui::ScrollArea::vertical()
                    .id_salt("ident_scroll")
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        crate::seltext::selectable_text(ui, &key, &shown, FontId::monospace(11.5));
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if pages > 1 {
                        if ui.add_enabled(page > 0, egui::Button::new("‹")).on_hover_text("Campos anteriores").clicked() {
                            turn = Some(page - 1);
                        }
                        ui.label(format!("Página {} de {pages}", page + 1));
                        if ui.add_enabled(page + 1 < pages, egui::Button::new("›")).on_hover_text("Más campos").clicked() {
                            turn = Some(page + 1);
                        }
                        ui.separator();
                    }
                    if ui.button("Copiar todo").on_hover_text("Todos los campos de este elemento").clicked() {
                        ui.ctx().copy_text(all.clone());
                    }
                });
            });
        if let Some(k) = go {
            self.ident.go(k);
        }
        if let Some(p) = turn {
            self.ident.page = p;
        }
        if !open {
            self.clear_query();
        }
    }
}

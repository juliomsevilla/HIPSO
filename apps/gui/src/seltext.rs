//! Texto de solo lectura del que se puede copiar un trozo: se selecciona arrastrando y se copia con
//! los atajos de siempre o con el menú del botón derecho.

use eframe::egui::{self, Id, text::CCursorRange};

/// Dibuja `text` en el ancho disponible, con saltos de línea donde no quepa.
pub fn selectable_text(ui: &mut egui::Ui, id: &str, text: &str, font: egui::FontId) -> egui::Response {
    let id = Id::new(("seltext", id));
    let mut read_only: &str = text;
    let mut out = egui::TextEdit::multiline(&mut read_only)
        .id(id)
        .font(font)
        .frame(egui::Frame::NONE)
        .desired_rows(1)
        .desired_width(ui.available_width())
        .show(ui);
    // la pulsación del botón derecho deshace la selección antes de que se abra el menú: se recuerda
    // la última y se repone
    let kept: Option<CCursorRange> = ui.data(|d| d.get_temp(id));
    let secondary = ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_released());
    let selection = out.cursor_range.filter(|r| !r.is_empty());
    let menu_open = out.response.response.context_menu_opened();
    if secondary || menu_open {
        if selection.is_none() && kept.is_some() {
            out.state.cursor.set_char_range(kept);
            out.state.clone().store(ui.ctx(), id);
        }
    } else if let Some(r) = selection {
        ui.data_mut(|d| d.insert_temp(id, r));
    } else if ui.input(|i| i.pointer.primary_pressed()) && out.response.response.hovered() {
        ui.data_mut(|d| d.remove::<CCursorRange>(id));
    }
    let chosen = selection.or(kept).map(|r| r.slice_str(text).to_string());
    out.response.response.context_menu(|ui| {
        if ui.add_enabled(chosen.is_some(), egui::Button::new("Copiar")).clicked() {
            if let Some(s) = &chosen {
                ui.ctx().copy_text(s.clone());
            }
            ui.close();
        }
        if ui.button("Copiar todo").clicked() {
            ui.ctx().copy_text(text.to_string());
            ui.close();
        }
        if ui.button("Seleccionar todo").clicked() {
            let all = CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            );
            ui.data_mut(|d| d.insert_temp(id, all));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            ui.close();
        }
    });
    out.response.response.clone()
}

//! El selector de color de toda la aplicación: la muestra que lo abre, el valor en hexadecimal y
//! copiar y pegar un color de un selector a otro.

use super::*;

pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Admite `#RRGGBB` y `#RGB`, con o sin la almohadilla.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let pair = |s: &str| u8::from_str_radix(s, 16).ok();
    match t.len() {
        6 => Some([pair(&t[0..2])?, pair(&t[2..4])?, pair(&t[4..6])?]),
        3 => Some([pair(&t[0..1])? * 17, pair(&t[1..2])? * 17, pair(&t[2..3])? * 17]),
        _ => None,
    }
}

fn clipboard_id() -> egui::Id {
    egui::Id::new("colour_clipboard")
}

/// Deja el color en el portapapeles del sistema y en el de los selectores.
pub fn copy(ctx: &egui::Context, color: [u8; 3]) {
    ctx.copy_text(to_hex(color));
    ctx.data_mut(|d| d.insert_temp(clipboard_id(), color));
}

pub fn copied(ctx: &egui::Context) -> Option<[u8; 3]> {
    ctx.data(|d| d.get_temp(clipboard_id()))
}

/// Una muestra del color que abre el selector. La respuesta queda marcada como cambiada cuando el
/// color cambia.
pub fn button(ui: &mut egui::Ui, color: &mut [u8; 3]) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(ui.spacing().interact_size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let stroke = ui.style().interact(&response).fg_stroke;
        ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(color[0], color[1], color[2]));
        ui.painter().rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
    }
    response = response.on_hover_text(to_hex(*color));
    let before = *color;
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| picker(ui, response.id, color));
    if *color != before {
        response.mark_changed();
    }
    response
}

fn picker(ui: &mut egui::Ui, id: egui::Id, color: &mut [u8; 3]) {
    ui.spacing_mut().slider_width = 220.0;
    let mut c = Color32::from_rgb(color[0], color[1], color[2]);
    if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
        *color = [c.r(), c.g(), c.b()];
    }
    ui.horizontal(|ui| {
        ui.label("HEX");
        let field = id.with("hex");
        // mientras se escribe se conserva lo tecleado: reescribirlo con el color impediría borrar
        let typing = ui.memory(|m| m.has_focus(field));
        let mut text = typing
            .then(|| ui.data(|d| d.get_temp::<String>(field)))
            .flatten()
            .unwrap_or_else(|| to_hex(*color));
        let edit = ui.add(egui::TextEdit::singleline(&mut text).id(field).desired_width(72.0));
        if edit.changed()
            && let Some(parsed) = parse_hex(&text)
        {
            *color = parsed;
        }
        ui.data_mut(|d| d.insert_temp(field, text));
        if ui.button("Copiar").on_hover_text("Copia el color, para pegarlo en otro selector o fuera del programa").clicked() {
            copy(ui.ctx(), *color);
        }
        let copied = ui.data(|d| d.get_temp::<[u8; 3]>(clipboard_id()));
        let paste = ui.add_enabled(copied.is_some(), egui::Button::new("Pegar"));
        let paste = match copied {
            Some(k) => paste.on_hover_text(format!("Pega {}", to_hex(k))),
            None => paste.on_disabled_hover_text("Copia antes un color"),
        };
        if paste.clicked()
            && let Some(k) = copied
        {
            *color = k;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_goes_both_ways() {
        assert_eq!(to_hex([0, 171, 255]), "#00ABFF");
        assert_eq!(parse_hex("#00ABFF"), Some([0, 171, 255]));
        assert_eq!(parse_hex(" 00abff "), Some([0, 171, 255]));
        assert_eq!(parse_hex("#fa0"), Some([255, 170, 0]));
        for bad in ["", "#12345", "#GG0000", "#ñññ", "1234567"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }
}

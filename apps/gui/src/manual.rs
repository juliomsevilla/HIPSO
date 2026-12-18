//! El manual de usuario, mostrado dentro de la aplicación (vista Archivo → Manual, o F1). El texto
//! es `docs/MANUAL.md`, dibujado por un pequeño visualizador del Markdown que usa: encabezados,
//! listas, tablas, bloques de código, negrita y código en línea.

use eframe::egui::{self, Align, Color32, FontId, RichText, text::LayoutJob};

use crate::theme;

pub(crate) const TEXT: &str = include_str!("../../../docs/MANUAL.md");

#[derive(Default)]
pub struct Manual {
    goto: Option<usize>,
    filter: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Plain,
    Bold,
    Italic,
    Code,
}

/// Las piezas de una línea: `**negrita**`, `*cursiva*` y `` `código` `` aparte del texto normal. Un
/// `*` que no abre ni cierra un énfasis (un signo de producto, `* 100`) se queda como está.
fn spans(text: &str) -> Vec<(Style, &str)> {
    let mut out = Vec::new();
    let mut plain_from = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let found = if let Some(inner) = rest.strip_prefix("**") {
            inner
                .find("**")
                .filter(|e| *e > 0)
                .map(|e| (Style::Bold, 2, e))
        } else if let Some(inner) = rest.strip_prefix('`') {
            inner.find('`').map(|e| (Style::Code, 1, e))
        } else if let Some(inner) = rest.strip_prefix('*') {
            // la estrella de apertura toca una palabra, la de cierre también
            let opens = inner
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace() && c != '*');
            let close = inner
                .char_indices()
                .find(|(k, c)| *c == '*' && *k > 0 && !inner[..*k].ends_with(char::is_whitespace));
            close.filter(|_| opens).map(|(e, _)| (Style::Italic, 1, e))
        } else {
            None
        };
        match found {
            Some((style, open, len)) => {
                if at > plain_from {
                    out.push((Style::Plain, &text[plain_from..at]));
                }
                out.push((style, &rest[open..open + len]));
                at += open + len + open;
                plain_from = at;
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    if text.len() > plain_from {
        out.push((Style::Plain, &text[plain_from..]));
    }
    out
}

/// Texto en línea con negrita, cursiva y código como un solo bloque.
fn inline(ui: &egui::Ui, text: &str, size: f32) -> LayoutJob {
    let visuals = ui.visuals();
    // el código se distingue por la tipografía y un azul apagado, no por un fondo: el sombreado de
    // cada fragmento ocupaba toda la altura de la línea y ensuciaba el párrafo
    let code_color = if visuals.dark_mode { Color32::from_rgb(0x8F, 0xBF, 0xEA) } else { Color32::from_rgb(0x1B, 0x4F, 0x84) };
    let (body, strong) = (visuals.text_color(), visuals.strong_text_color());
    let mut job = LayoutJob::default();
    let mut prev: Option<Style> = None;
    for (style, s) in spans(text) {
        let mut f = plain(
            if style == Style::Bold { strong } else { body },
            if style == Style::Code {
                size - 1.0
            } else {
                size
            },
        );
        match style {
            Style::Italic => f.italics = true,
            Style::Code => {
                f.font_id = FontId::monospace(size - 1.0);
                f.color = code_color;
                // centrada y sin altura de línea propia: así la línea base del código cae donde la del
                // texto que lo rodea, pese a ser otra tipografía
                f.valign = Align::Center;
                f.line_height = None;
            }
            _ => {}
        }
        if style != Style::Code {
            f.line_height = Some(size * 1.5);
        }
        // un respiro entre el código o la cursiva y lo que va pegado a ellos (la cursiva inclinada
        // invade el hueco de la palabra vecina); no se añade junto a un espacio, un paréntesis
        // abierto o, tras el código, un signo de puntuación
        let glued_before = job.text.chars().last().is_some_and(|c| !c.is_whitespace() && !"([«¿¡“".contains(c));
        let glued_after = s.chars().next().is_some_and(|c| !c.is_whitespace() && !".,;:)]»?!”".contains(c));
        let lead = match (style, prev) {
            (Style::Code, _) if glued_before => 2.5,
            (Style::Italic, _) if glued_before => 1.5,
            (_, Some(Style::Code)) if glued_after => 2.5,
            (_, Some(Style::Italic)) if !s.starts_with(|c: char| ".,;:)]»?!”".contains(c)) => 2.0,
            _ => 0.0,
        };
        job.append(s, lead, f);
        prev = Some(style);
    }
    job
}

fn plain(color: Color32, size: f32) -> egui::TextFormat {
    egui::TextFormat {
        font_id: FontId::proportional(size),
        color,
        ..Default::default()
    }
}

/// El nivel (de 1 a 6) y el texto de un encabezado: `##### Título` es de nivel 5.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    line[level..].strip_prefix(' ').map(|t| (level, t.trim()))
}

/// Las celdas de una fila de tabla. Un `\|` es una barra dentro de la celda, no un separador.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim().trim_start_matches('|');
    let line = line.strip_suffix('|').filter(|l| !l.ends_with('\\')).unwrap_or(line);
    let mut out = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                if let Some(cell) = out.last_mut() {
                    cell.push('|');
                }
            }
            '|' => out.push(String::new()),
            _ => {
                if let Some(cell) = out.last_mut() {
                    cell.push(c);
                }
            }
        }
    }
    out.iter().map(|c| c.trim().to_string()).collect()
}

/// El ancho de cada columna de una tabla para que el conjunto quepa en `ui.available_width()`: una
/// columna conserva el ancho de su celda más larga cuando hay sitio para todas; si no, las columnas
/// que necesitan menos que una parte igual conservan lo que necesitan y el resto se reparte lo que
/// queda en proporción a lo que necesitan (su texto se ajusta).
fn column_widths(ui: &egui::Ui, rows: &[Vec<String>], size: f32, gap: f32) -> Vec<f32> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return Vec::new();
    }
    let mut need = vec![40.0f32; cols];
    for row in rows {
        for (ci, c) in row.iter().enumerate() {
            let galley = ui.painter().layout_job(inline(ui, c, size));
            need[ci] = need[ci].max(galley.size().x + 4.0);
        }
    }
    // las franjas de la cuadrícula y la barra de desplazamiento ocupan algo más que los huecos
    let room = (ui.available_width() - gap * (cols as f32 - 1.0) - 16.0).max(80.0 * cols as f32);
    if need.iter().sum::<f32>() <= room {
        return need;
    }
    let mut fixed = vec![false; cols];
    let mut left = room;
    loop {
        let open: Vec<usize> = (0..cols).filter(|c| !fixed[*c]).collect();
        if open.is_empty() {
            break;
        }
        let share = left / open.len() as f32;
        let small: Vec<usize> = open.iter().copied().filter(|c| need[*c] <= share).collect();
        if small.is_empty() {
            let total: f32 = open.iter().map(|c| need[*c]).sum();
            for c in open {
                need[c] = (left * need[c] / total).max(60.0);
            }
            break;
        }
        for c in small {
            fixed[c] = true;
            left -= need[c];
        }
    }
    need
}

impl Manual {
    /// Pone el texto del buscador: para las capturas de pantalla.
    pub fn find(&mut self, text: String) {
        self.filter = text;
    }

    /// Abre el manual en el capítulo `n` (desde 0): para las capturas de pantalla.
    pub fn go_to(&mut self, n: usize) {
        self.goto = Some(n);
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let lines: Vec<&str> = TEXT.lines().collect();
        let heads: Vec<(usize, &str)> = lines
            .iter()
            .enumerate()
            .filter_map(|(k, l)| l.strip_prefix("## ").map(|t| (k, t)))
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.label("Ir a");
            egui::ComboBox::from_id_salt("manual_toc")
                .width(300.0)
                .selected_text("Capítulos")
                .show_ui(ui, |ui| {
                    for (k, (_, t)) in heads.iter().enumerate() {
                        if ui.selectable_label(false, *t).clicked() {
                            self.goto = Some(k);
                        }
                    }
                });
            ui.add_space(12.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Buscar en el manual")
                    .desired_width(240.0),
            );
            if !self.filter.is_empty() && ui.small_button("×").on_hover_text("Borrar la búsqueda").clicked() {
                self.filter.clear();
            }
        });
        ui.add_space(4.0);
        ui.separator();
        let needle = self.filter.trim().to_lowercase();
        // una línea de unos 90 caracteres se lee mejor que una de todo el ancho de la pantalla
        let column = 1100.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let side = ((ui.available_width() - column) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_max_width(column.min(ui.available_width()));
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.add_space(8.0);
                        render(ui, &lines, &mut self.goto, &needle, "manual_table");
                        ui.add_space(40.0);
                    });
                });
            });
    }
}

/// Dibuja un texto en Markdown (el del manual o la respuesta de un asistente): encabezados,
/// listas, tablas, bloques de código, negrita y código en línea. `goto` es el capítulo al que
/// desplazarse (solo el manual lo usa) y `needle` el texto que filtra las líneas; `salt`
/// distingue las tablas de un texto de las de otro.
pub fn render(ui: &mut egui::Ui, lines: &[&str], goto: &mut Option<usize>, needle: &str, salt: &'static str) {
        let mut k = 0;
        let mut head_no = 0;
        let mut in_code = false;
        while k < lines.len() {
            let l = lines[k];
            if l.trim_start().starts_with("```") {
                in_code = !in_code;
                k += 1;
                continue;
            }
            if in_code {
                // una orden larga se ajusta en el borde de la ventana en lugar de
                // salirse
                ui.add(egui::Label::new(RichText::new(l).monospace().size(12.0)).wrap());
                k += 1;
                continue;
            }
            if l.starts_with('|') {
                let start = k;
                while k < lines.len() && lines[k].starts_with('|') {
                    k += 1;
                }
                let rows: Vec<Vec<String>> = lines[start..k]
                    .iter()
                    .filter(|r| !r.contains("---"))
                    .map(|r| cells(r))
                    .collect();
                // las columnas comparten el ancho de la ventana: una celda se ajusta en
                // su columna y una tabla nunca se sale del borde
                let gap = 14.0;
                let widths = column_widths(ui, &rows, 13.0, gap);
                let line = ui.visuals().widgets.noninteractive.bg_stroke;
                let head_fill = ui.visuals().faint_bg_color;
                let head_shape = ui.painter().add(egui::Shape::Noop);
                let mut cell_rects: Vec<Vec<egui::Rect>> = Vec::new();
                let framed = egui::Frame::new()
                    .stroke(line)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        egui::Grid::new((salt, start))
                            .spacing([gap, 4.0])
                            .show(ui, |ui| {
                                for (ri, row) in rows.iter().enumerate() {
                                    let mut rects = Vec::new();
                                    for (ci, c) in row.iter().enumerate() {
                                        let mut job = inline(ui, c, 13.0);
                                        if ri == 0 {
                                            for s in &mut job.sections {
                                                s.format.color = ui.visuals().strong_text_color();
                                            }
                                        }
                                        let w = widths.get(ci).copied().unwrap_or(120.0);
                                        let r = ui.scope(|ui| {
                                            ui.set_max_width(w);
                                            ui.add(egui::Label::new(job).wrap());
                                        });
                                        rects.push(r.response.rect);
                                    }
                                    cell_rects.push(rects);
                                    ui.end_row();
                                }
                            });
                    });
                // las líneas entre filas y columnas se trazan en el hueco que dejan las celdas
                let frame = framed.response.rect;
                let painter = ui.painter();
                if let Some(pair) = cell_rects.windows(2).next() {
                    let above = pair[0].iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
                    let below = pair[1].iter().map(|r| r.top()).fold(f32::MAX, f32::min);
                    let bottom = (above + below) / 2.0;
                    let band = egui::Rect::from_min_max(frame.left_top(), egui::pos2(frame.right(), bottom));
                    ui.painter().set(head_shape, egui::Shape::rect_filled(band, 0.0, head_fill));
                }
                for pair in cell_rects.windows(2) {
                    let above = pair[0].iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
                    let below = pair[1].iter().map(|r| r.top()).fold(f32::MAX, f32::min);
                    let y = (above + below) / 2.0;
                    painter.hline(frame.x_range(), y, line);
                }
                let cols = cell_rects.iter().map(Vec::len).max().unwrap_or(0);
                for c in 1..cols {
                    let left = cell_rects.iter().filter_map(|r| r.get(c)).map(|r| r.left()).fold(f32::MAX, f32::min);
                    let prev = cell_rects.iter().filter_map(|r| r.get(c - 1)).map(|r| r.right()).fold(f32::MIN, f32::max);
                    painter.vline((left + prev) / 2.0, frame.y_range(), line);
                }
                ui.add_space(4.0);
                continue;
            }
            let mut shown = true;
            if !needle.is_empty() && !l.to_lowercase().contains(needle) {
                shown = l.starts_with('#');
            }
            if let Some((level, t)) = heading(l) {
                ui.add_space(match level {
                    2 => 12.0,
                    3 => 6.0,
                    _ => 4.0,
                });
                let orange = if ui.visuals().dark_mode { theme::BRAND_ON_DARK } else { theme::BRAND_HOVER };
                // los asteriscos de énfasis de un título no se escriben
                let title = RichText::new(t.replace(['*', '`'], "")).strong();
                let r = ui.label(match level {
                    1 => title.heading(),
                    2 => title.size(19.0).color(orange),
                    3 => title.size(15.5),
                    4 => title.size(14.0).color(orange),
                    _ => title.size(13.5),
                });
                if level == 2 {
                    if *goto == Some(head_no) {
                        r.scroll_to_me(Some(Align::TOP));
                        *goto = None;
                    }
                    head_no += 1;
                }
            } else if l.trim() == "---" {
                ui.separator();
            } else if l.trim().is_empty() {
                ui.add_space(3.0);
            } else if shown {
                let indent = l.len() - l.trim_start().len();
                let t = l.trim_start();
                let item =
                    t.strip_prefix("- ")
                        .map(|r| ("•".to_string(), r))
                        .or_else(|| {
                            let n = t.find(". ")?;
                            t[..n]
                                .chars()
                                .all(|c| c.is_ascii_digit())
                                .then(|| (format!("{}.", &t[..n]), &t[n + 2..]))
                        });
                match item {
                    Some((mark, text)) => {
                        ui.horizontal_top(|ui| {
                            ui.add_space(8.0 + indent as f32 * 6.0);
                            ui.label(mark);
                            let job = inline(ui, text, 14.5);
                            ui.add(egui::Label::new(job).wrap());
                        });
                    }
                    None => {
                        let job = inline(ui, t, 14.5);
                        ui.add(egui::Label::new(job).wrap());
                    }
                }
            }
            k += 1;
        }

}

pub fn markdown(ui: &mut egui::Ui, text: &str, salt: &'static str) {
    let lines: Vec<&str> = text.lines().collect();
    render(ui, &lines, &mut None, "", salt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_heading_of_the_manual_loses_its_hashes() {
        assert_eq!(heading("##### Registro"), Some((5, "Registro")));
        assert_eq!(heading("#sin espacio"), None);
        for l in TEXT.lines().filter(|l| l.starts_with("# ") || l.starts_with("##")) {
            assert!(heading(l).is_some(), "{l}");
        }
    }

    #[test]
    fn emphasis_loses_its_stars_and_products_keep_them() {
        assert_eq!(
            spans("a **b** *c* `d * e` f"),
            vec![
                (Style::Plain, "a "),
                (Style::Bold, "b"),
                (Style::Plain, " "),
                (Style::Italic, "c"),
                (Style::Plain, " "),
                (Style::Code, "d * e"),
                (Style::Plain, " f"),
            ]
        );
        assert_eq!(
            spans("(n) * 100 y 2 * 3"),
            vec![(Style::Plain, "(n) * 100 y 2 * 3")]
        );
        assert_eq!(
            spans("**TIN** *(predeterminado)*:"),
            vec![
                (Style::Bold, "TIN"),
                (Style::Plain, " "),
                (Style::Italic, "(predeterminado)"),
                (Style::Plain, ":"),
            ]
        );
    }

    #[test]
    fn an_escaped_bar_stays_inside_its_cell() {
        assert_eq!(cells("| Ángulo \\|a\\| de | Rango |"), ["Ángulo |a| de", "Rango"]);
        assert_eq!(cells("| `\\|\\|` para unir | x |"), ["`||` para unir", "x"]);
    }
}

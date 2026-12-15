//! Colores, espaciado y tipografías: aspectos oscuro y claro de HIPSO.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Vec2,
};

/// El naranja de la marca, `#FC6309`: logotipo y, como texto, sobre superficies oscuras. Demasiado
/// brillante para un relleno en la interfaz (eclipsaría el azul de la selección), de ahí `BRAND`.
pub const BRAND_PURE: Color32 = Color32::from_rgb(0xFC, 0x63, 0x09);
/// Relleno de marca en la interfaz (el botón «Archivo»): tan pesado como el acento azul (luminancia
/// 0,177). El texto blanco sobre él alcanza 4,6:1.
pub const BRAND: Color32 = Color32::from_rgb(0xC9, 0x4D, 0x00);
/// Resalte de `BRAND`, y texto de marca sobre superficies claras (5,1:1 o más).
pub const BRAND_HOVER: Color32 = Color32::from_rgb(0xA8, 0x3F, 0x00);
/// El naranja aclarado un punto para texto sobre los paneles oscuros, donde el puro no llega a 4,5:1.
pub const BRAND_ON_DARK: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x3D);

/// El color de marca para texto: el naranja aclarado sobre superficies oscuras, el profundo sobre
/// las claras.
pub fn brand_text(t: &Tokens) -> Color32 {
    if t.dark { BRAND_ON_DARK } else { BRAND_HOVER }
}

#[derive(Clone, Copy)]
pub struct Tokens {
    pub header: Color32,
    pub ribbon: Color32,
    pub canvas: Color32,
    pub pane: Color32,
    pub border: Color32,
    /// Borde de lo que debe destacar: el de un botón pulsado o un campo con el foco.
    pub border_strong: Color32,
    /// Fondo de los menús y de las ventanas emergentes, un escalón sobre el de los paneles.
    pub elevated: Color32,
    /// Fondo de los campos de texto y de los gráficos.
    pub field: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub selection: Color32,
    pub hover: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub dark: bool,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const DARK: Tokens = Tokens {
    header: rgb(0x333333),
    ribbon: rgb(0x333333),
    canvas: rgb(0x242424),
    pane: rgb(0x333333),
    elevated: rgb(0x3C3C3C),
    field: rgb(0x242424),
    border: rgb(0x3E3E42),
    border_strong: rgb(0x575A61),
    text: rgb(0xF1F1F1),
    weak: rgb(0xA6A6A6),
    accent: BRAND_PURE,
    selection: rgb(0x575A61),
    hover: rgb(0x474A4F),
    warning: rgb(0xE8A838),
    error: rgb(0xE05252),
    dark: true,
};

pub const LIGHT: Tokens = Tokens {
    header: rgb(0xF8F8F8),
    ribbon: rgb(0xF8F8F8),
    canvas: rgb(0xEBEBEB),
    pane: rgb(0xF8F8F8),
    elevated: rgb(0xFFFFFF),
    field: rgb(0xFFFFFF),
    border: rgb(0xDEDEDE),
    border_strong: rgb(0xACACAC),
    text: rgb(0x2B2B2B),
    weak: rgb(0x6E6E6E),
    accent: BRAND,
    selection: rgb(0xDADADA),
    hover: rgb(0xE8E8E8),
    warning: rgb(0xB86E00),
    error: rgb(0xC9302C),
    dark: false,
};

pub fn apply(ctx: &egui::Context, t: &Tokens) {
    // egui guarda un estilo por tema y elige según el del sistema: sin fijarlo, estos colores caen
    // en un hueco y se ve el otro, con los textos de un tema sobre el fondo del otro
    ctx.set_theme(if t.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut v = if t.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = t.pane;
    v.window_fill = t.elevated;
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.canvas;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent;
    v.error_fg_color = t.error;
    v.warn_fg_color = t.warning;
    v.selection.bg_fill = t.selection;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.window_stroke = Stroke::new(1.0, t.border);
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    let r = CornerRadius::same(2);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.inactive.bg_fill = t.ribbon;
    v.widgets.inactive.weak_bg_fill = t.ribbon;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
    v.widgets.active.bg_stroke = Stroke::new(1.0, t.accent);
    v.widgets.active.bg_fill = t.selection;
    v.widgets.active.weak_bg_fill = t.selection;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(12.5));
        s.text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(12.5));
        s.text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
        s.text_styles
            .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.0));
        s.text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(16.0));
    });
}

/// Segoe UI (Windows), SF/Helvetica (macOS) o Noto/DejaVu (Linux) delante de las propias
/// tipografías de egui, que quedan como respaldo para símbolos.
pub fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        "C:/Windows/Fonts/segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert(
            "system".into(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "system".into());
        }
    }
    // Segoe UI no tiene ▾ ni ▶ (se dibujaban como un cuadrado); las tipografías de símbolos del
    // sistema sí
    let symbols = [
        "C:/Windows/Fonts/seguisym.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    if let Some(bytes) = symbols.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert(
            "symbols".into(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&fam) {
                list.push("symbols".into());
            }
        }
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(c: u8) -> f32 {
        let c = f32::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f32 {
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    /// WCAG contrast ratio.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn the_colours_stay_whatever_theme_the_system_has() {
        for t in [DARK, LIGHT] {
            let ctx = egui::Context::default();
            apply(&ctx, &t);
            for system in [egui::Theme::Dark, egui::Theme::Light] {
                let input = egui::RawInput {
                    system_theme: Some(system),
                    ..Default::default()
                };
                // egui exige gestionar las texturas del resultado o aborta al soltarlas
                let mut out = ctx.run_ui(input, |_| {});
                out.textures_delta.clear();
                assert_eq!(ctx.global_style().visuals.panel_fill, t.pane);
                assert_eq!(ctx.global_style().visuals.dark_mode, t.dark);
            }
        }
    }

    #[test]
    fn white_text_on_the_brand_fill_reaches_aa() {
        assert!(contrast(Color32::WHITE, BRAND) >= 4.5);
        assert!(contrast(Color32::WHITE, BRAND_HOVER) >= 4.5);
    }

    #[test]
    fn brand_text_reaches_aa_on_every_surface() {
        for t in [DARK, LIGHT] {
            for bg in [t.header, t.ribbon, t.pane] {
                assert!(contrast(brand_text(&t), bg) >= 4.5, "dark: {}", t.dark);
            }
        }
    }

    #[test]
    fn text_reaches_aa_on_every_surface() {
        for t in [DARK, LIGHT] {
            for bg in [t.header, t.ribbon, t.pane, t.elevated, t.field, t.canvas] {
                assert!(contrast(t.text, bg) >= 4.5, "texto, dark: {}", t.dark);
                assert!(contrast(t.weak, bg) >= 3.0, "texto atenuado, dark: {}", t.dark);
            }
        }
    }

    #[test]
    fn states_are_readable_on_the_panes() {
        for t in [DARK, LIGHT] {
            for c in [t.warning, t.error, t.accent] {
                assert!(contrast(c, t.pane) >= 3.0, "dark: {}", t.dark);
            }
        }
    }

    #[test]
    fn the_light_surfaces_rise_and_the_dark_ones_do_not_sink_below_the_canvas() {
        let l = |c| luminance(c);
        assert!(l(LIGHT.canvas) < l(LIGHT.header));
        assert!(l(LIGHT.header) <= l(LIGHT.pane));
        assert!(l(LIGHT.pane) <= l(LIGHT.elevated));
        assert!(l(DARK.canvas) < l(DARK.pane));
        assert!(l(DARK.pane) < l(DARK.elevated));
    }

    #[test]
    fn the_selection_is_not_the_orange_of_the_selected_data() {
        for t in [DARK, LIGHT] {
            let spread = t.selection.r().abs_diff(t.selection.b());
            assert!(spread < 16, "la selección de la interfaz debe ser gris, dark: {}", t.dark);
        }
    }
}

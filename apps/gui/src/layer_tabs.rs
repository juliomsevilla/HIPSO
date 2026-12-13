//! Lo que muestra el panel lateral para la capa seleccionada en el contenido: sus herramientas de
//! edición (la pestaña Edición) y su simbología y representación (la pestaña Simbología).

use super::*;
use crate::layers::VecLayer;
use crate::rs::{GridMode, GridStyle, Stretch, render_grid};
use crate::symbology::{SymKind, Symbology};

fn percent(v: &mut f32, ui: &mut egui::Ui) -> egui::Response {
    ui.add(
        crate::numfield::NumField::new(v)
            .range(0.0..=1.0)
            .speed(0.01)
            .custom_formatter(|n, _| format!("{:.0} %", n * 100.0))
            .custom_parser(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|p| p / 100.0)
            }),
    )
}

/// El desplegable de paletas; con `categories` ofrece además las de colores sueltos.
fn ramp_combo(ui: &mut egui::Ui, id: &str, ramp: &mut usize, width: f32, categories: bool) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(crate::palettes::name(*ramp))
        .show_ui(ui, |ui| {
            for (k, name) in crate::palettes::listed(categories) {
                changed |= ui.selectable_value(ramp, k, name).changed();
            }
        });
    if ui.button("Paletas…").on_hover_text("Cambiar los colores de las paletas y crear otras").clicked() {
        ui.data_mut(|d| d.insert_temp(egui::Id::new("open_palettes"), *ramp));
    }
    changed
}

impl App {
    fn vector_symbology(&mut self, ui: &mut egui::Ui, t: &Tokens, k: usize) {
        let r = &mut self.refs[k];
        let RefLayer {
            opacity,
            kind: RefKind::Vector(v),
            ..
        } = r
        else {
            return;
        };
        let mut classify = false;
        let numeric = Symbology::numeric_fields(&v.data);
        ribbon::group(ui, t, "Símbolo", |ui| {
            ui.vertical(|ui| {
                let before = v.sym.kind;
                egui::ComboBox::from_id_salt("sym_kind")
                    .width(150.0)
                    .selected_text(v.sym.kind.name())
                    .show_ui(ui, |ui| {
                        for kind in SymKind::ALL {
                            if kind == SymKind::Proportional && v.kind != view::GeomKind::Point {
                                continue;
                            }
                            ui.selectable_value(&mut v.sym.kind, kind, kind.name());
                        }
                    });
                if v.sym.kind != before {
                    // cada visualizador empieza con la paleta que le corresponde
                    if v.sym.kind == SymKind::Unique {
                        v.sym.ramp = crate::symbology::CATEGORICAL;
                    } else if crate::palettes::get(v.sym.ramp).discrete {
                        v.sym.ramp = 0;
                    }
                    if v.sym.kind != SymKind::Single && v.sym.field.is_none() {
                        v.sym.field = if v.sym.kind == SymKind::Unique {
                            (!v.data.fields.is_empty()).then_some(0)
                        } else {
                            numeric.first().copied()
                        };
                    }
                    if v.sym.kind != SymKind::Single && v.fill_alpha < 0.5 {
                        v.fill_alpha = 0.8;
                    }
                    v.sym.reset_classes();
                    classify = true;
                }
                ui.add_enabled_ui(v.sym.kind != SymKind::Single, |ui| {
                    let text = v
                        .sym
                        .field
                        .and_then(|c| v.data.fields.get(c))
                        .map_or("Campo…".to_string(), Clone::clone);
                    egui::ComboBox::from_id_salt("sym_field")
                        .width(150.0)
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            let all: Vec<usize> = if v.sym.kind == SymKind::Unique {
                                (0..v.data.fields.len()).collect()
                            } else {
                                numeric.clone()
                            };
                            for c in all {
                                if ui
                                    .selectable_value(&mut v.sym.field, Some(c), &v.data.fields[c])
                                    .changed()
                                {
                                    v.sym.reset_classes();
                                    classify = true;
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(v.sym.kind == SymKind::Graduated, |ui| {
                        let sym = &mut v.sym;
                        classify |= class_method_controls(ui, "sym", &mut sym.method, &mut sym.sd_step, &mut sym.classes, &mut sym.breaks);
                    });
                });
            });
        });
        ribbon::group(ui, t, "Colores", |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(if v.kind == view::GeomKind::Point {
                        "Color"
                    } else {
                        "Trazo"
                    });
                    crate::colour::button(ui, &mut v.color);
                    if v.kind == view::GeomKind::Polygon {
                        ui.label("Relleno");
                        crate::colour::button(ui, &mut v.fill);
                    }
                });
                let coloured = matches!(v.sym.kind, SymKind::Graduated | SymKind::Unique);
                ui.add_enabled_ui(coloured, |ui| {
                    ui.horizontal(|ui| {
                        let mut repaint = ramp_combo(ui, "sym_ramp", &mut v.sym.ramp, 120.0, v.sym.kind == SymKind::Unique);
                        repaint |= ui.checkbox(&mut v.sym.invert, "Invertir").changed();
                        // en valores únicos, volver a clasificar conservaría los colores de antes
                        if repaint && v.sym.kind == SymKind::Unique {
                            v.sym.recolor();
                        } else {
                            classify |= repaint;
                        }
                    });
                });
                if v.sym.kind == SymKind::Unique && !v.sym.categories.is_empty() {
                    ui.horizontal(|ui| {
                        let n = v.sym.categories.len();
                        let entries = v.sym.entries().len();
                        ui.label(if entries == n {
                            format!("{n} categorías")
                        } else {
                            format!("{n} categorías en {entries} entradas")
                        });
                        if ui.button("Editar…").on_hover_text("Colores, grupos y nombres de la leyenda").clicked() {
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("open_categories"), (k, None::<usize>)));
                        }
                    });
                }
                ui.add_enabled_ui(v.sym.kind == SymKind::Proportional, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Radio");
                        ui.add(crate::numfield::NumField::new(&mut v.sym.size.0).range(1.0..=40.0));
                        ui.label("a");
                        ui.add(crate::numfield::NumField::new(&mut v.sym.size.1).range(1.0..=60.0));
                    });
                });
            });
        });
        ribbon::group(ui, t, "Aspecto", |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Opacidad");
                    percent(opacity, ui);
                });
                if v.kind == view::GeomKind::Point {
                    ui.horizontal(|ui| {
                        ui.label("Tamaño");
                        ui.add(crate::numfield::NumField::new(&mut v.point_size).range(1.0..=40.0));
                    });
                } else {
                    ui.horizontal(|ui| {
                        let polygon = v.kind == view::GeomKind::Polygon;
                        ui.label(if polygon {
                            "Grosor (0 = sin borde)"
                        } else {
                            "Grosor"
                        });
                        ui.add(
                            crate::numfield::NumField::new(&mut v.width)
                                .range(if polygon { 0.0..=12.0 } else { 0.5..=12.0 })
                                .speed(0.1),
                        );
                    });
                }
                if v.kind == view::GeomKind::Polygon {
                    ui.horizontal(|ui| {
                        ui.label("Relleno");
                        percent(&mut v.fill_alpha, ui);
                    });
                }
            });
        });
        ribbon::group(ui, t, "Etiquetas", |ui| {
            ui.vertical(|ui| {
                let text = v
                    .labels
                    .field
                    .and_then(|c| v.data.fields.get(c))
                    .map_or("Sin etiquetas".to_string(), Clone::clone);
                egui::ComboBox::from_id_salt("lab_field")
                    .width(150.0)
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut v.labels.field, None, "Sin etiquetas");
                        for (c, f) in v.data.fields.iter().enumerate() {
                            ui.selectable_value(&mut v.labels.field, Some(c), f);
                        }
                    });
                ui.add_enabled_ui(v.labels.active(), |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            crate::numfield::NumField::new(&mut v.labels.size)
                                .range(7.0..=40.0)
                                .suffix(" pt"),
                        );
                        crate::colour::button(ui, &mut v.labels.color);
                        ui.checkbox(&mut v.labels.halo, "Halo").on_hover_text("Con el tema oscuro el texto va blanco y sin halo");
                    });
                });
                // las reglas: qué texto, qué pasa cuando se pisan y quién gana
                let cfg = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let is_poly = v.kind == view::GeomKind::Polygon;
                let is_line = v.kind == view::GeomKind::Line;
                egui::containers::menu::MenuButton::new("Reglas ▾").config(cfg).ui(ui, |ui| {
                    ui.set_min_width(260.0);
                    ui.label(egui::RichText::new("Texto").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut v.labels.expr)
                            .hint_text("Expresión: \"nombre\" || ' ' || round($area / 10000, 1)")
                            .desired_width(250.0),
                    )
                    .on_hover_text("Si se escribe una expresión, da el texto en lugar del campo elegido");
                    ui.separator();
                    ui.label(egui::RichText::new("Si dos etiquetas se pisan").strong());
                    for o in crate::symbology::Overlap::ALL {
                        ui.radio_value(&mut v.labels.overlap, o, o.label());
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Quién se coloca primero").strong());
                    let order: Vec<(Option<usize>, String)> = std::iter::once((None, "Orden de la capa".to_string()))
                        .chain(v.data.fields.iter().enumerate().map(|(c, f)| (Some(c), format!("Mayor «{f}»"))))
                        .collect();
                    crate::procwin::inline_combo(ui, "lab_prio", &order, &mut v.labels.priority);
                    if is_poly {
                        ui.checkbox(&mut v.labels.largest_first, "Los polígonos más grandes primero");
                        ui.checkbox(&mut v.labels.fit_polygon, "Solo si el texto cabe en el polígono");
                    }
                    if is_line {
                        ui.checkbox(&mut v.labels.follow_line, "Seguir el trazo de la línea");
                    }
                    ui.checkbox(&mut v.labels.unique, "No repetir el mismo texto");
                });
            });
        });
        if classify {
            v.reclassify();
        }
    }

    /// Las herramientas de edición de una capa vectorial, para el panel lateral: secciones de
    /// botones que se ajustan.
    fn vector_edit_tab(&mut self, ui: &mut egui::Ui, t: &Tokens, k: usize) {
        self.active = Some(k);
        let mut toggle: Option<Nav> = None;
        let (has_sel, can_undo, can_redo, dirty, editing) =
            self.active_vec().map_or((false, false, false, false, false), |v| {
                (
                    !v.selected.is_empty(),
                    !v.undo.is_empty(),
                    !v.redo.is_empty(),
                    v.dirty,
                    v.editing,
                )
            });
        let polygons = self.active_vec().is_some_and(|v| v.kind == view::GeomKind::Polygon);
        ribbon::group(ui, t, "Capa", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ribbon::small_button(ui, t, "@pencil", if editing { "Parar edición" } else { "Editar" }, editing).clicked() {
                    self.toggle_editing(k);
                }
                if ribbon::small_button_on(ui, t, "@saveedits", "Guardar cambios", false, dirty).clicked() {
                    self.partial_save(k);
                }
                if ribbon::small_button(ui, t, "@save", "Guardar como…", false).clicked() {
                    self.save_layer(k, true);
                }
                if ribbon::small_button(ui, t, "@newlayer", "Nueva capa", false).clicked() {
                    self.new_layer = Some(layers::NewLayerDlg::default());
                }
            });
        });
        ribbon::group(ui, t, "Edición", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (icon, name, n) in [
                    ("@draw", "Dibujar", Nav::Digitize),
                    ("@vertex", "Vértices", Nav::VecVertex),
                    ("@move", "Mover", Nav::VecMove),
                ] {
                    if ribbon::small_button_on(ui, t, icon, name, editing && self.nav == n, editing).clicked() {
                        toggle = Some(n);
                    }
                }
            });
            let vector_names: Vec<String> = self
                .refs
                .iter()
                .filter(|r| r.visible && matches!(r.kind, RefKind::Vector(_)))
                .map(|r| r.name.clone())
                .collect();
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.vedit.snap_on, "Ajuste")
                    .on_hover_text("Activa o desactiva el ajuste del cursor al digitalizar y mover vértices");
                let cfg = egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new("A qué se ajusta ▾").config(cfg.clone()).ui(ui, |ui| {
                    ui.set_min_width(210.0);
                    ui.label(egui::RichText::new("Se ajusta a").strong());
                    for k in hipso_core::snapping::SnapKind::ALL {
                        let mut on = self.vedit.snap.get(k);
                        let tip = match k {
                            hipso_core::snapping::SnapKind::Vertex => "Los vértices de líneas y polígonos",
                            hipso_core::snapping::SnapKind::Endpoint => "El primer y el último punto de cada línea",
                            hipso_core::snapping::SnapKind::Intersection => "Donde se cruzan dos segmentos, aunque no haya vértice",
                            hipso_core::snapping::SnapKind::Midpoint => "El punto medio de cada segmento",
                            hipso_core::snapping::SnapKind::Centre => "El centroide de un polígono y el punto de media longitud de una línea",
                            hipso_core::snapping::SnapKind::Edge => "Cualquier punto de un borde (solo cuando no hay un punto a tiro)",
                        };
                        if ui.checkbox(&mut on, k.label()).on_hover_text(tip).changed() {
                            self.vedit.snap.set(k, on);
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("A qué capas").strong());
                    ui.radio_value(&mut self.vedit.snap_active_only, false, "Todas las visibles");
                    ui.radio_value(&mut self.vedit.snap_active_only, true, "Solo la capa activa");
                    if !self.vedit.snap_active_only && !vector_names.is_empty() {
                        ui.add_space(2.0);
                        for name in &vector_names {
                            let mut on = !self.vedit.snap_off.contains(name);
                            if ui.checkbox(&mut on, name).changed() {
                                if on {
                                    self.vedit.snap_off.remove(name);
                                } else {
                                    self.vedit.snap_off.insert(name.clone());
                                }
                            }
                        }
                    }
                });
                ui.label("Forma:");
                egui::containers::menu::MenuButton::new(format!("{} ▾", self.vm.shape.label())).ui(ui, |ui| {
                    for s in crate::vecmore::DrawShape::ALL {
                        let tip = match s {
                            crate::vecmore::DrawShape::Free => "Un clic por vértice",
                            crate::vecmore::DrawShape::Rectangle => "Dos clics: esquinas opuestas",
                            crate::vecmore::DrawShape::RotatedRectangle => "Tres clics: un lado y el ancho",
                            crate::vecmore::DrawShape::Circle => "Dos clics: el centro y un punto de la circunferencia",
                        };
                        if ui.selectable_value(&mut self.vm.shape, s, s.label()).on_hover_text(tip).clicked() {
                            self.dig_draft.clear();
                            if s != crate::vecmore::DrawShape::Free && self.nav != Nav::Digitize {
                                toggle = Some(Nav::Digitize);
                            }
                        }
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ribbon::small_button_on(ui, t, "@reshape", "Reformar", self.vm.reshape && self.nav == Nav::Digitize, polygons && editing).clicked() {
                    self.vm.reshape = !self.vm.reshape;
                    if self.vm.reshape && self.nav != Nav::Digitize {
                        toggle = Some(Nav::Digitize);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ribbon::small_button_on(ui, t, "@undo", "Deshacer", false, can_undo).clicked() {
                    self.vec_undo(false);
                }
                if ribbon::small_button_on(ui, t, "@redo", "Rehacer", false, can_redo).clicked() {
                    self.vec_undo(true);
                }
            });
        });
        ribbon::group(ui, t, "Selección", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ribbon::small_button(ui, t, "@selrect", "Seleccionar", self.nav == Nav::VecSelect).clicked() {
                    toggle = Some(Nav::VecSelect);
                }
                if ribbon::small_button(ui, t, "@selall", "Seleccionar todo", false).clicked()
                    && let Some(v) = self.active_vec_mut()
                {
                    v.selected = (0..v.data.features.len()).filter(|&i| v.shows(i)).collect();
                }
                if ribbon::small_button(ui, t, "@invert", "Invertir selección", false).clicked()
                    && let Some(v) = self.active_vec_mut()
                {
                    v.selected = (0..v.data.features.len())
                        .filter(|&i| v.shows(i) && !v.selected.contains(&i))
                        .collect();
                }
                if ribbon::small_button(ui, t, "@deselect", "Limpiar selección", false).clicked() {
                    self.clear_selection();
                }
                if ribbon::small_button(ui, t, "@locsel", "Seleccionar por localización", false).clicked() {
                    self.vm.loc = Some(crate::vecmore::LocDlg {
                        other: None,
                        rel: hipso_core::vecops::Relation::Intersects,
                        mode: 0,
                        msg: String::new(),
                    });
                }
                if ribbon::small_button(ui, t, "@exprsel", "Seleccionar por expresión", false).clicked() {
                    self.vm.expr = Some(crate::vecmore::ExprDlg { expr: String::new(), mode: 0, msg: String::new() });
                }
                if ribbon::small_button_on(ui, t, "@zoomsel", "Zoom a la selección", false, has_sel).clicked()
                    && let Some(b) = self.active_vec().and_then(VecLayer::selection_bounds)
                {
                    self.zoom_to_bounds(b);
                }
            });
        });
        ribbon::group(ui, t, "Geometría y atributos", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ribbon::small_button_on(ui, t, "@merge", "Unir seleccionados", false, has_sel && polygons).clicked() {
                    self.merge_selected();
                }
                if ribbon::small_button_on(ui, t, "@explode", "Separar partes", false, has_sel).clicked() {
                    self.explode_selected();
                }
                if ribbon::small_button_on(ui, t, "@multipart", "Agrupar en multiparte", false, has_sel).clicked() {
                    self.gather_selected();
                }
                if ribbon::small_button_on(ui, t, "@transform", "Transformar selección", false, has_sel).clicked() {
                    self.vm.transform = Some(crate::editmore::TransformDlg::default());
                }
                if ribbon::small_button_on(ui, t, "@copy", "Copiar", false, has_sel).clicked() {
                    self.copy_selected();
                }
                let can_paste = self.vm.clip.is_some();
                if ribbon::small_button_on(ui, t, "@paste", "Pegar", false, can_paste).clicked() {
                    self.paste_into_active();
                }
                if ribbon::small_button_on(ui, t, "@paste", "Pegar como capa", false, can_paste).clicked() {
                    self.paste_as_layer();
                }
                if ribbon::small_button(ui, t, "@topology", "Comprobar topología", self.vm.topo.is_some()).clicked() {
                    self.vm.topo = Some(crate::editmore::TopoDlg::default());
                }
                if ribbon::small_button(ui, t, "@fixtopo", "Reparar topología", self.vm.repair.is_some()).clicked() {
                    self.vm.repair = Some(crate::editmore::RepairDlg::default());
                }
                if ribbon::small_button_on(ui, t, "@trash", "Eliminar seleccionados", false, has_sel).clicked() {
                    self.delete_selected();
                }
                if ribbon::small_button(ui, t, "@table", "Tabla de atributos", self.table_layer == Some(k)).clicked() {
                    self.table_layer = Some(k);
                }
                if ribbon::small_button(ui, t, "@calc", "Calculadora de campos", false).clicked() {
                    self.vm.calc = Some(crate::vecmore::CalcDlg {
                        field: String::new(),
                        expr: String::new(),
                        only_selected: false,
                        msg: String::new(),
                    });
                }
            });
        });
        if let Some(n) = toggle {
            self.toggle_edit_tool(n);
        }
    }

    /// El desplegable de capas de la pestaña Edición, para no tener que ir a «Contenido».
    fn layer_picker(&mut self, ui: &mut egui::Ui) {
        let vectors: Vec<(usize, String)> = self
            .refs
            .iter()
            .enumerate()
            .filter_map(|(k, r)| match &r.kind {
                RefKind::Vector(v) => Some((k, format!("{}{}", r.name, if v.editing { "  (en edición)" } else { "" }))),
                _ => None,
            })
            .collect();
        if vectors.is_empty() {
            return;
        }
        const CLOUDS: &str = "Nubes de puntos";
        let current = match self.sel_layer {
            Some(k) => vectors
                .iter()
                .find(|(j, _)| *j == k)
                .map_or("Elige una capa vectorial".to_string(), |v| v.1.clone()),
            None if !self.clouds.is_empty() => CLOUDS.to_string(),
            None => "Elige una capa vectorial".to_string(),
        };
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.label("Capa");
            egui::ComboBox::from_id_salt("edit_layer")
                .width((ui.available_width() - 8.0).max(120.0))
                .truncate()
                .selected_text(current)
                .show_ui(ui, |ui| {
                    // de arriba abajo, como en «Contenido»
                    for (k, name) in vectors.iter().rev() {
                        if ui.selectable_label(self.sel_layer == Some(*k), name).clicked() {
                            pick = Some(Some(*k));
                        }
                    }
                    if !self.clouds.is_empty() && ui.selectable_label(self.sel_layer.is_none(), CLOUDS).clicked() {
                        pick = Some(None);
                    }
                });
        });
        match pick {
            Some(Some(k)) => {
                self.sel_layers.clear();
                self.pick_layer(k);
            }
            Some(None) => {
                self.sel_layers.clear();
                self.sel_layer = None;
            }
            None => {}
        }
    }

    /// La pestaña Edición del panel lateral: las herramientas de la capa seleccionada en el
    /// contenido (una capa vectorial) o, si no, las de edición de nubes de puntos.
    pub fn edit_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        self.layer_picker(ui);
        let Some(k) = self.sel_layer.filter(|k| *k < self.refs.len()) else {
            // las ediciones de puntos valen para todas las nubes cargadas
            match &self.clouds[..] {
                [] => {}
                [one] => {
                    let name = one.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    ui.label(egui::RichText::new(format!("Edición — {name}")).strong());
                }
                many => {
                    let names: Vec<String> = many.iter().map(|p| p.display().to_string()).collect();
                    ui.label(egui::RichText::new(format!("Edición — {} nubes de puntos", many.len())).strong())
                        .on_hover_text(names.join("\n"));
                }
            }
            self.edit_side(ui, ctx);
            return;
        };
        if !matches!(self.refs[k].kind, RefKind::Vector(_)) {
            ui.label("Las capas ráster y de imagen no tienen herramientas de edición. Elige una capa vectorial, o una nube de puntos, en «Contenido».");
            return;
        }
        ui.label(egui::RichText::new(format!("Edición — {}", self.refs[k].name)).strong());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ribbon::panel_groups(ui, true);
            self.vector_edit_tab(ui, &t, k);
            ribbon::panel_groups(ui, false);
        });
    }

    /// La pestaña Simbología del panel lateral: cómo se dibuja la capa seleccionada.
    pub fn symbology_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        let Some(k) = self.sel_layer.filter(|k| *k < self.refs.len()) else {
            ui.label("Elige una capa vectorial, ráster o de imagen en «Contenido» para ver cómo se dibuja.");
            return;
        };
        ui.label(egui::RichText::new(format!("Simbología — {}", self.refs[k].name)).strong());
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ribbon::panel_groups(ui, true);
            match &self.refs[k].kind {
                RefKind::Vector(_) => self.vector_symbology(ui, &t, k),
                RefKind::Image(_) => self.image_tab(ui, &t, ctx, k),
                RefKind::Raster { .. } => self.grid_tab(ui, &t, ctx, k),
                RefKind::Splat(_) => self.splat_tab(ui, k),
            }
            ribbon::panel_groups(ui, false);
        });
    }

    fn image_tab(&mut self, ui: &mut egui::Ui, t: &Tokens, ctx: &egui::Context, k: usize) {
        let r = &mut self.refs[k];
        let RefLayer {
            opacity,
            kind: RefKind::Image(il),
            name,
            ..
        } = r
        else {
            return;
        };
        let nb = il.work.bands.len();
        let mut changed = false;
        ribbon::group(ui, t, "Bandas", |ui| {
            ui.vertical(|ui| {
                // con nombres de banda, un selector por línea para que se lean enteros
                let named = !il.pyr.band_names.is_empty();
                let pyr = il.pyr.clone();
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    // en pseudocolor solo se pinta una banda
                    let channels: &[&str] = if il.pseudo.is_some() { &["Banda"] } else { &["R", "V", "A"] };
                    for (c, label) in channels.iter().enumerate() {
                        ui.horizontal(|ui| {
                        ui.label(*label);
                        egui::ComboBox::from_id_salt(("band", c))
                            .width(if named { 220.0 } else { 90.0 })
                            .truncate()
                            .selected_text(pyr.band_label(il.bands[c]))
                            .show_ui(ui, |ui| {
                                for b in 0..nb {
                                    changed |= ui
                                        .selectable_value(
                                            &mut il.bands[c],
                                            b,
                                            pyr.band_label(b),
                                        )
                                        .changed();
                                }
                            });
                        });
                    }
                });
            });
        });
        ribbon::group(ui, t, "Pseudocolor", |ui| {
            ui.vertical(|ui| {
                let mut on = il.pseudo.is_some();
                if ui.add_enabled(nb > 1, egui::Checkbox::new(&mut on, "Una sola banda")).changed() {
                    il.pseudo = on.then_some((crate::symbology::GREYS, false));
                    changed = true;
                }
                if let Some((ramp, invert)) = &mut il.pseudo {
                    ui.horizontal(|ui| {
                        changed |= ramp_combo(ui, "img_ramp", ramp, 120.0, false);
                        changed |= ui.checkbox(invert, "Invertir").changed();
                    });
                    ui.label(
                        egui::RichText::new("Pinta la banda elegida con la rampa; el estirado fija los valores de los extremos.")
                            .size(11.0),
                    );
                }
            });
        });
        ribbon::group(ui, t, "Estirado", |ui| {
            ui.vertical(|ui| {
                let before = il.style();
                let was = il.stretch;
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("stretch")
                        .width(160.0)
                        .selected_text(il.stretch.name())
                        .show_ui(ui, |ui| {
                            for s in Stretch::ALL {
                                changed |=
                                    ui.selectable_value(&mut il.stretch, s, s.name()).changed();
                            }
                        });
                    if il.stretch == Stretch::Manual {
                        // la primera vez, se parte de los límites que se estaban mostrando
                        if was != Stretch::Manual {
                            il.manual = [before.lo[0], before.hi[0]];
                        }
                        ui.label("Mín");
                        changed |= ui
                            .add(crate::numfield::NumField::new(&mut il.manual[0]).speed(1.0))
                            .changed();
                        ui.label("Máx");
                        changed |= ui
                            .add(crate::numfield::NumField::new(&mut il.manual[1]).speed(1.0))
                            .changed();
                    }
                });
                ui.add_enabled_ui(il.composite() && il.stretch != Stretch::Equalized, |ui| {
                    changed |= ui
                        .checkbox(&mut il.balance, "Balance de blancos")
                        .on_hover_text("Mueve el blanco de cada canal hasta igualar las tres medias (mundo gris)")
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Brillo");
                    changed |= ui
                        .add(
                            crate::numfield::NumField::new(&mut il.brightness)
                                .range(-0.5..=0.5)
                                .speed(0.01)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.label("Contraste");
                    changed |= ui
                        .add(
                            crate::numfield::NumField::new(&mut il.contrast)
                                .range(0.3..=3.0)
                                .speed(0.01)
                                .fixed_decimals(2),
                        )
                        .changed();
                    ui.label("Gamma");
                    changed |= ui
                        .add(
                            crate::numfield::NumField::new(&mut il.gamma)
                                .range(0.3..=3.0)
                                .speed(0.01)
                                .fixed_decimals(2),
                        )
                        .changed();
                });
                if ribbon::small_button(ui, t, "@clear", "Restablecer", false).clicked() {
                    (il.brightness, il.contrast, il.gamma, il.balance) = (0.0, 1.0, 1.0, false);
                    changed = true;
                }
            });
        });
        ribbon::group(ui, t, "Capa", |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Opacidad");
                    percent(opacity, ui);
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{nb} bandas · {} niveles · {:.2} m/píxel",
                        il.pyr.levels.len(),
                        il.pyr.cell
                    ))
                    .size(11.0),
                );
                ui.label(egui::RichText::new(&*name).weak().size(11.0));
            });
        });
        if changed {
            let n = name.clone();
            il.restyle(ctx, &n);
        }
    }

    fn grid_tab(&mut self, ui: &mut egui::Ui, t: &Tokens, ctx: &egui::Context, k: usize) {
        let r = &mut self.refs[k];
        let RefLayer {
            opacity,
            kind: RefKind::Raster { grid, tex, style, full },
            name,
            path,
            ..
        } = r
        else {
            return;
        };
        // los valores distintos, los extremos y las clases salen de todas las celdas
        let data: &Grid = full.as_deref().unwrap_or(grid);
        let mut changed = false;
        ribbon::group(ui, t, "Representación", |ui| {
            ui.vertical(|ui| {
                let before = style.mode;
                egui::ComboBox::from_id_salt("grid_mode")
                    .width(150.0)
                    .selected_text(style.mode.name())
                    .show_ui(ui, |ui| {
                        for m in GridMode::ALL {
                            changed |= ui.selectable_value(&mut style.mode, m, m.name()).changed();
                        }
                    });
                if style.mode == GridMode::Unique && before != GridMode::Unique {
                    // los colores distintos de la paleta de categorías, y los nombres de la tabla
                    // que las herramientas de aprendizaje automático escriben junto al ráster
                    if style.uniques.is_empty() {
                        style.ramp = crate::symbology::CATEGORICAL;
                        style.collect_uniques(data, &crate::rs::value_names(path));
                    }
                }
                ui.horizontal(|ui| {
                    let ramp_changed = ramp_combo(ui, "grid_ramp", &mut style.ramp, 120.0, style.mode == GridMode::Unique);
                    let invert_changed = ui.checkbox(&mut style.invert, "Invertir").changed();
                    if (ramp_changed || invert_changed) && style.mode == GridMode::Unique {
                        style.recolour_uniques();
                    }
                    changed |= ramp_changed || invert_changed;
                });
            });
        });
        if style.mode == GridMode::Unique {
            ribbon::group(ui, t, "Categorías", |ui| {
                ui.vertical(|ui| {
                    if style.unique_total > crate::rs::MAX_UNIQUES {
                        ui.label(
                            egui::RichText::new(format!(
                                "Hay más de {} valores distintos y solo se listan {}: el resto no se pinta. Para un ráster continuo, usa «Estirar» o «Clasificar».",
                                crate::rs::MAX_UNIQUES,
                                crate::rs::MAX_UNIQUES
                            ))
                            .size(11.0)
                            .color(t.weak),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("Todas").clicked() {
                            style.uniques.iter_mut().for_each(|u| u.visible = true);
                            changed = true;
                        }
                        if ui.small_button("Ninguna").clicked() {
                            style.uniques.iter_mut().for_each(|u| u.visible = false);
                            changed = true;
                        }
                        if ui.small_button("Repartir colores").on_hover_text("Vuelve a dar a cada valor el color de la paleta, en orden").clicked() {
                            style.recolour_uniques();
                            changed = true;
                        }
                        ui.label(egui::RichText::new(format!("{} valores", style.uniques.len())).size(11.0).color(t.weak));
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("grid_uniques")
                        .max_height(150.0)
                        .auto_shrink([true, true])
                        .show(ui, |ui| {
                            for u in style.uniques.iter_mut() {
                                ui.horizontal(|ui| {
                                    changed |= ui.checkbox(&mut u.visible, "").changed();
                                    changed |= crate::colour::button(ui, &mut u.color).changed();
                                    ui.label(if u.value == u.value.trunc() {
                                        format!("{:.0}", u.value)
                                    } else {
                                        format!("{}", u.value)
                                    });
                                    changed |= ui
                                        .add(egui::TextEdit::singleline(&mut u.label).desired_width(120.0).hint_text("nombre"))
                                        .changed();
                                });
                            }
                        });
                });
            });
        }
        ribbon::group(ui, t, "Valores", |ui| {
            ui.add_enabled_ui(style.mode != GridMode::Unique, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Mín");
                    changed |= ui
                        .add(crate::numfield::NumField::new(&mut style.lo).speed(0.05))
                        .changed();
                    ui.label("Máx");
                    changed |= ui
                        .add(crate::numfield::NumField::new(&mut style.hi).speed(0.05))
                        .changed();
                });
                ui.horizontal(|ui| {
                    if ribbon::small_button(ui, t, "@hist", "Percentiles 2–98 %", false).clicked() {
                        (style.lo, style.hi) = hipso_core::raster::stretch(&data.data);
                        changed = true;
                    }
                    if ribbon::small_button(ui, t, "@full", "Mín–máx", false).clicked() {
                        let finite = data.data.iter().copied().filter(|v| v.is_finite());
                        let (lo, hi) = finite.fold((f32::INFINITY, f32::NEG_INFINITY), |a, v| {
                            (a.0.min(v), a.1.max(v))
                        });
                        if lo.is_finite() {
                            (style.lo, style.hi) = (lo, hi);
                            changed = true;
                        }
                    }
                });
                ui.add_enabled_ui(matches!(style.mode, GridMode::Stretch | GridMode::Hillshade), |ui| {
                    let mut on = style.equalize.is_some();
                    if ui
                        .checkbox(&mut on, "Ecualizar")
                        .on_hover_text("Reparte la rampa según el histograma; Mín y Máx dejan de contar")
                        .changed()
                    {
                        style.set_equalize(on, data);
                        changed = true;
                    }
                });
                ui.add_enabled_ui(style.mode == GridMode::Classified, |ui| {
                    ui.horizontal(|ui| {
                        let moved = class_method_controls(
                            ui,
                            "grid",
                            &mut style.method,
                            &mut style.sd_step,
                            &mut style.classes,
                            &mut style.breaks,
                        );
                        if moved {
                            style.reclassify(data);
                            changed = true;
                        }
                    });
                });
            });
            });
        });
        ribbon::group(ui, t, "Relieve", |ui| {
            ui.add_enabled_ui(style.mode == GridMode::Hillshade, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Azimut");
                        changed |= ui
                            .add(
                                crate::numfield::NumField::new(&mut style.azimuth)
                                    .range(0.0..=360.0)
                                    .suffix("°"),
                            )
                            .changed();
                        ui.label("Altura");
                        changed |= ui
                            .add(
                                crate::numfield::NumField::new(&mut style.altitude)
                                    .range(1.0..=90.0)
                                    .suffix("°"),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Exageración");
                        changed |= ui
                            .add(
                                crate::numfield::NumField::new(&mut style.zfactor)
                                    .range(0.1..=20.0)
                                    .speed(0.05),
                            )
                            .changed();
                        ui.label("Color");
                        changed |= percent(&mut style.blend, ui).changed();
                    });
                });
            });
        });
        ribbon::group(ui, t, "Capa", |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Opacidad");
                    percent(opacity, ui);
                });
                ui.label(egui::RichText::new(&*name).weak().size(11.0));
            });
        });
        if changed {
            let st: GridStyle = style.clone();
            *tex = to_texture(
                ctx,
                &format!("ref-{name}"),
                &render_grid(grid, &st),
                crate::GRID_TEXTURE,
            );
        }
    }
}

/// Método de clasificación de una simbología graduada, con su ancho de intervalo o sus límites
/// escritos a mano. Devuelve si hay que volver a clasificar.
pub(crate) fn class_method_controls(
    ui: &mut egui::Ui,
    id: &str,
    method: &mut hipso_core::classify::Method,
    sd_step: &mut f64,
    classes: &mut usize,
    breaks: &mut Vec<f64>,
) -> bool {
    use hipso_core::classify::Method;
    let mut changed = false;
    egui::ComboBox::from_id_salt((id, "method"))
        .width(150.0)
        .selected_text(method.label())
        .show_ui(ui, |ui| {
            for m in Method::ALL {
                if ui.selectable_value(method, m, m.label()).changed() {
                    changed = true;
                }
            }
        });
    match *method {
        Method::StdDev => {
            ui.label("Intervalo (σ)");
            changed |= ui
                .add(crate::numfield::NumField::new(&mut *sd_step).range(0.1..=3.0))
                .changed();
        }
        Method::Manual => {
            let key = egui::Id::new((id, "manual_breaks"));
            let mut text: String = ui.data_mut(|d| d.get_temp(key)).unwrap_or_default();
            let editing = ui.memory(|m| m.focused() == Some(key));
            if !editing {
                text = breaks.iter().map(|b| crate::symbology::fmt_break(*b)).collect::<Vec<_>>().join("; ");
            }
            let r = ui.add(egui::TextEdit::singleline(&mut text).id(key).desired_width(220.0));
            r.on_hover_text("Límites de clase separados por «;», de menor a mayor. El primero y el último son el mínimo y el máximo.");
            if editing {
                let parsed: Vec<f64> = text
                    .split([';', ' '])
                    .filter(|t| !t.is_empty())
                    .filter_map(|t| t.replace(',', ".").parse().ok())
                    .collect();
                if parsed.len() >= 3 && parsed.windows(2).all(|w| w[0] < w[1]) && parsed != *breaks {
                    *breaks = parsed;
                    changed = true;
                }
            }
            ui.data_mut(|d| d.insert_temp(key, text));
        }
        _ => {
            ui.label("Clases");
            if method.sets_own_count() {
                ui.label(format!("{}", breaks.len().saturating_sub(1)));
            } else {
                changed |= ui
                    .add(crate::numfield::NumField::new(classes).range(2..=12))
                    .changed();
            }
        }
    }
    changed
}

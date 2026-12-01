//! Más herramientas para editar capas vectoriales: unir los polígonos seleccionados, dividir y
//! reunir las partes de los elementos, seleccionar por localización, la calculadora de campos y la
//! pregunta que se hace antes de reescribir un GeoPackage con tablas que HIPSO no conserva.

use super::*;
use hipso_core::{fieldcalc, geomops, vecops};
use std::collections::HashSet;

/// Dónde guardar una capa dentro de un GeoPackage que ya existe.
pub struct GpkgTarget {
    pub layer: usize,
    pub path: PathBuf,
    /// Las capas que ya tiene el archivo.
    pub tables: Vec<String>,
    pub name: String,
}

#[derive(Default)]
pub struct CalcDlg {
    pub field: String,
    pub expr: String,
    pub only_selected: bool,
    pub msg: String,
}

pub struct LocDlg {
    /// La capa con la que comparar.
    pub other: Option<usize>,
    pub rel: vecops::Relation,
    /// 0: selección nueva, 1: añadir a ella, 2: quitar de ella.
    pub mode: u8,
    pub msg: String,
}

pub struct ExprDlg {
    pub expr: String,
    /// 0: selección nueva, 1: añadir a ella, 2: quitar de ella.
    pub mode: u8,
    pub msg: String,
}

#[derive(Default)]
pub struct State {
    pub calc: Option<CalcDlg>,
    pub expr: Option<ExprDlg>,
    pub loc: Option<LocDlg>,
    /// Una capa que se va a guardar en un GeoPackage existente, a falta del nombre de la tabla.
    pub gpkg_target: Option<GpkgTarget>,
    /// La capa de «Guardar como» y el formato elegido en `layers::SAVE_FORMATS`.
    pub save_as: Option<(usize, usize)>,
    /// Una capa cuyo archivo KML o GML se va a reescribir, a falta de confirmación.
    pub rewrite_loss: Option<usize>,
    /// La ventana de mover, girar y escalar la selección.
    pub transform: Option<crate::editmore::TransformDlg>,
    /// La ventana de la comprobación de topología.
    pub topo: Option<crate::editmore::TopoDlg>,
    /// La ventana de la reparación de topología de la capa activa.
    pub repair: Option<crate::editmore::RepairDlg>,
    /// Los elementos copiados: sus datos y el tipo de geometría.
    pub clip: Option<(view::VectorData, view::GeomKind)>,
    /// Con la herramienta de digitalizar, el trazo reforma el contorno de los polígonos en lugar
    /// de crear uno nuevo.
    pub reshape: bool,
    /// La forma que se digitaliza: libre (vértice a vértice), rectángulo, rectángulo girado o círculo.
    pub shape: DrawShape,
}

/// Qué se dibuja con la herramienta de digitalizar en capas de líneas y de polígonos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawShape {
    /// Un clic por vértice.
    #[default]
    Free,
    /// Dos clics: las esquinas opuestas.
    Rectangle,
    /// Tres clics: los extremos de un lado y un punto que da el ancho.
    RotatedRectangle,
    /// Dos clics: el centro y un punto de la circunferencia.
    Circle,
}

impl DrawShape {
    pub const ALL: [DrawShape; 4] = [
        DrawShape::Free,
        DrawShape::Rectangle,
        DrawShape::RotatedRectangle,
        DrawShape::Circle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DrawShape::Free => "Libre",
            DrawShape::Rectangle => "Rectángulo",
            DrawShape::RotatedRectangle => "Rectángulo girado",
            DrawShape::Circle => "Círculo",
        }
    }

    /// Cuántos clics hacen falta para completar la forma.
    pub fn clicks(self) -> usize {
        match self {
            DrawShape::Free => 0,
            DrawShape::Rectangle | DrawShape::Circle => 2,
            DrawShape::RotatedRectangle => 3,
        }
    }

    /// El anillo cerrado de la forma con los puntos dados (el último puede ser el del cursor).
    pub fn ring(self, pts: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
        use hipso_core::shapes;
        match (self, pts) {
            (DrawShape::Rectangle, [a, b, ..]) if a[0] != b[0] && a[1] != b[1] => Some(shapes::rectangle(*a, *b)),
            (DrawShape::RotatedRectangle, [a, b, c, ..]) => shapes::rotated_rectangle(*a, *b, *c),
            (DrawShape::Circle, [c, p, ..]) => shapes::circle(*c, *p),
            _ => None,
        }
    }
}

impl App {
    /// Une los polígonos seleccionados en uno que toma el lugar y los atributos del primero de
    /// ellos.
    pub fn merge_selected(&mut self) {
        let Some(v) = self.active_vec_mut() else { return };
        if v.kind != view::GeomKind::Polygon {
            self.log("Unir solo vale para capas de polígonos.");
            return;
        }
        let mut idx: Vec<usize> = v.selected.iter().copied().filter(|i| *i < v.data.features.len()).collect();
        idx.sort_unstable();
        if idx.len() < 2 {
            self.log("Selecciona al menos dos polígonos para unirlos.");
            return;
        }
        v.push_undo();
        let sets: Vec<&[Vec<[f64; 2]>]> = idx.iter().map(|&i| v.data.features[i].parts.as_slice()).collect();
        let parts = geomops::merge_parts(&sets);
        v.data.features[idx[0]].parts = parts;
        let rest: HashSet<usize> = idx[1..].iter().copied().collect();
        v.remove_features(&rest);
        v.selected.insert(idx[0]);
        let n = idx.len();
        self.log(format!("{n} polígonos unidos en uno (con los atributos del primero)."));
    }

    /// Divide cada elemento seleccionado que tiene varias partes en un elemento por parte.
    pub fn explode_selected(&mut self) {
        let Some(v) = self.active_vec_mut() else { return };
        let kind = v.kind;
        let any = v
            .selected
            .iter()
            .filter_map(|&i| v.data.features.get(i))
            .any(|f| vecops::split_parts(&f.parts, kind).len() > 1);
        if !any {
            self.log("Ninguno de los elementos seleccionados tiene más de una parte.");
            return;
        }
        v.push_undo();
        let which = v.selected.clone();
        let (n, sel) = vecops::explode(&mut v.data, kind, &which);
        v.rebuild();
        v.selected = sel;
        v.dirty = true;
        v.reclassify();
        self.log(format!("{n} elemento(s) separados en sus partes."));
    }

    /// Reúne los elementos seleccionados en uno que tiene todas sus partes (la geometría no se
    /// une); conserva los atributos del primero.
    pub fn gather_selected(&mut self) {
        let Some(v) = self.active_vec_mut() else { return };
        if v.selected.len() < 2 {
            self.log("Selecciona al menos dos elementos para agruparlos.");
            return;
        }
        v.push_undo();
        let which = v.selected.clone();
        let Some(first) = vecops::gather(&mut v.data, &which) else { return };
        v.rebuild();
        v.selected = [first].into_iter().collect();
        v.dirty = true;
        v.reclassify();
        let n = which.len();
        self.log(format!("{n} elementos agrupados en uno con varias partes."));
    }

    pub fn vecmore_windows(&mut self, ctx: &egui::Context) {
        self.calc_window(ctx);
        self.expr_window(ctx);
        self.loc_window(ctx);
        self.gpkg_target_window(ctx);
        self.save_as_window(ctx);
        self.rewrite_loss_window(ctx);
        self.transform_window(ctx);
        self.topology_window(ctx);
        self.repair_window(ctx);
    }

    fn calc_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.vm.calc.take() else { return };
        let Some((fields, nsel, kind)) = self.active_vec().map(|v| (v.data.fields.clone(), v.selected.len(), v.kind)) else {
            return;
        };
        let weak = self.tokens().weak;
        let (mut open, mut test, mut apply) = (true, false, false);
        egui::Window::new("Calculadora de campos")
            .open(&mut open)
            .collapsible(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Campo");
                    ui.add(egui::TextEdit::singleline(&mut d.field).desired_width(150.0));
                    ui.menu_button("Existentes", |ui| {
                        for f in &fields {
                            if ui.button(f).clicked() {
                                d.field = f.clone();
                                ui.close();
                            }
                        }
                    });
                    ui.label(egui::RichText::new("Si no existe, se crea.").color(weak).size(11.0));
                });
                ui.label("Expresión");
                ui.add(egui::TextEdit::multiline(&mut d.expr).desired_rows(3).desired_width(f32::INFINITY).code_editor());
                ui.horizontal(|ui| {
                    ui.menu_button("Variables", |ui| {
                        for (v, what) in [
                            ("$area", "superficie del polígono"),
                            ("$perimeter", "perímetro del polígono"),
                            ("$length", "longitud de la línea"),
                            ("$x", "coordenada X (centroide)"),
                            ("$y", "coordenada Y (centroide)"),
                            ("$id", "número de fila"),
                            ("$npoints", "número de vértices"),
                        ] {
                            if ui.button(format!("{v}  ·  {what}")).clicked() {
                                d.expr.push_str(v);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Campos", |ui| {
                        for f in &fields {
                            if ui.button(f).clicked() {
                                d.expr.push_str(&format!("\"{f}\""));
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Funciones", |ui| {
                        for f in [
                            "round(x, 2)", "floor(x)", "ceil(x)", "abs(x)", "sqrt(x)", "ln(x)", "log10(x)", "pow(x, y)", "min(a, b)", "max(a, b)",
                            "upper(t)", "lower(t)", "trim(t)", "len(t)", "concat(a, b)", "left(t, n)", "right(t, n)", "substr(t, desde, n)",
                            "replace(t, 'a', 'b')", "if(cond, si, no)", "coalesce(a, b)",
                            "overlay_intersects('capa')", "overlay_within('capa', campo)", "overlay_count('capa')", "overlay_sum('capa', campo)",
                            "overlay_nearest('capa', campo)", "distance_to('capa')", "area_overlap('capa')", "length_inside('capa')",
                            "rel_count('relación')", "rel_sum('relación', campo)", "parent('relación', campo)", "lookup('capa', clave, valor, campo)",
                        ] {
                            if ui.button(f).clicked() {
                                d.expr.push_str(f);
                                ui.close();
                            }
                        }
                    });
                });
                ui.add_enabled(nsel > 0, egui::Checkbox::new(&mut d.only_selected, format!("Solo los {nsel} seleccionados")));
                let units = if kind == view::GeomKind::Polygon { "$area está en las unidades de la capa (m² en un sistema proyectado; 1 ha = 10000 m²)." } else { "Las longitudes están en las unidades de la capa." };
                ui.label(egui::RichText::new(format!("Ejemplos:  $area / 10000   ·   round($length, 1)   ·   \"especie\" || '-' || $id   ·   if(\"n\" > 10, 'alto', 'bajo')\n{units}")).color(weak).size(11.0));
                ui.horizontal(|ui| {
                    test = ui.button("Probar").clicked();
                    apply = ui.add_enabled(!d.expr.trim().is_empty() && !d.field.trim().is_empty(), egui::Button::new("▶ Calcular")).clicked();
                });
                if !d.msg.is_empty() {
                    ui.label(&d.msg);
                }
            });
        if let Some(k) = self.active {
            let only: Option<HashSet<usize>> = self
                .active_vec()
                .and_then(|v| (d.only_selected && !v.selected.is_empty()).then(|| v.selected.clone()));
            // las demás capas y las relaciones están a la vista de la expresión (overlay_*, rel_*…)
            if test {
                d.msg = self
                    .with_expr_env(k, |env, v| {
                        let few: HashSet<usize> = (0..v.data.features.len()).filter(|i| only.as_ref().is_none_or(|s| s.contains(i))).take(3).collect();
                        match fieldcalc::evaluate_in(env, &v.data, v.kind, &d.expr, Some(&few)) {
                            Ok(r) => r.iter().map(|(i, t)| format!("fila {} → {}", i + 1, if t.is_empty() { "(vacío)" } else { t })).collect::<Vec<_>>().join("   ·   "),
                            Err(e) => format!("Error: {e}"),
                        }
                    })
                    .unwrap_or_default();
            }
            if apply {
                let computed = self.with_expr_env(k, |env, v| fieldcalc::compute_in(env, &v.data, v.kind, &d.expr, only.as_ref()));
                match computed {
                    Some(Ok(c)) => {
                        if let Some(v) = self.active_vec_mut() {
                            v.push_undo();
                            match fieldcalc::write(&mut v.data, &d.field, c) {
                                Ok(n) => {
                                    v.dirty = true;
                                    v.reclassify();
                                    d.msg = format!("{n} elementos calculados en «{}».", d.field.trim());
                                }
                                Err(e) => {
                                    v.undo.pop();
                                    d.msg = format!("Error: {e}");
                                }
                            }
                        }
                    }
                    Some(Err(e)) => d.msg = format!("Error: {e}"),
                    None => {}
                }
            }
        }
        if open {
            self.vm.calc = Some(d);
        }
    }

    fn expr_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.vm.expr.take() else { return };
        let Some((fields, kind)) = self.active_vec().map(|v| (v.data.fields.clone(), v.kind)) else {
            return;
        };
        let weak = self.tokens().weak;
        let (mut open, mut go) = (true, false);
        egui::Window::new("Seleccionar por expresión")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label("Se seleccionan los elementos para los que la expresión es verdadera");
                ui.add(egui::TextEdit::multiline(&mut d.expr).desired_rows(3).desired_width(f32::INFINITY).code_editor());
                ui.horizontal(|ui| {
                    ui.menu_button("Campos", |ui| {
                        for f in &fields {
                            if ui.button(f).clicked() {
                                d.expr.push_str(&format!("\"{f}\""));
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Variables", |ui| {
                        for v in ["$area", "$perimeter", "$length", "$x", "$y", "$id", "$npoints"] {
                            if ui.button(v).clicked() {
                                d.expr.push_str(v);
                                ui.close();
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut d.mode, 0, "Selección nueva");
                    ui.radio_value(&mut d.mode, 1, "Añadir a la selección");
                    ui.radio_value(&mut d.mode, 2, "Quitar de la selección");
                });
                let area = if kind == view::GeomKind::Polygon { "   ·   $area > 10000   ·   \"n\" >= 3 and $area < 5000" } else { "" };
                ui.label(egui::RichText::new(format!("Ejemplos:  \"especie\" = 'Pino'   ·   \"n\" > 10 or \"n\" = 0{area}")).color(weak).size(11.0));
                go = ui.add_enabled(!d.expr.trim().is_empty(), egui::Button::new("▶ Seleccionar")).clicked();
                if !d.msg.is_empty() {
                    ui.label(&d.msg);
                }
            });
        if go && let Some(k) = self.active {
            let picked = self.with_expr_env(k, |env, v| fieldcalc::select_in(env, &v.data, v.kind, &d.expr));
            if let (Some(res), Some(v)) = (picked, self.active_vec_mut()) {
            match res {
                Ok(hits) => {
                    d.msg = format!("{} elementos cumplen la expresión.", hits.len());
                    match d.mode {
                        0 => v.selected = hits.into_iter().collect(),
                        1 => v.selected.extend(hits),
                        _ => {
                            for i in hits {
                                v.selected.remove(&i);
                            }
                        }
                    }
                }
                Err(e) => d.msg = format!("Error: {e}"),
            }
            }
        }
        if open {
            self.vm.expr = Some(d);
        }
    }

    fn loc_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.vm.loc.take() else { return };
        let Some(k) = self.active else { return };
        let others: Vec<(usize, String)> = self
            .refs
            .iter()
            .enumerate()
            .filter(|(i, r)| *i != k && matches!(r.kind, RefKind::Vector(_)))
            .map(|(i, r)| (i, r.name.clone()))
            .collect();
        if d.other.is_none_or(|o| !others.iter().any(|x| x.0 == o)) {
            d.other = others.first().map(|x| x.0);
        }
        let (mut open, mut go) = (true, false);
        egui::Window::new("Seleccionar por localización")
            .open(&mut open)
            .collapsible(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                if others.is_empty() {
                    ui.label("Hace falta otra capa vectorial cargada con la que comparar.");
                    return;
                }
                let name_of = |o: Option<usize>| others.iter().find(|x| Some(x.0) == o).map_or(String::new(), |x| x.1.clone());
                ui.label("Elementos de la capa activa que…");
                egui::ComboBox::from_id_salt("loc_rel").selected_text(d.rel.name()).show_ui(ui, |ui| {
                    for r in vecops::Relation::ALL {
                        ui.selectable_value(&mut d.rel, r, r.name());
                    }
                });
                ui.label("…algún elemento de la capa");
                egui::ComboBox::from_id_salt("loc_other").selected_text(name_of(d.other)).show_ui(ui, |ui| {
                    for (i, n) in &others {
                        ui.selectable_value(&mut d.other, Some(*i), n);
                    }
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut d.mode, 0, "Selección nueva");
                    ui.radio_value(&mut d.mode, 1, "Añadir a la selección");
                    ui.radio_value(&mut d.mode, 2, "Quitar de la selección");
                });
                go = ui.button("▶ Seleccionar").clicked();
                if !d.msg.is_empty() {
                    ui.label(&d.msg);
                }
            });
        if go && let Some(o) = d.other {
            let hits = match (&self.refs.get(k).map(|r| &r.kind), &self.refs.get(o).map(|r| &r.kind)) {
                (Some(RefKind::Vector(a)), Some(RefKind::Vector(b))) => {
                    Some(vecops::select_by_location(&a.data, a.kind, &b.data, b.kind, d.rel))
                }
                _ => None,
            };
            if let (Some(hits), Some(v)) = (hits, self.active_vec_mut()) {
                d.msg = format!("{} elementos cumplen la condición.", hits.len());
                match d.mode {
                    0 => v.selected = hits.into_iter().collect(),
                    1 => v.selected.extend(hits),
                    _ => {
                        for i in hits {
                            v.selected.remove(&i);
                        }
                    }
                }
            }
        }
        if open {
            self.vm.loc = Some(d);
        }
    }

    /// La pregunta que se hace antes de reescribir un GeoPackage: el archivo contiene tablas que
    /// HIPSO no conserva (estilos guardados por QGIS, tablas de atributos, teselas).
    fn save_as_window(&mut self, ctx: &egui::Context) {
        let Some((k, mut format)) = self.vm.save_as.take() else { return };
        let Some(name) = self.refs.get(k).map(|r| r.name.clone()) else { return };
        let (mut go, mut cancel) = (false, false);
        egui::Window::new("Guardar la capa como")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Capa «{name}». Formato:"));
                for (i, (label, ext)) in layers::SAVE_FORMATS.iter().enumerate() {
                    ui.radio_value(&mut format, i, format!("{label} (.{ext})"));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    go = ui.button("Elegir archivo…").clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        if go {
            self.save_layer_dialog(k, format);
        } else if cancel {
            if let Some(RefKind::Vector(v)) = self.refs.get_mut(k).map(|r| &mut r.kind) {
                v.stop_pending = false;
            }
        } else {
            self.vm.save_as = Some((k, format));
        }
    }

    fn rewrite_loss_window(&mut self, ctx: &egui::Context) {
        let Some(k) = self.vm.rewrite_loss.take() else { return };
        let Some(name) = self.refs.get(k).map(|r| r.name.clone()) else { return };
        let (mut over, mut other, mut cancel) = (false, false, false);
        egui::Window::new("Reescribir el archivo")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(format!("«{name}» se volverá a escribir solo con lo que tiene la capa: sus geometrías de un mismo tipo y sus atributos. Los estilos, las carpetas, la estructura anidada y los elementos de otro tipo que hubiera en el archivo se pierden."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    over = ui.button("Reescribir").clicked();
                    other = ui.button("Guardar como…").clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        let Some(RefKind::Vector(v)) = self.refs.get_mut(k).map(|r| &mut r.kind) else { return };
        if over {
            v.rewrite_ok = true;
            self.save_layer(k, false);
        } else if other {
            self.save_layer(k, true);
        } else if cancel {
            v.stop_pending = false;
        } else {
            self.vm.rewrite_loss = Some(k);
        }
    }

    fn gpkg_target_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.vm.gpkg_target.take() else { return };
        let (mut go, mut cancel) = (false, false);
        let name = d.name.trim().to_string();
        let replaces = d.tables.iter().find(|t| t.eq_ignore_ascii_case(&name)).cloned();
        let valid = !name.is_empty() && hipso_core::gpkg::safe_name(&name) == name;
        egui::Window::new("Tabla del GeoPackage")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                let file = d.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                ui.label(format!("«{file}» ya existe. No se borra: solo se escribe la tabla que indiques y el resto se queda como está."));
                if !d.tables.is_empty() {
                    ui.add_space(4.0);
                    ui.label("Capas que ya tiene (pulsa una para sustituirla):");
                    ui.horizontal_wrapped(|ui| {
                        for t in &d.tables {
                            if ui.selectable_label(d.name == *t, t).clicked() {
                                d.name = t.clone();
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Tabla");
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(240.0));
                });
                if !valid {
                    ui.label(egui::RichText::new("Usa letras, cifras y «_».").color(Color32::from_rgb(200, 60, 40)));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = match &replaces {
                        Some(t) => format!("Sustituir la tabla «{t}»"),
                        None => "Añadir la tabla".to_string(),
                    };
                    go = ui.add_enabled(valid, egui::Button::new(label)).clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        if go {
            let (mode, table) = match replaces {
                Some(t) => (hipso_core::gpkg::Put::Replace, t),
                None => (hipso_core::gpkg::Put::Add, name),
            };
            self.write_gpkg_table(d.layer, d.path, &table, mode);
        } else if cancel {
            if let Some(RefKind::Vector(v)) = self.refs.get_mut(d.layer).map(|r| &mut r.kind) {
                v.stop_pending = false;
            }
        } else {
            self.vm.gpkg_target = Some(d);
        }
    }
}

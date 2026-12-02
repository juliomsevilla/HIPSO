//! La ventana de consultas: SQL sobre las capas abiertas, estadísticas por grupos, tablas dinámicas y
//! relaciones de uno a muchos entre tablas. Todo trabaja sobre las capas cargadas (sus datos en
//! memoria, con las ediciones sin guardar) y devuelve una tabla que se guarda como CSV o, si trae
//! geometría, se añade al mapa como capa nueva.

use eframe::egui;
use hipso_core::exprenv::{Env, Layer, Link};
use hipso_core::sqltable::{self, STATS, Table};

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Sql,
    Stats,
    Pivot,
    Links,
}

/// El resultado que se enseña: la tabla, o el error de la consulta.
type Outcome = Result<(Table, f64), String>;

pub struct SqlWin {
    pub open: bool,
    pub tab: Tab,
    sql: String,
    result: Option<Outcome>,
    st_layer: usize,
    st_by: Vec<bool>,
    st_values: Vec<bool>,
    st_stats: Vec<bool>,
    pv_layer: usize,
    pv_rows: Vec<bool>,
    pv_col: usize,
    /// 0 = contar elementos; k > 0, el campo k - 1.
    pv_value: usize,
    pv_agg: usize,
    l_name: String,
    l_parent: usize,
    l_pfield: usize,
    l_child: usize,
    l_cfield: usize,
    explore: Option<(usize, usize)>,
}

impl Default for SqlWin {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Sql,
            sql: String::new(),
            result: None,
            st_layer: 0,
            st_by: Vec::new(),
            st_values: Vec::new(),
            st_stats: vec![true, true, true, true, true, false, false, false],
            pv_layer: 0,
            pv_rows: Vec::new(),
            pv_col: 0,
            pv_value: 0,
            pv_agg: 0,
            l_name: String::new(),
            l_parent: 0,
            l_pfield: 0,
            l_child: 0,
            l_cfield: 0,
            explore: None,
        }
    }
}

/// Los agregados de la tabla dinámica.
const AGGS: [(&str, &str); 9] = [
    ("count", "Número"),
    ("sum", "Suma"),
    ("avg", "Media"),
    ("min", "Mínimo"),
    ("max", "Máximo"),
    ("median", "Mediana"),
    ("stddev", "Desviación típica"),
    ("variance", "Varianza"),
    ("group_concat", "Lista de valores"),
];

/// Si el agregado `agg` de la tabla dinámica admite campos que no son numéricos.
fn agg_takes_any_field(agg: usize) -> bool {
    matches!(AGGS[agg].0, "count" | "min" | "max" | "group_concat")
}

/// Una capa vectorial del mapa que se puede consultar.
struct Source {
    /// Su posición en `refs`.
    at: usize,
    name: String,
    fields: Vec<String>,
    numeric: Vec<bool>,
    features: usize,
    kind: &'static str,
}

impl App {
    fn query_sources(&self) -> Vec<Source> {
        self.refs
            .iter()
            .enumerate()
            .filter_map(|(at, r)| match &r.kind {
                RefKind::Vector(v) => Some(Source {
                    at,
                    name: r.name.clone(),
                    fields: v.data.fields.clone(),
                    numeric: (0..v.data.fields.len())
                        .map(|c| matches!(v.data.field_type(c), hipso_core::fieldtype::FieldType::Integer | hipso_core::fieldtype::FieldType::Real))
                        .collect(),
                    features: v.data.features.len(),
                    kind: match v.kind {
                        view::GeomKind::Point => "puntos",
                        view::GeomKind::Line => "líneas",
                        view::GeomKind::Polygon => "polígonos",
                    },
                }),
                _ => None,
            })
            .collect()
    }

    pub fn open_sql_window(&mut self, tab: Tab) {
        self.sqlwin.open = true;
        self.sqlwin.tab = tab;
    }

    /// La conversión a metros de unos datos en el sistema del mapa, cuando este está en grados.
    pub fn view_metric(&self, bounds: [f64; 4]) -> Option<hipso_core::metric::Metric> {
        // con nubes el sistema del mapa es el suyo, que es proyectado
        hipso_core::metric::Metric::new(self.work_crs.filter(|_| self.clouds.is_empty()), bounds)
    }

    /// Ejecuta `f` con las capas vectoriales abiertas y las relaciones como entorno de consulta.
    fn with_query_env<R>(&self, f: impl FnOnce(&Env) -> R) -> R {
        let layers: Vec<Layer> = self
            .refs
            .iter()
            .filter_map(|r| match &r.kind {
                RefKind::Vector(v) => Some(Layer { name: &r.name, data: &v.data, kind: v.kind }),
                _ => None,
            })
            .collect();
        let metric = layers.first().and_then(|l| self.view_metric(l.data.bounds));
        let env = Env::new("", layers, self.links.clone()).with_metric(metric);
        f(&env)
    }

    /// Ejecuta `f` con un entorno para evaluar expresiones en la capa `k`: las demás capas y las
    /// relaciones, a la vista de `overlay_*`, `rel_*` y `lookup`.
    pub fn with_expr_env<R>(&self, k: usize, f: impl FnOnce(&Env, &crate::layers::VecLayer) -> R) -> Option<R> {
        let RefKind::Vector(active) = &self.refs.get(k)?.kind else {
            return None;
        };
        let layers: Vec<Layer> = self
            .refs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .filter_map(|(_, r)| match &r.kind {
                RefKind::Vector(v) => Some(Layer { name: &r.name, data: &v.data, kind: v.kind }),
                _ => None,
            })
            .collect();
        let bounds = match &self.refs[k].kind {
            RefKind::Vector(v) => v.data.bounds,
            _ => [f64::NAN; 4],
        };
        let metric = self.view_metric(bounds);
        let env = Env::new(&self.refs[k].name, layers, self.links.clone()).with_metric(metric);
        Some(f(&env, active))
    }

    fn run_query(&mut self, sql: &str) {
        let started = std::time::Instant::now();
        let r = self.with_query_env(|env| sqltable::run(env, sql));
        self.sqlwin.result = Some(match r {
            Ok(t) => Ok((t, started.elapsed().as_secs_f64())),
            Err(e) => Err(e.to_string()),
        });
    }

    fn add_result_layer(&mut self, name: &str) {
        let Some(Ok((t, _))) = &self.sqlwin.result else { return };
        let (data, kind) = self.with_query_env(|env| t.to_layer(env));
        let Some(kind) = kind else { return };
        let mut layer = crate::layers::VecLayer::new(data, kind);
        layer.dirty = true;
        self.add_ref(
            RefLayer { name: name.to_string(), path: PathBuf::new(), kind: RefKind::Vector(Box::new(layer)), visible: true, opacity: 1.0 },
            false,
        );
        let k = self.refs.len() - 1;
        self.active = Some(k);
        self.sel_layer = Some(k);
        self.log(format!("Resultado de la consulta añadido como capa «{name}»."));
    }

    fn save_result_csv(&mut self) {
        let Some(Ok((t, _))) = &self.sqlwin.result else { return };
        let Some(file) = crate::prefs::dialog().add_filter("CSV", &["csv"]).set_file_name("consulta.csv").save_file() else {
            return;
        };
        let msg = match std::fs::write(&file, t.to_csv()) {
            Ok(()) => format!("Tabla guardada: {}", file.display()),
            Err(e) => format!("No se pudo guardar: {e}"),
        };
        self.log(msg);
    }

    pub fn sql_window(&mut self, ctx: &egui::Context) {
        if !self.sqlwin.open {
            return;
        }
        let sources = self.query_sources();
        let t = self.tokens();
        let mut open = true;
        let (mut run, mut add_layer, mut save_csv): (Option<String>, bool, bool) = (None, false, false);
        let mut remove_link: Option<usize> = None;
        let mut new_link: Option<Link> = None;
        let mut w = std::mem::take(&mut self.sqlwin);
        let title = if w.tab == Tab::Links { "Relaciones" } else { "Consultas" };
        egui::Window::new(title)
            .open(&mut open)
            .default_size([760.0, 560.0])
            .collapsible(false)
            .show(ctx, |ui| {
                // las relaciones tienen su propio botón en el grupo Tabla: no son una consulta
                if w.tab != Tab::Links {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut w.tab, Tab::Sql, "Consulta SQL");
                        ui.selectable_value(&mut w.tab, Tab::Stats, "Estadísticas por grupos");
                        ui.selectable_value(&mut w.tab, Tab::Pivot, "Tabla dinámica");
                    });
                    ui.separator();
                }
                if sources.is_empty() {
                    ui.label("Abre una capa vectorial (shapefile, GeoPackage, GeoJSON…) para consultarla.");
                    return;
                }
                match w.tab {
                    Tab::Sql => {
                        ui.columns(2, |cols| {
                            // a la izquierda la consulta; a la derecha, lo que se puede consultar
                            cols[0].label("Consulta");
                            let r = cols[0].add(
                                egui::TextEdit::multiline(&mut w.sql)
                                    .desired_rows(7)
                                    .desired_width(f32::INFINITY)
                                    .code_editor()
                                    .hint_text("SELECT p.nombre, count(*) AS n\nFROM \"parcelas\" p JOIN \"arboles\" a ON p.id = a.parcela\nGROUP BY p.nombre ORDER BY n DESC"),
                            );
                            let ctrl_enter = r.has_focus() && cols[0].input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
                            cols[0].horizontal(|ui| {
                                if ui.add_enabled(!w.sql.trim().is_empty(), egui::Button::new("▶ Ejecutar")).on_hover_text("Ctrl+Intro").clicked() || (ctrl_enter && !w.sql.trim().is_empty()) {
                                    run = Some(w.sql.clone());
                                }
                            });
                            cols[1].label("Capas abiertas (un clic escribe el nombre)");
                            egui::ScrollArea::vertical().id_salt("sql_layers").max_height(190.0).show(&mut cols[1], |ui| {
                                for s in &sources {
                                    ui.horizontal(|ui| {
                                        if ui.link(&s.name).on_hover_text("Añadir a la consulta").clicked() {
                                            w.sql.push_str(&format!("\"{}\"", s.name));
                                        }
                                        ui.label(egui::RichText::new(format!("{} {}", s.features, s.kind)).color(t.weak).size(11.0));
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add_space(14.0);
                                        for f in &s.fields {
                                            if ui.small_button(f).clicked() {
                                                w.sql.push_str(&format!("\"{f}\""));
                                            }
                                        }
                                    });
                                }
                            });
                        });
                        ui.label(
                            egui::RichText::new("SELECT … FROM \"capa\" [JOIN … ON a.x = b.y] [WHERE …] [GROUP BY …] [HAVING …] [ORDER BY …] [LIMIT n]. Las columnas y condiciones son expresiones: $area, $length, overlay_count('capa'), rel_sum('relación', campo)… Con * o geometry el resultado lleva la geometría y se puede añadir al mapa.")
                                .color(t.weak)
                                .size(11.0),
                        );
                    }
                    Tab::Stats => {
                        w.st_layer = w.st_layer.min(sources.len() - 1);
                        let s = &sources[w.st_layer];
                        w.st_by.resize(s.fields.len(), false);
                        w.st_values.resize(s.fields.len(), false);
                        ui.horizontal(|ui| {
                            ui.label("Capa");
                            egui::ComboBox::from_id_salt("st_layer").selected_text(s.name.clone()).show_ui(ui, |ui| {
                                for (k, o) in sources.iter().enumerate() {
                                    if ui.selectable_value(&mut w.st_layer, k, &o.name).clicked() {
                                        w.st_by.clear();
                                        w.st_values.clear();
                                    }
                                }
                            });
                        });
                        ui.columns(3, |cols| {
                            cols[0].label(egui::RichText::new("Agrupar por").strong());
                            for (c, f) in s.fields.iter().enumerate() {
                                cols[0].checkbox(&mut w.st_by[c], f);
                            }
                            cols[1].label(egui::RichText::new("Resumir (numéricos)").strong());
                            for (c, f) in s.fields.iter().enumerate().filter(|(c, _)| s.numeric[*c]) {
                                cols[1].checkbox(&mut w.st_values[c], f);
                            }
                            cols[2].label(egui::RichText::new("Estadísticas").strong());
                            for (k, (_, name)) in STATS.iter().enumerate() {
                                cols[2].checkbox(&mut w.st_stats[k], *name);
                            }
                        });
                        let any = w.st_values.iter().any(|b| *b) && w.st_stats.iter().any(|b| *b);
                        if ui.add_enabled(any, egui::Button::new("▶ Calcular")).clicked() {
                            let pick = |flags: &[bool]| -> Vec<String> { s.fields.iter().zip(flags).filter(|(_, b)| **b).map(|(f, _)| f.clone()).collect() };
                            let stats: Vec<String> = STATS.iter().zip(&w.st_stats).filter(|(_, b)| **b).map(|(s, _)| s.0.to_string()).collect();
                            let sql = sqltable::stats_sql(&s.name, &pick(&w.st_by), &pick(&w.st_values), &stats);
                            w.sql = sql.clone();
                            run = Some(sql);
                        }
                    }
                    Tab::Pivot => {
                        w.pv_layer = w.pv_layer.min(sources.len() - 1);
                        let s = &sources[w.pv_layer];
                        w.pv_rows.resize(s.fields.len(), false);
                        w.pv_col = w.pv_col.min(s.fields.len().saturating_sub(1));
                        w.pv_value = w.pv_value.min(s.fields.len());
                        ui.horizontal(|ui| {
                            ui.label("Capa");
                            egui::ComboBox::from_id_salt("pv_layer").selected_text(s.name.clone()).show_ui(ui, |ui| {
                                for (k, o) in sources.iter().enumerate() {
                                    if ui.selectable_value(&mut w.pv_layer, k, &o.name).clicked() {
                                        w.pv_rows.clear();
                                        (w.pv_col, w.pv_value) = (0, 0);
                                    }
                                }
                            });
                        });
                        ui.columns(2, |cols| {
                            cols[0].label(egui::RichText::new("Filas").strong());
                            for (c, f) in s.fields.iter().enumerate() {
                                cols[0].checkbox(&mut w.pv_rows[c], f);
                            }
                            cols[1].label(egui::RichText::new("Columnas (un valor por columna)").strong());
                            egui::ComboBox::from_id_salt("pv_col")
                                .selected_text(s.fields.get(w.pv_col).cloned().unwrap_or_default())
                                .show_ui(&mut cols[1], |ui| {
                                    for (c, f) in s.fields.iter().enumerate() {
                                        ui.selectable_value(&mut w.pv_col, c, f);
                                    }
                                });
                            cols[1].add_space(6.0);
                            cols[1].label(egui::RichText::new("Cálculo de cada celda").strong());
                            egui::ComboBox::from_id_salt("pv_agg").selected_text(AGGS[w.pv_agg].1).show_ui(&mut cols[1], |ui| {
                                for (k, (_, name)) in AGGS.iter().enumerate() {
                                    ui.selectable_value(&mut w.pv_agg, k, *name);
                                }
                            });
                            // el campo debe valer para el cálculo elegido: el número admite «todos los
                            // elementos» y cualquier campo; la suma y la media, solo campos numéricos
                            let any = agg_takes_any_field(w.pv_agg);
                            let counts = AGGS[w.pv_agg].0 == "count";
                            let valid = |c: usize| (c == 0 && counts) || (c > 0 && (any || s.numeric[c - 1]));
                            if !valid(w.pv_value) {
                                w.pv_value = if counts { 0 } else { (0..s.fields.len()).find(|c| any || s.numeric[*c]).map_or(0, |c| c + 1) };
                            }
                            cols[1].add_space(4.0);
                            cols[1].label(egui::RichText::new("Campo").strong());
                            egui::ComboBox::from_id_salt("pv_value")
                                .selected_text(if w.pv_value == 0 { "Todos los elementos".to_string() } else { s.fields[w.pv_value - 1].clone() })
                                .show_ui(&mut cols[1], |ui| {
                                    if counts {
                                        ui.selectable_value(&mut w.pv_value, 0, "Todos los elementos");
                                    }
                                    for (c, f) in s.fields.iter().enumerate().filter(|(c, _)| any || s.numeric[*c]) {
                                        ui.selectable_value(&mut w.pv_value, c + 1, f);
                                    }
                                });
                            if !counts && w.pv_value == 0 {
                                cols[1].label(egui::RichText::new("Esta capa no tiene campos numéricos para ese cálculo.").color(t.weak).size(11.0));
                            }
                        });
                        let ready = w.pv_rows.iter().any(|b| *b) && !s.fields.is_empty() && (w.pv_value > 0 || AGGS[w.pv_agg].0 == "count");
                        if ui.add_enabled(ready, egui::Button::new("▶ Calcular")).clicked() {
                            let rows: Vec<String> = s.fields.iter().zip(&w.pv_rows).filter(|(_, b)| **b).map(|(f, _)| f.clone()).collect();
                            let value = (w.pv_value > 0).then(|| s.fields[w.pv_value - 1].clone());
                            let agg = AGGS[w.pv_agg].0;
                            let built = self_data(&self.refs, s.at).map(|d| sqltable::pivot_sql(d, &s.name, &rows, &s.fields[w.pv_col], value.as_deref(), agg));
                            match built {
                                Some(Ok(sql)) => {
                                    w.sql = sql.clone();
                                    run = Some(sql);
                                }
                                Some(Err(e)) => w.result = Some(Err(e.to_string())),
                                None => {}
                            }
                        }
                    }
                    Tab::Links => {
                        ui.label("Una relación de uno a muchos une cada elemento de una capa (el padre) con las filas de otra (los hijos) que tienen su mismo valor en un campo. Sirve en las expresiones: rel_count('nombre'), rel_sum('nombre', campo), parent('nombre', campo), lookup(…).");
                        ui.add_space(4.0);
                        egui::Grid::new("links_grid").num_columns(4).striped(true).show(ui, |ui| {
                            ui.label(egui::RichText::new("Nombre").strong());
                            ui.label(egui::RichText::new("Padre").strong());
                            ui.label(egui::RichText::new("Hijos").strong());
                            ui.label("");
                            ui.end_row();
                            for (k, l) in self.links.iter().enumerate() {
                                ui.label(&l.name);
                                ui.label(format!("{}.{}", l.parent, l.parent_field));
                                ui.label(format!("{}.{}", l.child, l.child_field));
                                ui.horizontal(|ui| {
                                    if ui.small_button("Explorar").clicked() {
                                        w.explore = Some((k, 0));
                                    }
                                    if ui.small_button("×").on_hover_text("Quitar la relación").clicked() {
                                        remove_link = Some(k);
                                    }
                                });
                                ui.end_row();
                            }
                        });
                        ui.separator();
                        ui.label(egui::RichText::new("Nueva relación").strong());
                        w.l_parent = w.l_parent.min(sources.len() - 1);
                        w.l_child = w.l_child.min(sources.len() - 1);
                        let (p, c) = (&sources[w.l_parent], &sources[w.l_child]);
                        w.l_pfield = w.l_pfield.min(p.fields.len().saturating_sub(1));
                        w.l_cfield = w.l_cfield.min(c.fields.len().saturating_sub(1));
                        egui::Grid::new("new_link").num_columns(3).show(ui, |ui| {
                            ui.label("Padre");
                            egui::ComboBox::from_id_salt("l_parent").selected_text(p.name.clone()).show_ui(ui, |ui| {
                                for (k, o) in sources.iter().enumerate() {
                                    ui.selectable_value(&mut w.l_parent, k, &o.name);
                                }
                            });
                            egui::ComboBox::from_id_salt("l_pfield").selected_text(p.fields.get(w.l_pfield).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (k, f) in p.fields.iter().enumerate() {
                                    ui.selectable_value(&mut w.l_pfield, k, f);
                                }
                            });
                            ui.end_row();
                            ui.label("Hijos");
                            egui::ComboBox::from_id_salt("l_child").selected_text(c.name.clone()).show_ui(ui, |ui| {
                                for (k, o) in sources.iter().enumerate() {
                                    ui.selectable_value(&mut w.l_child, k, &o.name);
                                }
                            });
                            egui::ComboBox::from_id_salt("l_cfield").selected_text(c.fields.get(w.l_cfield).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (k, f) in c.fields.iter().enumerate() {
                                    ui.selectable_value(&mut w.l_cfield, k, f);
                                }
                            });
                            ui.end_row();
                            ui.label("Nombre");
                            ui.add(egui::TextEdit::singleline(&mut w.l_name).hint_text("arboles_de_parcela").desired_width(150.0));
                            ui.end_row();
                        });
                        let name = w.l_name.trim().replace(' ', "_");
                        let ok = !name.is_empty() && !p.fields.is_empty() && !c.fields.is_empty() && !self.links.iter().any(|l| l.name.eq_ignore_ascii_case(&name));
                        if ui.add_enabled(ok, egui::Button::new("Crear relación")).clicked() {
                            new_link = Some(Link {
                                name,
                                parent: p.name.clone(),
                                parent_field: p.fields[w.l_pfield].clone(),
                                child: c.name.clone(),
                                child_field: c.fields[w.l_cfield].clone(),
                            });
                        }
                    }
                }
                // el explorador de una relación: las filas hijas de un elemento padre
                if w.tab == Tab::Links
                    && let Some((li, row)) = w.explore
                    && let Some(link) = self.links.get(li)
                {
                    ui.separator();
                    let max = self.with_query_env(|env| {
                        env.layer_index(&link.parent).map_or(0, |i| env.layers[i].data.features.len())
                    });
                    let mut row = row.min(max.saturating_sub(1));
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{}: filas hijas del elemento", link.name)).strong());
                        ui.add(egui::DragValue::new(&mut row).range(0..=max.saturating_sub(1)).custom_formatter(|v, _| format!("{}", v as usize + 1)).speed(0.2));
                        ui.label(format!("de {max}"));
                    });
                    w.explore = Some((li, row));
                    let key = self.with_query_env(|env| {
                        env.layer_index(&link.parent).and_then(|i| {
                            let d = env.layers[i].data;
                            let c = d.fields.iter().position(|f| f.trim().eq_ignore_ascii_case(link.parent_field.trim()))?;
                            d.text.get(row).and_then(|r| r.get(c)).cloned()
                        })
                    });
                    if let Some(key) = key {
                        let sql = format!(
                            "SELECT * FROM \"{}\" WHERE \"{}\" = '{}'",
                            link.child.replace('"', ""),
                            link.child_field.replace('"', ""),
                            key.trim().replace('\'', "''")
                        );
                        let r = self.with_query_env(|env| sqltable::run(env, &sql));
                        match r {
                            Ok(t) => {
                                ui.label(egui::RichText::new(format!("{} filas hijas del valor «{}»", t.rows(), key.trim())).color(t.rows_color()).size(12.0));
                                table_grid(ui, "explore_grid", &t, 200.0);
                            }
                            Err(e) => {
                                ui.label(egui::RichText::new(e.to_string()).color(Color32::from_rgb(220, 90, 80)));
                            }
                        }
                    }
                }
                if matches!(w.tab, Tab::Sql | Tab::Stats | Tab::Pivot) {
                    ui.separator();
                    match &w.result {
                        None => {
                            ui.label(egui::RichText::new("El resultado aparece aquí.").color(t.weak));
                        }
                        Some(Err(e)) => {
                            ui.label(egui::RichText::new(e).color(Color32::from_rgb(220, 90, 80)));
                        }
                        Some(Ok((tab, secs))) => {
                            ui.horizontal(|ui| {
                                ui.label(format!("{} filas · {} columnas · {:.0} ms", tab.rows(), tab.fields.len(), secs * 1000.0));
                                if ui.button("Guardar CSV…").clicked() {
                                    save_csv = true;
                                }
                                if tab.geometry.is_some() && ui.button("Añadir al mapa").clicked() {
                                    add_layer = true;
                                }
                            });
                            table_grid(ui, "result_grid", tab, 260.0);
                        }
                    }
                }
            });
        if !open {
            w.open = false;
        }
        self.sqlwin = w;
        if let Some(k) = remove_link {
            if k < self.links.len() {
                self.links.remove(k);
            }
            self.sqlwin.explore = None;
        }
        if let Some(l) = new_link {
            self.links.push(l);
            self.sqlwin.l_name.clear();
        }
        if let Some(sql) = run {
            self.run_query(&sql);
        }
        if add_layer {
            let name = format!("consulta {}", self.refs.len() + 1);
            self.add_result_layer(&name);
        }
        if save_csv {
            self.save_result_csv();
        }
    }
}

fn self_data(refs: &[RefLayer], at: usize) -> Option<&view::VectorData> {
    match &refs.get(at)?.kind {
        RefKind::Vector(v) => Some(&v.data),
        _ => None,
    }
}

trait RowsColor {
    fn rows_color(&self) -> Color32;
}

impl RowsColor for Table {
    fn rows_color(&self) -> Color32 {
        if self.rows() == 0 { Color32::from_rgb(220, 160, 60) } else { Color32::GRAY }
    }
}

/// Una tabla de resultados con desplazamiento; solo se dibujan las primeras 500 filas.
fn table_grid(ui: &mut egui::Ui, id: &str, t: &Table, max_h: f32) {
    const SHOWN: usize = 500;
    egui::ScrollArea::both().id_salt(id).max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new(id).striped(true).min_col_width(40.0).show(ui, |ui| {
            for f in &t.fields {
                ui.label(egui::RichText::new(f).strong());
            }
            ui.end_row();
            for r in t.text.iter().take(SHOWN) {
                for c in r {
                    ui.label(c);
                }
                ui.end_row();
            }
        });
        if t.rows() > SHOWN {
            ui.label(egui::RichText::new(format!("… y {} filas más (se guardan todas)", t.rows() - SHOWN)).weak());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(name: &str, kind: view::GeomKind, fields: &[&str], rows: &[(&[[f64; 2]], &[&str])]) -> RefLayer {
        let mut d = view::VectorData::default();
        d.fields = fields.iter().map(|f| f.to_string()).collect();
        for (pts, vals) in rows {
            d.features.push(view::Feature { parts: vec![pts.to_vec()] });
            d.text.push(vals.iter().map(|v| v.to_string()).collect());
            d.num.push(vals.iter().map(|v| v.parse().unwrap_or(f64::NAN)).collect());
        }
        d.points = kind == view::GeomKind::Point;
        d.polygons = kind == view::GeomKind::Polygon;
        RefLayer {
            name: name.into(),
            path: PathBuf::new(),
            kind: RefKind::Vector(Box::new(crate::layers::VecLayer::new(d, kind))),
            visible: true,
            opacity: 1.0,
        }
    }

    fn app() -> App {
        let sq = |x: f64| [[x, 0.0], [x, 10.0], [x + 10.0, 10.0], [x + 10.0, 0.0], [x, 0.0]];
        let mut app = App::default();
        app.refs.push(layer("parcelas", view::GeomKind::Polygon, &["id", "dueño"], &[(&sq(0.0), &["1", "Ana"]), (&sq(10.0), &["2", "Beto"])]));
        app.refs.push(layer(
            "arboles",
            view::GeomKind::Point,
            &["parcela", "altura"],
            &[(&[[2.0, 2.0]], &["1", "8"]), (&[[5.0, 5.0]], &["1", "12"]), (&[[12.0, 3.0]], &["2", "20"])],
        ));
        app.links.push(Link { name: "r".into(), parent: "parcelas".into(), parent_field: "id".into(), child: "arboles".into(), child_field: "parcela".into() });
        app
    }

    #[test]
    fn the_window_runs_queries_over_the_open_layers_and_adds_the_result_as_a_layer() {
        let mut app = app();
        app.run_query("SELECT p.dueño, sum(a.altura) AS total FROM parcelas p JOIN arboles a ON p.id = a.parcela GROUP BY p.dueño ORDER BY p.dueño");
        let failed = app.sqlwin.result.as_ref().map(|r| r.as_ref().err().cloned());
        let table = app.sqlwin.result.as_ref().and_then(|r| r.as_ref().ok()).map(|(t, _)| t.text.clone());
        assert_eq!(table, Some(vec![vec!["Ana".to_string(), "20".into()], vec!["Beto".into(), "20".into()]]), "la consulta falló: {failed:?}");
        app.run_query("SELECT *, overlay_count('arboles') AS n FROM parcelas WHERE overlay_count('arboles') > 1");
        app.add_result_layer("resultado");
        let got = app.refs.last().and_then(|r| match &r.kind {
            RefKind::Vector(v) => Some((r.name.clone(), v.kind, v.data.features.len(), v.data.fields.clone())),
            _ => None,
        });
        assert_eq!(got, Some(("resultado".to_string(), view::GeomKind::Polygon, 1, vec!["id".to_string(), "dueño".into(), "n".into()])));
        app.run_query("SELECT x FROM nada");
        assert!(matches!(&app.sqlwin.result, Some(Err(e)) if e.contains("no hay una capa")));
    }

    #[test]
    fn expressions_of_the_calculator_see_the_other_layers_and_the_relations() {
        let app = app();
        let got = app.with_expr_env(0, |env, v| {
            hipso_core::fieldcalc::evaluate_in(env, &v.data, v.kind, "rel_sum('r', altura) + overlay_count('arboles') * 100", None).map(|r| r.into_iter().map(|x| x.1).collect::<Vec<_>>())
        });
        assert_eq!(got.and_then(Result::ok), Some(vec!["220".to_string(), "120".to_string()]));
    }
}

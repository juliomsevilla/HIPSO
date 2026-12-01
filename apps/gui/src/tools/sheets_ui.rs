//! Las herramientas que trabajan hoja a hoja (clasificar, MDT, CHM, métricas), la herramienta de
//! sistema de coordenadas y la de parcelas. Cada nube cargada es una hoja: se procesa por sí sola y
//! recibe su propio resultado; un mosaico de los resultados se hace solo cuando se pide.

use std::collections::HashMap;

use super::*;
use hipso_core::las::Reader;
use hipso_core::ops::{CrsSource, assign_projection};
use hipso_core::plots::{PlotShape, Sampling};
use hipso_core::sheets;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlotSource {
    File,
    Generate,
    Aois,
}

pub struct State {
    pub dtm_smooth: f64,
    pub dtm_smoothing: Smoothing,
    pub mosaic_dtm: bool,
    /// Metros dentro de los cuales se usan hojas vecinas como contexto (0: cada hoja sola).
    pub neighbors: f64,
    /// Shapefile de líneas de ruptura para el MDT (vacío: ninguno).
    pub dtm_breaklines: String,
    pub chm_smooth: f64,
    pub chm_smoothing: Smoothing,
    pub mosaic_chm: bool,
    /// 0 TIN, 1 más alto por celda, 2 IDW, 3 sin picos (el último solo con un MDT).
    pub surf_method: usize,
    /// Resta el MDT (un CHM) o conserva las elevaciones absolutas (un MDS).
    pub surf_dtm: bool,
    pub crs_from_file: bool,
    pub crs_file: String,
    pub crs_epsg: String,
    pub crs_replace: bool,
    // plots
    pub source: PlotSource,
    pub square: bool,
    pub radius: f64,
    pub side: f64,
    pub name_field: String,
    pub radius_field: String,
    pub side_x_field: String,
    pub side_y_field: String,
    pub where_: String,
    pub file: String,
    pub systematic: bool,
    pub count: usize,
    pub min_dist: f64,
    pub seed: u64,
    pub dx: f64,
    pub dy: f64,
    pub limit: String,
    /// 0: sin nubes, 1: una por parcela, 2: una con todas las parcelas.
    pub clouds: u8,
    pub vector: bool,
    pub exclusive: bool,
    /// Divide los elementos de varias partes en una unidad por parte.
    pub split_parts: bool,
    /// Métricas que escribir; todas cuando `metrics_all`.
    pub metrics_all: bool,
    pub metrics_pick: Vec<String>,
    pub metrics_find: String,
    /// El usuario pulsó Detener en una ventana de herramienta.
    pub stop: bool,
    pub sel_note: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dtm_smooth: 0.0,
            dtm_smoothing: Smoothing::Mean,
            mosaic_dtm: false,
            neighbors: 0.0,
            dtm_breaklines: String::new(),
            chm_smooth: 0.0,
            chm_smoothing: Smoothing::Mean,
            mosaic_chm: false,
            surf_method: 0,
            surf_dtm: true,
            crs_from_file: true,
            crs_file: String::new(),
            crs_epsg: String::new(),
            crs_replace: false,
            source: PlotSource::File,
            square: false,
            radius: 11.28,
            side: 20.0,
            name_field: String::new(),
            radius_field: String::new(),
            side_x_field: String::new(),
            side_y_field: String::new(),
            where_: String::new(),
            file: String::new(),
            systematic: false,
            count: 10,
            min_dist: 0.0,
            seed: 1,
            dx: 100.0,
            dy: 100.0,
            limit: String::new(),
            clouds: 0,
            vector: true,
            exclusive: false,
            split_parts: false,
            metrics_all: true,
            metrics_pick: Vec::new(),
            metrics_find: String::new(),
            stop: false,
            sel_note: None,
        }
    }
}

/// Los archivos que pertenecen a un resultado: los acompañantes de un shapefile, la lista de campos
/// de una tabla de métricas.
pub fn related(p: &Path) -> Vec<PathBuf> {
    let mut v = vec![p.to_path_buf()];
    let stem = paths::stem(p);
    for ext in ["dbf", "shx", "prj", "cpg", "csv", "gpkg"] {
        v.push(paths::swap_ext(p, ext));
    }
    v.push(p.with_file_name(format!("{stem}_campos.txt")));
    v.push(paths::swap_ext(p, "tmp.csv"));
    for suffix in ["intensity", "strata"] {
        for ext in ["gpkg", "shp", "dbf", "shx", "prj", "csv"] {
            v.push(p.with_file_name(format!("{stem}_{suffix}.{ext}")));
        }
        v.push(p.with_file_name(format!("{stem}_{suffix}_campos.txt")));
    }
    v
}

fn lines_of(inputs: &[PathBuf]) -> String {
    format!(
        "{} hoja(s) cargada(s): cada una se procesa por separado y tiene su propio resultado",
        inputs.len()
    )
}

impl Tools {
    pub(super) fn sheet_note(
        &self,
        ui: &mut egui::Ui,
        t: &Tokens,
        inputs: &[PathBuf],
        tag: &str,
        ext: &str,
    ) {
        ui.label(
            egui::RichText::new(lines_of(inputs))
                .color(t.weak)
                .size(11.0),
        );
        if let Some(f) = inputs.first() {
            let out = paths::product(f, tag, ext);
            let name = out
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            ui.label(
                egui::RichText::new(format!("Resultado, p. ej.: {name}"))
                    .color(t.weak)
                    .size(11.0),
            )
            .on_hover_text(out.display().to_string());
        }
    }

    pub(super) fn smoothing_row(ui: &mut egui::Ui, size: &mut f64, kind: &mut Smoothing) {
        num(ui, "Suavizado (m, 0 = sin suavizar)", size, 0.0..=50.0, 0.1);
        if *size > 0.0 {
            ui.horizontal(|ui| {
                ui.radio_value(kind, Smoothing::Mean, "Media");
                ui.radio_value(kind, Smoothing::Median, "Mediana");
                ui.radio_value(kind, Smoothing::Gaussian, "Gauss");
            });
        }
    }

    /// Solo el método de suelo: un MDT se hace con puntos de suelo, así que sin pasos de ruido ni
    /// de edificios.
    fn ground_only(&mut self, ui: &mut egui::Ui) {
        let names = [
            (
                GroundChoice::Classes,
                "Clase 2 que trae la nube (por defecto)",
            ),
            (GroundChoice::Fusion, "Kraus y Pfeifer (iterativo)"),
            (GroundChoice::Mcc, "MCC (curvatura multiescala)"),
            (GroundChoice::Csf, "CSF (simulación de tela)"),
            (GroundChoice::Pmf, "PMF (morfológico progresivo)"),
            (GroundChoice::Smrf, "SMRF (morfológico simple, Pingel)"),
            (
                GroundChoice::Axelsson,
                "Axelsson (TIN progresivo, ángulo y distancia)",
            ),
        ];
        ui.horizontal(|ui| {
            ui.label("Suelo");
            egui::ComboBox::from_id_salt("Suelo")
                .selected_text(
                    names
                        .iter()
                        .find(|n| n.0 == self.ground)
                        .map_or("", |n| n.1),
                )
                .show_ui(ui, |ui| {
                    for (c, n) in names {
                        ui.selectable_value(&mut self.ground, c, n);
                    }
                });
        });
        ui.label(egui::RichText::new("Otro método vuelve a buscar el suelo solo para este MDT: sirve para probar varios modelos con distinta clasificación. No modifica la nube.").size(11.0));
        match self.ground {
            GroundChoice::Fusion => {
                num(
                    ui,
                    "Celda del filtro",
                    &mut self.gp.filter_cell,
                    0.5..=50.0,
                    0.1,
                );
                let mut it = f64::from(self.gp.iterations);
                num(ui, "Iteraciones", &mut it, 1.0..=50.0, 1.0);
                self.gp.iterations = it as u32;
            }
            GroundChoice::Mcc => {
                num(ui, "Espaciado (s)", &mut self.mcc.spacing, 0.1..=20.0, 0.1);
                num(
                    ui,
                    "Umbral de curvatura (t)",
                    &mut self.mcc.threshold,
                    0.0..=5.0,
                    0.01,
                );
            }
            GroundChoice::Csf => {
                num(
                    ui,
                    "Resolución de la tela",
                    &mut self.csf.resolution,
                    0.1..=10.0,
                    0.1,
                );
                num(ui, "Umbral", &mut self.csf.threshold, 0.05..=5.0, 0.05);
            }
            GroundChoice::Pmf => {
                num(
                    ui,
                    "Ventana máxima",
                    &mut self.pmf.max_window,
                    3.0..=200.0,
                    1.0,
                );
                num(ui, "Pendiente", &mut self.pmf.slope, 0.0..=10.0, 0.1);
            }
            GroundChoice::Smrf => smrf_fields(ui, &mut self.smrf),
            GroundChoice::Axelsson => axelsson_fields(ui, &mut self.ax),
            GroundChoice::Classes => {}
        }
    }

    /// La distancia dentro de la cual se leen las hojas vecinas como contexto, para que los bordes
    /// de una hoja salgan como saldrían de todo el bloque.
    fn neighbors_row(&mut self, ui: &mut egui::Ui, t: &Tokens, inputs: &[PathBuf]) {
        if inputs.len() < 2 {
            return;
        }
        num(
            ui,
            "Hojas vecinas hasta (m, 0 = cada hoja sola)",
            &mut self.s2.neighbors,
            0.0..=500.0,
            5.0,
        );
        ui.label(egui::RichText::new("Sin costura en los bordes: cada hoja se calcula con las que tiene a esa distancia y se queda solo con lo suyo. Cuesta leer también las vecinas.").color(t.weak).size(11.0));
    }

    pub fn classify_form(&mut self, ui: &mut egui::Ui, t: &Tokens, inputs: &[PathBuf]) {
        let tag = format!("clasif{}", self.ground_tag());
        let ext = inputs
            .first()
            .and_then(|p| p.extension())
            .map_or("las".to_string(), |e| e.to_string_lossy().into_owned());
        self.sheet_note(ui, t, inputs, &tag, &ext);
        ui.label(egui::RichText::new("Las hojas no se unen: se clasifica una a una y cada una se escribe en su propio archivo.").color(t.weak).size(11.0));
        self.neighbors_row(ui, t, inputs);
        self.steps_form(ui);
    }

    pub fn dtm_form(&mut self, ui: &mut egui::Ui, t: &Tokens, inputs: &[PathBuf]) {
        let tin = self.surface_tag();
        let tag = format!(
            "mdt_{}m{tin}{}",
            paths::num(self.dtm_cell),
            self.ground_tag()
        );
        self.sheet_note(ui, t, inputs, &tag, "tif");
        num(ui, "Celda", &mut self.dtm_cell, 0.1..=100.0, 0.1);
        ui.horizontal(|ui| {
            ui.label("Método");
            egui::ComboBox::from_id_salt("Método")
                .selected_text(match self.dtm_surface {
                    Surface::Tin => "Triangulación (TIN)",
                    Surface::Mean => "Media por celda",
                    Surface::Idw => "Ponderado por distancia (IDW)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.dtm_surface,
                        Surface::Tin,
                        "Triangulación (TIN): superficie continua, el mejor equilibrio",
                    );
                    ui.selectable_value(
                        &mut self.dtm_surface,
                        Surface::Idw,
                        "Ponderado por distancia (IDW): suave y rápido",
                    );
                    ui.selectable_value(
                        &mut self.dtm_surface,
                        Surface::Mean,
                        "Media por celda: la más rápida, en una sola pasada",
                    );
                });
        });
        self.ground_only(ui);
        Self::smoothing_row(ui, &mut self.s2.dtm_smooth, &mut self.s2.dtm_smoothing);
        ui.horizontal(|ui| {
            ui.label("Líneas de rotura")
                .on_hover_text("Bordes de camino, taludes, cunetas, orillas: el MDT las sigue en lugar de redondearlas. Con cotas (PolylineZ) fijan la altura; sin cotas, toman el suelo más bajo junto a ellas (cauces). Solo con TIN o IDW.");
            ui.add(egui::TextEdit::singleline(&mut self.s2.dtm_breaklines).hint_text("(ninguna)").desired_width(220.0));
            if ui.button("…").clicked()
                && let Some(p) = super::pick_file("Líneas", &["gpkg", "shp", "geojson", "json"])
            {
                self.s2.dtm_breaklines = p.display().to_string();
            }
            crate::procwin::layers_menu(ui, crate::procwin::Layers::Vector, &mut self.s2.dtm_breaklines);
            if !self.s2.dtm_breaklines.is_empty() && ui.small_button("✕").on_hover_text("Sin líneas de rotura").clicked() {
                self.s2.dtm_breaklines.clear();
            }
        });
        if !self.s2.dtm_breaklines.is_empty() && self.dtm_surface == Surface::Mean {
            crate::procwin::note("Las líneas de rotura necesitan TIN o IDW: con «Media por celda» no se pueden usar.");
        }
        self.neighbors_row(ui, t, inputs);
        ui.checkbox(
            &mut self.s2.mosaic_dtm,
            "Hacer además un mosaico con todas las hojas",
        );
    }

    /// Si la herramienta de superficie resta el MDT: se pide y cada hoja tiene uno.
    pub fn surface_with_dtm(&self, inputs: &[PathBuf]) -> bool {
        self.s2.surf_dtm && inputs.iter().all(|p| paths::find_dtm(p).is_some())
    }

    fn surface_name(&self, with_dtm: bool) -> String {
        let name = ["tin", "max", "idw", "pitfree"][self.s2.surf_method.min(3)];
        let sm = if self.s2.chm_smooth > 0.0 {
            format!("_s{}", paths::num(self.s2.chm_smooth))
        } else {
            String::new()
        };
        let cell = paths::num(self.chm_cell);
        if with_dtm {
            format!("chm_{cell}m_{name}{sm}")
        } else {
            format!("mds_{cell}m_{name}{sm}")
        }
    }

    pub fn chm_form(&mut self, ui: &mut egui::Ui, t: &Tokens, inputs: &[PathBuf]) {
        let missing: Vec<String> = inputs
            .iter()
            .filter(|p| paths::find_dtm(p).is_none())
            .map(|p| paths::stem(p))
            .collect();
        ui.checkbox(
            &mut self.s2.surf_dtm,
            "Restar el MDT (altura sobre el suelo, CHM)",
        );
        if self.s2.surf_dtm {
            if missing.is_empty() {
                ui.label(
                    egui::RichText::new("Cada hoja usa el último MDT hecho con ella.")
                        .color(t.weak)
                        .size(11.0),
                );
            } else {
                crate::procwin::note(format!(
                        "Sin MDT: {}. Se hará el MDS (elevación absoluta); genera antes el MDT para obtener el CHM.",
                        missing.join(", ")
                    ),
                );
            }
        }
        let with_dtm = self.surface_with_dtm(inputs);
        if !with_dtm && self.s2.surf_method == 3 {
            self.s2.surf_method = 0;
        }
        let tag = self.surface_name(with_dtm);
        self.sheet_note(ui, t, inputs, &tag, "tif");
        num(ui, "Celda", &mut self.chm_cell, 0.1..=100.0, 0.1);
        let names = [
            "Triangulación (TIN) de los puntos más altos: superficie continua",
            "Máximo por celda: el más rápido, en una sola pasada",
            "Ponderado por distancia (IDW) de los puntos más altos",
            "Sin huecos (pit-free, Khosravipour et al. 2014)",
        ];
        ui.horizontal(|ui| {
            ui.label("Método");
            egui::ComboBox::from_id_salt("Método")
                .selected_text(names[self.s2.surf_method.min(3)])
                .show_ui(ui, |ui| {
                    for (k, n) in names.iter().enumerate() {
                        if k == 3 && !with_dtm {
                            ui.add_enabled(false, egui::Button::selectable(false, *n))
                            .on_disabled_hover_text(
                                "El pit-free trabaja con alturas sobre el suelo: necesita el MDT.",
                            );
                        } else {
                            ui.selectable_value(&mut self.s2.surf_method, k, *n);
                        }
                    }
                });
        });
        match self.s2.surf_method {
            1 => {
                ui.checkbox(&mut self.fill, "Rellenar celdas vacías");
            }
            3 => num(ui, "Arista máxima", &mut self.max_edge, 0.1..=20.0, 0.1),
            _ => {}
        }
        Self::smoothing_row(ui, &mut self.s2.chm_smooth, &mut self.s2.chm_smoothing);
        self.neighbors_row(ui, t, inputs);
        ui.checkbox(
            &mut self.s2.mosaic_chm,
            "Hacer además un mosaico con todas las hojas",
        );
    }

    pub fn metrics_form(&mut self, ui: &mut egui::Ui, t: &Tokens, inputs: &[PathBuf]) {
        let tag = format!("metricas_{}m", paths::num(self.mp.cell));
        self.sheet_note(
            ui,
            t,
            inputs,
            &tag,
            if self.fmt_vector { paths::vector_ext() } else { "csv" },
        );
        let missing: Vec<String> = inputs
            .iter()
            .filter(|p| paths::find_dtm(p).is_none())
            .map(|p| paths::stem(p))
            .collect();
        if !missing.is_empty() {
            crate::procwin::note(format!(
                    "Sin MDT: {}. Genera antes el MDT de esas hojas.",
                    missing.join(", ")
                ),
            );
        }
        ui.horizontal(|ui| {
            ui.label("Formato de salida");
            ui.checkbox(&mut self.metrics_raster, "Ráster multibanda (GeoTIFF)").on_hover_text(
                "Una banda por métrica, con su nombre como descripción de la banda: cada celda es un píxel y cada métrica una variable, listo para un modelo de aprendizaje automático. Hay un ráster por grupo: elevación y, si se piden, intensidad, estratos y estructura.",
            );
            if !self.metrics_raster {
                ui.checkbox(&mut self.fmt_vector, "Vectorial (GeoPackage)");
                ui.checkbox(&mut self.fmt_csv, "CSV").on_hover_text("Más rápido y ligero en procesos muy grandes");
                if !self.fmt_vector && !self.fmt_csv {
                    self.fmt_vector = true;
                }
            }
        });
        num(ui, "Celda", &mut self.mp.cell, 1.0..=1000.0, 0.5);
        num(
            ui,
            "Altura de corte (cobertura)",
            &mut self.mp.heightbreak,
            0.0..=50.0,
            0.1,
        );
        self.neighbors_row(ui, t, inputs);
        ui.checkbox(&mut self.intensity, "Métricas de intensidad (_intensity)");
        ui.checkbox(&mut self.strata, "Métricas por estratos (_strata)");
        let mut structure = self.mp.structure.is_some();
        if ui
            .checkbox(&mut structure, "Métricas de estructura (_estructura)")
            .on_hover_text("Fracción de huecos, índice de área foliar, diversidad de alturas del follaje, complejidad vertical y altura de la base de la copa")
            .changed()
        {
            self.mp.structure = structure.then(hipso_core::metrics::StructureParams::default);
        }
        if let Some(sp) = &mut self.mp.structure {
            ui.horizontal(|ui| {
                ui.label("Capa del perfil");
                ui.add(
                    crate::numfield::NumField::new(&mut sp.layer)
                        .range(0.1..=10.0)
                        .suffix(" m"),
                );
                ui.label("Altura del perfil");
                ui.add(
                    crate::numfield::NumField::new(&mut sp.top)
                        .range(1.0..=200.0)
                        .suffix(" m"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Hueco bajo");
                ui.add(
                    crate::numfield::NumField::new(&mut sp.gap_height)
                        .range(0.0..=10.0)
                        .suffix(" m"),
                );
                ui.label("Extinción k");
                ui.add(crate::numfield::NumField::new(&mut sp.k).range(0.05..=2.0));
            });
            ui.horizontal(|ui| {
                ui.label("Base de copa sobre");
                ui.add(
                    crate::numfield::NumField::new(&mut sp.cbh_floor)
                        .range(0.0..=50.0)
                        .suffix(" m"),
                );
                ui.label("proporción");
                ui.add(crate::numfield::NumField::new(&mut sp.cbh_share).range(0.01..=1.0));
            });
        }
        let mut mb = (self.mp.memory >> 20) as f64;
        num(ui, "Memoria máxima (MB)", &mut mb, 16.0..=65536.0, 16.0);
        self.mp.memory = (mb as u64) << 20;
    }

    pub fn crs_form(&mut self, ui: &mut egui::Ui, _t: &Tokens, inputs: &[PathBuf]) {
        for p in inputs {
            let has = Reader::open(p)
                .ok()
                .is_some_and(|r| r.header.epsg.is_some() || r.meta.wkt.is_some());
            ui.label(format!(
                "{} {}",
                if has {
                    "✔ con sistema:"
                } else {
                    "✖ sin sistema:"
                },
                paths::stem(p)
            ));
        }
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.s2.crs_from_file, true, "Copiar de otra nube");
            ui.radio_value(&mut self.s2.crs_from_file, false, "Código EPSG");
        });
        if self.s2.crs_from_file {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.s2.crs_file).desired_width(360.0));
                if ui.button("…").clicked()
                    && let Some(p) = pick_file("Nube", &["las", "laz"])
                {
                    self.s2.crs_file = p.display().to_string();
                }
                crate::procwin::layers_menu(ui, crate::procwin::Layers::Cloud, &mut self.s2.crs_file);
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("EPSG");
                ui.add(
                    egui::TextEdit::singleline(&mut self.s2.crs_epsg)
                        .hint_text("25830")
                        .desired_width(80.0),
                );
            });
        }
        ui.checkbox(
            &mut self.s2.crs_replace,
            "Reemplazar también el de las nubes que ya lo tienen",
        );
    }

    // ------------------------------------------------------------------------ plots

    pub fn plots_form(&mut self, ui: &mut egui::Ui, t: &Tokens, aois: &[Aoi]) {
        let weak = |s: &str| egui::RichText::new(s.to_string()).color(t.weak).size(11.0);
        ui.label(egui::RichText::new("1 · De dónde salen las unidades de muestreo").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.s2.source, PlotSource::File, "Archivo vectorial");
            ui.radio_value(
                &mut self.s2.source,
                PlotSource::Generate,
                "Generarlas (muestreo)",
            );
            ui.radio_value(
                &mut self.s2.source,
                PlotSource::Aois,
                format!("AOI dibujadas ({})", aois.len()),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Forma");
            ui.radio_value(&mut self.s2.square, false, "Circular");
            ui.radio_value(&mut self.s2.square, true, "Cuadrada / rectangular");
        });
        match self.s2.source {
            PlotSource::File => {
                ui.horizontal(|ui| {
                    ui.label("Archivo");
                    ui.add(egui::TextEdit::singleline(&mut self.s2.file).desired_width(330.0));
                    if ui.button("…").clicked()
                        && let Some(p) = pick_file(
                            "Unidades de muestreo",
                            &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "csv", "txt"],
                        )
                    {
                        self.s2.file = p.display().to_string();
                    }
                    crate::procwin::layers_menu(ui, crate::procwin::Layers::Vector, &mut self.s2.file);
                });
                ui.label(weak("Polígonos (se usan tal cual) o puntos con el centro de cada unidad de muestreo (la forma y el tamaño se dan abajo)."));
                ui.horizontal(|ui| {
                    ui.label("Campo con el número de unidad de muestreo");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.s2.name_field).desired_width(110.0),
                    );
                });
                if self.s2.square {
                    ui.horizontal(|ui| {
                        ui.label("Campo con el lado X (m)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.s2.side_x_field)
                                .desired_width(90.0),
                        );
                        ui.label("lado Y (m)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.s2.side_y_field)
                                .desired_width(90.0),
                        );
                    });
                    num(ui, "o lado fijo (m)", &mut self.s2.side, 0.5..=1000.0, 0.5);
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Campo con el radio (m)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.s2.radius_field)
                                .desired_width(110.0),
                        );
                    });
                    num(
                        ui,
                        "o radio fijo (m)",
                        &mut self.s2.radius,
                        0.5..=500.0,
                        0.5,
                    );
                }
                ui.horizontal(|ui| {
                    ui.label("Solo las unidades de muestreo con CAMPO=VALOR");
                    ui.add(egui::TextEdit::singleline(&mut self.s2.where_).desired_width(110.0));
                });
                ui.checkbox(
                    &mut self.s2.split_parts,
                    "Partir las multipartes: una unidad de muestreo por cada parte (nombre_p1, nombre_p2…)",
                );
            }
            PlotSource::Generate => {
                if self.s2.square {
                    num(ui, "Lado (m)", &mut self.s2.side, 0.5..=1000.0, 0.5);
                } else {
                    num(ui, "Radio (m)", &mut self.s2.radius, 0.5..=500.0, 0.5);
                }
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.s2.systematic, false, "Aleatorio");
                    ui.radio_value(&mut self.s2.systematic, true, "Sistemático (malla regular)");
                });
                if self.s2.systematic {
                    num(
                        ui,
                        "Separación en X (m)",
                        &mut self.s2.dx,
                        1.0..=100000.0,
                        1.0,
                    );
                    num(
                        ui,
                        "Separación en Y (m)",
                        &mut self.s2.dy,
                        1.0..=100000.0,
                        1.0,
                    );
                } else {
                    let mut c = self.s2.count as f64;
                    num(
                        ui,
                        "Número de unidades de muestreo",
                        &mut c,
                        1.0..=100000.0,
                        1.0,
                    );
                    self.s2.count = c as usize;
                    num(
                        ui,
                        "Distancia mínima entre centros (m, 0 = el doble del tamaño)",
                        &mut self.s2.min_dist,
                        0.0..=100000.0,
                        1.0,
                    );
                    let mut s = self.s2.seed as f64;
                    num(
                        ui,
                        "Semilla (la misma semilla da las mismas unidades de muestreo)",
                        &mut s,
                        0.0..=1e9,
                        1.0,
                    );
                    self.s2.seed = s as u64;
                }
                ui.horizontal(|ui| {
                    ui.label("Limitar a los polígonos de");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.s2.limit)
                            .hint_text("unidades.gpkg (opcional)")
                            .desired_width(220.0),
                    );
                    if ui.button("…").clicked()
                        && let Some(p) = pick_file("Polígonos", &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml"])
                    {
                        self.s2.limit = p.display().to_string();
                    }
                    crate::procwin::layers_menu(ui, crate::procwin::Layers::Vector, &mut self.s2.limit);
                });
                ui.label(weak(
                    "La ubicación de las unidades de muestreo generadas se guarda como capa vectorial.",
                ));
            }
            PlotSource::Aois => {
                for a in aois {
                    ui.label(format!("• {} ({} vértices)", a.name, a.points.len()));
                }
                if aois.is_empty() {
                    ui.label("Dibuja polígonos con la herramienta AOI (pestaña Inicio).");
                }
            }
        }
        ui.separator();
        ui.label(egui::RichText::new("2 · Qué se obtiene").strong());
        ui.checkbox(
            &mut self.s2.vector,
            "Capa vectorial con las unidades de muestreo y sus métricas",
        );
        if self.s2.vector {
            self.formats_row(ui);
            self.metrics_picker(ui);
        }
        ui.horizontal(|ui| {
            ui.label("Nubes recortadas");
            ui.radio_value(&mut self.s2.clouds, 0, "ninguna");
            ui.radio_value(&mut self.s2.clouds, 1, "una por unidad de muestreo");
            ui.radio_value(&mut self.s2.clouds, 2, "una con todas");
        });
        crate::collapsing("Filtros y opciones").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Clases");
                ui.add(
                    egui::TextEdit::singleline(&mut self.clip_class)
                        .hint_text("2,5  o  ~7,18")
                        .desired_width(90.0),
                );
                ui.label("Retornos");
                ui.add(
                    egui::TextEdit::singleline(&mut self.clip_returns)
                        .hint_text("A, F, L, 1,2")
                        .desired_width(90.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Z mín");
                ui.add(egui::TextEdit::singleline(&mut self.clip_zmin).desired_width(60.0));
                ui.label("Z máx");
                ui.add(egui::TextEdit::singleline(&mut self.clip_zmax).desired_width(60.0));
            });
            ui.checkbox(
                &mut self.clip_normalise,
                "Alturas sobre el suelo: cada nube menos su MDT (recomendado)",
            );
            ui.label(
                egui::RichText::new(
                    "Marcada, las unidades de muestreo y sus métricas salen con alturas normalizadas y hace falta el MDT de cada nube. Desmárcala para trabajar con las cotas originales.",
                )
                .size(11.0)
                .weak(),
            );
            ui.label("Puntos en el solape de dos unidades de muestreo:");
            ui.radio_value(
                &mut self.s2.exclusive,
                false,
                "se cuentan en todas las unidades de muestreo que los contienen",
            );
            ui.radio_value(
                &mut self.s2.exclusive,
                true,
                "se asignan solo a la primera unidad de muestreo que los contiene (la primera del archivo)",
            );
        });
    }

    /// Qué métricas de cada unidad de muestreo se escriben: todas o las marcadas.
    fn metrics_picker(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.s2;
        crate::collapsing(if s.metrics_all {
            "Métricas: todas".to_string()
        } else {
            format!("Métricas: {} elegidas", s.metrics_pick.len())
        })
        .id_salt("metrics_picker")
        .show(ui, |ui| {
            ui.checkbox(&mut s.metrics_all, "Todas las métricas");
            if s.metrics_all {
                return;
            }
            let names = hipso_core::metrics::sample_header(2.0);
            ui.horizontal(|ui| {
                ui.label("Buscar");
                ui.add(egui::TextEdit::singleline(&mut s.metrics_find).desired_width(140.0));
                if ui.button("Marcar las visibles").clicked() {
                    let f = s.metrics_find.to_lowercase();
                    for n in names.iter().filter(|n| n.to_lowercase().contains(&f)) {
                        if !s.metrics_pick.contains(n) {
                            s.metrics_pick.push(n.clone());
                        }
                    }
                }
                if ui.button("Quitar todas").clicked() {
                    s.metrics_pick.clear();
                }
            });
            let f = s.metrics_find.to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .id_salt("metrics_picker_list")
                .show(ui, |ui| {
                    for n in names.iter().filter(|n| n.to_lowercase().contains(&f)) {
                        let mut on = s.metrics_pick.contains(n);
                        if ui.checkbox(&mut on, n).changed() {
                            if on {
                                s.metrics_pick.push(n.clone());
                            } else {
                                s.metrics_pick.retain(|m| m != n);
                            }
                        }
                    }
                });
            ui.label(
                egui::RichText::new(
                    "La tabla lleva solo las columnas marcadas, en el orden en que las marcaste; el nombre, el área y la fecha de captura van siempre.",
                )
                .size(11.0)
                .weak(),
            );
        });
    }

    // ------------------------------------------------------------------------ jobs

    pub fn build_sheets(
        &mut self,
        tool: ToolId,
        inputs: &[PathBuf],
        log: &mut Vec<String>,
    ) -> Option<Launch> {
        let first = inputs.first()?.clone();
        let label = tool.title().to_string();
        let ext = first
            .extension()
            .map_or("las".to_string(), |e| e.to_string_lossy().into_owned());
        let names = |tag: &str, ext: &str| -> HashMap<PathBuf, PathBuf> {
            inputs
                .iter()
                .map(|p| (p.clone(), paths::unique(&paths::product(p, tag, ext))))
                .collect()
        };
        let missing: Vec<String> = inputs
            .iter()
            .filter(|p| paths::find_dtm(p).is_none())
            .map(|p| paths::stem(p))
            .collect();
        let need_dtm = |log: &mut Vec<String>| -> bool {
            if missing.is_empty() {
                true
            } else {
                log.push(format!(
                    "Falta el MDT de: {}. Genéralo antes con la herramienta MDT.",
                    missing.join(", ")
                ));
                false
            }
        };
        let dtm_for = |p: &Path| {
            paths::find_dtm(p)
                .ok_or_else(|| hipso_core::Error::Param(format!("no hay MDT de {}", p.display())))
        };
        let inputs_v = inputs.to_vec();
        let neighbors = self.s2.neighbors;
        let (task, show, outputs): (Task, Vec<PathBuf>, Vec<PathBuf>) = match tool {
            ToolId::Classify => {
                let tag = format!("clasif{}", self.ground_tag());
                let outs = names(&tag, &ext);
                let (steps, tiling) = (self.steps(), self.tiling());
                let outputs: Vec<PathBuf> = outs.values().cloned().collect();
                (
                    Box::new(move || {
                        let out_for = |p: &Path| outs.get(p).cloned().unwrap_or_default();
                        sheets::classify_each(&inputs_v, &out_for, &steps, &tiling, neighbors)
                    }),
                    vec![],
                    outputs,
                )
            }
            ToolId::Dtm => {
                let tin = self.surface_tag();
                let sm = if self.s2.dtm_smooth > 0.0 {
                    format!("_s{}", paths::num(self.s2.dtm_smooth))
                } else {
                    String::new()
                };
                let tag = format!(
                    "mdt_{}m{tin}{}{sm}",
                    paths::num(self.dtm_cell),
                    self.ground_tag()
                );
                let outs = names(&tag, "tif");
                let mosaic = (self.s2.mosaic_dtm && inputs.len() > 1).then(|| {
                    paths::unique(&paths::product(&first, &format!("mosaico_{tag}"), "tif"))
                });
                let mut steps = self.steps();
                // un MDT se hace solo con puntos de suelo
                steps.noise = None;
                steps.buildings = None;
                let base = jobs::DtmJob {
                    inputs: Vec::new(),
                    output: PathBuf::new(),
                    cell: self.dtm_cell,
                    surface: self.dtm_surface,
                    steps,
                    tiling: self.tiling(),
                    smooth: self.s2.dtm_smooth,
                    smoothing: self.s2.dtm_smoothing,
                    breaklines: Some(PathBuf::from(self.s2.dtm_breaklines.trim()))
                        .filter(|p| !p.as_os_str().is_empty()),
                };
                let mut outputs: Vec<PathBuf> = outs.values().cloned().collect();
                outputs.extend(mosaic.clone());
                let show = outputs.clone();
                (
                    Box::new(move || {
                        let out_for = |p: &Path| outs.get(p).cloned().unwrap_or_default();
                        sheets::dtm_each(&inputs_v, &base, &out_for, mosaic.as_deref(), neighbors)
                            .map(|r| r.0)
                    }),
                    show,
                    outputs,
                )
            }
            ToolId::Chm => {
                let with_dtm = self.surface_with_dtm(inputs);
                let tag = self.surface_name(with_dtm);
                let outs = names(&tag, "tif");
                let mosaic = (self.s2.mosaic_chm && inputs.len() > 1).then(|| {
                    paths::unique(&paths::product(&first, &format!("mosaico_{tag}"), "tif"))
                });
                let tiling = Tiling {
                    buffer: 5.0,
                    ..self.tiling.clone()
                };
                let (smooth, smoothing) = (self.s2.chm_smooth, self.s2.chm_smoothing);
                let (cell, fill, kind) = (self.chm_cell, self.fill, self.s2.surf_method);
                let max_edge = self.max_edge;
                let mut outputs: Vec<PathBuf> = outs.values().cloned().collect();
                outputs.extend(mosaic.clone());
                let show = outputs.clone();
                let task: Task = if with_dtm {
                    let method = match kind {
                        0 => ChmMethod::Tin,
                        1 => ChmMethod::Max { fill },
                        2 => ChmMethod::Idw,
                        _ => ChmMethod::PitFree(PitFree {
                            max_edge,
                            ..Default::default()
                        }),
                    };
                    let base = jobs::ChmJob {
                        input: PathBuf::new(),
                        dtm: PathBuf::new(),
                        output: PathBuf::new(),
                        cell,
                        method,
                        tiling,
                        smooth,
                        smoothing,
                    };
                    Box::new(move || {
                        let out_for = |p: &Path| outs.get(p).cloned().unwrap_or_default();
                        sheets::chm_each(
                            &inputs_v,
                            &base,
                            &out_for,
                            &dtm_for,
                            mosaic.as_deref(),
                            neighbors,
                        )
                        .map(|r| r.0)
                    })
                } else {
                    let base = jobs::DsmJob {
                        input: PathBuf::new(),
                        output: PathBuf::new(),
                        cell,
                        method: [
                            jobs::DsmMethod::Tin,
                            jobs::DsmMethod::Max,
                            jobs::DsmMethod::Idw,
                        ][kind.min(2)],
                        fill,
                        tiling,
                        smooth,
                        smoothing,
                    };
                    Box::new(move || {
                        let out_for = |p: &Path| outs.get(p).cloned().unwrap_or_default();
                        sheets::dsm_each(&inputs_v, &base, &out_for, mosaic.as_deref(), neighbors)
                            .map(|r| r.0)
                    })
                };
                (task, show, outputs)
            }
            ToolId::Metrics => {
                if !need_dtm(log) {
                    return None;
                }
                let tag = format!("metricas_{}m", paths::num(self.mp.cell));
                let raster = self.metrics_raster;
                let formats = self.formats();
                let outs = names(&tag, if raster { "tif" } else { "shp" });
                let base = jobs::MetricsJob {
                    input: PathBuf::new(),
                    dtm: PathBuf::new(),
                    output: PathBuf::new(),
                    params: self.mp.clone(),
                    intensity: self.intensity,
                    strata: self.strata,
                    formats,
                };
                let mut outputs = Vec::new();
                let mut show = Vec::new();
                for o in outs.values() {
                    outputs.push(o.clone());
                    if raster {
                        show.push(o.clone());
                    } else if formats.vector {
                        show.push(paths::vector_path(o));
                        for (on, suffix) in [
                            (self.intensity, "intensity"),
                            (self.strata, "strata"),
                            (self.mp.structure.is_some(), "estructura"),
                        ] {
                            if on {
                                show.push(
                                    o.with_file_name(format!("{}_{suffix}.{}", paths::stem(o), o.extension().map_or_else(|| paths::vector_ext().into(), |e| e.to_string_lossy()))),
                                );
                            }
                        }
                    }
                }
                (
                    Box::new(move || {
                        let out_for = |p: &Path| outs.get(p).cloned().unwrap_or_default();
                        sheets::metrics_each(&inputs_v, &base, &out_for, &dtm_for, neighbors)
                    }),
                    show,
                    outputs,
                )
            }
            ToolId::Crs => {
                let source = if self.s2.crs_from_file {
                    if !Path::new(self.s2.crs_file.trim()).is_file() {
                        log.push(
                            "Elige la nube de la que copiar el sistema de coordenadas.".into(),
                        );
                        return None;
                    }
                    CrsSource::Cloud(PathBuf::from(self.s2.crs_file.trim()))
                } else {
                    match self.s2.crs_epsg.trim().parse::<u16>() {
                        Ok(c) => CrsSource::Epsg(c),
                        Err(_) => {
                            log.push(
                                "El código EPSG debe ser un número (por ejemplo 25830).".into(),
                            );
                            return None;
                        }
                    }
                };
                let outs = names("crs", &ext);
                let replace = self.s2.crs_replace;
                let outputs: Vec<PathBuf> = outs.values().cloned().collect();
                (
                    Box::new(move || {
                        let mut lines = Vec::new();
                        for p in &inputs_v {
                            hipso_core::check_cancel()?;
                            let has = Reader::open(p)
                                .ok()
                                .is_some_and(|r| r.header.epsg.is_some() || r.meta.wkt.is_some());
                            if has && !replace {
                                lines.push(format!(
                                    "{}: ya tiene sistema de coordenadas, se deja como está",
                                    p.display()
                                ));
                                continue;
                            }
                            let out = outs.get(p).cloned().unwrap_or_default();
                            lines.push(assign_projection(p, &source, &out, replace)?);
                        }
                        Ok(lines.join("\n"))
                    }),
                    vec![],
                    outputs,
                )
            }
            _ => return None,
        };
        Some(Launch {
            label,
            task,
            show,
            outputs,
        })
    }

    /// El trabajo de parcelas: obtiene o genera las parcelas, guarda dónde están y recorta las
    /// nubes.
    pub fn build_clip(
        &mut self,
        inputs: &[PathBuf],
        aois: &[Aoi],
        log: &mut Vec<String>,
    ) -> Option<Launch> {
        use hipso_core::clip::{ClipJob, ClipMode, SampleMetrics};
        let first = inputs.first()?.clone();
        let ext = first
            .extension()
            .map_or("las".to_string(), |e| e.to_string_lossy().into_owned());
        let s = &self.s2;
        let mut show: Vec<PathBuf> = Vec::new();
        let mut outputs: Vec<PathBuf> = Vec::new();
        let regions = match s.source {
            PlotSource::File => {
                if s.file.trim().is_empty() {
                    log.push("Elige el archivo con las unidades de muestreo.".into());
                    return None;
                }
                let opts = vector::ReadOptions {
                    name_field: (!s.name_field.trim().is_empty())
                        .then(|| s.name_field.trim().to_string()),
                    radius: Some(s.radius),
                    radius_field: (!s.radius_field.trim().is_empty())
                        .then(|| s.radius_field.trim().to_string()),
                    square: s.square,
                    side: Some(s.side),
                    side_x_field: (!s.side_x_field.trim().is_empty())
                        .then(|| s.side_x_field.trim().to_string()),
                    side_y_field: (!s.side_y_field.trim().is_empty())
                        .then(|| s.side_y_field.trim().to_string()),
                };
                match vector::read_regions(Path::new(s.file.trim()), &opts) {
                    Ok(mut list) => {
                        if s.split_parts {
                            list = list.iter().flat_map(|r| r.split_parts()).collect();
                        }
                        if let Some((f, v)) = s.where_.split_once('=') {
                            list.retain(|r| {
                                r.attrs.iter().any(|(k, val)| {
                                    k.eq_ignore_ascii_case(f.trim())
                                        && val.eq_ignore_ascii_case(v.trim())
                                })
                            });
                        }
                        list
                    }
                    Err(e) => {
                        log.push(format!("Unidades de muestreo: {e}"));
                        return None;
                    }
                }
            }
            PlotSource::Aois => aois
                .iter()
                .filter(|a| a.points.len() >= 3)
                .map(|a| Region {
                    name: a.name.clone(),
                    shape: Shape2::Polygon(Polygon::new(vec![a.points.clone()])),
                    attrs: vec![],
                })
                .collect(),
            PlotSource::Generate => {
                let mut b = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                for p in inputs {
                    if let Ok(r) = Reader::open(p) {
                        let h = r.header.bounds;
                        b = [
                            b[0].min(h[0]),
                            b[1].min(h[1]),
                            b[2].max(h[3]),
                            b[3].max(h[4]),
                        ];
                    }
                }
                let shape = if s.square {
                    PlotShape::Rect {
                        w: s.side,
                        h: s.side,
                    }
                } else {
                    PlotShape::Circle { radius: s.radius }
                };
                let size = if s.square { s.side } else { 2.0 * s.radius };
                let sampling = if s.systematic {
                    Sampling::Systematic {
                        dx: s.dx,
                        dy: s.dy,
                        random_start: false,
                    }
                } else {
                    Sampling::Random {
                        count: s.count,
                        min_dist: if s.min_dist > 0.0 {
                            s.min_dist
                        } else {
                            2.0 * size
                        },
                    }
                };
                let limit: Option<Vec<Polygon>> = if s.limit.trim().is_empty() {
                    None
                } else {
                    match vector::read_regions(
                        Path::new(s.limit.trim()),
                        &vector::ReadOptions::default(),
                    ) {
                        Ok(l) => Some(
                            l.into_iter()
                                .filter_map(|r| {
                                    if let Shape2::Polygon(p) = r.shape {
                                        Some(p)
                                    } else {
                                        None
                                    }
                                })
                                .collect(),
                        ),
                        Err(e) => {
                            log.push(format!("Polígonos límite: {e}"));
                            return None;
                        }
                    }
                };
                match hipso_core::plots::generate(b, limit.as_deref(), shape, sampling, s.seed) {
                    Ok(plots) => {
                        let layout = paths::unique(&paths::product(&first, "muestras", hipso_core::paths::vector_ext()));
                        let prj = Reader::open(&first)
                            .ok()
                            .and_then(|r| r.header.epsg)
                            .and_then(vector::prj_for_epsg);
                        if let Err(e) =
                            hipso_core::plots::write_layout(&layout, &plots, prj.as_deref())
                        {
                            log.push(format!(
                                "No se pudo guardar la capa de unidades de muestreo: {e}"
                            ));
                            return None;
                        }
                        log.push(format!(
                            "{} unidades de muestreo generadas: {}",
                            plots.len(),
                            layout.display()
                        ));
                        show.push(layout.clone());
                        outputs.push(layout);
                        plots
                    }
                    Err(e) => {
                        log.push(format!("Muestreo: {e}"));
                        return None;
                    }
                }
            }
        };
        if regions.is_empty() {
            log.push("No hay unidades de muestreo.".into());
            return None;
        }
        let classes = match class_mask(&self.clip_class) {
            Ok(c) => c,
            Err(e) => {
                log.push(format!("Clases: {e}"));
                return None;
            }
        };
        let returns = if self.clip_returns.trim().is_empty() {
            ReturnSel::all()
        } else {
            match ReturnSel::parse(&self.clip_returns) {
                Ok(r) => r,
                Err(e) => {
                    log.push(format!("Retornos: {e}"));
                    return None;
                }
            }
        };
        if !self.s2.vector && self.s2.clouds == 0 {
            log.push(
                "Elige qué quieres obtener: la capa de unidades de muestreo, nubes recortadas, o ambas.".into(),
            );
            return None;
        }
        let (mode, tag) = match self.s2.clouds {
            1 => (ClipMode::PerRegion, "muestra"),
            2 => (ClipMode::Merge, "recorte"),
            _ => (ClipMode::MetricsOnly, "muestras"),
        };
        let cloud_out = paths::unique(&paths::product(&first, tag, &ext));
        if self.s2.clouds != 0 {
            outputs.push(cloud_out.clone());
        }
        let mut job = ClipJob::new(inputs.to_vec(), regions, cloud_out);
        job.mode = mode;
        if matches!(s.source, PlotSource::File) {
            job.regions_source = Some(PathBuf::from(s.file.trim()));
        }
        job.filter = Filter {
            classes,
            returns,
            zmin: parse_opt(&self.clip_zmin),
            zmax: parse_opt(&self.clip_zmax),
            decimate: 1,
            skip_noise: false,
        };
        if self.clip_normalise {
            for p in inputs {
                match paths::find_dtm(p) {
                    Some(d) => job.dtms.push(d),
                    None => {
                        log.push(format!(
                            "Falta el MDT de {}: calcúlalo antes, o desmarca «Alturas sobre el suelo» en Filtros y opciones.",
                            paths::stem(p)
                        ));
                        return None;
                    }
                }
            }
        }
        job.exclusive = self.s2.exclusive;
        if self.s2.vector && !self.s2.metrics_all && self.s2.metrics_pick.is_empty() {
            log.push("Marca al menos una métrica, o elige «Todas las métricas».".into());
            return None;
        }
        if self.s2.vector {
            let base = paths::unique(&paths::product(&first, "muestras_metricas", hipso_core::paths::vector_ext()));
            let formats = self.formats();
            if formats.vector {
                show.push(paths::vector_path(&base));
            }
            outputs.push(base.clone());
            job.metrics = Some(SampleMetrics {
                formats,
                csv: base,
                heightbreak: 2.0,
                min_height: 0.0,
                only: if self.s2.metrics_all { Vec::new() } else { self.s2.metrics_pick.clone() },
            });
        }
        Some(Launch {
            label: ToolId::Clip.title().to_string(),
            task: Box::new(move || jobs::clip(&job)),
            show,
            outputs,
        })
    }
}

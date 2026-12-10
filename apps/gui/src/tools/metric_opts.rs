//! Las opciones de métricas que comparten «Métricas por celda» y «Extraer muestras»: qué puntos
//! cuentan, sobre qué alturas, con qué cortes y qué grupos de métricas se calculan. Son las mismas
//! en las dos herramientas porque las muestras con que se ajusta un modelo de transición y las
//! celdas con que se hace su mapa tienen que medirse igual.

use super::*;
use hipso_core::metricrecipe::{self, Heights, MetricRecipe};

/// Para qué se muestran las opciones: las celdas o las muestras.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Cells,
    Samples,
}

impl Tools {
    /// Pasa lo escrito en el formulario a los parámetros de las métricas. Si algo no se entiende,
    /// dice qué.
    pub(super) fn sync_metric_params(&mut self) -> Result<(), String> {
        let classes = class_mask(&self.clip_class).map_err(|e| format!("Clases: {e}"))?;
        let returns = if self.clip_returns.trim().is_empty() {
            ReturnSel::all()
        } else {
            ReturnSel::parse(&self.clip_returns).map_err(|e| format!("Retornos: {e}"))?
        };
        self.mp.filter = Filter {
            classes,
            returns,
            zmin: parse_opt(&self.clip_zmin),
            zmax: parse_opt(&self.clip_zmax),
            decimate: 1,
            skip_noise: !self.keep_noise,
        };
        self.mp.min_height = parse_opt(&self.min_height_text).unwrap_or(f64::NEG_INFINITY);
        if let Some(v) = &self.mp.voxel {
            v.check().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Hace lo que dice una receta: sus clases, retornos, alturas, cortes y grupos de métricas.
    pub(super) fn apply_recipe_opts(&mut self, r: &MetricRecipe) {
        let show = |v: Option<f64>| v.map_or_else(String::new, |v| paths::num(v));
        self.clip_class = if r.classes == "todas" {
            String::new()
        } else {
            r.classes.clone()
        };
        self.clip_returns = if r.returns == "A" {
            String::new()
        } else {
            r.returns.replace('I', "")
        };
        self.clip_zmin = show(r.zmin);
        self.clip_zmax = show(r.zmax);
        self.keep_noise = !r.noise_skipped;
        self.mp.heights = r.heights;
        self.min_height_text = show(r.min_height);
        if r.heightbreak.is_finite() {
            self.mp.heightbreak = r.heightbreak;
        }
        // las recetas de árboles y de vóxeles por columna solo dicen qué puntos se usaron
        if !matches!(r.unit.as_str(), "celda" | "muestra") {
            return;
        }
        self.strata = !r.strata.is_empty();
        if self.strata {
            self.mp.strata = r.strata.clone();
            self.mp.int_strata = r.int_strata.clone();
        }
        self.mp.structure = metricrecipe::structure_params(&r.structure);
        self.mp.voxel = metricrecipe::voxel_params(&r.voxel);
    }

    /// Las métricas de las muestras con las opciones del formulario (la tabla se escribe en `csv`).
    pub(super) fn sample_metrics(
        &self,
        csv: PathBuf,
        formats: paths::Formats,
    ) -> hipso_core::clip::SampleMetrics {
        let mut m = hipso_core::clip::SampleMetrics::basic(
            csv,
            formats,
            self.mp.heightbreak,
            self.mp.min_height,
        );
        if self.strata {
            m.strata = self.mp.strata.clone();
            m.int_strata = self.mp.int_strata.clone();
        }
        m.structure = self.mp.structure.clone();
        m.voxel = self.mp.voxel.clone();
        m.heights = self.mp.heights;
        m.skip_noise = !self.keep_noise;
        m
    }

    /// El bloque de opciones, el mismo en las celdas y en las muestras.
    pub(super) fn metric_options(&mut self, ui: &mut egui::Ui, t: &Tokens, unit: Unit) {
        let weak = |s: &str| egui::RichText::new(s.to_string()).color(t.weak).size(11.0);
        ui.horizontal(|ui| {
            if ui
                .button("Copiar opciones de…")
                .on_hover_text("Rellena estas opciones con las de otra salida de métricas (una tabla de muestras o de celdas, una capa o un ráster): clases, retornos, alturas, cortes y grupos. Así las muestras de un modelo y las celdas de su mapa se miden igual.")
                .clicked()
            {
                let d = crate::prefs::dialog().add_filter(
                    "Salida de métricas",
                    &["csv", "gpkg", "shp", "tif", "tiff", "json"],
                );
                if let Some(p) = d.pick_file() {
                    self.copy_note = match metricrecipe::load(&p) {
                        Ok(Some(r)) => {
                            self.apply_recipe_opts(&r);
                            format!("Opciones copiadas de {}.", paths::stem(&p))
                        }
                        Ok(None) => format!("{} no lleva su receta (se calculó con una versión anterior).", paths::stem(&p)),
                        Err(e) => format!("No se pudo leer la receta de {}: {e}", paths::stem(&p)),
                    };
                }
            }
            if !self.copy_note.is_empty() {
                ui.label(weak(&self.copy_note));
            }
        });
        ui.label(egui::RichText::new("Qué puntos cuentan").strong());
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
            ui.label("Altura mínima");
            ui.add(
                egui::TextEdit::singleline(&mut self.min_height_text)
                    .hint_text("todos")
                    .desired_width(60.0),
            )
            .on_hover_text(
                "Solo cuentan los puntos por encima de esta altura. Vacío: todos, suelo incluido.",
            );
        });
        ui.checkbox(&mut self.keep_noise, "Contar también el ruido (clases 7 y 18)")
            .on_hover_text("Por defecto el ruido y los puntos retenidos no cuentan, ni en las celdas ni en las muestras.");
        ui.label(egui::RichText::new("Alturas").strong());
        ui.radio_value(
            &mut self.mp.heights,
            Heights::Dtm,
            "Sobre el suelo: cada nube menos su MDT (recomendado)",
        );
        ui.radio_value(
            &mut self.mp.heights,
            Heights::Normalized,
            "La nube ya trae alturas sobre el suelo",
        );
        ui.radio_value(&mut self.mp.heights, Heights::Raw, "Cotas originales");
        num(
            ui,
            "Altura de corte (cobertura)",
            &mut self.mp.heightbreak,
            0.0..=50.0,
            0.1,
        );
        ui.label(egui::RichText::new("Grupos de métricas").strong());
        ui.label(weak(
            "La elevación va siempre. Los demás grupos están desactivados por defecto; actívalos igual en las muestras y en las celdas para poder usarlos en un modelo.",
        ));
        if unit == Unit::Cells {
            ui.checkbox(&mut self.intensity, "Intensidad (_intensity)");
        }
        ui.checkbox(
            &mut self.strata,
            "Estratos de altura y de intensidad (_strata)",
        );
        let mut structure = self.mp.structure.is_some();
        if ui
            .checkbox(&mut structure, "Estructura (_estructura)")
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
        let mut voxel = self.mp.voxel.is_some();
        if ui
            .checkbox(&mut voxel, "Vóxeles (_voxel)")
            .on_hover_text("La estructura vertical por capas de altura dentro de cada unidad: relleno, altura máxima y media, entropía, huecos y LAI. Son las mismas métricas de «Métricas de vóxeles», por celda o por muestra.")
            .changed()
        {
            self.mp.voxel = voxel.then(hipso_core::voxelmetrics::VoxelParams::default);
        }
        if let Some(v) = &mut self.mp.voxel {
            ui.horizontal(|ui| {
                ui.label("Grosor de capa");
                ui.add(
                    crate::numfield::NumField::new(&mut v.dz)
                        .range(0.1..=20.0)
                        .suffix(" m"),
                );
                ui.label("Altura máxima");
                ui.add(
                    crate::numfield::NumField::new(&mut v.max_height)
                        .range(1.0..=200.0)
                        .suffix(" m"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Suelo bajo");
                ui.add(
                    crate::numfield::NumField::new(&mut v.ground_h)
                        .range(0.0..=10.0)
                        .suffix(" m"),
                );
                ui.label("Extinción k");
                ui.add(crate::numfield::NumField::new(&mut v.k).range(0.05..=2.0));
            });
        }
    }
}

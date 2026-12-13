//! Imágenes multibanda y mosaicos hechos a partir de rásteres (Ráster): las bandas de varios
//! rásteres apiladas en una imagen, y un mosaico que dice qué hacer donde se solapan los píxeles.

use super::*;
use hipso_core::paths;
use hipso_core::rastertools::{self, Dtype, Extent, Overlap, RasterJob, Resample, Source};

pub struct RasterTools {
    /// 0: imagen multibanda, 1: mosaico, 2: mosaico virtual.
    pub open: Option<u8>,
    pub files: Vec<(PathBuf, String)>,
    pub overlap: Overlap,
    pub resample: Resample,
    pub extent: Extent,
    pub cell: String,
    /// 0: como el primer ráster, 1: 8 bits, 2: 16 bits, 3: decimal de 32 bits.
    pub dtype: usize,
    pub src_nodata: String,
    pub nodata: String,
    pub out: String,
    pub out_manual: bool,
    /// Mosaico virtual: cada ráster en su banda en vez de unidos en una imagen.
    pub separate: bool,
}

impl Default for RasterTools {
    fn default() -> Self {
        Self {
            open: None,
            files: Vec::new(),
            overlap: Overlap::First,
            resample: Resample::Nearest,
            extent: Extent::Union,
            cell: String::new(),
            dtype: 0,
            src_nodata: String::new(),
            nodata: "0".into(),
            out: String::new(),
            out_manual: false,
            separate: false,
        }
    }
}

fn parse_bands(text: &str) -> Vec<usize> {
    text.split([',', ' ', ';'])
        .filter_map(|t| t.trim().parse().ok())
        .collect()
}

impl App {
    pub fn raster_tools_window(&mut self, ctx: &egui::Context) {
        let Some(mode) = self.rt.open else { return };
        let (title, tag, tool) = match mode {
            0 => ("Crear imagen multibanda", "multibanda", "stack"),
            1 => ("Mosaico de rásteres", "mosaico", "mosaic"),
            _ => ("Mosaico virtual", "virtual", "vrt"),
        };
        let loaded = self.loaded_rasters();
        let mut open = true;
        let accent = self.tokens().accent;
        let mut go = false;
        let weak = self.tokens().weak;
        crate::procwin::window(ctx, title)
            .open(&mut open)
            .show(ctx, |ui| {
                let rt = &mut self.rt;
                crate::procwin::batch_tool(tool);
                crate::procwin::begin(ui, weak, match mode {
                    0 => "Cada banda de cada ráster de la lista pasa a ser una banda de la imagen nueva, en el orden de la lista (como apilar canales sueltos R, G, B, NIR en un solo archivo). En «Bandas» se pueden elegir las de cada ráster (por ejemplo 1,3); vacío = todas.",
                    1 => "Une rásteres que se tocan o se solapan en uno solo. Dónde hay píxeles de varios, el valor sale de la regla elegida. Todos deben tener el mismo número de bandas.",
                    _ => "Junta rásteres sin copiar sus píxeles: escribe un archivo .vrt pequeño que dice dónde va cada uno. Es casi instantáneo, pero deja de abrirse si los originales se mueven o se borran. Todos deben estar en el mismo sistema de coordenadas.",
                });
                let mut added = Vec::new();
                let mut cleared = false;
                crate::pick::files_row(
                    ui,
                    "Rásteres",
                    ("Ráster", hipso_core::raster::EXTENSIONS),
                    &loaded,
                    "No hay rásteres cargados",
                    &mut |p| added.push(p),
                    &mut || cleared = true,
                );
                if cleared {
                    rt.files.clear();
                }
                for p in added {
                    if !rt.files.iter().any(|f| f.0 == p) {
                        rt.files.push((p, String::new()));
                    }
                }
                let mut remove = None;
                let mut swap = None;
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for k in 0..rt.files.len() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}.", k + 1));
                            if ui
.small_button("▲")
.on_hover_text("Subir")
.clicked() && k > 0 {
                                swap = Some((k - 1, k));
                            }
                            if ui
.small_button("▼")
.on_hover_text("Bajar")
.clicked() && k + 1 < rt.files.len() {
                                swap = Some((k, k + 1));
                            }
                            if ui
.small_button("🗑")
.on_hover_text("Quitar de la lista")
.clicked() {
                                remove = Some(k);
                            }
                            ui.label(paths::stem(&rt.files[k].0));
                            if mode == 0 {
                                ui.label("Bandas");
                                ui.add(
                                    egui::TextEdit::singleline(&mut rt.files[k].1)
                                        .desired_width(60.0)
                                        .hint_text("todas"),
                                );
                            }
                        });
                    }
                });
                if let Some((a, b)) = swap {
                    rt.files.swap(a, b);
                }
                if let Some(k) = remove {
                    rt.files.remove(k);
                }
                ui.separator();
                if mode == 2 {
                    ui.checkbox(&mut rt.separate, "Cada ráster en su banda")
                        .on_hover_text("Como «Crear multibanda». Sin marcar, los une como «Mosaico»: donde se solapan manda el primero de la lista");
                }
                if mode == 1 {
                    ui.horizontal(|ui| {
                        ui.label("Donde se solapan");
                        egui::ComboBox::from_id_salt("Donde se solapan")
                        .selected_text(rt.overlap.name())
                        .show_ui(ui, |ui| {
                            for o in Overlap::ALL {
                                ui.selectable_value(&mut rt.overlap, o, o.name());
                            }
                        });
                    });
                }
                if mode != 2 {
                    ui.horizontal(|ui| {
                        ui.label("Zona que cubre");
                        egui::ComboBox::from_id_salt("Zona que cubre")
                        .selected_text(match rt.extent {
                            Extent::Union => "Unión de todos",
                            Extent::Intersection => "Solo donde coinciden todos",
                            Extent::First => "La del primero",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut rt.extent, Extent::Union, "Unión de todos");
                            ui.selectable_value(&mut rt.extent, Extent::Intersection, "Solo donde coinciden todos");
                            ui.selectable_value(&mut rt.extent, Extent::First, "La del primero");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Remuestreo");
                        egui::ComboBox::from_id_salt("Remuestreo")
                        .selected_text(match rt.resample {
                            Resample::Nearest => "Vecino más cercano",
                            Resample::Bilinear => "Bilineal",
                            Resample::Average => "Media (para reducir)",
                            Resample::Cubic => "Cúbico",
                            Resample::Mode => "Moda (clases, para reducir)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut rt.resample, Resample::Nearest, "Vecino más cercano");
                            ui.selectable_value(&mut rt.resample, Resample::Bilinear, "Bilineal");
                            ui.selectable_value(&mut rt.resample, Resample::Average, "Media (para reducir)");
                            ui.selectable_value(&mut rt.resample, Resample::Cubic, "Cúbico");
                            ui.selectable_value(&mut rt.resample, Resample::Mode, "Moda (clases, para reducir)");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tipo de dato");
                        egui::ComboBox::from_id_salt("Tipo de dato")
                        .selected_text(["Como el primero", "8 bits", "16 bits", "Decimal de 32 bits"][rt.dtype])
                        .show_ui(ui, |ui| {
                            for (k, n) in ["Como el primero", "8 bits", "16 bits", "Decimal de 32 bits"].iter().enumerate() {
                                ui.selectable_value(&mut rt.dtype, k, *n);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tamaño de píxel");
                        ui.add(egui::TextEdit::singleline(&mut rt.cell).desired_width(70.0).hint_text("el menor"));
                        ui.label("Sin datos en la entrada");
                        ui.add(egui::TextEdit::singleline(&mut rt.src_nodata).desired_width(60.0).hint_text("ninguno"));
                        ui.label("en la salida");
                        ui.add(egui::TextEdit::singleline(&mut rt.nodata).desired_width(60.0));
                    });
                }
                // la salida la decide «Guardar en», como en todas las ventanas de proceso: la carpeta
                // de resultados (o la del primer ráster) y el nombre de la herramienta
                rt.out_manual = false;
                rt.out = rt.files.first().map_or(String::new(), |f| {
                    let t = if mode == 1 { format!("{tag}_{}", rt.overlap.tag()) } else { tag.to_string() };
                    let ext = if mode == 2 { "vrt" } else { "tif" };
                    paths::unique(&paths::product(&f.0, &t, ext)).display().to_string()
                });
                if mode != 2 {
                    ui.label(egui::RichText::new("La salida se escribe por franjas comprimidas (deflate), sin cargar las imágenes enteras.").color(weak).size(11.0));
                }
                let joins = mode == 1 || (mode == 2 && !rt.separate);
                let ready = !rt.files.is_empty() && !rt.out.trim().is_empty() && !(joins && rt.files.len() < 2);
                if crate::procwin::footer(ui, &mut self.tools.out_dir, accent, "Crear", ready, self.running.is_some(), "Faltan datos por elegir", &mut self.tools.s2.stop) {
                    go = true;
                }
            });
        if go {
            let rt = &self.rt;
            let out = PathBuf::from(rt.out.trim());
            if out.exists() && rt.out_manual {
                self.log("La salida elegida a mano ya existe: cámbiala o bórrala.");
            } else {
                let out = if out.exists() {
                    paths::unique(&out)
                } else {
                    out
                };
                let mut job = RasterJob::new(
                    rt.files
                        .iter()
                        .map(|f| Source {
                            path: f.0.clone(),
                            bands: if mode == 0 {
                                parse_bands(&f.1)
                            } else {
                                Vec::new()
                            },
                        })
                        .collect(),
                    out.clone(),
                );
                job.overlap = rt.overlap;
                job.resample = rt.resample;
                job.extent = rt.extent;
                job.cell = rt.cell.trim().replace(',', ".").parse().ok();
                job.dtype = [None, Some(Dtype::U8), Some(Dtype::U16), Some(Dtype::F32)][rt.dtype];
                job.src_nodata = rt.src_nodata.trim().replace(',', ".").parse().ok();
                job.nodata = rt.nodata.trim().replace(',', ".").parse().unwrap_or(0.0);
                let separate = rt.separate;
                let task: tools::Task = Box::new(move || match mode {
                    0 => rastertools::stack(&job),
                    1 => rastertools::mosaic(&job),
                    _ => {
                        let inputs: Vec<PathBuf> = job.inputs.iter().map(|s| s.path.clone()).collect();
                        hipso_core::vrt::build(&inputs, separate, &job.output)
                    }
                });
                self.start(
                    ctx,
                    Launch {
                        label: title.to_string(),
                        task,
                        show: vec![out.clone()],
                        outputs: vec![out],
                    },
                );
            }
        }
        if !open {
            self.rt.open = None;
        }
    }
}

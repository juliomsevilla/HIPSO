//! Filtro de una capa vectorial: la capa solo muestra los registros que cumplen una condición, y
//! las herramientas reciben una copia temporal con esos mismos registros.

use std::sync::atomic::{AtomicUsize, Ordering};

use hipso_core::attrfilter;
use hipso_core::gpkg;

use super::*;
use crate::layers::VecLayer;

pub struct Dialog {
    layer: PathBuf,
    name: String,
    text: String,
    error: String,
}

fn is_gpkg(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gpkg"))
}

impl App {
    pub fn ask_filter(&mut self, k: usize) {
        let Some(r) = self.refs.get(k) else { return };
        let RefKind::Vector(v) = &r.kind else { return };
        self.filter_dlg = Some(Dialog {
            layer: r.source(),
            name: r.name.clone(),
            text: v.filter.clone().unwrap_or_default(),
            error: String::new(),
        });
    }

    /// Pone, cambia o quita (`None`) el filtro de la capa `k`, leyéndola de nuevo de su archivo.
    pub fn set_filter(&mut self, k: usize, condition: Option<String>) -> Result<(), String> {
        let work = self.project_crs();
        let prj = self.work_prj();
        let work = work.or_else(|| prj.as_deref().and_then(hipso_core::vector::epsg_from_prj));
        let Some(r) = self.refs.get_mut(k) else {
            return Ok(());
        };
        let RefKind::Vector(v) = &mut r.kind else {
            return Ok(());
        };
        if v.dirty || v.editing {
            return Err("Guarda o descarta los cambios y para la edición antes de filtrar".into());
        }
        if !r.path.is_file() {
            return Err(
                "La capa no está guardada en un archivo: guárdala antes de filtrarla".into(),
            );
        }
        let mut data = match (&condition, &v.table) {
            (Some(c), Some(t)) if is_gpkg(&r.path) => gpkg::read_vector_where(&r.path, Some(t), c),
            (None, Some(t)) if is_gpkg(&r.path) => gpkg::read_vector(&r.path, Some(t)),
            _ => {
                let read = if ["csv", "tsv", "txt", "xlsx"].iter().any(|x| {
                    r.path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(x))
                }) {
                    view::read_table(&r.path)
                } else {
                    view::read_vector(&r.path)
                };
                read.and_then(|mut d| {
                    if let Some(c) = &condition {
                        attrfilter::apply(&mut d, c)?;
                    }
                    Ok(d)
                })
            }
        }
        .map_err(|e| e.to_string())?;
        if let (Some(from), Some(to)) = (v.file_epsg, work)
            && hipso_core::crs::relation(from, to) == hipso_core::crs::Relation::Different
        {
            hipso_core::reproject::vector_data(&mut data, from, to).map_err(|e| e.to_string())?;
        }
        let filtered = match &condition {
            Some(_) => Some(
                write_copy(&r.path, v, &data, work.or(v.file_epsg), prj.as_deref())
                    .map_err(|e| format!("No se pudo escribir la copia filtrada: {e}"))?,
            ),
            None => None,
        };
        if let Some(t) = &v.table {
            v.gpkg_fids = gpkg::fids(&r.path, t, &data).unwrap_or_default();
        }
        let n = data.features.len();
        v.data = data;
        v.filter = condition;
        v.filtered = filtered;
        v.selected.clear();
        v.undo.clear();
        v.redo.clear();
        v.rebuild();
        v.rev += 1;
        let msg = match &v.filter {
            Some(c) => format!("«{}» filtrada por {c}: {n} elementos", r.name),
            None => format!("«{}» sin filtro: {n} elementos", r.name),
        };
        self.log(msg);
        Ok(())
    }

    /// Tras guardar una capa filtrada sobre su tabla, la copia que leen las herramientas se rehace.
    pub fn refresh_filtered_copy(&mut self, k: usize) {
        let work = self.project_crs();
        let prj = self.work_prj();
        let Some(r) = self.refs.get_mut(k) else {
            return;
        };
        let RefKind::Vector(v) = &mut r.kind else {
            return;
        };
        if v.filter.is_none() {
            return;
        }
        match write_copy(&r.path, v, &v.data, work.or(v.file_epsg), prj.as_deref()) {
            Ok(p) => v.filtered = Some(p),
            Err(e) => {
                let msg = format!("No se pudo rehacer la copia filtrada: {e}");
                self.log(msg);
            }
        }
    }

    pub fn filter_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.filter_dlg.take() else {
            return;
        };
        let Some(k) = self.refs.iter().position(|r| r.source() == d.layer) else {
            return;
        };
        let RefKind::Vector(v) = &self.refs[k].kind else {
            return;
        };
        let (fields, filtered) = (v.data.fields.clone(), v.filter.is_some());
        let (mut open, mut apply) = (true, None);
        egui::Window::new(format!("Filtrar {}", d.name))
            .id(egui::Id::new("layer_filter"))
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label("Condición (la cláusula WHERE de SQL):");
                ui.add(
                    egui::TextEdit::multiline(&mut d.text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("provincia = 27 AND uso IN ('FO', 'PA')"),
                );
                ui.label(egui::RichText::new("Campos (pulsa para añadirlos):").weak());
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for f in &fields {
                                if ui.small_button(f).clicked() {
                                    if !d.text.is_empty() && !d.text.ends_with(' ') {
                                        d.text.push(' ');
                                    }
                                    d.text.push_str(&format!("\"{}\" ", f.replace('"', "\"\"")));
                                }
                            }
                        });
                    });
                ui.label(
                    egui::RichText::new("Los campos de sí/no valen 1 o 0.")
                        .weak()
                        .size(11.0),
                );
                if !d.error.is_empty() {
                    ui.label(egui::RichText::new(&d.error).color(ui.visuals().error_fg_color));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!d.text.trim().is_empty(), egui::Button::new("Aplicar"))
                        .clicked()
                    {
                        apply = Some(Some(d.text.trim().to_string()));
                    }
                    if ui
                        .add_enabled(filtered, egui::Button::new("Quitar el filtro"))
                        .clicked()
                    {
                        apply = Some(None);
                    }
                });
            });
        if let Some(condition) = apply {
            match self.set_filter(k, condition) {
                Ok(()) => {
                    d.layer = self.refs[k].source();
                    d.error.clear();
                }
                Err(e) => d.error = e,
            }
        }
        if open {
            self.filter_dlg = Some(d);
        }
    }
}

/// Escribe los registros filtrados en un GeoPackage temporal con el mismo nombre que la capa, de
/// modo que las herramientas nombren sus productos igual, y anota la carpeta del original.
fn write_copy(
    original: &Path,
    v: &VecLayer,
    data: &view::VectorData,
    epsg: Option<u16>,
    prj: Option<&str>,
) -> hipso_core::Result<PathBuf> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir()
        .join(format!("hipso_filtro_{}", std::process::id()))
        .join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    std::fs::create_dir_all(&dir)?;
    let parent = std::path::absolute(original)?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    std::fs::write(
        dir.join(attrfilter::ORIGIN_MARK),
        parent.to_string_lossy().as_bytes(),
    )?;
    let stem = original
        .file_stem()
        .map_or_else(|| "capa".into(), |s| s.to_string_lossy().into_owned());
    let file = dir.join(format!("{stem}.gpkg"));
    let table = v.table.clone().unwrap_or_else(|| gpkg::safe_name(&stem));
    let spec = PathBuf::from(format!("{}:{table}", file.display()));
    match &v.heights {
        Some(h) => {
            let columns: Vec<_> = (0..data.fields.len())
                .map(|c| (data.fields[c].clone(), data.field_type(c)))
                .collect();
            let mut out = gpkg::Stream::create(&spec, v.kind, prj, &columns, true)?;
            for (f, row) in data.features.iter().zip(&data.text) {
                out.push_draped(&f.parts, &|p| h.at(p[0], p[1]), row)?;
            }
            out.finish()?;
        }
        None => gpkg::put_table(
            &file,
            &gpkg::Table {
                name: &table,
                data,
                kind: v.kind,
                epsg,
            },
            gpkg::Put::Add,
        )?,
    }
    Ok(if v.gpkg_shared { spec } else { file })
}

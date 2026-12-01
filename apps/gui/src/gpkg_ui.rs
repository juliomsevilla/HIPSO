//! La ventana de las tablas de un GeoPackage: abrirlas, crear una capa nueva, cambiarles el nombre,
//! borrarlas y guardar la simbología dentro del archivo.

use super::*;
use hipso_core::gpkg::{self, LayerInfo};

/// Lo que la ventana recuerda entre fotogramas.
pub struct Manage {
    pub path: PathBuf,
    /// Las capas del archivo, leídas al abrir la ventana y tras cada cambio.
    tables: Vec<LayerInfo>,
    /// La tabla cuyo nombre se está escribiendo y el texto.
    rename: Option<(String, String)>,
    /// La tabla cuyo borrado espera confirmación.
    delete: Option<String>,
    error: String,
}

impl Manage {
    fn read(&mut self) {
        match gpkg::layers(&self.path) {
            Ok(t) => self.tables = t,
            Err(e) => self.error = e.to_string(),
        }
    }
}

/// Lo que se pide desde la ventana.
enum Ask {
    Open(String),
    Rename(String, String),
    Delete(String),
    New,
    Style(usize),
}

impl App {
    pub fn manage_gpkg(&mut self, path: PathBuf) {
        let mut m = Manage { path, tables: Vec::new(), rename: None, delete: None, error: String::new() };
        m.read();
        self.gpkg_manage = Some(m);
    }

    /// La capa abierta que es la tabla `table` de `path`.
    fn open_table(&self, path: &Path, table: &str) -> Option<usize> {
        self.refs.iter().position(|r| {
            r.path == path && matches!(&r.kind, RefKind::Vector(v) if v.table.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(table)))
        })
    }

    pub fn gpkg_manage_window(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.gpkg_manage.take() else { return };
        let loaded: Vec<Option<(usize, bool)>> = m
            .tables
            .iter()
            .map(|t| {
                let k = self.open_table(&m.path, &t.table)?;
                let pending = matches!(&self.refs[k].kind, RefKind::Vector(v) if v.dirty);
                Some((k, pending))
            })
            .collect();
        let file = m.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let (mut open, mut ask) = (true, None);
        egui::Window::new(format!("Tablas de {file}"))
            .id(egui::Id::new("gpkg_manage"))
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    egui::Grid::new("gpkg_tables").num_columns(3).striped(true).spacing([12.0, 6.0]).show(ui, |ui| {
                        for (t, state) in m.tables.iter().zip(&loaded) {
                            match &mut m.rename {
                                Some((old, new)) if *old == t.table => {
                                    ui.add(egui::TextEdit::singleline(new).desired_width(180.0));
                                }
                                _ => {
                                    ui.label(&t.table);
                                }
                            }
                            ui.label(egui::RichText::new(&t.geometry_type).weak().size(11.0));
                            ui.horizontal(|ui| {
                                if let Some((old, new)) = &m.rename
                                    && *old == t.table
                                {
                                    if ui.button("Aceptar").clicked() {
                                        ask = Some(Ask::Rename(old.clone(), new.trim().to_string()));
                                    }
                                    if ui.button("Cancelar").clicked() {
                                        m.rename = None;
                                    }
                                    return;
                                }
                                let pending = state.is_some_and(|s| s.1);
                                if ui.add_enabled(state.is_none(), egui::Button::new("Abrir")).on_disabled_hover_text("Ya está abierta").clicked() {
                                    ask = Some(Ask::Open(t.table.clone()));
                                }
                                let why = "Guarda o descarta antes sus cambios";
                                if ui.add_enabled(!pending, egui::Button::new("Cambiar nombre")).on_disabled_hover_text(why).clicked() {
                                    m.rename = Some((t.table.clone(), t.table.clone()));
                                    m.delete = None;
                                }
                                if ui.add_enabled(!pending, egui::Button::new("Borrar…")).on_disabled_hover_text(why).clicked() {
                                    m.delete = Some(t.table.clone());
                                }
                                if let Some((k, _)) = state
                                    && ui.button("Guardar simbología").on_hover_text("La capa se abrirá así la próxima vez, desde cualquier proyecto").clicked()
                                {
                                    ask = Some(Ask::Style(*k));
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
                if m.tables.is_empty() {
                    ui.label("El archivo no tiene capas.");
                }
                if let Some(t) = m.delete.clone() {
                    ui.separator();
                    ui.label(egui::RichText::new(format!("¿Borrar la tabla «{t}» con todos sus datos? No se puede deshacer.")).color(Color32::from_rgb(200, 60, 40)));
                    ui.horizontal(|ui| {
                        if ui.button("Borrar la tabla").clicked() {
                            ask = Some(Ask::Delete(t.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            m.delete = None;
                        }
                    });
                }
                if !m.error.is_empty() {
                    ui.label(egui::RichText::new(&m.error).color(Color32::from_rgb(200, 60, 40)));
                }
                ui.separator();
                if ui.button("Nueva capa en este archivo…").clicked() {
                    ask = Some(Ask::New);
                }
            });
        if let Some(a) = ask {
            self.gpkg_action(&mut m, a);
        }
        if open {
            self.gpkg_manage = Some(m);
        }
    }

    fn gpkg_action(&mut self, m: &mut Manage, ask: Ask) {
        m.error.clear();
        match ask {
            Ask::Open(t) => self.add_vector_table(&m.path, Some(&t)),
            Ask::New => {
                self.new_layer = Some(layers::NewLayerDlg { file: Some(m.path.clone()), ..layers::NewLayerDlg::default() });
            }
            Ask::Style(k) => self.save_gpkg_style(k, true),
            Ask::Rename(old, new) => match gpkg::rename_table(&m.path, &old, &new) {
                Ok(()) => {
                    if let Some(k) = self.open_table(&m.path, &old) {
                        let file = m.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                        if let RefKind::Vector(v) = &mut self.refs[k].kind {
                            v.table = Some(new.clone());
                            v.gpkg_shared = true;
                        }
                        self.refs[k].name = format!("{file} · {new}");
                    }
                    self.log(format!("La tabla «{old}» se llama ahora «{new}»"));
                    m.rename = None;
                }
                Err(e) => m.error = e.to_string(),
            },
            Ask::Delete(t) => match gpkg::drop_table(&m.path, &t) {
                Ok(()) => {
                    if let Some(k) = self.open_table(&m.path, &t) {
                        self.remove_ref(k);
                    }
                    self.log(format!("Tabla «{t}» borrada de {}", m.path.display()));
                    m.delete = None;
                }
                Err(e) => m.error = e.to_string(),
            },
        }
        // tras una capa nueva o un cambio, la lista se vuelve a leer
        m.read();
    }
}

//! Las filas que eligen un archivo en las ventanas de las herramientas: un ráster o una capa
//! vectorial, de un archivo o de las capas que ya están en el mapa.

use super::*;
use hipso_core::paths;

/// Lo que no hay que elegir mientras no haya nada que elegir: el texto de «sin elegir» de toda fila.
pub const NONE_CHOSEN: &str = "(sin elegir)";

pub fn pick(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut Option<PathBuf>,
    loaded: Option<&[(String, PathBuf)]>,
    filter: (&str, &[&str]),
    none: &str,
    empty: &str,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.label(slot.as_deref().map_or(empty.to_string(), paths::stem))
            .on_hover_text(slot.as_ref().map_or(String::new(), |p| p.display().to_string()));
        if ui.button("Archivo…").clicked() {
            let mut d = crate::prefs::dialog();
            if !filter.1.is_empty() {
                d = d.add_filter(filter.0, filter.1);
            }
            if let Some(p) = d.pick_file() {
                *slot = Some(p);
            }
        }
        if let Some(loaded) = loaded {
            ui.menu_button("De las capas cargadas", |ui| {
                for (name, path) in loaded {
                    if ui.button(name).clicked() {
                        *slot = Some(path.clone());
                        ui.close();
                    }
                }
                if loaded.is_empty() {
                    ui.label(none);
                }
            });
        }
        clear_button(ui, slot);
    });
}

/// Un archivo que no es una capa del mapa (una tabla de reglas, por ejemplo): su nombre y «Archivo…».
pub fn plain(ui: &mut egui::Ui, label: &str, slot: &mut Option<PathBuf>, filter: (&str, &[&str])) {
    pick(ui, label, slot, None, filter, "", NONE_CHOSEN);
}

/// Una lista de archivos: «Añadir archivos…», las capas cargadas y «Vaciar lista». Cada archivo
/// nuevo se da a `add`; `clear` vacía la lista. Los elementos de la lista los dibuja quien llama
/// (véase [`list_item`]).
pub fn files_row(
    ui: &mut egui::Ui,
    label: &str,
    filter: (&str, &[&str]),
    loaded: &[(String, PathBuf)],
    none: &str,
    add: &mut dyn FnMut(PathBuf),
    clear: &mut dyn FnMut(),
) {
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.button("Añadir archivos…").clicked() {
            let mut d = crate::prefs::dialog();
            if !filter.1.is_empty() {
                d = d.add_filter(filter.0, filter.1);
            }
            for p in d.pick_files().unwrap_or_default() {
                add(p);
            }
        }
        ui.menu_button("De las capas cargadas", |ui| {
            for (name, path) in loaded {
                if ui.button(name).clicked() {
                    add(path.clone());
                    ui.close();
                }
            }
            if loaded.is_empty() {
                ui.label(none);
            }
        });
        if ui.button("Vaciar lista").clicked() {
            clear();
        }
    });
}

/// La fila de un archivo de una lista: la papelera y el nombre. Devuelve `true` si se pide quitarlo.
pub fn list_item(ui: &mut egui::Ui, name: &str, path: &Path, extra: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut remove = false;
    ui.horizontal(|ui| {
        remove = ui.small_button("🗑").on_hover_text("Quitar de la lista").clicked();
        ui.label(name).on_hover_text(path.display().to_string());
        extra(ui);
    });
    remove
}

pub fn clear_button<T>(ui: &mut egui::Ui, slot: &mut Option<T>) {
    if slot.is_some() && ui.small_button("🗑").on_hover_text("Quitar").clicked() {
        *slot = None;
    }
}

pub fn raster(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut Option<PathBuf>,
    loaded: &[(String, PathBuf)],
) {
    pick(
        ui,
        label,
        slot,
        Some(loaded),
        ("Ráster", hipso_core::raster::EXTENSIONS),
        "No hay rásteres cargados",
        NONE_CHOSEN,
    );
}

/// Un ráster que, si no se elige, se busca solo: `empty` dice cuál se usará.
pub fn raster_or(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut Option<PathBuf>,
    loaded: &[(String, PathBuf)],
    empty: &str,
) {
    pick(
        ui,
        label,
        slot,
        Some(loaded),
        ("Ráster", hipso_core::raster::EXTENSIONS),
        "No hay rásteres cargados",
        empty,
    );
}

/// Una capa vectorial: su nombre, «Archivo…» y las capas cargadas.
pub fn vector(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut Option<PathBuf>,
    loaded: &[(String, PathBuf)],
) {
    pick(
        ui,
        label,
        slot,
        Some(loaded),
        (
            "Capa vectorial",
            &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet"],
        ),
        "No hay capas vectoriales cargadas",
        NONE_CHOSEN,
    );
}

/// Los rásteres y las capas vectoriales del mapa, como (nombre, ruta).
impl App {
    /// Todos los rásteres del mapa, de una banda o de varias. Los índices calculados que aún no se
    /// han guardado en disco no se ofrecen: las herramientas leen archivos.
    pub fn loaded_rasters(&self) -> Vec<(String, PathBuf)> {
        self.rasters_where(|_| true)
    }

    /// Los rásteres del mapa de una sola banda, para las herramientas que no admiten más. Entre
    /// ellos están los demasiado grandes para leerlos enteros, que se muestran como imagen.
    pub fn loaded_grids(&self) -> Vec<(String, PathBuf)> {
        self.rasters_where(|bands| bands == 1)
    }

    fn rasters_where(&self, wanted: impl Fn(usize) -> bool) -> Vec<(String, PathBuf)> {
        self.refs
            .iter()
            .filter(|r| match &r.kind {
                RefKind::Raster { .. } => wanted(1),
                RefKind::Image(il) => wanted(il.pyr.bands),
                RefKind::Vector(_) | RefKind::Splat(_) => false,
            })
            .map(|r| (r.name.clone(), r.source()))
            .collect()
    }

    pub fn loaded_vectors(&self) -> Vec<(String, PathBuf)> {
        self.refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Vector { .. }))
            .map(|r| (r.name.clone(), r.source()))
            .collect()
    }
}

/// Como [`raster`], para una ventana que guarda la ruta como texto (vacío = sin elegir).
pub fn raster_text(ui: &mut egui::Ui, label: &str, slot: &mut String, loaded: &[(String, PathBuf)]) {
    text(ui, label, slot, loaded, ("Ráster", hipso_core::raster::EXTENSIONS), "No hay rásteres cargados");
}

/// Una ruta guardada como texto, con el filtro y las capas que se ofrecen a elegir.
pub fn text(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut String,
    loaded: &[(String, PathBuf)],
    filter: (&str, &[&str]),
    none: &str,
) {
    let mut path = (!slot.is_empty()).then(|| PathBuf::from(slot.as_str()));
    let before = path.clone();
    pick(ui, label, &mut path, Some(loaded), filter, none, NONE_CHOSEN);
    if path != before {
        *slot = path.map_or_else(String::new, |p| p.display().to_string());
    }
}

/// La fila de un archivo de las ventanas que guardan la ruta como texto: las capas cargadas son las
/// del mapa del tipo `kind`. Devuelve `true` si el usuario cambió la elección.
pub fn path_row(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut String,
    kind: crate::procwin::Layers,
    filter: (&str, &[&str]),
    empty: &str,
) -> bool {
    let (loaded, none) = crate::procwin::loaded_of(kind);
    let mut path = (!slot.trim().is_empty()).then(|| PathBuf::from(slot.trim()));
    let before = path.clone();
    pick(ui, label, &mut path, Some(&loaded), filter, none, empty);
    let changed = path != before;
    if changed {
        *slot = path.map_or_else(String::new, |p| p.display().to_string());
    }
    changed
}

/// Como [`plain`], para una ventana que guarda la ruta como texto (vacío = sin elegir).
pub fn plain_text(ui: &mut egui::Ui, label: &str, slot: &mut String, filter: (&str, &[&str]), empty: &str) {
    let mut path = (!slot.trim().is_empty()).then(|| PathBuf::from(slot.trim()));
    let before = path.clone();
    pick(ui, label, &mut path, None, filter, "", empty);
    if path != before {
        *slot = path.map_or_else(String::new, |p| p.display().to_string());
    }
}

//! El catálogo: las carpetas del disco como árbol, para encontrar los archivos y abrirlos en el
//! mapa sin pasar por el diálogo del sistema. Las raíces son las carpetas favoritas del usuario, las
//! de búsqueda de productos de Ajustes y las carpetas de los archivos recientes. Cada carpeta se lee
//! en un hilo la primera vez que se despliega, porque el disco puede ser externo y lento, y solo se
//! muestran las subcarpetas y los archivos que HIPSO sabe abrir.

use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct Item {
    path: PathBuf,
    dir: bool,
    size: u64,
}

enum Listing {
    Loading,
    Done(Vec<Item>),
    Failed(String),
}

pub struct Catalog {
    listing: HashMap<PathBuf, Listing>,
    expanded: HashSet<PathBuf>,
    /// Los archivos y carpetas marcados; con Ctrl o Cmd se suman o se quitan de la marca.
    selected: Vec<PathBuf>,
    /// La carpeta que el usuario acaba de elegir como carpeta de resultados desde un menú.
    results: Option<PathBuf>,
    /// El hueco del panel en el último fotograma: soltar un archivo fuera de él lo abre en el mapa.
    panel: egui::Rect,
    tx: Sender<(PathBuf, Listing)>,
    rx: Receiver<(PathBuf, Listing)>,
}

impl Default for Catalog {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { listing: HashMap::new(), expanded: HashSet::new(), selected: Vec::new(), results: None, panel: egui::Rect::NOTHING, tx, rx }
    }
}

/// Si HIPSO abre un archivo con esta extensión.
fn openable(ext: &str) -> bool {
    matches!(ext, "las" | "laz" | "ply" | "splat" | "e57" | "xyz" | "txt")
        || ext == project::EXT
        || ext == project::LEGACY_EXT
        || layer_extensions().contains(&ext)
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Los archivos que se abren al llevar al mapa estos elementos: las carpetas aportan, recorridas
/// entera, todos los archivos que HIPSO sabe abrir.
fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| !name_of(p).starts_with('.')).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if openable(&ext_of(&p)) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, &mut out);
        } else {
            out.push(p.clone());
        }
    }
    out
}

fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Lee una carpeta: primero las subcarpetas y luego los archivos que se pueden abrir, por nombre.
fn read(dir: &Path) -> Listing {
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => return Listing::Failed(e.to_string()),
    };
    let mut items: Vec<Item> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            if name_of(&path).starts_with('.') {
                return None;
            }
            let meta = e.metadata().ok()?;
            if meta.is_dir() {
                Some(Item { path, dir: true, size: 0 })
            } else {
                openable(&ext_of(&path)).then(|| Item { size: meta.len(), path, dir: false })
            }
        })
        .collect();
    items.sort_by_key(|i| (!i.dir, name_of(&i.path).to_lowercase()));
    Listing::Done(items)
}

/// La etiqueta corta del tipo de archivo.
fn kind(ext: &str) -> &'static str {
    match ext {
        "las" | "laz" | "ply" | "splat" | "e57" | "xyz" | "txt" => "NUBE",
        e if e == project::EXT || e == project::LEGACY_EXT => "PROY",
        e if hipso_core::raster::is_raster_ext(e) => "RÁST",
        "csv" | "tsv" | "xlsx" => "TABL",
        _ => "VECT",
    }
}

impl App {
    pub(crate) fn catalog_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        while let Ok((p, l)) = self.cat.rx.try_recv() {
            self.cat.listing.insert(p, l);
        }
        let t = self.tokens();
        self.cat.panel = ui.max_rect();
        let mut favorites = prefs::favorites();
        let mut changed = false;
        ui.horizontal(|ui| {
            if ui.button("Añadir carpeta…").on_hover_text("Fija una carpeta del disco como favorita del catálogo").clicked()
                && let Some(d) = prefs::dialog().pick_folder()
                && !favorites.contains(&d)
            {
                favorites.push(d);
                changed = true;
            }
            if ui.button("↻").on_hover_text("Vuelve a leer las carpetas desplegadas").clicked() {
                let open: Vec<PathBuf> = self.cat.expanded.iter().cloned().collect();
                self.cat.listing.clear();
                for d in open {
                    self.cat_load(ctx, d);
                }
            }
        });
        ui.add_space(4.0);

        let mut recents: Vec<PathBuf> = Vec::new();
        for f in prefs::recent() {
            if let Some(d) = f.parent().map(Path::to_path_buf)
                && !recents.contains(&d)
                && !favorites.contains(&d)
                && recents.len() < 5
            {
                recents.push(d);
            }
        }
        let mut open_file = None;
        let mut unpin = None;
        let selected_h = match self.cat.selected.len() {
            0 => 0.0,
            1 => 96.0,
            _ => 60.0,
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - selected_h)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Carpeta de resultados").strong());
                match self.results_dir.clone() {
                    Some(d) => {
                        ui.label(format!("★ {}", name_of(&d))).on_hover_text(d.display().to_string());
                        if ui.small_button("Quitar").on_hover_text("Los resultados vuelven a guardarse junto a las nubes").clicked() {
                            self.cat.results = Some(PathBuf::new());
                        }
                    }
                    None => {
                        ui.weak("Sin fijar: los resultados van junto a las nubes. Pulsa con el botón derecho una carpeta y elige «Fijar como carpeta de resultados».");
                    }
                }
                for (title, roots, pinned) in [("Favoritos", &favorites, true), ("Carpetas recientes", &recents, false)] {
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new(title).strong());
                    if roots.is_empty() {
                        ui.weak(if pinned { "Ninguna: añade una carpeta." } else { "Ninguna." });
                    }
                    for r in roots {
                        self.cat_dir(ui, ctx, &t, r, &mut open_file, pinned.then_some(&mut unpin));
                    }
                }
            });
        if self.cat.selected.len() > 1 {
            ui.separator();
            ui.label(egui::RichText::new(format!("{} elementos seleccionados", self.cat.selected.len())).strong());
            if ui.button("Abrir en el mapa").clicked() {
                open_file = Some(PathBuf::new());
            }
        } else if let Some(p) = self.cat.selected.first().cloned().filter(|p| p.is_file()) {
            ui.separator();
            ui.label(egui::RichText::new(name_of(&p)).strong());
            ui.label(egui::RichText::new(p.display().to_string()).size(11.0).color(t.weak));
            if let Ok(m) = std::fs::metadata(&p) {
                ui.label(format!("{} · {}", crate::backstage::size_text(m.len()), kind(&ext_of(&p))));
            }
            if ui.button("Abrir en el mapa").clicked() {
                open_file = Some(p);
            }
        }
        if let Some(d) = self.cat.results.take() {
            self.set_results_dir(Some(d).filter(|d| !d.as_os_str().is_empty()));
        }
        if let Some(d) = unpin {
            favorites.retain(|f| *f != d);
            changed = true;
        }
        if changed {
            prefs::set_favorites(favorites);
        }
        if let Some(p) = open_file {
            let files = if p.as_os_str().is_empty() { self.cat.selected.clone() } else { vec![p] };
            self.open_files(ctx, expand(&files));
        }
    }

    /// Abre en el mapa el archivo del catálogo que se suelta fuera del panel.
    pub(crate) fn catalog_drop(&mut self, ctx: &egui::Context) {
        if egui::DragAndDrop::has_payload_of_type::<Vec<PathBuf>>(ctx) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if !ctx.input(|i| i.pointer.any_released()) {
            return;
        }
        let Some(p) = egui::DragAndDrop::take_payload::<Vec<PathBuf>>(ctx) else { return };
        let inside = ctx.pointer_interact_pos().is_none_or(|q| self.cat.panel.contains(q));
        if !inside {
            self.open_files(ctx, expand(&p));
        }
    }

    /// Fija (o quita) la carpeta de resultados del proyecto: los procesos la proponen para guardar y
    /// los productos de las nubes (MDT, CHM, MDS) se buscan en ella.
    pub(crate) fn set_results_dir(&mut self, dir: Option<PathBuf>) {
        self.tools.out_dir = dir.as_ref().map_or_else(String::new, |d| d.display().to_string());
        if let Some(d) = &dir {
            self.log(format!("Carpeta de resultados del proyecto: {}", d.display()));
        }
        self.results_dir = dir;
    }

    /// Alterna un elemento en la marca múltiple.
    fn cat_toggle(&mut self, p: &Path) {
        if let Some(i) = self.cat.selected.iter().position(|q| q == p) {
            self.cat.selected.remove(i);
        } else {
            self.cat.selected.push(p.to_path_buf());
        }
    }

    /// Empieza a arrastrar: si el elemento está marcado se lleva toda la marca, y si no, solo él.
    fn cat_drag(&mut self, ctx: &egui::Context, p: &Path) {
        if !self.cat.selected.iter().any(|q| q == p) {
            self.cat.selected = vec![p.to_path_buf()];
        }
        egui::DragAndDrop::set_payload(ctx, self.cat.selected.clone());
    }

    fn cat_load(&mut self, ctx: &egui::Context, dir: PathBuf) {
        if self.cat.listing.contains_key(&dir) {
            return;
        }
        self.cat.listing.insert(dir.clone(), Listing::Loading);
        let (tx, ctx) = (self.cat.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let l = read(&dir);
            let _ = tx.send((dir, l));
            ctx.request_repaint();
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn cat_dir(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        t: &Tokens,
        dir: &Path,
        open_file: &mut Option<PathBuf>,
        mut unpin: Option<&mut Option<PathBuf>>,
    ) {
        let open = self.cat.expanded.contains(dir);
        let label = if self.results_dir.as_deref() == Some(dir) { format!("★ {}", name_of(dir)) } else { name_of(dir) };
        let marked = self.cat.selected.iter().any(|q| q == dir);
        let r = ui.add(
            egui::Button::selectable(marked, format!("{} {label}", if open { "▾" } else { "▸" })).sense(egui::Sense::click_and_drag()),
        );
        let r = r.on_hover_text(dir.display().to_string());
        if r.drag_started() {
            self.cat_drag(ctx, dir);
        }
        if r.clicked() && ctx.input(|i| i.modifiers.command) {
            self.cat_toggle(dir);
        } else if r.clicked() {
            self.cat.selected = vec![dir.to_path_buf()];
            if open {
                self.cat.expanded.remove(dir);
            } else {
                self.cat.expanded.insert(dir.to_path_buf());
            }
        }
        r.context_menu(|ui| {
            if let Some(u) = unpin.as_deref_mut()
                && ui.button("Quitar de favoritos").clicked()
            {
                *u = Some(dir.to_path_buf());
                ui.close();
            }
            if ui.button("Añadir al mapa todo lo que contiene").clicked() {
                *open_file = Some(dir.to_path_buf());
                ui.close();
            }
            if ui.button("Fijar como carpeta de resultados").clicked() {
                self.cat.results = Some(dir.to_path_buf());
                ui.close();
            }
            if ui.button("Copiar la ruta").clicked() {
                ui.ctx().copy_text(dir.display().to_string());
                ui.close();
            }
        });
        if !self.cat.expanded.contains(dir) {
            return;
        }
        self.cat_load(ctx, dir.to_path_buf());
        ui.indent(("cat", dir), |ui| match self.cat.listing.get(dir) {
            None | Some(Listing::Loading) => {
                ui.weak("Leyendo…");
            }
            Some(Listing::Failed(e)) => {
                ui.colored_label(procwin::WARNING, format!("No se pudo leer: {e}"));
            }
            Some(Listing::Done(items)) => {
                let items: Vec<(PathBuf, bool, u64)> = items.iter().map(|i| (i.path.clone(), i.dir, i.size)).collect();
                if items.is_empty() {
                    ui.weak("Sin archivos que abrir.");
                }
                for (p, is_dir, size) in items {
                    if is_dir {
                        self.cat_dir(ui, ctx, t, &p, open_file, None);
                        continue;
                    }
                    let tag = kind(&ext_of(&p));
                    let selected = self.cat.selected.contains(&p);
                    let r = ui
                        .add(
                            egui::Button::selectable(selected, egui::RichText::new(format!("{tag}  {}", name_of(&p))))
                                .sense(egui::Sense::click_and_drag()),
                        )
                        .on_hover_text(format!("{} · {}", p.display(), crate::backstage::size_text(size)));
                    // arrastrar el archivo al mapa lo abre (ver `catalog_drop`)
                    if r.drag_started() {
                        self.cat_drag(ctx, &p);
                    }
                    if r.clicked() && ctx.input(|i| i.modifiers.command) {
                        self.cat_toggle(&p);
                    } else if r.clicked() {
                        self.cat.selected = vec![p.clone()];
                    }
                    if r.double_clicked() {
                        *open_file = Some(p.clone());
                    }
                    r.context_menu(|ui| {
                        if ui.button("Añadir al mapa").clicked() {
                            *open_file = Some(p.clone());
                            ui.close();
                        }
                        if ui.button("Copiar la ruta").clicked() {
                            ui.ctx().copy_text(p.display().to_string());
                            ui.close();
                        }
                    });
                }
            }
        });
    }
}

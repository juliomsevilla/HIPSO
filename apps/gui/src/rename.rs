//! Cambiar el nombre de una capa, un ráster o una nube desde Contenido. El nombre es el del
//! fichero: se renombra en disco junto con los que lo acompañan, y por eso se avisa antes de que
//! no se puede deshacer. Una capa que solo está en memoria cambia únicamente de nombre.

use super::*;
use std::path::{Path, PathBuf};

pub struct Rename {
    path: PathBuf,
    /// La capa sin fichero a la que se cambia el nombre.
    memory: Option<String>,
    cloud: bool,
    /// El nombre nuevo, sin la extensión.
    text: String,
    error: Option<String>,
}

fn lower_ext(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// El fichero y los que lo acompañan, cada uno con el nombre que tendrá cuando el principal pase a
/// llamarse `stem`.
fn moves(path: &Path, stem: &str) -> Vec<(PathBuf, PathBuf)> {
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    let main = ext.as_ref().map_or(stem.to_string(), |e| format!("{stem}.{e}"));
    let new = path.with_file_name(&main);
    let mut v = vec![(path.to_path_buf(), new.clone())];
    // los que añaden su extensión al nombre completo: «mdt.tif.aux.xml»
    for extra in ["aux.xml", "ovr", "xml"] {
        let name = |p: &Path| {
            let mut s = p.as_os_str().to_os_string();
            s.push(format!(".{extra}"));
            PathBuf::from(s)
        };
        v.push((name(path), name(&new)));
    }
    // los que comparten el nombre sin la extensión
    let companions: &[&str] = match lower_ext(path).as_str() {
        "shp" => &["shx", "dbf", "prj", "cpg", "sbn", "sbx", "qix", "qpj", "qml", "qmd"],
        "tif" | "tiff" => &["tfw", "tifw", "wld", "prj", "ovr"],
        "jp2" | "j2k" | "j2c" => &["j2w", "wld", "prj"],
        "png" => &["pgw", "wld", "prj"],
        "jpg" | "jpeg" => &["jgw", "wld", "prj"],
        "asc" | "bil" | "bsq" | "bip" | "img" | "flt" => &["hdr", "prj", "wld"],
        "las" | "laz" => &["lax", "prj"],
        _ => &[],
    };
    // un `.prj` junto a un shapefile del mismo nombre es de este, no del ráster ni de la nube
    let shared = lower_ext(path) != "shp" && path.with_extension("shp").is_file();
    for c in companions {
        if shared && *c == "prj" {
            continue;
        }
        for c in [(*c).to_string(), c.to_ascii_uppercase()] {
            v.push((
                path.with_extension(&c),
                path.with_file_name(format!("{stem}.{c}")),
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|(old, _)| old.is_file() && seen.insert(old.canonicalize().unwrap_or_else(|_| old.clone())));
    v
}

/// Renombra el fichero y sus acompañantes. Si alguno falla, devuelve los ya movidos a su nombre
/// anterior. Nunca sobrescribe.
fn rename_files(path: &Path, stem: &str) -> Result<PathBuf, String> {
    let stem = stem.trim();
    if stem.is_empty() || stem.starts_with('.') || stem.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("Ese nombre no vale para un fichero.".into());
    }
    let list = moves(path, stem);
    let Some((_, new)) = list.first().cloned() else {
        return Err("El fichero ya no está en su sitio.".into());
    };
    if new == path {
        return Err("Es el nombre que ya tiene.".into());
    }
    for (old, to) in &list {
        // cambiar solo mayúsculas en un disco que no las distingue «ya existe»: es el mismo
        let same = old.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
        if to.exists() && !same {
            return Err(format!("Ya existe «{}»: elige otro nombre.", to.display()));
        }
    }
    for (k, (old, to)) in list.iter().enumerate() {
        if let Err(e) = std::fs::rename(old, to) {
            for (old, to) in list[..k].iter().rev() {
                let _ = std::fs::rename(to, old);
            }
            return Err(format!("No se pudo renombrar «{}»: {e}", old.display()));
        }
    }
    Ok(new)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned())
}

impl App {
    pub fn ask_layer_rename(&mut self, k: usize) {
        let Some(r) = self.refs.get(k) else { return };
        let on_disk = r.path.is_file();
        self.renaming = Some(Rename {
            path: if on_disk { r.path.clone() } else { PathBuf::new() },
            memory: (!on_disk).then(|| r.name.clone()),
            cloud: false,
            text: if on_disk { hipso_core::paths::stem(&r.path) } else { r.name.clone() },
            error: None,
        });
    }

    pub fn ask_cloud_rename(&mut self, k: usize) {
        let Some(p) = self.clouds.get(k) else { return };
        self.renaming = Some(Rename {
            path: p.clone(),
            memory: None,
            cloud: true,
            text: hipso_core::paths::stem(p),
            error: None,
        });
    }

    /// Por qué no se puede renombrar ahora, si hay un motivo.
    fn rename_blocked(&self, cloud: bool) -> Option<&'static str> {
        if self.running.is_some() || !self.cli.running_is_empty() {
            return Some("Hay un proceso en marcha: espera a que termine.");
        }
        if cloud {
            if self.loading.is_some() {
                return Some("Se están cargando las nubes.");
            }
            let unsaved = self.ed.session.as_ref().is_some_and(|s| s.edits.len() > self.ed.saved)
                || self.ed.toggled
                || self.ed.session_file.as_ref().is_some_and(|p| p.is_file());
            if unsaved {
                return Some("Hay ediciones de puntos sin guardar: guárdalas o descártalas antes, porque quedarían ligadas al nombre anterior.");
            }
        }
        None
    }

    /// Cambia el nombre y pone al día todo lo que apuntaba al anterior, también los grupos.
    fn apply_rename(&mut self, ctx: &egui::Context, d: &Rename) -> Result<(), String> {
        let layers: Vec<String> = self.refs.iter().map(crate::groups::layer_key).collect();
        let clouds = self.clouds.clone();
        let done = self.apply_rename_files(ctx, d);
        if done.is_ok() {
            for (k, old) in layers.iter().enumerate() {
                if let Some(r) = self.refs.get(k) {
                    let new = crate::groups::layer_key(r);
                    if &new != old {
                        self.rekey_groups(old, &new);
                    }
                }
            }
            for (k, old) in clouds.iter().enumerate() {
                if let Some(new) = self.clouds.get(k).filter(|n| *n != old) {
                    let new = crate::groups::cloud_key(new);
                    self.rekey_groups(&crate::groups::cloud_key(old), &new);
                }
            }
        }
        done
    }

    fn apply_rename_files(&mut self, ctx: &egui::Context, d: &Rename) -> Result<(), String> {
        if let Some(old) = &d.memory {
            let new = d.text.trim().to_string();
            if new.is_empty() {
                return Err("Escribe un nombre.".into());
            }
            for r in self.refs.iter_mut().filter(|r| r.path.as_os_str().is_empty() || !r.path.is_file()) {
                if &r.name == old {
                    r.name.clone_from(&new);
                }
            }
            self.rename_links(old, &new);
            return Ok(());
        }
        let new = rename_files(&d.path, &d.text)?;
        let (before, after) = (file_name(&d.path), file_name(&new));
        let mut renamed = Vec::new();
        for r in self.refs.iter_mut().filter(|r| r.path == d.path) {
            r.path.clone_from(&new);
            // una tabla de GeoPackage conserva su « · tabla»
            if let Some(rest) = r.name.strip_prefix(&before) {
                let name = format!("{after}{rest}");
                renamed.push((r.name.clone(), name.clone()));
                r.name = name;
            }
            if let RefKind::Image(il) = &mut r.kind {
                Arc::make_mut(&mut il.pyr).moved_to(&new);
            }
        }
        for (old, name) in renamed {
            self.rename_links(&old, &name);
        }
        if let Some(code) = self.crs_given.remove(&d.path) {
            self.crs_given.insert(new.clone(), code);
        }
        self.crs_cache.clear();
        if d.cloud {
            for c in self.clouds.iter_mut().filter(|c| **c == d.path) {
                c.clone_from(&new);
            }
            // la nube se vuelve a leer con su nombre nuevo, sin mover la vista
            self.hold_view = true;
            self.reload(ctx);
        }
        self.log(format!("«{before}» se llama ahora «{after}»"));
        Ok(())
    }

    fn rename_links(&mut self, old: &str, new: &str) {
        for l in &mut self.links {
            for side in [&mut l.parent, &mut l.child] {
                if side == old {
                    new.clone_into(side);
                }
            }
        }
    }

    pub fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.renaming.take() else {
            return;
        };
        let blocked = self.rename_blocked(d.cloud);
        let accent = self.tokens().accent;
        let (mut open, mut accept) = (true, false);
        egui::Window::new("Cambiar el nombre")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_max_width(440.0);
                if d.memory.is_none() {
                    ui.label(d.path.display().to_string());
                }
                ui.horizontal(|ui| {
                    ui.label("Nombre nuevo");
                    let r = ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(260.0));
                    if r.changed() {
                        d.error = None;
                    }
                    accept |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if d.memory.is_none()
                        && let Some(e) = d.path.extension()
                    {
                        ui.label(format!(".{}", e.to_string_lossy()));
                    }
                });
                if d.memory.is_none() {
                    ui.label(
                        egui::RichText::new("Se cambiará el nombre del fichero en el disco, y el de los que lo acompañan. Es un cambio irreversible: no se puede deshacer, y los proyectos u otros programas que usen el nombre anterior dejarán de encontrarlo.")
                            .color(crate::procwin::WARNING),
                    );
                }
                if let Some(m) = blocked.map(str::to_string).or_else(|| d.error.clone()) {
                    ui.label(egui::RichText::new(m).color(crate::procwin::WARNING).strong());
                }
                ui.horizontal(|ui| {
                    let text = if d.memory.is_some() { "Cambiar el nombre" } else { "Renombrar el fichero" };
                    accept |= ui
                        .add_enabled(blocked.is_none(), crate::procwin::primary(text, accent))
                        .clicked();
                    if ui.button("Cancelar").clicked() {
                        accept = false;
                        self.renaming = None;
                        d.text.clear();
                    }
                });
            });
        if !open || d.text.is_empty() && !accept {
            return;
        }
        if accept && blocked.is_none() {
            match self.apply_rename(ctx, &d) {
                Ok(()) => return,
                Err(e) => d.error = Some(e),
            }
        }
        self.renaming = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shapefile_moves_with_its_companions_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("hipso_nombre_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n);
        for n in ["a.shp", "a.shx", "a.dbf", "a.prj", "a.tif", "a.tif.aux.xml", "ocupado.dbf"] {
            std::fs::write(at(n), n).unwrap();
        }
        // el .prj es del shapefile: el ráster del mismo nombre no se lo lleva
        assert_eq!(rename_files(&at("a.tif"), "r").unwrap(), at("r.tif"));
        assert!(at("r.tif.aux.xml").is_file() && at("a.prj").is_file());
        assert!(rename_files(&at("a.shp"), "ocupado").is_err());
        assert!(rename_files(&at("a.shp"), "x/y").is_err());
        assert!(at("a.shp").is_file() && at("a.dbf").is_file());
        rename_files(&at("a.shp"), "b").unwrap();
        for n in ["b.shp", "b.shx", "b.dbf", "b.prj"] {
            assert!(at(n).is_file(), "{n}");
        }
        assert!(!at("a.shp").exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}

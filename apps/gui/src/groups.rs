//! Grupos con nombre en el explorador: un conjunto de rásteres y capas vectoriales, o de nubes de
//! puntos, que se muestra, se mueve y se procesa como uno. El grupo no cambia lo que hay abierto: es
//! una forma de agrupar lo ya cargado.
//!
//! Los miembros se guardan por clave (archivo y nombre de la capa, o ruta de la nube) y no por
//! posición: así sobreviven a reordenar, quitar capas o abrir un proyecto cuyas imágenes llegan
//! después.

use super::*;
use std::collections::HashSet;

pub struct Group {
    pub id: u32,
    pub name: String,
    /// De nubes de puntos; si no, de capas ráster y vectoriales.
    pub cloud: bool,
    pub keys: HashSet<String>,
}

/// Lo que identifica una capa dentro de un grupo. El nombre distingue las tablas de un mismo
/// GeoPackage, que comparten archivo.
pub fn layer_key(r: &RefLayer) -> String {
    format!("{}\0{}", r.path.display(), r.name)
}

pub fn cloud_key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// El grupo de cada capa, por índice.
pub fn layer_groups(groups: &[Group], refs: &[RefLayer]) -> Vec<Option<usize>> {
    refs.iter()
        .map(|r| {
            let key = layer_key(r);
            groups
                .iter()
                .position(|g| !g.cloud && g.keys.contains(&key))
        })
        .collect()
}

impl App {
    /// Crea un grupo con estas claves; las que estuvieran en otro grupo pasan a este.
    pub fn add_group(&mut self, name: String, cloud: bool, keys: HashSet<String>) -> u32 {
        for g in &mut self.groups {
            if g.cloud == cloud {
                g.keys.retain(|k| !keys.contains(k));
            }
        }
        self.groups
            .retain(|g| !g.keys.is_empty() || g.cloud != cloud);
        self.next_group += 1;
        let id = self.next_group;
        self.groups.push(Group {
            id,
            name,
            cloud,
            keys,
        });
        id
    }

    /// Un grupo nuevo con nombre provisional, y se pide el nombre.
    fn new_group(&mut self, cloud: bool, keys: HashSet<String>) {
        let n = self.groups.iter().filter(|g| g.cloud == cloud).count() + 1;
        let name = format!("Grupo {n}");
        let id = self.add_group(name.clone(), cloud, keys);
        self.group_rename = Some((id, name));
    }

    /// Reúne las capas seleccionadas en un grupo nuevo y pide su nombre.
    pub fn group_selected_layers(&mut self) {
        let keys: HashSet<String> = self
            .sel_layers
            .iter()
            .filter_map(|k| self.refs.get(*k))
            .filter(|r| !matches!(r.kind, RefKind::Splat(_)))
            .map(layer_key)
            .collect();
        if keys.len() > 1 {
            self.new_group(false, keys);
        }
    }

    pub fn group_selected_clouds(&mut self) {
        let keys: HashSet<String> = self
            .clouds
            .iter()
            .filter(|p| self.sel_clouds.contains(*p))
            .map(|p| cloud_key(p))
            .collect();
        if keys.len() > 1 {
            self.new_group(true, keys);
        }
    }

    pub fn group_all_clouds(&mut self) {
        let keys: HashSet<String> = self.clouds.iter().map(|p| cloud_key(p)).collect();
        if keys.len() > 1 {
            self.new_group(true, keys);
        }
    }

    /// Quita los grupos que se han quedado sin nada abierto (se cerró todo lo que tenían).
    pub fn prune_groups(&mut self) {
        let dead: Vec<u32> = self
            .groups
            .iter()
            .filter(|g| {
                if g.cloud {
                    self.group_clouds(g.id).is_empty()
                } else {
                    self.group_layers(g.id).is_empty()
                }
            })
            .map(|g| g.id)
            .collect();
        self.groups.retain(|g| !dead.contains(&g.id));
    }

    /// Deshace el grupo; sus capas o nubes se quedan abiertas.
    pub fn ungroup(&mut self, id: u32) {
        self.groups.retain(|g| g.id != id);
    }

    /// Saca las capas seleccionadas del grupo en que estén.
    pub fn leave_group_layers(&mut self) {
        let keys: Vec<String> = self
            .sel_layers
            .iter()
            .filter_map(|k| self.refs.get(*k))
            .map(layer_key)
            .collect();
        for g in self.groups.iter_mut().filter(|g| !g.cloud) {
            g.keys.retain(|k| !keys.contains(k));
        }
        self.groups.retain(|g| g.cloud || !g.keys.is_empty());
    }

    pub fn leave_group_cloud(&mut self, p: &Path) {
        let key = cloud_key(p);
        for g in self.groups.iter_mut().filter(|g| g.cloud) {
            g.keys.remove(&key);
        }
        self.groups.retain(|g| !g.cloud || !g.keys.is_empty());
    }

    /// Las capas abiertas que son del grupo, por índice, en el orden de la lista.
    pub fn group_layers(&self, id: u32) -> Vec<usize> {
        let Some(g) = self.groups.iter().find(|g| g.id == id) else {
            return Vec::new();
        };
        (0..self.refs.len())
            .filter(|k| g.keys.contains(&layer_key(&self.refs[*k])))
            .collect()
    }

    /// Las nubes abiertas que son del grupo, por índice de `clouds`.
    pub fn group_clouds(&self, id: u32) -> Vec<usize> {
        let Some(g) = self.groups.iter().find(|g| g.id == id) else {
            return Vec::new();
        };
        (0..self.clouds.len())
            .filter(|k| g.keys.contains(&*self.clouds[*k].to_string_lossy()))
            .collect()
    }

    /// Selecciona todas las capas del grupo, para que las órdenes de la selección sean las del grupo.
    pub fn select_group(&mut self, id: u32) {
        let members = self.group_layers(id);
        if let Some(last) = members.last().copied() {
            self.sel_layers = members.into_iter().collect();
            self.sel_layer = Some(last);
        }
    }

    pub fn group_of_cloud(&self, p: &Path) -> Option<usize> {
        let key = p.to_string_lossy();
        self.groups
            .iter()
            .position(|g| g.cloud && g.keys.contains(&*key))
    }

    /// Lo que se puede elegir como entrada de las herramientas de nubes: los grupos y las nubes
    /// seleccionadas, con cuántas son.
    pub fn cloud_scopes(&self) -> Vec<(u32, String, usize)> {
        let mut v: Vec<(u32, String, usize)> = self
            .groups
            .iter()
            .filter(|g| g.cloud)
            .map(|g| (g.id, g.name.clone(), self.group_clouds(g.id).len()))
            .filter(|s| s.2 > 0)
            .collect();
        let selected = self
            .clouds
            .iter()
            .filter(|p| self.sel_clouds.contains(*p))
            .count();
        if selected > 0 && selected < self.clouds.len() {
            v.push((
                crate::tools::SCOPE_SELECTED,
                "Nubes seleccionadas".into(),
                selected,
            ));
        }
        v
    }

    /// Las nubes sobre las que trabaja la herramienta abierta, según lo elegido en «Aplicar a»; si
    /// lo elegido ya no existe vuelven a ser todas.
    pub fn scoped_clouds(&self) -> Vec<PathBuf> {
        let picked: Option<Vec<PathBuf>> = match self.tools.scope {
            Some(crate::tools::SCOPE_SELECTED) => Some(
                self.cloud_stack()
                    .into_iter()
                    .map(|k| self.clouds[k].clone())
                    .filter(|p| self.sel_clouds.contains(p))
                    .collect(),
            ),
            Some(id) => Some(
                self.group_clouds(id)
                    .into_iter()
                    .map(|k| self.clouds[k].clone())
                    .collect(),
            ),
            None => None,
        };
        picked
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| self.clouds.clone())
    }

    /// Cambia una clave por otra en todos los grupos (el archivo se ha renombrado).
    pub fn rekey_groups(&mut self, old: &str, new: &str) {
        for g in &mut self.groups {
            if g.keys.remove(old) {
                g.keys.insert(new.to_string());
            }
        }
    }

    /// Los grupos que tienen algo abierto, para guardarlos en el proyecto.
    pub fn live_groups(&self) -> Vec<(&Group, Vec<String>)> {
        self.groups
            .iter()
            .filter_map(|g| {
                let paths: Vec<String> = if g.cloud {
                    self.group_clouds(g.id)
                        .into_iter()
                        .map(|k| cloud_key(&self.clouds[k]))
                        .collect()
                } else {
                    self.group_layers(g.id)
                        .into_iter()
                        .map(|k| layer_key(&self.refs[k]))
                        .collect()
                };
                (!paths.is_empty()).then_some((g, paths))
            })
            .collect()
    }

    /// La ventana para cambiar el nombre de un grupo. Solo es del explorador: no toca ningún archivo.
    pub fn group_rename_window(&mut self, ctx: &egui::Context) {
        let Some((id, mut text)) = self.group_rename.take() else {
            return;
        };
        if !self.groups.iter().any(|g| g.id == id) {
            return;
        }
        let accent = self.tokens().accent;
        let (mut open, mut accept, mut cancel) = (true, false, false);
        egui::Window::new("Nombre del grupo")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_max_width(360.0);
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(300.0));
                if ui.memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                accept |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    accept |= ui
                        .add_enabled(
                            !text.trim().is_empty(),
                            crate::procwin::primary("Aceptar", accent),
                        )
                        .clicked();
                    cancel |= ui.button("Cancelar").clicked();
                });
            });
        if cancel || !open {
            return;
        }
        if accept && !text.trim().is_empty() {
            if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
                g.name = text.trim().to_string();
            }
            return;
        }
        self.group_rename = Some((id, text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(name: &str) -> RefLayer {
        RefLayer {
            name: name.to_string(),
            path: PathBuf::from(format!("/tmp/{name}.shp")),
            kind: RefKind::Vector(Box::new(layers::VecLayer::new(
                view::VectorData::default(),
                view::GeomKind::Polygon,
            ))),
            visible: true,
            opacity: 1.0,
        }
    }

    fn grp(id: u32, cloud: bool, keys: &[&str]) -> Group {
        Group {
            id,
            name: format!("g{id}"),
            cloud,
            keys: keys.iter().map(|k| k.to_string()).collect(),
        }
    }

    #[test]
    fn a_cloud_group_finds_its_members_by_path() {
        let mut a = App::default();
        a.clouds = vec!["a.laz".into(), "b.laz".into(), "c.laz".into()];
        a.groups.push(grp(1, true, &["a.laz", "c.laz"]));
        assert_eq!(a.group_clouds(1), vec![0, 2]);
        assert_eq!(a.group_of_cloud(Path::new("b.laz")), None);
        assert_eq!(a.group_of_cloud(Path::new("c.laz")), Some(0));
    }

    #[test]
    fn grouping_all_clouds_and_toggling_one_past_64_works() {
        let mut a = App::default();
        a.clouds = (0..70).map(|n| PathBuf::from(format!("{n}.laz"))).collect();
        a.group_all_clouds();
        assert_eq!(a.groups.len(), 1);
        assert_eq!(a.group_clouds(a.groups[0].id).len(), 70);
        a.style.files.toggle(69);
        assert!(!a.style.files.contains(69) && a.style.files.contains(68));
        a.drop_cloud(0);
        assert!(!a.style.files.contains(68) && a.style.files.contains(67));
    }

    #[test]
    fn cloud_groups_stay_together_in_the_drawing_order() {
        let mut a = App::default();
        a.clouds = ["a", "b", "c", "d"]
            .iter()
            .map(|n| PathBuf::from(format!("{n}.laz")))
            .collect();
        a.groups.push(grp(1, true, &["a.laz", "c.laz"]));
        // la pila va de arriba a abajo: sin grupos, las nubes nuevas encima
        let stack: Vec<&str> = a
            .cloud_stack()
            .into_iter()
            .map(|k| a.clouds[k].to_str().unwrap())
            .collect();
        assert_eq!(stack, ["a.laz", "c.laz", "b.laz", "d.laz"]);
    }

    #[test]
    fn layers_join_a_group_by_file_and_name_and_leave_it() {
        let mut a = App::default();
        for n in ["a", "b", "c"] {
            a.add_ref(layer(n), false);
        }
        a.sel_layers = [0, 2].into_iter().collect();
        a.sel_layer = Some(2);
        a.group_selected_layers();
        assert_eq!(a.groups.len(), 1);
        let id = a.groups[0].id;
        assert_eq!(a.group_layers(id), vec![0, 2]);
        // quitar una capa de la lista no descoloca a las demás
        a.remove_ref(0);
        assert_eq!(a.group_layers(id).len(), 1);
        a.sel_layers = [1].into_iter().collect();
        a.leave_group_layers();
        a.prune_groups();
        assert!(a.groups.is_empty());
    }

    #[test]
    fn a_layer_belongs_to_one_group_only() {
        let mut a = App::default();
        for n in ["a", "b", "c"] {
            a.add_ref(layer(n), false);
        }
        a.sel_layers = [0, 1].into_iter().collect();
        a.group_selected_layers();
        a.sel_layers = [1, 2].into_iter().collect();
        a.group_selected_layers();
        let ids: Vec<u32> = a.groups.iter().map(|g| g.id).collect();
        assert_eq!(a.group_layers(ids[0]), vec![0]);
        assert_eq!(a.group_layers(ids[1]), vec![1, 2]);
    }

    #[test]
    fn groups_survive_saving_and_opening_a_project() {
        let dir = std::env::temp_dir().join(format!("hipso_grupos_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("obra.hipso");
        let mut a = App::default();
        for n in ["a", "b", "c"] {
            a.add_ref(layer(n), false);
        }
        a.clouds = vec!["x.laz".into(), "y.laz".into()];
        a.sel_layers = [0, 2].into_iter().collect();
        a.sel_layer = Some(2);
        a.group_selected_layers();
        a.groups[0].name = "Cosechas".into();
        a.sel_clouds = a.clouds.iter().cloned().collect();
        a.group_selected_clouds();
        a.groups[1].name = "Norte".into();
        a.project_file = Some(file.clone());
        a.save_project(false);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"groups\"") && text.contains("Cosechas") && text.contains("Norte"));
        let mut b = App::default();
        b.open_project(&egui::Context::default(), &file);
        let names: Vec<(&str, bool, usize)> = b
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.cloud, g.keys.len()))
            .collect();
        assert_eq!(names, [("Cosechas", false, 2), ("Norte", true, 2)]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rekeying_follows_a_renamed_file() {
        let mut a = App::default();
        a.groups.push(grp(1, true, &["a.laz"]));
        a.rekey_groups("a.laz", "z.laz");
        assert!(a.groups[0].keys.contains("z.laz"));
    }
}

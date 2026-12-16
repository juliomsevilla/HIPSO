//! Proyectos: un archivo `.hipso` (JSON) que recuerda qué nubes y capas están abiertas, en qué
//! orden, cómo se muestran y adónde miran las vistas, de modo que una sesión empiece de nuevo desde
//! ahí. Guarda rutas, no datos: los archivos se quedan donde están.

use super::*;
use hipso_core::json::{Json, quote};

pub const EXT: &str = "hipso";
/// La extensión que tenían los proyectos antes de que el programa se llamara HIPSO: se siguen
/// leyendo, nunca se escriben.
pub const LEGACY_EXT: &str = "elp";

/// Si el archivo es un proyecto, en el formato actual o en el anterior.
pub fn is_project(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case(LEGACY_EXT))
}
const LAYOUTS: [Layout; 4] = [
    Layout::Plan,
    Layout::PlanProfile,
    Layout::View3d,
    Layout::All,
];

fn text(p: &Path) -> String {
    quote(&p.to_string_lossy())
}

impl App {
    /// Guarda el proyecto. Con `ask` o sin archivo conocido pide dónde; si no, reescribe el que se
    /// abrió o se guardó antes.
    pub fn save_project(&mut self, ask: bool) {
        let file = match self.project_file.clone().filter(|_| !ask) {
            Some(f) => f,
            None => {
                let Some(f) = crate::prefs::dialog()
                    .add_filter(format!("Proyecto de {}", crate::brand::NAME), &[EXT])
                    .set_file_name(format!("proyecto.{EXT}"))
                    .save_file()
                else {
                    return;
                };
                f
            }
        };
        // en el orden de dibujo, que es el que se recupera al abrirlo
        let clouds: Vec<String> = self.cloud_stack().into_iter().map(|k| text(&self.clouds[k])).collect();
        let layers: Vec<String> = self
            .refs
            .iter()
            .enumerate()
            .map(|(k, r)| {
                // una tabla de GeoPackage se distingue por el « · tabla» que lleva su nombre
                let filter = match &r.kind {
                    RefKind::Vector(v) => v.filter.as_deref().map_or(String::new(), |c| format!(",\"filter\":{}", quote(c))),
                    _ => String::new(),
                };
                let table = match (&r.kind, r.name.split_once(" · ")) {
                    (RefKind::Vector(_), Some((_, t))) => quote(t),
                    _ => "null".to_string(),
                };
                let splat = match &r.kind {
                    RefKind::Splat(l) => format!(
                        ",\"splat\":{}",
                        l.settings(self.splat_win.as_ref() == Some(&r.path)).json()
                    ),
                    _ => String::new(),
                };
                let style = self
                    .style_json(k)
                    .map_or(String::new(), |s| format!(",\"style\":{s}"));
                format!(
                    "{{\"path\":{},\"table\":{},\"visible\":{},\"opacity\":{:?}{filter}{splat}{style}}}",
                    text(&r.path),
                    table,
                    r.visible,
                    r.opacity
                )
            })
            .collect();
        let groups: Vec<String> = self
            .live_groups()
            .into_iter()
            .map(|(g, keys)| {
                let members: Vec<String> = keys
                    .iter()
                    .map(|k| match k.split_once('\0') {
                        Some((p, n)) if !g.cloud => {
                            format!("{{\"path\":{},\"name\":{}}}", quote(p), quote(n))
                        }
                        _ => quote(k),
                    })
                    .collect();
                format!(
                    "{{\"name\":{},\"cloud\":{},\"members\":[{}]}}",
                    quote(&g.name),
                    g.cloud,
                    members.join(",")
                )
            })
            .collect();
        let mut given: Vec<(&PathBuf, &u16)> = self.crs_given.iter().collect();
        given.sort();
        let given: Vec<String> = given
            .into_iter()
            .map(|(p, code)| format!("{{\"path\":{},\"epsg\":{code}}}", text(p)))
            .collect();
        let basemap = match &self.basemap {
            Some(b) => {
                let web: Vec<String> = b
                    .web
                    .iter()
                    .map(|l| {
                        format!(
                            "{{\"name\":{},\"template\":{},\"credit\":{},\"max_zoom\":{},\"on\":{},\"opacity\":{:?}}}",
                            quote(&l.name),
                            quote(&l.template),
                            quote(&l.credit),
                            l.max_zoom,
                            l.on,
                            l.opacity
                        )
                    })
                    .collect();
                format!(
                    ",\n\"basemap\":{{\"on\":{},\"provider\":{},\"custom\":{},\"web\":[{}]}}",
                    b.on,
                    b.provider,
                    quote(&b.custom),
                    web.join(",")
                )
            }
            None => String::new(),
        };
        let links: Vec<String> = self
            .links
            .iter()
            .map(|l| {
                format!(
                    "{{\"name\":{},\"parent\":{},\"parent_field\":{},\"child\":{},\"child_field\":{}}}",
                    quote(&l.name),
                    quote(&l.parent),
                    quote(&l.parent_field),
                    quote(&l.child),
                    quote(&l.child_field)
                )
            })
            .collect();
        let basemap = format!(
            "{basemap},\n\"links\":[{}],\n\"groups\":[{}]",
            links.join(","),
            groups.join(",")
        );
        // el sistema del mapa cuando lo fija el trabajo y no una nube
        let view = match (self.clouds.is_empty(), self.work_crs) {
            (true, Some(c)) => format!(",\n\"view_crs\":{c}"),
            _ => String::new(),
        };
        let view = match &self.results_dir {
            Some(d) => format!("{view},\n\"results_dir\":{}", text(d)),
            None => view,
        };
        let view = if self.bookmarks.is_empty() {
            view
        } else {
            let marks: Vec<String> = self
                .bookmarks
                .iter()
                .map(|b| format!("{{\"name\":{},\"plan\":[{:?},{:?},{:?}]}}", quote(&b.name), b.plan.cx, b.plan.cy, b.plan.scale))
                .collect();
            format!("{view},\n\"bookmarks\":[{}]", marks.join(","))
        };
        let view = if self.swipe.layers.is_empty() && !self.swipe.cloud && !self.swipe.basemap {
            view
        } else {
            let s = &self.swipe;
            let layers: Vec<String> = s.layers.iter().map(|p| text(p)).collect();
            format!(
                "{view},\n\"swipe\":{{\"on\":{},\"frac\":{:?},\"vertical\":{},\"flip\":{},\"cloud\":{},\"basemap\":{},\"layers\":[{}]}}",
                s.on,
                s.frac,
                s.vertical,
                s.flip,
                s.cloud,
                s.basemap,
                layers.join(",")
            )
        };
        let layout = LAYOUTS.iter().position(|l| *l == self.layout).unwrap_or(0);
        let (p, o) = (&self.plan, &self.orbit);
        let body = format!(
            "{{\"version\":1,\n\"clouds\":[{}],\n\"layers\":[{}],\n\"layout\":{layout},\n\
             \"plan\":[{:?},{:?},{:?}],\n\"orbit\":[{:?},{:?},{:?}],\n\"point_size\":{},\"dot_scale\":{:?},\n\
             \"color\":\"{:?}\",\"crs\":[{}]{view}{basemap}}}\n",
            clouds.join(","),
            layers.join(",\n"),
            p.cx,
            p.cy,
            p.scale,
            o.yaw,
            o.pitch,
            o.exaggeration,
            self.style.point_size,
            self.style.dot_scale,
            self.style.color_by,
            given.join(",")
        );
        match hipso_core::paths::write_atomic(&file, body) {
            Ok(()) => {
                self.log(format!("Proyecto guardado: {}", file.display()));
                // el proyecto guardado pasa a los recientes (las pruebas no tocan las preferencias reales)
                #[cfg(not(test))]
                crate::prefs::opened(std::slice::from_ref(&file));
                self.project_file = Some(file);
            }
            Err(e) => self.log(format!("No se pudo guardar el proyecto: {e}")),
        }
    }

    pub fn open_project_dialog(&mut self, ctx: &egui::Context) {
        if let Some(f) = crate::prefs::dialog()
            .add_filter(
                format!("Proyecto de {}", crate::brand::NAME),
                &[EXT, LEGACY_EXT],
            )
            .pick_file()
        {
            self.open_project(ctx, &f);
        }
    }

    /// Devuelve a la capa `k` la visibilidad, la opacidad y la simbología que guardó el proyecto.
    pub fn restore_layer(&mut self, ctx: &egui::Context, k: usize, saved: &Json) {
        if let Some(style) = saved.get("style") {
            for note in self.apply_style(ctx, k, style, crate::style_copy::Values::Saved) {
                let name = self.refs[k].name.clone();
                self.log(format!("Simbología de «{name}»: {note}"));
            }
        }
        if let Some(r) = self.refs.get_mut(k) {
            r.visible = saved.get("visible") != Some(&Json::Bool(false));
            r.opacity = saved
                .get("opacity")
                .and_then(Json::as_f64)
                .map_or(1.0, |v| v as f32);
        }
    }

    /// Cierra lo que está abierto y abre lo que lista el proyecto; los archivos que ya no están se
    /// saltan y se nombran en el registro.
    pub fn open_project(&mut self, ctx: &egui::Context, file: &Path) {
        let parsed = std::fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|t| Json::parse(&t).map_err(|e| e.to_string()));
        let j = match parsed {
            Ok(j) if j.get("version").is_some() => j,
            Ok(_) => return self.fail("Ese archivo no es un proyecto de este programa."),
            Err(e) => return self.fail(format!("No se pudo leer el proyecto: {e}")),
        };
        // un proyecto con la extensión anterior se lee, pero nunca se reescribe: Ctrl+S pedirá archivo
        self.project_file = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(EXT))
            .then(|| file.to_path_buf());
        let nums = |k: &str| -> Vec<f64> {
            j.get(k)
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(Json::as_f64).collect())
                .unwrap_or_default()
        };
        self.act(ctx, Action::CloseAll);
        while !self.refs.is_empty() {
            self.remove_ref(0);
        }
        // un proyecto sin carpeta de resultados deja los procesos junto a las nubes
        let results = j.get("results_dir").and_then(Json::as_str).map(PathBuf::from).filter(|d| d.is_dir());
        self.set_results_dir(results);
        self.bookmarks = j
            .get("bookmarks")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|b| {
                        let name = b.get("name").and_then(Json::as_str)?.to_string();
                        let p: Vec<f64> = b.get("plan").and_then(Json::as_array)?.iter().filter_map(Json::as_f64).collect();
                        let [cx, cy, scale] = p[..] else { return None };
                        Some(crate::compare::Bookmark { name, plan: Plan { cx, cy, scale } })
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.swipe = j
            .get("swipe")
            .map(|s| {
                let flag = |k: &str| s.get(k) == Some(&Json::Bool(true));
                crate::compare::Swipe {
                    on: flag("on"),
                    frac: s.get("frac").and_then(Json::as_f64).map_or(0.5, |v| (v as f32).clamp(0.02, 0.98)),
                    vertical: s.get("vertical") != Some(&Json::Bool(false)),
                    flip: flag("flip"),
                    cloud: flag("cloud"),
                    basemap: flag("basemap"),
                    layers: s
                        .get("layers")
                        .and_then(Json::as_array)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|p| p.as_str().map(PathBuf::from))
                        .collect(),
                }
            })
            .unwrap_or_default();
        self.plan_3d = None;
        if let Some(l) = j.get("layout").and_then(Json::as_f64) {
            self.layout = LAYOUTS[(l as usize).min(3)];
        }
        if let Some(b) = j.get("basemap") {
            let bm = self
                .basemap
                .get_or_insert_with(|| crate::basemap::Basemap::new(ctx));
            bm.on = b.get("on") == Some(&Json::Bool(true));
            // un proyecto con el mapa base apagado lo vuelve a tener cargado si guardó otro que el
            // primero de la lista
            bm.loaded = bm.on;
            bm.provider = b
                .get("provider")
                .and_then(Json::as_f64)
                .map_or(0, |v| (v as usize).min(crate::basemap::CUSTOM));
            bm.custom = b
                .get("custom")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            bm.web = b
                .get("web")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|l| {
                    let s = |k: &str| l.get(k).and_then(Json::as_str).map(str::to_string);
                    let mut w = crate::basemap::WebLayer::new(
                        &s("name")?,
                        &s("template")?,
                        &s("credit").unwrap_or_default(),
                        l.get("max_zoom").and_then(Json::as_f64).map_or(19, |v| v as u8),
                    );
                    w.on = l.get("on") != Some(&Json::Bool(false));
                    w.opacity = l
                        .get("opacity")
                        .and_then(Json::as_f64)
                        .map_or(1.0, |v| (v as f32).clamp(0.0, 1.0));
                    Some(w)
                })
                .collect();
        }
        self.links = j
            .get("links")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|l| {
                let s = |k: &str| l.get(k).and_then(Json::as_str).map(str::to_string);
                Some(hipso_core::exprenv::Link {
                    name: s("name")?,
                    parent: s("parent")?,
                    parent_field: s("parent_field")?,
                    child: s("child")?,
                    child_field: s("child_field")?,
                })
            })
            .collect();
        if let Some(s) = j.get("point_size").and_then(Json::as_f64) {
            self.style.point_size = (s as usize).clamp(1, 12);
        }
        if let Some(s) = j.get("dot_scale").and_then(Json::as_f64) {
            self.style.dot_scale = (s as f32).clamp(0.2, 8.0);
        }
        self.project_color = None;
        let color = j
            .get("color")
            .and_then(Json::as_str)
            .and_then(|t| crate::colormodes::MODES.iter().find(|m| format!("{:?}", m.by) == t))
            .map(|m| m.by);
        if let Some(c) = color {
            self.style.color_by = c;
        }
        if let [yaw, pitch, exag] = nums("orbit")[..] {
            (self.orbit.yaw, self.orbit.pitch, self.orbit.exaggeration) = (yaw, pitch, exag);
        }
        // lo que se dijo de los archivos sin sistema, antes de abrirlos
        for g in j.get("crs").and_then(Json::as_array).unwrap_or_default() {
            if let (Some(p), Some(code)) = (
                g.get("path").and_then(Json::as_str),
                g.get("epsg").and_then(Json::as_f64),
            ) {
                self.crs_given.insert(PathBuf::from(p), code as u16);
            }
        }
        self.layer_restore.clear();
        let mut missing = Vec::new();
        // el sistema del mapa de un proyecto sin nubes, antes de abrir las capas para que se
        // conviertan a él
        if let Some(c) = j.get("view_crs").and_then(Json::as_f64)
            && j.get("clouds").and_then(Json::as_array).is_none_or(|a| a.is_empty())
        {
            self.work_crs = Some(c as u16);
        }
        let clouds: Vec<PathBuf> = j
            .get("clouds")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(Json::as_str)
            .map(|t| relocate(t, file))
            .filter(|p| {
                p.exists() || {
                    missing.push(p.clone());
                    false
                }
            })
            .collect();
        if !clouds.is_empty() {
            self.project_color = color;
            self.open_files(ctx, clouds);
        }
        for l in j.get("layers").and_then(Json::as_array).unwrap_or_default() {
            let Some(p) = l.get("path").and_then(Json::as_str).map(|t| relocate(t, file)) else {
                continue;
            };
            if !p.exists() {
                missing.push(p);
                continue;
            }
            // una escena se lee en su hilo y llega después: lo que el proyecto dice de ella se le da
            // cuando llegue
            if let Some(s) = l.get("splat") {
                self.splat_restore
                    .insert(p.clone(), (s.clone(), l.get("visible") != Some(&Json::Bool(false))));
                self.add_splat(ctx, p);
                continue;
            }
            let before = self.img_jobs.len();
            match (l.get("table").and_then(Json::as_str), l.get("filter").and_then(Json::as_str)) {
                (table, Some(f)) => self.add_vector_filtered(&p, table, Some(f)),
                (Some(t), None) => self.add_vector_table(&p, Some(t)),
                (None, None) => self.open_path(ctx, p.clone()),
            }
            // una imagen se abre en segundo plano: lo suyo se le da cuando llegue
            if self.img_jobs.len() > before {
                self.layer_restore.insert(p, l.clone());
                continue;
            }
            // un ráster entra bajo las demás capas, así que no es la última de la lista
            if let Some(k) = self.sel_layer.filter(|k| self.refs.get(*k).is_some_and(|r| r.path == p)) {
                self.restore_layer(ctx, k, l);
            }
        }
        for g in j.get("groups").and_then(Json::as_array).unwrap_or_default() {
            let cloud = g.get("cloud") == Some(&Json::Bool(true));
            let keys: std::collections::HashSet<String> = g
                .get("members")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|m| match (cloud, m.as_str()) {
                    (true, Some(p)) => Some(crate::groups::cloud_key(&relocate(p, file))),
                    (false, None) => {
                        let p = relocate(m.get("path").and_then(Json::as_str)?, file);
                        Some(format!("{}\0{}", p.display(), m.get("name").and_then(Json::as_str)?))
                    }
                    _ => None,
                })
                .collect();
            if let (Some(name), false) = (g.get("name").and_then(Json::as_str), keys.is_empty()) {
                self.next_group += 1;
                self.groups.push(crate::groups::Group {
                    id: self.next_group,
                    name: name.to_string(),
                    cloud,
                    keys,
                });
            }
        }
        if let [cx, cy, scale] = nums("plan")[..] {
            self.plan_fit = false;
            self.forced_view = Some(Plan { cx, cy, scale });
        }
        let n_missing = missing.len();
        for m in missing {
            self.log(format!("No está el archivo del proyecto: {}", m.display()));
        }
        if n_missing > 0 {
            self.log(format!(
                "Proyecto abierto: {} (faltan {n_missing} archivos que el proyecto nombra; ver el Registro)",
                file.display()
            ));
        } else {
            self.log(format!("Proyecto abierto: {}", file.display()));
        }
    }
}

/// La ruta que guarda el proyecto o, si ese archivo no está (el proyecto se hizo en otro equipo, con
/// otra letra de unidad), el que tenga el mismo nombre junto al propio proyecto.
fn relocate(saved: &str, project: &Path) -> PathBuf {
    let p = PathBuf::from(saved);
    if p.exists() {
        return p;
    }
    let name = saved.rsplit(['/', '\\']).next().unwrap_or(saved);
    match project.parent().map(|d| d.join(name)) {
        Some(q) if !name.is_empty() && q.exists() => q,
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_extensions_are_projects_but_saving_uses_the_new_one() {
        assert!(is_project(Path::new("a/obra.hipso")));
        assert!(is_project(Path::new("a/obra.ELP")));
        assert!(!is_project(Path::new("a/nube.laz")));
        assert_eq!(EXT, "hipso");
    }
}

//! El sistema de coordenadas de la vista: el que fija la primera nube o, sin nubes, la primera capa.
//! Esta ventana lo cambia: las capas vectoriales se pasan al sistema nuevo, los ráster se
//! remuestrean y las imágenes cambian su conversión. Con nubes abiertas la vista sigue el sistema de
//! las nubes (se dibujan en sus coordenadas); para verlas en otro se escriben copias reproyectadas, previo aviso.

use super::*;

/// La ventana abierta: el código escrito y, cuando se pide pasar las nubes a otro sistema, el aviso
/// que espera la aceptación.
#[derive(Default)]
pub struct ViewCrs {
    pub open: bool,
    code: String,
    confirm: Option<CloudSwap>,
}

/// Lo que se va a hacer con las nubes abiertas al pasarlas al sistema `to`.
pub(crate) struct CloudSwap {
    pub(crate) to: u16,
    /// Nube de origen, su sistema y el archivo nuevo que se escribirá.
    pub(crate) jobs: Vec<(PathBuf, u16, PathBuf)>,
    /// Nubes que no se tocan, con el motivo.
    pub(crate) left: Vec<String>,
    /// Tamaño aproximado de las copias, en bytes.
    pub(crate) bytes: u64,
}

fn megabytes(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{:.0} MB", b as f64 / (1u64 << 20) as f64)
    }
}

impl App {
    pub fn open_view_crs(&mut self) {
        self.view_crs.open = true;
        if self.view_crs.code.is_empty()
            && let Some(c) = self.project_crs()
        {
            self.view_crs.code = c.to_string();
        }
    }

    /// Pasa la vista a `new`. Devuelve si se hizo.
    pub fn set_view_crs(&mut self, ctx: &egui::Context, new: u16) -> bool {
        if !self.clouds.is_empty() {
            self.log("Hay nubes abiertas: la vista sigue su sistema de coordenadas. Reproyéctalas (LiDAR > Reproyectar) para verlas en otro, o ciérralas.");
            return false;
        }
        let old = self.project_crs();
        if old == Some(new) {
            return false;
        }
        self.work_crs = Some(new);
        let Some(old) = old else {
            // sin sistema anterior no hay de dónde convertir: solo se fija
            self.log(format!("Sistema del mapa: {}", hipso_core::crs::name(new)));
            return true;
        };
        let moved = hipso_core::crs::relation(old, new) == hipso_core::crs::Relation::Different;
        let (mut done, mut failed) = (0, Vec::new());
        if moved {
            for k in 0..self.refs.len() {
                let path = self.refs[k].path.clone();
                let own = self.crs_of(&path);
                let name = self.refs[k].name.clone();
                match &mut self.refs[k].kind {
                    RefKind::Vector(v) => {
                        match hipso_core::reproject::vector_data(&mut v.data, old, new) {
                            Ok(()) => {
                                v.rebuild();
                                done += 1;
                            }
                            Err(e) => failed.push(format!("{name}: {e}")),
                        }
                    }
                    RefKind::Raster { grid, tex, style, full } => {
                        match hipso_core::reproject::grid(full.as_deref().unwrap_or(grid), old, new) {
                            Ok(g) => {
                                let side = ctx.input(|i| i.max_texture_side).clamp(4096, 8192);
                                let (g, whole) = match crate::thinned(&g, side) {
                                    Some(s) => (s, Some(std::sync::Arc::new(g))),
                                    None => (g, None),
                                };
                                *full = whole;
                                *tex = to_texture(
                                    ctx,
                                    &format!("ref-{}-{new}", path.display()),
                                    &rs::render_grid(&g, style),
                                    GRID_TEXTURE,
                                );
                                *grid = g;
                                done += 1;
                            }
                            Err(e) => failed.push(format!("{name}: {e}")),
                        }
                    }
                    RefKind::Image(il) => {
                        // la imagen se queda en su sistema y se convierte al pintarla
                        let from = il.pyr.epsg.or(own);
                        let warp = from
                            .filter(|f| {
                                hipso_core::crs::relation(new, *f)
                                    == hipso_core::crs::Relation::Different
                            })
                            .and_then(|f| rs::warp_pair(f, new).ok());
                        il.set_warp(warp);
                        done += 1;
                    }
                    RefKind::Splat(_) => {}
                }
            }
        }
        self.plan_fit = true;
        self.log(format!(
            "Sistema del mapa: {} ({done} capas convertidas)",
            hipso_core::crs::name(new)
        ));
        for f in failed {
            self.log(format!("No se pudo convertir {f}"));
        }
        true
    }

    /// Prepara el aviso de pasar las nubes abiertas al sistema `to`. Solo nubes LAS/LAZ que
    /// declaran su sistema; las que ya están en `to` no se tocan.
    pub(crate) fn plan_cloud_swap(&mut self, to: u16) -> CloudSwap {
        let mut swap = CloudSwap { to, jobs: Vec::new(), left: Vec::new(), bytes: 0 };
        for p in self.clouds.clone() {
            let name = hipso_core::paths::stem(&p);
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !matches!(ext.as_str(), "las" | "laz") {
                swap.left.push(format!("{name}: solo se reproyectan LAS y LAZ"));
                continue;
            }
            match self.crs_of(&p) {
                None => swap.left.push(format!("{name}: no declara su sistema (asígnalo antes con «Asignar proyección»)")),
                Some(c) if hipso_core::crs::relation(c, to) != hipso_core::crs::Relation::Different => {
                    swap.left.push(format!("{name}: ya está en ese sistema"));
                }
                Some(c) => {
                    let dst = hipso_core::paths::product(&p, &format!("epsg{to}"), "laz");
                    swap.bytes += p.metadata().map_or(0, |m| m.len());
                    swap.jobs.push((p, c, dst));
                }
            }
        }
        swap
    }

    /// Escribe las copias de las nubes en el sistema nuevo y, al terminar, las pone en lugar de las
    /// originales (que siguen en el disco). Las capas se vuelven a cargar en el sistema nuevo.
    pub(crate) fn run_cloud_swap(&mut self, ctx: &egui::Context, swap: CloudSwap) {
        if self.running.is_some() {
            self.log("Hay otro proceso en marcha: espera a que termine para reproyectar las nubes.");
            return;
        }
        let to = swap.to;
        let jobs: Vec<(PathBuf, u16, PathBuf)> = swap
            .jobs
            .into_iter()
            .map(|(p, c, d)| (p, c, hipso_core::paths::unique(&d)))
            .collect();
        let olds: Vec<PathBuf> = jobs.iter().map(|j| j.0.clone()).collect();
        let outs: Vec<PathBuf> = jobs.iter().map(|j| j.2.clone()).collect();
        let task: tools::Task = Box::new(move || {
            let mut lines = Vec::new();
            for (src, from, dst) in &jobs {
                let part = dst.with_extension("part.laz");
                hipso_core::paths::ensure_parent(dst)?;
                let (read, dropped) = hipso_core::reproject::cloud(src, &part, *from, to)?;
                std::fs::rename(&part, dst)?;
                let lost = if dropped > 0 { format!("; {dropped} puntos fuera del dominio del sistema nuevo, descartados") } else { String::new() };
                lines.push(format!("{}: {read} puntos{lost}", hipso_core::paths::stem(src)));
            }
            Ok(lines.join("\n"))
        });
        // las capas abiertas siguen hoy el sistema de las nubes: se recordará cuál era para volver a
        // cargarlas en el nuevo cuando lleguen las copias
        self.swap_clouds = Some((olds, self.project_crs()));
        self.start(
            ctx,
            Launch {
                label: format!("Reproyectar las nubes a {}", hipso_core::crs::name(to)),
                task,
                show: outs.clone(),
                outputs: outs,
            },
        );
    }

    /// El aviso previo a escribir copias reproyectadas de las nubes.
    fn cloud_swap_window(&mut self, ctx: &egui::Context) {
        let Some(swap) = self.view_crs.confirm.take() else { return };
        let (mut ok, mut cancel) = (false, false);
        let weak = self.tokens().weak;
        egui::Window::new("Reproyectar las nubes")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(format!("Para ver todo en {} hay que escribir una copia nueva de cada nube en ese sistema. Los originales no se tocan.", hipso_core::crs::name(swap.to)));
                ui.add_space(6.0);
                for (p, from, dst) in &swap.jobs {
                    ui.label(format!("{}: {} → {}", hipso_core::paths::stem(p), hipso_core::crs::name(*from), dst.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())));
                }
                for l in &swap.left {
                    ui.label(egui::RichText::new(l).color(weak));
                }
                ui.add_space(6.0);
                ui.label(format!("Se escribirán {} archivos LAZ nuevos, de unos {} en total, junto a los originales (en la carpeta de resultados).", swap.jobs.len(), megabytes(swap.bytes)));
                ui.label(egui::RichText::new("Las copias sustituyen a los originales en la vista y en el proyecto, que se guarda con ellas. Los puntos fuera del dominio del sistema nuevo se descartan y las alturas no cambian. Las ediciones y las marcas hechas sobre las nubes abiertas no pasan a las copias: guárdalas antes. Las capas y los ráster abiertos se vuelven a cargar en el sistema nuevo.").color(weak).size(11.0));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ok = ui.add_enabled(!swap.jobs.is_empty(), egui::Button::new("Reproyectar y cambiar la vista")).clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        if ok {
            self.run_cloud_swap(ctx, swap);
            self.view_crs.open = false;
        } else if !cancel {
            self.view_crs.confirm = Some(swap);
        }
    }

    pub fn view_crs_window(&mut self, ctx: &egui::Context) {
        self.cloud_swap_window(ctx);
        if !self.view_crs.open {
            return;
        }
        let current = self.project_crs();
        let has_clouds = !self.clouds.is_empty();
        // los sistemas de las capas abiertas, para elegir uno de ellos
        let mut layer_codes: Vec<u16> = Vec::new();
        for p in self.refs.iter().map(|r| r.path.clone()).collect::<Vec<_>>() {
            if let Some(c) = self.crs_of(&p)
                && !layer_codes.contains(&c)
            {
                layer_codes.push(c);
            }
        }
        let (mut open, mut apply) = (true, None);
        let mut code = std::mem::take(&mut self.view_crs.code);
        egui::Window::new("Sistema del mapa")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                match current {
                    Some(c) => ui.label(format!("Ahora: {}", hipso_core::crs::name(c))),
                    None => ui.label("Ahora: sin sistema definido"),
                };
                ui.add_space(6.0);
                if has_clouds {
                    ui.label("Hay nubes abiertas y se dibujan en sus propias coordenadas, así que la vista sigue su sistema. Para verlo todo en otro hay que reproyectar las nubes: se escriben copias nuevas (antes te avisa) y sustituyen a las originales en la vista.");
                    ui.add_space(6.0);
                }
                let typed = crs_ask::known(&code);
                ui.horizontal(|ui| {
                    ui.label("EPSG");
                    let f = ui.add(egui::TextEdit::singleline(&mut code).hint_text("25830").desired_width(80.0));
                    if f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        apply = typed;
                    }
                    egui::ComboBox::from_id_salt("view_crs_pick")
                        .selected_text("Elegir")
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            if !layer_codes.is_empty() {
                                ui.weak("De las capas abiertas");
                                for c in &layer_codes {
                                    if ui.selectable_label(typed == Some(*c), hipso_core::crs::name(*c)).clicked() {
                                        code = c.to_string();
                                    }
                                }
                                ui.separator();
                            }
                            ui.weak("Habituales");
                            for c in crs_ask::COMMON {
                                if ui.selectable_label(typed == Some(c), hipso_core::crs::name(c)).clicked() {
                                    code = c.to_string();
                                }
                            }
                        });
                });
                match typed {
                    Some(c) => ui.label(hipso_core::crs::name(c)),
                    None if code.trim().is_empty() => ui.weak("Escribe un código o elige uno de la lista."),
                    None => ui.weak("Ese código no se reconoce."),
                };
                ui.add_space(6.0);
                ui.weak("Las capas abiertas se convierten al sistema nuevo (los ráster se remuestrean, así que conviene no encadenar muchos cambios); los archivos no se modifican. Se guarda en el proyecto.");
                ui.add_space(6.0);
                let projected = typed.is_some_and(|c| !(4000..5000).contains(&c));
                if has_clouds && typed.is_some() && !projected {
                    ui.weak("Las nubes solo pueden pasar a un sistema proyectado (en metros), no a coordenadas geográficas.");
                }
                let can = typed.is_some() && typed != current && (!has_clouds || projected);
                let label = if has_clouds { "Reproyectar las nubes…" } else { "Cambiar la vista" };
                if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                    apply = typed;
                }
            });
        self.view_crs.code = code;
        if let Some(c) = apply {
            if has_clouds {
                let plan = self.plan_cloud_swap(c);
                self.view_crs.confirm = Some(plan);
            } else {
                self.set_view_crs(ctx, c);
            }
        }
        self.view_crs.open = open;
    }
}

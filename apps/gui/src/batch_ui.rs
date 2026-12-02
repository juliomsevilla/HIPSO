//! Procesar por lotes: una herramienta de la línea de órdenes aplicada, con las mismas opciones, a
//! cada capa de un grupo o de una selección. Cada capa es un proceso aparte (`hipso`), con varios a la
//! vez según lo que pesan los archivos y la memoria del equipo; lo que producen se abre como un grupo
//! nuevo.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use hipso_core::flowrun::{PER_FILE, THREADS_ENV, batch_jobs};
use hipso_core::model::{self, Kind};

use super::*;

/// Las órdenes que, además de las de `PER_FILE`, aceptan una lista de entradas y tratan bien una sola.
const ALSO_ONE_BY_ONE: &[&str] = &[
    "calc", "raster", "filter", "tile", "export", "corridor", "clip",
];

/// Las que no tienen sentido aplicadas a cada archivo por separado: unen, alinean o comparan entre sí.
const WHOLE_SET: &[&str] = &[
    "align",
    "model",
    "obia",
    "mosaic",
    "merge",
    "stack",
    "merge-clouds",
];

/// Las órdenes que dicen admitir cualquier archivo pero solo leen estos formatos.
const ONLY_FORMATS: &[(&str, &[&str])] = &[
    ("import", &["ply", "e57"]),
    (
        "topology",
        &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml"],
    ),
];

enum Msg {
    Unit {
        name: String,
        result: Result<(), String>,
        lines: Vec<String>,
    },
    Finished,
}

struct Progress {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    total: usize,
    done: usize,
    failed: Vec<(String, String)>,
    lines: Vec<String>,
    /// Los archivos que han dicho escribir las capas ya procesadas.
    made: Vec<String>,
    started: std::time::Instant,
}

pub struct Batch {
    /// El nombre del grupo o de la selección de donde salen las capas.
    title: String,
    files: Vec<PathBuf>,
    tool: Option<String>,
    args: BTreeMap<String, Vec<String>>,
    filter: String,
    run: Option<Progress>,
    message: String,
    out_name: String,
}

/// Los resultados de un lote que esperan a abrirse para reunirse en un grupo.
pub struct Pending {
    name: String,
    paths: HashSet<PathBuf>,
    since: std::time::Instant,
}

/// La opción que lleva el archivo de cada unidad: la primera de archivo que la orden exige y que
/// admite todos los de `files`.
pub(crate) fn lead_of<'a>(
    spec: &'a model::ToolSpec,
    files: &[PathBuf],
) -> Option<&'a model::ArgSpec> {
    lead_or_reason(spec, files).ok()
}

/// Como [`lead_of`], y si la herramienta no admite el lote, por qué: así no se confunde con un fallo
/// de la herramienta.
pub(crate) fn lead_or_reason<'a>(
    spec: &'a model::ToolSpec,
    files: &[PathBuf],
) -> Result<&'a model::ArgSpec, &'static str> {
    let name = spec.name.as_str();
    if WHOLE_SET.contains(&name) {
        return Err("une, alinea o compara varias capas entre sí: no tiene sentido capa por capa");
    }
    let a = spec
        .args
        .iter()
        .find(|a| a.required && !a.flag && model::wirable(name, a))
        .ok_or("no lee ningún archivo de entrada")?;
    if a.multiple && !(PER_FILE.contains(&name) || ALSO_ONE_BY_ONE.contains(&name)) {
        return Err("su entrada es una lista que la herramienta trata como un conjunto");
    }
    let kind = model::arg_kind(name, &a.id);
    if let Some((_, exts)) = ONLY_FORMATS.iter().find(|(t, _)| *t == name)
        && !files.iter().all(|f| {
            f.extension()
                .is_some_and(|e| exts.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
        })
    {
        return Err("solo lee otros formatos (no los de estas capas)");
    }
    if files.iter().all(|f| kind.accepts(f)) {
        Ok(a)
    } else {
        Err("no admite este tipo de capa")
    }
}

/// Lanza las órdenes de la cola, `jobs` a la vez, y avisa de cada una que termina y, al final, de que
/// no queda ninguna. Cancelar deja sin lanzar las que faltan.
fn pool(
    exe: &Path,
    queue: Arc<Mutex<VecDeque<(String, Vec<String>)>>>,
    jobs: usize,
    threads: usize,
    cancel: &AtomicBool,
    send: &(dyn Fn(Msg) + Sync),
) {
    std::thread::scope(|s| {
        for _ in 0..jobs {
            let queue = &queue;
            s.spawn(move || {
                loop {
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some((name, argv)) = next else { break };
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let mut lines = Vec::new();
                    let env = [(THREADS_ENV, PathBuf::from(threads.to_string()))];
                    let r = model::spawn_with(
                        exe,
                        &argv,
                        &env,
                        cancel,
                        &mut |l| lines.push(l.to_string()),
                        &mut |_| {},
                    );
                    send(Msg::Unit {
                        name,
                        result: r.map_err(|e| e.to_string()),
                        lines,
                    });
                }
            });
        }
    });
    send(Msg::Finished);
}

/// El valor de `--product` de la orden `terrain` que equivale a una ventana de producto de terreno:
/// la ventana lo fija y el lote no lo pregunta.
pub fn terrain_product(p: hipso_core::terrain::Product) -> &'static str {
    use hipso_core::terrain::Product;
    const CLI_PRODUCTS: [&str; 20] = [
        "slope",
        "aspect",
        "hillshade",
        "plan-curvature",
        "profile-curvature",
        "curvature",
        "roughness",
        "tri",
        "tpi",
        "fill-depth",
        "flow-accumulation",
        "twi",
        "streams",
        "subbasins",
        "breached",
        "hand",
        "openness-positive",
        "openness-negative",
        "sky-view",
        "viewshed",
    ];
    Product::ALL
        .iter()
        .position(|q| *q == p)
        .map_or("slope", |i| CLI_PRODUCTS[i])
}

impl App {
    /// Abre la ventana de proceso por lotes sobre estos archivos.
    pub fn open_batch(&mut self, title: String, files: Vec<PathBuf>) {
        self.open_batch_with(title, files, None, BTreeMap::new());
    }

    /// Como [`App::open_batch`], con la herramienta ya elegida y sus opciones puestas: lo que se
    /// había rellenado en la ventana propia de la herramienta pasa al lote.
    pub fn open_batch_with(
        &mut self,
        title: String,
        files: Vec<PathBuf>,
        tool: Option<&str>,
        args: BTreeMap<String, Vec<String>>,
    ) {
        if files.len() < 2 {
            return;
        }
        if self.batch.as_ref().is_some_and(|b| b.run.is_some()) {
            self.notice = Some("Hay un lote en marcha: espera a que termine.".into());
            return;
        }
        self.batch = Some(Batch {
            title,
            files,
            tool: tool.map(str::to_string),
            args,
            filter: String::new(),
            run: None,
            message: String::new(),
            out_name: String::new(),
        });
    }

    /// Reúne en un grupo los resultados de un lote cuando ya están abiertos en el mapa.
    fn resolve_pending(&mut self) {
        let pending = std::mem::take(&mut self.batch_pending);
        for p in pending {
            let layers: HashSet<String> = self
                .refs
                .iter()
                .filter(|r| p.paths.contains(&r.path) || p.paths.contains(&r.source()))
                .map(crate::groups::layer_key)
                .collect();
            let clouds: HashSet<String> = self
                .clouds
                .iter()
                .filter(|c| p.paths.contains(*c))
                .map(|c| crate::groups::cloud_key(c))
                .collect();
            let found = layers.len() + clouds.len();
            if found < p.paths.len() && p.since.elapsed().as_secs() < 120 {
                self.batch_pending.push(p);
                continue;
            }
            for (cloud, keys) in [(false, layers), (true, clouds)] {
                if keys.len() > 1 {
                    self.add_group(p.name.clone(), cloud, keys);
                }
            }
        }
    }

    /// El nombre y los archivos de un grupo, sea de capas o de nubes.
    pub fn group_files(&self, id: u32) -> Option<(String, Vec<PathBuf>)> {
        if id == crate::procwin::SELECTED_LAYERS {
            return Some(("selección".into(), self.selected_layer_files()));
        }
        if id == crate::procwin::SELECTED_CLOUDS {
            return Some(("selección".into(), self.selected_cloud_files()));
        }
        let g = self.groups.iter().find(|g| g.id == id)?;
        let files = if g.cloud {
            self.group_clouds(id)
                .into_iter()
                .map(|k| self.clouds[k].clone())
                .collect()
        } else {
            self.group_layers(id)
                .into_iter()
                .map(|k| self.refs[k].source())
                .collect()
        };
        Some((g.name.clone(), files))
    }

    /// Los archivos de las capas seleccionadas (las escenas de splats no cuentan).
    pub fn selected_layer_files(&self) -> Vec<PathBuf> {
        let mut sel: Vec<usize> = if self.sel_layers.len() > 1 {
            self.sel_layers.iter().copied().collect()
        } else {
            self.sel_layer.into_iter().collect()
        };
        sel.sort_unstable();
        sel.into_iter()
            .filter(|k| *k < self.refs.len() && !matches!(self.refs[*k].kind, RefKind::Splat(_)))
            .map(|k| self.refs[k].source())
            .collect()
    }

    /// Los archivos de las nubes seleccionadas, en el orden de dibujo.
    pub fn selected_cloud_files(&self) -> Vec<PathBuf> {
        self.cloud_stack()
            .into_iter()
            .map(|k| self.clouds[k].clone())
            .filter(|p| self.sel_clouds.contains(p))
            .collect()
    }

    /// Los grupos abiertos y las selecciones de varias capas o varias nubes, con sus archivos, para
    /// la fila «Aplicar a» de las ventanas de proceso.
    pub fn batch_groups(&self) -> Vec<crate::procwin::BatchGroup> {
        let mut v: Vec<crate::procwin::BatchGroup> = self
            .groups
            .iter()
            .filter_map(|g| {
                let (name, files) = self.group_files(g.id)?;
                Some(crate::procwin::BatchGroup {
                    id: g.id,
                    name,
                    files,
                    selection: false,
                })
            })
            .collect();
        for (id, files) in [
            (crate::procwin::SELECTED_LAYERS, self.selected_layer_files()),
            (crate::procwin::SELECTED_CLOUDS, self.selected_cloud_files()),
        ] {
            // una sola capa seleccionada no es un lote, pero sí algo que elegir en «Aplicar a»
            if files.len() > 1 || (files.len() == 1 && id == crate::procwin::SELECTED_LAYERS) {
                v.push(crate::procwin::BatchGroup {
                    id,
                    name: "selección".into(),
                    files,
                    selection: true,
                });
            }
        }
        v
    }

    /// Abre el proceso por lotes que pidió una ventana desde su pie.
    pub fn open_requested_batch(
        &mut self,
        p: crate::procwin::Pending,
        args: BTreeMap<String, Vec<String>>,
    ) {
        let Some((name, files)) = self.group_files(p.group) else {
            return;
        };
        let mut args = args;
        for (k, v) in p.preset {
            args.insert(k, vec![v]);
        }
        self.open_batch_with(name, files, Some(&p.tool), args);
    }

    pub fn batch_window(&mut self, ctx: &egui::Context) {
        self.batch_poll(ctx);
        self.resolve_pending();
        if !self.batch_pending.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
        }
        let Some(mut b) = self.batch.take() else {
            return;
        };
        let Some(schema) = self.tool_schema() else {
            self.notice = Some("No se encuentra el ejecutable «hipso» junto al programa.".into());
            return;
        };
        let t = self.tokens();
        let accent = t.accent;
        let mut open = true;
        let mut run = false;
        let mut stop = false;
        let mut out_dir = std::mem::take(&mut self.tools.out_dir);
        let tools: Vec<(&model::ToolSpec, &'static model::Entry)> = schema
            .tools
            .iter()
            .filter_map(|s| Some((s, model::entry(&s.name)?)))
            .filter(|(s, _)| lead_of(s, &b.files).is_some())
            .collect();
        let mut skipped: Vec<(&'static str, &'static str)> = schema
            .tools
            .iter()
            .filter_map(|s| Some((s, model::entry(&s.name)?)))
            .filter_map(|(s, e)| lead_or_reason(s, &b.files).err().map(|why| (e.title, why)))
            .collect();
        skipped.sort();
        let description = b
            .tool
            .as_deref()
            .and_then(|n| tools.iter().find(|(s, _)| s.name == n))
            .map_or("Aplica una herramienta, con las mismas opciones, a cada capa del grupo. Cada capa se procesa por separado y los resultados se abren como un grupo nuevo.".to_string(), |(s, _)| {
                let h = crate::cli_tool_ui::help_for(&s.name);
                if h.is_empty() { s.about.clone() } else { h.to_string() }
            });
        let busy = b.run.is_some();
        let progress = b.run.as_ref().map(|r| {
            let last = r
                .lines
                .last()
                .map(|l| format!(" · {l}"))
                .unwrap_or_default();
            format!(
                "{} de {} · {:.0} s{}{last}",
                r.done,
                r.total,
                r.started.elapsed().as_secs_f64(),
                if r.failed.is_empty() {
                    String::new()
                } else {
                    format!(" · {} con error", r.failed.len())
                }
            )
        });
        crate::procwin::window(ctx, format!("Procesar por lotes · {}", b.title))
            .id(egui::Id::new("batch_window"))
            .open(&mut open)
            .show(ctx, |ui| {
                crate::procwin::begin(ui, t.weak, &description);
                ui.label(egui::RichText::new(format!("{} capas de «{}»", b.files.len(), b.title)).strong());
                egui::CollapsingHeader::new("Ver las capas").id_salt("batch_files").show(ui, |ui| {
                    for f in &b.files {
                        ui.label(egui::RichText::new(hipso_core::paths::stem(f)).size(11.5).color(t.weak))
                            .on_hover_text(f.display().to_string());
                    }
                });
                egui::CollapsingHeader::new(format!("Herramientas que no admiten lote ({})", skipped.len()))
                    .id_salt("batch_skipped")
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("Algunas herramientas piden además una geometría concreta (líneas, puntos…) u opciones que dependen de la capa: si una capa no las cumple, falla solo esa y el Registro dice por qué.").size(11.0).color(t.weak));
                        ui.label(egui::RichText::new("No es un fallo de la herramienta: por su naturaleza no se puede aplicar capa por capa a estas capas. Se usa desde su propia ventana.").size(11.0).color(t.weak));
                        for (title, why) in &skipped {
                            ui.label(egui::RichText::new(format!("{title}: {why}")).size(11.5).color(t.weak));
                        }
                    });
                ui.add_space(6.0);
                ui.add_enabled_ui(!busy, |ui| {
                    let current = b
                        .tool
                        .as_deref()
                        .and_then(model::entry)
                        .map_or("Elige una herramienta", |e| e.title);
                    ui.horizontal(|ui| {
                        ui.label("Herramienta");
                        egui::ComboBox::from_id_salt("batch_tool")
                            .selected_text(current)
                            .width(280.0)
                            .show_ui(ui, |ui| {
                                ui.add(egui::TextEdit::singleline(&mut b.filter).hint_text("Buscar").desired_width(240.0));
                                let needle = b.filter.trim().to_lowercase();
                                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                    let mut group = "";
                                    for (s, e) in &tools {
                                        if !needle.is_empty() && !e.title.to_lowercase().contains(&needle) && !s.name.contains(&needle) {
                                            continue;
                                        }
                                        if e.group != group {
                                            group = e.group;
                                            ui.label(egui::RichText::new(group).size(11.0).color(t.weak));
                                        }
                                        if ui.selectable_label(b.tool.as_deref() == Some(&s.name), e.title).clicked() {
                                            b.tool = Some(s.name.clone());
                                            b.args.clear();
                                            ui.close();
                                        }
                                    }
                                });
                            });
                    });
                });
                let spec = b.tool.as_deref().and_then(|n| tools.iter().find(|(s, _)| s.name == n).map(|(s, _)| *s));
                let mut missing: Vec<String> = Vec::new();
                if let Some(spec) = spec {
                    let name = spec.name.as_str();
                    let lead = lead_of(spec, &b.files).map(|a| a.id.clone()).unwrap_or_default();
                    // las listas de campos se leen de la primera capa
                    b.args.insert(lead.clone(), vec![b.files[0].display().to_string()]);
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_enabled_ui(!busy, |ui| {
                        let visible: Vec<&model::ArgSpec> = spec
                            .args
                            .iter()
                            .filter(|a| a.id != lead && !crate::cli_tool_ui::hidden(a) && spec.shown(a, &b.args))
                            .collect();
                        for a in visible {
                            if let Some(fs) = model::field_source(name, &a.id) {
                                let title = {
                                    let n = crate::cli_tool_ui::short_label(name, &a.id)
                                        .unwrap_or_else(|| a.long.clone().map_or(a.id.clone(), |l| format!("--{l}")));
                                    if a.required { format!("{n} *") } else { n }
                                };
                                let source_label = crate::cli_tool_ui::short_label(name, fs.source)
                                    .unwrap_or_else(|| fs.source.to_string())
                                    .to_lowercase();
                                let source = b.args.get(fs.source).and_then(|v| v.first()).cloned();
                                ui.add_space(4.0);
                                if crate::fieldpick::row(ui, &t, name, a, &title, fs, &source_label, source.as_deref(), &mut b.args) {
                                    continue;
                                }
                            }
                            if model::wirable(name, a) || (a.path && a.id != "output") {
                                let kind = model::arg_kind(name, &a.id);
                                let mut files = self.map_files(kind);
                                if name == "join-table" && a.id == "table" {
                                    files.extend(self.map_files(Kind::Vector));
                                }
                                self.cli_file_row(ui, &t, name, a, kind, &files, &mut b.args);
                            } else {
                                crate::cli_tool_ui::cli_option_row(ui, &t, name, a, &mut b.args);
                            }
                        }
                    });
                    missing = spec
                        .args
                        .iter()
                        .filter(|a| a.required && !a.flag && a.default.is_none() && !crate::cli_tool_ui::hidden(a) && a.id != lead)
                        .filter(|a| b.args.get(&a.id).is_none_or(|v| v.iter().all(|s| s.trim().is_empty())))
                        .map(|a| {
                            crate::cli_tool_ui::short_label(name, &a.id)
                                .unwrap_or_else(|| a.long.clone().map_or(a.id.clone(), |l| format!("--{l}")))
                        })
                        .collect();
                    if !missing.is_empty() {
                        crate::procwin::note(format!("Falta: {}", missing.join(", ")));
                    }
                }
                ui.add_space(6.0);
                if let Some(p) = &progress {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new(p).size(11.5).color(theme::brand_text(&t)));
                    });
                } else if !b.message.is_empty() {
                    ui.label(egui::RichText::new(&b.message).size(11.5).color(theme::brand_text(&t)));
                }
                let ready = spec.is_some() && missing.is_empty();
                let why = if spec.is_none() { "Elige una herramienta".to_string() } else { format!("Falta: {}", missing.join(", ")) };
                let label = format!("Procesar {} capas", b.files.len());
                if crate::procwin::footer(ui, &mut out_dir, accent, &label, ready, busy, &why, &mut stop) {
                    run = true;
                }
            });
        self.tools.out_dir = out_dir;
        if stop && let Some(r) = &b.run {
            r.cancel.store(true, Ordering::Relaxed);
        }
        if run {
            self.batch_start(ctx, &mut b, &schema);
        }
        // cerrar la ventana con el lote en marcha lo cancela; sigue hasta que los procesos paran
        if !open && let Some(r) = &b.run {
            r.cancel.store(true, Ordering::Relaxed);
        }
        if open || b.run.is_some() {
            self.batch = Some(b);
        }
    }

    fn batch_start(&mut self, ctx: &egui::Context, b: &mut Batch, schema: &model::Schema) {
        let Some(exe) = crate::flow_ui::hipso_exe() else {
            return;
        };
        let Some(spec) = b.tool.as_deref().and_then(|n| schema.tool(n)) else {
            return;
        };
        let Some(lead) = lead_of(spec, &b.files).map(|a| a.id.clone()) else {
            return;
        };
        let dir = self.tools.out_dir.trim().to_string();
        if dir.is_empty() {
            b.args.remove("results_dir");
        } else {
            b.args.insert("results_dir".into(), vec![dir]);
        }
        let units: VecDeque<(String, Vec<String>)> = b
            .files
            .iter()
            .map(|f| {
                let mut args = b.args.clone();
                args.insert(lead.clone(), vec![f.display().to_string()]);
                (hipso_core::paths::stem(f), model::tool_argv(spec, &args))
            })
            .collect();
        let total = units.len();
        let bytes = b
            .files
            .iter()
            .take(64)
            .filter_map(|f| std::fs::metadata(f).ok())
            .map(|m| m.len())
            .max()
            .unwrap_or(0);
        let (jobs, threads) = batch_jobs(bytes, total);
        let title = model::entry(&spec.name).map_or(spec.name.clone(), |e| e.title.to_string());
        self.log(format!(
            "» lote: {title} sobre {total} capas, {jobs} a la vez"
        ));
        b.out_name = format!("{} · {title}", b.title);
        let queue = Arc::new(Mutex::new(units));
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            pool(&exe, queue, jobs, threads, &flag, &|m| {
                let _ = tx.send(m);
                c.request_repaint();
            });
        });
        b.message.clear();
        b.run = Some(Progress {
            rx,
            cancel,
            total,
            done: 0,
            failed: Vec::new(),
            lines: Vec::new(),
            made: Vec::new(),
            started: std::time::Instant::now(),
        });
    }

    fn batch_poll(&mut self, ctx: &egui::Context) {
        let Some(b) = self.batch.as_mut() else { return };
        let Some(run) = b.run.as_mut() else { return };
        let mut finished = false;
        let mut outputs: Vec<String> = Vec::new();
        let mut log: Vec<String> = Vec::new();
        while let Ok(m) = run.rx.try_recv() {
            match m {
                Msg::Unit {
                    name,
                    result,
                    lines,
                } => {
                    run.done += 1;
                    match result {
                        Ok(()) => outputs.extend(lines.iter().cloned()),
                        Err(e) => run.failed.push((name.clone(), e)),
                    }
                    if let Some(l) = lines.last() {
                        run.lines.push(l.clone());
                    }
                    log.extend(lines);
                }
                Msg::Finished => finished = true,
            }
        }
        for l in log {
            self.log.push(l);
        }
        let Some(b) = self.batch.as_mut() else { return };
        let Some(run) = b.run.as_mut() else { return };
        run.made.extend(
            crate::cli_tool_ui::outputs_in(&outputs)
                .iter()
                .map(|p| p.display().to_string()),
        );
        if !finished {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let Some(run) = b.run.take() else { return };
        let made: Vec<PathBuf> = run.made.iter().map(PathBuf::from).collect();
        let name = b.out_name.clone();
        let cancelled = run.cancel.load(Ordering::Relaxed);
        let mut text = format!(
            "{} de {} capas procesadas",
            run.done - run.failed.len(),
            run.total
        );
        if cancelled {
            text.push_str(" (cancelado)");
        }
        if !run.failed.is_empty() {
            text.push_str(&format!("; {} con error", run.failed.len()));
        }
        b.message = text.clone();
        let failed = run.failed;
        self.log(format!("Lote terminado: {text}"));
        for (n, e) in &failed {
            self.log(format!("  {n}: {e}"));
        }
        if !failed.is_empty() {
            self.notice = Some(format!(
                "Lote: {} capas fallaron ({}). El detalle está en el Registro.",
                failed.len(),
                failed
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        self.show_log = true;
        if !made.is_empty() {
            self.batch_pending.push(Pending {
                name,
                paths: made.iter().cloned().collect(),
                since: std::time::Instant::now(),
            });
            self.open_files(ctx, made);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(jobs: usize, units: Vec<(String, Vec<String>)>, cancel: &AtomicBool) -> Vec<String> {
        let seen = Mutex::new(Vec::new());
        pool(
            Path::new("/bin/sh"),
            Arc::new(Mutex::new(units.into_iter().collect())),
            jobs,
            2,
            cancel,
            &|m| {
                let text = match m {
                    Msg::Unit {
                        name,
                        result,
                        lines,
                    } => format!("{name}:{}:{}", result.is_ok(), lines.join("|")),
                    Msg::Finished => "fin".to_string(),
                };
                seen.lock().unwrap().push(text);
            },
        );
        let mut v = seen.into_inner().unwrap();
        v.sort();
        v
    }

    fn unit(name: &str, script: &str) -> (String, Vec<String>) {
        (name.to_string(), vec!["-c".into(), script.into()])
    }

    #[test]
    fn every_unit_runs_once_with_its_own_result_and_the_pool_ends_with_a_finish() {
        let units = vec![
            unit("a", "echo '-> /tmp/a_out.tif'"),
            unit("b", "echo '-> /tmp/b_out.tif'"),
            unit("c", "echo 'error: no se pudo' >&2; exit 3"),
            unit("d", "echo '-> /tmp/d_out.tif'"),
        ];
        let got = collect(3, units, &AtomicBool::new(false));
        assert_eq!(got.len(), 5);
        assert!(got.contains(&"a:true:-> /tmp/a_out.tif".to_string()));
        assert!(got.contains(&"fin".to_string()));
        assert!(got.iter().any(|l| l.starts_with("c:false")), "{got:?}");
    }

    #[test]
    fn a_cancelled_batch_launches_nothing_more() {
        let cancel = AtomicBool::new(true);
        let got = collect(
            2,
            vec![unit("a", "echo hola"), unit("b", "echo hola")],
            &cancel,
        );
        assert_eq!(got, ["fin"]);
    }

    #[test]
    fn only_the_tools_that_take_one_file_at_a_time_are_offered() {
        let spec = |name: &str, id: &str, multiple: bool| model::ToolSpec {
            name: name.into(),
            about: String::new(),
            args: vec![model::ArgSpec {
                id: id.into(),
                long: None,
                short: None,
                help: String::new(),
                positional: true,
                flag: false,
                multiple,
                required: true,
                path: true,
                values: Vec::new(),
                default: None,
            }],
        };
        let rasters = [PathBuf::from("a.tif"), PathBuf::from("b.tif")];
        assert!(lead_of(&spec("hillshade", "input", false), &rasters).is_some());
        assert!(lead_of(&spec("calc", "inputs", true), &rasters).is_some());
        assert!(
            lead_of(&spec("mosaic", "inputs", true), &rasters).is_none(),
            "une las hojas entre sí"
        );
        assert!(
            lead_of(&spec("catalog", "inputs", true), &rasters).is_none(),
            "una lista que no es por archivo"
        );
        assert!(
            lead_of(
                &spec("hillshade", "input", false),
                &[PathBuf::from("a.laz")]
            )
            .is_none(),
            "no admite nubes"
        );
    }

    /// Cada herramienta que el lote ofrece, con sus opciones por omisión, sobre datos reales: corre en
    /// todas las capas del grupo o dice por qué no. Necesita `target/release/hipso` y los datos de
    /// prueba, por eso no corre sola: `cargo test -p hipso-gui -- --ignored every_offered_tool`.
    #[test]
    #[ignore]
    fn every_offered_tool_runs_on_real_groups_with_its_defaults() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let exe = root.join("target/release/hipso");
        let data = Path::new("/Volumes/Lexar/HIPSO_data");
        let out = std::process::Command::new(&exe)
            .arg("schema")
            .output()
            .expect("hipso schema");
        let schema = model::Schema::from_json(&String::from_utf8_lossy(&out.stdout)).unwrap();
        let work = std::env::temp_dir().join(format!("hipso_lote_{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        let clouds: Vec<PathBuf> = ["S02", "S03", "S04"]
            .iter()
            .map(|n| data.join(format!("LiDAR/sinteticos/{n}.laz")))
            .collect();
        let rasters: Vec<PathBuf> = clouds
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let p = work.join(format!("mdt{i}.tif"));
                let classified = data.join(format!(
                    "LiDAR/sinteticos/{}_verdad_clases.laz",
                    ["S02", "S03", "S03"][i]
                ));
                let _ = c;
                let st = std::process::Command::new(&exe)
                    .args(["dtm"])
                    .arg(classified)
                    .arg("-o")
                    .arg(&p)
                    .output()
                    .unwrap();
                assert!(
                    st.status.success(),
                    "{}",
                    String::from_utf8_lossy(&st.stderr)
                );
                p
            })
            .collect();
        let finca = data.join("Vectorial/FINCA.geojson");
        let copy = work.join("FINCA_copia.geojson");
        std::fs::copy(&finca, &copy).unwrap();
        let vectors: Vec<PathBuf> = vec![finca, copy];
        let only = std::env::var("HIPSO_LOTE_KINDS").unwrap_or_default();
        let mut report = Vec::new();
        for (kind, files) in [
            ("nubes", &clouds),
            ("rásteres", &rasters),
            ("vectores", &vectors),
        ] {
            if !only.is_empty() && !only.contains(kind) {
                continue;
            }
            for spec in &schema.tools {
                let Some(entry) = model::entry(&spec.name) else {
                    continue;
                };
                let lead = match lead_or_reason(spec, files) {
                    Ok(a) => a.id.clone(),
                    Err(why) => {
                        report.push(format!("{kind}/{}: NO ADMITE LOTE ({why})", entry.title));
                        continue;
                    }
                };
                let others_missing = spec.args.iter().any(|a| {
                    a.required
                        && !a.flag
                        && a.default.is_none()
                        && !crate::cli_tool_ui::hidden(a)
                        && a.id != lead
                });
                if others_missing {
                    report.push(format!(
                        "{kind}/{}: pide más opciones (no se prueba con los valores por omisión)",
                        entry.title
                    ));
                    continue;
                }
                let dir = work.join(format!("{kind}_{}", spec.name));
                let units: VecDeque<(String, Vec<String>)> = files
                    .iter()
                    .map(|f| {
                        let mut args = BTreeMap::new();
                        args.insert(lead.clone(), vec![f.display().to_string()]);
                        args.insert("results_dir".to_string(), vec![dir.display().to_string()]);
                        (hipso_core::paths::stem(f), model::tool_argv(spec, &args))
                    })
                    .collect();
                let results = Mutex::new(Vec::new());
                pool(
                    &exe,
                    Arc::new(Mutex::new(units)),
                    2,
                    2,
                    &AtomicBool::new(false),
                    &|m| {
                        if let Msg::Unit {
                            name,
                            result,
                            lines,
                        } = m
                        {
                            results.lock().unwrap().push((name, result, lines));
                        }
                    },
                );
                let results = results.into_inner().unwrap();
                let failed: Vec<String> = results
                    .iter()
                    .filter_map(|(n, r, l)| {
                        r.as_ref()
                            .err()
                            .map(|e| format!("{n}: {e} {}", l.last().cloned().unwrap_or_default()))
                    })
                    .collect();
                let expected = |f: &str| {
                    [
                        "debe ser de",
                        "parte de una capa de",
                        "indica ",
                        "required arguments",
                        "ningún punto de suelo",
                        "no tiene puntos de la clase",
                        "no hay zonas",
                        "give --from",
                    ]
                    .iter()
                    .any(|m| f.contains(m))
                };
                report.push(if failed.is_empty() {
                    format!("{kind}/{}: OK ({} capas)", entry.title, results.len())
                } else if failed.iter().all(|f| expected(f)) {
                    format!(
                        "{kind}/{}: PIDE GEOMETRÍA U OPCIONES ({})",
                        entry.title, failed[0]
                    )
                } else {
                    format!("{kind}/{}: FALLO {}", entry.title, failed.join(" | "))
                });
            }
        }
        std::fs::write(
            std::env::temp_dir().join("informe_lote.txt"),
            report.join("\n"),
        )
        .unwrap();
        std::fs::remove_dir_all(&work).ok();
        let fallos: Vec<&String> = report.iter().filter(|l| l.contains("FALLO")).collect();
        assert!(fallos.is_empty(), "{} fallos: {fallos:#?}", fallos.len());
    }

    #[test]
    fn every_hand_made_window_declares_a_real_command_line_tool() {
        for p in hipso_core::terrain::Product::ALL {
            assert!(model::entry("terrain").is_some());
            assert!(!terrain_product(p).is_empty());
        }
        for op in crate::vector_ui::Op::ALL {
            assert!(model::entry(op.cli()).is_some(), "{}", op.cli());
        }
        for op in crate::rasterops_ui::Op::ALL {
            assert!(model::entry(op.cli()).is_some(), "{}", op.cli());
        }
        let sources = [
            include_str!("corridor_ui.rs"),
            include_str!("flood_ui.rs"),
            include_str!("lines_ui.rs"),
            include_str!("ponds_ui.rs"),
            include_str!("piles_ui.rs"),
            include_str!("route_ui.rs"),
            include_str!("reproject_ui.rs"),
            include_str!("change_ui.rs"),
            include_str!("cutfill_ui.rs"),
            include_str!("align_ui.rs"),
            include_str!("obia_ui.rs"),
        ];
        for name in ["stack", "mosaic"] {
            assert!(model::entry(name).is_some(), "{name}");
        }
        for src in sources {
            let name = src
                .split("batch_tool(\"")
                .nth(1)
                .and_then(|r| r.split('"').next())
                .expect("la ventana no declara su herramienta");
            assert!(model::entry(name).is_some(), "{name}");
        }
    }

    /// Toda ventana que declara su herramienta termina con `grouped` justo después de `begin`, y
    /// ninguna dibuja su propio «Aplicar a» salvo las que reparten nubes o imágenes.
    #[test]
    fn every_declaring_window_leaves_early_when_a_group_is_chosen() {
        for (file, src) in [
            ("corridor_ui", include_str!("corridor_ui.rs")),
            ("flood_ui", include_str!("flood_ui.rs")),
            ("lines_ui", include_str!("lines_ui.rs")),
            ("ponds_ui", include_str!("ponds_ui.rs")),
            ("piles_ui", include_str!("piles_ui.rs")),
            ("route_ui", include_str!("route_ui.rs")),
            ("reproject_ui", include_str!("reproject_ui.rs")),
            ("change_ui", include_str!("change_ui.rs")),
            ("cutfill_ui", include_str!("cutfill_ui.rs")),
            ("align_ui", include_str!("align_ui.rs")),
            ("obia_ui", include_str!("obia_ui.rs")),
            ("vector_ui", include_str!("vector_ui.rs")),
            ("rasterops_ui", include_str!("rasterops_ui.rs")),
            ("terrain", include_str!("terrain.rs")),
            ("cli_tool_ui", include_str!("cli_tool_ui.rs")),
        ] {
            assert!(src.contains("procwin::grouped(ui, accent)"), "{file}");
        }
    }

    fn schema() -> Arc<model::Schema> {
        let arg = |id: &str, multiple: bool| {
            format!(
                r#"{{"id":"{id}","long":null,"short":null,"help":"","positional":true,"flag":false,"multiple":{multiple},"required":true,"path":true,"values":[],"default":null}}"#
            )
        };
        let json = format!(
            r#"{{"tools":[{{"name":"buffer","about":"","args":[{}]}},{{"name":"align","about":"","args":[{},{}]}}]}}"#,
            arg("input", false),
            arg("reference", false),
            arg("inputs", true)
        );
        Arc::new(model::Schema::from_json(&json).unwrap())
    }

    fn footer_texts(tool: &str, groups: Vec<crate::procwin::BatchGroup>) -> Vec<String> {
        crate::procwin::set_batch_context(Some(schema()), groups);
        let ctx = egui::Context::default();
        let mut out_dir = String::new();
        let mut stop = false;
        let mut texts = Vec::new();
        for k in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 700.0),
                )),
                time: Some(f64::from(k) * 0.05),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                crate::procwin::window(&ctx, "Ventana de prueba").show(&ctx, |ui| {
                    crate::procwin::batch_tool(tool);
                    crate::procwin::begin(ui, egui::Color32::GRAY, "Amplía cada polígono.");
                    if crate::procwin::grouped(ui, egui::Color32::BLUE) {
                        return;
                    }
                    ui.label("Entrada de un elemento");
                    crate::procwin::footer(
                        ui,
                        &mut out_dir,
                        egui::Color32::BLUE,
                        "Ejecutar",
                        true,
                        false,
                        "",
                        &mut stop,
                    );
                });
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
            out.drop_without_applying_deltas();
        }
        texts
    }

    fn group(id: u32, name: &str, files: &[&str], selection: bool) -> crate::procwin::BatchGroup {
        crate::procwin::BatchGroup {
            id,
            name: name.into(),
            files: files.iter().map(PathBuf::from).collect(),
            selection,
        }
    }

    #[test]
    fn every_declaring_window_shows_apply_to_on_top_even_without_groups() {
        let none = footer_texts("buffer", Vec::new());
        let at = none
            .iter()
            .position(|t| t == "Aplicar a")
            .expect("falta la fila");
        let help = none.iter().position(|t| t.contains("Amplía")).unwrap();
        let input = none
            .iter()
            .position(|t| t.contains("Entrada de un elemento"))
            .unwrap();
        let save = none.iter().position(|t| t == "Guardar en").unwrap();
        assert!(help < at && at < input && input < save, "{none:?}");
        assert!(none.iter().any(|t| t == "Un elemento"));
        assert!(none.iter().any(|t| t.contains("agrúpalas")), "{none:?}");
    }

    #[test]
    fn a_group_of_the_wrong_kind_is_not_offered_and_one_that_fits_is() {
        let clouds = group(1, "Navarra", &["a.laz", "b.laz"], false);
        let wrong_kind = footer_texts("buffer", vec![clouds]);
        assert!(wrong_kind.iter().any(|t| t == "Aplicar a"));
        assert!(
            wrong_kind.iter().any(|t| t.contains("agrúpalas")),
            "un búfer no admite nubes"
        );
        let shapes = group(2, "Rodales", &["a.shp", "b.shp"], false);
        let ok = footer_texts("buffer", vec![shapes]);
        assert!(ok.iter().any(|t| t == "Un elemento"));
        assert!(!ok.iter().any(|t| t.contains("agrúpalas")));
        assert!(ok.iter().any(|t| t.contains("Entrada de un elemento")));
    }

    #[test]
    fn choosing_a_group_replaces_the_single_element_inputs_with_the_batch_button() {
        let ctx = egui::Context::default();
        crate::procwin::set_batch_context(
            Some(schema()),
            vec![
                group(2, "Rodales", &["a.shp", "b.shp"], false),
                group(
                    crate::procwin::SELECTED_LAYERS,
                    "selección",
                    &["c.shp", "d.shp", "e.shp"],
                    true,
                ),
            ],
        );
        let id = egui::Id::new(("batch_scope", "buffer"));
        ctx.data_mut(|d| d.insert_temp(id, Some(crate::procwin::SELECTED_LAYERS)));
        let mut texts = Vec::new();
        let mut out_dir = String::new();
        let mut stop = false;
        for k in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 700.0),
                )),
                time: Some(f64::from(k) * 0.05),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                crate::procwin::window(&ctx, "Ventana de prueba").show(&ctx, |ui| {
                    crate::procwin::batch_tool("buffer");
                    crate::procwin::begin(ui, egui::Color32::GRAY, "Amplía cada polígono.");
                    if crate::procwin::grouped(ui, egui::Color32::BLUE) {
                        return;
                    }
                    ui.label("Entrada de un elemento");
                    crate::procwin::footer(
                        ui,
                        &mut out_dir,
                        egui::Color32::BLUE,
                        "Ejecutar",
                        true,
                        false,
                        "",
                        &mut stop,
                    );
                });
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
            out.drop_without_applying_deltas();
        }
        assert!(
            !texts.iter().any(|t| t.contains("Entrada de un elemento")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Selección (3)"), "{texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("c.shp, d.shp, e.shp")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Procesar la selección")),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t == "Guardar en"),
            "el lote pregunta la carpeta en su ventana"
        );
    }

    #[test]
    fn a_whole_set_tool_says_it_cannot_go_layer_by_layer() {
        let t = footer_texts(
            "align",
            vec![group(2, "Rodales", &["a.tif", "b.tif"], false)],
        );
        assert!(t.iter().any(|x| x == "Aplicar a"), "{t:?}");
        assert!(t.iter().any(|x| x == "Todas las capas a la vez"), "{t:?}");
        assert!(
            t.iter()
                .any(|x| x.starts_with("No se aplica capa por capa")),
            "{t:?}"
        );
        assert!(t.iter().any(|x| x.contains("Entrada de un elemento")));
    }
}

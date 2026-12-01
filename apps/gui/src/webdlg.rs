//! La ventana de servicios web: se conecta a un servicio WMS, WMTS o WFS con solo su dirección,
//! lista lo que ofrece y deja añadirlo al mapa (WMS y WMTS, como capas de teselas sobre el mapa
//! base) o descargarlo como capa vectorial (WFS). También admite teselas XYZ con una dirección
//! propia. Lo que se añade se guarda en una lista del usuario para reutilizarlo en otras sesiones.
//!
//! Las peticiones van en un hilo aparte: la ventana nunca espera a la red.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use eframe::egui;
use hipso_core::webservice::{self as ws, Capabilities, Kind, Layer};

use super::*;
use crate::basemap::{self, WebLayer};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Base,
    Service,
    Xyz,
    Saved,
}

/// Una respuesta que llega del hilo de la red: la dirección pedida y su texto, o el error.
type Reply = Result<(String, String), String>;

pub struct WebDialog {
    pub open: bool,
    tab: Tab,
    url: String,
    xyz_name: String,
    xyz_url: String,
    fetching: Option<Receiver<Reply>>,
    downloading: Option<Receiver<Result<PathBuf, String>>>,
    caps: Option<(Capabilities, String)>,
    filter: String,
    selected: Option<usize>,
    style: usize,
    format: usize,
    set: usize,
    limit: String,
    only_view: bool,
    status: String,
    failed: bool,
    saved: Vec<WebLayer>,
}

impl Default for WebDialog {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Base,
            url: String::new(),
            xyz_name: String::new(),
            xyz_url: String::new(),
            fetching: None,
            downloading: None,
            caps: None,
            filter: String::new(),
            selected: None,
            style: 0,
            format: 0,
            set: 0,
            limit: "10000".into(),
            only_view: true,
            status: String::new(),
            failed: false,
            saved: Vec::new(),
        }
    }
}

/// Descarga el texto de una dirección (véase `hipso_core::webservice::fetch_text`).
fn get_text(url: &str) -> Result<String, String> {
    ws::fetch_text(url).map_err(|e| e.to_string())
}

/// Una dirección escrita sin esquema se toma como https.
fn with_scheme(url: &str) -> String {
    let u = url.trim();
    if u.starts_with("http://") || u.starts_with("https://") {
        u.to_string()
    } else {
        format!("https://{u}")
    }
}

/// El nombre de archivo de una capa, sin caracteres que un sistema de archivos rechaza.
fn file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() { "capa".into() } else { s }
}

impl App {
    /// Abre la ventana de servicios web.
    pub fn open_web_dialog(&mut self) {
        let d = &mut self.webdlg;
        d.open = true;
        d.saved = basemap::saved_services();
    }

    /// Longitud y latitud (oeste, sur, este, norte) de lo que muestra la vista, si se puede saber.
    fn view_lonlat(&mut self) -> Option<[f64; 4]> {
        let code = self.project_crs()?;
        let (w, h) = self.view_px;
        if w == 0 || h == 0 {
            return None;
        }
        let (a, b) = (self.plan.to_map(0.0, h as f64, w, h), self.plan.to_map(w as f64, 0.0, w, h));
        let t = hipso_core::reproject::transformer(code, 4326).ok()?;
        let r = t.transform_bounds((a.0, a.1, b.0, b.1)).ok()?;
        Some([r.0.max(-180.0), r.1.max(-90.0), r.2.min(180.0), r.3.min(90.0)])
    }

    fn add_web_layer(&mut self, ctx: &egui::Context, layer: WebLayer) {
        let bm = self.basemap.get_or_insert_with(|| basemap::Basemap::new(ctx));
        if let Some(old) = bm.web.iter_mut().find(|l| l.template == layer.template) {
            old.on = true;
        } else {
            bm.web.push(layer.clone());
        }
        // la lista del usuario guarda lo que se ha usado, sin repetir
        let d = &mut self.webdlg;
        d.saved = basemap::saved_services();
        if !d.saved.iter().any(|l| l.template == layer.template) {
            d.saved.push(layer.clone());
            basemap::save_services(&d.saved);
        }
        let code = self.project_crs();
        self.log(match code {
            Some(_) => format!("Servicio web «{}» añadido al mapa.", layer.name),
            None => format!("Servicio web «{}» añadido, pero hace falta abrir una nube o una capa que declare su sistema de coordenadas para colocarlo.", layer.name),
        });
        ctx.request_repaint();
    }

    /// Pregunta a cada capa WMS encendida qué hay en el punto `p` del mapa. Las respuestas llegan
    /// cuando el servidor contesta y se añaden a la ficha de «Consultar punto».
    pub fn query_web_layers(&mut self, ctx: &egui::Context, p: (f64, f64), per_px: f64) {
        self.ident_web.clear();
        let Some(project) = self.project_crs() else {
            return;
        };
        let Some(bm) = self.basemap.as_ref() else {
            return;
        };
        for (name, urls) in bm.info_requests(project, p, per_px) {
            let (tx, rx) = channel();
            self.ident_web.push(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // se prueba cada formato hasta que el servidor da algo
                let mut error = String::new();
                let mut lines = Vec::new();
                for u in &urls {
                    match ws::fetch_text(u) {
                        Ok(t) => {
                            lines = ws::feature_info_lines(&t);
                            if !lines.is_empty() {
                                break;
                            }
                        }
                        Err(e) => error = e.to_string(),
                    }
                }
                if lines.is_empty() {
                    lines.push(if error.is_empty() { "sin datos en este punto".to_string() } else { format!("sin respuesta: {error}") });
                }
                let mut out = vec![format!("{name} (servicio web)")];
                out.extend(lines.into_iter().map(|l| format!("   {l}")));
                let _ = tx.send(out);
                ctx.request_repaint();
            });
        }
    }

    /// Añade a la ficha de «Consultar punto» las respuestas de los servicios web que han llegado.
    pub fn poll_web_info(&mut self) {
        let mut got: Vec<Vec<String>> = Vec::new();
        self.ident_web.retain(|rx| match rx.try_recv() {
            Ok(lines) => {
                got.push(lines);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        self.ident.items.extend(got.into_iter().map(|mut l| {
            let title = if l.is_empty() { String::new() } else { l.remove(0) };
            crate::identify::Found { title, lines: l.into_iter().map(|t| t.trim_start().to_string()).collect() }
        }));
    }

    fn connect_web(&mut self, ctx: &egui::Context) {
        let url = with_scheme(&self.webdlg.url);
        // sin saber de qué servicio se trata, se prueba con el que la dirección sugiere y, si no,
        // con WMS, que es el más común
        let lower = url.to_ascii_lowercase();
        let kind = if lower.contains("service=wmts") || lower.contains("/wmts") {
            Kind::Wmts
        } else if lower.contains("service=wfs") || lower.contains("/wfs") {
            Kind::Wfs
        } else {
            Kind::Wms
        };
        let request = ws::capabilities_url(&url, kind);
        let d = &mut self.webdlg;
        d.url = url.clone();
        d.caps = None;
        d.selected = None;
        d.failed = false;
        d.status = "Conectando…".into();
        let (tx, rx) = channel();
        d.fetching = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = get_text(&request).map(|t| (url, t));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    /// Toma lo que han terminado los hilos de la red.
    fn poll_web(&mut self, ctx: &egui::Context) {
        let got = self.webdlg.fetching.as_ref().and_then(|r| r.try_recv().ok());
        if let Some(reply) = got {
            self.webdlg.fetching = None;
            let parsed = reply.and_then(|(url, text)| {
                ws::parse_capabilities(&text)
                    .map(|c| (c, url))
                    .map_err(|e| e.to_string())
            });
            let d = &mut self.webdlg;
            match parsed {
                Ok((c, url)) => {
                    d.status = format!(
                        "{} · {} {} · {} {}",
                        if c.title.is_empty() { "Servicio sin nombre" } else { &c.title },
                        c.kind.label(),
                        c.version,
                        c.layers.len(),
                        if c.kind == Kind::Wfs { "tipos de elementos" } else { "capas" }
                    );
                    d.failed = false;
                    d.caps = Some((c, url));
                }
                Err(e) => {
                    d.status = e;
                    d.failed = true;
                }
            }
        }
        let done = self.webdlg.downloading.as_ref().and_then(|r| r.try_recv().ok());
        if let Some(r) = done {
            self.webdlg.downloading = None;
            match r {
                Ok(path) => {
                    self.webdlg.status = format!("Descargado en {}", path.display());
                    self.webdlg.failed = false;
                    self.open_path(ctx, path, false);
                }
                Err(e) => {
                    self.webdlg.status = e;
                    self.webdlg.failed = true;
                }
            }
        }
        if self.webdlg.fetching.is_some() || self.webdlg.downloading.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn download_wfs(&mut self, ctx: &egui::Context, layer: &Layer) {
        let Some((caps, base)) = self.webdlg.caps.clone() else {
            return;
        };
        let max = self.webdlg.limit.trim().parse::<u32>().ok().filter(|n| *n > 0);
        let bbox = if self.webdlg.only_view { self.view_lonlat() } else { None };
        if self.webdlg.only_view && bbox.is_none() {
            self.webdlg.status = "Para descargar solo lo que se ve hace falta una vista con sistema de coordenadas: abre antes una nube o una capa, o desmarca «Solo lo que se ve».".into();
            self.webdlg.failed = true;
            return;
        }
        let Some(file) = crate::prefs::dialog()
            .add_filter("GeoJSON", &["geojson"])
            .set_file_name(format!("{}.geojson", file_stem(&layer.name)))
            .save_file()
        else {
            return;
        };
        let url = ws::wfs_url(&caps, layer, &base, bbox, max);
        let (tx, rx) = channel();
        self.webdlg.downloading = Some(rx);
        self.webdlg.status = "Descargando elementos…".into();
        self.webdlg.failed = false;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = get_text(&url).and_then(|t| {
                match ws::wfs_save(&t, &file) {
                    Ok(0) => Err("el servicio no devolvió ningún elemento en esa zona".to_string()),
                    Ok(_) => Ok(file.clone()),
                    Err(e) => Err(e.to_string()),
                }
            });
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    /// Dibuja la ventana de servicios web si está abierta.
    pub fn web_dialog(&mut self, ctx: &egui::Context) {
        if !self.webdlg.open {
            return;
        }
        self.poll_web(ctx);
        let mut open = true;
        let mut connect = false;
        let mut add: Option<WebLayer> = None;
        let mut base: Option<usize> = None;
        let current_base = self.basemap.as_ref().filter(|b| b.loaded).map(|b| b.provider);
        let mut download: Option<Layer> = None;
        let mut remove_saved: Option<usize> = None;
        let busy = self.webdlg.fetching.is_some() || self.webdlg.downloading.is_some();
        egui::Window::new("Servicios web")
            .open(&mut open)
            .default_width(460.0)
            .default_height(480.0)
            .collapsible(false)
            .show(ctx, |ui| {
                let d = &mut self.webdlg;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.tab, Tab::Base, "Mapas base");
                    ui.selectable_value(&mut d.tab, Tab::Service, "WMS · WMTS · WFS");
                    ui.selectable_value(&mut d.tab, Tab::Xyz, "Teselas XYZ");
                    ui.selectable_value(&mut d.tab, Tab::Saved, "Mis servicios");
                });
                ui.separator();
                match d.tab {
                    Tab::Base => {
                        ui.label("Mapas base que trae el programa. El elegido se carga como la última capa del explorador, bajo todas las demás, y sustituye al anterior.");
                        ui.add_space(4.0);
                        for (k, p) in basemap::PROVIDERS.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let is_current = current_base == Some(k);
                                if ui
                                    .add_enabled(!is_current, egui::Button::new(if is_current { "Cargado" } else { "Cargar" }))
                                    .clicked()
                                {
                                    base = Some(k);
                                }
                                ui.label(p.name).on_hover_text(p.credit);
                            });
                        }
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Las teselas se descargan de internet y se guardan una semana en la caché del sistema. Para una dirección propia de teselas, la pestaña «Teselas XYZ».")
                                .weak()
                                .size(11.0),
                        );
                    }
                    Tab::Service => {
                        ui.label("Dirección del servicio");
                        ui.horizontal(|ui| {
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut d.url)
                                    .hint_text("https://www.ign.es/wms-inspire/pnoa-ma")
                                    .desired_width(ui.available_width() - 90.0),
                            );
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ui.add_enabled(!busy && !d.url.trim().is_empty(), egui::Button::new("Conectar")).clicked() || enter)
                                && !d.url.trim().is_empty()
                                && !busy
                            {
                                connect = true;
                            }
                        });
                        ui.label(
                            egui::RichText::new("Sirve la dirección base del servicio; HIPSO añade la petición de capacidades y reconoce si es WMS, WMTS o WFS.")
                                .weak()
                                .size(11.0),
                        );
                        if !d.status.is_empty() {
                            let color = if d.failed { Color32::from_rgb(220, 90, 80) } else { ui.visuals().weak_text_color() };
                            ui.horizontal_wrapped(|ui| {
                                if busy {
                                    ui.spinner();
                                }
                                ui.label(egui::RichText::new(&d.status).color(color));
                            });
                        }
                        let Some((caps, _)) = d.caps.clone() else {
                            return;
                        };
                        ui.separator();
                        ui.add(egui::TextEdit::singleline(&mut d.filter).hint_text("Filtrar por nombre o título").desired_width(f32::INFINITY));
                        let needle = d.filter.to_lowercase();
                        let matching: Vec<usize> = caps
                            .layers
                            .iter()
                            .enumerate()
                            .filter(|(_, l)| needle.is_empty() || l.name.to_lowercase().contains(&needle) || l.title.to_lowercase().contains(&needle))
                            .map(|(i, _)| i)
                            .collect();
                        egui::ScrollArea::vertical()
                            .id_salt("web_layers")
                            .max_height(190.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for &i in &matching {
                                    let l = &caps.layers[i];
                                    let text = if l.title.is_empty() || l.title == l.name { l.name.clone() } else { format!("{}  ·  {}", l.title, l.name) };
                                    if ui.selectable_label(d.selected == Some(i), text).clicked() {
                                        d.selected = Some(i);
                                        (d.style, d.format, d.set) = (0, 0, 0);
                                    }
                                }
                                if matching.is_empty() {
                                    ui.label(egui::RichText::new("Ninguna capa coincide.").weak());
                                }
                            });
                        let Some(layer) = d.selected.and_then(|i| caps.layers.get(i)).cloned() else {
                            return;
                        };
                        ui.separator();
                        if !layer.summary.is_empty() {
                            ui.label(egui::RichText::new(layer.summary.chars().take(400).collect::<String>()).weak().size(11.5));
                        }
                        let base = d.caps.as_ref().map(|c| c.1.clone()).unwrap_or_default();
                        match caps.kind {
                            Kind::Wms | Kind::Wmts => {
                                // estilo, formato y, en WMTS, conjunto de teselas
                                let mut styles = layer.styles.clone();
                                if styles.is_empty() {
                                    styles.push(String::new());
                                }
                                let sets: Vec<String> = layer
                                    .matrix_sets
                                    .iter()
                                    .filter(|s| caps.matrix_sets.iter().any(|m| &m.id == *s))
                                    .cloned()
                                    .collect();
                                let formats: Vec<String> = if caps.kind == Kind::Wmts { layer.formats.clone() } else { caps.formats.clone() };
                                egui::Grid::new("web_opts").num_columns(2).show(ui, |ui| {
                                    if caps.kind == Kind::Wmts {
                                        ui.label("Teselas");
                                        let cur = sets.get(d.set).cloned().unwrap_or_else(|| "(ninguno en Web Mercator)".into());
                                        egui::ComboBox::from_id_salt("web_set").selected_text(cur).show_ui(ui, |ui| {
                                            for (k, s) in sets.iter().enumerate() {
                                                ui.selectable_value(&mut d.set, k, s);
                                            }
                                        });
                                        ui.end_row();
                                    }
                                    ui.label("Estilo");
                                    let cur = styles.get(d.style).cloned().unwrap_or_default();
                                    egui::ComboBox::from_id_salt("web_style")
                                        .selected_text(if cur.is_empty() { "(por defecto)".to_string() } else { cur })
                                        .show_ui(ui, |ui| {
                                            for (k, s) in styles.iter().enumerate() {
                                                ui.selectable_value(&mut d.style, k, if s.is_empty() { "(por defecto)" } else { s });
                                            }
                                        });
                                    ui.end_row();
                                    if !formats.is_empty() {
                                        ui.label("Formato");
                                        let cur = formats.get(d.format).cloned().unwrap_or_default();
                                        egui::ComboBox::from_id_salt("web_format").selected_text(cur).show_ui(ui, |ui| {
                                            for (k, f) in formats.iter().enumerate() {
                                                ui.selectable_value(&mut d.format, k, f);
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                                let style = styles.get(d.style).cloned().unwrap_or_default();
                                let format = formats.get(d.format).cloned();
                                let built = if caps.kind == Kind::Wms {
                                    ws::wms_source(&caps, &layer, &base, &style, format.as_deref())
                                } else {
                                    match sets.get(d.set) {
                                        Some(set) => ws::wmts_source(&caps, &layer, set, &style, format.as_deref(), &base),
                                        None => Err(hipso_core::Error::Unsupported(
                                            "esta capa no ofrece teselas en Web Mercator con 256 píxeles, que es lo que muestra el mapa".into(),
                                        )),
                                    }
                                };
                                match built {
                                    Ok(src) => {
                                        if ui.button("Añadir al mapa").clicked() {
                                            add = Some(WebLayer::new(&src.name, &src.template, &src.credit, src.max_zoom));
                                        }
                                    }
                                    Err(e) => {
                                        ui.label(egui::RichText::new(e.to_string()).color(Color32::from_rgb(220, 90, 80)).size(12.0));
                                    }
                                }
                            }
                            Kind::Wfs => {
                                ui.horizontal(|ui| {
                                    ui.label("Máximo de elementos");
                                    ui.add(egui::TextEdit::singleline(&mut d.limit).desired_width(70.0));
                                });
                                ui.checkbox(&mut d.only_view, "Solo lo que se ve en la vista");
                                ui.label(
                                    egui::RichText::new("Los elementos se descargan como GeoJSON en longitud y latitud y se abren como una capa vectorial: se pueden editar, medir y guardar como cualquier otra.")
                                        .weak()
                                        .size(11.0),
                                );
                                if ui.add_enabled(!busy, egui::Button::new("Descargar como capa…")).clicked() {
                                    download = Some(layer.clone());
                                }
                            }
                        }
                    }
                    Tab::Xyz => {
                        ui.label("Nombre");
                        ui.add(egui::TextEdit::singleline(&mut d.xyz_name).hint_text("Mi mapa").desired_width(f32::INFINITY));
                        ui.label("Dirección de las teselas");
                        ui.add(
                            egui::TextEdit::singleline(&mut d.xyz_url)
                                .hint_text("https://…/{z}/{x}/{y}.png")
                                .desired_width(f32::INFINITY),
                        );
                        ui.label(
                            egui::RichText::new("Con {z}, {x} y {y} (teselas XYZ de OpenStreetMap y similares) o con {bbox} para un WMS armado a mano.")
                                .weak()
                                .size(11.0),
                        );
                        let name = if d.xyz_name.trim().is_empty() { "Teselas XYZ".to_string() } else { d.xyz_name.trim().to_string() };
                        match ws::xyz_source(&name, &d.xyz_url) {
                            Ok(src) => {
                                if ui.button("Añadir al mapa").clicked() {
                                    add = Some(WebLayer::new(&src.name, &src.template, &src.credit, src.max_zoom));
                                }
                            }
                            Err(e) if !d.xyz_url.trim().is_empty() => {
                                ui.label(egui::RichText::new(e.to_string()).color(Color32::from_rgb(220, 90, 80)).size(12.0));
                            }
                            Err(_) => {}
                        }
                    }
                    Tab::Saved => {
                        if d.saved.is_empty() {
                            ui.label(egui::RichText::new("Aún no hay servicios guardados. Los que añadas al mapa aparecerán aquí para usarlos en otras sesiones.").weak());
                        }
                        let in_map: Vec<String> = self.basemap.as_ref().map(|b| b.web.iter().map(|l| l.template.clone()).collect()).unwrap_or_default();
                        egui::ScrollArea::vertical().id_salt("web_saved").max_height(300.0).show(ui, |ui| {
                            for (k, l) in d.saved.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let in_map = in_map.contains(&l.template);
                                    if ui
                                        .add_enabled(!in_map, egui::Button::new(if in_map { "En el mapa" } else { "Añadir" }))
                                        .clicked()
                                    {
                                        add = Some(l.clone());
                                    }
                                    if ui.small_button("×").on_hover_text("Quitar de la lista").clicked() {
                                        remove_saved = Some(k);
                                    }
                                    ui.label(&l.name).on_hover_text(&l.template);
                                });
                            }
                        });
                    }
                }
            });
        if !open {
            self.webdlg.open = false;
        }
        if connect {
            self.connect_web(ctx);
        }
        if let Some(k) = remove_saved {
            let d = &mut self.webdlg;
            if k < d.saved.len() {
                d.saved.remove(k);
                basemap::save_services(&d.saved);
            }
        }
        if let Some(k) = base {
            let bm = self.basemap.get_or_insert_with(|| basemap::Basemap::new(ctx));
            bm.provider = k;
            bm.on = true;
            bm.loaded = true;
            let name = basemap::PROVIDERS.get(k).map_or("", |p| p.name);
            let msg = match self.project_crs() {
                Some(_) => format!("Mapa base «{name}» cargado como la última capa. Las teselas se descargan de internet y se guardan una semana en la caché del sistema."),
                None => format!("Mapa base «{name}» cargado, pero hace falta un sistema de coordenadas para colocarlo: se pedirá al abrir una capa, o se elige con el botón derecho sobre «Mapa»."),
            };
            self.log(msg);
            ctx.request_repaint();
        }
        if let Some(l) = add {
            self.add_web_layer(ctx, l);
        }
        if let Some(l) = download {
            self.download_wfs(ctx, &l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile_bytes(url: &str) -> Result<Vec<u8>, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(basemap::USER_AGENT)
            .timeout_global(Some(Duration::from_secs(45)))
            .build()
            .into();
        let mut r = agent.get(url).call().map_err(|e| format!("{e}: {url}"))?;
        r.body_mut().read_to_vec().map_err(|e| e.to_string())
    }

    #[test]
    fn latin1_text_is_read_as_such() {
        assert_eq!(ws::decode_text("año".as_bytes()), "año");
        assert_eq!(ws::decode_text(&[0x61, 0xF1, 0x6F]), "año");
    }

    /// Contra los servicios del IGN y del Catastro, que son públicos. Usa la red: se ejecuta con
    /// `cargo test -p hipso-gui -- --ignored real_services`.
    #[test]
    #[ignore = "usa la red"]
    fn real_services_parse_and_serve_tiles() -> Result<(), String> {
        let ign_wms = "https://www.ign.es/wms-inspire/pnoa-ma";
        let ign_wmts = "https://www.ign.es/wmts/pnoa-ma";
        let wms = ws::parse_capabilities(&get_text(&ws::capabilities_url(ign_wms, Kind::Wms))?).map_err(|e| e.to_string())?;
        let wmts = ws::parse_capabilities(&get_text(&ws::capabilities_url(ign_wmts, Kind::Wmts))?).map_err(|e| e.to_string())?;
        assert_eq!((wms.kind, wmts.kind), (Kind::Wms, Kind::Wmts));
        let wl = wms.layers.iter().find(|l| l.name == "OI.OrthoimageCoverage").ok_or("sin la capa de ortofoto en el WMS")?;
        let wsrc = ws::wms_source(&wms, wl, ign_wms, "", None).map_err(|e| e.to_string())?;
        let ml = wmts.layers.iter().find(|l| l.name == "OI.OrthoimageCoverage").ok_or("sin la capa de ortofoto en el WMTS")?;
        let set = ml.matrix_sets.iter().find(|s| wmts.matrix_sets.iter().any(|m| &m.id == *s)).ok_or("sin conjunto de teselas en Web Mercator")?;
        let msrc = ws::wmts_source(&wmts, ml, set, "default", None, ign_wmts).map_err(|e| e.to_string())?;
        // la misma tesela de Madrid por los dos servicios: tienen que dar prácticamente la misma imagen
        let (z, x, y) = (14, 8020, 6178);
        let (a, b) = (
            basemap::decode(&tile_bytes(&hipso_core::tilemap::url(&wsrc.template, z, x, y))?)?,
            basemap::decode(&tile_bytes(&hipso_core::tilemap::url(&msrc.template, z, x, y))?)?,
        );
        assert_eq!((a.0, b.0), ([256, 256], [256, 256]));
        let diff: f64 = a.1.iter().zip(&b.1).map(|(p, q)| f64::from(p.abs_diff(*q))).sum::<f64>() / a.1.len() as f64;
        assert!(diff < 12.0, "WMS y WMTS de una misma tesela difieren {diff:.1} de 255 de media");
        // el WMS del Catastro declara iso-8859-1
        let cat = ws::parse_capabilities(&get_text("https://ovc.catastro.meh.es/cartografia/INSPIRE/spadgcwms.aspx?SERVICE=WMS&REQUEST=GetCapabilities")?).map_err(|e| e.to_string())?;
        assert!(!cat.layers.is_empty() && cat.layers.iter().any(|l| l.crs.iter().any(|c| c.contains("3857"))), "{} capas", cat.layers.len());
        // un WFS: se descargan unos pocos elementos de Madrid y se abren como capa vectorial
        let wfs_url = "https://www.ign.es/wfs-inspire/unidades-administrativas";
        let wfs = ws::parse_capabilities(&get_text(&ws::capabilities_url(wfs_url, Kind::Wfs))?).map_err(|e| e.to_string())?;
        assert_eq!(wfs.kind, Kind::Wfs);
        let fl = wfs.layers.iter().find(|l| l.name.ends_with("AdministrativeUnit")).or(wfs.layers.first()).ok_or("sin tipos de elementos")?;
        let url = ws::wfs_url(&wfs, fl, wfs_url, Some([-3.75, 40.38, -3.65, 40.45]), Some(5));
        let dir = std::env::temp_dir().join("hipso_wfs_test");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join("wfs.geojson");
        let n = ws::wfs_save(&get_text(&url)?, &file).map_err(|e| e.to_string())?;
        assert!(n > 0, "el WFS no devolvió elementos");
        let (v, _, epsg, _) = hipso_core::geojson::read_vector(&file).map_err(|e| e.to_string())?;
        assert!(!v.features.is_empty() && epsg.is_some(), "{} elementos, sistema {epsg:?}", v.features.len());
        // el orden de ejes: unos grados de longitud negativa y de latitud 40, no al revés
        let b = v.bounds;
        assert!(b[0] > -20.0 && b[2] < 6.0 && b[1] > 26.0 && b[3] < 45.0, "ejes cambiados: {b:?}");
        Ok(())
    }
}

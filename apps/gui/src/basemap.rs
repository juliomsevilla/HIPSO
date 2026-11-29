//! Un mapa base bajo las capas: teselas de mapa web (OpenStreetMap por defecto) descargadas en
//! segundo plano, guardadas en disco una semana y dibujadas llevadas al sistema de coordenadas del
//! trabajo.
//!
//! Las teselas vienen de los servidores de los proveedores, así que cada uno tiene condiciones que
//! respetar: un nombre de programa en la petición, como mucho dos descargas a la vez, teselas
//! reutilizadas de la caché en lugar de pedirlas de nuevo y el crédito mostrado en el mapa. No se
//! descarga nada mientras el mapa base está apagado.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Color32, FontId, Pos2, Rect};
use hipso_core::reproject::{self, Transformer};
use hipso_core::tilemap::{self, HALF_WORLD};
use hipso_core::view::Plan;

/// Un origen de teselas.
pub struct Provider {
    pub name: &'static str,
    /// La dirección de una tesela, con `{z}`, `{x}` y `{y}`.
    pub url: &'static str,
    /// El crédito que piden sus condiciones que se muestre.
    pub credit: &'static str,
    pub max_zoom: u8,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        name: "OpenStreetMap (mundial)",
        url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
        credit: "© colaboradores de OpenStreetMap",
        max_zoom: 19,
    },
    Provider {
        name: "Ortofoto PNOA, IGN (España)",
        url: "https://www.ign.es/wmts/pnoa-ma?request=getTile&layer=OI.OrthoimageCoverage&TileMatrixSet=GoogleMapsCompatible&TileMatrix={z}&TileCol={x}&TileRow={y}&format=image/jpeg",
        credit: "Ortofotos PNOA y Sentinel-2 © IGN, CC BY 4.0 scne.es",
        max_zoom: 19,
    },
    Provider {
        name: "Mapa base, IGN (España)",
        url: "https://www.ign.es/wmts/ign-base?request=getTile&layer=IGNBaseTodo&TileMatrixSet=GoogleMapsCompatible&TileMatrix={z}&TileCol={x}&TileRow={y}&format=image/jpeg",
        credit: "Mapa base © IGN, CC BY 4.0 scne.es",
        max_zoom: 19,
    },
    // Sentinel-2 reciente: datos abiertos de Copernicus (uso libre, con la mención). El mosaico
    // se registra al usarlo, con las escenas de los últimos `MOSAIC_DAYS` días y menos de un
    // `MOSAIC_CLOUDS` % de nubes, de la más reciente a la más antigua, en el servicio de teselas del
    // Microsoft Planetary Computer (sin clave; acceso anónimo con límite de peticiones). `{mosaic}`
    // se sustituye por el identificador que devuelve. Las bandas B04, B03 y B02 dan el color
    // natural y B08, B04 y B03 el infrarrojo color (la vegetación sana, en rojo).
    Provider {
        name: "Sentinel-2 color natural, reciente (mundial)",
        url: "https://planetarycomputer.microsoft.com/api/data/v1/mosaic/{mosaic}/tiles/WebMercatorQuad/{z}/{x}/{y}@1x?collection=sentinel-2-l2a&assets=B04&assets=B03&assets=B02&rescale=0,4500&color_formula=gamma+RGB+1.4&pixel_selection=first",
        credit: "Contiene datos modificados de Copernicus Sentinel (últimos 60 días), procesados por Microsoft Planetary Computer",
        max_zoom: 15,
    },
    Provider {
        name: "Sentinel-2 infrarrojo color, reciente (mundial)",
        url: "https://planetarycomputer.microsoft.com/api/data/v1/mosaic/{mosaic}/tiles/WebMercatorQuad/{z}/{x}/{y}@1x?collection=sentinel-2-l2a&assets=B08&assets=B04&assets=B03&rescale=0,6500&color_formula=gamma+RGB+1.3&pixel_selection=first",
        credit: "Contiene datos modificados de Copernicus Sentinel (últimos 60 días), procesados por Microsoft Planetary Computer",
        max_zoom: 15,
    },
];

/// Cuántos días hacia atrás llegan las escenas del mosaico reciente de Sentinel-2.
const MOSAIC_DAYS: i64 = 60;
/// Nubosidad máxima, en %, de una escena del mosaico reciente.
const MOSAIC_CLOUDS: u32 = 10;

/// El mosaico reciente de Sentinel-2: se registra una vez por sesión y su identificador se pone en
/// las direcciones de las teselas.
#[derive(Clone, Debug)]
enum Mosaic {
    Idle,
    Pending,
    Ready(String),
    /// Por qué falló el registro y cuándo; se reintenta pasado un minuto.
    Failed(Instant, String),
}

/// Registra en el servicio el mosaico de las escenas recientes y devuelve su identificador.
fn register_mosaic() -> Result<String, String> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs() as i64
        / 86_400;
    let day = |d: i64| {
        let (y, m, dd) = hipso_core::fieldtype::civil_from_days(d);
        format!("{y:04}-{m:02}-{dd:02}")
    };
    let body = format!(
        r#"{{"collections":["sentinel-2-l2a"],"filter-lang":"cql2-json","filter":{{"op":"<","args":[{{"property":"eo:cloud_cover"}},{MOSAIC_CLOUDS}]}},"datetime":"{}/{}","sortby":[{{"field":"datetime","direction":"desc"}}],"metadata":{{"name":"HIPSO Sentinel-2 reciente"}}}}"#,
        day(now - MOSAIC_DAYS),
        day(now)
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(USER_AGENT)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let text = agent
        .post("https://planetarycomputer.microsoft.com/api/data/v1/mosaic/register")
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    // {"id": …, "searchid":"pc1.…"}: el identificador es texto sin comillas ni barras
    let at = text.find("\"searchid\":\"").ok_or("el servicio no devolvió un identificador")? + 12;
    let id: String = text[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-').collect();
    if id.is_empty() {
        return Err("el servicio devolvió un identificador vacío".into());
    }
    Ok(id)
}

/// El índice del proveedor cuya dirección escribe el usuario.
pub const CUSTOM: usize = PROVIDERS.len();

pub(crate) const USER_AGENT: &str = concat!(
    "HIPSO/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/juliomsevilla/HIPSO)"
);

/// Cuánto tiempo se usa una tesela del disco sin volver a preguntar al servidor.
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);
/// Descargas a la vez: lo máximo que permite la política de teselas de OpenStreetMap.
const WORKERS: usize = 2;
/// Teselas dibujadas como mucho: una vista que necesitara más se dibuja a un zoom más grueso.
const MAX_TILES: usize = 60;
/// Textures kept.
const KEEP_TEXTURES: usize = 320;

type Key = (u64, u8, u32, u32);

struct Job {
    key: Key,
    url: String,
    cache: Option<PathBuf>,
}

#[derive(Default)]
struct Shared {
    queue: VecDeque<Job>,
    /// Teselas que un trabajador ha tomado y no ha terminado.
    started: HashSet<Key>,
}

struct Queue {
    state: Mutex<Shared>,
    wake: Condvar,
}

struct Done {
    key: Key,
    image: Result<([usize; 2], Vec<u8>), String>,
}

enum Slot {
    Ready { tex: egui::TextureHandle, used: u64 },
    Failed(Instant),
}

/// Una capa de un servicio web (WMS, WMTS o teselas XYZ) que se dibuja sobre el mapa base.
#[derive(Clone, Debug, PartialEq)]
pub struct WebLayer {
    pub name: String,
    /// La dirección de una tesela, con `{z}`, `{x}`, `{y}` o `{bbox}`.
    pub template: String,
    pub credit: String,
    pub max_zoom: u8,
    pub on: bool,
    pub opacity: f32,
}

impl WebLayer {
    pub fn new(name: &str, template: &str, credit: &str, max_zoom: u8) -> Self {
        Self {
            name: name.to_string(),
            template: template.to_string(),
            credit: credit.to_string(),
            max_zoom,
            on: true,
            opacity: 1.0,
        }
    }
}

pub struct Basemap {
    pub on: bool,
    /// Hay un mapa base cargado (aunque esté apagado): sale como la última fila del explorador.
    pub loaded: bool,
    pub provider: usize,
    pub custom: String,
    /// Las capas de servicios web, de abajo arriba, sobre el mapa base.
    pub web: Vec<WebLayer>,
    /// Por qué falla cada fuente de teselas (por el identificador de su dirección), para decírselo
    /// al usuario en lugar de dejar un hueco mudo.
    errors: HashMap<u64, String>,
    tiles: HashMap<Key, Slot>,
    queue: Arc<Queue>,
    done: Receiver<Done>,
    /// El sistema para el que se hicieron los transformadores de abajo, y Web Mercator hacia él.
    mapped: Option<(u16, Arc<Transformer>, Arc<Transformer>)>,
    frame: u64,
    mosaic: Arc<Mutex<Mosaic>>,
}

impl Basemap {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new(Queue {
            state: Mutex::new(Shared::default()),
            wake: Condvar::new(),
        });
        let (tx, done) = channel();
        for _ in 0..WORKERS {
            let (q, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || worker(q, tx, ctx));
        }
        Self {
            on: false,
            loaded: false,
            provider: 0,
            custom: String::new(),
            web: Vec::new(),
            errors: HashMap::new(),
            tiles: HashMap::new(),
            queue,
            done,
            mapped: None,
            frame: 0,
            mosaic: Arc::new(Mutex::new(Mosaic::Idle)),
        }
    }

    fn template(&self) -> Option<(&str, &str, u8)> {
        match PROVIDERS.get(self.provider) {
            Some(p) => Some((p.url, p.credit, p.max_zoom)),
            None => {
                let t = self.custom.trim();
                (t.contains("{z}") && t.contains("{x}") && t.contains("{y}")).then_some((
                    t,
                    "mapa base de un servidor propio",
                    19,
                ))
            }
        }
    }

    pub fn credit(&self) -> Option<&str> {
        self.template().map(|t| t.1)
    }

    fn id(template: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        template.hash(&mut h);
        h.finish()
    }

    /// Toma las teselas que terminaron los trabajadores: una textura cada una.
    fn collect(&mut self, ctx: &egui::Context) {
        for _ in 0..12 {
            let Ok(d) = self.done.try_recv() else { return };
            let name = format!("tile-{}-{}-{}", d.key.1, d.key.2, d.key.3);
            match &d.image {
                Ok(_) => {
                    self.errors.remove(&d.key.0);
                }
                Err(e) => {
                    self.errors.insert(d.key.0, e.clone());
                }
            }
            let slot = match d.image {
                Ok((size, rgba)) => Slot::Ready {
                    tex: ctx.load_texture(
                        name,
                        egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                        egui::TextureOptions::LINEAR,
                    ),
                    used: self.frame,
                },
                Err(_) => Slot::Failed(Instant::now()),
            };
            self.tiles.insert(d.key, slot);
        }
        ctx.request_repaint();
    }

    /// El error más reciente de una capa web, para mostrarlo bajo su fila.
    /// Las peticiones `GetFeatureInfo` para saber qué hay en el punto `p` (en el sistema `project`) de
    /// cada capa WMS encendida: el nombre de la capa y, por orden de preferencia, una dirección por
    /// formato de respuesta. `per_px` son las unidades del proyecto que mide un píxel de la vista.
    pub fn info_requests(&self, project: u16, p: (f64, f64), per_px: f64) -> Vec<(String, Vec<String>)> {
        let Ok(to_web) = reproject::transformer(project, 3857) else {
            return Vec::new();
        };
        let (Ok(a), Ok(b)) = (to_web.transform(p.0, p.1), to_web.transform(p.0 + per_px, p.1)) else {
            return Vec::new();
        };
        let metres = (b.0 - a.0).hypot(b.1 - a.1).max(0.01);
        self.web
            .iter()
            .filter(|l| l.on)
            .filter_map(|l| {
                let urls: Vec<String> = hipso_core::webservice::INFO_FORMATS
                    .iter()
                    .filter_map(|f| hipso_core::webservice::feature_info_url(&l.template, a.0, a.1, metres, f))
                    .collect();
                (!urls.is_empty()).then(|| (l.name.clone(), urls))
            })
            .collect()
    }

    pub fn error_of(&self, layer: &WebLayer) -> Option<&str> {
        self.errors.get(&Self::id(&layer.template)).map(String::as_str)
    }

    /// La dirección, el identificador de caché y el zoom máximo del mapa base elegido; el mosaico
    /// reciente de Sentinel-2 se registra la primera vez que se usa. `Err` lleva lo que hay que
    /// decir al usuario.
    fn base_template(&mut self, ctx: &egui::Context) -> Result<(String, u64, u8), String> {
        let Some((template, _, max_zoom)) = self.template().map(|(a, b, c)| (a.to_string(), b, c))
        else {
            return Err("Mapa base: escribe una dirección con {z}, {x} e {y}".into());
        };
        // la caché se guarda por la dirección con su hueco sin rellenar, de modo que el mosaico de
        // cada sesión (que cambia con los días) comparta las teselas ya bajadas
        let cache_id = Self::id(&template);
        if !template.contains("{mosaic}") {
            return Ok((template, cache_id, max_zoom));
        }
        let state = self.mosaic.lock().map(|m| m.clone()).unwrap_or(Mosaic::Idle);
        match state {
            Mosaic::Ready(id) => Ok((template.replace("{mosaic}", &id), cache_id, max_zoom)),
            Mosaic::Pending => {
                ctx.request_repaint_after(Duration::from_millis(500));
                Err("Mapa base: preparando el mosaico reciente de Sentinel-2…".into())
            }
            Mosaic::Failed(at, why) if at.elapsed() < Duration::from_secs(60) => {
                ctx.request_repaint_after(Duration::from_secs(5));
                Err(format!("Mapa base: no se pudo preparar el mosaico de Sentinel-2 ({why}); se reintenta en un minuto"))
            }
            Mosaic::Idle | Mosaic::Failed(..) => {
                if let Ok(mut m) = self.mosaic.lock() {
                    *m = Mosaic::Pending;
                }
                let (shared, c) = (self.mosaic.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let r = register_mosaic();
                    if let Ok(mut m) = shared.lock() {
                        *m = match r {
                            Ok(id) => Mosaic::Ready(id),
                            Err(e) => Mosaic::Failed(Instant::now(), e),
                        };
                    }
                    c.request_repaint();
                });
                ctx.request_repaint_after(Duration::from_millis(500));
                Err("Mapa base: preparando el mosaico reciente de Sentinel-2…".into())
            }
        }
    }

    /// Dibuja las teselas de una fuente bajo la vista y pide las que faltan. `bounds` es lo que
    /// muestra la vista en metros de Web Mercator.
    #[allow(clippy::too_many_arguments)]
    fn paint_source(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        plan: &Plan,
        rect: Rect,
        (w, h): (usize, usize),
        from_map: &Transformer,
        bounds: [f64; 4],
        (template, pid, max_zoom): (&str, u64, u8),
        tint: Color32,
    ) {
        let mut z = tilemap::zoom_for((bounds[2] - bounds[0]) / w.max(1) as f64, max_zoom);
        let mut tiles = tilemap::tiles_in(bounds, z);
        while tiles.len() > MAX_TILES && z > 0 {
            z -= 1;
            tiles = tilemap::tiles_in(bounds, z);
        }
        let centre = [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0];
        let mut missing: Vec<(f64, Key)> = Vec::new();
        for (z, x, y) in &tiles {
            let key = (pid, *z, *x, *y);
            let e = tilemap::extent(*z, *x, *y);
            match self.tiles.get_mut(&key) {
                Some(Slot::Ready { tex, used }) => {
                    *used = self.frame;
                    // la tesela se curva según difieren los dos sistemas: más celdas donde es
                    // grande
                    crate::warp::paint_warped(painter, tex.id(), e, from_map, plan, rect, w, h, tint, 10);
                }
                Some(Slot::Failed(at)) if at.elapsed() < Duration::from_secs(30) => {}
                _ => {
                    let d = (e[0] + e[2]) / 2.0 - centre[0];
                    let f = (e[1] + e[3]) / 2.0 - centre[1];
                    missing.push((d * d + f * f, key));
                }
            }
        }
        if !missing.is_empty() {
            missing.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Ok(mut s) = self.queue.state.lock() {
                // solo se descartan las peticiones pendientes de esta fuente: las de las demás
                // capas siguen su camino
                s.queue.retain(|j| j.key.0 != pid);
                for (_, key) in missing {
                    if !s.started.contains(&key) {
                        s.queue.push_back(Job {
                            key,
                            url: tilemap::url(template, key.1, key.2, key.3),
                            cache: cache_file(pid, key),
                        });
                    }
                }
            }
            self.queue.wake.notify_all();
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Dibuja el mapa base y las capas de servicios web bajo la vista; pide las teselas que faltan.
    /// `project` es el código EPSG del sistema del trabajo. Devuelve lo que hay que decir al
    /// usuario cuando no se puede dibujar nada.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        plan: &Plan,
        rect: Rect,
        w: usize,
        h: usize,
        project: Option<u16>,
    ) -> Option<String> {
        if !self.on && !self.web.iter().any(|l| l.on) {
            return None;
        }
        self.frame += 1;
        let Some(project) = project else {
            return Some(
                "Mapa base: la vista no tiene sistema de coordenadas. Elígelo con el botón derecho sobre «Mapa» (Cambiar el sistema de coordenadas de la vista)"
                    .into(),
            );
        };
        if self.mapped.as_ref().is_none_or(|m| m.0 != project) {
            let pair = reproject::transformer(3857, project)
                .and_then(|a| reproject::transformer(project, 3857).map(|b| (a, b)));
            match pair {
                Ok((a, b)) => self.mapped = Some((project, Arc::new(a), Arc::new(b))),
                Err(e) => return Some(format!("Mapa base: no se puede pasar a {project}: {e}")),
            }
        }
        let (_, from_map, to_map) = self.mapped.clone()?;
        self.collect(ctx);
        // lo que muestra la vista, en metros de Web Mercator
        let (lo, hi) = (
            plan.to_map(0.0, h as f64, w, h),
            plan.to_map(w as f64, 0.0, w, h),
        );
        let Ok(b) = to_map.transform_bounds((lo.0, lo.1, hi.0, hi.1)) else {
            return Some("Mapa base: esta zona queda fuera del mapa mundial".into());
        };
        let bounds = [
            b.0.max(-HALF_WORLD),
            b.1.max(-HALF_WORLD),
            b.2.min(HALF_WORLD),
            b.3.min(HALF_WORLD),
        ];
        if !(bounds[2] > bounds[0] && bounds[3] > bounds[1]) {
            return Some("Mapa base: esta zona queda fuera del mapa mundial".into());
        }
        let mut note = None;
        let mut credits: Vec<String> = Vec::new();
        if self.on {
            match self.base_template(ctx) {
                Ok((template, pid, max_zoom)) => {
                    self.paint_source(ctx, painter, plan, rect, (w, h), &from_map, bounds, (&template, pid, max_zoom), Color32::WHITE);
                }
                Err(msg) => note = Some(msg),
            }
            if let Some(c) = self.credit() {
                credits.push(c.to_string());
            }
        }
        for k in 0..self.web.len() {
            if !self.web[k].on {
                continue;
            }
            let l = self.web[k].clone();
            let tint = Color32::from_white_alpha((l.opacity.clamp(0.0, 1.0) * 255.0) as u8);
            self.paint_source(ctx, painter, plan, rect, (w, h), &from_map, bounds, (&l.template, Self::id(&l.template), l.max_zoom), tint);
            if !l.credit.is_empty() && !credits.contains(&l.credit) {
                credits.push(l.credit);
            }
        }
        // mantener acotada la memoria: se sueltan las texturas menos recientes en pantalla
        if self.tiles.len() > KEEP_TEXTURES {
            let mut used: Vec<(u64, Key)> = self
                .tiles
                .iter()
                .filter_map(|(k, s)| match s {
                    Slot::Ready { used, .. } => Some((*used, *k)),
                    Slot::Failed(_) => None,
                })
                .collect();
            used.sort();
            for (_, k) in used.into_iter().take(self.tiles.len() - KEEP_TEXTURES + 40) {
                self.tiles.remove(&k);
            }
        }
        // los créditos que piden los proveedores
        if !credits.is_empty() {
            let credit = credits.join(" · ");
            let font = FontId::proportional(11.0);
            let galley = painter.layout(credit.clone(), font.clone(), Color32::BLACK, (rect.width() - 24.0).max(80.0));
            let r = Rect::from_min_size(
                Pos2::new(
                    rect.right() - galley.size().x - 10.0,
                    rect.bottom() - galley.size().y - 6.0,
                ),
                galley.size() + egui::vec2(8.0, 3.0),
            );
            painter.rect_filled(r, 2.0, Color32::from_white_alpha(200));
            painter.galley(r.min + egui::vec2(4.0, 1.5), galley, Color32::BLACK);
        }
        note
    }
}

/// Las capas de servicios que el usuario guardó para reutilizarlas: una por línea, con el nombre,
/// la dirección, el crédito y el zoom máximo separados por tabuladores.
fn saved_file() -> Option<PathBuf> {
    Some(crate::prefs::config_dir()?.join("servicios_web.txt"))
}

pub fn saved_services() -> Vec<WebLayer> {
    let Some(text) = saved_file().and_then(|f| std::fs::read_to_string(f).ok()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (name, url, credit, zoom) = (f.next()?, f.next()?, f.next()?, f.next()?);
            Some(WebLayer::new(name, url, credit, zoom.parse().ok()?))
        })
        .collect()
}

pub fn save_services(list: &[WebLayer]) {
    let Some(file) = saved_file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let text: String = list
        .iter()
        .map(|l| format!("{}\t{}\t{}\t{}\n", clean(&l.name), clean(&l.template), clean(&l.credit), l.max_zoom))
        .collect();
    let _ = std::fs::write(file, text);
}

/// La carpeta de las teselas: en la carpeta de caché del sistema.
pub fn tiles_dir() -> Option<PathBuf> {
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?
    };
    Some(base.join("HIPSO").join("tiles"))
}

/// Dónde se guarda una tesela.
fn cache_file(provider: u64, key: Key) -> Option<PathBuf> {
    Some(
        tiles_dir()?
            .join(format!("{provider:016x}"))
            .join(key.1.to_string())
            .join(key.2.to_string())
            .join(format!("{}.tile", key.3)),
    )
}

/// Archivos y bytes que ocupan las teselas guardadas.
pub fn tiles_size() -> (usize, u64) {
    fn walk(d: &std::path::Path) -> (usize, u64) {
        let Ok(rd) = std::fs::read_dir(d) else {
            return (0, 0);
        };
        rd.flatten().fold((0, 0), |(n, b), e| match e.metadata() {
            Ok(m) if m.is_dir() => {
                let (n2, b2) = walk(&e.path());
                (n + n2, b + b2)
            }
            Ok(m) => (n + 1, b + m.len()),
            Err(_) => (n, b),
        })
    }
    tiles_dir().map_or((0, 0), |d| walk(&d))
}

/// Borra las teselas guardadas; se descargan de nuevo cuando el mapa las necesita.
pub fn clear_tiles() -> (usize, u64) {
    let done = tiles_size();
    if let Some(d) = tiles_dir() {
        let _ = std::fs::remove_dir_all(d);
    }
    done
}

fn worker(queue: Arc<Queue>, tx: Sender<Done>, ctx: egui::Context) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(USER_AGENT)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    loop {
        let job = {
            let Ok(mut s) = queue.state.lock() else {
                return;
            };
            loop {
                if let Some(j) = s.queue.pop_front() {
                    s.started.insert(j.key);
                    break j;
                }
                s = match queue.wake.wait(s) {
                    Ok(s) => s,
                    Err(_) => return,
                };
            }
        };
        let image = fetch(&agent, &job).and_then(|bytes| decode(&bytes));
        if let Ok(mut s) = queue.state.lock() {
            s.started.remove(&job.key);
        }
        if tx
            .send(Done {
                key: job.key,
                image,
            })
            .is_err()
        {
            return;
        }
        ctx.request_repaint();
    }
}

/// Los bytes de una tesela: del disco si están frescos o, si no, del servidor (y se guardan).
fn fetch(agent: &ureq::Agent, job: &Job) -> Result<Vec<u8>, String> {
    let age = |p: &PathBuf| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
    };
    if let Some(p) = &job.cache
        && age(p).is_some_and(|a| a < KEEP)
        && let Ok(b) = std::fs::read(p)
    {
        return Ok(b);
    }
    let got = agent
        .get(&job.url)
        .call()
        .map_err(|e| e.to_string())
        .and_then(|mut r| r.body_mut().read_to_vec().map_err(|e| e.to_string()));
    // un servidor que se queja devuelve a menudo un texto (XML) con estado 200: no es una tesela y
    // no debe quedarse una semana en la caché
    let got = got.and_then(|bytes| {
        let image = bytes.starts_with(&[0x89, b'P', b'N', b'G']) || bytes.starts_with(&[0xFF, 0xD8]);
        if image {
            Ok(bytes)
        } else {
            let text = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]);
            let plain: String = text
                .split('<')
                .filter_map(|s| s.split_once('>').map(|x| x.1.trim()).filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join(" ");
            Err(format!(
                "el servicio no devolvió una imagen: {}",
                if plain.is_empty() { text.trim().chars().take(120).collect::<String>() } else { plain.chars().take(160).collect() }
            ))
        }
    });
    match got {
        Ok(bytes) => {
            if let Some(p) = &job.cache
                && let Some(dir) = p.parent()
                && std::fs::create_dir_all(dir).is_ok()
            {
                let _ = std::fs::write(p, &bytes);
            }
            Ok(bytes)
        }
        // sin conexión, una tesela antigua es mejor que ninguna
        Err(e) => job
            .cache
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .ok_or(e),
    }
}

/// Una tesela PNG o JPEG como RGBA.
pub fn decode(bytes: &[u8]) -> Result<([usize; 2], Vec<u8>), String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().map_err(|e| e.to_string())?;
        let size = reader.output_buffer_size().ok_or("PNG demasiado grande")?;
        let mut buf = vec![0u8; size];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let (w, h) = (info.width as usize, info.height as usize);
        let px = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => px.to_vec(),
            png::ColorType::Rgb => px
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => px
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[0], c[0], c[1]])
                .collect(),
            png::ColorType::Grayscale => px.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
            png::ColorType::Indexed => return Err("PNG indexado sin expandir".into()),
        };
        if rgba.len() != w * h * 4 {
            return Err("PNG con un tamaño que no cuadra".into());
        }
        return Ok(([w, h], rgba));
    }
    let mut dec = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    let px = dec.decode().map_err(|e| format!("{e:?}"))?;
    let info = dec.info().ok_or("JPEG sin cabecera")?;
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    let rgba: Vec<u8> = match px.len() {
        n if n == w * h * 3 => px
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        n if n == w * h => px.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        _ => return Err("JPEG con un tamaño que no cuadra".into()),
    };
    Ok(([w, h], rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_tile_decodes_to_rgba() -> Result<(), String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().map_err(|e| e.to_string())?;
            w.write_image_data(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30])
                .map_err(|e| e.to_string())?;
        }
        let (size, rgba) = decode(&out)?;
        assert_eq!(size, [2, 2]);
        assert_eq!(&rgba[..8], &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&rgba[12..], &[10, 20, 30, 255]);
        assert!(decode(b"not an image").is_err());
        Ok(())
    }

    #[test]
    fn urls_and_cache_paths_are_per_provider() {
        let a = Basemap::id("https://a/{z}/{x}/{y}");
        let b = Basemap::id("https://b/{z}/{x}/{y}");
        assert_ne!(a, b);
        if let (Some(p), Some(q)) = (cache_file(a, (a, 3, 4, 5)), cache_file(b, (b, 3, 4, 5))) {
            assert_ne!(p, q);
            assert!(p.ends_with("3/4/5.tile"));
        }
    }

    /// Necesita internet: los servidores reales responden con imágenes que este programa puede
    /// leer.
    #[test]
    #[ignore]
    fn real_tiles_download_and_decode() -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        for p in PROVIDERS {
            let job = Job {
                key: (0, 12, 2005, 1544),
                url: tilemap::url(p.url, 12, 2005, 1544),
                cache: None,
            };
            let ([w, h], rgba) = decode(&fetch(&agent, &job)?)?;
            assert_eq!((w, h), (256, 256), "{}", p.name);
            // un mapa no es de un solo color plano
            let first = &rgba[..4];
            assert!(
                rgba.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|c| c.as_slice() != first),
                "{}",
                p.name
            );
        }
        Ok(())
    }
}

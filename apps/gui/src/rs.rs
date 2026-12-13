//! Rásteres en el mapa: imágenes multibanda (fotos aéreas, escenas de satélite) leídas por ventana
//! de la pirámide que hay dentro del archivo, de modo que cualquier tamaño se ve nítido a cualquier
//! zoom, rejillas de una banda con su simbología (estirado, clases, relieve sombreado),
//! composiciones de color e índices espectrales.

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, channel};

use super::*;
use crate::symbology::ramp_rgb;
use hipso_core::pyramid::Pyramid;
use hipso_core::raster::{self, BandStats, Expr, INDICES, Image as BandImage, RgbStyle};

/// Cómo se asignan los valores de una banda al negro y al blanco.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stretch {
    /// Cada valor toma el tono de su posición entre los demás (ecualización del histograma).
    Equalized,
    /// El rango del tipo de datos (0–255 para fotos).
    None,
    MinMax,
    /// Del percentil 2 al 98.
    Percent,
    /// La media más o menos dos desviaciones típicas.
    Sigma,
    /// Los límites escritos, los mismos para cada banda mostrada (reflectancia de Sentinel-2: 0 a
    /// 3000).
    Manual,
    /// Los límites de cada canal copiados de otra capa al pegar su simbología.
    Fixed,
}

impl Stretch {
    pub const ALL: [Stretch; 6] = [
        Stretch::None,
        Stretch::MinMax,
        Stretch::Percent,
        Stretch::Sigma,
        Stretch::Manual,
        Stretch::Equalized,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stretch::None => "Sin estirar",
            Stretch::MinMax => "Mínimo–máximo",
            Stretch::Percent => "Percentiles 2–98 %",
            Stretch::Sigma => "±2 desviaciones",
            Stretch::Manual => "Cortes manuales",
            Stretch::Equalized => "Ecualizado",
            Stretch::Fixed => "Valores copiados",
        }
    }
}

/// La imagen de una ventana de la imagen, al nivel que conviene al zoom.
pub struct ViewTex {
    tex: egui::TextureHandle,
    /// West, south, east, north.
    extent: [f64; 4],
    level: usize,
    /// Se leyó una celda de cada `step` del nivel.
    step: usize,
    rev: u64,
}

type Window = Result<(Vec<u8>, [usize; 2], [f64; 4]), String>;

struct ViewJob {
    rx: Receiver<Window>,
    level: usize,
    step: usize,
    rev: u64,
}

pub struct ImageLayer {
    pub pyr: Arc<Pyramid>,
    /// La imagen entera a una resolución reducida: vista previa, estadísticos, valores e índices.
    pub work: Arc<BandImage>,
    /// Píxeles del archivo por píxel de `work`, a lo largo de cada eje.
    pub reduction: usize,
    pub stats: Vec<BandStats>,
    pub bands: [usize; 3],
    pub stretch: Stretch,
    /// El valor más bajo y más alto que se pinta con `Stretch::Manual`.
    pub manual: [f32; 2],
    /// El valor más bajo y más alto de cada canal con `Stretch::Fixed`.
    pub fixed: [[f32; 2]; 3],
    pub brightness: f32,
    pub contrast: f32,
    pub gamma: f32,
    /// Balance de blancos de mundo gris sobre el compuesto de tres bandas.
    pub balance: bool,
    /// Los cuantiles de cada banda de `work`, calculados la primera vez que se ecualiza.
    quantiles: Vec<OnceLock<Arc<Vec<f32>>>>,
    /// Pseudocolor monobanda: la rampa (índice en `RAMPS`) y si va invertida; sin ella, gris o
    /// compuesto de tres bandas.
    pub pseudo: Option<(usize, bool)>,
    rev: u64,
    preview: egui::TextureHandle,
    view: Option<ViewTex>,
    job: Option<ViewJob>,
    last_plan: (f64, f64, f64),
    steady_since: Instant,
    /// Lleva las coordenadas de la imagen al sistema del trabajo, cuando difieren.
    pub warp: Option<Arc<hipso_core::reproject::Transformer>>,
    /// El paso contrario, del sistema del mapa al de la imagen: con él se sabe qué parte del archivo
    /// hay que leer con detalle y qué píxel está bajo el cursor.
    unwarp: Option<Arc<hipso_core::reproject::Transformer>>,
}

impl ImageLayer {
    /// Cambia el paso de la imagen al sistema del mapa (`None`: está en él) y descarta lo que ya
    /// tenía leído, que estaba en el sistema anterior.
    pub fn set_warp(
        &mut self,
        warp: Option<(Arc<hipso_core::reproject::Transformer>, Arc<hipso_core::reproject::Transformer>)>,
    ) {
        (self.warp, self.unwarp) = match warp {
            Some((to_map, to_image)) => (Some(to_map), Some(to_image)),
            None => (None, None),
        };
        self.view = None;
        self.job = None;
        self.last_plan = (0.0, 0.0, 0.0);
    }
}

/// Los dos pasos entre el sistema `from` de una imagen y el `to` del mapa: de la imagen al mapa y
/// del mapa a la imagen.
pub fn warp_pair(
    from: u16,
    to: u16,
) -> hipso_core::Result<(Arc<hipso_core::reproject::Transformer>, Arc<hipso_core::reproject::Transformer>)> {
    Ok((
        Arc::new(hipso_core::reproject::transformer(from, to)?),
        Arc::new(hipso_core::reproject::transformer(to, from)?),
    ))
}

/// Una imagen abierta: su pirámide, la imagen entera reducida y la reducción.
type Opened = Result<(Arc<Pyramid>, BandImage, usize), String>;

pub struct ImageJob {
    pub path: PathBuf,
    pub rx: Receiver<Opened>,
    pub started: Instant,
}

/// La imagen con un píxel de cada `n` a lo largo de cada lado, de modo que tenga como mucho `max`
/// píxeles de ancho (una textura tiene un límite que depende de la tarjeta gráfica: 8192 es
/// habitual).
fn reduced(img: &BandImage, max: usize) -> std::borrow::Cow<'_, BandImage> {
    let step = (img.cols.max(img.rows) / max.max(1) + 1).max(1);
    if img.cols.max(img.rows) <= max {
        return std::borrow::Cow::Borrowed(img);
    }
    let (cols, rows) = (img.cols / step, img.rows / step);
    let bands = img
        .bands
        .iter()
        .map(|b| {
            (0..cols * rows)
                .map(|i| b[(i / cols) * step * img.cols + (i % cols) * step])
                .collect()
        })
        .collect();
    std::borrow::Cow::Owned(BandImage {
        cols,
        rows,
        cell: img.cell * step as f64,
        bands,
        ..img.clone()
    })
}

/// La imagen de una imagen, de como mucho 4096 píxeles de ancho.
fn picture(ctx: &egui::Context, name: &str, img: &BandImage, st: &RgbStyle) -> egui::TextureHandle {
    let src = reduced(img, 4096);
    let rgba = raster::composite_style(&src, st);
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied([src.cols.max(1), src.rows.max(1)], &rgba),
        GRID_TEXTURE,
    )
}

impl ImageLayer {
    fn new(
        ctx: &egui::Context,
        name: &str,
        pyr: Arc<Pyramid>,
        work: BandImage,
        reduction: usize,
    ) -> Self {
        let stats: Vec<BandStats> = work.bands.iter().map(|b| raster::band_stats(b)).collect();
        let nb = work.bands.len();
        let photo = pyr.bits == 8;
        let mut l = Self {
            bands: if nb >= 3 { [0, 1, 2] } else { [0, 0, 0] },
            stretch: if photo {
                Stretch::None
            } else {
                Stretch::Percent
            },
            manual: [0.0, 1.0],
            fixed: [[0.0, 1.0]; 3],
            brightness: 0.0,
            contrast: 1.0,
            gamma: 1.0,
            balance: false,
            quantiles: (0..nb).map(|_| OnceLock::new()).collect(),
            // una sola banda se pinta con su rampa; de entrada, en grises
            pseudo: (nb == 1).then_some((crate::symbology::GREYS, false)),
            rev: 0,
            preview: ctx.load_texture(
                name,
                egui::ColorImage::filled([1, 1], Color32::TRANSPARENT),
                GRID_TEXTURE,
            ),
            view: None,
            job: None,
            last_plan: (0.0, 0.0, 0.0),
            steady_since: Instant::now(),
            warp: None,
            unwarp: None,
            pyr,
            work: Arc::new(work),
            reduction,
            stats,
        };
        l.restyle(ctx, name);
        l
    }

    /// La asignación de valores a colores, a partir del estirado y de la elección de bandas.
    pub fn style(&self) -> RgbStyle {
        let mut lo = [0.0; 3];
        let mut hi = [1.0; 3];
        for k in 0..3 {
            let s = self.stats.get(self.bands[k]).copied().unwrap_or_default();
            (lo[k], hi[k]) = match self.stretch {
                Stretch::None => match self.pyr.bits {
                    8 => (0.0, 255.0),
                    16 => (0.0, 65535.0),
                    _ => (s.min, s.max),
                },
                Stretch::MinMax | Stretch::Equalized => (s.min, s.max),
                Stretch::Percent => (s.p2, s.p98),
                Stretch::Sigma => (s.mean - 2.0 * s.std, s.mean + 2.0 * s.std),
                Stretch::Manual => (self.manual[0], self.manual[1].max(self.manual[0] + 1e-6)),
                Stretch::Fixed => {
                    let [a, b] = self.fixed[k];
                    (a, b.max(a + 1e-6))
                }
            };
        }
        if self.balance && self.composite() && self.stretch != Stretch::Equalized {
            let means = self.bands.map(|b| self.stats.get(b).map_or(0.0, |s| s.mean));
            hi = raster::grey_world(lo, hi, means).unwrap_or(hi);
        }
        let equalize = (self.stretch == Stretch::Equalized).then(|| {
            self.bands.map(|b| {
                let b = if b < self.quantiles.len() { b } else { 0 };
                self.quantiles[b]
                    .get_or_init(|| Arc::new(raster::quantiles(&self.work.bands[b])))
                    .clone()
            })
        });
        RgbStyle {
            equalize,
            bands: self.bands,
            lo,
            hi,
            brightness: self.brightness,
            contrast: self.contrast,
            gamma: self.gamma,
            palette: self.pseudo.map(|(ramp, invert)| {
                (0..256)
                    .map(|k| crate::symbology::ramp_rgb(ramp, f64::from(k) / 255.0, invert))
                    .collect()
            }),
        }
    }

    /// Si se pintan tres bandas distintas como rojo, verde y azul.
    pub fn composite(&self) -> bool {
        !(self.work.bands.len() == 1 || self.pseudo.is_some() || self.bands == [self.bands[0]; 3])
    }

    /// La leyenda: las tres bandas de un compuesto o, con una sola, su nombre y la rampa con los
    /// valores de los extremos.
    pub fn legend(&self) -> Vec<(String, [u8; 3])> {
        if self.composite() {
            return [[220, 60, 60], [60, 170, 80], [60, 110, 220]]
                .into_iter()
                .zip(self.bands)
                .map(|(c, b)| (self.pyr.band_label(b), c))
                .collect();
        }
        let st = self.style();
        let value = tone_value(st.lo[0], st.hi[0], st.equalize.as_ref().map(|q| q[0].as_slice()));
        let ramp = ramp_legend(value, |t| match self.pseudo {
            Some((ramp, invert)) => ramp_rgb(ramp, t, invert),
            None => [(t * 255.0) as u8; 3],
        });
        let mut out = Vec::new();
        if self.work.bands.len() > 1 {
            out.push((self.pyr.band_label(self.bands[0]), [150, 150, 150]));
        }
        out.extend(ramp);
        out
    }

    /// El estilo cambió: la vista previa se redibuja ahora y la ventana nítida se vuelve a leer.
    pub fn restyle(&mut self, ctx: &egui::Context, name: &str) {
        self.rev += 1;
        self.view = None;
        self.job = None;
        self.preview = picture(ctx, &format!("img-{name}"), &self.work, &self.style());
    }

    /// La extensión en el sistema del trabajo (x mínima, y mínima, x máxima, y máxima).
    pub fn display_extent(&self) -> [f64; 4] {
        let e = self.pyr.extent();
        match &self.warp {
            Some(t) => t
                .transform_bounds((e[0], e[1], e[2], e[3]))
                .map_or(e, |b| [b.0, b.1, b.2, b.3]),
            None => e,
        }
    }

    /// Un rectángulo del mapa en el sistema de la imagen (el que lo envuelve, si son distintos).
    pub fn image_rect(&self, r: [f64; 4]) -> Option<[f64; 4]> {
        match &self.unwarp {
            Some(t) => t
                .transform_bounds((r[0], r[1], r[2], r[3]))
                .ok()
                .map(|b| [b.0, b.1, b.2, b.3]),
            None => Some(r),
        }
    }

    /// Los valores de banda en un punto del mapa, a partir de la imagen reducida.
    pub fn values_at(&self, x: f64, y: f64) -> Option<String> {
        let (x, y) = match &self.unwarp {
            Some(t) => t.transform(x, y).ok()?,
            None => (x, y),
        };
        // el píxel del archivo; si no se puede leer, el de la copia reducida
        let exact = {
            let (cell, ext) = (self.pyr.cell, self.pyr.extent());
            let inside = x >= ext[0] && x < ext[2] && y > ext[1] && y <= ext[3];
            inside
                .then(|| {
                    let cx = self.pyr.x0 + (((x - self.pyr.x0) / cell).floor() + 0.5) * cell;
                    let cy = self.pyr.y_top - (((self.pyr.y_top - y) / cell).floor() + 0.5) * cell;
                    let q = cell * 0.25;
                    self.pyr.read(0, [cx - q, cy - q, cx + q, cy + q]).ok()
                })
                .flatten()
        };
        let w: &BandImage = exact.as_ref().unwrap_or(&self.work);
        let c = ((x - w.x0) / w.cell).floor();
        let r = ((w.y0 + w.rows as f64 * w.cell - y) / w.cell).floor();
        if c < 0.0 || r < 0.0 || c as usize >= w.cols || r as usize >= w.rows {
            return None;
        }
        let i = r as usize * w.cols + c as usize;
        let v: Vec<String> = w
            .bands
            .iter()
            .enumerate()
            .map(|(b, v)| {
                // los datos con decimales (métricas, reflectancias) no se redondean a enteros
                let value = if v[i].fract() == 0.0 {
                    format!("{:.0}", v[i])
                } else {
                    format!("{:.3}", v[i])
                };
                match self.pyr.band_names.get(b).filter(|n| !n.is_empty()) {
                    Some(n) => format!("{n}={value}"),
                    None => format!("B{}={value}", b + 1),
                }
            })
            .collect();
        // con muchas bandas, una línea no cabe
        if v.len() > 6 {
            Some(format!("\n   {}", v.join("\n   ")))
        } else {
            Some(v.join("  "))
        }
    }

    /// Recoge la ventana que terminó y empieza a leer la que necesita la vista, una vez que la
    /// vista ha estado quieta un momento. Devuelve verdadero mientras algo está pendiente.
    pub fn update(&mut self, ctx: &egui::Context, plan: &Plan, w: usize, h: usize) -> bool {
        let finished = self
            .job
            .as_ref()
            .and_then(|j| j.rx.try_recv().ok().map(|r| (j.level, j.step, j.rev, r)));
        if let Some((level, step, rev, r)) = finished {
            self.job = None;
            if let Ok((rgba, [cols, rows], extent)) = r
                && rev == self.rev
            {
                self.view = Some(ViewTex {
                    tex: ctx.load_texture(
                        "img-window",
                        egui::ColorImage::from_rgba_unmultiplied([cols, rows], &rgba),
                        GRID_TEXTURE,
                    ),
                    extent,
                    level,
                    step,
                    rev,
                });
            }
        }
        let cur = (plan.cx, plan.cy, plan.scale);
        if cur != self.last_plan {
            self.last_plan = cur;
            self.steady_since = Instant::now();
        }
        let (lo, hi) = (
            plan.to_map(0.0, h as f64, w, h),
            plan.to_map(w as f64, 0.0, w, h),
        );
        let ext = self.pyr.extent();
        // lo que se ve, en el sistema de la imagen, y lo que mide ahí un punto de pantalla
        let (seen, per_px) = match &self.unwarp {
            Some(t) => {
                let Ok(b) = t.transform_bounds((lo.0, lo.1, hi.0, hi.1)) else {
                    return false;
                };
                (
                    [b.0, b.1, b.2, b.3],
                    ((b.2 - b.0) / w.max(1) as f64).min((b.3 - b.1) / h.max(1) as f64),
                )
            }
            None => ([lo.0, lo.1, hi.0, hi.1], 1.0 / plan.scale),
        };
        let vis = [
            seen[0].max(ext[0]),
            seen[1].max(ext[1]),
            seen[2].min(ext[2]),
            seen[3].min(ext[3]),
        ];
        if vis[2] <= vis[0] || vis[3] <= vis[1] {
            return false;
        }
        // si la vista previa ya es tan fina como la pantalla, no hay nada que leer
        let thinned = self.work.cols.max(self.work.rows);
        let thinned = if thinned > 4096 { thinned / 4096 + 1 } else { 1 };
        if per_px >= self.work.cell * thinned as f64 {
            return false;
        }
        let n = self.pyr.levels.len();
        let mut level = self.pyr.level_for(per_px);
        let px = |level: usize, a: f64, b: f64| (b - a) / self.pyr.cell_at(level);
        while level + 1 < n
            && (px(level, vis[0], vis[2]) > 3500.0 || px(level, vis[1], vis[3]) > 3500.0)
        {
            level += 1;
        }
        // la ventana: lo que se ve más un margen
        let (dx, dy) = ((vis[2] - vis[0]) * 0.3, (vis[3] - vis[1]) * 0.3);
        let window = [
            (vis[0] - dx).max(ext[0]),
            (vis[1] - dy).max(ext[1]),
            (vis[2] + dx).min(ext[2]),
            (vis[3] + dy).min(ext[3]),
        ];
        // sin un nivel reducido que sirva (un .vrt, un GeoTIFF sin vistas) se salta celdas: nunca
        // más finas que la pantalla ni más de las que caben en una textura
        let cells = px(level, window[0], window[2]).max(px(level, window[1], window[3]));
        let step = ((per_px / self.pyr.cell_at(level)).floor() as usize)
            .max(((cells + 2.0) / 4096.0).ceil() as usize)
            .max(1);
        let inside = |a: &[f64; 4], b: &[f64; 4]| {
            let e = 1e-6;
            a[0] <= b[0] + e && a[1] <= b[1] + e && a[2] >= b[2] - e && a[3] >= b[3] - e
        };
        if self.view.as_ref().is_some_and(|v| {
            v.level == level && v.step <= step && v.rev == self.rev && inside(&v.extent, &vis)
        }) {
            return false;
        }
        // una lectura cada vez: si la vista cambió entretanto, la siguiente la corrige
        if self.job.as_ref().is_some_and(|j| j.rev == self.rev) {
            return true;
        }
        let wait = Duration::from_millis(120);
        if self.steady_since.elapsed() < wait {
            ctx.request_repaint_after(wait);
            return true;
        }
        let (pyr, st, rev) = (self.pyr.clone(), self.style(), self.rev);
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = pyr
                .read_step(level, window, step)
                .map(|img| {
                    let extent = [
                        img.x0,
                        img.y0,
                        img.x0 + img.cols as f64 * img.cell,
                        img.y0 + img.rows as f64 * img.cell,
                    ];
                    (
                        raster::composite_style(&img, &st),
                        [img.cols, img.rows],
                        extent,
                    )
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.job = Some(ViewJob { rx, level, step, rev });
        true
    }

    /// Dibuja la vista previa sobre toda la imagen y la ventana nítida sobre ella.
    pub fn paint(
        &self,
        painter: &egui::Painter,
        plan: &Plan,
        rect: Rect,
        w: usize,
        h: usize,
        opacity: f32,
    ) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let tint = Color32::from_white_alpha((opacity.clamp(0.0, 1.0) * 255.0) as u8);
        let clip = painter.with_clip_rect(rect);
        let at = |e: &[f64; 4]| {
            let (a, b) = (
                plan.to_screen(e[0], e[3], w, h),
                plan.to_screen(e[2], e[1], w, h),
            );
            Rect::from_min_max(
                Pos2::new(a.0 as f32, a.1 as f32) + rect.min.to_vec2(),
                Pos2::new(b.0 as f32, b.1 as f32) + rect.min.to_vec2(),
            )
        };
        if let Some(tf) = &self.warp {
            let mesh = |tex, extent| {
                crate::warp::paint_warped(painter, tex, extent, tf, plan, rect, w, h, tint, 24);
            };
            mesh(self.preview.id(), self.pyr.extent());
            if let Some(v) = self.view.as_ref().filter(|v| v.rev == self.rev) {
                mesh(v.tex.id(), v.extent);
            }
            return;
        }
        clip.image(self.preview.id(), at(&self.pyr.extent()), uv, tint);
        if let Some(v) = self.view.as_ref().filter(|v| v.rev == self.rev) {
            clip.image(v.tex.id(), at(&v.extent), uv, tint);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GridMode {
    Stretch,
    Classified,
    /// Un color por cada valor distinto: para clases, grupos e identificadores.
    Unique,
    Hillshade,
}

impl GridMode {
    pub const ALL: [GridMode; 4] = [GridMode::Stretch, GridMode::Classified, GridMode::Unique, GridMode::Hillshade];

    pub fn name(self) -> &'static str {
        match self {
            GridMode::Stretch => "Estirar",
            GridMode::Classified => "Clasificar",
            GridMode::Unique => "Valores únicos",
            GridMode::Hillshade => "Relieve sombreado",
        }
    }
}

/// Cómo se colorea un ráster de una banda.
#[derive(Clone, Debug)]
pub struct GridStyle {
    pub mode: GridMode,
    pub ramp: usize,
    pub invert: bool,
    pub lo: f32,
    pub hi: f32,
    pub classes: usize,
    /// Clasificar: cómo se reparten los valores. Con intervalos iguales los límites salen de
    /// `lo`..`hi` y no se guardan; con los demás, de los datos o de la persona.
    pub method: hipso_core::classify::Method,
    pub sd_step: f64,
    pub breaks: Vec<f64>,
    /// Acimut y altitud del sol en grados, exageración vertical y cuánto del color de la rampa se
    /// ve a través del relieve (0 = relieve gris).
    pub azimuth: f32,
    pub altitude: f32,
    pub zfactor: f32,
    pub blend: f32,
    /// Ecualización del histograma: los cuantiles del ráster cuando está puesta.
    pub equalize: Option<std::sync::Arc<Vec<f32>>>,
    /// Los valores distintos del ráster con su color y nombre, en el modo de valores únicos.
    pub uniques: Vec<UniqueClass>,
    /// Cuántos valores distintos hay, aunque pasen del límite de `uniques`.
    pub unique_total: usize,
}

/// Un valor del ráster en el modo de valores únicos.
#[derive(Clone, Debug, PartialEq)]
pub struct UniqueClass {
    pub value: f32,
    pub color: [u8; 3],
    pub label: String,
    pub visible: bool,
}

/// Los valores distintos que se listan como mucho: pasados estos, el ráster es continuo y los
/// valores únicos no sirven.
pub const MAX_UNIQUES: usize = 500;

impl GridStyle {
    pub fn new(g: &Grid) -> Self {
        let (lo, hi) = raster::stretch(&g.data);
        Self {
            mode: GridMode::Stretch,
            ramp: 5,
            invert: false,
            lo,
            hi,
            classes: 6,
            method: hipso_core::classify::Method::Equal,
            sd_step: 1.0,
            breaks: Vec::new(),
            azimuth: 315.0,
            altitude: 45.0,
            zfactor: 1.0,
            blend: 0.6,
            equalize: None,
            uniques: Vec::new(),
            unique_total: 0,
        }
    }

    /// Pone o quita la ecualización, con los cuantiles de `g`.
    pub fn set_equalize(&mut self, on: bool, g: &Grid) {
        self.equalize = on.then(|| std::sync::Arc::new(raster::quantiles(&g.data)));
    }

    /// Reúne los valores distintos de `g` para el modo de valores únicos. Los que ya estaban
    /// conservan su color, nombre y visibilidad; los nuevos toman el siguiente color de la paleta.
    /// `names` da el nombre de cada valor entero (la tabla `valor,clase` que escriben las
    /// herramientas de aprendizaje automático junto al ráster).
    pub fn collect_uniques(&mut self, g: &Grid, names: &std::collections::BTreeMap<i64, String>) {
        let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        let mut total = 0usize;
        // el orden de los bits de un f32 no es el numérico con negativos: se ordena después
        let mut found: Vec<f32> = Vec::new();
        for &v in &g.data {
            if v.is_finite() && seen.insert(v.to_bits()) {
                total += 1;
                if found.len() < MAX_UNIQUES {
                    found.push(v);
                } else if total > MAX_UNIQUES * 4 {
                    break;
                }
            }
        }
        found.sort_by(f32::total_cmp);
        let old: std::collections::HashMap<u32, UniqueClass> = self
            .uniques
            .drain(..)
            .map(|u| (u.value.to_bits(), u))
            .collect();
        let n = found.len();
        self.unique_total = total;
        self.uniques = found
            .into_iter()
            .enumerate()
            .map(|(i, value)| match old.get(&value.to_bits()) {
                Some(u) => u.clone(),
                None => UniqueClass {
                    value,
                    color: self.unique_colour(i, n),
                    label: if value == value.trunc() {
                        names.get(&(value as i64)).cloned().unwrap_or_default()
                    } else {
                        String::new()
                    },
                    visible: true,
                },
            })
            .collect();
    }

    /// El color del valor número `i` de `n`: los de la paleta de categorías, o repartidos por la
    /// rampa elegida.
    pub fn unique_colour(&self, i: usize, n: usize) -> [u8; 3] {
        if self.ramp == crate::symbology::CATEGORICAL {
            crate::symbology::PALETTE[i % crate::symbology::PALETTE.len()]
        } else {
            crate::symbology::ramp_rgb(self.ramp, (i as f64 + 0.5) / n.max(1) as f64, self.invert)
        }
    }

    /// Vuelve a repartir los colores por la paleta actual, en el orden de los valores.
    pub fn recolour_uniques(&mut self) {
        let n = self.uniques.len();
        let colours: Vec<[u8; 3]> = (0..n).map(|i| self.unique_colour(i, n)).collect();
        for (u, c) in self.uniques.iter_mut().zip(colours) {
            u.color = c;
        }
    }
}

/// Los nombres de los valores de un ráster de clases: la tabla `valor,clase` que las herramientas
/// de aprendizaje automático escriben junto a él con su mismo nombre y extensión `.csv`.
pub fn value_names(raster: &std::path::Path) -> std::collections::BTreeMap<i64, String> {
    let mut names = std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(raster.with_extension("csv")) else {
        return names;
    };
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("valor,clase") {
        return names;
    }
    for l in lines {
        if let Some((v, name)) = l.split_once(',')
            && let Ok(v) = v.trim().parse::<i64>()
        {
            names.insert(v, name.trim().to_string());
        }
    }
    names
}

/// Los valores de una muestra del ráster, ordenados: para sacar los límites no hace falta mirar
/// cada celda y con unas 400 000 los límites no se mueven.
fn sample_sorted(g: &Grid) -> Vec<f64> {
    const MAX: usize = 400_000;
    let step = (g.data.len() / MAX).max(1);
    let mut v: Vec<f64> = g
        .data
        .iter()
        .step_by(step)
        .filter(|x| x.is_finite())
        .map(|x| f64::from(*x))
        .collect();
    v.sort_by(f64::total_cmp);
    v
}

impl GridStyle {
    /// Los `clases + 1` límites con los que se clasifica.
    pub fn class_breaks(&self) -> Vec<f64> {
        if self.breaks.len() >= 3 && self.method != hipso_core::classify::Method::Equal {
            return self.breaks.clone();
        }
        let n = self.classes.clamp(2, 20);
        hipso_core::classify::equal(f64::from(self.lo), f64::from(self.hi), n)
    }

    /// Recalcula los límites con el método elegido. El manual los conserva, y si no tiene ninguno
    /// parte de los de intervalos iguales.
    pub fn reclassify(&mut self, g: &Grid) {
        use hipso_core::classify::{self, Method};
        match self.method {
            Method::Equal => self.breaks.clear(),
            Method::Manual => {
                if self.breaks.len() < 3 {
                    self.breaks = self.class_breaks();
                }
            }
            m => {
                let v = sample_sorted(g);
                self.breaks = if v.is_empty() { Vec::new() } else { classify::breaks(m, &v, self.classes, self.sd_step) };
                if !m.sets_own_count() && self.breaks.len() >= 3 {
                    self.classes = (self.breaks.len() - 1).clamp(2, 20);
                }
            }
        }
    }

    /// La leyenda, de arriba (valores altos) abajo: una muestra por clase al clasificar y cinco
    /// puntos de la rampa en los demás modos. El relieve sin color no tiene leyenda.
    pub fn legend(&self) -> Vec<(String, [u8; 3])> {
        match self.mode {
            GridMode::Classified => {
                let br = self.class_breaks();
                let n = br.len() - 1;
                (0..n)
                    .rev()
                    .map(|k| {
                        let (a, b) = (br[k], br[k + 1]);
                        (
                            format!("{} – {}", legend_value(a), legend_value(b)),
                            ramp_rgb(self.ramp, (k as f64 + 0.5) / n as f64, self.invert),
                        )
                    })
                    .collect()
            }
            GridMode::Unique => self
                .uniques
                .iter()
                .filter(|u| u.visible)
                .take(40)
                .map(|u| {
                    let v = legend_value(f64::from(u.value));
                    (if u.label.is_empty() { v } else { format!("{v} · {}", u.label) }, u.color)
                })
                .collect(),
            GridMode::Hillshade if self.blend <= 0.0 => Vec::new(),
            _ => ramp_legend(tone_value(self.lo, self.hi, self.equalize.as_ref().map(|q| q.as_slice())), |t| ramp_rgb(self.ramp, t, self.invert)),
        }
    }
}

fn legend_value(v: f64) -> String {
    if v.abs() >= 1000.0 || v == v.trunc() {
        format!("{v:.0}")
    } else if v.abs() < 1.0 {
        format!("{v:.3}")
    } else {
        format!("{v:.2}")
    }
}

/// Cinco muestras de una rampa continua entre `lo` y `hi`.
/// El valor que se pinta con el tono `t` (de 0 a 1).
fn tone_value(lo: f32, hi: f32, quantiles: Option<&[f32]>) -> impl Fn(f64) -> f64 {
    move |t| match quantiles {
        Some(q) if !q.is_empty() => f64::from(q[(t * (q.len() - 1) as f64).round() as usize]),
        _ => f64::from(lo) + f64::from(hi - lo) * t,
    }
}

fn ramp_legend(value: impl Fn(f64) -> f64, colour: impl Fn(f64) -> [u8; 3]) -> Vec<(String, [u8; 3])> {
    [1.0, 0.75, 0.5, 0.25, 0.0]
        .into_iter()
        .map(|t| (legend_value(value(t)), colour(t)))
        .collect()
}

pub fn render_grid(g: &Grid, st: &GridStyle) -> Image {
    use rayon::prelude::{IndexedParallelIterator, ParallelIterator, ParallelSliceMut};
    let mut img = Image {
        w: g.cols,
        h: g.rows,
        rgba: vec![0; g.cols * g.rows * 4],
    };
    // fuera del bucle: consultar la biblioteca de paletas en cada celda frenaría a los hilos
    let palette = crate::palettes::get(st.ramp).colors;
    let colour = |t: f64| crate::palettes::interpolate(&palette, t, st.invert);
    let span = f64::from(st.hi - st.lo).max(1e-9);
    let t_of = |v: f32| match &st.equalize {
        Some(q) => f64::from(raster::rank(q, v)),
        None => (f64::from(v - st.lo) / span).clamp(0.0, 1.0),
    };
    let (zen, az) = (
        (90.0 - f64::from(st.altitude)).to_radians(),
        (360.0 - f64::from(st.azimuth) + 90.0)
            .rem_euclid(360.0)
            .to_radians(),
    );
    let (cols, rows) = (g.cols, g.rows);
    let class_limits = st.class_breaks();
    let n_classes = class_limits.len() - 1;
    let inner = &class_limits[1..n_classes];
    // los valores únicos ordenados por sus bits para buscar cada celda sin hacer un mapa por hilo
    let mut by_bits: Vec<(u32, Option<[u8; 3]>)> = st
        .uniques
        .iter()
        .map(|u| (u.value.to_bits(), u.visible.then_some(u.color)))
        .collect();
    by_bits.sort_unstable_by_key(|e| e.0);
    let at = |x: usize, y: usize, fallback: f32| {
        let v = g.data[y * cols + x];
        if v.is_nan() { fallback } else { v }
    };
    img.rgba
        .par_chunks_mut(4 * cols.max(1))
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let v = g.data[y * cols + x];
                if v.is_nan() {
                    continue;
                }
                let c = match st.mode {
                    GridMode::Stretch => colour(t_of(v)),
                    GridMode::Unique => match by_bits.binary_search_by_key(&v.to_bits(), |e| e.0) {
                        Ok(at) => match by_bits[at].1 {
                            Some(c) => c,
                            None => continue,
                        },
                        Err(_) => continue,
                    },
                    GridMode::Classified => {
                        let k = inner.partition_point(|b| *b <= f64::from(v));
                        colour((k as f64 + 0.5) / n_classes as f64)
                    }
                    GridMode::Hillshade => {
                        let (x0, x1) = (x.saturating_sub(1), (x + 1).min(cols - 1));
                        let (y0, y1) = (y.saturating_sub(1), (y + 1).min(rows - 1));
                        let z = |xx, yy| f64::from(at(xx, yy, v));
                        let dzdx = ((z(x1, y0) + 2.0 * z(x1, y) + z(x1, y1))
                            - (z(x0, y0) + 2.0 * z(x0, y) + z(x0, y1)))
                            / (8.0 * g.cell)
                            * f64::from(st.zfactor);
                        let dzdy = ((z(x0, y1) + 2.0 * z(x, y1) + z(x1, y1))
                            - (z(x0, y0) + 2.0 * z(x, y0) + z(x1, y0)))
                            / (8.0 * g.cell)
                            * f64::from(st.zfactor);
                        let slope = (dzdx.hypot(dzdy)).atan();
                        let aspect = dzdy.atan2(-dzdx);
                        let shade = (zen.cos() * slope.cos()
                            + zen.sin() * slope.sin() * (az - aspect).cos())
                        .clamp(0.0, 1.0);
                        let base = colour(t_of(v));
                        let k = 0.25 + 0.75 * shade;
                        let b = f64::from(st.blend);
                        let mix = |c: u8| ((f64::from(c) * b + 255.0 * (1.0 - b)) * k) as u8;
                        [mix(base[0]), mix(base[1]), mix(base[2])]
                    }
                };
                px[..3].copy_from_slice(&c);
                px[3] = 255;
            }
        });
    img
}

/// Si un archivo tiene más de una banda (o es demasiado grande para leerlo entero), de modo que es
/// una imagen.
fn is_image(p: &Path) -> bool {
    Pyramid::open(p).is_ok_and(|py| {
        py.bands >= 2 || u64::from(py.levels[0].cols) * u64::from(py.levels[0].rows) > 60_000_000
    })
}

impl App {
    /// Un ráster como capa: una rejilla de una banda o, si no, una imagen abierta en segundo plano.
    pub fn add_raster(&mut self, ctx: &egui::Context, p: &Path) -> bool {
        let ascii = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("asc"));
        if ascii || !is_image(p) {
            return match Grid::read(p) {
                Ok(mut g) => {
                    if let Some((from, to)) = self.crs_move(p) {
                        let started = Instant::now();
                        self.log(format!(
                            "«{}» está en {}, distinto del de la nube ({}): se pasa a él al cargar, y eso tarda más.",
                            p.display(),
                            hipso_core::crs::name(from),
                            hipso_core::crs::name(to)
                        ));
                        match hipso_core::reproject::grid(&g, from, to) {
                            Ok(m) => {
                                g = m;
                                self.log(format!(
                                    "  convertido en {:.1} s",
                                    started.elapsed().as_secs_f64()
                                ));
                            }
                            Err(e) => {
                                self.fail(format!(
                                    "No se pudo pasar {} al sistema de la nube: {e}",
                                    p.display()
                                ));
                                return false;
                            }
                        }
                    }
                    let name = p
                        .file_name()
                        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    self.add_grid(ctx, name, p.to_path_buf(), g);
                    true
                }
                Err(e) => {
                    self.fail(format!("No se pudo leer {}: {e}", p.display()));
                    false
                }
            };
        }
        self.add_image(ctx, p)
    }

    /// Añade una imagen como capa: abierta y reducida en segundo plano.
    pub fn add_image(&mut self, ctx: &egui::Context, p: &Path) -> bool {
        // una imagen cargada la primera fija el sistema del trabajo, como cualquier otra capa
        self.crs_move(p);
        let (tx, rx) = channel();
        let (path, c) = (p.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let r = (|| {
                let pyr = Arc::new(Pyramid::open(&path).map_err(|e| e.to_string())?);
                let (work, reduction) = pyr.overview(12_000_000).map_err(|e| e.to_string())?;
                Ok((pyr, work, reduction))
            })();
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.img_jobs.push(ImageJob {
            path: p.to_path_buf(),
            rx,
            started: Instant::now(),
        });
        self.log(format!("Abriendo la imagen {}…", p.display()));
        true
    }

    /// Recoge las imágenes que han terminado los hilos de segundo plano.
    pub fn poll_images(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        for (k, j) in self.img_jobs.iter().enumerate() {
            if let Ok(r) = j.rx.try_recv() {
                done.push((k, r));
            }
        }
        for (k, r) in done.into_iter().rev() {
            let job = self.img_jobs.remove(k);
            match r {
                Ok((pyr, work, reduction)) => {
                    let (nb, levels) = (pyr.bands, pyr.levels.len());
                    let name = job
                        .path
                        .file_name()
                        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    let from = pyr.epsg.or_else(|| self.crs_of(&job.path));
                    if from.is_some() && self.project_crs().is_none() {
                        self.pending_conform.push(job.path.clone());
                    }
                    let mut layer = ImageLayer::new(ctx, &name, pyr, work, reduction);
                    if let (Some(from), Some(to)) = (from, self.project_crs())
                        && hipso_core::crs::relation(to, from)
                            == hipso_core::crs::Relation::Different
                    {
                        match warp_pair(from, to) {
                            Ok(pair) => {
                                layer.set_warp(Some(pair));
                                self.log(format!(
                                    "«{}» está en {}, distinto del de la nube ({}): se coloca en el mapa convertida.",
                                    job.path.display(),
                                    hipso_core::crs::name(from),
                                    hipso_core::crs::name(to)
                                ));
                            }
                            Err(e) => self.log(format!(
                                "No se pudo pasar la imagen al sistema de la nube: {e}"
                            )),
                        }
                    }
                    self.remove_paths(&job.path);
                    let added = name.clone();
                    let k = self.add_ref(
                        RefLayer {
                            name,
                            path: job.path.clone(),
                            kind: RefKind::Image(Box::new(layer)),
                            visible: true,
                            opacity: 1.0,
                        },
                        true,
                    );
                    self.sel_layer = Some(k);
                    self.announce(added, format!("Imagen de {nb} bandas"), crate::raster_actions(), false);
                    if let Some(saved) = self.layer_restore.remove(&job.path) {
                        self.restore_layer(ctx, k, &saved);
                    }
                    self.log(format!(
                        "Imagen abierta en {:.1} s: {} ({nb} bandas, {levels} niveles de pirámide)",
                        job.started.elapsed().as_secs_f64(),
                        job.path.display()
                    ));
                    if self.store.is_none()
                        && !self.hold_view
                        && self.refs.iter().filter(|r| r.visible).count() == 1
                    {
                        self.plan_fit = true;
                    }
                }
                Err(e) => {
                    self.layer_restore.remove(&job.path);
                    self.fail(format!(
                        "No se pudo leer la imagen {}: {e}",
                        job.path.display()
                    ));
                }
            }
        }
    }

    /// Lee las ventanas que necesitan las capas de imagen para la vista actual.
    pub fn update_images(&mut self, ctx: &egui::Context, w: usize, h: usize) {
        let plan = self.plan;
        let mut busy = false;
        for r in self.refs.iter_mut().filter(|r| r.visible) {
            if let RefKind::Image(il) = &mut r.kind {
                busy |= il.update(ctx, &plan, w, h);
            }
        }
        if busy {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    /// Dibuja las imágenes y las rejillas (los vectores van sobre los puntos, estas bajo ellos).
    /// Dibuja las capas cuyo índice está en `range`, de abajo arriba: imágenes y rásteres, y las
    /// capas vectoriales, cada una en su lugar del orden de dibujo.
    pub fn paint_layers(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        w: usize,
        h: usize,
        range: std::ops::Range<usize>,
    ) {
        for k in range.clone() {
            let part;
            // la cortinilla recorta las capas marcadas al lado que deja abierto
            let painter = match self.refs.get(k) {
                Some(r) if self.swipe.holds(&r.path) => {
                    part = painter.with_clip_rect(self.swipe.open_side(rect));
                    &part
                }
                _ => painter,
            };
            self.paint_refs(painter, rect, w, h, k..k + 1);
            self.paint_vectors(painter, rect, w, h, k..k + 1);
        }
    }

    /// Dibuja las imágenes y los rásteres entre las capas de `range`.
    pub fn paint_refs(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        w: usize,
        h: usize,
        range: std::ops::Range<usize>,
    ) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (_, r) in self
            .refs
            .iter()
            .enumerate()
            .filter(|(k, r)| r.visible && range.contains(k))
        {
            match &r.kind {
                RefKind::Image(il) => il.paint(painter, &self.plan, rect, w, h, r.opacity),
                RefKind::Raster { grid, tex, .. } => {
                    let (a, b) = (
                        self.plan
                            .to_screen(grid.x0, grid.y0 + grid.rows as f64 * grid.cell, w, h),
                        self.plan
                            .to_screen(grid.x0 + grid.cols as f64 * grid.cell, grid.y0, w, h),
                    );
                    let rr = Rect::from_min_max(
                        Pos2::new(a.0 as f32, a.1 as f32) + rect.min.to_vec2(),
                        Pos2::new(b.0 as f32, b.1 as f32) + rect.min.to_vec2(),
                    );
                    painter.with_clip_rect(rect).image(
                        tex.id(),
                        rr,
                        uv,
                        Color32::from_white_alpha((r.opacity.clamp(0.0, 1.0) * 255.0) as u8),
                    );
                }
                RefKind::Vector(_) | RefKind::Splat(_) => {}
            }
        }
    }

    fn image_layers(&self) -> Vec<usize> {
        self.refs
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r.kind, RefKind::Image(_)))
            .map(|(k, _)| k)
            .collect()
    }

    pub fn rs_window(&mut self, ctx: &egui::Context) {
        if !self.rs.open {
            return;
        }
        let mut open = true;
        let accent = self.tokens().accent;
        let images = self.image_layers();
        crate::procwin::window(ctx, "Índices espectrales")
            .open(&mut open)
            .show(ctx, |ui| {
                let weak = self.tokens().weak;
                crate::procwin::begin(ui, weak, "Calcula un índice espectral (NDVI, NDWI y otros) con las bandas de una imagen multibanda: se elige qué banda es cada una (rojo, verde, azul, infrarrojo cercano, infrarrojo de onda corta) y una expresión sobre ellas. El resultado se añade al mapa como una capa nueva de índice y, si se quiere, se guarda después como GeoTIFF.");
                if images.is_empty() {
                    crate::procwin::note("Carga una imagen multibanda (GeoTIFF) con «Abrir».");
                    return;
                }
                if !images.contains(&self.rs.layer) {
                    self.rs.layer = images[0];
                }
                let (nb, reduction, pyr) = match &self.refs[self.rs.layer].kind {
                    RefKind::Image(i) => (i.work.bands.len(), i.reduction, Some(i.pyr.clone())),
                    _ => (0, 1, None),
                };
                let label_of = |b: usize| {
                    pyr.as_ref()
                        .map_or_else(|| format!("Banda {}", b + 1), |p| p.band_label(b))
                };
                let mut groups: Vec<(u32, String, Vec<usize>)> = self
                    .groups
                    .iter()
                    .filter(|g| !g.cloud)
                    .map(|g| (g.id, g.name.clone(), self.group_layers(g.id).into_iter().filter(|k| images.contains(k)).collect::<Vec<_>>()))
                    .filter(|g| !g.2.is_empty())
                    .collect();
                let mut selected: Vec<usize> = if self.sel_layers.len() > 1 {
                    images.iter().copied().filter(|k| self.sel_layers.contains(k)).collect()
                } else {
                    images.iter().copied().filter(|k| self.sel_layer == Some(*k)).collect()
                };
                selected.sort_unstable();
                if !selected.is_empty() {
                    groups.push((crate::procwin::SELECTED_LAYERS, "selección".into(), selected));
                }
                if self.rs.group.is_some_and(|id| !groups.iter().any(|g| g.0 == id)) {
                    self.rs.group = None;
                }
                let mut items = vec![(None, "Un elemento".to_string())];
                items.extend(groups.iter().map(|g| {
                    (Some(g.0), crate::procwin::scope_label(&g.1, g.2.len(), g.0 == crate::procwin::SELECTED_LAYERS))
                }));
                crate::procwin::scope_combo(ui, "rs_group", &items, &mut self.rs.group);
                // una sola imagen seleccionada se pone de entrada y la fila vuelve a «Un elemento»
                if self.rs.group == Some(crate::procwin::SELECTED_LAYERS)
                    && let Some(g) = groups.iter().find(|g| g.0 == crate::procwin::SELECTED_LAYERS && g.2.len() == 1)
                {
                    self.rs.layer = g.2[0];
                    self.rs.group = None;
                }
                if groups.is_empty() {
                    crate::procwin::scope_hint(ui);
                }
                if let Some(g) = self.rs.group.and_then(|id| groups.iter().find(|g| g.0 == id)) {
                    let names: Vec<String> = g.2.iter().map(|k| self.refs[*k].name.clone()).collect();
                    crate::procwin::scope_names(ui, &names);
                }
                // con un grupo, las bandas se eligen mirando la primera imagen del grupo
                if let Some(first) = self.rs.group.and_then(|id| groups.iter().find(|g| g.0 == id)).map(|g| g.2[0]) {
                    self.rs.layer = first;
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Imagen");
                        egui::ComboBox::from_id_salt("Imagen")
                            .selected_text(self.refs[self.rs.layer].name.clone())
                            .show_ui(ui, |ui| {
                                for &k in &images {
                                    let name = self.refs[k].name.clone();
                                    ui.selectable_value(&mut self.rs.layer, k, name);
                                }
                            });
                    });
                }
                ui.label(format!(
                    "{nb} banda(s){}",
                    if reduction > 1 {
                        format!(" · el índice se calcula con 1 de cada {reduction} píxeles")
                    } else {
                        String::new()
                    }
                ));
                let band = |ui: &mut egui::Ui, label: &str, v: &mut usize| {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        egui::ComboBox::from_id_salt(label)
                            .selected_text(label_of(*v))
                            .show_ui(ui, |ui| {
                                for b in 0..nb {
                                    ui.selectable_value(v, b, label_of(b));
                                }
                            });
                    });
                };
                ui.horizontal(|ui| {
                    ui.label("Índice");
                    egui::ComboBox::from_id_salt("Índice")
                        .selected_text(INDICES[self.rs.preset].0)
                        .show_ui(ui, |ui| {
                            for (k, (name, expr)) in INDICES.iter().enumerate() {
                                if ui.selectable_value(&mut self.rs.preset, k, *name).clicked() {
                                    self.rs.expr = (*expr).to_string();
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Expresión");
                    ui.add(egui::TextEdit::singleline(&mut self.rs.expr).desired_width(300.0));
                });
                ui.label(
                    egui::RichText::new(
                        "Usa RED, GREEN, BLUE, NIR, SWIR1, SWIR2 o B1…Bn con + − × ÷ y paréntesis.",
                    )
                    .size(11.0),
                );
                ui.label("¿Qué banda es cada una?");
                egui::Grid::new("roles").show(ui, |ui| {
                    for (k, name) in ROLES.iter().enumerate() {
                        let mut v = self.rs.roles[k].min(nb.saturating_sub(1));
                        band(ui, name, &mut v);
                        self.rs.roles[k] = v;
                        if k % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
                if let Some((name, _)) = &self.rs.last {
                    ui.label(format!("Último: {name}"));
                    if ui.button("Guardar como GeoTIFF…").clicked() {
                        self.save_index();
                    }
                }
                ui.separator();
                crate::procwin::end(ctx);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let grouped = self.rs.group.and_then(|id| groups.iter().find(|g| g.0 == id));
                    let label = if grouped.is_some() { "Calcular índice en el lote…" } else { "Calcular índice" };
                    let mut go = ui.add(crate::procwin::primary(label, accent));
                    if grouped.is_some() {
                        go = go.on_hover_text("Abre el proceso por lotes con la calculadora ráster y esta expresión: cada imagen se calcula entera, a su resolución, y se guarda como GeoTIFF.");
                    }
                    if go.clicked() {
                        match grouped {
                            Some(g) => {
                                let files: Vec<PathBuf> = g.2.iter().map(|k| self.refs[*k].source()).collect();
                                let expr = calc_expression(&self.rs.expr, &self.rs.roles);
                                let label = INDICES.get(self.rs.preset).map_or("índice", |i| i.0.split(' ').next().unwrap_or("índice"));
                                let mut args = std::collections::BTreeMap::new();
                                args.insert("expr".to_string(), vec![expr]);
                                self.open_batch_with(format!("{} · {label}", g.1), files, Some("calc"), args);
                            }
                            None => self.compute_index(ctx),
                        }
                    }
                });
            });
        self.rs.open = open;
    }

    pub fn compute_index(&mut self, ctx: &egui::Context) {
        let Some(RefKind::Image(il)) = self.refs.get(self.rs.layer).map(|r| &r.kind) else {
            return;
        };
        let roles: Vec<(&str, usize)> = ROLES
            .iter()
            .copied()
            .zip(self.rs.roles.iter().copied())
            .collect();
        let result = Expr::parse(&self.rs.expr, &roles, il.work.bands.len())
            .and_then(|e| raster::index(&il.work, &e));
        let label = INDICES
            .get(self.rs.preset)
            .map_or("indice", |i| i.0.split(' ').next().unwrap_or("indice"))
            .to_string();
        let base = self.refs[self.rs.layer].path.clone();
        match result {
            Ok(g) => {
                let name = format!("{}_{label}", hipso_core::paths::stem(&base));
                let path = base.with_file_name(format!("{name}.tif"));
                self.add_grid(ctx, name.clone(), path, g.clone());
                self.rs.last = Some((name, g));
            }
            Err(e) => self.log(format!("Índice: {e}")),
        }
    }

    fn save_index(&mut self) {
        let Some((name, g)) = &self.rs.last else {
            return;
        };
        if let Some(p) = crate::prefs::dialog()
            .add_filter("GeoTIFF", &["tif"])
            .set_file_name(format!("{name}.tif"))
            .save_file()
        {
            // nunca sobre una capa o una nube abierta: el índice sale de ellas
            let open: Vec<&PathBuf> = self.clouds.iter().chain(self.refs.iter().map(|r| &r.path)).collect();
            let r = hipso_core::paths::guard_output(&open, &p).and_then(|()| g.write_tiff(&p, None));
            let msg = r.map_or_else(
                |e| format!("No se pudo guardar: {e}"),
                |()| format!("Índice guardado: {}", p.display()),
            );
            self.log(msg);
        }
    }
}

/// La expresión del índice como la entiende la calculadora ráster: cada nombre de banda (RED, NIR…)
/// pasa a ser la banda que se le ha asignado (B4…).
fn calc_expression(expr: &str, roles: &[usize; 6]) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match ROLES.iter().position(|r| r == word) {
            Some(k) => out.push_str(&format!("B{}", roles[k] + 1)),
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in expr.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(match c {
                '×' => '*',
                '÷' => '/',
                '−' => '-',
                c => c,
            });
        }
    }
    flush(&mut word, &mut out);
    out
}

const ROLES: [&str; 6] = ["RED", "GREEN", "BLUE", "NIR", "SWIR1", "SWIR2"];

pub struct RsState {
    pub open: bool,
    pub layer: usize,
    pub preset: usize,
    pub expr: String,
    /// Banda (desde 0) de ROJO, VERDE, AZUL, NIR, SWIR1, SWIR2.
    pub roles: [usize; 6],
    pub last: Option<(String, Grid)>,
    /// El grupo de imágenes al que se aplica el índice, en lugar de a una sola imagen.
    pub group: Option<u32>,
    /// Línea de comandos `--ndvi`: calcula el primer índice al arrancar.
    pub compute_at_start: bool,
}

impl Default for RsState {
    fn default() -> Self {
        Self {
            open: false,
            layer: 0,
            preset: 0,
            expr: INDICES[0].1.to_string(),
            roles: [0, 1, 2, 3, 4, 5],
            last: None,
            group: None,
            compute_at_start: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mosaico de 9000 × 9000 sin niveles reducidos, como los `.vrt`, sobre un archivo de 8 × 8.
    fn single_level_layer(ctx: &egui::Context, dir: &std::path::Path) -> hipso_core::Result<ImageLayer> {
        use hipso_core::rastertools::Dtype;
        use hipso_core::tiled::{Compression, Spec};
        std::fs::create_dir_all(dir)?;
        let spec = Spec {
            cols: 8,
            rows: 8,
            bands: 3,
            dtype: Dtype::F32,
            cell: 1.0,
            x0: 0.0,
            top: 8.0,
            epsg: Some(25830),
            nodata: -9999.0,
            compression: Compression::Deflate,
            nearest: false,
            bigtiff: false,
            band_names: Vec::new(),
            dataset_xml: String::new(),
        };
        hipso_core::tiled::write(&dir.join("a.tif"), spec, 8, |r0, r1| Ok(vec![1.0; (r1 - r0) * 8 * 3]))?;
        let bands: String = (1..=3)
            .map(|b| {
                format!(
                    "<VRTRasterBand dataType=\"Float32\" band=\"{b}\"><SimpleSource>\
                     <SourceFilename relativeToVRT=\"1\">a.tif</SourceFilename><SourceBand>{b}</SourceBand>\
                     <SrcRect xOff=\"0\" yOff=\"0\" xSize=\"8\" ySize=\"8\"/>\
                     <DstRect xOff=\"0\" yOff=\"0\" xSize=\"9000\" ySize=\"9000\"/></SimpleSource></VRTRasterBand>"
                )
            })
            .collect();
        let vrt = dir.join("m.vrt");
        std::fs::write(
            &vrt,
            format!("<VRTDataset rasterXSize=\"9000\" rasterYSize=\"9000\"><GeoTransform>0,1,0,9000,0,-1</GeoTransform>{bands}</VRTDataset>"),
        )?;
        let pyr = Arc::new(Pyramid::open(&vrt)?);
        let (work, reduction) = pyr.overview(12_000_000)?;
        Ok(ImageLayer::new(ctx, "m", pyr, work, reduction))
    }

    fn settle(il: &mut ImageLayer, ctx: &egui::Context, plan: &Plan) {
        for _ in 0..500 {
            if !il.update(ctx, plan, 800, 600) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("la ventana no terminó de leerse");
    }

    #[test]
    fn a_single_level_image_reads_no_more_cells_than_the_screen_can_show() -> hipso_core::Result<()> {
        let ctx = egui::Context::default();
        let input = egui::RawInput { max_texture_side: Some(8192), ..egui::RawInput::default() };
        ctx.run_ui(input, |_| {}).drop_without_applying_deltas();
        let dir = std::env::temp_dir().join(format!("hipso_vrt_view_{}", std::process::id()));
        let mut il = single_level_layer(&ctx, &dir)?;
        // la imagen entera: la vista previa basta y no hay nada que leer
        settle(&mut il, &ctx, &Plan { cx: 4500.0, cy: 4500.0, scale: 600.0 / 9000.0 });
        assert!(il.view.is_none(), "se leyó una ventana que la vista previa ya cubría");
        // 2000 × 1500 celdas en 800 × 600 puntos: se lee una de cada dos
        settle(&mut il, &ctx, &Plan { cx: 4500.0, cy: 4500.0, scale: 0.4 });
        let size = il.view.as_ref().map(|v| v.tex.size());
        assert!(size.is_some_and(|s| s[0] <= 1700 && s[1] <= 1300), "{size:?}");
        // al acercar, la ventana se vuelve a leer más fina
        settle(&mut il, &ctx, &Plan { cx: 4500.0, cy: 4500.0, scale: 8.0 });
        let v = il.view.as_ref().map(|v| (v.tex.size()[0] as f64, v.extent[2] - v.extent[0]));
        assert!(v.is_some_and(|(px, wide)| (wide / px - 1.0).abs() < 1e-6 && wide < 200.0), "{v:?}");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// Un lado de 10980 píxeles (una tesela de Sentinel-2) es más de lo que muchas tarjetas
    /// gráficas admiten como textura.
    #[test]
    fn a_picture_too_big_for_a_texture_is_thinned_and_keeps_its_extent() {
        let (cols, rows) = (10980usize, 40usize);
        let img = BandImage {
            x0: 500_000.0,
            y0: 4_600_000.0,
            cell: 10.0,
            cols,
            rows,
            bands: vec![vec![1.0; cols * rows]; 2],
        };
        let r = reduced(&img, 4096);
        assert!(r.cols <= 4096 && r.rows >= 1);
        let wide = |i: &BandImage| i.cols as f64 * i.cell;
        assert!((wide(&r) - wide(&img)).abs() < 3.0 * r.cell, "{}", wide(&r));
        assert_eq!(r.bands.len(), 2);
        assert_eq!(r.bands[0].len(), r.cols * r.rows);
        // una pequeña no se copia
        let small = BandImage {
            cols: 10,
            rows: 10,
            bands: vec![vec![0.0; 100]],
            ..img
        };
        assert!(matches!(
            reduced(&small, 4096),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn the_index_becomes_a_calculator_expression_over_numbered_bands() {
        assert_eq!(calc_expression("(NIR-RED)/(NIR+RED)", &[2, 1, 0, 6, 8, 9]), "(B7-B3)/(B7+B3)");
        assert_eq!(calc_expression("2.5*(NIR-RED)/(NIR+6*RED-7.5*BLUE+1)", &[2, 1, 0, 6, 8, 9]), "2.5*(B7-B3)/(B7+6*B3-7.5*B1+1)");
        assert_eq!(calc_expression("SWIR1×B2", &[0, 1, 2, 3, 4, 5]), "B5*B2");
    }
}

#[cfg(test)]
mod unique_tests {
    use super::*;

    fn classes() -> Grid {
        let mut g = Grid::new(0.0, 0.0, 1.0, 4, 2).unwrap();
        g.data = vec![1.0, 2.0, 2.0, 4.0, 4.0, 4.0, f32::NAN, -1.0];
        g
    }

    #[test]
    fn every_distinct_value_gets_its_own_colour_and_the_rest_stay_clear() {
        let g = classes();
        let mut st = GridStyle::new(&g);
        st.mode = GridMode::Unique;
        st.ramp = crate::symbology::CATEGORICAL;
        let names = std::collections::BTreeMap::from([(2, "bosque".to_string())]);
        st.collect_uniques(&g, &names);
        let values: Vec<f32> = st.uniques.iter().map(|u| u.value).collect();
        assert_eq!(values, [-1.0, 1.0, 2.0, 4.0]);
        assert_eq!(st.uniques[2].label, "bosque");
        let img = render_grid(&g, &st);
        let px = |i: usize| &img.rgba[i * 4..i * 4 + 4];
        let colour = |v: f32| st.uniques.iter().find(|u| u.value == v).unwrap().color;
        assert_eq!(&px(0)[..3], &colour(1.0));
        assert_eq!(&px(1)[..3], &colour(2.0));
        assert_eq!(px(1), px(2));
        assert_ne!(px(0), px(1));
        assert_eq!(px(6)[3], 0, "sin dato queda transparente");
        // lo que se oculta no se pinta
        st.uniques[3].visible = false;
        assert_eq!(render_grid(&g, &st).rgba[3 * 4 + 3], 0);
    }

    #[test]
    fn a_second_collection_keeps_what_the_user_changed() {
        let g = classes();
        let mut st = GridStyle::new(&g);
        st.ramp = crate::symbology::CATEGORICAL;
        st.collect_uniques(&g, &Default::default());
        st.uniques[1].color = [1, 2, 3];
        st.uniques[1].label = "mío".into();
        st.collect_uniques(&g, &Default::default());
        assert_eq!(st.uniques[1].color, [1, 2, 3]);
        assert_eq!(st.uniques[1].label, "mío");
    }

    #[test]
    fn the_names_come_from_the_table_next_to_the_raster() {
        let dir = std::env::temp_dir().join(format!("hipso_unicos_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("clases.csv"), "valor,clase\n1,roble\n2,pino\n").unwrap();
        let names = value_names(&dir.join("clases.tif"));
        assert_eq!(names.get(&2).map(String::as_str), Some("pino"));
        assert!(value_names(&dir.join("otro.tif")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_continuous_raster_lists_only_the_first_values_and_says_how_many_there_are() {
        let mut g = Grid::new(0.0, 0.0, 1.0, 100, 100).unwrap();
        g.data = (0..10_000).map(|i| i as f32 * 0.37).collect();
        let mut st = GridStyle::new(&g);
        st.collect_uniques(&g, &Default::default());
        assert_eq!(st.uniques.len(), MAX_UNIQUES);
        assert!(st.unique_total > MAX_UNIQUES);
    }
}

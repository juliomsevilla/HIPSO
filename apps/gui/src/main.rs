//! La aplicación de escritorio de HIPSO: un visor de nubes de puntos (ventanas de planta, 3D y
//! perfil, TIN sombreado, curvas de nivel, capas de referencia, POI/AOI, consulta, medición,
//! densidad) con las herramientas de proceso de la línea de comandos a un clic, con una interfaz de
//! cinta.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod aba_plots;
mod aba_ui;
mod align_ui;
mod rasterops_ui;
mod reproject_ui;
mod vector_ui;
mod backstage;
mod catalog;
mod compare;
mod charts;
mod cli_tool_ui;
mod coords;
mod crs_ask;
mod view_crs;
mod editmore;
mod heights;
mod fieldpick;
mod flow_ui;
mod geopanel;
mod basemap;
mod webdlg;
mod sqlwin;
mod brand;
mod change_ui;
mod classtable;
mod categories_ui;
mod colour;
mod colormodes;
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod ui_buttons;
mod contents;
mod copcdetail;
mod corridor_ui;
mod editing;
mod histo;
mod icons;
mod layer_tabs;
mod layers;
mod gpkg_ui;
mod layer_filter;
mod identify;
mod region;
mod manual;
mod seltext;
mod numfield;
mod ml_ui;
mod obia_ui;
mod palettes;
mod prefs;
mod profile_data;
mod project;
mod ribbon;
mod rs;
mod rstools;
mod splat_view;
mod symbology;
mod terrain;
mod cutfill_ui;
mod flood_ui;
mod lines_ui;
mod route_ui;
mod pick;
mod procwin;
mod piles_ui;
mod ponds_ui;
mod theme;
mod tips;
mod halo;
mod flyhud;
mod view3d_gpu;
mod viewdetail;
mod points3d;
mod style_copy;
mod prefill;
mod rename;
mod groups;
mod batch_ui;
mod tools;
mod vecedit;
mod vecmore;
mod vecraster;
mod warp;

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use hipso_core::classes::ClassSet;
use hipso_core::grid::Grid;
use hipso_core::jobs;
use hipso_core::markup::Aoi;
use hipso_core::view::{self, ColorBy, FileSet, Image, Orbit, Plan, PointStore, ProfileBox, Style};

use copcdetail::contains;
use theme::Tokens;
use tools::{Launch, ToolId, Tools};

/// Los adaptadores gráficos que ve wgpu. Uno «Cpu» es el adaptador por software (Basic Render
/// Driver de Windows, llvmpipe): dibuja, pero con el procesador y despacio.
fn gpu_adapters() -> Vec<eframe::egui_wgpu::wgpu::AdapterInfo> {
    use eframe::egui_wgpu::wgpu;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
        .iter()
        .map(wgpu::Adapter::get_info)
        .collect()
}

/// Qué renderizador dibuja la interfaz: wgpu (el de por defecto) cuando se puede usar una tarjeta
/// gráfica mediante DirectX 12, Vulkan o Metal; si no, OpenGL (glow). Los controladores antiguos
/// (un Intel HD de
/// 2015) no tienen DirectX 12 ni Vulkan, así que wgpu ofrece allí solo el adaptador por software,
///       que es lento, y su motor OpenGL no arranca en ellos; el OpenGL de glow sí.
///       `HIPSO_RENDERER=glow` o `wgpu` fuerza uno, y un `WGPU_BACKEND` se deja a wgpu.
fn choose_renderer() -> eframe::Renderer {
    match std::env::var("HIPSO_RENDERER").as_deref() {
        Ok("glow") => return eframe::Renderer::Glow,
        Ok("wgpu") => return eframe::Renderer::Wgpu,
        _ => {}
    }
    match prefs::advanced().renderer.as_str() {
        "glow" => return eframe::Renderer::Glow,
        "wgpu" => return eframe::Renderer::Wgpu,
        _ => {}
    }
    if std::env::var_os("WGPU_BACKEND").is_some() {
        return eframe::Renderer::Wgpu;
    }
    use eframe::egui_wgpu::wgpu::{Backend, DeviceType};
    let hardware = gpu_adapters()
        .iter()
        .any(|a| a.device_type != DeviceType::Cpu && a.backend != Backend::Gl);
    if hardware {
        eframe::Renderer::Wgpu
    } else {
        eframe::Renderer::Glow
    }
}

fn renderer_name(r: eframe::Renderer) -> &'static str {
    match r {
        eframe::Renderer::Glow => "OpenGL (glow)",
        eframe::Renderer::Wgpu => "wgpu",
    }
}

/// El renderizador en uso, para los diagnósticos.
static RENDERER: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// La brújula de la vista 3D: su centro en la esquina de la vista y su radio.
const COMPASS_RADIUS: f32 = 20.0;

fn compass_centre(rect: Rect) -> Pos2 {
    rect.right_bottom() + Vec2::new(-34.0, -34.0)
}

/// Con `--expand`, todas las secciones plegables de las ventanas arrancan abiertas (para capturas y
/// para contrastar las ventanas con el manual).
/// Modo y rampa con que se abren los ráster al arrancar (`--raster-style relieve,1`); solo para las capturas.
pub static RASTER_STYLE: std::sync::Mutex<Option<(rs::GridMode, usize)>> = std::sync::Mutex::new(None);

pub static EXPAND_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Una sección plegable, abierta desde el principio si se pidió `--expand`.
pub fn collapsing(title: impl Into<egui::WidgetText>) -> egui::CollapsingHeader {
    egui::CollapsingHeader::new(title).default_open(EXPAND_ALL.load(std::sync::atomic::Ordering::Relaxed))
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--gpu-info") {
        for i in gpu_adapters() {
            eprintln!(
                "{} · {:?} · {:?} · driver {} {}",
                i.name, i.backend, i.device_type, i.driver, i.driver_info
            );
        }
        eprintln!("se usaría: {}", renderer_name(choose_renderer()));
        return Ok(());
    }
    // Sin consola (windows_subsystem), un pánico al arrancar cerraría la aplicación en silencio.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        if std::thread::current().name() == Some("main") {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(brand::NAME)
                .set_description(format!(
                    "{} se ha cerrado por un error.

{info}

Si es de gráficos, prueba                      a definir la variable de entorno HIPSO_RENDERER con glow o wgpu.",
                    brand::NAME
                ))
                .show();
        }
    }));
    let first = choose_renderer();
    match run(first) {
        Err(_) => run(match first {
            eframe::Renderer::Glow => eframe::Renderer::Wgpu,
            eframe::Renderer::Wgpu => eframe::Renderer::Glow,
        }),
        r => r,
    }
}

/// La configuración de wgpu con lo mismo que trae eframe, salvo que el dispositivo pide los
/// límites de búfer de la tarjeta: una escena de Gaussian Splatting de varios millones de
/// gaussianas cabe en un solo búfer de almacenamiento, pero no en los 128 MiB que se piden por
/// omisión.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
    let mut cfg = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut cfg.wgpu_setup {
        let base = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut d = base(adapter);
            let have = adapter.limits();
            d.required_limits.max_storage_buffer_binding_size = d
                .required_limits
                .max_storage_buffer_binding_size
                .max(have.max_storage_buffer_binding_size);
            d.required_limits.max_buffer_size =
                d.required_limits.max_buffer_size.max(have.max_buffer_size);
            d
        });
    }
    cfg
}

fn run(renderer: eframe::Renderer) -> eframe::Result {
    let _ = RENDERER.set(renderer_name(renderer));
    // en macOS la barra de título se funde con la cabecera: los tres botones de la ventana quedan
    // a la izquierda, en la misma fila que el logotipo (`header` deja el hueco)
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([900.0, 560.0])
        .with_icon(brand::app_icon())
        .with_title(brand::NAME);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_titlebar_buttons_shown(true);
    let options = eframe::NativeOptions {
        viewport,
        renderer,
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        brand::NAME,
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            if let Some(rs) = &cc.wgpu_render_state {
                splat_view::install(rs);
                points3d::install(rs);
            }
            let mut app = App::default();
            std::thread::spawn(hipso_core::copc_cache::drop_abandoned);
            app.startup(&cc.egui_ctx, std::env::args().skip(1).collect());
            theme::apply(&cc.egui_ctx, &app.tokens());
            Ok(Box::new(app))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nav {
    Zoom,
    Pan,
    Query,
    Measure,
    /// Estadísticas de los rásteres dentro de un rectángulo.
    Region,
    /// Anota las coordenadas del punto en que se pulsa.
    Coords,
    Density,
    Profile,
    Digitize,
    VecSelect,
    VecVertex,
    VecMove,
    SelRect,
    SelPoly,
    SelLasso,
    SelCircle,
    SelBrush,
    SelBrushSq,
    SelAbove,
    SelBelow,
    /// Selecciona respecto de un plano (o curva) ajustado a los puntos de suelo de un círculo.
    SelPlane,
    /// Selecciona los puntos conectados y parecidos al que se pulsa (crecimiento de regiones).
    SelWand,
    /// Selecciona lo que queda cerca de una línea del perfil.
    SelNear,
    /// Clasifica de una vez lo que queda sobre, cerca y bajo una línea del perfil.
    ClassLine,
}

impl Nav {
    fn name(self) -> &'static str {
        match self {
            Nav::Zoom => "Zoom",
            Nav::Pan => "Desplazar",
            Nav::Query => "Consultar punto",
            Nav::Measure => "Medir",
            Nav::Region => "Estadísticas de zona",
            Nav::Coords => "Capturar coordenadas",
            Nav::Density => "Densidad",
            Nav::Profile => "Perfil",
            Nav::Digitize => "Dibujar",
            Nav::VecSelect => "Seleccionar elementos",
            Nav::VecVertex => "Editar vértices",
            Nav::VecMove => "Mover elementos",
            Nav::SelRect => "Seleccionar con rectángulo",
            Nav::SelPoly => "Seleccionar con polígono",
            Nav::SelLasso => "Seleccionar con lazo",
            Nav::SelCircle => "Seleccionar con círculo",
            Nav::SelBrush => "Pincel redondo",
            Nav::SelBrushSq => "Pincel cuadrado",
            Nav::SelAbove => "Seleccionar sobre una línea",
            Nav::SelBelow => "Seleccionar bajo una línea",
            Nav::SelPlane => "Seleccionar con plano local",
            Nav::SelWand => "Varita mágica",
            Nav::SelNear => "Seleccionar cerca de una línea",
            Nav::ClassLine => "Clasificar a lo largo de una línea",
        }
    }
}

/// Cuánto avanza el perfil con cada paso de la rueda o de las flechas.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileStep {
    /// Medio ancho de la caja.
    Half,
    /// Casi el ancho completo (0,95): no pierde puntos del borde por el redondeo al acercar.
    AlmostFull,
    /// El ancho completo.
    Full,
    /// Una distancia fija, en metros.
    Fixed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Plan,
    PlanProfile,
    View3d,
    All,
}

/// Las pestañas fijas de la cinta: Mapa, Ver y Flujos. Las herramientas de LiDAR,
/// vectorial y ráster no tienen pestaña propia: viven en el panel de geoprocesamiento.
const FIRST_EXTRA: usize = 3;
/// La pestaña del constructor de flujos.
const FLOWS_TAB: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Layers,
    Catalog,
    Info,
    Edit,
    Symbology,
}

/// La lectura de una ventana en segundo plano: lo que enviará y la ventana.
type DetailJob = (
    Receiver<Result<Option<(PointStore, f64)>, String>>,
    [f64; 4],
    f64,
);

/// Una ventana de nubes COPC leída con todo el detalle, y el espaciado de puntos que le
/// corresponde.
struct Detail {
    window: [f64; 4],
    /// Unidades del mapa por píxel para las que se leyó.
    px: f64,
    store: Arc<PointStore>,
    spacing: f64,
    /// Espaciado del nivel del octree que se leyó: los puntos de la vista 3D lo siguen.
    level_spacing: f64,
    id: u64,
    /// Revisión de la selección con la que se marcaron los puntos de esta ventana.
    sel_rev: u64,
    /// Las clases tal como salen del archivo, antes de aplicar las ediciones.
    orig_class: Vec<u8>,
    /// Revisión de las ediciones aplicadas a esta ventana.
    edit_rev: u64,
}

/// Una carga de nubes terminada: los puntos, los archivos de los que vinieron (las copias
/// convertidas sustituyen a las nubes que estaban en otro sistema de coordenadas) y lo que debe
/// decir el registro.
struct CloudLoad {
    store: PointStore,
    files: Vec<PathBuf>,
    notes: Vec<String>,
}

/// Una carga que falló y, si se debe a algún archivo, cuáles y por qué.
struct CloudError {
    message: String,
    cancelled: bool,
    bad: Vec<(PathBuf, String)>,
}

/// Las nubes que no se pueden leer enteras. Se mira todo el archivo y no solo la cabecera: un disco
/// dañado la deja leer y falla después.
fn unreadable_clouds(files: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut bad = Vec::new();
    for p in files {
        let las = p
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"));
        let read = if las {
            hipso_core::las::Reader::open(p).and_then(|r| r.scan_raw(|_| Ok(())).map(|_| ()))
        } else {
            view::load(std::slice::from_ref(p), 1).map(|_| ())
        };
        match read {
            Ok(()) => {}
            // quien cancela no ha dicho nada de los archivos
            Err(hipso_core::Error::Cancelled) => return Vec::new(),
            Err(e) => bad.push((p.clone(), e.to_string())),
        }
    }
    bad
}

struct Surf3 {
    key: u64,
    grid: Grid,
    color: Image,
    shade: bool,
    bounds: [f64; 6],
}

enum RefKind {
    Raster {
        grid: Grid,
        tex: egui::TextureHandle,
        style: rs::GridStyle,
        /// La rejilla entera, solo cuando `grid` se diezmó para caber en una textura: lo que se
        /// consulta y se mide sale de aquí.
        full: Option<Arc<Grid>>,
    },
    Vector(Box<layers::VecLayer>),
    Image(Box<rs::ImageLayer>),
    /// Una escena de Gaussian Splatting, que se mira en su propia ventana.
    Splat(Box<splat_view::SplatLayer>),
}

struct RefLayer {
    opacity: f32,
    name: String,
    path: PathBuf,
    kind: RefKind,
    visible: bool,
}

/// Una celda de cada `n` por cada lado para que la rejilla quepa en `side`; `None` si ya cabe.
fn thinned(g: &Grid, side: usize) -> Option<Grid> {
    let step = g.cols.max(g.rows).div_ceil(side).max(1);
    if step == 1 {
        return None;
    }
    let (cols, rows) = ((g.cols / step).max(1), (g.rows / step).max(1));
    let cell = g.cell * step as f64;
    let data = (0..cols * rows)
        .map(|i| g.data[(i / cols) * step * g.cols + (i % cols) * step])
        .collect();
    let y0 = g.y0 + g.rows as f64 * g.cell - rows as f64 * cell;
    Some(Grid { x0: g.x0, y0, cell, cols, rows, data })
}

struct Tin {
    grid: Grid,
    tex: egui::TextureHandle,
    contours: Vec<[f64; 5]>,
    key: u64,
    contour_key: u64,
}

struct Running {
    outputs: Vec<PathBuf>,
    pre: std::collections::HashSet<PathBuf>,
    rx: Receiver<Result<String, String>>,
    started: Instant,
    label: String,
    show: Vec<PathBuf>,
    /// Cuándo empezó, para saber qué archivos escribió.
    since: std::time::SystemTime,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Bookmark(usize),
    ToggleAssistant,
    Open,
    CloseAll,
    SaveShot,
    ZoomFull,
    ZoomPrev,
    /// Abre la ventana de «Ir a coordenadas».
    GotoCoords,
    ZoomNext,
    ZoomSel,
    ZoomLayer,
    /// Deshace lo último en el contexto activo (flujo, capa vectorial o nube editada).
    Undo,
    Redo,
    /// Muestra una pestaña del panel lateral.
    ShowSide(Side),
    SaveProject,
    /// Guarda el proyecto pidiendo siempre el archivo.
    SaveProjectAs,
    OpenProject,
    Relink3d,
    Nav(Nav),
    Tool(ToolId),
    Shortcuts,
    Settings,
    Flows,
    /// Una herramienta de la ventana genérica (índice de `cli_tool_ui::TOOLS`).
    CliTool(u8),
    FlowNew,
    FlowExample(u8),
    FlowOpen,
    FlowSave,
    FlowSaveAs,
    FlowRun,
    FlowCancel,
    FlowUndo,
    FlowRedo,
    FlowDelete,
    FlowDuplicate,
    FlowArrange,
    FlowFit,
    Info,
    Color(ColorBy),
    PointSize(i32),
    ProfileSize(i32),
    ToggleTin,
    ToggleContours,
    ToggleLog,
    /// Muestra u oculta el dock del EDA.
    ToggleCharts,
    /// Abre o cierra la ventana del visor de Gaussian Splatting.
    ToggleSplat,
    /// La ventana de servicios web (WMS, WMTS, WFS y teselas XYZ).
    WebServices,
    ViewCrs,
    /// Activa o desactiva el ajuste del cursor al digitalizar.
    ToggleSnap,
    /// Digitalizar con una forma: 0 libre, 1 rectángulo, 2 rectángulo girado, 3 círculo.
    DrawShape(u8),
    /// La ventana de consultas en una pestaña: 0 SQL, 1 estadísticas por grupos, 2 tabla dinámica, 3 relaciones.
    Sql(u8),
    ToggleBasemap,
    LoadRaster,
    LoadVector,
    NewLayer,
    SaveLayer,
    LayerTable,
    ImageTool(u8),
    RasterTool(u8),
    Terrain,
    /// Abre el análisis de terreno sobre el producto `Product::ALL[k]`.
    TerrainProduct(u8),
    /// Abre la herramienta de encharcamiento (Hidrología).
    Ponds,
    /// Abre la herramienta de volúmenes de acopios.
    Piles,
    Flood,
    Lines,
    Route,
    CutFill,
    Obia,
    Align,
    Reproject,
    RasterOp(u8),
    VectorOp(u8),
    Change,
    Model,
    ModelCompare,
    Corridor,
    ClearMarks,
    ToggleTheme,
    NorthUp,
    Layout(u8),
    Classes,
    About,
    Manual,
}

/// El contexto del que depende que una orden de la cinta se pueda usar.
#[derive(Clone, Copy)]
struct Gate {
    cloud: bool,
    active_layer: bool,
    vector: bool,
    sel_layer: bool,
    flow_undo: bool,
    flow_redo: bool,
}

impl Gate {
    /// Por qué una orden no se puede usar ahora, o `None` si se puede. La cinta atenúa esas órdenes
    /// y muestra el motivo en su ayuda emergente, en vez de dejar que fallen al pulsarlas.
    fn block(&self, a: Action) -> Option<&'static str> {
        match a {
            Action::ToggleTin | Action::ToggleContours | Action::Color(_) | Action::PointSize(_) | Action::Classes if !self.cloud => {
                Some("Carga una nube de puntos para usar esta orden.")
            }
            Action::SaveLayer | Action::DrawShape(_) if !self.active_layer => {
                Some("Activa una capa vectorial en Contenido para usar esta orden.")
            }
            Action::LayerTable if !self.vector => Some("Carga o crea una capa vectorial para ver su tabla."),
            Action::ZoomLayer if !self.sel_layer => Some("Selecciona una capa en Contenido."),
            Action::FlowUndo if !self.flow_undo => Some("No hay nada que deshacer."),
            Action::FlowRedo if !self.flow_redo => Some("No hay nada que rehacer."),
            _ => None,
        }
    }
}

/// La franja que dice qué se acaba de añadir al mapa y ofrece lo que se puede hacer a
/// continuación. Se queda hasta que se cierra, se elige una acción o llega otra carga.
struct Added {
    /// Lo añadido, en orden de llegada.
    names: Vec<String>,
    clouds: bool,
    detail: String,
    actions: Vec<(&'static str, Action)>,
    since: Instant,
    /// Último momento en que el ratón estuvo sobre el aviso o se añadió algo: a los 15 s sin ello
    /// el aviso se retira solo.
    touched: Instant,
}


struct App {
    ed: editing::Editing,
    ident: identify::Results,
    region: region::Region,
    /// Las respuestas pendientes de los servicios web a «Consultar punto».
    ident_web: Vec<std::sync::mpsc::Receiver<Vec<String>>>,
    plan_px: (usize, usize),
    snap_plan: Option<(f64, f64, f64)>,
    snap_orbit: Option<(f64, f64, f64)>,
    dark: bool,
    /// No se conocía el tema del sistema al arrancar: se toma del primer fotograma.
    theme_pending: bool,
    /// `--bench`: fotogramas dibujados, para medir el renderizador (véase `ui`).
    bench: Option<(Instant, u64)>,
    tab: usize,
    geo: geopanel::GeoPanel,
    cat: catalog::Catalog,
    /// La carpeta de resultados del proyecto: la que proponen por defecto todos los procesos.
    results_dir: Option<PathBuf>,
    nav: Nav,
    layout: Layout,
    /// Dónde están las divisiones entre las vistas, como fracciones del espacio: la altura de la
    /// planta sobre el perfil, la anchura de la planta junto a las otras dos y la altura del perfil
    /// sobre la vista 3D.
    split: [f32; 3],
    side: Side,
    show_log: bool,
    /// Un campo por el que colorear la siguiente capa vectorial, una vez (para capturas de
    /// pantalla).
    auto_categorize: Option<String>,
    hide_log: bool,
    /// Un mensaje que se queda en pantalla hasta que el usuario lo cierra.
    notice: Option<String>,
    /// Los resultados de un proceso entre los que el usuario elige cuáles abrir, con su casilla.
    pending_results: Option<Vec<(PathBuf, bool)>>,
    added: Option<Added>,
    renaming: Option<rename::Rename>,
    /// El título de la ventana que se envió por última vez: solo se manda cuando cambia.
    window_title: String,
    clouds: Vec<PathBuf>,
    store: Option<Arc<PointStore>>,
    rev: u64,
    loading: Option<(Receiver<Result<CloudLoad, CloudError>>, Instant)>,
    max_points_m: f64,
    class_counts: [u64; 256],
    style: Style,
    colors_rev: u64,
    plan: Plan,
    plan_fit: bool,
    /// La planta a la que ya corresponde la cámara 3D: mientras no cambie, al volver al 3D se
    /// conserva lo navegado en él.
    plan_3d: Option<[f64; 3]>,
    /// Se están cargando los resultados de una herramienta sobre un mapa que ya tenía algo: ni la
    /// planta ni la vista 3D se reencuadran.
    hold_view: bool,
    prev_plans: Vec<Plan>,
    next_plans: Vec<Plan>,
    /// Vistas guardadas con nombre, que van en el proyecto.
    bookmarks: Vec<compare::Bookmark>,
    swipe: compare::Swipe,
    orbit: Orbit,
    follow_plan: bool,
    /// Distancia de la cámara 3D tras cargar (solo pruebas).
    dist3d: Option<f64>,
    profile: Option<ProfileBox>,
    profile_clicks: Vec<[f64; 2]>,
    /// El eje curvo que recorre el perfil (una línea de una capa) y la estación actual, en metros
    /// desde su principio: con eje, el paso de la rueda avanza por él en lugar de en recta.
    profile_axis: Option<Vec<[f64; 2]>>,
    profile_s: f64,
    /// Lo que señala el cursor en una vista, para marcarlo en las demás: lo que se puso en el
    /// fotograma anterior (`hover`) y lo que se pone en este (`hover_next`).
    hover: Option<Hover>,
    hover_next: Option<Hover>,
    /// Las cajas de perfil que quedaron atrás al hacer cortes perpendiculares (Mayús + clic).
    profile_back: Vec<ProfileBox>,
    profile_width: f64,
    /// Cuánto avanza la caja del perfil con cada paso de la rueda o de las flechas.
    profile_step: ProfileStep,
    /// El paso en metros cuando `profile_step` es `Fixed`.
    profile_step_m: f64,
    /// Lo que se ha girado la rueda sobre el perfil sin llegar a un paso.
    prof_scroll: f32,
    /// La herramienta de línea del perfil que se eligió antes de tener perfil: se activa cuando se
    /// termina de trazar la caja.
    pending_nav: Option<Nav>,
    tex_plan: Option<(egui::TextureHandle, u64)>,
    tex_prof: Option<(egui::TextureHandle, u64, f64, f64)>,
    /// Puntos dentro de la caja del perfil dibujado (no los de toda la nube cargada).
    prof_count: usize,
    /// El perfil lee los puntos de su región de los archivos, con toda la densidad.
    prof_full: bool,
    prof_grid: bool,
    prof_data: Option<profile_data::ProfData>,
    prof_job: Option<profile_data::ProfJob>,
    prof_failed: Option<u64>,
    /// Dónde se dibujó el perfil en el último fotograma.
    profile_rect: Option<Rect>,
    tex_3d: Option<(egui::TextureHandle, u64)>,
    /// El ráster mostrado como superficie en la vista 3D: clave, alturas, colores.
    surf3: Option<Surf3>,
    moving_until: Instant,
    refs: Vec<RefLayer>,
    /// El asistente de IA.
    ai: ai::Assistant,
    /// Cuántas de las capas se dibujan bajo las nubes de puntos (las primeras de `refs`).
    cloud_slot: usize,
    /// El orden de dibujo de las nubes que se han movido, desde arriba; las que no están aquí (las
    /// recién abiertas) van encima, en el orden de `clouds`. Véase [`App::cloud_stack`].
    cloud_order: Vec<PathBuf>,
    rasters_over: bool,
    show_points: bool,
    tin_on: bool,
    tin_classes: ClassSet,
    tin: Option<Tin>,
    contours_on: bool,
    contour_iv: f64,
    /// La capa vectorial en la que se dibujan los elementos nuevos.
    active: Option<usize>,
    sel_layer: Option<usize>,
    /// Las capas seleccionadas a la vez en el panel de contenido (Ctrl o Mayús + clic); solo cuenta
    /// mientras contiene `sel_layer`.
    sel_layers: std::collections::BTreeSet<usize>,
    /// Los grupos con nombre del explorador, de capas o de nubes.
    groups: Vec<groups::Group>,
    batch: Option<batch_ui::Batch>,
    batch_pending: Vec<batch_ui::Pending>,
    next_group: u32,
    /// El grupo al que se está cambiando el nombre y el texto escrito.
    group_rename: Option<(u32, String)>,
    /// Las nubes seleccionadas a la vez en el explorador.
    sel_clouds: std::collections::HashSet<PathBuf>,
    img_jobs: Vec<rs::ImageJob>,
    dig_draft: Vec<[f64; 2]>,
    /// La capa cuya sesión de edición acaba de terminar con cambios, y la herramienta que estaba
    /// activa.
    edit_confirm: Option<(usize, Nav)>,
    /// La cinta estaba en la pestaña de edición vectorial la última vez que se dibujó.
    new_layer: Option<layers::NewLayerDlg>,
    gpkg_pick: Vec<(PathBuf, Vec<(String, bool)>)>,
    gpkg_manage: Option<gpkg_ui::Manage>,
    /// Los polígonos de las capas visibles y de qué estado de las capas salieron.
    aoi_cache: (u64, std::sync::Arc<Vec<Aoi>>),
    filter_dlg: Option<layer_filter::Dialog>,
    /// Escenas de Gaussian Splatting que se están leyendo, cada una en su hilo.
    splat_loading: Vec<layers::SplatJob>,
    /// La escena cuya ventana está abierta, por su ruta.
    splat_win: Option<PathBuf>,
    /// Si ya se aplicaron los ajustes por omisión de la vista 3D en esta sesión.
    view3d_defaults_done: bool,
    /// `--splat-bench`: gira la cámara del visor de escenas y cuenta los fotogramas (véase `splat_window`).
    splat_bench: Option<(Instant, u64)>,
    /// Lo que un proyecto dice de las escenas que aún se están leyendo: sus ajustes y si se ven.
    splat_restore: std::collections::HashMap<PathBuf, (hipso_core::json::Json, bool)>,
    /// Lo que el proyecto dice de una imagen que aún se está abriendo.
    layer_restore: std::collections::HashMap<PathBuf, hipso_core::json::Json>,
    /// La simbología copiada de una capa, como JSON, para pegarla en otras.
    style_clip: Option<String>,
    table_layer: Option<usize>,
    vedit: vecedit::VecEditState,
    /// Diálogos de las herramientas vectoriales: calculadora de campos, selección por localización,
    /// reescritura de GeoPackage.
    vm: vecmore::State,
    /// Línea de comandos `--vsel-all`: selecciona todos los elementos de la capa activa al
    /// arrancar.
    select_all_pending: bool,
    /// Línea de comandos `--view x,y,escala`: la vista que se toma una vez que todo se ha cargado.
    forced_view: Option<Plan>,
    /// Coloreado pedido en la línea de comandos: manda sobre el RGB automático al cargar.
    /// `--files bits`: qué nubes se ven al cargar.
    forced_files: Option<FileSet>,
    forced_color: Option<ColorBy>,
    /// El modo de color del proyecto que se está abriendo: manda sobre el RGB de la nube, una vez.
    project_color: Option<ColorBy>,
    rs: rs::RsState,
    table_new_field: String,
    line_weight: f32,
    measure: Vec<[f64; 3]>,
    /// Capturar coordenadas con el ratón e ir a unas coordenadas.
    crd: coords::Coords,
    /// El dock del EDA (análisis exploratorio de datos).
    ch: charts::Charts,
    /// `--window-png ruta`: guarda la ventana entera en esa ruta pasados unos fotogramas.
    window_png: Option<charts::WindowShot>,
    /// `--shot-wait segundos`: cuánto se espera antes de la captura de `--window-png`.
    shot_wait: Option<f64>,
    query: Option<usize>,
    /// Lo que encontró la herramienta de consulta en el punto en que se usó por última vez: el
    /// punto y la ficha de texto que muestra, que permanece hasta que se cierra o un clic no
    /// encuentra nada.
    /// El punto de la nube consultado, que se marca en las tres vistas.
    query_mark: Option<[f64; 3]>,
    /// El rectángulo que ocupan las vistas, en puntos de pantalla.
    views_rect: Option<Rect>,
    /// La imagen de las vistas que se está guardando.
    view_shot: Option<charts::ViewShot>,
    density: Option<String>,
    drag_start: Option<Pos2>,
    cursor_map: Option<(f64, f64)>,
    info_text: String,
    info_run: Option<Receiver<Result<String, String>>>,
    tools: Tools,
    running: Option<Running>,
    /// Reproyección de las nubes a otro sistema en marcha: las nubes que las copias sustituirán y el
    /// sistema que tenía la vista.
    swap_clouds: Option<(Vec<PathBuf>, Option<u16>)>,
    log: Vec<String>,
    /// El archivo del proyecto abierto o guardado: Ctrl+S lo vuelve a escribir sin preguntar.
    project_file: Option<PathBuf>,
    palette: Option<String>,
    show_classes: bool,
    ctable: classtable::ClassTable,
    palette_editor: Option<palettes::Editor>,
    categories: Option<categories_ui::CategoriesWindow>,
    palettes_seen: usize,
    rt: rstools::RasterTools,
    tt: Vec<terrain::TerrainTool>,
    pt: ponds_ui::PondTool,
    pl: piles_ui::PileTool,
    fl: flood_ui::FloodTool,
    ln: lines_ui::LinesTool,
    rt_route: route_ui::RouteTool,
    cf: cutfill_ui::CutFillTool,
    ot: obia_ui::ObiaTool,
    at: align_ui::AlignTool,
    rp: reproject_ui::ReprojectTool,
    ro: Vec<rasterops_ui::RasterOpsTool>,
    vt: Vec<vector_ui::VectorTool>,
    ct: change_ui::ChangeTool,
    mo: aba_ui::ModelTool,
    co: corridor_ui::CorridorTool,
    /// El sistema de coordenadas que declara cada archivo, leído una vez.
    crs_cache: std::collections::HashMap<PathBuf, Option<u16>>,
    /// El mapa de teselas web bajo las capas (se hace la primera vez que se activa).
    basemap: Option<basemap::Basemap>,
    /// La ventana de servicios web (WMS, WMTS, WFS y teselas XYZ).
    webdlg: webdlg::WebDialog,
    view_crs: view_crs::ViewCrs,
    /// Las cajas de las etiquetas ya colocadas en este fotograma (el número del fotograma y las cajas), compartidas entre capas.
    label_boxes: std::cell::RefCell<(u64, Vec<Rect>)>,
    /// La ventana de consultas SQL, estadísticas por grupos, tablas dinámicas y relaciones.
    sqlwin: sqlwin::SqlWin,
    /// Las relaciones de uno a muchos entre capas (se guardan en el proyecto).
    links: Vec<hipso_core::exprenv::Link>,
    /// El tamaño en píxeles del lienzo del mapa en la última vez que se dibujó.
    view_px: (usize, usize),
    /// Capas abiertas antes que ninguna nube: se llevan al sistema de la nube cuando hay una.
    pending_conform: Vec<PathBuf>,
    /// El sistema del trabajo mientras no hay nube: el de la primera capa abierta.
    work_crs: Option<u16>,
    /// La zona de `--zona`, a medir cuando las capas ya están cargadas (las imágenes grandes tardan).
    zona_pending: Option<[f64; 4]>,
    /// El sistema que se ha dado a lo que no declara ninguno (ventana «Sistema de coordenadas»).
    crs_given: std::collections::HashMap<PathBuf, u16>,
    /// Lo que se ha dejado sin sistema a propósito, para no volver a preguntarlo.
    crs_skipped: std::collections::HashSet<PathBuf>,
    /// Se ha dicho que no se quiere dar un sistema a la vista aunque el mapa base lo pida.
    crs_view_skipped: bool,
    crs_ask: Option<crs_ask::CrsAsk>,
    /// El archivo COPC del que leer una ventana de cada nube (la propia nube o su copia en la
    /// caché); vacío hasta que cada nube tiene uno, y entonces se puede leer una ventana con todo
    /// el detalle.
    detail_src: Vec<PathBuf>,
    /// La creación de las copias COPC en segundo plano.
    cache_job: Option<Receiver<Result<Vec<PathBuf>, String>>>,
    /// Los puntos de la ventana que se mira, leídos de los archivos COPC.
    detail: Option<Detail>,
    detail_job: Option<DetailJob>,
    /// Lo mismo para la vista 3D.
    detail3: Option<Detail>,
    detail3_job: Option<DetailJob>,
    vdet: viewdetail::ViewDetail,
    gpu_view: view3d_gpu::GpuView,
    /// Controles de vuelo: la cámara es el ojo y se mueve con el teclado.
    fly3: bool,
    fly_speed: f64,
    fly_pad: flyhud::Pad,
    detail_id: u64,
    /// La vista «Archivo» está abierta sobre el área de trabajo.
    backstage: bool,
    backstage_page: backstage::Page,
    /// El estado de la página «Ajustes».
    settings: backstage::Settings,
    flow: flow_ui::Flow,
    /// La ventana genérica de las herramientas de la línea de comandos.
    cli: cli_tool_ui::CliTool,
    /// Cuándo dijo el registro por última vez cuánto lleva el trabajo en marcha.
    last_progress_log: Instant,
    manual: manual::Manual,
}

impl Default for App {
    fn default() -> Self {
        prefs::init();
        Self {
            ed: editing::Editing::default(),
            ident: identify::Results::default(),
            region: region::Region::default(),
            ident_web: Vec::new(),
            plan_px: (800, 600),
            snap_plan: None,
            snap_orbit: None,
            dark: true,
            theme_pending: true,
            bench: None,
            tab: 0,
            geo: geopanel::GeoPanel::new(),
            cat: catalog::Catalog::default(),
            results_dir: None,
            nav: Nav::Zoom,
            layout: Layout::Plan,
            split: [0.64, 0.56, 0.5],
            side: Side::Layers,
            auto_categorize: None,
            hide_log: false,
            show_log: false,
            notice: None,
            pending_results: None,
            added: None,
            renaming: None,
            window_title: String::new(),
            clouds: Vec::new(),
            store: None,
            rev: 0,
            loading: None,
            max_points_m: 8.0,
            class_counts: [0; 256],
            style: Style::default(),
            colors_rev: 0,
            plan: Plan {
                cx: 0.0,
                cy: 0.0,
                scale: 1.0,
            },
            plan_fit: true,
            plan_3d: None,
            hold_view: false,
            prev_plans: Vec::new(),
            next_plans: Vec::new(),
            bookmarks: Vec::new(),
            swipe: compare::Swipe::default(),
            orbit: Orbit {
                target: [0.0; 3],
                yaw: 0.0,
                pitch: 0.6,
                dist: 100.0,
                exaggeration: 1.0,
            },
            follow_plan: false,
            dist3d: None,
            profile: None,
            profile_clicks: Vec::new(),
            profile_axis: None,
            profile_s: 0.0,
            hover: None,
            hover_next: None,
            profile_back: Vec::new(),
            profile_width: 10.0,
            profile_step: ProfileStep::Full,
            profile_step_m: 1.0,
            prof_scroll: 0.0,
            pending_nav: None,
            tex_plan: None,
            tex_prof: None,
            prof_count: 0,
            prof_full: true,
            prof_grid: true,
            prof_data: None,
            prof_job: None,
            prof_failed: None,
            profile_rect: None,
            tex_3d: None,
            surf3: None,
            moving_until: Instant::now(),
            refs: Vec::new(),
            ai: ai::Assistant::new(),
            cloud_slot: 0,
            cloud_order: Vec::new(),
            rasters_over: false,
            show_points: true,
            tin_on: false,
            tin_classes: ClassSet::from_bits(1 << 2),
            tin: None,
            contours_on: false,
            contour_iv: 5.0,
            active: None,
            sel_layer: None,
            sel_layers: Default::default(),
            groups: Vec::new(),
            batch: None,
            batch_pending: Vec::new(),
            next_group: 0,
            group_rename: None,
            sel_clouds: Default::default(),
            img_jobs: Vec::new(),
            dig_draft: Vec::new(),
            edit_confirm: None,
            new_layer: None,
            gpkg_pick: Vec::new(),
            gpkg_manage: None,
            aoi_cache: Default::default(),
            filter_dlg: None,
            splat_loading: Vec::new(),
            splat_win: None,
            splat_bench: None,
            view3d_defaults_done: false,
            splat_restore: std::collections::HashMap::new(),
            layer_restore: std::collections::HashMap::new(),
            style_clip: None,
            table_layer: None,
            vedit: vecedit::VecEditState::default(),
            vm: vecmore::State::default(),
            select_all_pending: false,
            forced_view: None,
            forced_files: None,
            forced_color: None,
            project_color: None,
            rs: rs::RsState::default(),
            table_new_field: String::new(),
            line_weight: 2.0,
            measure: Vec::new(),
            crd: coords::Coords::default(),
            ch: charts::Charts::default(),
            window_png: None,
            shot_wait: None,
            query: None,
            query_mark: None,
            views_rect: None,
            view_shot: None,
            density: None,
            drag_start: None,
            cursor_map: None,
            info_text: String::new(),
            info_run: None,
            tools: Tools::default(),
            running: None,
            swap_clouds: None,
            log: vec![format!(
                "{} listo. Abre una nube LAS/LAZ (Archivo → Abrir).",
                brand::NAME
            )],
            project_file: None,
            palette: None,
            show_classes: false,
            ctable: classtable::ClassTable::load(),
            palette_editor: None,
            categories: None,
            palettes_seen: 0,
            rt: rstools::RasterTools::default(),
            tt: hipso_core::terrain::Product::ALL
                .iter()
                .map(|p| terrain::TerrainTool::new(*p))
                .collect(),
            pt: ponds_ui::PondTool::default(),
            pl: piles_ui::PileTool::default(),
            fl: flood_ui::FloodTool::default(),
            ln: lines_ui::LinesTool::default(),
            rt_route: route_ui::RouteTool::default(),
            cf: cutfill_ui::CutFillTool::default(),
            ot: obia_ui::ObiaTool::default(),
            at: align_ui::AlignTool::default(),
            rp: reproject_ui::ReprojectTool::default(),
            ro: rasterops_ui::tools(),
            vt: vector_ui::tools(),
            ct: change_ui::ChangeTool::default(),
            mo: aba_ui::ModelTool::default(),
            co: corridor_ui::CorridorTool::default(),
            crs_cache: std::collections::HashMap::new(),
            basemap: None,
            webdlg: webdlg::WebDialog::default(),
            view_crs: view_crs::ViewCrs::default(),
            label_boxes: std::cell::RefCell::new((0, Vec::new())),
            sqlwin: sqlwin::SqlWin::default(),
            links: Vec::new(),
            view_px: (0, 0),
            pending_conform: Vec::new(),
            work_crs: None,
            zona_pending: None,
            crs_given: std::collections::HashMap::new(),
            crs_skipped: std::collections::HashSet::new(),
            crs_view_skipped: false,
            crs_ask: None,
            detail_src: Vec::new(),
            cache_job: None,
            detail: None,
            detail_job: None,
            detail3: None,
            detail3_job: None,
            vdet: viewdetail::ViewDetail::default(),
            gpu_view: view3d_gpu::GpuView::default(),
            fly3: false,
            fly_speed: 2.0,
            fly_pad: flyhud::Pad::default(),
            detail_id: 0,
            backstage: false,
            backstage_page: backstage::Page::Home,
            settings: backstage::Settings::default(),
            flow: flow_ui::Flow::new(),
            cli: cli_tool_ui::CliTool::default(),
            last_progress_log: Instant::now(),
            manual: manual::Manual::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Hover {
    /// Un punto del mundo (x, y, z), cuando la vista lo determina (el perfil).
    Point([f64; 3]),
    /// Solo una posición en planta (la planta no sabe a qué cota).
    Plan([f64; 2]),
}

/// Los puntos de una vista en longitud y latitud llevados a metros sobre el elipsoide, alrededor
/// del primero: bastante para las distancias que se miden a mano (series de Snyder para el largo de
/// un grado de meridiano y de paralelo).
fn degrees_to_metres(pts: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let Some(first) = pts.first() else {
        return Vec::new();
    };
    let lat = (pts.iter().map(|p| p[1]).sum::<f64>() / pts.len() as f64).to_radians();
    let kx = 111_412.84 * lat.cos() - 93.5 * (3.0 * lat).cos() + 0.118 * (5.0 * lat).cos();
    let ky = 111_132.92 - 559.82 * (2.0 * lat).cos() + 1.175 * (4.0 * lat).cos();
    pts.iter()
        .map(|p| [(p[0] - first[0]) * kx, (p[1] - first[1]) * ky, p[2]])
        .collect()
}

fn polygon_text(pts: &[[f64; 3]]) -> String {
    if pts.len() < 3 {
        return String::new();
    }
    let n = pts.len();
    let (mut a2, mut per) = (0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        a2 += p[0] * q[1] - q[0] * p[1];
        per += (q[0] - p[0]).hypot(q[1] - p[1]);
    }
    let a = a2.abs() / 2.0;
    format!(
        "   |   área {a:.1} m² ({:.4} ha)   perímetro {per:.1} m",
        a / 10_000.0
    )
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn color32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// El filtro de las capas ráster de datos (MDT, densidad, CHM…): al acercar se ven las celdas con sus
/// bordes, cada una de un solo color, como en cualquier SIG; al alejar se suaviza para no dar
/// dientes de sierra. Con el filtro lineal también al acercar, una celda de 5 m a 18 píxeles se ve
/// como una mancha borrosa.
const GRID_TEXTURE: egui::TextureOptions = egui::TextureOptions {
    magnification: egui::TextureFilter::Nearest,
    ..egui::TextureOptions::LINEAR
};

fn to_texture(
    ctx: &egui::Context,
    name: &str,
    img: &Image,
    filter: egui::TextureOptions,
) -> egui::TextureHandle {
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied([img.w.max(1), img.h.max(1)], &img.rgba),
        filter,
    )
}

/// Lo que se ofrece en la franja al añadir un ráster o una imagen.
fn raster_actions() -> Vec<(&'static str, Action)> {
    vec![
        ("Cambiar simbología", Action::ShowSide(Side::Symbology)),
        ("Zoom a la capa", Action::ZoomLayer),
    ]
}

/// La nube de troncos y ramas de la herramienta TLS es grande y está hecha para abrirse a demanda.
fn is_on_demand(f: &Path) -> bool {
    f.file_stem()
        .is_some_and(|n| n.to_string_lossy().ends_with("_troncos"))
}

/// Los archivos que el programa sabe abrir en el mapa entre los que ha escrito un proceso: los que
/// anuncia y los que se modificaron desde que empezó (los que ya existían y se sobrescriben cuentan;
/// los que no ha tocado, no).
fn result_files(show: &[PathBuf], outputs: &[PathBuf], since: std::time::SystemTime) -> Vec<PathBuf> {
    // los sistemas de archivos guardan la hora con menos precisión que el reloj
    let from = since - Duration::from_secs(2);
    let written = |f: &PathBuf| {
        std::fs::metadata(f)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= from)
    };
    let mut list: Vec<PathBuf> = Vec::new();
    for f in show.iter().chain(outputs.iter().filter(|o| written(o))) {
        let e = f
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let loadable = hipso_core::raster::is_raster_ext(&e)
            || matches!(
                e.as_str(),
                "shp" | "geojson" | "gpkg" | "kml" | "kmz" | "gml" | "gpx" | "fgb" | "dxf" | "parquet" | "geoparquet" | "las" | "laz"
            );
        if f.is_file() && loadable && !list.contains(f) {
            list.push(f.clone());
        }
    }
    list
}

fn is_cloud(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        let e = e.to_string_lossy().to_ascii_lowercase();
        matches!(e.as_str(), "las" | "laz" | "xyz" | "txt")
    })
}

/// El texto en minúsculas y sin acentos, para buscar sin que importen.
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

impl App {
    fn set_theme(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark = dark;
        theme::apply(ctx, &self.tokens());
        self.style.background = if dark { [18, 21, 26] } else { [230, 232, 235] };
        self.colors_rev += 1;
    }

    /// Los ajustes por omisión de la vista 3D, la primera vez que se elige en la sesión: lo que da
    /// un aspecto de visor web de nubes de puntos. Se activan el relieve (la sombra de borde que
    /// da profundidad), los puntos cuadrados con un tope de 4 píxeles y el detalle por vista con
    /// 12 millones de puntos (que empieza a leer cuando la copia COPC está lista). Después son del
    /// usuario: elegir otra vez el 3D no los toca.
    fn view3d_defaults(&mut self) {
        if std::mem::replace(&mut self.view3d_defaults_done, true) {
            return;
        }
        if self.style.edl <= 0.0 {
            self.style.edl = 0.4;
        }
        self.style.round_dots = false;
        self.style.max_dot3 = 1;
        self.vdet.on = true;
        self.vdet.budget_m = viewdetail::VIEW_BUDGET_M;
        self.touch();
    }

    fn tokens(&self) -> Tokens {
        if self.dark { theme::DARK } else { theme::LIGHT }
    }

    /// El código EPSG de un archivo: el que se le ha dado en la sesión o el que declara (leído una
    /// vez); `None` cuando no tiene ninguno o no es un archivo.
    fn crs_of(&mut self, path: &Path) -> Option<u16> {
        if path.as_os_str().is_empty() {
            return None;
        }
        if let Some(code) = self.crs_given.get(path) {
            return Some(*code);
        }
        *self
            .crs_cache
            .entry(path.to_path_buf())
            .or_insert_with(|| hipso_core::crs::epsg_of(path))
    }

    /// El sistema del trabajo: el de la primera nube que tiene uno o, sin nubes, el que fijó la
    /// primera capa.
    fn project_crs(&mut self) -> Option<u16> {
        if self.clouds.is_empty() {
            return self.work_crs;
        }
        let clouds = self.clouds.clone();
        clouds.iter().find_map(|p| self.crs_of(p))
    }

    fn log(&mut self, m: impl Into<String>) {
        self.log.push(m.into());
    }

    /// Un fallo que quien usa el programa tiene que ver: al registro, que suele estar cerrado, y al
    /// recuadro de aviso.
    fn fail(&mut self, m: impl Into<String>) {
        const MOST: usize = 4;
        const MORE: &str = "Hay más avisos: míralos en el registro.";
        let m = m.into();
        let notice = self.notice.get_or_insert_default();
        let shown = notice.split("\n\n").filter(|s| !s.is_empty()).count();
        if shown < MOST {
            if shown > 0 {
                notice.push_str("\n\n");
            }
            notice.push_str(&m);
        } else if !notice.ends_with(MORE) {
            notice.push_str("\n\n");
            notice.push_str(MORE);
        }
        self.log(m);
    }

    /// Argumentos de la línea de comandos: archivos que abrir y unos pocos conmutadores para
    /// capturas de pantalla.
    fn startup(&mut self, ctx: &egui::Context, args: Vec<String>) {
        self.ctable.paint(&mut self.style.class_colors);
        // el tema que usa el sistema; cuando todavía no se conoce, lo fija el primer fotograma
        if let Some(theme) = ctx.system_theme() {
            self.dark = theme != egui::Theme::Light;
            self.theme_pending = false;
        }
        let mut it = args.into_iter();
        let mut files = Vec::new();
        let mut startup_actions = Vec::new();
        let mut buttons: Vec<String> = Vec::new();
        let mut crs_for_all: Option<u16> = None;
        let mut zona: Option<[f64; 4]> = None;
        let mut cli_pending: Option<usize> = None;
        let mut cli_run = false;
        while let Some(a) = it.next() {
            match a.as_str() {
                // para capturas: da este sistema a lo que no declara ninguno y evita la franja de aviso
                // para capturas: mide esta zona (x mínima, y mínima, x máxima, y máxima) con «Estadísticas de zona»
                // para capturas: rellena una opción de la herramienta abierta con `--tool` (`id=valor`, varios valores con «;»)
                "--tool-arg" => {
                    if let (Some(k), Some(kv)) = (cli_pending, it.next())
                        && let Some((id, v)) = kv.split_once('=')
                    {
                        self.cli.args[k].insert(id.to_string(), v.split(';').map(str::to_string).collect());
                    }
                }
                "--tool-run" => cli_run = true,
                "--zona" => {
                    let v: Vec<f64> = it.next().unwrap_or_default().split(',').filter_map(|t| t.parse().ok()).collect();
                    if let [x0, y0, x1, y1] = v[..] {
                        zona = Some([x0, y0, x1, y1]);
                    }
                }
                "--crs" => crs_for_all = it.next().and_then(|v| v.parse().ok()),
                "--tab" => self.tab = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                // abre el panel del asistente, o la página de ajustes (para capturas y pruebas)
                "--assistant" => self.ai.open = true,
                "--settings" => self.show_backstage(backstage::Page::Settings),
                "--layout" => {
                    self.layout = match it.next().as_deref() {
                        Some("plan-profile") => Layout::PlanProfile,
                        Some("3d" | "plan-3d") => Layout::View3d,
                        Some("all") => Layout::All,
                        _ => Layout::Plan,
                    }
                }
                "--color" => {
                    self.style.color_by = match it.next().as_deref() {
                        Some("class") => ColorBy::Class,
                        Some("intensity") => ColorBy::Intensity,
                        Some("earth") => ColorBy::ElevationEarth,
                        Some("viridis") => ColorBy::ElevationViridis,
                        Some("tree") => ColorBy::Tree,
                        Some("return") => ColorBy::Return,
                        Some("hag") => ColorBy::HeightAboveGround,
                        Some("scan-angle") => ColorBy::ScanAngle,
                        _ => ColorBy::Elevation,
                    };
                    self.forced_color = Some(self.style.color_by);
                }
                "--tool" => {
                    self.tools.open = match it.next().as_deref() {
                        Some("classify") => Some(ToolId::Classify),
                        Some("dtm") => Some(ToolId::Dtm),
                        Some("chm") => Some(ToolId::Chm),
                        Some("metrics") => Some(ToolId::Metrics),
                        Some("trees") => Some(ToolId::Trees),
                        Some("clip") => Some(ToolId::Clip),
                        Some("export") => Some(ToolId::Export),
                        Some("vdensity") => Some(ToolId::VDensity),
                        Some("intensityimage") => Some(ToolId::IntensityImage),
                        Some("flightlines") => Some(ToolId::FlightLines),
                        Some("swath") => Some(ToolId::Swath),
                        // las herramientas de la ventana genérica se piden por el nombre de la orden
                        Some(other) => {
                            if let Some(k) = cli_tool_ui::TOOLS.iter().position(|t| t.0 == other) {
                                self.open_cli_tool(k);
                                cli_pending = Some(k);
                            }
                            None
                        }
                        None => None,
                    }
                }
                "--orbit" => {
                    // guiñada y cabeceo de la vista 3D, en grados
                    let v: Vec<f64> = it
                        .next()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    if let [yaw, pitch] = v[..] {
                        self.orbit.yaw = yaw.to_radians();
                        self.orbit.pitch = pitch.to_radians();
                    }
                }
                "--edl" => self.style.edl = 0.4,
                "--max-dot" => {
                    if let Some(v) = it.next().and_then(|v| v.parse().ok()) {
                        self.style.max_dot3 = v;
                    }
                }
                "--edl-fuerza" => {
                    if let Some(v) = it.next().and_then(|v| v.parse().ok()) {
                        self.style.edl = v;
                    }
                }
                "--vista-detalle" => self.vdet.on = true,
                "--gpu3d" => self.gpu_view.pref = it.next().map(|v| v == "on"),
                "--cuadrados" => self.style.round_dots = false,
                "--dist3d" => self.dist3d = it.next().and_then(|v| v.parse().ok()),
                "--hide-points" => self.show_points = false,
                // qué nubes se ven: un bit por archivo, en el orden en que se dan
                "--files" => {
                    self.forced_files = it.next().and_then(|v| v.parse().ok()).map(FileSet::from_bits);
                }
                "--follow-plan" => self.follow_plan = true,
                "--exag" => {
                    if let Some(v) = it.next().and_then(|v| v.parse().ok()) {
                        self.orbit.exaggeration = v;
                    }
                }
                "--nav" => {
                    self.nav = match it.next().as_deref() {
                        Some("digitize") => Nav::Digitize,
                        Some("vsel") => Nav::VecSelect,
                        Some("vvertex") => Nav::VecVertex,
                        Some("vmove") => Nav::VecMove,
                        Some("measure") => Nav::Measure,
                        Some("pan") => Nav::Pan,
                        _ => Nav::Zoom,
                    }
                }
                "--vsel-all" => self.select_all_pending = true,
                "--view" => {
                    let v: Vec<f64> = it
                        .next()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    if v.len() == 3 {
                        self.forced_view = Some(Plan {
                            cx: v[0],
                            cy: v[1],
                            scale: v[2],
                        });
                    }
                }
                "--rs" => self.rs.open = true,
                "--gpkg-tables" => {
                    if let Some(p) = it.next() {
                        self.manage_gpkg(PathBuf::from(p));
                    }
                }
                "--histogram" => self.ed.hist.open = true,
                "--manual-find" => self.manual.find(it.next().unwrap_or_default()),
                "--manual-at" => self.manual.go_to(it.next().and_then(|v| v.parse().ok()).unwrap_or(0)),
                "--charts" => self.ch.open = true,
                "--window-png" => {
                    if let Some(p) = it.next() {
                        self.window_png = Some(charts::WindowShot::new(PathBuf::from(p)));
                    }
                }
                "--shot-wait" => {
                    if let Some(v) = it.next().and_then(|v| v.parse::<f64>().ok()) {
                        self.shot_wait = Some(v);
                    }
                }
                "--eda-png" => {
                    if let Some(p) = it.next() {
                        self.eda_png_at_start(PathBuf::from(p));
                    }
                }
                "--bench" => self.bench = Some((Instant::now(), 0)),
                "--splat-bench" => self.splat_bench = Some((Instant::now(), 0)),
                "--table" => self.table_layer = Some(0),
                "--ndvi" => self.rs.compute_at_start = true,
                "--newlayer" => self.new_layer = Some(layers::NewLayerDlg::default()),
                "--servicios-web" => self.open_web_dialog(),
                "--tin" => self.tin_on = true,
                "--basemap" => {
                    let k = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let bm = self
                        .basemap
                        .get_or_insert_with(|| basemap::Basemap::new(ctx));
                    bm.on = true;
                    bm.loaded = true;
                    bm.provider = k;
                }
                "--run" => self.tools.autorun = true,
                "--select" => {
                    let v: Vec<f64> = it
                        .next()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    if v.len() == 4 {
                        let op = hipso_core::edit::SelOp {
                            mode: hipso_core::edit::Mode::New,
                            region: hipso_core::edit::Region::Plan(hipso_core::edit::rectangle(
                                [v[0], v[1]],
                                [v[2], v[3]],
                            )),
                            attr: hipso_core::edit::Attr::default(),
                        };
                        self.queue(editing::Cmd::AddOp(Box::new(op)));
                    }
                }
                "--delete" => self.queue(editing::Cmd::Delete),
                "--reclass" => {
                    let c = it.next().and_then(|v| v.parse().ok()).unwrap_or(7);
                    self.queue(editing::Cmd::Reclass(c));
                }
                "--save-edited" => {
                    self.ed.auto_save = true;
                    self.ed.want_save = true;
                }
                "--profile" => {
                    let v: Vec<f64> = it
                        .next()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    if v.len() == 5 {
                        self.profile = Some(ProfileBox {
                            a: [v[0], v[1]],
                            b: [v[2], v[3]],
                            width: v[4],
                        });
                        self.profile_width = v[4];
                    }
                }
                "--contours" => self.contours_on = true,
                "--action" => startup_actions.push(match it.next().as_deref() {
                    Some("terrain") => Action::Terrain,
                    Some("obia") => Action::Obia,
                    Some("align") => Action::Align,
                    Some("reproject") => Action::Reproject,
                    Some("rasterops") => Action::RasterOp(0),
                    Some("vector") => Action::VectorOp(0),
                    Some("change") => Action::Change,
                    Some("model") => Action::Model,
                    Some("corridor") => Action::Corridor,
                    Some("classes") => Action::Classes,
                    Some("about") => Action::About,
                    Some("manual") => Action::Manual,
                    Some("shortcuts") => Action::Shortcuts,
                    Some("settings") => Action::Settings,
                    Some("flows") => Action::Flows,
                    Some("flowrun") => Action::FlowRun,
                    // abre la pestaña de flujos con uno de los ejemplos, por su posición
                    Some(n) if n.starts_with("flow-example-") => {
                        Action::FlowExample(n["flow-example-".len()..].parse().unwrap_or(0))
                    }
                    Some("clitool") => Action::CliTool(0),
                    Some("clitool-near") => Action::CliTool(5),
                    Some("clitool-fields") => Action::CliTool(14),
                    Some("clitool-topology") => Action::CliTool(11),
                    _ => continue,
                }),
                "--obia" => {
                    self.ot.open = true;
                    self.ot.chm = it.next().map(PathBuf::from);
                    self.ot.autorun = true;
                    self.ot.classify = 3;
                    self.ot.k = 5;
                    self.ot.strata = true;
                    if let Some(p) = &self.ot.chm {
                        self.ot.out = p.with_file_name("objetos").display().to_string();
                    }
                }
                "--model" => {
                    let v = it.next().unwrap_or_default();
                    let v: Vec<&str> = v.split(',').collect();
                    if let [plots, field, response] = v[..] {
                        self.mo.preset(plots, field, response);
                    }
                }
                "--dump-ribbon" => {
                    // vuelca la cinta (pestañas, grupos, botones y su ayuda) para generar el manual
                    for (name, groups) in [
                        ("LiDAR", self.lidar_groups()),
                        ("Vectorial", self.vector_groups()),
                        ("Ráster", self.raster_groups()),
                        ("Flujos", self.flow_groups()),
                    ] {
                        println!("TAB\t{name}");
                        for g in &groups {
                            println!("GROUP\t{}", g.caption);
                            let line = |kind: &str, i: &ribbon::Item<Action>| {
                                let l = i.label.replace("/\n", "/").replace('\n', " ");
                                println!("{kind}\t{l}\t{}", tips::tip(i.label).unwrap_or(""));
                            };
                            for i in &g.big {
                                line("BIG", i);
                            }
                            for m in &g.menus {
                                println!("MENU\t{}\t", m.label.replace('\n', " "));
                                for i in &m.items {
                                    line("MENUITEM", i);
                                }
                            }
                            for c in &g.columns {
                                for i in c {
                                    line("SMALL", i);
                                }
                            }
                        }
                    }
                    std::process::exit(0);
                }
                // pulsa un botón de la cinta por su etiqueta, para comprobar su ventana
                "--button" => {
                    if let Some(n) = it.next() {
                        buttons.push(n);
                    }
                }
                "--expand" => EXPAND_ALL.store(true, std::sync::atomic::Ordering::Relaxed),
                "--hide-log" => self.hide_log = true,
                "--categorize" => self.auto_categorize = it.next(),
                "--dark" => {
                    self.dark = true;
                    self.theme_pending = false;
                }
                "--light" => {
                    self.dark = false;
                    self.theme_pending = false;
                }
                "--side-catalog" => self.side = Side::Catalog,
                "--side-info" => self.side = Side::Info,
                "--side-edit" => self.side = Side::Edit,
                "--side-sym" => self.side = Side::Symbology,
                "--rasters-over" => self.rasters_over = true,
                "--raster-style" => {
                    let v = it.next().unwrap_or_default();
                    let mut p = v.split(',');
                    let mode = match p.next() {
                        Some("relieve") => rs::GridMode::Hillshade,
                        Some("clasificar") => rs::GridMode::Classified,
                        Some("unicos") => rs::GridMode::Unique,
                        _ => rs::GridMode::Stretch,
                    };
                    let ramp = p.next().and_then(|r| r.parse().ok()).unwrap_or(5);
                    if let Ok(mut g) = RASTER_STYLE.lock() {
                        *g = Some((mode, ramp));
                    }
                }
                _ => files.push(PathBuf::from(a)),
            }
        }
        self.style.background = if self.dark {
            [18, 21, 26]
        } else {
            [230, 232, 235]
        };
        prefs::opened(&files);
        if let Some(code) = crs_for_all {
            for f in &files {
                self.crs_given.insert(f.clone(), code);
            }
        }
        for f in files {
            self.open_path(ctx, f);
        }
        if std::mem::take(&mut self.select_all_pending)
            && let Some(v) = self.active_vec_mut()
        {
            v.selected = (0..v.data.features.len()).collect();
        }
        for a in startup_actions {
            self.act(ctx, a);
        }
        if cli_run && let Some(k) = cli_pending {
            self.cli_tool_run(ctx, k);
        }
        if zona.is_some() {
            self.nav = Nav::Region;
            self.zona_pending = zona;
        }
        for name in buttons {
            let groups: Vec<ribbon::Group<Action>> = self.lidar_groups().into_iter().chain(self.vector_groups()).chain(self.raster_groups()).chain(self.flow_groups()).collect();
            let found = groups.iter().flat_map(|g| g.big.iter().chain(g.menus.iter().flat_map(|m| m.items.iter())).chain(g.columns.iter().flatten())).find(|i| i.label.replace('\n', " ") == name).map(|i| i.action);
            match found {
                Some(a) => self.act(ctx, a),
                None => self.log(format!("No hay ningún botón llamado «{name}»")),
            }
        }
        if self.rs.compute_at_start {
            self.rs.open = true;
            self.rs.layer = self
                .refs
                .iter()
                .position(|r| matches!(r.kind, RefKind::Image(_)))
                .unwrap_or(0);
            self.compute_index(ctx);
        }
    }

    fn open_path(&mut self, ctx: &egui::Context, p: PathBuf) {
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            project::EXT | project::LEGACY_EXT => self.open_project(ctx, &p),
            e if hipso_core::raster::is_raster_ext(e) => {
                if !self.add_raster(ctx, &p) {
                    self.log(format!("No se pudo abrir {}", p.display()));
                }
            }
            "shp" | "geojson" | "json" | "gpkg" | "kml" | "kmz" | "gml" | "gpx" | "fgb" | "dxf" | "parquet" | "geoparquet" => self.add_vector(&p),
            "csv" | "tsv" | "xlsx" => self.add_table(&p),
            "e57" => {
                if self.running.is_some() {
                    self.log("Hay otro proceso en marcha: espera a que termine para abrir el E57.");
                } else {
                    let out =
                        hipso_core::paths::unique(&hipso_core::paths::product(&p, "e57", "laz"));
                    let (src, dst) = (p.clone(), out.clone());
                    let task: tools::Task = Box::new(move || {
                        let r = hipso_core::e57::convert(&src, &dst, None)?;
                        Ok(hipso_core::e57::describe(&r, &dst))
                    });
                    self.log("El E57 no suele decir su sistema de coordenadas: asígnalo después con «Asignar proyección» si lo necesitas.");
                    self.start(
                        ctx,
                        Launch {
                            label: "Convertir E57 a LAZ".to_string(),
                            task,
                            show: vec![out.clone()],
                            outputs: vec![out],
                        },
                    );
                }
            }
            "splat" => self.add_splat(ctx, p),
            "ply" if hipso_core::splat::is_splat_ply(&p) => self.add_splat(ctx, p),
            "ply" => {
                if self.running.is_some() {
                    self.log("Hay otro proceso en marcha: espera a que termine para abrir el PLY.");
                } else {
                    let out =
                        hipso_core::paths::unique(&hipso_core::paths::product(&p, "ply", "laz"));
                    let (src, dst) = (p.clone(), out.clone());
                    let task: tools::Task = Box::new(move || {
                        let r = hipso_core::ply::convert(&src, &dst, None)?;
                        Ok(hipso_core::ply::describe(&r, &dst))
                    });
                    self.log("El PLY no dice su sistema de coordenadas: asígnalo después con «Asignar proyección» si lo necesitas.");
                    self.start(
                        ctx,
                        Launch {
                            label: "Convertir PLY a LAZ".to_string(),
                            task,
                            show: vec![out.clone()],
                            outputs: vec![out],
                        },
                    );
                }
            }
            _ if is_cloud(&p) => {
                if !self.clouds.contains(&p) {
                    self.clouds.push(p);
                }
                self.reload(ctx);
            }
            _ => self.fail(format!("Formato no admitido: {}", p.display())),
        }
    }

    /// Los grupos de la pestaña LiDAR: lo que muestra cada botón, si su ventana está abierta y lo
    /// que hace. Primero los botones grandes y luego columnas de hasta tres pequeños.
    fn lidar_groups(&self) -> Vec<ribbon::Group<Action>> {
        use ribbon::{Group, Item};
        let tool = |icon: &'static str, label: &'static str, id: ToolId| Item {
            icon,
            label,
            on: self.tools.open == Some(id),
            action: Action::Tool(id),
        };
        let other = |icon: &'static str, label: &'static str, on: bool, action: Action| Item {
            icon,
            label,
            on,
            action,
        };
        vec![
            Group {
                caption: "Preparar",
                icon: "@classify",
                big: vec![
                    tool("@classify", "Clasificar", ToolId::Classify),
                    tool("@crs", "Asignar\nproyección", ToolId::Crs),
                ],
                menus: vec![
                    ribbon::Menu {
                        icon: "@thin",
                        label: "Reducir y\nexportar",
                        items: vec![
                            tool("@clip", "Recortar con polígonos", ToolId::ClipPoly),
                            tool("@thin", "Adelgazar nube", ToolId::Thin),
                            tool("@dups", "Quitar duplicados", ToolId::Dups),
                            tool("@export", "Exportar puntos", ToolId::Export),
                        ],
                    },
                    ribbon::Menu {
                        icon: "@hag",
                        label: "Alturas\ny clases",
                        items: vec![
                            tool("@hag", "Alturas sobre suelo", ToolId::Hag),
                            tool("@propagate", "Propagar clase", ToolId::Propagate),
                            tool("@editlines", "Editar con capas", ToolId::EditLayers),
                        ],
                    },
                    ribbon::Menu {
                        icon: "@intensity",
                        label: "Color e\nintensidad",
                        items: vec![
                            tool("@colorize", "Colorear con imagen", ToolId::Colorize),
                            tool("@intensity", "Normalizar intensidad", ToolId::Intensity),
                            tool("@density", "Imagen de intensidad", ToolId::IntensityImage),
                        ],
                    },
                ],
                columns: vec![],
            },
            Group {
                caption: "Calidad",
                icon: "@compare",
                big: vec![
                    tool("@compare", "Comparar\nnubes", ToolId::Compare),
                    tool("@icp", "Ajustar\nnubes", ToolId::Fit),
                ],
                menus: vec![
                    ribbon::Menu {
                        icon: "@flightline",
                        label: "Pasadas y\ncobertura",
                        items: vec![
                            tool("@swath", "Entre pasadas", ToolId::Swath),
                            tool("@flightline", "Líneas de vuelo", ToolId::FlightLines),
                            tool("@vdensity", "Densidad de Voronoi", ToolId::VDensity),
                        ],
                    },
                    ribbon::Menu {
                        icon: "@merge",
                        label: "Unir y\nvalidar",
                        items: vec![
                            tool("@merge", "Unir nubes", ToolId::Merge),
                            other(
                                cli_tool_ui::TOOLS[15].1,
                                cli_tool_ui::TOOLS[15].3,
                                self.cli_tool_open(15),
                                Action::CliTool(15),
                            ),
                        ],
                    },
                ],
                columns: vec![],
            },
            Group {
                caption: "Superficies",
                icon: "@dtm",
                big: vec![
                    tool("@dtm", "MDT", ToolId::Dtm),
                    tool("@chm", "MDS / CHM", ToolId::Chm),
                    other(
                        "@change",
                        "Cambio de la\ncubierta vegetal",
                        self.ct.open,
                        Action::Change,
                    ),
                ],
                menus: vec![],
                columns: vec![],
            },
            Group {
                caption: "ALS",
                icon: "@metrics",
                big: vec![
                    tool("@plots", "Extraer\nmuestras", ToolId::Clip),
                    tool("@metrics", "Métricas\npor celda", ToolId::Metrics),
                ],
                menus: vec![ribbon::Menu {
                    icon: "@model",
                    label: "Modelos de\ntransición",
                    items: vec![
                        other("@model", "Modelos de transición", self.mo.open && !self.mo.compare, Action::Model),
                        other("@modelcompare", "Comparar modelos", self.mo.open && self.mo.compare, Action::ModelCompare),
                    ],
                }],
                columns: vec![
                    vec![
                        tool("@segment", "Segmentar con CHM", ToolId::Trees),
                        other(
                            cli_tool_ui::TOOLS[18].1,
                            cli_tool_ui::TOOLS[18].3,
                            self.cli_tool_open(18),
                            Action::CliTool(18),
                        ),
                        other(
                            cli_tool_ui::TOOLS[19].1,
                            cli_tool_ui::TOOLS[19].3,
                            self.cli_tool_open(19),
                            Action::CliTool(19),
                        ),
                    ],
                    vec![
                        other("@obia", "Análisis por objetos", self.ot.open, Action::Obia),
                        other(
                            cli_tool_ui::TOOLS[16].1,
                            cli_tool_ui::TOOLS[16].3,
                            self.cli_tool_open(16),
                            Action::CliTool(16),
                        ),
                        other(
                            cli_tool_ui::TOOLS[17].1,
                            cli_tool_ui::TOOLS[17].3,
                            self.cli_tool_open(17),
                            Action::CliTool(17),
                        ),
                    ],
                ],
            },
            Group {
                caption: "TLS",
                icon: "@tree",
                big: vec![
                    other(cli_tool_ui::TOOLS[46].1, cli_tool_ui::TOOLS[46].2, self.cli_tool_open(46), Action::CliTool(46)),
                    other(cli_tool_ui::TOOLS[47].1, cli_tool_ui::TOOLS[47].2, self.cli_tool_open(47), Action::CliTool(47)),
                    other(cli_tool_ui::TOOLS[48].1, cli_tool_ui::TOOLS[48].2, self.cli_tool_open(48), Action::CliTool(48)),
                ],
                menus: vec![],
                columns: vec![],
            },
            Group {
                caption: "Infraestructuras",
                icon: "@corridor",
                big: vec![
                    other(
                        "@corridor",
                        "Corredores\neléctricos",
                        self.co.open,
                        Action::Corridor,
                    ),
                ],
                menus: vec![],
                columns: vec![],
            },
        ]
    }

    /// Los grupos de la pestaña Vectorial: la geometría, las conversiones, las consultas, la tabla
    /// y los geoprocesos, cada herramienta con su propia ventana.
    fn vector_groups(&self) -> Vec<ribbon::Group<Action>> {
        use ribbon::{Group, Item};
        let cli_items = |list: &[usize]| -> Vec<Item<Action>> {
            list.iter()
                .map(|&k| Item {
                    icon: cli_tool_ui::TOOLS[k].1,
                    label: cli_tool_ui::TOOLS[k].3,
                    on: self.cli_tool_open(k),
                    action: Action::CliTool(k as u8),
                })
                .collect()
        };
        let tool = |k: usize| cli_items(&[k]).remove(0);
        let op = |o: vector_ui::Op| {
            let k = vector_ui::Op::ALL.iter().position(|x| *x == o).unwrap_or(0);
            Item {
                icon: o.icon(),
                label: o.label(),
                on: self.vt.get(k).is_some_and(|t| t.open),
                action: Action::VectorOp(k as u8),
            }
        };
        let sql = |tab: sqlwin::Tab, icon: &'static str, label: &'static str, n: u8| Item {
            icon,
            label,
            on: self.sqlwin.open && self.sqlwin.tab == tab,
            action: Action::Sql(n),
        };
        use vector_ui::Op;
        // el botón grande lleva el rótulo de dos líneas, que ocupa menos ancho de cinta
        let big = |mut i: Item<Action>, label: &'static str| {
            i.label = label;
            i
        };
        let tool_big = |k: usize| big(tool(k), cli_tool_ui::TOOLS[k].2);
        // cada grupo deja como botones grandes lo más usual y reúne el resto en menús por lo que
        // hacen
        vec![
            Group {
                caption: "Geometría",
                icon: "@geometry",
                big: vec![big(op(Op::Repair), "Reparar\ngeometrías"), tool_big(12)],
                menus: vec![
                    ribbon::Menu {
                        icon: "@validate",
                        label: "Comprobar\ny reparar",
                        items: vec![op(Op::Validate), tool(11)],
                    },
                    ribbon::Menu {
                        icon: "@smooth",
                        label: "Modificar\nla forma",
                        items: cli_items(&[30, 13, 29, 27, 4, 33]),
                    },
                    ribbon::Menu {
                        icon: "@bounding",
                        label: "Medir y\nenvolver",
                        items: cli_items(&[21, 24, 36]),
                    },
                    ribbon::Menu {
                        icon: "@grid",
                        label: "Crear\nelementos",
                        items: cli_items(&[22, 23, 31, 32]),
                    },
                ],
                columns: vec![],
            },
            Group {
                caption: "Conversión",
                icon: "@poly2line",
                // también dividir por campo (índice 3), que convierte una capa en una por valor
                big: vec![tool_big(25), tool_big(26), tool_big(3)],
                menus: vec![ribbon::Menu {
                    icon: "@vertices",
                    label: "A puntos y\npolígonos",
                    items: cli_items(&[28, 34, 35]),
                }],
                columns: vec![],
            },
            Group {
                caption: "Tabla",
                icon: "@table",
                big: vec![
                    Item {
                        icon: "@table",
                        label: "Tabla de\natributos",
                        on: self.table_layer.is_some(),
                        action: Action::LayerTable,
                    },
                    tool_big(1),
                    sql(sqlwin::Tab::Sql, "@sql", "Consultas", 0),
                    tool_big(14),
                    // las relaciones de uno a muchos sirven en las expresiones de la tabla
                    sql(sqlwin::Tab::Links, "@links", "Relaciones", 3),
                ],
                menus: vec![],
                columns: vec![],
            },
            Group {
                caption: "Geoprocesos",
                icon: "@zonal",
                big: vec![op(Op::Buffer)],
                menus: vec![
                    // lo que un ráster dice de los elementos de una capa: sus estadísticos por
                    // polígono o su valor bajo cada elemento (índice 0)
                    ribbon::Menu {
                        icon: "@zonal",
                        label: "Estadística\nzonal",
                        items: vec![op(Op::Zonal), tool(0)],
                    },
                    ribbon::Menu {
                        icon: "@union",
                        label: "Superponer",
                        items: vec![op(Op::Union), op(Op::Intersect), op(Op::Difference), op(Op::SymDifference)],
                    },
                    ribbon::Menu {
                        icon: "@merge",
                        label: "Combinar y\nunir",
                        // disolver, combinar capas, unir por localización y cercanía (2 y 5)
                        items: vec![op(Op::Dissolve), tool(2), op(Op::SpatialJoin), tool(5)],
                    },
                    ribbon::Menu {
                        icon: "@centroid",
                        label: "Derivar",
                        items: vec![op(Op::Centroids), op(Op::PointOnSurface), op(Op::Voronoi), tool(45)],
                    },
                ],
                columns: vec![],
            },
        ]
    }

    /// Los grupos de la pestaña Ráster: las operaciones sobre imágenes y los geoprocesos sobre
    /// rásteres.
    fn flow_groups(&self) -> Vec<ribbon::Group<Action>> {
        use ribbon::{Group, Item};
        let running = self.flow_running();
        let (can_undo, can_redo) = self.flow_can_undo();
        let _ = (can_undo, can_redo);
        vec![
            Group {
                caption: "Flujo",
                icon: "@flow",
                big: vec![
                    Item { icon: "@add", label: "Nuevo\nflujo", on: false, action: Action::FlowNew },
                    Item { icon: "@open", label: "Abrir\nflujo", on: false, action: Action::FlowOpen },
                    Item { icon: "@save", label: "Guardar\nflujo", on: false, action: Action::FlowSave },
                ],
                menus: vec![ribbon::Menu {
                    icon: "@flow",
                    label: "Ejemplos",
                    items: flow_ui::EXAMPLES
                        .iter()
                        .enumerate()
                        .map(|(k, (name, _))| Item { icon: "@flow", label: name, on: false, action: Action::FlowExample(k as u8) })
                        .collect(),
                }],
                columns: vec![vec![Item {
                    icon: "@export",
                    label: "Guardar flujo como…",
                    on: false,
                    action: Action::FlowSaveAs,
                }]],
            },
            Group {
                caption: "Ejecución",
                icon: "@run",
                big: vec![
                    Item { icon: "@run", label: "Ejecutar", on: running, action: Action::FlowRun },
                    Item { icon: "@stop", label: "Cancelar", on: false, action: Action::FlowCancel },
                ],
                menus: vec![],
                columns: vec![],
            },
            Group {
                caption: "Edición",
                icon: "@copy",
                big: vec![],
                menus: vec![],
                columns: vec![vec![
                    Item { icon: "@undo", label: "Deshacer", on: false, action: Action::FlowUndo },
                    Item { icon: "@redo", label: "Rehacer", on: false, action: Action::FlowRedo },
                    Item { icon: "@copy", label: "Duplicar", on: false, action: Action::FlowDuplicate },
                ], vec![Item { icon: "@trash", label: "Quitar nodos", on: false, action: Action::FlowDelete }]],
            },
            Group {
                caption: "Vista",
                icon: "@arrange",
                big: vec![
                    Item { icon: "@arrange", label: "Ordenar", on: false, action: Action::FlowArrange },
                    Item { icon: "@full", label: "Encuadrar", on: false, action: Action::FlowFit },
                ],
                menus: vec![],
                columns: vec![],
            },
        ]
    }

    fn raster_groups(&self) -> Vec<ribbon::Group<Action>> {
        use ribbon::{Group, Item};
        let ml_item = |k: usize| Item {
            icon: cli_tool_ui::TOOLS[k].1,
            label: cli_tool_ui::TOOLS[k].2,
            on: self.cli_tool_open(k),
            action: Action::CliTool(k as u8),
        };
        vec![
            Group {
                caption: "Imagen",
                icon: "@rs",
                big: vec![
                    Item { icon: "@rs", label: "Composición\nde bandas", on: false, action: Action::ImageTool(0) },
                    Item { icon: "@bands", label: "Índices\nespectrales", on: self.rs.open, action: Action::ImageTool(1) },
                    Item { icon: "@mosaic", label: "Mosaico", on: self.rt.open == Some(1), action: Action::RasterTool(1) },
                ],
                menus: vec![],
                columns: vec![vec![
                    Item { icon: "@stack", label: "Crear multibanda", on: self.rt.open == Some(0), action: Action::RasterTool(0) },
                    Item { icon: "@vrt", label: "Mosaico virtual", on: self.rt.open == Some(2), action: Action::RasterTool(2) },
                    Item { icon: "@alignrs", label: "Igualar rásteres", on: self.at.open, action: Action::Align },
                ]],
            },
            Group {
                caption: "Geoprocesos",
                icon: "@reproject",
                big: vec![
                    Item { icon: "@reproject", label: "Reproyectar", on: self.rp.open, action: Action::Reproject },
                    Item { icon: rasterops_ui::Op::Calc.icon(), label: "Calculadora", on: self.ro.get(4).is_some_and(|t| t.open), action: Action::RasterOp(4) },
                    Item { icon: rasterops_ui::Op::Clip.icon(), label: "Cortar por\nmáscara", on: self.ro.get(6).is_some_and(|t| t.open), action: Action::RasterOp(6) },
                ],
                menus: {
                    let op = |k: usize| {
                        let o = rasterops_ui::Op::ALL[k];
                        Item { icon: o.icon(), label: o.label(), on: self.ro.get(k).is_some_and(|t| t.open), action: Action::RasterOp(k as u8) }
                    };
                    let cli = |k: usize| Item {
                        icon: cli_tool_ui::TOOLS[k].1,
                        label: cli_tool_ui::TOOLS[k].3,
                        on: self.cli_tool_open(k),
                        action: Action::CliTool(k as u8),
                    };
                    // reclasificar, tamizar, rellenar huecos y filtro focal: lo que edita los valores
                    // o las clases; vectorizar y rasterizar: el paso entre ráster y capa; proximidad y
                    // tabular áreas: lo que mide
                    vec![
                        ribbon::Menu {
                            icon: "@reclass",
                            label: "Clases y\nlimpieza",
                            items: vec![op(5), op(0), op(2), cli(8)],
                        },
                        ribbon::Menu {
                            icon: "@vectorize",
                            label: "Convertir",
                            items: vec![op(3), cli(7)],
                        },
                        ribbon::Menu {
                            icon: "@proximity",
                            label: "Medir",
                            items: vec![op(1), cli(10), cli(44)],
                        },
                    ]
                },
                columns: vec![],
            },
            Group {
                caption: "Análisis del terreno",
                icon: "@terrain",
                big: vec![],
                // los productos de `Product::ALL` que reúne cada menú, por su índice: relieve
                // (pendiente, orientación, sombreado, aperturas y factor de visión del cielo),
                // forma del terreno, hidrología y visibilidad
                menus: [
                    ("@terrain_relief", "Relieve", vec![0, 1, 2, 16, 17, 18]),
                    ("@terrain_form", "Forma del\nterreno", (3..9).collect::<Vec<usize>>()),
                    ("@terrain_hydro", "Hidrología", (9..16).collect::<Vec<usize>>()),
                    ("@terrain_view", "Visibilidad\ny rutas", vec![19]),
                ]
                .into_iter()
                .map(|(icon, label, range)| {
                    let mut items: Vec<Item<Action>> = range
                        .into_iter()
                        .map(|k| Item {
                            icon: [
                                "@t_slope", "@t_aspect", "@t_hillshade", "@t_plancurv",
                                "@t_profcurv", "@t_curv", "@t_rough", "@t_tri", "@t_tpi",
                                "@t_filldepth", "@t_flowacc", "@t_wetness", "@t_streams",
                                "@t_subbasins", "@t_breach", "@t_hand", "@t_openpos",
                                "@t_openneg", "@t_svf", "@t_viewshed",
                            ][k],
                            label: hipso_core::terrain::Product::ALL[k].name(),
                            on: self.tt[k].open,
                            action: Action::TerrainProduct(k as u8),
                        })
                        .collect();
                    if icon == "@terrain_hydro" {
                        items.push(Item {
                            icon: "@t_ponds",
                            label: "Zonas encharcadas",
                            on: self.pt.open,
                            action: Action::Ponds,
                        });
                        items.push(Item {
                            icon: "@flood",
                            label: "Inundación",
                            on: self.fl.open,
                            action: Action::Flood,
                        });
                    }
                    if icon == "@terrain_form" {
                        items.push(Item {
                            icon: "@ridge",
                            label: "Crestas y drenaje",
                            on: self.ln.open,
                            action: Action::Lines,
                        });
                        items.push(Item {
                            icon: cli_tool_ui::TOOLS[20].1,
                            label: cli_tool_ui::TOOLS[20].3,
                            on: self.cli_tool_open(20),
                            action: Action::CliTool(20),
                        });
                    }
                    if icon == "@terrain_view" {
                        items.push(Item {
                            icon: "@leastcost",
                            label: "Ruta de menor coste",
                            on: self.rt_route.open,
                            action: Action::Route,
                        });
                    }
                    ribbon::Menu { icon, label, items }
                })
                .chain(std::iter::once(ribbon::Menu {
                    icon: "@terrain_sun",
                    label: "Sol y\nviento",
                    items: [37, 38, 39]
                        .into_iter()
                        .map(|k| Item {
                            icon: cli_tool_ui::TOOLS[k].1,
                            label: cli_tool_ui::TOOLS[k].3,
                            on: self.cli_tool_open(k),
                            action: Action::CliTool(k as u8),
                        })
                        .collect(),
                }))
                .chain(std::iter::once(ribbon::Menu {
                    icon: "@volume",
                    label: "Volúmenes",
                    items: vec![
                        Item {
                            icon: "@volume",
                            label: "Volumen sobre MDT",
                            on: self.tools.open == Some(ToolId::Volume),
                            action: Action::Tool(ToolId::Volume),
                        },
                        Item {
                            icon: "@pile",
                            label: "Cubicación de pilas",
                            on: self.pl.open,
                            action: Action::Piles,
                        },
                        Item {
                            icon: "@cutfill",
                            label: "Desmonte y terraplén",
                            on: self.cf.open,
                            action: Action::CutFill,
                        },
                    ],
                }))
                .collect(),
                columns: vec![],
            },
            Group {
                caption: "Aprendizaje automático",
                icon: "@mltrain",
                big: vec![ml_item(40), ml_item(41), ml_item(42), ml_item(43)],
                menus: vec![],
                columns: vec![],
            },
        ]
    }

    /// Abre lo que se eligió o se soltó: las nubes se añaden juntas (una carga), el resto una a una
    /// como capas.
    fn open_files(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        prefs::opened(&files);
        let mut clouds = false;
        for f in files {
            if project::is_project(&f) {
                self.open_project(ctx, &f);
            } else if is_cloud(&f) {
                // la nube que se abre queda encima en la lista, y donde se solapa con otras
                // prevalece (véase `Style::shadows`)
                if !self.clouds.contains(&f) {
                    self.clouds.insert(0, f);
                    self.style.files.insert_front();
                }
                clouds = true;
            } else {
                self.open_path(ctx, f);
            }
        }
        if clouds {
            self.reload(ctx);
        }
    }

    fn reload(&mut self, ctx: &egui::Context) {
        let files = self.clouds.clone();
        // mientras se lee la lista nueva el mapa sigue dibujando la nube cargada; si esa nube ya
        // no está en la lista (se cerró o se cambió por otra), sería una nube que no es de nadie
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()))
            .collect();
        if self.store.as_ref().is_some_and(|s| s.files.iter().any(|f| !names.contains(f))) {
            self.store = None;
            self.ed.session = None;
            self.rev += 1;
        }
        hipso_core::progress::reset();
        self.last_progress_log = Instant::now();
        let max = (self.max_points_m * 1e6) as usize;
        // las nubes en otro sistema que la primera se convierten mientras se cargan
        let (target, other) = hipso_core::reproject::clouds_in_other_system(&files);
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| {
                let moved = hipso_core::reproject::project_clouds(&files);
                if moved.files.is_empty() {
                    return Err(hipso_core::Error::Param(moved.notes.join("\n")));
                }
                // una nube que tiene su copia COPC en la caché se lee de ella: la muestra sale de
                // los primeros niveles del octree, sin descomprimir todo el archivo
                let read: Vec<PathBuf> = moved
                    .files
                    .iter()
                    .map(|p| hipso_core::copc_cache::find(p).unwrap_or_else(|| p.clone()))
                    .collect();
                view::load_from(&moved.files, &read, max).map(|store| CloudLoad {
                    store,
                    files: moved.files,
                    notes: moved.notes,
                })
            })
            .unwrap_or_else(|_| Err(hipso_core::Error::Format("error interno al leer".into())))
            .map_err(|e| {
                let cancelled = matches!(e, hipso_core::Error::Cancelled);
                CloudError {
                    message: e.to_string(),
                    cancelled,
                    bad: if cancelled {
                        Vec::new()
                    } else {
                        unreadable_clouds(&files)
                    },
                }
            });
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.loading = Some((rx, Instant::now()));
        self.log(format!("Cargando {} archivo(s)…", self.clouds.len()));
        if let (Some(t), true) = (target, other > 0) {
            self.log(format!(
                "{other} nube(s) están en un sistema distinto del de la primera ({}): se pasan a él al cargar, y eso tarda más. La copia convertida queda guardada junto a la original y la próxima vez se carga sin convertir.",
                hipso_core::crs::name(t)
            ));
        }
        self.run_info(ctx);
    }

    /// Saca de la lista las nubes que no se pueden leer. Todas se cargan juntas, así que una sola
    /// que se quede haría fallar también las que se abran después.
    fn load_failed(&mut self, ctx: &egui::Context, error: CloudError) {
        if error.cancelled {
            self.log(format!("Error al cargar: {}", error.message));
            return;
        }
        let mut removed = false;
        for (p, why) in &error.bad {
            if let Some(k) = self.clouds.iter().position(|c| c == p) {
                self.clouds.remove(k);
                self.style.files.remove(k);
                self.cloud_order.retain(|c| c != p);
                removed = true;
                let name = p.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.fail(format!("No se añade «{name}»: {why}"));
            }
        }
        if !removed {
            self.fail(format!("Error al cargar: {}", error.message));
            return;
        }
        let loaded = self.store.as_ref().map_or(0, |s| s.files.len());
        if self.clouds.len() > loaded {
            self.reload(ctx);
        }
    }

    /// El informe de la pestaña Información: las nubes y luego las demás capas.
    fn info_full(&mut self) -> String {
        let layers = self.layers_report();
        match (self.info_text.is_empty(), layers.is_empty()) {
            (_, true) => self.info_text.clone(),
            (true, false) => layers,
            (false, false) => format!("{}\n\n{layers}", self.info_text),
        }
    }

    fn run_info(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = self
            .clouds
            .iter()
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"))
            })
            .cloned()
            .collect();
        if files.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| jobs::info(&files))
                .map_err(|_| "error interno".to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.info_run = Some(rx);
        self.info_text = "Analizando los datos…".into();
    }

    /// Una rejilla como capa ráster, coloreada entre sus percentiles 2 y 98.
    fn add_grid(&mut self, ctx: &egui::Context, name: String, path: PathBuf, g: Grid) {
        // cada celda se ve con su tamaño mientras la rejilla quepa en una textura
        let side = ctx.input(|i| i.max_texture_side).clamp(4096, 8192);
        let (shown, full) = match thinned(&g, side) {
            Some(shown) => (shown, Some(Arc::new(g))),
            None => (g, None),
        };
        let mut style = rs::GridStyle::new(&shown);
        if let Ok(g) = RASTER_STYLE.lock()
            && let Some((mode, ramp)) = *g
        {
            style.mode = mode;
            style.ramp = ramp;
        }
        // un ráster de clases (con su tabla de nombres al lado) se ve por valores únicos
        let names = rs::value_names(&path);
        let chosen = RASTER_STYLE.lock().is_ok_and(|g| g.is_some());
        if style.mode == rs::GridMode::Unique || (!chosen && !names.is_empty()) {
            style.mode = rs::GridMode::Unique;
            style.ramp = symbology::CATEGORICAL;
            style.collect_uniques(&shown, &names);
        }
        let tex = to_texture(
            ctx,
            &format!("ref-{}", path.display()),
            &rs::render_grid(&shown, &style),
            GRID_TEXTURE,
        );
        self.remove_paths(&path);
        let detail = format!("{} × {} celdas de {:.2} m", shown.cols, shown.rows, shown.cell);
        let added = name.clone();
        let k = self.add_ref(
            RefLayer {
                name,
                path,
                kind: RefKind::Raster {
                    grid: shown,
                    tex,
                    style,
                    full,
                },
                visible: true,
                opacity: 1.0,
            },
            true,
        );
        self.sel_layer = Some(k);
        self.announce(added, detail, raster_actions(), false);
        if self.store.is_none() && !self.hold_view {
            self.plan_fit = true;
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // los resultados de una herramienta ya están todos cargados
        if self.hold_view && self.img_jobs.is_empty() && self.loading.is_none() {
            self.hold_view = false;
        }
        self.poll_images(ctx);
        self.poll_splats(ctx);
        // cada medio minuto el registro dice cuánto lleva el trabajo y cuánto le queda
        if self.last_progress_log.elapsed() >= Duration::from_secs(30) {
            let started = self
                .running
                .as_ref()
                .map(|r| (r.label.clone(), r.started))
                .or_else(|| {
                    self.loading
                        .as_ref()
                        .map(|(_, st)| ("Cargando".to_string(), *st))
                });
            if let Some((label, st)) = started {
                self.last_progress_log = Instant::now();
                if let Some(p) = progress_text(st) {
                    self.log(format!("{label}: {p}"));
                }
            }
        }
        if let Some((rx, started)) = &self.loading
            && let Ok(r) = rx.try_recv()
        {
            let secs = started.elapsed().as_secs_f64();
            self.loading = None;
            match r {
                Ok(CloudLoad {
                    store: s,
                    files,
                    notes,
                }) => {
                    for n in notes {
                        self.log(n);
                    }
                    self.clouds = files;
                    self.detail_src.clear();
                    self.prof_data = None;
                    self.prof_job = None;
                    self.prof_failed = None;
                    self.tex_prof = None;
                    self.cache_job = None;
                    self.start_cache(ctx, s.stride > 1);
                    self.detail = None;
                    self.detail_job = None;
                    self.detail3 = None;
                    self.detail3_job = None;
                    // las capas abiertas antes siguen el sistema de la primera capa: si la nube
                    // está en otro, se vuelven a cargar en el de la nube
                    if let Some(w) = self.work_crs.take()
                        && let Some(c) = self.project_crs()
                        && hipso_core::crs::relation(c, w) == hipso_core::crs::Relation::Different
                    {
                        for q in self.refs.iter().map(|r| r.path.clone()).collect::<Vec<_>>() {
                            if !self.pending_conform.contains(&q) {
                                self.pending_conform.push(q);
                            }
                        }
                    }
                    self.conform_to_undeclared_cloud(s.bounds);
                    // las capas que se abrieron antes que la nube se llevan ahora a su sistema
                    for q in std::mem::take(&mut self.pending_conform) {
                        self.conform_layer(ctx, q);
                    }
                    let n = s.len();
                    self.log(format!(
                        "{} puntos en pantalla de {} (1 de cada {}) en {secs:.1} s",
                        n, s.total, s.stride
                    ));
                    self.class_counts = [0; 256];
                    for c in &s.class {
                        self.class_counts[usize::from(*c)] += 1;
                    }
                    let mut st = Style::fit(&s);
                    st.color_by = if let Some(c) = self.project_color.take().or(self.forced_color) {
                        c
                    } else if !s.rgb.iter().any(|c| *c != [0, 0, 0]) {
                        self.style.color_by
                    } else {
                        ColorBy::Rgb
                    };
                    st.files = self.forced_files.unwrap_or(st.files);
                    st.point_size = self.style.point_size;
                    st.dot_scale = self.style.dot_scale;
                    st.classes = self.style.classes;
                    st.returns = self.style.returns;
                    st.class_colors = self.style.class_colors;
                    st.background = self.style.background;
                    st.edl = self.style.edl;
                    st.max_dot3 = self.style.max_dot3;
                    st.round_dots = self.style.round_dots;
                    self.style = st;
                    // la vista se queda donde está al cargar resultados, salvo que no caiga sobre
                    // las nubes nuevas (una copia en otro sistema de coordenadas, por ejemplo)
                    let [x, y, _] = self.orbit.target;
                    let b = s.bounds;
                    if !(self.hold_view && x >= b[0] && x <= b[3] && y >= b[1] && y <= b[4]
                        || self.hold_view && self.plan_overlaps(b))
                    {
                        self.plan_fit = true;
                        self.orbit = Orbit {
                            yaw: self.orbit.yaw,
                            pitch: self.orbit.pitch,
                            exaggeration: self.orbit.exaggeration,
                            ..Orbit::fit_scene(&s)
                        };
                        if let Some(d) = self.dist3d {
                            self.orbit.dist = d;
                        }
                    }
                    self.tin = None;
                    self.clear_query();
                    let old = std::mem::take(&mut self.ed);
                    let hist_open = old.hist.open;
                    self.ed = editing::Editing {
                        cmds: old.cmds,
                        want_save: old.want_save,
                        auto_save: old.auto_save,
                        mode: old.mode,
                        class: old.class,
                        ..editing::Editing::default()
                    };
                    // las marcas pertenecen a la nube en la que se hicieron; la ventana sigue
                    // abierta
                    self.ed.hist.open = hist_open;
                    self.ed.session = Some(hipso_core::edit::Session::new(&s));
                    self.open_edit_session();
                    self.store = Some(Arc::new(s));
                    self.rev += 1;
                }
                Err(e) => self.load_failed(ctx, e),
            }
        }
        if let Some(rx) = &self.info_run
            && let Ok(r) = rx.try_recv()
        {
            self.info_run = None;
            self.info_text = r.unwrap_or_else(|e| format!("Error: {e}"));
        }
        if let Some(run) = &self.running
            && let Ok(result) = run.rx.try_recv()
        {
            let secs = run.started.elapsed().as_secs_f64();
            let (label, show) = (run.label.clone(), run.show.clone());
            let since = run.since;
            let (outputs, pre) = (run.outputs.clone(), run.pre.clone());
            self.running = None;
            // la parada es una señal global: si no se retira aquí, las lecturas del visor nacen
            // canceladas y se reintentan sin fin
            hipso_core::reset_cancel();
            let swap = self.swap_clouds.take();
            if let Some((olds, was)) = swap
                && result.is_ok()
            {
                // las copias entran en lugar de las nubes que reproyectan
                for o in olds {
                    if let Some(k) = self.clouds.iter().position(|c| *c == o) {
                        self.drop_cloud(k);
                    }
                }
                self.work_crs = was;
            }
            if let Some((n, toggled)) = self.ed.saving.take()
                && result.is_ok()
            {
                self.ed.saved = n;
                self.ed.toggled = toggled;
            }
            match result {
                Ok(summary) => {
                    self.log(format!("{label}: {summary}\nhecho en {secs:.2} s"));
                    self.finish_results(ctx, &show, &outputs, since);
                }
                Err(e) => {
                    if e.contains("cancelado") {
                        let mut removed = 0;
                        for o in &outputs {
                            for f in tools::related(o) {
                                if f.exists()
                                    && !pre.contains(&f)
                                    && std::fs::remove_file(&f).is_ok()
                                {
                                    removed += 1;
                                }
                            }
                        }
                        self.log(format!(
                            "{label}: detenido. Se borraron {removed} archivos parciales."
                        ));
                    } else {
                        self.log(format!("{label}: error: {e}"));
                    }
                }
            }
        }
    }

    /// Si lo que enseña la planta toca la extensión `b` (la de unas nubes).
    fn plan_overlaps(&self, b: [f64; 6]) -> bool {
        let (w, h) = self.plan_px;
        let (lo, hi) = (
            self.plan.to_map(0.0, h as f64, w, h),
            self.plan.to_map(w as f64, 0.0, w, h),
        );
        w > 0 && lo.0 <= b[3] && hi.0 >= b[0] && lo.1 <= b[4] && hi.1 >= b[1]
    }

    fn plan_state(&self) -> [f64; 3] {
        [self.plan.cx, self.plan.cy, self.plan.scale]
    }

    /// Lleva la cámara 3D a lo que muestra la planta, si esta se ha movido. Solo cuenta la parte
    /// que cae sobre la nube: con un ráster enorme la planta puede alejarse tanto que la nube se
    /// quedaría en un punto.
    fn orbit_to_plan(&mut self) {
        let (w, h) = self.plan_px;
        if w == 0 || self.plan_3d == Some(self.plan_state()) {
            return;
        }
        if let Some(s) = self.store.clone() {
            if !self.plan_overlaps(s.bounds) {
                return;
            }
            let (lo, hi) = (
                self.plan.to_map(0.0, h as f64, w, h),
                self.plan.to_map(w as f64, 0.0, w, h),
            );
            let b = s.bounds;
            let area = [lo.0.max(b[0]), lo.1.max(b[1]), hi.0.min(b[3]), hi.1.min(b[4])];
            self.orbit = self.orbit.fit_area(&s, area);
        } else {
            self.orbit.target[0] = self.plan.cx;
            self.orbit.target[1] = self.plan.cy;
            let diag = (w as f64).hypot(h as f64);
            self.orbit.dist = (1.2 * diag / self.plan.scale.max(1e-9)).max(1.0);
        }
        self.plan_3d = Some(self.plan_state());
        self.touch();
    }

    /// Con solo la vista 3D no hay planta en la que ver un zoom: lo recibe la cámara.
    fn follow_zoom_3d(&mut self) {
        // sin referencia (un proyecto recién abierto) manda la cámara que traiga
        if self.plan_3d.is_none() {
            self.plan_3d = Some(self.plan_state());
        }
        self.orbit_to_plan();
    }

    /// La extensión completa en el 3D.
    fn fit_scene_3d(&mut self) {
        if self.layout != Layout::View3d {
            return;
        }
        if let Some(s) = &self.store {
            self.orbit = Orbit {
                yaw: self.orbit.yaw,
                pitch: self.orbit.pitch,
                exaggeration: self.orbit.exaggeration,
                ..Orbit::fit_scene(s)
            };
            self.touch();
        }
    }

    /// Carga lo que hizo un trabajo, de modo que un resultado nunca queda en el disco sin verse:
    /// los archivos que la herramienta pidió mostrar y todo ráster, capa vectorial o nube entre sus
    /// salidas. El primer resultado queda el primero en la lista de capas (dibujado encima y
    /// seleccionado); una nube resultado va la primera en la lista de nubes.
    /// Qué se abre de lo que ha escrito un proceso, según el ajuste *Resultados de los procesos*.
    fn finish_results(
        &mut self,
        ctx: &egui::Context,
        show: &[PathBuf],
        outputs: &[PathBuf],
        since: std::time::SystemTime,
    ) {
        let files = result_files(show, outputs, since);
        if files.is_empty() {
            return;
        }
        match prefs::result_load() {
            prefs::ResultLoad::All => {
                let now: Vec<PathBuf> = files.into_iter().filter(|f| !is_on_demand(f)).collect();
                self.load_results(ctx, now);
            }
            prefs::ResultLoad::Choose => {
                self.pending_results = Some(
                    files
                        .into_iter()
                        .map(|f| {
                            let on = !is_on_demand(&f);
                            (f, on)
                        })
                        .collect(),
                );
            }
            prefs::ResultLoad::Nothing => {
                self.log(format!(
                    "{} archivos sin abrir en el mapa (están en disco); cambia este comportamiento en Ajustes, Resultados de los procesos.",
                    files.len()
                ));
            }
        }
    }

    /// La ventana que deja elegir qué resultados se abren en el mapa.
    fn results_window(&mut self, ctx: &egui::Context) {
        let Some(list) = self.pending_results.as_mut() else {
            return;
        };
        let mut answer = None;
        egui::Window::new("Resultados del proceso")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Elige qué archivos se abren en el mapa:");
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (f, on) in list.iter_mut() {
                        let name = f.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                        ui.checkbox(on, name).on_hover_text(f.display().to_string());
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Abrir los marcados").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No abrir ninguno").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let Some(open) = answer
            && let Some(list) = self.pending_results.take()
        {
            if open {
                let files: Vec<PathBuf> = list.into_iter().filter(|(_, on)| *on).map(|(f, _)| f).collect();
                self.load_results(ctx, files);
            }
        }
    }

    fn load_results(&mut self, ctx: &egui::Context, list: Vec<PathBuf>) {
        const MAX_CLOUDS: usize = 8;
        // sobre un mapa vacío sí se encuadra lo que llega
        self.hold_view = self.store.is_some() || !self.refs.is_empty();
        self.added = None;
        let ext = |p: &Path| {
            p.extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (clouds, layers): (Vec<PathBuf>, Vec<PathBuf>) =
            list.into_iter().partition(|f| is_cloud(f));
        for f in layers.into_iter().rev() {
            // un GeoPackage que sale de un proceso se abre entero: preguntar por sus tablas, y más
            // con varias hojas, dejaría fuera las que el usuario no vio
            if ext(&f) == "gpkg" {
                self.add_vector_all_tables(&f);
            } else {
                self.open_path(ctx, f);
            }
        }
        if clouds.is_empty() {
            return;
        }
        if clouds.len() > MAX_CLOUDS {
            let msg = format!(
                "El proceso ha dado {} nubes. Se han cargado las {MAX_CLOUDS} primeras en el visor; el resto está en disco, junto a las originales, y puedes abrirlas con Abrir o Añadir.",
                clouds.len()
            );
            self.log(msg.clone());
            self.notice = Some(msg);
        }
        for f in clouds.into_iter().take(MAX_CLOUDS).rev() {
            if self.clouds.contains(&f) {
                continue;
            }
            self.clouds.insert(0, f);
            // los bits de visibilidad siguen la lista: la nueva primera nube está activada
            self.style.files.insert_front();
            let f = &self.clouds[0];
            let name = f.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let detail = f.display().to_string();
            self.announce(name, detail, vec![("Zoom a todo", Action::ZoomFull)], true);
        }
        self.reload(ctx);
    }

    /// Saca la nube `k` de los puntos cargados sin volver a leer las demás. Falso cuando los puntos
    /// no se corresponden uno a uno con las nubes (entonces quien llama recarga).
    fn drop_cloud_in_memory(&mut self, ctx: &egui::Context, k: usize) -> bool {
        if self.loading.is_some() {
            return false;
        }
        let Some(s) = self
            .store
            .as_ref()
            .filter(|s| s.files.len() == self.clouds.len())
        else {
            return false;
        };
        let Some(s) = s.without_file(k) else {
            return false;
        };
        self.drop_cloud(k);
        // el detalle (copias COPC, lectura por vista, ventanas) era de las nubes de antes: con la
        // quitada seguiría dibujándose, sin su atributo treeID y con los números de archivo
        // desplazados
        self.detail_src.clear();
        self.cache_job = None;
        self.detail = None;
        self.detail_job = None;
        self.detail3 = None;
        self.detail3_job = None;
        self.start_cache(ctx, s.stride > 1);
        self.class_counts = [0; 256];
        for c in &s.class {
            self.class_counts[usize::from(*c)] += 1;
        }
        self.ed.draft.clear();
        self.ed.pdraft.clear();
        self.ed.session = Some(hipso_core::edit::Session::new(&s));
        // la sesión empieza de cero sobre las nubes que quedan: sin foco y con su propio archivo de
        // sesión
        self.ed.focus = None;
        self.ed.ops.clear();
        self.open_edit_session();
        self.tin = None;
        self.clear_query();
        self.profile = None;
        self.store = Some(Arc::new(s));
        self.rev += 1;
        self.run_info(ctx);
        true
    }

    /// Quita la nube de la posición `k` de la lista, conservando los bits de visibilidad de las
    /// demás.
    fn drop_cloud(&mut self, k: usize) {
        let gone = self.clouds.remove(k);
        self.cloud_order.retain(|p| *p != gone);
        self.style.files.remove(k);
    }

    fn start(&mut self, ctx: &egui::Context, l: Launch) {
        hipso_core::reset_cancel();
        hipso_core::progress::reset();
        self.last_progress_log = Instant::now();
        let (tx, rx) = channel();
        let c = ctx.clone();
        let task = l.task;
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task))
                .map_err(|_| "error interno".to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.log(format!("{} …", l.label));
        let pre: std::collections::HashSet<PathBuf> = l
            .outputs
            .iter()
            .flat_map(|o| tools::related(o))
            .filter(|p| p.exists())
            .collect();
        self.running = Some(Running {
            outputs: l.outputs,
            pre,
            rx,
            started: Instant::now(),
            label: l.label,
            show: l.show,
            since: std::time::SystemTime::now(),
        });
        self.show_log = true;
    }

    fn touch(&mut self) {
        self.moving_until = Instant::now() + Duration::from_millis(160);
    }

    /// Los números de las nubes en su orden de dibujo, desde la de arriba.
    fn cloud_stack(&self) -> Vec<usize> {
        let mut stack: Vec<usize> = (0..self.clouds.len())
            .filter(|&k| !self.cloud_order.contains(&self.clouds[k]))
            .collect();
        stack.extend(
            self.cloud_order
                .iter()
                .filter_map(|p| self.clouds.iter().position(|c| c == p)),
        );
        if !self.groups.iter().any(|g| g.cloud) {
            return stack;
        }
        // las nubes de un grupo van juntas, en el sitio de la que está más arriba
        let of: Vec<Option<usize>> = stack
            .iter()
            .map(|&k| self.group_of_cloud(&self.clouds[k]))
            .collect();
        let mut out = Vec::with_capacity(stack.len());
        let mut done = vec![false; self.groups.len()];
        for (i, &k) in stack.iter().enumerate() {
            match of[i] {
                Some(g) if !done[g] => {
                    done[g] = true;
                    out.extend(
                        stack
                            .iter()
                            .zip(&of)
                            .filter(|(_, o)| **o == Some(g))
                            .map(|(&j, _)| j),
                    );
                }
                Some(_) => {}
                None => out.push(k),
            }
        }
        out
    }

    /// Lleva la nube `k` al puesto `to` del orden de dibujo (0, arriba del todo).
    fn move_cloud(&mut self, k: usize, to: usize) {
        let mut stack = self.cloud_stack();
        let Some(from) = stack.iter().position(|&j| j == k) else {
            return;
        };
        stack.remove(from);
        stack.insert(to.min(stack.len()), k);
        self.cloud_order = stack.iter().map(|&j| self.clouds[j].clone()).collect();
        self.rev += 1;
    }

    /// Donde dos nubes se solapan prevalece la que está más arriba en la lista de nubes: las que
    /// están a la vista tapan, donde cubren el terreno, los puntos de las de abajo.
    fn update_shadows(&mut self) {
        let stack = self.cloud_stack();
        self.style.shadows = self
            .store
            .as_ref()
            .filter(|s| s.files.len() == self.clouds.len())
            .map_or_else(Vec::new, |s| s.shadows_in(&stack, self.style.files));
    }

    /// Si algún filtro de vista deja puntos fuera: retornos, clases o rango de cotas.
    fn filters_active(&self) -> bool {
        self.style.filtered()
    }

    /// El botón grande «Filtros» y su menú: qué puntos se dibujan (retornos, cotas y clases). Brilla
    /// mientras hay algún filtro puesto, para que no se olvide que se está viendo solo una parte.
    fn filters_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Tokens) {
        let on = self.filters_active();
        if ribbon::in_folded_popup(ctx) {
            ui.menu_button(if on { "Filtros (activos)  ▾" } else { "Filtros  ▾" }, |ui| {
                self.filters_ui(ui, ctx);
            })
            .response
            .on_hover_text("Qué puntos se dibujan: retornos, cotas y clases.");
        } else {
            let r = ribbon::big_button_body(
                ui,
                t,
                "@filters",
                if on { "Filtros\nactivos ▾" } else { "Filtros\n▾" },
                on,
            )
            .on_hover_text("Qué puntos se dibujan: retornos, cotas y clases. Brilla cuando hay algún filtro puesto.");
            egui::Popup::menu(&r)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| self.filters_ui(ui, ctx));
        }
    }

    /// Rebanada horizontal: mueve la franja de cota que se dibuja un grosor hacia arriba o abajo
    /// (con las teclas `[` y `]`). Si no había franja, la crea de un grosor razonable en la base
    /// de la nube.
    fn slice_step(&mut self, dir: f64) {
        let Some((lo, hi)) = self.store.as_ref().map(|s| (s.bounds[2], s.bounds[5])) else {
            return;
        };
        let thick = ((hi - lo) / 20.0).max(0.5);
        let z = self.style.zlim.get_or_insert([lo, lo + thick]);
        let t = (z[1] - z[0]).max(0.01);
        let shift = (dir * t).clamp(lo - t - z[0], hi + t - z[1]);
        *z = [z[0] + shift, z[1] + shift];
        self.touch();
    }

    fn filters_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(egui::RichText::new("Retornos").strong());
        for (k, n) in [
            "Primeros retornos",
            "Retornos intermedios",
            "Últimos retornos",
            "Retornos únicos",
        ]
        .iter()
        .enumerate()
        {
            let mut on = self.style.returns & (1 << k) != 0;
            if ui.checkbox(&mut on, *n).changed() {
                self.style.returns ^= 1 << k;
            }
        }
        ui.separator();
        ui.label(egui::RichText::new("Cota").strong());
        let (lo, hi) = self
            .store
            .as_ref()
            .map_or((0.0, 1.0), |s| (s.bounds[2], s.bounds[5]));
        let mut z_on = self.style.zlim.is_some();
        if ui
            .checkbox(&mut z_on, "Dibujar solo entre dos cotas")
            .on_hover_text("Oculta los puntos que quedan fuera del rango, en la planta, el perfil y el 3D. Con una franja fina es una rebanada horizontal, útil para ver troncos, postes y fachadas: las teclas [ y ] la bajan y la suben. No cambia los colores: para eso está «Rampa de color».")
            .changed()
        {
            self.style.zlim = z_on.then_some([lo, hi]);
        }
        if let Some(z) = &mut self.style.zlim {
            ui.horizontal(|ui| {
                ui.label("Mín");
                ui.add(
                    crate::numfield::NumField::new(&mut z[0])
                        .range(lo - 1000.0..=hi + 1000.0)
                        .speed(0.5),
                );
                ui.label("Máx");
                ui.add(
                    crate::numfield::NumField::new(&mut z[1])
                        .range(lo - 1000.0..=hi + 1000.0)
                        .speed(0.5),
                );
            });
            // rebanada horizontal: centro y grosor de la franja, y subirla o bajarla un grosor
            let (mut centre, mut thick) = ((z[0] + z[1]) / 2.0, (z[1] - z[0]).abs());
            let mut moved = false;
            ui.horizontal(|ui| {
                ui.label("Centro");
                moved |= ui
                    .add(
                        crate::numfield::NumField::new(&mut centre)
                            .range(lo - 1000.0..=hi + 1000.0)
                            .width(70.0),
                    )
                    .changed();
                ui.label("Grosor");
                moved |= ui
                    .add(
                        crate::numfield::NumField::new(&mut thick)
                            .range(0.01..=100000.0)
                            .width(70.0),
                    )
                    .changed();
            });
            if moved {
                *z = [centre - thick / 2.0, centre + thick / 2.0];
            }
            ui.horizontal(|ui| {
                let shift = (z[1] - z[0]).abs().max(0.01);
                if ui
                    .button("▼ Bajar")
                    .on_hover_text("Baja la franja un grosor (tecla [)")
                    .clicked()
                {
                    *z = [z[0] - shift, z[1] - shift];
                }
                if ui
                    .button("▲ Subir")
                    .on_hover_text("Sube la franja un grosor (tecla ])")
                    .clicked()
                {
                    *z = [z[0] + shift, z[1] + shift];
                }
            });
            if ui.button("Todo el rango de la nube").clicked() {
                *z = [lo, hi];
            }
            if z[0] > z[1] {
                z.swap(0, 1);
            }
        }
        ui.separator();
        if ui.button("Clases y colores…").clicked() {
            self.act(ctx, Action::Classes);
        }
        if self.filters_active() && ui.button("Quitar todos los filtros").clicked() {
            self.style.returns = 15;
            self.style.classes = ClassSet::all();
            self.style.zlim = None;
        }
    }

    /// Al colorear por altura sobre el suelo, calcula `hag` en la nube y en las ventanas de detalle
    /// cuando faltan o las clases cambiaron desde que se calcularon; con otro modo de color suelta
    /// lo calculado, que no hace falta. Un almacén que está compartido con el dibujo se deja para el
    /// fotograma siguiente.
    fn ensure_hag(&mut self, ctx: &egui::Context) {
        let want_hag = self.style.color_by == ColorBy::HeightAboveGround;
        let mut pending = false;
        let mut no_ground = false;
        let rev = self.ed.edit_rev + 1;
        if let Some(arc) = self.store.as_mut() {
            match Arc::get_mut(arc) {
                Some(st) if want_hag => {
                    if st.hag_rev != rev || (st.hag.is_empty() && st.hag_rev == 0) {
                        st.hag_rev = rev;
                        if st.compute_hag(1.0) {
                            self.style.hag_max = st.hag_range();
                            self.touch();
                        } else {
                            no_ground = true;
                        }
                    }
                }
                Some(st) if !st.hag.is_empty() => {
                    st.hag = Vec::new();
                    st.hag_rev = 0;
                }
                Some(_) => {}
                None => pending = want_hag,
            }
        }
        // las ventanas de detalle y el detalle por vista del 3D, que cuando está encendido es lo
        // único que se dibuja: cada uno es un almacén aparte y necesita sus propias alturas
        let windows = [self.detail.as_mut(), self.detail3.as_mut()]
            .into_iter()
            .flatten()
            .map(|d| (&mut d.store, d.edit_rev + 1));
        let by_view = self.vdet.data.as_mut().map(|d| (&mut d.0, rev));
        for (store, rev) in windows.chain(by_view) {
            match Arc::get_mut(store) {
                Some(st) if want_hag => {
                    if st.hag_rev != rev {
                        st.hag_rev = rev;
                        st.compute_hag(1.0);
                    }
                }
                Some(st) if !st.hag.is_empty() => {
                    st.hag = Vec::new();
                    st.hag_rev = 0;
                }
                Some(_) => {}
                None => pending = want_hag,
            }
        }
        if no_ground {
            self.log(
                "Altura sobre el suelo: la nube no tiene puntos de suelo clasificados (clase 2); clasifica primero o elige otro color."
                    .to_string(),
            );
        }
        if pending {
            ctx.request_repaint();
        }
    }

    /// Vuelve a la vista anterior de la planta; a la que se dejó se puede volver con
    /// [`Action::ZoomNext`].
    fn zoom_back(&mut self) {
        if let Some(p) = self.prev_plans.pop() {
            self.next_plans.push(self.plan);
            self.plan = p;
        }
    }

    /// Menú de los marcadores de extensión: guardar la vista, ir a una, renombrar y borrar.
    fn bookmarks_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Guardar la vista actual").clicked() {
            let name = compare::next_name(&self.bookmarks);
            self.bookmarks.push(compare::Bookmark { name, plan: self.plan });
        }
        if self.bookmarks.is_empty() {
            ui.weak("Aún no hay marcadores.");
            return;
        }
        ui.separator();
        let mut go = None;
        let mut remove = None;
        for (i, b) in self.bookmarks.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let hint = if i < 9 { format!("Lleva la vista a este marcador (Ctrl+{})", i + 1) } else { "Lleva la vista a este marcador".to_string() };
                if ui.button("Ir").on_hover_text(hint).clicked() {
                    go = Some(b.plan);
                }
                ui.add(egui::TextEdit::singleline(&mut b.name).desired_width(150.0));
                if ui.button("×").on_hover_text("Borra el marcador").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.bookmarks.remove(i);
        }
        if let Some(p) = go {
            self.zoom_to(p);
        }
    }

    /// Menú de la cortinilla: activarla, orientarla y elegir qué capas parte.
    fn swipe_menu(&mut self, ui: &mut egui::Ui) {
        let mut on = self.swipe.on;
        if ui.checkbox(&mut on, "Cortinilla").on_hover_text("Parte el mapa con una línea que se arrastra: las capas marcadas solo se ven a un lado y por el otro asoma lo que tienen debajo").changed() {
            self.swipe.on = on;
            if on && self.swipe.layers.is_empty() && !self.swipe.cloud {
                // sin elección previa, se parte la capa activa
                if let Some(r) = self.sel_layer.and_then(|k| self.refs.get(k)) {
                    self.swipe.layers.push(r.path.clone());
                } else if self.store.is_some() {
                    self.swipe.cloud = true;
                }
            }
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.swipe.vertical, true, "Vertical");
            ui.selectable_value(&mut self.swipe.vertical, false, "Horizontal");
        });
        let side = if self.swipe.vertical { "Verlas a la izquierda" } else { "Verlas arriba" };
        ui.checkbox(&mut self.swipe.flip, side);
        ui.separator();
        ui.label("Capas que parte la línea");
        if self.store.is_some() {
            ui.checkbox(&mut self.swipe.cloud, "Nube de puntos");
        }
        if self.basemap.as_ref().is_some_and(|b| b.on || b.web.iter().any(|l| l.on)) {
            ui.checkbox(&mut self.swipe.basemap, "Mapa base");
        }
        let list: Vec<(PathBuf, String)> = self.refs.iter().rev().filter(|r| r.visible).map(|r| (r.path.clone(), r.name.clone())).collect();
        for (path, name) in list {
            let mut held = self.swipe.layers.contains(&path);
            if ui.checkbox(&mut held, name).changed() {
                self.swipe.toggle_layer(&path);
            }
        }
    }

    /// Dibuja la línea de la cortinilla y la mueve cuando se arrastra.
    fn swipe_line(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, rect: Rect) {
        if !self.swipe.on {
            return;
        }
        let handle = self.swipe.handle(rect);
        let r = ui.interact(handle, ui.id().with("swipe_line"), Sense::drag());
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(if self.swipe.vertical {
                egui::CursorIcon::ResizeHorizontal
            } else {
                egui::CursorIcon::ResizeVertical
            });
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            self.swipe.drag_to(rect, p);
        }
        let handle = self.swipe.handle(rect);
        let (a, b) = if self.swipe.vertical {
            (Pos2::new(handle.center().x, rect.top()), Pos2::new(handle.center().x, rect.bottom()))
        } else {
            (Pos2::new(rect.left(), handle.center().y), Pos2::new(rect.right(), handle.center().y))
        };
        let painter = painter.with_clip_rect(rect);
        painter.line_segment([a, b], Stroke::new(4.0, Color32::from_black_alpha(160)));
        painter.line_segment([a, b], Stroke::new(2.0, Color32::WHITE));
        let c = handle.center();
        painter.circle(c, 9.0, Color32::WHITE, Stroke::new(1.5, Color32::from_black_alpha(190)));
        let arrow = |d: Vec2| painter.line_segment([c - d, c + d], Stroke::new(1.5, Color32::from_black_alpha(190)));
        arrow(if self.swipe.vertical { Vec2::new(4.0, 0.0) } else { Vec2::new(0.0, 4.0) });
    }

    fn zoom_to(&mut self, p: Plan) {
        self.prev_plans.push(self.plan);
        self.next_plans.clear();
        if self.prev_plans.len() > 50 {
            self.prev_plans.remove(0);
        }
        self.plan = p;
    }

    fn style_key(&self) -> u64 {
        let s = &self.style;
        hash_of((
            s.files,
            s.profile_size,
            (
                s.color_by as u8,
                s.zmin.to_bits(),
                s.zmax.to_bits(),
                s.intensity_max,
                (s.point_size, s.dot_scale.to_bits()),
                s.classes,
                s.returns,
                (
                    s.zlim.map(|z| (z[0].to_bits(), z[1].to_bits())),
                    s.hag_max.to_bits(),
                    s.shadows.iter().map(Vec::len).collect::<Vec<_>>(),
                ),
                (s.thin, s.transparent, s.fill, s.edl.to_bits(), s.max_dot3, s.round_dots),
                self.colors_rev,
                self.rev,
                self.ed.sel_rev,
            ),
        ))
    }

    fn act(&mut self, ctx: &egui::Context, a: Action) {
        self.prefill_tool(a);
        match a {
            Action::Open => {
                // una sola puerta para todo: nubes de puntos, rásteres, imágenes y capas
                // vectoriales; lo que se abre se añade a lo que hay (Cerrar todo empieza de nuevo)
                let mut every = vec![
                    "las",
                    "laz",
                    "ply",
                    "splat",
                    "e57",
                    "xyz",
                    "txt",
                    project::EXT,
                    project::LEGACY_EXT,
                ];
                every.extend(layer_extensions());
                let files = crate::prefs::dialog()
                    .add_filter("Todo lo que se puede abrir", &every)
                    .add_filter(
                        "Nubes de puntos",
                        &["las", "laz", "ply", "e57", "xyz", "txt"],
                    )
                    .add_filter("Gaussian Splatting", &["ply", "splat"])
                    .add_filter("Capas (ráster y vectoriales)", &layer_extensions())
                    .pick_files()
                    .unwrap_or_default();
                self.open_files(ctx, files);
            }
            Action::CloseAll => {
                self.added = None;
                self.groups.clear();
                self.sel_clouds.clear();
                self.clouds.clear();
                self.cloud_order.clear();
                self.work_crs = None;
                self.crs_cache.clear();
                self.crs_given.clear();
                self.crs_skipped.clear();
                self.crs_view_skipped = false;
                // una carga que sigue en marcha traería la nube de vuelta al terminar
                self.loading = None;
                self.info_run = None;
                self.store = None;
                self.ed.session = None;
                self.ed.draft.clear();
                self.ed.pdraft.clear();
                self.clear_query();
                self.class_counts = [0; 256];
                self.refs.clear();
                self.cloud_slot = 0;
                self.tin = None;
                self.profile = None;
                self.info_text.clear();
                self.rev += 1;
            }
            Action::SaveShot => {
                if let Some(p) = crate::prefs::dialog()
                    .add_filter("PNG", &["png"])
                    .set_file_name("vista.png")
                    .save_file()
                {
                    // la imagen es lo que se ve: hay que estar en las vistas, no en «Archivo»
                    self.backstage = false;
                    self.view_shot = Some(charts::ViewShot::new(p));
                }
            }
            Action::ZoomFull => {
                self.prev_plans.push(self.plan);
        self.next_plans.clear();
                self.plan_fit = true;
                self.fit_scene_3d();
            }
            Action::ZoomPrev => self.zoom_back(),
            Action::Bookmark(i) => {
                if let Some(b) = self.bookmarks.get(i) {
                    let plan = b.plan;
                    self.zoom_to(plan);
                }
            }
            Action::GotoCoords => {
                if self.crd.goto.is_none() {
                    self.crd.goto = Some(coords::Goto::default());
                }
            }
            Action::ZoomNext => {
                if let Some(p) = self.next_plans.pop() {
                    self.prev_plans.push(self.plan);
                    self.plan = p;
                }
            }
            Action::ZoomSel => self.zoom_selection(),
            Action::ZoomLayer => {
                if let Some(k) = self.sel_layer.filter(|k| *k < self.refs.len()) {
                    self.zoom_to_layer(k);
                }
            }
            Action::ShowSide(s) => self.side = s,
            Action::Undo => self.undo_active(ctx, false),
            Action::Redo => self.undo_active(ctx, true),
            Action::SaveProject => self.save_project(false),
            Action::SaveProjectAs => self.save_project(true),
            Action::OpenProject => self.open_project_dialog(ctx),
            Action::Relink3d => self.relink_3d(),
            Action::Nav(n) => {
                if self.nav_unavailable(n).is_some() {
                    return;
                }
                if editing::is_select(n) {
                    self.side = Side::Edit;
                }
                if n == Nav::Coords {
                    self.crd.open = true;
                }
                self.nav = n;
                self.pending_nav = None;
                self.profile_clicks.clear();
                self.dig_draft.clear();
                if n == Nav::Profile && self.layout == Layout::Plan {
                    self.layout = Layout::PlanProfile;
                }
                // las herramientas de línea trabajan en la ventana del perfil: se muestra, y si aún
                // no hay caja se pasa a trazarla y se vuelve a la herramienta al terminar
                if editing::is_line(n) {
                    if self.layout == Layout::Plan {
                        self.layout = Layout::PlanProfile;
                    }
                    if self.profile.is_none() {
                        self.pending_nav = Some(n);
                        self.nav = Nav::Profile;
                        self.log(
                            "Esta herramienta trabaja en el perfil: traza primero la caja con tres clics en la planta (extremo izquierdo, extremo derecho y borde); después se activa sola.",
                        );
                    }
                }
            }
            Action::Tool(t) => self.tools.open = Some(t),
            Action::Info => {
                self.side = Side::Info;
                self.run_info(ctx);
            }
            Action::Color(c) => {
                self.style.color_by = c;
                self.touch();
            }
            Action::PointSize(d) => {
                // redondeado a 0,01 para que subir y bajar vuelva al mismo valor
                let v = f64::from(self.style.dot_scale) + 0.01 * f64::from(d);
                self.style.dot_scale = ((v.clamp(0.2, 8.0) * 100.0).round() / 100.0) as f32;
            }
            Action::ProfileSize(d) => {
                self.style.profile_size = (self.style.profile_size as i32 + d).clamp(1, 12) as usize
            }
            Action::ToggleTin => self.tin_on = !self.tin_on,
            Action::ToggleContours => self.contours_on = !self.contours_on,
            Action::ToggleLog => self.show_log = !self.show_log,
            Action::ToggleCharts => self.ch.open = !self.ch.open,
            Action::ToggleSplat => self.toggle_splat(ctx),
            Action::WebServices => self.open_web_dialog(),
            Action::ViewCrs => self.open_view_crs(),
            Action::ToggleSnap => {
                self.vedit.snap_on = !self.vedit.snap_on;
                let on = self.vedit.snap_on;
                self.log(if on { "Ajuste del cursor activado." } else { "Ajuste del cursor desactivado." });
            }
            Action::DrawShape(k) => {
                self.vm.shape = match k {
                    1 => vecmore::DrawShape::Rectangle,
                    2 => vecmore::DrawShape::RotatedRectangle,
                    3 => vecmore::DrawShape::Circle,
                    _ => vecmore::DrawShape::Free,
                };
                self.dig_draft.clear();
                if self.nav != Nav::Digitize {
                    self.toggle_edit_tool(Nav::Digitize);
                }
            }
            Action::Sql(k) => self.open_sql_window(match k {
                1 => sqlwin::Tab::Stats,
                2 => sqlwin::Tab::Pivot,
                3 => sqlwin::Tab::Links,
                _ => sqlwin::Tab::Sql,
            }),
            Action::ToggleAssistant => {
                self.ai.open = !self.ai.open;
                self.ai.want_focus();
            }
            Action::ToggleBasemap => {
                let bm = self
                    .basemap
                    .get_or_insert_with(|| basemap::Basemap::new(ctx));
                bm.on = !bm.on;
                bm.loaded |= bm.on;
                let on = bm.on;
                if on {
                    match self.project_crs() {
                        Some(c) => self.log(format!(
                            "Mapa base encendido (se coloca en {}). Las teselas se descargan de internet y se guardan una semana en la caché del sistema.",
                            hipso_core::crs::name(c)
                        )),
                        None => self.log("Mapa base encendido, pero hace falta abrir una nube que declare su sistema de coordenadas para colocarlo."),
                    }
                }
            }
            Action::LoadRaster => {
                for p in crate::prefs::dialog()
                    .add_filter("Ráster", hipso_core::raster::EXTENSIONS)
                    .pick_files()
                    .unwrap_or_default()
                {
                    self.add_raster(ctx, &p);
                }
            }
            Action::LoadVector => {
                for p in crate::prefs::dialog()
                    .add_filter("Capa vectorial", &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet"])
                    .add_filter("Tabla (CSV, TSV, XLSX)", &["csv", "tsv", "xlsx"])
                    .pick_files()
                    .unwrap_or_default()
                {
                    self.add_vector(&p);
                }
            }
            Action::NewLayer => {
                self.new_layer = Some(layers::NewLayerDlg::default());
            }
            Action::SaveLayer => {
                if let Some(k) = self.active {
                    self.save_layer(k, false);
                } else {
                    self.log("No hay una capa vectorial activa que guardar.");
                }
            }
            Action::LayerTable => {
                self.table_layer = self.active.or_else(|| {
                    self.refs
                        .iter()
                        .position(|r| matches!(r.kind, RefKind::Vector(_)))
                });
                if self.table_layer.is_none() {
                    self.log("No hay capas vectoriales: carga una o crea una nueva.");
                }
            }
            Action::ImageTool(0) => {
                // la composición de color está en la pestaña contextual de la imagen
                let k = self.sel_layer.filter(|k| {
                    matches!(self.refs.get(*k).map(|r| &r.kind), Some(RefKind::Image(_)))
                });
                match k.or_else(|| {
                    self.refs
                        .iter()
                        .position(|r| matches!(r.kind, RefKind::Image(_)))
                }) {
                    Some(k) => {
                        self.sel_layer = Some(k);
                        self.side = Side::Symbology;
                    }
                    None => self.log("No hay imágenes cargadas: abre una con «Abrir»."),
                }
            }
            Action::ImageTool(_) => self.rs.open = true,
            Action::RasterTool(k) => self.rt.open = Some(k),
            Action::Terrain => self.tt[0].open = true,
            Action::Ponds => self.pt.open = true,
            Action::Piles => self.pl.open = true,
            Action::Flood => self.fl.open = true,
            Action::Lines => self.ln.open = true,
            Action::Route => self.rt_route.open = true,
            Action::CutFill => self.cf.open = true,
            Action::TerrainProduct(k) => {
                if let Some(t) = self.tt.get_mut(usize::from(k)) {
                    t.open = true;
                }
            }
            Action::Obia => self.ot.open = true,
            Action::Align => self.at.open = true,
            Action::Reproject => self.rp.open = true,
            Action::RasterOp(k) => {
                if let Some(t) = self.ro.get_mut(usize::from(k)) {
                    t.open = true;
                }
            }
            Action::VectorOp(k) => {
                if let Some(t) = self.vt.get_mut(usize::from(k)) {
                    t.open = true;
                }
            }
            Action::Change => self.ct.open = true,
            Action::Model => {
                self.mo.compare = false;
                self.mo.open = true;
            }
            Action::ModelCompare => {
                self.mo.compare = true;
                self.mo.open = true;
            }
            Action::Corridor => self.co.open = true,
            Action::ClearMarks => {
                self.measure.clear();
                self.density = None;
                self.clear_query();
                self.profile = None;
                self.profile_clicks.clear();
                self.dig_draft.clear();
            }
            Action::ToggleTheme => {
                self.theme_pending = false;
                self.set_theme(ctx, !self.dark);
            }
            Action::NorthUp => self.orbit.yaw = 0.0,
            Action::Layout(k) => {
                let before = self.layout;
                self.layout = [
                    Layout::Plan,
                    Layout::PlanProfile,
                    Layout::View3d,
                    Layout::All,
                ][usize::from(k.min(3))];
                if self.layout == Layout::View3d && before != Layout::View3d {
                    self.view3d_defaults();
                }
                let has3d = |l| matches!(l, Layout::View3d | Layout::All);
                match (has3d(before), has3d(self.layout)) {
                    (false, true) => self.orbit_to_plan(),
                    (true, false) => self.plan_3d = Some(self.plan_state()),
                    _ => {}
                }
            }
            Action::Classes => self.show_classes = !self.show_classes,
            Action::About => self.show_backstage(backstage::Page::About),
            Action::Shortcuts => self.show_backstage(backstage::Page::Shortcuts),
            Action::Settings => self.show_backstage(backstage::Page::Settings),
            Action::CliTool(k) => self.open_cli_tool(usize::from(k)),
            Action::Flows => {
                self.backstage = false;
                self.tab = FLOWS_TAB;
            }
            Action::FlowNew
            | Action::FlowOpen
            | Action::FlowExample(_)
            | Action::FlowSave
            | Action::FlowSaveAs
            | Action::FlowRun
            | Action::FlowCancel
            | Action::FlowUndo
            | Action::FlowRedo
            | Action::FlowDelete
            | Action::FlowDuplicate
            | Action::FlowArrange
            | Action::FlowFit => self.flow_action(ctx, a),
            Action::Manual => self.show_backstage(backstage::Page::Manual),
        }
    }

    fn commands() -> Vec<(&'static str, Action)> {
        let mut v = vec![
            ("Abrir (nubes, ráster y vectores)", Action::Open),
            ("Cerrar todo", Action::CloseAll),
            ("Guardar vista como PNG", Action::SaveShot),
            ("Zoom a la extensión completa", Action::ZoomFull),
            ("Zoom anterior", Action::ZoomPrev),
            ("Zoom adelante", Action::ZoomNext),
            ("Zoom a la selección", Action::ZoomSel),
            ("Guardar proyecto (Ctrl+S)", Action::SaveProject),
            ("Guardar proyecto como… (Ctrl+Mayús+S)", Action::SaveProjectAs),
            ("Abrir proyecto", Action::OpenProject),
            (
                "Encuadrar la vista 3D como la planta",
                Action::Relink3d,
            ),
            ("Herramienta: Zoom", Action::Nav(Nav::Zoom)),
            ("Herramienta: Desplazar", Action::Nav(Nav::Pan)),
            ("Herramienta: Consultar punto", Action::Nav(Nav::Query)),
            ("Herramienta: Medir", Action::Nav(Nav::Measure)),
            ("Herramienta: Estadísticas de zona", Action::Nav(Nav::Region)),
            ("Herramienta: Capturar coordenadas", Action::Nav(Nav::Coords)),
            ("Ir a coordenadas", Action::GotoCoords),
            ("Herramienta: Densidad de puntos", Action::Nav(Nav::Density)),
            ("Herramienta: Perfil", Action::Nav(Nav::Profile)),
            (
                "Herramienta: Dibujar en la capa activa",
                Action::Nav(Nav::Digitize),
            ),
            ("Crear capa de puntos, líneas o polígonos", Action::NewLayer),
            ("Tabla de atributos", Action::LayerTable),
            ("Guardar la capa activa", Action::SaveLayer),
            ("Composición de bandas", Action::ImageTool(0)),
            ("Índices espectrales (NDVI…)", Action::ImageTool(1)),
            ("Crear imagen multibanda", Action::RasterTool(0)),
            ("Mosaico de rásteres", Action::RasterTool(1)),
            ("Mosaico virtual (VRT)", Action::RasterTool(2)),
            (
                "Igualar rásteres (mismas celdas que una referencia)",
                Action::Align,
            ),
            (
                "Reproyectar nubes y rásteres (sistema de coordenadas y alturas)",
                Action::Reproject,
            ),
            (
                "Análisis de terreno (pendiente, orientación, drenaje, visibilidad…)",
                Action::Terrain,
            ),
            (
                "OBIA: análisis por objetos (segmentar, describir y clasificar)",
                Action::Obia,
            ),
            (
                "Cambio de la cubierta vegetal entre dos fechas (diferencia de CHM, perturbaciones, crecimiento)",
                Action::Change,
            ),
            (
                "Modelos de transición (regresión de una variable de campo sobre las métricas LiDAR de las unidades de muestreo)",
                Action::Model,
            ),
            (
                "Comparar modelos (lineal, bosque aleatorio y boosting con la misma validación cruzada)",
                Action::ModelCompare,
            ),
            (
                "Corredores eléctricos (conductores, postes y vegetación en riesgo)",
                Action::Corridor,
            ),
            (
                "Editar: seleccionar con rectángulo",
                Action::Nav(Nav::SelRect),
            ),
            (
                "Editar: seleccionar con polígono",
                Action::Nav(Nav::SelPoly),
            ),
            ("Editar: seleccionar con lazo", Action::Nav(Nav::SelLasso)),
            (
                "Editar: seleccionar con círculo",
                Action::Nav(Nav::SelCircle),
            ),
            ("Editar: pincel redondo", Action::Nav(Nav::SelBrush)),
            ("Editar: pincel cuadrado", Action::Nav(Nav::SelBrushSq)),
            (
                "Editar: seleccionar sobre una línea (perfil)",
                Action::Nav(Nav::SelAbove),
            ),
            (
                "Editar: seleccionar bajo una línea (perfil)",
                Action::Nav(Nav::SelBelow),
            ),
            (
                "Editar: seleccionar cerca de una línea (perfil)",
                Action::Nav(Nav::SelNear),
            ),
            (
                "Editar: clasificar a lo largo de una línea (perfil)",
                Action::Nav(Nav::ClassLine),
            ),
            (
                "Editar: seleccionar con plano local",
                Action::Nav(Nav::SelPlane),
            ),
            ("Editar: varita mágica", Action::Nav(Nav::SelWand)),
            ("Información de los datos", Action::Info),
            ("Clasificar puntos", Action::Tool(ToolId::Classify)),
            ("Asignar sistema de coordenadas", Action::Tool(ToolId::Crs)),
            ("Adelgazar nube (decimar)", Action::Tool(ToolId::Thin)),
            ("Volúmenes respecto al MDT", Action::Tool(ToolId::Volume)),
            ("Quitar puntos duplicados", Action::Tool(ToolId::Dups)),
            ("Unir dos o más nubes", Action::Tool(ToolId::Merge)),
            ("Alturas sobre el suelo", Action::Tool(ToolId::Hag)),
            (
                "Colorear la nube con una ortofoto (RGB)",
                Action::Tool(ToolId::Colorize),
            ),
            (
                "Normalizar la intensidad por distancia",
                Action::Tool(ToolId::Intensity),
            ),
                        ("Comparar nubes (cambios)", Action::Tool(ToolId::Compare)),
            ("Ajustar una nube a otra", Action::Tool(ToolId::Fit)),
            ("Separación entre pasadas", Action::Tool(ToolId::Swath)),
            ("Líneas de vuelo", Action::Tool(ToolId::FlightLines)),
            ("Densidad de Voronoi", Action::Tool(ToolId::VDensity)),
            (
                "Imagen de intensidad",
                Action::Tool(ToolId::IntensityImage),
            ),
            ("Propagar la clase a otra nube", Action::Tool(ToolId::Propagate)),
            ("Editar con polígonos o líneas", Action::Tool(ToolId::EditLayers)),
            ("Calcular MDT", Action::Tool(ToolId::Dtm)),
            ("Calcular MDS / CHM", Action::Tool(ToolId::Chm)),
            ("Métricas por celda", Action::Tool(ToolId::Metrics)),
            ("Segmentar con CHM", Action::Tool(ToolId::Trees)),
            (
                "Extraer muestras con polígonos o puntos",
                Action::Tool(ToolId::Clip),
            ),
            ("Exportar puntos", Action::Tool(ToolId::Export)),
            ("Colorear por elevación", Action::Color(ColorBy::Elevation)),
            (
                "Colorear por elevación (tierra)",
                Action::Color(ColorBy::ElevationEarth),
            ),
            (
                "Colorear por elevación (viridis)",
                Action::Color(ColorBy::ElevationViridis),
            ),
            ("Colorear por clase", Action::Color(ColorBy::Class)),
            ("Colorear por intensidad", Action::Color(ColorBy::Intensity)),
            ("Colorear por retorno", Action::Color(ColorBy::Return)),
            ("Colorear por fuente", Action::Color(ColorBy::Source)),
            ("Colorear por archivo", Action::Color(ColorBy::File)),
            ("Colorear por RGB", Action::Color(ColorBy::Rgb)),
            ("Colorear por ID de árbol", Action::Color(ColorBy::Tree)),
            (
                "Colorear por altura sobre el suelo",
                Action::Color(ColorBy::HeightAboveGround),
            ),
            (
                "Colorear por ángulo de barrido",
                Action::Color(ColorBy::ScanAngle),
            ),
            (
                "Colorear por clase + intensidad",
                Action::Color(ColorBy::ClassIntensity),
            ),
            (
                "Colorear por elevación + intensidad",
                Action::Color(ColorBy::ElevationIntensity),
            ),
            ("TIN sombreado", Action::ToggleTin),
            ("Curvas de nivel", Action::ToggleContours),
            ("Cargar ráster de fondo", Action::LoadRaster),
            ("Cargar shapefile de referencia", Action::LoadVector),
            ("Limpiar mediciones y perfil", Action::ClearMarks),
            ("Cambiar tema claro / oscuro", Action::ToggleTheme),
            ("Clases visibles y colores", Action::Classes),
            ("Mostrar u ocultar el registro", Action::ToggleLog),
            ("EDA: análisis exploratorio de datos (histograma, dispersión, cajas y estadísticas)", Action::ToggleCharts),
            ("Visor de splats: escena de Gaussian Splatting en una ventana aparte", Action::ToggleSplat),
            ("Servicio web: añadir una capa WMS, WMTS, WFS o de teselas XYZ", Action::WebServices),
            ("Sistema del mapa: cambiar el sistema de coordenadas del mapa", Action::ViewCrs),
            ("Ajuste del cursor: activar o desactivar", Action::ToggleSnap),
            ("Dibujar: forma libre", Action::DrawShape(0)),
            ("Dibujar: rectángulo", Action::DrawShape(1)),
            ("Dibujar: rectángulo girado", Action::DrawShape(2)),
            ("Dibujar: círculo", Action::DrawShape(3)),
            ("Consultas: SQL, estadísticas por grupos y tabla dinámica", Action::Sql(0)),
            ("Estadísticas por grupos de una capa (número, suma, media…)", Action::Sql(1)),
            ("Tabla dinámica de una capa", Action::Sql(2)),
            ("Relaciones de uno a muchos entre tablas", Action::Sql(3)),
            ("Asistente de IA: explica el programa, explora los datos y crea flujos", Action::ToggleAssistant),
            ("Ajustes (caché)", Action::Settings),
            ("Constructor de flujos", Action::Flows),
            ("Atajos de teclado", Action::Shortcuts),
            ("Acerca del programa", Action::About),
            ("Manual de uso (F1)", Action::Manual),
        ];
        for (k, op) in vector_ui::Op::ALL.iter().enumerate() {
            v.push((op.name(), Action::VectorOp(k as u8)));
        }
        for (k, op) in rasterops_ui::Op::ALL.iter().enumerate() {
            v.push((op.label(), Action::RasterOp(k as u8)));
        }
        v
    }

    /// Dónde actúa Deshacer ahora: el constructor de flujos si está a la vista, la capa vectorial
    /// activa mientras se edita, o la nube editada; si no, la capa vectorial activa.
    fn undo_state(&self) -> (bool, bool) {
        if self.tab == FLOWS_TAB && !self.backstage {
            return self.flow_can_undo();
        }
        let vec = self.active_vec().map_or((false, false), |v| (!v.undo.is_empty(), !v.redo.is_empty()));
        let cloud = self.ed.session.as_ref().map_or((false, false), |s| (s.can_undo(), s.can_redo()));
        if self.edit_layer_on() {
            vec
        } else {
            (cloud.0 || vec.0, cloud.1 || vec.1)
        }
    }

    /// Deshace o rehace en el contexto que dice `undo_state`.
    fn undo_active(&mut self, ctx: &egui::Context, redo: bool) {
        if self.tab == FLOWS_TAB && !self.backstage {
            return self.flow_action(ctx, if redo { Action::FlowRedo } else { Action::FlowUndo });
        }
        let cloud = self.ed.session.as_ref().is_some_and(|s| if redo { s.can_redo() } else { s.can_undo() });
        if !self.edit_layer_on() && cloud {
            self.queue(if redo { editing::Cmd::Redo } else { editing::Cmd::Undo });
        } else {
            self.vec_undo(redo);
        }
    }

    /// Lo que la cinta necesita saber del contexto para atenuar órdenes; se copia antes de dibujar
    /// para no tener `self` prestado mientras los botones lo modifican.
    fn gate(&self) -> Gate {
        let (flow_undo, flow_redo) = self.flow_can_undo();
        Gate {
            cloud: self.store.is_some(),
            active_layer: self.active.is_some(),
            vector: self.refs.iter().any(|r| matches!(r.kind, RefKind::Vector(_))),
            sel_layer: self.sel_layer.is_some(),
            flow_undo,
            flow_redo,
        }
    }

    /// El título de la ventana lleva el nombre del proyecto abierto, como el de un documento.
    fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = match self.project_file.as_ref().and_then(|f| f.file_name()) {
            Some(n) => format!("{} — {}", n.to_string_lossy(), brand::NAME),
            None => brand::NAME.to_string(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        egui::Panel::top("header")
            .exact_size(34.0)
            .frame(egui::Frame::new().fill(t.header))
            .show(ui, |ui| {
                // sin barra de título propia del sistema, la cabecera sirve para arrastrar la ventana
                #[cfg(target_os = "macos")]
                {
                    let drag = ui.interact(ui.max_rect(), ui.id().with("arrastre"), egui::Sense::click_and_drag());
                    if drag.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if drag.double_clicked() {
                        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                    }
                }
                ui.horizontal_centered(|ui| {
                    // el hueco de los tres botones de la ventana
                    ui.add_space(if cfg!(target_os = "macos") { 76.0 } else { 10.0 });
                    brand::paint(ui, brand::Art::Logo, t.dark, 16.0);
                    brand::paint(ui, brand::Art::Wordmark, t.dark, 10.0);
                    ui.add_space(8.0);
                    let (can_undo, can_redo) = self.undo_state();
                    for (icon, tip, a, on) in [
                        ("@save", "Guardar proyecto (Ctrl+S)", Action::SaveProject, true),
                        ("@undo", "Deshacer (Ctrl+Z)", Action::Undo, can_undo),
                        ("@redo", "Rehacer (Ctrl+Y)", Action::Redo, can_redo),
                    ] {
                        if ui.add_enabled_ui(on, |ui| ribbon::icon_button(ui, &t, icon, tip)).inner.clicked() {
                            self.act(ctx, a);
                        }
                    }
                    ui.add_space(6.0);
                    for (icon, tip, a) in [
                        ("@open", "Abrir (Ctrl+O)", Action::Open),
                        ("🖼", "Guardar vista PNG", Action::SaveShot),
                        ("@full", "Zoom completo", Action::ZoomFull),
                        ("@prev", "Zoom anterior", Action::ZoomPrev),
                    ] {
                        if ribbon::icon_button(ui, &t, icon, tip).clicked() {
                            self.act(ctx, a);
                        }
                    }
                    // capturar coordenadas con el ratón, junto a «Zoom anterior»: queda marcado mientras
                    // la herramienta está activa y otro clic vuelve al zoom
                    let capturing = self.nav == Nav::Coords;
                    if ribbon::icon_button_on(ui, &t, "@coords", "Capturar coordenadas: cada clic en el mapa anota el punto y copia sus coordenadas", capturing).clicked() {
                        let to = if capturing { Nav::Zoom } else { Nav::Coords };
                        self.act(ctx, Action::Nav(to));
                    }
                    let (icon, tip) = if self.dark { ("@sun", "Tema claro") } else { ("@moon", "Tema oscuro") };
                    if ribbon::icon_button(ui, &t, icon, tip).clicked() {
                        self.act(ctx, Action::ToggleTheme);
                    }
                    // el nombre del proyecto centrado en la barra y el buscador de órdenes a la derecha
                    let name = self.project_file.as_ref().and_then(|f| f.file_stem()).map_or_else(|| "Sin título".to_string(), |n| n.to_string_lossy().into_owned());
                    let name_w = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(12.5), t.weak).size().x;
                    let left = ui.cursor().left();
                    let target = (ui.max_rect().center().x - name_w / 2.0).max(left + 12.0);
                    ui.add_space((target - left).max(0.0));
                    ui.label(egui::RichText::new(name).size(12.5).color(t.weak));
                    let box_w = 240.0;
                    let to_right = (ui.max_rect().right() - 10.0 - box_w - ui.cursor().left()).max(12.0);
                    ui.add_space(to_right);
                    let (rect, r) = ui.allocate_exact_size(Vec2::new(box_w, 22.0), egui::Sense::click());
                    ui.painter().rect(rect, 2.0, t.field, Stroke::new(1.0, if r.hovered() { t.border_strong } else { t.border }), egui::StrokeKind::Inside);
                    ui.painter().text(rect.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, "Búsqueda de comando (Ctrl+K)", FontId::proportional(11.5), t.weak);
                    ribbon::draw_icon(ui.painter(), rect.right_center() - Vec2::new(12.0, 0.0), 13.0, "@search", t.weak);
                    if r.on_hover_text("Buscar una orden por su nombre (Ctrl+K)").clicked() {
                        self.palette = Some(String::new());
                    }
                });
            });
    }

    fn ribbon(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        egui::Panel::top("tabs")
            .exact_size(34.0)
            .frame(
                egui::Frame::new()
                    .fill(t.ribbon)
                    .inner_margin(egui::Margin::symmetric(8, 2)),
            )
            .show(ui, |ui| {
                if self.tab >= FIRST_EXTRA {
                    self.tab = 0;
                }
                let names = vec!["Proyecto", "Mapa", "Ver", "Flujos"];
                let mut tab = self.tab;
                match ribbon::tab_strip(ui, &t, &names, FIRST_EXTRA, &mut tab, self.backstage) {
                    Some(0) => {
                        self.backstage = !self.backstage;
                        self.backstage_page = backstage::Page::Home;
                    }
                    Some(_) => self.backstage = false,
                    None => {}
                }
                self.tab = tab;
            });
        if self.backstage {
            return;
        }
        egui::Panel::top("ribbon")
            .exact_size(108.0)
            .frame(
                egui::Frame::new()
                    .fill(t.ribbon)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .outer_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 3 }),
            )
            .show(ui, |ui| {
                let busy = self.running.is_some();
                ribbon::fold_begin(ctx, ui.available_width() - 24.0);
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| match self.tab {
                            0 => {
                                ribbon::fold_group(ui, &t, "Archivos", "@adddata", 3, |ui| {
                                    if ribbon::big_button(ui, &t, "@adddata", "Añadir nubes\ny capas", false)
                                        .clicked()
                                    {
                                        self.act(ctx, Action::Open);
                                    }
                                    if ribbon::big_button(ui, &t, "@newlayer", "Nueva\ncapa", false).clicked() {
                                        self.act(ctx, Action::NewLayer);
                                    }
                                    if ribbon::big_button(ui, &t, "@basemap", "Servicio\nweb", self.webdlg.open).clicked() {
                                        self.act(ctx, Action::WebServices);
                                    }
                                    // el sistema de coordenadas del mapa es del proyecto: cambia con él y se guarda en él
                                    if ribbon::big_button(ui, &t, "@mapcrs", "Sistema\ndel mapa", self.view_crs.open).clicked() {
                                        self.act(ctx, Action::ViewCrs);
                                    }
                                    ui.vertical(|ui| {
                                        let recent = prefs::recent();
                                        let mut reopen = None;
                                        ribbon::small_menu(
                                            ui,
                                            &t,
                                            "@recent",
                                            "Recientes",
                                            !recent.is_empty(),
                                            |ui| {
                                                // primero los proyectos y después el resto de archivos
                                                let (projects, files): (Vec<&PathBuf>, Vec<&PathBuf>) =
                                                    recent.iter().partition(|f| project::is_project(f));
                                                for (title, list) in [("Proyectos", projects), ("Archivos", files)] {
                                                    if list.is_empty() {
                                                        continue;
                                                    }
                                                    ui.weak(title);
                                                    for f in list {
                                                        if ui
                                                            .button(prefs::label(f))
                                                            .on_hover_text(f.display().to_string())
                                                            .clicked()
                                                        {
                                                            reopen = Some(f.clone());
                                                        }
                                                    }
                                                }
                                                ui.separator();
                                                if ui.button("Vaciar la lista").clicked() {
                                                    prefs::clear_recent();
                                                }
                                            },
                                        )
                                        .on_hover_text("Los últimos archivos abiertos")
                                        .on_disabled_hover_text("Aún no se ha abierto ningún archivo");
                                        if let Some(f) = reopen {
                                            self.open_files(ctx, vec![f]);
                                        }
                                        if ribbon::small_button(ui, &t, "✖", "Cerrar todo", false)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::CloseAll);
                                        }
                                    });
                                });
                                ribbon::fold_group(ui, &t, "Navegación", "✋", 2, |ui| {
                                    if ribbon::big_button(ui, &t, "✋", "Desplazar", self.nav == Nav::Pan)
                                        .clicked()
                                    {
                                        self.act(ctx, Action::Nav(Nav::Pan));
                                    }
                                    ui.vertical(|ui| {
                                        if ribbon::small_button(ui, &t, "🔍", "Zoom", self.nav == Nav::Zoom)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::Nav(Nav::Zoom));
                                        }
                                        if ribbon::small_button(ui, &t, "@clear", "Limpiar marcas", false)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ClearMarks);
                                        }
                                    });
                                    ui.vertical(|ui| {
                                        if ribbon::small_button(ui, &t, "@full", "Extensión completa", false)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ZoomFull);
                                        }
                                        let on_layer = self.sel_layer.is_some_and(|k| k < self.refs.len());
                                        if ribbon::small_button_on(ui, &t, "@zoomlayer", "Zoom a la capa", false, on_layer)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ZoomLayer);
                                        }
                                        if ribbon::small_button(ui, &t, "@zoomsel", "Zoom a la selección", false)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ZoomSel);
                                        }
                                    });
                                    ui.vertical(|ui| {
                                        if ribbon::small_button_on(ui, &t, "@prev", "Zoom anterior", false, !self.prev_plans.is_empty())
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ZoomPrev);
                                        }
                                        if ribbon::small_button_on(ui, &t, "@next", "Zoom adelante", false, !self.next_plans.is_empty())
                                            .clicked()
                                        {
                                            self.act(ctx, Action::ZoomNext);
                                        }
                                    });
                                });
                                ribbon::fold_group(ui, &t, "Información", "@query", 1, |ui| {
                                    if ribbon::big_button(ui, &t, "@charts", "EDA", self.ch.open).clicked() {
                                        self.act(ctx, Action::ToggleCharts);
                                    }
                                    ui.vertical(|ui| {
                                        if ribbon::small_button(ui, &t, "@query", "Consultar", self.nav == Nav::Query)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::Nav(Nav::Query));
                                        }
                                        if ribbon::small_button(ui, &t, "@hist", "Estadísticas de zona", self.nav == Nav::Region)
                                            .clicked()
                                        {
                                            self.act(ctx, Action::Nav(Nav::Region));
                                        }
                                    });
                                });
                                ribbon::fold_group(ui, &t, "Paneles", "@classify", 0, |ui| {
                                    if ribbon::big_button(ui, &t, "@classify", "Herramientas", self.geo.open).clicked() {
                                        self.geo.open = !self.geo.open;
                                    }
                                    if ribbon::big_button(ui, &t, "@open", "Catálogo", self.side == Side::Catalog).clicked() {
                                        self.side = Side::Catalog;
                                    }
                                    if ribbon::big_button(ui, &t, "@assistant", "Asistente\nIA", self.ai.open).clicked() {
                                        self.act(ctx, Action::ToggleAssistant);
                                    }
                                    if ribbon::big_button(
                                        ui,
                                        &t,
                                        "@log",
                                        "Registro",
                                        self.show_log,
                                    )
                                    .clicked()
                                    {
                                        self.act(ctx, Action::ToggleLog);
                                    }
                                });
                            }
                            1 => {
                                ribbon::fold_group(ui, &t, "Visualización", "@intensity", 5, |ui| {
                                    ribbon::compact(ui);
                                    let layouts = [
                                        ("@lay2d", "2D", Layout::Plan),
                                        ("@lay2dprof", "2D + perfil", Layout::PlanProfile),
                                        ("@lay3d", "3D", Layout::View3d),
                                        ("@layall", "2D + perfil + 3D", Layout::All),
                                    ];
                                    let now = layouts
                                        .iter()
                                        .find(|l| l.2 == self.layout)
                                        .unwrap_or(&layouts[0]);
                                    let mut chosen = None;
                                    if ribbon::in_folded_popup(ctx) {
                                        // dentro del menú emergente de un grupo plegado un menú
                                        // tiene que ser un submenú
                                        ui.menu_button(format!("Ventanas: {}  ▾", now.1), |ui| {
                                            for (k, (icon, name, l)) in layouts.iter().enumerate() {
                                                if ribbon::small_button(ui, &t, icon, name, self.layout == *l)
                                                    .clicked()
                                                {
                                                    chosen = Some(k as u8);
                                                    ui.close();
                                                }
                                            }
                                        });
                                    } else {
                                        let r = ribbon::big_button_body(
                                            ui,
                                            &t,
                                            now.0,
                                            &format!("Ventanas\n{} ▾", now.1.replace(" + ", "+")),
                                            false,
                                        )
                                        .on_hover_text("Qué ventanas se ven: planta, perfil y 3D");
                                        egui::Popup::menu(&r).show(|ui| {
                                            for (k, (icon, name, l)) in layouts.iter().enumerate() {
                                                if ribbon::small_button(ui, &t, icon, name, self.layout == *l)
                                                    .clicked()
                                                {
                                                    chosen = Some(k as u8);
                                                }
                                            }
                                        });
                                    }
                                    if let Some(k) = chosen {
                                        self.act(ctx, Action::Layout(k));
                                    }
                                    if let Some(c) =
                                        colormodes::button(ui, ctx, &t, self.style.color_by, self.store.is_some())
                                    {
                                        self.act(ctx, Action::Color(c));
                                    }
                                    self.filters_button(ui, ctx, &t);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label("Puntos");
                                            ribbon::stepper(
                                                ui,
                                                "Puntos más pequeños en la planta y el 3D (−): un 1 % menos cada vez",
                                                "Puntos más grandes en la planta y el 3D (+): un 1 % más cada vez",
                                                |d| self.act(ctx, Action::PointSize(d)),
                                            );
                                            ui.label(format!("{:.0} %", self.style.dot_scale * 100.0))
                                                .on_hover_text("Tamaño de los puntos respecto al que da el programa (100 %); en el 3D, con ese 100 % miden la mitad que en la planta. Se cambia con los botones − y +, o con las teclas − y +.");
                                        });
                                        ui.horizontal(|ui| {
                                            let status = self.store.as_ref().map_or_else(
                                                || "Aún no hay ninguna nube cargada.".to_string(),
                                                |st| {
                                                    format!(
                                                        "Ahora: 1 de cada {} ({} de {} puntos).",
                                                        st.stride,
                                                        st.len(),
                                                        st.total
                                                    )
                                                },
                                            );
                                            ui.label("Máx. puntos");
                                            // hasta 200 millones de puntos: cinco caracteres
                                            let r = ui
                                                .add(
                                                    crate::numfield::NumField::new(&mut self.max_points_m)
                                                        .range(0.5..=200.0)
                                                        .width(50.0)
                                                        .suffix(" M"),
                                                )
                                                .on_hover_text(format!("Millones de puntos que se cargan en pantalla (una nube mayor se decima). Pulsa Intro para recargar las nubes con ese máximo. {status}"));
                                            let enter = r.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            if (r.changed() || enter) && !self.clouds.is_empty() {
                                                self.reload(ctx);
                                            }
                                        });
                                        if ribbon::small_button(
                                            ui,
                                            &t,
                                            "@lsplat",
                                            "Visor de splats",
                                            self.splat_win.is_some(),
                                        )
                                        .clicked()
                                        {
                                            self.act(ctx, Action::ToggleSplat);
                                        }
                                    });
                                });
                                ribbon::fold_group(ui, &t, "Comparar", "@swipe", 4, |ui| {
                                    ribbon::compact(ui);
                                    if ribbon::in_folded_popup(ctx) {
                                        ui.menu_button("Marcadores  ▾", |ui| self.bookmarks_menu(ui));
                                        ui.menu_button("Cortinilla  ▾", |ui| self.swipe_menu(ui));
                                    } else {
                                        let r = ribbon::big_button_body(ui, &t, "@bookmark", "Marcadores\n▾", false)
                                            .on_hover_text("Guarda vistas del mapa con nombre y vuelve a ellas");
                                        egui::Popup::menu(&r).show(|ui| self.bookmarks_menu(ui));
                                        let r = ribbon::big_button_body(ui, &t, "@swipe", "Cortinilla\n▾", self.swipe.on)
                                            .on_hover_text("Compara capas partiendo el mapa con una línea que se arrastra");
                                        egui::Popup::menu(&r).show(|ui| self.swipe_menu(ui));
                                    }
                                });
                                ribbon::fold_group(ui, &t, "Herramientas", "@measure", 3, |ui| {
                                    ui.vertical(|ui| {
                                        for (icon, name, n) in [
                                            ("@density", "Densidad", Nav::Density),
                                            ("@profile", "Perfil", Nav::Profile),
                                        ] {
                                            if ribbon::small_button(ui, &t, icon, name, self.nav == n)
                                                .clicked()
                                            {
                                                self.act(ctx, Action::Nav(n));
                                            }
                                        }
                                        if ribbon::small_button(ui, &t, "@measure", "Medir", self.nav == Nav::Measure)
                                            .clicked()
                                        {
                                            let to = if self.nav == Nav::Measure {
                                                Nav::Zoom
                                            } else {
                                                Nav::Measure
                                            };
                                            self.act(ctx, Action::Nav(to));
                                        }
                                    });
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                        if ribbon::small_button_on(
                                            ui,
                                            &t,
                                            "@tin",
                                            "TIN",
                                            self.tin_on,
                                            self.store.is_some(),
                                        )
                                        .on_disabled_hover_text("Carga una nube de puntos para usar esta orden.")
                                        .clicked()
                                        {
                                            self.act(ctx, Action::ToggleTin);
                                        }
ui.menu_button("⚙", |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label("Equidistancia");
                                                    ui.add(
                                                        crate::numfield::NumField::new(
                                                            &mut self.contour_iv,
                                                        )
                                                        .range(0.1..=500.0),
                                                    );
                                                    ui.label("m");
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.label("TIN con");
                                                    let ground = self.tin_classes
                                                        == ClassSet::from_bits(1 << 2);
                                                    if ui
                                                        .selectable_label(ground, "suelo")
                                                        .clicked()
                                                    {
                                                        self.tin_classes =
                                                            ClassSet::from_bits(1 << 2);
                                                    }
                                                    if ui
                                                        .selectable_label(
                                                            !ground,
                                                            "todas las clases",
                                                        )
                                                        .clicked()
                                                    {
                                                        self.tin_classes = ClassSet::all();
                                                    }
                                                });
                                            })
                                            .response
                                            .on_hover_text("Opciones del TIN y las curvas");
                                        });
                                                                                    if ribbon::small_button_on(
                                                ui,
                                                &t,
                                                "@contour",
                                                "Curvas de nivel",
                                                self.contours_on,
                                                self.store.is_some(),
                                            )
                                            .on_disabled_hover_text("Carga una nube de puntos para usar esta orden.")
                                            .clicked()
                                            {
                                                self.act(ctx, Action::ToggleContours);
                                            }


                                    });
                                });
                                ribbon::fold_group(ui, &t, "Vista 3D", "@lay3dgear", 2, |ui| {
                                    ribbon::compact(ui);
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Exageración");
                                                ui.add(
                                                    egui::DragValue::new(&mut self.orbit.exaggeration)
                                                        .range(0.1..=100.0)
                                                        .speed(0.05)
                                                        .prefix("× ")
                                                        .max_decimals(1),
                                                )
                                                .on_hover_text("Exageración vertical de la vista 3D (nubes y superficies ráster). Arrastra o escribe el valor.");
                                            });
                                            ui.horizontal(|ui| {
                                                let mut relieve = self.style.edl > 0.0;
                                                if ui
                                                    .checkbox(&mut relieve, "Relieve")
                                                    .on_hover_text("Oscurece lo que queda detrás de sus vecinos: da profundidad y bordes a la nube en el 3D. Al activarlo, intensidad 0,4.")
                                                    .changed()
                                                {
                                                    self.style.edl = if relieve { 0.4 } else { 0.0 };
                                                }
                                                if self.style.edl > 0.0 {
                                                    ui.add(
                                                        egui::DragValue::new(&mut self.style.edl)
                                                            .range(0.05..=2.0)
                                                            .speed(0.01)
                                                            .max_decimals(2),
                                                    )
                                                    .on_hover_text("Intensidad del relieve. 0,4 es el valor habitual: más alto marca más los bordes.");
                                                }
                                            });
                                            ui.horizontal(|ui| {
                                                let mut cuadrados = !self.style.round_dots;
                                                if ui
                                                    .checkbox(&mut cuadrados, "Cuadrados")
                                                    .on_hover_text("Dibuja los puntos como cuadrados en vez de círculos (los cuadrados se solapan mejor y dan un aspecto más compacto en nubes densas).")
                                                    .changed()
                                                {
                                                    self.style.round_dots = !cuadrados;
                                                }
                                            });
                                        });
                                        ui.separator();
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                let hay_copc = !self.detail_src.is_empty();
                                                if ui
                                                    .add_enabled(hay_copc || self.vdet.on, egui::Checkbox::new(&mut self.vdet.on, "Detalle por vista"))
                                                    .on_hover_text("En el 3D lee de la copia COPC los puntos que ve la cámara: los cercanos con todo su detalle y los lejanos más ralos, como los visores de nubes terrestres. Pensado para nubes TLS densas; se activa cuando la copia COPC está lista. Con el dibujo en CPU las ediciones no se ven en este modo.")
                                                    .changed()
                                                {
                                                    self.touch();
                                                }
                                                if self.vdet.on {
                                                    if self.vdet.budget_m == 0 {
                                                        self.vdet.budget_m = viewdetail::VIEW_BUDGET_M;
                                                    }
                                                    let mut m = self.vdet.budget_m as f64;
                                                    if ui
                                                        .add(
                                                        egui::DragValue::new(&mut m)
                                                            .range(2.0..=40.0)
                                                            .speed(0.2)
                                                            .max_decimals(0)
                                                            .suffix(" M"),
                                                    )
                                                    .on_hover_text("Puntos que lee el detalle por vista, en millones. Más puntos rellenan los huecos al entrar en una nube terrestre densa, a costa de memoria y de tiempo de lectura (por defecto 12).")
                                                        .changed()
                                                    {
                                                        self.vdet.budget_m = m as u64;
                                                    }
                                                }
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Punto máx.");
                                                ui.add(
                                                    egui::DragValue::new(&mut self.style.max_dot3)
                                                        .range(1..=24)
                                                        .speed(0.1),
                                                )
                                                .on_hover_text("Tamaño máximo de un punto en el 3D, en píxeles. Al acercarte los puntos cercanos no pasan de aquí y la masa se ve compacta (24: casi sin tope; por defecto 1). En una nube terrestre cada paso suma 3 px.");
                                            });
                                            ui.checkbox(&mut self.follow_plan, "Enlazar con la planta")
                                                .on_hover_text("En «2D + perfil + 3D», la vista 3D sigue lo que se ve en la planta.");
                                        });
                                        ui.separator();
                                        ui.vertical(|ui| {
                                            if ribbon::small_button_on(ui, &t, "@relink", "Encuadrar como la planta", false, self.can_frame_3d())
                                                .clicked()
                                            {
                                                self.act(ctx, Action::Relink3d);
                                            }
                                            if ribbon::small_button_on(ui, &t, "@fly", "Controles de vuelo", self.fly3, self.store.is_some())
                                                .clicked()
                                            {
                                                self.toggle_fly();
                                                self.touch();
                                            }
                                        });
                                    });
                                });
                                ribbon::fold_group(ui, &t, "Perfil", "@profilegear", 1, |ui| {
                                    ribbon::compact(ui);
                                    egui::Grid::new("rb_profile")
                                        .num_columns(2)
                                        .spacing([8.0, 3.0])
                                        .show(ui, |ui| {
                                            ui.label("Ancho");
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    crate::numfield::NumField::new(&mut self.profile_width)
                                                        .range(0.5..=1000.0)
                                                        .speed(0.5)
                                                        .width(70.0)
                                                        .fixed_decimals(1)
                                                        .suffix(" m"),
                                                )
                                                .on_hover_text("Ancho de la caja del perfil");
                                                ui.label("Largo");
                                                // el largo de la caja; sin caja dibujada no hay nada que cambiar
                                                let mut len = self.profile.map_or(0.0, |b| b.length());
                                                let changed = ui
                                                    .add_enabled(
                                                        self.profile.is_some(),
                                                        crate::numfield::NumField::new(&mut len)
                                                            .range(1.0..=100000.0)
                                                            .speed(1.0)
                                                            .width(70.0)
                                                            .fixed_decimals(1)
                                                            .suffix(" m"),
                                                    )
                                                    .on_hover_text("Largo de la caja del perfil: lo que se ve a lo largo. Cambia manteniendo el centro y la orientación. Se activa al dibujar el perfil.")
                                                    .changed();
                                                if changed && let Some(b) = self.profile {
                                                    self.profile = Some(b.with_length(len));
                                                }
                                                ui.checkbox(&mut self.prof_grid, "Cuadrícula")
                                                    .on_hover_text("Líneas horizontales con las cotas en el lado izquierdo del perfil");
                                            });
                                            ui.end_row();
                                            ui.label("Paso");
                                            ui.horizontal(|ui| {
                                                // un menú y no un cuadro combinado: cuando el grupo se pliega,
                                                // sus controles viven en un menú emergente que un cuadro
                                                // combinado cerraría antes de poder elegir
                                                let now = match self.profile_step {
                                                    ProfileStep::Half => "Medio ancho",
                                                    ProfileStep::AlmostFull => "Casi el ancho",
                                                    ProfileStep::Full => "Ancho completo",
                                                    ProfileStep::Fixed => "Fijo",
                                                };
                                                ui.menu_button(format!("{now}  ▾"), |ui| {
                                                    for (v, n) in [
                                                        (ProfileStep::Half, "Medio ancho"),
                                                        (ProfileStep::AlmostFull, "Casi el ancho (0,95)"),
                                                        (ProfileStep::Full, "Ancho completo"),
                                                        (ProfileStep::Fixed, "Fijo"),
                                                    ] {
                                                        if ui.selectable_label(self.profile_step == v, n).clicked() {
                                                            self.profile_step = v;
                                                            ui.close();
                                                        }
                                                    }
                                                })
                                                .response
                                                    .on_hover_text("Cuánto avanza la caja del perfil con cada paso de la rueda o de las flechas. «Casi el ancho» deja un pequeño solape para no perder puntos del borde.");
                                                if self.profile_step == ProfileStep::Fixed {
                                                    ui.add(
                                                        crate::numfield::NumField::new(&mut self.profile_step_m)
                                                            .range(0.01..=1000.0)
                                                            .speed(0.1)
                                                            .suffix(" m"),
                                                    );
                                                }
                                                if ui
                                                    .button("Eje de capa")
                                                    .on_hover_text("Toma como eje la línea elegida de la capa vectorial activa (o su primera línea) y coloca el perfil a través de ella: la rueda y las flechas lo hacen avanzar por el eje, girando con sus curvas.")
                                                    .clicked()
                                                {
                                                    self.set_profile_axis();
                                                }
                                                if self.profile_axis.is_some()
                                                    && ui
                                                        .button("Quitar eje")
                                                        .on_hover_text("Vuelve a mover el perfil en línea recta.")
                                                        .clicked()
                                                {
                                                    self.profile_axis = None;
                                                }
                                            });
                                            ui.end_row();
                                            ui.label("Puntos");
                                            ui.horizontal(|ui| {
                                                ribbon::stepper(
                                                    ui,
                                                    "Puntos más pequeños en el perfil (− con el cursor sobre él)",
                                                    "Puntos más grandes en el perfil (+ con el cursor sobre él)",
                                                    |d| self.act(ctx, Action::ProfileSize(d)),
                                                );
                                                ui.checkbox(&mut self.prof_full, "Sin decimar")
                                                    .on_hover_text("El perfil lee de los archivos los puntos de su caja sin decimar (hasta 6 millones), en segundo plano. Sin esto usa los mismos puntos que la planta y el 3D.");
                                            });
                                            ui.end_row();
                                        });
                                });
                                if busy {
                                    ui.spinner();
                                }
                            }
                            FLOWS_TAB => {
                                let (groups, gate) = (self.flow_groups(), self.gate());
                                ribbon::adaptive_groups(ui, &t, &groups, |a| gate.block(a), |a| self.act(ctx, a));
                            }
                            _ => {}
                        });
                    });
            });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens();
        egui::Panel::left("side")
            .default_size(300.0)
            .size_range(240.0..=620.0)
            .resizable(true)
            .frame(
                egui::Frame::new()
                    .fill(t.pane)
                    .inner_margin(egui::Margin::same(8))
                    .outer_margin(egui::Margin::same(3))
                    .stroke(Stroke::new(1.0, t.border)),
            )
            .show(ui, |ui| {
                // solo iconos: los rótulos obligaban a un panel ancho; el nombre sale al pasar el ratón
                // y la pestaña abierta lleva una línea de color debajo
                ui.horizontal(|ui| {
                    for (side, icon, name) in [
                        (Side::Layers, "@layers", "Contenido"),
                        (Side::Catalog, "@open", "Catálogo"),
                        (Side::Info, "@info", "Información"),
                        (Side::Edit, "@pencil", "Edición"),
                        (Side::Symbology, "@colorize", "Simbología"),
                    ] {
                        let on = self.side == side;
                        if ribbon::tab_icon(ui, &t, icon, name, on).clicked() {
                            self.side = side;
                        }
                    }
                });
                ui.separator();
                match self.side {
                    Side::Edit => self.edit_panel(ui, ctx),
                    Side::Symbology => self.symbology_panel(ui, ctx),
                    Side::Info => {
                        ui.horizontal(|ui| {
                            if ui.button("↻ Analizar de nuevo").clicked() {
                                self.run_info(ctx);
                            }
                            if ui
                                .add_enabled(
                                    !(self.info_text.is_empty() && self.refs.is_empty()),
                                    egui::Button::new("⧉ Copiar todo"),
                                )
                                .on_hover_text("Copia todo el informe al portapapeles")
                                .clicked()
                            {
                                let all = self.info_full();
                                ctx.copy_text(all);
                                self.log("Información copiada al portapapeles.");
                            }
                        });
                        let full = self.info_full();
                        // con saltos de línea: nada queda fuera del panel y todo se puede
                        // seleccionar
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                seltext::selectable_text(ui, "info", &full, FontId::monospace(11.5));
                            });
                    }
                    Side::Layers => self.contents_ui(ui, ctx),
                    Side::Catalog => self.catalog_ui(ui, ctx),
                }
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let t = self.tokens();
        let shown = !self.clouds.is_empty() || self.work_crs.is_some();
        let system = shown.then(|| match self.project_crs() {
            Some(code) => hipso_core::crs::name(code),
            None => "sin declarar".to_string(),
        });
        let mut stop_cli: Option<usize> = None;
        let mut open_view_crs = false;
        egui::Panel::bottom("status")
            .exact_size(24.0)
            .frame(
                egui::Frame::new()
                    .fill(t.pane)
                    .inner_margin(egui::Margin::symmetric(10, 3)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let small = |s: String| egui::RichText::new(s).size(11.5).color(t.weak);
                    ui.label(small(match self.cursor_map {
                        Some((x, y)) => format!("X {x:.2}   Y {y:.2}"),
                        None => "X —   Y —".into(),
                    }));
                    ui.separator();
                    if let Some(sys) = &system {
                        if ui
                            .add(egui::Label::new(small(format!("Sistema: {sys}"))).sense(egui::Sense::click()))
                            .on_hover_text(
                                "Sistema de coordenadas de la vista: el de la primera nube o, sin nubes, el de la primera capa. Las capas en otro sistema se pasan a este al cargarlas. Clic para cambiarlo.",
                            )
                            .clicked()
                        {
                            open_view_crs = true;
                        }
                        ui.separator();
                    }
                    if let Some(s) = &self.store {
                        ui.label(small(format!(
                            "{} puntos de {} (1 de cada {})",
                            s.len(),
                            s.total,
                            s.stride
                        )));
                        ui.separator();
                        ui.label(small(format!(
                            "Z {:.1} – {:.1} m",
                            s.bounds[2], s.bounds[5]
                        )));
                        ui.separator();
                    }
                    if let Some(e) = self.edit_status() {
                        ui.label(
                            egui::RichText::new(e)
                                .size(11.5)
                                .color(Color32::from_rgb(0, 220, 220)),
                        );
                        ui.separator();
                    }
                    // cómo se usa la herramienta, solo al pasar el ratón: no se escribe sobre el mapa
                    let tool = ui.add(egui::Label::new(small(format!("Herramienta: {}", self.nav.name()))).sense(egui::Sense::hover()));
                    if let Some(hint) = self.vec_tool_hint() {
                        tool.on_hover_text(hint);
                    }
                    let picked = self.active_vec().map_or(0, |v| v.selected.len());
                    let note = if self.ed.sel_count > 0 {
                        Some(format!("Selección: {} {}", self.ed.sel_count, if self.ed.sel_count == 1 { "punto" } else { "puntos" }))
                    } else if picked > 0 {
                        Some(format!("Selección: {picked} {}", if picked == 1 { "elemento" } else { "elementos" }))
                    } else {
                        None
                    };
                    if let Some(n) = note {
                        ui.separator();
                        ui.label(small(n));
                    }
                    ui.separator();
                    ui.label(small(format!(
                        "Escala 1 px = {:.3} m",
                        1.0 / self.plan.scale.max(1e-9)
                    )));
                    if ribbon::status_button(ui, &t, "@goto", "Ir a coordenadas").clicked() {
                        self.act(ui.ctx(), Action::GotoCoords);
                    }
                    if self.running.is_some() {
                        ui.separator();
                        if ui
                            .small_button("■ Detener")
                            .on_hover_text("Para el trabajo y borra lo que haya creado")
                            .clicked()
                        {
                            hipso_core::request_cancel();
                        }
                    }
                    if let Some(r) = &self.running {
                        ui.separator();
                        ui.spinner();
                        ui.label(small(format!(
                            "{} · {:.0} s{}",
                            r.label,
                            r.started.elapsed().as_secs_f64(),
                            progress_text(r.started).map_or(String::new(), |p| format!(" · {p}"))
                        )));
                    } else if let Some(j) = self.img_jobs.first() {
                        ui.separator();
                        ui.spinner();
                        let name = j.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                        ui.label(small(format!("abriendo «{name}»… {:.0} s", j.started.elapsed().as_secs_f64())));
                    } else if let Some((_, st)) = &self.loading {
                        ui.separator();
                        ui.spinner();
                        ui.label(small(format!(
                            "cargando… {:.0} s{}",
                            st.elapsed().as_secs_f64(),
                            progress_text(*st).map_or(String::new(), |p| format!(" · {p}"))
                        )));
                    }
                    // las herramientas de las ventanas genéricas que están en marcha, cada una con su parada
                    for (k, title, secs) in self.cli_running_list() {
                        ui.separator();
                        ui.spinner();
                        ui.label(small(format!("{title} · {secs:.0} s")));
                        if ui.small_button("■").on_hover_text(format!("Detener «{title}» y borrar lo que haya creado")).clicked() {
                            stop_cli = Some(k);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(q) = &self.density {
                            ui.label(small(q.clone()));
                        }
                    });
                });
            });
        if let Some(k) = stop_cli {
            self.cli_stop(k);
        }
        if open_view_crs {
            self.open_view_crs();
        }
        if self.show_log {
            egui::Panel::bottom("log")
                .default_size(150.0)
                .resizable(true)
                .frame(
                    egui::Frame::new()
                        .fill(t.pane)
                        .inner_margin(egui::Margin::same(6))
                        .stroke(Stroke::new(1.0, t.border)),
                )
                .show(ui, |ui| {
                    let mut close = false;
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Registro").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ribbon::icon_button(ui, &t, "@close", "Cerrar el registro").clicked();
                        });
                    });
                    let text = self.log.join("\n");
                    egui::ScrollArea::vertical()
                        .id_salt("log_scroll")
                        .stick_to_bottom(true)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let font = egui::TextStyle::Monospace.resolve(ui.style());
                            let r = seltext::selectable_text(ui, "log", &text, font);
                            // al arrastrar la selección fuera del cuadro, el registro se desplaza
                            if r.dragged() {
                                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                                    let vis = ui.clip_rect();
                                    let dy = if p.y < vis.top() {
                                        vis.top() - p.y
                                    } else if p.y > vis.bottom() {
                                        vis.bottom() - p.y
                                    } else {
                                        0.0
                                    };
                                    if dy != 0.0 {
                                        ui.scroll_with_delta(Vec2::new(0.0, dy.clamp(-40.0, 40.0) * 0.5));
                                        ui.ctx().request_repaint();
                                    }
                                }
                            }
                        });
                    if close {
                        self.show_log = false;
                    }
                });
        }
    }

    /// Lo que dice «Acerca de»: en su ventana y en la vista «Archivo».
    fn about_body(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            brand::paint(ui, brand::Art::Logo, self.dark, 84.0);
            ui.vertical(|ui| {
                brand::paint(ui, brand::Art::Wordmark, self.dark, 26.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(brand::CLAIM)
                            .strong()
                            .color(theme::brand_text(&self.tokens())),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
                ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
            });
        });
        ui.add_space(6.0);
        ui.label(brand::DESCRIPTOR);
        ui.label("Lectura en flujo: la memoria depende del área, no del número de puntos.");
        ui.add_space(6.0);
        ui.label("Autoría: Julio M. Sevilla");
        ui.horizontal(|ui| {
            ui.label("Contacto:");
            ui.hyperlink_to("julio@jsevilla.es", "mailto:julio@jsevilla.es");
            ui.label("·");
            ui.hyperlink_to("LinkedIn", "https://es.linkedin.com/in/juliomsevilla");
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "Uso gratuito. Consulta LICENSE, NOTICE y THIRD_PARTY_LICENSES.md.",
            )
            .size(11.0)
            .weak(),
        );
    }

    fn views(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.update_shadows();
        self.ensure_hag(ctx);
        let t = self.tokens();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.canvas).inner_margin(egui::Margin { left: 0, right: 3, top: 0, bottom: 3 }))
            .show(ui, |ui| {
                let whole = ui.available_rect_before_wrap();
                // la tabla de atributos acoplada ocupa la franja de abajo; las vistas, el resto
                let table_h = self.table_height(whole.height());
                let charts_h = self.charts_height(whole.height() - table_h);
                let full = Rect::from_min_max(whole.min, Pos2::new(whole.max.x, whole.max.y - table_h - charts_h));
                self.views_rect = Some(full);
                let gap = 3.0;
                let (plan, prof, d3) = match self.layout {
                    Layout::Plan => (Some(full), None, None),
                    Layout::View3d => (None, None, Some(full)),
                    Layout::PlanProfile => {
                        let h = full.height() * self.split[0];
                        (
                            Some(Rect::from_min_size(
                                full.min,
                                Vec2::new(full.width(), h - gap),
                            )),
                            Some(Rect::from_min_max(
                                Pos2::new(full.left(), full.top() + h),
                                full.max,
                            )),
                            None,
                        )
                    }
                    Layout::All => {
                        let w = full.width() * self.split[1];
                        let h = full.height() * self.split[2];
                        (
                            Some(Rect::from_min_size(
                                full.min,
                                Vec2::new(w - gap, full.height()),
                            )),
                            Some(Rect::from_min_size(
                                Pos2::new(full.left() + w, full.top()),
                                Vec2::new(full.width() - w, h - gap),
                            )),
                            Some(Rect::from_min_max(
                                Pos2::new(full.left() + w, full.top() + h),
                                full.max,
                            )),
                        )
                    }
                };
                if let Some(r) = plan {
                    self.plan_view(ui, ctx, r);
                }
                if let Some(r) = prof {
                    self.profile_view(ui, ctx, r);
                }
                if let Some(r) = d3 {
                    self.view_3d(ui, ctx, r);
                }
                self.dividers(ui, full);
                self.sync_views();
                if charts_h > 0.0 {
                    let area = Rect::from_min_max(
                        Pos2::new(whole.min.x, whole.max.y - table_h - charts_h),
                        Pos2::new(whole.max.x, whole.max.y - table_h),
                    );
                    self.charts_dock(ui, area, (whole.height() * 0.7).max(240.0));
                }
                if table_h > 0.0 {
                    let area = Rect::from_min_max(Pos2::new(whole.min.x, whole.max.y - table_h), whole.max);
                    self.table_window(ui, area, (whole.height() * 0.75).max(220.0));
                }
            });
    }

    /// Las barras entre las vistas, que se arrastran para cambiar su tamaño cuando se muestran dos
    /// o más.
    fn dividers(&mut self, ui: &mut egui::Ui, full: Rect) {
        let t = self.tokens();
        let bar = |ui: &mut egui::Ui, id: &str, r: Rect, vertical: bool| -> Option<Pos2> {
            let resp = ui.interact(r, ui.id().with(id), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if vertical {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
                ui.painter().rect_filled(r, 0.0, t.accent.gamma_multiply(0.5));
            }
            resp.dragged().then(|| resp.interact_pointer_pos()).flatten()
        };
        let frac = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi);
        match self.layout {
            Layout::PlanProfile => {
                let y = full.top() + full.height() * self.split[0];
                let r = Rect::from_min_max(Pos2::new(full.left(), y - 4.0), Pos2::new(full.right(), y + 1.0));
                if let Some(p) = bar(ui, "split_h", r, false) {
                    self.split[0] = frac((p.y - full.top()) / full.height().max(1.0), 0.15, 0.85);
                }
            }
            Layout::All => {
                let x = full.left() + full.width() * self.split[1];
                let y = full.top() + full.height() * self.split[2];
                let rv = Rect::from_min_max(Pos2::new(x - 4.0, full.top()), Pos2::new(x + 1.0, full.bottom()));
                let rh = Rect::from_min_max(Pos2::new(x + 1.0, y - 4.0), Pos2::new(full.right(), y + 1.0));
                if let Some(p) = bar(ui, "split_v", rv, true) {
                    self.split[1] = frac((p.x - full.left()) / full.width().max(1.0), 0.2, 0.8);
                }
                if let Some(p) = bar(ui, "split_r", rh, false) {
                    self.split[2] = frac((p.y - full.top()) / full.height().max(1.0), 0.15, 0.85);
                }
            }
            _ => {}
        }
    }

    fn frame_title(&self, ui: &egui::Ui, rect: Rect, title: &str) {
        let t = self.tokens();
        let p = ui.painter_at(rect);
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, t.border),
            egui::StrokeKind::Inside,
        );
        // el rótulo («Planta · Zoom · RGB») no se escribe: lo que dice ya está en la barra de estado
        let _ = title;
    }

    fn plan_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
        let t = self.tokens();
        let (w, h) = (
            rect.width().max(8.0) as usize,
            rect.height().max(8.0) as usize,
        );
        self.view_px = (w, h);
        let resp = ui.interact(rect, ui.id().with("plan"), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, color32(self.style.background));
        let store = self.store.clone();
        if store.is_none() && self.refs.is_empty() {
            let opening = self.img_jobs.first().map(|j| {
                let name = j.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                format!("Abriendo «{name}»… {:.0} s", j.started.elapsed().as_secs_f64())
            });
            let msg = if self.loading.is_some() {
                "Cargando la nube…".to_string()
            } else if let Some(m) = opening {
                m
            } else {
                "Abre una nube LAS/LAZ con «Abrir», o arrástrala a esta ventana".to_string()
            };
            halo::text(&painter, 
                rect.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(14.0),
                t.weak,
            );
        }
        self.plan_px = (w, h);
        if self.plan_fit {
            if let Some(s) = &store {
                self.plan = Plan::fit(s.bounds, w, h);
                self.plan_fit = false;
                self.plan_3d = Some([self.plan.cx, self.plan.cy, self.plan.scale]);
            } else if let Some(b) = self.refs_bounds() {
                // un punto solo no tiene extensión: recibe una ventana de 40 m
                let pad = if (b[2] - b[0]).max(b[3] - b[1]) < 1e-6 {
                    20.0
                } else {
                    0.0
                };
                self.plan = Plan::fit(
                    [b[0] - pad, b[1] - pad, 0.0, b[2] + pad, b[3] + pad, 0.0],
                    w,
                    h,
                );
                self.plan_fit = false;
                self.plan_3d = Some([self.plan.cx, self.plan.cy, self.plan.scale]);
            }
        }
        if !self.plan_fit
            && self.img_jobs.is_empty()
            && self.loading.is_none()
            && let Some(p) = self.forced_view.take()
        {
            self.plan = p;
            self.relink_3d();
        }
        let origin = rect.min.to_vec2();
        let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        if let Some(p) = pointer {
            self.cursor_map = Some(self.plan.to_map(
                f64::from(p.x - rect.left()),
                f64::from(p.y - rect.top()),
                w,
                h,
            ));
        }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc.abs() > 0.5
                && let Some(p) = pointer
            {
                self.plan.zoom_at(
                    1.0015f64.powf(f64::from(sc)),
                    f64::from(p.x - rect.left()),
                    f64::from(p.y - rect.top()),
                    w,
                    h,
                );
                self.touch();
            }
        }
        // desplazar: arrastre con el botón central o el derecho, o la herramienta Desplazar
        let pan_drag = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || ((self.nav == Nav::Pan || ui.input(|i| i.key_down(Key::Space)))
                && resp.dragged_by(egui::PointerButton::Primary));
        if pan_drag {
            let d = resp.drag_delta();
            self.plan.cx -= f64::from(d.x) / self.plan.scale;
            self.plan.cy += f64::from(d.y) / self.plan.scale;
            self.touch();
        }
        if resp.middle_clicked() {
            self.zoom_back();
        }
        let to_map = |s: &Self, p: Pos2| {
            s.plan.to_map(
                f64::from(p.x - rect.left()),
                f64::from(p.y - rect.top()),
                w,
                h,
            )
        };
        if resp.drag_started_by(egui::PointerButton::Primary) {
            // egui da el arrastre por empezado cuando el puntero ya se ha movido
            self.drag_start = ui.input(|i| i.pointer.press_origin()).or_else(|| resp.interact_pointer_pos());
        }
        let click = if resp.clicked() {
            resp.interact_pointer_pos()
        } else {
            None
        };
        let right_click = if resp.secondary_clicked() {
            resp.interact_pointer_pos()
        } else {
            None
        };
        match self.nav {
            Nav::Zoom => {
                if resp.drag_stopped_by(egui::PointerButton::Primary) {
                    if let (Some(a), Some(b)) = (self.drag_start, resp.interact_pointer_pos())
                        && (a - b).length() > 6.0
                    {
                        let (m1, m2) = (to_map(self, a), to_map(self, b));
                        let bounds = [
                            m1.0.min(m2.0),
                            m1.1.min(m2.1),
                            0.0,
                            m1.0.max(m2.0),
                            m1.1.max(m2.1),
                            0.0,
                        ];
                        let p = Plan::fit(bounds, w, h);
                        self.zoom_to(Plan {
                            scale: p.scale / 0.96,
                            ..p
                        });
                    }
                    self.drag_start = None;
                } else if let Some(p) = click {
                    self.prev_plans.push(self.plan);
        self.next_plans.clear();
                    self.plan.zoom_at(
                        2.0,
                        f64::from(p.x - rect.left()),
                        f64::from(p.y - rect.top()),
                        w,
                        h,
                    );
                } else if let Some(p) = right_click {
                    self.prev_plans.push(self.plan);
        self.next_plans.clear();
                    self.plan.zoom_at(
                        0.5,
                        f64::from(p.x - rect.left()),
                        f64::from(p.y - rect.top()),
                        w,
                        h,
                    );
                }
            }
            Nav::Pan | Nav::SelAbove | Nav::SelBelow | Nav::SelNear | Nav::ClassLine => {}
            Nav::SelRect
            | Nav::SelPoly
            | Nav::SelLasso
            | Nav::SelCircle
            | Nav::SelBrush
            | Nav::SelBrushSq
            | Nav::SelPlane
            | Nav::SelWand => {
                if store.is_some() {
                    self.plan_select(ctx, &resp, rect, w, h)
                }
            }
            Nav::Query => {
                if let Some(p) = click {
                    let m = to_map(self, p);
                    let tol = 6.0 / self.plan.scale;
                    let shown = self.shown_plan_store(store.as_ref(), w, h);
                    self.query = shown
                        .as_ref()
                        .and_then(|s| view::nearest_point(s, &self.style, m.0, m.1, tol));
                    let mut items = Vec::new();
                    self.query_mark = None;
                    if let Some((i, store)) = self.query.zip(shown.as_ref()).filter(|(i, s)| *i < s.len()) {
                        let name = self.ctable.name(store.class[i]).to_string();
                        self.query_mark = Some(store.xyz(i));
                        items.push(identify::Found { title: "Punto de la nube".into(), lines: store.describe(i, &name) });
                    }
                    items.extend(self.identify(m.0, m.1, tol));
                    self.ident.set(items);
                    self.query_web_layers(ctx, m, 1.0 / self.plan.scale);
                }
            }
            Nav::Measure => {
                if let Some(p) = click {
                    let m = to_map(self, p);
                    let tol = 6.0 / self.plan.scale;
                    let z = self
                        .shown_plan_store(store.as_ref(), w, h)
                        .as_ref()
                        .and_then(|s| {
                            view::nearest_point(s, &self.style, m.0, m.1, tol).map(|i| s.xyz(i)[2])
                        })
                        .unwrap_or(f64::NAN);
                    self.measure.push([m.0, m.1, z]);
                }
                if right_click.is_some() {
                    self.measure.clear();
                }
            }
            Nav::Coords => {
                if let Some(p) = click {
                    let m = to_map(self, p);
                    self.capture_coord(ctx, m);
                }
            }
            Nav::Region => {
                let ends = if resp.drag_stopped_by(egui::PointerButton::Primary) {
                    self.drag_start.take().zip(resp.interact_pointer_pos())
                } else {
                    click.map(|p| (p, p))
                };
                if let Some((a, b)) = ends {
                    let (m1, m2) = (to_map(self, a), to_map(self, b));
                    self.region_start(ctx, [m1.0.min(m2.0), m1.1.min(m2.1), m1.0.max(m2.0), m1.1.max(m2.1)]);
                }
            }
            Nav::Density => {
                if resp.drag_stopped_by(egui::PointerButton::Primary) {
                    if let (Some(a), Some(b), Some(s)) =
                        (self.drag_start, resp.interact_pointer_pos(), &store)
                    {
                        let (m1, m2) = (to_map(self, a), to_map(self, b));
                        let r = [
                            m1.0.min(m2.0),
                            m1.1.min(m2.1),
                            m1.0.max(m2.0),
                            m1.1.max(m2.1),
                        ];
                        let (n, area, d) = view::density(s, &self.style, r);
                        self.density = Some(format!(
                            "Densidad: {n} puntos en {area:.1} m² = {d:.2} pts/m²"
                        ));
                    }
                    self.drag_start = None;
                }
            }
            Nav::Profile => {
                if let Some(p) = click {
                    let m = to_map(self, p);
                    self.profile_clicks.push([m.0, m.1]);
                    if self.profile_clicks.len() == 3 {
                        let (a, b, c) = (
                            self.profile_clicks[0],
                            self.profile_clicks[1],
                            self.profile_clicks[2],
                        );
                        let bx = ProfileBox { a, b, width: 1.0 };
                        let (_, across) = bx.local(c[0], c[1]);
                        self.profile_width = (across.abs() * 2.0).max(1.0);
                        self.profile = Some(ProfileBox {
                            a,
                            b,
                            width: self.profile_width,
                        });
                        self.profile_clicks.clear();
                        self.profile_axis = None;
                        if self.layout == Layout::Plan {
                            self.layout = Layout::PlanProfile;
                        }
                        if let Some(n) = self.pending_nav.take() {
                            self.nav = n;
                        }
                    }
                }
                if right_click.is_some() {
                    self.profile_clicks.clear();
                }
            }
            Nav::Digitize | Nav::VecSelect | Nav::VecVertex | Nav::VecMove => {
                self.vector_tool(&resp, rect, w, h)
            }
        }
        let interactive = Instant::now() < self.moving_until;
        let (lo, hi) = (
            self.plan.to_map(0.0, h as f64, w, h),
            self.plan.to_map(w as f64, 0.0, w, h),
        );
        self.update_detail(ctx, [lo.0, lo.1, hi.0, hi.1], interactive);
        if let Some(store) = &store {
            // con zoom sobre nubes COPC la ventana se dibuja con sus propios puntos, más densos
            // con un foco, la ventana del foco se dibuja aunque la vista sea mayor que ella
            let detail = self
                .plan_detail([lo.0, lo.1, hi.0, hi.1])
                .map(|d| (d.store.clone(), d.spacing, d.id));
            let shown: &Arc<PointStore> = detail.as_ref().map_or(store, |d| &d.0);
            let thin = if interactive && shown.len() > 1_500_000 {
                shown.len() / 1_500_000 + 1
            } else {
                1
            };
            self.style.thin = thin;
            self.style.transparent = true;
            let key = hash_of((
                self.style_key(),
                w,
                h,
                self.plan.cx.to_bits(),
                self.plan.cy.to_bits(),
                self.plan.scale.to_bits(),
                // una ventana de detalle recién llegada puede no tener aún la altura sobre el
                // suelo: al calcularla la imagen debe rehacerse
                (detail.as_ref().map(|d| d.2), shown.hag.len()),
            ));
            if self.tex_plan.as_ref().is_none_or(|t| t.1 != key) {
                let mut st = self.style.clone();
                if let Some(d) = &detail {
                    st.spacing = d.1;
                }
                let img = view::render_plan(shown, &self.plan, w, h, &st);
                match &mut self.tex_plan {
                    Some((tex, k)) => {
                        tex.set(
                            egui::ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.rgba),
                            egui::TextureOptions::NEAREST,
                        );
                        *k = key;
                    }
                    None => {
                        self.tex_plan = Some((
                            to_texture(ctx, "plan", &img, egui::TextureOptions::NEAREST),
                            key,
                        ))
                    }
                }
            }
            self.style.thin = 1;
        }
        if interactive {
            ctx.request_repaint_after(Duration::from_millis(170));
        }
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        self.update_images(ctx, w, h);
        // las capas bajo las nubes de puntos, luego las nubes y luego las capas encima
        if self.rasters_over && self.loading.is_none() && !self.refs.is_empty() {
            self.cloud_slot = 0;
        }
        let slot = self.cloud_slot.min(self.refs.len());
        // el mapa base va bajo todo
        let project = if self.basemap.as_ref().is_some_and(|b| b.on || b.web.iter().any(|l| l.on)) {
            self.project_crs()
        } else {
            None
        };
        let plan_now = self.plan;
        // el aviso del mapa base se dibuja después de la nube, para que no lo tape
        let basemap_painter = if self.swipe.on && self.swipe.basemap {
            painter.with_clip_rect(self.swipe.open_side(rect))
        } else {
            painter.clone()
        };
        let basemap_note = match &mut self.basemap {
            Some(bm) => bm.paint(ctx, &basemap_painter, &plan_now, rect, w, h, project),
            None => None,
        };
        self.paint_layers(&painter, rect, w, h, 0..slot);
        if let Some(store) = &store {
            if self.tin_on || self.contours_on {
                self.paint_tin(ctx, &painter, store, rect, w, h);
            }
            // el TIN y las curvas de nivel quedan donde estarían los puntos
            if self.show_points
                && !(self.tin_on || self.contours_on)
                && let Some((tex, _)) = &self.tex_plan
            {
                if self.swipe.on && self.swipe.cloud {
                    painter.with_clip_rect(self.swipe.open_side(rect)).image(tex.id(), rect, uv, Color32::WHITE);
                } else {
                    painter.image(tex.id(), rect, uv, Color32::WHITE);
                }
            }
        }
        if let Some(msg) = basemap_note {
            let galley = painter.layout(msg, egui::FontId::proportional(12.0), Color32::from_rgb(255, 205, 110), (rect.width() - 20.0).max(80.0));
            let at = rect.left_top() + Vec2::new(10.0, 26.0);
            painter.rect_filled(Rect::from_min_size(at - Vec2::new(4.0, 2.0), galley.size() + Vec2::new(8.0, 4.0)), 4.0, Color32::from_black_alpha(190));
            painter.galley(at, galley, Color32::WHITE);
        }
        let m2s = |s: &Self, x: f64, y: f64| {
            let (px, py) = s.plan.to_screen(x, y, w, h);
            Pos2::new(px as f32, py as f32) + origin
        };
        self.paint_layers(&painter, rect, w, h, slot..self.refs.len());
        self.swipe_line(ui, &painter, rect);
        // las etiquetas van sobre todas las capas y sobre las nubes
        self.paint_vector_labels(&painter, rect, w, h, 0..self.refs.len());
        self.paint_draft(&painter, pointer, rect, w, h);
        // la caja marca lo que muestra la ventana del perfil: sin esa ventana no se dibuja
        let profile_shown = matches!(self.layout, Layout::PlanProfile | Layout::All);
        // cursor sincronizado: la planta da una posición al perfil y recibe el punto que señala
        if profile_shown
            && self.profile.is_some()
            && let Some(p) = resp.hover_pos()
        {
            let m = to_map(self, p);
            self.hover_next = Some(Hover::Plan([m.0, m.1]));
        }
        if let Some(Hover::Point(p)) = self.hover {
            let c = m2s(self, p[0], p[1]);
            let col = Color32::from_rgb(0, 220, 255);
            painter.circle_stroke(c, 6.0, Stroke::new(1.5, col));
            painter.line_segment([c - Vec2::new(10.0, 0.0), c + Vec2::new(10.0, 0.0)], Stroke::new(1.0, col));
            painter.line_segment([c - Vec2::new(0.0, 10.0), c + Vec2::new(0.0, 10.0)], Stroke::new(1.0, col));
        }
        if let Some(bx) = self.profile.as_ref().filter(|_| profile_shown) {
            let l = bx.length().max(1e-9);
            let (nx, ny) = (
                -(bx.b[1] - bx.a[1]) / l * bx.width / 2.0,
                (bx.b[0] - bx.a[0]) / l * bx.width / 2.0,
            );
            let c = [
                [bx.a[0] + nx, bx.a[1] + ny],
                [bx.b[0] + nx, bx.b[1] + ny],
                [bx.b[0] - nx, bx.b[1] - ny],
                [bx.a[0] - nx, bx.a[1] - ny],
                [bx.a[0] + nx, bx.a[1] + ny],
            ];
            painter.add(egui::Shape::line(
                c.iter().map(|p| m2s(self, p[0], p[1])).collect(),
                Stroke::new(self.line_weight, Color32::from_rgb(255, 80, 80)),
            ));
            painter.line_segment(
                [m2s(self, bx.a[0], bx.a[1]), m2s(self, bx.b[0], bx.b[1])],
                Stroke::new(1.0, Color32::from_rgb(255, 80, 80)),
            );
        }
        for (k, c) in self.profile_clicks.iter().enumerate() {
            painter.circle_filled(m2s(self, c[0], c[1]), 4.0, Color32::from_rgb(255, 80, 80));
            if k > 0 {
                painter.line_segment(
                    [
                        m2s(
                            self,
                            self.profile_clicks[k - 1][0],
                            self.profile_clicks[k - 1][1],
                        ),
                        m2s(self, c[0], c[1]),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(255, 80, 80)),
                );
            }
        }
        if !self.measure.is_empty() {
            // en una vista en grados las distancias y el área se calculan en metros
            let geographic = self.project_crs().is_some_and(hipso_core::crs::is_geographic);
            let metric = if geographic { degrees_to_metres(&self.measure) } else { self.measure.clone() };
            let (mut total, mut total3) = (0.0, 0.0);
            for k in 0..self.measure.len() {
                let p = self.measure[k];
                painter.circle_filled(m2s(self, p[0], p[1]), 3.5, Color32::from_rgb(120, 255, 120));
                if k > 0 {
                    let q = self.measure[k - 1];
                    painter.line_segment(
                        [m2s(self, q[0], q[1]), m2s(self, p[0], p[1])],
                        Stroke::new(self.line_weight, Color32::from_rgb(120, 255, 120)),
                    );
                    let (a, b) = (metric[k], metric[k - 1]);
                    let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                    total += d;
                    let dz = if p[2].is_nan() || q[2].is_nan() {
                        0.0
                    } else {
                        p[2] - q[2]
                    };
                    total3 += (d * d + dz * dz).sqrt();
                }
            }
            if self.measure.len() >= 2 {
                let l = self.measure[self.measure.len() - 1];
                let pos = m2s(self, l[0], l[1]) + Vec2::new(10.0, -10.0);
                let q = self.measure[self.measure.len() - 2];
                let dz = if l[2].is_nan() || q[2].is_nan() {
                    f64::NAN
                } else {
                    l[2] - q[2]
                };
                let mut lines = vec![
                    format!(
                        "Último tramo {:.2} m   Total {:.2} m",
                        {
                            let (a, b) = (metric[metric.len() - 1], metric[metric.len() - 2]);
                            (a[0] - b[0]).hypot(a[1] - b[1])
                        },
                        total
                    ),
                    format!(
                        "3D {:.2} m   Δz {}",
                        total3,
                        if dz.is_nan() {
                            "—".into()
                        } else {
                            format!("{dz:+.2} m")
                        }
                    ),
                ];
                let area = polygon_text(&metric);
                if !area.is_empty() {
                    lines.push(area.trim_start_matches([' ', '|']).trim().to_string());
                }
                let size = Vec2::new(
                    lines
                        .iter()
                        .map(|l| painter.layout_no_wrap(l.clone(), FontId::proportional(12.0), Color32::WHITE).size().x)
                        .fold(0.0, f32::max)
                        + 16.0,
                    lines.len() as f32 * 17.0 + 10.0,
                );
                // junto al último punto, dentro de la vista
                let mut at = pos - Vec2::new(0.0, size.y);
                at.x = at.x.min(rect.right() - size.x - 6.0).max(rect.left() + 6.0);
                at.y = at.y.max(rect.top() + 6.0).min(rect.bottom() - size.y - 6.0);
                let card = Rect::from_min_size(at, size);
                painter.rect_filled(card, 4.0, Color32::from_black_alpha(190));
                for (k, l) in lines.iter().enumerate() {
                    painter.text(
                        card.min + Vec2::new(8.0, 5.0 + k as f32 * 17.0),
                        Align2::LEFT_TOP,
                        l,
                        FontId::proportional(12.0),
                        Color32::from_rgb(120, 255, 120),
                    );
                }
            }
        }
        self.paint_coords(&painter, |x, y| m2s(self, x, y));
        if let Some(p) = self.query_mark {
            painter.circle_stroke(m2s(self, p[0], p[1]), 7.0, Stroke::new(2.0, Color32::WHITE));
        }
        if let Some(r) = self.region.rect {
            let r = Rect::from_two_pos(m2s(self, r[0], r[1]), m2s(self, r[2], r[3]));
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, t.accent), egui::StrokeKind::Outside);
        }
        if let (Some(a), Some(p), true) = (
            self.drag_start,
            resp.interact_pointer_pos(),
            matches!(self.nav, Nav::Zoom | Nav::Density | Nav::Region),
        ) && resp.dragged_by(egui::PointerButton::Primary)
        {
            let r = Rect::from_two_pos(a, p);
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
            painter.rect_filled(r, 0.0, t.accent.gamma_multiply(0.15));
        }
        if editing::is_select(self.nav) {
            self.paint_plan_select(&painter, rect, w, h, &resp);
        }
        let bar_m = {
            let target = 120.0 / self.plan.scale;
            let p10 = 10f64.powf(target.log10().floor());
            [1.0, 2.0, 5.0, 10.0]
                .iter()
                .map(|k| k * p10)
                .filter(|v| *v <= target * 1.2)
                .fold(p10, f64::max)
        };
        let bar_px = (bar_m * self.plan.scale) as f32;
        let y = rect.bottom() - 18.0;
        let x0 = rect.left() + 14.0;
        painter.line_segment(
            [Pos2::new(x0, y), Pos2::new(x0 + bar_px, y)],
            Stroke::new(2.0, Color32::WHITE),
        );
        halo::text(&painter, 
            Pos2::new(x0, y - 4.0),
            Align2::LEFT_BOTTOM,
            format!("{} m", bar_m),
            FontId::proportional(11.0),
            Color32::WHITE,
        );
        self.frame_title(
            ui,
            rect,
            &format!(
                "Planta · {} · {}",
                self.nav.name(),
                colormodes::title(self.style.color_by)
            ),
        );
    }

    /// La leyenda de las nubes, que se muestra en el contenido: las clases presentes al colorear
    /// por clasificación, los tipos de retorno o los puntos de la rampa.
    fn cloud_legend(&self) -> Vec<(String, [u8; 3])> {
        match self.style.color_by {
            ColorBy::Class | ColorBy::ClassIntensity => (0..256usize)
                .filter(|c| self.class_counts[*c] > 0)
                .map(|c| {
                    (
                        format!("{c} {}", self.ctable.name(c as u8)),
                        self.style.class_colors[c],
                    )
                })
                .collect(),
            ColorBy::Return => view::RETURN_COLORS
                .iter()
                .map(|(n, c)| (n.to_string(), *c))
                .collect(),
            // las rampas: de arriba (extremo alto) a abajo (extremo bajo)
            ColorBy::HeightAboveGround => [1.0f32, 0.75, 0.5, 0.25, 0.0]
                .iter()
                .map(|t| {
                    (
                        format!("{:.0} m", f64::from(*t) * self.style.hag_max),
                        view::ramp_color(*t, false),
                    )
                })
                .collect(),
            ColorBy::ScanAngle => [1.0f32, 0.75, 0.5, 0.25, 0.0]
                .iter()
                .map(|t| {
                    (
                        format!("{:+.0}°", (t - 0.5) * 2.0 * view::SCAN_ANGLE_MAX),
                        view::ramp_color(*t, false),
                    )
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Muestra en la ventana de consulta el punto de la nube tocado en el perfil o en el 3D.
    fn query_found(&mut self, hit: Option<(std::sync::Arc<PointStore>, usize)>) {
        let mut items = Vec::new();
        self.query_mark = None;
        if let Some((store, i)) = hit {
            let name = self.ctable.name(store.class[i]).to_string();
            self.query_mark = Some(store.xyz(i));
            items.push(identify::Found { title: "Punto de la nube".into(), lines: store.describe(i, &name) });
        }
        self.ident.set(items);
        self.ident_web.clear();
    }

    fn paint_tin(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        store: &PointStore,
        rect: Rect,
        w: usize,
        h: usize,
    ) {
        let key = hash_of((
            self.rev,
            self.tin_classes,
            self.style.color_by as u8,
            self.style.zmin.to_bits(),
            self.style.zmax.to_bits(),
        ));
        let ckey = hash_of((self.contour_iv.to_bits(), key));
        if self.tin.as_ref().is_none_or(|t| t.key != key) {
            match view::surface(store, self.tin_classes, 1400) {
                Ok(grid) => {
                    let img = view::shade(&grid, &self.style, 315.0, 45.0, true);
                    let tex = to_texture(ctx, "tin", &img, egui::TextureOptions::LINEAR);
                    self.tin = Some(Tin {
                        grid,
                        tex,
                        contours: Vec::new(),
                        key,
                        contour_key: 0,
                    });
                }
                Err(e) => {
                    self.log(format!("TIN: {e}"));
                    self.tin_on = false;
                    return;
                }
            }
        }
        let (on, contours_on, iv) = (self.tin_on, self.contours_on, self.contour_iv);
        let (lw, origin) = (self.line_weight, rect.min.to_vec2());
        let Some(tin) = &mut self.tin else { return };
        if contours_on && tin.contour_key != ckey {
            tin.contours = view::contours(&tin.grid, iv);
            tin.contour_key = ckey;
        }
        let g = &tin.grid;
        let clip = painter.with_clip_rect(rect);
        if on {
            let (a, b) = (
                self.plan
                    .to_screen(g.x0, g.y0 + g.rows as f64 * g.cell, w, h),
                self.plan
                    .to_screen(g.x0 + g.cols as f64 * g.cell, g.y0, w, h),
            );
            let rr = Rect::from_min_max(
                Pos2::new(a.0 as f32, a.1 as f32) + origin,
                Pos2::new(b.0 as f32, b.1 as f32) + origin,
            );
            clip.image(
                tin.tex.id(),
                rr,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if contours_on {
            let line = Color32::from_rgba_unmultiplied(250, 250, 250, 200);
            for s in &tin.contours {
                let (a, b) = (
                    self.plan.to_screen(s[0], s[1], w, h),
                    self.plan.to_screen(s[2], s[3], w, h),
                );
                let thick = (s[4] / (iv * 5.0)).fract().abs() < 1e-6;
                clip.line_segment(
                    [
                        Pos2::new(a.0 as f32, a.1 as f32) + origin,
                        Pos2::new(b.0 as f32, b.1 as f32) + origin,
                    ],
                    Stroke::new(if thick { lw * 0.75 } else { lw * 0.4 }, line),
                );
            }
        }
    }

    /// Cada capa ráster visible muestreada a lo largo del eje del perfil: `(nombre, [[a lo largo,
    /// z], ..])`, con una z NaN donde el ráster no tiene datos.
    fn terrain_profile(&self, bx: &view::ProfileBox) -> Vec<(String, Vec<[f64; 2]>)> {
        let len = bx.length();
        if len <= 0.0 {
            return Vec::new();
        }
        let (ux, uy) = ((bx.b[0] - bx.a[0]) / len, (bx.b[1] - bx.a[1]) / len);
        self.refs
            .iter()
            .filter(|r| r.visible)
            .filter_map(|r| match &r.kind {
                RefKind::Raster { grid, full, .. } => Some((&r.name, full.as_deref().unwrap_or(grid))),
                _ => None,
            })
            .filter_map(|(name, g)| {
                let n = ((len / (g.cell / 2.0)).ceil() as usize).clamp(2, 4000);
                let v: Vec<[f64; 2]> = (0..=n)
                    .map(|i| {
                        let u = len * i as f64 / n as f64;
                        let z = g
                            .sample(bx.a[0] + ux * u, bx.a[1] + uy * u)
                            .map_or(f64::NAN, f64::from);
                        [u, z]
                    })
                    .collect();
                v.iter().any(|p| p[1].is_finite()).then(|| (name.clone(), v))
            })
            .collect()
    }

    fn profile_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
        let t = self.tokens();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, color32(self.style.background));
        let resp = ui.interact(rect, ui.id().with("prof"), Sense::click_and_drag());
        self.profile_rect = Some(rect);
        let (w, h) = (
            rect.width().max(8.0) as usize,
            rect.height().max(8.0) as usize,
        );
        if let Some(p) = &mut self.profile {
            p.width = self.profile_width;
        }
        let pstore = self.profile.and_then(|b| self.profile_store(ctx, &b));
        if let (Some(store), Some(bx)) = (pstore, self.profile) {
            if resp.hovered() {
                // la rueda llega repartida en varios fotogramas: se acumula y cada 30 puntos (una
                // muesca de ratón son 40) es un paso; al acabar el giro se olvida lo que sobre
                let scrolled = ui.input(|i| i.smooth_scroll_delta.y);
                self.prof_scroll += scrolled;
                let notches = (self.prof_scroll / 30.0).trunc();
                self.prof_scroll -= notches * 30.0;
                if scrolled.abs() < 0.01 {
                    self.prof_scroll = 0.0;
                }
                let arrows = ui.input(|i| i.key_pressed(Key::ArrowUp)) as i32
                    - ui.input(|i| i.key_pressed(Key::ArrowDown)) as i32;
                let k = if notches != 0.0 {
                    notches as i32
                } else {
                    arrows
                };
                if k != 0 {
                    let step = match self.profile_step {
                        ProfileStep::Half => 0.5 * bx.width,
                        ProfileStep::AlmostFull => 0.95 * bx.width,
                        ProfileStep::Full => bx.width,
                        ProfileStep::Fixed => self.profile_step_m.max(0.01),
                    };
                    let along = match &self.profile_axis {
                        Some(axis) => view::axis_section(
                            axis,
                            self.profile_s + f64::from(k) * step,
                            bx.length(),
                            bx.width,
                        ),
                        None => None,
                    };
                    self.profile = Some(match along {
                        Some((nb, s)) => {
                            self.profile_s = s;
                            nb
                        }
                        None => bx.shifted(f64::from(k) * step),
                    });
                }
            }
            let bx = self.profile.unwrap_or(bx);
            self.style.thin = 1;
            self.style.transparent = false;
            let terrain = self.terrain_profile(&bx);
            let extra = terrain
                .iter()
                .flat_map(|(_, v)| v.iter().map(|p| p[1]).filter(|z| z.is_finite()))
                .fold(None, |a: Option<(f64, f64)>, z| {
                    Some(a.map_or((z, z), |a| (a.0.min(z), a.1.max(z))))
                });
            let key = hash_of((
                extra.map(|e| (e.0.to_bits(), e.1.to_bits())),
                self.style_key(),
                w,
                h,
                bx.a[0].to_bits(),
                bx.a[1].to_bits(),
                bx.b[0].to_bits(),
                bx.b[1].to_bits(),
                bx.width.to_bits(),
                Arc::as_ptr(&store) as usize,
                store.hag.len(),
            ));
            if self.tex_prof.as_ref().is_none_or(|t| t.1 != key) {
                let (img, lo, hi, n_inside) =
                    view::render_profile(&store, &bx, w, h, &self.style, extra);
                self.prof_count = n_inside;
                match &mut self.tex_prof {
                    Some((tex, k, l, hh)) => {
                        tex.set(
                            egui::ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.rgba),
                            egui::TextureOptions::NEAREST,
                        );
                        (*k, *l, *hh) = (key, lo, hi);
                    }
                    None => {
                        self.tex_prof = Some((
                            to_texture(ctx, "prof", &img, egui::TextureOptions::NEAREST),
                            key,
                            lo,
                            hi,
                        ))
                    }
                }
            }
            if self.show_points
                && let Some((tex, _, lo, hi)) = &self.tex_prof
            {
                painter.image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                let datos = format!(
                    "Z {lo:.1} – {hi:.1} m · longitud {:.1} m · ancho {:.1} m · {} puntos{}{}",
                    bx.length(),
                    bx.width,
                    self.prof_count,
                    if store.stride > 1 {
                        format!(" (1 de cada {})", store.stride)
                    } else {
                        String::new()
                    },
                    if self.profile_loading() {
                        " · leyendo todos…"
                    } else {
                        ""
                    }
                );
                // la ayuda del corte perpendicular solo se añade si cabe sin pisar el título «Perfil»
                let font = FontId::proportional(11.5);
                let completo = format!("{datos} · Mayús+clic: corte perpendicular (Mayús+clic derecho: volver)");
                let ancho = |texto: &str| {
                    painter
                        .layout_no_wrap(texto.to_owned(), font.clone(), t.weak)
                        .size()
                        .x
                };
                let hueco = rect.width() - 70.0;
                let texto = if ancho(&completo) <= hueco { completo } else { datos };
                if ancho(&texto) <= hueco {
                    halo::text(&painter, rect.right_top() + Vec2::new(-8.0, 6.0), Align2::RIGHT_TOP, texto, font, t.weak);
                }
            }
            if let Some((_, _, lo, hi)) = &self.tex_prof {
                let (lo, hi, len) = (*lo, *hi, bx.length().max(1e-9));
                let k = (w as f64 / len).min(h as f64 / (hi - lo));
                let (ox, oy) = (
                    (w as f64 - len * k) / 2.0,
                    (h as f64 - (hi - lo) * k) / 2.0,
                );
                let at = |p: &[f64; 2]| {
                    Pos2::new(
                        rect.min.x + ((ox + p[0] * k) * f64::from(rect.width()) / w as f64) as f32,
                        rect.min.y
                            + ((h as f64 - oy - (p[1] - lo) * k) * f64::from(rect.height())
                                / h as f64) as f32,
                    )
                };
                if self.prof_grid {
                    let step = aba_plots::nice_step(hi - lo, 6.0);
                    let line = Stroke::new(1.0, t.weak.gamma_multiply(0.35));
                    let mut z = (lo / step).ceil() * step;
                    while z <= hi {
                        let y = at(&[0.0, z]).y;
                        painter.line_segment(
                            [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
                            line,
                        );
                        halo::text(&painter, 
                            Pos2::new(rect.min.x + 4.0, y - 1.0),
                            Align2::LEFT_BOTTOM,
                            aba_plots::tick_text(z, step),
                            FontId::proportional(11.0),
                            t.weak,
                        );
                        z += step;
                    }
                }
                const COLORS: [Color32; 4] = [
                    Color32::from_rgb(255, 160, 0),
                    Color32::from_rgb(0, 200, 255),
                    Color32::from_rgb(255, 80, 200),
                    Color32::from_rgb(120, 255, 80),
                ];
                for (i, (name, v)) in terrain.iter().enumerate() {
                    let c = COLORS[i % COLORS.len()];
                    for s in v.windows(2) {
                        if s[0][1].is_finite() && s[1][1].is_finite() {
                            painter.line_segment([at(&s[0]), at(&s[1])], Stroke::new(2.0, c));
                        }
                    }
                    halo::text(&painter, 
                        rect.right_bottom() + Vec2::new(-8.0, -6.0 - 15.0 * i as f32),
                        Align2::RIGHT_BOTTOM,
                        format!("— {name}"),
                        FontId::proportional(12.0),
                        c,
                    );
                }
                if let Some(p) = self.query_mark {
                    let (u, t) = bx.local(p[0], p[1]);
                    if u >= 0.0 && u <= len && t.abs() <= bx.width / 2.0 {
                        painter.circle_stroke(at(&[u, p[2]]), 7.0, Stroke::new(2.0, Color32::WHITE));
                    }
                }
            }
            if self.profile_loading() {
                halo::text(&painter, 
                    rect.left_bottom() + Vec2::new(10.0, -8.0),
                    Align2::LEFT_BOTTOM,
                    "⏳ Leyendo todos los puntos de la zona; ahora se ven solo los de pantalla…",
                    FontId::proportional(12.0),
                    t.accent,
                );
            }
            if let Some((_, _, lo, hi)) = &self.tex_prof {
                let (lo, hi) = (*lo, *hi);
                self.profile_select(ctx, &painter, &resp, rect, bx, (lo, hi));
                // cursor sincronizado y corte perpendicular, con la misma transformación que el dibujo
                {
                    let len = bx.length().max(1e-9);
                    let k = (w as f64 / len).min(h as f64 / (hi - lo));
                    let (ox, oy) = (
                        (w as f64 - len * k) / 2.0,
                        (h as f64 - (hi - lo) * k) / 2.0,
                    );
                    let (sx, sy) = (
                        w as f64 / f64::from(rect.width()),
                        h as f64 / f64::from(rect.height()),
                    );
                    let (dx, dy) = ((bx.b[0] - bx.a[0]) / len, (bx.b[1] - bx.a[1]) / len);
                    let at_u = |u: f64| [bx.a[0] + u * dx, bx.a[1] + u * dy];
                    let col = Color32::from_rgb(0, 220, 255);
                    if let Some(pos) = resp.hover_pos() {
                        let u = (f64::from(pos.x - rect.min.x) * sx - ox) / k;
                        let z = lo + (h as f64 - oy - f64::from(pos.y - rect.min.y) * sy) / k;
                        if (0.0..=len).contains(&u) {
                            let xy = at_u(u);
                            self.hover_next = Some(Hover::Point([xy[0], xy[1], z]));
                        }
                    }
                    if let Some(Hover::Plan(p)) = self.hover {
                        let (u, t) = bx.local(p[0], p[1]);
                        if (0.0..=len).contains(&u) && t.abs() <= bx.width / 2.0 {
                            let x = rect.min.x + ((ox + u * k) / sx) as f32;
                            painter.line_segment(
                                [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                                Stroke::new(1.0, col),
                            );
                        }
                    }
                    if !editing::is_select(self.nav) && ui.input(|i| i.modifiers.shift) {
                        if resp.clicked_by(egui::PointerButton::Primary)
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            let u = ((f64::from(pos.x - rect.min.x) * sx - ox) / k).clamp(0.0, len);
                            let c = at_u(u);
                            let (hx, hy) = (-dy * len / 2.0, dx * len / 2.0);
                            self.profile_back.push(bx);
                            self.profile = Some(ProfileBox {
                                a: [c[0] - hx, c[1] - hy],
                                b: [c[0] + hx, c[1] + hy],
                                width: bx.width,
                            });
                            self.profile_axis = None;
                        } else if resp.clicked_by(egui::PointerButton::Secondary)
                            && let Some(prev) = self.profile_back.pop()
                        {
                            self.profile = Some(prev);
                            self.profile_axis = None;
                        }
                    }
                }
                if self.nav == Nav::Query
                    && resp.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let (sx, sy) = (
                        w as f64 / f64::from(rect.width()),
                        h as f64 / f64::from(rect.height()),
                    );
                    let px = (f64::from(pos.x - rect.min.x) * sx, f64::from(pos.y - rect.min.y) * sy);
                    self.query = view::nearest_in_profile(&store, &self.style, &bx, (w, h), (lo, hi), px, 6.0);
                    self.query_found(self.query.map(|i| (store.clone(), i)));
                }
            }
        } else {
            let g = painter.layout("Herramienta Perfil: clic en el extremo izquierdo, en el derecho y en el borde de la caja".to_string(), FontId::proportional(13.0), t.weak, rect.width() - 40.0);
            painter.galley(rect.center() - g.size() / 2.0, g, t.weak);
        }
        self.frame_title(ui, rect, "Perfil");
    }

    /// Navegación 3D: izquierdo gira (sin tope), derecho y central desplazan en el plano de la
    /// pantalla (el punto sigue al cursor), rueda acerca, doble clic centra, teclas como LDV.
    /// Entra o sale del vuelo: al entrar, el ojo queda donde estaba la cámara; al salir, el objetivo
    /// vuelve a una distancia con la que la escena se ve de fuera.
    fn toggle_fly(&mut self) {
        let eye = self.orbit.eye();
        if self.fly3 {
            // la distancia de órbita sigue la escala de la nube: con 10 m en una ciudad, la rueda
            // tardaría decenas de pasos en volver a una vista de conjunto
            let reach = self.store.as_ref().map_or(0.0, |s| {
                let b = s.bounds;
                (b[3] - b[0]).hypot(b[4] - b[1])
            });
            let dist = (reach * 0.05).clamp(10.0, 300.0);
            let keep = self.orbit.exaggeration;
            self.orbit = Orbit {
                dist,
                exaggeration: keep,
                ..Orbit::fly_to(eye, self.orbit.yaw, self.orbit.pitch)
            };
            let (sy, cy) = self.orbit.yaw.sin_cos();
            let (sp, cp) = self.orbit.pitch.sin_cos();
            self.orbit.target = [
                eye[0] + dist * cp * sy,
                eye[1] + dist * cp * cy,
                eye[2] - dist * sp,
            ];
        } else {
            self.orbit = Orbit::fly_to(eye, self.orbit.yaw, self.orbit.pitch);
        }
        self.fly3 = !self.fly3;
        self.fly_pad = flyhud::Pad::default();
    }

    /// La navegación en vuelo, igual con los mandos en pantalla que con el teclado: W, A, S, D
    /// mueven (palanca izquierda), las flechas miran (palanca derecha), + y − cambian la velocidad y
    /// la rueda sube y baja. Arrastrar con el ratón también gira la cabeza; Mayús cuadruplica la
    /// velocidad.
    fn fly_3d(&mut self, ui: &egui::Ui, resp: &egui::Response, selecting: bool) {
        let d = resp.drag_delta();
        let drag_look = (resp.dragged_by(egui::PointerButton::Primary) && !selecting)
            || resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary);
        let pad = self.fly_pad;
        let dt = f64::from(ui.input(|i| i.stable_dt)).min(0.1);
        let (mut fw, mut rt, mut boost) = (-f64::from(pad.mv.y), f64::from(pad.mv.x), false);
        let (mut look_x, mut look_y) = (f64::from(pad.look.x), f64::from(pad.look.y));
        let mut rise = f64::from(pad.vert) * self.fly_speed * dt;
        if resp.hovered() {
            let (kf, kr, kx, ky, faster, slower, scroll, shift) = ui.input(|i| {
                let k = |a: Key, b: Key| f64::from(i.key_down(a) as i8 - i.key_down(b) as i8);
                (
                    k(Key::W, Key::S),
                    k(Key::D, Key::A),
                    k(Key::ArrowRight, Key::ArrowLeft),
                    k(Key::ArrowDown, Key::ArrowUp),
                    i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                    i.key_pressed(Key::Minus),
                    f64::from(i.smooth_scroll_delta.y),
                    i.modifiers.shift,
                )
            });
            fw += kf;
            rt += kr;
            look_x += kx;
            look_y += ky;
            boost = shift;
            if faster {
                self.fly_speed = (self.fly_speed * 1.25).min(500.0);
            }
            if slower {
                self.fly_speed = (self.fly_speed / 1.25).max(0.05);
            }
            if scroll.abs() > 0.5 {
                rise += scroll * 0.02 * self.fly_speed;
            }
        }
        let mut turn = (look_x * 1.6 * dt, look_y * 1.6 * dt);
        if drag_look {
            turn.0 += f64::from(d.x) * 0.004;
            turn.1 += f64::from(d.y) * 0.004;
        }
        if turn != (0.0, 0.0) {
            let o = &mut self.orbit;
            let eye = o.eye();
            let yaw = o.yaw - turn.0;
            let pitch = (o.pitch + turn.1).clamp(-1.5533, 1.5533);
            *o = Orbit::fly_to(eye, yaw, pitch);
        }
        let v = self.fly_speed * if boost { 4.0 } else { 1.0 } * dt;
        if fw != 0.0 || rt != 0.0 || rise != 0.0 {
            self.orbit.step(fw.clamp(-1.0, 1.0) * v, rt.clamp(-1.0, 1.0) * v, rise);
        }
        if fw != 0.0 || rt != 0.0 || rise != 0.0 || look_x != 0.0 || look_y != 0.0 {
            ui.ctx().request_repaint();
        }
    }

    fn nav_3d(&mut self, ui: &egui::Ui, resp: &egui::Response, w: usize, h: usize, b: [f64; 6]) {
        let store = self.store.clone();
        let mut moved = false;
        let (mods, hovered) = (ui.input(|i| i.modifiers), resp.hovered());
        let d = resp.drag_delta();
        let selecting_now = editing::is_select_3d(self.nav);
        if hovered && ui.input(|i| i.key_pressed(Key::F) && !i.modifiers.command) {
            self.toggle_fly();
            moved = true;
        }
        if self.fly3 {
            self.fly_3d(ui, resp, selecting_now);
            self.touch();
            return;
        }
        let o = &mut self.orbit;
        // con una herramienta de selección el botón izquierdo dibuja; el central gira la escena
        let selecting = editing::is_select_3d(self.nav);
        let left = resp.dragged_by(egui::PointerButton::Primary) && !selecting;
        let turn = selecting && resp.dragged_by(egui::PointerButton::Middle);
        let pan = resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Middle) && !selecting)
            || (left && mods.shift);
        if (left && !pan) || turn {
            if mods.ctrl && !turn {
                o.dist = (o.dist * 1.006f64.powf(f64::from(d.y))).max(0.02);
            } else {
                o.yaw -= f64::from(d.x) * 0.008;
                o.pitch = (o.pitch + f64::from(d.y) * 0.008).clamp(-1.5533, 1.5533);
            }
            moved = true;
        }
        if pan {
            o.pan_px(f64::from(d.x), f64::from(d.y), w, h);
            moved = true;
        }
        if hovered {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc.abs() > 0.5 {
                let factor = 0.9985f64.powf(f64::from(sc));
                let reach = (b[3] - b[0]).hypot(b[4] - b[1]);
                let floor = (reach * 1e-3).clamp(0.25, 5.0);
                let (px, py) = resp.hover_pos().map_or((f64::from(w as f32) / 2.0, f64::from(h as f32) / 2.0), |p| {
                    (f64::from(p.x - resp.rect.min.x), f64::from(p.y - resp.rect.min.y))
                });
                o.zoom_at(factor, px, py, w, h, floor);
                moved = true;
            }
            let step = if mods.shift { 0.15 } else { 0.03 };
            let (kx, ky, kz, home) = ui.input(|i| {
                (
                    i.key_down(Key::ArrowRight) as i8 - i.key_down(Key::ArrowLeft) as i8,
                    i.key_down(Key::ArrowUp) as i8 - i.key_down(Key::ArrowDown) as i8,
                    i.key_down(Key::PageUp) as i8 - i.key_down(Key::PageDown) as i8,
                    i.key_pressed(Key::Home),
                )
            });
            if kx != 0 || ky != 0 || kz != 0 {
                o.yaw -= f64::from(kx) * step;
                o.pitch = (o.pitch - f64::from(ky) * step).clamp(-1.5533, 1.5533);
                o.dist = (o.dist * (1.0 - f64::from(kz) * step)).max(0.02);
                moved = true;
                ui.ctx().request_repaint();
            }
            // un doble clic en la brújula pone el norte arriba; en cualquier otro sitio encuadra la
            // escena
            let on_compass = resp.double_clicked()
                && resp
                    .interact_pointer_pos()
                    .is_some_and(|p| (p - compass_centre(resp.rect)).length() <= COMPASS_RADIUS);
            if on_compass {
                o.yaw = 0.0;
                moved = true;
            } else if home || (resp.double_clicked() && !selecting) {
                let keep = o.exaggeration;
                *o = match &store {
                    Some(s) => Orbit::fit_scene(s),
                    None => {
                        // un ráster solo: más cerca, es una lámina plana
                        let mut f = Orbit::fit(b);
                        f.dist *= 0.75;
                        f
                    }
                };
                o.exaggeration = keep;
                moved = true;
            }
        }
        if moved {
            self.touch();
        }
    }

    /// El ráster que la vista 3D muestra como superficie: el seleccionado o, si no, el primero
    /// visible (un ráster de una banda, o una imagen de una banda cuya copia reducida da las
    /// alturas).
    fn surface_layer(&self) -> Option<usize> {
        let ok = |r: &RefLayer| {
            r.visible
                && match &r.kind {
                    RefKind::Raster { .. } => true,
                    RefKind::Image(l) => l.work.bands.len() == 1,
                    RefKind::Vector(_) | RefKind::Splat(_) => false,
                }
        };
        self.sel_layer
            .filter(|k| self.refs.get(*k).is_some_and(ok))
            .or_else(|| self.refs.iter().position(ok))
    }

    /// Alturas y colores de la capa `k` para la vista 3D, rehechos solo cuando cambia.
    fn prepare_surface(&mut self, k: usize) {
        let r = &self.refs[k];
        let key = match &r.kind {
            RefKind::Raster { grid, style, .. } => hash_of((
                k,
                &r.path,
                grid.cols,
                grid.rows,
                (style.mode as u8, style.ramp, style.invert, style.classes),
                (style.lo.to_bits(), style.hi.to_bits(), style.equalize.is_some()),
                (
                    style.azimuth.to_bits(),
                    style.altitude.to_bits(),
                    style.zfactor.to_bits(),
                    style.blend.to_bits(),
                ),
            )),
            _ => hash_of((k, &r.path)),
        };
        if self.surf3.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let (grid, style) = match &r.kind {
            RefKind::Raster { grid, style, .. } => (grid.clone(), style.clone()),
            RefKind::Image(l) => {
                let g = Grid {
                    x0: l.work.x0,
                    y0: l.work.y0,
                    cell: l.work.cell,
                    cols: l.work.cols,
                    rows: l.work.rows,
                    data: l.work.bands[0].clone(),
                };
                let st = rs::GridStyle::new(&g);
                (g, st)
            }
            RefKind::Vector(_) | RefKind::Splat(_) => return,
        };
        let shade = style.mode != rs::GridMode::Hillshade;
        // las celdas vacías quedan transparentes: la superficie las salta
        let color = rs::render_grid(&grid, &style);
        let bounds = view::Surface {
            grid: &grid,
            color: &color,
            max_quads: 1,
            shade,
        }
        .bounds();
        // sin nube, la cámara se encuadra con la primera superficie y solo se vuelve a mover si la
        // nueva cae en otro sitio
        let elsewhere = self.surf3.as_ref().is_none_or(|s| {
            let (a, b) = (s.bounds, bounds);
            a[0] > b[3] || a[3] < b[0] || a[1] > b[4] || a[4] < b[1]
        });
        self.surf3 = Some(Surf3 {
            key,
            grid,
            color,
            shade,
            bounds,
        });
        if elsewhere && self.store.is_none() {
            let keep = self.orbit.exaggeration;
            self.orbit = Orbit::fit(bounds);
            self.orbit.dist *= 0.75;
            self.orbit.exaggeration = keep;
        }
        self.tex_3d = None;
    }

    fn view_3d(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
        if self.layout == Layout::View3d {
            self.follow_zoom_3d();
        }
        let surf_layer = self.surface_layer();
        match surf_layer {
            Some(k) => self.prepare_surface(k),
            None => self.surf3 = None,
        }
        let t = self.tokens();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, color32(self.style.background));
        let resp = ui.interact(rect, ui.id().with("d3"), Sense::click_and_drag());
        let (w, h) = (
            rect.width().max(8.0) as usize,
            rect.height().max(8.0) as usize,
        );
        // con la nube oculta y un ráster mostrado, solo se dibuja la superficie
        let has_cloud = self.store.is_some() && (self.show_points || self.surf3.is_none());
        let store = if has_cloud {
            self.store.clone()
        } else {
            self.surf3.as_ref().map(|_| Arc::new(PointStore::default()))
        };
        if let Some(store) = store {
            let nav_bounds = match (&self.surf3, has_cloud) {
                (Some(s), false) => s.bounds,
                _ => store.bounds,
            };
            self.nav_3d(ui, &resp, w, h, nav_bounds);
            let interactive = Instant::now() < self.moving_until;
            let mut st = self.style.clone();
            st.thin = if interactive && store.len() > 1_000_000 {
                store.len() / 1_000_000 + 1
            } else {
                1
            };
            st.transparent = false;
            if !self.follow_plan {
                st.window = None;
            }
            // cerca de la nube, el terreno que abarca la cámara se vuelve a leer con todo el
            // detalle
            let f = Orbit::focal(w, h);
            let px3 = self.orbit.dist / f;
            let half = w.max(h) as f64 * px3 * 0.6;
            let (tx, ty) = (self.orbit.target[0], self.orbit.target[1]);
            let por_vista = has_cloud && self.vdet.on;
            if por_vista {
                self.update_view_detail(ctx, w, h, interactive);
            } else if has_cloud {
                self.update_detail3(
                    ctx,
                    [tx - half, ty - half, tx + half, ty + half],
                    px3,
                    interactive,
                );
            }
            let focused = self.ed.focus.is_some();
            let over = if por_vista && let Some(d) = &self.vdet.data {
                Some((d.0.clone(), d.0.lvl_spacing0, d.1, viewdetail::EVERYTHING))
            } else {
                self.detail3
                    .as_ref()
                    .filter(|_| has_cloud && !por_vista)
                    .filter(|d| focused || contains(d.window, [tx - half, ty - half, tx + half, ty + half]))
                    .map(|d| {
                        (
                            d.store.clone(),
                            d.level_spacing.max(d.spacing),
                            d.id,
                            d.window,
                        )
                    })
            };
            if let Some(d) = &over {
                st.hole = Some(d.3);
            }
            let gpu_drawn = has_cloud && self.paint_3d_gpu(ctx, &painter, rect, &store);
            if self.fly3 {
                painter.text(
                    rect.left_top() + egui::vec2(10.0, 8.0),
                    egui::Align2::LEFT_TOP,
                    "Vuelo · W A S D: mover · flechas: mirar · rueda: subir y bajar · + y −: velocidad · F: salir",
                    egui::FontId::proportional(12.0),
                    ui.visuals().weak_text_color(),
                );
            }
            let o = &self.orbit;
            // quieta, la vista se dibuja con los píxeles de la pantalla; en movimiento, con uno por
            // punto de pantalla, que cuesta la cuarta parte
            let ratio = if interactive { 1 } else { (ctx.pixels_per_point().round() as usize).clamp(1, 2) };
            let key = hash_of((
                self.style_key(),
                (w, h, ratio),
                (st.thin, interactive, self.surf3.as_ref().map(|s| s.key), has_cloud),
                (o.yaw.to_bits(), o.pitch.to_bits(), o.dist.to_bits()),
                o.exaggeration.to_bits(),
                (
                    o.target[0].to_bits(),
                    o.target[1].to_bits(),
                    o.target[2].to_bits(),
                ),
                (
                    st.window.map(|w| w.map(f64::to_bits)),
                    over.as_ref().map(|d| (d.2, d.0.hag.len())),
                    store.hag.len(),
                ),
            ));
            if !gpu_drawn && self.tex_3d.as_ref().is_none_or(|t| t.1 != key) {
                // una vista en movimiento dibuja menos cuadriláteros: la superficie sigue siendo
                // suave al arrastrar
                let quads = if interactive { 1_000_000 } else { 6_000_000 };
                let surface = self.surf3.as_ref().map(|s| view::Surface {
                    grid: &s.grid,
                    color: &s.color,
                    max_quads: quads,
                    shade: s.shade,
                });
                st.pixel_ratio = ratio;
                let (rw, rh) = (w * ratio, h * ratio);
                let img = match &over {
                    Some((ds, spacing, _, _)) => {
                        let mut dst = st.clone();
                        dst.hole = None;
                        dst.spacing = *spacing;
                        dst.thin = if interactive && ds.len() > 1_000_000 {
                            ds.len() / 1_000_000 + 1
                        } else {
                            1
                        };
                        view::render_3d_surface(
                            &store,
                            &st,
                            Some((ds, &dst)),
                            surface.as_ref(),
                            &self.orbit,
                            rw,
                            rh,
                        )
                    }
                    None => view::render_3d_surface(
                        &store,
                        &st,
                        None,
                        surface.as_ref(),
                        &self.orbit,
                        rw,
                        rh,
                    ),
                };
                match &mut self.tex_3d {
                    Some((tex, k)) => {
                        tex.set(
                            egui::ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.rgba),
                            egui::TextureOptions::NEAREST,
                        );
                        *k = key;
                    }
                    None => {
                        self.tex_3d = Some((
                            to_texture(ctx, "d3", &img, egui::TextureOptions::NEAREST),
                            key,
                        ))
                    }
                }
            }
            if interactive {
                ctx.request_repaint_after(Duration::from_millis(170));
            }
            if !gpu_drawn
                && (self.show_points || self.surf3.is_some())
                && let Some((tex, _)) = &self.tex_3d
            {
                painter.image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            if has_cloud && editing::is_select_3d(self.nav) {
                self.view3d_select(ctx, &painter, &resp, rect, w, h);
            }
            if has_cloud {
                let cam = self.orbit.projector(w, h);
                let (sx, sy) = (
                    f64::from(rect.width()) / w as f64,
                    f64::from(rect.height()) / h as f64,
                );
                if self.nav == Nav::Query
                    && resp.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let px = (
                        f64::from(pos.x - rect.min.x) / sx,
                        f64::from(pos.y - rect.min.y) / sy,
                    );
                    let mut dst = st.clone();
                    dst.hole = None;
                    let hit = over
                        .as_ref()
                        .and_then(|d| view::nearest_in_view(&d.0, &dst, &cam, px, 6.0).map(|i| (d.0.clone(), i)))
                        .or_else(|| view::nearest_in_view(&store, &st, &cam, px, 6.0).map(|i| (store.clone(), i)));
                    self.query = hit.as_ref().map(|h| h.1);
                    self.query_found(hit);
                }
                if let Some(Hover::Point(p)) = self.hover
                    && let Some((x, y, _)) = cam.apply(p)
                {
                    let c = rect.min + Vec2::new((x * sx) as f32, (y * sy) as f32);
                    let col = Color32::from_rgb(0, 220, 255);
                    painter.circle_stroke(c, 6.0, Stroke::new(1.5, col));
                    painter.circle_filled(c, 2.0, col);
                }
                if let Some(p) = self.query_mark
                    && let Some((x, y, _)) = cam.apply(p)
                {
                    let c = rect.min + Vec2::new((x * sx) as f32, (y * sy) as f32);
                    painter.circle_stroke(c, 7.0, Stroke::new(2.0, Color32::WHITE));
                }
            }
            if has_cloud {
                self.paint_pending_notice(&painter, rect, store.stride, gpu_drawn);
            }
            if self.fly3 {
                let pad = flyhud::show(ui, rect, self.fly_speed);
                if pad.speed_step != 0 {
                    self.fly_speed = (self.fly_speed * 1.5f64.powi(i32::from(pad.speed_step))).clamp(0.05, 500.0);
                }
                let leave = pad.exit;
                self.fly_pad = pad;
                if leave {
                    self.toggle_fly();
                    self.touch();
                }
            }
            let c = compass_centre(rect);
            let (s, co) = self.orbit.yaw.sin_cos();
            let tip = c + Vec2::new(-(s as f32), -(co as f32)) * 18.0;
            painter.circle_stroke(c, COMPASS_RADIUS, Stroke::new(1.0, t.weak));
            if resp
                .hover_pos()
                .is_some_and(|p| (p - c).length() <= COMPASS_RADIUS)
            {
                painter.circle_filled(c, COMPASS_RADIUS, t.weak.gamma_multiply(0.15));
                resp.clone()
                    .show_tooltip_text("Doble clic: norte arriba (tecla N)");
            }
            painter.line_segment([c, tip], Stroke::new(2.0, Color32::from_rgb(230, 70, 60)));
            halo::text(&painter, 
                tip,
                Align2::CENTER_CENTER,
                "N",
                FontId::proportional(11.0),
                Color32::from_rgb(230, 70, 60),
            );
        } else {
            halo::text(&painter, 
                rect.center(),
                Align2::CENTER_CENTER,
                "Vista 3D",
                FontId::proportional(13.0),
                t.weak,
            );
        }
        self.frame_title(ui, rect, "3D");
    }

    /// Lo que ofrece el buscador de comandos: la lista fija y todos los botones de la cinta (con su
    /// pestaña y su grupo, y su ayuda como palabras de búsqueda), sin repetir acciones.
    fn palette_entries(&self) -> Vec<(String, String, Action)> {
        let mut out: Vec<(String, String, Action)> = Self::commands().into_iter().map(|(n, a)| (n.to_string(), String::new(), a)).collect();
        for (tab, groups) in [
            ("LiDAR", self.lidar_groups()),
            ("Vectorial", self.vector_groups()),
            ("Ráster", self.raster_groups()),
            ("Flujos", self.flow_groups()),
        ] {
            for g in &groups {
                let items = g.big.iter().chain(g.menus.iter().flat_map(|m| m.items.iter())).chain(g.columns.iter().flatten());
                for i in items {
                    if out.iter().any(|(_, _, a)| *a == i.action) {
                        continue;
                    }
                    let label = i.label.replace('\n', " ");
                    out.push((format!("{tab} › {} › {label}", g.caption), tips::tip(i.label).unwrap_or_default().to_string(), i.action));
                }
            }
        }
        for (i, b) in self.bookmarks.iter().enumerate() {
            let atajo = if i < 9 { format!("  Ctrl+{}", i + 1) } else { String::new() };
            out.push((format!("Marcador › {}{atajo}", b.name), "Lleva la vista a este marcador de extensión".to_string(), Action::Bookmark(i)));
        }
        out
    }

    /// Anuncia en la franja una capa o una nube recién añadida. Lo que llega junto (los
    /// resultados de una misma herramienta) se reúne en un solo aviso; las acciones son las de la
    /// última capa, que es la que queda seleccionada.
    fn announce(&mut self, name: String, detail: String, actions: Vec<(&'static str, Action)>, cloud: bool) {
        let together = self.hold_view;
        match &mut self.added {
            Some(a) if together || a.since.elapsed() < Duration::from_secs(3) => {
                if !a.names.contains(&name) {
                    a.names.push(name);
                }
                // las acciones de una capa mandan sobre las de una nube
                if !cloud || a.clouds {
                    (a.detail, a.actions) = (detail, actions);
                }
                a.clouds &= cloud;
                a.since = Instant::now();
                a.touched = Instant::now();
            }
            _ => {
                self.added = Some(Added { names: vec![name], clouds: cloud, detail, actions, since: Instant::now(), touched: Instant::now() });
            }
        }
    }

    /// La franja de lo añadido, bajo la cinta: no tapa el mapa ni bloquea nada.
    fn added_banner(&mut self, ui: &mut egui::Ui) {
        // la pregunta del sistema de coordenadas va sola: este aviso espera a que se responda
        if self.crs_ask.is_some() {
            return;
        }
        let Some(a) = &self.added else {
            return;
        };
        let (title, detail) = match &a.names[..] {
            [one] => (
                format!("{} añadida: {one}", if a.clouds { "Nube" } else { "Capa" }),
                a.detail.clone(),
            ),
            many => (
                format!("{} {} añadidas", many.len(), if a.clouds { "nubes" } else { "capas" }),
                many.join(", "),
            ),
        };
        let actions = a.actions.clone();
        let t = self.tokens();
        let fill = if t.dark {
            egui::Color32::from_rgb(22, 58, 60)
        } else {
            egui::Color32::from_rgb(218, 242, 240)
        };
        let (mut close, mut run) = (false, None);
        let panel = egui::Panel::top("added_banner")
            .exact_size(36.0)
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(Stroke::new(1.0, t.border)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // los botones se reservan primero: los nombres largos se recortan
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("×").on_hover_text("Cerrar").clicked() {
                            close = true;
                        }
                        for (label, action) in actions.iter().rev() {
                            if ui.button(*label).clicked() {
                                run = Some(*action);
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.strong(&title);
                            ui.separator();
                            ui.add(egui::Label::new(&detail).truncate()).on_hover_text(&detail);
                        });
                    });
                });
            });
        // el aviso se va solo a los 15 s si no se usa ni el ratón está encima
        const LIFETIME: Duration = Duration::from_secs(15);
        if let Some(a) = self.added.as_mut() {
            if panel.response.hovered() || ui.rect_contains_pointer(panel.response.rect) {
                a.touched = Instant::now();
            }
            let left = LIFETIME.saturating_sub(a.touched.elapsed());
            if left.is_zero() {
                close = true;
            } else {
                ui.ctx().request_repaint_after(left.min(Duration::from_millis(500)));
            }
        }
        if close || run.is_some() {
            self.added = None;
        }
        if let Some(a) = run {
            let ctx = ui.ctx().clone();
            self.act(&ctx, a);
        }
    }

    fn palette_window(&mut self, ctx: &egui::Context) {
        let Some(q) = self.palette.clone() else {
            return;
        };
        let mut text = q;
        let mut chosen = None;
        let mut close = false;
        let entries = self.palette_entries();
        let gate = self.gate();
        egui::Window::new("Comandos")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .fixed_size([460.0, 0.0])
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .hint_text("Escribe un comando…")
                        .desired_width(f32::INFINITY),
                );
                r.request_focus();
                let needle: Vec<String> = fold(&text).split_whitespace().map(str::to_string).collect();
                let list: Vec<(String, Action)> = entries
                    .iter()
                    .filter(|(label, words, _)| {
                        let hay = fold(&format!("{label} {words}"));
                        needle.iter().all(|w| hay.contains(w.as_str()))
                    })
                    .map(|(label, _, a)| (label.clone(), *a))
                    .take(14)
                    .collect();
                for (n, a) in &list {
                    match gate.block(*a) {
                        // una orden que ahora no se puede usar se ve atenuada y dice por qué
                        Some(why) => {
                            ui.add_enabled(false, egui::Button::selectable(false, n.as_str()))
                                .on_disabled_hover_text(why);
                        }
                        None => {
                            if ui.selectable_label(false, n).clicked() {
                                chosen = Some(*a);
                            }
                        }
                    }
                }
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    chosen = list.first().map(|l| l.1).filter(|a| gate.block(*a).is_none());
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        if let Some(a) = chosen {
            self.palette = None;
            self.act(ctx, a);
        } else if close {
            self.palette = None;
        } else {
            self.palette = Some(text);
        }
    }

    fn class_window(&mut self, ctx: &egui::Context) {
        if !self.show_classes {
            return;
        }
        let mut open = true;
        egui::Window::new("Clases visibles y colores")
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Todas").clicked() {
                        self.style.classes = ClassSet::all();
                    }
                    if ui.button("Ninguna").clicked() {
                        self.style.classes = ClassSet::none();
                    }
                    if ui.button("Colores por defecto").clicked() {
                        self.style.class_colors = hipso_core::classes::default_colors();
                        self.ctable.paint(&mut self.style.class_colors);
                        self.colors_rev += 1;
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let present = if self.store.is_some() {
                            self.class_counts
                        } else {
                            [1; 256]
                        };
                        let mut remove = None;
                        for c in self.ctable.known(&present) {
                            if self.class_counts[usize::from(c)] == 0
                                && self.store.is_some()
                                && !self.ctable.custom.contains_key(&c)
                            {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                let mut on = self.style.classes.contains(c);
                                if ui.checkbox(&mut on, "").changed() {
                                    self.style.classes.toggle(c);
                                }
                                let mut k = self.style.class_colors[usize::from(c)];
                                if crate::colour::button(ui, &mut k).changed() {
                                    self.style.class_colors[usize::from(c)] = k;
                                    if let Some(e) = self.ctable.custom.get_mut(&c) {
                                        e.1 = k;
                                        self.ctable.save();
                                    }
                                    self.colors_rev += 1;
                                }
                                ui.label(format!("{c} · {}", self.ctable.name(c)));
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}",
                                        self.class_counts[usize::from(c)]
                                    ))
                                    .weak(),
                                );
                                if self.ctable.custom.contains_key(&c)
                                    && ui
                                        .small_button("🗑")
                                        .on_hover_text("Quitar esta clase de la lista")
                                        .clicked()
                                {
                                    remove = Some(c);
                                }
                            });
                        }
                        if let Some(c) = remove {
                            self.ctable.remove(c, &mut self.style.class_colors);
                            self.colors_rev += 1;
                        }
                    });
                ui.separator();
                ui.label(
                    egui::RichText::new("Añadir una clase (ASPRS deja libres 64–255)").strong(),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ctable.draft.0)
                            .hint_text("código")
                            .desired_width(52.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ctable.draft.1)
                            .hint_text("nombre")
                            .desired_width(190.0),
                    );
                    if ui.button("Añadir").clicked() {
                        let (code, name) = self.ctable.draft.clone();
                        match self.ctable.add(&code, &name, &mut self.style.class_colors) {
                            Ok(c) => {
                                self.style.classes.set(c, true);
                                self.ctable.draft = Default::default();
                                self.colors_rev += 1;
                            }
                            Err(e) => self.log(e),
                        }
                    }
                });
            });
        self.show_classes = open;
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // con la ventana de categorías delante, ⌘A, ⌘C o Esc son suyos
        if ctx.egui_wants_keyboard_input() || self.categories.as_ref().is_some_and(|c| c.focused) {
            return;
        }
        // el constructor de flujos tiene sus propias teclas; las del mapa no deben actuar debajo de
        // él
        let flows = self.tab == FLOWS_TAB && !self.backstage;
        // Esc cancela primero el gesto en curso, luego la herramienta y por último la selección; se
        // mira antes de que las teclas de edición limpien sus borradores
        let esc_gesture = !self.dig_draft.is_empty()
            || !self.profile_clicks.is_empty()
            || !self.measure.is_empty()
            || !self.ed.draft.is_empty()
            || !self.ed.pdraft.is_empty()
            || !self.ed.ops.is_empty();
        if !flows {
            self.edit_keys(ctx);
            self.vector_keys(ctx);
        }
        let (ctrl, shift, pressed): (bool, bool, Vec<Key>) = ctx.input(|i| {
            (
                i.modifiers.command,
                i.modifiers.shift,
                [
                    Key::Q,
                    Key::W,
                    Key::Z,
                    Key::X,
                    Key::T,
                    Key::E,
                    Key::F,
                    Key::N,
                    Key::O,
                    Key::S,
                    Key::K,
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                    Key::Plus,
                    Key::Equals,
                    Key::Minus,
                    Key::OpenBracket,
                    Key::CloseBracket,
                    Key::Escape,
                    Key::F1,
                ]
                .into_iter()
                .filter(|k| i.key_pressed(*k))
                .collect(),
            )
        });
        // + y − dimensionan los puntos del perfil cuando el cursor está sobre él y, si no, los de
        //   2D y 3D
        let over_profile = self.profile_rect.take().is_some_and(|r| {
            ctx.input(|i| i.pointer.hover_pos())
                .is_some_and(|p| r.contains(p))
        });
        for k in pressed {
            if flows && !ctrl && k != Key::F1 && k != Key::Escape {
                continue;
            }
            match (k, ctrl) {
                (Key::O, true) => self.act(ctx, Action::Open),
                (Key::S, true) => {
                    let a = if shift { Action::SaveProjectAs } else { Action::SaveProject };
                    self.act(ctx, a)
                }
                (Key::K, true) => self.palette = Some(String::new()),
                (Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9, true) => {
                    let i = k.name().parse::<usize>().unwrap_or(1) - 1;
                    self.act(ctx, Action::Bookmark(i));
                }
                (Key::Q, false) => self.act(ctx, Action::Nav(Nav::Query)),
                (Key::W, false) => self.act(ctx, Action::Nav(Nav::Measure)),
                (Key::Z, false) => self.act(ctx, Action::Nav(Nav::Zoom)),
                (Key::X, false) => self.act(ctx, Action::Nav(Nav::Pan)),
                (Key::T, false) => self.act(ctx, Action::ToggleTin),
                (Key::N, false) => self.act(ctx, Action::NorthUp),
                (Key::Plus | Key::Equals, false) => self.act(
                    ctx,
                    if over_profile {
                        Action::ProfileSize(1)
                    } else {
                        Action::PointSize(1)
                    },
                ),
                (Key::Minus, false) => self.act(
                    ctx,
                    if over_profile {
                        Action::ProfileSize(-1)
                    } else {
                        Action::PointSize(-1)
                    },
                ),
                (Key::OpenBracket, false) => self.slice_step(-1.0),
                (Key::CloseBracket, false) => self.slice_step(1.0),
                (Key::F1, _) => self.show_backstage(backstage::Page::Manual),
                (Key::Escape, _) => {
                    self.dig_draft.clear();
                    self.profile_clicks.clear();
                    self.measure.clear();
                    if !esc_gesture && !flows {
                        if self.nav != Nav::Zoom {
                            self.act(ctx, Action::Nav(Nav::Zoom));
                        } else if let Some(v) = self.active_vec_mut() {
                            v.selected.clear();
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl eframe::App for App {
    /// Al cerrar no queda nada trabajando: las herramientas y los flujos en marcha se detienen y la
    /// tarea interna se cancela, y a ambos se les da tiempo para borrar sus productos a medias.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let wait = Duration::from_secs(5);
        if let Some(run) = self.running.take() {
            hipso_core::request_cancel();
            if run.rx.recv_timeout(wait).is_ok_and(|r| r.is_err()) {
                for f in run.outputs.iter().flat_map(|o| tools::related(o)) {
                    if !run.pre.contains(&f) {
                        let _ = std::fs::remove_file(f);
                    }
                }
            }
        }
        hipso_core::model::shutdown(wait);
        if self.cache_job.is_some() {
            for p in &self.clouds {
                hipso_core::copc_cache::discard_partial(p);
            }
        }
    }

    /// El fondo de la ventana es el gris de los canales entre cinta, paneles y mapa.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.tokens().canvas.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // lo que señaló el cursor en el fotograma anterior se marca en las demás vistas
        self.hover = self.hover_next.take();
        if let Some(w) = &mut self.window_png {
            if let Some(secs) = self.shot_wait {
                w.wait_secs = secs;
            }
            w.advance(&ctx);
        }
        // al cerrar la vista en que trabaja la herramienta activa, se vuelve al zoom
        if self.pending_nav.is_none() && self.nav_unavailable(self.nav).is_some() {
            self.nav = Nav::Zoom;
        }
        // el dibujo de la herramienta de medir desaparece con la herramienta
        if self.nav != Nav::Measure && !self.measure.is_empty() {
            self.measure.clear();
        }
        // `--bench`: dibuja lo más rápido que puede; a los 6 s (la nube está cargada) cuenta los
        // fotogramas de 8 s, los imprime con el renderizador y sale
        if let Some((start, frames)) = &mut self.bench {
            ctx.request_repaint();
            let t = start.elapsed().as_secs_f64();
            if t >= 6.0 {
                *frames += 1;
            }
            if t >= 14.0 {
                eprintln!(
                    "{} ({}): {} fotogramas en 8 s = {:.1} por segundo",
                    RENDERER.get().copied().unwrap_or("?"),
                    self.clouds.len(),
                    frames,
                    *frames as f64 / 8.0
                );
                std::process::exit(0);
            }
        }
        halo::set_dark(self.dark);
        if self.theme_pending
            && let Some(theme) = ctx.system_theme()
        {
            self.theme_pending = false;
            self.set_theme(&ctx, theme != egui::Theme::Light);
        }
        self.poll(&ctx);
        if self.hide_log {
            self.show_log = false;
        }
        if let Some(field) = self.auto_categorize.clone()
            && let Some(r) = self.refs.last_mut()
            && let RefKind::Vector(v) = &mut r.kind
            && let Some(c) = v.data.fields.iter().position(|f| *f == field)
        {
            self.auto_categorize = None;
            v.sym.kind = symbology::SymKind::Unique;
            v.sym.ramp = symbology::CATEGORICAL;
            v.sym.field = Some(c);
            v.sym.classify(&v.data);
            v.fill_alpha = 0.45;
        }
        self.process_edit_cmds();
        if self.ed.want_save && self.ed.session.is_some() && self.ed.cmds.is_empty() {
            self.ed.want_save = false;
            self.save_edited(&ctx);
        }
        if self.loading.is_some()
            || self.running.is_some()
            || self.info_run.is_some()
            || !self.img_jobs.is_empty()
        {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // en la pestaña de flujos, lo soltado entra en el flujo como nodos de entrada
        if self.tab == FLOWS_TAB && !self.backstage {
            self.flow_drop(dropped);
        } else {
            self.open_files(&ctx, dropped);
        }
        self.catalog_drop(&ctx);
        self.keys(&ctx);
        self.update_window_title(&ctx);
        self.header(ui, &ctx);
        self.ribbon(ui, &ctx);
        self.status_bar(ui);
        if !self.backstage {
            self.crs_banner(ui);
            self.added_banner(ui);
        }
        // lo que queda libre bajo la cinta y los avisos: de ahí cuelgan las ventanas de proceso
        let free_top = ui.available_rect_before_wrap().top();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("free_top"), free_top));
        if self.backstage {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.backstage = false;
            }
            self.backstage_view(ui, &ctx);
        } else if self.tab == FLOWS_TAB {
            self.ai_panel(ui, &ctx);
            self.flow_view(ui, &ctx);
        } else {
            self.ai_panel(ui, &ctx);
            self.geo_panel(ui, &ctx);
            self.side_panel(ui, &ctx);
            self.views(ui, &ctx);
        }
        self.histogram_window(&ctx);
        self.rename_window(&ctx);
        self.group_rename_window(&ctx);
        // copiar millones de anillos en cada fotograma deja el mapa sin respuesta: solo los usan
        // dos herramientas
        let aois = match self.tools.open {
            Some(ToolId::Clip | ToolId::Volume) => self.polygon_aois_cached(),
            _ => std::sync::Arc::default(),
        };
        let busy = self.running.is_some();
        let t = self.tokens();
        let mut log = Vec::new();
        self.tools.scopes = self.cloud_scopes();
        let first_cloud = self.scoped_clouds();
        if std::mem::take(&mut self.tools.s2.stop) {
            hipso_core::request_cancel();
            self.log("Deteniendo…");
        }
        let sel = self.selection_inputs();
        let processing = matches!(
            self.tools.open,
            Some(
                ToolId::Classify
                    | ToolId::Dtm
                    | ToolId::Chm
                    | ToolId::Metrics
                    | ToolId::Clip
                    | ToolId::Export
                    | ToolId::Thin
                    | ToolId::Dups
                    | ToolId::Hag
                    | ToolId::Compare
                    | ToolId::Fit
            )
        );
        let (inputs, pairs) = match (&sel, processing) {
            (Some(s), true) => (s.0.clone(), s.1.clone()),
            _ => (first_cloud, Vec::new()),
        };
        self.tools.set_selection_note(sel.as_ref().filter(|_| processing).map(|s| format!("Hay {} puntos seleccionados: el proceso se aplica solo a ellos (se crea {} archivo(s) «…_sel»).", s.2, s.1.len())));
        self.tools.vectors = self
            .refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Vector(_)))
            .map(|r| (r.name.clone(), r.source()))
            .collect();
        let schema = self.tool_schema();
        procwin::set_batch_context(schema, self.batch_groups());
        if let Some(p) = procwin::take_any_batch() {
            self.open_requested_batch(p, Default::default());
        }
        let loaded_rasters = self.loaded_rasters();
        hipso_core::paths::set_loaded_rasters(loaded_rasters.iter().map(|r| r.1.clone()).collect());
        procwin::set_loaded(
            loaded_rasters,
            self.loaded_vectors(),
            self.clouds
                .iter()
                .map(|p| (p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), p.clone()))
                .collect(),
        );
        if let Some(mut l) = self.tools.window(&ctx, &t, &inputs, &aois, busy, &mut log) {
            if let (Some(s), true) = (&sel, !pairs.is_empty()) {
                let (ops, inner) = (s.3.clone(), l.task);
                let todo = pairs.clone();
                l.outputs.extend(pairs.iter().map(|p| p.1.clone()));
                l.task = Box::new(move || {
                    for (i, o) in &todo {
                        hipso_core::check_cancel()?;
                        hipso_core::edit::extract_selected(i, &ops, o)?;
                    }
                    inner()
                });
            }
            self.start(&ctx, l);
        }
        for m in log {
            self.log(m);
            self.show_log = true;
        }
        for msg in prefs::take_unsaved() {
            self.log(msg.clone());
            self.notice = Some(msg);
        }
        self.results_window(&ctx);
        if let Some(msg) = self.notice.clone() {
            // un error o una advertencia: no tapa el mapa ni bloquea nada y se queda hasta que se
            // cierra
            let mut close = false;
            egui::Area::new(egui::Id::new("notice"))
                .anchor(Align2::RIGHT_BOTTOM, [-14.0, -34.0])
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(380.0);
                        ui.label(&msg);
                        ui.add_space(4.0);
                        if ui.button("Entendido").clicked() {
                            close = true;
                        }
                    });
                });
            if close {
                self.notice = None;
            }
        }
        if let Some(shot) = &mut self.view_shot
            && let Some(msg) = shot.advance(&ctx, self.views_rect)
        {
            self.view_shot = None;
            self.log(msg);
        }
        self.identify_window(&ctx);
        if let Some(rect) = self.zona_pending
            && !self.refs.is_empty()
            && self.loading.is_none()
            && self.img_jobs.is_empty()
        {
            self.zona_pending = None;
            self.region_start(&ctx, rect);
        }
        self.region_window(&ctx);
        self.palette_window(&ctx);
        self.new_layer_window(&ctx);
        self.edit_confirm_window(&ctx);
        self.vecmore_windows(&ctx);
        self.gpkg_window(&ctx);
        self.gpkg_manage_window(&ctx);
        self.filter_window(&ctx);
        if let Some(k) = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("open_palettes"))) {
            self.palette_editor = Some(palettes::Editor::new(k));
        }
        self.palettes_window(&ctx);
        self.apply_palette_changes(&ctx);
        self.categories_window(&ctx);
        self.splat_window(&ctx);
        self.web_dialog(&ctx);
        self.sql_window(&ctx);
        self.view_crs_window(&ctx);
        self.rs_window(&ctx);
        self.raster_tools_window(&ctx);
        self.terrain_windows(&ctx);
        self.ponds_window(&ctx);
        self.piles_window(&ctx);
        self.flood_window(&ctx);
        self.lines_window(&ctx);
        self.route_window(&ctx);
        self.cutfill_window(&ctx);
        self.obia_window(&ctx);
        self.align_window(&ctx);
        self.cli_tool_window(&ctx);
        self.batch_window(&ctx);
        self.reproject_window(&ctx);
        self.rasterops_windows(&ctx);
        self.vector_windows(&ctx);
        self.coords_window(&ctx);
        self.goto_window(&ctx);
        self.change_window(&ctx);
        self.model_window(&ctx);
        self.corridor_window(&ctx);
        if !self.ed.cmds.is_empty() || self.ed.want_save {
            ctx.request_repaint();
        }
        self.class_window(&ctx);
    }
}

/// «42 % · quedan ~ 3 min 20 s» para un trabajo empezado en `started`, cuando dice cuánto lleva.
fn progress_text(started: Instant) -> Option<String> {
    let f = hipso_core::progress::fraction()?;
    let elapsed = started.elapsed().as_secs_f64();
    // demasiado pronto para un ritmo estable: se muestra solo la proporción
    if f < 0.02 || elapsed < 5.0 {
        return Some(format!("{:.0} %", f * 100.0));
    }
    let left = (elapsed * (1.0 - f) / f).round() as u64;
    let (m, s) = (left / 60, left % 60);
    let when = match (left / 3600, m % 60) {
        (0, 0) => format!("{s} s"),
        (0, m) => format!("{m} min {s:02} s"),
        (h, m) => format!("{h} h {m:02} min"),
    };
    Some(format!("{:.0} % · quedan ~ {when}", f * 100.0))
}

fn layer_extensions() -> Vec<&'static str> {
    let mut v = hipso_core::raster::EXTENSIONS.to_vec();
    v.extend(["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet", "csv", "tsv", "xlsx"]);
    v
}

#[cfg(test)]
mod view3d_defaults_tests {
    use super::*;

    #[test]
    fn la_primera_vez_que_se_elige_el_3d_se_activan_los_ajustes_y_despues_no_se_tocan() {
        let mut a = App::default();
        a.style.edl = 0.0;
        a.style.round_dots = true;
        a.style.max_dot3 = 4;
        a.act(&egui::Context::default(), Action::Layout(2));
        assert!(a.layout == Layout::View3d);
        assert!(a.style.edl > 0.0 && !a.style.round_dots && a.style.max_dot3 == 1);
        assert!(a.vdet.on && a.vdet.budget_m == 12);
        // el usuario los quita y vuelve a elegir el 3D: se respeta lo suyo
        a.style.edl = 0.0;
        a.style.round_dots = true;
        a.act(&egui::Context::default(), Action::Layout(0));
        a.act(&egui::Context::default(), Action::Layout(2));
        assert!(a.style.edl == 0.0 && a.style.round_dots);
        a.vdet.on = false;
        a.act(&egui::Context::default(), Action::Layout(0));
        a.act(&egui::Context::default(), Action::Layout(2));
        assert!(!a.vdet.on);
    }

    #[test]
    fn al_volver_al_3d_la_camara_va_a_lo_que_se_ha_movido_en_la_planta() {
        let ctx = egui::Context::default();
        let mut a = App::default();
        a.plan_px = (800, 600);
        a.plan = Plan { cx: 100.0, cy: 200.0, scale: 2.0 };
        a.act(&ctx, Action::Layout(2));
        assert_eq!((a.orbit.target[0], a.orbit.target[1], a.orbit.dist), (100.0, 200.0, 600.0));
        // lo navegado en el 3D se conserva mientras la planta no cambie
        a.orbit.dist = 50.0;
        a.act(&ctx, Action::Layout(0));
        a.act(&ctx, Action::Layout(2));
        assert_eq!(a.orbit.dist, 50.0);
        a.act(&ctx, Action::Layout(0));
        a.plan = Plan { cx: 300.0, cy: 400.0, scale: 4.0 };
        a.act(&ctx, Action::Layout(2));
        assert_eq!((a.orbit.target[0], a.orbit.target[1], a.orbit.dist), (300.0, 400.0, 300.0));
    }

    #[test]
    fn en_el_3d_los_zooms_encuadran_la_nube_y_nunca_se_alejan_mas_que_ella() {
        let ctx = egui::Context::default();
        let mut a = App::default();
        let b = [0.0, 0.0, 0.0, 1000.0, 1000.0, 50.0];
        a.store = Some(Arc::new(PointStore { bounds: b, file_bounds: vec![b], ..PointStore::default() }));
        let whole = Orbit::fit(b).dist;
        a.plan_px = (800, 600);
        a.plan_fit = false;
        // una planta alejadísima por culpa de un ráster enorme
        a.plan = Plan { cx: 500.0, cy: 500.0, scale: 0.001 };
        a.act(&ctx, Action::Layout(2));
        assert_eq!(a.orbit.dist, whole);
        // «zoom a la selección» o «a la capa» mueven la planta: la cámara 3D la sigue
        a.plan = Plan { cx: 250.0, cy: 250.0, scale: 8.0 };
        a.follow_zoom_3d();
        assert!(a.orbit.dist < whole / 5.0 && (a.orbit.target[0] - 250.0).abs() < 1.0);
        a.act(&ctx, Action::ZoomFull);
        a.follow_zoom_3d();
        assert_eq!(a.orbit.dist, whole);
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    #[test]
    fn detener_un_trabajo_no_deja_canceladas_las_lecturas_siguientes() {
        let mut a = App::default();
        let (tx, rx) = channel();
        a.running = Some(Running {
            outputs: Vec::new(),
            pre: Default::default(),
            rx,
            started: Instant::now(),
            label: "prueba".into(),
            show: Default::default(),
            since: std::time::SystemTime::now(),
        });
        hipso_core::request_cancel();
        tx.send(Err("cancelado por el usuario".to_string())).unwrap();
        a.poll(&egui::Context::default());
        assert!(a.running.is_none() && !hipso_core::is_cancelled());
    }
}

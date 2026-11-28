//! Visor de escenas de Gaussian Splatting.
//!
//! Una escena es una capa más del panel *Contenido* (`RefKind::Splat`), y se mira en una ventana
//! aparte con la misma navegación que la vista 3D. El dibujo es de la tarjeta gráfica: cada
//! gaussiana se proyecta a una elipse en el sombreador de vértices (`shaders/splat.wgsl`) y se
//! mezcla de atrás adelante. Solo hay camino para wgpu; con el renderizador OpenGL la escena no se
//! abre y se avisa.
//!
//! El orden de profundidad lo calcula un hilo aparte con [`SplatCloud::depth_order`] cuando gira la
//! cámara, de modo que dibujar no espera a la ordenación: hasta que llega la nueva se usa la
//! anterior. Un desplazamiento de la cámara no cambia el orden.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, Key, Sense};
use eframe::egui_wgpu::{self, CallbackTrait, ScreenDescriptor, wgpu};
use hipso_core::splat::{SplatCloud, WORDS};
use hipso_core::view::Orbit;

/// Si el renderizador es wgpu y las tuberías están creadas.
static READY: AtomicBool = AtomicBool::new(false);
/// Si el destino de dibujo es sRGB (los colores de la escena están en sRGB y hay que pasarlos a
/// lineal para que el destino los vuelva a codificar).
static SRGB: AtomicBool = AtomicBool::new(false);
/// Lo más grande que puede ser un búfer de almacenamiento en esta tarjeta.
static MAX_BYTES: AtomicU64 = AtomicU64::new(0);
/// Escenas que ya no existen y cuyos búferes de la GPU hay que soltar.
static DROPPED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// Cuántos grupos de trabajo admite la tarjeta en una dimensión.
static MAX_GROUPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Si se pueden abrir escenas: hace falta el renderizador wgpu.
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// Cuántas gaussianas caben en la tarjeta (un búfer de almacenamiento por escena).
pub fn capacity() -> usize {
    let by_buffer = MAX_BYTES.load(Ordering::Relaxed) / (PROJ_BYTES.max(WORDS as u64 * 4));
    // el primer paso se lanza en una sola dimensión de grupos
    let by_dispatch = u64::from(MAX_GROUPS.load(Ordering::Relaxed)) * u64::from(GROUP);
    by_buffer.min(by_dispatch) as usize
}

/// Prepara la tarjeta para dibujar escenas. Se llama al crear la aplicación, solo con wgpu.
pub fn install(rs: &egui_wgpu::RenderState) {
    let gpu = Gpu::new(&rs.device, rs.target_format);
    MAX_BYTES.store(
        rs.device.limits().max_storage_buffer_binding_size,
        Ordering::Relaxed,
    );
    MAX_GROUPS.store(
        rs.device.limits().max_compute_workgroups_per_dimension,
        Ordering::Relaxed,
    );
    SRGB.store(rs.target_format.is_srgb(), Ordering::Relaxed);
    rs.renderer.write().callback_resources.insert(gpu);
    READY.store(true, Ordering::Relaxed);
}

// ------------------------------------------------------------------------------------- la GPU

/// Las tuberías y los búferes de todas las escenas, guardados entre los recursos de egui.
struct Gpu {
    /// Primer paso: proyecta cada gaussiana (cómputo).
    project: wgpu::ComputePipeline,
    project_layout: wgpu::BindGroupLayout,
    /// Segundo paso: dibuja los cuadriláteros.
    draw: wgpu::RenderPipeline,
    draw_layout: wgpu::BindGroupLayout,
    scenes: HashMap<u64, Scene>,
}

struct Scene {
    uniform: wgpu::Buffer,
    order: wgpu::Buffer,
    project_bind: wgpu::BindGroup,
    draw_bind: wgpu::BindGroup,
    n: u32,
    /// Si ya llegó una ordenación: antes no se dibuja nada.
    sorted: bool,
}

/// Una entrada de un grupo de enlaces visible en las etapas dadas.
fn entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BufferBindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        use wgpu::BufferBindingType::{Storage, Uniform};
        use wgpu::ShaderStages as Stage;
        let read = Storage { read_only: true };
        let write = Storage { read_only: false };

        // primer paso: el cómputo lee la escena y el orden, y escribe las elipses
        let project_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("splat_project_layout"),
            entries: &[
                entry(0, Stage::COMPUTE, Uniform),
                entry(1, Stage::COMPUTE, read),
                entry(2, Stage::COMPUTE, read),
                entry(3, Stage::COMPUTE, write),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("splat_project_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/splat_project.wgsl").into()),
        });
        let project = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("splat_project_pipeline"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("splat_project_pipeline_layout"),
                    bind_group_layouts: &[Some(&project_layout)],
                    immediate_size: 0,
                }),
            ),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        // segundo paso: los cuadriláteros leen las elipses
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("splat_draw_layout"),
            entries: &[
                entry(0, Stage::VERTEX, Uniform),
                entry(1, Stage::VERTEX, read),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("splat_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/splat.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("splat_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)],
            immediate_size: 0,
        });
        // alfa premultiplicado: lo de delante se suma y deja pasar lo de atrás en proporción
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("splat_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            project,
            project_layout,
            draw,
            draw_layout,
            scenes: HashMap::new(),
        }
    }

    fn scene(&self, device: &wgpu::Device, cloud: &SplatCloud) -> Scene {
        let bytes = cloud.gpu_bytes();
        let data = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("splat_data"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: true,
        });
        if let Ok(mut view) = data.slice(..).get_mapped_range_mut() {
            view.copy_from_slice(&bytes);
        }
        data.unmap();
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let n = cloud.len() as u64;
        let order = buffer(
            "splat_order",
            n * 4,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let proj = buffer("splat_proj", n * PROJ_BYTES, wgpu::BufferUsages::STORAGE);
        let uniform = buffer(
            "splat_uniform",
            (UNIFORM_FLOATS * 4) as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let bind = |label, layout, buffers: &[&wgpu::Buffer]| {
            let entries: Vec<wgpu::BindGroupEntry> = buffers
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &entries,
            })
        };
        Scene {
            project_bind: bind(
                "splat_project_bind",
                &self.project_layout,
                &[&uniform, &data, &order, &proj],
            ),
            draw_bind: bind("splat_draw_bind", &self.draw_layout, &[&uniform, &proj]),
            uniform,
            order,
            n: cloud.len() as u32,
            sorted: false,
        }
    }
}

/// Bytes por gaussiana proyectada: dos vectores de cuatro números.
const PROJ_BYTES: u64 = 32;

/// Gaussianas por grupo de trabajo del primer paso.
const GROUP: u32 = 256;

/// Seis vectores de cuatro números: véase `Params` en el sombreador.
const UNIFORM_FLOATS: usize = 28;

/// Lo que se pinta en un fotograma: la escena, la cámara y, si la hay, la ordenación nueva.
struct Draw {
    id: u64,
    cloud: Arc<SplatCloud>,
    uniform: [f32; UNIFORM_FLOATS],
    fresh: Arc<Mutex<Option<Vec<u8>>>>,
}

impl CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<Gpu>() else {
            return Vec::new();
        };
        if let Ok(mut dropped) = DROPPED.lock() {
            for id in dropped.drain(..) {
                gpu.scenes.remove(&id);
            }
        }
        if !gpu.scenes.contains_key(&self.id) {
            let scene = gpu.scene(device, &self.cloud);
            gpu.scenes.insert(self.id, scene);
        }
        let Some(scene) = gpu.scenes.get_mut(&self.id) else {
            return Vec::new();
        };
        let bytes: Vec<u8> = self.uniform.iter().flat_map(|f| f.to_le_bytes()).collect();
        queue.write_buffer(&scene.uniform, 0, &bytes);
        if let Ok(mut fresh) = self.fresh.lock()
            && let Some(order) = fresh.take()
        {
            queue.write_buffer(&scene.order, 0, &order);
            scene.sorted = true;
        }
        if scene.sorted {
            // primer paso: las elipses de este fotograma, antes de que egui dibuje
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("splat_project"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&gpu.project);
            pass.set_bind_group(0, &scene.project_bind, &[]);
            pass.dispatch_workgroups(scene.n.div_ceil(GROUP), 1, 1);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(gpu) = resources.get::<Gpu>() else {
            return;
        };
        let Some(scene) = gpu.scenes.get(&self.id).filter(|s| s.sorted) else {
            return;
        };
        pass.set_pipeline(&gpu.draw);
        pass.set_bind_group(0, &scene.draw_bind, &[]);
        pass.draw(0..4, 0..scene.n);
    }
}

// ------------------------------------------------------------------------------------- la capa

/// Qué eje de la escena es el vertical. Los programas de entrenamiento heredan el sistema de la
/// fotogrametría, con la Y hacia abajo; otros lo dejan con la Y o la Z hacia arriba.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Up {
    Z,
    NegY,
    Y,
}

impl Up {
    pub const ALL: [Up; 3] = [Up::NegY, Up::Y, Up::Z];

    pub fn label(self) -> &'static str {
        match self {
            Up::NegY => "−Y (la Y hacia abajo)",
            Up::Y => "Y",
            Up::Z => "Z",
        }
    }

    /// Filas de la matriz que lleva las coordenadas de la escena al sistema con la Z hacia arriba.
    fn rows(self) -> [[f64; 3]; 3] {
        match self {
            Up::Z => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            Up::NegY => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            Up::Y => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
        }
    }
}

/// Cómo se ve una escena y adónde mira su cámara: lo que guarda un proyecto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub up: Up,
    pub size: f32,
    pub min_alpha: f32,
    pub max_size: f32,
    pub orbit: Orbit,
    /// Si su ventana estaba abierta.
    pub window: bool,
}

impl Settings {
    /// El JSON de un proyecto.
    pub fn json(&self) -> String {
        let o = &self.orbit;
        format!(
            "{{\"up\":{},\"size\":{:?},\"min_alpha\":{:?},\"max_size\":{:?},\"window\":{},\"orbit\":[{:?},{:?},{:?},{:?},{:?},{:?}]}}",
            Up::ALL.iter().position(|u| *u == self.up).unwrap_or(0),
            self.size,
            self.min_alpha,
            self.max_size,
            self.window,
            o.yaw,
            o.pitch,
            o.dist,
            o.target[0],
            o.target[1],
            o.target[2],
        )
    }

    /// Lo contrario de [`Settings::json`]; lo que falta se queda como estaba al abrir la escena.
    pub fn from_json(j: &hipso_core::json::Json, base: &SplatLayer) -> Self {
        let num = |k: &str| j.get(k).and_then(hipso_core::json::Json::as_f64);
        let mut s = base.settings(false);
        if let Some(u) = num("up").and_then(|u| Up::ALL.get(u as usize)) {
            s.up = *u;
        }
        if let Some(v) = num("size") {
            s.size = (v as f32).clamp(0.1, 4.0);
        }
        if let Some(v) = num("min_alpha") {
            s.min_alpha = (v as f32).clamp(0.0, 0.9);
        }
        if let Some(v) = num("max_size") {
            s.max_size = (v as f32).clamp(0.0, 1.0);
        }
        s.window = j.get("window") != Some(&hipso_core::json::Json::Bool(false));
        if let Some(a) = j.get("orbit").and_then(hipso_core::json::Json::as_array) {
            let v: Vec<f64> = a
                .iter()
                .filter_map(hipso_core::json::Json::as_f64)
                .collect();
            if let [yaw, pitch, dist, x, y, z] = v[..] {
                s.orbit = Orbit {
                    yaw,
                    pitch,
                    dist: dist.max(1e-4),
                    target: [x, y, z],
                    ..s.orbit
                };
            }
        }
        s
    }
}

/// Tamaño máximo por omisión de una gaussiana, en fracción del radio de la escena. En una escena
/// al aire libre como *train* el 1 % mayor pasa de 0,055 radios y es lo que cubre la vista de
/// manchas; en las demás casi no hay nada por encima.
const DEFAULT_MAX_SIZE: f32 = 0.05;

/// Una escena abierta como capa: los datos, cómo se ve y la cámara de su ventana.
pub struct SplatLayer {
    id: u64,
    pub cloud: Arc<SplatCloud>,
    pub orbit: Orbit,
    pub up: Up,
    /// Factor de tamaño de las gaussianas (1: el entrenado).
    pub size: f32,
    /// Las gaussianas menos opacas que esto no se dibujan (0 a 1).
    pub min_alpha: f32,
    /// Las gaussianas mayores que esto, en fracción del radio de la escena, no se dibujan; 0, sin
    /// límite. Son las enormes del cielo y los flotantes de las escenas al aire libre.
    pub max_size: f32,
    fresh: Arc<Mutex<Option<Vec<u8>>>>,
    sorter: Sender<[f32; 3]>,
    /// Dirección de mirada de la última ordenación pedida.
    sorted_for: Option<[f32; 3]>,
}

impl Drop for SplatLayer {
    fn drop(&mut self) {
        if let Ok(mut d) = DROPPED.lock() {
            d.push(self.id);
        }
    }
}

impl SplatLayer {
    pub fn new(cloud: SplatCloud, ctx: &egui::Context) -> Self {
        let cloud = Arc::new(cloud);
        let fresh = Arc::new(Mutex::new(None));
        let (tx, rx) = channel::<[f32; 3]>();
        let (c, out, repaint) = (cloud.clone(), fresh.clone(), ctx.clone());
        let _ = std::thread::Builder::new()
            .name("splat-sort".into())
            .spawn(move || {
                let mut order = Vec::new();
                while let Ok(mut dir) = rx.recv() {
                    // si la cámara siguió girando, solo importa la última dirección
                    while let Ok(d) = rx.try_recv() {
                        dir = d;
                    }
                    c.depth_order(dir, &mut order);
                    let bytes: Vec<u8> = order.iter().flat_map(|i| i.to_le_bytes()).collect();
                    if let Ok(mut slot) = out.lock() {
                        *slot = Some(bytes);
                    }
                    repaint.request_repaint();
                }
            });
        let mut layer = Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            cloud,
            orbit: Orbit::fit([-1.0, -1.0, -1.0, 1.0, 1.0, 1.0]),
            up: Up::NegY,
            size: 1.0,
            min_alpha: 0.0,
            max_size: DEFAULT_MAX_SIZE,
            fresh,
            sorter: tx,
            sorted_for: None,
        };
        layer.fit();
        layer
    }

    /// Cómo se ve ahora, para guardarlo en un proyecto.
    pub fn settings(&self, window: bool) -> Settings {
        Settings {
            up: self.up,
            size: self.size,
            min_alpha: self.min_alpha,
            max_size: self.max_size,
            orbit: self.orbit,
            window,
        }
    }

    /// Pone lo que guardó un proyecto.
    pub fn apply(&mut self, s: &Settings) {
        self.up = s.up;
        self.size = s.size;
        self.min_alpha = s.min_alpha;
        self.max_size = s.max_size;
        self.orbit = s.orbit;
    }

    /// Encuadra la escena: la cámara mira al centro desde una distancia en que cabe.
    pub fn fit(&mut self) {
        let r = f64::from(self.cloud.radius);
        let keep = (self.orbit.yaw, self.orbit.pitch);
        self.orbit = Orbit::fit([-r, -r, -r, r, r, r]);
        self.orbit.dist *= 0.9;
        (self.orbit.yaw, self.orbit.pitch) = keep;
    }

    /// Los números del sombreador para una vista de `w`×`h` píxeles, y la dirección en que mira la
    /// cámara en el sistema de la escena (la que decide el orden).
    fn uniform(&self, w: f32, h: f32) -> ([f32; UNIFORM_FLOATS], [f32; 3]) {
        let o = &self.orbit;
        let (sy, cy) = o.yaw.sin_cos();
        let (sp, cp) = o.pitch.sin_cos();
        // la cámara: derecha, arriba y adelante, en el sistema con la Z hacia arriba
        let view = [
            [cy, -sy, 0.0],
            [sp * sy, sp * cy, cp],
            [cp * sy, cp * cy, -sp],
        ];
        let m = self.up.rows();
        // W = vista · M: de la escena a la cámara
        let mut wm = [[0.0f64; 3]; 3];
        for (i, row) in wm.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| view[i][k] * m[k][j]).sum();
            }
        }
        let off = [
            -(0..3).map(|k| view[0][k] * o.target[k]).sum::<f64>(),
            -(0..3).map(|k| view[1][k] * o.target[k]).sum::<f64>(),
            -(0..3).map(|k| view[2][k] * o.target[k]).sum::<f64>() + o.dist,
        ];
        let c = self.cloud.centre;
        let r = self.cloud.radius;
        let f = Orbit::focal(w as usize, h as usize) as f32;
        let u = [
            wm[0][0] as f32,
            wm[0][1] as f32,
            wm[0][2] as f32,
            0.0,
            wm[1][0] as f32,
            wm[1][1] as f32,
            wm[1][2] as f32,
            0.0,
            wm[2][0] as f32,
            wm[2][1] as f32,
            wm[2][2] as f32,
            0.0,
            c[0],
            c[1],
            c[2],
            0.0,
            off[0] as f32,
            off[1] as f32,
            off[2] as f32,
            0.0,
            w,
            h,
            f,
            self.size,
            self.min_alpha,
            if SRGB.load(Ordering::Relaxed) {
                1.0
            } else {
                0.0
            },
            (self.max_size * r) * (self.max_size * r),
            0.0,
        ];
        (u, [wm[2][0] as f32, wm[2][1] as f32, wm[2][2] as f32])
    }

    /// Pide una ordenación nueva si la cámara giró lo bastante desde la última.
    fn sort_if_turned(&mut self, dir: [f32; 3]) {
        let same = self
            .sorted_for
            .is_some_and(|p| p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2] > 0.999_99);
        if !same {
            self.sorted_for = Some(dir);
            let _ = self.sorter.send(dir);
        }
    }
}

// ------------------------------------------------------------------------------------ la vista

/// Los controles de cómo se ve la escena: los mismos en la ventana del visor y en *Simbología*.
pub fn controls(ui: &mut egui::Ui, l: &mut SplatLayer) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Eje vertical");
        egui::ComboBox::from_id_salt("splat_up")
            .selected_text(l.up.label())
            .show_ui(ui, |ui| {
                for u in Up::ALL {
                    ui.selectable_value(&mut l.up, u, u.label());
                }
            })
            .response
            .on_hover_text("Qué eje de la escena apunta hacia arriba. Las escenas entrenadas con fotogrametría suelen traer la Y hacia abajo.");
        ui.label("Tamaño");
        ui.add(
            egui::DragValue::new(&mut l.size)
                .range(0.1..=4.0)
                .speed(0.01)
                .prefix("× ")
                .max_decimals(2),
        )
        .on_hover_text("Escala de todas las gaussianas. 1 es el tamaño con que se entrenó la escena; menos deja ver el interior de lo difuso.");
        ui.label("Opacidad mínima");
        ui.add(
            egui::DragValue::new(&mut l.min_alpha)
                .range(0.0..=0.9)
                .speed(0.005)
                .max_decimals(2),
        )
        .on_hover_text("Las gaussianas menos opacas que esto no se dibujan: limpia la niebla y las manchas sueltas.");
        ui.label("Tamaño máx.");
        let mut percent = l.max_size * 100.0;
        if ui
            .add(
                egui::DragValue::new(&mut percent)
                    .range(0.0..=100.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .custom_formatter(|v, _| {
                        if v <= 0.0 {
                            "sin límite".to_string()
                        } else {
                            format!("{v:.1} %")
                        }
                    })
                    .custom_parser(|t| {
                        let t = t.trim().trim_end_matches('%').trim();
                        t.replace(',', ".").parse::<f64>().ok().or(Some(0.0))
                    }),
            )
            .on_hover_text("Las gaussianas mayores que esto, en porcentaje del radio de la escena, no se dibujan. Quita las manchas enormes del cielo y los flotantes de las escenas al aire libre, que tapan lo demás. Por omisión 5 %; con 0 («sin límite») se ve todo.")
            .changed()
        {
            l.max_size = percent / 100.0;
        }
        if ui.button("Encuadrar").clicked() {
            l.fit();
        }
    });
}

/// Dibuja la escena y lleva la navegación en `ui`, que ocupa toda la ventana: el botón izquierdo
/// gira, el derecho y el central desplazan, la rueda acerca y un doble clic encuadra. Las flechas y
/// RePág/AvPág hacen lo mismo que en la vista 3D.
pub fn show(
    ui: &mut egui::Ui,
    l: &mut SplatLayer,
    background: Color32,
    title: &str,
    visible: bool,
) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    ui.painter().rect_filled(rect, 0.0, background);
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = (rect.width() * ppp, rect.height() * ppp);
    navigate(ui, &resp, l, w as usize, h as usize);

    let (uniform, dir) = l.uniform(w, h);
    // una capa oculta en Contenido no se dibuja
    if visible {
        l.sort_if_turned(dir);
    }
    if visible {
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            Draw {
                id: l.id,
                cloud: l.cloud.clone(),
                uniform,
                fresh: l.fresh.clone(),
            },
        ));
    }
    // mientras la primera ordenación no llega, la escena aún no se ve
    if l.sorted_for.is_some() && l.fresh.lock().is_ok_and(|f| f.is_some()) {
        ui.ctx().request_repaint();
    }
    let weak = ui.visuals().weak_text_color();
    ui.painter().text(
        rect.left_top() + egui::vec2(10.0, 8.0),
        egui::Align2::LEFT_TOP,
        format!("{title} · {} gaussianas", l.cloud.len()),
        egui::FontId::proportional(12.0),
        weak,
    );
}

/// La navegación de la vista 3D del programa (véase `nav_3d`), sobre la cámara de la escena.
fn navigate(ui: &egui::Ui, resp: &egui::Response, l: &mut SplatLayer, w: usize, h: usize) {
    let (mods, hovered) = (ui.input(|i| i.modifiers), resp.hovered());
    let d = resp.drag_delta();
    let o = &mut l.orbit;
    let left = resp.dragged_by(egui::PointerButton::Primary);
    let pan = resp.dragged_by(egui::PointerButton::Secondary)
        || resp.dragged_by(egui::PointerButton::Middle)
        || (left && mods.shift);
    if left && !pan {
        if mods.ctrl {
            o.dist = (o.dist * 1.006f64.powf(f64::from(d.y))).max(1e-4);
        } else {
            o.yaw -= f64::from(d.x) * 0.008;
            o.pitch = (o.pitch + f64::from(d.y) * 0.008).clamp(-1.5533, 1.5533);
        }
    }
    if pan {
        o.pan_px(f64::from(d.x), f64::from(d.y), w, h);
    }
    let mut fit = false;
    if hovered {
        let sc = ui.input(|i| i.smooth_scroll_delta.y);
        if sc.abs() > 0.5 {
            o.dist = (o.dist * 0.9985f64.powf(f64::from(sc))).max(1e-4);
        }
        let step = if mods.shift { 0.15 } else { 0.03 };
        let (kx, ky, kz) = ui.input(|i| {
            (
                i.key_down(Key::ArrowRight) as i8 - i.key_down(Key::ArrowLeft) as i8,
                i.key_down(Key::ArrowUp) as i8 - i.key_down(Key::ArrowDown) as i8,
                i.key_down(Key::PageUp) as i8 - i.key_down(Key::PageDown) as i8,
            )
        });
        if kx != 0 || ky != 0 || kz != 0 {
            o.yaw -= f64::from(kx) * step;
            o.pitch = (o.pitch - f64::from(ky) * step).clamp(-1.5533, 1.5533);
            o.dist = (o.dist * (1.0 - f64::from(kz) * step)).max(1e-4);
            ui.ctx().request_repaint();
        }
        fit = resp.double_clicked() || ui.input(|i| i.key_pressed(Key::Home));
    }
    if fit {
        l.fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hipso_core::json::Json;
    use hipso_core::splat::Splat;

    fn layer() -> SplatLayer {
        let s = Splat {
            pos: [0.0, 0.0, 0.0],
            cov: [1.0, 0.0, 0.0, 1.0, 0.0, 1.0],
            rgba: [255; 4],
        };
        let cloud = SplatCloud {
            origin: [0.0; 3],
            splats: vec![s],
            bounds: [[0.0; 3], [0.0; 3]],
            centre: [0.0; 3],
            radius: 1.0,
        };
        SplatLayer::new(cloud, &egui::Context::default())
    }

    #[test]
    fn los_ajustes_de_una_escena_vuelven_igual_de_un_proyecto() {
        let base = layer();
        let mut s = base.settings(true);
        s.up = Up::Z;
        s.size = 1.5;
        s.min_alpha = 0.25;
        s.max_size = 0.125;
        s.orbit.yaw = 1.25;
        s.orbit.pitch = -0.5;
        s.orbit.dist = 42.0;
        s.orbit.target = [1.0, -2.0, 3.0];
        let json = Json::parse(&s.json()).unwrap();
        assert_eq!(Settings::from_json(&json, &base), s);
        // un proyecto con la ventana cerrada y sin cámara conserva lo que sí dice
        let json = Json::parse(r#"{"up":2,"window":false}"#).unwrap();
        let t = Settings::from_json(&json, &base);
        assert_eq!(t.up, Up::Z);
        assert!(!t.window);
        assert_eq!(t.orbit, base.orbit);
    }

    #[test]
    fn la_matriz_de_la_camara_lleva_el_eje_vertical_hacia_arriba() {
        let mut l = layer();
        l.orbit.yaw = 0.0;
        l.orbit.pitch = 0.0;
        // con la cámara horizontal, mirando al norte (+Y del mapa), «arriba» en pantalla es +Z del
        // mapa: la segunda fila de W, aplicada a un vector vertical de la escena, es 1
        for (up, vertical) in [
            (Up::Z, [0.0, 0.0, 1.0]),
            (Up::NegY, [0.0, -1.0, 0.0]),
            (Up::Y, [0.0, 1.0, 0.0]),
        ] {
            l.up = up;
            let (u, _) = l.uniform(100.0, 100.0);
            let row = [u[4], u[5], u[6]];
            let on_screen_up: f32 = (0..3).map(|k| row[k] * vertical[k]).sum();
            assert!((on_screen_up - 1.0).abs() < 1e-6, "{up:?}: {on_screen_up}");
        }
    }

    /// Dibuja una escena en una textura sin ventana, con los mismos dos pasos que en pantalla, y
    /// devuelve los píxeles RGBA. `None` si el equipo no tiene tarjeta gráfica que la dibuje.
    fn render_offscreen(l: &SplatLayer, w: u32, h: u32, background: [u8; 3]) -> Option<Vec<u8>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .ok()?;
        let have = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_storage_buffer_binding_size: have.max_storage_buffer_binding_size,
                max_buffer_size: have.max_buffer_size,
                ..wgpu::Limits::default()
            },
            ..Default::default()
        }))
        .ok()?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let gpu = Gpu::new(&device, format);
        let scene = gpu.scene(&device, &l.cloud);
        let (uniform, dir) = l.uniform(w as f32, h as f32);
        let bytes: Vec<u8> = uniform.iter().flat_map(|f| f.to_le_bytes()).collect();
        queue.write_buffer(&scene.uniform, 0, &bytes);
        let mut order = Vec::new();
        l.cloud.depth_order(dir, &mut order);
        let order: Vec<u8> = order.iter().flat_map(|i| i.to_le_bytes()).collect();
        queue.write_buffer(&scene.order, 0, &order);

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("splat_test_target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let row = (w * 4).div_ceil(256) * 256;
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("splat_test_out"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("splat_project"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&gpu.project);
            pass.set_bind_group(0, &scene.project_bind, &[]);
            pass.dispatch_workgroups(scene.n.div_ceil(GROUP), 1, 1);
        }
        {
            let bg = background.map(|c| f64::from(c) / 255.0);
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("splat_draw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: bg[0],
                            g: bg[1],
                            b: bg[2],
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gpu.draw);
            pass.set_bind_group(0, &scene.draw_bind, &[]);
            pass.draw(0..4, 0..scene.n);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &out,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let slice = out.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let at = y * row as usize;
            rgba.extend_from_slice(&data[at..at + (w * 4) as usize]);
        }
        Some(rgba)
    }

    #[test]
    fn una_gaussiana_se_dibuja_en_el_centro_con_su_color() {
        let s = Splat {
            pos: [0.0, 0.0, 0.0],
            cov: [0.01, 0.0, 0.0, 0.01, 0.0, 0.01],
            rgba: [250, 20, 20, 255],
        };
        let far = Splat {
            pos: [0.0, 1.0, 0.0],
            ..s
        };
        let cloud = SplatCloud {
            origin: [0.0; 3],
            splats: vec![s, far],
            bounds: [[-1.0; 3], [1.0; 3]],
            centre: [0.0; 3],
            radius: 1.0,
        };
        let mut l = SplatLayer::new(cloud, &egui::Context::default());
        l.up = Up::Z;
        l.orbit.pitch = 0.0;
        l.orbit.yaw = 0.0;
        l.orbit.dist = 4.0;
        // sin tope de tamaño: esta gaussiana mide 0,17 radios y el tope por omisión la ocultaría
        l.max_size = 0.0;
        let Some(img) = render_offscreen(&l, 128, 128, [0, 0, 255]) else {
            eprintln!("sin tarjeta gráfica: la prueba de dibujo se salta");
            return;
        };
        let at = |x: usize, y: usize| &img[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
        // el centro es rojo (la gaussiana opaca); una esquina, el fondo azul
        let c = at(64, 64);
        assert!(c[0] > 200 && c[1] < 60 && c[2] < 60, "centro {c:?}");
        let k = at(2, 2);
        assert!(k[0] < 10 && k[2] > 240, "esquina {k:?}");
    }

    #[test]
    fn el_tope_de_tamano_oculta_las_gaussianas_enormes_y_deja_las_demas() {
        // una pequeña en el centro y una enorme a un lado, las dos opacas
        let small = Splat {
            pos: [-0.5, 0.0, 0.0],
            cov: [0.0036, 0.0, 0.0, 0.0036, 0.0, 0.0036],
            rgba: [250, 20, 20, 255],
        };
        let huge = Splat {
            pos: [0.5, 0.0, 0.0],
            cov: [0.04, 0.0, 0.0, 0.04, 0.0, 0.04],
            rgba: [20, 250, 20, 255],
        };
        let cloud = SplatCloud {
            origin: [0.0; 3],
            splats: vec![small, huge],
            bounds: [[-1.0; 3], [1.0; 3]],
            centre: [0.0; 3],
            radius: 1.0,
        };
        let mut l = SplatLayer::new(cloud, &egui::Context::default());
        l.up = Up::Z;
        l.orbit.pitch = 0.0;
        l.orbit.yaw = 0.0;
        l.orbit.dist = 4.0;
        // la pequeña mide 0,10 radios y la enorme 0,35
        l.max_size = 0.2;
        let Some(cut) = render_offscreen(&l, 128, 128, [0, 0, 255]) else {
            return;
        };
        l.max_size = 0.0;
        let all = render_offscreen(&l, 128, 128, [0, 0, 255]).unwrap();
        let green = |img: &[u8]| img.chunks(4).filter(|p| p[1] > 150 && p[0] < 100).count();
        let red = |img: &[u8]| img.chunks(4).filter(|p| p[0] > 150 && p[1] < 100).count();
        assert!(green(&all) > 100, "sin tope se ve la enorme");
        assert_eq!(green(&cut), 0, "con tope no queda nada de la enorme");
        assert!(
            red(&cut) > 5 && red(&cut) >= red(&all),
            "la pequeña se queda igual"
        );
    }

    /// Dibuja una escena real y guarda el PNG: `HIPSO_SPLAT_SCENE=ruta HIPSO_SPLAT_SHOT=salida.png
    /// [HIPSO_SPLAT_ARGS="up size min_alpha yaw pitch dist max_size"] cargo test --release -p hipso-gui
    /// splat_view::tests::dibuja_una_escena -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita una escena real y una tarjeta gráfica"]
    fn dibuja_una_escena_real_y_guarda_el_png() {
        let (Ok(scene), Ok(out)) = (
            std::env::var("HIPSO_SPLAT_SCENE"),
            std::env::var("HIPSO_SPLAT_SHOT"),
        ) else {
            return;
        };
        let cloud = if scene.ends_with(".las") || scene.ends_with(".laz") {
            hipso_core::export::splat_cloud(std::path::Path::new(&scene))
                .unwrap()
                .0
        } else {
            hipso_core::splat::read(std::path::Path::new(&scene)).unwrap()
        };
        let mut l = SplatLayer::new(cloud, &egui::Context::default());
        if let Ok(a) = std::env::var("HIPSO_SPLAT_ARGS") {
            let v: Vec<f64> = a
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            if let [up, size, alpha, yaw, pitch, dist, max_size] = v[..] {
                l.max_size = max_size as f32;
                l.up = Up::ALL[up as usize];
                l.size = size as f32;
                l.min_alpha = alpha as f32;
                l.orbit.yaw = yaw;
                l.orbit.pitch = pitch;
                if dist > 0.0 {
                    l.orbit.dist = dist;
                }
            }
        }
        let (w, h) = (1100u32, 720u32);
        let img =
            render_offscreen(&l, w, h, [221, 225, 231]).expect("hace falta una tarjeta gráfica");
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&img).unwrap();
        }
        std::fs::write(out, buf).unwrap();
    }
}

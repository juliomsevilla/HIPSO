//! La vista 3D de nubes dibujada en la GPU (véase `hipso-gpu3d`). La cámara es la misma `Orbit` del
//! dibujo en CPU, de modo que la selección en 3D, que se calcula en CPU, coincide con lo que se ve.
//!
//! `prepare` sube los nodos que cambian y dibuja la escena en una textura propia (el relieve
//! necesita leer la profundidad); `paint` solo copia esa textura al rectángulo de la vista.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Rect};
use eframe::egui_wgpu::{self, CallbackTrait, ScreenDescriptor, wgpu};
use hipso_core::pointbuf::PackedPoints;
use hipso_gpu3d::{Camera, DrawParams, EdlParams, Gpu3d};

/// Si el renderizador es wgpu con una tarjeta de verdad (no el adaptador por software).
static READY: AtomicBool = AtomicBool::new(false);
static SRGB: AtomicBool = AtomicBool::new(false);

pub fn available() -> bool {
    READY.load(Ordering::Relaxed)
}

struct Resources {
    gpu: Gpu3d,
    blit: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: Option<(u64, wgpu::BindGroup)>,
}

pub fn install(rs: &egui_wgpu::RenderState) {
    let info = rs.adapter.get_info();
    if info.device_type == wgpu::DeviceType::Cpu {
        return;
    }
    let device = &rs.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("blit3d"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/blit3d.wgsl").into()),
    });
    let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("blit3d"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: rs.target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("blit3d_uniform"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    SRGB.store(rs.target_format.is_srgb(), Ordering::Relaxed);
    let gpu = Gpu3d::new(device, &rs.queue);
    rs.renderer.write().callback_resources.insert(Resources {
        gpu,
        blit,
        uniform,
        bind: None,
    });
    READY.store(true, Ordering::Relaxed);
}

/// Lo que cambia de un fotograma al siguiente.
#[derive(Default)]
pub struct Changes {
    pub upload: Vec<(u64, Arc<PackedPoints>)>,
    pub recolor: Vec<(u64, Arc<Vec<u32>>)>,
    pub remove: Vec<u64>,
}

pub struct Frame {
    pub cam: Camera,
    pub params: DrawParams,
    pub edl: EdlParams,
    pub round: bool,
    pub size: (u32, u32),
    pub changes: Mutex<Option<Changes>>,
}

struct Draw {
    frame: Arc<Frame>,
    /// Esquina de la vista en píxeles físicos de la ventana, para alinear la imagen.
    origin: (f32, f32),
}

pub fn add(painter: &egui::Painter, rect: Rect, frame: Arc<Frame>, ppp: f32) {
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        Draw {
            frame,
            origin: (rect.min.x * ppp, rect.min.y * ppp),
        },
    ));
}

impl CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = resources.get_mut::<Resources>() else {
            return Vec::new();
        };
        if let Ok(mut c) = self.frame.changes.lock()
            && let Some(c) = c.take()
        {
            for id in c.remove {
                r.gpu.remove_node(id);
            }
            for (id, p) in c.upload {
                r.gpu.set_node(id, &p);
            }
            for (id, rgb) in c.recolor {
                r.gpu.update_colors(id, &rgb);
            }
        }
        let f = &self.frame;
        r.gpu.set_round(f.round);
        let view = r.gpu.render(&f.cam, &f.params, Some(f.edl), f.size).clone();
        let key = u64::from(f.size.0) << 32 | u64::from(f.size.1);
        if r.bind.as_ref().is_none_or(|b| b.0 != key) {
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blit3d"),
                layout: &r.blit.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: r.uniform.as_entire_binding(),
                    },
                ],
            });
            r.bind = Some((key, bind));
        }
        let srgb = if SRGB.load(Ordering::Relaxed) {
            1.0f32
        } else {
            0.0
        };
        let u = [srgb, self.origin.0, self.origin.1, 0.0];
        queue.write_buffer(&r.uniform, 0, bytemuck::cast_slice(&u));
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(r) = resources.get::<Resources>() else {
            return;
        };
        let Some((_, bind)) = &r.bind else { return };
        pass.set_pipeline(&r.blit);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

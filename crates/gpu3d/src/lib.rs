//! Dibujo de nubes de puntos en la GPU. Cada punto es un cuadrilátero de tamaño en pantalla acotado,
//! proyectado con las mismas fórmulas que `Projector` para que la selección en 3D, que se hace en
//! CPU con esa cámara, coincida con lo que se ve.

use std::collections::HashMap;

use hipso_core::pointbuf::PackedPoints;
use hipso_core::view::{Image, Orbit};
use wgpu::util::DeviceExt;

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_LIN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// La cámara en el formato del sombreador: el objetivo va relativo al origen de los almacenes,
/// porque las posiciones de los puntos también lo son (f32 no aguanta coordenadas UTM).
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub u: [f32; 12],
}

impl Camera {
    pub fn from_orbit(o: &Orbit, w: usize, h: usize, origin: [f64; 3]) -> Self {
        let a = o.projector(w, h).to_array();
        let t = [a[0] - origin[0], a[1] - origin[1], a[2] - origin[2]];
        let v = [
            t[0], t[1], t[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11],
        ];
        Self {
            u: v.map(|x| x as f32),
        }
    }
}

/// Relieve en pantalla. `radius` en píxeles del destino; `strength` 0 lo apaga.
#[derive(Clone, Copy, Debug)]
pub struct EdlParams {
    pub radius: u32,
    pub strength: f32,
    pub background: [f32; 3],
    /// Cierra los huecos de un píxel entre puntos con el color del vecino más cercano.
    pub fill: bool,
}

impl Default for EdlParams {
    fn default() -> Self {
        // 0,4 de fuerza ensuciaba el bosque con una red de contornos
        Self {
            radius: 1,
            strength: 0.15,
            background: [0.0; 3],
            fill: false,
        }
    }
}

/// Tamaño de los puntos y alcance de la profundidad.
#[derive(Clone, Copy, Debug)]
pub struct DrawParams {
    /// Multiplica el tamaño de mundo de cada punto.
    pub cover: f32,
    /// Tamaño mínimo y máximo en píxeles: el mínimo evita ver el fondo entre puntos y el máximo
    /// las baldosas de los puntos cercanos.
    pub min_px: f32,
    pub max_px: f32,
    /// Profundidad a la que acaba el volumen de recorte.
    pub far: f32,
}

impl Default for DrawParams {
    fn default() -> Self {
        Self {
            cover: 1.0,
            min_px: 2.0,
            max_px: 12.0,
            far: 1_000_000.0,
        }
    }
}

struct NodeBuf {
    _pos: wgpu::Buffer,
    rgb: wgpu::Buffer,
    count: u32,
    bind: wgpu::BindGroup,
}

struct Targets {
    size: (u32, u32),
    color: wgpu::Texture,
    lin: wgpu::Texture,
    depth_view: wgpu::TextureView,
    fin: wgpu::Texture,
    edl_bind: wgpu::BindGroup,
}

pub struct Gpu3d {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    round: bool,
    edl_pipeline: wgpu::RenderPipeline,
    edl_uniform: wgpu::Buffer,
    nodes: HashMap<u64, NodeBuf>,
    targets: Option<Targets>,
    view_color: Option<wgpu::TextureView>,
}

impl Gpu3d {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gpu3d_points"),
            source: wgpu::ShaderSource::Wgsl(include_str!("points.wgsl").into()),
        });
        let target = |format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gpu3d_points"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[target(COLOR_FORMAT), target(DEPTH_LIN_FORMAT)],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let edl_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gpu3d_edl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("edl.wgsl").into()),
        });
        let edl_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gpu3d_edl"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &edl_module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &edl_module,
                entry_point: Some("fs_edl"),
                targets: &[target(COLOR_FORMAT)],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let edl_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu3d_edl_uniform"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu3d_uniform"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipeline,
            uniform,
            round: false,
            edl_pipeline,
            edl_uniform,
            nodes: HashMap::new(),
            targets: None,
            view_color: None,
        }
    }

    pub fn set_node(&mut self, id: u64, p: &PackedPoints) {
        if p.pos.is_empty() {
            self.nodes.remove(&id);
            return;
        }
        let mk = |label, bytes: &[u8]| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                })
        };
        let pos = mk("gpu3d_pos", bytemuck::cast_slice(&p.pos));
        let rgb = mk("gpu3d_rgb", bytemuck::cast_slice(&p.rgb));
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu3d_node"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pos.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: rgb.as_entire_binding(),
                },
            ],
        });
        self.nodes.insert(
            id,
            NodeBuf {
                _pos: pos,
                rgb,
                count: p.pos.len() as u32,
                bind,
            },
        );
    }

    pub fn remove_node(&mut self, id: u64) {
        self.nodes.remove(&id);
    }

    pub fn has_node(&self, id: u64) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn update_colors(&mut self, id: u64, rgb: &[u32]) {
        if let Some(n) = self.nodes.get(&id) {
            if rgb.len() == n.count as usize {
                self.queue
                    .write_buffer(&n.rgb, 0, bytemuck::cast_slice(rgb));
            }
        }
    }

    /// Dibuja los puntos de tres píxeles o más como círculos en vez de cuadrados.
    pub fn set_round(&mut self, round: bool) {
        self.round = round;
    }

    pub fn point_count(&self) -> u64 {
        self.nodes.values().map(|n| u64::from(n.count)).sum()
    }

    fn ensure_targets(&mut self, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let tex = |format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let ra = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC;
        let color = tex(COLOR_FORMAT, ra);
        let lin = tex(DEPTH_LIN_FORMAT, ra);
        let depth = tex(DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let fin = tex(COLOR_FORMAT, ra);
        let edl_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu3d_edl"),
            layout: &self.edl_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &color.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &lin.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.edl_uniform.as_entire_binding(),
                },
            ],
        });
        self.view_color = Some(fin.create_view(&Default::default()));
        self.targets = Some(Targets {
            size,
            color,
            lin,
            fin,
            edl_bind,
            depth_view: depth.create_view(&Default::default()),
        });
    }

    /// Dibuja todos los nodos residentes, aplica el relieve y devuelve la textura final.
    pub fn render(
        &mut self,
        cam: &Camera,
        p: &DrawParams,
        edl: Option<EdlParams>,
        size: (u32, u32),
    ) -> &wgpu::TextureView {
        self.ensure_targets(size);
        let mut u = [0f32; 20];
        u[..12].copy_from_slice(&cam.u);
        u[12..16].copy_from_slice(&[p.cover, p.min_px, p.max_px, p.far]);
        u[16] = f32::from(u8::from(self.round));
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
        let e = edl.unwrap_or(EdlParams {
            radius: 1,
            strength: 0.0,
            background: [0.0; 3],
            fill: false,
        });
        let eu = [
            e.radius as f32,
            e.strength,
            f32::from(u8::from(e.fill)),
            0.0,
            e.background[0],
            e.background[1],
            e.background[2],
            1.0,
        ];
        self.queue
            .write_buffer(&self.edl_uniform, 0, bytemuck::cast_slice(&eu));
        let t = self.targets.as_ref().expect("destinos creados arriba");
        let vc = t.color.create_view(&Default::default());
        let vz = t.lin.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let clear = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut r = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gpu3d_points"),
                color_attachments: &[clear(&vc), clear(&vz)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            r.set_pipeline(&self.pipeline);
            for n in self.nodes.values() {
                r.set_bind_group(0, &n.bind, &[]);
                r.draw(0..4, 0..n.count);
            }
        }
        {
            let vf = t.fin.create_view(&Default::default());
            let mut r = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gpu3d_edl"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &vf,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            r.set_pipeline(&self.edl_pipeline);
            r.set_bind_group(0, &t.edl_bind, &[]);
            r.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        self.view_color.as_ref().expect("destinos creados arriba")
    }

    fn read(&self, tex: &wgpu::Texture, bytes_px: u32) -> Vec<u8> {
        let (w, h) = self.targets.as_ref().map_or((0, 0), |t| t.size);
        let row = (w * bytes_px).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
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
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("lectura de la textura"));
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().expect("rango mapeado");
        let mut out = Vec::with_capacity((w * h * bytes_px) as usize);
        for y in 0..h as usize {
            let s = y * row as usize;
            out.extend_from_slice(&data[s..s + (w * bytes_px) as usize]);
        }
        out
    }

    /// El color de la última imagen dibujada.
    pub fn read_image(&self) -> Image {
        let t = self.targets.as_ref().expect("nada dibujado todavía");
        let rgba = self.read(&t.fin, 4);
        Image {
            w: t.size.0 as usize,
            h: t.size.1 as usize,
            rgba,
        }
    }

    /// La profundidad lineal de la última imagen (0 donde no hay punto).
    pub fn read_depth(&self) -> Vec<f32> {
        let t = self.targets.as_ref().expect("nada dibujado todavía");
        self.read(&t.lin, 4)
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }
}

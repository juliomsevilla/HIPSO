//! La vista 3D en GPU dentro del panel: decide cuándo se usa, mantiene los nodos residentes y
//! lanza la lectura continua de nodos COPC (también mientras se mueve la cámara).

use super::*;
use hipso_core::pointbuf::{self, PackedPoints};
use hipso_core::view::GroundGrid;
use hipso_gpu3d::{Camera, DrawParams, EdlParams};
use std::collections::HashMap;
use std::sync::Mutex;

/// Puntos que se piden a la vez (en millones): a pantalla completa en una pantalla retina, 6 M
/// puntos se dibujan en unos 26 ms; los 12 M del dibujo en CPU bajarían de 30 fotogramas por segundo.
const GPU_BUDGET_M: u64 = 6;

/// Lo que devuelve un hilo de lectura: los nodos que ve la cámara y los empaquetados que faltan.
struct NodeBatch {
    ids: Vec<u64>,
    new: Vec<(u64, Arc<PackedPoints>)>,
    tag: u64,
}

#[derive(Default)]
pub struct GpuView {
    /// `Some(true/false)` fuerza GPU o CPU; `None`: GPU cuando manda el detalle por vista.
    pub pref: Option<bool>,
    resident: HashMap<u64, u64>,
    base_tag: Option<u64>,
    job: Option<(Receiver<Result<NodeBatch, String>>, u64)>,
    last_key: u64,
    /// El suelo de la nube base con la revisión de ediciones con que se hizo: los nodos del detalle
    /// miden sus alturas contra él, porque un nodo suelto casi nunca tiene suelo propio.
    ground: Arc<Mutex<Option<(u64, Option<Arc<GroundGrid>>)>>>,
}

/// El identificador de un nodo en la GPU: nunca 0, que es el almacén base.
impl GpuView {
    pub(crate) fn awaiting_first_nodes(&self) -> bool {
        self.job.is_some() && self.resident.keys().all(|id| *id == 0)
    }
}

fn node_id(k: viewdetail::NodeKey) -> u64 {
    hash_of(k) | 1
}

impl App {
    /// Dibuja la nube en la GPU. `false` si no se puede (sin tarjeta, o el CPU manda): quien llama
    /// dibuja entonces en CPU.
    pub(crate) fn paint_3d_gpu(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        store: &Arc<PointStore>,
    ) -> bool {
        let por_vista = self.vdet.on;
        if !points3d::available()
            || !self.gpu_view.pref.unwrap_or(por_vista)
            || self.surf3.is_some()
        {
            // con el dibujo en CPU, el detalle por vista vuelve a leer por su cuenta
            self.vdet.gpu_mode = false;
            return false;
        }
        let ppp = ctx.pixels_per_point();
        let size = (
            (rect.width() * ppp).round().max(8.0) as u32,
            (rect.height() * ppp).round().max(8.0) as u32,
        );
        let ratio = ppp.round().clamp(1.0, 2.0);
        // en una nube aérea los puntos están muy separados y un cuadrado grande se lee como una
        // baldosa: el tope sigue a «Punto máx.»; en una terrestre cerca se necesita masa continua,
        // así que el control la mueve en pasos de 3 px (1: 3 px, 2: 6 px)
        let max_dot = if store.airborne() {
            (self.style.max_dot3 as f32 + 1.0) * ratio
        } else {
            3.0 * self.style.max_dot3.max(1) as f32 * ratio
        };
        let mut st = self.style.clone();
        st.transparent = false;
        let tag = hash_of((
            self.style_key(),
            Arc::as_ptr(store) as usize,
            self.ed.edit_rev,
            self.ed.sel_rev,
        ));
        let g = &mut self.gpu_view;
        let mut ch = points3d::Changes::default();

        if let Some((rx, _)) = &g.job
            && let Ok(r) = rx.try_recv()
        {
            g.job = None;
            match r {
                Ok(b) => {
                    for (id, p) in b.new {
                        ch.upload.push((id, p));
                    }
                    let keep: std::collections::HashSet<u64> = b.ids.iter().copied().collect();
                    for id in g.resident.keys().copied().collect::<Vec<_>>() {
                        if id != 0 && !keep.contains(&id) {
                            ch.remove.push(id);
                        }
                    }
                    g.resident.retain(|id, _| *id == 0 || keep.contains(id));
                    for id in b.ids {
                        g.resident.insert(id, b.tag);
                    }
                    // con detalle el almacén base sobra: sería el mismo terreno en baja densidad
                    if !g.resident.keys().all(|id| *id == 0) && g.resident.remove(&0).is_some() {
                        ch.remove.push(0);
                        g.base_tag = None;
                    }
                }
                Err(e) => {
                    self.vdet.on = false;
                    self.log(format!("No se pudo leer el detalle por vista: {e}"));
                }
            }
        }
        let g = &mut self.gpu_view;
        let detail_resident = g.resident.keys().any(|id| *id != 0);
        if !detail_resident && g.base_tag != Some(tag) {
            let spacing = st.spacing;
            ch.upload
                .push((0, Arc::new(pointbuf::pack(store, &st, spacing))));
            g.resident.insert(0, tag);
            g.base_tag = Some(tag);
        }
        if por_vista {
            self.vdet.gpu_mode = true;
            self.update_view_detail(ctx, rect.width() as usize, rect.height() as usize, true);
            self.spawn_gpu_nodes(ctx, &st, tag, size, store);
        }

        let g = &self.gpu_view;
        let o = &self.orbit;
        let cam = Camera::from_orbit(o, size.0 as usize, size.1 as usize, store.origin);
        let bg = st.background.map(|c| f32::from(c) / 255.0);
        let frame = points3d::Frame {
            cam,
            params: DrawParams {
                cover: 1.0,
                min_px: ratio.min(max_dot),
                max_px: max_dot,
                far: DrawParams::default().far,
            },
            edl: EdlParams {
                radius: ratio as u32,
                strength: st.edl * 0.375,
                background: bg,
                fill: std::env::var_os("HIPSO_GPU3D_FILL").is_some(),
            },
            round: st.round_dots,
            size,
            changes: std::sync::Mutex::new(Some(ch)),
        };
        let _ = g;
        points3d::add(painter, rect, Arc::new(frame), ppp);
        if self.gpu_view.job.is_some() {
            ctx.request_repaint();
        }
        true
    }

    fn spawn_gpu_nodes(
        &mut self,
        ctx: &egui::Context,
        st: &Style,
        tag: u64,
        size: (u32, u32),
        base: &Arc<PointStore>,
    ) {
        let g = &mut self.gpu_view;
        let o = self.orbit;
        let key = hash_of((
            size,
            o.yaw.to_bits(),
            o.pitch.to_bits(),
            o.dist.to_bits(),
            o.exaggeration.to_bits(),
            o.target.map(f64::to_bits),
            self.vdet.budget_m,
            tag,
        ));
        if g.job.is_some() || g.last_key == key {
            return;
        }
        let Some(loader) = self.vdet.loader() else {
            return;
        };
        g.last_key = key;
        let resident: HashMap<u64, u64> = g.resident.clone();
        let (st, c) = (st.clone(), ctx.clone());
        // un nodo leído del archivo viene sin editar: el hilo le aplica las ediciones y la selección
        let session = self.ed.session.clone();
        let ops = crate::editing::with_focus(&self.ed.ops, &self.ed.focus);
        let millones = if self.vdet.budget_m == 0 {
            GPU_BUDGET_M
        } else {
            self.vdet.budget_m
        };
        let by_height = st.color_by == ColorBy::HeightAboveGround;
        let ground = g.ground.clone();
        let base = base.clone();
        let ground_key = hash_of((Arc::as_ptr(&base) as usize, self.ed.edit_rev));
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| match loader.lock() {
                Ok(mut l) => l
                    .load_nodes(
                        &o,
                        size.0 as usize,
                        size.1 as usize,
                        viewdetail::budget(millones),
                        viewdetail::MIN_NODE_PX,
                    )
                    .map_err(|e| e.to_string()),
                Err(_) => Err("error interno".to_string()),
            })
            .unwrap_or_else(|_| Err("error interno".to_string()))
            .map(|nodes| {
                let mut b = NodeBatch {
                    ids: Vec::new(),
                    new: Vec::new(),
                    tag,
                };
                let grid = if by_height && nodes.iter().any(|(k, _)| resident.get(&node_id(*k)) != Some(&tag)) {
                    let mut cache = ground.lock().unwrap_or_else(|e| e.into_inner());
                    if cache.as_ref().is_none_or(|c| c.0 != ground_key) {
                        *cache = Some((ground_key, base.ground_grid(1.0).map(Arc::new)));
                    }
                    cache.as_ref().and_then(|c| c.1.clone())
                } else {
                    None
                };
                for (k, s) in nodes {
                    let id = node_id(k);
                    b.ids.push(id);
                    if resident.get(&id) != Some(&tag) {
                        let mut edited = pointbuf::with_edits(&s, session.as_ref(), &ops);
                        if let Some(gr) = &grid {
                            let e = edited.to_mut();
                            e.hag = (0..e.len())
                                .map(|i| gr.height_above_from(e.x[i], e.y[i], e.z[i], e.origin))
                                .collect();
                        }
                        b.new.push((id, Arc::new(pointbuf::pack(&edited, &st, 0.0))));
                    }
                }
                b
            });
            let _ = tx.send(r);
            c.request_repaint();
        });
        g.job = Some((rx, key));
    }
}

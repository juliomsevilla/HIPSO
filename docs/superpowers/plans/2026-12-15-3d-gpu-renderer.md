# Vista 3D en GPU Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dibujar la vista 3D de nubes en la GPU, con carga continua de nodos COPC y cámara de vuelo, sin romper la edición 3D ni el dibujo en CPU.

**Architecture:** Un crate nuevo `hipso-gpu3d` dibuja fuera de pantalla (puntos como cuadriláteros + relieve) a partir de búferes por nodo; `apps/gui` lo llama desde un `egui_wgpu::Callback` en `prepare` y pinta la textura resultante. La cámara sigue siendo `Orbit`/`Projector` (la edición `ViewCut` no cambia). `ViewLoader` pasa a devolver nodos sueltos para subirlos a la GPU sin fusionarlos.

**Tech Stack:** Rust, wgpu 30.0.1 (el de eframe 0.36.2, mismo `Cargo.lock`), WGSL, egui_wgpu, rayon.

**Spec:** `docs/superpowers/specs/2026-12-15-3d-gpu-renderer-design.md`

## Global Constraints

- Código propio a partir de artículos; ni código ni nombres de otros proyectos en código, comentarios, documentación o commits.
- Funciones nuevas opcionales, lineales y medidas; el dibujo en CPU (`view::render_3d_surface`) sigue intacto y es el respaldo.
- Comentarios solo con el porqué, en español de España. Sin `Co-Authored-By` ni menciones a Claude/Anthropic.
- No ejecutar `cargo fmt --all`: formatear solo archivos nuevos (`rustfmt <archivo>`).
- wgpu fijado a `=30.0.1`; los límites de búfer se piden a la tarjeta como en `wgpu_options()` de `apps/gui/src/main.rs`.
- Objetivos medibles: ≥ 30 fps en movimiento con ≥ 5 M puntos a 3120×1600; detalle completo < 0,5 s tras parar.
- Manual, README y web: capítulo = pestaña de la cinta; sin nombrar visores de terceros (`feedback-docs-voice`).

## Review Focus

- Sin adaptador gráfico (o solo por software): cae al dibujo en CPU sin error ni pantalla en blanco.
- Nube sin color RGB: se colorea por el modo elegido, no queda negra.
- Puntos detrás de la cámara o con la cámara dentro de un punto (`depth < 1e-3`): no se dibujan ni producen NaN.
- Nube con 0 puntos en una vista (todo recortado o filtrado): se pinta el fondo, no se cuelga.
- Mover la cámara mientras un nodo se descarga: el nodo viejo no se pinta con la cámara nueva ni se pierde.
- Ediciones sobre puntos del detalle por vista: borrar o seleccionar se ve en la GPU y persiste al recargar nodos.

---

### Task 1: Empaquetado de puntos para la GPU

**Files:**
- Create: `crates/core/src/pointbuf.rs`
- Modify: `crates/core/src/lib.rs` (añadir `pub mod pointbuf;`)
- Test: en el propio `pointbuf.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces: `pub struct PackedPoints { pub pos: Vec<[f32; 4]>, pub rgb: Vec<u32>, pub index: Vec<u32> }` (`pos` = x,y,z locales y tamaño de mundo; `rgb` = R | G<<8 | B<<16; `index` = índice del punto en el almacén) y `pub fn pack(s: &PointStore, st: &Style, spacing: f64) -> PackedPoints` y `pub fn pack_colors(s: &PointStore, st: &Style, index: &[u32]) -> Vec<u32>`.
- Consumes: `PointStore`, `Style::color`, `PointStore::lvl`/`lvl_spacing0`.

- [ ] **Step 1: Tests** `pack_skips_deleted_and_outside`, `pack_size_follows_level_spacing` (nivel 2 con `lvl_spacing0 = 4.0` da tamaño 1.0; sin `lvl` da `spacing`), `pack_colors_highlights_selected` (el color de un seleccionado es `HIGHLIGHT`), `pack_without_rgb_uses_style_mode`.
- [ ] **Step 2: Ejecutar** `cargo test -p hipso-core pointbuf` y comprobar que fallan por falta de módulo.
- [ ] **Step 3: Implementar** `pack` y `pack_colors` según las firmas; `index` permite recolorear tras una edición sin volver a empaquetar posiciones.
- [ ] **Step 4: Ejecutar** los tests; esperado: 4 pasan.
- [ ] **Step 5: Commit** `git add crates/core/src/pointbuf.rs crates/core/src/lib.rs && git commit -m "Empaquetado de puntos para el dibujo 3D en GPU"`

### Task 2: Crate `hipso-gpu3d`: puntos con prueba de profundidad

**Files:**
- Create: `crates/gpu3d/Cargo.toml`, `crates/gpu3d/src/lib.rs`, `crates/gpu3d/src/points.wgsl`, `crates/gpu3d/tests/projection.rs`
- Modify: `Cargo.toml` (miembro `crates/gpu3d`; `wgpu = "=30.0.1"` en `[workspace.dependencies]`)

**Interfaces:**
- Produces:
  - `pub struct Gpu3d` con `Gpu3d::new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self`.
  - `pub fn set_node(&mut self, id: u64, p: &PackedPoints)` y `pub fn remove_node(&mut self, id: u64)`.
  - `pub fn update_colors(&mut self, id: u64, rgb: &[u32])`.
  - `pub struct Camera { pub proj: [f64; 12], pub origin_shift: [f64; 3] }` creada con `Camera::from_orbit(o: &Orbit, w: usize, h: usize, origin: [f64;3])` (usa `Projector::to_array`).
  - `pub struct DrawParams { pub cover: f32, pub min_px: f32, pub max_px: f32, pub far: f32 }`.
  - `pub fn render(&mut self, device, queue, cam: &Camera, p: &DrawParams, size: (u32, u32)) -> &wgpu::TextureView` (color + profundidad lineal en dos texturas).
- Consumes: `PackedPoints` (tarea 1), `Projector::to_array`.

- [ ] **Step 1: Test** `gpu_projection_matches_projector` en `tests/projection.rs`: sin adaptador, `return` (se omite); con adaptador, un punto en una posición conocida dibujado con `min_px = max_px = 3` tiene su centro dentro de 0,5 px de `Projector::apply`, para tres cámaras (yaw 0, 45°, pitch 60° y dist corta). Test `gpu_depth_test_nearest_wins` (dos puntos en el mismo píxel, gana el cercano) y `gpu_point_behind_camera_not_drawn`.
- [ ] **Step 2: Ejecutar** `cargo test -p hipso-gpu3d` y ver que falla.
- [ ] **Step 3: Implementar** el vértice instanciado (6 vértices por punto, `storage` para `pos` y `rgb`, tamaño `clamp(size*f/depth*cover, min_px, max_px)`, profundidad lineal a la segunda salida, `depth/far` como profundidad de prueba). Una tabla de nodos `HashMap<u64, NodeBuf>` y un `draw` por nodo. Pedir límites de búfer a la tarjeta.
- [ ] **Step 4: Ejecutar** los tests; esperado: pasan (o se omiten sin adaptador, anotándolo).
- [ ] **Step 5: Commit** `git add crates/gpu3d Cargo.toml Cargo.lock && git commit -m "Renderizador de puntos en GPU: cuadriláteros con prueba de profundidad"`

### Task 3: Relieve (EDL) y lectura a imagen

**Files:**
- Create: `crates/gpu3d/src/edl.wgsl`, `crates/gpu3d/tests/edl.rs`
- Modify: `crates/gpu3d/src/lib.rs`

**Interfaces:**
- Produces: `pub struct EdlParams { pub radius: u32, pub strength: f32, pub background: [f32; 3] }`; `Gpu3d::render` aplica el relieve cuando `edl: Option<EdlParams>`; `pub fn read_image(&self, device, queue) -> hipso_core::view::Image` para pruebas y capturas.
- Consumes: la salida de la tarea 2.

- [ ] **Step 1: Tests** `edl_flat_plane_keeps_color` (plano frontal: sombra > 0,98) y `edl_step_edge_darkens_far_side` (el lado lejano de un escalón de profundidad se oscurece; el cercano no).
- [ ] **Step 2: Ejecutar** y ver que fallan.
- [ ] **Step 3: Implementar** la pasada en pantalla completa con `log2` de la profundidad lineal de 4 vecinos a `radius` px; los vecinos de fondo (profundidad 0) no cuentan. Valores por defecto: `radius = 1`, `strength = 0.15` (el 0,4 del prototipo ensuciaba el bosque).
- [ ] **Step 4: Ejecutar**; esperado: pasan.
- [ ] **Step 5: Commit** `git commit -am "Relieve en pantalla y lectura a imagen en el renderizador GPU"` (tras `git add` de los archivos nuevos).

### Task 4: `ViewLoader` por nodos

**Files:**
- Modify: `crates/core/src/copc_view.rs`
- Test: `crates/core/src/copc_view.rs` (`#[cfg(test)]`, con la nube COPC sintética que ya usan los tests de este módulo; si no existe, `crates/core/tests/`)

**Interfaces:**
- Produces: `pub type NodeKey = (usize, i32, i32, i32, i32)` y `pub fn load_nodes(&mut self, o: &Orbit, w: usize, h: usize, budget: u64, min_px: f64) -> Result<Vec<(NodeKey, Arc<PointStore>)>>`; `load` pasa a llamar a `load_nodes` y fusionar.
- Consumes: `select`, `fetch` y la caché ya existentes.

- [ ] **Step 1: Tests** `load_nodes_respects_budget`, `load_nodes_same_camera_same_keys` y `load_nodes_small_move_reuses_cached_nodes` (la segunda llamada con la cámara movida un 1 % no lee de disco más del 20 % de los nodos).
- [ ] **Step 2: Ejecutar** y ver que fallan.
- [ ] **Step 3: Implementar** extrayendo de `load` todo hasta la fusión; `load` equivale a `load_nodes` + fusión y debe dar el mismo almacén que antes (test existente intacto).
- [ ] **Step 4: Ejecutar** `cargo test -p hipso-core copc_view`; esperado: todo pasa.
- [ ] **Step 5: Commit** `git commit -am "ViewLoader devuelve nodos sueltos para el dibujo en GPU"`

### Task 5: Dibujo 3D en GPU dentro del panel

**Files:**
- Create: `apps/gui/src/points3d.rs`
- Modify: `apps/gui/src/main.rs` (instalar recursos en `run`, elegir GPU/CPU en el dibujo 3D alrededor de las líneas 6470–6540, `mod points3d;`), `apps/gui/src/viewdetail.rs` (carga continua), `apps/gui/Cargo.toml` (`hipso-gpu3d`), `apps/gui/src/prefs.rs` (ajuste «Dibujo 3D: GPU / CPU»)
- Test: `apps/gui/src/ui_tests.rs`

**Interfaces:**
- Produces: `points3d::install(rs: &egui_wgpu::RenderState)`; `points3d::available() -> bool` (hay adaptador no software); `App::paint_3d_gpu(&mut self, ctx, painter, rect, w, h) -> bool` (`false`: usar CPU).
- Consumes: `Gpu3d` (tareas 2–3), `pack`/`pack_colors` (1), `load_nodes` (4).

- [ ] **Step 1: Tests** `gpu_3d_falls_back_to_cpu_without_adapter` (con `points3d::available()` falso, `paint_3d_gpu` devuelve `false` y el CPU pinta como antes) y `cpu_3d_unchanged_when_gpu_pref_off` (la captura de referencia del CPU es idéntica byte a byte).
- [ ] **Step 2: Ejecutar** y ver que fallan.
- [ ] **Step 3: Implementar** el `CallbackTrait`: `prepare` sube/retira los nodos que cambian (diff por `NodeKey` entre la carga anterior y la nueva) y llama a `Gpu3d::render`; `paint` dibuja la textura en el rectángulo. En `viewdetail.rs`, lanzar `load_nodes` también en movimiento (hilo propio, cancelando el anterior con un contador de generación) y pintar con los nodos ya residentes mientras llegan los nuevos. Quitar el tope de 1 M puntos solo en modo GPU. Ajuste de preferencias con GPU por defecto cuando `available()`.
- [ ] **Step 4: Ejecutar** `cargo test -p hipso-gui`; esperado: pasan. Medir con `HIPSO_VIEW_DEBUG=1` en Kladno y 11684 y anotar fps y tiempo de detalle (criterio: ≥ 30 fps con ≥ 5 M puntos).
- [ ] **Step 5: Commit** `git add apps/gui crates && git commit -m "Vista 3D en GPU con carga continua de nodos y respaldo en CPU"`

### Task 6: Edición visible y coherente en la GPU

**Files:**
- Modify: `apps/gui/src/points3d.rs`, `apps/gui/src/editing.rs` (solo si el detalle por vista no recibe las ediciones)
- Test: `apps/gui/src/ui_tests.rs`, `crates/gpu3d/tests/selection.rs`

**Interfaces:**
- Consumes: `pack_colors`, `Gpu3d::update_colors`, `ViewCut`, `Projector`.
- Produces: `App::refresh_gpu_edits(&mut self)` (recolorea o retira nodos cuando cambian `selected`/`deleted`/clases).

- [ ] **Step 1: Tests** `gpu_selection_matches_viewcut` (los puntos cuyo píxel GPU cae dentro de un polígono son exactamente los que `ViewCut` selecciona, salvo borde de 1 px), `deleted_points_not_drawn_after_edit` y `edits_survive_node_reload` (borrar un punto del detalle, expulsar y volver a cargar su nodo: sigue borrado).
- [ ] **Step 2: Ejecutar** y ver cuáles fallan (el tercero puede revelar que las ediciones no llegan al detalle por vista: es lo que se comprueba aquí).
- [ ] **Step 3: Implementar** `refresh_gpu_edits` con `pack_colors` por nodo afectado; si el tercer test falla, aplicar las operaciones de edición a cada nodo al cargarlo, antes de empaquetarlo.
- [ ] **Step 4: Ejecutar**; esperado: pasan. Comprobar a mano con captura que seleccionar, borrar y reclasificar en Kladno se ven al instante.
- [ ] **Step 5: Commit** `git commit -am "Las ediciones se ven en la vista 3D en GPU y sobreviven a la recarga de nodos"`

### Task 7: Cámara de vuelo

**Files:**
- Modify: `crates/core/src/view.rs` (métodos de `Orbit`), `apps/gui/src/main.rs` (entrada de teclado y ratón en el panel 3D)
- Test: `crates/core/src/view.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces: `Orbit::eye(&self) -> [f64; 3]`, `Orbit::fly_to(eye: [f64; 3], yaw: f64, pitch: f64) -> Orbit` (distancia corta fija), `Orbit::step(&mut self, forward: f64, right: f64, up: f64)` (avance en el plano de la cámara).

- [ ] **Step 1: Tests** `eye_then_fly_to_roundtrip` (el ojo se conserva), `step_forward_moves_along_view_dir` y `step_keeps_projector_consistent` (`project(eye)` queda en el centro de la imagen con `dist` mínimo).
- [ ] **Step 2: Ejecutar** y ver que fallan.
- [ ] **Step 3: Implementar** los tres métodos sin tocar `Projector`; en la GUI, modo «Volar» (W/A/S/D, Q/E, ratón para girar, rueda para velocidad) que usa `fly_to`/`step`, y salida a órbita con una tecla.
- [ ] **Step 4: Ejecutar**; esperado: pasan. Comprobar a mano: recorrer Kladno desde dentro a ≥ 30 fps.
- [ ] **Step 5: Commit** `git commit -am "Cámara de vuelo para recorrer la nube desde dentro"`

### Task 8: Oclusión en pantalla (experimento medido)

**Files:**
- Modify: `crates/gpu3d/src/edl.wgsl` (o un `fill.wgsl` nuevo), `crates/gpu3d/src/lib.rs`
- Test: `crates/gpu3d/tests/fill.rs`

**Interfaces:**
- Produces: `DrawParams::fill: bool`, desactivado por defecto.

- [ ] **Step 1: Test** `fill_closes_one_pixel_holes_without_blurring_edges` (rejilla de puntos con huecos de 1 px: tras el relleno no queda fondo entre ellos; un borde de profundidad grande no se emborrona).
- [ ] **Step 2: Ejecutar** y ver que falla.
- [ ] **Step 3: Implementar** un relleno por vecindad de profundidad (mediana de los vecinos más cercanos cuando el píxel es fondo y ≥ 3 de 4 vecinos no lo son).
- [ ] **Step 4: Ejecutar**; medir el coste en ms en Kladno; **se activa por defecto solo si añade < 2 ms y mejora las capturas de 11684**.
- [ ] **Step 5: Commit** `git commit -am "Relleno de huecos por profundidad, opcional, en el renderizador GPU"`

### Task 9: Capturas, medidas y documentación

**Files:**
- Create: `scripts/bench_3d_gpu.sh`
- Modify: `apps/gui/src/main.rs` (interruptor de arranque `--gpu3d on|off` para capturas), `docs/manual/*` y `README.md` según `feedback-docs-voice`, `docs/superpowers/specs/2026-12-15-3d-gpu-renderer-design.md` (resultados finales), `crates/core/src/manual…` si la ayuda lo exige

**Interfaces:**
- Consumes: todo lo anterior.

- [ ] **Step 1: Escribir** `scripts/bench_3d_gpu.sh`: para Kladno, 11684 y una hoja PNOA, captura con GPU y con CPU y anota ms por fotograma y fps.
- [ ] **Step 2: Ejecutar** el script con la pantalla desbloqueada y `caffeinate -d -i`; guardar las capturas en el directorio temporal.
- [ ] **Step 3: Comprobar** los objetivos de la especificación; si falta alguno, abrir tarea de ajuste (reparto de nodos, tamaños mínimo y máximo, relieve).
- [ ] **Step 4: Documentar** el ajuste «Dibujo 3D», el modo Volar y el relieve en el manual y la web siguiendo la cinta; sin mencionar visores de terceros.
- [ ] **Step 5: Commit** `git commit -am "Medidas, capturas y documentación de la vista 3D en GPU"`

//! Batería de botones: la aplicación entera se dibuja sin ventana, cada botón se pulsa con eventos
//! de puntero y se mira qué cambió. Se lanza con `scripts/prueba_botones.sh`.

use std::cell::RefCell;
use std::collections::VecDeque;

use eframe::App as _;
use eframe::egui::accesskit;
use hipso_core::grid::Grid;
use hipso_core::view::{GeomKind, VectorData};

use super::*;

mod cases;

// ---------------------------------------------------------------------------------- diálogos

thread_local! {
    static ANSWERS: RefCell<VecDeque<Vec<PathBuf>>> = const { RefCell::new(VecDeque::new()) };
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Sustituye a `rfd::FileDialog` en las pruebas.
pub struct FakeDialog;

impl FakeDialog {
    pub fn new() -> Self {
        FakeDialog
    }

    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }

    pub fn set_file_name(self, _name: impl Into<String>) -> Self {
        self
    }

    pub fn set_directory(self, _dir: impl AsRef<Path>) -> Self {
        self
    }

    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }

    fn answer() -> Option<Vec<PathBuf>> {
        ASKED.with(|a| a.set(a.get() + 1));
        ANSWERS.with(|a| a.borrow_mut().pop_front())
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        Self::answer()?.into_iter().next()
    }

    pub fn save_file(self) -> Option<PathBuf> {
        self.pick_file()
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        self.pick_file()
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        Self::answer()
    }
}

pub fn answer(paths: &[&Path]) {
    ANSWERS.with(|a| {
        a.borrow_mut()
            .push_back(paths.iter().map(|p| p.to_path_buf()).collect())
    });
}

pub fn asked() -> usize {
    ASKED.with(std::cell::Cell::get)
}

pub fn clear_answers() {
    ANSWERS.with(|a| a.borrow_mut().clear());
}

// ------------------------------------------------------------------------------------ escena

pub const X0: f64 = 500_000.0;
pub const Y0: f64 = 4_400_000.0;
pub const SIDE: f64 = 40.0;

/// Los archivos sintéticos sobre los que se pulsa, en una carpeta que se borra al soltarla.
pub struct Scene {
    pub dir: PathBuf,
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn ground_z(x: f64, y: f64) -> f64 {
    100.0 + 0.1 * x + 0.05 * y + (x / 7.0).sin()
}

pub const TREES: [[f64; 3]; 5] = [
    [8.0, 8.0, 9.0],
    [20.0, 9.0, 12.0],
    [31.0, 12.0, 8.0],
    [10.0, 28.0, 11.0],
    [22.0, 31.0, 10.0],
];

pub fn points(shift: f64) -> Vec<(f64, f64, f64, u8, u8)> {
    let mut out = Vec::new();
    let mut k = 0u32;
    let mut y = 0.25;
    while y < SIDE {
        let mut x = 0.25;
        while x < SIDE {
            k = k.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let jitter = f64::from((k >> 16) % 100) / 1000.0;
            let z = ground_z(x, y) + shift;
            let roof = (28.0..36.0).contains(&x) && (26.0..34.0).contains(&y);
            if roof {
                out.push((x, y, z + 5.0, 6, 1));
            } else {
                out.push((x + jitter, y, z + jitter / 5.0, 2, 1));
            }
            for t in TREES {
                let d = (x - t[0]).hypot(y - t[1]);
                if d < 3.0 {
                    let top = t[2] * (1.0 - d / 5.0);
                    out.push((x, y, z + top, 5, 1));
                    out.push((x + 0.1, y + 0.1, z + top * 0.6, 4, 2));
                    if d < 0.6 {
                        for h in 1..20 {
                            out.push((x, y + jitter, z + f64::from(h) * 0.2, 4, 2));
                        }
                    }
                }
            }
            x += 0.5;
        }
        y += 0.5;
    }
    // un vano de cable sobre el arbolado y los dos apoyos que lo sostienen
    for i in 0..=360 {
        let x = 2.0 + f64::from(i) * 0.1;
        out.push((x, 9.0, ground_z(x, 9.0) + 14.0, 14, 1));
    }
    for x in [2.0, 38.0] {
        for h in 0..=28 {
            out.push((x, 9.0, ground_z(x, 9.0) + f64::from(h) * 0.5, 15, 1));
        }
    }
    out
}

fn write_las(path: &Path, shift: f64) {
    let pts = points(shift);
    let mut h = vec![0u8; 227];
    h[..4].copy_from_slice(b"LASF");
    h[24] = 1;
    h[25] = 2;
    h[94..96].copy_from_slice(&227u16.to_le_bytes());
    h[96..100].copy_from_slice(&227u32.to_le_bytes());
    h[104] = 1;
    h[105..107].copy_from_slice(&28u16.to_le_bytes());
    h[107..111].copy_from_slice(&(pts.len() as u32).to_le_bytes());
    let first = pts.iter().filter(|p| p.4 == 1).count() as u32;
    h[111..115].copy_from_slice(&first.to_le_bytes());
    h[115..119].copy_from_slice(&(pts.len() as u32 - first).to_le_bytes());
    let offs = [X0, Y0, 0.0];
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut body = Vec::with_capacity(pts.len() * 28);
    for (i, p) in pts.iter().enumerate() {
        let rel = [p.0, p.1, p.2];
        let mut r = [0u8; 28];
        for a in 0..3 {
            let v = (rel[a] * 100.0).round() as i32;
            r[4 * a..4 * a + 4].copy_from_slice(&v.to_le_bytes());
            let w = f64::from(v) * 0.01 + offs[a];
            lo[a] = lo[a].min(w);
            hi[a] = hi[a].max(w);
        }
        r[12..14].copy_from_slice(&((100 + i % 500) as u16).to_le_bytes());
        r[14] = p.4 | (2 << 3);
        r[15] = p.3;
        let pass = match p.0 {
            x if x < 12.0 => 1,
            x if x > 28.0 => 2,
            _ => (i % 2) as u16 + 1,
        };
        r[16] = (p.0 - SIDE / 2.0) as i8 as u8;
        r[18..20].copy_from_slice(&pass.to_le_bytes());
        let time = f64::from(pass) * 1000.0 + i as f64 * 1e-4;
        r[20..28].copy_from_slice(&time.to_le_bytes());
        body.extend_from_slice(&r);
    }
    for a in 0..3 {
        h[131 + 8 * a..139 + 8 * a].copy_from_slice(&0.01f64.to_le_bytes());
        h[155 + 8 * a..163 + 8 * a].copy_from_slice(&offs[a].to_le_bytes());
        h[179 + 16 * a..187 + 16 * a].copy_from_slice(&hi[a].to_le_bytes());
        h[187 + 16 * a..195 + 16 * a].copy_from_slice(&lo[a].to_le_bytes());
    }
    h.extend(body);
    std::fs::write(path, h).unwrap();
}

pub fn write_grid(path: &Path, f: impl Fn(f64, f64) -> f64) {
    let n = SIDE as usize;
    let mut data = Vec::with_capacity(n * n);
    for row in 0..n {
        for col in 0..n {
            let (x, y) = (col as f64 + 0.5, SIDE - row as f64 - 0.5);
            data.push(f(x, y) as f32);
        }
    }
    let g = Grid {
        x0: X0,
        y0: Y0,
        cell: 1.0,
        cols: n,
        rows: n,
        data,
    };
    g.write_tiff(path, Some(25830)).unwrap();
}

pub fn canopy(x: f64, y: f64) -> f64 {
    TREES.iter().fold(0.0, |m: f64, t| {
        let d = (x - t[0]).hypot(y - t[1]);
        if d < 3.0 {
            m.max(t[2] * (1.0 - d / 5.0))
        } else {
            m
        }
    })
}

pub fn write_vector(path: &Path, kind: GeomKind, parts: Vec<Vec<[f64; 2]>>) {
    let n = parts.len();
    let mut d = VectorData {
        fields: vec!["nombre".into(), "h".into(), "id".into()],
        points: kind == GeomKind::Point,
        polygons: kind == GeomKind::Polygon,
        ..VectorData::default()
    };
    for (i, p) in parts.into_iter().enumerate() {
        let p = p.into_iter().map(|q| [q[0] + X0, q[1] + Y0]).collect();
        d.features.push(view::Feature { parts: vec![p] });
        let h = 3.0 + i as f64 * 2.0;
        d.text.push(vec![
            ["a", "b"][i % 2].to_string(),
            format!("{h}"),
            format!("{}", i + 1),
        ]);
        d.num.push(vec![f64::NAN, h, (i + 1) as f64]);
    }
    assert_eq!(d.features.len(), n);
    let prj = hipso_core::vector::prj_for_epsg(25830);
    hipso_core::vector::write_layer(path, &d, kind, prj.as_deref()).unwrap();
}

pub fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x, y + s], [x + s, y + s], [x + s, y], [x, y]]
}

impl Scene {
    pub fn new(name: &str) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("hipso_botones_{}_{name}_{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("salida")).unwrap();
        let s = Scene { dir };
        write_las(&s.cloud(), 0.0);
        write_las(&s.cloud2(), 0.3);
        // por encima de la distancia desde la que «Comparar» da un punto por cambiado
        write_las(&s.raised(), 3.0);
        write_grid(&s.dtm(), ground_z);
        write_grid(&s.dsm(), |x, y| ground_z(x, y) + canopy(x, y));
        write_grid(&s.chm(), canopy);
        write_grid(&s.chm2(), |x, y| {
            canopy(x, y) * if x < 20.0 { 0.2 } else { 1.1 }
        });
        write_grid(&s.holes(), |x, y| {
            if (x - 20.0).hypot(y - 20.0) < 4.0 {
                f64::NAN
            } else {
                ground_z(x, y)
            }
        });
        // menos de un metro de hondo: la ventana descarta de entrada las pozas más profundas
        write_grid(&s.pit(), |x, y| {
            100.0 - (0.8 - (x - 20.0).hypot(y - 20.0) / 8.0).max(0.0)
        });
        let exe = crate::flow_ui::hipso_exe().expect("hace falta hipso compilado");
        let stacked = std::process::Command::new(exe)
            .arg("stack")
            .args([s.dtm(), s.dsm(), s.chm()])
            .arg("-o")
            .arg(s.rgb())
            .output();
        assert!(
            stacked.is_ok_and(|o| o.status.success()),
            "hace falta hipso compilado"
        );
        write_grid(&s.classes(), |x, y| {
            if (x as i64 / 10 + y as i64 / 10) % 2 == 0 {
                1.0
            } else {
                2.0
            }
        });
        write_vector(
            &s.polys(),
            GeomKind::Polygon,
            vec![square(4.0, 4.0, 12.0), square(18.0, 18.0, 14.0)],
        );
        write_vector(
            &s.polys2(),
            GeomKind::Polygon,
            vec![square(10.0, 10.0, 14.0)],
        );
        write_vector(
            &s.lines(),
            GeomKind::Line,
            vec![
                vec![[2.0, 2.0], [20.0, 22.0], [38.0, 36.0]],
                vec![[2.0, 38.0], [38.0, 2.0]],
            ],
        );
        write_vector(
            &s.pts(),
            GeomKind::Point,
            TREES.iter().map(|t| vec![[t[0], t[1]]]).collect(),
        );
        // las herramientas de aprendizaje necesitan muestras de sobra
        write_vector(
            &s.samples(),
            GeomKind::Point,
            (0..40).map(|k| vec![[2.0 + (k % 8) as f64 * 4.5, 2.0 + (k / 8) as f64 * 7.0]]).collect(),
        );
        std::fs::write(
            s.table(),
            "id,especie,x,y\n1,pino,500008,4400008\n2,roble,500020,4400009\n",
        )
        .unwrap();
        s
    }

    pub fn cloud(&self) -> PathBuf {
        self.dir.join("nube.las")
    }
    pub fn cloud2(&self) -> PathBuf {
        self.dir.join("nube2.las")
    }
    pub fn raised(&self) -> PathBuf {
        self.dir.join("elevada.las")
    }
    pub fn dtm(&self) -> PathBuf {
        self.dir.join("mdt.tif")
    }
    pub fn dsm(&self) -> PathBuf {
        self.dir.join("mds.tif")
    }
    pub fn chm(&self) -> PathBuf {
        self.dir.join("chm.tif")
    }
    pub fn chm2(&self) -> PathBuf {
        self.dir.join("chm2.tif")
    }
    pub fn holes(&self) -> PathBuf {
        self.dir.join("huecos.tif")
    }
    pub fn pit(&self) -> PathBuf {
        self.dir.join("poza.tif")
    }
    pub fn rgb(&self) -> PathBuf {
        self.dir.join("rgb.tif")
    }
    pub fn classes(&self) -> PathBuf {
        self.dir.join("clases.tif")
    }
    pub fn polys(&self) -> PathBuf {
        self.dir.join("rodales.shp")
    }
    pub fn polys2(&self) -> PathBuf {
        self.dir.join("corta.shp")
    }
    pub fn lines(&self) -> PathBuf {
        self.dir.join("lineas.shp")
    }
    pub fn pts(&self) -> PathBuf {
        self.dir.join("arboles.shp")
    }
    pub fn samples(&self) -> PathBuf {
        self.dir.join("muestras.shp")
    }
    pub fn table(&self) -> PathBuf {
        self.dir.join("inventario.csv")
    }
    pub fn out(&self) -> PathBuf {
        self.dir.join("salida")
    }
}

// ------------------------------------------------------------------------------------ arnés

/// La aplicación dibujada sin ventana, con lo que se pintó en el último fotograma.
pub struct Ui {
    pub app: App,
    pub ctx: egui::Context,
    frame: eframe::Frame,
    t: f64,
    pub size: Vec2,
    pub texts: Vec<(String, Rect)>,
    /// Todo lo que admite un clic, tenga o no rótulo: papel, rótulo y dónde está.
    pub nodes: Vec<(accesskit::Role, String, Rect)>,
}

fn collect(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Text(t) => {
            let r = Rect::from_min_size(t.pos + t.galley.rect.min.to_vec2(), t.galley.rect.size())
                .intersect(clip);
            if r.is_positive() {
                out.push((t.galley.text().to_string(), r));
            }
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
        _ => {}
    }
}

impl Ui {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        clear_answers();
        let mut ui = Ui {
            app: App::default(),
            ctx,
            frame: eframe::Frame::_new_kittest(),
            t: 0.0,
            size: Vec2::new(2600.0, 1700.0),
            texts: Vec::new(),
            nodes: Vec::new(),
        };
        ui.app.theme_pending = false;
        ui.settle();
        ui
    }

    pub fn step(&mut self, events: Vec<egui::Event>) {
        self.t += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.t),
            // el límite de una tarjeta corriente: sin él egui supone 2048 y la planta no cabe
            max_texture_side: Some(8192),
            events,
            ..egui::RawInput::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        self.texts.clear();
        for cs in &out.shapes {
            collect(&cs.shape, cs.clip_rect, &mut self.texts);
        }
        if let Some(update) = out.platform_output.accesskit_update.take() {
            self.nodes = update
                .nodes
                .iter()
                .filter_map(|(_, n)| {
                    if n.is_disabled() || !n.supports_action(accesskit::Action::Click) {
                        return None;
                    }
                    let b = n.bounds()?;
                    let r = Rect::from_min_max(
                        Pos2::new(b.x0 as f32, b.y0 as f32),
                        Pos2::new(b.x1 as f32, b.y1 as f32),
                    );
                    let label = n
                        .label()
                        .or_else(|| n.value())
                        .unwrap_or_default()
                        .to_string();
                    Some((n.role(), label, r))
                })
                .collect();
        }
        out.drop_without_applying_deltas();
    }

    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.step(Vec::new());
        }
    }

    /// Espera a que acabe lo que corre en segundo plano.
    pub fn wait(&mut self) -> Result<(), String> {
        let start = Instant::now();
        loop {
            self.step(Vec::new());
            let a = &self.app;
            let busy = a.running.is_some()
                || a.loading.is_some()
                || !a.img_jobs.is_empty()
                || a.info_run.is_some()
                || !a.cli.running_is_empty()
                || a.flow_running();
            if !busy {
                self.settle();
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(90) {
                return Err("el trabajo no termina en 90 s".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    pub fn click_at(&mut self, p: Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // fuera de la ventana de un doble clic
        self.t += 0.5;
        self.step(vec![egui::Event::PointerMoved(p)]);
        self.step(vec![press(true)]);
        self.step(vec![press(false)]);
        self.step(Vec::new());
        self.step(Vec::new());
    }

    /// Dónde está pintado el texto `s`, entre los que cumplen `wanted`; el último pintado es el de
    /// arriba.
    pub fn find(&self, s: &str, wanted: impl Fn(Rect) -> bool) -> Option<Rect> {
        self.texts
            .iter()
            .rev()
            .find(|(t, r)| t == s && wanted(*r))
            .map(|(_, r)| *r)
    }

    pub fn has(&self, s: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(s))
    }

    pub fn wheel(&mut self, at: Pos2, dy: f32) {
        self.step(vec![egui::Event::PointerMoved(at)]);
        self.step(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..12 {
            self.step(Vec::new());
        }
    }

    /// El botón de ejecutar de la ventana de proceso abierta. Las ventanas largas abren con el pie
    /// fuera de la vista y hay que bajar por ellas.
    pub fn run_button(&mut self) -> Option<Rect> {
        self.settle();
        for _ in 0..4 {
            // asomando apenas por el borde de la ventana no se puede pulsar
            if let Some((_, r)) = self
                .texts
                .iter()
                .rev()
                .find(|t| t.0.starts_with("▶  ") && t.1.height() > 10.0)
            {
                return Some(*r);
            }
            self.wheel(Pos2::new(self.size.x - 300.0, 450.0), -1500.0);
        }
        None
    }

    /// Con `HIPSO_VOLCAR` en el entorno, el texto pintado, para ver por qué falla un caso.
    pub fn dump(&self) {
        if std::env::var_os("HIPSO_VOLCAR").is_some() {
            for (t, r) in &self.texts {
                println!(
                    "  {:>5.0},{:<5.0} {}",
                    r.min.x,
                    r.min.y,
                    t.replace('\n', " ⏎ ").chars().take(100).collect::<String>()
                );
            }
            for l in &self.app.log {
                println!("  log: {l}");
            }
        }
    }

    pub fn press(&mut self, s: &str) -> Result<(), String> {
        let r = self
            .find(s, |_| true)
            .ok_or_else(|| format!("no está a la vista «{s}»"))?;
        self.click_at(r.center());
        Ok(())
    }

    /// El primer botón (por posición, de arriba abajo) cuyo rótulo es `label`.
    pub fn buttons(&self, label: &str) -> Vec<Rect> {
        let mut v: Vec<Rect> = self
            .texts
            .iter()
            .filter(|(t, _)| t == label)
            .map(|(_, r)| *r)
            .collect();
        v.sort_by(|a, b| {
            a.min
                .y
                .total_cmp(&b.min.y)
                .then(a.min.x.total_cmp(&b.min.x))
        });
        v
    }

    /// Un botón de la cinta por su rótulo, que puede ir en dos líneas.
    pub fn ribbon_label(&self, label: &str) -> Option<Rect> {
        // debajo de 142 están los rótulos de los grupos, que pueden llamarse como un botón
        let in_ribbon = |r: Rect| r.min.y >= 66.0 && r.center().y <= 142.0;
        let mut lines = label.split('\n');
        let first = lines.next()?;
        match lines.next() {
            None => self.find(first, in_ribbon),
            Some(second) => self
                .texts
                .iter()
                .filter(|(t, r)| t == first && in_ribbon(*r))
                .find(|(_, r)| {
                    self.find(second, |q| {
                        (q.center().x - r.center().x).abs() < 3.0
                            && (q.center().y - r.center().y - 12.0).abs() < 4.0
                    })
                    .is_some()
                })
                .map(|(_, r)| *r),
        }
    }

    pub fn press_ribbon(&mut self, label: &str) -> Result<(), String> {
        let r = self
            .ribbon_label(label)
            .ok_or_else(|| format!("no está en la cinta «{}»", label.replace('\n', " ")))?;
        self.click_at(r.center());
        Ok(())
    }

    /// Como [`Self::load`], dejando el aviso en pantalla.
    pub fn open(&mut self, files: &[PathBuf]) {
        let ctx = self.ctx.clone();
        self.app.open_files(&ctx, files.to_vec());
        self.wait().unwrap();
        self.settle();
    }

    /// Abre en la aplicación los archivos de la escena, por la misma puerta que «Abrir».
    pub fn load(&mut self, files: &[PathBuf]) {
        let ctx = self.ctx.clone();
        self.app.open_files(&ctx, files.to_vec());
        self.wait().unwrap();
        self.app.added = None;
        self.app.notice = None;
        self.settle();
    }

    pub fn load_scene(&mut self, s: &Scene) {
        self.load(&[s.cloud(), s.dtm(), s.polys(), s.lines(), s.pts()]);
    }

    /// Las líneas de registro desde `from` que cuentan un fallo.
    pub fn failures(&self, from: usize) -> Vec<String> {
        self.app.log[from.min(self.app.log.len())..]
            .iter()
            .filter(|l| {
                let l = l.to_lowercase();
                l.starts_with("error")
                    || l.contains("falló")
                    || l.contains("error interno")
                    || l.contains("panicked")
            })
            .cloned()
            .collect()
    }
}

// ------------------------------------------------------------------------------------ informe

/// Corre cada caso por separado: un fallo o un pánico no detiene los demás.
pub struct Report {
    section: &'static str,
    done: usize,
    failed: Vec<String>,
    skipped: Vec<String>,
}

impl Report {
    pub fn new(section: &'static str) -> Self {
        Report {
            section,
            done: 0,
            failed: Vec::new(),
            skipped: Vec::new(),
        }
    }

    pub fn case(&mut self, name: &str, f: impl FnOnce() -> Result<(), String>) {
        if let Ok(only) = std::env::var("HIPSO_SOLO")
            && !name.contains(&only)
        {
            return;
        }
        self.done += 1;
        let before = self.failed.len();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => self.failed.push(format!("{name}: {e}")),
            Err(p) => {
                let m = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                self.failed.push(format!("{name}: PÁNICO {m}"));
            }
        }
        // al momento: si se para a medias, lo encontrado no se pierde
        if let Some(f) = self.failed.get(before) {
            println!("- FALLO {f}");
        }
    }

    pub fn tally(&self) -> String {
        format!("{} casos, {} fallos", self.done, self.failed.len())
    }

    pub fn skip(&mut self, name: &str, why: &str) {
        self.skipped.push(format!("{name}: {why}"));
    }

    pub fn finish(self) {
        let mut text = format!(
            "## {}\n\n{} casos, {} fallos\n",
            self.section,
            self.done,
            self.failed.len()
        );
        for f in &self.failed {
            text.push_str(&format!("- FALLO {f}\n"));
        }
        for s in &self.skipped {
            text.push_str(&format!("- no cubierto {s}\n"));
        }
        if let Some(dir) = std::env::var_os("HIPSO_INFORME") {
            let file = PathBuf::from(dir).join(format!("{}.md", self.section));
            std::fs::write(file, &text).unwrap();
        }
        println!("{text}");
        assert!(
            self.failed.is_empty(),
            "{} fallos en {}",
            self.failed.len(),
            self.section
        );
    }
}

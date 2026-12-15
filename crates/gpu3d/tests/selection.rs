use hipso_core::edit::{self, Attr, Mode, Region, SelOp, ViewCut};
use hipso_core::pointbuf::{PackedPoints, pack};
use hipso_core::view::{Orbit, PointStore, Style};
use hipso_gpu3d::{Camera, DrawParams, Gpu3d};

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

const SIZE: (u32, u32) = (200, 120);
const PARAMS: DrawParams = DrawParams {
    cover: 1.0,
    min_px: 2.0,
    max_px: 2.0,
    far: 10_000.0,
};

fn grid() -> PointStore {
    let mut s = PointStore::default();
    for ix in 0..20 {
        for iz in 0..12 {
            s.x.push(ix as f32 - 10.0);
            s.y.push(0.0);
            s.z.push(iz as f32 - 6.0);
            s.class.push(2);
            s.intensity.push(0);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        }
    }
    s
}

fn cam() -> Orbit {
    Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    }
}

fn render(g: &mut Gpu3d) -> hipso_core::view::Image {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    g.render(
        &Camera::from_orbit(&cam(), w, h, [0.0; 3]),
        &PARAMS,
        None,
        SIZE,
    );
    g.read_image()
}

fn is_cyan(img: &hipso_core::view::Image, x: f64, y: f64) -> bool {
    let i = (y.floor() as usize * img.w + x.floor() as usize) * 4;
    img.rgba[i..i + 3] == [0, 255, 255]
}

#[test]
fn gpu_selection_matches_viewcut() {
    let Some((d, q)) = device() else { return };
    let mut s = grid();
    let o = cam();
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let poly = edit::rectangle([90.0, 50.0], [115.0, 70.0]);
    let ops = [SelOp {
        mode: Mode::New,
        region: Region::View(ViewCut::new(&o, w, h, poly, None)),
        attr: Attr::default(),
    }];
    s.selected = edit::selection(&s, &ops);
    assert!(s.selected.iter().any(|b| *b) && s.selected.iter().any(|b| !*b));
    let p: PackedPoints = pack(&s, &Style::default(), 1.0);
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &p);
    let img = render(&mut g);
    for i in 0..s.len() {
        let (x, y) = o
            .project(
                [f64::from(s.x[i]), f64::from(s.y[i]), f64::from(s.z[i])],
                w,
                h,
            )
            .unwrap();
        assert_eq!(
            is_cyan(&img, x, y),
            s.selected[i],
            "punto {i} en {x:.1},{y:.1}"
        );
    }
}

#[test]
fn deleted_points_not_drawn_after_edit() {
    let Some((d, q)) = device() else { return };
    let mut s = grid();
    s.deleted = vec![false; s.len()];
    s.deleted[130] = true;
    let o = cam();
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let (x, y) = o
        .project([f64::from(s.x[130]), 0.0, f64::from(s.z[130])], w, h)
        .unwrap();
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &pack(&s, &Style::default(), 1.0));
    let img = render(&mut g);
    let i = (y.floor() as usize * img.w + x.floor() as usize) * 4;
    assert_eq!(
        img.rgba[i..i + 3],
        [0, 0, 0],
        "el punto borrado deja el fondo"
    );
}

#[test]
fn recolor_updates_without_touching_positions() {
    let Some((d, q)) = device() else { return };
    let mut s = grid();
    let st = Style::default();
    let p = pack(&s, &st, 1.0);
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &p);
    s.selected = vec![true; s.len()];
    g.update_colors(1, &hipso_core::pointbuf::pack_colors(&s, &st, &p.index));
    let o = cam();
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let img = render(&mut g);
    let (x, y) = o.project([0.0, 0.0, 0.0], w, h).unwrap();
    assert!(is_cyan(&img, x, y));
}

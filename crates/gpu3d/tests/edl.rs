use hipso_core::pointbuf::PackedPoints;
use hipso_core::view::Orbit;
use hipso_gpu3d::{Camera, DrawParams, EdlParams, Gpu3d};

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

const SIZE: (u32, u32) = (200, 120);
const PARAMS: DrawParams = DrawParams {
    cover: 1.0,
    min_px: 4.0,
    max_px: 4.0,
    far: 10_000.0,
};

/// Una rejilla de puntos blancos frontal a la cámara, a `y` de profundidad, entre `x0` y `x1`.
fn plane(x0: f32, x1: f32, y: f32) -> PackedPoints {
    let mut p = PackedPoints::default();
    let mut x = x0;
    while x < x1 {
        let mut z = -20.0;
        while z < 20.0 {
            p.pos.push([x, y, z, 1.0]);
            p.rgb.push(0x00ff_ffff);
            p.index.push(p.pos.len() as u32 - 1);
            z += 0.4;
        }
        x += 0.4;
    }
    p
}

fn render(g: &mut Gpu3d) -> hipso_core::view::Image {
    let o = Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    };
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let edl = EdlParams {
        radius: 1,
        strength: 1.0,
        background: [0.0; 3],
        fill: false,
    };
    g.render(
        &Camera::from_orbit(&o, w, h, [0.0; 3]),
        &PARAMS,
        Some(edl),
        SIZE,
    );
    g.read_image()
}

fn px(img: &hipso_core::view::Image, x: usize, y: usize) -> u8 {
    img.rgba[(y * img.w + x) * 4]
}

#[test]
fn edl_flat_plane_keeps_color() {
    let Some((d, q)) = device() else { return };
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &plane(-20.0, 20.0, 0.0));
    let img = render(&mut g);
    assert!(px(&img, 100, 60) >= 250, "un plano frontal no se oscurece");
}

#[test]
fn edl_step_edge_darkens_far_side() {
    let Some((d, q)) = device() else { return };
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &plane(-20.0, 0.0, 0.0));
    g.set_node(2, &plane(0.0, 20.0, 10.0));
    let img = render(&mut g);
    assert!(px(&img, 96, 60) >= 250, "el lado cercano no cambia");
    let far = (101..110).map(|x| px(&img, x, 60)).min().unwrap();
    assert!(
        far < 200,
        "el lado lejano junto al escalón se oscurece: {far}"
    );
}

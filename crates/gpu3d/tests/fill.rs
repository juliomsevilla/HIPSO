use hipso_core::pointbuf::PackedPoints;
use hipso_core::view::Orbit;
use hipso_gpu3d::{Camera, DrawParams, EdlParams, Gpu3d};

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

const SIZE: (u32, u32) = (200, 120);
// cuadrados de 2 px con un paso de 3 px: quedan líneas de fondo de un píxel entre ellos
const PARAMS: DrawParams = DrawParams {
    cover: 1.0,
    min_px: 2.0,
    max_px: 2.0,
    far: 10_000.0,
};

fn plane() -> PackedPoints {
    let mut p = PackedPoints::default();
    let step = 3.0 / 2.64;
    let mut x = -15.0f32;
    while x < 15.0 {
        let mut z = -8.0f32;
        while z < 8.0 {
            p.pos.push([x, 0.0, z, 1.0]);
            p.rgb.push(0x00ff_ffff);
            p.index.push(p.pos.len() as u32 - 1);
            z += step;
        }
        x += step;
    }
    p
}

fn black_fraction(fill: bool) -> (f64, bool) {
    let (d, q) = device().expect("adaptador");
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &plane());
    let o = Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    };
    let edl = EdlParams {
        radius: 1,
        strength: 0.0,
        background: [0.0; 3],
        fill,
    };
    g.render(
        &Camera::from_orbit(&o, 200, 120, [0.0; 3]),
        &PARAMS,
        Some(edl),
        SIZE,
    );
    let img = g.read_image();
    let px = |x: usize, y: usize| img.rgba[(y * img.w + x) * 4];
    let mut black = 0;
    for y in 50..70 {
        for x in 80..120 {
            black += usize::from(px(x, y) == 0);
        }
    }
    // el plano acaba en x = 100 ± 39.6 px: 3 px más allá sigue siendo fondo
    (black as f64 / 800.0, px(100 + 43, 60) == 0)
}

#[test]
fn fill_closes_one_pixel_holes_without_blurring_edges() {
    if device().is_none() {
        return;
    }
    let (without, _) = black_fraction(false);
    let (with, outside_black) = black_fraction(true);
    assert!(
        without > 0.4,
        "sin relleno quedan líneas de fondo: {without}"
    );
    assert!(with < 0.2, "con relleno solo quedan los cruces: {with}");
    assert!(outside_black, "el borde de la silueta no se emborrona");
}

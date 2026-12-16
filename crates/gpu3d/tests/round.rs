use hipso_core::pointbuf::PackedPoints;
use hipso_core::view::Orbit;
use hipso_gpu3d::{Camera, DrawParams, EdlParams, Gpu3d};

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

fn lit_pixels(round: bool, px: f32) -> usize {
    let (d, q) = device().expect("adaptador");
    let mut g = Gpu3d::new(&d, &q);
    g.set_round(round);
    let mut p = PackedPoints::default();
    p.pos.push([0.0, 0.0, 0.0, 1.0]);
    p.rgb.push(0x00ff_ffff);
    p.index.push(0);
    g.set_node(1, &p);
    let o = Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    };
    let params = DrawParams {
        cover: 1.0,
        min_px: px,
        max_px: px,
        far: 10_000.0,
    };
    let edl = EdlParams {
        radius: 1,
        strength: 0.0,
        background: [0.0; 3],
        fill: false,
    };
    g.render(
        &Camera::from_orbit(&o, 200, 120, [0.0; 3]),
        &params,
        Some(edl),
        (200, 120),
    );
    let img = g.read_image();
    (0..img.w * img.h).filter(|i| img.rgba[i * 4] > 128).count()
}

#[test]
fn round_points_cover_a_circle_and_square_ones_the_whole_quad() {
    if device().is_none() {
        return;
    }
    let square = lit_pixels(false, 40.0) as f64;
    let round = lit_pixels(true, 40.0) as f64;
    assert!((square - 1600.0).abs() < 100.0, "cuadrado: {square}");
    let ratio = round / square;
    assert!(
        (ratio - std::f64::consts::FRAC_PI_4).abs() < 0.06,
        "círculo: {ratio}"
    );
}

#[test]
fn tiny_round_points_stay_square() {
    if device().is_none() {
        return;
    }
    assert_eq!(lit_pixels(true, 2.0), lit_pixels(false, 2.0));
}

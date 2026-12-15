use hipso_core::pointbuf::PackedPoints;
use hipso_core::view::Orbit;
use hipso_gpu3d::{Camera, DrawParams, Gpu3d};

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

fn one(p: [f32; 3], rgb: u32) -> PackedPoints {
    PackedPoints {
        pos: vec![[p[0], p[1], p[2], 1.0]],
        rgb: vec![rgb],
        index: vec![0],
    }
}

const FIXED: DrawParams = DrawParams {
    cover: 1.0,
    min_px: 3.0,
    max_px: 3.0,
    far: 10_000.0,
};
const SIZE: (u32, u32) = (200, 120);

fn bbox(img: &hipso_core::view::Image) -> Option<(f64, f64)> {
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in 0..img.h {
        for x in 0..img.w {
            if img.rgba[(y * img.w + x) * 4..][..3] != [0, 0, 0] {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    (x0 != usize::MAX).then(|| ((x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0))
}

#[test]
fn gpu_projection_matches_projector() {
    let Some((d, q)) = device() else { return };
    let cams = [
        (0.0, 0.0, 50.0),
        (45f64.to_radians(), 20f64.to_radians(), 30.0),
        (-30f64.to_radians(), 60f64.to_radians(), 10.0),
    ];
    for (yaw, pitch, dist) in cams {
        let mut g = Gpu3d::new(&d, &q);
        g.set_node(1, &one([3.0, 2.0, 1.0], 0x00ff_ffff));
        let o = Orbit {
            target: [0.0, 0.0, 0.0],
            yaw,
            pitch,
            dist,
            exaggeration: 1.0,
        };
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        g.render(&Camera::from_orbit(&o, w, h, [0.0; 3]), &FIXED, None, SIZE);
        let (cx, cy) = bbox(&g.read_image()).expect("el punto se dibuja");
        let (ex, ey) = o
            .project([3.0, 2.0, 1.0], w, h)
            .expect("delante de la cámara");
        assert!(
            (cx - ex).abs() <= 0.75 && (cy - ey).abs() <= 0.75,
            "{cx},{cy} frente a {ex},{ey}"
        );
    }
}

#[test]
fn gpu_depth_test_nearest_wins() {
    let Some((d, q)) = device() else { return };
    let mut g = Gpu3d::new(&d, &q);
    // mismo píxel: el azul (y menor) está más cerca de la cámara con yaw 0
    g.set_node(1, &one([0.0, 5.0, 0.0], 0x0000_00ff));
    g.set_node(2, &one([0.0, -5.0, 0.0], 0x00ff_0000));
    let o = Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    };
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    g.render(&Camera::from_orbit(&o, w, h, [0.0; 3]), &FIXED, None, SIZE);
    let img = g.read_image();
    let c = ((h / 2) * w + w / 2) * 4;
    assert_eq!(
        &img.rgba[c..c + 3],
        &[0, 0, 255],
        "el punto cercano debe tapar al lejano"
    );
}

#[test]
fn gpu_point_behind_camera_not_drawn() {
    let Some((d, q)) = device() else { return };
    let mut g = Gpu3d::new(&d, &q);
    g.set_node(1, &one([0.0, -80.0, 0.0], 0x00ff_ffff));
    let o = Orbit {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        dist: 50.0,
        exaggeration: 1.0,
    };
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    g.render(&Camera::from_orbit(&o, w, h, [0.0; 3]), &FIXED, None, SIZE);
    assert!(bbox(&g.read_image()).is_none());
    assert!(g.read_depth().iter().all(|z| z.is_finite()));
}

#[test]
fn gpu_far_points_are_visible_with_default_params() {
    let Some((d, q)) = device() else { return };
    let mut g = Gpu3d::new(&d, &q);
    // un punto a 50 km: una cámara de vuelo sobre una nube aérea ve así de lejos
    g.set_node(1, &one([0.0, 50_000.0, 0.0], 0x00ff_ffff));
    let o = Orbit { target: [0.0; 3], yaw: 0.0, pitch: 0.0, dist: 0.5, exaggeration: 1.0 };
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let p = DrawParams { min_px: 3.0, max_px: 3.0, ..DrawParams::default() };
    g.render(&Camera::from_orbit(&o, w, h, [0.0; 3]), &p, None, SIZE);
    assert!(bbox(&g.read_image()).is_some());
}

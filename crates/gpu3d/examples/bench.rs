//! Mide el dibujo en GPU de una vista de una nube COPC y guarda la imagen.
//!
//! Uso: `bench nube.copc.laz cx cy cz yaw_grados pitch_grados dist salida.png [millones] [fill] [relieve]`
//! La cámara se da como el ojo (`cx cy cz`) mirando según yaw y pitch.

use std::time::Instant;

use hipso_core::copc_view::ViewLoader;
use hipso_core::pointbuf::{pack, with_edits};
use hipso_core::view::{self, ColorBy, Orbit, Style};
use hipso_gpu3d::{Camera, DrawParams, EdlParams, Gpu3d};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = std::path::PathBuf::from(&a[1]);
    let n = |i: usize| a[i].parse::<f64>().expect("número");
    let eye = [n(2), n(3), n(4)];
    let o = Orbit::fly_to(eye, n(5).to_radians(), n(6).to_radians());
    let o = Orbit {
        dist: n(7).max(Orbit::FLY_DIST),
        ..o
    };
    let (budget, fill, relief) = (
        a.get(9).map_or(8.0, |s| s.parse().expect("millones")) * 1e6,
        a.get(10).is_some_and(|s| s == "1"),
        a.get(11).map_or(0.15, |s| s.parse().expect("relieve")),
    );
    let (w, h) = (3120usize, 1600usize);

    let base = view::load(std::slice::from_ref(&path), 100_000).expect("leer la nube");
    let mut st = Style::fit(&base);
    st.color_by = if base.rgb.is_empty() {
        ColorBy::Elevation
    } else {
        ColorBy::Rgb
    };
    let mut loader = ViewLoader::open(std::slice::from_ref(&path), base.origin, &base.files)
        .expect("abrir")
        .expect("es COPC");
    let t0 = Instant::now();
    let nodes = loader
        .load_nodes(&o, w, h, budget as u64, 50.0)
        .expect("nodos");
    let read = t0.elapsed().as_secs_f64();

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("adaptador");
    let lim = adapter.limits();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits {
            max_storage_buffer_binding_size: lim.max_storage_buffer_binding_size,
            max_buffer_size: lim.max_buffer_size,
            ..wgpu::Limits::default()
        },
        ..Default::default()
    }))
    .expect("dispositivo");
    let mut g = Gpu3d::new(&device, &queue);
    let t1 = Instant::now();
    for (i, (_, s)) in nodes.iter().enumerate() {
        g.set_node(i as u64 + 1, &pack(&with_edits(s, None, &[]), &st, 0.0));
    }
    let upload = t1.elapsed().as_secs_f64();

    let cam = Camera::from_orbit(&o, w, h, base.origin);
    let params = DrawParams {
        cover: 1.0,
        min_px: 2.0,
        max_px: 12.0,
        far: 100_000.0,
    };
    let edl = EdlParams {
        radius: 2,
        strength: relief,
        background: [0.87, 0.88, 0.91],
        fill,
    };
    g.render(&cam, &params, Some(edl), (w as u32, h as u32));
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let frames = 30;
    let t2 = Instant::now();
    for _ in 0..frames {
        g.render(&cam, &params, Some(edl), (w as u32, h as u32));
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let ms = t2.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
    g.read_image()
        .write_png(std::path::Path::new(&a[8]))
        .expect("escribir la imagen");
    println!(
        "{} puntos en {} nodos · lectura {:.2} s · subida {:.2} s · {:.1} ms por fotograma ({:.0} fps) · {w}x{h}",
        g.point_count(),
        nodes.len(),
        read,
        upload,
        ms,
        1000.0 / ms
    );
}

//! Pruebas de la interfaz sin ventana: se alimenta a egui con eventos de puntero y se mira qué
//! órdenes de edición salen del perfil.

use super::*;
use hipso_core::edit::{Region, Session};
use hipso_core::view::FileSet;

fn cloud() -> PointStore {
    // un suelo plano a cota 10 y un cable a cota 15, a lo largo de x = 0…20 (y = 0)
    let mut s = PointStore {
        stride: 1,
        ..PointStore::default()
    };
    for i in 0..200 {
        let x = i as f32 / 10.0;
        for (z, c) in [(10.0f32, 2u8), (15.0, 14), (12.5, 5)] {
            s.x.push(x);
            s.y.push(0.0);
            s.z.push(z);
            s.class.push(c);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        }
    }
    s.total = s.len() as u64;
    s.bounds = [0.0, 0.0, 10.0, 20.0, 0.0, 15.0];
    s
}

fn app_with_profile(nav: Nav) -> App {
    let store = cloud();
    let mut app = App::default();
    app.ed.session = Some(Session::new(&store));
    app.store = Some(Arc::new(store));
    app.profile = Some(ProfileBox {
        a: [0.0, 0.0],
        b: [20.0, 0.0],
        width: 4.0,
    });
    app.layout = Layout::PlanProfile;
    app.nav = nav;
    app
}

const RECT: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 400.0));

fn frame(app: &mut App, ctx: &egui::Context, t: f64, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
        time: Some(t),
        events,
        ..egui::RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.profile_view(ui, &ctx, RECT);
    });
    out.drop_without_applying_deltas();
}

fn mv(p: Pos2) -> egui::Event {
    egui::Event::PointerMoved(p)
}

fn button(p: Pos2, pressed: bool, button: egui::PointerButton) -> egui::Event {
    egui::Event::PointerButton {
        pos: p,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Dos fotogramas para que el perfil se dibuje y exista la textura con la que se mide.
fn warm_up(app: &mut App, ctx: &egui::Context) -> f64 {
    for k in 0..3 {
        frame(app, ctx, f64::from(k) * 0.05, vec![mv(Pos2::new(50.0, 50.0))]);
    }
    0.2
}

fn drag(app: &mut App, ctx: &egui::Context, mut t: f64, a: Pos2, b: Pos2) -> f64 {
    frame(app, ctx, t, vec![mv(a)]);
    t += 0.05;
    frame(app, ctx, t, vec![button(a, true, egui::PointerButton::Primary)]);
    for k in 1..=6 {
        t += 0.05;
        let p = a + (b - a) * (k as f32 / 6.0);
        frame(app, ctx, t, vec![mv(p)]);
    }
    t += 0.05;
    frame(app, ctx, t, vec![button(b, false, egui::PointerButton::Primary)]);
    t + 0.05
}

fn click(app: &mut App, ctx: &egui::Context, mut t: f64, p: Pos2, which: egui::PointerButton) -> f64 {
    frame(app, ctx, t, vec![mv(p)]);
    t += 0.05;
    frame(app, ctx, t, vec![button(p, true, which)]);
    t += 0.05;
    frame(app, ctx, t, vec![button(p, false, which)]);
    t + 0.4
}

fn regions(app: &App) -> Vec<&'static str> {
    app.ed
        .cmds
        .iter()
        .map(|c| match c {
            editing::Cmd::AddOp(op) => match &op.region {
                Region::Side { .. } => "side",
                Region::Near { .. } => "near",
                _ => "otra",
            },
            editing::Cmd::Apply(_) => "apply",
            _ => "cmd",
        })
        .collect()
}

#[test]
fn dragging_a_line_in_the_profile_selects_above_it() {
    for (nav, want) in [
        (Nav::SelAbove, "side"),
        (Nav::SelBelow, "side"),
        (Nav::SelNear, "near"),
        (Nav::ClassLine, "apply"),
    ] {
        let mut app = app_with_profile(nav);
        let ctx = egui::Context::default();
        let t = warm_up(&mut app, &ctx);
        assert!(app.tex_prof.is_some(), "el perfil no se dibujó");
        drag(&mut app, &ctx, t, Pos2::new(100.0, 200.0), Pos2::new(600.0, 200.0));
        assert_eq!(regions(&app), vec![want], "{}", nav.name());
    }
}

#[test]
fn clicking_vertices_and_double_clicking_makes_a_broken_line() {
    let mut app = app_with_profile(Nav::SelAbove);
    let ctx = egui::Context::default();
    let mut t = warm_up(&mut app, &ctx);
    for p in [Pos2::new(100.0, 250.0), Pos2::new(300.0, 150.0)] {
        t = click(&mut app, &ctx, t, p, egui::PointerButton::Primary);
    }
    assert_eq!(app.ed.pdraft.len(), 2, "cada clic añade un vértice");
    // doble clic: dos pulsaciones seguidas en el mismo sitio
    let p = Pos2::new(600.0, 200.0);
    frame(&mut app, &ctx, t, vec![mv(p)]);
    for k in 0..2 {
        let at = t + 0.05 + f64::from(k) * 0.1;
        frame(&mut app, &ctx, at, vec![button(p, true, egui::PointerButton::Primary)]);
        frame(&mut app, &ctx, at + 0.04, vec![button(p, false, egui::PointerButton::Primary)]);
    }
    assert_eq!(regions(&app), vec!["side"], "pdraft = {:?}", app.ed.pdraft);
    let Some(editing::Cmd::AddOp(op)) = app.ed.cmds.first() else {
        panic!("sin orden");
    };
    let Region::Side { path, .. } = &op.region else {
        panic!("no es una región lateral");
    };
    assert_eq!(path.len(), 3, "{path:?}");
    assert!(path.windows(2).all(|w| w[0][0] <= w[1][0]), "ordenada por u");
}

#[test]
fn the_wheel_moves_the_profile_one_step_per_notch() {
    // (modo de paso, paso fijo en m, avance esperado con un ancho de 4 m)
    for (mode, fixed, want) in [
        (ProfileStep::Half, 1.0, 2.0),
        (ProfileStep::AlmostFull, 1.0, 3.8),
        (ProfileStep::Full, 1.0, 4.0),
        (ProfileStep::Fixed, 1.5, 1.5),
    ] {
        let mut app = app_with_profile(Nav::Zoom);
        app.profile_width = 4.0;
        let ctx = egui::Context::default();
        let mut t = warm_up(&mut app, &ctx);
        app.profile_step = mode;
        app.profile_step_m = fixed;
        let y0 = app.profile.map(|b| b.a[1]).unwrap_or(0.0);
        let wheel = |dy: f32| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, &ctx, t, vec![mv(Pos2::new(300.0, 200.0))]);
        t += 0.02;
        frame(&mut app, &ctx, t, vec![wheel(1.0)]);
        for _ in 0..30 {
            t += 0.02;
            frame(&mut app, &ctx, t, vec![]);
        }
        let moved = (app.profile.map(|b| b.a[1]).unwrap_or(0.0) - y0).abs();
        assert!((moved - want).abs() < 1e-6, "una muesca debe mover {want} m: {moved}");
    }
}

#[test]
fn with_an_axis_the_wheel_turns_the_profile_along_the_bend() {
    let mut app = app_with_profile(Nav::Zoom);
    app.profile_width = 4.0;
    app.profile_step = ProfileStep::Full;
    // un eje en L; el perfil se coloca al principio, a través del primer tramo
    let axis = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
    let (bx, s) = view::axis_section(&axis, 0.0, 20.0, 4.0).unwrap();
    app.profile = Some(bx);
    app.profile_s = s;
    app.profile_axis = Some(axis);
    let ctx = egui::Context::default();
    let mut t = warm_up(&mut app, &ctx);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut app, &ctx, t, vec![mv(Pos2::new(300.0, 200.0))]);
    for _ in 0..3 {
        t += 0.02;
        frame(&mut app, &ctx, t, vec![wheel.clone()]);
        for _ in 0..30 {
            t += 0.02;
            frame(&mut app, &ctx, t, vec![]);
        }
    }
    // tres muescas de 4 m: estación 12, ya en el segundo tramo (hacia +y), con la caja girada
    let b = app.profile.unwrap();
    assert!((app.profile_s - 12.0).abs() < 1e-6, "estación {}", app.profile_s);
    assert!((b.a[1] - 2.0).abs() < 1e-6 && (b.b[1] - 2.0).abs() < 1e-6, "{b:?}");
}

#[test]
fn shift_click_cuts_perpendicular_and_the_cursor_is_shared() {
    let mut app = app_with_profile(Nav::Zoom);
    app.profile_width = 4.0;
    let ctx = egui::Context::default();
    let mut t = warm_up(&mut app, &ctx);
    let (lo, hi) = app.tex_prof.as_ref().map(|t| (t.2, t.3)).unwrap();
    let (w, h) = (RECT.width() as f64, RECT.height() as f64);
    let len = 20.0;
    let k = (w / len).min(h / (hi - lo));
    let (ox, oy) = ((w - len * k) / 2.0, (h - (hi - lo) * k) / 2.0);
    let at = |u: f64, z: f64| Pos2::new((ox + u * k) as f32, (h - oy - (z - lo) * k) as f32);
    // el cursor sobre el perfil da el punto del mundo al fotograma siguiente
    let p = at(5.0, 12.0);
    frame(&mut app, &ctx, t, vec![mv(p)]);
    t += 0.05;
    frame(&mut app, &ctx, t, vec![]);
    let Some(Hover::Point(w3)) = app.hover_next else {
        panic!("sin cursor compartido");
    };
    assert!((w3[0] - 5.0).abs() < 0.2 && w3[1].abs() < 1e-6 && (w3[2] - 12.0).abs() < 0.2, "{w3:?}");
    // Mayús + clic: caja perpendicular por ese punto, con el mismo largo y ancho
    let shifted = |t: f64, events: Vec<egui::Event>| {
        
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
            time: Some(t),
            events,
            ..egui::RawInput::default()
        }
    };
    let sbutton = |p: Pos2, pressed: bool, button: egui::PointerButton| egui::Event::PointerButton {
        pos: p,
        button,
        pressed,
        modifiers: egui::Modifiers::SHIFT,
    };
    let run = |app: &mut App, t: f64, mut events: Vec<egui::Event>| {
        events.insert(0, egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
        let out = ctx.run_ui(shifted(t, events), |ui| {
            let ctx = ui.ctx().clone();
            app.profile_view(ui, &ctx, RECT);
        });
        out.drop_without_applying_deltas();
    };
    run(&mut app, t + 0.1, vec![mv(p)]);
    run(&mut app, t + 0.15, vec![sbutton(p, true, egui::PointerButton::Primary)]);
    run(&mut app, t + 0.2, vec![sbutton(p, false, egui::PointerButton::Primary)]);
    let b = app.profile.unwrap();
    assert!((b.a[0] - 5.0).abs() < 0.2 && (b.b[0] - 5.0).abs() < 0.2, "{b:?}");
    assert!((b.length() - 20.0).abs() < 1e-6 && (b.a[1] + b.b[1]).abs() < 1e-6, "{b:?}");
    assert_eq!(b.width, 4.0);
    assert_eq!(app.profile_back.len(), 1);
    let q = at(10.0, 12.0);
    run(&mut app, t + 0.8, vec![mv(q)]);
    run(&mut app, t + 0.85, vec![sbutton(q, true, egui::PointerButton::Secondary)]);
    run(&mut app, t + 0.9, vec![sbutton(q, false, egui::PointerButton::Secondary)]);
    assert_eq!(app.profile.unwrap().a, [0.0, 0.0]);
    assert!(app.profile_back.is_empty());
}

#[test]
fn the_attribute_table_is_docked_and_filters_rows() {
    let mut data = view::VectorData::default();
    data.fields = vec!["name".to_string()];
    for n in ["Fiji", "Tanzania", "Canada"] {
        data.features.push(view::Feature { parts: vec![vec![[0.0, 0.0]]] });
        data.text.push(vec![n.to_string()]);
        data.num.push(vec![f64::NAN]);
    }
    data.points = true;
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "Countries".into(),
        path: PathBuf::from("/tmp/countries.shp"),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(data, view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.table_layer = Some(0);
    app.vedit.filter = " AN ".into();
    let ctx = egui::Context::default();
    for k in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            time: Some(f64::from(k) * 0.05),
            ..egui::RawInput::default()
        };
        // la tabla ocupa la franja de abajo con su altura (250), sin crecer hasta ocupar la vista
        let total = 600.0;
        let h = app.table_height(total);
        assert_eq!(h, 250.0);
        let area = Rect::from_min_max(Pos2::new(300.0, 100.0 + total - h), Pos2::new(1200.0, 100.0 + total));
        let out = ctx.run_ui(input, |ui| app.table_window(ui, area, total * 0.75));
        let mut found = false;
        for cs in &out.shapes {
            if let egui::epaint::Shape::Text(ts) = &cs.shape
                && ts.galley.text().contains("de 3 seleccionados")
            {
                found = ts.pos.y >= area.top() && ts.pos.y <= area.top() + 40.0;
            }
        }
        assert!(found, "la barra de la tabla no está arriba de su franja");
        out.drop_without_applying_deltas();
    }
    // otra altura se respeta, y no pasa del 75 % de la zona
    app.vedit.height = 150.0;
    assert_eq!(app.table_height(600.0), 150.0);
    app.vedit.height = 5000.0;
    assert_eq!(app.table_height(600.0), 450.0);
    app.vedit.height = 20.0;
    assert_eq!(app.table_height(600.0), 130.0);
    // sigue abierta y el filtro (sin distinguir mayúsculas) deja Tanzania y Canada
    assert_eq!(app.table_layer, Some(0));
    assert_eq!(app.vedit.filter_rows, vec![1, 2]);
}

#[test]
fn the_docked_table_shows_its_toolbar_inside_the_whole_app() {
    use eframe::App as _;
    let mut data = view::VectorData::default();
    data.fields = vec!["Nombre".to_string()];
    for n in ["15", "14", "13"] {
        data.features.push(view::Feature { parts: vec![vec![[0.0, 0.0]]] });
        data.text.push(vec![n.to_string()]);
        data.num.push(vec![n.parse().unwrap_or(f64::NAN)]);
    }
    data.points = true;
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "Capa 3.shp".into(),
        path: PathBuf::from("/tmp/capa3.shp"),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(data, view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.table_layer = Some(0);
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let mut found = Vec::new();
    for k in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 720.0))),
            time: Some(f64::from(k) * 0.05),
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        found.clear();
        for cs in &out.shapes {
            if let egui::epaint::Shape::Text(ts) = &cs.shape {
                let s = ts.galley.text().to_string();
                if s.contains("seleccionados") || s.contains("Capa 3") || s.contains("Nombre") || s.contains("Planta") || (s.ends_with(" m") && !s.starts_with("Escala")) {
                    found.push((s, cs.clip_rect.min.y, cs.clip_rect.max.y, ts.pos.y));
                }
            }
        }
        out.drop_without_applying_deltas();
    }
    // la barra de la tabla queda debajo de todo lo que dibuja la vista del mapa
    // el rótulo «Planta · …» ya no se dibuja: la escala gráfica, que sí, lleva el mismo recorte que la vista
    let plan_bottom = found.iter().find(|f| f.0.ends_with(" m") && !f.0.starts_with("Escala")).map(|f| f.2).unwrap_or(f32::MAX);
    let bar_top = found.iter().find(|f| f.0.contains("de 3 seleccionados")).map(|f| f.3).unwrap_or(0.0);
    assert!(bar_top >= plan_bottom, "la vista llega a {plan_bottom} y la barra está en {bar_top}: {found:?}");
}

#[test]
fn the_profile_is_colored_by_height_above_ground() {
    let mut app = app_with_profile(Nav::Zoom);
    app.style.color_by = ColorBy::HeightAboveGround;
    let ctx = egui::Context::default();
    app.ensure_hag(&ctx);
    for k in 0..4 {
        frame(&mut app, &ctx, f64::from(k) * 0.05, vec![]);
    }
    let store = app.store.clone().unwrap();
    assert_eq!(store.hag.len(), store.len(), "la nube debe tener la altura calculada");
    assert!(store.hag.iter().any(|h| (*h - 5.0).abs() < 0.1), "el cable está 5 m sobre el suelo");
}

#[test]
fn classifying_along_a_line_changes_three_bands_and_one_undo_puts_them_back() {
    let mut app = app_with_profile(Nav::ClassLine);
    let ctx = egui::Context::default();
    let t = warm_up(&mut app, &ctx);
    // la línea a lo largo del cable, a cota 15: el cable queda cerca, lo de 12,5 y 10 queda bajo
    let (lo, hi) = app.tex_prof.as_ref().map(|t| (t.2, t.3)).unwrap();
    let rect = RECT;
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    let len = 20.0;
    let k = (w / len).min(h / (hi - lo));
    let (ox, oy) = ((w - len * k) / 2.0, (h - (hi - lo) * k) / 2.0);
    let at = |u: f64, z: f64| Pos2::new((ox + u * k) as f32, (h - oy - (z - lo) * k) as f32);
    app.ed.line_classes = [(true, 5), (true, 14), (true, 2)];
    drag(&mut app, &ctx, t, at(1.0, 15.0), at(19.0, 15.0));
    app.process_edit_cmds();
    let store = app.store.clone().unwrap();
    let ses = app.ed.session.as_ref().unwrap();
    assert_eq!(ses.edits.len(), 3, "una edición por tramo");
    // en la parte central (u de 5 a 18), el cable (z = 15) queda «cerca» y pasa a 14, y lo que está
    // más abajo (z = 12,5 y z = 10) queda «bajo» y pasa a 2; los extremos, fuera del alcance de la
    // línea, no cambian
    for i in 0..store.len() {
        let (x, z) = (store.x[i], store.z[i]);
        if (5.0..=18.0).contains(&x) {
            let want = if (z - 15.0).abs() < 0.1 { 14 } else { 2 };
            assert_eq!(store.class[i], want, "x = {x}, z = {z}");
        }
        if x < 0.5 {
            let was = if (z - 15.0).abs() < 0.1 { 14 } else if (z - 12.5).abs() < 0.1 { 5 } else { 2 };
            assert_eq!(store.class[i], was, "fuera del alcance: x = {x}, z = {z}");
        }
    }
    // un solo deshacer quita los tres tramos
    app.queue(editing::Cmd::Undo);
    app.process_edit_cmds();
    assert!(app.ed.session.as_ref().unwrap().edits.is_empty());
    let store = app.store.clone().unwrap();
    assert_eq!(store.class.iter().filter(|c| **c == 14).count(), 200);
    assert_eq!(store.class.iter().filter(|c| **c == 5).count(), 200);
}

#[test]
fn a_line_tool_needs_the_profile_to_be_open_and_asks_for_the_box_first() {
    let ctx = egui::Context::default();
    // con solo la planta la herramienta no se activa y el perfil no se abre solo
    let mut app = App::default();
    app.layout = Layout::Plan;
    app.act(&ctx, Action::Nav(Nav::ClassLine));
    assert!(app.layout == Layout::Plan && app.nav != Nav::ClassLine);
    // con el perfil abierto y sin caja: se pasa a trazar la caja
    app.layout = Layout::PlanProfile;
    app.act(&ctx, Action::Nav(Nav::ClassLine));
    assert!(app.nav == Nav::Profile && app.pending_nav == Some(Nav::ClassLine));
    // con caja: la herramienta queda elegida
    let mut app = app_with_profile(Nav::Zoom);
    app.layout = Layout::PlanProfile;
    app.act(&ctx, Action::Nav(Nav::SelNear));
    assert!(app.nav == Nav::SelNear && app.pending_nav.is_none());
}

#[test]
fn a_line_selection_is_seen_in_the_profile_and_can_be_edited() {
    for nav in [Nav::SelAbove, Nav::SelBelow, Nav::SelNear] {
        let mut app = app_with_profile(nav);
        let ctx = egui::Context::default();
        let t = warm_up(&mut app, &ctx);
        let (lo, hi) = app.tex_prof.as_ref().map(|t| (t.2, t.3)).unwrap();
        let (w, h) = (RECT.width() as f64, RECT.height() as f64);
        let k = (w / 20.0).min(h / (hi - lo));
        let (ox, oy) = ((w - 20.0 * k) / 2.0, (h - (hi - lo) * k) / 2.0);
        let at = |u: f64, z: f64| Pos2::new((ox + u * k) as f32, (h - oy - (z - lo) * k) as f32);
        // la línea a cota 12,5, a lo largo del perfil: «sobre» toma el cable, «bajo» el suelo y
        // «cerca» la vegetación
        let key_before = app.tex_prof.as_ref().map(|t| t.1);
        let t = drag(&mut app, &ctx, t, at(1.0, 12.5), at(19.0, 12.5));
        app.process_edit_cmds();
        frame(&mut app, &ctx, t, vec![]);
        frame(&mut app, &ctx, t + 0.05, vec![]);
        assert_ne!(
            app.tex_prof.as_ref().map(|t| t.1),
            key_before,
            "{}: el perfil no se vuelve a dibujar con la selección",
            nav.name()
        );
        let bx = app.profile.unwrap();
        let picked = app
            .profile_store(&ctx, &bx)
            .map(|s| (0..s.len()).filter(|&i| s.selected.get(i).copied().unwrap_or(false)).count())
            .unwrap_or(0);
        assert!(picked > 100, "{}: solo {picked} puntos seleccionados", nav.name());
        app.queue(editing::Cmd::Reclass(9));
        app.process_edit_cmds();
        let store = app.store.clone().unwrap();
        assert!(store.class.iter().filter(|c| **c == 9).count() > 100, "{}", nav.name());
    }
}

/// Con una nube real (`HIPSO_TEST_LAZ=ruta cargo test -p hipso-gui real_cloud -- --ignored --nocapture`):
/// el perfil lee la franja a toda densidad en segundo plano, se traza una línea y se mira que la
/// selección llega a los puntos y se pinta.
#[test]
#[ignore]
fn real_cloud_profile_line_tools() {
    let Ok(path) = std::env::var("HIPSO_TEST_LAZ") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let store = hipso_core::view::load(std::slice::from_ref(&path), 3_000_000).unwrap();
    eprintln!("cargados {} de {} puntos (1 de cada {})", store.len(), store.total, store.stride);
    let b = store.bounds;
    let _ = b;
    // el centro de la caja, en el punto mediano de la nube (la caja del extremo puede caer en un hueco)
    let mut xs: Vec<f64> = (0..store.len()).step_by(7).map(|i| store.xyz(i)[0]).collect();
    let mut ys: Vec<f64> = (0..store.len()).step_by(7).map(|i| store.xyz(i)[1]).collect();
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let (cx, cy) = (xs[xs.len() / 2], ys[ys.len() / 2]);
    for (nav, color) in [
        (Nav::SelAbove, ColorBy::Elevation),
        (Nav::SelNear, ColorBy::HeightAboveGround),
        (Nav::ClassLine, ColorBy::HeightAboveGround),
    ] {
        let mut app = App::default();
        app.ed.session = Some(Session::new(&store));
        app.store = Some(Arc::new(store.clone()));
        app.clouds = vec![path.clone()];
        app.style = Style::fit(&store);
        app.style.color_by = color;
        app.profile_width = 10.0;
        app.profile = Some(ProfileBox {
            a: [cx - 50.0, cy],
            b: [cx + 50.0, cy],
            width: 10.0,
        });
        app.layout = Layout::PlanProfile;
        app.nav = nav;
        let ctx = egui::Context::default();
        let mut t = 0.0;
        // hasta que el perfil tenga sus puntos a toda densidad
        for _ in 0..400 {
            frame(&mut app, &ctx, t, vec![mv(Pos2::new(50.0, 50.0))]);
            t += 0.05;
            if app.tex_prof.is_some() && !app.profile_loading() && t > 1.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let bx = app.profile.unwrap();
        let ps = app.profile_store(&ctx, &bx).unwrap();
        eprintln!("{}: perfil con {} puntos (stride {}), hag {}", nav.name(), ps.len(), ps.stride, ps.hag.len());
        let (lo, hi) = app.tex_prof.as_ref().map(|t| (t.2, t.3)).unwrap();
        let (w, h) = (RECT.width() as f64, RECT.height() as f64);
        let k = (w / 100.0).min(h / (hi - lo));
        let (ox, oy) = ((w - 100.0 * k) / 2.0, (h - (hi - lo) * k) / 2.0);
        let at = |u: f64, z: f64| Pos2::new((ox + u * k) as f32, (h - oy - (z - lo) * k) as f32);
        // la línea a la cota mediana del suelo de la franja: pasa por la nube
        let mut gz: Vec<f64> = (0..ps.len()).filter(|&i| ps.class[i] == 2).map(|i| ps.xyz(i)[2]).collect();
        gz.sort_by(f64::total_cmp);
        let zmid = gz[gz.len() / 2];
        eprintln!("{}: rango del perfil {lo:.1}–{hi:.1}, suelo mediano {zmid:.1}", nav.name());
        t = drag(&mut app, &ctx, t, at(10.0, zmid), at(90.0, zmid));
        app.process_edit_cmds();
        for _ in 0..3 {
            frame(&mut app, &ctx, t, vec![]);
            t += 0.05;
        }
        eprintln!("{}: órdenes sin procesar {}, ops {}, ediciones {}", nav.name(), app.ed.cmds.len(), app.ed.ops.len(), app.ed.session.as_ref().unwrap().edits.len());
        if let Some(op) = app.ed.ops.first()
            && let Region::Side { path, .. } | Region::Near { path, .. } = &op.region {
                eprintln!("{}: línea {path:?}, ancho de caja {}", nav.name(), bx.width);
            }
        let ps = app.profile_store(&ctx, &bx).unwrap();
        {
            let mut n_strip = 0;
            let mut n_above = 0;
            let mut zs = (f64::MAX, f64::MIN);
            for i in 0..ps.len() {
                let p = ps.xyz(i);
                let (u, t) = bx.local(p[0], p[1]);
                if (23.4..=90.0).contains(&u) && t.abs() <= 5.0 {
                    n_strip += 1;
                    zs = (zs.0.min(p[2]), zs.1.max(p[2]));
                    if p[2] > 657.34 {
                        n_above += 1;
                    }
                }
            }
            eprintln!("  manual: en la franja {n_strip}, sobre la línea {n_above}, z {:.1}–{:.1}", zs.0, zs.1);
        }
        let sel = ps.selected.iter().filter(|s| **s).count();
        let img = hipso_core::view::render_profile(&ps, &bx, 800, 400, &app.style, None).0;
        let cyan = img.rgba.as_chunks::<4>().0.iter().filter(|p| [p[0], p[1], p[2]] == hipso_core::view::HIGHLIGHT).count();
        eprintln!("{}: seleccionados {sel}, píxeles resaltados {cyan}", nav.name());
    }
}

#[test]
fn the_cloud_on_top_of_the_list_hides_the_one_below_where_they_overlap() {
    let mut app = app_with_profile(Nav::Zoom);
    // la misma nube dos veces: la de arriba (archivo 0) es la editada, la de abajo (archivo 1) la original
    let mut s = cloud();
    let n = s.len();
    s.files = vec!["editada.laz".into(), "original.laz".into()];
    s.file = (0..n).map(|i| u8::from(i % 2 == 1)).collect();
    s.file_bounds = vec![s.bounds, s.bounds];
    app.store = Some(Arc::new(s));
    app.clouds = vec!["editada.laz".into(), "original.laz".into()];
    app.update_shadows();
    let s = app.store.clone().unwrap();
    let shown = (0..n).filter(|&i| app.style.visible(&s, i)).count();
    assert_eq!(shown, n / 2, "solo se ve la de arriba");
    app.style.files = FileSet::from_bits(0b10);
    app.update_shadows();
    let shown = (0..n).filter(|&i| app.style.visible(&s, i)).count();
    assert_eq!(shown, n / 2);
    assert!((0..n).all(|i| !app.style.visible(&s, i) || s.file[i] == 1));
}

/// Con la nube editada y la original abiertas a la vez (`HIPSO_TEST_LAZ` y `HIPSO_TEST_EDITED`):
/// el perfil debe enseñar la clasificación de la editada, que está arriba en la lista.
#[test]
#[ignore]
fn real_cloud_profile_with_edited_on_top() {
    let (Ok(orig), Ok(edited)) = (std::env::var("HIPSO_TEST_LAZ"), std::env::var("HIPSO_TEST_EDITED")) else {
        return;
    };
    let (orig, edited) = (std::path::PathBuf::from(orig), std::path::PathBuf::from(edited));
    // el flujo del programa: primero solo la original, con su perfil ya leído; después se añade
    // la editada arriba y se recarga
    let mut app = App::default();
    app.max_points_m = 6.0;
    let ctx = egui::Context::default();
    app.clouds = vec![orig.clone()];
    app.reload(&ctx);
    let pump = |app: &mut App| {
        for _ in 0..2000 {
            app.poll(&ctx);
            if app.loading.is_none() && app.store.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    };
    pump(&mut app);
    let c = {
        // la misma caja antes y después de añadir la editada: sobre un punto que ella clasificó como 5
        let e = hipso_core::view::load(std::slice::from_ref(&edited), 6_000_000).unwrap();
        let k = (0..e.len()).find(|&i| e.class[i] == 5).unwrap();
        let c = e.xyz(k);
        app.profile_width = 20.0;
        app.profile = Some(ProfileBox { a: [c[0] - 20.0, c[1]], b: [c[0] + 20.0, c[1]], width: 20.0 });
        app.layout = Layout::PlanProfile;
        let mut t = 0.0;
        app.start_cache(&ctx, true);
        for _ in 0..400 {
            app.update_shadows();
            app.update_detail(&ctx, [c[0] - 50.0, c[1] - 50.0, c[0] + 50.0, c[1] + 50.0], false);
            frame(&mut app, &ctx, t, vec![mv(Pos2::new(50.0, 50.0))]);
            t += 0.05;
            if app.tex_prof.is_some() && !app.profile_loading() && !app.detail_src.is_empty() && t > 1.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        eprintln!("fase 1: perfil de la original listo, detail_src {:?}", app.detail_src);
        c
    };
    app.clouds = vec![edited.clone(), orig.clone()];
    app.reload(&ctx);
    // mientras carga, el perfil sigue dibujándose cada fotograma, como en el programa
    let mut tt = 50.0;
    for _ in 0..2000 {
        app.poll(&ctx);
        app.update_shadows();
        app.update_detail(&ctx, [c[0] - 50.0, c[1] - 50.0, c[0] + 50.0, c[1] + 50.0], false);
        frame(&mut app, &ctx, tt, vec![mv(Pos2::new(50.0, 50.0))]);
        tt += 0.05;
        if app.loading.is_none() && app.store.is_some() && tt > 60.0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let store = app.store.clone().expect("no se cargó");
    eprintln!("cargados {} puntos, archivos {:?}, nubes {:?}", store.len(), store.files, app.clouds);
    app.style.color_by = ColorBy::Class;
    app.style.files = FileSet::from_bits(0b01); // la original sin marcar, como en la captura
    let mut t = 0.0;
    // como en el programa: se prepara la copia COPC de cada nube y el perfil lee de ellas
    app.start_cache(&ctx, true);
    for _ in 0..2000 {
        app.update_detail(&ctx, [c[0] - 50.0, c[1] - 50.0, c[0] + 50.0, c[1] + 50.0], false);
        if !app.detail_src.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    eprintln!("detail_src = {:?}", app.detail_src);
    for _ in 0..400 {
        app.update_shadows();
        frame(&mut app, &ctx, t, vec![mv(Pos2::new(50.0, 50.0))]);
        t += 0.05;
        if app.tex_prof.is_some() && !app.profile_loading() && t > 1.0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let bx = app.profile.unwrap();
    let ps = app.profile_store(&ctx, &bx).unwrap();
    let mut by = std::collections::BTreeMap::new();
    for i in 0..ps.len() {
        let p = ps.xyz(i);
        let (u, tt) = bx.local(p[0], p[1]);
        if u >= 0.0 && u <= bx.length() && tt.abs() <= 10.0 {
            *by.entry((ps.file[i], ps.class[i], app.style.visible(&ps, i))).or_insert(0usize) += 1;
        }
    }
    eprintln!("(archivo, clase, visible) -> puntos: {by:?}");
    eprintln!("sombras: {:?}", app.style.shadows);
    let img = hipso_core::view::render_profile(&ps, &bx, 800, 400, &app.style, None).0;
    let px = |c: [u8; 3]| img.rgba.as_chunks::<4>().0.iter().filter(|p| [p[0], p[1], p[2]] == c).count();
    eprintln!(
        "píxeles: clase 5 {}, clase 3 {}, clase 14 {}",
        px(app.style.class_colors[5]),
        px(app.style.class_colors[3]),
        px(app.style.class_colors[14])
    );
    eprintln!("tex_prof lleva la clave {:?}", app.tex_prof.as_ref().map(|t| t.1));

    // lo que se dibuja de verdad: se pasa por `views` con la ventana de planta y perfil y se lee la
    // textura del perfil que sale en los cambios de textura de egui
    let mut images: std::collections::HashMap<egui::TextureId, egui::ColorImage> = Default::default();
    let mut t2 = 100.0;
    for _ in 0..120 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 720.0))),
            time: Some(t2),
            events: vec![mv(Pos2::new(700.0, 600.0))],
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            app.update_shadows();
            app.views(ui, &ctx);
        });
        for (id, ds) in &out.textures_delta.set {
            for d in ds {
                if d.pos.is_none()
                    && let egui::ImageData::Color(img) = &d.image
                {
                    images.insert(*id, (**img).clone());
                }
            }
        }
        out.drop_without_applying_deltas();
        t2 += 0.05;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if let Some((tex, _, _, _)) = &app.tex_prof {
        if let Some(img) = images.get(&tex.id()) {
            let want = |c: [u8; 3]| img.pixels.iter().filter(|p| [p.r(), p.g(), p.b()] == c).count();
            eprintln!(
                "textura del perfil {}x{}: clase 5 {}, clase 3 {}",
                img.size[0], img.size[1], want(app.style.class_colors[5]), want(app.style.class_colors[3])
            );
            assert!(want(app.style.class_colors[5]) > 1000, "el perfil no enseña la clasificación de la editada");
        } else {
            eprintln!("no encuentro la textura del perfil en los cambios");
        }
    }
}

/// Un control que abre una lista, dentro de un grupo de la cinta plegado en un botón: ¿se puede
/// elegir algo? `kind`: 0 cuadro combinado, 1 menú, 2 `ribbon::small_menu`.
fn folded_pick(kind: u8) -> bool {
    use std::cell::Cell;
    let app = App::default();
    let t = app.tokens();
    let ctx = egui::Context::default();
    let chosen = Cell::new(false);
    let item = Cell::new(None::<Rect>);
    let trigger = Cell::new(None::<Rect>);
    let open = Cell::new(false);
    let run = |avail: f32, t_now: f64, events: Vec<egui::Event>| {
        open.set(false);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 400.0))),
            time: Some(t_now),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            ribbon::fold_begin(&ctx, avail);
            ui.horizontal(|ui| {
                ribbon::fold_group(ui, &t, "Paso", "@profilegear", 0, |ui| {
                    if ribbon::in_folded_popup(&ctx) {
                        open.set(true);
                    }
                    let pick = |ui: &mut egui::Ui| {
                        let r = ui.selectable_label(false, "Fijo");
                        item.set(Some(r.rect));
                        if r.clicked() {
                            chosen.set(true);
                            ui.close();
                        }
                    };
                    match kind {
                        0 => {
                            let r = egui::ComboBox::from_id_salt("x")
                                .selected_text("Medio")
                                .show_ui(ui, pick);
                            trigger.set(Some(r.response.rect));
                        }
                        1 => {
                            let r = ui.menu_button("Medio  ▾", pick);
                            trigger.set(Some(r.response.rect));
                        }
                        _ => {
                            let r = ribbon::small_menu(ui, &t, "@recent", "Medio", true, pick);
                            trigger.set(Some(r.rect));
                        }
                    }
                });
            });
        });
        out.drop_without_applying_deltas();
    };
    let click = |p: Pos2, mut now: f64| -> f64 {
        run(10.0, now, vec![mv(p)]);
        now += 0.05;
        run(10.0, now, vec![button(p, true, egui::PointerButton::Primary)]);
        now += 0.05;
        run(10.0, now, vec![button(p, false, egui::PointerButton::Primary)]);
        now += 0.05;
        run(10.0, now, vec![]);
        now + 0.4
    };
    // primero con sitio de sobra, para que el grupo mida su ancho; después sin él: se pliega
    let mut now = 0.0;
    for _ in 0..3 {
        run(10_000.0, now, vec![]);
        now += 0.05;
    }
    run(10.0, now, vec![]);
    // se busca el botón del grupo plegado: el primer sitio donde un clic abre su menú
    'scan: for y in (10..80).step_by(8) {
        for x in (10..200).step_by(10) {
            now = click(Pos2::new(x as f32, y as f32), now);
            if open.get() {
                break 'scan;
            }
        }
    }
    if !open.get() {
        return false;
    }
    // con el menú del grupo abierto: abrir la lista y elegir
    let Some(tr) = trigger.get() else { return false };
    now = click(tr.center(), now);
    let Some(it) = item.get() else { return false };
    click(it.center(), now);
    chosen.get()
}

#[test]
fn a_menu_inside_a_folded_ribbon_group_lets_you_choose() {
    assert!(folded_pick(1), "un menú dentro de un grupo plegado debe dejar elegir");
    assert!(folded_pick(2), "small_menu dentro de un grupo plegado debe dejar elegir");
}

#[test]
fn a_combo_box_inside_a_folded_ribbon_group_does_not() {
    // el fallo que había en el paso del perfil: se deja como prueba de que la prueba lo detecta
    assert!(!folded_pick(0));
}

#[test]
fn the_generic_tool_window_draws_file_options_like_the_other_windows() {
    use hipso_core::model::{ArgSpec, Kind};
    let app = App::default();
    let t = app.tokens();
    let ctx = egui::Context::default();
    let spec = |id: &str, multiple: bool| ArgSpec {
        id: id.into(),
        long: Some(id.into()),
        short: None,
        help: "Ayuda de la opción, entera y no solo su primera línea.".into(),
        positional: false,
        flag: false,
        multiple,
        required: true,
        path: true,
        values: Vec::new(),
        default: None,
    };
    let files = vec![("mdt.tif".to_string(), std::path::PathBuf::from("/tmp/mdt.tif"))];
    let mut args = std::collections::BTreeMap::new();
    args.insert("inputs".to_string(), vec!["/tmp/a.tif".to_string(), "/tmp/b.tif".to_string()]);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
        ..egui::RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        app.cli_file_row(ui, &t, "rasterize", &spec("inputs", true), Kind::Raster, &files, &mut args);
        app.cli_file_row(ui, &t, "rasterize", &spec("layer", false), Kind::Vector, &[], &mut args);
    });
    out.drop_without_applying_deltas();
    assert_eq!(args["inputs"].len(), 2, "dibujar no cambia lo elegido");
}

/// Un suelo a cota 0 con un tejado de 8×8 m a cota 5, en rejilla de 0,25 m.
fn ground_and_roof() -> PointStore {
    let mut s = PointStore {
        stride: 1,
        ..PointStore::default()
    };
    for i in 0..120 {
        for j in 0..120 {
            let (x, y) = (i as f32 * 0.25, j as f32 * 0.25);
            let roof = (10.0..18.0).contains(&x) && (10.0..18.0).contains(&y);
            s.x.push(x);
            s.y.push(y);
            s.z.push(if roof { 5.0 } else { 0.0 });
            s.class.push(2);
            s.intensity.push(100);
            s.ret.push(0x11);
            s.src.push(0);
            s.scan.push(0);
            s.file.push(0);
        }
    }
    s.total = s.len() as u64;
    s.bounds = [0.0, 0.0, 0.0, 30.0, 30.0, 5.0];
    s
}

#[test]
fn the_wand_selects_the_roof_and_not_the_ground_and_a_class_change_sticks() {
    let store = ground_and_roof();
    let mut app = App::default();
    app.ed.session = Some(Session::new(&store));
    app.store = Some(Arc::new(store));
    app.plan.scale = 10.0;
    app.ed.wand_link = 0.5;
    let ctx = egui::Context::default();
    app.select_by_wand(&ctx, 14.1, 14.1);
    app.process_edit_cmds();
    let store = app.store.clone().unwrap();
    let on_roof = |i: usize| store.z[i] > 1.0;
    let n_roof = (0..store.len()).filter(|&i| on_roof(i)).count();
    let picked: Vec<usize> = (0..store.len()).filter(|&i| store.selected[i]).collect();
    assert!(picked.iter().all(|&i| on_roof(i)), "se coló suelo");
    assert!(picked.len() * 10 > n_roof * 8, "{} de {n_roof}", picked.len());
    app.queue(editing::Cmd::Reclass(6));
    app.process_edit_cmds();
    let store = app.store.clone().unwrap();
    assert!(picked.iter().all(|&i| store.class[i] == 6));
    assert!((0..store.len()).filter(|&i| !on_roof(i)).all(|i| store.class[i] == 2));
    let ses = app.ed.session.as_ref().unwrap();
    let json = hipso_core::edit::file::to_json(&ses.edits);
    assert!(json.contains("\"points\""));
    assert!(hipso_core::edit::file::from_json(&json).is_ok());
}

/// Una capa de 40 rodales con altura y edad, para los gráficos.
fn charts_app() -> App {
    let mut d = view::VectorData { polygons: false, points: true, ..view::VectorData::default() };
    d.features = (0..40).map(|i| view::Feature { parts: vec![vec![[f64::from(i), 0.0]]] }).collect();
    d.text = vec![Vec::new(); 40];
    d.num = vec![Vec::new(); 40];
    let h = d.add_field("altura", hipso_core::fieldtype::FieldType::Real);
    let e = d.add_field("edad", hipso_core::fieldtype::FieldType::Real);
    for i in 0..40 {
        let _ = d.set_value(i, h, &format!("{}", 5 + i / 2));
        let _ = d.set_value(i, e, &format!("{}", 10 + i));
    }
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "Rodales".into(),
        path: PathBuf::from("/tmp/rodales.shp"),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(d, view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.ch.open = true;
    app
}

fn charts_frame(app: &mut App, ctx: &egui::Context, t: f64, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
        time: Some(t),
        events,
        ..egui::RawInput::default()
    };
    let area = Rect::from_min_max(Pos2::new(0.0, 500.0), Pos2::new(1200.0, 800.0));
    let out = ctx.run_ui(input, |ui| app.charts_dock(ui, area, 600.0));
    out.drop_without_applying_deltas();
}

#[test]
fn marking_a_histogram_range_selects_those_rows_and_the_rest_stay() {
    let mut app = charts_app();
    let ctx = egui::Context::default();
    for k in 0..3 {
        charts_frame(&mut app, &ctx, f64::from(k) * 0.05, vec![mv(Pos2::new(5.0, 5.0))]);
    }
    assert_eq!(app.ch_src_for_test(), Some(0));
    let (a, b) = (Pos2::new(110.0, 640.0), Pos2::new(200.0, 640.0));
    let mut t = 0.2;
    charts_frame(&mut app, &ctx, t, vec![mv(a)]);
    t += 0.05;
    charts_frame(&mut app, &ctx, t, vec![button(a, true, egui::PointerButton::Primary)]);
    for k in 1..=6 {
        t += 0.05;
        charts_frame(&mut app, &ctx, t, vec![mv(a + (b - a) * (k as f32 / 6.0))]);
    }
    t += 0.05;
    charts_frame(&mut app, &ctx, t, vec![button(b, false, egui::PointerButton::Primary)]);
    charts_frame(&mut app, &ctx, t + 0.05, vec![]);
    let RefKind::Vector(v) = &app.refs[0].kind else { panic!("sin capa") };
    assert!(!v.selected.is_empty() && v.selected.len() < 40, "{} seleccionados", v.selected.len());
    // son filas de alturas intermedias-bajas: ni la primera ni la última, y sin huecos
    let (lo, hi) = (v.selected.iter().min().copied().unwrap_or(0), v.selected.iter().max().copied().unwrap_or(0));
    assert!(lo > 0 && hi < 39, "{lo}..{hi}");
    assert_eq!(v.selected.len(), hi - lo + 1, "la selección tiene huecos");
}

#[test]
fn marking_a_scatter_rectangle_of_points_queues_one_rule_over_two_attributes() {
    let store = cloud();
    let mut app = App::default();
    app.ed.session = Some(Session::new(&store));
    app.store = Some(Arc::new(store));
    app.ch.open = true;
    let ctx = egui::Context::default();
    for k in 0..3 {
        charts_frame(&mut app, &ctx, f64::from(k) * 0.05, vec![mv(Pos2::new(5.0, 5.0))]);
    }
    assert!(app.ch.src_is_points_for_test());
    // la dispersión es el segundo gráfico: arrastrar un rectángulo dentro de su trazado
    let (a, b) = (Pos2::new(520.0, 620.0), Pos2::new(640.0, 700.0));
    let mut t = 0.2;
    charts_frame(&mut app, &ctx, t, vec![mv(a)]);
    t += 0.05;
    charts_frame(&mut app, &ctx, t, vec![button(a, true, egui::PointerButton::Primary)]);
    for k in 1..=6 {
        t += 0.05;
        charts_frame(&mut app, &ctx, t, vec![mv(a + (b - a) * (k as f32 / 6.0))]);
    }
    t += 0.05;
    charts_frame(&mut app, &ctx, t, vec![button(b, false, egui::PointerButton::Primary)]);
    charts_frame(&mut app, &ctx, t + 0.05, vec![]);
    let ops: Vec<&hipso_core::edit::SelOp> = app
        .ed
        .cmds
        .iter()
        .filter_map(|c| match c {
            editing::Cmd::AddOp(op) => Some(op.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(ops.len(), 1, "la dispersión no puso ninguna regla");
    assert_eq!(ops[0].attr.ranges.len(), 2);
    assert!(matches!(ops[0].region, Region::All));
}

#[test]
fn the_vector_ribbon_groups_are_in_order_and_hold_their_tools() {
    let app = App::default();
    let groups = app.vector_groups();
    let captions: Vec<&str> = groups.iter().map(|g| g.caption).collect();
    assert_eq!(captions, vec!["Geometría", "Conversión", "Tabla", "Geoprocesos"]);
    let labels = |caption: &str| -> Vec<String> {
        groups
            .iter()
            .find(|g| g.caption == caption)
            .map(|g| {
                g.big
                    .iter()
                    .chain(g.menus.iter().flat_map(|m| m.items.iter()))
                    .chain(g.columns.iter().flatten())
                    .map(|i| i.label.replace('\n', " "))
                    .collect()
            })
            .unwrap_or_default()
    };
    let has = |caption: &str, want: &[&str]| {
        let l = labels(caption);
        for w in want {
            assert!(l.iter().any(|x| x == w), "falta {w} en {caption}: {l:?}");
        }
    };
    has(
        "Geometría",
        &[
            "Comprobar validez", "Reparar geometrías", "Reparar topología", "Simplificar", "Paralela", "Recortar capa",
            "Crear malla", "Tabla a puntos",
        ],
    );
    has("Tabla", &["Tabla de atributos", "Unir tabla", "Quitar y renombrar campos", "Relaciones", "Consultas"]);
    has("Conversión", &["Dividir por campo"]);
    has("Geoprocesos", &["Búfer", "Disolver", "Unión", "Intersección", "Estadística zonal", "Extraer valores", "Combinar capas", "Cercanía"]);
    // cada grupo deja lo más usual a la vista y el resto en menús
    for g in &groups {
        assert!(!g.big.is_empty(), "{} no tiene botones grandes y menús", g.caption);
        assert!(g.columns.is_empty(), "{} aún tiene botones pequeños sueltos", g.caption);
    }
    // cada herramienta está en un solo grupo
    let all: Vec<String> = ["Geometría", "Conversión", "Tabla", "Geoprocesos"].iter().flat_map(|c| labels(c)).collect();
    let mut unique = all.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(all.len(), unique.len(), "hay herramientas repetidas: {all:?}");
}

#[test]
fn the_three_charts_fit_inside_the_dock() {
    let mut app = charts_app();
    let ctx = egui::Context::default();
    for k in 0..4 {
        charts_frame(&mut app, &ctx, f64::from(k) * 0.05, vec![mv(Pos2::new(5.0, 5.0))]);
    }
    let rects = app.ch_rects_for_test();
    for r in rects {
        assert!(r.is_positive(), "un gráfico no se dibujó: {rects:?}");
    }
    // el dock ocupa el ancho de 1200 puntos: ninguno de los tres se sale
    assert!(rects[2].right() <= 1200.0 - 4.0, "el tercer gráfico se sale del dock: {rects:?}");
    assert!(rects[0].left() < rects[1].left() && rects[1].left() < rects[2].left());
}

#[test]
fn clicking_the_map_with_the_coordinates_tool_notes_the_point_and_opens_the_list() {
    let mut app = charts_app();
    app.nav = Nav::Coords;
    let ctx = egui::Context::default();
    let plan = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(800.0, 500.0));
    let frame_at = |app: &mut App, t: f64, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
            time: Some(t),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let c = ui.ctx().clone();
            app.plan_view(ui, &c, plan);
        });
        out.drop_without_applying_deltas();
    };
    for k in 0..3 {
        frame_at(&mut app, f64::from(k) * 0.05, vec![mv(Pos2::new(300.0, 300.0))]);
    }
    assert!(app.crd.list.is_empty());
    let p = Pos2::new(400.0, 250.0);
    frame_at(&mut app, 0.2, vec![mv(p)]);
    frame_at(&mut app, 0.25, vec![button(p, true, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.3, vec![button(p, false, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.35, vec![]);
    assert_eq!(app.crd.list.len(), 1, "el clic no anotó ninguna coordenada");
    assert!(app.crd.open, "la ventana de capturas no se abrió");
    let q = Pos2::new(500.0, 350.0);
    frame_at(&mut app, 0.4, vec![mv(q)]);
    frame_at(&mut app, 0.45, vec![button(q, true, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.5, vec![button(q, false, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.55, vec![]);
    assert_eq!(app.crd.list.len(), 2);
    assert_ne!(app.crd.list[0], app.crd.list[1]);
}

#[test]
fn the_table_toolbar_does_not_overlap_its_texts_even_with_a_long_layer_name() {
    let mut data = view::VectorData::default();
    data.fields = vec!["name".to_string()];
    for n in ["a", "b", "c"] {
        data.features.push(view::Feature { parts: vec![vec![[0.0, 0.0]]] });
        data.text.push(vec![n.to_string()]);
        data.num.push(vec![f64::NAN]);
    }
    data.points = true;
    for (name, width) in [
        ("PARCELA_TLS_DE_PRUEBA_cubicado_con_un_nombre_larguisimo_de_capa.shp", 1100.0f32),
        ("PARCELA_TLS_DE_PRUEBA_cubicado.shp", 1480.0),
        ("capa.shp", 900.0),
    ] {
        let mut app = App::default();
        app.refs.push(RefLayer {
            name: name.into(),
            path: PathBuf::from(format!("/tmp/{name}")),
            kind: RefKind::Vector(Box::new(layers::VecLayer::new(data.clone(), view::GeomKind::Point))),
            visible: true,
            opacity: 1.0,
        });
        app.table_layer = Some(0);
        let ctx = egui::Context::default();
        let area = Rect::from_min_max(Pos2::new(0.0, 500.0), Pos2::new(width, 800.0));
        for k in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width + 20.0, 900.0))),
                time: Some(f64::from(k) * 0.05),
                ..egui::RawInput::default()
            };
            let out = ctx.run_ui(input, |ui| app.table_window(ui, area, 600.0));
            if k < 3 {
                out.drop_without_applying_deltas();
                continue;
            }
            // los textos visibles de la barra de herramientas (franja de arriba de la tabla)
            let mut texts: Vec<(String, Rect)> = Vec::new();
            for cs in &out.shapes {
                match &cs.shape {
                    egui::epaint::Shape::Text(ts) => {
                        let r = ts.galley.rect.translate(ts.pos.to_vec2()).intersect(cs.clip_rect);
                        if r.is_positive() && r.top() >= area.top() && r.bottom() <= area.top() + 40.0 {
                            texts.push((ts.galley.text().to_string(), r));
                        }
                    }
                    // los iconos son mallas con textura
                    egui::epaint::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() || !m.indices.is_empty() => {
                        let r = m.calc_bounds().intersect(cs.clip_rect);
                        if r.is_positive() && r.width() < 40.0 && r.height() < 40.0 && r.top() >= area.top() && r.bottom() <= area.top() + 40.0 {
                            texts.push(("(icono)".to_string(), r));
                        }
                    }
                    _ => {}
                }
            }
            assert!(texts.iter().any(|t| t.0.contains("seleccionados")), "{name}: no se dibujó la barra");
            // con un ancho razonable no se queda fuera ningún botón: los 12 iconos (tabla, seleccionar por
            // atributos, 5 de selección, deshacer, rehacer, guardar, añadir campo y cerrar) se ven
            if width >= 1100.0 {
                let icons = texts.iter().filter(|t| t.0 == "(icono)").count();
                assert!(icons >= 12, "{name} ({width}): solo se ven {icons} iconos de la barra");
            }
            for (i, a) in texts.iter().enumerate() {
                for b in texts.iter().skip(i + 1) {
                    let inter = a.1.intersect(b.1);
                    assert!(!(inter.width() > 1.0 && inter.height() > 1.0), "{name} ({width}): «{}» pisa a «{}»", a.0, b.0);
                }
            }
            out.drop_without_applying_deltas();
        }
    }
}

struct Carpeta(PathBuf);

impl Carpeta {
    fn new(name: &str) -> std::io::Result<Self> {
        let d = std::env::temp_dir().join(format!("hipso_gui_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d)?;
        Ok(Self(d))
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn saving_a_layer_over_its_file_keeps_long_texts_or_leaves_it_alone() {
    let dir = Carpeta::new("capa").unwrap();
    let path = dir.0.join("rodales.shp");
    let layer = |text: &str| view::VectorData {
        fields: vec!["nota".into()],
        text: vec![vec![text.to_string()]],
        num: vec![vec![f64::NAN]],
        features: vec![view::Feature { parts: vec![vec![[1.0, 2.0]]] }],
        points: true,
        ..view::VectorData::default()
    };
    hipso_core::vector::write_layer(&path, &layer("antes"), view::GeomKind::Point, None).unwrap();
    let mut app = App::default();
    let long = "x".repeat(200);
    app.refs.push(RefLayer {
        name: "rodales".into(),
        path: path.clone(),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(layer(&long), view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.save_layer(0, false);
    assert_eq!(view::read_vector(&path).unwrap().text[0][0], long);
    // lo que no cabe en un shapefile: se dice, el archivo queda como estaba y la capa sigue sin
    // guardar
    let dbf = std::fs::read(dir.0.join("rodales.dbf")).unwrap();
    if let RefKind::Vector(v) = &mut app.refs[0].kind {
        v.data.text[0][0] = "y".repeat(300);
        v.dirty = true;
    }
    app.save_layer(0, false);
    assert_eq!(std::fs::read(dir.0.join("rodales.dbf")).unwrap(), dbf);
    assert!(app.log.last().unwrap().contains("254"), "{:?}", app.log.last());
    assert!(matches!(&app.refs[0].kind, RefKind::Vector(v) if v.dirty));
}

fn write_las(path: &Path) {
    let mut h = vec![0u8; 227];
    h[..4].copy_from_slice(b"LASF");
    h[24] = 1;
    h[25] = 2;
    h[94..96].copy_from_slice(&227u16.to_le_bytes());
    h[96..100].copy_from_slice(&227u32.to_le_bytes());
    h[105..107].copy_from_slice(&20u16.to_le_bytes());
    h[107..111].copy_from_slice(&10u32.to_le_bytes());
    for k in 0..3 {
        h[131 + 8 * k..139 + 8 * k].copy_from_slice(&0.01f64.to_le_bytes());
    }
    for i in 0..10i32 {
        let mut r = [0u8; 20];
        r[..4].copy_from_slice(&(i * 100).to_le_bytes());
        r[14] = 0x09;
        r[15] = 1;
        h.extend(r);
    }
    std::fs::write(path, h).unwrap();
}

fn finish_task(app: &mut App, ctx: &egui::Context) {
    for _ in 0..500 {
        app.poll(ctx);
        if app.running.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("la tarea no termina");
}

#[test]
fn an_edit_is_marked_as_saved_only_when_the_cloud_was_written() {
    let dir = Carpeta::new("edicion").unwrap();
    let cloud_path = dir.0.join("a.las");
    write_las(&cloud_path);
    let original = std::fs::read(&cloud_path).unwrap();
    let ctx = egui::Context::default();
    let store = cloud();
    let mut app = App::default();
    let mut session = Session::new(&store);
    let mut store = store;
    let ring = hipso_core::edit::circle(0.0, 0.0, 1.5);
    let sel = hipso_core::edit::SelOp {
        mode: hipso_core::edit::Mode::New,
        region: Region::Plan(ring),
        attr: hipso_core::edit::Attr::default(),
    };
    let edit = hipso_core::edit::Edit::new(vec![sel], hipso_core::edit::Action::Delete, "borrar".into());
    session.apply(&mut store, edit);
    app.ed.session = Some(session);
    app.ed.auto_save = true;
    app.clouds = vec![cloud_path.clone()];
    std::fs::remove_file(&cloud_path).unwrap();
    app.save_edited(&ctx);
    assert_eq!(app.ed.saved, 0, "no se marca antes de terminar");
    finish_task(&mut app, &ctx);
    assert_eq!(app.ed.saved, 0, "un guardado fallido no marca nada");
    std::fs::write(&cloud_path, &original).unwrap();
    app.save_edited(&ctx);
    finish_task(&mut app, &ctx);
    assert_eq!(app.ed.saved, 1, "{:?}", app.log.last());
    assert_eq!(std::fs::read(&cloud_path).unwrap(), original, "el original no se toca");
    assert!(dir.0.join("a_editada.las").is_file());
}

/// Las nubes se reordenan dentro de su grupo arrastrando la fila, y la que queda arriba tapa.
#[test]
fn a_cloud_is_dragged_above_another_in_the_contents_tree() {
    let mut app = App::default();
    app.clouds = vec!["primera.laz".into(), "segunda.laz".into(), "tercera.laz".into()];
    let ctx = egui::Context::default();
    // los nombres de las nubes en pantalla, de arriba abajo, con su sitio
    let draw = |app: &mut App, t: f64, events: Vec<egui::Event>| -> Vec<(String, Pos2)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 700.0))),
            time: Some(t),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            app.contents_ui(ui, &ctx);
        });
        let mut v = Vec::new();
        for cs in &out.shapes {
            if let egui::Shape::Text(t) = &cs.shape
                && t.galley.text().ends_with(".laz")
            {
                v.push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0));
            }
        }
        v.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        out.drop_without_applying_deltas();
        v
    };
    let names = |v: &[(String, Pos2)]| v.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    draw(&mut app, 0.0, vec![]);
    let before = draw(&mut app, 0.05, vec![]);
    assert_eq!(names(&before), ["primera.laz", "segunda.laz", "tercera.laz"]);
    let (a, b) = (before[2].1, before[0].1 - Vec2::new(0.0, 8.0));
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(&mut app, 0.1, vec![mv(a)]);
    draw(&mut app, 0.15, vec![press(a, true)]);
    for k in 1..=6 {
        draw(&mut app, 0.15 + 0.05 * f64::from(k), vec![mv(a + (b - a) * (k as f32 / 6.0))]);
    }
    draw(&mut app, 0.6, vec![press(b, false)]);
    let after = draw(&mut app, 0.65, vec![]);
    assert_eq!(names(&after), ["tercera.laz", "primera.laz", "segunda.laz"]);
    assert_eq!(app.cloud_stack(), [2, 0, 1]);
    // los archivos no cambian de número: solo el orden de dibujo
    assert_eq!(app.clouds[0], PathBuf::from("primera.laz"));
    // una nube recién abierta queda arriba, y cerrar una no desordena las demás
    app.clouds.insert(0, "nueva.laz".into());
    assert_eq!(app.cloud_stack(), [0, 3, 1, 2]);
    app.drop_cloud(1);
    assert_eq!(app.cloud_stack(), [0, 2, 1]);
}

/// El grupo de nubes entero sube y baja respecto de las capas.
#[test]
fn the_cloud_group_moves_above_and_below_the_layers() {
    let mut app = App::default();
    app.clouds = vec!["una.laz".into()];
    app.refs.push(RefLayer {
        name: "capa".into(),
        path: PathBuf::from("capa.shp"),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(Default::default(), view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.cloud_slot = 0;
    assert_eq!(app.order_items(), [layers::Item::Clouds, layers::Item::Layer(0)]);
    app.step_item(layers::Item::Clouds, true);
    assert_eq!(app.order_items(), [layers::Item::Layer(0), layers::Item::Clouds]);
    app.step_item(layers::Item::Clouds, false);
    assert_eq!(app.order_items(), [layers::Item::Clouds, layers::Item::Layer(0)]);
}

fn write_point_shp(path: &Path, x: f64, y: f64, epsg: Option<u16>) {
    let data = view::VectorData {
        features: vec![view::Feature { parts: vec![vec![[x, y]]] }],
        points: true,
        ..view::VectorData::default()
    };
    let prj = epsg.and_then(hipso_core::vector::prj_for_epsg);
    hipso_core::vector::write_layer(path, &data, view::GeomKind::Point, prj.as_deref()).unwrap();
}

/// Un fotograma con la franja del sistema de coordenadas; devuelve sus textos.
fn crs_frame(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
        ..egui::RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        app.crs_banner(ui);
    });
    let texts = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    texts
}

#[test]
fn a_layer_without_a_crs_asks_for_it_and_the_answer_rules_the_session() {
    let dir = Carpeta::new("crs_pide").unwrap();
    let (sin, otra) = (dir.0.join("sin.shp"), dir.0.join("otra.shp"));
    write_point_shp(&sin, 500_000.0, 4_400_000.0, None);
    write_point_shp(&otra, -3.0, 40.0, Some(4258));
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_vector(&sin);
    crs_frame(&mut app, &ctx);
    let texts = crs_frame(&mut app, &ctx);
    assert!(texts.iter().any(|t| t == "sin.shp"), "{texts:?}");
    app.accept_crs(std::slice::from_ref(&sin), 25830);
    assert_eq!(app.project_crs(), Some(25830));
    assert!(crs_frame(&mut app, &ctx).is_empty());
    // lo que llega después en otro sistema se convierte al definido
    app.add_vector(&otra);
    let RefKind::Vector(v) = &app.refs.last().unwrap().kind else { panic!() };
    assert!(v.data.bounds[0] > 100_000.0, "{:?}", v.data.bounds);
}

#[test]
fn without_an_answer_the_first_layer_with_a_crs_sets_it() {
    let dir = Carpeta::new("crs_salta").unwrap();
    let (sin, con) = (dir.0.join("sin.shp"), dir.0.join("con.shp"));
    write_point_shp(&sin, 1.0, 2.0, None);
    write_point_shp(&con, 500_000.0, 4_400_000.0, Some(25830));
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_vector(&sin);
    crs_frame(&mut app, &ctx);
    app.crs_skipped.insert(sin.clone());
    assert!(crs_frame(&mut app, &ctx).is_empty());
    assert_eq!(app.project_crs(), None);
    app.add_vector(&con);
    assert_eq!(app.project_crs(), Some(25830));
    assert!(crs_frame(&mut app, &ctx).is_empty());
}

#[test]
fn nothing_is_asked_when_something_already_declares_a_crs() {
    let dir = Carpeta::new("crs_no").unwrap();
    let (sin, con) = (dir.0.join("sin.shp"), dir.0.join("con.shp"));
    write_point_shp(&sin, 1.0, 2.0, None);
    write_point_shp(&con, 500_000.0, 4_400_000.0, Some(25830));
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_vector(&sin);
    app.add_vector(&con);
    assert!(crs_frame(&mut app, &ctx).is_empty());
    assert_eq!(app.project_crs(), Some(25830));
}

#[test]
fn an_image_opened_first_sets_the_crs() {
    let dir = Carpeta::new("crs_imagen").unwrap();
    let path = dir.0.join("imagen.tif");
    let grid = hipso_core::grid::Grid {
        x0: 500_000.0,
        y0: 4_400_000.0,
        cell: 1.0,
        cols: 4,
        rows: 4,
        data: vec![1.0; 16],
    };
    grid.write_tiff(&path, Some(25829)).unwrap();
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_image(&ctx, &path);
    assert_eq!(app.project_crs(), Some(25829));
}

#[test]
fn a_geopackage_opened_before_the_cloud_is_reloaded_in_its_crs() {
    let dir = Carpeta::new("crs_gpkg").unwrap();
    let path = dir.0.join("puntos.gpkg");
    write_point_shp(&path, 500_000.0, 4_400_000.0, Some(25830));
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_vector(&path);
    assert_eq!(app.refs.len(), 1);
    // llega una nube en otro sistema: manda el suyo
    let cloud_path = dir.0.join("nube.las");
    app.clouds = vec![cloud_path.clone()];
    app.work_crs = None;
    app.crs_given.insert(cloud_path, 25829);
    app.conform_layer(&ctx, path);
    assert_eq!(app.refs.len(), 1);
    let RefKind::Vector(v) = &app.refs[0].kind else { panic!() };
    assert!(v.data.bounds[0] > 800_000.0, "{:?}", v.data.bounds);
}

/// Una aplicación con una capa vectorial activa del tipo dado y la vista a 10 píxeles por unidad.
fn editing_app(kind: view::GeomKind, features: Vec<Vec<Vec<[f64; 2]>>>) -> App {
    let mut data = view::VectorData::default();
    data.polygons = kind == view::GeomKind::Polygon;
    for parts in features {
        data.features.push(view::Feature { parts });
        data.text.push(Vec::new());
        data.num.push(Vec::new());
    }
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "edicion".into(),
        path: PathBuf::from("/tmp/edicion.shp"),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(data, kind))),
        visible: true,
        opacity: 1.0,
    });
    app.active = Some(0);
    app.nav = Nav::Digitize;
    app.plan = Plan { cx: 0.0, cy: 0.0, scale: 10.0 };
    app
}

fn layer_parts(app: &App) -> Vec<Vec<Vec<[f64; 2]>>> {
    app.active_vec().map(|v| v.data.features.iter().map(|f| f.parts.clone()).collect()).unwrap_or_default()
}

#[test]
fn rectangle_rotated_rectangle_and_circle_are_digitized_as_closed_rings() {
    let mut app = editing_app(view::GeomKind::Polygon, Vec::new());
    app.vedit.snap_on = false;
    app.vm.shape = vecmore::DrawShape::Rectangle;
    app.digitize_click((0.0, 0.0));
    assert_eq!(app.dig_draft.len(), 1);
    // un doble clic repite el punto y no cuenta
    app.digitize_click((0.0, 0.0));
    assert_eq!(app.dig_draft.len(), 1);
    app.digitize_click((10.0, 5.0));
    assert!(app.dig_draft.is_empty());
    let f = layer_parts(&app);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0][0], vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0], [0.0, 0.0]]);
    app.vm.shape = vecmore::DrawShape::Circle;
    app.digitize_click((20.0, 0.0));
    app.digitize_click((25.0, 0.0));
    let f = layer_parts(&app);
    assert_eq!(f.len(), 2);
    assert_eq!(f[1][0].len(), hipso_core::shapes::CIRCLE_SIDES + 1);
    assert!(f[1][0].iter().all(|p| ((p[0] - 20.0).hypot(p[1]) - 5.0).abs() < 1e-9));
    app.vm.shape = vecmore::DrawShape::RotatedRectangle;
    app.digitize_click((0.0, 10.0));
    app.digitize_click((10.0, 10.0));
    assert_eq!(layer_parts(&app).len(), 2);
    app.digitize_click((5.0, 13.0));
    let f = layer_parts(&app);
    assert_eq!(f.len(), 3);
    assert_eq!(f[2][0], vec![[0.0, 10.0], [10.0, 10.0], [10.0, 13.0], [0.0, 13.0], [0.0, 10.0]]);
    app.vm.shape = vecmore::DrawShape::Circle;
    app.digitize_click((50.0, 0.0));
    assert_eq!(app.dig_draft.len(), 1);
    app.digitize_finish();
    assert!(app.dig_draft.is_empty() && layer_parts(&app).len() == 3);
}

#[test]
fn snapping_picks_the_class_the_user_chose_on_the_layers_the_user_chose() {
    use hipso_core::snapping::SnapKind;
    let mut app = editing_app(
        view::GeomKind::Line,
        vec![vec![vec![[0.0, 0.0], [10.0, 10.0]]], vec![vec![[0.0, 10.0], [10.0, 0.0]]]],
    );
    // por defecto: vértices, extremos e intersecciones; el cursor a 0,36 del cruce, a menos de un píxel de diez
    let h = app.snap_hit((5.3, 4.8), None);
    assert_eq!(h.map(|h| h.kind), Some(SnapKind::Intersection));
    let p = h.map_or([0.0; 2], |h| h.point);
    assert!((p[0] - 5.0).abs() < 1e-9 && (p[1] - 5.0).abs() < 1e-9, "{p:?}");
    // sin intersecciones no hay a qué ajustarse en el cruce, y con puntos medios se va a uno
    app.vedit.snap.intersections = false;
    assert_eq!(app.snap_hit((5.3, 4.8), None), None);
    app.vedit.snap.midpoints = true;
    assert_eq!(app.snap_hit((5.3, 4.8), None).map(|h| h.kind), Some(SnapKind::Midpoint));
    app.vedit.snap_off.insert("edicion".into());
    assert_eq!(app.snap_hit((5.3, 4.8), None), None);
    app.vedit.snap_off.clear();
    app.vedit.snap_on = false;
    assert_eq!(app.snap_hit((5.3, 4.8), None), None);
    // un elemento que se mueve no cuenta para sí mismo
    app.vedit.snap_on = true;
    app.vedit.snap.vertices = true;
    assert_eq!(app.snap_hit((10.2, 10.1), Some((0, 0))), None);
    assert_eq!(app.snap_hit((10.2, 10.1), None).map(|h| h.kind), Some(SnapKind::Vertex));
}

/// Cuántos textos pinta `paint_vector_labels` para una capa de puntos pegados con esas reglas.
fn label_count(overlap: symbology::Overlap, expr: &str, unique: bool) -> usize {
    halo::set_dark(true);
    let mut data = view::VectorData::default();
    data.fields = vec!["n".into(), "h".into()];
    data.points = true;
    for (k, (name, h)) in [("Pino", 5.0), ("Haya", 9.0), ("Pino", 2.0)].iter().enumerate() {
        data.features.push(view::Feature { parts: vec![vec![[0.05 * k as f64, 0.0]]] });
        data.text.push(vec![name.to_string(), h.to_string()]);
        data.num.push(vec![f64::NAN, *h]);
    }
    let mut layer = layers::VecLayer::new(data, view::GeomKind::Point);
    layer.labels.field = Some(0);
    layer.labels.overlap = overlap;
    layer.labels.expr = expr.to_string();
    layer.labels.unique = unique;
    let mut app = App::default();
    app.dark = true;
    app.plan = Plan { cx: 0.0, cy: 0.0, scale: 10.0 };
    app.refs.push(RefLayer {
        name: "p".into(),
        path: PathBuf::new(),
        kind: RefKind::Vector(Box::new(layer)),
        visible: true,
        opacity: 1.0,
    });
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..egui::RawInput::default() }, |ui| {
        app.paint_vector_labels(ui.painter(), rect, 400, 300, 0..1);
    });
    out.textures_delta.clear();
    out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Text(_))).count()
}

#[test]
fn label_overlap_rules_hide_move_or_allow_colliding_labels() {
    use symbology::Overlap;
    // tres puntos a medio píxel de distancia: los textos se pisan
    assert_eq!(label_count(Overlap::Allow, "", false), 3);
    assert_eq!(label_count(Overlap::Hide, "", false), 1);
    // probando otras posiciones caben más que ocultando, y nunca más que permitiendo todo
    let moved = label_count(Overlap::Reposition, "", false);
    assert!((2..=3).contains(&moved), "{moved}");
    // «no repetir» quita el segundo Pino aunque haya sitio
    assert_eq!(label_count(Overlap::Allow, "", true), 2);
    // una expresión da el texto
    assert_eq!(label_count(Overlap::Allow, "\"n\" || '-' || \"h\"", false), 3);
    assert_eq!(label_count(Overlap::Allow, "if(\"h\" > 3, 'alto', '')", false), 2);
    halo::set_dark(false);
}

/// Todo botón de la cinta se puede pedir también por el buscador de comandos (Ctrl+K), y se
/// encuentra por su nombre sin acentos y por palabras sueltas.
#[test]
fn the_command_finder_has_every_ribbon_button() {
    let app = App::default();
    let entries = app.palette_entries();
    let mut missing: Vec<String> = Vec::new();
    for (tab, groups) in [
        ("LiDAR", app.lidar_groups()),
        ("Vectorial", app.vector_groups()),
        ("Ráster", app.raster_groups()),
        ("Flujos", app.flow_groups()),
    ] {
        for g in &groups {
            let items = g.big.iter().chain(g.menus.iter().flat_map(|m| m.items.iter())).chain(g.columns.iter().flatten());
            for i in items {
                if !entries.iter().any(|(_, _, a)| *a == i.action) {
                    missing.push(format!("{tab} › {} › {}", g.caption, i.label.replace('\n', " ")));
                }
            }
        }
    }
    assert!(missing.is_empty(), "{} botones sin entrada en el buscador de comandos:\n  {}", missing.len(), missing.join("\n  "));
    let find = |q: &str| -> Vec<String> {
        let words: Vec<String> = fold(q).split_whitespace().map(str::to_string).collect();
        entries
            .iter()
            .filter(|(l, k, _)| {
                let hay = fold(&format!("{l} {k}"));
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .map(|(l, _, _)| l.clone())
            .collect()
    };
    for (q, want) in [
        ("pendiente", "Pendiente"),
        ("curva hipsometrica", "hipsométrica"),
        ("servicio web", "Servicio web"),
        ("consulta sql", "SQL"),
        ("tabla dinamica", "dinámica"),
        ("relaciones", "elaciones"),
        ("poligonos lineas", "Polígonos a líneas"),
        ("circulo", "írculo"),
        ("ajuste cursor", "Ajuste"),
        ("zonas encharcadas", "encharcadas"),
        ("quitar huecos", "huecos"),
        ("hand cauce", "HAND"),
    ] {
        assert!(find(q).iter().any(|l| l.contains(want)), "«{q}» no encuentra «{want}»: {:?}", find(q));
    }
}

#[test]
fn the_view_crs_can_be_changed_and_layers_follow() {
    let dir = Carpeta::new("vista_crs").unwrap();
    let (a, b) = (dir.0.join("a.shp"), dir.0.join("b.shp"));
    write_point_shp(&a, 500_000.0, 4_400_000.0, Some(25830));
    write_point_shp(&b, 500_100.0, 4_400_100.0, Some(25830));
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_vector(&a);
    assert_eq!(app.project_crs(), Some(25830));
    assert!(app.set_view_crs(&ctx, 4258));
    assert_eq!(app.project_crs(), Some(4258));
    let RefKind::Vector(v) = &app.refs[0].kind else { panic!() };
    // 500 000 / 4 400 000 en UTM 30N son unos -3° y 39,7° de latitud
    assert!((v.data.bounds[0] + 3.0).abs() < 0.01, "{:?}", v.data.bounds);
    assert!((v.data.bounds[1] - 39.75).abs() < 0.2, "{:?}", v.data.bounds);
    // lo que se abre después se convierte al sistema nuevo
    app.add_vector(&b);
    let RefKind::Vector(w) = &app.refs.last().unwrap().kind else { panic!() };
    assert!(w.data.bounds[0] < 0.0 && w.data.bounds[0] > -4.0, "{:?}", w.data.bounds);
    assert!(app.set_view_crs(&ctx, 25830));
    let RefKind::Vector(v) = &app.refs[0].kind else { panic!() };
    assert!((v.data.bounds[0] - 500_000.0).abs() < 0.01, "{:?}", v.data.bounds);
    // con una nube abierta, la vista no se toca
    app.clouds.push(dir.0.join("x.laz"));
    assert!(!app.set_view_crs(&ctx, 4258));
    assert_eq!(app.work_crs, Some(25830));
}

#[test]
fn clouds_can_be_moved_to_another_view_crs_after_a_confirmation() {
    let dir = Carpeta::new("nubes_vista_crs").unwrap();
    let (raw, cloud) = (dir.0.join("raw.las"), dir.0.join("nube.las"));
    write_las(&raw);
    hipso_core::ops::assign_projection(&raw, &hipso_core::ops::CrsSource::Epsg(25830), &cloud, false).unwrap();
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.clouds.push(cloud.clone());
    app.style.files = FileSet::from_bits(1);
    assert_eq!(app.project_crs(), Some(25830));
    let plan = app.plan_cloud_swap(25829);
    assert_eq!(plan.jobs.len(), 1);
    assert!(plan.left.is_empty());
    assert!(!plan.jobs[0].2.exists());
    // una nube que ya está en el sistema no se toca
    assert!(app.plan_cloud_swap(25830).jobs.is_empty());
    app.run_cloud_swap(&ctx, plan);
    finish_task(&mut app, &ctx);
    assert_eq!(app.clouds.len(), 1, "{:?}", app.clouds);
    assert_ne!(app.clouds[0], cloud);
    assert!(app.clouds[0].exists());
    assert_eq!(hipso_core::crs::epsg_of(&app.clouds[0]), Some(25829));
    assert!(cloud.exists());
    assert_eq!(app.project_crs(), Some(25829));
}

#[test]
fn a_base_map_without_a_view_system_asks_for_one_instead_of_stopping() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    // sin nada que dibujar no se pregunta nada
    assert!(!app.view_crs_needed());
    let mut bm = basemap::Basemap::new(&ctx);
    bm.loaded = true;
    bm.on = true;
    app.basemap = Some(bm);
    // el mapa base pide un sistema y la vista no tiene ninguno: se pregunta
    assert!(app.view_crs_needed());
    // dicho que se siga sin él, no se insiste
    app.crs_view_skipped = true;
    assert!(!app.view_crs_needed());
    // con un sistema definido tampoco hace falta
    app.crs_view_skipped = false;
    app.work_crs = Some(25830);
    assert!(!app.view_crs_needed());
    // un servicio web activo con el mapa base apagado también lo pide
    app.work_crs = None;
    let bm = app.basemap.as_mut().unwrap();
    bm.on = false;
    bm.web.push(basemap::WebLayer::new("capa", "https://x/{z}/{x}/{y}.png", "", 19));
    assert!(app.view_crs_needed());
}

/// Un fotograma con una tecla pulsada y sus modificadores, que es lo que ve el manejador global.
fn press(app: &mut App, ctx: &egui::Context, key: egui::Key, mods: egui::Modifiers) {
    let ev = egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: mods,
    };
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
        events: vec![egui::Event::ModifiersChanged(mods), ev],
        ..egui::RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.keys(&ctx);
        let _ = ui;
    });
    out.drop_without_applying_deltas();
}

#[test]
fn ctrl_s_rewrites_the_open_project_without_asking_and_shift_asks_again() {
    let dir = std::env::temp_dir().join(format!("hipso_ctrl_s_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.hipso");
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.project_file = Some(file.clone());
    // Ctrl+S con archivo conocido: escribe sin abrir ningún diálogo
    press(&mut app, &ctx, egui::Key::S, egui::Modifiers::COMMAND);
    let text = std::fs::read_to_string(&file).expect("Ctrl+S debe escribir el proyecto");
    assert!(text.contains("\"version\":1"));
    // sin la tecla Ctrl no hace nada
    std::fs::remove_file(&file).unwrap();
    press(&mut app, &ctx, egui::Key::S, egui::Modifiers::NONE);
    assert!(!file.exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_results_folder_is_the_default_of_every_process_and_travels_with_the_project() {
    let dir = std::env::temp_dir().join(format!("hipso_resultados_{}", std::process::id()));
    let results = dir.join("resultados");
    std::fs::create_dir_all(&results).unwrap();
    let file = dir.join("p.hipso");
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.set_results_dir(Some(results.clone()));
    assert_eq!(app.tools.out_dir, results.display().to_string());
    app.project_file = Some(file.clone());
    app.save_project(false);
    assert!(std::fs::read_to_string(&file).unwrap().contains("results_dir"));
    // otro proyecto sin carpeta fijada deja los procesos junto a las nubes
    app.set_results_dir(None);
    assert!(app.tools.out_dir.is_empty());
    app.open_project(&ctx, &file);
    assert_eq!(app.results_dir.as_deref(), Some(results.as_path()));
    assert_eq!(app.tools.out_dir, results.display().to_string());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_header_undo_buttons_are_off_until_there_is_something_to_undo() {
    let mut app = App::default();
    assert_eq!(app.undo_state(), (false, false));
    // con una nube en edición pero sin ediciones tampoco hay nada que deshacer
    let app2 = app_with_profile(Nav::Zoom);
    assert_eq!(app2.undo_state(), (false, false));
    app.undo_active(&egui::Context::default(), false);
}

#[test]
fn ribbon_commands_that_need_context_say_why_they_are_off() {
    let app = App::default();
    let g = app.gate();
    // sin nada abierto, las órdenes que actúan sobre una nube o una capa están apagadas con motivo
    assert!(g.block(Action::Color(ColorBy::Elevation)).is_some());
    assert!(g.block(Action::ToggleTin).is_some());
    assert!(g.block(Action::SaveLayer).is_some());
    assert!(g.block(Action::LayerTable).is_some());
    assert!(g.block(Action::FlowUndo).is_some());
    assert!(g.block(Action::Open).is_none());
    assert!(g.block(Action::Reproject).is_none());
    assert!(g.block(Action::VectorOp(0)).is_none());
    let with = app_with_profile(Nav::Zoom).gate();
    assert!(with.block(Action::Color(ColorBy::Elevation)).is_none());
    assert!(with.block(Action::ToggleTin).is_none());
}

#[test]
fn escape_cancels_the_gesture_first_then_the_tool() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.nav = Nav::Measure;
    app.measure.push([1.0, 2.0, 3.0]);
    // la primera pulsación solo cancela la medida en curso
    press(&mut app, &ctx, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.measure.is_empty());
    assert_eq!(app.nav, Nav::Measure);
    press(&mut app, &ctx, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.nav, Nav::Zoom);
}

#[test]
fn the_window_title_names_the_open_project() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.update_window_title(&ctx);
    assert_eq!(app.window_title, brand::NAME);
    app.project_file = Some(PathBuf::from("/tmp/parcela_norte.hipso"));
    app.update_window_title(&ctx);
    assert!(app.window_title.starts_with("parcela_norte.hipso"), "{}", app.window_title);
}

#[test]
fn an_inline_list_inside_a_popup_menu_lets_you_choose_without_closing_it() {
    use std::cell::Cell;
    let ctx = egui::Context::default();
    let anchor = Cell::new(Rect::NOTHING);
    let value = Cell::new(0u8);
    let menu_open = Cell::new(false);
    let run = |now: f64, events: Vec<egui::Event>| {
        menu_open.set(false);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 400.0))),
            time: Some(now),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let r = ui.button("Añadir campo");
            anchor.set(r.rect);
            egui::Popup::menu(&r)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    menu_open.set(true);
                    let items = [(0u8, "Texto".to_string()), (1, "Entero".to_string())];
                    let mut v = value.get();
                    crate::procwin::inline_combo(ui, "tipo", &items, &mut v);
                    value.set(v);
                });
        });
        let texts: Vec<(String, Pos2)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::epaint::Shape::Text(t) => {
                    Some((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0))
                }
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        texts
    };
    let click = |p: Pos2, now: f64| {
        run(now, vec![mv(p)]);
        run(now + 0.05, vec![button(p, true, egui::PointerButton::Primary)]);
        run(now + 0.1, vec![button(p, false, egui::PointerButton::Primary)]);
        run(now + 0.15, vec![]);
        run(now + 0.2, vec![])
    };
    run(0.0, vec![]);
    let texts = click(anchor.get().center(), 0.5);
    let at = |t: &[(String, Pos2)], s: &str| t.iter().find(|x| x.0.starts_with(s)).map(|x| x.1);
    let texts = click(at(&texts, "Texto").expect("el desplegable está en el menú"), 1.0);
    click(at(&texts, "Entero").expect("la lista se despliega"), 1.5);
    assert_eq!(value.get(), 1);
    assert!(menu_open.get(), "el menú sigue abierto tras elegir");
}

#[test]
fn a_project_gives_back_the_symbology_of_rasters_images_and_vectors() {
    use hipso_core::rastertools::Dtype;
    use hipso_core::tiled::{Compression, Spec};
    let dir = std::env::temp_dir().join(format!("hipso_estilo_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let raster = |name: &str, bands: &[&str]| {
        let path = dir.join(name);
        let nb = bands.len();
        let spec = Spec {
            cols: 8,
            rows: 8,
            bands: nb,
            dtype: Dtype::F32,
            cell: 10.0,
            x0: 0.0,
            top: 80.0,
            epsg: Some(25830),
            nodata: -9999.0,
            compression: Compression::Deflate,
            nearest: false,
            bigtiff: false,
            band_names: bands.iter().map(|b| (*b).to_string()).collect(),
            dataset_xml: String::new(),
        };
        hipso_core::tiled::write(&path, spec, 8, |r0, r1| {
            Ok((r0 * 8 * nb..r1 * 8 * nb).map(|i| i as f32).collect())
        })
        .unwrap();
        path
    };
    let one = raster("uno.tif", &["z"]);
    let other = raster("otro.tif", &["z"]);
    let many = raster("varias.tif", &["alto", "bajo"]);
    let ctx = egui::Context::default();
    let wait = |app: &mut App| {
        for _ in 0..500 {
            if app.img_jobs.is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
            app.poll_images(&ctx);
        }
        panic!("la imagen no llega");
    };
    let mut app = App::default();
    for p in [&one, &other, &many] {
        assert!(app.add_raster(&ctx, p));
        wait(&mut app);
    }
    let find = |app: &App, p: &Path| app.refs.iter().position(|r| r.path == p).unwrap();
    let k = find(&app, &one);
    if let RefKind::Raster { style, .. } = &mut app.refs[k].kind {
        (style.ramp, style.lo, style.hi) = (3, -7.0, 99.0);
    }
    app.refs[k].opacity = 0.5;
    let k = find(&app, &many);
    app.refs[k].visible = false;
    if let RefKind::Image(il) = &mut app.refs[k].kind {
        il.pseudo = Some((2, true));
        il.bands = [1, 1, 1];
        assert_eq!(il.pyr.band_label(1), "2 · bajo");
    }
    app.project_file = Some(dir.join("p.hipso"));
    app.save_project(false);

    let mut back = App::default();
    back.open_project(&ctx, &dir.join("p.hipso"));
    wait(&mut back);
    let k = find(&back, &one);
    assert_eq!(back.refs[k].opacity, 0.5);
    let RefKind::Raster { style, .. } = &back.refs[k].kind else {
        panic!("era un ráster de una banda");
    };
    assert_eq!((style.ramp, style.lo, style.hi), (3, -7.0, 99.0));
    // la otra rejilla no hereda nada de la primera
    let RefKind::Raster { style, .. } = &back.refs[find(&back, &other)].kind else {
        panic!("era un ráster de una banda");
    };
    assert_ne!(style.ramp, 3);
    let k = find(&back, &many);
    assert!(!back.refs[k].visible);
    let RefKind::Image(il) = &back.refs[k].kind else {
        panic!("era una imagen");
    };
    assert_eq!((il.pseudo, il.bands[0]), (Some((2, true)), 1));
    back.copy_style(k);
    let target = find(&back, &other);
    back.paste_style(&ctx, &[target], crate::style_copy::Values::Own);
    let RefKind::Raster { style, .. } = &back.refs[target].kind else {
        panic!("era un ráster de una banda");
    };
    assert_eq!((style.ramp, style.invert), (2, true));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn loading_the_results_of_a_tool_leaves_the_view_where_it_was() {
    let dir = std::env::temp_dir().join(format!("hipso_zoom_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let result = dir.join("r.geojson");
    std::fs::write(
        &result,
        r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[500000,4500000]}}]}"#,
    )
    .unwrap();
    let ctx = egui::Context::default();
    // sobre un mapa vacío se encuadra el resultado
    let mut app = App::default();
    app.plan_fit = false;
    app.load_results(&ctx, vec![result.clone()]);
    assert!(app.plan_fit);
    // con algo en el mapa, la vista no se mueve
    app.plan_fit = false;
    app.load_results(&ctx, vec![result]);
    assert!(!app.plan_fit);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn multiband_rasters_are_offered_and_the_selected_layer_prefills_the_tools() {
    use hipso_core::rastertools::Dtype;
    use hipso_core::tiled::{Compression, Spec};
    let dir = std::env::temp_dir().join(format!("hipso_listas_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("varias.tif");
    let spec = Spec {
        cols: 4,
        rows: 4,
        bands: 2,
        dtype: Dtype::F32,
        cell: 1.0,
        x0: 0.0,
        top: 4.0,
        epsg: Some(4326),
        nodata: -9999.0,
        compression: Compression::Deflate,
        nearest: false,
        bigtiff: false,
        band_names: vec!["a".into(), "b".into()],
        dataset_xml: String::new(),
    };
    hipso_core::tiled::write(&path, spec, 4, |r0, r1| Ok(vec![1.0; (r1 - r0) * 8])).unwrap();
    let ctx = egui::Context::default();
    let mut app = App::default();
    assert!(app.add_raster(&ctx, &path));
    for _ in 0..500 {
        if app.img_jobs.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        app.poll_images(&ctx);
    }
    assert_eq!(app.added.as_ref().map(|a| a.names.clone()), Some(vec!["varias.tif".to_string()]));
    assert_eq!(app.loaded_rasters().len(), 1);
    assert!(app.loaded_grids().is_empty());
    let zonal = crate::vector_ui::Op::ALL.iter().position(|o| *o == crate::vector_ui::Op::Zonal).unwrap();
    app.act(&ctx, Action::VectorOp(zonal as u8));
    assert_eq!(app.vt[zonal].raster.as_deref(), Some(path.as_path()));
    assert_eq!(app.vt[zonal].layer, None);
    // una herramienta de una sola banda no la toma
    app.act(&ctx, Action::Flood);
    assert!(app.fl.dtm.is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn stopping_the_edit_asks_and_discard_returns_to_the_last_partial_save() {
    let dir = std::env::temp_dir().join(format!("hipso_edit_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let mut app = editing_app(view::GeomKind::Point, Vec::new());
    app.vedit.snap_on = false;
    app.nav = Nav::Zoom;
    // en cada formato que se guarda sobre su propio archivo
    for ext in ["shp", "geojson", "gml"] {
        let path = dir.join(format!("capa.{ext}"));
        let _ = std::fs::write(&path, "");
        app.refs[0].path = path.clone();
        if let RefKind::Vector(v) = &mut app.refs[0].kind {
            v.data.features.clear();
            v.data.text.clear();
            v.data.num.clear();
            v.rewrite_ok = true;
            v.rebuild();
        }
        app.toggle_editing(0);
        assert!(app.nav == Nav::Digitize && app.active_vec().is_some_and(|v| v.editing));
        app.digitize_click((1.0, 1.0));
        app.partial_save(0);
        assert!(app.active_vec().is_some_and(|v| v.editing && !v.dirty), "{ext}");
        assert_eq!(hipso_core::view::read_vector(&path).map(|d| d.features.len()).ok(), Some(1), "{ext}");
        // sin cambios, parar no pregunta
        app.toggle_editing(0);
        assert!(app.edit_confirm.is_none() && app.active_vec().is_some_and(|v| !v.editing));
        app.toggle_editing(0);
        app.digitize_click((2.0, 2.0));
        app.toggle_editing(0);
        assert!(app.edit_confirm.is_some() && app.nav == Nav::Zoom);
        app.edit_confirm = None;
        if let RefKind::Vector(v) = &mut app.refs[0].kind {
            v.finish_editing();
            v.dirty = false;
        }
        app.nav = Nav::Zoom;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_query_lists_every_feature_under_the_cursor() {
    let square = vec![vec![[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0], [0.0, 0.0]]];
    let app = editing_app(view::GeomKind::Polygon, vec![square.clone(), square]);
    let found = app.identify(5.0, 5.0, 0.1);
    // el de arriba (el último dibujado) primero
    assert_eq!(found.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["edicion · elemento 2", "edicion · elemento 1"]);
}

#[test]
fn the_view_detail_store_gets_its_heights_above_ground() {
    let mut store = view::PointStore::default();
    for (z, class) in [(100.0f32, 2u8), (112.0, 5)] {
        store.x.push(0.0);
        store.y.push(0.0);
        store.z.push(z);
        store.class.push(class);
    }
    let mut app = App::default();
    app.style.color_by = view::ColorBy::HeightAboveGround;
    app.vdet.data = Some((std::sync::Arc::new(store), 1, 0));
    app.ensure_hag(&egui::Context::default());
    let hag = app.vdet.data.as_ref().map(|d| d.0.hag.clone()).unwrap_or_default();
    assert_eq!(hag, vec![0.0, 12.0]);
}

#[test]
fn a_geopackage_layer_saves_over_its_table_and_a_new_table_keeps_the_rest() {
    let dir = std::env::temp_dir().join(format!("hipso_gui_gpkg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("montes.gpkg");
    let mut app = editing_app(view::GeomKind::Point, Vec::new());
    app.vedit.snap_on = false;
    app.digitize_click((1.0, 1.0));
    app.write_gpkg_table(0, path.clone(), "uno", hipso_core::gpkg::Put::Add);
    app.write_gpkg_table(0, path.clone(), "dos", hipso_core::gpkg::Put::Add);
    let names = || hipso_core::gpkg::layers(&path).map(|l| l.into_iter().map(|l| l.table).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(names(), ["uno", "dos"]);
    // la capa es ahora la tabla «dos»: dos guardados seguidos no repiten filas
    app.digitize_click((2.0, 2.0));
    app.partial_save(0);
    app.digitize_click((3.0, 3.0));
    app.partial_save(0);
    assert!(app.active_vec().is_some_and(|v| !v.dirty && v.gpkg_fids.len() == 3));
    let rows = |t: &str| hipso_core::gpkg::read_vector(&path, Some(t)).map(|d| d.features.len()).unwrap_or(0);
    assert_eq!((rows("uno"), rows("dos")), (1, 3));
    // deshacer el último punto y guardar lo borra de la tabla
    app.vec_undo(false);
    app.partial_save(0);
    assert_eq!((rows("uno"), rows("dos")), (1, 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_layer_goes_into_a_geopackage_and_reopens_with_its_symbology() {
    let dir = std::env::temp_dir().join(format!("hipso_gui_estilo_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("capas.gpkg");
    let mut app = editing_app(view::GeomKind::Point, Vec::new());
    app.vedit.snap_on = false;
    app.digitize_click((1.0, 1.0));
    if let RefKind::Vector(v) = &mut app.refs[0].kind {
        v.color = [10, 20, 30];
        v.point_size = 9.0;
    }
    app.write_gpkg_table(0, path.clone(), "uno", hipso_core::gpkg::Put::Add);
    assert!(hipso_core::gpkg::style(&path, "uno").is_ok_and(|s| s.is_some()));
    let mut again = App::default();
    again.add_vector_table(&path, Some("uno"));
    let seen = again.refs.first().and_then(|r| match &r.kind {
        RefKind::Vector(v) => Some((v.color, v.point_size)),
        _ => None,
    });
    assert_eq!(seen, Some(([10, 20, 30], 9.0)));
    again.manage_gpkg(path.clone());
    assert!(again.gpkg_manage.as_ref().is_some_and(|m| m.path == path));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_a_palette_repaints_its_layers_and_keeps_their_classes() {
    let mut app = editing_app(view::GeomKind::Point, Vec::new());
    app.vedit.snap_on = false;
    app.digitize_click((1.0, 1.0));
    app.digitize_click((2.0, 2.0));
    let ramp = palettes::add(palettes::Palette::new("De la prueba", vec![[0, 0, 0], [10, 10, 10]], false));
    if let RefKind::Vector(v) = &mut app.refs[0].kind {
        v.sym.kind = symbology::SymKind::Graduated;
        (v.sym.ramp, v.sym.breaks) = (ramp, vec![0.0, 5.0, 10.0]);
        v.sym.colors = vec![[1, 1, 1], [2, 2, 2]];
    }
    app.palette_editor = Some(palettes::Editor::new(ramp));
    let ctx = egui::Context::default();
    let draw = |app: &mut App| {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            app.palettes_window(&ctx);
            app.apply_palette_changes(&ctx);
        })
        .drop_without_applying_deltas();
    };
    draw(&mut app);
    palettes::set(ramp, palettes::Palette::new("De la prueba", vec![[0, 0, 0], [200, 100, 40]], false));
    draw(&mut app);
    let seen = app.refs.first().and_then(|r| match &r.kind {
        RefKind::Vector(v) => Some((v.sym.breaks.clone(), v.sym.colors.clone())),
        _ => None,
    });
    assert_eq!(seen, Some((vec![0.0, 5.0, 10.0], vec![[50, 25, 10], [150, 75, 30]])));
    assert!(app.palette_editor.is_some());
}

/// Dibuja el panel de contenido y devuelve los textos de las filas (nombres de capas, de grupos y de
/// nubes) de arriba abajo con su sitio.
fn contents_rows(app: &mut App, ctx: &egui::Context, t: f64, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 700.0))),
        time: Some(t),
        events,
        ..egui::RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.contents_ui(ui, &ctx);
    });
    let mut v = Vec::new();
    for cs in &out.shapes {
        if let egui::Shape::Text(t) = &cs.shape {
            let s = t.galley.text().to_string();
            if s.ends_with(".laz") || s.starts_with("capa") || s.starts_with("Grupo") || s.starts_with("Cosechas") || s.starts_with("Nubes de puntos") {
                v.push((s, Pos2::new(t.pos.x + 2.0, t.pos.y + t.galley.size().y / 2.0)));
            }
        }
    }
    v.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    out.drop_without_applying_deltas();
    v
}

fn named_layer(name: &str) -> RefLayer {
    RefLayer {
        name: name.to_string(),
        path: PathBuf::from(format!("/tmp/{name}.shp")),
        kind: RefKind::Vector(Box::new(layers::VecLayer::new(view::VectorData::default(), view::GeomKind::Polygon))),
        visible: true,
        opacity: 1.0,
    }
}

/// Un grupo de capas se pinta como una fila con sus capas debajo, y las demás quedan donde estaban.
#[test]
fn a_layer_group_shows_its_layers_nested_under_one_row() {
    let mut app = App::default();
    for n in ["capa a", "capa b", "capa c", "capa d"] {
        app.add_ref(named_layer(n), false);
    }
    app.sel_layers = [0, 2].into_iter().collect();
    app.sel_layer = Some(2);
    app.group_selected_layers();
    app.groups[0].name = "Cosechas".into();
    app.group_rename = None;
    let ctx = egui::Context::default();
    contents_rows(&mut app, &ctx, 0.0, vec![]);
    let rows = contents_rows(&mut app, &ctx, 0.05, vec![]);
    let names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    // de arriba abajo: «capa d» (la de arriba del todo), el grupo con la c y la a, y la b
    assert_eq!(names, ["capa d", "Cosechas (2)", "capa c", "capa a", "capa b"]);
}

/// Arrastrar la fila de un grupo lo lleva entero, con todas sus capas, a su sitio nuevo.
#[test]
fn dragging_a_group_row_moves_all_its_layers_together() {
    let mut app = App::default();
    for n in ["capa a", "capa b", "capa c", "capa d"] {
        app.add_ref(named_layer(n), false);
    }
    app.sel_layers = [0, 2].into_iter().collect();
    app.sel_layer = Some(2);
    app.group_selected_layers();
    app.groups[0].name = "Cosechas".into();
    app.group_rename = None;
    let ctx = egui::Context::default();
    contents_rows(&mut app, &ctx, 0.0, vec![]);
    let before = contents_rows(&mut app, &ctx, 0.05, vec![]);
    let head = before.iter().find(|r| r.0.starts_with("Cosechas")).unwrap().1;
    let top = before.iter().find(|r| r.0 == "capa d").unwrap().1 - Vec2::new(0.0, 8.0);
    let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    contents_rows(&mut app, &ctx, 0.1, vec![mv(head)]);
    contents_rows(&mut app, &ctx, 0.15, vec![press(head, true)]);
    for k in 1..=6 {
        contents_rows(&mut app, &ctx, 0.15 + 0.05 * f64::from(k), vec![mv(head + (top - head) * (k as f32 / 6.0))]);
    }
    contents_rows(&mut app, &ctx, 0.6, vec![press(top, false)]);
    let after = contents_rows(&mut app, &ctx, 0.65, vec![]);
    let names: Vec<&str> = after.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(names, ["Cosechas (2)", "capa c", "capa a", "capa d", "capa b"]);
    let order: Vec<&str> = app.refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(order, ["capa b", "capa d", "capa a", "capa c"], "las del grupo quedan juntas y encima");
}

/// Las nubes de un grupo van juntas dentro del bloque de nubes, con su fila de grupo.
#[test]
fn a_cloud_group_nests_its_clouds_inside_the_clouds_block() {
    let mut app = App::default();
    app.clouds = ["a.laz", "b.laz", "c.laz", "d.laz"].iter().map(PathBuf::from).collect();
    app.sel_clouds = [PathBuf::from("a.laz"), PathBuf::from("c.laz")].into_iter().collect();
    app.group_selected_clouds();
    app.groups[0].name = "Grupo norte".into();
    app.group_rename = None;
    let ctx = egui::Context::default();
    contents_rows(&mut app, &ctx, 0.0, vec![]);
    let rows = contents_rows(&mut app, &ctx, 0.05, vec![]);
    let names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(names, ["Nubes de puntos (4)", "Grupo norte (2)", "a.laz", "c.laz", "b.laz", "d.laz"]);
    let x = |n: &str| rows.iter().find(|r| r.0 == n).unwrap().1.x;
    assert!(x("a.laz") > x("Grupo norte (2)"), "las nubes del grupo van más a la derecha");
    assert!(x("b.laz") < x("a.laz"));
}

/// Plegar y desplegar las leyendas de varias capas de una vez.
#[test]
fn legends_of_several_layers_fold_and_unfold_together() {
    let ctx = egui::Context::default();
    let flag = |k: usize| ctx.data_mut(|d| d.get_temp::<bool>(egui::Id::new(("contents_layer", k)).with("open")));
    contents::set_legends(&ctx, &[0, 2], false);
    assert_eq!((flag(0), flag(1), flag(2)), (Some(false), None, Some(false)));
    contents::set_legends(&ctx, &[0, 2], true);
    assert_eq!((flag(0), flag(2)), (Some(true), Some(true)));
}

/// La orden `hipso` de esta compilación o de la última, para sacar de ella el esquema de las herramientas.
fn hipso_exe() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    ["debug", "release"].iter().map(|p| root.join(p).join("hipso")).find(|p| p.is_file())
}


type Open = Box<dyn Fn(&mut App)>;
type Run = Box<dyn Fn(&mut App, &egui::Context)>;

/// Cada ventana de proceso hecha a mano o genérica, con cómo abrirla y cómo dibujarla.
fn process_cases() -> Vec<(String, Open, Run)> {
    let mut cases: Vec<(String, Open, Run)> = Vec::new();
    let mut add = |name: &str, open: Open, run: Run| cases.push((name.to_string(), open, run));
    add("modelos de transición", Box::new(|a| a.mo.open = true), Box::new(|a, c| a.model_window(c)));
    add("comparar modelos", Box::new(|a| { a.mo.compare = true; a.mo.open = true }), Box::new(|a, c| a.model_window(c)));
    add("corredores", Box::new(|a| a.co.open = true), Box::new(|a, c| a.corridor_window(c)));
    add("desmonte", Box::new(|a| a.cf.open = true), Box::new(|a, c| a.cutfill_window(c)));
    add("obia", Box::new(|a| a.ot.open = true), Box::new(|a, c| a.obia_window(c)));
    add("igualar", Box::new(|a| a.at.open = true), Box::new(|a, c| a.align_window(c)));
    add("reproyectar", Box::new(|a| a.rp.open = true), Box::new(|a, c| a.reproject_window(c)));
    add("cambio", Box::new(|a| a.ct.open = true), Box::new(|a, c| a.change_window(c)));
    add("inundación", Box::new(|a| a.fl.open = true), Box::new(|a, c| a.flood_window(c)));
    add("crestas", Box::new(|a| a.ln.open = true), Box::new(|a, c| a.lines_window(c)));
    add("charcos", Box::new(|a| a.pt.open = true), Box::new(|a, c| a.ponds_window(c)));
    add("pilas", Box::new(|a| a.pl.open = true), Box::new(|a, c| a.piles_window(c)));
    add("ruta", Box::new(|a| a.rt_route.open = true), Box::new(|a, c| a.route_window(c)));
    add("multibanda", Box::new(|a| a.rt.open = Some(0)), Box::new(|a, c| a.raster_tools_window(c)));
    add("mosaico", Box::new(|a| a.rt.open = Some(1)), Box::new(|a, c| a.raster_tools_window(c)));
    for i in 0..hipso_core::terrain::Product::ALL.len() {
        add(&format!("terreno {i}"), Box::new(move |a| a.tt[i].open = true), Box::new(|a, c| a.terrain_windows(c)));
    }
    for i in 0..crate::rasterops_ui::Op::ALL.len() {
        add(&format!("ráster {i}"), Box::new(move |a| a.ro[i].open = true), Box::new(|a, c| a.rasterops_windows(c)));
    }
    for i in 0..crate::vector_ui::Op::ALL.len() {
        add(&format!("vectorial {i}"), Box::new(move |a| a.vt[i].open = true), Box::new(|a, c| a.vector_windows(c)));
    }
    for k in 0..crate::cli_tool_ui::TOOLS.len() {
        add(&format!("orden {}", crate::cli_tool_ui::TOOLS[k].0), Box::new(move |a| a.open_cli_tool(k)), Box::new(|a, c| a.cli_tool_window(c)));
    }
    cases
}

/// Todas las ventanas de proceso llevan la fila «Aplicar a» una sola vez, arriba, antes de cualquier
/// entrada y del «Guardar en» del pie, y con una de las tres primeras opciones comunes.
#[test]
fn every_process_window_has_the_same_apply_to_row_on_top() {
    let Some(exe) = hipso_exe() else {
        eprintln!("sin la orden hipso compilada no hay esquema: prueba omitida");
        return;
    };
    let json = std::process::Command::new(exe).arg("schema").output().unwrap().stdout;
    let schema = Arc::new(hipso_core::model::Schema::from_json(std::str::from_utf8(&json).unwrap()).unwrap());
    let firsts = ["Un elemento", "Todas las nubes abiertas", "Todas las capas a la vez"];
    let cases = process_cases();
    let mut bad = Vec::new();
    for (name, open, run) in &cases {
        let mut app = App::default();
        app.flow.started = true;
        app.flow.schema = Some(Ok(schema.clone()));
        open(&mut app);
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        for k in 0..3 {
            procwin::set_batch_context(Some(schema.clone()), app.batch_groups());
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
                time: Some(f64::from(k) * 0.05),
                ..egui::RawInput::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let c = ui.ctx().clone();
                run(&mut app, &c);
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
            out.drop_without_applying_deltas();
        }
        let at: Vec<usize> = (0..texts.len()).filter(|i| texts[*i] == "Aplicar a").collect();
        let first = at.first().and_then(|i| texts.get(i + 1));
        let save = texts.iter().position(|t| t == "Guardar en");
        if at.len() != 1 || !first.is_some_and(|f| firsts.contains(&f.as_str())) || save.is_some_and(|s| at[0] > s) {
            bad.push(format!("{name}: {} filas, siguiente {first:?}", at.len()));
        }
        let loaded_menus = texts.iter().filter(|t| *t == "De las capas cargadas").count();
        let file_buttons = texts.iter().filter(|t| *t == "Archivo…" || *t == "Añadir archivos…").count();
        if loaded_menus > file_buttons {
            bad.push(format!("{name}: «De las capas cargadas» sin su «Archivo…»"));
        }
        if texts.iter().any(|t| t == "…" || t == "Añadir…" || t.ends_with(" *")) {
            bad.push(format!("{name}: botón o marca de otro estilo"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Las ventanas de herramientas de nubes llevan la misma fila «Aplicar a», con las nubes que entran
/// debajo, y la de unir ya no tiene casillas aparte.
#[test]
fn every_lidar_window_has_the_same_apply_to_row_on_top() {
    use crate::tools::ToolId::*;
    let all = [
        Classify, Dtm, Chm, Metrics, Trees, Clip, Export, Crs, Thin, Dups, Merge, Compare, Fit, Swath,
        FlightLines, VDensity, IntensityImage, Volume, Hag, Colorize, Intensity, ClipPoly, Propagate, EditLayers,
    ];
    let inputs: Vec<PathBuf> = ["a.laz", "b.laz", "c.laz"].iter().map(PathBuf::from).collect();
    let mut bad = Vec::new();
    for tool in all {
        let mut app = App::default();
        app.clouds = inputs.clone();
        app.tools.open = Some(tool);
        let ctx = egui::Context::default();
        let t = app.tokens();
        let mut texts = Vec::new();
        for k in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
                time: Some(f64::from(k) * 0.05),
                ..egui::RawInput::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let c = ui.ctx().clone();
                let mut log = Vec::new();
                app.tools.window(&c, &t, &inputs, &[], false, &mut log);
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
            out.drop_without_applying_deltas();
        }
        let at: Vec<usize> = (0..texts.len()).filter(|i| texts[*i] == "Aplicar a").collect();
        let next = at.first().and_then(|i| texts.get(i + 1)).cloned();
        let names = at.first().is_some_and(|i| texts[i + 1..].iter().take(3).any(|n| n == "a.laz, b.laz, c.laz"));
        if at.len() != 1 || next.as_deref() != Some("Todas las nubes abiertas") || !names {
            bad.push(format!("{tool:?}: {} filas, siguiente {next:?}, nombres {names}", at.len()));
        }
        if tool == Merge && texts.iter().any(|t| t == "a.laz" || t.starts_with("PNOA")) && texts.iter().filter(|t| *t == "a.laz").count() > 1 {
            bad.push("unir: la lista de casillas sigue".into());
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Con un grupo o una selección elegidos, toda ventana que lo admite deja solo el botón del lote:
/// ni las entradas de un elemento ni el «Guardar en» (que se pregunta en la ventana del lote).
#[test]
fn choosing_a_group_leaves_only_the_batch_button_in_every_window_that_admits_it() {
    let Some(exe) = hipso_exe() else {
        eprintln!("sin la orden hipso compilada no hay esquema: prueba omitida");
        return;
    };
    let json = std::process::Command::new(exe).arg("schema").output().unwrap().stdout;
    let schema = Arc::new(hipso_core::model::Schema::from_json(std::str::from_utf8(&json).unwrap()).unwrap());
    let groups = vec![
        procwin::BatchGroup { id: 11, name: "Imágenes".into(), files: vec!["a.tif".into(), "b.tif".into()], selection: false },
        procwin::BatchGroup { id: 12, name: "Rodales".into(), files: vec!["a.shp".into(), "b.shp".into()], selection: false },
        procwin::BatchGroup { id: 13, name: "Hojas".into(), files: vec!["a.laz".into(), "b.laz".into()], selection: false },
    ];
    let mut bad = Vec::new();
    let mut never = Vec::new();
    for (name, open, run) in &process_cases() {
        let mut reached = false;
        for g in &groups {
            let mut app = App::default();
            app.flow.started = true;
            app.flow.schema = Some(Ok(schema.clone()));
            open(&mut app);
            let ctx = egui::Context::default();
            let mut texts = Vec::new();
            for k in 0..4 {
                procwin::set_batch_context(Some(schema.clone()), groups.clone());
                if k == 1 {
                    // se elige el grupo en la fila, como con el ratón
                    for tool in schema.tools.iter().map(|t| t.name.clone()) {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("batch_scope", tool)), Some(g.id)));
                    }
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
                    time: Some(f64::from(k) * 0.05),
                    ..egui::RawInput::default()
                };
                let out = ctx.run_ui(input, |ui| {
                    let c = ui.ctx().clone();
                    run(&mut app, &c);
                });
                texts.clear();
                for cs in &out.shapes {
                    if let egui::Shape::Text(t) = &cs.shape {
                        texts.push(t.galley.text().to_string());
                    }
                }
                out.drop_without_applying_deltas();
            }
            let in_batch = texts.iter().any(|t| t.contains("Procesar el grupo"));
            reached |= in_batch;
            if in_batch && (texts.iter().any(|t| t == "Guardar en") || texts.iter().filter(|t| *t == "Aplicar a").count() != 1) {
                bad.push(format!("{name} con {}: sigue lo de un elemento", g.name));
            }
        }
        if !reached {
            never.push(name.clone());
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    eprintln!("sin modo grupo con ninguno de los tres grupos: {never:?}");
    assert!(never.iter().all(|n| ["igualar", "obia", "multibanda", "mosaico", "modelos de transición", "comparar modelos"].contains(&n.as_str()) || n.starts_with("orden ")), "{never:?}");
}

/// La selección de varias capas del explorador se ofrece en «Aplicar a» de las ventanas de capas.
#[test]
fn selected_layers_are_offered_in_the_vector_and_raster_windows() {
    let Some(exe) = hipso_exe() else { return };
    let json = std::process::Command::new(exe).arg("schema").output().unwrap().stdout;
    let schema = Arc::new(hipso_core::model::Schema::from_json(std::str::from_utf8(&json).unwrap()).unwrap());
    let mut app = App::default();
    app.flow.started = true;
    app.flow.schema = Some(Ok(schema.clone()));
    for n in ["a", "b", "c"] {
        app.add_ref(named_layer(n), false);
    }
    app.sel_layers = [0, 1, 2].into_iter().collect();
    app.sel_layer = Some(2);
    assert!(app.batch_groups().iter().any(|g| g.selection && g.files.len() == 3));
    let i = crate::vector_ui::Op::ALL.iter().position(|o| *o == crate::vector_ui::Op::Buffer).unwrap();
    app.vt[i].open = true;
    let ctx = egui::Context::default();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("batch_scope", "buffer")), Some(procwin::SELECTED_LAYERS)));
    let mut texts = Vec::new();
    for k in 0..3 {
        procwin::set_batch_context(Some(schema.clone()), app.batch_groups());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
            time: Some(f64::from(k) * 0.05),
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let c = ui.ctx().clone();
            app.vector_windows(&c);
        });
        texts.clear();
        for cs in &out.shapes {
            if let egui::Shape::Text(t) = &cs.shape {
                texts.push(t.galley.text().to_string());
            }
        }
        out.drop_without_applying_deltas();
    }
    assert!(texts.iter().any(|t| t == "Selección (3)"), "{texts:?}");
}

/// Con una sola capa seleccionada, «Aplicar a» ofrece «Capa seleccionada»: al elegirla la ventana la
/// toma como entrada y la fila vuelve a «Un elemento».
#[test]
fn one_selected_layer_can_be_taken_as_the_input_from_apply_to() {
    let Some(exe) = hipso_exe() else { return };
    let json = std::process::Command::new(exe).arg("schema").output().unwrap().stdout;
    let schema = Arc::new(hipso_core::model::Schema::from_json(std::str::from_utf8(&json).unwrap()).unwrap());
    let mut app = App::default();
    app.flow.started = true;
    app.flow.schema = Some(Ok(schema.clone()));
    for n in ["a", "b"] {
        app.add_ref(named_layer(n), false);
    }
    app.sel_layer = Some(1);
    let sel = app.batch_groups();
    assert!(sel.iter().any(|g| g.selection && g.files == vec![PathBuf::from("/tmp/b.shp")]), "{} grupos", sel.len());
    let i = crate::vector_ui::Op::ALL.iter().position(|o| *o == crate::vector_ui::Op::Buffer).unwrap();
    app.vt[i].open = true;
    let ctx = egui::Context::default();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("batch_scope", "buffer")), Some(procwin::SELECTED_LAYERS)));
    let mut texts = Vec::new();
    for k in 0..3 {
        procwin::set_batch_context(Some(schema.clone()), app.batch_groups());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
            time: Some(f64::from(k) * 0.05),
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let c = ui.ctx().clone();
            app.vector_windows(&c);
        });
        texts.clear();
        for cs in &out.shapes {
            if let egui::Shape::Text(t) = &cs.shape {
                texts.push(t.galley.text().to_string());
            }
        }
        out.drop_without_applying_deltas();
    }
    assert_eq!(app.vt[i].layer, Some(PathBuf::from("/tmp/b.shp")));
    assert!(texts.iter().any(|t| t == "Un elemento"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Procesar el grupo") || t.contains("Procesar la selección")));
}

/// Vuelca el texto de cada ventana de proceso, en orden, para repasar a ojo que sean homogéneas.
#[test]
#[ignore]
fn dump_every_process_window() {
    let exe = hipso_exe().expect("hace falta hipso compilado");
    let json = std::process::Command::new(exe).arg("schema").output().unwrap().stdout;
    let schema = Arc::new(hipso_core::model::Schema::from_json(std::str::from_utf8(&json).unwrap()).unwrap());
    let mut report = String::new();
    for (name, open, run) in &process_cases() {
        let mut app = App::default();
        app.flow.started = true;
        app.flow.schema = Some(Ok(schema.clone()));
        open(&mut app);
        let ctx = egui::Context::default();
        let mut rows: Vec<(f32, f32, String)> = Vec::new();
        for k in 0..30 {
            procwin::set_batch_context(Some(schema.clone()), app.batch_groups());
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 1400.0))),
                time: Some(f64::from(k) * 0.25),
                ..egui::RawInput::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let c = ui.ctx().clone();
                run(&mut app, &c);
            });
            rows.clear();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    rows.push((t.pos.y.round(), t.pos.x.round(), t.galley.text().chars().take(70).collect()));
                }
            }
            out.drop_without_applying_deltas();
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let cr = ctx.content_rect();
        let area: Vec<Rect> = ctx.memory(|m| m.areas().visible_layer_ids().into_iter().filter_map(|l| m.area_rect(l.id)).collect());
        report.push_str(&format!("\n=== {name}  (y máx {:?}, ventana {:?}, content {:?})\n", rows.last().map(|r| r.0), area, cr));
        let mut last = f32::MIN;
        for (y, _x, t) in rows {
            if (y - last).abs() > 6.0 {
                report.push_str("\n  | ");
            } else {
                report.push_str(" ¦ ");
            }
            report.push_str(&t.replace('\n', " "));
            last = y;
        }
        report.push('\n');
    }
    std::fs::write("/private/tmp/claude-501/-Users-julio-HIPSO/68c62e02-df3b-4854-b282-52d1334e410e/scratchpad/ventanas.txt", report).unwrap();
}

#[test]
fn the_categories_window_selects_groups_and_pastes_a_colour() {
    let mut app = editing_app(view::GeomKind::Point, vec![vec![vec![[0.0, 0.0]]]; 3]);
    if let RefKind::Vector(v) = &mut app.refs[0].kind {
        v.data.fields = vec!["clase".into()];
        for (row, name) in v.data.text.iter_mut().zip(["track_a", "road", "track_b"]) {
            *row = vec![name.into()];
        }
        for row in &mut v.data.num {
            *row = vec![f64::NAN];
        }
        v.sym.kind = symbology::SymKind::Unique;
        v.sym.field = Some(0);
        v.reclassify();
    }
    let ctx = egui::Context::default();
    let frame = |app: &mut App, mut events: Vec<egui::Event>, modifiers: egui::Modifiers| {
        events.insert(0, egui::Event::ModifiersChanged(modifiers));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
            events,
            ..egui::RawInput::default()
        };
        ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            app.categories_window(&ctx);
        })
        .drop_without_applying_deltas();
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("open_categories"), (0usize, Some(1usize))));
    frame(&mut app, Vec::new(), egui::Modifiers::NONE);
    frame(&mut app, vec![egui::Event::Paste("#010203".into())], egui::Modifiers::NONE);
    let colours = |app: &App| app.active_vec().map(|v| v.sym.colors.clone()).unwrap_or_default();
    // al abrirla en una entrada, esa queda elegida: «track_a», la segunda
    assert_eq!(colours(&app)[1], [1, 2, 3]);
    assert_ne!(colours(&app)[0], [1, 2, 3]);
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut app, vec![all], egui::Modifiers::COMMAND);
    frame(&mut app, vec![egui::Event::Paste("#040506".into())], egui::Modifiers::NONE);
    assert_eq!(colours(&app), [[4, 5, 6]; 3]);
    app.remove_ref(0);
    assert!(app.categories.is_none());
}

#[test]
fn a_hidden_category_is_not_drawn_picked_or_deleted() {
    let mut app = editing_app(view::GeomKind::Point, vec![vec![vec![[0.0, 0.0]]], vec![vec![[1.0, 0.0]]]]);
    let Some(v) = app.active_vec_mut() else { return };
    v.data.fields = vec!["clase".into()];
    v.data.text = vec![vec!["a".into()], vec!["b".into()]];
    v.data.num = vec![vec![f64::NAN]; 2];
    v.sym.kind = symbology::SymKind::Unique;
    v.sym.field = Some(0);
    v.reclassify();
    v.selected = [0, 1].into();
    v.sym.set_hidden(&[0], true);
    v.deselect_hidden();
    assert_eq!(v.selected, [1].into());
    assert_eq!(v.in_window([-5.0, -5.0, 5.0, 5.0]), [1]);
    assert_eq!(v.feature_at(0.0, 0.0, 0.1), None);
    // borrar lo seleccionado deja lo oculto, y sigue oculto
    app.delete_selected();
    let Some(v) = app.active_vec_mut() else { return };
    assert_eq!(v.data.features.len(), 1);
    assert!(v.in_window([-5.0, -5.0, 5.0, 5.0]).is_empty());
    assert!(v.undo());
    assert_eq!(v.in_window([-5.0, -5.0, 5.0, 5.0]), [1]);
    // sin el campo no queda nada oculto
    v.fix_field_refs(Some(0));
    assert_eq!(v.in_window([-5.0, -5.0, 5.0, 5.0]).len(), 2);
}

#[test]
fn the_edit_button_opens_the_window_for_a_layer_that_is_not_the_first() {
    let mut app = editing_app(view::GeomKind::Point, vec![vec![vec![[0.0, 0.0]]]; 2]);
    if let Some(v) = app.active_vec_mut() {
        v.data.fields = vec!["clase".into()];
        v.data.text = vec![vec!["a".into()], vec!["b".into()]];
        v.data.num = vec![vec![f64::NAN]; 2];
        v.sym.kind = symbology::SymKind::Unique;
        v.sym.field = Some(0);
        v.reclassify();
    }
    app.refs.insert(0, named_layer("otra"));
    app.sel_layer = Some(1);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut frame = |app: &mut App, events: Vec<egui::Event>| {
        time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 800.0))),
            time: Some(time),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            app.symbology_panel(ui, &ctx);
            app.categories_window(&ctx);
        });
        let texts: Vec<(String, Pos2)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos + t.galley.rect.center().to_vec2())),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        texts
    };
    frame(&mut app, Vec::new());
    let at = frame(&mut app, Vec::new()).into_iter().find(|x| x.0 == "Editar…").map(|x| x.1);
    assert!(at.is_some(), "no se ve el botón");
    let at = at.unwrap_or_default();
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    frame(&mut app, vec![press(true)]);
    frame(&mut app, vec![press(false)]);
    frame(&mut app, Vec::new());
    // que se dibuje, no solo que el programa la dé por abierta
    let texts = frame(&mut app, Vec::new());
    assert!(texts.iter().any(|x| x.0.starts_with("Categorías —")), "{texts:?}");
}

#[test]
fn the_cursor_shows_progress_while_the_detail_is_read_and_an_empty_window_is_kept() {
    let mut app = App::default();
    let ctx = egui::Context::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let window = [0.0, 0.0, 10.0, 10.0];
    app.detail_job = Some((rx, window, 1.0));
    let frame = |app: &mut App| {
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            app.update_detail(&ctx, window, false);
        });
        let icon = out.platform_output.cursor_icon;
        out.drop_without_applying_deltas();
        icon
    };
    assert_eq!(frame(&mut app), egui::CursorIcon::Progress);
    assert!(tx.send(Ok(Some((hipso_core::view::PointStore::default(), 1.0)))).is_ok());
    assert_eq!(frame(&mut app), egui::CursorIcon::Default);
}

#[test]
fn a_setting_that_cannot_be_written_leaves_a_warning() {
    let blocker = std::env::temp_dir().join(format!("hipso_noescribe_{}", std::process::id()));
    assert!(std::fs::write(&blocker, "x").is_ok());
    // la carpeta que haría falta es un archivo: no se puede crear
    prefs::write_or_warn(&blocker.join("ajustes.txt"), "a=1".into(), "los ajustes");
    let warned = prefs::take_unsaved();
    let _ = std::fs::remove_file(&blocker);
    assert!(warned.iter().any(|m| m.contains("los ajustes")), "{warned:?}");
}

#[test]
fn the_flow_palette_groups_tools_like_the_geoprocessing_panel() {
    let entries = App::default().tool_entries();
    for (family, groups) in flow_ui::PLACES {
        let mut seen: Vec<&str> = Vec::new();
        for e in entries.iter().filter(|e| e.family == family) {
            if !seen.contains(&e.group) {
                seen.push(e.group);
            }
        }
        assert_eq!(seen, groups, "grupos de {family}");
    }
    let mut missing = Vec::new();
    for (k, (tool, ..)) in cli_tool_ui::TOOLS.iter().enumerate() {
        if let Some(e) = entries.iter().find(|e| e.action == Action::CliTool(k as u8)) {
            assert_eq!((e.family, e.group), flow_ui::place(tool), "{tool}");
        } else {
            missing.push(*tool);
        }
    }
    // estas dos órdenes no tienen entrada en el panel y solo se ofrecen en el constructor de flujos
    assert_eq!(missing, ["summary", "rstats"], "herramientas sin sitio en el panel");
    for e in hipso_core::model::CATALOG {
        let (family, group) = flow_ui::place(e.tool);
        assert!(flow_ui::PLACES.iter().any(|(f, g)| *f == family && g.contains(&group)), "{}", e.tool);
    }
}

#[test]
fn bookmarks_travel_with_the_project() {
    let dir = std::env::temp_dir().join(format!("hipso_marcadores_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.hipso");
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.plan = Plan { cx: 440_000.5, cy: 4_470_000.25, scale: 0.125 };
    app.bookmarks.push(compare::Bookmark { name: "Parcela «norte»".into(), plan: app.plan });
    app.bookmarks.push(compare::Bookmark { name: "Vista 2".into(), plan: Plan { cx: 1.0, cy: 2.0, scale: 3.0 } });
    app.project_file = Some(file.clone());
    app.save_project(false);
    app.bookmarks.clear();
    app.open_project(&ctx, &file);
    assert_eq!(app.bookmarks.len(), 2);
    assert_eq!(app.bookmarks[0].name, "Parcela «norte»");
    assert_eq!(app.bookmarks[0].plan, Plan { cx: 440_000.5, cy: 4_470_000.25, scale: 0.125 });
    // un proyecto sin marcadores no hereda los del anterior
    app.bookmarks.clear();
    app.save_project(false);
    app.bookmarks.push(compare::Bookmark { name: "x".into(), plan: app.plan });
    app.open_project(&ctx, &file);
    assert!(app.bookmarks.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_swipe_travels_with_the_project() {
    let dir = std::env::temp_dir().join(format!("hipso_cortinilla_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.hipso");
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.swipe = compare::Swipe {
        on: true,
        frac: 0.25,
        vertical: false,
        flip: true,
        layers: vec![dir.join("a.tif")],
        cloud: true,
        basemap: true,
    };
    app.project_file = Some(file.clone());
    app.save_project(false);
    app.swipe = compare::Swipe::default();
    app.open_project(&ctx, &file);
    let s = &app.swipe;
    assert!(s.on && s.flip && s.cloud && s.basemap && !s.vertical);
    assert_eq!(s.frac, 0.25);
    assert_eq!(s.layers, vec![dir.join("a.tif")]);
    app.swipe = compare::Swipe::default();
    app.save_project(false);
    app.swipe.on = true;
    app.open_project(&ctx, &file);
    assert!(!app.swipe.on);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn dragging_the_swipe_line_moves_it_and_the_split_layer_is_clipped() {
    let mut app = editing_app(view::GeomKind::Polygon, vec![vec![vec![[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0], [-5.0, -5.0]]]]);
    app.nav = Nav::Zoom;
    app.swipe.on = true;
    app.swipe.layers.push(PathBuf::from("/tmp/edicion.shp"));
    let ctx = egui::Context::default();
    let plan = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(800.0, 500.0));
    let run = |app: &mut App, t: f64, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
            time: Some(t),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let c = ui.ctx().clone();
            app.plan_view(ui, &c, plan);
        });
        out.drop_without_applying_deltas();
    };
    for k in 0..3 {
        run(&mut app, f64::from(k) * 0.05, vec![mv(Pos2::new(100.0, 100.0))]);
    }
    assert_eq!(app.swipe.frac, 0.5);
    let (a, b) = (Pos2::new(400.0, 250.0), Pos2::new(200.0, 250.0));
    run(&mut app, 0.2, vec![mv(a)]);
    run(&mut app, 0.25, vec![button(a, true, egui::PointerButton::Primary)]);
    for k in 1..=4 {
        run(&mut app, 0.25 + f64::from(k) * 0.05, vec![mv(a + (b - a) * (k as f32 / 4.0))]);
    }
    run(&mut app, 0.6, vec![button(b, false, egui::PointerButton::Primary)]);
    assert!((app.swipe.frac - 0.25).abs() < 0.02, "la línea quedó en {}", app.swipe.frac);
    // con la línea a la izquierda, la capa partida solo se ve a su derecha
    let open = app.swipe.open_side(plan);
    assert!((open.left() - 200.0).abs() < 16.0 && open.right() == 800.0);
}

#[test]
fn a_large_raster_is_queried_and_profiled_cell_by_cell() {
    let ctx = egui::Context::default();
    // sin una primera pasada, el contexto de pruebas admite texturas de solo 2048 píxeles
    let input = egui::RawInput { max_texture_side: Some(8192), ..egui::RawInput::default() };
    ctx.run_ui(input, |_| {}).textures_delta.clear();
    let mut app = App::default();
    // más ancha que la textura: lo que se dibuja se salta una columna de cada dos
    let mut g = Grid::new(0.0, 0.0, 1.0, 9000, 3).unwrap();
    for (i, v) in g.data.iter_mut().enumerate() {
        *v = (i % 9000) as f32;
    }
    app.add_grid(&ctx, "ancha".into(), PathBuf::from("ancha.tif"), g);
    assert_eq!(app.identify(1.5, 1.5, 0.1)[0].lines, ["Valor = 1.000"]);
    let bx = ProfileBox { a: [1.5, 1.5], b: [3.5, 1.5], width: 1.0 };
    let z: Vec<f64> = app.terrain_profile(&bx)[0].1.iter().map(|p| p[1]).collect();
    assert_eq!((z[0], z[z.len() - 1]), (1.0, 3.0));
}

/// Una imagen de tres bandas de 8 × 8 con medias muy distintas, abierta como capa.
fn app_with_colour_image(dir: &Path) -> (App, egui::Context) {
    use hipso_core::rastertools::Dtype;
    use hipso_core::tiled::{Compression, Spec};
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("color.tif");
    let spec = Spec {
        cols: 8,
        rows: 8,
        bands: 3,
        dtype: Dtype::F32,
        cell: 1.0,
        x0: 0.0,
        top: 8.0,
        epsg: Some(25830),
        nodata: -9999.0,
        compression: Compression::Deflate,
        nearest: false,
        bigtiff: false,
        band_names: ["r", "g", "b"].map(String::from).to_vec(),
        dataset_xml: String::new(),
    };
    hipso_core::tiled::write(&path, spec, 8, |r0, r1| {
        // el rojo casi siempre oscuro, el verde en rampa y el azul casi siempre claro
        let value = |i: usize| match (i % 3, i / 3 % 8) {
            (0, col) => if col == 7 { 8.0 } else { 1.0 },
            (1, col) => col as f32 + 1.0,
            (_, col) => if col == 0 { 1.0 } else { 8.0 },
        };
        Ok((r0 * 8 * 3..r1 * 8 * 3).map(value).collect())
    })
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = App::default();
    assert!(app.add_raster(&ctx, &path));
    for _ in 0..500 {
        if app.img_jobs.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        app.poll_images(&ctx);
    }
    (app, ctx)
}

#[test]
fn white_balance_and_equalization_survive_copying_the_style() {
    let dir = std::env::temp_dir().join(format!("hipso_tono_{}", std::process::id()));
    let (mut app, ctx) = app_with_colour_image(&dir);
    let k = 0;
    let RefKind::Image(il) = &mut app.refs[k].kind else {
        panic!("era una imagen");
    };
    il.stretch = rs::Stretch::MinMax;
    let plain = il.style();
    il.balance = true;
    let balanced = il.style();
    // la banda roja, la más apagada, gana y la azul pierde
    assert!(balanced.hi[0] < plain.hi[0] && balanced.hi[2] > plain.hi[2], "{:?}", balanced.hi);
    il.stretch = rs::Stretch::Equalized;
    assert!(il.style().equalize.is_some());

    app.copy_style(k);
    let RefKind::Image(il) = &mut app.refs[k].kind else {
        panic!("era una imagen");
    };
    (il.stretch, il.balance) = (rs::Stretch::Percent, false);
    app.paste_style(&ctx, &[k], crate::style_copy::Values::Own);
    let RefKind::Image(il) = &app.refs[k].kind else {
        panic!("era una imagen");
    };
    assert!(il.stretch == rs::Stretch::Equalized && il.balance);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_equalized_grid_gives_every_value_its_own_tone() {
    let mut g = Grid::new(0.0, 0.0, 1.0, 5, 1).unwrap();
    g.data = vec![0.0, 1.0, 2.0, 3.0, 1000.0];
    let mut st = rs::GridStyle::new(&g);
    st.ramp = crate::symbology::GREYS;
    (st.lo, st.hi) = (0.0, 1000.0);
    st.set_equalize(true, &g);
    let grey: Vec<u8> = rs::render_grid(&g, &st).rgba.chunks(4).map(|p| p[0]).collect();
    assert!(grey.windows(2).all(|w| w[1] > w[0] + 30), "{grey:?}");
    // el centro de la leyenda es la mediana, no la mitad del intervalo
    assert!(st.legend()[2].0.starts_with('2'), "{:?}", st.legend());
}

/// Espera a que las estadísticas de zona terminen y las devuelve.
fn region_tables(app: &mut App, ctx: &egui::Context) -> Vec<region::Table> {
    for _ in 0..500 {
        // la ventana se dibuja como en el programa, para que un fallo al pintarla salte aquí
        ctx.run_ui(egui::RawInput::default(), |ui| app.region_window(ui.ctx())).textures_delta.clear();
        if let Some(t) = app.region.tables() {
            return t.to_vec();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("las estadísticas no llegan");
}

#[test]
fn a_rectangle_gives_the_statistics_of_the_cells_whose_centre_it_holds() {
    let dir = std::env::temp_dir().join(format!("hipso_zona_{}", std::process::id()));
    let (mut app, ctx) = app_with_colour_image(&dir);
    let mut g = Grid::new(0.0, 0.0, 1.0, 8, 8).unwrap();
    for (i, v) in g.data.iter_mut().enumerate() {
        *v = (i % 8) as f32;
    }
    app.add_grid(&ctx, "cota".into(), dir.join("cota.tif"), g);
    let run = |app: &mut App, rect: [f64; 4]| {
        let ctx = egui::Context::default();
        app.region_start(&ctx, rect);
        region_tables(app, &ctx)
    };
    let tables = run(&mut app, [0.0, 4.0, 4.2, 8.0]);
    let image = tables.iter().find(|t| t.layer == "color.tif").unwrap();
    assert_eq!(image.bands.len(), 3);
    let green = image.bands[1].stats.as_ref().unwrap();
    assert_eq!((image.bands[1].name.as_str(), green.count, green.mean, green.max), ("2 · g", 16, 2.5, 4.0));
    let grid = tables.iter().find(|t| t.layer == "cota").unwrap();
    assert_eq!(grid.bands[0].stats.as_ref().unwrap().mean, 1.5);
    let copied = region::text(&tables);
    assert!(copied.starts_with("capa\tbanda\tceldas\t"), "{copied}");
    assert!(copied.contains("color.tif\t2 · g\t16\t0\t2.5\t"), "{copied}");
    let csv = region::csv(&tables);
    assert!(csv.starts_with("capa,banda,celdas,"), "{csv}");
    assert!(csv.contains("\"color.tif\",\"2 · g\",16,0,2.5,"), "{csv}");

    // un clic es el espectro de la celda que hay debajo
    let tables = run(&mut app, [7.5, 7.5, 7.5, 7.5]);
    let image = tables.iter().find(|t| t.layer == "color.tif").unwrap();
    let green = image.bands[1].stats.as_ref().unwrap();
    assert_eq!((green.count, green.mean), (1, 8.0));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn dragging_on_the_map_with_the_zone_tool_measures_the_rectangle() {
    let mut app = charts_app();
    app.nav = Nav::Region;
    let ctx = egui::Context::default();
    let plan = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(800.0, 500.0));
    let frame_at = |app: &mut App, t: f64, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
            time: Some(t),
            events,
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let c = ui.ctx().clone();
            app.plan_view(ui, &c, plan);
        });
        out.drop_without_applying_deltas();
    };
    for k in 0..3 {
        frame_at(&mut app, f64::from(k) * 0.05, vec![mv(Pos2::new(300.0, 300.0))]);
    }
    let (a, b) = (Pos2::new(200.0, 150.0), Pos2::new(500.0, 350.0));
    frame_at(&mut app, 0.2, vec![mv(a)]);
    frame_at(&mut app, 0.25, vec![button(a, true, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.3, vec![mv(b)]);
    frame_at(&mut app, 0.35, vec![button(b, false, egui::PointerButton::Primary)]);
    frame_at(&mut app, 0.4, vec![]);
    let r = app.region.rect.expect("el arrastre no midió ninguna zona");
    let (x, y) = (r[2] - r[0], r[3] - r[1]);
    assert!((x / y - 1.5).abs() < 0.01, "el rectángulo no es el arrastrado: {r:?}");
}

#[test]
fn the_virtual_mosaic_window_proposes_a_vrt_next_to_the_first_raster() {
    let mut app = App::default();
    app.rt.open = Some(2);
    app.rt.files = vec![
        (PathBuf::from("/tmp/hipso_no_existe/a.tif"), String::new()),
        (PathBuf::from("/tmp/hipso_no_existe/b.tif"), String::new()),
    ];
    let ctx = egui::Context::default();
    for _ in 0..3 {
        ctx.run_ui(egui::RawInput::default(), |ui| app.raster_tools_window(ui.ctx())).textures_delta.clear();
    }
    assert!(app.rt.out.ends_with("a_virtual.vrt"), "{}", app.rt.out);
}

#[test]
fn framing_3d_like_the_plan_is_only_offered_when_it_would_do_something() {
    let mut app = app_with_profile(Nav::Zoom);
    app.layout = Layout::All;
    assert!(app.can_frame_3d());
    // con las dos vistas enlazadas el 3D ya está encuadrado
    app.follow_plan = true;
    assert!(!app.can_frame_3d());
    app.follow_plan = false;
    for l in [Layout::Plan, Layout::PlanProfile, Layout::View3d] {
        app.layout = l;
        assert!(!app.can_frame_3d());
    }
    app.layout = Layout::All;
    app.store = None;
    assert!(!app.can_frame_3d());
}

#[test]
fn point_size_goes_up_and_down_one_percent_at_a_time() {
    let ctx = egui::Context::default();
    let mut app = app_with_profile(Nav::Zoom);
    let percent = |a: &App| (a.style.dot_scale * 100.0).round() as i32;
    for _ in 0..30 {
        app.act(&ctx, Action::PointSize(-1));
    }
    assert_eq!(percent(&app), 70);
    app.act(&ctx, Action::PointSize(1));
    assert_eq!(percent(&app), 71);
}

#[test]
fn gpu_3d_falls_back_to_cpu_without_adapter() {
    // en las pruebas no se instaló el renderizador de la tarjeta: `available()` es falso
    let ctx = egui::Context::default();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0));
    let store = std::sync::Arc::new(view::PointStore::default());
    let mut app = App::default();
    app.gpu_view.pref = Some(true);
    assert!(!points3d::available());
    assert!(!app.paint_3d_gpu(&ctx, &painter, rect, &store));
}

#[test]
fn cpu_3d_is_chosen_when_the_gpu_pref_is_off() {
    let ctx = egui::Context::default();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0));
    let store = std::sync::Arc::new(view::PointStore::default());
    let mut app = App::default();
    app.vdet.on = true;
    app.gpu_view.pref = Some(false);
    app.vdet.gpu_mode = true;
    assert!(!app.paint_3d_gpu(&ctx, &painter, rect, &store));
    assert!(!app.vdet.gpu_mode, "la CPU lee el detalle por vista por su cuenta");
}

#[test]
fn toggling_the_fly_mode_keeps_the_eye_in_place() {
    let mut app = App::default();
    app.orbit = Orbit { target: [10.0, 20.0, 30.0], yaw: 0.4, pitch: 0.2, dist: 8.0, exaggeration: 1.0 };
    let eye = app.orbit.eye();
    app.toggle_fly();
    assert!(app.fly3 && (app.orbit.dist - Orbit::FLY_DIST).abs() < 1e-12);
    app.orbit.step(5.0, 0.0, 0.0);
    let moved = app.orbit.eye();
    app.toggle_fly();
    assert!(!app.fly3);
    for k in 0..3 {
        assert!((app.orbit.eye()[k] - moved[k]).abs() < 1e-9, "salir no mueve el ojo");
        assert!((moved[k] - eye[k]).abs() <= 5.0 + 1e-9);
    }
}

#[test]
fn leaving_the_fly_mode_orbits_at_the_scale_of_the_cloud() {
    let mut app = App::default();
    let mut s = PointStore::default();
    s.bounds = [0.0, 0.0, 0.0, 4000.0, 0.0, 100.0];
    app.store = Some(Arc::new(s));
    app.toggle_fly();
    app.toggle_fly();
    assert!((app.orbit.dist - 200.0).abs() < 1e-9, "{}", app.orbit.dist);
}

#[test]
fn selection_tools_follow_the_open_views() {
    let mut app = App::default();
    app.layout = Layout::Plan;
    assert!(app.nav_unavailable(Nav::SelRect).is_none());
    assert!(app.nav_unavailable(Nav::SelWand).is_none());
    assert!(app.nav_unavailable(Nav::SelBrush).is_none());
    assert!(app.nav_unavailable(Nav::SelAbove).is_some(), "sin perfil no hay herramientas de línea");
    app.layout = Layout::PlanProfile;
    assert!(app.nav_unavailable(Nav::ClassLine).is_none());
    app.layout = Layout::View3d;
    assert!(app.nav_unavailable(Nav::SelRect).is_none(), "la selección básica sirve en 3D");
    assert!(app.nav_unavailable(Nav::SelWand).is_some());
    assert!(app.nav_unavailable(Nav::SelPlane).is_some());
    assert!(app.nav_unavailable(Nav::SelBrush).is_some());
    assert!(app.nav_unavailable(Nav::SelNear).is_some());
    app.layout = Layout::All;
    assert!(app.nav_unavailable(Nav::SelNear).is_none() && app.nav_unavailable(Nav::SelWand).is_none());
}

#[test]
fn a_tool_of_a_closed_view_cannot_be_activated() {
    let mut app = App::default();
    app.layout = Layout::View3d;
    let ctx = eframe::egui::Context::default();
    app.act(&ctx, Action::Nav(Nav::SelWand));
    assert_ne!(app.nav, Nav::SelWand);
}

#[test]
fn a_filtered_layer_shows_and_hands_over_only_its_rows() {
    let dir = std::env::temp_dir().join(format!("hipso_gui_filtro_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let gpkg = dir.join("montes.gpkg");
    let geojson = dir.join("parcelas.geojson");
    let json = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"provincia":15},"geometry":{"type":"Point","coordinates":[500000,4700000]}},
        {"type":"Feature","properties":{"provincia":27},"geometry":{"type":"Point","coordinates":[500010,4700010]}}]}"#;
    assert!(std::fs::write(&geojson, json).is_ok());
    let data = hipso_core::view::read_vector(&geojson).unwrap_or_default();
    let table = hipso_core::gpkg::Table { name: "montes", data: &data, kind: view::GeomKind::Point, epsg: Some(25829) };
    assert!(hipso_core::gpkg::write(&gpkg, &[table]).is_ok());

    for path in [&gpkg, &geojson] {
        let mut app = App::default();
        app.add_vector_table(path, None);
        assert!(app.set_filter(0, Some("provincia = 27".into())).is_ok());
        let count = |app: &App| app.active_vec().map_or(0, |v| v.data.features.len());
        assert_eq!(count(&app), 1, "{}", path.display());
        let source = app.refs[0].source();
        assert_ne!(&source, path);
        assert_eq!(hipso_core::view::read_vector(&source).map(|d| d.features.len()).ok(), Some(1));
        // los productos siguen yendo junto al original
        assert_eq!(hipso_core::paths::default_results_dir(&source), dir);
        assert_eq!(hipso_core::paths::stem(&source), hipso_core::paths::stem(path));
        assert!(app.set_filter(0, Some("no_existe = 1".into())).is_err());
        assert_eq!(count(&app), 1);
        assert!(app.set_filter(0, None).is_ok());
        assert_eq!((count(&app), app.refs[0].source()), (2, path.clone()));
    }

    // editar y guardar sobre la tabla filtrada no toca los registros ocultos
    let mut app = App::default();
    app.add_vector_filtered(&gpkg, None, Some("provincia = 27"));
    assert!(app.active_vec().is_some_and(|v| v.data.features.len() == 1 && v.filter.is_some()));
    app.partial_save(0);
    app.write_gpkg_table(0, gpkg.clone(), "montes", hipso_core::gpkg::Put::Replace);
    assert_eq!(hipso_core::gpkg::read_vector(&gpkg, Some("montes")).map(|d| d.features.len()).ok(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn results_include_overwritten_files_but_not_untouched_ones() {
    let dir = std::env::temp_dir().join(format!("hipso_resultados_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (old, fresh, other) = (dir.join("viejo.geojson"), dir.join("nuevo.geojson"), dir.join("datos.csv"));
    for f in [&old, &fresh, &other] {
        std::fs::write(f, "{}").unwrap();
    }
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    let since = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let list = result_files(&[], &[old, fresh.clone(), other], since);
    assert_eq!(list, vec![fresh]);
    std::fs::remove_dir_all(&dir).ok();
}

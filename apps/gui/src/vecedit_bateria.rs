//! Los casos de edición vectorial de la batería SIG (ED-01…ED-22) que se pueden ejecutar sin
//! ventana: se dibuja, se corta, se une y se deshace por las mismas funciones que llaman los
//! clics del ratón, y después se comprueban la geometría, la topología y el archivo guardado.
//! Lo que solo se ve dibujado (el aspecto de una etiqueta, un cuadro de diálogo) queda para la
//! prueba a mano.

use super::*;
use hipso_core::{geomops, topology};

const X0: f64 = 440_000.0;
const Y0: f64 = 4_474_000.0;

type Parts = Vec<Vec<[f64; 2]>>;

fn square(x: f64, y: f64, w: f64, h: f64) -> Parts {
    vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]]
}

/// Las seis parcelas de 100 × 100 m de la capa de prueba D01: tres columnas y dos filas.
fn d01() -> Vec<Parts> {
    let mut out = Vec::new();
    for r in 0..2 {
        for c in 0..3 {
            out.push(square(X0 + 100.0 * f64::from(c), Y0 + 100.0 * f64::from(r), 100.0, 100.0));
        }
    }
    out
}

const NAMES: [&str; 6] = ["Peñalara", "Alcalá de Henares", "Getafe", "Peñalara", "Alcalá de Henares", "Getafe"];

fn app_with(features: Vec<Parts>, named: bool) -> App {
    let mut data = view::VectorData { polygons: true, ..view::VectorData::default() };
    if named {
        data.fields = vec!["MUNICIPIO".into()];
        data.types = vec![hipso_core::fieldtype::FieldType::Text];
    }
    for (i, parts) in features.into_iter().enumerate() {
        data.features.push(view::Feature { parts });
        let name = NAMES[i % NAMES.len()];
        data.text.push(if named { vec![name.to_string()] } else { Vec::new() });
        data.num.push(if named { vec![f64::NAN] } else { Vec::new() });
    }
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "parcelas".into(),
        path: PathBuf::from("/tmp/parcelas_bateria.shp"),
        kind: RefKind::Vector(Box::new(VecLayer::new(data, view::GeomKind::Polygon))),
        visible: true,
        opacity: 1.0,
    });
    app.active = Some(0);
    app.nav = Nav::Digitize;
    // 10 píxeles por metro: seis píxeles son 0,6 m y el ajuste (diez) 1 m
    app.plan = Plan { cx: X0, cy: Y0, scale: 10.0 };
    app.vedit.snap_on = true;
    app.vedit.snap.edges = true;
    app
}

fn layer(app: &App) -> &VecLayer {
    app.active_vec().expect("capa activa")
}

fn parts(app: &App) -> Vec<Parts> {
    layer(app).data.features.iter().map(|f| f.parts.clone()).collect()
}

/// El área de unos anillos, medida con los índices de forma del programa (cuatro decimales).
fn area(p: &Parts) -> f64 {
    let layer = geomops::PolyLayer { features: vec![geomops::Feature { geom: geomops::multipolygon_of(p), attrs: Vec::new() }], prj: None };
    layer_area(&layer)
}

fn layer_area(layer: &geomops::PolyLayer) -> f64 {
    let r = hipso_core::shapemetrics::shape_metrics(layer);
    r.features.iter().filter_map(|f| f.attrs.iter().find(|a| a.0 == "AREA_M2")).filter_map(|a| a.1.parse::<f64>().ok()).sum()
}

fn total_area(app: &App) -> f64 {
    parts(app).iter().map(area).sum()
}

fn draw(app: &mut App, pts: &[(f64, f64)]) {
    for p in pts {
        app.digitize_click(*p);
    }
    app.digitize_finish();
}

fn issues(app: &App) -> Vec<topology::Issue> {
    topology::check(&layer(app).data, view::GeomKind::Polygon, 1e-6)
}

fn invalid_count(app: &App) -> usize {
    let layer = geomops::PolyLayer {
        features: parts(app).iter().map(|p| geomops::Feature { geom: geomops::multipolygon_of(p), attrs: Vec::new() }).collect(),
        prj: None,
    };
    geomops::invalid(&layer).len()
}


#[test]
fn ed01_a_new_parcel_snapped_to_its_neighbour_shares_its_boundary_exactly() {
    let mut app = app_with(d01(), false);
    // la parcela de la columna 3, fila 0, dibujada con el ratón a unos centímetros de los vértices
    draw(&mut app, &[(X0 + 300.2, Y0 + 0.1), (X0 + 400.0, Y0 + 0.0), (X0 + 400.0, Y0 + 100.0), (X0 + 299.9, Y0 + 100.2)]);
    let f = parts(&app);
    println!("ED-01 elementos: {}, mensajes: {:?}", f.len(), app.log);
    assert_eq!(f.len(), 7, "se añade una parcela");
    let new = &f[6][0];
    println!("ED-01 anillo nuevo: {new:?}");
    // los vértices del lindero común son los de la vecina, bit a bit
    for want in [[X0 + 300.0, Y0], [X0 + 300.0, Y0 + 100.0]] {
        assert!(new.iter().any(|p| p == &want), "falta el vértice {want:?} idéntico al de la vecina");
    }
    let found = issues(&app);
    println!("ED-01 incumplimientos de topología: {}", found.len());
    assert!(found.is_empty(), "huecos o solapes: {found:?}");
    assert!((total_area(&app) - 70_000.0).abs() < 1e-6, "área total {}", total_area(&app));
}

#[test]
fn ed02_attach_fills_a_gap_between_two_parcels_without_overlap() {
    // dos parcelas con un hueco entre ellas, que se cierra con una línea que parte de una y acaba en otra
    let mut app = app_with(vec![square(X0, Y0, 100.0, 100.0), square(X0 + 200.0, Y0, 100.0, 100.0)], false);
    app.vedit.snap_on = false;
    draw(&mut app, &[(X0 + 50.0, Y0 + 50.0), (X0 + 50.0, Y0 - 50.0), (X0 + 250.0, Y0 - 50.0), (X0 + 250.0, Y0 + 50.0)]);
    let f = parts(&app);
    println!("ED-02 elementos: {} · {:?}", f.len(), app.log);
    assert_eq!(f.len(), 3, "un polígono nuevo adosado a los dos");
    // el rectángulo [50,250]x[-50,50] menos las dos parcelas: 20 000 − 2 500 − 2 500
    let a = area(&f[2]);
    println!("ED-02 área del polígono adosado: {a}");
    assert!((a - 15_000.0).abs() < 1e-3, "{a}");
    assert!(issues(&app).iter().all(|i| !matches!(i.rule, topology::Rule::Overlap)), "solapes: {:?}", issues(&app));
}

#[test]
fn ed03_a_line_that_enters_but_does_not_leave_leaves_the_parcel_alone() {
    let mut app = app_with(d01(), false);
    app.vedit.snap_on = false;
    let before = parts(&app);
    draw(&mut app, &[(X0 + 50.0, Y0 + 50.0), (X0 + 50.0, Y0 + 150.0)]);
    let after = parts(&app);
    println!("ED-03 línea que entra y no sale: {} → {} elementos · {:?}", before.len(), after.len(), app.log);
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0], before[0], "la parcela queda intacta");
}

#[test]
fn ed03_a_line_that_crosses_twice_cuts_and_the_areas_add_up() {
    let mut app = app_with(vec![square(X0, Y0, 100.0, 100.0)], false);
    app.vedit.snap_on = false;
    // «U» que entra por arriba y sale por arriba: la parcela queda en dos
    draw(&mut app, &[(X0 + 30.0, Y0 + 150.0), (X0 + 30.0, Y0 + 50.0), (X0 + 70.0, Y0 + 50.0), (X0 + 70.0, Y0 + 150.0)]);
    let f = parts(&app);
    println!("ED-03 U: {} piezas, áreas {:?}", f.len(), f.iter().map(area).collect::<Vec<_>>());
    println!("ED-03 U vértices por pieza: {:?}", f.iter().map(|p| p[0].len()).collect::<Vec<_>>());
    assert!(f.len() >= 2);
    assert!((total_area(&app) - 10_000.0).abs() < 1e-2, "suma {}", total_area(&app));
    assert_eq!(invalid_count(&app), 0);
    // una línea en zigzag que cruza el contorno cuatro veces da tres piezas
    let mut app = app_with(vec![square(X0, Y0, 100.0, 100.0)], false);
    app.vedit.snap_on = false;
    draw(&mut app, &[(X0 + 20.0, Y0 - 50.0), (X0 + 20.0, Y0 + 150.0)]);
    app.clear_selection();
    draw(&mut app, &[(X0 + 60.0, Y0 - 50.0), (X0 + 60.0, Y0 + 150.0)]);
    let f = parts(&app);
    println!("ED-03 dos cortes: {} piezas, áreas {:?}", f.len(), f.iter().map(area).collect::<Vec<_>>());
    assert_eq!(f.len(), 3);
    assert!((total_area(&app) - 10_000.0).abs() < 1e-2);
}

#[test]
fn ed04_a_hole_cannot_be_left_with_fewer_than_three_vertices() {
    let outer = vec![[X0, Y0], [X0 + 100.0, Y0], [X0 + 100.0, Y0 + 100.0], [X0, Y0 + 100.0], [X0, Y0]];
    let hole = vec![[X0 + 40.0, Y0 + 40.0], [X0 + 40.0, Y0 + 60.0], [X0 + 50.0, Y0 + 70.0], [X0 + 60.0, Y0 + 60.0], [X0 + 60.0, Y0 + 40.0], [X0 + 40.0, Y0 + 40.0]];
    let mut app = app_with(vec![vec![outer, hole]], false);
    // se borran vértices del anillo interior hasta que la acción se impide
    for _ in 0..6 {
        app.delete_vertex((0, 1, 1));
    }
    let ring = parts(&app)[0][1].clone();
    println!("ED-04 anillo interior tras borrar: {ring:?} · {:?}", app.log);
    assert!(ring.len() >= 4, "un triángulo cerrado (4 puntos) es lo menos que queda");
    assert_eq!(parts(&app)[0].len(), 2, "el agujero sigue ahí");
    assert_eq!(invalid_count(&app), 0);
}

#[test]
fn ed05_a_bow_tie_is_invalid_and_make_valid_keeps_its_area() {
    let mut app = app_with(Vec::new(), false);
    app.vedit.snap_on = false;
    draw(&mut app, &[(X0, Y0), (X0 + 10.0, Y0 + 10.0), (X0 + 10.0, Y0), (X0, Y0 + 10.0)]);
    assert_eq!(parts(&app).len(), 1);
    println!("ED-05 inválidos: {}", invalid_count(&app));
    assert_eq!(invalid_count(&app), 1, "la pajarita es inválida");
    let layer = geomops::PolyLayer {
        features: vec![geomops::Feature { geom: geomops::multipolygon_of(&parts(&app)[0]), attrs: Vec::new() }],
        prj: None,
    };
    let fixed = geomops::make_valid(&layer).expect("make_valid").0;
    println!("ED-05 partes tras make_valid: {} · área {}", fixed.features[0].geom.0.len(), layer_area(&fixed));
    assert_eq!(fixed.features[0].geom.0.len(), 2, "dos partes");
    // dos triángulos de 25 m²
    assert!((layer_area(&fixed) - 50.0).abs() < 1e-3, "{}", layer_area(&fixed));
}

#[test]
fn ed06_merging_two_apart_parcels_makes_a_multipolygon_and_explode_gives_two_back() {
    let mut app = app_with(d01(), true);
    layer_mut(&mut app).selected = [0usize, 2].into_iter().collect();
    app.merge_selected();
    let f = parts(&app);
    println!("ED-06 tras unir: {} elementos; partes del primero: {} · {:?}", f.len(), f[0].len(), app.log);
    assert_eq!(f.len(), 5);
    assert_eq!(f[0].len(), 2, "multipolígono de dos partes");
    assert_eq!(layer(&app).data.text[0], vec!["Peñalara".to_string()], "se queda el atributo del primero");
    layer_mut(&mut app).selected = [0usize].into_iter().collect();
    app.explode_selected();
    let f = parts(&app);
    assert_eq!(f.len(), 6, "dos elementos otra vez");
    let names: Vec<&String> = layer(&app).data.text.iter().map(|r| &r[0]).collect();
    println!("ED-06 atributos tras separar: {names:?}");
    assert_eq!(layer(&app).data.text[0], layer(&app).data.text[1], "los atributos se copian al elemento nuevo");
}

fn layer_mut(app: &mut App) -> &mut VecLayer {
    app.active_vec_mut().expect("capa activa")
}

fn snapshot(app: &App) -> (Vec<Parts>, Vec<Vec<String>>) {
    (parts(app), layer(app).data.text.clone())
}

#[test]
fn ed07_fifty_edits_undo_all_redo_all_end_where_they_started() {
    let mut app = app_with(d01(), true);
    app.vedit.snap_on = false;
    let mut states = vec![snapshot(&app)];
    for step in 0..50u32 {
        let s = f64::from(step);
        match step % 5 {
            // mover un vértice
            0 => {
                let i = (step as usize / 5) % layer(&app).data.features.len();
                layer_mut(&mut app).push_undo();
                layer_mut(&mut app).set_vertex((i, 0, 2), [X0 + 150.0 + s, Y0 + 150.0]);
            }
            // insertar un vértice en un borde
            1 => app.insert_vertex_at((X0 + 50.0, Y0 + 100.0 * f64::from(step % 2))),
            // dibujar una parcela
            2 => draw(&mut app, &[(X0 + 500.0 + s, Y0), (X0 + 510.0 + s, Y0), (X0 + 510.0 + s, Y0 + 10.0)]),
            // editar una celda
            3 => {
                layer_mut(&mut app).push_undo();
                let n = layer(&app).data.text.len();
                let i = (step as usize) % n;
                layer_mut(&mut app).data.text[i][0] = format!("Castellón de la Plana {step}");
            }
            // borrar el último elemento
            _ => {
                let n = layer(&app).data.features.len();
                layer_mut(&mut app).selected = [n - 1].into_iter().collect();
                app.delete_selected();
            }
        }
        // una orden que no encuentra dónde actuar no cambia nada ni deja nada que deshacer
        if states.last() != Some(&snapshot(&app)) {
            states.push(snapshot(&app));
        }
    }
    let n = states.len() - 1;
    println!("ED-07 ediciones efectivas: {n}");
    assert!(n >= 40, "{n}");
    let end = states.last().cloned().expect("estado final");
    for k in (0..n).rev() {
        app.vec_undo(false);
        let now = snapshot(&app);
        if now != states[k] {
            println!(
                "ED-07 paso {k}: elementos {} frente a {} esperados; textos {:?} frente a {:?}",
                now.0.len(),
                states[k].0.len(),
                now.1,
                states[k].1
            );
            for (i, (a, b)) in now.0.iter().zip(&states[k].0).enumerate() {
                if a != b {
                    println!("  elemento {i} distinto: {a:?} frente a {b:?}");
                }
            }
        }
        assert_eq!(now, states[k], "al deshacer hasta el paso {k}");
    }
    assert_eq!(snapshot(&app), states[0], "todo deshecho es el estado de partida");
    for k in 1..=n {
        app.vec_undo(true);
        assert_eq!(snapshot(&app), states[k], "al rehacer hasta el paso {k}");
    }
    assert_eq!(snapshot(&app), end);
}

#[test]
fn ed19_rotating_four_quarter_turns_gives_back_the_coordinates_and_scale_multiplies_the_area() {
    let mut app = app_with(d01(), false);
    app.vedit.snap_on = false;
    let before = parts(&app);
    layer_mut(&mut app).selected = [0usize, 1].into_iter().collect();
    for _ in 0..4 {
        app.transform_selected(&editmore::TransformDlg { angle: 90.0, ..Default::default() });
    }
    let after = parts(&app);
    let worst = before
        .iter()
        .zip(&after)
        .flat_map(|(a, b)| a.iter().flatten().zip(b.iter().flatten()))
        .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
        .fold(0.0, f64::max);
    println!("ED-19 mayor diferencia tras 4 × 90°: {worst:e} m");
    assert!(worst < 1e-3, "{worst}");
    let a0 = area(&after[0]);
    app.transform_selected(&editmore::TransformDlg { scale: 2.0, ..Default::default() });
    let a1 = area(&parts(&app)[0]);
    println!("ED-19 área: {a0} → {a1}");
    assert!((a1 / a0 - 4.0).abs() < 1e-9);
}

#[test]
fn ed20_reshaping_one_side_of_a_shared_boundary_opens_a_gap_or_an_overlap() {
    let mut app = app_with(vec![square(X0, Y0, 100.0, 100.0), square(X0 + 100.0, Y0, 100.0, 100.0)], false);
    app.vedit.snap_on = false;
    layer_mut(&mut app).selected = [0usize].into_iter().collect();
    // el trazo cruza el lindero común (x = 100) dos veces y lo empuja hacia la derecha
    app.reshape_polygons(&[[X0 + 90.0, Y0 + 30.0], [X0 + 120.0, Y0 + 30.0], [X0 + 120.0, Y0 + 70.0], [X0 + 90.0, Y0 + 70.0]]);
    let found = issues(&app);
    println!("ED-20 incumplimientos tras reformar solo una: {} · {:?}", found.len(), app.log);
    assert!(!found.is_empty(), "reformar solo una parcela rompe la topología compartida");
}

#[test]
fn ed08_deleting_two_selected_rows_leaves_the_hidden_ones() {
    let mut app = app_with(d01(), true);
    app.vedit.filter = "getafe".into();
    // las filas que pasan el filtro son las de «Getafe»: la 2 y la 5
    let hits: Vec<usize> = (0..6).filter(|&i| layer(&app).data.text[i][0].to_lowercase().contains("getafe")).collect();
    assert_eq!(hits, vec![2, 5]);
    layer_mut(&mut app).selected = hits.iter().copied().collect();
    app.delete_selected();
    let left: Vec<&String> = layer(&app).data.text.iter().map(|r| &r[0]).collect();
    println!("ED-08 quedan: {left:?}");
    assert_eq!(left.len(), 4);
    assert!(left.iter().all(|t| !t.contains("Getafe")));
}

#[test]
fn ed16_leaving_the_edit_with_changes_asks_before_dropping_them() {
    let mut app = app_with(d01(), false);
    app.toggle_editing(0);
    assert!(layer(&app).editing);
    layer_mut(&mut app).push_undo();
    layer_mut(&mut app).dirty = true;
    app.toggle_editing(0);
    // al parar una edición con cambios no guardados se pide confirmación y la capa sigue en edición
    println!("ED-16 sigue en edición: {} · confirmación pendiente: {}", layer(&app).editing, app.edit_confirm.is_some());
    assert!(layer(&app).editing || app.edit_confirm.is_some());
    assert!(layer(&app).dirty, "el asterisco no se pierde");
}

// ---- casos con archivos: carga en otro sistema, codificación, guardado ----

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/bateria_sig")
}

/// Copia un shapefile (todos sus archivos de al lado) a una carpeta temporal propia de la prueba.
fn copy_shp(from: &Path, to_dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(to_dir).expect("carpeta");
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
        let src = from.with_extension(ext);
        if src.is_file() {
            std::fs::copy(&src, to_dir.join(name).with_extension(ext)).expect("copia");
        }
    }
    to_dir.join(name).with_extension("shp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hipso_bateria_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("carpeta temporal");
    d
}

fn bounds_of(app: &App, k: usize) -> [f64; 4] {
    match &app.refs[k].kind {
        RefKind::Vector(v) => v.data.bounds,
        _ => [0.0; 4],
    }
}

#[test]
fn ed09_a_layer_in_another_system_lands_in_the_same_place_and_copy_paste_keeps_it() {
    let (a, b) = (data_dir().join("datos/D01/parcelas_25830.shp"), data_dir().join("out/CRS-05/d01_25829.shp"));
    if !a.is_file() || !b.is_file() {
        println!("ED-09 SIN DATOS");
        return;
    }
    let mut app = App::default();
    app.add_vector(&a);
    app.add_vector(&b);
    assert_eq!(app.refs.len(), 2);
    let (b0, b1) = (bounds_of(&app, 0), bounds_of(&app, 1));
    println!("ED-09 extensiones: {b0:?} y {b1:?}");
    for i in 0..4 {
        assert!((b0[i] - b1[i]).abs() < 0.01, "la capa en 25829 cae a {} m", (b0[i] - b1[i]).abs());
    }
    // copiar dos parcelas de la primera y pegarlas en la segunda
    app.active = Some(0);
    layer_mut(&mut app).selected = [0usize, 1].into_iter().collect();
    app.copy_selected();
    app.active = Some(1);
    let before = layer(&app).data.features.len();
    app.paste_into_active();
    let f = parts(&app);
    assert_eq!(f.len(), before + 2);
    let worst = (0..2)
        .flat_map(|i| f[before + i][0].iter().zip(&f[i][0]))
        .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
        .fold(0.0, f64::max);
    println!("ED-09 desplazamiento de lo pegado: {worst} m");
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn ed09_a_text_that_does_not_fit_the_integer_field_is_left_empty_and_the_user_is_told() {
    use hipso_core::fieldtype::FieldType;
    let mut src = view::VectorData { points: true, ..view::VectorData::default() };
    src.add_field("N", FieldType::Text);
    src.features.push(view::Feature { parts: vec![vec![[1.0, 1.0]]] });
    src.text.push(vec!["12,5".into()]);
    src.num.push(vec![f64::NAN]);
    let mut dest = view::VectorData { points: true, ..view::VectorData::default() };
    dest.add_field("N", FieldType::Integer);
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "destino".into(),
        path: PathBuf::from("/tmp/destino.shp"),
        kind: RefKind::Vector(Box::new(VecLayer::new(dest, view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.active = Some(0);
    app.vm.clip = Some((src, view::GeomKind::Point));
    app.paste_into_active();
    let v = &layer(&app).data;
    println!("ED-09 valor pegado: {:?} · mensajes: {:?}", v.text[0][0], app.log);
    assert_ne!(v.text[0][0], "12", "nunca como 12");
    assert_eq!(v.text[0][0], "", "queda vacío");
    assert!(
        app.log.last().is_some_and(|m| m.contains("vacío") || m.contains("no encaj")),
        "avisa de que un valor no cabe: {:?}",
        app.log.last()
    );
}

#[test]
fn ed10_pasting_polygons_into_a_line_layer_is_refused_with_a_message() {
    let mut app = app_with(d01(), false);
    layer_mut(&mut app).selected = [0usize].into_iter().collect();
    app.copy_selected();
    let mut lines = view::VectorData::default();
    lines.features.push(view::Feature { parts: vec![vec![[0.0, 0.0], [1.0, 1.0]]] });
    lines.text.push(Vec::new());
    lines.num.push(Vec::new());
    app.refs.push(RefLayer {
        name: "caminos".into(),
        path: PathBuf::from("/tmp/caminos.shp"),
        kind: RefKind::Vector(Box::new(VecLayer::new(lines, view::GeomKind::Line))),
        visible: true,
        opacity: 1.0,
    });
    app.active = Some(1);
    app.paste_into_active();
    println!("ED-10 mensaje: {:?}", app.log.last());
    assert_eq!(layer(&app).data.features.len(), 1, "no se pega nada");
    assert!(app.log.last().is_some_and(|m| m.contains("mismo tipo")));
}

#[test]
fn ed11_dbf_without_cpg_in_cp1252_and_utf8_reads_without_mojibake_and_saves_with_its_cpg() {
    let dir = temp_dir("ed11");
    for (src, tag) in [("datos/D06/parcelas_cp1252.shp", "cp1252"), ("datos/D07/parcelas_utf8.shp", "utf8")] {
        let from = data_dir().join(src);
        if !from.is_file() {
            println!("ED-11 SIN DATOS");
            return;
        }
        let p = copy_shp(&from, &dir.join(tag), tag);
        let mut app = App::default();
        app.add_vector(&p);
        let texts: Vec<String> = layer(&app).data.text.iter().map(|r| r[layer(&app).data.fields.iter().position(|f| f == "MUNICIPIO").unwrap_or(1)].clone()).collect();
        println!("ED-11 {tag}: {texts:?}");
        assert!(texts.iter().any(|t| t == "Peñalara") && texts.iter().any(|t| t == "Alcalá de Henares"), "{tag}: {texts:?}");
        // se edita una celda y se guarda como shapefile y como GeoPackage
        let col = layer(&app).data.fields.iter().position(|f| f == "MUNICIPIO").expect("campo");
        layer_mut(&mut app).push_undo();
        layer_mut(&mut app).data.set_value(0, col, "Castellón de la Plana").expect("valor");
        for out in [dir.join(format!("{tag}_salida.shp")), dir.join(format!("{tag}_salida.gpkg"))] {
            app.refs[0].path = out.clone();
            app.save_layer(0, false);
            let back = if out.extension().is_some_and(|e| e == "gpkg") {
                hipso_core::gpkg::read_vector(&out, None).expect("lee el GeoPackage")
            } else {
                view::read_vector(&out).expect("lee el shapefile")
            };
            let c = back.fields.iter().position(|f| f == "MUNICIPIO").expect("campo");
            println!("ED-11 {tag} → {}: {:?}", out.display(), back.text.iter().map(|r| r[c].clone()).collect::<Vec<_>>());
            assert_eq!(back.text[0][c], "Castellón de la Plana");
            assert!(back.text.iter().any(|r| r[c] == "Peñalara"));
            if out.extension().is_some_and(|e| e == "shp") {
                let cpg = std::fs::read_to_string(out.with_extension("cpg")).unwrap_or_default();
                assert!(cpg.to_uppercase().contains("UTF"), "el shapefile guardado lleva su .cpg: {cpg:?}");
            }
        }
    }
}

fn plain_layer(path: &Path, fields: &[(&str, hipso_core::fieldtype::FieldType)], rows: usize) -> App {
    let mut data = view::VectorData { points: true, ..view::VectorData::default() };
    for (n, t) in fields {
        data.add_field(n, *t);
    }
    for i in 0..rows {
        data.features.push(view::Feature { parts: vec![vec![[X0 + i as f64, Y0]]] });
        data.text.push(vec![String::new(); fields.len()]);
        data.num.push(vec![f64::NAN; fields.len()]);
    }
    let mut app = App::default();
    app.refs.push(RefLayer {
        name: "datos".into(),
        path: path.to_path_buf(),
        kind: RefKind::Vector(Box::new(VecLayer::new(data, view::GeomKind::Point))),
        visible: true,
        opacity: 1.0,
    });
    app.active = Some(0);
    app
}

#[test]
fn ed12_long_field_names_are_truncated_to_distinct_names_and_the_user_is_told() {
    use hipso_core::fieldtype::FieldType;
    let dir = temp_dir("ed12");
    let out = dir.join("largos.shp");
    let mut app = plain_layer(
        &out,
        &[("Superficie_hectareas", FieldType::Real), ("Superficie_ha", FieldType::Real), ("Superficie_m2", FieldType::Real), ("Superficie_hectareas2", FieldType::Real)],
        1,
    );
    layer_mut(&mut app).dirty = true;
    app.save_layer(0, false);
    let back = view::read_vector(&out).expect("lee");
    println!("ED-12 campos guardados: {:?} · mensajes: {:?}", back.fields, app.log);
    let mut sorted = back.fields.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "cuatro campos distintos: {:?}", back.fields);
    assert!(back.fields.iter().all(|f| f.chars().count() <= 10));
    assert!(app.log.iter().any(|m| m.contains("recort") || m.contains("trunc") || m.contains("10 caracteres")), "avisa del recorte: {:?}", app.log);
}

#[test]
fn ed13_a_number_that_does_not_fit_the_dbf_field_is_never_saved_as_asterisks_or_truncated() {
    use hipso_core::fieldtype::FieldType;
    let dir = temp_dir("ed13");
    let out = dir.join("grande.shp");
    let mut app = plain_layer(&out, &[("VAL", FieldType::Real)], 2);
    layer_mut(&mut app).data.set_value(0, 0, "1e12").expect("valor");
    layer_mut(&mut app).data.set_value(1, 0, "12.34").expect("valor");
    layer_mut(&mut app).dirty = true;
    app.save_layer(0, false);
    let back = view::read_vector(&out).expect("lee");
    println!("ED-13 valores guardados: {:?} · mensajes: {:?}", back.text, app.log);
    let first = back.text[0][0].trim().to_string();
    assert!(!first.contains('*'), "asteriscos: {first:?}");
    let parsed: f64 = first.replace(',', ".").parse().unwrap_or(f64::NAN);
    assert!((parsed - 1e12).abs() < 1.0 || app.log.iter().any(|m| m.contains("no cabe")), "valor guardado {first:?}");
}

#[test]
fn ed15_deleting_everything_and_saving_leaves_an_empty_layer_with_its_schema_and_system() {
    let from = data_dir().join("datos/D01/parcelas_25830.shp");
    if !from.is_file() {
        println!("ED-15 SIN DATOS");
        return;
    }
    let dir = temp_dir("ed15");
    let p = copy_shp(&from, &dir, "vaciar");
    let mut app = App::default();
    app.add_vector(&p);
    let fields = layer(&app).data.fields.clone();
    layer_mut(&mut app).selected = (0..6).collect();
    app.delete_selected();
    assert_eq!(layer(&app).data.features.len(), 0);
    app.save_layer(0, false);
    println!("ED-15 archivos: {:?}", std::fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
    let back = view::read_vector(&p).expect("la capa vacía vuelve a abrir");
    assert_eq!(back.features.len(), 0);
    assert_eq!(back.fields, fields, "conserva su esquema");
    assert_eq!(hipso_core::crs::epsg_of(&p), Some(25830), "conserva su sistema");
    let mut again = App::default();
    again.add_vector(&p);
    assert_eq!(again.refs.len(), 1);
}

#[test]
fn ed17_a_text_column_with_a_thousands_separator_cannot_become_integer() {
    use hipso_core::fieldtype::FieldType;
    let ty = FieldType::Integer;
    assert!(ty.parse("7").is_ok() && ty.parse("").is_ok());
    let bad = ty.parse("1.234,5");
    println!("ED-17 «1.234,5» a entero: {bad:?}");
    assert!(bad.is_err());
}

#[test]
fn ed18_renaming_to_an_existing_or_an_empty_name_is_refused() {
    use hipso_core::fieldtype::FieldType;
    let mut d = view::VectorData::default();
    d.add_field("A", FieldType::Text);
    d.add_field("B", FieldType::Text);
    assert!(d.rename_field(0, "b").is_err());
    assert!(d.rename_field(0, "   ").is_err());
    assert!(d.rename_field(0, "C").is_ok());
}

#[test]
fn ed14_moving_a_vertex_of_a_3d_line_keeps_its_height_when_saved() {
    let dir = temp_dir("ed14");
    let path = dir.join("cad_z.shp");
    // una línea con alturas de CAD, escrita como PolyLineZ
    let mut data = view::VectorData::default();
    data.features.push(view::Feature { parts: vec![vec![[X0, Y0 + 300.0], [X0 + 100.0, Y0 + 300.0], [X0 + 200.0, Y0 + 300.0]]] });
    data.text.push(Vec::new());
    data.num.push(Vec::new());
    let heights = |x: f64, _y: f64| 120.0 + (x - X0) / 100.0;
    hipso_core::vector::write_layer_z(&path, &data, view::GeomKind::Line, None, Some(&heights)).expect("escribe el 3D");
    assert!(hipso_core::vector::read_drawing(&path).expect("lee").has_z);
    let mut app = App::default();
    app.add_vector(&path);
    app.active = Some(0);
    layer_mut(&mut app).push_undo();
    layer_mut(&mut app).set_vertex((0, 0, 1), [X0 + 100.0, Y0 + 305.0]);
    layer_mut(&mut app).dirty = true;
    app.save_layer(0, false);
    let drawing = hipso_core::vector::read_drawing(&path).expect("lee lo guardado");
    println!("ED-14 has_z tras guardar: {} · {:?}", drawing.has_z, drawing.lines.first().map(|l| l.0.clone()));
    assert!(drawing.has_z, "la capa guardada sigue siendo 3D");
    let z = drawing.lines[0].0[1][2];
    assert!(z.is_finite() && (z - 121.0).abs() < 1e-6, "la altura del vértice movido: {z}");
}

#[test]
fn ed21_two_layers_with_the_same_name_stay_apart_and_the_edit_goes_to_the_active_one() {
    let from = data_dir().join("datos/D01/parcelas_25830.shp");
    if !from.is_file() {
        println!("ED-21 SIN DATOS");
        return;
    }
    let dir = temp_dir("ed21");
    let (a, b) = (copy_shp(&from, &dir.join("a"), "parcelas"), copy_shp(&from, &dir.join("b"), "parcelas"));
    let mut app = App::default();
    app.add_vector(&a);
    app.add_vector(&b);
    println!("ED-21 capas: {:?}", app.refs.iter().map(|r| (r.name.clone(), r.path.clone())).collect::<Vec<_>>());
    assert_eq!(app.refs.len(), 2, "las dos capas siguen abiertas");
    assert_ne!(app.refs[0].path, app.refs[1].path);
    app.active = Some(0);
    app.vedit.snap_on = false;
    app.nav = Nav::Digitize;
    app.vm.shape = vecmore::DrawShape::Free;
    draw(&mut app, &[(X0 + 900.0, Y0), (X0 + 910.0, Y0), (X0 + 910.0, Y0 + 10.0)]);
    let counts: Vec<usize> = app.refs.iter().map(|r| if let RefKind::Vector(v) = &r.kind { v.data.features.len() } else { 0 }).collect();
    assert_eq!(counts, vec![7, 6], "la edición va solo a la capa activa");
}

//! Qué debe pasar al pulsar cada botón.

use super::*;
use crate::vector_ui::Op as VectorOp;

type Press<'a> = &'a mut dyn FnMut(&mut Ui) -> Result<(), String>;

fn need(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("no se cumple: {what}"))
    }
}

fn layer(ui: &Ui, name: &str) -> usize {
    ui.app
        .refs
        .iter()
        .position(|r| {
            r.path
                .file_name()
                .is_some_and(|n| n.to_string_lossy() == name)
        })
        .unwrap_or_else(|| panic!("falta la capa {name}"))
}

fn activate(ui: &mut Ui, name: &str) {
    let k = layer(ui, name);
    ui.app.active = Some(k);
    ui.app.sel_layer = Some(k);
    ui.settle();
}

fn flow_nodes(ui: &Ui) -> usize {
    ui.app.flow.model.nodes.len()
}

fn flow_example(ui: &mut Ui) {
    let ctx = ui.ctx.clone();
    ui.app.act(&ctx, Action::FlowExample(0));
    ui.settle();
}

/// Un proceso abierto deja a la vista su ventana con el botón de ejecutar.
fn window_drawn(ui: &mut Ui) -> Result<(), String> {
    let found = ui.run_button().is_some();
    if !found {
        ui.dump();
    }
    need(
        found,
        "la ventana del proceso se dibuja con su botón de ejecutar",
    )
}

/// Prepara lo que la orden necesita, la pulsa con `press` y comprueba su efecto. El `match` no
/// tiene rama comodín a propósito: una orden nueva sin comprobación no compila.
fn check_action(ui: &mut Ui, s: &Scene, a: Action, press: Press) -> Result<(), String> {
    ui.settle();
    match a {
        Action::ToggleAssistant => {
            let was = ui.app.ai.open;
            press(ui)?;
            need(ui.app.ai.open != was, "el asistente se abre o se cierra")
        }
        Action::Open => {
            let (n, q) = (ui.app.clouds.len(), asked());
            answer(&[&s.cloud2()]);
            press(ui)?;
            ui.wait()?;
            need(asked() > q, "se pide un archivo")?;
            need(ui.app.clouds.len() == n + 1, "la nube elegida se añade")
        }
        Action::CloseAll => {
            press(ui)?;
            need(
                ui.app.clouds.is_empty() && ui.app.refs.is_empty() && ui.app.store.is_none(),
                "no queda nada abierto",
            )
        }
        Action::SaveShot => {
            let out = s.out().join("vista.png");
            answer(&[&out]);
            press(ui)?;
            need(
                ui.app.view_shot.is_some() || out.is_file(),
                "queda pedida la imagen de la vista",
            )
        }
        Action::Bookmark(i) => {
            let goal = hipso_core::view::Plan { cx: 1234.0, cy: 5678.0, scale: 0.5 };
            ui.app.bookmarks.clear();
            for _ in 0..=i {
                ui.app.bookmarks.push(crate::compare::Bookmark { name: format!("m{i}"), plan: goal });
            }
            press(ui)?;
            need(ui.app.plan == goal, "la vista va al marcador")
        }
        Action::ZoomFull => {
            ui.app.plan.scale *= 4.0;
            let zoomed = ui.app.plan.scale;
            press(ui)?;
            need(ui.app.plan.scale != zoomed, "la planta se reencuadra")
        }
        Action::ZoomPrev => {
            let p = ui.app.plan;
            let mut q = p;
            q.scale *= 3.0;
            ui.app.zoom_to(q);
            ui.settle();
            press(ui)?;
            need(
                (ui.app.plan.scale - p.scale).abs() < 1e-9,
                "vuelve la escala anterior",
            )
        }
        Action::ZoomNext => {
            let mut q = ui.app.plan;
            q.scale *= 3.0;
            ui.app.zoom_to(q);
            ui.app.zoom_back();
            ui.settle();
            press(ui)?;
            need(
                (ui.app.plan.scale - q.scale).abs() < 1e-9,
                "vuelve la escala de adelante",
            )
        }
        Action::GotoCoords => {
            press(ui)?;
            need(ui.app.crd.goto.is_some(), "se abre «Ir a coordenadas»")
        }
        Action::ZoomSel => {
            let n = ui.app.store.as_ref().map_or(0, |s| s.len());
            if let Some(st) = ui.app.store.as_mut() {
                let st = Arc::make_mut(st);
                st.selected = vec![false; n];
                st.selected.iter_mut().take(50).for_each(|v| *v = true);
            }
            let before = ui.app.plan.scale;
            press(ui)?;
            need(
                ui.app.plan.scale != before,
                "la planta se acerca a la selección",
            )
        }
        Action::ZoomLayer => {
            activate(ui, "arboles.shp");
            let before = ui.app.plan.scale;
            press(ui)?;
            need(ui.app.plan.scale != before, "la planta se acerca a la capa")
        }
        Action::Undo | Action::Redo => {
            activate(ui, "rodales.shp");
            let n = vec_len(ui, "rodales.shp");
            let k = layer(ui, "rodales.shp");
            let ctx = ui.ctx.clone();
            ui.app.nav = Nav::VecSelect;
            if let RefKind::Vector(v) = &mut ui.app.refs[k].kind {
                v.selected = std::iter::once(0).collect();
            }
            ui.app.delete_selected();
            need(
                vec_len(ui, "rodales.shp") == n - 1,
                "se borra el elemento de partida",
            )?;
            if a == Action::Redo {
                ui.app.act(&ctx, Action::Undo);
            }
            ui.settle();
            press(ui)?;
            let want = if a == Action::Undo { n } else { n - 1 };
            need(
                vec_len(ui, "rodales.shp") == want,
                "deshacer y rehacer cambian la capa",
            )
        }
        Action::ShowSide(side) => {
            ui.app.side = if side == Side::Info {
                Side::Layers
            } else {
                Side::Info
            };
            press(ui)?;
            need(ui.app.side == side, "se muestra la pestaña del panel")
        }
        Action::SaveProject | Action::SaveProjectAs => {
            let out = s.out().join(format!("p.{}", project::EXT));
            answer(&[&out]);
            press(ui)?;
            need(out.is_file(), "se escribe el proyecto")?;
            need(
                ui.app.project_file.as_deref() == Some(out.as_path()),
                "queda como proyecto abierto",
            )
        }
        Action::OpenProject => {
            let out = s.out().join(format!("p.{}", project::EXT));
            answer(&[&out]);
            ui.app.save_project(true);
            let (nc, nr) = (ui.app.clouds.len(), ui.app.refs.len());
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, Action::CloseAll);
            ui.app.project_file = None;
            ui.settle();
            answer(&[&out]);
            press(ui)?;
            ui.wait()?;
            need(
                ui.app.clouds.len() == nc && ui.app.refs.len() == nr,
                "vuelven las nubes y las capas del proyecto",
            )
        }
        Action::Relink3d => {
            ui.app.orbit.target = [0.0; 3];
            press(ui)?;
            need(
                ui.app.orbit.target != [0.0; 3],
                "la cámara 3D vuelve a la zona de la planta",
            )
        }
        Action::Nav(n) => {
            ui.app.nav = if n == Nav::Zoom { Nav::Pan } else { Nav::Zoom };
            ui.settle();
            press(ui)?;
            if editing::is_line(n) {
                need(
                    ui.app.pending_nav == Some(n) && ui.app.nav == Nav::Profile,
                    "pide antes la caja del perfil",
                )
            } else {
                need(ui.app.nav == n, "queda activa la herramienta")
            }
        }
        Action::Tool(t) => {
            press(ui)?;
            need(ui.app.tools.open == Some(t), "se abre la ventana")?;
            need(ui.has(t.title()), "la ventana lleva su título")?;
            window_drawn(ui)
        }
        Action::Shortcuts | Action::Settings | Action::About | Action::Manual => {
            press(ui)?;
            let page = match a {
                Action::Shortcuts => backstage::Page::Shortcuts,
                Action::Settings => backstage::Page::Settings,
                Action::About => backstage::Page::About,
                _ => backstage::Page::Manual,
            };
            need(
                ui.app.backstage && ui.app.backstage_page == page,
                "se abre la página",
            )
        }
        Action::Flows => {
            ui.app.tab = 0;
            press(ui)?;
            need(ui.app.tab == FLOWS_TAB, "se pasa a la pestaña de flujos")
        }
        Action::CliTool(k) => {
            press(ui)?;
            need(
                ui.app.cli.open.contains(&usize::from(k)),
                "se abre la ventana",
            )?;
            window_drawn(ui)
        }
        Action::FlowNew => {
            flow_example(ui);
            need(flow_nodes(ui) > 0, "el ejemplo tiene nodos")?;
            press(ui)?;
            need(flow_nodes(ui) == 0, "el flujo queda vacío")
        }
        Action::FlowExample(_) => {
            press(ui)?;
            need(flow_nodes(ui) > 0, "se cargan los nodos del ejemplo")
        }
        Action::FlowOpen => {
            flow_example(ui);
            let (n, out) = (flow_nodes(ui), s.out().join("f.model.json"));
            std::fs::write(&out, ui.app.flow.model.to_json()).map_err(|e| e.to_string())?;
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, Action::FlowNew);
            ui.settle();
            answer(&[&out]);
            press(ui)?;
            need(flow_nodes(ui) == n, "se abre el flujo guardado")
        }
        Action::FlowSave | Action::FlowSaveAs => {
            flow_example(ui);
            let out = s.out().join("f.model.json");
            answer(&[&out]);
            press(ui)?;
            need(out.is_file(), "se escribe el flujo")
        }
        Action::FlowRun => {
            flow_example(ui);
            press(ui)?;
            // sin las entradas elegidas no arranca y dice por qué
            need(
                ui.app.flow_running() || !ui.app.flow.status.is_empty() || ui.app.notice.is_some(),
                "arranca o dice por qué no",
            )
        }
        Action::FlowCancel => {
            press(ui)?;
            need(!ui.app.flow_running(), "no queda nada en marcha")
        }
        Action::FlowUndo | Action::FlowRedo => {
            // el flujo arranca con el borrador de la sesión anterior, no siempre vacío
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, Action::FlowNew);
            ui.settle();
            ui.app.flow.forget_history();
            flow_example(ui);
            let n = flow_nodes(ui);
            if a == Action::FlowRedo {
                ui.app.act(&ctx, Action::FlowUndo);
                ui.settle();
            }
            press(ui)?;
            let want = if a == Action::FlowUndo { 0 } else { n };
            need(
                flow_nodes(ui) == want,
                &format!(
                    "el flujo vuelve atrás o adelante: {} nodos, se esperaban {want}; antes {n}",
                    flow_nodes(ui)
                ),
            )
        }
        Action::FlowDelete | Action::FlowDuplicate => {
            flow_example(ui);
            let n = flow_nodes(ui);
            let id = ui.app.flow.model.nodes[0].id.clone();
            ui.app.flow.selected = std::iter::once(id).collect();
            press(ui)?;
            if a == Action::FlowDelete {
                need(flow_nodes(ui) == n - 1, "se quita el nodo elegido")
            } else {
                need(flow_nodes(ui) == n + 1, "se duplica el nodo elegido")
            }
        }
        Action::FlowArrange | Action::FlowFit => {
            flow_example(ui);
            let n = flow_nodes(ui);
            press(ui)?;
            need(flow_nodes(ui) == n, "no cambia el número de nodos")
        }
        Action::Info => {
            ui.app.side = Side::Layers;
            press(ui)?;
            ui.wait()?;
            need(
                ui.app.side == Side::Info && !ui.app.info_text.is_empty(),
                "sale el informe de la nube",
            )
        }
        Action::Color(c) => {
            ui.app.style.color_by = if c == ColorBy::Elevation {
                ColorBy::Class
            } else {
                ColorBy::Elevation
            };
            press(ui)?;
            need(ui.app.style.color_by == c, "cambia el color de la nube")
        }
        Action::PointSize(d) => {
            let before = ui.app.style.dot_scale;
            press(ui)?;
            need(
                (ui.app.style.dot_scale > before) == (d > 0) && ui.app.style.dot_scale != before,
                "cambia el tamaño del punto",
            )
        }
        Action::ProfileSize(d) => {
            ui.app.style.profile_size = 4;
            press(ui)?;
            need(
                ui.app.style.profile_size as i32 == 4 + d.signum(),
                "cambia el tamaño en el perfil",
            )
        }
        Action::ToggleTin
        | Action::ToggleContours
        | Action::ToggleLog
        | Action::ToggleCharts
        | Action::Classes
        | Action::ToggleSnap => {
            let read = |ui: &Ui| match a {
                Action::ToggleTin => ui.app.tin_on,
                Action::ToggleContours => ui.app.contours_on,
                Action::ToggleLog => ui.app.show_log,
                Action::ToggleCharts => ui.app.ch.open,
                Action::Classes => ui.app.show_classes,
                _ => ui.app.vedit.snap_on,
            };
            let was = read(ui);
            press(ui)?;
            need(read(ui) != was, "se activa o desactiva")
        }
        Action::ToggleSplat => {
            let q = asked();
            press(ui)?;
            need(
                asked() > q || ui.app.splat_win.is_some(),
                "pide una escena o abre el visor",
            )
        }
        Action::WebServices => {
            press(ui)?;
            need(ui.app.webdlg.open, "se abre la ventana de servicios web")
        }
        Action::ViewCrs => {
            press(ui)?;
            need(
                ui.app.view_crs.open,
                "se abre la ventana del sistema del mapa",
            )
        }
        Action::DrawShape(k) => {
            activate(ui, "rodales.shp");
            press(ui)?;
            let want = [
                vecmore::DrawShape::Free,
                vecmore::DrawShape::Rectangle,
                vecmore::DrawShape::RotatedRectangle,
                vecmore::DrawShape::Circle,
            ][usize::from(k.min(3))];
            need(
                ui.app.vm.shape == want && ui.app.nav == Nav::Digitize,
                "se dibuja con esa forma",
            )
        }
        Action::Sql(k) => {
            press(ui)?;
            let want = [
                sqlwin::Tab::Sql,
                sqlwin::Tab::Stats,
                sqlwin::Tab::Pivot,
                sqlwin::Tab::Links,
            ][usize::from(k.min(3))];
            need(
                ui.app.sqlwin.open && ui.app.sqlwin.tab == want,
                "se abre la consulta en su pestaña",
            )
        }
        Action::ToggleBasemap => {
            let ctx = ui.ctx.clone();
            // sin nada abierto no hay dónde colocar las teselas y no se descarga nada
            ui.app.act(&ctx, Action::CloseAll);
            ui.settle();
            press(ui)?;
            need(
                ui.app.basemap.as_ref().is_some_and(|b| b.on),
                "se enciende el mapa base",
            )
        }
        Action::LoadRaster | Action::LoadVector => {
            let n = ui.app.refs.len();
            let f = if a == Action::LoadRaster {
                s.chm()
            } else {
                s.polys2()
            };
            answer(&[&f]);
            press(ui)?;
            ui.wait()?;
            need(ui.app.refs.len() == n + 1, "se añade la capa")
        }
        Action::NewLayer => {
            press(ui)?;
            need(
                ui.app.new_layer.is_some(),
                "se abre el diálogo de capa nueva",
            )
        }
        Action::SaveLayer => {
            activate(ui, "rodales.shp");
            let k = layer(ui, "rodales.shp");
            if let RefKind::Vector(v) = &mut ui.app.refs[k].kind {
                v.data.text[0][0] = "cambiado".into();
                v.dirty = true;
            }
            press(ui)?;
            let d = view::read_vector(&s.polys()).map_err(|e| e.to_string())?;
            need(
                d.text[0][0] == "cambiado",
                "la capa se escribe en su archivo",
            )
        }
        Action::LayerTable => {
            activate(ui, "rodales.shp");
            ui.app.table_layer = None;
            press(ui)?;
            need(
                ui.app.table_layer.is_some() && ui.has("nombre"),
                "se ve la tabla con sus campos",
            )
        }
        Action::ImageTool(0) => {
            press(ui)?;
            // la escena no tiene imágenes: debe decirlo
            need(
                ui.app.log.iter().any(|l| l.contains("No hay imágenes")),
                "avisa de que faltan imágenes",
            )
        }
        Action::ImageTool(_) => {
            press(ui)?;
            need(ui.app.rs.open, "se abren los índices")
        }
        Action::RasterTool(k) => {
            press(ui)?;
            need(ui.app.rt.open == Some(k), "se abre la ventana")?;
            window_drawn(ui)
        }
        Action::Terrain
        | Action::TerrainProduct(_)
        | Action::Ponds
        | Action::Piles
        | Action::Flood
        | Action::Lines
        | Action::Route
        | Action::CutFill
        | Action::Obia
        | Action::Align
        | Action::Reproject
        | Action::RasterOp(_)
        | Action::VectorOp(_)
        | Action::Change
        | Action::Model
        | Action::ModelCompare
        | Action::Corridor => {
            press(ui)?;
            need(process_open(ui, a), "se abre la ventana")?;
            if matches!(a, Action::VectorOp(k) if VectorOp::ALL[usize::from(k)] == VectorOp::Validate)
            {
                return Ok(());
            }
            window_drawn(ui)
        }
        Action::ClearMarks => {
            ui.app.measure.push([1.0, 2.0, 3.0]);
            ui.app.nav = Nav::Measure;
            ui.app.profile = Some(ProfileBox {
                a: [0.0, 0.0],
                b: [1.0, 0.0],
                width: 1.0,
            });
            press(ui)?;
            need(
                ui.app.measure.is_empty() && ui.app.profile.is_none(),
                "se borran medidas y perfil",
            )
        }
        Action::ToggleTheme => {
            let was = ui.app.dark;
            press(ui)?;
            need(ui.app.dark != was, "cambia el tema")
        }
        Action::NorthUp => {
            ui.app.orbit.yaw = 1.0;
            press(ui)?;
            need(ui.app.orbit.yaw == 0.0, "la cámara mira al norte")
        }
        Action::Layout(k) => {
            let want = [
                Layout::Plan,
                Layout::PlanProfile,
                Layout::View3d,
                Layout::All,
            ][usize::from(k.min(3))];
            ui.app.layout = if want == Layout::Plan {
                Layout::All
            } else {
                Layout::Plan
            };
            ui.settle();
            press(ui)?;
            need(ui.app.layout == want, "cambian las ventanas")
        }
    }
}

fn process_open(ui: &Ui, a: Action) -> bool {
    let p = &ui.app;
    match a {
        Action::Terrain => p.tt[0].open,
        Action::TerrainProduct(k) => p.tt[usize::from(k)].open,
        Action::Ponds => p.pt.open,
        Action::Piles => p.pl.open,
        Action::Flood => p.fl.open,
        Action::Lines => p.ln.open,
        Action::Route => p.rt_route.open,
        Action::CutFill => p.cf.open,
        Action::Obia => p.ot.open,
        Action::Align => p.at.open,
        Action::Reproject => p.rp.open,
        Action::RasterOp(k) => p.ro[usize::from(k)].open,
        Action::VectorOp(k) => p.vt[usize::from(k)].open,
        Action::Change => p.ct.open,
        Action::Model => p.mo.open && !p.mo.compare,
        Action::ModelCompare => p.mo.open && p.mo.compare,
        Action::Corridor => p.co.open,
        _ => false,
    }
}

fn vec_len(ui: &Ui, name: &str) -> usize {
    match &ui.app.refs[layer(ui, name)].kind {
        RefKind::Vector(v) => v.data.features.len(),
        _ => 0,
    }
}

fn scene_ui(name: &str) -> (Ui, Scene) {
    let s = Scene::new(name);
    let mut ui = Ui::new();
    ui.load_scene(&s);
    (ui, s)
}

// ------------------------------------------------------------------------------- cinta

#[derive(Clone, Copy)]
enum Place {
    Big,
    Menu(&'static str),
    Small,
}

type Groups = fn(&App) -> Vec<ribbon::Group<Action>>;

const TABS: [(usize, &str, Groups); 1] = [(FLOWS_TAB, "Flujos", App::flow_groups)];

/// Las órdenes de una pestaña: grupo, dónde está el botón, rótulo y orden.
fn commands_of(
    groups: &[ribbon::Group<Action>],
) -> Vec<(&'static str, Place, &'static str, Action)> {
    let mut out = Vec::new();
    for g in groups {
        out.extend(
            g.big
                .iter()
                .map(|i| (g.caption, Place::Big, i.label, i.action)),
        );
        for m in &g.menus {
            out.extend(
                m.items
                    .iter()
                    .map(|i| (g.caption, Place::Menu(m.label), i.label, i.action)),
            );
        }
        out.extend(
            g.columns
                .iter()
                .flatten()
                .map(|i| (g.caption, Place::Small, i.label, i.action)),
        );
    }
    out
}

fn press_group_button(ui: &mut Ui, place: Place, label: &str) -> Result<(), String> {
    match place {
        Place::Big | Place::Small => ui.press_ribbon(label),
        Place::Menu(menu) => {
            ui.press_ribbon(&format!("{menu} ▾"))?;
            let item = label.replace('\n', " ");
            let r = ui.find(&item, |r| r.min.y > 100.0).ok_or_else(|| {
                format!("el menú «{}» no muestra «{item}»", menu.replace('\n', " "))
            })?;
            ui.click_at(r.center());
            Ok(())
        }
    }
}

/// Todas las órdenes de las pestañas de herramientas, pulsadas en la cinta.
#[test]
#[ignore]
fn ribbon_tool_tabs() {
    let mut report = Report::new("1_cinta_herramientas");
    for (tab, tab_name, groups) in TABS {
        for (caption, place, label, action) in commands_of(&groups(&App::default())) {
            let name = format!("{tab_name} › {caption} › {}", label.replace('\n', " "));
            report.case(&name, || {
                let (mut ui, s) = scene_ui("cinta");
                // flujos no tiene escena en el mapa: los botones están en su propia pestaña
                ui.app.tab = tab;
                ui.settle();
                check_action(&mut ui, &s, action, &mut |ui| {
                    ui.app.tab = tab;
                    ui.settle();
                    press_group_button(ui, place, label)
                })
            });
        }
    }
    report.finish();
}

/// Lo mismo en una ventana estrecha: los grupos plegados dejan cada orden a dos clics.
#[test]
#[ignore]
fn ribbon_folded_groups() {
    let mut report = Report::new("2_cinta_plegada");
    for (tab, tab_name, _) in TABS {
        let mut ui = Ui::new();
        ui.size = Vec2::new(420.0, 1700.0);
        ui.app.tab = tab;
        ui.settle();
        let groups = (TABS.iter().find(|t| t.0 == tab).map(|t| t.2).unwrap())(&ui.app);
        for g in &groups {
            let caption = g.caption;
            let items: Vec<(String, Action)> = g
                .big
                .iter()
                .chain(g.menus.iter().flat_map(|m| m.items.iter()))
                .chain(g.columns.iter().flatten())
                .map(|i| (i.label.replace('\n', " "), i.action))
                .collect();
            report.case(&format!("{tab_name} › {caption} plegado"), || {
                let fold = format!("{caption} ▾");
                let Some(r) = ui.find(&fold, |_| true) else {
                    // un grupo que no gana sitio al plegarse se queda entero
                    return Ok(());
                };
                ui.click_at(r.center());
                let missing: Vec<&str> = items
                    .iter()
                    .filter(|(l, _)| ui.find(l, |_| true).is_none())
                    .map(|(l, _)| l.as_str())
                    .collect();
                ui.step(vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                ui.settle();
                need(
                    missing.is_empty(),
                    &format!("el menú tiene todas sus órdenes; faltan {missing:?}"),
                )
            });
        }
    }
    report.finish();
}

/// Cada herramienta de LiDAR, vectorial y ráster, pulsada en el panel de geoprocesamiento después de
/// buscarla por su nombre.
#[test]
#[ignore]
fn geo_panel_tools() {
    let mut report = Report::new("1b_panel_de_herramientas");
    for e in App::default().tool_entries() {
        let name = format!("{} › {} › {}", e.family, e.group, e.label);
        report.case(&name, || {
            let (mut ui, s) = scene_ui("panel_herramientas");
            check_action(&mut ui, &s, e.action, &mut |ui| {
                ui.app.geo.open = true;
                ui.app.geo.query = e.label.clone();
                ui.settle();
                let r = ui
                    .texts
                    .iter()
                    .rev()
                    .find(|(t, r)| t.starts_with(&format!("{}   · ", e.label)) && r.min.x > 900.0 && r.min.y > 180.0)
                    .map(|(_, r)| *r)
                    .ok_or("el panel no muestra la herramienta al buscarla")?;
                ui.click_at(r.center());
                Ok(())
            })
        });
    }
    report.finish();
}

/// Las órdenes de las pestañas Mapa y Ver, que no salen de una lista de datos.
#[test]
#[ignore]
fn ribbon_file_and_view_tabs() {
    let mut report = Report::new("3_cinta_archivo_vista");
    let file: [(&str, Action); 8] = [
        ("Sistema\ndel mapa", Action::ViewCrs),
        ("Añadir nubes\ny capas", Action::Open),
        ("Nueva\ncapa", Action::NewLayer),
        ("Servicio\nweb", Action::WebServices),
        ("Cerrar todo", Action::CloseAll),
        ("EDA", Action::ToggleCharts),
        ("Asistente\nIA", Action::ToggleAssistant),
        ("Registro", Action::ToggleLog),
    ];
    let view: [(&str, Action); 15] = [
        ("Desplazar", Action::Nav(Nav::Pan)),
        ("Zoom", Action::Nav(Nav::Zoom)),
        ("Consultar", Action::Nav(Nav::Query)),
        ("Limpiar marcas", Action::ClearMarks),
        ("Extensión completa", Action::ZoomFull),
        ("Zoom a la capa", Action::ZoomLayer),
        ("Zoom a la selección", Action::ZoomSel),
        ("Zoom anterior", Action::ZoomPrev),
        ("Zoom adelante", Action::ZoomNext),
        ("Refrescar 3D", Action::Relink3d),
        ("Densidad", Action::Nav(Nav::Density)),
        ("Perfil", Action::Nav(Nav::Profile)),
        ("TIN", Action::ToggleTin),
        ("Curvas de nivel", Action::ToggleContours),
        ("Visor de splats", Action::ToggleSplat),
    ];
    for (tab, list) in [(0, &file[..]), (0, &view[..10]), (1, &view[10..])] {
        for &(label, action) in list {
            report.case(
                &format!("pestaña {tab} › {}", label.replace('\n', " ")),
                || {
                    let (mut ui, s) = scene_ui("archivo_vista");
                    ui.app.tab = tab;
                    ui.settle();
                    check_action(&mut ui, &s, action, &mut |ui| {
                        ui.app.tab = tab;
                        ui.settle();
                        ui.press_ribbon(label)
                    })
                },
            );
        }
    }
    report.case("pestaña 1 › Medir", || {
        let (mut ui, _s) = scene_ui("medir");
        ui.app.tab = 1;
        ui.settle();
        ui.press_ribbon("Medir")?;
        need(ui.app.nav == Nav::Measure, "queda activa la medida")?;
        ui.press_ribbon("Medir")?;
        need(ui.app.nav == Nav::Zoom, "otro clic vuelve al zoom")
    });
    for (k, name) in ["2D", "2D + perfil", "3D", "2D + perfil + 3D"]
        .into_iter()
        .enumerate()
    {
        report.case(&format!("pestaña 1 › Ventanas › {name}"), || {
            let (mut ui, s) = scene_ui("ventanas");
            ui.app.tab = 1;
            ui.settle();
            check_action(&mut ui, &s, Action::Layout(k as u8), &mut |ui| {
                let now = ui
                    .texts
                    .iter()
                    .find(|t| t.0.ends_with(" ▾") && t.1.max.y <= 182.0 && t.1.min.y >= 66.0)
                    .map(|t| t.1);
                ui.click_at(now.ok_or("no está el botón «Ventanas»")?.center());
                let r = ui
                    .find(name, |r| r.min.y > 100.0)
                    .ok_or("el menú no tiene la disposición")?;
                ui.click_at(r.center());
                Ok(())
            })
        });
    }
    report.finish();
}

/// La cabecera: los botones de icono, por su posición, y el buscador de comandos.
#[test]
#[ignore]
fn header_and_command_finder() {
    let mut report = Report::new("4_buscador_de_comandos");
    for (name, action) in App::commands() {
        report.case(name, || {
            let (mut ui, s) = scene_ui("buscador");
            check_action(&mut ui, &s, action, &mut |ui| {
                // la cinta no debe tener un botón con el mismo nombre que la entrada que se busca
                for tab in [0, 1] {
                    ui.app.tab = tab;
                    ui.settle();
                    if ui.ribbon_label(name).is_none() {
                        break;
                    }
                }
                // los flujos tienen su propia cabecera de trabajo, pero el buscador está siempre
                ui.press("🔍 Buscar comando  Ctrl+K")?;
                need(ui.app.palette.is_some(), "se abre el buscador")?;
                ui.step(vec![egui::Event::Text(name.to_string())]);
                ui.settle();
                let label = ui
                    .find(name, |r| r.min.y > 80.0)
                    .ok_or("el buscador no encuentra la orden")?;
                // el mismo texto puede estar en el cuadro de búsqueda y en la barra de estado
                let entry = ui
                    .buttons(name)
                    .into_iter()
                    .rfind(|r| r.min.y < 700.0 && r.max.x < 1000.0)
                    .unwrap_or(label);
                ui.click_at(entry.center());
                need(ui.app.palette.is_none(), "el buscador se cierra al elegir")
            })
        });
    }
    report.finish();
}

mod crawl;
mod processes;
mod results;

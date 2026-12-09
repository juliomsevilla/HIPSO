//! Los botones propios de ventanas y paneles: se enumera todo lo que admite un clic en cada
//! contexto y se pulsa uno a uno sobre una aplicación recién preparada, comprobando que no hay
//! pánicos ni errores internos. Lo que se abre al pulsar (un menú, un diálogo) se pulsa también.

use std::collections::BTreeSet;

use super::*;

type Open = Box<dyn Fn(&mut Ui, &Scene)>;

fn act(a: Action) -> Open {
    Box::new(move |ui, _| {
        let ctx = ui.ctx.clone();
        ui.app.act(&ctx, a);
    })
}

fn key(n: &(accesskit::Role, String, Rect)) -> (String, i32, i32) {
    (n.1.clone(), n.2.min.x as i32 / 4, n.2.min.y as i32 / 4)
}

/// La ventana de la aplicación sin cabecera ni cinta, que ya se pulsan aparte, ni la barra de
/// estado.
fn own(ui: &Ui) -> Vec<(accesskit::Role, String, Rect)> {
    let screen = Rect::from_min_max(
        Pos2::new(0.0, 183.0),
        Pos2::new(ui.size.x, ui.size.y - 24.0),
    );
    ui.nodes
        .iter()
        .filter(|n| {
            screen.contains(n.2.center())
                && n.2.area() < 120_000.0
                && !matches!(
                    n.0,
                    accesskit::Role::Window
                        | accesskit::Role::ScrollBar
                        | accesskit::Role::Splitter
                )
        })
        .cloned()
        .collect()
}

fn prepare(open: &Open) -> (Ui, Scene) {
    let (mut ui, s) = scene_ui("pulsar");
    ui.app.tools.out_dir = s.out().display().to_string();
    open(&mut ui, &s);
    ui.settle();
    ui.settle();
    (ui, s)
}

fn pressed(ui: &mut Ui, at: Pos2, from: usize) -> Result<(), String> {
    ui.click_at(at);
    ui.wait()?;
    let bad: Vec<String> = ui.app.log[from.min(ui.app.log.len())..]
        .iter()
        .filter(|l| l.contains("error interno") || l.contains("panicked"))
        .cloned()
        .collect();
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join(" | "))
    }
}

/// Cuántos controles se han pulsado en total, para el informe.
fn crawl(report: &mut Report, context: &str, open: Open) {
    let (ui, _s) = prepare(&open);
    // los de la ventana que se acaba de abrir: sin esto cada contexto repetiría el panel y el mapa
    let (base, _b) = prepare(&(Box::new(|_: &mut Ui, _: &Scene| {}) as Open));
    let common: BTreeSet<_> = own(&base).iter().map(key).collect();
    let all = context.starts_with("panel");
    let targets: Vec<_> = own(&ui)
        .into_iter()
        .filter(|n| all || !common.contains(&key(n)))
        .collect();
    let before: BTreeSet<_> = ui.nodes.iter().map(key).collect();
    drop(ui);
    if targets.is_empty() {
        report.skip(context, "no se ha encontrado ningún control");
    }
    for n in &targets {
        let name = format!("{context} › «{}» en {:.0},{:.0}", n.1, n.2.min.x, n.2.min.y);
        let at = n.2.center();
        let mut opened = Vec::new();
        report.case(&name, || {
            let (mut ui, _s) = prepare(&open);
            let from = ui.app.log.len();
            pressed(&mut ui, at, from)?;
            opened = own(&ui)
                .into_iter()
                .filter(|m| !before.contains(&key(m)))
                .collect();
            Ok(())
        });
        // un segundo nivel: las entradas de un menú o los botones de un diálogo que se abre
        if opened.len() > 40 {
            continue;
        }
        for m in opened {
            let inner = format!("{name} › «{}» en {:.0},{:.0}", m.1, m.2.min.x, m.2.min.y);
            report.case(&inner, || {
                let (mut ui, _s) = prepare(&open);
                let from = ui.app.log.len();
                pressed(&mut ui, at, from)?;
                pressed(&mut ui, m.2.center(), from)
            });
        }
    }
}

/// Con `HIPSO_PARTE=i/n` solo se recorre una de cada `n` ventanas: el recorrido entero tarda horas
/// en un solo proceso y las partes pueden ir a la vez.
fn crawl_all(report: &mut Report, contexts: Vec<(String, Open)>) {
    let part = std::env::var("HIPSO_PARTE").ok().and_then(|t| {
        let (i, n) = t.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?.max(1)))
    });
    let (i, n) = part.unwrap_or((0, 1));
    // `HIPSO_SOLO=ml-` recorre solo las ventanas cuyo nombre contiene ese texto
    let solo = std::env::var("HIPSO_SOLO").ok();
    let mine: Vec<_> = contexts
        .into_iter()
        .filter(|(name, _)| solo.as_deref().is_none_or(|t| name.contains(t)))
        .skip(i)
        .step_by(n)
        .collect();
    let total = mine.len();
    for (k, (name, open)) in mine.into_iter().enumerate() {
        println!("[{}/{total}] {name}: {}", k + 1, report.tally());
        crawl(report, &name, open);
    }
}

fn select(file: &'static str) -> Open {
    Box::new(move |ui, _| activate(ui, file))
}

fn both(a: Open, b: Open) -> Open {
    Box::new(move |ui, s| {
        a(ui, s);
        ui.settle();
        b(ui, s);
    })
}

fn side(side: Side, then: &'static str) -> Open {
    Box::new(move |ui, _| {
        activate(ui, then);
        ui.app.side = side;
    })
}

#[test]
#[ignore]
fn crawl_panels() {
    let mut report = Report::new("7_paneles");
    let contexts: Vec<(&str, Open)> = vec![
        ("panel contenido", Box::new(|_, _| {})),
        ("panel contenido, polígonos", select("rodales.shp")),
        ("panel contenido, ráster", select("mdt.tif")),
        ("panel edición de nube", side(Side::Edit, "rodales.shp")),
        (
            "panel simbología polígonos",
            side(Side::Symbology, "rodales.shp"),
        ),
        (
            "panel simbología líneas",
            side(Side::Symbology, "lineas.shp"),
        ),
        (
            "panel simbología puntos",
            side(Side::Symbology, "arboles.shp"),
        ),
        ("panel simbología ráster", side(Side::Symbology, "mdt.tif")),
        ("panel información", act(Action::Info)),
    ];
    let contexts = contexts
        .into_iter()
        .map(|(n, o)| (n.to_string(), o))
        .collect();
    crawl_all(&mut report, contexts);
    report.finish();
}

#[test]
#[ignore]
fn crawl_windows() {
    let mut report = Report::new("8_ventanas_propias");
    let mut contexts: Vec<(String, Open)> = Vec::new();
    let mut add = |n: &str, o: Open| contexts.push((n.to_string(), o));
    add(
        "tabla de atributos",
        both(select("rodales.shp"), act(Action::LayerTable)),
    );
    add("EDA", act(Action::ToggleCharts));
    add("clases", act(Action::Classes));
    add("registro", act(Action::ToggleLog));
    add("capa nueva", act(Action::NewLayer));
    add("servicios web", act(Action::WebServices));
    add("sistema del mapa", act(Action::ViewCrs));
    add("consultas SQL", act(Action::Sql(0)));
    add("estadísticas por grupos", act(Action::Sql(1)));
    add("tabla dinámica", act(Action::Sql(2)));
    add("relaciones", act(Action::Sql(3)));
    add("ir a coordenadas", act(Action::GotoCoords));
    add("capturar coordenadas", act(Action::Nav(Nav::Coords)));
    add("asistente", act(Action::ToggleAssistant));
    add("índices espectrales", act(Action::ImageTool(1)));
    add(
        "página inicio",
        Box::new(|ui, _| ui.app.show_backstage(backstage::Page::Home)),
    );
    add("página ajustes", act(Action::Settings));
    add("página atajos", act(Action::Shortcuts));
    add("página acerca de", act(Action::About));
    add("página manual", act(Action::Manual));
    add("histograma", Box::new(|ui, _| ui.app.ed.hist.open = true));
    add("flujos vacío", act(Action::Flows));
    add(
        "flujos con ejemplo",
        both(act(Action::Flows), act(Action::FlowExample(0))),
    );
    add(
        "edición de capa",
        both(select("rodales.shp"), act(Action::DrawShape(1))),
    );
    crawl_all(&mut report, contexts);
    report.finish();
}

#[test]
#[ignore]
fn crawl_process_windows() {
    use crate::tools::ToolId::*;
    let mut report = Report::new("9_ventanas_de_proceso");
    let mut actions: Vec<Action> = [
        Classify,
        Dtm,
        Chm,
        Metrics,
        Trees,
        Clip,
        Export,
        Crs,
        Thin,
        Tls,
        Dups,
        Merge,
        Compare,
        Fit,
        Swath,
        FlightLines,
        VDensity,
        IntensityImage,
        Volume,
        Hag,
        Colorize,
        Intensity,
        ClipPoly,
        Propagate,
        EditLayers,
    ]
    .into_iter()
    .map(Action::Tool)
    .collect();
    actions.extend([
        Action::Ponds,
        Action::Piles,
        Action::Flood,
        Action::Lines,
        Action::Route,
        Action::CutFill,
        Action::Obia,
        Action::Align,
        Action::Reproject,
        Action::Change,
        Action::Model,
        Action::ModelCompare,
        Action::Corridor,
        Action::RasterTool(0),
        Action::RasterTool(1),
        Action::TerrainProduct(0),
        Action::TerrainProduct(2),
        Action::TerrainProduct(19),
    ]);
    actions.extend((0..crate::rasterops_ui::Op::ALL.len()).map(|k| Action::RasterOp(k as u8)));
    actions.extend((0..VectorOp::ALL.len()).map(|k| Action::VectorOp(k as u8)));
    actions.extend((0..crate::cli_tool_ui::TOOLS.len()).map(|k| Action::CliTool(k as u8)));
    let contexts = actions
        .into_iter()
        .map(|a| {
            let name = match a {
                Action::CliTool(k) => {
                    format!("orden {}", crate::cli_tool_ui::TOOLS[usize::from(k)].0)
                }
                other => format!("{other:?}"),
            };
            (name, act(a))
        })
        .collect();
    crawl_all(&mut report, contexts);
    report.finish();
}

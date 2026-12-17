//! Cada ventana de proceso con entradas de la escena: se eligen los archivos con sus botones
//! «Archivo…», se pulsa el botón de ejecutar y se leen los resultados.

use std::collections::BTreeMap;

use super::*;
use crate::tools::ToolId;

/// Una acción del usuario en la ventana antes de ejecutar.
enum Do {
    /// El botón «Archivo…» de la fila con ese rótulo.
    Pick(&'static str, PathBuf),
    /// El botón «Añadir archivos…» número `n` de la ventana.
    Add(usize, Vec<PathBuf>),
    /// Un clic en un texto (una opción, un elemento de una lista abierta).
    Click(&'static str),
    /// Escribir en el campo que está a la derecha del rótulo.
    Type(&'static str, String),
    /// Escribir en el campo que está debajo del rótulo.
    Below(&'static str, String),
}

impl Do {
    fn apply(&self, ui: &mut Ui) -> Result<(), String> {
        let right = ui.size.x - 760.0;
        let find = |ui: &mut Ui, label: &str| -> Result<Rect, String> {
            for dy in [0.0, -300.0, -300.0, -300.0, 2000.0] {
                if dy != 0.0 {
                    ui.wheel(Pos2::new(ui.size.x - 300.0, 450.0), dy);
                }
                if let Some(r) = ui.find(label, |r| r.min.x > right) {
                    return Ok(r);
                }
            }
            Err(format!("la ventana no tiene «{label}»"))
        };
        match self {
            Do::Pick(label, file) => {
                let row = find(ui, label)?;
                let button = ui
                    .buttons("Archivo…")
                    .into_iter()
                    .find(|b| {
                        b.center().y > row.center().y - 8.0
                            && b.center().y < row.center().y + 30.0
                            && b.min.x > row.max.x
                    })
                    .ok_or_else(|| format!("la fila «{label}» no tiene «Archivo…»"))?;
                let q = asked();
                answer(&[file]);
                ui.click_at(button.center());
                if asked() == q {
                    return Err(format!("«Archivo…» de «{label}» no pide ningún archivo"));
                }
            }
            Do::Add(n, files) => {
                let button = *ui
                    .buttons("Añadir archivos…")
                    .get(*n)
                    .ok_or("no hay «Añadir archivos…»")?;
                let q = asked();
                answer(&files.iter().map(PathBuf::as_path).collect::<Vec<_>>());
                ui.click_at(button.center());
                if asked() == q {
                    return Err("«Añadir archivos…» no pide ningún archivo".into());
                }
            }
            Do::Click(text) => {
                let r = find(ui, text)?;
                ui.click_at(r.center());
            }
            Do::Type(label, value) | Do::Below(label, value) => {
                let row = find(ui, label)?;
                let at = if matches!(self, Do::Below(..)) {
                    Pos2::new(row.min.x + 30.0, row.max.y + 14.0)
                } else {
                    Pos2::new(row.max.x + 40.0, row.center().y)
                };
                ui.click_at(at);
                let all = egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                };
                ui.step(vec![all]);
                ui.step(vec![egui::Event::Text(value.clone())]);
                ui.settle();
            }
        }
        ui.settle();
        Ok(())
    }
}

fn files_under(dir: &Path, out: &mut BTreeMap<PathBuf, (u64, std::time::SystemTime)>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out);
        } else if let Ok(m) = p.metadata() {
            out.insert(p, (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)));
        }
    }
}

/// Que lo escrito se pueda leer con el mismo programa y no esté vacío.
fn readable(p: &Path) -> Result<(), String> {
    let name = p
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let fail = |e: String| format!("{name}: {e}");
    let size = p.metadata().map_err(|e| fail(e.to_string()))?.len();
    if size == 0 {
        return Err(fail("vacío".into()));
    }
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "tif" => {
            let g = Grid::read_band(p, 0).map_err(|e| fail(e.to_string()))?;
            if !g.data.iter().any(|v| v.is_finite()) {
                return Err(fail("ráster sin ningún dato".into()));
            }
        }
        "shp" | "geojson" | "gpkg" => {
            view::read_vector(p).map_err(|e| fail(e.to_string()))?;
        }
        "las" | "laz" => {
            let head = std::fs::read(p).map_err(|e| fail(e.to_string()))?;
            if !head.starts_with(b"LASF") || size < 300 {
                return Err(fail("no es una nube con puntos".into()));
            }
        }
        "csv" => {
            let text = std::fs::read_to_string(p).map_err(|e| fail(e.to_string()))?;
            if text.lines().count() < 1 {
                return Err(fail("sin filas".into()));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Pulsa el botón de ejecutar, espera y comprueba lo que dejó escrito.
fn run(ui: &mut Ui, s: &Scene, writes: bool) -> Result<Vec<PathBuf>, String> {
    let button = ui.run_button().ok_or("no hay botón de ejecutar")?;
    let mut before = BTreeMap::new();
    files_under(&s.dir, &mut before);
    let from = ui.app.log.len();
    let cli: Vec<usize> = ui.app.cli.open.clone();
    ui.click_at(button.center());
    let started =
        ui.app.log.len() > from || ui.app.running.is_some() || !ui.app.cli.running_is_empty();
    ui.wait()?;
    let failures = ui.failures(from);
    if !failures.is_empty() {
        return Err(failures.join(" | "));
    }
    for k in cli {
        if let Some(m) = ui
            .app
            .cli
            .messages
            .get(k)
            .filter(|m| m.starts_with("Falló"))
        {
            return Err(m.clone());
        }
    }
    let mut after = BTreeMap::new();
    files_under(&s.dir, &mut after);
    let new: Vec<&PathBuf> = after
        .iter()
        .filter(|(p, v)| before.get(*p) != Some(v))
        .map(|(p, _)| p)
        .collect();
    if writes && new.is_empty() {
        // lo que la ventana dice que falta, para que el informe lo recoja
        ui.dump();
        let why: Vec<String> = ui
            .texts
            .iter()
            .filter(|t| t.0.starts_with("Falta") || t.0.starts_with("Elige"))
            .map(|t| t.0.clone())
            .collect();
        let last = ui.app.log[from.min(ui.app.log.len())..].join(" | ");
        let said: Vec<&String> = ui
            .app
            .cli
            .messages
            .iter()
            .filter(|m| !m.is_empty())
            .collect();
        return Err(format!(
            "no escribe nada (arranca: {started}) {why:?} {said:?} {last}"
        ));
    }
    for p in &new {
        readable(p).map_err(|e| {
            format!(
                "{e}; registro: {}",
                ui.app.log[from.min(ui.app.log.len())..].join(" | ")
            )
        })?;
    }
    Ok(new.into_iter().cloned().collect())
}

struct Process {
    name: String,
    action: Action,
    steps: Vec<Do>,
    writes: bool,
}

fn windows(s: &Scene) -> Vec<Process> {
    use Do::*;
    let mut v = Vec::new();
    let mut add = |name: &str, action: Action, steps: Vec<Do>| {
        v.push(Process {
            name: name.into(),
            action,
            steps,
            writes: true,
        })
    };
    let tool = Action::Tool;
    add("Clasificar", tool(ToolId::Classify), vec![]);
    add("MDT", tool(ToolId::Dtm), vec![]);
    add("MDS / CHM", tool(ToolId::Chm), vec![]);
    add("Métricas por celda", tool(ToolId::Metrics), vec![]);
    add(
        "Segmentar con CHM",
        tool(ToolId::Trees),
        vec![Pick("CHM", s.chm())],
    );
    add(
        "Extraer muestras",
        tool(ToolId::Clip),
        vec![Pick("Archivo", s.polys())],
    );
    add("Exportar", tool(ToolId::Export), vec![]);
    add(
        "Asignar proyección",
        tool(ToolId::Crs),
        vec![Click("Código EPSG"), Type("EPSG", "25830".into())],
    );
    add("Adelgazar", tool(ToolId::Thin), vec![]);
    add("Medición de troncos", tool(ToolId::Tls), vec![]);
    add("Quitar duplicados", tool(ToolId::Dups), vec![]);
    add(
        "Comparar nubes",
        tool(ToolId::Compare),
        vec![Pick("Nube de referencia", s.raised())],
    );
    add(
        "Ajustar nubes",
        tool(ToolId::Fit),
        vec![Pick("Nube de referencia", s.cloud2())],
    );
    add("Entre pasadas", tool(ToolId::Swath), vec![]);
    add("Líneas de vuelo", tool(ToolId::FlightLines), vec![]);
    add("Densidad de Voronoi", tool(ToolId::VDensity), vec![]);
    add("Imagen de intensidad", tool(ToolId::IntensityImage), vec![]);
    add("Volumen", tool(ToolId::Volume), vec![Pick("CHM", s.chm())]);
    add("Alturas sobre suelo", tool(ToolId::Hag), vec![]);
    add(
        "Colorear con imagen",
        tool(ToolId::Colorize),
        vec![Pick("Imagen", s.rgb())],
    );
    add(
        "Normalizar intensidad",
        tool(ToolId::Intensity),
        vec![Pick("Trayectoria", s.dir.join("trayectoria.txt"))],
    );
    add(
        "Recortar con polígonos",
        tool(ToolId::ClipPoly),
        vec![Pick("Capa de polígonos", s.polys())],
    );
    add(
        "Propagar clase",
        tool(ToolId::Propagate),
        vec![Pick("Nube de referencia", s.cloud2())],
    );
    add(
        "Editar con capas",
        tool(ToolId::EditLayers),
        vec![Pick("Capa", s.polys())],
    );

    add(
        "Zonas encharcadas",
        Action::Ponds,
        vec![Pick("MDT", s.pit())],
    );
    add(
        "Cubicación de pilas",
        Action::Piles,
        vec![
            Pick("Modelo de superficie", s.dsm()),
            Pick("Contornos de las pilas", s.polys()),
        ],
    );
    add(
        "Inundación",
        Action::Flood,
        vec![
            Pick("MDT", s.dtm()),
            Below(
                "Un punto por línea, «x y» con las coordenadas del mapa.",
                "500010 4400010".into(),
            ),
            Type("Nivel", "104".into()),
        ],
    );
    add(
        "Crestas y drenaje",
        Action::Lines,
        vec![Pick("MDT", s.dtm())],
    );
    add(
        "Ruta de menor coste",
        Action::Route,
        vec![
            Pick("MDT", s.dtm()),
            Type("Origen, «x y»", "500002 4400002".into()),
            Below("Destino, «x y»", "500035 4400035".into()),
        ],
    );
    add(
        "Desmonte y terraplén",
        Action::CutFill,
        vec![Pick("Terreno existente", s.dtm()), Pick("Diseño", s.dsm())],
    );
    add(
        "Análisis por objetos",
        Action::Obia,
        vec![Pick("CHM", s.chm())],
    );
    add(
        "Igualar rásteres",
        Action::Align,
        vec![Pick("Referencia", s.dtm()), Add(0, vec![s.chm()])],
    );
    add(
        "Reproyectar",
        Action::Reproject,
        vec![
            Add(0, vec![s.dtm()]),
            Type("Sistema de destino (EPSG)", "25829".into()),
        ],
    );
    add(
        "Cambio de cubierta",
        Action::Change,
        vec![
            Pick("CHM de la primera fecha", s.chm()),
            Pick("CHM de la segunda fecha", s.chm2()),
        ],
    );
    add("Corredores", Action::Corridor, vec![Pick("MDT", s.dtm())]);
    add(
        "Crear multibanda",
        Action::RasterTool(0),
        vec![Add(0, vec![s.dtm(), s.chm()])],
    );
    add(
        "Mosaico",
        Action::RasterTool(1),
        vec![Add(0, vec![s.dtm(), s.chm()])],
    );

    use crate::rasterops_ui::Op as R;
    for (k, op) in R::ALL.iter().enumerate() {
        let steps = match op {
            R::Fill => vec![Pick("Ráster", s.holes())],
            R::Calc => vec![
                Add(0, vec![s.dsm(), s.dtm()]),
                Below("Expresión", "A - B".into()),
            ],
            R::Clip => vec![Pick("Ráster", s.dtm()), Pick("Máscara", s.polys())],
            R::Reclass => vec![Pick("Ráster", s.classes()), Below("Reglas", "1 = 5".into())],
            _ => vec![Pick("Ráster", s.classes())],
        };
        add(
            &format!("ráster {}", op.label()),
            Action::RasterOp(k as u8),
            steps,
        );
    }
    for (k, op) in VectorOp::ALL.iter().enumerate() {
        let steps = match op {
            VectorOp::Zonal => vec![Pick("Ráster", s.chm()), Pick("Polígonos", s.polys())],
            VectorOp::Validate | VectorOp::Repair | VectorOp::Buffer | VectorOp::Dissolve => {
                vec![Pick("Polígonos", s.polys())]
            }
            VectorOp::Union
            | VectorOp::Intersect
            | VectorOp::Difference
            | VectorOp::SymDifference => {
                vec![
                    Pick("Primera capa", s.polys()),
                    Pick("Segunda capa", s.polys2()),
                ]
            }
            VectorOp::Centroids | VectorOp::PointOnSurface => vec![Pick("Capa", s.polys())],
            VectorOp::SpatialJoin => vec![
                Pick("Primera capa", s.pts()),
                Pick("Segunda capa", s.polys()),
            ],
            VectorOp::Voronoi => vec![Pick("Puntos", s.pts())],
        };
        add(
            &format!("vectorial {}", op.label()),
            Action::VectorOp(k as u8),
            steps,
        );
    }
    for (k, product) in hipso_core::terrain::Product::ALL.iter().enumerate() {
        let mut steps = vec![Pick("MDT", s.dtm())];
        // la escena mide 0,16 ha: con el umbral de 1 ha no habría ningún cauce
        if matches!(
            product,
            hipso_core::terrain::Product::Streams
                | hipso_core::terrain::Product::Subbasins
                | hipso_core::terrain::Product::Hand
        ) {
            steps.push(Type("Superficie mínima que vierte", "0.01".into()));
        }
        if *product == hipso_core::terrain::Product::Viewshed {
            steps.push(Type("Observador X", "500020".into()));
            steps.push(Type("Y", "4400020".into()));
        }
        add(
            &format!("terreno {}", product.name()),
            Action::TerrainProduct(k as u8),
            steps,
        );
    }
    if let Some(p) = v
        .iter_mut()
        .find(|p| p.name == "vectorial Comprobar validez")
    {
        p.writes = false;
    }
    v
}

/// Las ventanas hechas a mano.
#[test]
#[ignore]
fn process_windows() {
    let mut report = Report::new("5_procesos_ventanas");
    let count = windows(&Scene::new("lista")).len();
    for k in 0..count {
        let s = Scene::new("proceso");
        std::fs::write(
            s.dir.join("trayectoria.txt"),
            "time,x,y,z\n1000,500000,4400000,900\n1001,500040,4400040,900\n2000,500040,4400000,900\n2001,500000,4400040,900\n",
        )
        .unwrap();
        let p = windows(&s).remove(k);
        // métricas y muestras piden el MDT de la nube, con el nombre que le pone la herramienta
        std::fs::copy(s.dtm(), s.dir.join("nube_mdt.tif")).unwrap();
        report.case(&p.name, || {
            let mut ui = Ui::new();
            ui.load(&[s.cloud()]);
            ui.app.tools.out_dir = s.out().display().to_string();
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, p.action);
            ui.settle();
            for step in &p.steps {
                step.apply(&mut ui)?;
            }
            run(&mut ui, &s, p.writes).map(drop)
        });
    }
    report.finish();
}

/// Los argumentos de cada herramienta de la ventana genérica sobre la escena.
fn cli_args(s: &Scene, name: &str) -> Vec<(&'static str, Vec<String>)> {
    let p = |p: PathBuf| vec![p.display().to_string()];
    let t = |v: &str| vec![v.to_string()];
    match name {
        "extract" => vec![("layer", p(s.pts())), ("raster", p(s.chm()))],
        "join-table" => vec![
            ("layer", p(s.polys())),
            ("table", p(s.table())),
            ("layer_key", t("id")),
            ("table_key", t("id")),
        ],
        "merge" => vec![(
            "inputs",
            vec![
                s.polys().display().to_string(),
                s.polys2().display().to_string(),
            ],
        )],
        "split" => vec![
            ("input", p(s.polys())),
            ("field", t("nombre")),
            ("dir", p(s.out())),
        ],
        "clip-vector" => vec![("input", p(s.lines())), ("mask", p(s.polys()))],
        "near" => vec![("input", p(s.pts())), ("to", p(s.lines()))],
        "summary" => vec![
            ("input", p(s.polys())),
            ("by", t("nombre")),
            ("fields", t("h")),
        ],
        "rasterize" => vec![("layer", p(s.polys())), ("cell", t("1")), ("field", t("h"))],
        "focal" => vec![("input", p(s.dtm()))],
        "rstats" => vec![("input", p(s.dtm()))],
        "tabulate" => vec![("zones", p(s.classes())), ("values", p(s.classes()))],
        "fix-topology" => vec![("input", p(s.polys()))],
        "simplify" => vec![("input", p(s.lines())), ("tolerance", t("1"))],
        "parallel" => vec![("input", p(s.lines())), ("distance", t("2"))],
        "fields" => vec![("input", p(s.polys())), ("drop", t("h"))],
        "dtm-validate" => vec![("dtm", p(s.dtm())), ("reference", p(s.cloud()))],
        "ml-check" | "ml-train" => vec![
            ("inputs", vec![s.dtm().display().to_string(), s.chm().display().to_string()]),
            ("samples", p(s.samples())),
            ("field", t("h")),
        ],
        "ml-cluster" => vec![("inputs", vec![s.dtm().display().to_string(), s.chm().display().to_string()])],
        "ml-apply" => vec![
            ("inputs", vec![s.dtm().display().to_string(), s.chm().display().to_string()]),
            ("model", p(s.dir.join("modelo.json"))),
        ],
        "canopy-gaps" => vec![("input", p(s.chm()))],
        "voxel-metrics" => vec![
            ("inputs", p(s.cloud())),
            ("dtm", p(s.dtm())),
            ("cell", t("5")),
        ],
        "trees3d" => vec![("inputs", p(s.cloud())), ("dtm", p(s.dtm()))],
        "tls-classify" => vec![("inputs", p(s.cloud()))],
        "tls-trees" => vec![("inputs", p(s.dir.join("clases.laz")))],
        "tls-volume" => vec![("inputs", p(s.cloud())), ("single", t("true"))],
        "tree-metrics" => vec![
            ("input", p(s.dir.join("segmentada.laz"))),
            ("dtm", p(s.dtm())),
        ],
        "hypsometry" => vec![("input", p(s.dtm())), ("zones", p(s.polys()))],
        "shape-metrics" => vec![("input", p(s.polys()))],
        "grid" => vec![("input", p(s.polys())), ("cell", t("5"))],
        "table-to-points" => vec![
            ("input", p(s.table())),
            ("x", t("x")),
            ("y", t("y")),
            ("epsg", t("25830")),
        ],
        "bounding" => vec![("input", p(s.pts()))],
        "polygons-to-lines" => vec![("input", p(s.polys()))],
        "lines-to-polygons" => vec![("input", p(s.dir.join("contorno.shp")))],
        "split-polygons" => vec![("input", p(s.polys())), ("lines", p(s.lines()))],
        "vertices" => vec![("input", p(s.lines()))],
        "remove-holes" => vec![("input", p(s.polys()))],
        "smooth" => vec![("input", p(s.lines()))],
        "random-points" => vec![("input", p(s.polys())), ("count", t("20"))],
        "regular-points" => vec![("input", p(s.polys())), ("spacing", t("4"))],
        "kernel-density" => vec![("input", p(s.pts())), ("radius", t("10"))],
        "dbscan" => vec![("input", p(s.pts())), ("eps", t("5"))],
        "drape" => vec![("input", p(s.lines())), ("raster", p(s.dtm()))],
        "cells-to-points" => vec![("input", p(s.classes()))],
        "cells-to-polygons" => vec![("input", p(s.classes()))],
        "concave-hull" => vec![("input", p(s.pts()))],
        "solar" => vec![
            ("input", p(s.dtm())),
            ("latitude", t("39.7")),
            ("longitude", t("-3")),
            ("day_step", t("90")),
            ("radius", t("20")),
            ("directions", t("8")),
        ],
        "solar-roofs" => vec![
            ("input", p(s.cloud())),
            ("latitude", t("39.7")),
            ("longitude", t("-3")),
            ("day_step", t("90")),
            ("radius", t("20")),
            ("min_kwh", t("0")),
        ],
        "wind-exposure" => vec![("input", p(s.dtm())), ("radius", t("20"))],
        _ => Vec::new(),
    }
}

/// Las herramientas de la ventana genérica: cada una corre como una orden `hipso` aparte.
#[test]
#[ignore]
fn process_cli_tools() {
    let mut report = Report::new("6_procesos_genericos");
    for (k, tool) in crate::cli_tool_ui::TOOLS.iter().enumerate() {
        let name = tool.0;
        report.case(name, || {
            let s = Scene::new("generica");
            write_vector(
                &s.dir.join("contorno.shp"),
                GeomKind::Line,
                vec![square(5.0, 5.0, 10.0)],
            );
            let mut ui = Ui::new();
            ui.app.tools.out_dir = s.out().display().to_string();
            ui.app.open_cli_tool(k);
            // las métricas por árbol parten de una nube ya segmentada
            if name == "tree-metrics" {
                let exe = crate::flow_ui::hipso_exe().ok_or("falta hipso")?;
                let ok = std::process::Command::new(exe)
                    .arg("trees3d")
                    .arg(s.cloud())
                    .arg("--dtm")
                    .arg(s.dtm())
                    .arg("-o")
                    .arg(s.dir.join("segmentada.laz"))
                    .output()
                    .map_err(|e| e.to_string())?;
                if !ok.status.success() {
                    return Err(String::from_utf8_lossy(&ok.stderr).into_owned());
                }
            }
            // cada paso de TLS parte de la salida del anterior
            let before: &[(&str, &str, &str)] = match name {
                "tls-trees" => &[("tls-classify", "", "clases.laz")],
                _ => &[],
            };
            for (step, from, to) in before {
                let exe = crate::flow_ui::hipso_exe().ok_or("falta hipso")?;
                let input = if from.is_empty() { s.cloud() } else { s.dir.join(from) };
                let ok = std::process::Command::new(exe)
                    .arg(step)
                    .arg(input)
                    .arg("-o")
                    .arg(s.dir.join(to))
                    .output()
                    .map_err(|e| e.to_string())?;
                if !ok.status.success() {
                    return Err(String::from_utf8_lossy(&ok.stderr).into_owned());
                }
            }
            // aplicar un modelo parte de uno ya entrenado
            if name == "ml-apply" {
                let exe = crate::flow_ui::hipso_exe().ok_or("falta hipso")?;
                let ok = std::process::Command::new(exe)
                    .arg("ml-train")
                    .args([s.dtm(), s.chm()])
                    .arg("--samples")
                    .arg(s.samples())
                    .args(["--field", "h", "-o"])
                    .arg(s.dir.join("modelo.json"))
                    .output()
                    .map_err(|e| e.to_string())?;
                if !ok.status.success() {
                    return Err(String::from_utf8_lossy(&ok.stderr).into_owned());
                }
            }
            let args = cli_args(&s, name);
            if args.is_empty() {
                return Err("sin argumentos de prueba".into());
            }
            for (id, v) in args {
                ui.app.cli.args[k].insert(id.to_string(), v);
            }
            ui.settle();
            run(&mut ui, &s, name != "ml-check").map(drop)
        });
    }
    report.finish();
}

/// Corre la ventana de proceso `name` sobre la escena y devuelve lo que escribió.
pub fn outputs_of(s: &Scene, name: &str) -> Result<Vec<PathBuf>, String> {
    let p = windows(s)
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("no existe el proceso {name}"))?;
    let mut ui = Ui::new();
    ui.load(&[s.cloud()]);
    ui.app.tools.out_dir = s.out().display().to_string();
    let ctx = ui.ctx.clone();
    ui.app.act(&ctx, p.action);
    ui.settle();
    for step in &p.steps {
        step.apply(&mut ui)?;
    }
    run(&mut ui, s, p.writes)
}

/// Lo mismo con una herramienta de la ventana genérica y los argumentos dados.
pub fn cli_outputs_of(
    s: &Scene,
    name: &str,
    args: &[(&str, Vec<String>)],
) -> Result<Vec<PathBuf>, String> {
    let k = crate::cli_tool_ui::TOOLS
        .iter()
        .position(|t| t.0 == name)
        .ok_or_else(|| format!("no existe {name}"))?;
    let mut ui = Ui::new();
    ui.app.tools.out_dir = s.out().display().to_string();
    ui.app.open_cli_tool(k);
    for (id, v) in args {
        ui.app.cli.args[k].insert((*id).to_string(), v.clone());
    }
    ui.settle();
    run(&mut ui, s, true)
}

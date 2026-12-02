//! Vector (Capas vectoriales): estadísticas de un ráster dentro de polígonos, como capa de
//! polígonos con campos nuevos, y operaciones sobre capas de polígonos (comprobar, reparar, búfer,
//! disolver, unión, intersección).

use super::*;
use hipso_core::{geomops, grid::Grid, paths, vecops, vector, zonal};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Zonal,
    Validate,
    Repair,
    Buffer,
    Dissolve,
    Union,
    Intersect,
    Difference,
    SymDifference,
    Centroids,
    PointOnSurface,
    SpatialJoin,
    Voronoi,
}

impl Op {
    /// La orden de la línea de órdenes que hace lo mismo que esta ventana.
    pub fn cli(self) -> &'static str {
        match self {
            Op::Zonal => "zonal",
            Op::Validate => "is-valid",
            Op::Repair => "make-valid",
            Op::Buffer => "buffer",
            Op::Dissolve => "dissolve",
            Op::Union => "union",
            Op::Intersect => "intersect",
            Op::Difference => "difference",
            Op::SymDifference => "sym-difference",
            Op::Centroids => "centroids",
            Op::PointOnSurface => "surface-points",
            Op::SpatialJoin => "spatial-join",
            Op::Voronoi => "voronoi",
        }
    }

    pub const ALL: [Op; 13] = [
        Op::Zonal,
        Op::Validate,
        Op::Repair,
        Op::Buffer,
        Op::Dissolve,
        Op::Union,
        Op::Intersect,
        Op::Difference,
        Op::SymDifference,
        Op::Centroids,
        Op::PointOnSurface,
        Op::SpatialJoin,
        Op::Voronoi,
    ];

    /// El nombre corto del botón.
    pub fn label(self) -> &'static str {
        match self {
            Op::Zonal => "Estadística zonal",
            Op::Validate => "Comprobar validez",
            Op::Repair => "Reparar geometrías",
            Op::Buffer => "Búfer",
            Op::Dissolve => "Disolver",
            Op::Union => "Unión",
            Op::Intersect => "Intersección",
            Op::Difference => "Diferencia",
            Op::SymDifference => "Diferencia simétrica",
            Op::Centroids => "Centroides",
            Op::PointOnSurface => "Puntos en superficie",
            Op::SpatialJoin => "Unir por localización",
            Op::Voronoi => "Voronoi",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Op::Zonal => "@zonal",
            Op::Validate => "@validate",
            Op::Repair => "@makevalid",
            Op::Buffer => "@buffer",
            Op::Dissolve => "@dissolve",
            Op::Union => "@union",
            Op::Intersect => "@intersect",
            Op::Difference => "@difference",
            Op::SymDifference => "@symdiff",
            Op::Centroids => "@centroid",
            Op::PointOnSurface => "@pointonsurf",
            Op::SpatialJoin => "@spatialjoin",
            Op::Voronoi => "@voronoi",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Op::Zonal => "Estadística zonal (ráster por polígono)",
            Op::Validate => "Comprobar si los polígonos son válidos",
            Op::Repair => "Reparar polígonos no válidos",
            Op::Buffer => "Búfer (ampliar o reducir)",
            Op::Dissolve => "Disolver (unir polígonos por un campo)",
            Op::Union => "Unión de dos capas",
            Op::Intersect => "Intersección de dos capas",
            Op::Difference => "Diferencia de dos capas (quitar lo cubierto por otra)",
            Op::SymDifference => "Diferencia simétrica de dos capas",
            Op::Centroids => "Centroides (un punto por elemento)",
            Op::PointOnSurface => "Puntos en la superficie (un punto dentro de cada elemento)",
            Op::SpatialJoin => "Unir atributos por localización",
            Op::Voronoi => "Diagrama de Voronoi (un polígono por punto)",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Op::Zonal => "Para cada polígono calcula, con las celdas del ráster cuyo centro cae dentro: número de celdas, mínimo, máximo, media, suma, desviación típica y mediana. El resultado es una capa de polígonos nueva con los campos originales y un campo más por cada estadístico. Sirve, por ejemplo, para obtener el CHM medio de cada rodal.",
            Op::Validate => "Busca polígonos con anillos sin cerrar, autointersecciones, huecos fuera del polígono o partes solapadas.",
            Op::Repair => "Repara los polígonos no válidos con la regla par-impar (un lazo se convierte en dos partes, los bordes repetidos se cancelan). Los válidos no se tocan y la tabla de atributos se conserva.",
            Op::Buffer => "Amplía cada polígono la distancia indicada (negativa: lo reduce), con esquinas redondeadas. En una capa de puntos da un círculo de ese radio alrededor de cada punto. La distancia va en las unidades de la capa; en una capa en grados son metros.",
            Op::Dissolve => "Une los polígonos que comparten el valor de un campo (o todos, si no eliges campo). El campo «n» cuenta cuántos se unieron.",
            Op::Intersect => "Se queda solo con las piezas que están en las dos capas, con los campos de ambas (los de la segunda precedidos por «b_»). Lo que solo está en una de ellas se descarta.",
            Op::Difference => "A la primera capa le quita lo que cubre la segunda; cada pieza que queda conserva los campos de la primera. Los polígonos que quedan cubiertos del todo desaparecen.",
            Op::SymDifference => "Se queda con lo que está solo en una de las dos capas: lo de la primera con sus campos, lo de la segunda con los suyos precedidos por «b_». Lo que está en las dos se descarta.",
            Op::Centroids => "Una capa de puntos con el centroide de cada elemento (polígono o línea) y sus mismos atributos. En un polígono cóncavo o con huecos el centroide puede caer fuera: para eso están los puntos en la superficie.",
            Op::PointOnSurface => "Una capa de puntos con un punto que cae siempre dentro de cada polígono (o sobre cada línea), aunque sea cóncavo o tenga huecos, y con los mismos atributos. Sirve para etiquetar o para extraer valores de un ráster.",
            Op::Voronoi => "Una capa de polígonos con la celda de Voronoi de cada punto: el área que está más cerca de él que de ningún otro, con los mismos atributos del punto. Las celdas de los puntos del borde no tienen fin: sin recorte se dejan fuera, y con una caja o una capa de polígonos se cortan por ella. Con las aristas de Delaunay se guarda además otra capa con las líneas entre los puntos vecinos.",
            Op::SpatialJoin => "Copia a cada elemento de la primera capa campos de los elementos de la segunda que cumplen la relación elegida (por ejemplo, los puntos que caen dentro de cada polígono). Añade siempre «n_coinc» con cuántos coinciden. Con el primero se copian los campos del primer coincidente; con el resumen, la suma y la media de los campos numéricos de todos.",
            Op::Union => "Superpone dos capas: da las piezas que están en las dos (con los campos de ambas, los de la segunda precedidos por «b_»), solo en la primera y solo en la segunda.",
        }
    }
}

pub struct VectorTool {
    pub open: bool,
    pub op: Op,
    pub layer: Option<PathBuf>,
    pub second: Option<PathBuf>,
    pub raster: Option<PathBuf>,
    /// Estadística zonal: la banda del ráster que se resume (la primera es la 0).
    pub band: usize,
    pub prefix: String,
    /// Estadística zonal: añadir dónde están la celda más baja y la más alta de cada polígono.
    pub positions: bool,
    pub distance: f64,
    pub field: String,
    pub repair_first: bool,
    pub rel: vecops::Relation,
    pub join_mode: vecops::JoinMode,
    pub report: String,
    /// Voronoi: 0 sin recorte, 1 una caja algo mayor que los puntos, 2 una capa de polígonos
    /// (`second`).
    pub clip_mode: u8,
    pub delaunay: bool,
}

/// Una herramienta (y ventana) por operación, en el orden de [`Op::ALL`].
pub fn tools() -> Vec<VectorTool> {
    Op::ALL.iter().map(|op| VectorTool::new(*op)).collect()
}

impl VectorTool {
    fn new(op: Op) -> Self {
        Self {
            open: false,
            op,
            layer: None,
            second: None,
            raster: None,
            band: 0,
            prefix: String::new(),
            positions: false,
            distance: 10.0,
            field: String::new(),
            repair_first: false,
            rel: vecops::Relation::Intersects,
            join_mode: vecops::JoinMode::First,
            report: String::new(),
            clip_mode: 1,
            delaunay: false,
        }
    }
}

fn pick_vector(slot: &mut Option<PathBuf>, ui: &mut egui::Ui, label: &str, loaded: &[(String, PathBuf)]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.label(slot.as_ref().map_or("(sin elegir)".to_string(), |p| paths::stem(p)));
        if ui.button("Archivo…").clicked()
            && let Some(p) = crate::prefs::dialog()
                .add_filter("Capa vectorial", &["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml"])
                .pick_file()
        {
            *slot = Some(p);
        }
        ui.menu_button("De las capas cargadas", |ui| {
            for (name, path) in loaded {
                if ui.button(name).clicked() {
                    *slot = Some(path.clone());
                    ui.close();
                }
            }
            if loaded.is_empty() {
                ui.label("No hay capas vectoriales cargadas");
            }
        });
        crate::pick::clear_button(ui, slot);
    });
}

impl App {
    pub fn vector_windows(&mut self, ctx: &egui::Context) {
        for i in 0..self.vt.len() {
            self.vector_window(ctx, i);
        }
    }

    fn vector_window(&mut self, ctx: &egui::Context, i: usize) {
        if !self.vt[i].open {
            return;
        }
        let vectors: Vec<(String, PathBuf)> = self
            .refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Vector { .. }))
            .map(|r| (r.name.clone(), r.source()))
            .collect();
        let rasters = self.loaded_rasters();
        let weak = self.tokens().weak;
        let mut open = true;
        let accent = self.tokens().accent;
        let mut go = false;
        let title = self.vt[i].op.name();
        crate::procwin::window(ctx, title)
            .open(&mut open)
            .show(ctx, |ui| {
                let t = &mut self.vt[i];
                crate::procwin::batch_tool(t.op.cli());
                crate::procwin::begin(ui, weak, t.op.help());
                if crate::procwin::grouped(ui, accent) {
                    return;
                }
                if let Some(p) = crate::procwin::take_selected_layer() {
                    t.layer = Some(p);
                }
                if t.op == Op::Zonal {
                    ui.horizontal(|ui| {
                        ui.label("Ráster");
                        ui.label(t.raster.as_ref().map_or("(sin elegir)".to_string(), |p| paths::stem(p)));
                        if ui.button("Archivo…").clicked()
                            && let Some(p) = crate::prefs::dialog().add_filter("Ráster", hipso_core::raster::EXTENSIONS).pick_file()
                        {
                            t.raster = Some(p);
                        }
                        ui.menu_button("De las capas cargadas", |ui| {
                            for (name, path) in &rasters {
                                if ui.button(name).clicked() {
                                    t.raster = Some(path.clone());
                                    ui.close();
                                }
                            }
                            if rasters.is_empty() {
                                ui.label("No hay rásteres cargados");
                            }
                        });
                        crate::pick::clear_button(ui, &mut t.raster);
                    });
                    if let Some(path) = &t.raster {
                        // las bandas se leen una vez por archivo, no en cada fotograma
                        let key = egui::Id::new(("zonal_bands", path));
                        let bands: Vec<(usize, String)> = ui.ctx().data_mut(|d| {
                            d.get_temp_mut_or_insert_with(key, || {
                                hipso_core::pyramid::Pyramid::open(path).map_or_else(
                                    |_| Vec::new(),
                                    |p| (0..p.bands).map(|b| (b, p.band_label(b))).collect(),
                                )
                            })
                            .clone()
                        });
                        if bands.len() > 1 {
                            t.band = t.band.min(bands.len() - 1);
                            ui.horizontal(|ui| {
                                ui.label("Banda");
                                egui::ComboBox::from_id_salt("zonal_band")
                                    .width(260.0)
                                    .truncate()
                                    .selected_text(bands[t.band].1.clone())
                                    .show_ui(ui, |ui| {
                                        for (b, name) in &bands {
                                            ui.selectable_value(&mut t.band, *b, name);
                                        }
                                    });
                            });
                        } else {
                            t.band = 0;
                        }
                    }
                }
                let two = matches!(t.op, Op::Union | Op::Intersect | Op::Difference | Op::SymDifference | Op::SpatialJoin);
                let label = if two {
                    "Primera capa"
                } else if t.op == Op::Voronoi {
                    "Puntos"
                } else if matches!(t.op, Op::Centroids | Op::PointOnSurface) {
                    "Capa"
                } else {
                    "Polígonos"
                };
                pick_vector(&mut t.layer, ui, label, &vectors);
                if two {
                    pick_vector(&mut t.second, ui, "Segunda capa", &vectors);
                }
                match t.op {
                    Op::Zonal => {
                        ui.horizontal(|ui| {
                            ui.label("Prefijo de los campos nuevos");
                            ui.add(egui::TextEdit::singleline(&mut t.prefix).desired_width(70.0));
                            ui.label(egui::RichText::new("p. ej. «chm_» da chm_mean; un campo de shapefile tiene 10 caracteres como máximo").color(weak).size(11.0));
                        });
                        ui.checkbox(&mut t.positions, "Añadir dónde están la celda más baja y la más alta (min_x, min_y, max_x, max_y)");
                    }
                    Op::Buffer => {
                        ui.horizontal(|ui| {
                            ui.label("Distancia");
                            ui.add(crate::numfield::NumField::new(&mut t.distance).range(-100000.0..=100000.0).suffix(" m"));
                        });
                    }
                    Op::Dissolve => {
                        ui.horizontal(|ui| {
                            ui.label("Campo (vacío: todos en uno)");
                            match t.layer.as_deref().map(crate::fieldpick::fields_of) {
                                Some(Ok(fields)) => {
                                    crate::fieldpick::combo(ui, "dissolve_field", &mut t.field, &fields, false, true, "");
                                }
                                _ => {
                                    ui.add(egui::TextEdit::singleline(&mut t.field).desired_width(120.0));
                                }
                            }
                        });
                    }
                    Op::Voronoi => {
                        ui.horizontal(|ui| {
                            ui.label("Recorte");
                            ui.radio_value(&mut t.clip_mode, 0, "Sin recorte");
                            ui.radio_value(&mut t.clip_mode, 1, "Una caja algo mayor que los puntos");
                            ui.radio_value(&mut t.clip_mode, 2, "Una capa de polígonos");
                        });
                        if t.clip_mode == 2 {
                            pick_vector(&mut t.second, ui, "Polígonos de recorte", &vectors);
                        }
                        ui.checkbox(&mut t.delaunay, "Guardar también las aristas de Delaunay");
                    }
                    Op::SpatialJoin => {
                        ui.horizontal(|ui| {
                            ui.label("Un elemento de la primera capa cumple si…");
                            egui::ComboBox::from_id_salt("join_rel").selected_text(t.rel.name()).show_ui(ui, |ui| {
                                for r in vecops::Relation::ALL.into_iter().filter(|r| *r != vecops::Relation::Disjoint) {
                                    ui.selectable_value(&mut t.rel, r, r.name());
                                }
                            });
                            ui.label("…de la segunda");
                        });
                        ui.horizontal(|ui| {
                            ui.label("Campos");
                            ui.radio_value(&mut t.join_mode, vecops::JoinMode::First, "Los del primer coincidente");
                            ui.radio_value(&mut t.join_mode, vecops::JoinMode::Summary, "Suma y media de los numéricos");
                        });
                        ui.horizontal(|ui| {
                            ui.label("Prefijo de los campos nuevos");
                            ui.add(egui::TextEdit::singleline(&mut t.prefix).desired_width(70.0));
                        });
                    }
                    _ => {}
                }
                if matches!(t.op, Op::Buffer | Op::Dissolve | Op::Union | Op::Intersect | Op::Difference | Op::SymDifference) {
                    ui.checkbox(&mut t.repair_first, "Reparar antes los polígonos no válidos");
                }
                let ready = t.layer.is_some()
                    && (t.op != Op::Zonal || t.raster.is_some())
                    && (!two || t.second.is_some())
                    && (t.op != Op::Voronoi || t.clip_mode != 2 || t.second.is_some());
                ui.label(egui::RichText::new("El resultado es una capa nueva junto a la original; los originales no se tocan.").color(weak).size(11.0));
                if crate::procwin::footer(ui, &mut self.tools.out_dir, accent, "Ejecutar", ready, self.running.is_some(), "Faltan datos por elegir", &mut self.tools.s2.stop) {
                    go = true;
                }
                if !t.report.is_empty() {
                    ui.separator();
                    ui.label(egui::RichText::new(&t.report).size(12.0));
                }
            });
        if go {
            let t = &mut self.vt[i];
            let (Some(layer), op) = (t.layer.clone(), t.op) else {
                return;
            };
            if op == Op::Validate {
                // rápido: ningún archivo nuevo
                t.report = match geomops::read_polygons(&layer).map(|l| (geomops::invalid(&l), l.features.len())) {
                    Ok((bad, n)) if bad.is_empty() => format!("{n} polígonos, todos válidos."),
                    Ok((bad, n)) => format!(
                        "{} de {n} polígonos no son válidos:\n{}",
                        bad.len(),
                        bad.iter().take(12).map(|(i, w)| format!("  polígono {}: {w}", i + 1)).collect::<Vec<_>>().join("\n")
                    ),
                    Err(e) => format!("Error: {e}"),
                };
            } else {
                let tag = match op {
                    Op::Zonal => "zonal",
                    Op::Repair => "valido",
                    Op::Buffer => "buffer",
                    Op::Dissolve => "disuelto",
                    Op::Union => "union",
                    Op::Intersect => "interseccion",
                    Op::Difference => "diferencia",
                    Op::SymDifference => "difsimetrica",
                    Op::Centroids => "centroides",
                    Op::PointOnSurface => "puntos_sup",
                    Op::SpatialJoin => "unido",
                    Op::Voronoi => "voronoi",
                    Op::Validate => return,
                };
                let out = paths::unique(&paths::product(&layer, tag, hipso_core::paths::vector_ext()));
                let (raster, second) = (t.raster.clone(), t.second.clone());
                let (prefix, distance, field, repair, positions) = (t.prefix.clone(), t.distance, t.field.trim().to_string(), t.repair_first, t.positions);
                let (rel, join_mode) = (t.rel, t.join_mode);
                let band = t.band;
                let (clip_mode, delaunay) = (t.clip_mode, t.delaunay);
                let target = out.clone();
                let task: tools::Task = Box::new(move || {
                    if op == Op::Voronoi {
                        let (d, _, _) = vecops::read_layer(&layer)?;
                        let clip = match clip_mode {
                            0 => hipso_core::voronoi::Clip::None,
                            1 => hipso_core::voronoi::clip_box_of(&d),
                            _ => hipso_core::voronoi::clip_from_layer(second.as_deref().ok_or_else(|| hipso_core::Error::Param("falta la capa de recorte".into()))?)?,
                        };
                        return hipso_core::voronoi::run(&layer, &target, &clip, delaunay);
                    }
                    if matches!(op, Op::Centroids | Op::PointOnSurface | Op::SpatialJoin) {
                        let (d, k, prj) = vecops::read_layer(&layer)?;
                        let (result, kind, note) = if op == Op::SpatialJoin {
                            let (b, kb, _) = vecops::read_layer(second.as_deref().ok_or_else(|| hipso_core::Error::Param("falta la segunda capa".into()))?)?;
                            let r = vecops::spatial_join(&d, k, &b, kb, rel, join_mode, &prefix)?;
                            (r, k, format!("{} elementos con los campos de la segunda capa", d.features.len()))
                        } else {
                            let r = vecops::representative_points(&d, k, op == Op::PointOnSurface);
                            let n = r.features.len();
                            (r, hipso_core::view::GeomKind::Point, format!("{n} puntos"))
                        };
                        vector::write_layer(&target, &result, kind, prj.as_deref())?;
                        return Ok(format!("{note} -> {}", target.display()));
                    }
                    // el búfer de puntos es el círculo de la distancia alrededor de cada uno
                    let points = op == Op::Buffer
                        && vecops::read_layer(&layer)
                            .is_ok_and(|(_, k, _)| k == hipso_core::view::GeomKind::Point);
                    if points && distance <= 0.0 {
                        return Err(hipso_core::Error::Param(
                            "el búfer de puntos pide una distancia mayor que 0: es el radio del círculo alrededor de cada punto".into(),
                        ));
                    }
                    let mut l = if points {
                        let opts = vector::ReadOptions {
                            radius: Some(distance),
                            ..Default::default()
                        };
                        geomops::read_polygons_with(&layer, &opts)?
                    } else {
                        geomops::read_polygons(&layer)?
                    };
                    if repair {
                        l = geomops::make_valid(&l)?.0;
                    }
                    let (result, note) = match op {
                        Op::Zonal => {
                            let g = Grid::read_band(raster.as_deref().ok_or_else(|| hipso_core::Error::Param("falta el ráster".into()))?, band)?;
                            let regions = vector::read_regions(&layer, &vector::ReadOptions::default())?;
                            let mut r = zonal::zonal_layer_with(&g, &regions, &prefix, positions)?;
                            r.prj = l.prj.clone();
                            let n = r.features.len();
                            let fields = zonal::FIELDS.len() + if positions { zonal::POSITION_FIELDS.len() } else { 0 };
                            (r, format!("{n} polígonos con {fields} campos nuevos"))
                        }
                        Op::Repair => {
                            let (r, n) = geomops::make_valid(&l)?;
                            let total = r.features.len();
                            (r, format!("{n} de {total} polígonos reparados"))
                        }
                        Op::Buffer if points => (l.clone(), format!("círculos de radio {distance} alrededor de los puntos")),
                        Op::Buffer => (geomops::buffer(&l, distance)?, format!("buffer de {distance}")),
                        Op::Dissolve => {
                            let r = geomops::dissolve(&l, (!field.is_empty()).then_some(field.as_str()))?;
                            let n = r.features.len();
                            (r, format!("{n} polígonos tras disolver"))
                        }
                        Op::Union => {
                            let mut b = geomops::read_polygons(second.as_deref().ok_or_else(|| hipso_core::Error::Param("falta la segunda capa".into()))?)?;
                            if repair {
                                b = geomops::make_valid(&b)?.0;
                            }
                            let r = geomops::union(&l, &b)?;
                            let n = r.features.len();
                            (r, format!("{n} piezas"))
                        }
                        Op::Intersect => {
                            let mut b = geomops::read_polygons(second.as_deref().ok_or_else(|| hipso_core::Error::Param("falta la segunda capa".into()))?)?;
                            if repair {
                                b = geomops::make_valid(&b)?.0;
                            }
                            let r = geomops::intersect(&l, &b)?;
                            let n = r.features.len();
                            (r, format!("{n} piezas en las dos capas"))
                        }
                        Op::Difference | Op::SymDifference => {
                            let mut b = geomops::read_polygons(second.as_deref().ok_or_else(|| hipso_core::Error::Param("falta la segunda capa".into()))?)?;
                            if repair {
                                b = geomops::make_valid(&b)?.0;
                            }
                            let r = if op == Op::Difference { geomops::difference(&l, &b)? } else { geomops::symmetric_difference(&l, &b)? };
                            let n = r.features.len();
                            (r, format!("{n} piezas"))
                        }
                        Op::Centroids | Op::PointOnSurface | Op::SpatialJoin | Op::Voronoi | Op::Validate => return Ok(String::new()),
                    };
                    geomops::write_polygons(&result, &target)?;
                    Ok(format!("{note} -> {}", target.display()))
                });
                self.start(
                    ctx,
                    Launch {
                        label: op.name().to_string(),
                        task,
                        show: vec![out.clone()],
                        outputs: vec![out],
                    },
                );
            }
        }
        if !open {
            self.vt[i].open = false;
        }
    }
}

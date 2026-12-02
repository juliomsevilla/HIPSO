//! Análisis del terreno (Superficies): pendiente, orientación, sombreado, curvaturas, rugosidad,
//! TRI, TPI, depresiones, flujo acumulado (D8 o multidireccional), humedad, cauces, subcuencas, MDT
//! sin depresiones (desbaste), altura sobre el cauce, aperturas, factor de visión del cielo y cuenca
//! visual de un MDT.

use super::*;
use crate::numfield::NumField;
use hipso_core::paths;
use hipso_core::terrain::{self, Product, TerrainJob};

pub struct TerrainTool {
    pub open: bool,
    pub input: Option<PathBuf>,
    pub product: Product,
    pub percent: bool,
    pub z_factor: f64,
    pub azimuth: f64,
    pub altitude: f64,
    pub radius: f64,
    /// Superficie drenada que forma un cauce, hectáreas.
    pub threshold_ha: f64,
    pub observer_x: String,
    pub observer_y: String,
    pub eye: f64,
    pub target: f64,
    pub max_distance: f64,
    pub edges: terrain::Edges,
    /// Flujo y TWI: reparto multidireccional en lugar de D8.
    pub multidirectional: bool,
    pub exponent: f64,
    /// Productos de drenaje: desbastar las depresiones con salida cerca.
    pub breach: bool,
    pub breach_depth: f64,
    pub breach_length: f64,
    /// Aperturas y factor de visión del cielo: direcciones.
    pub directions: usize,
}

impl TerrainTool {
    pub fn new(product: Product) -> Self {
        Self {
            open: false,
            input: None,
            product,
            percent: false,
            z_factor: 1.0,
            azimuth: 315.0,
            altitude: 45.0,
            // el horizonte pide un radio mayor que el de la posición topográfica
            radius: if matches!(
                product,
                Product::OpennessPositive | Product::OpennessNegative | Product::SkyView
            ) {
                50.0
            } else {
                10.0
            },
            threshold_ha: 1.0,
            observer_x: String::new(),
            observer_y: String::new(),
            eye: 1.7,
            target: 0.0,
            max_distance: 1000.0,
            edges: terrain::Edges::NoData,
            multidirectional: false,
            exponent: hipso_core::hydro::FREEMAN_EXPONENT,
            breach: false,
            breach_depth: 5.0,
            breach_length: 100.0,
            directions: 8,
        }
    }
}

fn help(p: Product) -> &'static str {
    match p {
        Product::Slope => "Inclinación del terreno en cada celda (método de Horn, ventana de 3×3).",
        Product::Aspect => {
            "Hacia dónde mira la ladera: grados desde el norte en sentido horario. Las celdas llanas quedan vacías."
        }
        Product::Hillshade => "Iluminación del relieve de 0 a 255, para ver el modelo con relieve.",
        Product::PlanCurvature => {
            "Curvatura transversal a la pendiente (Zevenbergen y Thorne). Positiva: convexa, como un espolón; negativa: cóncava, como un barranco."
        }
        Product::ProfileCurvature => {
            "Curvatura en el sentido de la pendiente. Positiva: convexa (el terreno se acelera); negativa: cóncava (se frena)."
        }
        Product::Curvature => "Curvatura total. Positiva en cumbres y lomas, negativa en vaguadas.",
        Product::Roughness => {
            "Diferencia entre la celda más alta y la más baja de la ventana de 3×3."
        }
        Product::Ruggedness => {
            "Media de las diferencias de altura con las ocho celdas vecinas (Wilson et al. 2007)."
        }
        Product::Position => {
            "Altura de la celda menos la media de las que la rodean en el radio: positivo en lomas, negativo en vaguadas."
        }
        Product::FillDepth => {
            "Cuánto se rellenaría cada depresión para que el agua pueda salir del modelo. Sirve también para detectar errores del MDT."
        }
        Product::FlowAccumulation => {
            "Superficie (m²) que vierte a cada celda, con flujo D8 y depresiones rellenadas."
        }
        Product::Wetness => {
            "Índice topográfico de humedad ln(a / tan β): alto donde se acumula el agua y la pendiente es baja."
        }
        Product::Streams => {
            "Celdas por las que vierte al menos la superficie indicada: la red de drenaje."
        }
        Product::Subbasins => "Cuenca de cada tramo de la red de drenaje, numeradas desde 1.",
        Product::Breached => {
            "El MDT sin depresiones: las que tienen una salida cerca se desbastan con un canal mínimo hasta la primera celda más baja, y las demás se rellenan. Sirve como MDT corregido para seguir el agua sin colmatar cauces con puentes o alcantarillas."
        }
        Product::Hand => {
            "Altura de cada celda sobre el cauce al que drena (HAND): 0 en el cauce, lo que sube el terreno sobre él en las laderas. Las celdas que salen del mapa sin encontrar un cauce quedan vacías."
        }
        Product::OpennessPositive => {
            "Cuánto cielo ve cada celda hasta el radio (apertura positiva, Yokoyama et al.): 90° en el llano, más en cumbres y lomas, menos en hondonadas."
        }
        Product::OpennessNegative => {
            "Cuánto terreno rodea a la celda por encima, hasta el radio (apertura negativa): alta en vaguadas y hoyos, baja en cumbres."
        }
        Product::SkyView => {
            "Fracción de cielo que ve cada celda, de 0 a 1 (Zakšek et al.): 1 con el cielo entero a la vista, hacia 0 en un barranco estrecho."
        }
        Product::Viewshed => {
            "Qué celdas ve un observador (1 las ve, 0 no). El resto, fuera del alcance, queda vacío."
        }
    }
}

impl App {
    /// Las ventanas de los productos del terreno: cada una abre la suya.
    pub fn terrain_windows(&mut self, ctx: &egui::Context) {
        for i in 0..self.tt.len() {
            self.terrain_window(ctx, i);
        }
    }

    fn terrain_window(&mut self, ctx: &egui::Context, i: usize) {
        if !self.tt[i].open {
            return;
        }
        let loaded = self.loaded_grids();
        let weak = self.tokens().weak;
        let mut open = true;
        let accent = self.tokens().accent;
        let mut go = false;
        crate::procwin::window(ctx, self.tt[i].product.name())
            .open(&mut open)
            .show(ctx, |ui| {
                let t = &mut self.tt[i];
                crate::procwin::batch_tool_with(
                    "terrain",
                    vec![("product".into(), crate::batch_ui::terrain_product(t.product).into())],
                );
                crate::procwin::begin(ui, weak, &format!("{} Se calcula sobre un MDT en un sistema métrico (UTM); el resultado es un GeoTIFF del mismo tamaño que el MDT.", help(t.product)));
                if crate::procwin::grouped(ui, accent) {
                    return;
                }
                if let Some(p) = crate::procwin::take_selected_layer() {
                    t.input = Some(p);
                }
                ui.horizontal(|ui| {
                    ui.label("MDT");
                    let shown = t.input.as_deref().map_or("(elige un MDT)".to_string(), paths::stem);
                    ui.label(shown);
                    if ui.button("Archivo…").clicked()
                        && let Some(p) = crate::prefs::dialog()
                            .add_filter("Ráster", hipso_core::raster::EXTENSIONS)
                            .pick_file()
                    {
                        t.input = Some(p);
                    }
                    ui.menu_button("De las capas cargadas", |ui| {
                        for (name, path) in &loaded {
                            if ui.button(name).clicked() {
                                t.input = Some(path.clone());
                                ui.close();
                            }
                        }
                        if loaded.is_empty() {
                            ui.label("No hay rásteres de una banda cargados");
                        }
                    });
                    crate::pick::clear_button(ui, &mut t.input);
                });
                ui.separator();
                match t.product {
                    Product::Slope => {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut t.percent, false, "Grados");
                            ui.radio_value(&mut t.percent, true, "Porcentaje");
                        });
                    }
                    Product::Hillshade => {
                        ui.horizontal(|ui| {
                            ui.label("Dirección de la luz");
                            ui.add(NumField::new(&mut t.azimuth).range(0.0..=360.0).suffix("°"));
                            ui.label("Altura de la luz");
                            ui.add(NumField::new(&mut t.altitude).range(1.0..=90.0).suffix("°"));
                        });
                    }
                    Product::Position => {
                        ui.horizontal(|ui| {
                            ui.label("Radio");
                            ui.add(NumField::new(&mut t.radius).range(0.1..=10000.0).suffix(" m"));
                        });
                    }
                    Product::OpennessPositive | Product::OpennessNegative | Product::SkyView => {
                        ui.horizontal(|ui| {
                            ui.label("Radio");
                            ui.add(NumField::new(&mut t.radius).range(1.0..=10000.0).suffix(" m"));
                            ui.label("Direcciones");
                            egui::ComboBox::from_id_salt("terrain_directions")
                                .selected_text(t.directions.to_string())
                                .width(60.0)
                                .show_ui(ui, |ui| {
                                    for d in [8usize, 16, 32] {
                                        ui.selectable_value(&mut t.directions, d, d.to_string());
                                    }
                                });
                        });
                        ui.label(egui::RichText::new("Hasta dónde mira cada celda y en cuántas direcciones. Un radio de 50 m en un MDT de 1 m es lo habitual; con un radio grande el cálculo tarda más (crece con el radio dividido entre la celda).").color(weak).size(11.0));
                    }
                    Product::Streams | Product::Subbasins | Product::Hand => {
                        ui.horizontal(|ui| {
                            ui.label("Superficie mínima que vierte");
                            ui.add(NumField::new(&mut t.threshold_ha).range(0.0001..=100000.0).suffix(" ha"));
                        });
                    }
                    Product::Viewshed => {
                        ui.horizontal(|ui| {
                            ui.label("Observador X");
                            ui.add(egui::TextEdit::singleline(&mut t.observer_x).desired_width(90.0));
                            ui.label("Y");
                            ui.add(egui::TextEdit::singleline(&mut t.observer_y).desired_width(90.0));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Altura de los ojos");
                            ui.add(NumField::new(&mut t.eye).range(0.0..=1000.0).suffix(" m"));
                            ui.label("Altura a ver");
                            ui.add(NumField::new(&mut t.target).range(0.0..=1000.0).suffix(" m"));
                            ui.label("Alcance");
                            ui.add(NumField::new(&mut t.max_distance).range(1.0..=100000.0).suffix(" m"));
                        });
                    }
                    _ => {}
                }
                // lo que sigue el agua: cómo se reparte y qué se hace con las depresiones
                if matches!(t.product, Product::FlowAccumulation | Product::Wetness) {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut t.multidirectional, "Flujo multidireccional (Freeman)");
                        if t.multidirectional {
                            ui.label("Exponente");
                            ui.add(NumField::new(&mut t.exponent).range(0.5..=10.0));
                        }
                    });
                    ui.label(egui::RichText::new("Reparte el agua de cada celda entre todas las vecinas más bajas, en proporción a la pendiente: en las laderas se dispersa y en los valles se reúne. Sin marcar (D8) toda va a la vecina de mayor descenso. El exponente 1,1 es el de Freeman.").color(weak).size(11.0));
                }
                if matches!(
                    t.product,
                    Product::FlowAccumulation
                        | Product::Wetness
                        | Product::Streams
                        | Product::Subbasins
                        | Product::Hand
                        | Product::Breached
                ) {
                    if t.product == Product::Breached {
                        t.breach = true;
                    } else {
                        ui.checkbox(&mut t.breach, "Desbastar las depresiones con salida cerca");
                    }
                    if t.breach {
                        ui.horizontal(|ui| {
                            ui.label("Profundidad máxima");
                            ui.add(NumField::new(&mut t.breach_depth).range(0.01..=1000.0).suffix(" m"));
                            ui.label("Longitud máxima");
                            ui.add(NumField::new(&mut t.breach_length).range(1.0..=100000.0).suffix(" m"));
                        });
                        ui.label(egui::RichText::new("De cada depresión de una celda se busca el camino más barato hasta una celda más baja o el borde, y se excava un canal hasta la altura de la depresión; las que no tienen salida a esa distancia, o a las que se llega por terreno que habría que bajar más que la profundidad máxima, se rellenan. Así un cauce con un puente o una alcantarilla sigue siendo un cauce.").color(weak).size(11.0));
                    }
                }
                if matches!(
                    t.product,
                    Product::Slope
                        | Product::Aspect
                        | Product::Hillshade
                        | Product::PlanCurvature
                        | Product::ProfileCurvature
                        | Product::Curvature
                        | Product::Roughness
                        | Product::Ruggedness
                ) {
                    ui.horizontal(|ui| {
                        ui.label("Bordes y huecos");
                        egui::ComboBox::from_id_salt("terrain_edges")
                            .selected_text(match t.edges {
                                terrain::Edges::NoData => "Sin dato",
                                terrain::Edges::Center => "Rellenar con la celda central",
                                terrain::Edges::RepeatEdge => "Repetir el borde",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut t.edges, terrain::Edges::NoData, "Sin dato");
                                ui.selectable_value(&mut t.edges, terrain::Edges::Center, "Rellenar con la celda central");
                                ui.selectable_value(&mut t.edges, terrain::Edges::RepeatEdge, "Repetir el borde");
                            });
                    });
                    ui.label(egui::RichText::new("Las celdas del borde y las vecinas a un hueco no tienen ventana completa: por defecto quedan sin dato. «Repetir el borde» da valor a las del borde; «Rellenar con la celda central» también a las vecinas de un hueco (aplana la superficie ahí).").color(weak).size(11.0));
                }
                ui.horizontal(|ui| {
                    ui.label("Factor Z");
                    ui.add(NumField::new(&mut t.z_factor).range(0.0001..=100000.0));
                    ui.label(egui::RichText::new("1 si las alturas están en metros").color(weak).size(11.0));
                });
                let observer_ok = t.product != Product::Viewshed
                    || (num(&t.observer_x).is_some() && num(&t.observer_y).is_some());
                if !observer_ok {
                    ui.label(egui::RichText::new("Escribe las coordenadas X e Y del observador (las del mapa).").color(weak).size(11.0));
                }
                let ready = t.input.is_some() && observer_ok;
                if crate::procwin::footer(ui, &mut self.tools.out_dir, accent, "Calcular", ready, self.running.is_some(), "Faltan datos por elegir", &mut self.tools.s2.stop) {
                    go = true;
                }
            });
        if go {
            let t = &self.tt[i];
            let Some(input) = t.input.clone() else {
                return;
            };
            {
                let out = paths::unique(&paths::product(&input, t.product.tag(), "tif"));
                let mut job = TerrainJob::new(input, out.clone(), t.product);
                job.percent = t.percent;
                job.edges = t.edges;
                job.z_factor = t.z_factor;
                (job.azimuth, job.altitude) = (t.azimuth, t.altitude);
                job.radius = t.radius;
                job.threshold = t.threshold_ha * 10_000.0;
                job.multidirectional = t.multidirectional;
                (job.exponent, job.breach) = (t.exponent, t.breach);
                (job.breach_depth, job.breach_length) = (t.breach_depth, t.breach_length);
                job.directions = t.directions;
                job.observer = num(&t.observer_x)
                    .zip(num(&t.observer_y))
                    .map(|(x, y)| [x, y]);
                (job.observer_height, job.target_height) = (t.eye, t.target);
                job.max_distance = t.max_distance;
                let label = t.product.name().to_string();
                let task: tools::Task = Box::new(move || terrain::run(&job));
                self.start(
                    ctx,
                    Launch {
                        label,
                        task,
                        show: vec![out.clone()],
                        outputs: vec![out],
                    },
                );
            }
        }
        if !open {
            self.tt[i].open = false;
        }
    }
}

fn num(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok()
}

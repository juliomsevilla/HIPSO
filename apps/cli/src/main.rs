//! `hipso`: productos forestales a partir de nubes de puntos LiDAR, desde la línea de comandos.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
mod flow;
mod mcp;
use hipso_core::axelsson::AxelssonParams;
use hipso_core::buildings::BuildingParams;
use hipso_core::csf::CsfParams;
use hipso_core::ground::GroundParams;
use hipso_core::mcc::MccParams;
use hipso_core::metrics::MetricParams;
use hipso_core::noise::NoiseParams;
use hipso_core::pipeline::{self, Ground, Noise, Steps, Surface, Tiling};
use hipso_core::pmf::PmfParams;
use hipso_core::rules::ClassRule;
use hipso_core::smrf::SmrfParams;
use hipso_core::trees::{CrownParams, Segmenter, Shape, Smoothing, TopParams};
use hipso_core::{Error, Result, jobs, paths};

#[derive(Parser)]
#[command(
    name = "hipso",
    version,
    about = "Herramientas LiDAR forestales en flujo: clasificación, MDT, modelo de altura de copas, métricas, ráster y vectorial"
)]
struct Cli {
    /// Envía a esta carpeta todo producto al que no se dé una salida explícita, en lugar de la
    /// carpeta de cada entrada
    #[arg(long, global = true)]
    results_dir: Option<PathBuf>,
    /// Sobrescribe la salida dada con -o si ya existe (nunca un archivo de entrada)
    #[arg(long, global = true)]
    force: bool,
    /// Deja las capas de resultados como shapefile en vez de GeoPackage cuando la salida no dice su
    /// formato
    #[arg(long, global = true)]
    shapefile: bool,
    /// Permite que -o sea un GeoPackage que ya existe: se le añade la tabla del resultado (la de
    /// `-o archivo.gpkg:tabla` o la del nombre del archivo) sin tocar las demás
    #[arg(long, global = true)]
    append: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum GroundMethod {
    /// Filtro iterativo de Kraus y Pfeifer (por defecto)
    Kraus,
    /// Multiscale Curvature Classification (Evans & Hudak 2007)
    Mcc,
    /// Cloth Simulation Filter (Zhang et al. 2016)
    Csf,
    /// Progressive Morphological Filter (Zhang et al. 2003)
    Pmf,
    /// Simple Morphological Filter (Pingel et al. 2013)
    Smrf,
    /// Progressive TIN densification (Axelsson 2000)
    Axelsson,
    /// Puntos ya clasificados como suelo (clase 2)
    Classes,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum NoiseMethod {
    /// Puntos aislados en celdas de 3 x 3 x 3
    Isolated,
    /// Eliminación estadística de valores atípicos sobre los k vecinos más próximos
    Sor,
    /// Ruido bajo: puntos muy por debajo de las alturas de su celda (mínimo local extendido)
    Elm,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ChmMethod {
    /// Punto más alto de cada celda
    Max,
    /// Pila de TIN sin picos (Khosravipour et al., 2014)
    Pitfree,
    /// TIN por el punto más alto de cada celda
    Tin,
    /// Ponderación por el inverso de la distancia del punto más alto de cada celda
    Idw,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ClipModeArg {
    /// Una nube con los puntos de todas las unidades de muestreo
    Merge,
    /// Una nube por unidad de muestreo
    Each,
    /// Sin nubes: solo la capa de unidades de muestreo con sus métricas
    Metrics,
}

/// Cómo debe estar un elemento respecto a los de otra capa.
#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum RelationArg {
    /// Intersecta con alguno
    Intersects,
    /// Está dentro de alguno
    Within,
    /// Contiene a alguno
    Contains,
    /// Toca (solo el borde) a alguno
    Touches,
    /// Cruza a alguno
    Crosses,
    /// No toca a ninguno
    Disjoint,
}

impl From<RelationArg> for hipso_core::vecops::Relation {
    fn from(r: RelationArg) -> Self {
        use hipso_core::vecops::Relation as R;
        match r {
            RelationArg::Intersects => R::Intersects,
            RelationArg::Within => R::Within,
            RelationArg::Contains => R::Contains,
            RelationArg::Touches => R::Touches,
            RelationArg::Crosses => R::Crosses,
            RelationArg::Disjoint => R::Disjoint,
        }
    }
}

/// Qué campos pasa una unión por localización.
#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum JoinArg {
    /// Los del primer elemento coincidente
    First,
    /// La suma y la media de los campos numéricos de todos los coincidentes
    Summary,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum SampleArg {
    /// Parcelas al azar (--count), con una distancia mínima entre centros
    Random,
    /// Parcelas en una cuadrícula regular (--spacing)
    Systematic,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ViewArg {
    /// Planta, vista desde arriba
    Plan,
    #[value(name = "3d")]
    /// Vista 3D, orientada con --yaw y --pitch
    Three,
    /// Perfil de una caja (--profile)
    Profile,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ColorArg {
    /// Elevación, con la rampa azul-rojo
    Elevation,
    /// Elevación, con la rampa de tierra
    Earth,
    /// Elevación, con la rampa viridis
    Viridis,
    /// Clase de cada punto
    Class,
    /// Intensidad
    Intensity,
    /// Número de retorno
    Return,
    /// ID de fuente (la pasada)
    Source,
    /// Archivo de origen
    File,
    /// Color RGB del punto
    Rgb,
    /// Crown number (treeID extra attribute)
    Tree,
    /// Altura sobre el suelo clasificado (clase 2) de la propia nube
    Hag,
    /// Ángulo de barrido, con signo
    ScanAngle,
    /// Color de la clase, más claro o más oscuro según la intensidad
    ClassIntensity,
    /// Rampa de elevación, más clara o más oscura según la intensidad
    ElevationIntensity,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum DupsArg {
    /// No buscar duplicados
    Keep,
    /// Marcarlos como retenidos (withheld), dejando uno de cada conjunto
    Mark,
    /// Quitarlos, dejando uno de cada conjunto
    Delete,
}

/// Los atributos que deben coincidir para que dos puntos sean duplicados.
fn dup_fields(also: &[String]) -> Result<hipso_core::cloudtools::DupFields> {
    let mut f = hipso_core::cloudtools::DupFields::default();
    for a in also {
        match a.as_str() {
            "class" => f.class = true,
            "gps" => f.gps_time = true,
            "intensity" => f.intensity = true,
            "return" => f.return_number = true,
            "count" => f.return_count = true,
            "source" => f.source_id = true,
            o => {
                return Err(hipso_core::Error::Param(format!(
                    "'{o}' no es un atributo: class, gps, intensity, return, count o source"
                )));
            }
        }
    }
    Ok(f)
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ThinArg {
    /// Punto más bajo de cada celda
    Lowest,
    /// Punto más alto de cada celda
    Highest,
    /// Punto más cercano al centro de cada celda
    Nearest,
    /// Punto en el percentil --percentile de las elevaciones de cada celda
    Percentile,
    /// Más cercano al centro de cada celda 3D (--vcell high)
    Voxel,
    /// Uno de cada n puntos (--n)
    Every,
    /// Quita uno de cada n puntos (--n)
    Remove,
    /// Random sample (--fraction)
    Random,
    /// Muestra aleatoria hasta --density puntos por m²
    Density,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum OverlapArg {
    /// El valor del primer ráster de la lista
    First,
    /// El valor del último ráster de la lista
    Last,
    /// La media de los rásteres
    Mean,
    /// El mínimo
    Min,
    /// El máximo
    Max,
    /// La mediana
    Median,
    /// La suma
    Sum,
    /// Cuántos rásteres cubren la celda
    Count,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum SolarArg {
    /// Irradiación total (directa, difusa y reflejada), en kWh/m²
    Total,
    /// Solo la irradiación directa, en kWh/m²
    Direct,
    /// Solo la irradiación difusa, en kWh/m²
    Diffuse,
    /// Solo la irradiación reflejada por el entorno, en kWh/m²
    Reflected,
    /// Horas de sol directo en el periodo
    Hours,
    /// Índice de carga de calor de McCune y Keon (de 0 a 1), sin sombras
    HeatLoad,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum TerrainArg {
    /// Pendiente, en grados o en porcentaje (--percent)
    Slope,
    /// Orientación de la ladera, en grados desde el norte
    Aspect,
    /// Sombreado de 0 a 255 con la luz de --azimuth y --altitude
    Hillshade,
    /// Curvatura en planta (1/m)
    PlanCurvature,
    /// Curvatura de perfil (1/m)
    ProfileCurvature,
    /// Curvatura total (1/m)
    Curvature,
    /// Rugosidad: la celda más alta menos la más baja de la ventana de 3×3
    Roughness,
    /// Índice de rugosidad del terreno: media de las diferencias con las ocho vecinas
    Tri,
    /// Posición topográfica: altura menos la media del entorno de radio --radius
    Tpi,
    /// Profundidad de depresiones: lo que hay que rellenar para que el agua salga
    FillDepth,
    /// Acumulación de flujo (D8, o multidireccional con --multidirectional): superficie que vierte a cada celda, en m²
    FlowAccumulation,
    /// Índice topográfico de humedad ln(a / tan β)
    Twi,
    /// Red de drenaje: las celdas que drenan al menos --threshold m²
    Streams,
    /// Subcuencas: la cuenca de cada tramo de la red de drenaje
    Subbasins,
    /// MDT sin depresiones: desbastadas las que tienen salida cerca y rellenadas las demás
    Breached,
    /// Altura sobre el cauce (HAND): lo que sube cada celda sobre el cauce al que drena
    Hand,
    /// Apertura positiva: cuánto cielo ve la celda, hasta --radius (alta en cumbres)
    OpennessPositive,
    /// Apertura negativa: cuánto terreno la rodea por encima, hasta --radius (alta en vaguadas)
    OpennessNegative,
    /// Factor de visión del cielo, de 0 a 1, hasta --radius
    SkyView,
    /// Cuenca visual de un observador (--observer)
    Viewshed,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum BoundArg {
    /// El polígono convexo más pequeño que contiene los puntos
    Hull,
    /// El rectángulo girado de menor área
    Rectangle,
    /// El círculo más pequeño
    Circle,
    /// El rectángulo alineado con los ejes (la caja)
    Envelope,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum StatArg {
    /// Puntos por m²
    Density,
    /// Número de puntos
    Count,
    /// Elevación media
    MeanZ,
    /// Elevación máxima
    MaxZ,
    /// Elevación mínima
    MinZ,
    /// Diferencia entre la elevación máxima y la mínima
    RangeZ,
    /// Intensidad media
    MeanIntensity,
    /// Intensidad máxima
    MaxIntensity,
}

/// Opciones de selección de puntos comunes a las herramientas que leen la nube entera. Cómo se
/// comprime un ráster escrito por teselas.
#[derive(Args, Clone, Copy)]
struct TileArgs {
    /// Compresión de las teselas: auto (JPEG para imágenes de 8 bits y tres bandas, las ortofotos
    /// habituales; deflate en los demás casos), deflate (sin pérdidas) o jpeg (imágenes de 8 bits
    /// de 1 o 3 bandas)
    #[arg(long, value_enum, default_value_t = CompressArg::Auto)]
    compress: CompressArg,
    /// Calidad JPEG, de 1 a 100
    #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u8).range(1..=100))]
    quality: u8,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum CompressArg {
    /// JPEG en imágenes de 8 bits y tres bandas, deflate en los demás casos
    Auto,
    /// Sin pérdidas
    Deflate,
    /// Con pérdidas, para imágenes de 8 bits de una o tres bandas
    Jpeg,
}

impl TileArgs {
    fn compression(self) -> Option<hipso_core::tiled::Compression> {
        use hipso_core::tiled::Compression;
        match self.compress {
            CompressArg::Auto => None,
            CompressArg::Deflate => Some(Compression::Deflate),
            CompressArg::Jpeg => Some(Compression::Jpeg(self.quality)),
        }
    }
}

/// Los grupos de métricas que se suman a las de elevación, los mismos en «metrics» y en «clip»:
/// con ellos las muestras y las celdas llevan las mismas columnas.
#[derive(clap::Args, Clone, Debug)]
struct GroupArgs {
    /// Añade las métricas por estratos de altura y de intensidad
    #[arg(long)]
    strata: bool,
    /// Límites superiores de los estratos de altura
    #[arg(long, value_delimiter = ',', default_values_t = [0.15, 1.37, 5.0, 10.0, 20.0, 30.0])]
    strata_limits: Vec<f64>,
    /// Límites superiores de los estratos de intensidad
    #[arg(long, value_delimiter = ',', default_values_t = [0.15, 1.37])]
    int_strata_limits: Vec<f64>,
    /// Añade las métricas de estructura: fracción de huecos, índice de área foliar, diversidad de
    /// la altura del follaje, índice de complejidad vertical y altura de la base de la copa
    #[arg(long)]
    structure: bool,
    /// Estructura: grosor de las capas del perfil vertical
    #[arg(long, default_value_t = 1.0)]
    structure_layer: f64,
    /// Estructura: altura del perfil (los retornos por encima caen en su última capa)
    #[arg(long, default_value_t = 30.0)]
    structure_top: f64,
    /// Estructura: los retornos por debajo de esta altura cuentan como luz que llegó al suelo
    #[arg(long, default_value_t = 1.0)]
    gap_height: f64,
    /// Estructura: coeficiente de extinción del índice de área foliar
    #[arg(long, default_value_t = 0.5)]
    extinction: f64,
    /// Estructura: la base de la copa se busca por encima de esta altura
    #[arg(long, default_value_t = 2.0)]
    cbh_floor: f64,
    /// Estructura: una capa es copa cuando guarda esta proporción de los retornos de la capa más
    /// llena
    #[arg(long, default_value_t = 0.1)]
    cbh_share: f64,
    /// Añade las métricas de vóxel: la estructura vertical por capas de altura dentro de cada
    /// celda o muestra (relleno, altura máxima y media, entropía, huecos, LAI)
    #[arg(long)]
    voxel: bool,
    /// Vóxel: grosor de la capa (m)
    #[arg(long, default_value_t = 1.0)]
    voxel_dz: f64,
    /// Vóxel: altura (m) por encima de la cual los puntos no cuentan
    #[arg(long, default_value_t = 60.0)]
    voxel_max_height: f64,
    /// Vóxel: puntos que ocupan un vóxel
    #[arg(long, default_value_t = 1)]
    voxel_min_points: u32,
    /// Vóxel: los puntos por debajo de esta altura (m) son suelo para la fracción de huecos y el
    /// LAI
    #[arg(long, default_value_t = 1.0)]
    voxel_ground_height: f64,
    /// Vóxel: coeficiente de extinción de la luz del LAI
    #[arg(long, default_value_t = 0.5)]
    voxel_k: f64,
    /// Añade las métricas de los árboles de esta tabla (la que escribe «tree-metrics»): densidad,
    /// alturas, base y área de copa de los árboles cuya cima cae en cada celda o muestra
    #[arg(long)]
    trees: Option<PathBuf>,
}

impl GroupArgs {
    fn structure_params(&self) -> Option<hipso_core::metrics::StructureParams> {
        self.structure.then_some(hipso_core::metrics::StructureParams {
            layer: self.structure_layer,
            top: self.structure_top,
            gap_height: self.gap_height,
            k: self.extinction,
            cbh_floor: self.cbh_floor,
            cbh_share: self.cbh_share,
        })
    }

    /// Hace lo que dice la receta de otra salida de métricas: sus estratos y su estructura.
    fn follow(&mut self, r: &hipso_core::metricrecipe::MetricRecipe) {
        if !r.strata.is_empty() {
            self.strata = true;
            self.strata_limits = r.strata.clone();
            self.int_strata_limits = r.int_strata.clone();
        }
        if let Some(sp) = hipso_core::metricrecipe::structure_params(&r.structure) {
            self.structure = true;
            self.structure_layer = sp.layer;
            self.structure_top = sp.top;
            self.gap_height = sp.gap_height;
            self.extinction = sp.k;
            self.cbh_floor = sp.cbh_floor;
            self.cbh_share = sp.cbh_share;
        }
        if let Some(v) = hipso_core::metricrecipe::voxel_params(&r.voxel) {
            self.voxel = true;
            self.voxel_dz = v.dz;
            self.voxel_max_height = v.max_height;
            self.voxel_min_points = v.min_points;
            self.voxel_ground_height = v.ground_h;
            self.voxel_k = v.k;
        }
        if let Some(t) = r.extra("arboles") {
            self.trees = Some(PathBuf::from(t));
        }
    }

    fn voxel_params(&self) -> Option<hipso_core::voxelmetrics::VoxelParams> {
        self.voxel.then_some(hipso_core::voxelmetrics::VoxelParams {
            dz: self.voxel_dz,
            max_height: self.voxel_max_height,
            min_points: self.voxel_min_points,
            ground_h: self.voxel_ground_height,
            k: self.voxel_k,
        })
    }
}

/// La receta de la salida de métricas que se da con `--same-as`, si se da.
fn recipe_of_output(path: Option<&Path>) -> Result<Option<hipso_core::metricrecipe::MetricRecipe>> {
    let Some(p) = path else { return Ok(None) };
    hipso_core::metricrecipe::load(p)?
        .ok_or_else(|| {
            hipso_core::Error::Param(format!(
                "«{}» no lleva su receta (se calculó con una versión anterior): vuelve a calcularla",
                p.display()
            ))
        })
        .map(Some)
}

/// Con qué puntos y sobre qué alturas se miden las métricas, los mismos en «metrics» y en «clip»
/// (para que las muestras de un modelo y las celdas de su mapa se midan igual).
#[derive(clap::Args, Clone, Debug)]
struct SameArgs {
    /// Calcula con las mismas opciones con que se calculó otra salida de métricas (la receta que
    /// lleva dentro o a su lado): clases, retornos, límites de altura, alturas, corte de cobertura,
    /// altura mínima, estratos y estructura. Lo que dé aquí no la cambia
    #[arg(long, value_name = "SALIDA")]
    same_as: Option<PathBuf>,
    /// La nube ya trae alturas sobre el suelo: no hace falta MDT
    #[arg(long, conflicts_with = "raw")]
    normalized: bool,
    /// Usa las cotas originales de los puntos, sin normalizar
    #[arg(long)]
    raw: bool,
    /// Deja pasar el ruido (clases 7 y 18) en las métricas; por defecto se descarta
    #[arg(long)]
    keep_noise: bool,
}

impl SameArgs {
    fn heights(&self) -> hipso_core::metricrecipe::Heights {
        use hipso_core::metricrecipe::Heights;
        if self.normalized {
            Heights::Normalized
        } else if self.raw {
            Heights::Raw
        } else {
            Heights::Dtm
        }
    }

    fn recipe(&self) -> Result<Option<hipso_core::metricrecipe::MetricRecipe>> {
        let Some(p) = &self.same_as else { return Ok(None) };
        hipso_core::metricrecipe::load(p)?
            .ok_or_else(|| {
                hipso_core::Error::Param(format!(
                    "«{}» no lleva su receta (se calculó con una versión anterior): vuelve a calcularla",
                    p.display()
                ))
            })
            .map(Some)
    }
}

#[derive(Args)]
struct SelArgs {
    /// Clases que se conservan: 2,5 o ~7,18 para todas menos esas
    #[arg(long)]
    class: Option<String>,
    /// Retornos que se conservan: A, F, L o números (p. ej. 1,2)
    #[arg(long)]
    returns: Option<String>,
    /// Elevación mínima (m) de los puntos que se usan
    #[arg(long, allow_negative_numbers = true)]
    zmin: Option<f64>,
    /// Elevación máxima (m) de los puntos que se usan
    #[arg(long, allow_negative_numbers = true)]
    zmax: Option<f64>,
    /// Conserva un punto de cada tantos
    #[arg(long, default_value_t = 1)]
    decimate: u64,
}

impl SelArgs {
    fn filter(&self) -> Result<hipso_core::filter::Filter> {
        use hipso_core::filter::{ClassSel, Filter, ReturnSel};
        Ok(Filter {
            classes: self
                .class
                .as_deref()
                .map_or(Ok(ClassSel::all()), ClassSel::parse)?,
            returns: self
                .returns
                .as_deref()
                .map_or(Ok(ReturnSel::all()), ReturnSel::parse)?,
            zmin: self.zmin,
            zmax: self.zmax,
            decimate: self.decimate,
            skip_noise: false,
        })
    }
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum SegArg {
    /// Crecimiento de regiones desde las cimas (Dalponte y Coomes, 2016)
    Dalponte,
    /// Polígonos de Voronoi acotados por la altura de cada árbol (Silva et al., 2016)
    Silva,
    /// Cuencas (watershed) sobre el CHM invertido
    Watershed,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum FormatArg {
    /// Solo la capa vectorial (GeoPackage; shapefile con --shapefile)
    Vector,
    /// Solo tabla de texto (lo mejor para ejecuciones muy grandes)
    Csv,
    /// Both
    Both,
}

#[derive(Clone, Copy, ValueEnum)]
enum FloodRelative {
    /// Sobre la celda más baja del modelo
    Min,
    /// Sobre la elevación de la primera semilla
    Seed,
}

#[derive(Clone, Copy, ValueEnum)]
enum CalcDtype {
    /// Decimal de 32 bits
    F32,
    /// Entero sin signo de 8 bits
    U8,
    /// Entero sin signo de 16 bits
    U16,
}

#[derive(Clone, Copy, ValueEnum)]
enum PolyOverlapArg {
    /// La superficie común se queda con el polígono de mayor superficie
    Larger,
    /// La superficie común se queda con el polígono de menor superficie
    Smaller,
    /// La superficie común se queda con el que está antes en la tabla
    First,
    /// No se tocan los solapes
    None,
}

#[derive(Clone, Copy, ValueEnum)]
enum AlignResample {
    /// Según los datos: vecino más cercano (o moda al reducir) en rásteres de enteros; media si las celdas de salida son mayores que las de entrada; bilineal en los demás casos
    Auto,
    /// Para clases e identificadores
    Nearest,
    /// Interpolación bilineal (superficies continuas)
    Bilinear,
    /// Media de las celdas que cubre cada celda nueva
    Average,
    /// Cubic convolution (smooth surfaces)
    Cubic,
    /// Valor más frecuente (clases, al reducir)
    Mode,
}

#[derive(Clone, Copy, ValueEnum)]
enum ObiaMethod {
    /// Fusión multirresolución de manchas
    Merge,
    /// Celdas conectadas con un valor dentro de un rango
    Mask,
}

#[derive(Clone, Copy, ValueEnum)]
enum MlMethod {
    /// Bosque aleatorio (Breiman 2001)
    Forest,
    /// Gradient boosting de árboles, como XGBoost (Chen y Guestrin 2016)
    Boost,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum MlTarget {
    /// El campo nombra una clase (texto o número)
    Class,
    /// El campo es un número que se estima
    Value,
}

#[derive(Clone, Copy, ValueEnum)]
enum MlSplit {
    /// Todos los píxeles de un polígono van al mismo lado (el reparto honesto)
    Element,
    /// Bloques cuadrados de la rejilla enteros a un lado
    Block,
    /// Píxel a píxel al azar: infla la exactitud si las muestras son polígonos
    Cell,
}

#[derive(Clone, Copy, ValueEnum)]
enum MlGrouping {
    /// k-medias con un número fijo de grupos
    Kmeans,
    /// ISODATA: parte de k-medias y divide o une grupos hasta ajustar su número
    Isodata,
}

#[derive(Clone, Copy, ValueEnum)]
enum MlExtent {
    /// Solo donde hay datos de todos los rásteres
    Intersection,
    /// Donde hay datos de alguno
    Union,
}

/// La rejilla común sobre la que se igualan los rásteres de un trabajo de aprendizaje automático.
#[derive(Args)]
struct MlGrid {
    /// Celda de la rejilla: fine (la del ráster de celda más pequeña), coarse (la del de celda más
    /// grande) o un número en las unidades del sistema
    #[arg(long, default_value = "fine")]
    cell: String,
    /// Zona que cubre la rejilla
    #[arg(long, value_enum, default_value_t = MlExtent::Intersection)]
    extent: MlExtent,
    /// Código EPSG de la rejilla; por defecto: el que comparten más rásteres
    #[arg(long)]
    epsg: Option<u16>,
    /// Valor de los rásteres que significa sin datos
    #[arg(long)]
    src_nodata: Option<f32>,
}

impl MlGrid {
    fn spec(&self, inputs: Vec<PathBuf>) -> hipso_core::Result<hipso_core::ml::frame::StackSpec> {
        use hipso_core::ml::frame::{CellChoice, StackSpec};
        let mut spec = StackSpec::new(
            inputs
                .into_iter()
                .map(|path| hipso_core::rastertools::Source { path, bands: Vec::new() })
                .collect(),
        );
        spec.cell = match self.cell.trim().to_lowercase().as_str() {
            "fine" | "fina" => CellChoice::Finest,
            "coarse" | "gruesa" => CellChoice::Coarsest,
            n => match n.replace(',', ".").parse::<f64>() {
                Ok(v) if v > 0.0 => CellChoice::Fixed(v),
                _ => {
                    return Err(hipso_core::Error::Param(format!(
                        "la celda debe ser fine, coarse o un número positivo, no «{}»",
                        self.cell
                    )));
                }
            },
        };
        spec.extent = match self.extent {
            MlExtent::Intersection => hipso_core::rastertools::Extent::Intersection,
            MlExtent::Union => hipso_core::rastertools::Extent::Union,
        };
        spec.epsg = self.epsg;
        spec.src_nodata = self.src_nodata;
        Ok(spec)
    }
}

/// Los formatos pedidos, o los que implica el nombre de la salida (`.csv`: texto; si no,
/// vectorial).
fn formats_of(arg: Option<FormatArg>, path: &Path) -> paths::Formats {
    match arg {
        Some(FormatArg::Vector) => paths::Formats {
            vector: true,
            csv: false,
        },
        Some(FormatArg::Csv) => paths::Formats {
            vector: false,
            csv: true,
        },
        Some(FormatArg::Both) => paths::Formats {
            vector: true,
            csv: true,
        },
        None => paths::Formats::from_path(path),
    }
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum TransformArg {
    /// Sin transformación
    None,
    /// Logaritmo de la respuesta
    LogResponse,
    /// Logaritmo de la respuesta y de las métricas (una ley de potencias)
    LogBoth,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ModelEngine {
    /// Regresión lineal múltiple con elección de métricas
    Linear,
    /// Bosque aleatorio de regresión: usa todas las métricas, sin transformarlas
    Forest,
    /// Gradient boosting de árboles (como XGBoost): usa todas las métricas, sin transformarlas
    Boost,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum CriterionArg {
    /// Criterio de información bayesiano (BIC): castiga más los modelos con muchas métricas
    Bic,
    /// Criterio de Akaike corregido para muestras pequeñas (AICc)
    Aicc,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum SmoothArg {
    /// Media de la ventana
    Mean,
    /// Mediana de la ventana
    Median,
    /// Suavizado gaussiano
    Gaussian,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum ShapeArg {
    /// Ventana circular
    Circle,
    /// Ventana cuadrada
    Square,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum SurfaceMethod {
    /// Elevación media de los puntos de suelo por celda (en flujo, una pasada)
    Mean,
    /// Triangulación de Delaunay (TIN) de los puntos de suelo (por defecto)
    Tin,
    /// Ponderación por el inverso de la distancia de los puntos de suelo más próximos
    Idw,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum DsmArg {
    /// Punto más alto de cada celda (en flujo, una pasada)
    Max,
    /// TIN por el punto más alto de cada celda (por defecto)
    Tin,
    /// Ponderación por el inverso de la distancia de los puntos más altos de las celdas
    Idw,
}

#[derive(Args)]
struct GroundArgs {
    /// Cómo se encuentran los puntos de suelo (classify: kraus; dtm: classes, la clase 2 que ya
    /// trae la nube)
    #[arg(long, value_enum)]
    ground: Option<GroundMethod>,
    /// Kraus-Pfeifer: tamaño de celda de las superficies intermedias del filtro
    #[arg(long, default_value_t = 5.0)]
    filter_cell: f64,
    /// Kraus-Pfeifer: número de iteraciones del filtro
    #[arg(long, default_value_t = 5)]
    iterations: u32,
    /// Kraus-Pfeifer: desplazamiento g de la función de peso (los residuos por debajo pesan 1);
    /// también --kp-g
    #[arg(long, visible_alias = "kp-g", default_value_t = -2.0, allow_negative_numbers = true)]
    g: f64,
    /// Kraus-Pfeifer: anchura w de la función de peso por encima de g (los residuos por encima de g
    /// + w pesan 0); también --kp-w
    #[arg(long, visible_alias = "kp-w", default_value_t = 2.5)]
    w: f64,
    /// Kraus-Pfeifer: pendiente a de la función de peso; también --kp-a
    #[arg(long, visible_alias = "kp-a", default_value_t = 1.0)]
    a: f64,
    /// Kraus-Pfeifer: pendiente b de la función de peso; también --kp-b
    #[arg(long, visible_alias = "kp-b", default_value_t = 4.0)]
    b: f64,
    /// Kraus-Pfeifer: suelo = a esta distancia de la superficie final (por defecto: residuo <= g +
    /// w)
    #[arg(long)]
    tolerance: Option<f64>,
    /// MCC: tamaño de celda del dominio de escala 2 (aproximadamente el espaciado de los puntos)
    #[arg(long, default_value_t = 1.5)]
    mcc_spacing: f64,
    /// MCC: umbral de curvatura (m) por encima del cual un punto deja de ser suelo
    #[arg(long, default_value_t = 0.3)]
    mcc_threshold: f64,
    /// CSF: distancia entre las partículas de la tela
    #[arg(long, default_value_t = 0.5)]
    csf_resolution: f64,
    /// CSF: rigidez, de 1 (terreno escarpado) a 3 (llano)
    #[arg(long, default_value_t = 1)]
    csf_rigidness: u8,
    /// CSF: altura sobre la tela hasta la que los puntos son suelo
    #[arg(long, default_value_t = 0.5)]
    csf_threshold: f64,
    /// PMF: mayor tamaño de ventana (m) de la apertura morfológica progresiva
    #[arg(long, default_value_t = 20.0)]
    pmf_window: f64,
    /// PMF: pendiente del terreno (subida sobre recorrido) que tolera el filtro
    #[arg(long, default_value_t = 1.0)]
    pmf_slope: f64,
    /// SMRF: lado de celda (m) de las superficies que se comparan
    #[arg(long, default_value_t = 1.0)]
    smrf_cell: f64,
    /// SMRF: mayor radio de ventana (mayor que el edificio más grande)
    #[arg(long, default_value_t = 18.0)]
    smrf_window: f64,
    /// SMRF: pendiente más empinada del terreno (subida sobre recorrido)
    #[arg(long, default_value_t = 0.15)]
    smrf_slope: f64,
    /// SMRF: umbral de altura entre un punto y la superficie
    #[arg(long, default_value_t = 0.5)]
    smrf_threshold: f64,
    /// SMRF: se suma al umbral por unidad de pendiente
    #[arg(long, default_value_t = 1.25)]
    smrf_scalar: f64,
    /// Axelsson: lado de las celdas cuyos puntos más bajos siembran el TIN (mayor que cualquier
    /// edificio)
    #[arg(long, default_value_t = 20.0)]
    axelsson_seed_cell: f64,
    /// Axelsson: ángulo máximo (grados) entre un punto y el plano de la triangulación para aceptarlo como suelo
    #[arg(long, default_value_t = 8.0)]
    axelsson_angle: f64,
    /// Axelsson: distancia máxima (m) de un punto al plano de la triangulación para aceptarlo como suelo
    #[arg(long, default_value_t = 1.4)]
    axelsson_dist: f64,
    /// Axelsson: los puntos a esta distancia (m) de un triángulo son suelo sea cual sea el ángulo
    #[arg(long, default_value_t = 0.10)]
    axelsson_flat: f64,
}

fn parse_rule(text: &str) -> std::result::Result<ClassRule, String> {
    ClassRule::parse(text).map_err(|e| e.to_string())
}

#[derive(Args)]
struct StepArgs {
    #[command(flatten)]
    ground: GroundArgs,
    /// Aparta antes que nada, como clase 12 (solape), los puntos de las pasadas que solapan con
    /// otra: donde varias pasadas cubren una celda, la de menor ángulo de barrido medio se la queda
    #[arg(long)]
    overlap: bool,
    /// Solape: lado de celda en metros
    #[arg(long, default_value_t = 5.0)]
    overlap_cell: f64,
    /// Clasifica primero el ruido (clase 7) con este método
    #[arg(long, value_enum)]
    noise: Option<NoiseMethod>,
    /// Ruido (sor): número de vecinos con los que se calcula la distancia media de cada punto
    #[arg(long, default_value_t = 10)]
    sor_k: usize,
    /// Ruido (sor): desviaciones típicas por encima de la distancia media
    #[arg(long, default_value_t = 3.0)]
    sor_m: f64,
    /// Ruido (isolated): tamaño de celda en x e y
    #[arg(long, default_value_t = 4.0)]
    noise_step: f64,
    /// Ruido (isolated): tamaño de celda en z
    #[arg(long, default_value_t = 4.0)]
    noise_step_z: f64,
    /// Ruido (elm): lado de celda en metros
    #[arg(long, default_value_t = 10.0)]
    elm_cell: f64,
    /// Ruido (elm): metros por debajo del siguiente punto de su celda y de los puntos más bajos de
    /// las celdas vecinas que debe estar el punto más bajo de una celda para ser ruido bajo
    #[arg(long, default_value_t = 3.0)]
    elm_threshold: f64,
    /// Ruido: el mayor número de otros puntos alrededor de un punto que aún se llama aislado
    #[arg(long, default_value_t = 5)]
    isolated: u32,
    /// Clasifica la vegetación por altura sobre el suelo: baja (3), media (4) y alta (5)
    #[arg(long)]
    vegetation: bool,
    /// Clasifica los cables (14): líneas casi horizontales muy por encima del suelo
    #[arg(long)]
    wires: bool,
    /// Clasifica los postes y torres (15): estructuras estrechas y aisladas que se elevan del suelo
    #[arg(long)]
    poles: bool,
    /// Cables: altura mínima sobre el suelo (m)
    #[arg(long, default_value_t = 5.0)]
    wire_min_height: f64,
    /// Cables: radio del entorno con el que se mira la forma de cada punto (m; 0: según el espaciado
    /// de los puntos)
    #[arg(long, default_value_t = 0.0)]
    wire_radius: f64,
    /// Cables: linealidad mínima del entorno (0 a 1)
    #[arg(long, default_value_t = 0.7)]
    wire_linearity: f64,
    /// Cables: mayor pendiente de la línea (0 horizontal, 1 vertical)
    #[arg(long, default_value_t = 0.5)]
    wire_max_slope: f64,
    /// Cables: mayor número de puntos alrededor de un punto de cable
    #[arg(long, default_value_t = 1000)]
    wire_max_neighbours: usize,
    /// Cables: mayor anchura del entorno a través de la línea (m; 0: según el radio)
    #[arg(long, default_value_t = 0.0)]
    wire_max_width: f64,
    /// Cables: longitud mínima de una cadena de puntos de cable (m)
    #[arg(long, default_value_t = 10.0)]
    wire_min_length: f64,
    /// Cables: lo recta que debe ser una cadena (longitud sobre anchura)
    #[arg(long, default_value_t = 10.0)]
    wire_min_straightness: f64,
    /// Cables: lado de los vóxeles a los que se reducen los puntos antes de mirar su forma (m)
    #[arg(long, default_value_t = 0.05)]
    wire_voxel: f64,
    /// Cables: mayor hueco (m) que se salva al unir trozos de conductor en fila (0: no se unen)
    #[arg(long, default_value_t = 15.0)]
    wire_link_gap: f64,
    /// Cables: lado (m) de los vóxeles con que se buscan trozos finos y sueltos de conductor (0: no
    /// se buscan)
    #[arg(long, default_value_t = 0.5)]
    wire_piece_voxel: f64,
    /// Cables: longitud mínima de un trozo fino de conductor (m)
    #[arg(long, default_value_t = 1.2)]
    wire_piece_min_length: f64,
    /// Cables: mayor desviación típica (m) de un trozo fino a través de su dirección
    #[arg(long, default_value_t = 0.12)]
    wire_piece_max_width: f64,
    /// Cables: mínimo de puntos de un trozo fino de conductor
    #[arg(long, default_value_t = 6)]
    wire_piece_min_points: usize,
    /// Cables: un trozo fino de conductor cuelga solo: a menos de esta distancia (m) no hay más que
    /// unos pocos vóxeles de otros grupos (0: no se comprueba)
    #[arg(long, default_value_t = 1.0)]
    wire_piece_isolation: f64,
    /// Cables: cuántos vóxeles de otros grupos tolera un trozo fino a esa distancia
    #[arg(long, default_value_t = 12)]
    wire_piece_max_others: usize,
    /// Postes: altura mínima sobre el suelo de los puntos de una estructura (m)
    #[arg(long, default_value_t = 2.0)]
    pole_min_height: f64,
    /// Postes: los puntos más cercanos que esto pertenecen a la misma estructura (m)
    #[arg(long, default_value_t = 1.5)]
    pole_radius: f64,
    /// Postes: mayor anchura de la estructura (m)
    #[arg(long, default_value_t = 8.0)]
    pole_max_width: f64,
    /// Postes: lo mínimo que debe elevarse la estructura (m)
    #[arg(long, default_value_t = 6.0)]
    pole_min_extent: f64,
    /// Postes: longitud (m) de la cabeza de una torre vista como una cruceta aislada (0: no se busca)
    #[arg(long, default_value_t = 12.0)]
    pole_head_length: f64,
    /// Postes: lo que debe elevarse un poste fino (m; 0: no se buscan)
    #[arg(long, default_value_t = 3.0)]
    pole_thin_extent: f64,
    /// Postes: con cables en la tesela, solo cuentan las estructuras a menos de esta distancia (m)
    /// de un cable, y se buscan las torres de la línea (0: no se usan los cables)
    #[arg(long, default_value_t = 10.0)]
    pole_wire_reach: f64,
    /// Clasifica las carreteras (11): suelo liso, llano y oscuro (intensidad baja)
    #[arg(long)]
    roads: bool,
    /// Clasifica el agua (9): regiones extensas y niveladas de suelo oscuro de retorno único
    #[arg(long)]
    water: bool,
    /// Clasifica por reglas, al final y en orden. Se repite para varias reglas. Partes, separadas
    /// por `;`: to=CLASE (obligatoria), from=1,2 (o ~7), returns=F|L|A|1..9, angle=25..90 (grados
    /// absolutos; `angle=25` es 25 o más), height=0.5..2 (m sobre el suelo), intensity=0..100 y la
    /// forma del entorno dentro de radius=1 (m): slope=60.. (grados), planarity, linearity,
    /// sphericity (0 a 1), roughness (m), neighbours (número). Por ejemplo: `angle=25;to=12` o
    /// `from=1;height=0.5..2;to=4`
    #[arg(long = "rule", value_parser = parse_rule)]
    rules: Vec<ClassRule>,
    /// Clasifica edificios (6) y vegetación alta (5), y quita los tejados del suelo
    #[arg(long)]
    buildings: bool,
    /// Lee más de estas opciones de un archivo de texto, una o varias por línea (`#` inicia una
    /// línea de comentario): una clasificación escrita una vez y ejecutada en cualquier hoja o
    /// bloque. Las opciones del archivo van donde está `--recipe`, de modo que no pueden repetirse
    /// en la línea de comandos, salvo `--rule`
    #[arg(long, value_name = "FILE")]
    #[allow(dead_code)] // se lee antes de analizar, en expand_recipes
    recipe: Option<PathBuf>,
    /// Edificios: altura sobre el terreno a partir de la cual los puntos son edificios o árboles
    #[arg(long, default_value_t = 2.5)]
    building_offset: f64,
    /// Edificios: el mayor edificio esperado (m); fija el tamaño de la ventana con la que se separa el suelo de los tejados
    #[arg(long, default_value_t = 60.0)]
    building_window: f64,
    /// Edificios: la menor planta (en unidades cuadradas del mapa) que se acepta como edificio
    #[arg(long, default_value_t = 40.0)]
    building_area: f64,
    /// Lado (m) de las teselas en que se divide cada hoja para clasificarla en paralelo
    #[arg(long, default_value_t = 250.0)]
    tile: f64,
    /// Margen que se lee alrededor de cada tesela (elevado a la mitad de la ventana de edificios al
    /// clasificar edificios)
    #[arg(long, default_value_t = 30.0)]
    buffer: f64,
    /// Hilos (0: uno por núcleo)
    #[arg(long, default_value_t = 0)]
    threads: usize,
}

impl StepArgs {
    /// Lo que distingue los productos de estos ajustes en el nombre de un archivo.
    fn tag(&self) -> String {
        self.tag_with(GroundMethod::Kraus)
    }

    fn tag_with(&self, default: GroundMethod) -> String {
        let g = match self.ground.ground.unwrap_or(default) {
            GroundMethod::Kraus => "",
            GroundMethod::Mcc => "_mcc",
            GroundMethod::Csf => "_csf",
            GroundMethod::Pmf => "_pmf",
            GroundMethod::Smrf => "_smrf",
            GroundMethod::Axelsson => "_axelsson",
            GroundMethod::Classes => "_clase2",
        };
        let n = match self.noise {
            None => "",
            Some(NoiseMethod::Isolated) => "_aislados",
            Some(NoiseMethod::Sor) => "_sor",
            Some(NoiseMethod::Elm) => "_elm",
        };
        format!(
            "{g}{n}{}{}",
            if self.buildings { "_edif" } else { "" },
            self.extras().tag()
        )
    }

    fn steps(&self) -> Steps {
        self.steps_with(GroundMethod::Kraus)
    }

    fn extras(&self) -> hipso_core::extras::Extras {
        use hipso_core::extras::{Extras, PoleParams, RoadParams, VegParams, WaterParams, WireParams};
        Extras {
            vegetation: self.vegetation.then(VegParams::default),
            wires: self.wires.then_some(WireParams {
                min_height: self.wire_min_height,
                radius: self.wire_radius,
                linearity: self.wire_linearity,
                max_slope: self.wire_max_slope,
                max_neighbours: self.wire_max_neighbours,
                max_width: self.wire_max_width,
                min_length: self.wire_min_length,
                min_straightness: self.wire_min_straightness,
                voxel: self.wire_voxel,
                link_gap: self.wire_link_gap,
                piece_voxel: self.wire_piece_voxel,
                piece_min_length: self.wire_piece_min_length,
                piece_max_width: self.wire_piece_max_width,
                piece_min_points: self.wire_piece_min_points,
                piece_isolation: self.wire_piece_isolation,
                piece_max_others: self.wire_piece_max_others,
            }),
            poles: self.poles.then_some(PoleParams {
                min_height: self.pole_min_height,
                radius: self.pole_radius,
                max_width: self.pole_max_width,
                min_extent: self.pole_min_extent,
                head_length: self.pole_head_length,
                thin_extent: self.pole_thin_extent,
                wire_reach: self.pole_wire_reach,
            }),
            roads: self.roads.then(RoadParams::default),
            water: self.water.then(WaterParams::default),
        }
    }

    fn steps_with(&self, default: GroundMethod) -> Steps {
        let g = &self.ground;
        Steps {
            overlap: self.overlap.then_some(self.overlap_cell),
            noise: self.noise.map(|m| match m {
                NoiseMethod::Isolated => Noise::Isolated(NoiseParams {
                    step_xy: self.noise_step,
                    step_z: self.noise_step_z,
                    isolated: self.isolated,
                }),
                NoiseMethod::Sor => Noise::Sor {
                    k: self.sor_k,
                    m: self.sor_m,
                },
                NoiseMethod::Elm => Noise::Elm {
                    cell: self.elm_cell,
                    threshold: self.elm_threshold,
                },
            }),
            ground: match g.ground.unwrap_or(default) {
                GroundMethod::Kraus => Ground::Fusion(self.ground_params()),
                GroundMethod::Mcc => Ground::Mcc(MccParams {
                    spacing: g.mcc_spacing,
                    threshold: g.mcc_threshold,
                }),
                GroundMethod::Csf => Ground::Csf(CsfParams {
                    resolution: g.csf_resolution,
                    rigidness: g.csf_rigidness,
                    threshold: g.csf_threshold,
                    ..Default::default()
                }),
                GroundMethod::Pmf => Ground::Pmf(PmfParams {
                    max_window: g.pmf_window,
                    slope: g.pmf_slope,
                    ..Default::default()
                }),
                GroundMethod::Smrf => Ground::Smrf(SmrfParams {
                    cell: g.smrf_cell,
                    max_window: g.smrf_window,
                    slope: g.smrf_slope,
                    threshold: g.smrf_threshold,
                    scalar: g.smrf_scalar,
                }),
                GroundMethod::Axelsson => Ground::Axelsson(AxelssonParams {
                    seed_cell: g.axelsson_seed_cell,
                    iter_angle: g.axelsson_angle,
                    iter_dist: g.axelsson_dist,
                    flat_tolerance: g.axelsson_flat,
                    ..Default::default()
                }),
                GroundMethod::Classes => Ground::Classes,
            },
            buildings: self.buildings.then(|| BuildingParams {
                offset: self.building_offset,
                window: self.building_window,
                min_area: self.building_area,
                ..Default::default()
            }),
            extras: self.extras(),
            rules: self.rules.clone(),
        }
    }

    fn ground_params(&self) -> GroundParams {
        let g = &self.ground;
        GroundParams {
            filter_cell: g.filter_cell,
            g: g.g,
            w: g.w,
            a: g.a,
            b: g.b,
            iterations: g.iterations,
            tolerance: g.tolerance,
        }
    }

    fn tiling(&self) -> Tiling {
        let buffer = if self.buildings {
            self.buffer.max(self.building_window / 2.0)
        } else {
            self.buffer
        };
        Tiling {
            size: self.tile,
            buffer,
            threads: self.threads,
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Informe completo de archivos LAS/LAZ: cabecera, clases, retornos, densidad, avisos
    Info {
        /// Archivos LAS o LAZ de los que se saca el informe
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    /// Revisa una entrega de hojas solo con sus cabeceras (no se lee ningún punto): mismo sistema
    /// de coordenadas, hojas repetidas, solapes, huecos dentro del bloque. Una carpeta equivale a
    /// sus LAS/LAZ.
    Catalog {
        /// Archivos LAS/LAZ (o carpetas con ellos) de la entrega que se revisa
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Cuánto (m) pueden solaparse las hojas o quedarse cortas unas de otras sin que cuente
        #[arg(long, default_value_t = 1.0)]
        tolerance: f64,
    },
    /// Clasifica ruido, suelo y edificios, tesela a tesela en paralelo, y escribe los puntos
    Classify {
        /// Nubes LAS o LAZ que clasificar; cada una es una hoja
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// LAS de salida, o LAZ si termina en .laz; por defecto:
        /// <resultados>/<entrada>_clasif<ajustes>
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Lee las hojas que estén a menos de tantos metros de cada hoja como contexto, de modo que
        /// sus bordes salgan como saldrían de todo el bloque, y escribe solo los puntos de la
        /// propia hoja (0: cada hoja por separado)
        #[arg(long, default_value_t = 50.0)]
        neighbors: f64,
        #[command(flatten)]
        steps: StepArgs,
    },
    /// MDT como GeoTIFF, uno por hoja. Por defecto: la clase de suelo (2) que ya trae la nube;
    /// --ground prueba otro método
    Dtm {
        /// Nubes LAS o LAZ de las que se calcula el MDT; cada una da un GeoTIFF
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// GeoTIFF de salida; por defecto: <resultados>/<entrada>_mdt_<celda>m<ajustes>.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tamaño de celda del MDT
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Cómo reciben su elevación las celdas
        #[arg(long, value_enum, default_value_t = SurfaceMethod::Tin)]
        surface: SurfaceMethod,
        /// Suaviza el MDT con una ventana de este tamaño en unidades del mapa (0: nada)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// Suavizado del modelo: media, mediana o gaussiano
        #[arg(long, value_enum, default_value_t = SmoothArg::Mean)]
        smoothing: SmoothArg,
        /// Une además los MDT de las hojas en un mosaico (por defecto cada hoja conserva el suyo)
        #[arg(long)]
        mosaic: bool,
        /// Líneas de ruptura que debe seguir el MDT (capa de líneas o polígonos): con
        /// elevaciones (PolylineZ) fijan la altura; sin ellas, toman el suelo más bajo a su lado
        #[arg(long)]
        breaklines: Option<PathBuf>,
        /// Hace el MDT de cada hoja con las hojas que estén a menos de tantos metros de ella,
        /// recortado a su propia extensión: sin costura en los bordes de las hojas (0: cada hoja
        /// por separado)
        #[arg(long, default_value_t = 50.0)]
        neighbors: f64,
        #[command(flatten)]
        steps: StepArgs,
    },
    /// Modelo de altura de copas como GeoTIFF, uno por hoja
    Chm {
        /// Nubes LAS o LAZ de las que se calcula el CHM; cada una da un GeoTIFF
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Modelo del suelo (GeoTIFF o rejilla ASCII); por defecto: el MDT más reciente hecho con
        /// esta misma nube
        /// Con varias nubes puede repetirse, un MDT por hoja: se emparejan por el nombre
        #[arg(long)]
        dtm: Vec<PathBuf>,
        /// GeoTIFF de salida; por defecto: <resultados>/<entrada>_chm_<celda>m.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tamaño de celda del CHM (m)
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Deja vacías las celdas sin puntos (método max)
        #[arg(long)]
        no_fill: bool,
        /// Punto más alto por celda, o pila de TIN sin picos (Khosravipour et al., 2014)
        #[arg(long, value_enum, default_value_t = ChmMethod::Max)]
        method: ChmMethod,
        /// Sin picos: arista de triángulo más larga en las capas por encima de 0
        #[arg(long, default_value_t = 1.0)]
        max_edge: f64,
        /// Sin picos: tamaño de tesela
        #[arg(long, default_value_t = 250.0)]
        tile: f64,
        /// Sin picos: hilos (0: uno por núcleo)
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Suaviza el CHM con una ventana de este tamaño en unidades del mapa (0: nada)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// Suavizado del modelo: media, mediana o gaussiano
        #[arg(long, value_enum, default_value_t = SmoothArg::Mean)]
        smoothing: SmoothArg,
        /// Une además los CHM de las hojas en un mosaico (por defecto cada hoja conserva el suyo)
        #[arg(long)]
        mosaic: bool,
        /// Lee las hojas que estén a menos de tantos metros de cada hoja como contexto, de modo que
        /// sus bordes salgan como saldrían de todo el bloque, y escribe solo los puntos de la
        /// propia hoja (0: cada hoja por separado)
        #[arg(long, default_value_t = 50.0)]
        neighbors: f64,
    },
    /// Modelo digital de superficie (retornos más altos) como GeoTIFF, uno por hoja
    Dsm {
        /// Nubes LAS o LAZ de las que se calcula el MDS; cada una da un GeoTIFF
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// GeoTIFF de salida (solo una entrada); por defecto:
        /// <resultados>/<entrada>_mds_<celda>m_<método>.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tamaño de celda del MDS (m)
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Cómo se calcula la superficie: punto más alto por celda o TIN de los primeros retornos
        #[arg(long, value_enum, default_value_t = DsmArg::Tin)]
        method: DsmArg,
        /// Deja vacías las celdas sin puntos (método max)
        #[arg(long)]
        no_fill: bool,
        /// Tamaño de tesela (métodos tin e idw)
        #[arg(long, default_value_t = 250.0)]
        tile: f64,
        /// Hilos (0: uno por núcleo)
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Suaviza con una ventana de este tamaño en unidades del mapa (0: nada)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// Suavizado del modelo: media, mediana o gaussiano
        #[arg(long, value_enum, default_value_t = SmoothArg::Mean)]
        smoothing: SmoothArg,
        /// Lee las hojas que estén a menos de tantos metros de cada hoja como contexto, de modo que
        /// sus bordes salgan como saldrían de todo el bloque, y escribe solo los puntos de la
        /// propia hoja (0: cada hoja por separado)
        #[arg(long, default_value_t = 50.0)]
        neighbors: f64,
    },
    /// Árboles individuales a partir de un modelo de altura de copas: cimas (máximos locales),
    /// copas (Dalponte, Silva o cuenca), polígonos, treeID por punto y comprobación con datos de
    /// campo
    Trees {
        /// Modelo de altura de copas (GeoTIFF o rejilla ASCII)
        chm: PathBuf,
        /// Modelos de copas de las hojas vecinas de esta (se repite para cada una): los árboles se
        /// buscan en esta hoja ampliada con --margin con lo que tienen allí, y solo se conservan
        /// los árboles con su cima en esta hoja, de modo que un árbol en el borde de una hoja se
        /// encuentra una sola vez y entero
        #[arg(long)]
        around: Vec<PathBuf>,
        /// Hasta dónde (m) se mira en las hojas vecinas
        #[arg(long, default_value_t = 30.0)]
        margin: f64,
        /// Cimas de los árboles (.gpkg o .shp, o .csv si se da uno); por defecto:
        /// <resultados>/<chm>_arboles_<método>.gpkg (nunca un archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Escribe además el ráster de copas (identificadores de árbol)
        #[arg(long)]
        crowns: bool,
        /// Escribe además los polígonos de copa como capa
        #[arg(long)]
        crowns_shp: bool,
        /// Escribe además las cimas de los árboles como puntos 3D
        #[arg(long)]
        tops_shp: bool,
        /// Copia esta nube añadiendo un atributo treeID (LAS/LAZ), en <resultados>/<nube>_treeid
        #[arg(long)]
        cloud: Option<PathBuf>,
        /// Cimas dadas a mano: CSV con líneas x,y (en lugar de buscarlas)
        #[arg(long)]
        tops_file: Option<PathBuf>,
        /// Altura mínima (m) de una cima para contarla como árbol
        #[arg(long, default_value_t = 2.0)]
        hmin: f64,
        /// Diámetro de ventana = a + b h + c h² (unidades del mapa)
        #[arg(long, default_value_t = 3.0)]
        ws_a: f64,
        /// Coeficiente de la altura (b) del diámetro de la ventana de búsqueda de cimas
        #[arg(long, default_value_t = 0.1)]
        ws_b: f64,
        /// Coeficiente del cuadrado de la altura (c) del diámetro de la ventana de búsqueda de cimas
        #[arg(long, default_value_t = 0.0)]
        ws_c: f64,
        /// Forma de la ventana de búsqueda de cimas
        #[arg(long, value_enum, default_value_t = ShapeArg::Circle)]
        shape: ShapeArg,
        /// Método con el que se reparten las copas entre las cimas: Dalponte, Silva o cuenca
        #[arg(long, value_enum, default_value_t = SegArg::Dalponte)]
        method: SegArg,
        /// Dalponte: un píxel se une por encima de esta proporción de la altura de su cima...
        #[arg(long, default_value_t = 0.45)]
        th_seed: f64,
        /// ...y de la altura media de la copa
        #[arg(long, default_value_t = 0.55)]
        th_cr: f64,
        /// Dalponte: alcance de la copa en píxeles
        #[arg(long, default_value_t = 10.0)]
        max_cr: f64,
        /// Silva: radio de la copa como proporción de la altura del árbol
        #[arg(long, default_value_t = 0.6)]
        max_cr_factor: f64,
        /// Silva: descarta los píxeles más bajos que esta proporción de la altura del árbol
        #[arg(long, default_value_t = 0.3)]
        exclusion: f64,
        /// Cuenca: escalón mínimo de altura entre copas
        #[arg(long, default_value_t = 1.0)]
        tolerance: f64,
        /// Cuenca: radio de búsqueda de picos en píxeles
        #[arg(long, default_value_t = 1)]
        ext: usize,
        /// Suaviza antes el CHM con una ventana de este tamaño (unidades del mapa; 0: nada)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// Suavizado del CHM antes de buscar cimas: media, mediana o gaussiano
        #[arg(long, value_enum, default_value_t = SmoothArg::Mean)]
        smoothing: SmoothArg,
        /// Inventario de campo (delimitado por tabuladores, ; o ,, se admiten comas decimales) con
        /// el que comprobar
        #[arg(long)]
        field: Option<PathBuf>,
        /// Columna del inventario de campo con la coordenada X del árbol
        #[arg(long, default_value = "X_arbol")]
        field_x: String,
        /// Columna del inventario de campo con la coordenada Y del árbol
        #[arg(long, default_value = "Y_arbol")]
        field_y: String,
        /// Columna del inventario de campo con la altura del árbol (m)
        #[arg(long, default_value = "Ht")]
        field_h: String,
        /// Columna del inventario de campo con el nombre de la parcela
        #[arg(long, default_value = "Muestra")]
        field_plot: String,
        /// Columna del inventario de campo con la coordenada X del centro de la parcela
        #[arg(long, default_value = "X_Muestra")]
        plot_x: String,
        /// Columna del inventario de campo con la coordenada Y del centro de la parcela
        #[arg(long, default_value = "Y_Muestra")]
        plot_y: String,
        /// Radio de la parcela para la comprobación
        #[arg(long, default_value_t = 10.0)]
        plot_radius: f64,
        /// Formato de salida: capa de cimas, tabla de texto o ambos
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
        /// Una detección coincide con un árbol de campo a esta distancia como máximo
        #[arg(long, default_value_t = 3.0)]
        match_dist: f64,
    },
    /// Análisis basado en objetos: agrupa las celdas de varias capas (altura de copas, intensidad,
    /// retornos, rugosidad…) en objetos, los describe y clasifica, y escribe polígonos
    Obia {
        /// Rásteres sobre las mismas celdas (GeoTIFF), el modelo de altura de copas el primero
        #[arg(required = true)]
        rasters: Vec<PathBuf>,
        /// Nubes de puntos de las que derivar capas (véase --cloud-layers)
        #[arg(long, num_args = 1..)]
        cloud: Vec<PathBuf>,
        /// Capas que se hacen con las nubes: intensidad, retornos, suelo, densidad
        #[arg(long, value_delimiter = ',', default_value = "intensidad,retornos")]
        cloud_layers: Vec<String>,
        /// Las celdas vacías de las capas hechas con las nubes toman el valor de la celda más
        /// cercana que lo tenga, hasta tantas celdas de distancia (0: quedan vacías y dejan huecos)
        #[arg(long, default_value_t = 3)]
        cloud_fill: usize,
        /// Promedia esas capas en una ventana de este radio en celdas (0: no)
        #[arg(long, default_value_t = 1)]
        cloud_smooth: usize,
        /// Añade la rugosidad local del primer ráster en una ventana de tantas celdas (0: no)
        #[arg(long, default_value_t = 0)]
        roughness: usize,
        /// Cómo se hacen los objetos
        #[arg(long, value_enum, default_value_t = ObiaMethod::Merge)]
        method: ObiaMethod,
        /// Fusión: las manchas se fusionan mientras el coste sea menor que la escala al cuadrado
        /// (mayor: objetos mayores)
        #[arg(long, default_value_t = 8.0)]
        scale: f64,
        /// Fusión: peso de la forma frente al valor, de 0 a 0,9
        #[arg(long, default_value_t = 0.1)]
        shape: f64,
        /// Fusión: peso de la compacidad frente a la suavidad dentro de la forma, de 0 a 1
        #[arg(long, default_value_t = 0.5)]
        compact: f64,
        /// Fusión: peso de una capa, como capa=peso (0 la deja fuera); se repite para varias
        #[arg(long = "weight")]
        weights: Vec<String>,
        /// Fusión: anchura, en desviaciones típicas, de los intervalos de las manchas iniciales
        #[arg(long, default_value_t = 0.25)]
        init: f64,
        /// Máscara: la capa y el rango de valores que forman un objeto
        #[arg(long)]
        mask_layer: Option<String>,
        /// Máscara: valor mínimo de la capa elegida que forma un objeto
        #[arg(long, default_value_t = f32::NEG_INFINITY, allow_hyphen_values = true)]
        min: f32,
        /// Máscara: valor máximo de la capa elegida que forma un objeto
        #[arg(long, default_value_t = f32::INFINITY)]
        max: f32,
        /// Máscara: las celdas que se tocan por una esquina van juntas
        #[arg(long)]
        diagonal: bool,
        /// Objeto más pequeño, en celdas
        #[arg(long, default_value_t = 10)]
        min_cells: u32,
        /// Clasifica con reglas de un archivo de texto (clase: atributo >= valor y ...)
        #[arg(long, conflicts_with_all = ["samples", "kmeans"])]
        rules: Option<PathBuf>,
        /// Clasifica con un bosque aleatorio entrenado con polígonos de muestra (una capa)
        #[arg(long, conflicts_with = "kmeans")]
        samples: Option<PathBuf>,
        /// Agrupa los objetos en tantos estratos según su parecido (sin reglas ni muestras)
        #[arg(long)]
        kmeans: Option<usize>,
        /// Atributos con los que se hacen los estratos (por defecto: las medias y los percentiles
        /// 95 de las capas, y la cobertura del dosel)
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// Une las clases en estratos: las superficies de una clase que se tocan pasan a ser un
        /// polígono
        #[arg(long)]
        strata: bool,
        /// Los estratos más pequeños que tantas celdas toman la clase de sus vecinos
        #[arg(long, default_value_t = 500)]
        strata_min_cells: u32,
        /// Reparte tantas parcelas de muestra entre los estratos (asignación de Neyman)
        #[arg(long, default_value_t = 0)]
        plots: usize,
        /// Altura a partir de la cual una celda cuenta como cubierta por el dosel (atributo
        /// `cobertura`)
        #[arg(long, default_value_t = 2.0)]
        cover_height: f64,
        /// Campo de las muestras que da nombre a la clase
        #[arg(long, default_value = "clase")]
        class_field: String,
        /// Número de árboles del bosque aleatorio
        #[arg(long, default_value_t = 100)]
        trees: usize,
        /// Semilla del bosque aleatorio: la misma semilla da el mismo resultado
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Ruta base de los resultados (.gpkg, .shp o .csv); por defecto:
        /// <resultados>/<ráster>_objetos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Formato de salida: capa de objetos, tabla de texto o ambos
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
        /// Simplifica los polígonos en tantas unidades del mapa (0: contornos exactos)
        #[arg(long, default_value_t = 0.0)]
        simplify: f64,
    },
    /// Convierte una capa vectorial a GeoJSON, o un GeoJSON a GeoPackage (según la extensión de la
    /// entrada). El GeoJSON recibe el sistema de coordenadas de la capa como miembro `crs`
    Geojson {
        /// Una capa (da un .geojson) o un .geojson (da un .gpkg)
        input: PathBuf,
        /// Salida; por defecto: <resultados>/<entrada>_convertido.geojson o .gpkg (nunca un archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Cambio forestal entre dos fechas a partir de dos modelos de altura de copas sobre las mismas
    /// celdas: diferencia de altura, crecimiento, pérdida y cambio de cobertura, manchas de dosel
    /// perdido, resumen por rodal y crecimiento de cada árbol
    Change {
        /// Modelo de altura de copas de la primera fecha
        before: PathBuf,
        /// Modelo de altura de copas de la segunda fecha (mismas celdas; véase `align`)
        after: PathBuf,
        /// Ruta base de los resultados; por defecto: <resultados>/<después>_cambio.gpkg (nunca un
        /// archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Un cambio de altura menor que este es ruido
        #[arg(long, default_value_t = 1.0)]
        min_change: f64,
        /// Altura a partir de la cual una celda cuenta como dosel
        #[arg(long, default_value_t = 2.0)]
        cover_height: f64,
        /// Las manchas de dosel perdido menores que tantas celdas no se comunican
        #[arg(long, default_value_t = 10)]
        min_patch: u32,
        /// Años entre las fechas, para las tasas anuales
        #[arg(long)]
        years: Option<f64>,
        /// Rodales que resumir (.gpkg, .shp o .geojson)
        #[arg(long)]
        stands: Option<PathBuf>,
        /// Campo de los rodales que los nombra
        #[arg(long)]
        stand_field: Option<String>,
        /// Empareja además los árboles de las dos fechas y mide su crecimiento
        #[arg(long)]
        trees: bool,
        /// Árboles: altura mínima (m) de una cima para contarla como árbol
        #[arg(long, default_value_t = 2.0)]
        hmin: f64,
        /// Árboles: diámetro de ventana = a + b h (unidades del mapa)
        #[arg(long, default_value_t = 3.0)]
        ws_a: f64,
        /// Coeficiente de la altura (b) del diámetro de la ventana de búsqueda de cimas
        #[arg(long, default_value_t = 0.1)]
        ws_b: f64,
        /// Árboles: suaviza antes los dos modelos con una ventana de este tamaño (0: nada)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// Árboles: es el mismo árbol cuando están más cerca que esto
        #[arg(long, default_value_t = 3.0)]
        match_dist: f64,
        /// Formato de salida: capa vectorial, tabla de texto o ambos
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
    },
    /// Importa una nube de puntos de otro formato como LAS/LAZ: PLY (ASCII o binario) o E57
    /// (escáneres terrestres y móviles; cada escaneo se coloca con su pose y su número queda como
    /// identificador de fuente del punto)
    Import {
        /// El archivo que convertir
        input: PathBuf,
        /// .las o .laz de salida; por defecto: <resultados>/<entrada>_ply.laz o _e57.laz (nunca un
        /// archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Código EPSG del sistema de coordenadas de los puntos (PLY y E57 rara vez lo dicen)
        #[arg(long)]
        epsg: Option<u16>,
    },
    /// Escribe las nubes como COPC (Cloud Optimized Point Cloud): un LAZ cuyos bloques son los
    /// nodos de un octree, para visores y servidores que leen solo la parte y el detalle que
    /// necesitan
    Copc {
        /// Nubes LAS o LAZ que convertir a COPC
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Salida (solo una entrada); por defecto: <resultados>/<entrada>.copc.laz
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Colorea los puntos a partir de una imagen del mismo lugar (una ortofoto): cada punto toma el
    /// rojo, el verde y el azul de su píxel. Los formatos sin color se escriben como formato 7
    Colorize {
        /// Nubes LAS o LAZ a las que se da el color de la imagen
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// La imagen (GeoTIFF, JPEG 2000…), en el sistema de coordenadas de las nubes
        #[arg(long)]
        image: PathBuf,
        /// Bandas del rojo, el verde y el azul, desde 1
        #[arg(long, value_delimiter = ',', num_args = 3, default_values_t = [1, 2, 3])]
        bands: Vec<usize>,
        /// Banda del infrarrojo cercano, que se escribe en los formatos 8 y 10
        #[arg(long)]
        nir: Option<usize>,
        /// Los puntos fuera de la imagen conservan su color (por defecto: negro)
        #[arg(long)]
        keep_outside: bool,
        /// Salida (solo una entrada); por defecto: <resultados>/<entrada>_rgb.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Normaliza la intensidad por la distancia al escáner, I · (R / R_ref)^a, a partir de la
    /// trayectoria (tiempo GPS, x, y, z) o de la altitud de vuelo y el ángulo de barrido
    Intensity {
        /// Nubes LAS o LAZ cuya intensidad se normaliza
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Trayectoria del escáner: un archivo de texto con líneas «tiempo x y z»
        #[arg(long, conflicts_with = "altitude")]
        trajectory: Option<PathBuf>,
        /// Altitud del vuelo (m, mismo datum vertical que los puntos), cuando no hay trayectoria
        #[arg(long)]
        altitude: Option<f64>,
        /// Exponente a de la distancia: 2 para superficies (suelo, dosel), alrededor de 3 para
        /// cables
        #[arg(long, default_value_t = 2.0)]
        exponent: f64,
        /// Distancia de referencia R_ref (m); por defecto: la distancia media de cada nube
        #[arg(long)]
        reference: Option<f64>,
        /// Salida (solo una entrada); por defecto: <resultados>/<entrada>_intensidad.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Reescribe un ráster como Cloud Optimized GeoTIFF (teselas y vistas reducidas, con todos los
    /// directorios al principio del archivo); las imágenes de varias bandas se escriben en flujo,
    /// sea cual sea su tamaño
    Cog {
        /// GeoTIFF, JPEG 2000 o rejilla ASCII, de una banda o de varias (ortofotos, imágenes de
        /// satélite)
        input: PathBuf,
        /// Salida; por defecto: <resultados>/<entrada>_cog.tif (nunca un archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Reduce las vistas reducidas tomando una celda en lugar de promediar (clases,
        /// identificadores)
        #[arg(long)]
        nearest: bool,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Corredores de líneas eléctricas: conductores reconstruidos a partir de los puntos de cable
    /// (clase 14), postes (clase 15) y la vegetación que se acerca demasiado o que podría alcanzar
    /// la línea si cayera, con un informe por vano. Se clasifican antes los cables y los postes
    Corridor {
        /// Nubes LAS o LAZ de la línea eléctrica, con los cables (clase 14) y los postes (clase 15) ya clasificados
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Modelo del suelo (GeoTIFF o rejilla ASCII); por defecto: el MDT más reciente hecho con
        /// la primera nube
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Ruta base de los resultados; por defecto: <resultados>/<entrada>_corredor.gpkg (nunca un
        /// archivo existente)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Clase de los puntos de cable
        #[arg(long, default_value_t = 14)]
        wire_class: u8,
        /// Clase de los puntos de poste
        #[arg(long, default_value_t = 15)]
        pole_class: u8,
        /// A menos de esta distancia de un conductor (en el espacio) hay invasión
        #[arg(long, default_value_t = 3.0)]
        min_distance: f64,
        /// Un árbol cuya altura más este margen alcanza la posición del conductor podría golpearlo
        #[arg(long, default_value_t = 1.0)]
        fall_margin: f64,
        /// La vegetación a más de esta distancia de todo conductor no se mira
        #[arg(long, default_value_t = 30.0)]
        half_width: f64,
        /// Los puntos de cable más cercanos que esto son un solo conductor
        #[arg(long, default_value_t = 2.5)]
        link: f64,
        /// Mayor hueco de puntos de cable que se rellena (los mayores cortan el conductor)
        #[arg(long, default_value_t = 30.0)]
        gap_max: f64,
        /// Menor número de puntos de un conductor
        #[arg(long, default_value_t = 30)]
        min_points: usize,
        /// Conductor más corto (los más cortos son ruido de la clasificación, p. ej. en copas de
        /// árboles)
        #[arg(long, default_value_t = 25.0)]
        min_length: f64,
        /// Altura mínima (m) de un poste o una torre para aceptarlo
        #[arg(long, default_value_t = 6.0)]
        min_pole_height: f64,
        /// Lado de las celdas en las que se agrupa la vegetación
        #[arg(long, default_value_t = 3.0)]
        cell: f64,
        /// La vegetación más baja que esto sobre el suelo se ignora
        #[arg(long, default_value_t = 2.0)]
        min_height: f64,
        /// Clases de vegetación
        #[arg(long, default_value = "3,4,5")]
        vegetation: String,
        /// Un poste a más de esta distancia de un conductor no es uno de sus apoyos
        #[arg(long, default_value_t = 8.0)]
        pole_reach: f64,
        /// Formato de salida: capa vectorial, tabla de texto o ambos
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
    },
    /// Recorta nubes con polígonos, parcelas o rectángulos
    Clip {
        /// Nubes LAS o LAZ que recortar
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Polígonos (una capa), centros de parcelas (una capa de puntos, con --radius) o una lista
        /// (.csv/.txt)
        #[arg(long)]
        regions: Option<PathBuf>,
        /// Un rectángulo: minx,miny,maxx,maxy (se repite para varios)
        #[arg(long)]
        rect: Vec<String>,
        /// Una parcela circular: x,y,radio (se repite para varias)
        #[arg(long)]
        circle: Vec<String>,
        /// El atributo que da nombre a cada región: el nombre de un campo o su posición contando
        /// desde 1
        #[arg(long)]
        name_field: Option<String>,
        /// Amplía cada región esta distancia en unidades del mapa (metros en un sistema
        /// proyectado); si es negativa, la reduce. Las esquinas quedan redondeadas
        #[arg(long, allow_hyphen_values = true)]
        buffer: Option<f64>,
        /// Divide los elementos de varias partes en una región por parte (llamadas <nombre>_p1,
        /// <nombre>_p2…)
        #[arg(long)]
        split_parts: bool,
        /// Radio de las parcelas dadas como puntos
        #[arg(long)]
        radius: Option<f64>,
        /// Atributo que guarda el radio propio de cada punto (metros)
        #[arg(long)]
        radius_field: Option<String>,
        /// Las parcelas dadas como puntos son cuadradas en lugar de circulares
        #[arg(long)]
        square: bool,
        /// Lado de las parcelas cuadradas, en metros (o los campos que guardan los lados)
        #[arg(long)]
        side: Option<f64>,
        /// Campo de las regiones con el lado X de la parcela cuadrada (m)
        #[arg(long)]
        side_x_field: Option<String>,
        /// Campo de las regiones con el lado Y de la parcela cuadrada (m)
        #[arg(long)]
        side_y_field: Option<String>,
        /// Genera las parcelas en lugar de leerlas: al azar o en una cuadrícula regular
        #[arg(long, value_enum)]
        sample: Option<SampleArg>,
        /// Muestreo aleatorio: número de parcelas
        #[arg(long, default_value_t = 10)]
        count: usize,
        /// Muestreo sistemático: separación entre centros en metros, X o X,Y
        #[arg(long)]
        spacing: Option<String>,
        /// Muestreo aleatorio: distancia mínima entre centros (por defecto: el doble del tamaño de
        /// la parcela)
        #[arg(long)]
        min_dist: Option<f64>,
        /// Semilla del muestreo aleatorio: la misma semilla da las mismas parcelas
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Las parcelas generadas se quedan dentro de estos polígonos (un rodal, por ejemplo)
        #[arg(long)]
        limit: Option<PathBuf>,
        /// Dónde se guarda la capa con las parcelas; por defecto: junto a los resultados
        #[arg(long)]
        layout: Option<PathBuf>,
        /// Conserva solo las regiones cuyo atributo tiene un valor: CAMPO=VALOR
        #[arg(long = "where")]
        where_: Option<String>,
        /// Qué se escribe: una nube con todo (merge), una nube por región (each) o solo la capa con las métricas (metrics)
        #[arg(long, value_enum, default_value_t = ClipModeArg::Merge)]
        mode: ClipModeArg,
        /// Archivo de salida (un nombre base con --mode each); por defecto: junto a los resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Clases que se conservan: 2,5 o ~7,18 para todas menos esas
        #[arg(long)]
        class: Option<String>,
        /// Retornos que se conservan: A, F, L o números (p. ej. 1,2)
        #[arg(long)]
        returns: Option<String>,
        /// Elevación mínima (m) de los puntos que se conservan
        #[arg(long, allow_negative_numbers = true)]
        zmin: Option<f64>,
        /// Elevación máxima (m) de los puntos que se conservan
        #[arg(long, allow_negative_numbers = true)]
        zmax: Option<f64>,
        /// Modelo del suelo: escribe alturas sobre el suelo en lugar de elevaciones
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Se suma a cada elevación escrita (m)
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        z_offset: f64,
        /// Conserva un punto de cada tantos
        #[arg(long, default_value_t = 1)]
        decimate: u64,
        /// Regiones que se solapan: un punto va solo a la primera
        #[arg(long)]
        exclusive: bool,
        /// Escribe archivos para las regiones sin puntos
        #[arg(long)]
        keep_empty: bool,
        /// Archivos abiertos a la vez con --mode each
        #[arg(long, default_value_t = 64)]
        max_open: usize,
        /// Escribe además las CloudMetrics de cada región en este CSV
        #[arg(long)]
        metrics: Option<PathBuf>,
        /// Métricas: altura de corte para la cobertura
        #[arg(long, default_value_t = 2.0)]
        above: f64,
        /// Formato de la tabla de métricas: capa de las regiones, tabla de texto o ambos
        #[arg(long, value_enum)]
        metrics_format: Option<FormatArg>,
        /// Métricas: solo los retornos por encima de esta altura (por defecto, todos, como en
        /// «metrics»)
        #[arg(long)]
        minht: Option<f64>,
        /// Métricas: las columnas que se escriben, por nombre (`Elev P90,Elev mean,Int mean`); por
        /// defecto: todas
        #[arg(long, value_delimiter = ',')]
        metrics_columns: Vec<String>,
        /// Métricas: añade las columnas de estratos y de estructura, las mismas de «metrics»
        #[command(flatten)]
        groups: GroupArgs,
        #[command(flatten)]
        same: SameArgs,
    },
    /// Une, filtra, normaliza o convierte nubes en una pasada (LAS o LAZ según la extensión de la
    /// salida)
    Filter {
        /// Nubes LAS o LAZ que unir, filtrar o convertir
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Salida; por defecto: <resultados>/<entrada>_filtrada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        sel: SelArgs,
        /// Escribe alturas sobre este modelo del suelo en lugar de elevaciones
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Se suma a cada elevación escrita (m)
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        z_offset: f64,
    },
    /// Adelgaza (diezma) una nube: por celda, por celda 3D, un punto de cada n, al azar o hasta una
    /// densidad. Cada entrada tiene su propio archivo adelgazado salvo que se dé -o (entonces se
    /// unen).
    Thin {
        /// Nubes LAS o LAZ que adelgazar
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Archivo de salida (las entradas se unen); por defecto: un archivo adelgazado por cada entrada
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Cómo se adelgaza la nube: un punto por celda (más bajo, más alto, central o percentil), por celda 3D, uno de cada n, quitando uno de cada n, al azar o hasta una densidad
        #[arg(long, value_enum, default_value_t = ThinArg::Lowest)]
        method: ThinArg,
        /// Tamaño de celda en metros (métodos por celda)
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Altura de la celda 3D en metros (vóxel)
        #[arg(long, default_value_t = 1.0)]
        vcell: f64,
        /// Percentil, de 0 a 100, que se conserva en cada celda (50 es la mediana)
        #[arg(long, default_value_t = 50.0)]
        percentile: f64,
        /// Con `every` y `remove`: cada cuántos puntos se conserva (o se quita) uno
        #[arg(long, default_value_t = 2)]
        n: u64,
        /// Proporción de puntos que se conservan, de 0 a 1 (aleatorio)
        #[arg(long, default_value_t = 0.5)]
        fraction: f64,
        /// Puntos por m² que se dejan (densidad)
        #[arg(long, default_value_t = 1.0)]
        density: f64,
        /// Semilla de los métodos aleatorios
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[command(flatten)]
        sel: SelArgs,
    },
    /// Rejilla de una estadística de los puntos (densidad, recuento, elevación, intensidad) como
    /// GeoTIFF
    Raster {
        /// Nubes LAS o LAZ de las que se calcula la rejilla
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// GeoTIFF de salida; por defecto, en la carpeta de resultados con el nombre de la entrada y el estadístico
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tamaño de celda de la rejilla (m)
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Estadístico de cada celda: densidad, recuento, elevación media, máxima, mínima o rango, o intensidad media o máxima
        #[arg(long, value_enum, default_value_t = StatArg::Density)]
        stat: StatArg,
        #[command(flatten)]
        sel: SelArgs,
    },
    /// PNG de sombreado de un MDT o un CHM
    Hillshade {
        /// El MDT o el CHM (GeoTIFF)
        input: PathBuf,
        /// PNG de salida; por defecto: <resultados>/<entrada>_sombreado.png
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Dirección de la luz, en grados en el sentido de las agujas del reloj desde el norte
        #[arg(long, default_value_t = 315.0)]
        azimuth: f64,
        /// Altura de la luz sobre el horizonte, en grados
        #[arg(long, default_value_t = 45.0)]
        altitude: f64,
    },
    /// Curvas de nivel de un MDT o un CHM como capa de líneas 3D
    Contour {
        /// El MDT o el CHM (GeoTIFF)
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<entrada>_curvas_<equidistancia>m.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Equidistancia de las curvas de nivel (m)
        #[arg(long, default_value_t = 5.0)]
        interval: f64,
    },
    /// Divide las nubes en teselas cuadradas (con un margen opcional), un archivo por tesela
    Tile {
        /// Nubes LAS o LAZ que dividir en teselas
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Nombre base de las teselas; por defecto: <resultados>/<entrada>_tile.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Lado de cada tesela (m)
        #[arg(long, default_value_t = 1000.0)]
        size: f64,
        /// Margen (m) que cada tesela toma de sus vecinas
        #[arg(long, default_value_t = 0.0)]
        buffer: f64,
    },
    /// Edita puntos como si fueran elementos: borra o reclasifica los puntos dentro de polígonos o a cierta distancia de líneas
    /// que cumplen las pruebas de atributos; escribe un archivo nuevo, nunca el original
    Edit {
        /// Nube LAS o LAZ que editar
        input: PathBuf,
        /// Nube de salida; por defecto, en la carpeta de resultados con el nombre de la entrada
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Polígonos, centros de parcelas (con --radius) o una lista; por defecto: toda la nube
        #[arg(long)]
        regions: Option<PathBuf>,
        /// Radio (m) de las parcelas cuando las regiones son puntos
        #[arg(long)]
        radius: Option<f64>,
        /// Capa de líneas (ejes, caminos, cauces): se seleccionan los puntos a menos de --distance de ellas
        #[arg(long, conflicts_with = "regions", requires = "distance")]
        lines: Option<PathBuf>,
        /// Distancia (m) a cada lado de las líneas de --lines
        #[arg(long)]
        distance: Option<f64>,
        /// Selecciona en cambio los puntos fuera de las regiones
        #[arg(long)]
        outside: bool,
        /// Solo se seleccionan los puntos de estas clases (2,5 o ~7,18)
        #[arg(long)]
        class: Option<String>,
        /// Elevación mínima (m) de los puntos que se seleccionan
        #[arg(long, allow_negative_numbers = true)]
        zmin: Option<f64>,
        /// Elevación máxima (m) de los puntos que se seleccionan
        #[arg(long, allow_negative_numbers = true)]
        zmax: Option<f64>,
        /// Borra los puntos seleccionados
        #[arg(long, conflicts_with_all = ["set_class", "withhold"])]
        delete: bool,
        /// Marca los puntos seleccionados como retenidos (withheld): siguen en el archivo pero los procesos los ignoran
        #[arg(long, conflicts_with = "set_class")]
        withhold: bool,
        /// Cambia los puntos seleccionados a esta clase
        #[arg(long)]
        set_class: Option<u8>,
    },
    /// Aplica a una o más nubes las ediciones guardadas desde el visor (un archivo de ediciones
    /// JSON) y escribe archivos nuevos, nunca el original
    ApplyEdits {
        /// Nubes LAS o LAZ a las que se aplican las ediciones
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Archivo de ediciones, el que escribe el visor con «Guardar ediciones…»
        #[arg(long)]
        edits: PathBuf,
        /// Nube de salida (solo una entrada); por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Copia la clase de una nube de referencia (por ejemplo, una versión adelgazada ya clasificada)
    /// a los puntos de otra nube más densa: cada punto toma la clase del punto de referencia más
    /// cercano dentro del radio; los que no tienen ninguno conservan la suya
    PropagateClass {
        /// Nubes LAS o LAZ a las que se propaga la clase
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Nube clasificada de la que se toma la clase
        #[arg(long)]
        reference: PathBuf,
        /// Distancia máxima, en metros, a la que un punto de referencia da su clase
        #[arg(long, default_value_t = 1.0)]
        radius: f64,
        /// Clases de la referencia que se propagan (p. ej. «2,5-6»); por defecto, todas
        #[arg(long)]
        classes: Option<String>,
        /// Mide la distancia solo en planta, sin la cota
        #[arg(long)]
        flat: bool,
        /// Nube de salida (solo una entrada); por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Da a las nubes sin sistema de coordenadas el de otra nube o un código EPSG
    Crs {
        /// Nubes LAS o LAZ a las que se asigna el sistema de coordenadas
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Una nube que tiene el sistema de coordenadas que copiar
        #[arg(long, conflicts_with = "epsg")]
        from: Option<PathBuf>,
        /// Código EPSG del sistema de coordenadas, p. ej. 25830
        #[arg(long)]
        epsg: Option<u16>,
        /// Sustituye el sistema de coordenadas de nubes que ya tienen uno
        #[arg(long)]
        replace: bool,
        /// Salida (solo una entrada); por defecto: <resultados>/<entrada>_crs.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Clasifica una nube terrestre: suelo (2), ruido bajo (7), madera (65) y hoja o matorral (5), y
    /// añade la altura de cada punto sobre el suelo como atributo `altura`, sin tocar la Z
    TlsClassify {
        /// Nubes LAS o LAZ de escáner terrestre o móvil
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Nube de salida (solo una entrada); por defecto: <resultados>/<entrada>_clases.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Detalle (m) de trabajo: 0,03 para escáner móvil
        #[arg(long, default_value_t = 0.02)]
        voxel: f64,
        /// Solo suelo, ruido y altura: no separa madera de hoja
        #[arg(long)]
        ground_only: bool,
        /// Respeta la clase 2 que ya trae la nube
        #[arg(long)]
        keep_ground: bool,
    },
    /// Numera los árboles de una nube terrestre clasificada con `tls-classify`: escribe la nube con el
    /// atributo `treeID` y una capa de puntos con un árbol por fila (base, diámetro, altura y copa)
    TlsTrees {
        /// Nubes LAS o LAZ clasificadas por `tls-classify`
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Nube de salida (solo una entrada); por defecto: <resultados>/<entrada>_arboles.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Capa de árboles (solo una entrada); por defecto: <resultados>/<entrada>_arboles.gpkg
        #[arg(long)]
        layer: Option<PathBuf>,
        /// Detalle (m) de trabajo
        #[arg(long, default_value_t = 0.03)]
        voxel: f64,
        /// Altura (m) donde empieza la franja en la que se buscan troncos
        #[arg(long, default_value_t = 0.7)]
        stripe_low: f32,
        /// Altura (m) donde acaba esa franja
        #[arg(long, default_value_t = 3.5)]
        stripe_high: f32,
        /// No numera los árboles pequeños sin tronco en la franja
        #[arg(long)]
        no_small: bool,
        /// Lado (m) de las teselas con que se trocean las nubes grandes
        #[arg(long, default_value_t = 30.0)]
        tile: f64,
        /// Margen (m) que se lee alrededor de cada tesela
        #[arg(long, default_value_t = 12.0)]
        buffer: f64,
    },
    /// Cubica los árboles de una nube terrestre con `treeID`: mide el esqueleto, el radio de cada
    /// tramo y el volumen del tronco y de las ramas, y separa los troncos bifurcados bajo 1,3 m
    /// (una capa o CSV de árboles, un CSV de trozas y, opcionalmente, ejes, cilindros y nubes)
    TlsVolume {
        /// Nubes LAS o LAZ con el atributo treeID (las que numera `tls-trees`)
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Tabla de árboles (.gpkg, .shp o .csv); por defecto: <resultados>/<entrada>_volumen.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Escribe una tabla de texto además de la capa
        #[arg(long)]
        csv: bool,
        /// Altura sobre el suelo (m) donde empieza la primera troza
        #[arg(long, default_value_t = 0.10)]
        base_height: f64,
        /// Diámetro (m) en el que termina el fuste comercial
        #[arg(long, default_value_t = 0.07)]
        top_diameter: f64,
        /// Longitud (m) de una troza
        #[arg(long, default_value_t = 0.5)]
        log_length: f64,
        /// Diámetro (m) desde el que la madera cuenta como gruesa
        #[arg(long, default_value_t = 0.07)]
        thick_diameter: f64,
        /// Altura (m) que separa brotes de una cepa de ramas de un tronco bifurcado
        #[arg(long, default_value_t = 1.3)]
        fork_height: f64,
        /// Distancia (m) máxima entre los troncos de una misma cepa
        #[arg(long, default_value_t = 0.6)]
        stool_distance: f64,
        /// Toda la nube es un solo árbol: no exige treeID
        #[arg(long)]
        single: bool,
        /// Escribe los ejes (líneas 3D) y los cilindros del modelo
        #[arg(long)]
        axes: bool,
        /// Escribe una nube con puntos cada 2 cm sobre los cilindros del modelo
        #[arg(long)]
        model_cloud: bool,
        /// Escribe la nube de entrada con el tronco en la clase 64 y las ramas en la 65
        #[arg(long)]
        stem_classes: bool,
    },
    /// Mide los troncos de una nube terrestre o móvil a lo largo del tronco y estima el volumen de
    /// cada individuo con la fórmula de Smalian (una capa o CSV de árboles, un CSV de trozas y,
    /// opcionalmente, nubes por árbol)
    #[command(alias = "cubicar")]
    StemVolume {
        /// Nubes LAS o LAZ de escáner terrestre; cada una es una unidad de muestreo
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Tabla de árboles (.gpkg, .shp o .csv); por defecto: <resultados>/<entrada>_volumen.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Escribe una tabla de texto además de la capa
        #[arg(long)]
        csv: bool,
        /// Las z de la nube ya son alturas sobre el suelo
        #[arg(long)]
        normalized: bool,
        /// Altura sobre el suelo (m) donde empieza la primera troza
        #[arg(long, default_value_t = 0.10)]
        base_height: f64,
        /// Diámetro (m) en el que termina el fuste comercial
        #[arg(long, default_value_t = 0.07)]
        top_diameter: f64,
        /// Distancia (m) entre los diámetros medidos: la longitud de una troza
        #[arg(long, default_value_t = 0.5)]
        log_length: f64,
        /// Vóxel (m) al que se reduce la nube
        #[arg(long, default_value_t = 0.03)]
        voxel: f64,
        /// Franja (m sobre el suelo) donde se buscan los troncos
        #[arg(long, default_value_t = 0.7)]
        stripe_low: f64,
        /// Límite superior (m sobre el suelo) de la franja donde se buscan los troncos
        #[arg(long, default_value_t = 3.5)]
        stripe_high: f64,
        /// Mayor diámetro de tronco esperado (m)
        #[arg(long, default_value_t = 1.0)]
        max_diameter: f64,
        /// Escribe además una nube por árbol
        #[arg(long)]
        tree_clouds: bool,
        /// Asigna los puntos de la copa a cada árbol por el camino más corto desde su tronco, por los
        /// vóxeles ocupados, en vez de por la distancia al eje (afecta a --tree-ids, --tree-clouds y
        /// --stem-classes)
        #[arg(long)]
        crowns: bool,
        /// Vóxel (m) de la retícula del camino de --crowns
        #[arg(long, default_value_t = 0.10)]
        crown_voxel: f64,
        /// Mayor longitud (m) del camino desde el tronco hasta un punto de su copa
        #[arg(long, default_value_t = 30.0)]
        crown_reach: f64,
        /// Escribe además una sola nube con el atributo treeID de cada punto (0 si no es de ningún árbol)
        #[arg(long)]
        tree_ids: bool,
        /// Escribe además la nube con los troncos en la clase 64, las ramas en la clase 65 y el treeID de cada punto
        #[arg(long)]
        stem_classes: bool,
        /// Distancia (m) hasta la que un punto va al árbol más cercano en las nubes por árbol
        #[arg(long, default_value_t = 8.0)]
        assign_dist: f64,
        /// Distancia (m) entre las bases de los troncos de una cepa (brotes de monte bajo)
        #[arg(long, default_value_t = 0.6)]
        stool_dist: f64,
        /// Altura (m) del diámetro: los troncos separados a esa altura son brotes, cada uno un
        /// árbol; los troncos que son uno a esa altura y se bifurcan por encima son un solo árbol
        /// bifurcado
        #[arg(long, default_value_t = 1.3)]
        fork_height: f64,
        /// Mayor tramo (m) de un tronco que puede quedar sin medir antes de darlo por perdido
        #[arg(long, default_value_t = 2.0)]
        max_gap: f64,
        /// Altura comercial como proporción (0-1) de la altura del árbol, para estimarla en los
        /// troncos perdidos cuando aún eran gruesos y muy por debajo de la cima (por ejemplo 0,65
        /// para el eucalipto); 0: sin estimación
        #[arg(long, default_value_t = 0.0)]
        lost_top_share: f64,
    },
    /// Modelo de transición (por área): regresión de una variable de campo (volumen, área
    /// basimétrica…) sobre las métricas LiDAR de las parcelas, con validación cruzada dejando una
    /// fuera que repite la elección de métricas, diagnósticos y, dadas las métricas de las celdas,
    /// el mapa de la variable
    Model {
        /// Métricas de las parcelas: la capa (.gpkg o .shp) o la tabla de texto de `clip --metrics`
        #[arg(long)]
        plots: PathBuf,
        /// Tabla de campo, una fila por parcela (.csv, .txt o .xlsx)
        #[arg(long)]
        field: PathBuf,
        /// Columna de la tabla de campo que se estima
        #[arg(long)]
        response: String,
        /// Columna que nombra la parcela en la tabla de métricas
        #[arg(long, default_value = "Muestra")]
        plot_key: String,
        /// Columna que nombra la parcela en la tabla de campo; por defecto: el mismo nombre
        #[arg(long)]
        field_key: Option<String>,
        /// Métricas que se usan, separadas por comas; por defecto: elegidas automáticamente
        #[arg(long, value_delimiter = ',')]
        predictors: Vec<String>,
        /// Transformación antes del ajuste: ninguna, logaritmo de la respuesta, o logaritmo de la respuesta y de las métricas
        #[arg(long, value_enum, default_value_t = TransformArg::None)]
        transform: TransformArg,
        /// Criterio de la elección automática
        #[arg(long, value_enum, default_value_t = CriterionArg::Bic)]
        criterion: CriterionArg,
        /// Máximo de métricas que conserva la elección automática (0: una por cada cinco parcelas,
        /// como mucho cinco)
        #[arg(long, default_value_t = 0)]
        max_vars: usize,
        /// Mayor factor de inflación de la varianza que acepta la elección automática
        #[arg(long, default_value_t = 5.0)]
        max_vif: f64,
        /// Métricas que puede usar la elección automática, separadas por comas; por defecto: todas
        /// las de la tabla
        #[arg(long, value_delimiter = ',')]
        candidates: Vec<String>,
        /// Los candidatos correlacionados más que esto dicen lo mismo: solo se conserva el más
        /// relacionado con la variable (1: se conservan todos)
        #[arg(long, default_value_t = 0.8)]
        max_corr: f64,
        /// Tipo de modelo: lineal (el de siempre), bosque aleatorio o boosting. Los dos de árboles usan
        /// todas las métricas candidatas, se validan igual (una parcela fuera cada vez) y escriben el
        /// mismo informe, tabla de parcelas y mapa; no dan coeficientes ni intervalo de predicción
        #[arg(long, value_enum, default_value_t = ModelEngine::Linear)]
        engine: ModelEngine,
        /// Compara el modelo lineal, el bosque y el boosting con las mismas parcelas y la misma
        /// validación cruzada, y escribe solo la tabla de comparación (sin mapa)
        #[arg(long)]
        compare: bool,
        /// Bosque: número de árboles
        #[arg(long, default_value_t = 300)]
        trees: usize,
        /// Boosting: rondas
        #[arg(long, default_value_t = 200)]
        rounds: usize,
        /// Boosting: profundidad de los árboles
        #[arg(long, default_value_t = 3)]
        depth: usize,
        /// Solo el análisis previo al ajuste: normalidad de la variable y cribado de los candidatos
        #[arg(long)]
        analyze: bool,
        /// Ofrece también las métricas de intensidad a la elección automática (por defecto se dejan
        /// fuera: la intensidad de la mayoría de los vuelos no está calibrada entre pasadas)
        #[arg(long)]
        with_intensity: bool,
        /// Métricas de las celdas (la tabla de texto de elevación de `metrics`; una por hoja): escribe
        /// el mapa. Las tablas de intensidad, estratos y estructura que haya junto a ella
        /// (`<nombre>_intensity.csv`, `_strata.csv`, `_estructura.csv`) se leen también
        #[arg(long, num_args = 1..)]
        cells: Vec<PathBuf>,
        /// El mapa (GeoTIFF); por defecto: junto a la tabla de parcelas
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Escribe también la semianchura del intervalo de predicción del 95 %
        #[arg(long)]
        interval: bool,
        /// Estima también las celdas fuera del rango de las parcelas
        #[arg(long)]
        extrapolate: bool,
        /// Código EPSG del mapa; por defecto: el de la capa de la tabla de celdas
        #[arg(long)]
        epsg: Option<u16>,
    },
    /// Imagen multibanda a partir de rásteres: cada banda de cada entrada pasa a ser una banda de
    /// la salida
    Stack {
        /// Rásteres que apilar; sus bandas se colocan en el orden de la lista
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Ráster multibanda de salida
        #[arg(short, long)]
        output: PathBuf,
        /// Tamaño de píxel de la salida; por defecto: el de la entrada más fina
        #[arg(long)]
        cell: Option<f64>,
        /// Valor de las entradas que significa sin datos
        #[arg(long)]
        src_nodata: Option<f32>,
        /// Valor que se escribe donde no hay datos
        #[arg(long, default_value_t = 0.0)]
        nodata: f32,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Mosaico virtual (.vrt): junta rásteres sin copiar sus píxeles; la salida depende de que los
    /// originales sigan en su sitio
    Vrt {
        /// Rásteres que juntar, en el mismo sistema de coordenadas; donde se solapan manda el primero
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Archivo .vrt de salida
        #[arg(short, long)]
        output: PathBuf,
        /// Cada ráster en su banda en vez de unidos en una sola imagen
        #[arg(long)]
        separate: bool,
    },
    /// Comprueba las muestras y los rásteres antes de entrenar: normalidad, colinealidad (VIF), datos
    /// vacíos, equilibrio de clases y autocorrelación espacial, y qué suponen los modelos de cada cosa
    MlCheck {
        /// Rásteres con las variables (cada banda es una variable); pueden tener distinta celda,
        /// extensión y sistema
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        grid: MlGrid,
        /// Capa de puntos o polígonos con la respuesta
        #[arg(long)]
        samples: PathBuf,
        /// Campo de la capa con la clase o el valor
        #[arg(long)]
        field: String,
        /// El campo es una clase o un número
        #[arg(long, value_enum, default_value_t = MlTarget::Class)]
        target: MlTarget,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    /// Agrupa los píxeles de varios rásteres sin muestras (k-medias o ISODATA): aprende los grupos
    /// de una muestra de píxeles y asigna todo el ráster por franjas
    MlCluster {
        /// Rásteres con las variables (cada banda es una variable)
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        grid: MlGrid,
        #[arg(long, value_enum, default_value_t = MlGrouping::Kmeans)]
        method: MlGrouping,
        /// Número de grupos de k-medias, o de partida en ISODATA
        #[arg(short = 'k', long, default_value_t = 6)]
        groups: usize,
        /// ISODATA: menos grupos que este no se admiten
        #[arg(long, default_value_t = 3)]
        min_groups: usize,
        /// ISODATA: más grupos que este no se admiten
        #[arg(long, default_value_t = 12)]
        max_groups: usize,
        /// ISODATA: un grupo con menos píxeles de muestra se deshace
        #[arg(long, default_value_t = 50)]
        min_size: usize,
        /// ISODATA: un grupo se divide si su dispersión por variable pasa de esto (en desviaciones de la muestra)
        #[arg(long, default_value_t = 0.6)]
        split_std: f32,
        /// ISODATA: dos grupos se unen si la distancia entre sus centros (por raíz del número de variables) es menor que esto
        #[arg(long, default_value_t = 0.4)]
        merge_dist: f32,
        /// k-medias: sembrados distintos de los que se queda el mejor
        #[arg(long, default_value_t = 3)]
        starts: usize,
        /// Píxeles con los que se aprenden los grupos
        #[arg(long, default_value_t = 500_000)]
        sample: usize,
        /// Ráster de grupos de salida; por defecto: <resultados>/<primera entrada>_grupos.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Modelo de grupos (JSON) para asignarlos a otros rásteres con ml-apply; por defecto: junto
        /// al ráster de grupos, con su nombre y extensión .json
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    /// Entrena un bosque aleatorio o un boosting con muestras de puntos o polígonos sobre varios
    /// rásteres, mide su ajuste con muestras de prueba y guarda el modelo (JSON) para aplicarlo
    /// después con ml-apply
    MlTrain {
        /// Rásteres con las variables (cada banda es una variable); pueden tener distinta celda,
        /// extensión y sistema
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        grid: MlGrid,
        /// Capa de puntos o polígonos de entrenamiento
        #[arg(long)]
        samples: PathBuf,
        /// Campo de la capa con la clase o el valor
        #[arg(long)]
        field: String,
        /// El campo es una clase o un número
        #[arg(long, value_enum, default_value_t = MlTarget::Class)]
        target: MlTarget,
        #[arg(long, value_enum, default_value_t = MlMethod::Forest)]
        method: MlMethod,
        /// Parte de las muestras que se reserva para probar el modelo (0 a 0,9)
        #[arg(long, default_value_t = 0.3)]
        test: f64,
        /// Cómo se reparten las muestras entre entrenamiento y prueba
        #[arg(long, value_enum, default_value_t = MlSplit::Element)]
        split: MlSplit,
        /// Lado de los bloques del reparto por bloques, en píxeles
        #[arg(long, default_value_t = 20)]
        block: usize,
        /// Se conservan las variables que suman este porcentaje de la importancia por permutación (100: todas)
        #[arg(long, default_value_t = 100.0)]
        importance: f64,
        /// Veces que se desordena cada variable al medir su importancia
        #[arg(long, default_value_t = 3)]
        repeats: usize,
        /// Tope de muestras por clase (o en total con un valor); 0: sin tope
        #[arg(long, default_value_t = 100_000)]
        max_per_class: usize,
        /// Tope de píxeles de cada polígono; 0: sin tope
        #[arg(long, default_value_t = 0)]
        max_per_polygon: usize,
        /// Bosque: número de árboles
        #[arg(long, default_value_t = 200)]
        trees: usize,
        /// Bosque: profundidad máxima de los árboles (0: sin límite)
        #[arg(long, default_value_t = 0)]
        max_depth: usize,
        /// Bosque: menor número de muestras en una hoja
        #[arg(long, default_value_t = 1)]
        min_leaf: usize,
        /// Bosque: variables que se prueban en cada división (0: raíz del número de variables, o un tercio con un valor)
        #[arg(long, default_value_t = 0)]
        mtry: usize,
        /// Bosque: muestras de cada árbol (0: tantas como hay)
        #[arg(long, default_value_t = 0)]
        tree_sample: usize,
        /// Boosting: rondas como máximo
        #[arg(long, default_value_t = 300)]
        rounds: usize,
        /// Boosting: tasa de aprendizaje
        #[arg(long, default_value_t = 0.1)]
        eta: f32,
        /// Boosting: profundidad de los árboles
        #[arg(long, default_value_t = 6)]
        depth: usize,
        /// Boosting: regularización L2 de las hojas
        #[arg(long, default_value_t = 1.0)]
        lambda: f32,
        /// Boosting: ganancia mínima para dividir un nodo
        #[arg(long, default_value_t = 0.0)]
        gamma: f32,
        /// Boosting: suma mínima de hessianos en cada hijo
        #[arg(long, default_value_t = 1.0)]
        min_child_weight: f32,
        /// Boosting: proporción de muestras con la que crece cada árbol
        #[arg(long, default_value_t = 0.8)]
        subsample: f32,
        /// Boosting: proporción de variables con la que crece cada árbol
        #[arg(long, default_value_t = 0.8)]
        colsample: f32,
        /// Boosting: rondas sin mejorar la validación tras las que se para (0: no parar)
        #[arg(long, default_value_t = 20)]
        early_stop: usize,
        /// Modelo de salida (JSON); por defecto: <resultados>/<capa de muestras>_modelo.json
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    /// Aplica un modelo guardado por ml-train o ml-cluster a otros rásteres: da un ráster de
    /// clases, de valores o de grupos
    MlApply {
        /// Rásteres con las mismas variables que el entrenamiento, en el mismo orden
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        grid: MlGrid,
        /// Modelo (JSON)
        #[arg(long)]
        model: PathBuf,
        /// Ráster de salida; por defecto: <resultados>/<primera entrada>_modelo.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Escribe también la confianza de cada píxel (la probabilidad de la clase elegida)
        #[arg(long)]
        confidence: bool,
    },
    /// Altura de cada punto sobre el suelo, a partir de los puntos de suelo que ya tiene la nube
    /// (un TIN con ellos): se escribe como el atributo adicional HeightAboveGround o, con
    /// --replace-z, en lugar de la elevación
    Hag {
        /// Nubes LAS o LAZ con el suelo ya clasificado (clase 2)
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Salida (solo una entrada); por defecto: <resultados>/<entrada>_alturas.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Celda de la superficie del suelo
        #[arg(long, default_value_t = 0.5)]
        cell: f64,
        /// Clase de los puntos de suelo
        #[arg(long, default_value_t = 2)]
        ground_class: u8,
        /// Escribe la altura como elevación (una nube normalizada) en lugar de como atributo
        #[arg(long)]
        replace_z: bool,
    },
    /// Lleva una nube (LAS/LAZ), un ráster o una capa vectorial (shp, geojson, gpkg, kml) a otro
    /// sistema de coordenadas, p. ej. de ED50 a ETRS89 con la rejilla del IGN español. Las alturas se conservan salvo que --vertical-out pida otra
    /// referencia vertical (p. ej. de elipsoidal a ortométrica con el modelo de geoide)
    Reproject {
        /// La nube (LAS/LAZ), el ráster o la capa vectorial que reproyectar
        input: PathBuf,
        /// Archivo de salida (LAS/LAZ, GeoTIFF para rásteres, o el mismo formato para una capa
        /// vectorial)
        #[arg(short, long)]
        output: PathBuf,
        /// Código EPSG del sistema que se escribe, p. ej. 25830 (no hace falta con --reference)
        #[arg(long, required_unless_present = "reference")]
        to: Option<u16>,
        /// Código EPSG en el que está la entrada, cuando no lo declara
        #[arg(long)]
        from: Option<u16>,
        /// Rásteres: toma el sistema, la extensión, el origen y la celda de este ráster, de modo
        /// que el resultado coincida celda a celda con él
        #[arg(long, conflicts_with_all = ["to", "cell", "vertical_out"])]
        reference: Option<PathBuf>,
        /// Rásteres: cómo se trasladan los valores (auto: las clases, de 8 bits o de enteros en
        /// decimales, conservan sus valores; si no, la media cuando las celdas crecen y bilineal en
        /// caso contrario. Los enteros de 16 bits se interpolan: para clases en 16 bits, nearest)
        #[arg(long, value_enum, default_value_t = AlignResample::Auto)]
        resample: AlignResample,
        /// Rásteres: celda del resultado (por defecto: la de la entrada o la equivalente en el
        /// sistema nuevo)
        #[arg(long)]
        cell: Option<f64>,
        /// Lo que contienen las celdas vacías de un ráster cuando se lleva sobre una referencia
        #[arg(long, default_value_t = -9999.0, allow_hyphen_values = true)]
        nodata: f32,
        #[command(flatten)]
        tiles: TileArgs,
        /// Referencia vertical de las alturas de la entrada: `ellipsoidal` o un código EPSG (p. ej.
        /// 5782), cuando el archivo no la declara. Hace falta para cambiar las alturas con
        /// --vertical-out
        #[arg(long)]
        vertical_in: Option<String>,
        /// Referencia vertical que dar a las alturas (`ellipsoidal` o un código EPSG). Sin ella,
        /// las alturas no se tocan
        #[arg(long)]
        vertical_out: Option<String>,
        /// Acepta aproximaciones: sin ajuste de datum, alturas conservadas donde ningún geoide
        /// cubre el punto (por defecto: las rechaza; también HIPSO_ALLOW_BALLPARK=YES)
        #[arg(long)]
        allow_ballpark: bool,
        /// Acepta una operación inferior cuando la mejor no puede ejecutarse, p. ej. por falta de
        /// una rejilla (por defecto: la rechaza; también HIPSO_ONLY_BEST=NO)
        #[arg(long)]
        allow_fallback: bool,
    },
    /// Pone rásteres sobre las celdas de un ráster de referencia (mismo origen, celda y tamaño), de
    /// modo que coincidan celda a celda. Escribe <resultados>/<nombre>_alineado.tif para cada uno
    Align {
        /// El ráster cuyas celdas toman todos los demás
        reference: PathBuf,
        /// Rásteres que alinear
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Cómo se trasladan los valores (auto: la media si el ráster es más fino; si no, bilineal)
        #[arg(long, value_enum, default_value_t = AlignResample::Auto)]
        resample: AlignResample,
        /// Lo que contienen las celdas fuera de un ráster
        #[arg(long, default_value_t = -9999.0, allow_hyphen_values = true)]
        nodata: f32,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Mosaico de rásteres con las mismas bandas; --overlap dice qué hacer donde se solapan
    Mosaic {
        /// Rásteres que unir
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Ráster de salida
        #[arg(short, long)]
        output: PathBuf,
        /// Qué valor queda donde los rásteres se solapan: el primero, el último, la media, el mínimo, el máximo…
        #[arg(long, value_enum, default_value_t = OverlapArg::First)]
        overlap: OverlapArg,
        /// Tamaño de píxel de la salida; por defecto: el de la entrada más fina
        #[arg(long)]
        cell: Option<f64>,
        /// Valor de las entradas que significa sin datos
        #[arg(long)]
        src_nodata: Option<f32>,
        /// Valor que se escribe donde no hay datos
        #[arg(long, default_value_t = 0.0)]
        nodata: f32,
        /// La salida cubre solo donde coinciden todas las entradas
        #[arg(long)]
        intersection: bool,
        /// Promedia los píxeles de origen al reducir (por defecto: el más cercano)
        #[arg(long)]
        average: bool,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Análisis de terreno de un MDT (GeoTIFF): pendiente, orientación, sombreado, curvaturas,
    /// rugosidad, TRI, TPI, depresiones, flujo acumulado, índice de humedad, cauces, subcuencas,
    /// cuenca visual
    Terrain {
        /// El MDT (un GeoTIFF en un sistema proyectado, celda en metros)
        input: PathBuf,
        /// Producto que se calcula: pendiente, orientación, sombreado, curvaturas, rugosidad, TRI, TPI, depresiones, flujo, TWI, cauces, subcuencas, MDT sin depresiones, altura sobre el cauce, apertura positiva y negativa, factor de visión del cielo o cuenca visual
        #[arg(long, value_enum)]
        product: TerrainArg,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_<producto>.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Pendiente en porcentaje en lugar de grados
        #[arg(long)]
        percent: bool,
        /// Ventanas sobre el borde del ráster o una celda vacía (productos 3x3 y TPI): `nodata` (por
        /// defecto, sin valor), `repeat` (repite las celdas del borde; sin valor alrededor de los
        /// huecos) o `center` (los vecinos que faltan toman la altura del centro). El TPI, con
        /// `repeat` o `center`, promedia las celdas que existen
        #[arg(long, default_value = "nodata")]
        edges: String,
        /// Multiplica las alturas cuando no están en las unidades de la celda
        #[arg(long, default_value_t = 1.0)]
        z_factor: f64,
        /// Sombreado: dirección de la luz en grados en el sentido de las agujas del reloj desde el
        /// norte
        #[arg(long, default_value_t = 315.0)]
        azimuth: f64,
        /// Sombreado: altura de la luz sobre el horizonte en grados
        #[arg(long, default_value_t = 45.0)]
        altitude: f64,
        /// TPI, apertura y factor de visión del cielo: radio del entorno (unidades del mapa)
        #[arg(long, default_value_t = 10.0)]
        radius: f64,
        /// Cauces, subcuencas y altura sobre el cauce: superficie drenada (m²) que forma un cauce
        #[arg(long, default_value_t = 10000.0)]
        threshold: f64,
        /// Acumulación de flujo y TWI: reparte el agua entre todas las vecinas más bajas, en
        /// proporción a la pendiente (Freeman, 1991), en lugar de dársela a una sola (D8)
        #[arg(long)]
        multidirectional: bool,
        /// Con --multidirectional: exponente de la pendiente en el reparto (1,1 es el de Freeman)
        #[arg(long, default_value_t = 1.1)]
        exponent: f64,
        /// Productos de drenaje: desbasta las depresiones que tienen salida cerca (un canal mínimo
        /// hasta la primera celda más baja) antes de rellenar las demás
        #[arg(long)]
        breach: bool,
        /// Desbaste: lo más que se rebaja una celda, en las unidades de la altura
        #[arg(long, default_value_t = 5.0)]
        breach_depth: f64,
        /// Desbaste: lo más lejos que se busca la salida de una depresión (unidades del mapa)
        #[arg(long, default_value_t = 100.0)]
        breach_length: f64,
        /// Apertura y factor de visión del cielo: direcciones que se miran (de 4 a 64)
        #[arg(long, default_value_t = 8)]
        directions: usize,
        /// Cuenca visual: la X y la Y del observador
        #[arg(long, num_args = 2, value_names = ["X", "Y"])]
        observer: Option<Vec<f64>>,
        /// Cuenca visual: altura del ojo sobre el suelo (m)
        #[arg(long, default_value_t = 1.7)]
        eye: f64,
        /// Cuenca visual: altura sobre el suelo que debe verse (m)
        #[arg(long, default_value_t = 0.0)]
        target: f64,
        /// Cuenca visual: hasta dónde mira el observador (unidades del mapa)
        #[arg(long, default_value_t = 1000.0)]
        max_distance: f64,
    },
    /// Curva hipsométrica de un MDT, de todo él o de cada polígono de una capa: qué fracción del
    /// área queda por encima de cada altura, y la integral hipsométrica
    Hypsometry {
        /// El MDT (un GeoTIFF)
        input: PathBuf,
        /// Capa de polígonos (rodales, cuencas, fincas): una curva por polígono, con su nombre del
        /// campo `--name-field` o su número
        #[arg(long)]
        zones: Option<PathBuf>,
        /// Campo de la capa que da nombre a cada zona
        #[arg(long)]
        name_field: Option<String>,
        /// Intervalos de altura de la curva (de 10 a 1 000)
        #[arg(long, default_value_t = 100)]
        bins: usize,
        /// Multiplica las alturas cuando no están en metros
        #[arg(long, default_value_t = 1.0)]
        z_factor: f64,
        /// CSV; por defecto: <resultados>/<entrada>_hipsometria.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Añade a cada polígono de una capa sus índices de forma: área, perímetro, compacidad,
    /// dimensión fractal, ejes del rectángulo mínimo, elongación y radio de giro
    ShapeMetrics {
        /// Capa de polígonos (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`)
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<entrada>_forma.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Crea una malla de rectángulos o de hexágonos que cubre una capa, un ráster o una extensión,
    /// con el centro de cada celda en su tabla; opcionalmente solo donde hay unos polígonos
    Grid {
        /// Capa o ráster cuya extensión cubre la malla (o `--extent`)
        input: Option<PathBuf>,
        /// La extensión a mano: X mínima, Y mínima, X máxima, Y máxima
        #[arg(long, num_args = 4, value_names = ["XMIN", "YMIN", "XMAX", "YMAX"], allow_hyphen_values = true)]
        extent: Option<Vec<f64>>,
        /// Lado del rectángulo, o distancia entre los centros de hexágonos vecinos (unidades del mapa)
        #[arg(long)]
        cell: f64,
        /// Altura del rectángulo, si no es igual al lado; no cuenta en los hexágonos
        #[arg(long)]
        cell_y: Option<f64>,
        /// Celdas hexagonales en lugar de rectangulares (con una punta hacia el norte)
        #[arg(long)]
        hexagons: bool,
        /// Hexágonos con el lado plano hacia el norte, como los de QGIS (implica --hexagons); --cell es su altura
        #[arg(long)]
        flat_top: bool,
        /// Capa de polígonos: solo las celdas cuyo centro cae dentro de alguno
        #[arg(long)]
        clip: Option<PathBuf>,
        /// Con --clip: conservar las celdas que tocan los polígonos, no solo las de centro dentro
        #[arg(long)]
        touch: bool,
        /// Código EPSG de la malla, si la entrada no lo declara
        #[arg(long)]
        epsg: Option<u16>,
        /// Capa; por defecto: <resultados>/<entrada>_malla.gpkg (con --extent, obligatorio)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Convierte una tabla (CSV, texto o Excel) con columnas de coordenadas en una capa de puntos,
    /// con todas las columnas como atributos
    TableToPoints {
        /// La tabla (.csv, .tsv, .txt o .xlsx)
        input: PathBuf,
        /// Columna de la X (por omisión se busca entre x, este, lon…)
        #[arg(long)]
        x: Option<String>,
        /// Columna de la Y (por omisión se busca entre y, norte, lat…)
        #[arg(long)]
        y: Option<String>,
        /// Código EPSG de las coordenadas (la tabla no lo dice)
        #[arg(long)]
        epsg: Option<u16>,
        /// Capa; por defecto: <resultados>/<entrada>_puntos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// La envolvente mínima de una capa: convexa, rectángulo girado, círculo o caja, de toda la
    /// capa o de cada elemento
    Bounding {
        /// Capa de puntos, líneas o polígonos
        input: PathBuf,
        /// Qué envolvente se calcula
        #[arg(long, value_enum, default_value = "hull")]
        shape: BoundArg,
        /// Una envolvente por elemento, con sus atributos, en lugar de una para toda la capa
        #[arg(long)]
        by_feature: bool,
        /// Capa de polígonos; por defecto: <resultados>/<entrada>_envolvente.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Los contornos de una capa de polígonos como líneas: una por anillo, con los atributos del
    /// polígono y un campo HUECO
    PolygonsToLines {
        /// Capa de polígonos
        input: PathBuf,
        /// Capa de líneas; por defecto: <resultados>/<entrada>_lineas.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Los polígonos que forman las líneas de una capa: se parten en sus cruces, se quitan los
    /// cabos sueltos y cada recinto cerrado es un polígono
    LinesToPolygons {
        /// Capa de líneas
        input: PathBuf,
        /// Distancia (unidades del mapa) por debajo de la cual dos puntos, o un punto y una línea, son
        /// lo mismo, en metros si la capa está en grados; por defecto 1 mm
        #[arg(long)]
        tolerance: Option<f64>,
        /// Capa de polígonos; por defecto: <resultados>/<entrada>_poligonos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Divide los polígonos de una capa por donde los cruzan las líneas de otra; cada trozo conserva
    /// los atributos del polígono y gana un campo PARTE
    SplitPolygons {
        /// Capa de polígonos que se divide
        input: PathBuf,
        /// Capa de líneas con las que se divide
        #[arg(long)]
        lines: PathBuf,
        /// Distancia (unidades del mapa) por debajo de la cual dos puntos, o un punto y una línea, son
        /// lo mismo, en metros si la capa está en grados; por defecto 1 mm
        #[arg(long)]
        tolerance: Option<f64>,
        /// Capa de polígonos; por defecto: <resultados>/<entrada>_dividida.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Los vértices de una capa de líneas o de polígonos como puntos, con los atributos del
    /// elemento y los campos PARTE y ORDEN
    Vertices {
        /// Capa de líneas o de polígonos
        input: PathBuf,
        /// Solo el primer y el último vértice de cada línea
        #[arg(long)]
        ends_only: bool,
        /// Capa de puntos; por defecto: <resultados>/<entrada>_vertices.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Quita los huecos de los polígonos: todos o, con --max-area, solo los pequeños
    RemoveHoles {
        /// Capa de polígonos
        input: PathBuf,
        /// Quita solo los huecos de esta área (unidades del mapa al cuadrado) o menos; 0 los quita todos
        #[arg(long, default_value_t = 0.0)]
        max_area: f64,
        /// Capa de polígonos; por defecto: <resultados>/<entrada>_sin_huecos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Suaviza líneas y contornos de polígonos cortando esquinas (Chaikin): cada pasada casi
    /// duplica los vértices; las líneas conservan sus extremos
    Smooth {
        /// Capa de líneas o de polígonos
        input: PathBuf,
        /// Pasadas de suavizado, de 1 a 8
        #[arg(long, default_value_t = 2)]
        iterations: u8,
        /// Capa; por defecto: <resultados>/<entrada>_suavizada.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Simulación de inundación sobre un MDT: el área, el volumen y la profundidad del agua a uno o
    /// varios niveles, desde unas semillas. Con conectividad, un hoyo detrás de una cresta queda
    /// seco
    Flood {
        /// El MDT (un GeoTIFF en un sistema proyectado)
        input: PathBuf,
        /// Una semilla del agua, `x,y`; se repite para varias. Sin semillas, `--border`
        #[arg(long, value_name = "X,Y", num_args = 1)]
        seed: Vec<String>,
        /// El agua viene del borde del modelo (y de junto a las celdas vacías)
        #[arg(long)]
        border: bool,
        /// El modelo de bañera: todo lo que queda bajo el nivel se inunda, esté conectado o no
        #[arg(long, conflicts_with_all = ["seed", "border"])]
        bathtub: bool,
        /// Un nivel del agua, se repite para varios
        #[arg(long, value_name = "Z")]
        level: Vec<f64>,
        /// Una serie de niveles `desde:hasta:paso`
        #[arg(long, value_name = "A:B:STEP")]
        levels: Option<String>,
        /// Los niveles son alturas sobre `min` (la celda más baja) o sobre la `seed`; por defecto:
        /// elevaciones
        #[arg(long, value_enum)]
        relative: Option<FloodRelative>,
        /// Conectividad del agua: con 4 vecinos pasa solo por los lados; con 8, también por las diagonales
        #[arg(long, default_value_t = 8)]
        connectivity: u8,
        /// Una capa de polígonos con la superficie inundada de cada nivel
        #[arg(long)]
        extent: bool,
        /// Sin ráster de profundidad por nivel
        #[arg(long)]
        no_depth: bool,
        /// No escribe la tabla de resultados en CSV
        #[arg(long)]
        no_csv: bool,
        /// Ruta base de los resultados; por defecto: <resultados>/<entrada>_inundacion
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Líneas de cresta o de drenaje trazadas a partir de un MDT, como líneas 3D con orden de
    /// Strahler, longitud y pendiente media
    Ridges {
        /// El MDT (un GeoTIFF en un sistema proyectado)
        input: PathBuf,
        /// Traza las líneas de drenaje en lugar de las crestas
        #[arg(long)]
        drainage: bool,
        /// Superficie drenada que forma una línea (m2)
        #[arg(long, default_value_t = 1000.0)]
        min_area: f64,
        /// Descarta las líneas más cortas que esto (m)
        #[arg(long, default_value_t = 0.0)]
        min_length: f64,
        /// Pasadas de suavizado (Chaikin); 0 conserva las celdas
        #[arg(long, default_value_t = 0)]
        smooth: u8,
        /// Las líneas; por defecto: <resultados>/<entrada>_crestas.gpkg (o _drenaje)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Ruta de menor coste sobre un MDT, desde un origen hasta un destino con paradas opcionales
    #[command(name = "leastcost")]
    LeastCost {
        /// El MDT (un GeoTIFF en un sistema proyectado)
        input: PathBuf,
        /// El punto de origen `x,y`, en las coordenadas del MDT
        #[arg(long = "from", value_name = "X,Y")]
        from: String,
        /// El destino `x,y`; se repite con --nearest para ir al más barato de varios
        #[arg(long = "to", value_name = "X,Y", required = true)]
        to: Vec<String>,
        /// Una parada en el camino `x,y`, en orden
        #[arg(long = "via", value_name = "X,Y")]
        via: Vec<String>,
        /// `slope`, `tobler`, `uniform` o `raster:<tif>` (coste por metro en las celdas del MDT)
        #[arg(long, default_value = "slope")]
        model: String,
        /// Modelo de pendiente: exponente y pendiente (%) donde el coste por metro se duplica
        #[arg(long, default_value_t = 2.0)]
        power: f64,
        /// Modelo de pendiente: pendiente (%) a la que el coste por metro se duplica
        #[arg(long, default_value_t = 10.0)]
        reference_slope: f64,
        /// Las celdas más empinadas que esto (%) no se pueden cruzar
        #[arg(long)]
        max_slope: Option<f64>,
        /// Polígonos que no se pueden cruzar
        #[arg(long)]
        barriers: Option<PathBuf>,
        /// Polígonos donde el coste se multiplica por --prefer-factor
        #[arg(long)]
        prefer: Option<PathBuf>,
        /// Factor por el que se multiplica el coste dentro de los polígonos preferidos
        #[arg(long, default_value_t = 0.5)]
        prefer_factor: f64,
        /// Va al más barato de los destinos
        #[arg(long)]
        nearest: bool,
        /// Escribe también un ráster con el coste de llegar a cada celda desde el origen
        #[arg(long)]
        cost_distance: bool,
        /// La ruta; por defecto: <resultados>/<entrada>_ruta.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Volúmenes de acopios: el material sobre una superficie base dentro del contorno de cada
    /// pila. La base se hace para cada pila (un nivel, la altura más baja o mediana de su contorno,
    /// un plano por el contorno, una superficie interpolada a partir de él o un modelo del terreno
    /// del sitio antes)
    Piles {
        /// El modelo de superficie (un GeoTIFF, MDS)
        surface: PathBuf,
        /// Los contornos de las pilas (una capa de polígonos)
        #[arg(long)]
        piles: PathBuf,
        /// `plane`, `lowest`, `median`, `interpolated`, `level:<z>` o `dtm:<archivo>`
        #[arg(long, default_value = "plane")]
        base: String,
        /// Las alturas más cercanas que esto a la base no cuentan (m)
        #[arg(long, default_value_t = 0.0)]
        min_height: f64,
        /// Densidad del material (t/m3): la capa y la tabla reciben una masa
        #[arg(long)]
        density: Option<f64>,
        /// Ruta base de los resultados; por defecto: <resultados>/<superficie>_pilas
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// No escribe la tabla de resultados en CSV
        #[arg(long)]
        no_csv: bool,
        /// Escribe también un ráster con la superficie base
        #[arg(long)]
        base_raster: bool,
        /// Escribe también un ráster con la altura sobre la base
        #[arg(long)]
        height_raster: bool,
    },
    /// Desmonte y terraplén entre un terreno existente y un diseño: dz = diseño - existente;
    /// positivo es terraplén (tierra que añadir), negativo es desmonte (tierra que quitar)
    #[command(name = "cutfill")]
    CutFill {
        /// El terreno existente (un GeoTIFF)
        existing: PathBuf,
        /// El diseño: un archivo ráster, `level:<z>` o `plane:<z0>,<pendiente %>,<orientación
        /// grados>,<x>,<y>` (elevación z0 en x,y, bajando hacia la orientación)
        #[arg(long)]
        design: String,
        /// Polígonos que medir uno a uno (el ráster entero se mide siempre también)
        #[arg(long)]
        regions: Option<PathBuf>,
        /// Las diferencias de hasta este tamaño cuentan como sin cambio (m)
        #[arg(long, default_value_t = 0.05)]
        tolerance: f64,
        /// Ruta base de los resultados; por defecto: <resultados>/<existente>_cutfill
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// No escribe la tabla de resultados en CSV
        #[arg(long)]
        no_csv: bool,
        /// Escribe también un ráster de números enteros: 1 desmonte, 2 terraplén, 0 sin cambio
        #[arg(long)]
        classified: bool,
    },
    /// Calculadora ráster: una expresión sobre rásteres con nombres, celda a celda. Funciones: abs
    /// sqrt ln log10 exp pow min max floor ceil round sin cos tan atan2 clamp if isnan;
    /// estadísticos de una pila de rásteres: sum mean median range std percentile(p, ...) y count
    /// (con `nan` delante, p. ej. `nanmedian(A,B,C)`, omiten las celdas vacías);
    /// comparaciones, `and`, `or`, `not`, `%`, `^`. `A.2` es la banda 2 de A. Ejemplo: `hipso calc
    /// "if(A>0, A, 0)" A=chm.tif -o out.tif`
    Calc {
        /// La expresión, entre comillas
        expr: String,
        /// Los rásteres, como `NOMBRE=archivo.tif` (`A=chm.tif B=otro.tif`); con uno solo, también
        /// vale un archivo sin nombre y sus bandas son B1, B2…
        #[arg(required = true)]
        inputs: Vec<String>,
        /// El resultado; por defecto: <resultados>/<primer ráster>_calc.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tipo de muestra del resultado
        #[arg(long, value_enum, default_value = "f32")]
        dtype: CalcDtype,
        /// Las vistas reducidas conservan el primer píxel válido en lugar de la media (clases)
        #[arg(long)]
        nearest: bool,
        /// Los rásteres cuyas celdas difieren de las del primero se ponen sobre ellas con este
        /// remuestreo; sin él se rechazan
        #[arg(long, value_enum)]
        align: Option<AlignResample>,
    },
    /// Vectoriza un ráster: las celdas que comparten una clase, caen en un rango o están entre dos
    /// cortes pasan a ser polígonos con el valor, el área y el número de celdas como atributos
    Vectorize {
        /// El ráster (un GeoTIFF)
        input: PathBuf,
        /// Los polígonos: `.gpkg` o `.shp`; por defecto: <resultados>/<entrada>_poligonos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Agrupa por rango: `bajo,alto`, ambos incluidos; el resto se deja fuera
        #[arg(long, value_delimiter = ',', num_args = 2, conflicts_with_all = ["breaks", "classes"])]
        range: Vec<f64>,
        /// Agrupa por los intervalos entre estos cortes, de menor a mayor: `0,5,10`
        #[arg(long, value_delimiter = ',', conflicts_with = "classes")]
        breaks: Vec<f64>,
        /// Agrupa por clase (valores enteros iguales); es lo habitual
        #[arg(long)]
        classes: bool,
        /// Descarta las partes con menos celdas que esto
        #[arg(long, default_value_t = 1)]
        min_cells: u32,
        /// Simplifica los límites (unidades del mapa); 0 conserva los escalones de las celdas
        #[arg(long, default_value_t = 0.0)]
        simplify: f64,
        /// Las celdas que se tocan por una esquina son una sola parte
        #[arg(long)]
        diagonal: bool,
    },
    /// Charcas: donde queda agua en un MDT. El modelo se rellena hasta que drena, y cada mancha
    /// conectada de agua más profunda que el mínimo es una charca, medida por área, profundidad,
    /// volumen, nivel de desborde y superficie drenada
    Ponds {
        /// El MDT (un GeoTIFF en un sistema proyectado, celda en metros)
        input: PathBuf,
        /// Ruta base de los resultados; por defecto: <resultados>/<entrada>_charcos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// `depression` (agua retenida hasta el nivel de desborde de cada depresión) o `local`
        /// (puntos bajos frente al modelo suavizado; la pendiente y la superficie drenada se
        /// comprueban celda a celda)
        #[arg(long, default_value = "depression")]
        method: String,
        /// Suaviza antes el MDT (gaussiano, desviación típica en unidades del mapa; 0: no)
        #[arg(long, default_value_t = 0.0)]
        smooth: f64,
        /// El valor que significa sin datos cuando el MDT no declara ninguno
        #[arg(long)]
        nodata: Option<f64>,
        /// El agua menos profunda no es una charca (unidades del MDT)
        #[arg(long, default_value_t = 0.05)]
        min_depth: f64,
        /// Descarta las charcas menores que esto (m²)
        #[arg(long, default_value_t = 0.0)]
        min_area: f64,
        /// Descarta las charcas mayores que esto (m²): los embalses no son charcos
        #[arg(long)]
        max_area: Option<f64>,
        /// Descarta las charcas más profundas que esto (unidades del MDT): los hoyos y las zanjas
        /// no son charcos
        #[arg(long)]
        max_depth: Option<f64>,
        /// Descarta las charcas que retienen menos que esto (m³)
        #[arg(long, default_value_t = 0.0)]
        min_volume: f64,
        /// Descarta las charcas en suelo con una pendiente media mayor que esta (grados)
        #[arg(long)]
        max_slope: Option<f64>,
        /// Descarta las charcas que drenan menos superficie que esta (m²)
        #[arg(long)]
        min_catchment: Option<f64>,
        /// Escribe también la profundidad del agua como ráster
        #[arg(long)]
        depth_raster: bool,
        /// Escribe el GeoPackage (el formato por defecto de los polígonos)
        #[arg(long)]
        gpkg: bool,
    },
    /// Exactitud de un MDT frente a puntos de control del suelo (los de suelo de una nube, una capa
    /// de puntos con un campo de cota o una tabla con X, Y y Z): sesgo, MAE, RMSE, desviación y los
    /// estadísticos robustos NMAD y LE95, más la tabla de errores punto a punto
    DtmValidate {
        /// El MDT (GeoTIFF)
        dtm: PathBuf,
        /// Puntos de control: nube LAS/LAZ (su clase suelo), capa de puntos (.shp, .gpkg,
        /// .geojson) o tabla (.csv, .xlsx)
        reference: PathBuf,
        /// Cómo se lee el MDT bajo cada punto: bilinear o nearest
        #[arg(long, default_value = "bilinear")]
        sampling: String,
        /// Clase de la nube que sirve de referencia
        #[arg(long, default_value_t = 2)]
        class: u8,
        /// Campo con la cota (capas y tablas); por defecto z, cota o elev si existen
        #[arg(long)]
        z_field: Option<String>,
        /// Columna X de una tabla
        #[arg(long)]
        x_field: Option<String>,
        /// Columna Y de una tabla
        #[arg(long)]
        y_field: Option<String>,
        /// Descarta los puntos con un error absoluto mayor que esto (m)
        #[arg(long)]
        max_error: Option<f64>,
        /// No escribe la tabla de errores
        #[arg(long)]
        no_csv: bool,
        /// Escribe también los errores como capa de puntos
        #[arg(long)]
        shp: bool,
        /// Ruta base de los resultados; por defecto: <resultados>/<MDT>_validacion
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Huecos del dosel: las manchas conectadas de un CHM por debajo de una altura, cada una con su
    /// superficie, perímetro, forma y alturas, y la fracción de dosel que son hueco
    CanopyGaps {
        /// El CHM (GeoTIFF en un sistema proyectado, celda en metros)
        input: PathBuf,
        /// Una celda por debajo de esta altura (m) está en un hueco
        #[arg(long, default_value_t = 5.0)]
        height: f64,
        /// Descarta los huecos menores que esto (m²)
        #[arg(long, default_value_t = 1.0)]
        min_area: f64,
        /// Descarta los huecos mayores que esto (m²): no son huecos del dosel sino claros
        #[arg(long, default_value_t = 10000.0)]
        max_area: f64,
        /// Conserva los huecos cortados por el borde del ráster o por celdas sin dato
        #[arg(long)]
        include_edge: bool,
        /// Escribe también el ráster de huecos (identificadores)
        #[arg(long)]
        raster: bool,
        /// Escribe el GeoPackage (el formato por defecto de los polígonos)
        #[arg(long)]
        gpkg: bool,
        /// Ruta base de los resultados; por defecto: <resultados>/<CHM>_huecos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Métricas de vóxeles: la estructura vertical del dosel en columnas de celdas y capas de
    /// altura, con un ráster por métrica (puntos, vóxeles ocupados, volumen, relleno, altura
    /// máxima y media, entropía de alturas, fracción de huecos y LAI de MacArthur y Horn)
    VoxelMetrics {
        /// Nubes LAS o LAZ
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// MDT con el que se normalizan las alturas; sin él, la nube ya trae alturas sobre el suelo
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Lado de la columna (m)
        #[arg(long, default_value_t = 2.0)]
        cell: f64,
        /// Grosor de la capa (m)
        #[arg(long, default_value_t = 1.0)]
        dz: f64,
        /// Altura (m) por encima de la cual los puntos no cuentan
        #[arg(long, default_value_t = 60.0)]
        max_height: f64,
        /// Puntos que ocupan un vóxel
        #[arg(long, default_value_t = 1)]
        min_points: u32,
        /// Los puntos por debajo de esta altura (m) son suelo para la fracción de huecos y el LAI
        #[arg(long, default_value_t = 1.0)]
        ground_height: f64,
        /// Coeficiente de extinción de la luz para el LAI
        #[arg(long, default_value_t = 0.5)]
        k: f64,
        /// Métricas que escribir (puntos, voxeles, volumen, relleno, hmax, hmedia, entropia, hueco,
        /// lai); por defecto, todas
        #[arg(long, value_delimiter = ',')]
        metrics: Vec<String>,
        /// Retornos que se usan: A, F, L o números
        #[arg(long, default_value = "A")]
        returns: String,
        /// Clases que se usan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
        /// Lado de las teselas (m)
        #[arg(long, default_value_t = 250.0)]
        tile: f64,
        /// Ruta base: cada métrica es <ruta>_<métrica>.tif; por defecto:
        /// <resultados>/<primera nube>_voxeles
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Mide con las mismas opciones con que se calculó otra salida de métricas (su receta):
        /// clases, retornos, límites de altura y parámetros de vóxel
        #[arg(long, value_name = "SALIDA")]
        same_as: Option<PathBuf>,
    },
    /// Árboles individuales sobre los puntos, de arriba abajo, sin pasar por un ráster: crecimiento
    /// de regiones desde las cimas en la línea de Li et al. (2012). Escribe la nube con treeID, las
    /// cimas y una tabla
    Trees3d {
        /// Nubes LAS o LAZ
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// MDT con el que se normalizan las alturas; sin él se usa un TIN de los puntos de suelo de
        /// la propia nube y, si no hay, la elevación se toma como altura
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Altura mínima (m) de un punto para entrar
        #[arg(long, default_value_t = 2.0)]
        hmin: f64,
        /// Separación (m) para unir un punto a un árbol por debajo de --zu
        #[arg(long, default_value_t = 1.5)]
        dt1: f64,
        /// Separación (m) por encima de --zu
        #[arg(long, default_value_t = 2.0)]
        dt2: f64,
        /// Altura (m) a partir de la cual vale --dt2
        #[arg(long, default_value_t = 15.0)]
        zu: f64,
        /// Radio (m) en el que un punto sin vecinos a --dt se une al árbol más cercano en lugar de
        /// ser una cima nueva (0: no hay)
        #[arg(long, default_value_t = 3.0)]
        radius: f64,
        /// Los árboles con menos puntos se disuelven
        #[arg(long, default_value_t = 10)]
        min_points: usize,
        /// Clases que se usan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
        /// Lado de las teselas (m)
        #[arg(long, default_value_t = 250.0)]
        tile: f64,
        /// Margen (m) que cada tesela toma de sus vecinas
        #[arg(long, default_value_t = 25.0)]
        buffer: f64,
        /// No escribe la nube con treeID
        #[arg(long)]
        no_cloud: bool,
        /// No escribe la tabla de cimas
        #[arg(long)]
        no_csv: bool,
        /// No escribe las cimas como capa de puntos
        #[arg(long)]
        no_shp: bool,
        /// Ruta base de los resultados; por defecto: <resultados>/<primera nube>_arboles3d
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Métricas de cada árbol de una nube con treeID: altura, base y longitud de la copa, proporción
    /// de copa, superficie y radio, y el volumen de la copa como envolvente convexa y como forma
    /// alfa 3D
    TreeMetrics {
        /// Nube con el atributo treeID (la de `trees --cloud` o `trees3d`)
        input: PathBuf,
        /// MDT para las alturas; por defecto, el más reciente hecho con la nube
        #[arg(long)]
        dtm: Option<PathBuf>,
        /// Las alturas de la nube ya son sobre el suelo
        #[arg(long)]
        normalized: bool,
        /// Salto vertical (m) entre puntos que cierra la copa por abajo
        #[arg(long, default_value_t = 2.0)]
        gap: f64,
        /// Los puntos por debajo de esta altura (m) no cuentan para la copa
        #[arg(long, default_value_t = 1.3)]
        crown_min: f64,
        /// Radio alfa (m) de la forma alfa: menor sigue más el contorno de la copa
        #[arg(long, default_value_t = 2.0)]
        alpha: f64,
        /// Los árboles con menos puntos no se miden
        #[arg(long, default_value_t = 20)]
        min_points: usize,
        /// Clases que se usan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
        /// No escribe las cimas como capa de puntos
        #[arg(long)]
        no_shp: bool,
        /// Atributo adicional que numera los individuos (por defecto treeID; vale cualquier
        /// dimensión entera, como la de un segmentador externo)
        #[arg(long, default_value = "treeID")]
        dim: String,
        /// Ruta base de los resultados; por defecto: <resultados>/<nube>_metricas_arboles
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Mide con las mismas clases con que se calculó otra salida de métricas (su receta)
        #[arg(long, value_name = "SALIDA")]
        same_as: Option<PathBuf>,
    },
    /// Estadísticas de un ráster (un CHM, un índice, un MDT) dentro de cada polígono. El resultado
    /// es una capa de polígonos con los atributos propios de los polígonos más un campo
    /// nuevo por estadístico: count, min, max, mean, sum, stddev, median. Una celda cuenta cuando
    /// su centro está en el polígono
    Zonal {
        /// El ráster (GeoTIFF)
        raster: PathBuf,
        /// Los polígonos (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`), en el sistema del ráster
        #[arg(long)]
        regions: PathBuf,
        /// Prefijo de los campos nuevos (un campo de shapefile tiene como mucho 10 caracteres:
        /// `chm_` deja 6 para el estadístico, así que caben `stddev` y `median`)
        #[arg(long, default_value = "")]
        prefix: String,
        /// Divide los elementos de varias partes en un polígono por parte
        #[arg(long)]
        split_parts: bool,
        /// Añade las coordenadas de la celda más baja y de la más alta de cada polígono (min_x, min_y,
        /// max_x, max_y), por ejemplo la posición de la cima de cada copa
        #[arg(long)]
        positions: bool,
        /// Capa de salida; por defecto: <resultados>/<ráster>_zonal.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Comprueba que los polígonos de una capa son válidos (anillos cerrados, sin
    /// autointersecciones, huecos dentro, sin solapes entre partes) y lista los que no lo son
    IsValid {
        /// Capa de polígonos (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`)
        input: PathBuf,
    },
    /// Repara polígonos inválidos (regla par-impar: un lazo pasa a ser dos partes y los bordes
    /// duplicados se cancelan). Los válidos no se tocan; los atributos se conservan
    MakeValid {
        /// Capa de polígonos (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`) que reparar
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<entrada>_valido.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Amplía (o, si es negativa, reduce) cada polígono una distancia en unidades del mapa, con
    /// esquinas redondeadas
    Buffer {
        /// Capa que ampliar o reducir (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`)
        input: PathBuf,
        /// Distancia en las unidades de la capa; en metros si la capa está en grados. Negativa,
        /// reduce
        #[arg(long, allow_hyphen_values = true)]
        distance: f64,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<entrada>_buffer.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Une polígonos: los que comparten el valor de un campo pasan a ser un solo elemento (con el
    /// número de unidos en `n`); sin campo, toda la capa pasa a ser uno
    Dissolve {
        /// Capa de polígonos que disolver (.gpkg, .shp, .geojson; en un GeoPackage, `archivo.gpkg:tabla`)
        input: PathBuf,
        /// Campo por el que disolver
        #[arg(long)]
        field: Option<String>,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<entrada>_disuelto.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Unión de dos capas de polígonos como superposición: las piezas que están en las dos
    /// (atributos de ambas, los de la segunda con el prefijo `b_`), solo en la primera y solo en la
    /// segunda
    Union {
        /// La primera capa de polígonos
        first: PathBuf,
        /// La segunda capa de polígonos
        second: PathBuf,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<primera>_union.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Intersección de dos capas de polígonos: solo las piezas que están en las dos (atributos de
    /// ambas, los de la segunda con el prefijo `b_`)
    Intersect {
        /// La primera capa de polígonos
        first: PathBuf,
        /// La segunda capa de polígonos
        second: PathBuf,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<primera>_interseccion.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Diferencia de dos capas de polígonos: lo de la primera que no cubre la segunda (atributos de la primera)
    Difference {
        /// La primera capa de polígonos
        first: PathBuf,
        /// La segunda capa de polígonos, la que se quita
        second: PathBuf,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<primera>_diferencia.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Diferencia simétrica de dos capas de polígonos: lo que está en una y no en la otra
    SymDifference {
        /// La primera capa de polígonos
        first: PathBuf,
        /// La segunda capa de polígonos
        second: PathBuf,
        /// Repara antes los polígonos inválidos
        #[arg(long)]
        make_valid: bool,
        /// Capa de salida; por defecto: <resultados>/<primera>_difsimetrica.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Un punto por elemento en su centroide (con todos los atributos)
    Centroids {
        /// La capa (puntos, líneas o polígonos)
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<capa>_centroides.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Un punto por elemento que siempre cae dentro de él (para polígonos cóncavos, donde el centroide puede quedar fuera)
    SurfacePoints {
        /// La capa (puntos, líneas o polígonos)
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<capa>_puntos_sup.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Une a los elementos de una capa los atributos de los de otra que cumplen una relación espacial
    SpatialJoin {
        /// La capa a la que se unen los atributos
        first: PathBuf,
        /// La capa de la que salen los atributos
        second: PathBuf,
        /// Relación del elemento de la primera con los de la segunda
        #[arg(long, value_enum, default_value = "intersects")]
        relation: RelationArg,
        /// Qué campos se pasan
        #[arg(long, value_enum, default_value = "first")]
        mode: JoinArg,
        /// Prefijo de los campos nuevos
        #[arg(long, default_value = "b_")]
        prefix: String,
        /// Capa de salida; por defecto: <resultados>/<primera>_unido.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Extrae de una capa los elementos que cumplen una relación espacial con los de otra
    SelectByLocation {
        /// La capa de la que se extrae
        first: PathBuf,
        /// La capa con la que se compara
        second: PathBuf,
        /// Relación del elemento de la primera con los de la segunda
        #[arg(long, value_enum, default_value = "intersects")]
        relation: RelationArg,
        /// Se quedan los que NO la cumplen
        #[arg(long)]
        invert: bool,
        /// Capa de salida; por defecto: <resultados>/<primera>_extraido.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Parte los elementos de varias partes en un elemento por parte, con los mismos atributos
    Explode {
        /// La capa (líneas o polígonos)
        input: PathBuf,
        /// Capa de salida; por defecto: <resultados>/<capa>_partes.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Puntos aleatorios: dentro de los polígonos, a lo largo de las líneas o en la caja de unos puntos; con semilla, así que se repiten
    RandomPoints {
        /// La capa que da dónde caen (polígonos, líneas o puntos)
        input: PathBuf,
        /// Número de puntos: en total, repartidos según el área o la longitud de cada elemento (o por elemento con --per-feature)
        #[arg(long)]
        count: usize,
        /// Pone --count puntos en cada elemento en lugar de repartirlos
        #[arg(long)]
        per_feature: bool,
        /// Distancia mínima entre puntos (0: ninguna)
        #[arg(long, default_value_t = 0.0)]
        min_distance: f64,
        /// Semilla del generador
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Capa de salida; por defecto: <resultados>/<capa>_aleatorios.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Densidad de núcleo (mapa de calor): un ráster con los puntos de una capa repartidos en discos con un núcleo suave; el valor es peso por unidad de área del mapa
    #[command(name = "kernel-density")]
    KernelDensity {
        /// La capa de puntos o una nube LAS/LAZ (cuenta todos sus puntos)
        input: PathBuf,
        /// Con una nube, solo los puntos de esta clase
        #[arg(long)]
        class: Option<u8>,
        /// Radio del núcleo en las unidades de la capa (metros si está en grados); por defecto, el que da la regla de Scott según la dispersión y el número de puntos
        #[arg(long)]
        radius: Option<f64>,
        /// Celda del ráster; por defecto, una décima parte del radio
        #[arg(long)]
        cell: Option<f64>,
        /// Núcleo: quartic, triweight, epanechnikov, triangular o uniform
        #[arg(long, default_value = "quartic")]
        kernel: String,
        /// Campo numérico con el peso de cada punto; por defecto todos pesan 1
        #[arg(long)]
        weight: Option<String>,
        /// Ráster de salida; por defecto: <resultados>/<capa>_densidad.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// DBSCAN: agrupa los puntos de una capa por densidad y añade el campo cluster (0, 1, 2…; -1 es ruido)
    Dbscan {
        /// La capa de puntos o una nube LAS/LAZ (sale una capa de puntos)
        input: PathBuf,
        /// Con una nube, solo se agrupan los puntos de esta clase
        #[arg(long)]
        class: Option<u8>,
        /// Distancia máxima entre vecinos, en las unidades de la capa (metros si está en grados)
        #[arg(long)]
        eps: f64,
        /// Vecinos que hacen falta, el punto incluido, para que un punto sea núcleo de un grupo
        #[arg(long, default_value_t = 4)]
        min_points: usize,
        /// Escribe además un polígono por grupo (su casco cóncavo) en <resultados>/<capa>_dbscan_cascos.<ext>
        #[arg(long)]
        hulls: bool,
        /// Razón del casco cóncavo, de 0 (el más ceñido) a 1 (el convexo)
        #[arg(long, default_value_t = 0.3)]
        hull_ratio: f64,
        /// Capa de salida; por defecto: <resultados>/<capa>_dbscan.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Puntos regulares: una cuadrícula dentro de los polígonos, un punto cada cierta distancia a lo largo de las líneas o la cuadrícula en la caja de unos puntos
    RegularPoints {
        /// La capa que da dónde caen (polígonos, líneas o puntos)
        input: PathBuf,
        /// Separación entre puntos en las unidades de la capa (metros si está en grados)
        #[arg(long)]
        spacing: f64,
        /// Separación en Y, si es otra que --spacing
        #[arg(long)]
        spacing_y: Option<f64>,
        /// Desplaza medio paso: los puntos quedan en el centro de las celdas
        #[arg(long)]
        centered: bool,
        /// Capa de salida; por defecto: <resultados>/<capa>_regulares.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Pone altura a una capa: cada vértice toma el valor de un ráster (un MDT) en su posición,
    /// interpolado entre las cuatro celdas más próximas, y la capa se escribe en 3D
    Drape {
        /// La capa (puntos, líneas o polígonos), en el sistema del ráster
        input: PathBuf,
        /// El ráster del que sale la altura (un MDT, un MDS o cualquier otro)
        #[arg(long)]
        raster: PathBuf,
        /// Se suma a la altura de cada vértice (por ejemplo, la altura de un cable sobre el suelo)
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        offset: f64,
        /// Toma el valor de la celda que contiene el vértice en lugar de interpolar entre las cuatro
        /// más próximas (como hace `Set Z value from raster` de QGIS)
        #[arg(long)]
        nearest: bool,
        /// Capa 3D; por defecto: <resultados>/<capa>_3d.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Radiación solar de un MDT o un modelo de superficie: la energía que recibe cada celda en un
    /// periodo (kWh/m²) en cielo despejado, con las sombras del relieve y de lo que lo rodea
    Solar {
        /// El MDT o el MDS (un GeoTIFF en un sistema proyectado, celda en metros)
        input: PathBuf,
        /// Qué se calcula: total (por defecto), directa, difusa, reflejada, horas de sol o índice de carga de calor
        #[arg(long, value_enum, default_value = "total")]
        product: SolarArg,
        /// Primer día del periodo, del 1 al 365 (1 de enero = 1; 172 = 21 de junio)
        #[arg(long, default_value_t = 1)]
        from: u32,
        /// Último día del periodo; si es menor que el primero, el periodo cruza el fin de año
        #[arg(long, default_value_t = 365)]
        to: u32,
        /// Cada cuántos días se calcula un día: el resto del intervalo lo representa (1 los calcula todos)
        #[arg(long, default_value_t = 10)]
        day_step: u32,
        /// Minutos entre dos instantes del día
        #[arg(long, default_value_t = 30)]
        step_min: u32,
        /// Latitud en grados; por defecto la del centro del ráster por su sistema de coordenadas
        #[arg(long, allow_negative_numbers = true)]
        latitude: Option<f64>,
        /// Longitud en grados; por defecto la del centro del ráster
        #[arg(long, allow_negative_numbers = true)]
        longitude: Option<f64>,
        /// Turbidez de Linke (de 1 a 10; 3 es un cielo limpio de zona templada, 5 o más una atmósfera cargada)
        #[arg(long, default_value_t = 3.0)]
        linke: f64,
        /// Cielo despejado medio, de 0 a 1: multiplica la irradiancia (1 es un cielo sin nubes)
        #[arg(long, default_value_t = 1.0)]
        clear: f64,
        /// Albedo del entorno, de 0 a 1, para la irradiación reflejada
        #[arg(long, default_value_t = 0.2)]
        albedo: f64,
        /// Hasta dónde se busca la sombra, en unidades del mapa
        #[arg(long, default_value_t = 1000.0)]
        radius: f64,
        /// Direcciones del horizonte (de 8 a 180)
        #[arg(long, default_value_t = 36)]
        directions: usize,
        /// Multiplica las alturas cuando no están en metros (0.3048 para pies)
        #[arg(long, default_value_t = 1.0)]
        z_factor: f64,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_<producto>.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Exposición al viento de un MDT o un MDS: el índice de pendiente de barlovento de Winstral,
    /// positivo donde algo más alto protege del viento y negativo donde todo a barlovento es más bajo
    WindExposure {
        /// El MDT o el MDS (un GeoTIFF en un sistema proyectado, celda en metros)
        input: PathBuf,
        /// De dónde sopla el viento, en grados desde el norte (270 es del oeste)
        #[arg(long, default_value_t = 270.0)]
        direction: f64,
        /// Medio ancho del sector que se promedia a cada lado de la dirección, en grados (de 0 a 45)
        #[arg(long, default_value_t = 15.0)]
        window: f64,
        /// Hasta dónde se busca a barlovento, en unidades del mapa
        #[arg(long, default_value_t = 300.0)]
        radius: f64,
        /// Multiplica las alturas cuando no están en las unidades del mapa
        #[arg(long, default_value_t = 1.0)]
        z_factor: f64,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_viento.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Tejados solares: segmenta los planos de los tejados de una nube clasificada (edificios en la
    /// clase 6) y calcula la energía solar de cada uno, como estudio previo de potencial fotovoltaico
    SolarRoofs {
        /// La nube (LAS, LAZ o COPC) con los edificios clasificados
        input: PathBuf,
        /// Clase de los puntos de edificio
        #[arg(long, default_value_t = 6)]
        class: u8,
        /// Primer día del periodo, del 1 al 365 (1 de enero = 1)
        #[arg(long, default_value_t = 1)]
        from: u32,
        /// Último día del periodo; si es menor que el primero, el periodo cruza el fin de año
        #[arg(long, default_value_t = 365)]
        to: u32,
        /// Cada cuántos días se calcula un día
        #[arg(long, default_value_t = 10)]
        day_step: u32,
        /// Minutos entre dos instantes del día
        #[arg(long, default_value_t = 30)]
        step_min: u32,
        /// Latitud en grados; por defecto la del centro de los tejados por el sistema de la nube
        #[arg(long, allow_negative_numbers = true)]
        latitude: Option<f64>,
        /// Longitud en grados; por defecto la del centro de los tejados
        #[arg(long, allow_negative_numbers = true)]
        longitude: Option<f64>,
        /// Turbidez de Linke (de 1 a 10)
        #[arg(long, default_value_t = 3.0)]
        linke: f64,
        /// Cielo despejado medio, de 0 a 1: multiplica la irradiancia
        #[arg(long, default_value_t = 1.0)]
        clear: f64,
        /// Albedo del entorno, de 0 a 1
        #[arg(long, default_value_t = 0.2)]
        albedo: f64,
        /// Hasta dónde se busca la sombra de edificios y árboles, en metros
        #[arg(long, default_value_t = 150.0)]
        radius: f64,
        /// Radio del entorno con el que se estima la normal de cada punto, en metros
        #[arg(long, default_value_t = 1.0)]
        neighbourhood: f64,
        /// Lo más que puede girar la normal de un punto respecto de la del plano, en grados
        #[arg(long, default_value_t = 10.0)]
        angle: f64,
        /// Lo más que un punto puede alejarse del plano, en metros
        #[arg(long, default_value_t = 0.12)]
        distance: f64,
        /// Menos puntos que estos no son un plano
        #[arg(long, default_value_t = 30)]
        min_points: usize,
        /// Menor superficie real de un plano, en m²
        #[arg(long, default_value_t = 4.0)]
        min_area: f64,
        /// Celda del modelo de superficie sobre el que se calcula la sombra, en metros
        #[arg(long, default_value_t = 0.5)]
        cell: f64,
        /// Irradiación (kWh/m² del periodo) desde la que una celda es útil
        #[arg(long, default_value_t = 1000.0)]
        min_kwh: f64,
        /// Rendimiento del panel, de 0 a 1
        #[arg(long, default_value_t = 0.20)]
        efficiency: f64,
        /// Pérdidas del sistema (cables, inversor, suciedad), de 0 a menos de 1
        #[arg(long, default_value_t = 0.14)]
        losses: f64,
        /// Capa de planos; por defecto: <resultados>/<nube>_tejados.gpkg (con <nombre>_kwh.tif al lado)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Celdas de un ráster a puntos: uno en el centro de cada celda con valor, con el valor, la
    /// columna y la fila como atributos
    CellsToPoints {
        /// El ráster (un GeoTIFF)
        input: PathBuf,
        /// Solo las celdas con un valor de al menos este
        #[arg(long, allow_negative_numbers = true)]
        min: Option<f64>,
        /// Solo las celdas con un valor de como mucho este
        #[arg(long, allow_negative_numbers = true)]
        max: Option<f64>,
        /// Capa de salida (`.shp`, `.gpkg`, `.geojson` o `.kml`); por defecto: <resultados>/<ráster>_puntos.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Celdas de un ráster a polígonos: un cuadrado por cada celda con valor, con el valor, la
    /// columna y la fila como atributos (para agrupar las celdas por clase, `vectorize`)
    CellsToPolygons {
        /// El ráster (un GeoTIFF)
        input: PathBuf,
        /// Solo las celdas con un valor de al menos este
        #[arg(long, allow_negative_numbers = true)]
        min: Option<f64>,
        /// Solo las celdas con un valor de como mucho este
        #[arg(long, allow_negative_numbers = true)]
        max: Option<f64>,
        /// Capa de salida (`.shp`, `.gpkg`, `.geojson` o `.kml`); por defecto: <resultados>/<ráster>_celdas.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Casco cóncavo de los vértices de una capa: el contorno de su triangulación de Delaunay sin los
    /// triángulos de borde de lados largos. Sirve para la huella real de una nube de puntos de árboles,
    /// de una copa o de una parcela, donde el casco convexo sobrestima
    ConcaveHull {
        /// La capa cuyos vértices se envuelven (puntos, líneas o polígonos)
        input: PathBuf,
        /// De 0 a 1: con 1 es el casco convexo y cuanto menor, más se ciñe a los puntos. Es la fracción
        /// de la diferencia entre el lado más largo y el más corto de la triangulación que se admite
        /// en el contorno
        #[arg(long, default_value_t = 0.3)]
        ratio: f64,
        /// Un casco por cada valor distinto de este campo
        #[arg(long)]
        by: Option<String>,
        /// Capa de salida; por defecto: <resultados>/<capa>_casco.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Reclasifica un ráster: cada valor o rango de valores pasa a ser otro. Las reglas son texto,
    /// una por línea o separadas por `;`: `10 = 1`, `0..5 = 2`, `< 0 = nodata`, `>= 100 = 4`,
    /// `nodata = 0`; decide la primera regla que coincide con una celda
    Reclass {
        /// Ráster que reclasificar (GeoTIFF y otros)
        input: PathBuf,
        /// Las reglas, como texto (p. ej. "0..10 = 1; 10..50 = 2; else = nodata")
        #[arg(long, conflicts_with = "rules_file", required_unless_present = "rules_file")]
        rules: Option<String>,
        /// Un archivo de texto con las reglas, una por línea
        #[arg(long)]
        rules_file: Option<PathBuf>,
        /// En qué se convierten las celdas a las que no se aplica ninguna regla: keep (su valor),
        /// nodata o un valor
        #[arg(long, default_value = "keep")]
        others: String,
        /// Banda que reclasificar
        #[arg(long, default_value_t = 1)]
        band: usize,
        /// Valor de la entrada que significa «sin datos», además de lo que declare su archivo
        #[arg(long, allow_hyphen_values = true)]
        src_nodata: Option<f32>,
        /// Lo que contienen las celdas vacías del resultado (por defecto: 255, 65535 o -9999 según
        /// el tipo elegido)
        #[arg(long, allow_hyphen_values = true)]
        nodata: Option<f32>,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_reclass.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Recorta un ráster con una capa de polígonos u otro ráster: lo que queda fuera de la máscara
    /// se vacía y, salvo con --no-crop, el resultado se corta a la caja de la máscara
    ClipRaster {
        /// Ráster que recortar
        input: PathBuf,
        /// Máscara: una capa de polígonos (shapefile, GeoPackage, GeoJSON, KML) o un ráster (se
        /// conservan las celdas con datos distintos de cero)
        #[arg(long)]
        mask: PathBuf,
        /// No corta a la caja de la máscara: conserva el tamaño de la entrada
        #[arg(long)]
        no_crop: bool,
        /// Conserva lo que queda fuera de la máscara en lugar de lo que queda dentro
        #[arg(long)]
        invert: bool,
        /// Lo que contienen las celdas descartadas (por defecto: lo del archivo; si no, 0 o -9999
        /// según el tipo)
        #[arg(long, allow_hyphen_values = true)]
        nodata: Option<f32>,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_recorte.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        tiles: TileArgs,
    },
    /// Quita las manchas pequeñas de un ráster de clases: las celdas conectadas de un valor con
    /// menos celdas que --threshold toman el valor de su mancha vecina mayor
    Sieve {
        /// Ráster de clases (GeoTIFF)
        input: PathBuf,
        /// Las manchas con menos celdas que esto se fusionan
        #[arg(long, default_value_t = 2)]
        threshold: usize,
        /// Las celdas se tocan por aristas y esquinas (8) en lugar de solo por aristas (4)
        #[arg(long)]
        eight: bool,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_sieve.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Distancia de cada celda a la celda más cercana de algunas clases (euclídea, exacta)
    Proximity {
        /// Ráster (GeoTIFF) del que se calcula la distancia
        input: PathBuf,
        /// Valores que cuentan como objetivos (por defecto: toda celda distinta de cero)
        #[arg(long, num_args = 1..)]
        values: Vec<f32>,
        /// Las distancias mayores que esto se dejan vacías
        #[arg(long)]
        max_distance: Option<f64>,
        /// Distancias en celdas en lugar de unidades del mapa
        #[arg(long)]
        cells: bool,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_proximity.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Rellena las celdas vacías a partir de las celdas con valor que las rodean (pesos por el
    /// inverso de la distancia en ocho direcciones)
    FillNodata {
        /// Ráster (GeoTIFF) cuyos huecos se rellenan
        input: PathBuf,
        /// Hasta dónde se buscan celdas con valor, en celdas
        #[arg(long, default_value_t = 100)]
        max_distance: usize,
        /// Pasadas de una media 3x3 sobre las celdas rellenadas
        #[arg(long, default_value_t = 0)]
        smoothing: usize,
        /// GeoTIFF; por defecto: <resultados>/<entrada>_relleno.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Quita los puntos duplicados (mismas x, y, z y los atributos pedidos)
    Dedup {
        /// Nubes LAS o LAZ de las que se quitan los puntos repetidos
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Archivo de salida (solo una entrada); por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Borra todas las copias, no solo las sobrantes
        #[arg(long)]
        all_copies: bool,
        /// Atributos que también deben coincidir: class, gps, intensity, return, count, source
        #[arg(long, value_delimiter = ',')]
        also: Vec<String>,
    },
    /// Une dos o más nubes en una y decide qué hacer con los puntos duplicados
    MergeClouds {
        /// Nubes LAS o LAZ que se unen (dos o más)
        #[arg(required = true, num_args = 2..)]
        inputs: Vec<PathBuf>,
        /// Nube unida; por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Qué hacer con los duplicados: keep (no buscarlos), mark (marcarlos como retenidos) o
        /// delete (quitarlos)
        #[arg(long, value_enum, default_value = "keep")]
        dups: DupsArg,
        /// Atributos que también deben coincidir: class, gps, intensity, return, count, source
        #[arg(long, value_delimiter = ',')]
        also: Vec<String>,
    },
    /// Puntos de una nube que han cambiado frente a una nube de referencia (detección de cambios)
    Compare {
        /// Nube en la que se buscan cambios
        input: PathBuf,
        /// Nube(s) de referencia con las que se compara
        #[arg(long, required = true)]
        reference: Vec<PathBuf>,
        /// Nube de salida con los puntos que han cambiado; por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Distancia (m) a partir de la cual un punto ha cambiado
        #[arg(long, default_value_t = 0.5)]
        distance: f64,
        /// Otros puntos cambiados que necesita un punto cambiado dentro del doble de la distancia
        #[arg(long, default_value_t = 3)]
        neighbors: usize,
    },
    /// Lleva una nube sobre una nube de referencia (punto más cercano iterativo) o sobre unos
    /// puntos de control, y escribe el resultado
    Fit {
        /// Nube que se mueve para que encaje con la de referencia
        input: PathBuf,
        /// Nube(s) de referencia sobre las que se ajusta; sin ellas, solo se usan los puntos de
        /// control
        #[arg(long, required_unless_present = "pairs")]
        reference: Vec<PathBuf>,
        /// Tabla (CSV, TXT o XLSX) de puntos de control con las columnas x, y, z (en la nube que
        /// se mueve) y x_ref, y_ref, z_ref (donde deben quedar): da el giro y el desplazamiento, y
        /// el ajuste a la referencia, si se pide, parte de ahí
        #[arg(long)]
        pairs: Option<PathBuf>,
        /// Ajusta también un factor de escala con los puntos de control
        #[arg(long, requires = "pairs")]
        scale: bool,
        /// Nube ajustada; por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Adelgazamiento (m) de los puntos usados para hallar el movimiento
        #[arg(long, default_value_t = 1.0)]
        thin: f64,
        /// Máximo desplazamiento horizontal (m) que se admite entre un punto y su pareja
        #[arg(long, default_value_t = 5.0)]
        max_xy: f64,
        /// Máxima diferencia de altura (m) que se admite entre un punto y su pareja
        #[arg(long, default_value_t = 2.0)]
        max_z: f64,
        /// Máximo de iteraciones del ajuste
        #[arg(long, default_value_t = 30)]
        iterations: usize,
        /// Se detiene cuando el movimiento de una iteración baja de este valor (m)
        #[arg(long, default_value_t = 0.01)]
        stop: f64,
        /// Solo traslada, no gira
        #[arg(long)]
        shift_only: bool,
        /// Punto a plano: distancia al plano tangente del punto de referencia
        #[arg(long)]
        plane: bool,
        /// Proporción de los pares más cercanos que se usan para hallar el movimiento (1 los
        /// conserva todos)
        #[arg(long, default_value_t = 1.0)]
        trim: f64,
    },
    /// Diferencia de altura entre pasadas como GeoTIFF, con las cifras del solape
    Swath {
        /// Nubes LAS o LAZ aéreas con ID de fuente o tiempo GPS
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Ráster de salida; por defecto, en la carpeta de resultados
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Tamaño de celda del ráster de diferencias (m)
        #[arg(long, default_value_t = 1.0)]
        cell: f64,
        /// Retornos que se usan: all, last, single
        #[arg(long, default_value = "last")]
        returns: String,
        /// Toma cada nube como una pasada en lugar del identificador de fuente del punto
        #[arg(long, conflicts_with = "gps_gap")]
        by_cloud: bool,
        /// Halla las pasadas a partir de los saltos del tiempo GPS mayores que esto (s), cuando el
        /// identificador de fuente del punto no las guarda
        #[arg(long)]
        gps_gap: Option<f64>,
    },
    /// Pasadas de una nube aérea halladas a partir de los saltos del tiempo GPS: cuántas hay,
    /// cuándo, cuántos puntos tienen y dónde. Con --assign, copias de las nubes que llevan el
    /// número de pasada
    #[command(name = "flightlines")]
    FlightLines {
        /// Nubes LAS o LAZ aéreas con tiempo GPS
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Un silencio del tiempo GPS mayor que esto (s) separa dos pasadas
        #[arg(long, default_value_t = 30.0)]
        gap: f64,
        /// Los tramos con menos puntos no son pasadas
        #[arg(long, default_value_t = 1000)]
        min_points: u64,
        /// Los tramos más cortos que esto (s) no son pasadas
        #[arg(long, default_value_t = 0.0)]
        min_duration: f64,
        /// Escribe el número de pasada en copias de las nubes: `source-id` o `user-data`
        #[arg(long)]
        assign: Option<String>,
        /// No escribe la tabla de resultados en CSV
        #[arg(long)]
        no_csv: bool,
        /// Sin capa de polígonos con el contorno de cada pasada
        #[arg(long)]
        no_vector: bool,
        /// Carpeta de la tabla y de las copias; por defecto: la carpeta de resultados de la primera
        /// nube
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Polígonos de Voronoi (y, con --delaunay, las aristas de Delaunay) de una capa de puntos, con
    /// los atributos de cada punto
    Voronoi {
        /// Una capa de puntos
        input: PathBuf,
        /// Las celdas se cortan por `bbox` (la caja de los puntos, algo mayor) o por una capa de
        /// polígonos; sin ello, se dejan fuera las celdas de los puntos del borde
        #[arg(long)]
        clip: Option<String>,
        /// Escribe también las aristas de la triangulación de Delaunay
        #[arg(long)]
        delaunay: bool,
        /// Los polígonos: `.shp`, `.gpkg` o `.geojson`; por defecto:
        /// <resultados>/<entrada>_voronoi.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Densidad de puntos por celdas de Voronoi, para comprobar una nube: n / suma de las áreas de
    /// las celdas de los puntos de cada celda ráster, con la proporción de celdas que alcanzan un
    /// umbral
    #[command(name = "voronoi-density")]
    VoronoiDensity {
        /// Nubes LAS o LAZ de las que se mide la densidad
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Celda del ráster de densidad (m)
        #[arg(long, default_value_t = 5.0)]
        cell: f64,
        /// Puntos por m2 que debe alcanzar la densidad
        #[arg(long, default_value_t = 8.0)]
        threshold: f64,
        /// Retornos que se usan: A, F, L o números; por defecto F (primeros retornos: pulsos)
        #[arg(long, default_value = "F")]
        returns: String,
        /// Clases que se usan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
        /// Una celda de Voronoi mayor que esto (m2) es un hueco en los datos
        #[arg(long, default_value_t = 100.0)]
        max_cell_area: f64,
        /// Sin ráster de 1 donde se alcanza el umbral y 0 donde no
        #[arg(long)]
        no_pass_fail: bool,
        /// No escribe la tabla de resultados en CSV
        #[arg(long)]
        no_csv: bool,
        /// Lado de las teselas y su margen (m)
        #[arg(long, default_value_t = 250.0)]
        tile: f64,
        /// Margen (m) que cada tesela toma de sus vecinas
        #[arg(long, default_value_t = 20.0)]
        buffer: f64,
        /// Ruta base de los resultados; por defecto: <resultados>/<primera nube>_vdensidad
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Dibuja una nube (planta, 3D o perfil) en un PNG, como hace el visor
    Render {
        /// Nubes LAS o LAZ que dibujar
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// PNG que escribir; por defecto: junto a la primera entrada
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Vista: planta, 3D o perfil
        #[arg(long, value_enum, default_value_t = ViewArg::Plan)]
        view: ViewArg,
        /// Atributo con el que se colorean los puntos
        #[arg(long, value_enum, default_value_t = ColorArg::Elevation)]
        color: ColorArg,
        /// Tamaño de la imagen: ANCHOxALTO
        #[arg(long, default_value = "1600x1000")]
        size: String,
        /// Puntos que se guardan en memoria (se carga uno de cada N)
        #[arg(long, default_value_t = 8_000_000)]
        max_points: usize,
        /// Tamaño del punto, en píxeles
        #[arg(long, default_value_t = 1)]
        point_size: usize,
        /// 3D: rotación y elevación en grados
        #[arg(long, default_value_t = 30.0, allow_negative_numbers = true)]
        yaw: f64,
        /// 3D: elevación de la cámara, en grados
        #[arg(long, default_value_t = 35.0)]
        pitch: f64,
        /// Perfil: x1,y1,x2,y2,ancho de la caja del perfil
        #[arg(long)]
        profile: Option<String>,
        /// Planta: TIN sombreado bajo los puntos, a partir de las clases dadas (p. ej. 2; vacío:
        /// todas)
        #[arg(long)]
        shade: Option<String>,
        /// Planta: curvas de nivel cada tanto
        #[arg(long)]
        contours: Option<f64>,
        /// Clases que se dibujan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
    },
    /// Extrae puntos de LAS/LAZ a LAS/LAZ, a columnas ASCII, a un shapefile de puntos 3D o a una escena de Gaussian Splatting
    Export {
        /// Nubes LAS o LAZ que exportar
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Archivo (o, con varias entradas, una carpeta). .laz y .las escriben una nube, .shp un shapefile PointZ, .splat una escena de Gaussian Splatting (una gaussiana redonda por punto, con su color) y cualquier otro, texto
        #[arg(short, long)]
        output: PathBuf,
        /// Exporta alturas sobre el suelo: cada nube menos su MDT
        #[arg(long)]
        normalize: bool,
        /// MDT con el que normalizar (una entrada); por defecto: el MDT más reciente hecho con cada
        /// nube
        /// Con varias nubes puede repetirse, un MDT por hoja: se emparejan por el nombre
        #[arg(long)]
        dtm: Vec<PathBuf>,
        /// Columnas en orden: x,y,z,intensity,return,returns,class,source,red,green,blue
        #[arg(long, value_delimiter = ',', default_values_t = ["x".to_string(), "y".to_string(), "z".to_string()])]
        items: Vec<String>,
        /// Separador de columnas del texto
        #[arg(long, default_value = ",")]
        delimiter: String,
        /// Escribe una primera línea con los nombres de las columnas
        #[arg(long)]
        header: bool,
        /// Decimales de las coordenadas
        #[arg(long, default_value_t = 2)]
        decimals: usize,
        /// Clases que se exportan: 2,5 o ~7,18
        #[arg(long)]
        class: Option<String>,
        /// Retornos que se exportan: A, F, L o números
        #[arg(long)]
        returns: Option<String>,
        /// Elevación mínima (m) de los puntos que se exportan
        #[arg(long, allow_negative_numbers = true)]
        zmin: Option<f64>,
        /// Elevación máxima (m) de los puntos que se exportan
        #[arg(long, allow_negative_numbers = true)]
        zmax: Option<f64>,
        /// Conserva un punto de cada tantos
        #[arg(long, default_value_t = 1)]
        decimate: u64,
    },
    /// Lo que admite cada orden, como JSON: las opciones que dibuja un constructor de flujos para
    /// cada herramienta
    Schema,
    /// Servidor MCP (Protocolo de Contexto de Modelo) por la entrada y la salida estándar: cada
    /// orden de hipso es una herramienta que un asistente o cualquier cliente MCP puede descubrir y
    /// llamar. Se configura en el cliente como la orden `hipso mcp`
    Mcp,
    /// Ejecuta un flujo guardado por el constructor de flujos (un `.model.json`): cada nodo es una
    /// orden de este programa, ejecutada en orden; los productos conservados van a la carpeta de
    /// resultados
    Run {
        /// El flujo
        model: PathBuf,
        /// Sustituye un nodo de entrada (por su nombre o identificador): `nombre=ruta`
        #[arg(long = "input")]
        inputs: Vec<String>,
        /// Sigue la última ejecución sin terminar de este flujo (tras un corte, una cancelación o
        /// unos fallos): lo ya hecho no se repite
        #[arg(long)]
        resume: bool,
        /// Da valor a un parámetro del flujo, o a una opción de un nodo: `nombre=valor` o
        /// `nodo.opción=valor`
        #[arg(long = "set")]
        set: Vec<String>,
        /// Ejecuta solo hasta este nodo (identificador o nombre): él y lo que lo alimenta
        #[arg(long)]
        until: Option<String>,
        /// Cuántas teselas tratar a la vez (0: las que admitan los núcleos y la memoria)
        #[arg(long, default_value_t = 0)]
        jobs: usize,
    },
    /// Comprueba un flujo: lista lo que impide ejecutarlo (un bucle, un archivo u opción que falta)
    ModelValidate {
        /// El flujo
        model: PathBuf,
    },
    /// Extrae los valores de uno o varios rásteres a una capa: un campo nuevo por banda con el valor bajo cada elemento (en el punto o en un punto interior de la línea o del polígono)
    Extract {
        /// La capa (puntos, líneas o polígonos), en el mismo sistema que los rásteres
        layer: PathBuf,
        /// Un ráster (se repite para varios)
        #[arg(long, required = true)]
        raster: Vec<PathBuf>,
        /// Bandas que extraer, contando desde 1 (por defecto, todas)
        #[arg(long, value_delimiter = ',')]
        bands: Vec<usize>,
        /// Interpola entre los cuatro centros de celda más cercanos en lugar de tomar la celda que contiene el punto
        #[arg(long)]
        bilinear: bool,
        /// Prefijo de los campos nuevos
        #[arg(long, default_value = "")]
        prefix: String,
        /// Capa de salida; por defecto: <resultados>/<capa>_valores.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Une a una capa las columnas de una tabla (csv, texto o xlsx) o de otra capa por un campo clave
    JoinTable {
        /// La capa a la que se añaden las columnas (.gpkg, .shp o .geojson)
        layer: PathBuf,
        /// La tabla (.csv, texto o .xlsx) o la capa (.shp, .gpkg, .geojson, .kml o .gml) de la que salen las columnas
        table: PathBuf,
        /// Campo clave de la capa
        #[arg(long)]
        layer_key: String,
        /// Columna clave de la tabla (por defecto, el mismo nombre)
        #[arg(long)]
        table_key: Option<String>,
        /// Prefijo de los campos nuevos
        #[arg(long, default_value = "")]
        prefix: String,
        /// Capa de salida; por defecto: <resultados>/<capa>_union.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Consulta SQL (SELECT con JOIN, WHERE, GROUP BY, ORDER BY y LIMIT) sobre una o varias capas
    Query {
        /// La consulta, por ejemplo: SELECT p.nombre, count(*) AS n FROM parcelas p JOIN arboles a ON p.id = a.parcela GROUP BY p.nombre
        sql: String,
        /// Las capas que se consultan (.shp, .gpkg, .geojson…); cada una se llama como su archivo, sin la extensión
        #[arg(long = "layer", required = true, num_args = 1..)]
        layers: Vec<PathBuf>,
        /// Una relación de uno a muchos para las funciones rel_* y parent, como NOMBRE=PADRE.campo>HIJA.campo
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Salida: un .csv o, si la consulta pide la geometría (SELECT *, …), una capa (.gpkg, .shp o .geojson); por defecto: <resultados>/consulta.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Calculadora de campos: añade (o rellena) un campo de una capa con el resultado de una expresión ($area, $length, overlay_*, rel_*, parent…); el resto de capas están a la vista de la expresión
    FieldCalc {
        /// La capa a la que se añade el campo
        input: PathBuf,
        /// El nombre del campo (si existe, se sobrescribe)
        #[arg(long)]
        field: String,
        /// La expresión, por ejemplo: round($area / 10000, 2)
        #[arg(long)]
        expression: String,
        /// Solo se calculan los elementos que cumplen esta otra expresión; el resto queda vacío
        #[arg(long = "where")]
        where_: Option<String>,
        /// Otras capas que la expresión puede consultar
        #[arg(long = "layer")]
        layers: Vec<PathBuf>,
        /// Una relación de uno a muchos, como NOMBRE=PADRE.campo>HIJA.campo
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Capa de salida; por defecto: <resultados>/<capa>_calculada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Mueve, gira y escala los elementos de una capa (todos, o los que cumplen una expresión) alrededor del centro de ese conjunto
    TransformFeatures {
        /// La capa
        input: PathBuf,
        /// Desplazamiento en X, en las unidades de la capa (metros si está en grados)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        dx: f64,
        /// Desplazamiento en Y
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        dy: f64,
        /// Giro en grados, antihorario, alrededor del centro del conjunto
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        angle: f64,
        /// Factor de escala alrededor del centro del conjunto
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
        /// Solo se transforman los elementos que cumplen esta expresión
        #[arg(long = "where")]
        where_: Option<String>,
        /// Capa de salida; por defecto: <resultados>/<capa>_transformada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Selecciona por expresión: escribe solo los elementos de una capa para los que la expresión es verdadera
    SelectExpression {
        /// La capa
        input: PathBuf,
        /// La expresión, por ejemplo: "altura" > 20 AND overlay_intersects('zonas')
        #[arg(long)]
        expression: String,
        /// Otras capas que la expresión puede consultar
        #[arg(long = "layer")]
        layers: Vec<PathBuf>,
        /// Una relación de uno a muchos, como NOMBRE=PADRE.campo>HIJA.campo
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Capa de salida; por defecto: <resultados>/<capa>_seleccion.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Estadísticas por grupos de una capa: número, suma, media, mínimo, máximo… de campos numéricos
    GroupStats {
        /// La capa (.gpkg, .shp o .geojson)
        input: PathBuf,
        /// Campos por los que agrupar (uno por cada valor distinto o combinación)
        #[arg(long = "by")]
        by: Vec<String>,
        /// Campos numéricos que se resumen
        #[arg(long = "values", required = true, num_args = 1..)]
        values: Vec<String>,
        /// Estadísticas: count, sum, avg, min, max, stddev, median, variance
        #[arg(long, value_delimiter = ',', default_value = "count,sum,avg,min,max")]
        stats: Vec<String>,
        /// Tabla de salida (.csv); por defecto: <resultados>/<capa>_estadisticas.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Tabla dinámica de una capa: filas por unos campos, columnas por los valores de otro y un agregado en cada celda
    Pivot {
        /// La capa (.gpkg, .shp o .geojson)
        input: PathBuf,
        /// Campos de las filas
        #[arg(long = "rows", required = true, num_args = 1..)]
        rows: Vec<String>,
        /// Campo cuyos valores forman las columnas
        #[arg(long)]
        cols: String,
        /// Campo que se agrega en cada celda (sin él, se cuentan los elementos)
        #[arg(long)]
        value: Option<String>,
        /// Agregado: count, sum, avg, min, max, median, stddev
        #[arg(long, default_value = "count")]
        agg: String,
        /// Tabla de salida (.csv); por defecto: <resultados>/<capa>_dinamica.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Qué rejillas necesita pasar de un sistema de coordenadas a otro y dónde están; con --fetch, las descarga de la CDN de PROJ
    Grids {
        /// Sistema de origen (código EPSG o definición); sin él se listan los directorios de rejillas
        #[arg(long)]
        from: Option<String>,
        /// Sistema de destino (código EPSG o definición)
        #[arg(long)]
        to: Option<String>,
        /// Descarga las rejillas que faltan de la CDN de PROJ a la caché (hace falta red)
        #[arg(long)]
        fetch: bool,
    },
    /// Lista lo que ofrece un servicio web WMS, WMTS o WFS (capas, sistemas de coordenadas y formatos)
    WebLayers {
        /// La dirección del servicio (con o sin la petición GetCapabilities)
        url: String,
    },
    /// Descarga elementos de un servicio WFS como una capa GeoJSON (en longitud y latitud, o GML convertido)
    WfsDownload {
        /// La dirección del servicio WFS
        url: String,
        /// El tipo de elemento (nombre que da web-layers)
        #[arg(long)]
        layer: String,
        /// Solo lo que cae en este cuadro de longitud y latitud: oeste,sur,este,norte
        #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
        bbox: Option<Vec<f64>>,
        /// Como máximo este número de elementos
        #[arg(long)]
        max: Option<u32>,
        /// Capa de salida (.geojson); por defecto: <resultados>/<tipo>.geojson junto al directorio actual
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Combina capas del mismo tipo de geometría en una (los campos son la unión de los de todas)
    Merge {
        /// Las capas que combinar
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Añade un campo con el nombre del archivo de origen de cada elemento
        #[arg(long)]
        origin: Option<String>,
        /// Capa de salida; por defecto: <resultados>/<primera>_combinada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Divide una capa en una por cada valor distinto de un campo (un archivo por rodal, por especie...)
    Split {
        /// La capa que se divide (.gpkg, .shp o .geojson)
        input: PathBuf,
        /// El campo por el que dividir
        #[arg(long)]
        field: String,
        /// Carpeta de salida; por defecto: <resultados>/<capa>_partes
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Recorta una capa de puntos, líneas o polígonos con los polígonos de otra (con --erase, borra lo que cubren)
    ClipVector {
        /// La capa que recortar
        input: PathBuf,
        /// Los polígonos con los que recortar
        #[arg(long)]
        mask: PathBuf,
        /// Borra lo que cubren los polígonos en lugar de conservarlo
        #[arg(long)]
        erase: bool,
        /// Capa de salida; por defecto: <resultados>/<capa>_recortada.<ext> (o _borrada)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Distancia de cada elemento al elemento más cercano de otra capa, con su número de orden y, si se pide, uno de sus campos
    Near {
        /// La capa
        input: PathBuf,
        /// La capa de la que se busca el elemento más cercano
        #[arg(long)]
        to: PathBuf,
        /// Campo de la otra capa que se copia del elemento más cercano
        #[arg(long)]
        carry: Option<String>,
        /// Distancia máxima: los más lejanos quedan sin valor
        #[arg(long)]
        max: Option<f64>,
        /// Capa de salida; por defecto: <resultados>/<capa>_cercania.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Estadísticas de resumen de campos numéricos de una capa o tabla, por grupos de un campo (recuento, suma, media, mínimo, máximo, desviación)
    Summary {
        /// La capa o la tabla (csv, texto, xlsx)
        input: PathBuf,
        /// Campo por el que agrupar (sin él, un solo grupo)
        #[arg(long)]
        by: Option<String>,
        /// Campos numéricos que resumir, separados por comas (por defecto, todos los numéricos)
        #[arg(long, value_delimiter = ',')]
        fields: Vec<String>,
        /// Tabla CSV de salida; por defecto: <resultados>/<entrada>_resumen.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Comprueba la topología de una capa: polígonos que se solapan, huecos entre polígonos y contornos que se cruzan consigo mismos; en líneas, cabos sueltos
    Topology {
        /// La capa de polígonos o de líneas
        input: PathBuf,
        /// Tolerancia: superficie mínima de un solape o un hueco, o distancia a la que dos extremos de línea se tienen por unidos
        #[arg(long, default_value_t = 1e-6)]
        tolerance: f64,
        /// Tabla CSV del informe; por defecto: <resultados>/<capa>_topologia.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Repara la topología de una capa: ajusta los vértices cercanos de polígonos vecinos para que sus bordes coincidan, quita los solapes, rellena los huecos pequeños entre polígonos y, en líneas, une los extremos que se quedan cortos. Los atributos se conservan
    FixTopology {
        /// La capa de polígonos o de líneas
        input: PathBuf,
        /// Distancia de ajuste, en las unidades de la capa (metros si está en grados): los vértices (en líneas, los extremos) más cercanos se unen y los que quedan cerca del borde de otro elemento se apoyan en él. 0 no ajusta
        #[arg(long, default_value_t = 0.0)]
        snap: f64,
        /// Superficie máxima de un hueco entre polígonos que se rellena con el vecino con el que comparte más borde. 0 no rellena huecos
        #[arg(long, default_value_t = 0.0)]
        max_gap: f64,
        /// A quién se queda la superficie que comparten dos polígonos
        #[arg(long, value_enum, default_value_t = PolyOverlapArg::Larger)]
        overlaps: PolyOverlapArg,
        /// Capa de salida; por defecto: <resultados>/<capa>_reparada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Quita vértices de las líneas y de los contornos de una capa (Douglas y Peucker): el borde que comparten dos polígonos se simplifica una vez para los dos, de modo que no se abren huecos
    Simplify {
        /// La capa de líneas o de polígonos
        input: PathBuf,
        /// Tolerancia en las unidades de la capa (metros si está en grados): un vértice se queda si se aleja de la recta entre sus vecinos más de esta distancia
        #[arg(long)]
        tolerance: f64,
        /// Simplifica cada contorno por separado, sin cuidar que los bordes comunes sigan coincidiendo
        #[arg(long)]
        independent: bool,
        /// Capa de salida; por defecto: <resultados>/<capa>_simplificada.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Traza la paralela de cada línea a una distancia: positiva a su izquierda según se recorre, negativa a su derecha. Las esquinas exteriores llevan inglete y los lazos de las interiores se recortan
    Parallel {
        /// La capa de líneas
        input: PathBuf,
        /// Distancia en las unidades de la capa, o en metros si está en grados (positiva: a la izquierda; negativa: a la derecha)
        #[arg(long, allow_hyphen_values = true)]
        distance: f64,
        /// Límite de la inglete en las esquinas exteriores, en múltiplos de la distancia; más allá se corta con un bisel
        #[arg(long, default_value_t = 2.0)]
        miter: f64,
        /// Capa de salida; por defecto: <resultados>/<capa>_paralela.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Quita y renombra campos de la tabla de una capa, conservando los demás con sus tipos
    Fields {
        /// La capa
        input: PathBuf,
        /// Campos que quitar (varios, separados por comas)
        #[arg(long, value_delimiter = ',')]
        drop: Vec<String>,
        /// Campos que renombrar, como `viejo=nuevo` (varios, separados por comas)
        #[arg(long, value_delimiter = ',')]
        rename: Vec<String>,
        /// Capa de salida; por defecto: <resultados>/<capa>_campos.<ext>
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Rasteriza una capa: cada celda recibe el valor de un campo del último elemento que la cubre (o 1)
    Rasterize {
        /// La capa
        layer: PathBuf,
        /// Ráster de referencia: toma sus celdas
        #[arg(long)]
        reference: Option<PathBuf>,
        /// Tamaño de celda cuando no hay referencia
        #[arg(long)]
        cell: Option<f64>,
        /// Campo con el valor que se pinta (sin él, 1)
        #[arg(long)]
        field: Option<String>,
        /// GeoTIFF de salida; por defecto: <resultados>/<capa>_raster.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Filtro focal de un ráster: media, mediana, mínimo, máximo, suma, rango, desviación o mayoría sobre una ventana
    Focal {
        /// El ráster (GeoTIFF)
        input: PathBuf,
        /// mean, median, min, max, sum, range, std, majority o gaussian
        #[arg(long, default_value = "mean")]
        stat: String,
        /// Radio de la ventana en celdas
        #[arg(long, default_value_t = 1)]
        radius: usize,
        /// Ventana circular en lugar de cuadrada
        #[arg(long)]
        circle: bool,
        /// Desviación típica del filtro gaussiano, en celdas (por defecto, la mitad del radio)
        #[arg(long)]
        sigma: Option<f32>,
        /// Menos celdas con valor que esto dejan la celda vacía
        #[arg(long, default_value_t = 1)]
        min_valid: usize,
        /// GeoTIFF de salida; por defecto: <resultados>/<entrada>_focal.tif
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Estadísticas de un ráster (recuento, mínimo, máximo, media, desviación, mediana, percentiles) y su histograma
    Rstats {
        /// El ráster (GeoTIFF)
        input: PathBuf,
        /// Intervalos del histograma
        #[arg(long, default_value_t = 20)]
        bins: usize,
        /// CSV del histograma; por defecto: <resultados>/<entrada>_histograma.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Área de cada clase de un ráster dentro de cada zona de otro (tabular área), como CSV
    Tabulate {
        /// El ráster de zonas (clases enteras)
        zones: PathBuf,
        /// El ráster de clases que se mide dentro de cada zona
        #[arg(long)]
        values: PathBuf,
        /// CSV de salida; por defecto: <resultados>/<zonas>_tabulado.csv
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Métricas por celda de la rejilla: elevación y, opcionalmente, intensidad y estratos
    Metrics {
        /// Nubes LAS o LAZ de las que se calculan las métricas
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Modelo del suelo (GeoTIFF o rejilla ASCII); por defecto: el MDT más reciente hecho con
        /// esta misma nube
        /// Con varias nubes puede repetirse, un MDT por hoja: se emparejan por el nombre
        #[arg(long)]
        dtm: Vec<PathBuf>,
        /// Capa de celdas de salida (o .csv si se da uno); por defecto:
        /// <resultados>/<entrada>_metricas_<celda>m.gpkg
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Lado de las celdas en las que se calculan las métricas (m)
        #[arg(long, default_value_t = 15.0)]
        cell: f64,
        /// Altura de corte para las métricas de cobertura
        #[arg(long, default_value_t = 2.0)]
        heightbreak: f64,
        /// Solo cuentan los puntos por encima de esta altura (m). Usa el mismo valor que
        /// `clip --minht` al sacar las métricas de las parcelas de un modelo: si no, las de las
        /// celdas incluyen el suelo y el mapa del modelo sale mal (por defecto, todos)
        #[arg(long)]
        minht: Option<f64>,
        /// Con varias hojas, da a las celdas del borde de cada hoja los puntos de las vecinas a
        /// menos de tantos metros (al menos una celda) y escribe cada celda una sola vez (0: cada
        /// hoja por separado)
        #[arg(long, default_value_t = 50.0)]
        neighbors: f64,
        /// Menor número de puntos con que una celda tiene métricas; con menos queda vacía
        #[arg(long, default_value_t = 4)]
        min_points: u32,
        /// Máximo de memoria, en MiB, para las alturas de los puntos (las nubes mayores requieren
        /// más pasadas)
        #[arg(long, default_value_t = 512)]
        memory_mb: u64,
        /// Escribe también métricas de intensidad en <nombre de salida>_intensity (mismo formato
        /// que la salida)
        #[arg(long)]
        intensity: bool,
        /// Escribe además las métricas por estratos (<nombre de salida>_strata) y de estructura
        /// (<nombre de salida>_estructura) en el mismo formato que la salida
        #[command(flatten)]
        groups: GroupArgs,
        /// Clases que cuentan: 2,5 o ~7,18 para todas menos esas
        #[arg(long)]
        class: Option<String>,
        /// Retornos que cuentan: A, F, L o números (p. ej. 1,2)
        #[arg(long)]
        returns: Option<String>,
        /// Elevación (o altura) mínima de los puntos que cuentan
        #[arg(long, allow_negative_numbers = true)]
        zmin: Option<f64>,
        /// Elevación (o altura) máxima de los puntos que cuentan
        #[arg(long, allow_negative_numbers = true)]
        zmax: Option<f64>,
        #[command(flatten)]
        same: SameArgs,
        /// Formato de salida: capa de celdas, tabla de texto o ambos (por defecto: según el
        /// nombre de la salida)
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
        /// Escribe las métricas como rásteres multibanda (GeoTIFF): una banda por métrica, con su
        /// nombre como descripción de la banda, para llevarlas a un modelo de aprendizaje
        /// automático. Hay un ráster por grupo: la salida (elevación) y, con --intensity,
        /// --strata y --structure, <salida>_intensity, <salida>_strata y <salida>_estructura. Una
        /// salida .tif lo activa por sí sola. Con --format se escriben además los formatos que
        /// pida: `--raster --format both` da capa, tabla y rásteres de una sola pasada
        #[arg(long)]
        raster: bool,
    },
}

/// `a,b,c` como números.
fn numbers(text: &str, n: usize, what: &str) -> Result<Vec<f64>> {
    let v: Vec<f64> = text
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    if v.len() == n {
        Ok(v)
    } else {
        Err(hipso_core::Error::Param(format!(
            "{what} necesita {n} números separados por comas, no '{text}'"
        )))
    }
}

/// La ruta de salida: la dada o, si no, `<resultados>/<entrada>_<etiqueta>.<ext>` (un nombre libre:
/// un producto anterior nunca se sobrescribe salvo que se dé su ruta). Un punto `x,y` de una
/// opción.
fn xy(text: &str, option: &str) -> std::result::Result<[f64; 2], hipso_core::Error> {
    let bad = || hipso_core::Error::Param(format!("{option}: «{text}» no es x,y"));
    let (x, y) = text.split_once(',').ok_or_else(bad)?;
    let n = |t: &str| t.trim().parse::<f64>().map_err(|_| bad());
    Ok([n(x)?, n(y)?])
}

/// La tolerancia con que se unen puntos y líneas casi coincidentes: 1 mm. En grados (0,00000001°)
/// solo si la capa no declara su sistema y su extensión sugiere que lo son.
fn snap_tolerance(input: &Path, d: &hipso_core::view::VectorData, projected: bool) -> f64 {
    if projected {
        return 1e-3;
    }
    let geographic = match hipso_core::crs::epsg_of(input) {
        Some(e) => (4000..5000).contains(&e),
        None => d.bounds[2].abs() <= 360.0 && d.bounds[0].abs() <= 360.0 && d.bounds[3].abs() <= 90.0 && d.bounds[1].abs() <= 90.0,
    };
    if geographic { 1e-8 } else { 1e-3 }
}

/// Una capa en la que medir en metros: si está en grados, su copia en UTM y cómo devolverla.
type Measured = (hipso_core::view::VectorData, hipso_core::view::GeomKind, Option<String>, Option<hipso_core::metric::Metric>);

fn metric_layer(path: &Path) -> Result<Measured> {
    let (mut d, kind, prj) = hipso_core::vecops::read_layer(path)?;
    let metric = hipso_core::metric::Metric::of(path, d.bounds);
    if let Some(m) = &metric {
        eprintln!("aviso: {}", m.note());
        d = m.project(&d)?;
    }
    Ok((d, kind, prj, metric))
}

fn is_cloud_file(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"))
}

fn restore(metric: &Option<hipso_core::metric::Metric>, d: &mut hipso_core::view::VectorData) -> Result<()> {
    match metric {
        Some(m) => m.restore(d),
        None => Ok(()),
    }
}

/// La extensión de la capa de salida: GeoJSON si la entrada lo es y, si no, la de los resultados
/// vectoriales (GeoPackage, o shapefile con `--shapefile`).
fn layer_ext(p: &Path) -> String {
    match p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()) {
        Some(e) if e == "geojson" => e,
        _ => hipso_core::paths::vector_ext().into(),
    }
}

/// Lleva la segunda capa al sistema de la primera cuando las dos declaran uno y es distinto.
/// Devuelve el aviso que lo cuenta.
fn align_polygons(first: &Path, second: &Path, b: &mut hipso_core::geomops::PolyLayer) -> Result<String> {
    match (hipso_core::crs::epsg_of(first), hipso_core::crs::epsg_of(second)) {
        (Some(x), Some(y)) if x != y => {
            *b = hipso_core::geomops::reproject_layer(b, y, x)?;
            Ok(format!("\naviso: «{}» estaba en EPSG:{y} y se ha pasado a EPSG:{x}, el de «{}»", paths::stem(second), paths::stem(first)))
        }
        _ => Ok(String::new()),
    }
}

/// Lo mismo para una capa leída como datos de visor.
fn align_data(first: &Path, second: &Path, b: &mut hipso_core::view::VectorData) -> Result<String> {
    match (hipso_core::crs::epsg_of(first), hipso_core::crs::epsg_of(second)) {
        (Some(x), Some(y)) if x != y => {
            hipso_core::reproject::vector_data(b, y, x)?;
            Ok(format!("\naviso: «{}» estaba en EPSG:{y} y se ha pasado a EPSG:{x}, el de «{}»", paths::stem(second), paths::stem(first)))
        }
        _ => Ok(String::new()),
    }
}

/// Diferencia (o diferencia simétrica) de dos capas de polígonos.
fn difference_layers(first: &Path, second: &Path, make_valid: bool, output: Option<PathBuf>, symmetric: bool) -> Result<String> {
    use hipso_core::geomops;
    let (mut a, mut b) = (geomops::read_polygons(first)?, geomops::read_polygons(second)?);
    if make_valid {
        a = geomops::make_valid(&a)?.0;
        b = geomops::make_valid(&b)?.0;
    }
    let warn = align_polygons(first, second, &mut b)?;
    let r = if symmetric { geomops::symmetric_difference(&a, &b)? } else { geomops::difference(&a, &b)? };
    let out = out_path(output, first, if symmetric { "difsimetrica" } else { "diferencia" }, hipso_core::paths::vector_ext());
    geomops::write_polygons(&r, &out)?;
    Ok(format!("{} piezas -> {}{warn}", r.features.len(), out.display()))
}

/// Un punto por elemento: su centroide o un punto que cae dentro de él.
fn representative_layer(input: &Path, output: Option<PathBuf>, on_surface: bool) -> Result<String> {
    let (d, kind, prj) = hipso_core::vecops::read_layer(input)?;
    let r = hipso_core::vecops::representative_points(&d, kind, on_surface);
    let out = out_path(output, input, if on_surface { "puntos_sup" } else { "centroides" }, &layer_ext(input));
    hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Point, prj.as_deref())?;
    Ok(format!("{} puntos -> {}", r.features.len(), out.display()))
}

/// Una capa cargada para una consulta.
struct QueryLayer {
    name: String,
    path: PathBuf,
    data: hipso_core::view::VectorData,
    kind: hipso_core::view::GeomKind,
    prj: Option<String>,
}

/// Lee las capas de `--layer`: una ruta, que se llama como su archivo, o `NOMBRE=ruta`.
fn load_query_layers(specs: &[String]) -> hipso_core::Result<Vec<QueryLayer>> {
    let mut out = Vec::new();
    for s in specs {
        let (name, path) = match s.split_once('=') {
            Some((n, p)) if !n.is_empty() && !p.is_empty() => (n.to_string(), PathBuf::from(p)),
            _ => (paths::stem(Path::new(s)), PathBuf::from(s)),
        };
        let (data, kind, prj) = hipso_core::vecops::read_layer(&path)?;
        out.push(QueryLayer { name, path, data, kind, prj });
    }
    Ok(out)
}

/// El entorno de una consulta con esas capas y las relaciones `NOMBRE=PADRE.campo>HIJA.campo`.
fn query_env<'a>(layers: &'a [QueryLayer], relations: &[String]) -> hipso_core::Result<hipso_core::exprenv::Env<'a>> {
    use hipso_core::exprenv::{Env, Layer, Link};
    let mut links = Vec::new();
    for r in relations {
        let bad = || hipso_core::Error::Param(format!("la relación «{r}» debe ser NOMBRE=PADRE.campo>HIJA.campo"));
        let (name, rest) = r.split_once('=').ok_or_else(bad)?;
        let (p, c) = rest.split_once('>').ok_or_else(bad)?;
        let (pl, pf) = p.rsplit_once('.').ok_or_else(bad)?;
        let (cl, cf) = c.rsplit_once('.').ok_or_else(bad)?;
        links.push(Link { name: name.trim().into(), parent: pl.trim().into(), parent_field: pf.trim().into(), child: cl.trim().into(), child_field: cf.trim().into() });
    }
    let current = layers.first().map_or("", |l| l.name.as_str());
    let metric = layers.first().and_then(|l| hipso_core::metric::Metric::of(&l.path, l.data.bounds));
    Ok(Env::new(current, layers.iter().map(|l| Layer { name: &l.name, data: &l.data, kind: l.kind }).collect(), links).with_metric(metric))
}

/// Escribe el resultado de una consulta: CSV, o una capa si trae geometría.
fn write_table(out: &Path, t: &hipso_core::sqltable::Table, env: &hipso_core::exprenv::Env, layers: &[QueryLayer]) -> hipso_core::Result<()> {
    let ext = out.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    if matches!(ext.as_str(), "csv" | "txt" | "tsv") {
        std::fs::write(out, t.to_csv())?;
        return Ok(());
    }
    let Some((li, _)) = &t.geometry else {
        return Err(hipso_core::Error::Param("una salida que no es CSV necesita que la consulta pida la geometría (por ejemplo SELECT *, …)".into()));
    };
    let (d, kind) = t.to_layer(env);
    let kind = kind.unwrap_or(layers[*li].kind);
    hipso_core::vector::write_layer(out, &d, kind, layers[*li].prj.as_deref())
}

fn out_path(given: Option<PathBuf>, input: &Path, tag: &str, ext: &str) -> PathBuf {
    given.unwrap_or_else(|| paths::unique(&paths::product(input, tag, ext)))
}

/// El MDT dado o, si no, el más reciente hecho con `input`.
fn dtm_for(given: Option<PathBuf>, input: &Path) -> Result<PathBuf> {
    given.or_else(|| paths::find_dtm(input)).ok_or_else(|| {
        hipso_core::Error::Param(format!(
            "no se ha indicado MDT y no hay ninguno hecho a partir de {} en {}: ejecuta antes `dtm` o indica --dtm",
            input.display(),
            paths::results_dir(input).display()
        ))
    })
}

/// El MDT de `input` entre los dados con `--dtm`: el único si solo hay una nube o, con varias, el
/// que lleva su nombre (en `index`, hecho con esos mismos). Sin `--dtm`, el más reciente hecho con
/// `input`.
fn dtm_among(given: &[PathBuf], index: &paths::NameIndex, input: &Path) -> Result<PathBuf> {
    match given {
        [] => dtm_for(None, input),
        [one] => Ok(one.clone()),
        many => index.pair(input).cloned().ok_or_else(|| {
            hipso_core::Error::Param(format!(
                "entre los {} MDT de --dtm no hay uno, y solo uno, con el nombre de {}",
                many.len(),
                input.display()
            ))
        }),
    }
}

/// Un solo MDT no vale para varias hojas: cada una necesita el suyo.
fn check_dtms(given: &[PathBuf], sheets: usize) -> Result<()> {
    if sheets > 1 && given.len() == 1 {
        return Err(hipso_core::Error::Param(
            "--dtm indica un solo MDT para varias hojas: repítelo, uno por hoja, o quítalo".into(),
        ));
    }
    Ok(())
}

fn smoothing_of(a: SmoothArg) -> Smoothing {
    match a {
        SmoothArg::Mean => Smoothing::Mean,
        SmoothArg::Median => Smoothing::Median,
        SmoothArg::Gaussian => Smoothing::Gaussian,
    }
}

/// `-o` da nombre a un resultado; con varias hojas cada una tiene el suyo, así que no se admite
/// `-o`.
fn single_output(output: Option<PathBuf>, sheets: usize) -> Result<Option<PathBuf>> {
    if sheets > 1 && output.is_some() {
        return Err(hipso_core::Error::Param(
            "con varias hojas cada una tiene su propio resultado: quita -o".into(),
        ));
    }
    Ok(output)
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .map_or("las".into(), |e| e.to_string_lossy().into_owned())
}

fn run(cmd: Cmd) -> Result<()> {
    let t = Instant::now();
    let summary = match cmd {
        Cmd::Info { inputs } => {
            println!("{}", jobs::info(&inputs)?);
            return Ok(());
        }
        Cmd::Extract { layer, raster, bands, bilinear, prefix, output } => {
            use hipso_core::geoproc;
            let how = if bilinear { geoproc::Sampling::Bilinear } else { geoproc::Sampling::Nearest };
            let b = (!bands.is_empty()).then_some(bands.as_slice());
            let e = geoproc::extract(&layer, &raster, b, how, &prefix)?;
            let out = out_path(output, &layer, "valores", &layer_ext(&layer));
            geoproc::write_extracted(&e, &out)?;
            format!(
                "{} campos ({}) en {} elementos{} -> {}",
                e.fields.len(),
                e.fields.join(", "),
                e.layer.features.len(),
                if e.without > 0 { format!("; {} sin valor (fuera del ráster o en celdas vacías)", e.without) } else { String::new() },
                out.display()
            )
        }
        Cmd::JoinTable { layer, table, layer_key, table_key, prefix, output } => {
            use hipso_core::geoproc;
            let key = table_key.unwrap_or_else(|| layer_key.clone());
            let j = geoproc::join_table(&layer, &table, &layer_key, &key, &prefix)?;
            let out = out_path(output, &layer, "union", &layer_ext(&layer));
            hipso_core::vector::write_layer(&out, &j.layer, j.kind, j.prj.as_deref())?;
            format!(
                "{} de {} elementos con fila en la tabla; {} filas de la tabla sin elemento; campos nuevos: {} -> {}",
                j.matched,
                j.layer.features.len(),
                j.unused,
                j.fields.join(", "),
                out.display()
            )
        }
        Cmd::Query { sql, layers, relations, output } => {
            let specs: Vec<String> = layers.iter().map(|l| l.to_string_lossy().into_owned()).collect();
            let loaded = load_query_layers(&specs)?;
            let env = query_env(&loaded, &relations)?;
            let t = hipso_core::sqltable::run(&env, &sql)?;
            let first = loaded.first().map(|l| l.path.clone()).unwrap_or_default();
            let out = output.unwrap_or_else(|| paths::results_dir(&first).join("consulta.csv"));
            write_table(&out, &t, &env, &loaded)?;
            format!("{} filas, {} columnas -> {}", t.rows(), t.fields.len(), out.display())
        }
        Cmd::FieldCalc { input, field, expression, where_, layers, relations, output } => {
            let mut specs = vec![format!("{}={}", paths::stem(&input), input.display())];
            specs.extend(layers.iter().map(|l| l.to_string_lossy().into_owned()));
            let loaded = load_query_layers(&specs)?;
            let (computed, only) = {
                let env = query_env(&loaded, &relations)?;
                let l = &loaded[0];
                let only: Option<std::collections::HashSet<usize>> = match &where_ {
                    Some(w) => Some(hipso_core::fieldcalc::select_in(&env, &l.data, l.kind, w)?.into_iter().collect()),
                    None => None,
                };
                (hipso_core::fieldcalc::compute_in(&env, &l.data, l.kind, &expression, only.as_ref())?, only)
            };
            let mut data = loaded[0].data.clone();
            let n = hipso_core::fieldcalc::write(&mut data, &field, computed)?;
            let out = out_path(output, &input, "calculada", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &data, loaded[0].kind, loaded[0].prj.as_deref())?;
            format!("campo «{field}» calculado en {n} elementos{} -> {}", only.map_or(String::new(), |o| format!(" ({} cumplen la condición)", o.len())), out.display())
        }
        Cmd::TransformFeatures { input, dx, dy, angle, scale, where_, output } => {
            let loaded = load_query_layers(&[format!("{}={}", paths::stem(&input), input.display())])?;
            let mut data = loaded[0].data.clone();
            let idx: Vec<usize> = match &where_ {
                Some(w) => {
                    let env = query_env(&loaded, &[])?;
                    hipso_core::fieldcalc::select_in(&env, &loaded[0].data, loaded[0].kind, w)?
                }
                None => (0..data.features.len()).collect(),
            };
            let metric = hipso_core::metric::Metric::of(&input, data.bounds);
            if let Some(m) = &metric {
                eprintln!("aviso: {}", m.note());
                data = m.project(&data)?;
            }
            let all: Vec<Vec<[f64; 2]>> = idx.iter().flat_map(|&i| data.features[i].parts.clone()).collect();
            let pivot = hipso_core::editops::center_of(&all).ok_or_else(|| hipso_core::Error::Param("no hay elementos que transformar".into()))?;
            for &i in &idx {
                hipso_core::editops::transform(&mut data.features[i].parts, pivot, dx, dy, angle, scale);
            }
            let b = data.features.iter().flat_map(|f| f.parts.iter().flatten()).fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            data.bounds = b;
            restore(&metric, &mut data)?;
            let out = out_path(output, &input, "transformada", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &data, loaded[0].kind, loaded[0].prj.as_deref())?;
            format!("{} elementos transformados -> {}", idx.len(), out.display())
        }
        Cmd::SelectExpression { input, expression, layers, relations, output } => {
            let mut specs = vec![format!("{}={}", paths::stem(&input), input.display())];
            specs.extend(layers.iter().map(|l| l.to_string_lossy().into_owned()));
            let loaded = load_query_layers(&specs)?;
            let rows = {
                let env = query_env(&loaded, &relations)?;
                hipso_core::fieldcalc::select_in(&env, &loaded[0].data, loaded[0].kind, &expression)?
            };
            let d = &loaded[0].data;
            let mut r = d.clone();
            r.features = rows.iter().map(|&i| d.features[i].clone()).collect();
            r.text = rows.iter().map(|&i| d.text[i].clone()).collect();
            r.num = rows.iter().map(|&i| d.num[i].clone()).collect();
            let out = out_path(output, &input, "seleccion", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, loaded[0].kind, loaded[0].prj.as_deref())?;
            format!("{} de {} elementos -> {}", rows.len(), d.features.len(), out.display())
        }
        Cmd::GroupStats { input, by, values, stats, output } => {
            let loaded = load_query_layers(&[input.to_string_lossy().into_owned()])?;
            let env = query_env(&loaded, &[])?;
            let name = loaded[0].name.clone();
            let sql = hipso_core::sqltable::stats_sql(&name, &by, &values, &stats);
            let t = hipso_core::sqltable::run(&env, &sql)?;
            let out = output.unwrap_or_else(|| paths::results_dir(&input).join(format!("{}_estadisticas.csv", paths::stem(&input))));
            write_table(&out, &t, &env, &loaded)?;
            format!("{} grupos, {} columnas -> {}", t.rows(), t.fields.len(), out.display())
        }
        Cmd::Pivot { input, rows, cols, value, agg, output } => {
            let loaded = load_query_layers(&[input.to_string_lossy().into_owned()])?;
            let env = query_env(&loaded, &[])?;
            let name = loaded[0].name.clone();
            let sql = hipso_core::sqltable::pivot_sql(&loaded[0].data, &name, &rows, &cols, value.as_deref(), &agg)?;
            let t = hipso_core::sqltable::run(&env, &sql)?;
            let out = output.unwrap_or_else(|| paths::results_dir(&input).join(format!("{}_dinamica.csv", paths::stem(&input))));
            write_table(&out, &t, &env, &loaded)?;
            format!("{} filas, {} columnas -> {}", t.rows(), t.fields.len(), out.display())
        }
        Cmd::Grids { from, to, fetch } => match (from, to) {
            (Some(f), Some(t)) => {
                let (text, missing) = hipso_core::gridreport::report(&f, &t, fetch)?;
                format!("{text}{}", if missing > 0 { format!("Faltan {missing} rejillas.") } else { "No falta ninguna rejilla.".to_string() })
            }
            (None, None) => {
                let mut s = String::from("Directorios de rejillas, por orden de búsqueda:\n");
                for (d, n) in hipso_core::gridreport::directories() {
                    s.push_str(&format!("{:>5} rejillas  {}\n", n, d.display()));
                }
                s.push_str("Se añaden con HIPSO_GRID_DIR, PROJ_DATA o en Ajustes; los de QGIS, Homebrew y el sistema se detectan solos (HIPSO_NO_SYSTEM_GRIDS=1 lo evita).");
                s
            }
            _ => return Err(hipso_core::Error::Param("--from y --to van juntos".into())),
        },
        Cmd::WebLayers { url } => {
            let (c, _) = hipso_core::webservice::connect(&url)?;
            let mut s = format!(
                "{} · {} {} · {} {}\nPeticiones a: {}\n",
                if c.title.is_empty() { "(sin nombre)" } else { &c.title },
                c.kind.label(),
                c.version,
                c.layers.len(),
                if c.kind == hipso_core::webservice::Kind::Wfs { "tipos de elementos" } else { "capas" },
                c.endpoint
            );
            if !c.formats.is_empty() {
                s.push_str(&format!("Formatos: {}\n", c.formats.join(", ")));
            }
            if !c.matrix_sets.is_empty() {
                s.push_str(&format!("Teselas en Web Mercator: {}\n", c.matrix_sets.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
            }
            for l in &c.layers {
                let mercator = l.crs.iter().any(|x| x.contains("3857") || x.contains("900913"));
                s.push_str(&format!(
                    "{}\t{}\t{}{}\n",
                    l.name,
                    l.title,
                    if l.crs.is_empty() { String::new() } else { format!("[{}] ", l.crs.iter().take(4).cloned().collect::<Vec<_>>().join(", ")) },
                    if mercator && c.kind == hipso_core::webservice::Kind::Wms { "(Web Mercator: se puede mostrar en el mapa)" } else { "" }
                ));
            }
            s
        }
        Cmd::WfsDownload { url, layer, bbox, max, output } => {
            use hipso_core::webservice as ws;
            let (c, base) = ws::connect(&url)?;
            if c.kind != ws::Kind::Wfs {
                return Err(hipso_core::Error::Param(format!("{url} es un servicio {}, no un WFS", c.kind.label())));
            }
            let l = c
                .layers
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(&layer))
                .ok_or_else(|| hipso_core::Error::Param(format!("el servicio no tiene un tipo «{layer}» (usa web-layers para verlos)")))?;
            let b = match bbox.as_deref() {
                Some([w, s, e, n]) => Some([*w, *s, *e, *n]),
                Some(_) => return Err(hipso_core::Error::Param("--bbox lleva cuatro números: oeste,sur,este,norte".into())),
                None => None,
            };
            let body = ws::fetch_text(&ws::wfs_url(&c, l, &base, b, max))?;
            let out = output.unwrap_or_else(|| PathBuf::from(format!("{}.geojson", l.name.replace([':', '/', ' '], "_"))));
            let n = ws::wfs_save(&body, &out)?;
            format!("{n} elementos de {} -> {}", l.name, out.display())
        }
        Cmd::Merge { inputs, origin, output } => {
            let (d, kind, prj) = hipso_core::geoproc::merge(&inputs, origin.as_deref())?;
            let first = inputs.first().cloned().unwrap_or_default();
            let out = out_path(output, &first, "combinada", &layer_ext(&first));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!("{} capas combinadas en {} elementos -> {}", inputs.len(), d.features.len(), out.display())
        }
        Cmd::Split { input, field, dir } => {
            let dir = dir.unwrap_or_else(|| paths::results_dir(&input).join(format!("{}_partes", paths::stem(&input))));
            let files = hipso_core::geoproc::split_by(&input, &field, &dir, &layer_ext(&input))?;
            format!("{} capas escritas en {}", files.len(), dir.display())
        }
        Cmd::ClipVector { input, mask, erase, output } => {
            let (d, kind, prj, dropped) = hipso_core::geoproc::clip_layer(&input, &mask, erase)?;
            let out = out_path(output, &input, if erase { "borrada" } else { "recortada" }, &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!("{} elementos ({} se descartan por no dejar nada) -> {}", d.features.len(), dropped, out.display())
        }
        Cmd::Near { input, to, carry, max, output } => {
            let bounds = hipso_core::vecops::read_layer(&input)?.0.bounds;
            if let Some(m) = hipso_core::metric::Metric::of(&input, bounds) {
                eprintln!("aviso: {}", m.note());
            }
            let (d, kind, prj, without) = hipso_core::geoproc::near(&input, &to, carry.as_deref(), max)?;
            let out = out_path(output, &input, "cercania", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!("{} elementos, {} sin elemento cercano -> {}", d.features.len(), without, out.display())
        }
        Cmd::Summary { input, by, fields, output } => {
            use hipso_core::geoproc;
            let (rows, names) = geoproc::summary(&input, by.as_deref(), &fields)?;
            let out = out_path(output, &input, "resumen", "csv");
            std::fs::write(&out, geoproc::summary_csv(&rows, &names, by.as_deref()))?;
            format!("{} grupos, {} campos -> {}", rows.len(), names.len(), out.display())
        }
        Cmd::Topology { input, tolerance, output } => {
            use hipso_core::topology;
            let (d, kind, _, metric) = metric_layer(&input)?;
            let mut issues = topology::check(&d, kind, tolerance);
            if let Some(m) = &metric {
                for i in &mut issues {
                    i.at = m.unpoint(i.at);
                }
            }
            let out = out_path(output, &input, "topologia", "csv");
            std::fs::write(&out, topology::report_csv(&issues))?;
            format!("{} incumplimientos -> {}", issues.len(), out.display())
        }
        Cmd::FixTopology { input, snap, max_gap, overlaps, output } => {
            use hipso_core::topofix::{self, OverlapRule};
            let (mut d, kind, prj, metric) = metric_layer(&input)?;
            let opts = topofix::Options {
                snap,
                max_gap,
                overlaps: match overlaps {
                    PolyOverlapArg::Larger => Some(OverlapRule::Larger),
                    PolyOverlapArg::Smaller => Some(OverlapRule::Smaller),
                    PolyOverlapArg::First => Some(OverlapRule::First),
                    PolyOverlapArg::None => None,
                },
            };
            let r = topofix::repair(&mut d, kind, &opts)?;
            restore(&metric, &mut d)?;
            let out = out_path(output, &input, "reparada", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!(
                "{} vértices movidos, {} insertados; {} elementos reparados, solapes quitados en {} (superficie {:.3}), huecos rellenados {} (superficie {:.3}), {} mayores que --max-gap, {} elementos sin geometría quitados{} -> {}",
                r.moved, r.inserted, r.made_valid, r.overlaps_fixed, r.overlap_area, r.gaps_filled, r.gap_area, r.gaps_left, r.dropped,
                if r.overlaps_failed > 0 { format!("; {} solapes no se han podido quitar (geometría degenerada): prueba otro --snap", r.overlaps_failed) } else { String::new() },
                out.display()
            )
        }
        Cmd::Simplify { input, tolerance, independent, output } => {
            let (mut d, kind, prj, metric) = metric_layer(&input)?;
            let r = hipso_core::geomedit::simplify(&mut d, kind, tolerance, !independent)?;
            restore(&metric, &mut d)?;
            let out = out_path(output, &input, "simplificada", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!(
                "{} vértices de {} ({:.1} %){} -> {}",
                r.after,
                r.before,
                if r.before > 0 { 100.0 * r.after as f64 / r.before as f64 } else { 100.0 },
                if r.dropped > 0 { format!("; {} elementos sin geometría quitados", r.dropped) } else { String::new() },
                out.display()
            )
        }
        Cmd::Parallel { input, distance, miter, output } => {
            let (mut d, kind, prj, metric) = metric_layer(&input)?;
            if kind != hipso_core::view::GeomKind::Line {
                return Err(hipso_core::Error::Param("la paralela solo se traza en capas de líneas (para polígonos, usa el búfer)".into()));
            }
            let r = hipso_core::geomedit::parallel(&mut d, distance, miter)?;
            restore(&metric, &mut d)?;
            let out = out_path(output, &input, "paralela", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!(
                "{} partes, {} lazos recortados{} -> {}",
                r.parts,
                r.loops_clipped,
                if r.dropped > 0 { format!(", {} partes sin paralela", r.dropped) } else { String::new() },
                out.display()
            )
        }
        Cmd::Fields { input, drop, rename, output } => {
            if drop.is_empty() && rename.is_empty() {
                return Err(hipso_core::Error::Param("indica qué quitar (--drop) o qué renombrar (--rename)".into()));
            }
            let (mut d, kind, prj) = hipso_core::vecops::read_layer(&input)?;
            let find = |d: &hipso_core::view::VectorData, n: &str| -> hipso_core::Result<usize> {
                d.fields
                    .iter()
                    .position(|f| f.trim().eq_ignore_ascii_case(n.trim()))
                    .ok_or_else(|| hipso_core::Error::Param(format!("«{}» no tiene el campo «{n}»", input.display())))
            };
            // se buscan primero todos los campos por su nombre de entrada, de modo que un renombrado no
            // cambie lo que `--drop` quiere decir; un campo no puede quitarse y renombrarse a la vez
            let mut renames: Vec<(usize, &str)> = Vec::new();
            for pair in &rename {
                let (old, new) = pair
                    .split_once('=')
                    .ok_or_else(|| hipso_core::Error::Param(format!("«{pair}»: se espera viejo=nuevo")))?;
                renames.push((find(&d, old)?, new));
            }
            let mut drops: Vec<usize> = Vec::new();
            for name in &drop {
                drops.push(find(&d, name)?);
            }
            if let Some(c) = drops.iter().find(|c| renames.iter().any(|r| r.0 == **c)) {
                return Err(hipso_core::Error::Param(format!("el campo «{}» se quita y se renombra a la vez: elige una de las dos cosas", d.fields[*c])));
            }
            for (c, new) in renames {
                d.rename_field(c, new).map_err(hipso_core::Error::Param)?;
            }
            drops.sort_unstable();
            drops.dedup();
            for c in drops.iter().rev() {
                d.remove_field(*c);
            }
            let out = out_path(output, &input, "campos", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!("{} campos quitados, {} renombrados; quedan {} -> {}", drops.len(), rename.len(), d.fields.len(), out.display())
        }
        Cmd::Rasterize { layer, reference, cell, field, output } => {
            use hipso_core::rasterproc::{self, Frame};
            // con un ráster de referencia manda su malla; con --cell, la celda son metros
            let (d, kind, metric) = match reference {
                Some(_) => {
                    let (d, kind, _) = hipso_core::vecops::read_layer(&layer)?;
                    (d, kind, None)
                }
                None => {
                    let (d, kind, _, metric) = metric_layer(&layer)?;
                    (d, kind, metric)
                }
            };
            let frame = match (&reference, cell) {
                (Some(r), _) => Frame::Reference(r),
                (None, Some(c)) => Frame::Cell(c),
                _ => return Err(hipso_core::Error::Param("indica --reference o --cell".into())),
            };
            let g = rasterproc::rasterize(&d, kind, frame, field.as_deref())?;
            let out = out_path(output, &layer, "raster", "tif");
            match &metric {
                // un ráster no puede volver a grados sin remuestrearlo: queda en UTM
                Some(m) => {
                    paths::ensure_parent(&out)?;
                    g.write_tiff(&out, Some(m.to))?;
                }
                None => rasterproc::write_like(&g, &out, reference.as_deref().unwrap_or(&layer))?,
            }
            format!("ráster de {} x {} celdas -> {}", g.cols, g.rows, out.display())
        }
        Cmd::Focal { input, stat, radius, circle, sigma, min_valid, output } => {
            use hipso_core::rasterproc::{self, Focal};
            let kind = if stat.eq_ignore_ascii_case("gaussian") {
                Focal::Gaussian(sigma.unwrap_or(radius as f32 / 2.0))
            } else {
                Focal::parse(&stat)?
            };
            let g = hipso_core::grid::Grid::read(&input)?;
            let r = rasterproc::focal(&g, kind, radius, circle, min_valid)?;
            let out = out_path(output, &input, "focal", "tif");
            rasterproc::write_like(&r, &out, &input)?;
            format!("filtro {stat} de radio {radius} -> {}", out.display())
        }
        Cmd::Rstats { input, bins, output } => {
            use hipso_core::rasterproc;
            let g = hipso_core::grid::Grid::read(&input)?;
            let st = rasterproc::stats(&g, bins)?;
            let out = out_path(output, &input, "histograma", "csv");
            std::fs::write(&out, rasterproc::histogram_csv(&st))?;
            format!("{}\nhistograma -> {}", rasterproc::stats_report(&st), out.display())
        }
        Cmd::Tabulate { zones, values, output } => {
            let z = hipso_core::grid::Grid::read(&zones)?;
            let v = hipso_core::grid::Grid::read(&values)?;
            let (csv, skipped) = hipso_core::rasterproc::tabulate(&z, &v)?;
            let out = out_path(output, &zones, "tabulado", "csv");
            std::fs::write(&out, csv)?;
            format!("tabla de áreas ({skipped} celdas sin valor en alguno) -> {}", out.display())
        }
        Cmd::Schema => {
            println!("{}", flow::schema().to_json());
            return Ok(());
        }
        Cmd::Mcp => return mcp::serve(flow::schema()),
        Cmd::Run { model, inputs, resume, set, until, jobs } => {
            let options = flow::Options { inputs, set, until, resume, jobs };
            return flow::run(&model, &options, paths::output_dir());
        }
        Cmd::ModelValidate { model } => return flow::validate(&model),
        Cmd::Catalog { inputs, tolerance } => {
            let cat = hipso_core::catalog::catalog(&inputs)?;
            println!("{}", cat.report(tolerance));
            let bad = cat.failed.len()
                + cat
                    .issues(tolerance)
                    .iter()
                    .filter(|i| {
                        i.severity == hipso_core::catalog::Severity::Error
                            && i.kind != hipso_core::catalog::Kind::Unreadable
                    })
                    .count();
            if bad > 0 {
                std::process::exit(1);
            }
            return Ok(());
        }
        Cmd::Classify {
            inputs,
            output,
            neighbors,
            steps,
        } => {
            // cada hoja se clasifica por sí sola: nunca se unen en un solo archivo
            let output = single_output(output, inputs.len())?;
            let tag = format!("clasif{}", steps.tag());
            let out_for = |p: &Path| out_path(output.clone(), p, &tag, &ext_of(p));
            hipso_core::sheets::classify_each(
                &inputs,
                &out_for,
                &steps.steps(),
                &steps.tiling(),
                neighbors,
            )?
        }
        Cmd::Dtm {
            inputs,
            output,
            cell,
            surface,
            smooth,
            smoothing,
            mosaic,
            breaklines,
            neighbors,
            steps,
        } => {
            let output = single_output(output, inputs.len())?;
            let tin = match surface {
                SurfaceMethod::Mean => "_media",
                SurfaceMethod::Tin => "_tin",
                SurfaceMethod::Idw => "_idw",
            };
            let sm = if smooth > 0.0 {
                format!("_s{}", paths::num(smooth))
            } else {
                String::new()
            };
            let tag = format!(
                "mdt_{}m{tin}{}{sm}",
                paths::num(cell),
                steps.tag_with(GroundMethod::Classes)
            );
            let out_for = |p: &Path| out_path(output.clone(), p, &tag, "tif");
            let first = inputs.first().cloned().unwrap_or_default();
            let mosaic_to =
                mosaic.then(|| out_path(None, &first, &format!("mosaico_{tag}"), "tif"));
            let mut ground = steps.steps_with(GroundMethod::Classes);
            // un MDT se hace solo con puntos de suelo: sin pasos de ruido ni de edificios
            ground.noise = None;
            ground.buildings = None;
            ground.extras = Default::default();
            let base = jobs::DtmJob {
                inputs: Vec::new(),
                output: PathBuf::new(),
                cell,
                surface: match surface {
                    SurfaceMethod::Mean => Surface::Mean,
                    SurfaceMethod::Tin => Surface::Tin,
                    SurfaceMethod::Idw => Surface::Idw,
                },
                steps: ground,
                tiling: steps.tiling(),
                smooth,
                smoothing: smoothing_of(smoothing),
                breaklines,
            };
            hipso_core::sheets::dtm_each(&inputs, &base, &out_for, mosaic_to.as_deref(), neighbors)?.0
        }
        Cmd::Dsm {
            inputs,
            output,
            cell,
            method,
            no_fill,
            tile,
            threads,
            smooth,
            smoothing,
            neighbors,
        } => {
            let output = single_output(output, inputs.len())?;
            let (m, name) = match method {
                DsmArg::Max => (jobs::DsmMethod::Max, "max"),
                DsmArg::Tin => (jobs::DsmMethod::Tin, "tin"),
                DsmArg::Idw => (jobs::DsmMethod::Idw, "idw"),
            };
            let sm = if smooth > 0.0 {
                format!("_s{}", paths::num(smooth))
            } else {
                String::new()
            };
            let tag = format!("mds_{}m_{name}{sm}", paths::num(cell));
            let out_for = |p: &Path| out_path(output.clone(), p, &tag, "tif");
            let base = jobs::DsmJob {
                input: PathBuf::new(),
                output: PathBuf::new(),
                cell,
                method: m,
                fill: !no_fill,
                tiling: Tiling {
                    size: tile,
                    buffer: 5.0,
                    threads,
                },
                smooth,
                smoothing: smoothing_of(smoothing),
            };
            hipso_core::sheets::dsm_each(&inputs, &base, &out_for, None, neighbors)?.0
        }
        Cmd::Chm {
            inputs,
            dtm,
            output,
            cell,
            no_fill,
            method,
            max_edge,
            tile,
            threads,
            smooth,
            smoothing,
            mosaic,
            neighbors,
        } => {
            let output = single_output(output, inputs.len())?;
            check_dtms(&dtm, inputs.len())?;
            let pf = match method {
                ChmMethod::Pitfree => "_pitfree",
                ChmMethod::Tin => "_tin",
                ChmMethod::Idw => "_idw",
                ChmMethod::Max => "",
            };
            let sm = if smooth > 0.0 {
                format!("_s{}", paths::num(smooth))
            } else {
                String::new()
            };
            let tag = format!("chm_{}m{pf}{sm}", paths::num(cell));
            let out_for = |p: &Path| out_path(output.clone(), p, &tag, "tif");
            let index = paths::NameIndex::new(&dtm);
            let dtm_of = |p: &Path| dtm_among(&dtm, &index, p);
            let first = inputs.first().cloned().unwrap_or_default();
            let mosaic_to =
                mosaic.then(|| out_path(None, &first, &format!("mosaico_{tag}"), "tif"));
            let base = jobs::ChmJob {
                input: PathBuf::new(),
                dtm: PathBuf::new(),
                output: PathBuf::new(),
                cell,
                method: match method {
                    ChmMethod::Max => jobs::ChmMethod::Max { fill: !no_fill },
                    ChmMethod::Tin => jobs::ChmMethod::Tin,
                    ChmMethod::Idw => jobs::ChmMethod::Idw,
                    ChmMethod::Pitfree => jobs::ChmMethod::PitFree(pipeline::PitFree {
                        max_edge,
                        ..Default::default()
                    }),
                },
                tiling: Tiling {
                    size: tile,
                    buffer: 5.0,
                    threads,
                },
                smooth,
                smoothing: smoothing_of(smoothing),
            };
            hipso_core::sheets::chm_each(
                &inputs,
                &base,
                &out_for,
                &dtm_of,
                mosaic_to.as_deref(),
                neighbors,
            )?
            .0
        }
        Cmd::Trees {
            chm,
            around,
            margin,
            output,
            crowns,
            crowns_shp,
            tops_shp,
            cloud,
            tops_file,
            hmin,
            ws_a,
            ws_b,
            ws_c,
            shape,
            method,
            th_seed,
            th_cr,
            max_cr,
            max_cr_factor,
            exclusion,
            tolerance,
            ext,
            smooth,
            smoothing,
            field,
            field_x,
            field_y,
            field_h,
            field_plot,
            plot_x,
            plot_y,
            plot_radius,
            match_dist,
            format,
        } => {
            let seg = match method {
                SegArg::Dalponte => Segmenter::Dalponte,
                SegArg::Silva => Segmenter::Silva,
                SegArg::Watershed => Segmenter::Watershed,
            };
            let tag = match seg {
                Segmenter::Dalponte => "dalponte",
                Segmenter::Silva => "silva",
                Segmenter::Watershed => "watershed",
            };
            let output = output.unwrap_or_else(|| {
                paths::unique(&paths::product(&chm, &format!("arboles_{tag}"), hipso_core::paths::vector_ext()))
            });
            let extra = |suffix: &str, ext: &str| {
                paths::unique(
                    &output.with_file_name(format!("{}_{suffix}.{ext}", paths::stem(&output))),
                )
            };
            let formats = formats_of(format, &output);
            jobs::trees(&jobs::TreesJob {
                gpkg: false,
                crown_metrics: Vec::new(),
                formats,
                crowns: crowns.then(|| extra("individuos", "tif")),
                crowns_shp: crowns_shp.then(|| extra("individuos", hipso_core::paths::vector_ext())),
                tops_shp: tops_shp.then(|| extra("apices", hipso_core::paths::vector_ext())),
                cloud: cloud.map(|c| {
                    let ext = c
                        .extension()
                        .map_or("las".into(), |e| e.to_string_lossy().into_owned());
                    let out = paths::unique(&paths::product(&c, &format!("treeid_{tag}"), &ext));
                    (c, out)
                }),
                chm,
                output,
                tops_file,
                tops: TopParams {
                    hmin,
                    a: ws_a,
                    b: ws_b,
                    c: ws_c,
                    shape: match shape {
                        ShapeArg::Circle => Shape::Circle,
                        ShapeArg::Square => Shape::Square,
                    },
                },
                crown: CrownParams {
                    method: seg,
                    th_tree: hmin,
                    th_seed,
                    th_cr,
                    max_cr,
                    max_cr_factor,
                    exclusion,
                    tolerance,
                    ext,
                },
                smooth,
                smoothing: smoothing_of(smoothing),
                field: field.map(|file| jobs::FieldJob {
                    file,
                    columns: hipso_core::forest::FieldColumns {
                        x: field_x,
                        y: field_y,
                        height: field_h,
                        plot: field_plot,
                    },
                    plot_x,
                    plot_y,
                    plot_radius,
                    max_dist: match_dist,
                }),
                around,
                margin,
            })?
        }
        Cmd::Obia {
            rasters,
            cloud,
            cloud_layers,
            cloud_fill,
            cloud_smooth,
            roughness,
            method,
            scale,
            shape,
            compact,
            weights,
            init,
            mask_layer,
            min,
            max,
            diagonal,
            min_cells,
            rules,
            samples,
            kmeans,
            features,
            strata,
            strata_min_cells,
            plots,
            cover_height,
            class_field,
            trees,
            seed,
            output,
            format,
            simplify,
        } => {
            let mut layers = Vec::new();
            for name in &cloud_layers {
                layers.push(
                    hipso_core::obia::layers::CloudLayer::parse(name)
                        .ok_or_else(|| Error::Param(format!("capa desconocida «{name}»")))?,
                );
            }
            let mut weighted = Vec::new();
            for w in &weights {
                let (n, v) = w
                    .split_once('=')
                    .ok_or_else(|| Error::Param(format!("«{w}»: se espera capa=peso")))?;
                weighted.push((
                    n.trim().to_string(),
                    v.trim()
                        .parse::<f32>()
                        .map_err(|_| Error::Param(format!("«{w}»: el peso no es un número")))?,
                ));
            }
            let seg_method = match method {
                ObiaMethod::Merge => hipso_core::obia::segment::Method::Merge(
                    hipso_core::obia::segment::MergeParams {
                        scale,
                        shape,
                        compact,
                        weights: weighted,
                        init,
                    },
                ),
                ObiaMethod::Mask => hipso_core::obia::segment::Method::Mask {
                    layer: mask_layer.ok_or_else(|| {
                        Error::Param("--method mask necesita --mask-layer".into())
                    })?,
                    min,
                    max,
                    diagonal,
                },
            };
            let first = rasters
                .first()
                .cloned()
                .ok_or_else(|| Error::Param("hace falta al menos un ráster".into()))?;
            let output =
                output.unwrap_or_else(|| paths::unique(&paths::product(&first, "objetos", hipso_core::paths::vector_ext())));
            let formats = formats_of(format, &output);
            jobs::obia(&jobs::ObiaJob {
                gpkg: false,
                rasters,
                clouds: cloud,
                cloud_layers: layers,
                filter: hipso_core::filter::Filter::default(),
                cloud_fill,
                cloud_smooth,
                roughness,
                segment: hipso_core::obia::segment::SegmentParams {
                    method: seg_method,
                    min_cells,
                },
                classify: match (rules, samples, kmeans) {
                    (Some(f), _, _) => jobs::ClassifyBy::Rules(f),
                    (None, None, Some(k)) => jobs::ClassifyBy::Kmeans { k, features, seed },
                    (None, Some(file), _) => jobs::ClassifyBy::Samples {
                        file,
                        field: class_field,
                        forest: hipso_core::obia::classify::ForestParams {
                            trees,
                            seed,
                            ..Default::default()
                        },
                    },
                    (None, None, None) => jobs::ClassifyBy::Nothing,
                },
                output,
                formats,
                simplify,
                cover_height,
                strata: (strata || plots > 0).then_some(jobs::StrataOpts {
                    min_cells: strata_min_cells,
                    plots,
                }),
            })?
        }
        Cmd::Geojson { input, output } => {
            use hipso_core::view::{self, GeomKind};
            let to_shp = input.extension().is_some_and(|e| {
                e.eq_ignore_ascii_case("geojson") || e.eq_ignore_ascii_case("json")
            });
            let output = output.unwrap_or_else(|| {
                paths::unique(&paths::product(
                    &input,
                    "convertido",
                    if to_shp { hipso_core::paths::vector_ext() } else { "geojson" },
                ))
            });
            paths::ensure_parent(&output)?;
            let (data, kind, epsg) = if to_shp {
                let (d, k, e, skipped) = hipso_core::geojson::read_vector(&input)?;
                if skipped > 0 {
                    eprintln!(
                        "aviso: {skipped} elementos con otra geometría o sin ella no se han copiado"
                    );
                }
                (d, k, e)
            } else {
                let d = view::read_vector(&input)?;
                let k = if d.points {
                    GeomKind::Point
                } else if d.polygons {
                    GeomKind::Polygon
                } else {
                    GeomKind::Line
                };
                (d, k, hipso_core::crs::epsg_of(&input))
            };
            let prj = epsg.and_then(hipso_core::vector::prj_for_epsg);
            hipso_core::vector::write_layer(&output, &data, kind, prj.as_deref())?;
            format!(
                "{} elementos: {}{}",
                data.features.len(),
                output.display(),
                if epsg.is_none() {
                    "\nAviso: el origen no declara su sistema de coordenadas; la copia tampoco"
                } else {
                    ""
                }
            )
        }
        Cmd::Change {
            before,
            after,
            output,
            min_change,
            cover_height,
            min_patch,
            years,
            stands,
            stand_field,
            trees,
            hmin,
            ws_a,
            ws_b,
            smooth,
            match_dist,
            format,
        } => {
            let output =
                output.unwrap_or_else(|| paths::unique(&paths::product(&after, "cambio", hipso_core::paths::vector_ext())));
            let formats = formats_of(format, &output);
            let job = hipso_core::change::ChangeJob {
                before,
                after,
                output,
                min_change,
                cover_height,
                min_patch,
                years,
                regions: stands.map(|f| (f, stand_field)),
                trees: trees.then_some(hipso_core::change::TreeChange {
                    tops: TopParams {
                        hmin,
                        a: ws_a,
                        b: ws_b,
                        c: 0.0,
                        shape: Shape::Circle,
                    },
                    smooth,
                    max_dist: match_dist,
                }),
                formats,
            };
            hipso_core::change::change(&job)?
        }
        Cmd::Import {
            input,
            output,
            epsg,
        } => {
            let ext = input
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "e57" {
                let output =
                    output.unwrap_or_else(|| paths::unique(&paths::product(&input, "e57", "laz")));
                let r = hipso_core::e57::convert(&input, &output, epsg)?;
                hipso_core::e57::describe(&r, &output)
                    + if epsg.is_none() {
                        "\nAviso: el E57 no dice su sistema de coordenadas; usa --epsg o `crs` para asignarlo"
                    } else {
                        ""
                    }
            } else {
                if ext != "ply" {
                    return Err(Error::Unsupported(format!(
                        "formato «{ext}» no soportado: se importan PLY y E57"
                    )));
                }
                let output =
                    output.unwrap_or_else(|| paths::unique(&paths::product(&input, "ply", "laz")));
                let r = hipso_core::ply::convert(&input, &output, epsg)?;
                hipso_core::ply::describe(&r, &output)
                    + if epsg.is_none() {
                        "\nAviso: el PLY no dice su sistema de coordenadas; usa --epsg o `crs` para asignarlo"
                    } else {
                        ""
                    }
            }
        }
        Cmd::Copc { inputs, output } => {
            if output.is_some() && inputs.len() > 1 {
                return Err(Error::Param("-o sirve para una sola nube".into()));
            }
            let mut lines = Vec::new();
            for p in &inputs {
                let out = output.clone().unwrap_or_else(|| {
                    let stem = paths::stem(p);
                    let stem = stem.strip_suffix(".copc").unwrap_or(&stem).to_string();
                    paths::unique(&paths::results_dir(p).join(format!("{stem}.copc.laz")))
                });
                let format = hipso_core::las::Reader::open(p)?.header.format;
                let r = hipso_core::copc_write::write(p, &out)?;
                lines.push(hipso_core::copc_write::describe(&r, format, &out));
            }
            lines.join("\n")
        }
        Cmd::Colorize {
            inputs,
            image,
            bands,
            nir,
            keep_outside,
            output,
        } => {
            if output.is_some() && inputs.len() > 1 {
                return Err(Error::Param("-o sirve para una sola nube".into()));
            }
            let pairs = inputs
                .iter()
                .map(|p| {
                    let out = output
                        .clone()
                        .unwrap_or_else(|| paths::unique(&paths::product(p, "rgb", &ext_of(p))));
                    (p.clone(), out)
                })
                .collect();
            hipso_core::colorize::run(&hipso_core::colorize::ColorizeJob {
                image,
                rgb: [bands[0], bands[1], bands[2]],
                nir,
                inputs: pairs,
                keep_outside,
            })?
        }
        Cmd::Intensity {
            inputs,
            trajectory,
            altitude,
            exponent,
            reference,
            output,
        } => {
            use hipso_core::intensity::{IntensityJob, Sensor, run};
            if output.is_some() && inputs.len() > 1 {
                return Err(Error::Param("-o sirve para una sola nube".into()));
            }
            let sensor = match (trajectory, altitude) {
                (Some(t), _) => Sensor::Trajectory(t),
                (None, Some(a)) => Sensor::Altitude(a),
                (None, None) => {
                    return Err(Error::Param(
                        "indica la trayectoria (--trajectory) o la altura de vuelo (--altitude)"
                            .into(),
                    ));
                }
            };
            let pairs = inputs
                .iter()
                .map(|p| {
                    let out = output.clone().unwrap_or_else(|| {
                        paths::unique(&paths::product(p, "intensidad", &ext_of(p)))
                    });
                    (p.clone(), out)
                })
                .collect();
            run(&IntensityJob {
                sensor,
                exponent,
                reference,
                inputs: pairs,
            })?
        }
        Cmd::Cog {
            input,
            output,
            nearest,
            tiles,
        } => {
            let output =
                output.unwrap_or_else(|| paths::unique(&paths::product(&input, "cog", "tif")));
            paths::ensure_parent(&output)?;
            // las imágenes de varias bandas o de números enteros (fotografías, escenas de satélite,
            // clases) se reescriben en flujo, sea cual sea su tamaño
            let pyr = hipso_core::pyramid::Pyramid::open(&input).ok();
            // (también un ráster grande de decimales: nunca tiene que caber en memoria;
            // HIPSO_STREAM=0 lo prohíbe)
            let big = |p: &hipso_core::pyramid::Pyramid| {
                let e = p.extent();
                let cells = ((e[2] - e[0]) / p.cell) * ((e[3] - e[1]) / p.cell);
                match std::env::var("HIPSO_STREAM").ok().as_deref() {
                    Some("0") => false,
                    Some(_) => true,
                    None => cells > 32e6,
                }
            };
            if let Some(p) = pyr.filter(|p| p.bands > 1 || p.bits <= 16 || big(p)) {
                use hipso_core::rastertools::{RasterJob, Resample, Source, stack};
                let mut job = RasterJob::new(
                    vec![Source {
                        path: input.clone(),
                        bands: Vec::new(),
                    }],
                    output,
                );
                job.nodata = p.nodata().unwrap_or(0.0);
                if p.bits > 16 {
                    // decimales: el valor de las celdas vacías no debe promediarse en las vistas
                    // reducidas
                    job.src_nodata = p.nodata();
                }
                job.compression = tiles.compression();
                if nearest {
                    job.resample = Resample::Nearest;
                }
                stack(&job)?
            } else {
                let g = hipso_core::grid::Grid::read(&input)?;
                hipso_core::cog::write(
                    &g,
                    &output,
                    hipso_core::grid::Grid::read_epsg(&input),
                    nearest,
                )?;
                format!(
                    "{} x {} celdas de {}: {}",
                    g.cols,
                    g.rows,
                    paths::num(g.cell),
                    output.display()
                )
            }
        }
        Cmd::Corridor {
            inputs,
            dtm,
            output,
            wire_class,
            pole_class,
            min_distance,
            fall_margin,
            half_width,
            link,
            gap_max,
            min_points,
            min_length,
            min_pole_height,
            cell,
            min_height,
            vegetation,
            pole_reach,
            format,
        } => {
            let first = inputs
                .first()
                .cloned()
                .ok_or_else(|| Error::Param("hace falta al menos una nube".into()))?;
            let dtm = dtm_for(dtm, &first)?;
            let output =
                output.unwrap_or_else(|| paths::unique(&paths::product(&first, "corredor", hipso_core::paths::vector_ext())));
            let formats = formats_of(format, &output);
            let params = hipso_core::corridor::CorridorParams {
                wire_class,
                pole_class,
                link,
                min_points,
                min_length,
                min_pole_height,
                gap_max,
                half_width,
                min_distance,
                fall_margin,
                cell,
                min_height,
                pole_reach,
                vegetation: hipso_core::filter::ClassSel::parse(&vegetation)?,
                ..Default::default()
            };
            hipso_core::corridor::run(&hipso_core::corridor::CorridorJob {
                inputs,
                dtm,
                output,
                params,
                formats,
            })?
        }
        Cmd::Clip {
            inputs,
            regions,
            rect,
            circle,
            name_field,
            buffer,
            split_parts,
            radius,
            radius_field,
            square,
            side,
            side_x_field,
            side_y_field,
            sample,
            count,
            spacing,
            min_dist,
            seed,
            limit,
            layout,
            where_,
            mode,
            output,
            class,
            returns,
            zmin,
            zmax,
            dtm,
            z_offset,
            decimate,
            exclusive,
            keep_empty,
            max_open,
            metrics,
            above,
            minht,
            metrics_format,
            metrics_columns,
            mut groups,
            same,
        } => {
            use hipso_core::clip::{ClipJob, ClipMode, SampleMetrics};
            use hipso_core::filter::{ClassSel, Filter, ReturnSel};
            use hipso_core::vector::{self, Region, Shape2};
            let mut list: Vec<Region> = Vec::new();
            if let Some(path) = &regions {
                let opts = vector::ReadOptions {
                    name_field,
                    radius,
                    radius_field,
                    square,
                    side,
                    side_x_field,
                    side_y_field,
                };
                let mut read = vector::read_regions(path, &opts)?;
                if split_parts {
                    read = read.iter().flat_map(|r| r.split_parts()).collect();
                }
                if let Some(d) = buffer.filter(|d| *d != 0.0) {
                    // las zonas pasan al sistema de la nube y el buffer se mide en sus unidades
                    let geographic = inputs
                        .first()
                        .and_then(|p| hipso_core::crs::epsg_of(p))
                        .is_some_and(hipso_core::crs::is_geographic);
                    if geographic {
                        eprintln!("aviso: la nube está en un sistema geográfico: el buffer de {d} está en grados, no en metros");
                    }
                    read = read.iter().map(|r| r.buffered(d)).collect();
                }
                list.extend(read);
            }
            let first = inputs.first().cloned().unwrap_or_default();
            let mut layout_note = None;
            if let Some(kind) = sample {
                use hipso_core::plots::{PlotShape, Sampling, generate, write_layout};
                let mut b = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                let mut sheets: Vec<[f64; 4]> = Vec::new();
                for p in &inputs {
                    let h = hipso_core::las::Reader::open(p)?.header.bounds;
                    sheets.push([h[0], h[1], h[3], h[4]]);
                    b = [
                        b[0].min(h[0]),
                        b[1].min(h[1]),
                        b[2].max(h[3]),
                        b[3].max(h[4]),
                    ];
                }
                let shape = if square {
                    let w = side.ok_or_else(|| {
                        hipso_core::Error::Param(
                            "--side es el lado de las muestras en metros".into(),
                        )
                    })?;
                    PlotShape::Rect { w, h: w }
                } else {
                    PlotShape::Circle {
                        radius: radius.ok_or_else(|| {
                            hipso_core::Error::Param(
                                "--radius es el radio de las muestras en metros".into(),
                            )
                        })?,
                    }
                };
                let size = match shape {
                    PlotShape::Circle { radius } => 2.0 * radius,
                    PlotShape::Rect { w, h } => w.max(h),
                };
                let sampling = match kind {
                    SampleArg::Random => Sampling::Random {
                        count,
                        min_dist: min_dist.unwrap_or(2.0 * size),
                    },
                    SampleArg::Systematic => {
                        let sp = spacing.as_deref().ok_or_else(|| {
                            hipso_core::Error::Param(
                                "--spacing es la distancia entre muestras".into(),
                            )
                        })?;
                        let v: Vec<f64> = sp
                            .split(',')
                            .filter_map(|t| t.trim().parse().ok())
                            .collect();
                        let (dx, dy) = match v.as_slice() {
                            [a] => (*a, *a),
                            [a, c] => (*a, *c),
                            _ => {
                                return Err(hipso_core::Error::Param(
                                    "--spacing es X o X,Y".into(),
                                ));
                            }
                        };
                        Sampling::Systematic {
                            dx,
                            dy,
                            random_start: false,
                        }
                    }
                };
                let area: Option<Vec<vector::Polygon>> = match &limit {
                    Some(l) => Some(
                        vector::read_regions(l, &vector::ReadOptions::default())?
                            .into_iter()
                            .filter_map(|r| match r.shape {
                                Shape2::Polygon(p) => Some(p),
                                _ => None,
                            })
                            .collect(),
                    ),
                    None => None,
                };
                let plots = generate(b, &sheets, area.as_deref(), shape, sampling, seed)?;
                let path = layout
                    .clone()
                    .unwrap_or_else(|| paths::unique(&paths::product(&first, "muestras", hipso_core::paths::vector_ext())));
                let prj = hipso_core::las::Reader::open(&first)
                    .ok()
                    .and_then(|r| r.header.epsg)
                    .and_then(vector::prj_for_epsg);
                write_layout(&path, &plots, prj.as_deref())?;
                layout_note = Some(format!(
                    "{} muestras generadas: {}",
                    plots.len(),
                    path.display()
                ));
                list.extend(plots);
            }
            for (k, r) in rect.iter().enumerate() {
                let v = numbers(r, 4, "--rect")?;
                list.push(Region {
                    name: format!("rect{:02}", k + 1),
                    shape: Shape2::Rect([v[0], v[1], v[2], v[3]]),
                    attrs: vec![],
                });
            }
            for (k, c) in circle.iter().enumerate() {
                let v = numbers(c, 3, "--circle")?;
                list.push(Region {
                    name: format!("circ{:02}", k + 1),
                    shape: Shape2::Circle {
                        cx: v[0],
                        cy: v[1],
                        r: v[2],
                    },
                    attrs: vec![],
                });
            }
            if let Some(w) = &where_ {
                let (field, value) = w.split_once('=').ok_or_else(|| {
                    hipso_core::Error::Param("--where necesita CAMPO=VALOR".into())
                })?;
                list.retain(|r| {
                    r.attrs.iter().any(|(k, v)| {
                        k.eq_ignore_ascii_case(field.trim()) && v.eq_ignore_ascii_case(value.trim())
                    })
                });
            }
            let ext = ext_of(&first);
            let tag = match mode {
                ClipModeArg::Each => "muestra",
                ClipModeArg::Metrics => "muestras",
                ClipModeArg::Merge => "recorte",
            };
            let metrics = match (metrics, mode) {
                (None, ClipModeArg::Metrics) => Some(paths::unique(&paths::product(
                    &first,
                    "muestras_metricas",
                    hipso_core::paths::vector_ext(),
                ))),
                (m, _) => m,
            };
            let output = output.unwrap_or_else(|| paths::product(&first, tag, &ext));
            let mut job = ClipJob::new(inputs, list, output);
            job.regions_source = regions.clone();
            job.mode = match mode {
                ClipModeArg::Merge => ClipMode::Merge,
                ClipModeArg::Metrics => ClipMode::MetricsOnly,
                ClipModeArg::Each => ClipMode::PerRegion,
            };
            job.filter = Filter {
                classes: class
                    .as_deref()
                    .map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                returns: returns
                    .as_deref()
                    .map_or(Ok(ReturnSel::all()), ReturnSel::parse)?,
                zmin,
                zmax,
                decimate,
                skip_noise: false,
            };
            let mut heights = if dtm.is_some() {
                hipso_core::metricrecipe::Heights::Dtm
            } else if same.normalized {
                hipso_core::metricrecipe::Heights::Normalized
            } else {
                hipso_core::metricrecipe::Heights::Raw
            };
            let (mut above, mut minht) = (above, minht);
            if let Some(r) = same.recipe()? {
                // las muestras se miden como esa salida: sus puntos, su corte y sus grupos
                job.filter = Filter { decimate, ..r.filter()? };
                above = r.heightbreak;
                minht = r.min_height;
                groups.follow(&r);
                if r.heights == hipso_core::metricrecipe::Heights::Dtm && dtm.is_none() {
                    return Err(hipso_core::Error::Param(
                        "esa salida se calculó con alturas sobre el MDT: indica el MDT con --dtm".into(),
                    ));
                }
                if dtm.is_none() {
                    heights = r.heights;
                }
            }
            job.dtm = dtm;
            job.z_offset = z_offset;
            job.exclusive = exclusive;
            job.keep_empty = keep_empty;
            job.max_open = max_open;
            job.metrics = metrics.map(|csv| {
                let mut m = SampleMetrics::basic(
                    csv.clone(),
                    formats_of(metrics_format, &csv),
                    above,
                    minht.unwrap_or(f64::NEG_INFINITY),
                );
                m.only = metrics_columns;
                if groups.strata {
                    m.strata = groups.strata_limits.clone();
                    m.int_strata = groups.int_strata_limits.clone();
                }
                m.structure = groups.structure_params();
                m.voxel = groups.voxel_params();
                m.trees = groups.trees.clone();
                m.heights = heights;
                m.skip_noise = !same.keep_noise;
                m
            });
            let text = jobs::clip(&job)?;
            match layout_note {
                Some(n) => format!("{n}\n{text}"),
                None => text,
            }
        }
        Cmd::Filter {
            inputs,
            output,
            sel,
            dtm,
            z_offset,
        } => {
            let first = inputs.first().cloned().unwrap_or_default();
            let ext = first
                .extension()
                .map_or("las".into(), |e| e.to_string_lossy().into_owned());
            let tag = if inputs.len() > 1 {
                "unida"
            } else {
                "filtrada"
            };
            let mut job =
                hipso_core::ops::whole_cloud_job(inputs, out_path(output, &first, tag, &ext))?;
            job.filter = sel.filter()?;
            job.dtm = dtm;
            job.z_offset = z_offset;
            jobs::clip(&job)?
        }
        Cmd::Thin {
            inputs,
            output,
            method,
            cell,
            vcell,
            percentile,
            n,
            fraction,
            density,
            seed,
            sel,
        } => {
            use hipso_core::thin::{ThinMethod, ThinParams, report, thin_cloud};
            let params = ThinParams {
                method: match method {
                    ThinArg::Lowest => ThinMethod::Lowest,
                    ThinArg::Highest => ThinMethod::Highest,
                    ThinArg::Nearest => ThinMethod::Nearest,
                    ThinArg::Percentile => ThinMethod::Percentile(percentile),
                    ThinArg::Voxel => ThinMethod::Voxel { vertical: vcell },
                    ThinArg::Every => ThinMethod::EveryNth(n),
                    ThinArg::Remove => ThinMethod::RemoveNth(n),
                    ThinArg::Random => ThinMethod::Random { fraction, seed },
                    ThinArg::Density => ThinMethod::Density {
                        per_m2: density,
                        seed,
                    },
                },
                cell,
            };
            let filter = sel.filter()?;
            let ext_of = |p: &Path| {
                p.extension()
                    .map_or("las".into(), |e| e.to_string_lossy().into_owned())
            };
            let mut lines = Vec::new();
            if let Some(out) = output {
                let (r, k) = thin_cloud(&inputs, &out, &params, &filter)?;
                lines.push(report(r, k, &out));
            } else {
                for input in &inputs {
                    let out = out_path(
                        None,
                        input,
                        &format!("delgada_{}", params.tag()),
                        &ext_of(input),
                    );
                    let (r, k) = thin_cloud(std::slice::from_ref(input), &out, &params, &filter)?;
                    lines.push(report(r, k, &out));
                }
            }
            lines.join(
                "
",
            )
        }
        Cmd::Raster {
            inputs,
            output,
            cell,
            stat,
            sel,
        } => {
            use hipso_core::ops::{Stat, raster_stat};
            let first = inputs.first().cloned().unwrap_or_default();
            let (st, tag) = match stat {
                StatArg::Density => (Stat::Density, "densidad"),
                StatArg::Count => (Stat::Count, "cuenta"),
                StatArg::MeanZ => (Stat::MeanZ, "zmedia"),
                StatArg::MaxZ => (Stat::MaxZ, "zmax"),
                StatArg::MinZ => (Stat::MinZ, "zmin"),
                StatArg::RangeZ => (Stat::RangeZ, "zrango"),
                StatArg::MeanIntensity => (Stat::MeanIntensity, "imedia"),
                StatArg::MaxIntensity => (Stat::MaxIntensity, "imax"),
            };
            let out = out_path(
                output,
                &first,
                &format!("{tag}_{}m", paths::num(cell)),
                "tif",
            );
            let (g, epsg) = raster_stat(&inputs, cell, st, &sel.filter()?)?;
            paths::ensure_parent(&out)?;
            g.write_tiff(&out, epsg)?;
            format!("{} x {} celdas: {}", g.cols, g.rows, out.display())
        }
        Cmd::Hillshade {
            input,
            output,
            azimuth,
            altitude,
        } => {
            let g = hipso_core::grid::Grid::read(&input)?;
            let out = output
                .unwrap_or_else(|| paths::unique(&paths::product(&input, "sombreado", "png")));
            hipso_core::ops::hillshade(&g, azimuth, altitude).write_png(&out)?;
            format!("{} x {} px: {}", g.cols, g.rows, out.display())
        }
        Cmd::Contour {
            input,
            output,
            interval,
        } => {
            let g = hipso_core::grid::Grid::read(&input)?;
            let out = output.unwrap_or_else(|| {
                paths::unique(&paths::product(
                    &input,
                    &format!("curvas_{}m", paths::num(interval)),
                    hipso_core::paths::vector_ext(),
                ))
            });
            let n = hipso_core::ops::write_contours(
                &g,
                interval,
                &out,
                hipso_core::grid::Grid::read_epsg(&input),
            )?;
            format!("{n} curvas de nivel: {}", out.display())
        }
        Cmd::Tile {
            inputs,
            output,
            size,
            buffer,
        } => {
            let first = inputs.first().cloned().unwrap_or_default();
            let ext = first
                .extension()
                .map_or("las".into(), |e| e.to_string_lossy().into_owned());
            let out = out_path(output, &first, "tile", &ext);
            let mut b = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for p in &inputs {
                let h = hipso_core::las::Reader::open(p)?.header.bounds;
                b = [
                    b[0].min(h[0]),
                    b[1].min(h[1]),
                    b[2].max(h[3]),
                    b[3].max(h[4]),
                ];
            }
            let regions = hipso_core::ops::tile_regions(b, size, buffer, "t")?;
            let mut job = hipso_core::clip::ClipJob::new(inputs, regions, out);
            job.mode = hipso_core::clip::ClipMode::PerRegion;
            jobs::clip(&job)?
        }
        Cmd::Edit {
            input,
            output,
            regions,
            radius,
            lines,
            distance,
            outside,
            class,
            zmin,
            zmax,
            delete,
            withhold,
            set_class,
        } => {
            use hipso_core::edit::{self, Action};
            use hipso_core::layeredit::{Layer, LayerEdit, edit_by_layer};
            let action = match (delete, set_class) {
                _ if withhold => Action::Withhold,
                (true, _) => Action::Delete,
                (false, Some(c)) => Action::Reclassify(c),
                _ => {
                    return Err(hipso_core::Error::Param(
                        "indica qué hacer: --delete, --withhold o --set-class N".into(),
                    ));
                }
            };
            let layer = match (lines, regions) {
                (Some(path), _) => Layer::Lines {
                    path,
                    distance: distance.unwrap_or(0.0),
                },
                (None, Some(path)) => Layer::Polygons { path, radius },
                _ => Layer::None,
            };
            let spec = LayerEdit {
                layer,
                outside,
                classes: class.unwrap_or_default(),
                zmin,
                zmax,
                action,
            };
            let out = out_path(output, &input, "editada", &ext_of(&input));
            let r = edit_by_layer(&input, &out, &spec)?;
            edit::report_text(&r, &out)
        }
        Cmd::Crs {
            inputs,
            from,
            epsg,
            replace,
            output,
        } => {
            use hipso_core::ops::{CrsSource, assign_projection};
            let source = match (from, epsg) {
                (Some(f), _) => CrsSource::Cloud(f),
                (None, Some(e)) => CrsSource::Epsg(e),
                _ => {
                    return Err(hipso_core::Error::Param(
                        "give --from <cloud> or --epsg <code>".into(),
                    ));
                }
            };
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let out = out_path(output.clone(), input, "crs", &ext_of(input));
                lines.push(assign_projection(input, &source, &out, replace)?);
            }
            lines.join("\n")
        }
        Cmd::Model {
            plots,
            field,
            response,
            plot_key,
            field_key,
            predictors,
            transform,
            criterion,
            max_vars,
            max_vif,
            candidates,
            max_corr,
            engine,
            compare,
            trees,
            rounds,
            depth,
            analyze,
            with_intensity,
            cells,
            output,
            interval,
            extrapolate,
            epsg,
        } => {
            use hipso_core::aba::{self, AbaJob, Criterion, Spec, Transform};
            let output = output.unwrap_or_else(|| {
                paths::unique_with(
                    &paths::product(&plots, "mapa", "tif"),
                    hipso_core::aba::COMPANIONS,
                )
            });
            let job = AbaJob {
                plots,
                field,
                response,
                field_key: field_key.unwrap_or_else(|| plot_key.clone()),
                plot_key,
                spec: Spec {
                    transform: match transform {
                        TransformArg::None => Transform::None,
                        TransformArg::LogResponse => Transform::LogResponse,
                        TransformArg::LogBoth => Transform::LogBoth,
                    },
                    criterion: match criterion {
                        CriterionArg::Bic => Criterion::Bic,
                        CriterionArg::Aicc => Criterion::Aicc,
                    },
                    predictors,
                    max_vars,
                    max_vif,
                    candidates,
                    max_corr,
                    intensity: with_intensity,
                },
                cells,
                output,
                interval_map: interval,
                mask_extrapolation: !extrapolate,
                epsg,
                compare,
                trees: match engine {
                    ModelEngine::Linear => None,
                    ModelEngine::Forest => Some(hipso_core::ml::plots::TreeSpec {
                        engine: hipso_core::ml::plots::Engine::Forest,
                        trees,
                        rounds,
                        depth,
                        seed: 1,
                    }),
                    ModelEngine::Boost => Some(hipso_core::ml::plots::TreeSpec {
                        engine: hipso_core::ml::plots::Engine::Boost,
                        trees,
                        rounds,
                        depth,
                        seed: 1,
                    }),
                },
            };
            if analyze {
                let (sc, notes) = aba::analyze(&job)?;
                let mut text = aba::screening_text(
                    &sc,
                    &job.response,
                    job.spec.predictors.is_empty(),
                    job.spec.predictors.len(),
                );
                for n in notes {
                    text.push_str(&format!("  - {n}\n"));
                }
                text
            } else {
                aba::run(&job)?
            }
        }
        Cmd::MlCheck {
            inputs,
            grid,
            samples,
            field,
            target,
            seed,
        } => {
            use hipso_core::ml::{job, samples::{SampleSpec, TargetKind}};
            let samples = SampleSpec {
                layer: samples,
                field,
                kind: if target == MlTarget::Class { TargetKind::Class } else { TargetKind::Value },
                max_per_class: 100_000,
                max_per_element: 0,
                seed,
            };
            job::check(&job::CheckJob { stack: grid.spec(inputs)?, samples: Some(samples), sample: 0, unsupervised: false, seed })?
        }
        Cmd::MlCluster {
            inputs,
            grid,
            method,
            groups,
            min_groups,
            max_groups,
            min_size,
            split_std,
            merge_dist,
            starts,
            sample,
            output,
            model,
            seed,
        } => {
            use hipso_core::ml::{cluster::IsodataParams, job};
            let first = inputs[0].clone();
            let out = out_path(output, &first, "grupos", "tif");
            let method = match method {
                MlGrouping::Kmeans => job::ClusterMethod::Kmeans { k: groups, starts },
                MlGrouping::Isodata => job::ClusterMethod::Isodata(IsodataParams {
                    k_start: groups,
                    k_min: min_groups,
                    k_max: max_groups,
                    min_size,
                    split_std,
                    merge_dist,
                    seed,
                    ..Default::default()
                }),
            };
            let model = Some(model.unwrap_or_else(|| out.with_extension("json")));
            job::cluster(&job::ClusterJob { stack: grid.spec(inputs)?, method, sample, output: out, model, seed })?
        }
        Cmd::MlTrain {
            inputs,
            grid,
            samples,
            field,
            target,
            method,
            test,
            split,
            block,
            importance,
            repeats,
            max_per_class,
            max_per_polygon,
            trees,
            max_depth,
            min_leaf,
            mtry,
            tree_sample,
            rounds,
            eta,
            depth,
            lambda,
            gamma,
            min_child_weight,
            subsample,
            colsample,
            early_stop,
            output,
            seed,
        } => {
            use hipso_core::ml::{boost::BoostParams, forest::ForestParams, job, samples::{SampleSpec, TargetKind}, split::SplitBy};
            if !(0.0..=0.9).contains(&test) {
                return Err(hipso_core::Error::Param("la parte de prueba va de 0 a 0,9".into()));
            }
            if !(importance > 0.0 && importance <= 100.0) {
                return Err(hipso_core::Error::Param("la importancia va de 0 (sin incluir) a 100 %".into()));
            }
            let out = out_path(output, &samples, "modelo", "json");
            let method = match method {
                MlMethod::Forest => job::Method::Forest(ForestParams {
                    trees,
                    max_depth,
                    min_leaf,
                    mtry,
                    sample: tree_sample,
                    bins: 255,
                    seed,
                }),
                MlMethod::Boost => job::Method::Boost(BoostParams {
                    rounds,
                    eta,
                    max_depth: depth,
                    lambda,
                    gamma,
                    min_child_weight,
                    subsample,
                    colsample,
                    bins: 255,
                    early_stop,
                    seed,
                }),
            };
            job::train(&job::TrainJob {
                stack: grid.spec(inputs)?,
                samples: SampleSpec {
                    layer: samples,
                    field,
                    kind: if target == MlTarget::Class { TargetKind::Class } else { TargetKind::Value },
                    max_per_class,
                    max_per_element: max_per_polygon,
                    seed,
                },
                method,
                split: match split {
                    MlSplit::Element => SplitBy::Element,
                    MlSplit::Block => SplitBy::Block,
                    MlSplit::Cell => SplitBy::Cell,
                },
                test_fraction: test,
                block,
                importance_share: importance / 100.0,
                repeats,
                output: out,
                seed,
            })?
        }
        Cmd::MlApply {
            inputs,
            grid,
            model,
            output,
            confidence,
        } => {
            let first = inputs[0].clone();
            let out = out_path(output, &first, "modelo", "tif");
            hipso_core::ml::job::apply(&hipso_core::ml::job::ApplyJob {
                stack: grid.spec(inputs)?,
                model,
                output: out,
                confidence,
            })?
        }
        Cmd::Stack {
            inputs,
            output,
            cell,
            src_nodata,
            nodata,
            tiles,
        } => {
            use hipso_core::rastertools::{RasterJob, Source, stack};
            let mut job = RasterJob::new(
                inputs
                    .into_iter()
                    .map(|path| Source {
                        path,
                        bands: Vec::new(),
                    })
                    .collect(),
                output,
            );
            (job.cell, job.src_nodata, job.nodata) = (cell, src_nodata, nodata);
            job.compression = tiles.compression();
            stack(&job)?
        }
        Cmd::Vrt {
            inputs,
            output,
            separate,
        } => hipso_core::vrt::build(&inputs, separate, &output)?,
        Cmd::Align {
            reference,
            inputs,
            resample,
            nodata,
            tiles,
        } => {
            use hipso_core::rastertools::{AlignJob, Resample, align};
            let pairs = inputs
                .into_iter()
                .map(|p| {
                    let out = paths::unique(&paths::product(&p, "alineado", "tif"));
                    (p, out)
                })
                .collect();
            align(&AlignJob {
                reference,
                inputs: pairs,
                resample: match resample {
                    AlignResample::Auto => None,
                    AlignResample::Nearest => Some(Resample::Nearest),
                    AlignResample::Bilinear => Some(Resample::Bilinear),
                    AlignResample::Average => Some(Resample::Average),
                    AlignResample::Cubic => Some(Resample::Cubic),
                    AlignResample::Mode => Some(Resample::Mode),
                },
                dtype: None,
                nodata,
                src_nodata: None,
                compression: tiles.compression(),
            })?
        }
        Cmd::Hag {
            inputs,
            output,
            cell,
            ground_class,
            replace_z,
        } => {
            use hipso_core::hag::{HagParams, run};
            if output.is_some() && inputs.len() > 1 {
                return Err(hipso_core::Error::Param(
                    "-o solo vale con una nube; sin -o cada una da su archivo".into(),
                ));
            }
            let params = HagParams {
                cell,
                ground_class,
                replace_z,
            };
            let mut lines = Vec::new();
            for input in &inputs {
                let ext = input
                    .extension()
                    .map_or("las".into(), |e| e.to_string_lossy().into_owned());
                let out = out_path(
                    output.clone(),
                    input,
                    if replace_z { "normalizada" } else { "alturas" },
                    &ext,
                );
                lines.push(run(input, &out, &params)?);
            }
            lines.join("\n")
        }
        Cmd::Reproject {
            input,
            output,
            to,
            from,
            reference,
            resample,
            cell,
            nodata,
            tiles,
            vertical_in,
            vertical_out,
            allow_ballpark,
            allow_fallback,
        } => {
            use hipso_core::rastertools::{Resample, Target, WarpJob, warp};
            use hipso_core::reproject::{Policy, Vertical, VerticalRef};
            let how = match resample {
                AlignResample::Auto => None,
                AlignResample::Nearest => Some(Resample::Nearest),
                AlignResample::Bilinear => Some(Resample::Bilinear),
                AlignResample::Average => Some(Resample::Average),
                AlignResample::Cubic => Some(Resample::Cubic),
                AlignResample::Mode => Some(Resample::Mode),
            };
            if let Some(reference) = reference {
                let out = output.with_extension("tif");
                let mut job = WarpJob::new(input, out, Target::Reference(reference));
                job.from = from;
                job.resample = how;
                job.nodata = nodata;
                job.compression = tiles.compression();
                warp(&job)?
            } else {
                let to = to.ok_or_else(|| {
                    hipso_core::Error::Param("falta --to (o --reference)".into())
                })?;
                let mut policy = Policy::from_env();
                policy.allow_ballpark |= allow_ballpark;
                policy.only_best &= !allow_fallback;
                let parse = |v: Option<String>| v.map(|v| VerticalRef::parse(&v)).transpose();
                let vertical = Vertical {
                    input: parse(vertical_in)?,
                    output: parse(vertical_out)?,
                };
                let ext = input
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if hipso_core::raster::is_raster_ext(&ext) && vertical.output.is_none() {
                    hipso_core::reproject::raster_file(
                        &input,
                        &output.with_extension("tif"),
                        to,
                        from,
                        how,
                        cell,
                        tiles.compression(),
                        policy,
                    )?
                } else {
                    hipso_core::reproject::file_with(&input, &output, to, from, vertical, policy)?
                }
            }
        }
        Cmd::Mosaic {
            inputs,
            output,
            overlap,
            cell,
            src_nodata,
            nodata,
            intersection,
            average,
            tiles,
        } => {
            use hipso_core::rastertools::{Extent, Overlap, RasterJob, Resample, Source, mosaic};
            let mut job = RasterJob::new(
                inputs
                    .into_iter()
                    .map(|path| Source {
                        path,
                        bands: Vec::new(),
                    })
                    .collect(),
                output,
            );
            job.overlap = match overlap {
                OverlapArg::First => Overlap::First,
                OverlapArg::Last => Overlap::Last,
                OverlapArg::Mean => Overlap::Mean,
                OverlapArg::Min => Overlap::Min,
                OverlapArg::Max => Overlap::Max,
                OverlapArg::Median => Overlap::Median,
                OverlapArg::Sum => Overlap::Sum,
                OverlapArg::Count => Overlap::Count,
            };
            (job.cell, job.src_nodata, job.nodata) = (cell, src_nodata, nodata);
            if intersection {
                job.extent = Extent::Intersection;
            }
            if average {
                job.resample = Resample::Average;
            }
            job.compression = tiles.compression();
            mosaic(&job)?
        }
        Cmd::FlightLines {
            inputs,
            gap,
            min_points,
            min_duration,
            assign,
            no_csv,
            no_vector,
            output,
        } => {
            use hipso_core::flightlines::{FlightJob, FlightParams, Write};
            let into = match assign.as_deref() {
                None => Write::None,
                Some("source-id") => Write::SourceId,
                Some("user-data") => Write::UserData,
                Some(o) => {
                    return Err(hipso_core::Error::Param(format!("--assign: «{o}» no válido (source-id, user-data)")));
                }
            };
            let first = inputs.first().cloned().unwrap_or_default();
            let dir = output.unwrap_or_else(|| paths::results_dir(&first));
            hipso_core::flightlines::run(&FlightJob {
                inputs,
                params: FlightParams { gap, min_points, min_duration, ..Default::default() },
                into,
                output_dir: dir,
                csv: !no_csv,
                vector: !no_vector,
            })?
        }
        Cmd::Voronoi {
            input,
            clip,
            delaunay,
            output,
        } => {
            use hipso_core::voronoi::Clip;
            let (d, _, _) = hipso_core::vecops::read_layer(&input)?;
            let clip = match clip.as_deref() {
                None => Clip::None,
                Some("bbox") => hipso_core::voronoi::clip_box_of(&d),
                Some(p) => hipso_core::voronoi::clip_from_layer(std::path::Path::new(p))?,
            };
            let out = out_path(output, &input, "voronoi", hipso_core::paths::vector_ext());
            hipso_core::voronoi::run(&input, &out, &clip, delaunay)?
        }
        Cmd::VoronoiDensity {
            inputs,
            cell,
            threshold,
            returns,
            class,
            max_cell_area,
            no_pass_fail,
            no_csv,
            tile,
            buffer,
            output,
        } => {
            use hipso_core::filter::{ClassSel, Filter, ReturnSel};
            let first = inputs.first().cloned().unwrap_or_default();
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&first, "vdensidad", "tif")));
            let mut job = hipso_core::vdensity::VDensityJob::new(inputs, out);
            job.cell = cell;
            job.threshold = threshold;
            job.max_cell_area = max_cell_area;
            job.filter = Filter {
                classes: class.as_deref().map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                returns: ReturnSel::parse(&returns)?,
                skip_noise: true,
                ..Filter::default()
            };
            job.pass_fail = !no_pass_fail;
            job.csv = !no_csv;
            job.tiling.size = tile;
            job.tiling.buffer = buffer;
            hipso_core::vdensity::run(&job)?
        }
        Cmd::Flood {
            input,
            seed,
            border,
            bathtub,
            level,
            levels,
            relative,
            connectivity,
            extent,
            no_depth,
            no_csv,
            output,
        } => {
            use hipso_core::flood::{FloodJob, Relative, Seeds};
            let seeds = if bathtub {
                Seeds::All
            } else if !seed.is_empty() {
                Seeds::Points(seed.iter().map(|s| xy(s, "--seed")).collect::<std::result::Result<_, _>>()?)
            } else if border {
                Seeds::Border
            } else {
                return Err(hipso_core::Error::Param("indica de dónde viene el agua: --seed x,y, --border o --bathtub".into()));
            };
            let mut all = level;
            if let Some(r) = levels {
                let p: Vec<f64> = r.split(':').filter_map(|v| v.trim().replace(',', ".").parse().ok()).collect();
                let [a, b, st] = p[..] else {
                    return Err(hipso_core::Error::Param(format!("--levels: «{r}» no válido (desde:hasta:paso)")));
                };
                if !(st > 0.0) || b < a || (b - a) / st > 1000.0 {
                    return Err(hipso_core::Error::Param("--levels: el paso debe ser positivo y salir 1000 niveles como máximo".into()));
                }
                let n = ((b - a) / st + 1e-9).floor() as usize;
                all.extend((0..=n).map(|k| a + k as f64 * st));
            }
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&input, "inundacion", hipso_core::paths::vector_ext())));
            let mut job = FloodJob::new(input, seeds, all, out);
            job.relative = match relative {
                None => Relative::Absolute,
                Some(FloodRelative::Min) => Relative::MinZ,
                Some(FloodRelative::Seed) => Relative::Seed,
            };
            job.connectivity = connectivity;
            job.extent = extent;
            job.depth = !no_depth;
            job.csv = !no_csv;
            hipso_core::flood::run(&job)?
        }
        Cmd::Ridges {
            input,
            drainage,
            min_area,
            min_length,
            smooth,
            output,
        } => {
            use hipso_core::terrainlines::{Kind, LinesJob};
            let kind = if drainage { Kind::Drainage } else { Kind::Ridge };
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&input, if drainage { "drenaje" } else { "crestas" }, hipso_core::paths::vector_ext())));
            let mut job = LinesJob::new(input, kind, out);
            job.min_area = min_area;
            job.min_length = min_length;
            job.smooth = smooth;
            hipso_core::terrainlines::run(&job)?
        }
        Cmd::LeastCost {
            input,
            from,
            to,
            via,
            model,
            power,
            reference_slope,
            max_slope,
            barriers,
            prefer,
            prefer_factor,
            nearest,
            cost_distance,
            output,
        } => {
            use hipso_core::pathfind::{CostModel, PathJob};
            let mut pts = vec![xy(&from, "--from")?];
            for v in &via {
                pts.push(xy(v, "--via")?);
            }
            for t in &to {
                pts.push(xy(t, "--to")?);
            }
            if to.len() > 1 && !nearest {
                return Err(hipso_core::Error::Param("varios --to piden --nearest".into()));
            }
            let model = match model.as_str() {
                "slope" => CostModel::Slope { power, reference_pct: reference_slope },
                "tobler" => CostModel::Tobler,
                "uniform" => CostModel::Uniform,
                m => match m.split_once(':') {
                    Some(("raster", f)) => CostModel::Raster(PathBuf::from(f)),
                    _ => return Err(hipso_core::Error::Param(format!("--model: «{m}» no válido (slope, tobler, uniform, raster:<tif>)"))),
                },
            };
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&input, "ruta", hipso_core::paths::vector_ext())));
            let mut job = PathJob::new(input, pts, out);
            job.model = model;
            job.constraints.max_slope_pct = max_slope;
            job.constraints.barriers = barriers;
            job.constraints.prefer = prefer.map(|p| (p, prefer_factor));
            job.nearest = nearest;
            job.cost_distance = cost_distance;
            hipso_core::pathfind::run(&job)?
        }
        Cmd::Piles {
            surface,
            piles,
            base,
            min_height,
            density,
            output,
            no_csv,
            base_raster,
            height_raster,
        } => {
            use hipso_core::piles::{Base, PileJob};
            let bad = |t: &str| {
                hipso_core::Error::Param(format!(
                    "--base: «{t}» no válido (plane, lowest, median, interpolated, level:<z>, dtm:<archivo>)"
                ))
            };
            let base = match base.as_str() {
                "plane" => Base::Plane,
                "lowest" => Base::LowestPerimeter,
                "median" => Base::MedianPerimeter,
                "interpolated" => Base::Interpolated,
                t => match t.split_once(':') {
                    Some(("level", z)) => Base::Level(z.trim().parse().map_err(|_| bad(t))?),
                    Some(("dtm", f)) => Base::Dtm(PathBuf::from(f)),
                    _ => return Err(bad(t)),
                },
            };
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&surface, "pilas", hipso_core::paths::vector_ext())));
            let out = if out.extension().is_some() { out } else { out.with_extension("shp") };
            let mut job = PileJob::new(surface, piles, out);
            job.base = base;
            job.min_height = min_height;
            job.density = density;
            job.csv = !no_csv;
            job.base_raster = base_raster;
            job.height_raster = height_raster;
            hipso_core::piles::run(&job)?
        }
        Cmd::CutFill {
            existing,
            design,
            regions,
            tolerance,
            output,
            no_csv,
            classified,
        } => {
            use hipso_core::cutfill::{CutFillJob, Design};
            let bad = |t: &str| {
                hipso_core::Error::Param(format!(
                    "--design: «{t}» no válido (un archivo, level:<z> o plane:<z0>,<pendiente %>,<orientación>,<x>,<y>)"
                ))
            };
            let number = |t: &str, whole: &str| t.trim().replace(',', ".").parse::<f64>().map_err(|_| bad(whole));
            let design = match design.split_once(':') {
                Some(("level", z)) => Design::Level(number(z, &design)?),
                Some(("plane", v)) => {
                    let p: Vec<&str> = v.split(',').collect();
                    if p.len() != 5 {
                        return Err(bad(&design));
                    }
                    Design::Plane {
                        z0: number(p[0], &design)?,
                        slope_pct: number(p[1], &design)?,
                        aspect_deg: number(p[2], &design)?,
                        origin: [number(p[3], &design)?, number(p[4], &design)?],
                    }
                }
                _ => Design::Surface(PathBuf::from(&design)),
            };
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&existing, "cutfill", "tif")));
            let mut job = CutFillJob::new(existing, design, out);
            job.regions = regions;
            job.tolerance = tolerance;
            job.csv = !no_csv;
            job.classified = classified;
            hipso_core::cutfill::run(&job)?
        }
        Cmd::Calc {
            expr,
            inputs,
            output,
            dtype,
            nearest,
            align,
        } => {
            use hipso_core::rastertools::{Dtype, Resample};
            let mut named: Vec<(String, PathBuf)> = Vec::new();
            for (i, a) in inputs.iter().enumerate() {
                match a.split_once('=') {
                    Some((n, p)) => named.push((n.trim().to_string(), PathBuf::from(p))),
                    None if inputs.len() == 1 => named.push(("A".to_string(), PathBuf::from(a))),
                    None => {
                        return Err(hipso_core::Error::Param(format!(
                            "«{a}» (ráster {}): con varios rásteres cada uno va como NOMBRE=archivo",
                            i + 1
                        )));
                    }
                }
            }
            let out = out_path(output, &named[0].1, "calc", "tif");
            let mut job = hipso_core::rastercalc::CalcJob::new(expr, named, out);
            job.dtype = match dtype {
                CalcDtype::F32 => Dtype::F32,
                CalcDtype::U8 => Dtype::U8,
                CalcDtype::U16 => Dtype::U16,
            };
            job.nearest = nearest;
            job.align = align.map(|a| match a {
                AlignResample::Auto => Resample::Bilinear,
                AlignResample::Nearest => Resample::Nearest,
                AlignResample::Bilinear => Resample::Bilinear,
                AlignResample::Average => Resample::Average,
                AlignResample::Cubic => Resample::Cubic,
                AlignResample::Mode => Resample::Mode,
            });
            hipso_core::rastercalc::run(&job)?
        }
        Cmd::Vectorize {
            input,
            output,
            range,
            breaks,
            classes: _,
            min_cells,
            simplify,
            diagonal,
        } => {
            let out = out_path(output, &input, "poligonos", hipso_core::paths::vector_ext());
            let mut job = hipso_core::rastervec::VecJob::new(input, out);
            job.mode = if let [lo, hi] = range[..] {
                hipso_core::rastervec::Mode::Range { lo, hi }
            } else if !breaks.is_empty() {
                hipso_core::rastervec::Mode::Breaks(breaks)
            } else {
                hipso_core::rastervec::Mode::Classes
            };
            job.min_cells = min_cells;
            job.simplify = simplify;
            job.diagonal = diagonal;
            hipso_core::rastervec::run(&job)?
        }
        Cmd::Ponds {
            input,
            output,
            method,
            smooth,
            nodata,
            min_depth,
            min_area,
            max_area,
            max_depth,
            min_volume,
            max_slope,
            min_catchment,
            depth_raster,
            gpkg,
        } => {
            let out = out_path(output, &input, "charcos", hipso_core::paths::vector_ext());
            let mut job = hipso_core::ponds::PondJob::new(input, out);
            job.method = match method.as_str() {
                "depression" => hipso_core::ponds::Method::Depression,
                "local" => hipso_core::ponds::Method::Local,
                o => return Err(hipso_core::Error::Param(format!("--method: «{o}» no válido (depression, local)"))),
            };
            job.smooth = smooth;
            job.nodata = nodata;
            job.min_depth = min_depth;
            job.min_area = min_area;
            job.max_area = max_area;
            job.max_depth = max_depth;
            job.min_volume = min_volume;
            job.max_slope = max_slope;
            job.min_catchment = min_catchment;
            job.depth_raster = depth_raster;
            job.gpkg = gpkg;
            hipso_core::ponds::run(&job)?
        }
        Cmd::DtmValidate {
            dtm,
            reference,
            sampling,
            class,
            z_field,
            x_field,
            y_field,
            max_error,
            no_csv,
            shp,
            output,
        } => {
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&dtm, "validacion", "csv")));
            let mut job = hipso_core::dtmcheck::DtmCheckJob::new(dtm, reference, out);
            job.sampling = match sampling.as_str() {
                "bilinear" => hipso_core::dtmcheck::Sampling::Bilinear,
                "nearest" => hipso_core::dtmcheck::Sampling::Nearest,
                o => return Err(hipso_core::Error::Param(format!("--sampling: «{o}» no válido (bilinear, nearest)"))),
            };
            job.class = class;
            job.z_field = z_field;
            job.x_field = x_field;
            job.y_field = y_field;
            job.max_error = max_error;
            job.csv = !no_csv;
            job.shp = shp;
            hipso_core::dtmcheck::run(&job)?
        }
        Cmd::CanopyGaps { input, height, min_area, max_area, include_edge, raster, gpkg, output } => {
            let out = out_path(output, &input, "huecos", hipso_core::paths::vector_ext());
            let mut job = hipso_core::canopygaps::GapJob::new(input, out);
            job.height = height;
            job.min_area = min_area;
            job.max_area = max_area;
            job.include_edge = include_edge;
            job.raster = raster;
            job.gpkg = gpkg;
            hipso_core::canopygaps::run(&job)?
        }
        Cmd::VoxelMetrics {
            inputs,
            dtm,
            cell,
            dz,
            max_height,
            min_points,
            ground_height,
            k,
            metrics,
            returns,
            class,
            tile,
            output,
            same_as,
        } => {
            use hipso_core::filter::{ClassSel, Filter, ReturnSel};
            let first = inputs.first().cloned().unwrap_or_default();
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&first, "voxeles", "tif")));
            let mut job = hipso_core::voxelmetrics::VoxelJob::new(inputs, out);
            job.dtm = dtm;
            job.cell = cell;
            job.dz = dz;
            job.max_height = max_height;
            job.min_points = min_points;
            job.ground_h = ground_height;
            job.k = k;
            job.metrics = metrics;
            job.filter = Filter {
                classes: class.as_deref().map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                returns: ReturnSel::parse(&returns)?,
                skip_noise: true,
                ..Filter::default()
            };
            job.tiling.size = tile;
            if let Some(r) = recipe_of_output(same_as.as_deref())? {
                job.filter = r.filter()?;
                if let Some(v) = hipso_core::metricrecipe::voxel_params(&r.voxel) {
                    job.dz = v.dz;
                    job.max_height = v.max_height;
                    job.min_points = v.min_points;
                    job.ground_h = v.ground_h;
                    job.k = v.k;
                }
            }
            hipso_core::voxelmetrics::run(&job)?
        }
        Cmd::Trees3d {
            inputs,
            dtm,
            hmin,
            dt1,
            dt2,
            zu,
            radius,
            min_points,
            class,
            tile,
            buffer,
            no_cloud,
            no_csv,
            no_shp,
            output,
        } => {
            use hipso_core::filter::{ClassSel, Filter};
            let first = inputs.first().cloned().unwrap_or_default();
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&first, "arboles3d", "laz")));
            let mut job = hipso_core::trees3d::Trees3dJob::new(inputs, out);
            job.dtm = dtm;
            job.params = hipso_core::trees3d::Params { hmin, dt1, dt2, zu, radius, min_points };
            job.filter = Filter {
                classes: class.as_deref().map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                skip_noise: true,
                ..Filter::default()
            };
            job.tiling.size = tile;
            job.tiling.buffer = buffer;
            job.cloud = !no_cloud;
            job.csv = !no_csv;
            job.shp = !no_shp;
            hipso_core::trees3d::run(&job)?
        }
        Cmd::TreeMetrics { input, dtm, normalized, gap, crown_min, alpha, min_points, class, no_shp, dim, output, same_as } => {
            use hipso_core::filter::{ClassSel, Filter};
            let out = output.unwrap_or_else(|| paths::unique(&paths::product(&input, "metricas_arboles", "csv")));
            let mut job = hipso_core::treemetrics::TreeMetricsJob::new(input, out);
            job.dtm = dtm;
            job.normalized = normalized;
            job.params = hipso_core::treemetrics::Params { gap, crown_min, alpha, min_points, ..Default::default() };
            job.filter = Filter {
                classes: class.as_deref().map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                skip_noise: true,
                ..Filter::default()
            };
            if let Some(r) = recipe_of_output(same_as.as_deref())? {
                job.filter = r.filter()?;
            }
            job.shp = !no_shp;
            job.dim = dim;
            hipso_core::treemetrics::run(&job)?
        }
        Cmd::Terrain {
            input,
            product,
            output,
            percent,
            edges,
            z_factor,
            azimuth,
            altitude,
            radius,
            threshold,
            multidirectional,
            exponent,
            breach,
            breach_depth,
            breach_length,
            directions,
            observer,
            eye,
            target,
            max_distance,
        } => {
            use hipso_core::terrain::{Product, TerrainJob, run as terrain};
            let product = match product {
                TerrainArg::Slope => Product::Slope,
                TerrainArg::Aspect => Product::Aspect,
                TerrainArg::Hillshade => Product::Hillshade,
                TerrainArg::PlanCurvature => Product::PlanCurvature,
                TerrainArg::ProfileCurvature => Product::ProfileCurvature,
                TerrainArg::Curvature => Product::Curvature,
                TerrainArg::Roughness => Product::Roughness,
                TerrainArg::Tri => Product::Ruggedness,
                TerrainArg::Tpi => Product::Position,
                TerrainArg::FillDepth => Product::FillDepth,
                TerrainArg::FlowAccumulation => Product::FlowAccumulation,
                TerrainArg::Twi => Product::Wetness,
                TerrainArg::Streams => Product::Streams,
                TerrainArg::Subbasins => Product::Subbasins,
                TerrainArg::Breached => Product::Breached,
                TerrainArg::Hand => Product::Hand,
                TerrainArg::OpennessPositive => Product::OpennessPositive,
                TerrainArg::OpennessNegative => Product::OpennessNegative,
                TerrainArg::SkyView => Product::SkyView,
                TerrainArg::Viewshed => Product::Viewshed,
            };
            let out = out_path(output, &input, product.tag(), "tif");
            let mut job = TerrainJob::new(input, out, product);
            job.percent = percent;
            job.edges = match edges.as_str() {
                "nodata" => hipso_core::terrain::Edges::NoData,
                "repeat" => hipso_core::terrain::Edges::RepeatEdge,
                "center" => hipso_core::terrain::Edges::Center,
                o => return Err(hipso_core::Error::Param(format!("--edges: «{o}» no válido (nodata, repeat, center)"))),
            };
            job.z_factor = z_factor;
            (job.azimuth, job.altitude) = (azimuth, altitude);
            (job.radius, job.threshold) = (radius, threshold);
            job.multidirectional = multidirectional;
            (job.exponent, job.breach) = (exponent, breach);
            (job.breach_depth, job.breach_length) = (breach_depth, breach_length);
            job.directions = directions;
            job.observer = observer.and_then(|o| Some([*o.first()?, *o.get(1)?]));
            (job.observer_height, job.target_height) = (eye, target);
            job.max_distance = max_distance;
            terrain(&job)?
        }
        Cmd::Hypsometry { input, zones, name_field, bins, z_factor, output } => {
            use hipso_core::{grid::Grid, hypsometry, vector};
            let g = Grid::read(&input)?;
            let regions = match &zones {
                Some(z) => {
                    let mut list = vector::read_regions(z, &vector::ReadOptions::default())?;
                    for (k, r) in list.iter_mut().enumerate() {
                        let named = name_field
                            .as_deref()
                            .and_then(|f| r.attrs.iter().find(|a| a.0 == f).map(|a| a.1.clone()));
                        r.name = named.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{}", k + 1));
                    }
                    Some(list)
                }
                None => None,
            };
            let curves = hypsometry::hypsometry(&g, z_factor, regions.as_deref(), bins)?;
            let out = out_path(output, &input, "hipsometria", "csv");
            hypsometry::write_csv(&out, &curves)?;
            format!("{}\n-> {}", hypsometry::describe(&curves), out.display())
        }
        Cmd::ShapeMetrics { input, output } => {
            use hipso_core::{geomops, shapemetrics};
            let layer = geomops::read_polygons(&input)?;
            if let Some(m) = geomops::metric_of(&layer) {
                eprintln!("aviso: {}", m.note());
            }
            let r = shapemetrics::shape_metrics(&layer);
            let out = out_path(output, &input, "forma", hipso_core::paths::vector_ext());
            geomops::write_polygons(&r, &out)?;
            format!(
                "{} polígonos; campos nuevos: {} -> {}",
                r.features.len(),
                shapemetrics::FIELDS.join(", "),
                out.display()
            )
        }
        Cmd::Grid { input, extent, cell, cell_y, hexagons, flat_top, clip, touch, epsg, output } => {
            use hipso_core::vecbuild::{GridOpts, GridShape, make_grid};
            let mut clip_layer = clip.as_deref().map(hipso_core::vecops::read_layer).transpose()?;
            let mut ext: [f64; 4] = match (&extent, &input) {
                (Some(e), _) if e.len() == 4 => [e[0], e[1], e[2], e[3]],
                (_, Some(p)) => {
                    let is_raster = p.extension().is_some_and(|e| hipso_core::raster::is_raster_ext(&e.to_string_lossy().to_ascii_lowercase()));
                    if is_raster {
                        hipso_core::pyramid::Pyramid::open(p)?.extent()
                    } else {
                        hipso_core::vecops::read_layer(p)?.0.bounds
                    }
                }
                _ => return Err(hipso_core::Error::Param("indica la capa o el ráster que cubre la malla, o --extent".into())),
            };
            let code = epsg.or_else(|| input.as_deref().and_then(hipso_core::crs::epsg_of)).or_else(|| clip.as_deref().and_then(hipso_core::crs::epsg_of));
            let metric = hipso_core::metric::Metric::new(code, ext);
            if let Some(m) = &metric {
                eprintln!("aviso: {}", m.note());
                ext = m.extent(ext);
                if let Some(c) = &mut clip_layer {
                    c.0 = m.project(&c.0)?;
                }
            }
            let shape = if flat_top { GridShape::HexagonFlat } else if hexagons { GridShape::Hexagon } else { GridShape::Square };
            let mut d = make_grid(ext, &GridOpts { shape, cell, cell_y, touch }, clip_layer.as_ref().map(|c| &c.0))?;
            if let Some(m) = &metric {
                m.restore(&mut d)?;
                // los campos del centro de cada celda, en el sistema de la capa
                m.unpoint_fields(&mut d, "X", "Y")?;
            }
            let prj = clip_layer
                .as_ref()
                .and_then(|c| c.2.clone())
                .or_else(|| code.and_then(hipso_core::vector::prj_for_epsg));
            let out = match (&output, &input) {
                (Some(o), _) => o.clone(),
                (None, Some(p)) => out_path(None, p, "malla", hipso_core::paths::vector_ext()),
                _ => return Err(hipso_core::Error::Param("con --extent sin capa de entrada, indica la salida con -o".into())),
            };
            hipso_core::vector::write_layer(&out, &d, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!("{} celdas -> {}", d.features.len(), out.display())
        }
        Cmd::TableToPoints { input, x, y, epsg, output } => {
            let t = hipso_core::vecbuild::table_to_points(&input, x.as_deref(), y.as_deref())?;
            if let Some(p) = hipso_core::vecbuild::coordinate_problem(epsg, t.data.bounds) {
                eprintln!("aviso: {p}");
            }
            let out = out_path(output, &input, "puntos", hipso_core::paths::vector_ext());
            let prj = epsg.and_then(hipso_core::vector::prj_for_epsg);
            hipso_core::vector::write_layer(&out, &t.data, hipso_core::view::GeomKind::Point, prj.as_deref())?;
            format!(
                "{} puntos (X en «{}», Y en «{}»){}{} -> {}",
                t.data.features.len(),
                t.x,
                t.y,
                if t.skipped > 0 { format!("; {} filas sin coordenadas válidas se dejan fuera", t.skipped) } else { String::new() },
                if epsg.is_none() { "; sin sistema de coordenadas (usa --epsg)" } else { "" },
                out.display()
            )
        }
        Cmd::Bounding { input, shape, by_feature, output } => {
            use hipso_core::vecbuild::{Bound, bounding};
            let (d, _, prj, metric) = metric_layer(&input)?;
            let shape = match shape {
                BoundArg::Hull => Bound::Hull,
                BoundArg::Rectangle => Bound::Rectangle,
                BoundArg::Circle => Bound::Circle,
                BoundArg::Envelope => Bound::Envelope,
            };
            let (mut r, left) = bounding(&d, shape, by_feature)?;
            restore(&metric, &mut r)?;
            let out = out_path(output, &input, "envolvente", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!(
                "{} envolventes{} -> {}",
                r.features.len(),
                if left > 0 { format!("; {left} elementos sin envolvente se dejan fuera") } else { String::new() },
                out.display()
            )
        }
        Cmd::PolygonsToLines { input, output } => {
            let (d, _, prj) = hipso_core::vecops::read_layer(&input)?;
            let r = hipso_core::vecbuild::polygons_to_lines(&d)?;
            let out = out_path(output, &input, "lineas", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Line, prj.as_deref())?;
            format!("{} líneas -> {}", r.features.len(), out.display())
        }
        Cmd::LinesToPolygons { input, tolerance, output } => {
            let (d, _, prj, metric) = metric_layer(&input)?;
            let tolerance = tolerance.unwrap_or_else(|| snap_tolerance(&input, &d, metric.is_some()));
            let mut r = hipso_core::vecbuild::lines_to_polygons(&d, tolerance)?;
            restore(&metric, &mut r)?;
            let out = out_path(output, &input, "poligonos", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!("{} polígonos -> {}", r.features.len(), out.display())
        }
        Cmd::SplitPolygons { input, lines, tolerance, output } => {
            let (d, _, prj, metric) = metric_layer(&input)?;
            let (mut l, _, _) = hipso_core::vecops::read_layer(&lines)?;
            if let Some(m) = &metric {
                l = m.project(&l)?;
            }
            let tolerance = tolerance.unwrap_or_else(|| snap_tolerance(&input, &d, metric.is_some()));
            let mut r = hipso_core::vecbuild::split_polygons(&d, &l, tolerance)?;
            restore(&metric, &mut r.data)?;
            let out = out_path(output, &input, "dividida", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r.data, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!(
                "{} polígonos de {} partidos en {} trozos -> {}",
                r.divided,
                d.features.len(),
                r.data.features.len(),
                out.display()
            )
        }
        Cmd::Vertices { input, ends_only, output } => {
            let (d, _, prj) = hipso_core::vecops::read_layer(&input)?;
            let r = hipso_core::vecbuild::vertices(&d, ends_only)?;
            let out = out_path(output, &input, "vertices", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Point, prj.as_deref())?;
            format!("{} vértices -> {}", r.features.len(), out.display())
        }
        Cmd::RemoveHoles { input, max_area, output } => {
            let (d, _, prj, metric) = metric_layer(&input)?;
            let (mut r, n) = hipso_core::vecbuild::remove_holes(&d, max_area)?;
            restore(&metric, &mut r)?;
            let out = out_path(output, &input, "sin_huecos", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!("{n} huecos quitados -> {}", out.display())
        }
        Cmd::Smooth { input, iterations, output } => {
            let (d, kind, prj) = hipso_core::vecops::read_layer(&input)?;
            let r = hipso_core::vecbuild::smooth(&d, iterations)?;
            let (before, after): (usize, usize) = (
                d.features.iter().flat_map(|f| &f.parts).map(Vec::len).sum(),
                r.features.iter().flat_map(|f| &f.parts).map(Vec::len).sum(),
            );
            let out = out_path(output, &input, "suavizada", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, kind, prj.as_deref())?;
            format!("{before} vértices pasan a {after} tras {iterations} pasadas -> {}", out.display())
        }
        Cmd::Zonal {
            raster,
            regions,
            prefix,
            split_parts,
            positions,
            output,
        } => {
            use hipso_core::{geomops, grid::Grid, vector, zonal};
            let g = Grid::read(&raster)?;
            let mut list = vector::read_regions(&regions, &vector::ReadOptions::default())?;
            if split_parts {
                list = list.iter().flat_map(|r| r.split_parts()).collect();
            }
            let (a, b) = (hipso_core::crs::epsg_of(&raster), hipso_core::crs::epsg_of(&regions));
            let mut warn = String::new();
            let mut prj_out = hipso_core::vecops::prj_of(&regions).or_else(|| b.or(a).and_then(vector::prj_for_epsg));
            if let (Some(a), Some(b)) = (a, b)
                && a != b
            {
                // las estadísticas se leen en el sistema del ráster; el resultado conserva su geometría
                list = hipso_core::reproject::regions(&list, b, a)?;
                prj_out = vector::prj_for_epsg(a).or(prj_out);
                warn = format!("\naviso: los polígonos estaban en EPSG:{b} y se han pasado a EPSG:{a}, el del ráster");
            }
            let mut layer = zonal::zonal_layer_with(&g, &list, &prefix, positions)?;
            layer.prj = prj_out;
            let out = out_path(output, &raster, "zonal", hipso_core::paths::vector_ext());
            geomops::write_polygons(&layer, &out)?;
            let with = layer
                .features
                .iter()
                .filter(|f| f.attrs.iter().any(|(k, v)| k.ends_with("count") && v != "0"))
                .count();
            format!(
                "{} polígonos, {with} con celdas; campos nuevos: {} -> {}{warn}",
                layer.features.len(),
                zonal::FIELDS
                    .iter()
                    .chain(positions.then_some(&zonal::POSITION_FIELDS).into_iter().flatten())
                    .map(|f| format!("{prefix}{f}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                out.display()
            )
        }
        Cmd::IsValid { input } => {
            let layer = hipso_core::geomops::read_polygons(&input)?;
            let bad = hipso_core::geomops::invalid(&layer);
            if bad.is_empty() {
                format!("{} polígonos, todos válidos", layer.features.len())
            } else {
                let mut lines: Vec<String> = bad
                    .iter()
                    .take(20)
                    .map(|(i, why)| format!("  polígono {}: {why}", i + 1))
                    .collect();
                if bad.len() > 20 {
                    lines.push(format!("  … y {} más", bad.len() - 20));
                }
                format!(
                    "{} de {} polígonos no son válidos (se pueden reparar con make-valid):\n{}",
                    bad.len(),
                    layer.features.len(),
                    lines.join("\n")
                )
            }
        }
        Cmd::MakeValid { input, output } => {
            let layer = hipso_core::geomops::read_polygons(&input)?;
            let (fixed, n) = hipso_core::geomops::make_valid(&layer)?;
            let out = out_path(output, &input, "valido", hipso_core::paths::vector_ext());
            hipso_core::geomops::write_polygons(&fixed, &out)?;
            format!("{n} de {} polígonos reparados -> {}", fixed.features.len(), out.display())
        }
        Cmd::Buffer {
            input,
            distance,
            make_valid,
            output,
        } => {
            use hipso_core::geomops;
            let mut layer = geomops::read_polygons(&input)?;
            if make_valid {
                layer = geomops::make_valid(&layer)?.0;
            }
            if let Some(m) = geomops::metric_of(&layer) {
                eprintln!("aviso: {}", m.note());
            }
            let r = geomops::buffer(&layer, distance)?;
            let out = out_path(output, &input, "buffer", hipso_core::paths::vector_ext());
            geomops::write_polygons(&r, &out)?;
            let empty = r.features.iter().filter(|f| f.geom.0.is_empty()).count();
            format!(
                "{} polígonos con buffer de {distance}{} -> {}",
                r.features.len() - empty,
                if empty > 0 { format!("; {empty} desaparecen y no se escriben") } else { String::new() },
                out.display()
            )
        }
        Cmd::Dissolve {
            input,
            field,
            make_valid,
            output,
        } => {
            use hipso_core::geomops;
            let mut layer = geomops::read_polygons(&input)?;
            if make_valid {
                layer = geomops::make_valid(&layer)?.0;
            }
            let n = layer.features.len();
            let r = geomops::dissolve(&layer, field.as_deref())?;
            let out = out_path(output, &input, "disuelto", hipso_core::paths::vector_ext());
            geomops::write_polygons(&r, &out)?;
            format!("{n} polígonos disueltos en {} -> {}", r.features.len(), out.display())
        }
        Cmd::Union {
            first,
            second,
            make_valid,
            output,
        } => {
            use hipso_core::geomops;
            let (mut a, mut b) = (geomops::read_polygons(&first)?, geomops::read_polygons(&second)?);
            if make_valid {
                a = geomops::make_valid(&a)?.0;
                b = geomops::make_valid(&b)?.0;
            }
            let warn = align_polygons(&first, &second, &mut b)?;
            let r = geomops::union(&a, &b)?;
            let out = out_path(output, &first, "union", hipso_core::paths::vector_ext());
            geomops::write_polygons(&r, &out)?;
            format!("{} piezas -> {}{warn}", r.features.len(), out.display())
        }
        Cmd::Intersect {
            first,
            second,
            make_valid,
            output,
        } => {
            use hipso_core::geomops;
            let (mut a, mut b) = (geomops::read_polygons(&first)?, geomops::read_polygons(&second)?);
            if make_valid {
                a = geomops::make_valid(&a)?.0;
                b = geomops::make_valid(&b)?.0;
            }
            let warn = align_polygons(&first, &second, &mut b)?;
            let r = geomops::intersect(&a, &b)?;
            let out = out_path(output, &first, "interseccion", hipso_core::paths::vector_ext());
            geomops::write_polygons(&r, &out)?;
            format!("{} piezas -> {}{warn}", r.features.len(), out.display())
        }
        Cmd::Difference { first, second, make_valid, output } => difference_layers(&first, &second, make_valid, output, false)?,
        Cmd::SymDifference { first, second, make_valid, output } => difference_layers(&first, &second, make_valid, output, true)?,
        Cmd::Centroids { input, output } => representative_layer(&input, output, false)?,
        Cmd::SurfacePoints { input, output } => representative_layer(&input, output, true)?,
        Cmd::SpatialJoin { first, second, relation, mode, prefix, output } => {
            use hipso_core::vecops;
            let (a, ka, prj) = vecops::read_layer(&first)?;
            let (mut b, kb, _) = vecops::read_layer(&second)?;
            let warn = align_data(&first, &second, &mut b)?;
            let mode = if mode == JoinArg::First { vecops::JoinMode::First } else { vecops::JoinMode::Summary };
            let r = vecops::spatial_join(&a, ka, &b, kb, relation.into(), mode, &prefix)?;
            let out = out_path(output, &first, "unido", &layer_ext(&first));
            hipso_core::vector::write_layer(&out, &r, ka, prj.as_deref())?;
            format!("{} elementos con los campos de la segunda capa -> {}{warn}", r.features.len(), out.display())
        }
        Cmd::SelectByLocation { first, second, relation, invert, output } => {
            use hipso_core::vecops;
            let (a, ka, prj) = vecops::read_layer(&first)?;
            let (mut b, kb, _) = vecops::read_layer(&second)?;
            let warn = align_data(&first, &second, &mut b)?;
            let hit: std::collections::HashSet<usize> = vecops::select_by_location(&a, ka, &b, kb, relation.into()).into_iter().collect();
            let keep: Vec<usize> = (0..a.features.len()).filter(|i| hit.contains(i) != invert).collect();
            let mut r = a.clone();
            r.features = keep.iter().map(|&i| a.features[i].clone()).collect();
            r.text = keep.iter().map(|&i| a.text[i].clone()).collect();
            r.num = keep.iter().map(|&i| a.num[i].clone()).collect();
            let out = out_path(output, &first, "extraido", &layer_ext(&first));
            hipso_core::vector::write_layer(&out, &r, ka, prj.as_deref())?;
            format!("{} de {} elementos -> {}{warn}", r.features.len(), a.features.len(), out.display())
        }
        Cmd::Explode { input, output } => {
            let (mut d, kind, prj) = hipso_core::vecops::read_layer(&input)?;
            let all: std::collections::HashSet<usize> = (0..d.features.len()).collect();
            let before = d.features.len();
            hipso_core::vecops::explode(&mut d, kind, &all);
            let out = out_path(output, &input, "partes", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &d, kind, prj.as_deref())?;
            format!("{before} elementos pasan a {} -> {}", d.features.len(), out.display())
        }
        Cmd::RandomPoints { input, count, per_feature, min_distance, seed, output } => {
            let (d, kind, prj, metric) = metric_layer(&input)?;
            let o = hipso_core::pointgen::RandomOptions { count, per_feature, min_distance, seed };
            let mut r = hipso_core::pointgen::random_points(&d, kind, &o)?;
            restore(&metric, &mut r)?;
            let out = out_path(output, &input, "aleatorios", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Point, prj.as_deref())?;
            format!("{} puntos -> {}", r.features.len(), out.display())
        }
        Cmd::KernelDensity { input, class, radius, cell, kernel, weight, output } => {
            use hipso_core::kde;
            let cloud = is_cloud_file(&input);
            let (d, kind, metric) = if cloud {
                (hipso_core::view::VectorData::default(), hipso_core::view::GeomKind::Point, None)
            } else {
                let (d, kind, _, metric) = metric_layer(&input)?;
                (d, kind, metric)
            };
            let w = match &weight {
                Some(name) => Some(
                    d.fields
                        .iter()
                        .position(|f| f.eq_ignore_ascii_case(name))
                        .ok_or_else(|| hipso_core::Error::Param(format!("la capa no tiene el campo «{name}»")))?,
                ),
                None => None,
            };
            let (pts, skipped) = if cloud {
                (kde::cloud_points(&input, class)?, 0)
            } else {
                kde::points_of(&d, kind, w)?
            };
            let radius = match radius {
                Some(r) => r,
                None => kde::auto_radius(&pts)?,
            };
            let opts = kde::KdeOptions {
                radius,
                cell: cell.unwrap_or(radius / 10.0),
                kernel: kde::Kernel::parse(&kernel)?,
                extent: None,
            };
            let g = kde::kernel_density(&pts, &opts)?;
            let out = out_path(output, &input, "densidad", "tif");
            paths::ensure_parent(&out)?;
            let epsg = match &metric {
                Some(m) => Some(m.to),
                None => hipso_core::crs::epsg_of(&input),
            };
            g.write_tiff(&out, epsg)?;
            let aviso = if skipped > 0 { format!("; {skipped} puntos sin coordenadas o peso válidos, fuera") } else { String::new() };
            format!(
                "densidad de {} puntos, radio {:.4} y celda {:.4}, {} x {} celdas{aviso} -> {}",
                pts.len(),
                radius,
                opts.cell,
                g.cols,
                g.rows,
                out.display()
            )
        }
        Cmd::Dbscan { input, class, eps, min_points, hulls, hull_ratio, output } => {
            let cloud = is_cloud_file(&input);
            let (kind, prj, r, groups) = if cloud {
                let (r, groups) = hipso_core::cluster::dbscan_cloud(&input, class, eps, min_points)?;
                let prj = hipso_core::las::Reader::open(&input).ok().and_then(|c| c.header.epsg).and_then(hipso_core::vector::prj_for_epsg);
                (hipso_core::view::GeomKind::Point, prj, r, groups)
            } else {
                let (d, kind, prj, metric) = metric_layer(&input)?;
                let (mut r, groups) = hipso_core::cluster::dbscan_layer(&d, kind, eps, min_points)?;
                restore(&metric, &mut r)?;
                (kind, prj, r, groups)
            };
            let noise = r
                .fields
                .iter()
                .position(|f| f.starts_with("cluster"))
                .map_or(0, |c| r.num.iter().filter(|row| row.get(c) == Some(&-1.0)).count());
            let out = out_path(output, &input, "dbscan", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, kind, prj.as_deref())?;
            let mut msg = format!("{groups} grupos y {noise} puntos de ruido en {} -> {}", r.features.len(), out.display());
            if hulls {
                let h = hipso_core::cluster::dbscan_hulls(&r, hull_ratio)?;
                let hp = out_path(None, &input, "dbscan_cascos", &layer_ext(&input));
                hipso_core::vector::write_layer(&hp, &h, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
                msg.push_str(&format!("; {} cascos -> {}", h.features.len(), hp.display()));
            }
            msg
        }
        Cmd::RegularPoints { input, spacing, spacing_y, centered, output } => {
            let (d, kind, prj, metric) = metric_layer(&input)?;
            let mut r = hipso_core::pointgen::regular_points(&d, kind, spacing, spacing_y.unwrap_or(spacing), centered)?;
            restore(&metric, &mut r)?;
            let out = out_path(output, &input, "regulares", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &r, hipso_core::view::GeomKind::Point, prj.as_deref())?;
            format!("{} puntos -> {}", r.features.len(), out.display())
        }
        Cmd::Drape { input, raster, offset, nearest, output } => {
            let out = out_path(output, &input, "3d", hipso_core::paths::vector_ext());
            let r = hipso_core::drape::drape(&input, &raster, offset, nearest, &out)?;
            let aviso = if r.without_value > 0 {
                format!("; {} sin valor (fuera del ráster o sobre celdas vacías)", r.without_value)
            } else {
                String::new()
            };
            format!("{} vértices con altura{aviso} -> {}", r.vertices - r.without_value, out.display())
        }
        Cmd::Solar {
            input,
            product,
            from,
            to,
            day_step,
            step_min,
            latitude,
            longitude,
            linke,
            clear,
            albedo,
            radius,
            directions,
            z_factor,
            output,
        } => {
            use hipso_core::solar::{SolarJob, SolarParams, SolarProduct};
            let product = match product {
                SolarArg::Total => SolarProduct::Total,
                SolarArg::Direct => SolarProduct::Direct,
                SolarArg::Diffuse => SolarProduct::Diffuse,
                SolarArg::Reflected => SolarProduct::Reflected,
                SolarArg::Hours => SolarProduct::Hours,
                SolarArg::HeatLoad => SolarProduct::HeatLoad,
            };
            let out = out_path(output, &input, product.tag(), "tif");
            let mut job = SolarJob::new(input, out, product);
            job.latitude = latitude;
            job.longitude = longitude;
            job.params = SolarParams {
                from_day: from,
                to_day: to,
                day_step,
                step_min,
                linke,
                clear,
                albedo,
                radius,
                directions,
                z_factor,
                ..SolarParams::default()
            };
            hipso_core::solar::run(&job)?
        }
        Cmd::WindExposure { input, direction, window, radius, z_factor, output } => {
            let out = out_path(output, &input, "viento", "tif");
            let job = hipso_core::wind::WindJob {
                input,
                output: out,
                params: hipso_core::wind::WindParams { direction, window, radius, z_factor },
            };
            hipso_core::wind::run(&job)?
        }
        Cmd::SolarRoofs {
            input,
            class,
            from,
            to,
            day_step,
            step_min,
            latitude,
            longitude,
            linke,
            clear,
            albedo,
            radius,
            neighbourhood,
            angle,
            distance,
            min_points,
            min_area,
            cell,
            min_kwh,
            efficiency,
            losses,
            output,
        } => {
            use hipso_core::roofs::{RoofJob, RoofParams};
            use hipso_core::solar::SolarParams;
            let out = out_path(output, &input, "tejados", hipso_core::paths::vector_ext());
            let job = RoofJob {
                input,
                output: out,
                latitude,
                longitude,
                sun: SolarParams {
                    from_day: from,
                    to_day: to,
                    day_step,
                    step_min,
                    linke,
                    clear,
                    albedo,
                    radius,
                    ..SolarParams::default()
                },
                roofs: RoofParams {
                    class,
                    radius: neighbourhood,
                    angle,
                    distance,
                    min_points,
                    min_area,
                    cell,
                    min_kwh,
                    efficiency,
                    losses,
                },
            };
            hipso_core::roofs::run(&job)?
        }
        Cmd::CellsToPoints { input, min, max, output } => {
            let out = out_path(output, &input, "puntos", hipso_core::paths::vector_ext());
            let n = hipso_core::cellvec::run(&input, &out, false, hipso_core::cellvec::CellFilter { min, max })?;
            format!("{n} puntos -> {}", out.display())
        }
        Cmd::CellsToPolygons { input, min, max, output } => {
            let out = out_path(output, &input, "celdas", hipso_core::paths::vector_ext());
            let n = hipso_core::cellvec::run(&input, &out, true, hipso_core::cellvec::CellFilter { min, max })?;
            format!("{n} polígonos -> {}", out.display())
        }
        Cmd::ConcaveHull { input, ratio, by, output } => {
            let (d, _kind, prj) = hipso_core::vecops::read_layer(&input)?;
            let h = hipso_core::concavehull::hull_layer(&d, ratio, by.as_deref())?;
            let out = out_path(output, &input, "casco", &layer_ext(&input));
            hipso_core::vector::write_layer(&out, &h, hipso_core::view::GeomKind::Polygon, prj.as_deref())?;
            format!("{} cascos -> {}", h.features.len(), out.display())
        }
        Cmd::Reclass {
            input,
            rules,
            rules_file,
            others,
            band,
            src_nodata,
            nodata,
            output,
            tiles,
        } => {
            use hipso_core::reclass::{Out, ReclassJob, Table};
            let text = match (rules, rules_file) {
                (Some(t), _) => t,
                (None, Some(f)) => std::fs::read_to_string(f)?,
                _ => String::new(),
            };
            let mut table = Table::parse(&text)?;
            if !table.explicit_else {
                table.otherwise = match others.trim().to_lowercase().as_str() {
                    "keep" | "igual" => Out::Keep,
                    "nodata" => Out::NoData,
                    v => Out::Value(v.replace(',', ".").parse::<f32>().map_err(|_| {
                        hipso_core::Error::Param(format!(
                            "--others: «{v}» no es keep, nodata ni un número"
                        ))
                    })?),
                };
            }
            let out = out_path(output, &input, "reclass", "tif");
            let mut job = ReclassJob::new(input, out, table);
            job.band = band;
            job.src_nodata = src_nodata;
            job.nodata = nodata;
            job.compression = tiles.compression();
            hipso_core::reclass::run(&job)?
        }
        Cmd::ClipRaster {
            input,
            mask,
            no_crop,
            invert,
            nodata,
            output,
            tiles,
        } => {
            use hipso_core::rastermask::{Mask, MaskJob, clip, regions_of};
            let ext = mask
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let m = if hipso_core::raster::is_raster_ext(&ext) {
                Mask::Raster(mask)
            } else {
                Mask::Regions(regions_of(&mask, hipso_core::crs::epsg_of(&input))?)
            };
            let out = out_path(output, &input, "recorte", "tif");
            let mut job = MaskJob::new(input, out, m);
            job.crop = !no_crop;
            job.invert = invert;
            job.nodata = nodata;
            job.compression = tiles.compression();
            clip(&job)?
        }
        Cmd::Sieve {
            input,
            threshold,
            eight,
            output,
        } => {
            use hipso_core::{grid::Grid, rasterops};
            let g = Grid::read(&input)?;
            let conn = if eight {
                rasterops::Connectivity::Eight
            } else {
                rasterops::Connectivity::Four
            };
            let r = rasterops::sieve(&g, threshold, conn);
            let changed = g.data.iter().zip(&r.data).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
            let out = out_path(output, &input, "sieve", "tif");
            paths::ensure_parent(&out)?;
            r.write_tiff(&out, Grid::read_epsg(&input))?;
            format!("{changed} celdas cambiadas -> {}", out.display())
        }
        Cmd::Proximity {
            input,
            values,
            max_distance,
            cells,
            output,
        } => {
            use hipso_core::{grid::Grid, rasterops};
            let g = Grid::read(&input)?;
            let targets = if values.is_empty() {
                rasterops::Targets::NonZero
            } else {
                rasterops::Targets::Values(values)
            };
            let r = rasterops::proximity(&g, &targets, max_distance, cells)?;
            let out = out_path(output, &input, "proximity", "tif");
            paths::ensure_parent(&out)?;
            r.write_tiff(&out, Grid::read_epsg(&input))?;
            format!("distancias -> {}", out.display())
        }
        Cmd::FillNodata {
            input,
            max_distance,
            smoothing,
            output,
        } => {
            use hipso_core::{grid::Grid, rasterops};
            let g = Grid::read(&input)?;
            let r = rasterops::fill_nodata(&g, max_distance, smoothing);
            let empty = |g: &Grid| g.data.iter().filter(|v| v.is_nan()).count();
            let (before, after) = (empty(&g), empty(&r));
            let out = out_path(output, &input, "relleno", "tif");
            paths::ensure_parent(&out)?;
            r.write_tiff(&out, Grid::read_epsg(&input))?;
            format!(
                "{} celdas rellenadas, {after} siguen vacías -> {}",
                before - after,
                out.display()
            )
        }
        Cmd::Dedup {
            inputs,
            output,
            all_copies,
            also,
        } => {
            use hipso_core::cloudtools::remove_duplicates;
            let f = dup_fields(&also)?;
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let out = out_path(output.clone(), input, "sin_duplicados", &ext_of(input));
                let (read, removed) = remove_duplicates(input, &out, f, all_copies)?;
                lines.push(format!(
                    "{read} puntos leídos, {removed} duplicados quitados: {}",
                    out.display()
                ));
            }
            lines.join("\n")
        }
        Cmd::ApplyEdits {
            inputs,
            edits,
            output,
        } => {
            let list = hipso_core::edit::file::read(&edits)?;
            if !list.iter().any(|e| e.enabled) {
                return Err(hipso_core::Error::Param(format!(
                    "{} no tiene ninguna edición activa",
                    edits.display()
                )));
            }
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let out = out_path(output.clone(), input, "editada", &ext_of(input));
                let r = hipso_core::edit::save(input, &out, &list)?;
                lines.push(hipso_core::edit::report_text(&r, &out));
            }
            lines.join("\n")
        }
        Cmd::PropagateClass {
            inputs,
            reference,
            radius,
            classes,
            flat,
            output,
        } => {
            use hipso_core::propagate::{PropagateParams, propagate_class, report_text};
            let params = PropagateParams {
                radius,
                classes: classes.as_deref().map_or_else(
                    || Ok(hipso_core::classes::ClassSet::all()),
                    |c| hipso_core::filter::ClassSel::parse(c).map(|s| s.set),
                )?,
                flat,
            };
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let out = out_path(output.clone(), input, "propagada", &ext_of(input));
                let r = propagate_class(&reference, input, &out, &params)?;
                lines.push(report_text(&r, &out));
            }
            lines.join("\n")
        }
        Cmd::MergeClouds {
            inputs,
            output,
            dups,
            also,
        } => {
            use hipso_core::merge::{DupAction, merge};
            let first = inputs.first().cloned().unwrap_or_default();
            let out = out_path(output, &first, "unida", &ext_of(&first));
            let action = match dups {
                DupsArg::Keep => DupAction::Keep,
                DupsArg::Mark => DupAction::Mark,
                DupsArg::Delete => DupAction::Delete,
            };
            let r = merge(&inputs, &out, action, dup_fields(&also)?)?;
            let mut text = format!("{} nubes unidas, {} puntos", inputs.len(), r.points);
            match action {
                DupAction::Keep => {}
                DupAction::Mark => text += &format!(", {} duplicados marcados", r.duplicates),
                DupAction::Delete => text += &format!(", {} duplicados quitados", r.duplicates),
            }
            for n in &r.notes {
                text += &format!("\n  aviso: {n}");
            }
            format!("{text}: {}", out.display())
        }
        Cmd::Compare {
            input,
            reference,
            output,
            distance,
            neighbors,
        } => {
            use hipso_core::cloudtools::{CompareParams, compare_clouds, compare_text};
            let out = out_path(output, &input, "cambios", &ext_of(&input));
            let rep = compare_clouds(
                &reference,
                &input,
                &out,
                &CompareParams {
                    min_dist: distance,
                    min_neighbors: neighbors,
                },
            )?;
            compare_text(&rep, &out)
        }
        Cmd::Fit {
            input,
            reference,
            pairs,
            scale,
            output,
            thin,
            max_xy,
            max_z,
            iterations,
            stop,
            shift_only,
            plane,
            trim,
        } => {
            use hipso_core::cloudtools::{FitParams, fit_cloud, fit_text};
            let out = out_path(output, &input, "ajustada", &ext_of(&input));
            let rep = fit_cloud(
                &reference,
                &input,
                &out,
                &FitParams {
                    thin,
                    max_xy,
                    max_z,
                    max_iter: iterations,
                    stop_dist: stop,
                    shift_only,
                    plane,
                    trim,
                    pairs,
                    scale,
                },
            )?;
            fit_text(&rep, &out)
        }
        Cmd::Swath {
            inputs,
            output,
            cell,
            returns,
            by_cloud,
            gps_gap,
        } => {
            use hipso_core::cloudtools::{SwathBy, SwathReturns, swath_separation_by, swath_text};
            let returns = match returns.as_str() {
                "all" => SwathReturns::All,
                "last" => SwathReturns::Last,
                "single" => SwathReturns::Single,
                o => {
                    return Err(hipso_core::Error::Param(format!(
                        "'{o}': usa all, last o single"
                    )));
                }
            };
            let first = inputs.first().cloned().unwrap_or_default();
            let out = out_path(output, &first, "pasadas", "tif");
            let by = match (gps_gap, by_cloud) {
                (Some(g), _) => SwathBy::GpsGap(g),
                (None, true) => SwathBy::Cloud,
                (None, false) => SwathBy::SourceId,
            };
            let rep = swath_separation_by(&inputs, &out, cell, returns, by)?;
            swath_text(&rep, &out)
        }
        Cmd::TlsClassify {
            inputs,
            output,
            voxel,
            ground_only,
            keep_ground,
        } => {
            use hipso_core::tls::classify::{TlsClassifyJob, run};
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let ext = input
                    .extension()
                    .map_or("laz".to_string(), |e| e.to_string_lossy().into_owned());
                let job = TlsClassifyJob {
                    input: input.clone(),
                    output: out_path(output.clone(), input, "clases", &ext),
                    voxel,
                    ground_only,
                    keep_ground,
                    tile_points: hipso_core::tls::classify::TILE_POINTS,
                };
                lines.push(run(&job)?);
            }
            lines.join("\n")
        }
        Cmd::TlsTrees {
            inputs,
            output,
            layer,
            voxel,
            stripe_low,
            stripe_high,
            no_small,
            tile,
            buffer,
        } => {
            use hipso_core::tls::trees::{TlsTreesJob, TreesParams, run};
            let output = single_output(output, inputs.len())?;
            let layer = single_output(layer, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let ext = input
                    .extension()
                    .map_or("laz".to_string(), |e| e.to_string_lossy().into_owned());
                let job = TlsTreesJob {
                    input: input.clone(),
                    output: out_path(output.clone(), input, "arboles", &ext),
                    layer: out_path(layer.clone(), input, "arboles", hipso_core::paths::vector_ext()),
                    params: TreesParams {
                        voxel,
                        stripe_low,
                        stripe_high,
                        no_small,
                        tile,
                        buffer,
                        ..TreesParams::default()
                    },
                };
                lines.push(run(&job)?);
            }
            lines.join("\n")
        }
        Cmd::TlsVolume {
            inputs,
            output,
            csv,
            base_height,
            top_diameter,
            log_length,
            thick_diameter,
            fork_height,
            stool_distance,
            single,
            axes,
            model_cloud,
            stem_classes,
        } => {
            use hipso_core::tls::volume::{VolumeJob, VolumeParams, run};
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let job = VolumeJob {
                    input: input.clone(),
                    output: out_path(output.clone(), input, "volumen", hipso_core::paths::vector_ext()),
                    params: VolumeParams {
                        base_height,
                        top_diameter,
                        log_length,
                        thick_diameter,
                        fork_height,
                        stool_distance,
                        ..VolumeParams::default()
                    },
                    formats: paths::Formats { vector: true, csv },
                    axes,
                    model_cloud,
                    stem_classes,
                    single,
                };
                lines.push(run(&job)?);
            }
            lines.join("\n")
        }
        Cmd::StemVolume {
            inputs,
            output,
            csv,
            normalized,
            base_height,
            top_diameter,
            log_length,
            voxel,
            stripe_low,
            stripe_high,
            max_diameter,
            tree_clouds,
            tree_ids,
            crowns,
            crown_voxel,
            crown_reach,
            stem_classes,
            assign_dist,
            stool_dist,
            fork_height,
            max_gap,
            lost_top_share,
        } => {
            use hipso_core::tls_old::{TlsJob, TlsParams, run};
            let output = single_output(output, inputs.len())?;
            let mut lines = Vec::new();
            for input in &inputs {
                let job = TlsJob {
                    input: input.clone(),
                    output: out_path(output.clone(), input, "volumen", hipso_core::paths::vector_ext()),
                    params: TlsParams {
                        voxel,
                        normalized,
                        base_height,
                        top_diam: top_diameter,
                        log_len: log_length,
                        stripe: (stripe_low, stripe_high),
                        max_diam: max_diameter,
                        assign_dist,
                        stool_dist,
                        fork_height,
                        max_gap,
                        lost_top_share,
                        crowns,
                        crown_voxel,
                        crown_reach,
                        ..TlsParams::default()
                    },
                    formats: paths::Formats { vector: true, csv },
                    tree_clouds,
                    stem_classes,
                    tree_ids,
                };
                lines.push(run(&job)?);
            }
            lines.join(
                "
",
            )
        }
        Cmd::Render {
            inputs,
            output,
            view,
            color,
            size,
            max_points,
            point_size,
            yaw,
            pitch,
            profile,
            shade,
            contours,
            class,
        } => {
            use hipso_core::filter::ClassSel;
            use hipso_core::view::{self, ColorBy, Orbit, Plan, ProfileBox, Style};
            let (w, h) = size
                .split_once('x')
                .and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?)))
                .filter(|(w, h)| *w > 0 && *h > 0 && w * h <= 1 << 28)
                .ok_or_else(|| {
                    hipso_core::Error::Param(format!("--size necesita ANCHOxALTO, no '{size}'"))
                })?;
            let mut store = view::load(&inputs, max_points)?;
            let mut st = Style::fit(&store);
            st.color_by = match color {
                ColorArg::Elevation => ColorBy::Elevation,
                ColorArg::Earth => ColorBy::ElevationEarth,
                ColorArg::Viridis => ColorBy::ElevationViridis,
                ColorArg::Class => ColorBy::Class,
                ColorArg::Intensity => ColorBy::Intensity,
                ColorArg::Return => ColorBy::Return,
                ColorArg::Source => ColorBy::Source,
                ColorArg::File => ColorBy::File,
                ColorArg::Rgb => ColorBy::Rgb,
                ColorArg::Tree => ColorBy::Tree,
                ColorArg::Hag => ColorBy::HeightAboveGround,
                ColorArg::ScanAngle => ColorBy::ScanAngle,
                ColorArg::ClassIntensity => ColorBy::ClassIntensity,
                ColorArg::ElevationIntensity => ColorBy::ElevationIntensity,
            };
            if st.color_by == ColorBy::HeightAboveGround {
                if !store.compute_hag(1.0) {
                    return Err(hipso_core::Error::Param(
                        "--color hag necesita puntos de suelo clasificados (clase 2) en la nube"
                            .into(),
                    ));
                }
                st.hag_max = store.hag_range();
            }
            st.point_size = point_size;
            let mask_of =
                |c: &str| -> Result<hipso_core::classes::ClassSet> { Ok(ClassSel::parse(c)?.set) };
            if let Some(c) = &class {
                st.classes = mask_of(c)?;
            }
            let img = match view {
                ViewArg::Plan => {
                    let v = Plan::fit(store.bounds, w, h);
                    let mut img = view::render_plan(&store, &v, w, h, &st);
                    if shade.is_some() || contours.is_some() {
                        let mask = match &shade {
                            Some(c) if !c.is_empty() => mask_of(c)?,
                            _ => hipso_core::classes::ClassSet::all(),
                        };
                        let g = view::surface(&store, mask, 1024)?;
                        if shade.is_some() {
                            let sh = view::shade(&g, &st, 315.0, 45.0, true);
                            let mut base = view::Image::filled(w, h, st.background);
                            view::paint_surface(&mut base, &g, &sh, &v);
                            img = base;
                        }
                        if let Some(iv) = contours {
                            view::paint_contours(
                                &mut img,
                                &view::contours(&g, iv),
                                &v,
                                [250, 250, 250],
                            );
                        }
                    }
                    img
                }
                ViewArg::Three => {
                    let mut o = Orbit::fit(store.bounds);
                    o.yaw = yaw.to_radians();
                    o.pitch = pitch.to_radians();
                    view::render_3d(&store, &o, w, h, &st)
                }
                ViewArg::Profile => {
                    let b = &store.bounds;
                    let bx = match &profile {
                        Some(p) => {
                            let v = numbers(p, 5, "--profile")?;
                            ProfileBox {
                                a: [v[0], v[1]],
                                b: [v[2], v[3]],
                                width: v[4],
                            }
                        }
                        None => ProfileBox {
                            a: [b[0], (b[1] + b[4]) / 2.0],
                            b: [b[3], (b[1] + b[4]) / 2.0],
                            width: ((b[4] - b[1]) / 20.0).max(1.0),
                        },
                    };
                    view::render_profile(&store, &bx, w, h, &st, None).0
                }
            };
            let first = inputs.first().cloned().unwrap_or_default();
            let out = output.unwrap_or_else(|| paths::product(&first, "vista", "png"));
            img.write_png(&out)?;
            format!(
                "{} de {} puntos (1 de cada {}), {}x{} px: {}",
                store.len(),
                store.total,
                store.stride,
                w,
                h,
                out.display()
            )
        }
        Cmd::Export {
            inputs,
            output,
            normalize,
            dtm,
            items,
            delimiter,
            header,
            decimals,
            class,
            returns,
            zmin,
            zmax,
            decimate,
        } => {
            use hipso_core::export::{self, AsciiJob, Item};
            use hipso_core::filter::{ClassSel, Filter, ReturnSel};
            let filter = Filter {
                classes: class
                    .as_deref()
                    .map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                returns: returns
                    .as_deref()
                    .map_or(Ok(ReturnSel::all()), ReturnSel::parse)?,
                zmin,
                zmax,
                decimate,
                skip_noise: false,
            };
            check_dtms(&dtm, inputs.len())?;
            let index = paths::NameIndex::new(&dtm);
            let dtms = if normalize {
                inputs
                    .iter()
                    .map(|p| dtm_among(&dtm, &index, p))
                    .collect::<Result<Vec<_>>>()?
            } else {
                Vec::new()
            };
            let ext = output
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "shp" || ext == "las" || ext == "laz" || ext == "splat" {
                let mut total = export::Exported::default();
                export::begin_for(&inputs);
                for (k, i) in inputs.iter().enumerate() {
                    let out = if inputs.len() > 1 {
                        output.with_file_name(format!("{}_{}.{ext}", paths::stem(&output), k + 1))
                    } else {
                        output.clone()
                    };
                    let d = dtms.get(k).map(PathBuf::as_path);
                    total.add(&match ext.as_str() {
                        "shp" => export::shapefile_points(i, &out, &filter, d)?,
                        "splat" => export::splat_scene(i, &out, &filter, d)?,
                        _ => export::cloud(i, &out, &filter, d)?,
                    });
                }
                total.text(&output.display().to_string())
            } else {
                let items = items
                    .iter()
                    .map(|t| match t.to_ascii_lowercase().as_str() {
                        "x" => Ok(Item::X),
                        "y" => Ok(Item::Y),
                        "z" => Ok(Item::Z),
                        "intensity" | "i" => Ok(Item::Intensity),
                        "return" | "r" => Ok(Item::ReturnNumber),
                        "returns" | "n" => Ok(Item::Returns),
                        "class" | "c" => Ok(Item::Class),
                        "source" | "s" => Ok(Item::SourceId),
                        "red" => Ok(Item::Red),
                        "green" | "g" => Ok(Item::Green),
                        "blue" | "b" => Ok(Item::Blue),
                        o => Err(hipso_core::Error::Param(format!("dato desconocido '{o}'"))),
                    })
                    .collect::<Result<Vec<_>>>()?;
                let delimiter = match delimiter.as_str() {
                    "tab" => '\t',
                    "space" => ' ',
                    d => d.chars().next().unwrap_or(','),
                };
                let (files, n) = export::ascii(&AsciiJob {
                    inputs,
                    output,
                    items,
                    delimiter,
                    header,
                    filter,
                    decimals,
                    dtms,
                })?;
                n.text(&format!(
                    "{} archivo(s): {}",
                    files.len(),
                    files
                        .first()
                        .map_or(String::new(), |f| f.display().to_string())
                ))
            }
        }
        Cmd::Metrics {
            inputs,
            dtm,
            output,
            cell,
            heightbreak,
            minht,
            neighbors,
            min_points,
            memory_mb,
            intensity,
            mut groups,
            class,
            returns,
            zmin,
            zmax,
            same,
            format,
            raster,
        } => {
            use hipso_core::filter::{ClassSel, Filter, ReturnSel};
            let mut heightbreak = heightbreak;
            let mut minht = minht;
            let mut heights = same.heights();
            let mut filter = Filter {
                classes: class.as_deref().map_or(Ok(ClassSel::all()), ClassSel::parse)?,
                returns: returns.as_deref().map_or(Ok(ReturnSel::all()), ReturnSel::parse)?,
                zmin,
                zmax,
                decimate: 1,
                skip_noise: !same.keep_noise,
            };
            if let Some(r) = same.recipe()? {
                filter = r.filter()?;
                heights = r.heights;
                heightbreak = r.heightbreak;
                minht = r.min_height;
                groups.follow(&r);
            }
            let output = single_output(output, inputs.len())?;
            check_dtms(&dtm, inputs.len())?;
            // un ráster de métricas lleva siempre la extensión .tif
            let is_tif = |p: &Path| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
            };
            let raster = raster || output.as_deref().is_some_and(is_tif);
            // sin --format el ráster va solo; con él, junto a los formatos que pida
            let only_raster = raster && format.is_none();
            let output = match output {
                Some(o) if only_raster && !is_tif(&o) => Some(paths::swap_ext(&o, "tif")),
                Some(o) if !only_raster && is_tif(&o) => Some(paths::swap_ext(&o, paths::vector_ext())),
                o => o,
            };
            let formats = formats_of(format, output.as_deref().unwrap_or(Path::new("x.shp")));
            let tag = format!("metricas_{}m", paths::num(cell));
            let ext = if only_raster { "tif" } else { "shp" };
            let out_for = |p: &Path| out_path(output.clone(), p, &tag, ext);
            let index = paths::NameIndex::new(&dtm);
            let dtm_of = |p: &Path| dtm_among(&dtm, &index, p);
            let base = jobs::MetricsJob {
                input: PathBuf::new(),
                dtm: PathBuf::new(),
                output: PathBuf::new(),
                formats,
                raster,
                params: MetricParams {
                    cell,
                    heightbreak,
                    min_height: minht.unwrap_or(f64::NEG_INFINITY),
                    min_points,
                    memory: memory_mb.saturating_mul(1 << 20),
                    strata: groups.strata_limits.clone(),
                    int_strata: groups.int_strata_limits.clone(),
                    structure: groups.structure_params(),
                    voxel: groups.voxel_params(),
                    trees: groups.trees.clone(),
                    filter,
                    heights,
                },
                intensity,
                strata: groups.strata,
            };
            hipso_core::sheets::metrics_each(&inputs, &base, &out_for, &dtm_of, neighbors)?
        }
    };
    println!("{summary}");
    eprintln!("terminado en {:.2} s", t.elapsed().as_secs_f64());
    Ok(())
}

/// Sustituye cada `--recipe ARCHIVO` por los argumentos que guarda el archivo (véase
/// `rules::recipe_args`).
fn expand_recipes(args: Vec<String>) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(args.len());
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        // los argumentos que no caben en la línea de órdenes llegan en un archivo, uno por línea
        if a == hipso_core::model::ARGS_FILE {
            let p = it
                .next()
                .ok_or_else(|| Error::Param("--args-file necesita un archivo".into()))?;
            let text = std::fs::read_to_string(&p)
                .map_err(|e| Error::Param(format!("no se leen los argumentos de '{p}': {e}")))?;
            out.extend(expand_recipes(text.lines().map(str::to_string).collect())?);
            continue;
        }
        let path = if a == "--recipe" {
            Some(
                it.next()
                    .ok_or_else(|| Error::Param("--recipe necesita un archivo".into()))?,
            )
        } else {
            a.strip_prefix("--recipe=").map(str::to_string)
        };
        match path {
            Some(p) => {
                let text = std::fs::read_to_string(&p)
                    .map_err(|e| Error::Param(format!("no se lee la receta '{p}': {e}")))?;
                out.extend(hipso_core::rules::recipe_args(&text)?);
            }
            None => out.push(a),
        }
    }
    Ok(out)
}

/// Antes de ejecutar una orden: la salida dada no puede ser uno de los archivos que lee, y no
/// sobrescribe un archivo que ya exista salvo con `--force`.
fn check_output(command: &clap::Command, matches: &clap::ArgMatches, force: bool, append: bool) -> Result<()> {
    let Some((name, given)) = matches.subcommand() else {
        return Ok(());
    };
    let Some(sub) = command.find_subcommand(name) else {
        return Ok(());
    };
    let (mut output, mut inputs) = (None, Vec::new());
    for a in sub.get_arguments() {
        let id = a.get_id().as_str();
        let named = name == "calc" && id == "inputs";
        let path = a.get_value_parser().type_id() == std::any::TypeId::of::<PathBuf>();
        if (!path && !named) || id == "results_dir" || id == "dir" {
            continue;
        }
        for v in given.get_raw(id).into_iter().flatten() {
            if id == "output" {
                output = Some(PathBuf::from(v));
            } else if named {
                let text = v.to_string_lossy();
                inputs.push(PathBuf::from(text.split_once('=').map_or(&*text, |p| p.1)));
            } else {
                inputs.push(PathBuf::from(v));
            }
        }
    }
    let Some(output) = output else {
        return Ok(());
    };
    paths::guard_output(&inputs, &output)?;
    // en un GeoPackage lo que se escribe es una tabla: lo que no puede pisarse sin pedirlo es esa
    // tabla, y el resto del archivo no se toca nunca
    let into_gpkg = paths::gpkg_table(&output).is_some() || (append && paths::is_gpkg(&output));
    if into_gpkg {
        let (file, table) = hipso_core::gpkg::target(&output);
        if file.is_file() && !force && hipso_core::gpkg::table_names(&file)?.iter().any(|t| t.eq_ignore_ascii_case(&table)) {
            return Err(Error::Param(format!(
                "«{}» ya tiene la tabla «{table}»: elige otro nombre o añade --force para sustituirla",
                file.display()
            )));
        }
    } else if output.is_file() && !force {
        let hint = if paths::is_gpkg(&output) { ", añade --append para escribir en él otra tabla," } else { "" };
        return Err(Error::Param(format!(
            "la salida «{}» ya existe: elige otro nombre{hint} o añade --force para sobrescribirla",
            output.display()
        )));
    }
    paths::announce(&output);
    Ok(())
}

fn main() -> ExitCode {
    // El análisis y `run` retienen los argumentos de todas las órdenes; las compilaciones de
    // depuración necesitan más pila que el hilo principal.
    let result = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let args = match expand_recipes(std::env::args().collect()) {
                Ok(args) => args,
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(2);
                }
            };
            let command = Cli::command();
            let matches = command.clone().get_matches_from(args);
            let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
            paths::set_shapefile_default(cli.shapefile);
            check_output(&command, &matches, cli.force, cli.append)?;
            paths::set_output_dir(cli.results_dir);
            run(cli.cmd)
        })
        .map_err(hipso_core::Error::Io)
        .and_then(|h| {
            h.join()
                .unwrap_or_else(|_| Err(hipso_core::Error::Format("error interno".into())))
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod recipe_tests {
    use super::*;
    use hipso_core::recipe;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        steps: StepArgs,
    }

    /// Lo que escribe la ventana de clasificación como receta lo lee la línea de comandos como la
    /// misma clasificación, para todos los métodos de suelo y de ruido.
    #[test]
    fn a_written_recipe_gives_the_command_line_the_same_steps() -> Result<()> {
        let texts = [
            "--overlap --overlap-cell 4 --ground kraus --iterations 7 --g -3 --noise sor --sor-k 8 --sor-m 2.5 --tile 300 --buffer 20 --threads 2",
            "--ground mcc --mcc-spacing 2 --mcc-threshold 0.4 --noise isolated --noise-step 3 --isolated 4",
            "--ground csf --csf-resolution 1 --csf-rigidness 2 --csf-threshold 0.3",
            "--ground pmf --pmf-window 30 --pmf-slope 0.5",
            "--ground smrf --smrf-cell 0.5 --smrf-slope 0.3 --smrf-threshold 0.4 --smrf-scalar 1.5",
            "--ground axelsson --axelsson-seed-cell 30 --axelsson-angle 10 --axelsson-dist 1 --axelsson-flat 0.2 --buildings --building-offset 2.5 --building-window 40 --building-area 30",
            "--ground classes --noise elm --elm-cell 12 --elm-threshold 2.5 --vegetation --wires --poles --rule from=1;height=..0.5;to=3 --rule angle=25;to=12",
        ];
        for text in texts {
            let loaded = recipe::parse(text)?;
            let written = recipe::write(&loaded.recipe);
            let mut args = vec!["hipso".to_string()];
            args.extend(hipso_core::rules::recipe_args(&written)?);
            let probe = Probe::try_parse_from(args).map_err(|e| Error::Param(e.to_string()))?;
            assert_eq!(probe.steps.steps(), loaded.recipe.steps, "{text}");
            assert_eq!(probe.steps.tile, loaded.recipe.tiling.size, "{text}");
            assert_eq!(probe.steps.threads, loaded.recipe.tiling.threads, "{text}");
        }
        Ok(())
    }
}

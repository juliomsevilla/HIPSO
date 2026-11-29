//! Radiación solar sobre un MDT o un modelo de superficie: la energía que recibe cada celda en un
//! periodo (kWh/m²), en cielo despejado, con la sombra del propio relieve y de lo que lo rodea.
//!
//! Se compone de tres partes, todas a partir de los métodos publicados:
//!
//! - **Posición del Sol**: el algoritmo del Almanaque Astronómico en la forma de Michalsky (1988),
//!   con una exactitud de centésimas de grado entre 1950 y 2050.
//! - **Cielo despejado**: el modelo de la Atlas Europeo de Radiación Solar (ESRA) en la formulación
//!   de Rigollier et al. (2000): irradiancia directa normal con la masa de aire de Kasten y Young
//!   (1989), el espesor óptico de Rayleigh de Kasten (1996) y la turbidez de Linke; difusa
//!   horizontal con su función de transmisión y de altura solar. La presión baja con la altura de
//!   la celda (escala de 8434,5 m).
//! - **Geometría**: el coseno del ángulo de incidencia con la normal de Horn (1981), el horizonte
//!   de cada celda en `directions` direcciones (la mayor pendiente hacia lo que la rodea, como en
//!   [`crate::terrain::horizon`] pero con los rayos más espaciados al alejarse) y el factor de
//!   visión del cielo que sale de esos mismos horizontes.
//!
//! La directa de un instante se suma si el Sol está por encima del horizonte de la celda en su
//! azimut y de cara a la celda; la difusa es isótropa (la irradiancia difusa horizontal por el
//! factor de visión del cielo, que ya incluye la inclinación de la propia celda al salir del MDT);
//! la reflejada, opcional, es el albedo por la irradiancia global horizontal y la fracción de
//! suelo que ve una superficie inclinada, `(1 − cos β) / 2`, sin interreflexiones. Es el modelo
//! de cielo despejado: `clear` lo escala de forma uniforme para una nubosidad media, y no hay
//! datos de tiempo atmosférico reales. Con un modelo así el error es del orden del 5–10 % del
//! total anual de una celda al aire libre.
//!
//! El coste por celda crece con las posiciones del Sol (días muestreados × pasos del día) y con
//! los rayos del horizonte; el ráster se trabaja por franjas con el margen del radio, como los
//! productos de horizonte del terreno. Escrito a partir de los métodos publicados.

use std::path::PathBuf;

use rayon::prelude::*;

use crate::grid::Grid;
use crate::terrain::{Edges, gradient, window};
use crate::{Error, Result};

/// Constante solar de la formulación ESRA, W/m².
const SOLAR_CONSTANT: f64 = 1367.0;
/// Altura de escala de la atmósfera para la presión, m.
const SCALE_HEIGHT: f64 = 8434.5;
/// Nodos de la tabla de alturas de la directa: de 0 a `(NZ − 1) · DZ` metros.
const NZ: usize = 21;
const DZ: f64 = 250.0;
/// Pendiente de horizonte de un rayo sin ninguna celda: ningún obstáculo.
const NO_HORIZON: f32 = -1.0e6;
/// Día juliano de las 0 h UT del 1 de enero de 2001 (un año de 365 días, sin bisiesto).
const JD_2001: f64 = 2_451_910.5;

/// Qué calcula [`run`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolarProduct {
    /// Irradiación total (directa + difusa + reflejada), kWh/m².
    Total,
    /// Solo la directa, kWh/m².
    Direct,
    /// Solo la difusa, kWh/m².
    Diffuse,
    /// Solo la reflejada por el entorno, kWh/m².
    Reflected,
    /// Horas de sol directo en el periodo.
    Hours,
    /// Índice de carga de calor de McCune y Keon (2002): de 0 a 1, para cada celda por su
    /// latitud, pendiente y orientación (sin sombras).
    HeatLoad,
}

impl SolarProduct {
    pub const ALL: [SolarProduct; 6] = [
        SolarProduct::Total,
        SolarProduct::Direct,
        SolarProduct::Diffuse,
        SolarProduct::Reflected,
        SolarProduct::Hours,
        SolarProduct::HeatLoad,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SolarProduct::Total => "Irradiación total",
            SolarProduct::Direct => "Irradiación directa",
            SolarProduct::Diffuse => "Irradiación difusa",
            SolarProduct::Reflected => "Irradiación reflejada",
            SolarProduct::Hours => "Horas de sol",
            SolarProduct::HeatLoad => "Índice de carga de calor",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            SolarProduct::Total => "solar",
            SolarProduct::Direct => "solar_directa",
            SolarProduct::Diffuse => "solar_difusa",
            SolarProduct::Reflected => "solar_reflejada",
            SolarProduct::Hours => "horas_sol",
            SolarProduct::HeatLoad => "carga_calor",
        }
    }
}

/// Los parámetros del modelo, con la latitud y la longitud ya resueltas.
#[derive(Clone, Debug)]
pub struct SolarParams {
    /// Latitud del sitio, grados (positiva al norte).
    pub latitude: f64,
    /// Longitud del sitio, grados (positiva al este).
    pub longitude: f64,
    /// Primer día del periodo, del 1 al 365 (el 1 de enero es el 1).
    pub from_day: u32,
    /// Último día del periodo; si es menor que el primero, el periodo cruza el fin de año.
    pub to_day: u32,
    /// Cada cuántos días se calcula un día (el resto del intervalo lo representa).
    pub day_step: u32,
    /// Minutos entre dos instantes del día.
    pub step_min: u32,
    /// Turbidez de Linke para masa de aire 2 (de 1 a 10; 3 es un cielo limpio de zona templada).
    pub linke: f64,
    /// Factor de cielo despejado medio, de 0 a 1, que multiplica la irradiancia.
    pub clear: f64,
    /// Albedo del entorno, de 0 a 1 (0,2 es un suelo medio).
    pub albedo: f64,
    /// Direcciones del horizonte (de 8 a 180).
    pub directions: usize,
    /// Hasta dónde se busca la sombra, unidades del mapa.
    pub radius: f64,
    /// Multiplica las alturas cuando no están en metros (1 para metros).
    pub z_factor: f64,
}

impl Default for SolarParams {
    fn default() -> Self {
        Self {
            latitude: 40.0,
            longitude: 0.0,
            from_day: 1,
            to_day: 365,
            day_step: 10,
            step_min: 30,
            linke: 3.0,
            clear: 1.0,
            albedo: 0.2,
            directions: 36,
            radius: 1000.0,
            z_factor: 1.0,
        }
    }
}

impl SolarParams {
    fn check(&self, cell: f64) -> Result<()> {
        let bad = |m: &str| Err(Error::Param(m.into()));
        if !(cell > 1e-3) {
            return bad(
                "la celda mide menos de 1 mm: el ráster parece estar en grados; reproyéctalo a un sistema métrico (UTM)",
            );
        }
        if !(-90.0..=90.0).contains(&self.latitude) || !(-360.0..=360.0).contains(&self.longitude) {
            return bad("la latitud va de -90 a 90 y la longitud de -180 a 180");
        }
        if !(1..=365).contains(&self.from_day) || !(1..=365).contains(&self.to_day) {
            return bad("los días del periodo van del 1 al 365");
        }
        if !(1..=366).contains(&self.day_step) {
            return bad("el intervalo entre días calculados va de 1 a 366");
        }
        if !(1..=240).contains(&self.step_min) {
            return bad("el paso del día va de 1 a 240 minutos");
        }
        if !(1.0..=10.0).contains(&self.linke) {
            return bad("la turbidez de Linke va de 1 a 10");
        }
        if !(0.0..=1.0).contains(&self.clear) || !(0.0..=1.0).contains(&self.albedo) {
            return bad("el cielo despejado y el albedo van de 0 a 1");
        }
        if !(8..=180).contains(&self.directions) {
            return bad("las direcciones del horizonte van de 8 a 180");
        }
        if !(self.radius >= 2.0 * cell) {
            return bad("el radio de la sombra debe ser al menos dos celdas");
        }
        if !(self.z_factor > 0.0) {
            return bad("el factor Z debe ser positivo");
        }
        Ok(())
    }

    /// Días del periodo.
    fn days(&self) -> u32 {
        (self.to_day + 365 - self.from_day) % 365 + 1
    }
}

/// La posición del Sol en un instante.
#[derive(Clone, Copy, Debug)]
pub struct SunPosition {
    /// Azimut, grados en el sentido de las agujas del reloj desde el norte.
    pub azimuth: f64,
    /// Altura geométrica sobre el horizonte, grados (sin refracción).
    pub elevation: f64,
    /// Distancia Tierra-Sol, unidades astronómicas.
    pub distance: f64,
}

/// La posición del Sol en el día juliano `jd` (UT) visto desde `latitude` y `longitude` (grados,
/// este positivo). Algoritmo del Almanaque Astronómico, Michalsky (1988).
pub fn sun_position(jd: f64, latitude: f64, longitude: f64) -> SunPosition {
    let n = jd - 2_451_545.0;
    // longitud media y anomalía media del Sol, grados
    let l = (280.460 + 0.985_647_4 * n).rem_euclid(360.0);
    let g = (357.528 + 0.985_600_3 * n).rem_euclid(360.0).to_radians();
    // longitud eclíptica y oblicuidad
    let lambda = (l + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let eps = (23.439 - 4.0e-7 * n).to_radians();
    let ra = (eps.cos() * lambda.sin()).atan2(lambda.cos());
    let dec = (eps.sin() * lambda.sin()).asin();
    // hora sidérea de Greenwich y ángulo horario
    let ut = (jd + 0.5).rem_euclid(1.0) * 24.0;
    let gmst = (6.697_375 + 0.065_709_824_2 * n + ut).rem_euclid(24.0);
    let lmst = (gmst + longitude / 15.0).rem_euclid(24.0);
    let ha = (lmst * 15.0).to_radians() - ra;
    let lat = latitude.to_radians();
    let el = (lat.sin() * dec.sin() + lat.cos() * dec.cos() * ha.cos()).asin();
    let az = (-ha.sin()).atan2(dec.tan() * lat.cos() - lat.sin() * ha.cos());
    SunPosition {
        azimuth: az.to_degrees().rem_euclid(360.0),
        elevation: el.to_degrees(),
        distance: 1.000_14 - 0.016_71 * g.cos() - 0.000_14 * (2.0 * g).cos(),
    }
}

/// Corrección por refracción de la altura solar, radianes (Rigollier et al., 2000).
fn refraction(el: f64) -> f64 {
    0.061_359 * (0.1594 + 1.123 * el + 0.065_656 * el * el)
        / (1.0 + 28.9344 * el + 277.3971 * el * el)
}

/// Espesor óptico de Rayleigh de una atmósfera limpia y seca para la masa de aire `m` (Kasten,
/// 1996).
fn rayleigh(m: f64) -> f64 {
    if m <= 20.0 {
        1.0 / (6.6296 + 1.7513 * m - 0.1202 * m * m + 0.0065 * m * m * m - 0.000_13 * m.powi(4))
    } else {
        1.0 / (10.4 + 0.718 * m)
    }
}

/// Irradiancia directa normal en cielo despejado, W/m²: `elevation` es la altura geométrica del Sol
/// (radianes), `pressure` la presión relativa a la del nivel del mar y `distance` la distancia al
/// Sol en unidades astronómicas.
pub fn beam_normal(elevation: f64, linke: f64, pressure: f64, distance: f64) -> f64 {
    let apparent = elevation + refraction(elevation);
    let m =
        pressure / (apparent.sin() + 0.505_72 * (apparent.to_degrees() + 6.079_95).powf(-1.6364));
    SOLAR_CONSTANT / (distance * distance) * (-0.8662 * linke * m * rayleigh(m)).exp()
}

/// Irradiancia difusa horizontal en cielo despejado, W/m² (Rigollier et al., 2000).
pub fn diffuse_horizontal(elevation: f64, linke: f64, distance: f64) -> f64 {
    let tn = -0.015_843 + 0.030_543 * linke + 0.000_379_7 * linke * linke;
    let mut a1 = 0.26463 - 0.061_581 * linke + 0.003_140_8 * linke * linke;
    if a1 * tn < 0.0022 {
        a1 = 0.0022 / tn;
    }
    let a2 = 2.0402 + 0.018_945 * linke - 0.011_161 * linke * linke;
    let a3 = -1.3025 + 0.039_231 * linke + 0.008_507_9 * linke * linke;
    let s = elevation.sin();
    SOLAR_CONSTANT / (distance * distance) * tn * (a1 + a2 * s + a3 * s * s)
}

/// Los instantes del periodo con el Sol sobre el horizonte, con todo lo que no depende de la celda
/// ya calculado.
pub struct SunTable {
    /// Componentes este y norte del vector al Sol por el coseno de su altura.
    east: Vec<f32>,
    north: Vec<f32>,
    /// Seno de la altura.
    up: Vec<f32>,
    /// Tangente de la altura, para compararla con la pendiente del horizonte.
    tan: Vec<f32>,
    /// Horas que representa el instante.
    hours: Vec<f32>,
    /// Las dos direcciones del horizonte que rodean al azimut y el reparto entre ellas.
    ray0: Vec<u16>,
    ray1: Vec<u16>,
    blend: Vec<f32>,
    /// Directa normal, W/m², de cada instante a cada altura de la tabla (`NZ` nodos por instante).
    beam: Vec<f32>,
    /// Suma de la difusa horizontal por las horas, Wh/m².
    diffuse_sum: f64,
    /// Suma de la global horizontal por las horas a cada altura de la tabla, Wh/m².
    global_sum: [f64; NZ],
    clear: f64,
}

impl SunTable {
    /// Los instantes del periodo de `p`: un día de cada `day_step` y un instante cada `step_min`
    /// minutos, desde las 0 h hasta las 24 h solares del lugar.
    pub fn new(p: &SolarParams) -> Self {
        let days = p.days();
        let bins = days.div_ceil(p.day_step);
        let per_day = (1440 / p.step_min).max(1);
        let mut t = Self {
            east: Vec::new(),
            north: Vec::new(),
            up: Vec::new(),
            tan: Vec::new(),
            hours: Vec::new(),
            ray0: Vec::new(),
            ray1: Vec::new(),
            blend: Vec::new(),
            beam: Vec::new(),
            diffuse_sum: 0.0,
            global_sum: [0.0; NZ],
            clear: p.clear,
        };
        let k = p.directions as f64;
        for b in 0..bins {
            let start = b * p.day_step;
            let len = p.day_step.min(days - start);
            // el día de en medio del intervalo, contado desde el primero del periodo
            let day = (p.from_day - 1 + start + (len - 1) / 2) % 365;
            for s in 0..per_day {
                // el medio del intervalo, en horas respecto del mediodía solar del lugar
                let offset = (f64::from(s) + 0.5) * f64::from(p.step_min) / 60.0 - 12.0;
                let ut = 12.0 - p.longitude / 15.0 + offset;
                let jd = JD_2001 + f64::from(day) + ut / 24.0;
                let sun = sun_position(jd, p.latitude, p.longitude);
                if sun.elevation <= 0.0 {
                    continue;
                }
                let el = sun.elevation.to_radians();
                let az = sun.azimuth.to_radians();
                let hours = f64::from(len) * f64::from(p.step_min) / 60.0;
                t.east.push((az.sin() * el.cos()) as f32);
                t.north.push((az.cos() * el.cos()) as f32);
                t.up.push(el.sin() as f32);
                t.tan.push(el.tan() as f32);
                t.hours.push(hours as f32);
                // la dirección i del horizonte mira al ángulo matemático 2π·i/k (desde el este,
                // contra las agujas del reloj); el azimut es 90° menos ese ángulo
                let pos = ((90.0 - sun.azimuth).rem_euclid(360.0) / 360.0 * k).rem_euclid(k);
                let i0 = (pos.floor() as usize).min(p.directions - 1);
                t.ray0.push(i0 as u16);
                t.ray1.push(((i0 + 1) % p.directions) as u16);
                t.blend.push((pos - pos.floor()) as f32);
                let dh = diffuse_horizontal(el, p.linke, sun.distance);
                t.diffuse_sum += dh * hours;
                for j in 0..NZ {
                    let pressure = (-(j as f64) * DZ / SCALE_HEIGHT).exp();
                    let bn = beam_normal(el, p.linke, pressure, sun.distance);
                    t.beam.push(bn as f32);
                    t.global_sum[j] += (bn * el.sin() + dh) * hours;
                }
            }
        }
        t
    }

    /// Cuántos instantes con Sol hay.
    pub fn len(&self) -> usize {
        self.hours.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hours.is_empty()
    }
}

/// Las celdas de un rayo con el ángulo matemático `theta` (desde el este, contra las agujas del
/// reloj): desplazamiento en columnas y filas y distancia. Hasta 16 celdas se mira cada una; más
/// allá, con saltos del 6 % de la distancia, porque un obstáculo lejano tapa un ángulo menor.
pub(crate) fn ray(cell: f64, radius: f64, theta: f64) -> Vec<(i32, i32, f32)> {
    let (sx, sy) = (theta.cos(), theta.sin());
    let mut ray: Vec<(i32, i32, f32)> = Vec::new();
    let mut k = 1.0f64;
    loop {
        let (dc, dr) = ((k * sx).round() as i32, (-k * sy).round() as i32);
        let dist = f64::from(dc).hypot(f64::from(dr)) * cell;
        if dist > radius {
            break;
        }
        if (dc, dr) != (0, 0) && ray.last().is_none_or(|l| (l.0, l.1) != (dc, dr)) {
            ray.push((dc, dr, dist as f32));
        }
        k += if k < 16.0 { 1.0 } else { (k * 0.06).max(1.0) };
    }
    ray
}

/// Los rayos de `directions` direcciones repartidas por la circunferencia.
fn rays(cell: f64, radius: f64, directions: usize) -> Vec<Vec<(i32, i32, f32)>> {
    (0..directions)
        .map(|d| {
            ray(
                cell,
                radius,
                std::f64::consts::TAU * d as f64 / directions as f64,
            )
        })
        .collect()
}

/// Filas de margen que necesita una franja para dar lo mismo que el ráster entero: el radio de la
/// sombra más la ventana de Horn.
pub fn margin(p: &SolarParams, cell: f64) -> usize {
    (p.radius / cell).ceil().max(1.0) as usize + 2
}

/// El producto sobre una rejilla en memoria. `tilt` (el gradiente este y norte de cada celda,
/// `[∂z/∂x, ∂z/∂y]`) sustituye al de Horn, para dar a cada celda la normal de un plano ajustado
/// (los tejados); una celda con `NaN` queda vacía.
pub fn compute(
    g: &Grid,
    p: &SolarParams,
    table: &SunTable,
    product: SolarProduct,
    tilt: Option<&[[f32; 2]]>,
) -> Result<Grid> {
    p.check(g.cell)?;
    crate::check_cancel()?;
    if tilt.is_some_and(|t| t.len() != g.data.len()) {
        return Err(Error::Param(
            "la normal de cada celda no casa con el ráster".into(),
        ));
    }
    let needs_horizon = matches!(
        product,
        SolarProduct::Total | SolarProduct::Direct | SolarProduct::Diffuse | SolarProduct::Hours
    );
    let rays = if needs_horizon {
        rays(g.cell, p.radius, p.directions)
    } else {
        Vec::new()
    };
    let (cols, rows) = (g.cols as i32, g.rows as i32);
    let zf = p.z_factor as f32;
    let n = table.len();
    let k = p.directions;
    let albedo = p.albedo;
    let cell = g.cell;
    let z = p.z_factor;
    let mut out = g.like();
    out.data.par_chunks_mut(g.cols).enumerate().for_each_init(
        || vec![NO_HORIZON; k],
        |hs, (r, row)| {
            for (c, o) in row.iter_mut().enumerate() {
                let i = r * g.cols + c;
                let z0 = g.data[i];
                if z0.is_nan() {
                    continue;
                }
                let (gx, gy) = match tilt {
                    Some(t) if t[i][0].is_nan() || t[i][1].is_nan() => continue,
                    Some(t) => (f64::from(t[i][0]), f64::from(t[i][1])),
                    None => match window(g, c, r, Edges::Center) {
                        Some(w) => gradient(&w, cell, z),
                        None => continue,
                    },
                };
                if product == SolarProduct::HeatLoad {
                    *o = heat_load(p.latitude, gx, gy) as f32;
                    continue;
                }
                let norm = (1.0 / (1.0 + gx * gx + gy * gy).sqrt()) as f32;
                let (gx, gy) = (gx as f32, gy as f32);
                // altura sobre el nivel del mar, para la presión de la directa y la reflejada
                let zm = (f64::from(z0) * p.z_factor).clamp(0.0, (NZ - 1) as f64 * DZ - 1e-6);
                let (j, fz) = ((zm / DZ) as usize, ((zm / DZ).fract()) as f32);
                if matches!(product, SolarProduct::Reflected) {
                    let cosb = f64::from(norm);
                    let global = table.global_sum[j] * (1.0 - f64::from(fz))
                        + table.global_sum[j + 1] * f64::from(fz);
                    *o = (table.clear * albedo * global * (1.0 - cosb) / 2.0 / 1000.0) as f32;
                    continue;
                }
                // el horizonte de la celda en cada dirección, como pendiente
                let mut sky = 0.0f64;
                for (hk, ray) in hs.iter_mut().zip(&rays) {
                    let mut hi = NO_HORIZON;
                    for &(dc, dr, dist) in ray {
                        let (c2, r2) = (c as i32 + dc, r as i32 + dr);
                        if c2 < 0 || r2 < 0 || c2 >= cols || r2 >= rows {
                            break;
                        }
                        let v = g.data[r2 as usize * g.cols + c2 as usize];
                        // una celda vacía no tapa nada
                        if !v.is_nan() {
                            hi = hi.max((v - z0) * zf / dist);
                        }
                    }
                    *hk = hi;
                    let s = f64::from(hi.max(0.0));
                    sky += 1.0 / (1.0 + s * s);
                }
                let svf = sky / k as f64;
                let (mut direct, mut sun_hours) = (0.0f32, 0.0f32);
                for s in 0..n {
                    let cos_t = (table.up[s] - table.east[s] * gx - table.north[s] * gy) * norm;
                    if cos_t <= 0.0 {
                        continue;
                    }
                    let (h0, h1) = (hs[table.ray0[s] as usize], hs[table.ray1[s] as usize]);
                    if table.tan[s] <= h0 + table.blend[s] * (h1 - h0) {
                        continue;
                    }
                    let b = &table.beam[s * NZ + j..s * NZ + j + 2];
                    direct += (b[0] + fz * (b[1] - b[0])) * cos_t * table.hours[s];
                    sun_hours += table.hours[s];
                }
                let clear = table.clear;
                *o = match product {
                    SolarProduct::Hours => sun_hours,
                    SolarProduct::Direct => (clear * f64::from(direct) / 1000.0) as f32,
                    SolarProduct::Diffuse => (clear * table.diffuse_sum * svf / 1000.0) as f32,
                    _ => {
                        let cosb = f64::from(norm);
                        let global = table.global_sum[j] * (1.0 - f64::from(fz))
                            + table.global_sum[j + 1] * f64::from(fz);
                        let reflected = albedo * global * (1.0 - cosb) / 2.0;
                        (clear * (f64::from(direct) + table.diffuse_sum * svf + reflected) / 1000.0)
                            as f32
                    }
                };
            }
        },
    );
    Ok(out)
}

/// Índice de carga de calor de McCune y Keon (2002, ecuación 3): `0,339 + 0,808 cos L cos S −
/// 0,196 sen L sen S − 0,482 cos A' sen S`, con `L` la latitud, `S` la pendiente y `A'` la
/// orientación plegada, `|180° − |orientación − 225°||` (el máximo mira al suroeste y el mínimo al
/// noreste). En el hemisferio sur se pliega sobre 315° y se toma la latitud en valor absoluto.
fn heat_load(latitude: f64, gx: f64, gy: f64) -> f64 {
    let s = gx.hypot(gy).atan();
    let l = latitude.abs().to_radians();
    // cuesta abajo es (-gx, -gy) en (este, norte); en una celda llana la orientación no cuenta
    let aspect = if s > 1e-9 {
        (-gx).atan2(-gy).to_degrees().rem_euclid(360.0)
    } else {
        0.0
    };
    let centre = if latitude < 0.0 { 315.0 } else { 225.0 };
    let folded = (180.0 - (aspect - centre).abs()).abs().to_radians();
    0.339 + 0.808 * l.cos() * s.cos() - 0.196 * l.sin() * s.sin() - 0.482 * folded.cos() * s.sin()
}

/// Qué pide [`run`].
#[derive(Clone, Debug)]
pub struct SolarJob {
    pub input: PathBuf,
    pub output: PathBuf,
    pub product: SolarProduct,
    /// Latitud en grados; sin ella sale del centro del ráster por su sistema de coordenadas.
    pub latitude: Option<f64>,
    /// Longitud en grados; sin ella sale del centro del ráster.
    pub longitude: Option<f64>,
    pub params: SolarParams,
}

impl SolarJob {
    pub fn new(input: PathBuf, output: PathBuf, product: SolarProduct) -> Self {
        Self {
            input,
            output,
            product,
            latitude: None,
            longitude: None,
            params: SolarParams::default(),
        }
    }
}

/// Latitud y longitud, en grados, del punto `(x, y)` de un ráster con el sistema `epsg`.
pub(crate) fn geographic(epsg: Option<u16>, x: f64, y: f64) -> Result<(f64, f64)> {
    let epsg = epsg.ok_or_else(|| {
        Error::Param(
            "el ráster no dice su sistema de coordenadas: indica la latitud y la longitud".into(),
        )
    })?;
    if epsg == 4326 {
        return Ok((y, x));
    }
    let (lon, lat) = crate::reproject::transformer(epsg, 4326)?
        .transform(x, y)
        .map_err(|e| Error::Param(format!("no se puede situar el ráster en el mapa: {e}")))?;
    // algunos sistemas devuelven (latitud, longitud): la latitud nunca pasa de 90
    Ok(if lon.abs() <= 90.0 && lat.abs() > 90.0 {
        (lon, lat)
    } else {
        (lat, lon)
    })
}

/// Calcula el producto de `job` y lo escribe como GeoTIFF; devuelve el resumen.
pub fn run(job: &SolarJob) -> Result<String> {
    crate::paths::guard_output(&[&job.input], &job.output)?;
    let pyr = crate::pyramid::Pyramid::open(&job.input)
        .ok()
        .filter(|p| p.bands == 1);
    let (epsg, centre, cell, cells) = match &pyr {
        Some(p) => {
            let e = p.extent();
            let cells = (((e[2] - e[0]) / p.cell) * ((e[3] - e[1]) / p.cell)) as u64;
            (
                p.epsg,
                [(e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0],
                p.cell,
                cells,
            )
        }
        None => (Grid::read_epsg(&job.input), [0.0, 0.0], 0.0, 0),
    };
    let g_small = if pyr.is_some() && cells > 0 && crate::terrain::stream_wanted(cells) {
        None
    } else {
        Some(Grid::read(&job.input)?)
    };
    let (epsg, centre) = match &g_small {
        Some(g) => (
            epsg.or_else(|| Grid::read_epsg(&job.input)),
            [
                g.x0 + g.cols as f64 * g.cell / 2.0,
                g.y0 + g.rows as f64 * g.cell / 2.0,
            ],
        ),
        None => (epsg, centre),
    };
    let mut params = job.params.clone();
    if let (Some(lat), Some(lon)) = (job.latitude, job.longitude) {
        params.latitude = lat;
        params.longitude = lon;
    } else {
        let (lat, lon) = geographic(epsg, centre[0], centre[1])?;
        params.latitude = job.latitude.unwrap_or(lat);
        params.longitude = job.longitude.unwrap_or(lon);
    }
    let cell = g_small.as_ref().map_or(cell, |g| g.cell);
    params.check(cell)?;
    let table = SunTable::new(&params);
    if job.product != SolarProduct::HeatLoad && table.is_empty() {
        return Err(Error::Param(
            "en esas fechas y a esa latitud el Sol no sale".into(),
        ));
    }
    let started = std::time::Instant::now();
    let summary = |n: u64, lo: f32, hi: f32| {
        if n == 0 {
            format!("{}: sin celdas con valor", job.product.name())
        } else {
            format!(
                "{}: {n} celdas, de {lo:.3} a {hi:.3}, latitud {:.3}, {} instantes con Sol, en {:.0} s -> {}",
                job.product.name(),
                params.latitude,
                table.len(),
                started.elapsed().as_secs_f64(),
                job.output.display()
            )
        }
    };
    if let Some(g) = g_small {
        let out = compute(&g, &params, &table, job.product, None)?;
        crate::paths::ensure_parent(&job.output)?;
        out.write_tiff(&job.output, epsg)?;
        let (mut lo, mut hi, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0u64);
        for v in out.data.iter().filter(|v| !v.is_nan()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
            n += 1;
        }
        return Ok(summary(n, lo, hi));
    }
    let pyr = pyr.ok_or_else(|| Error::Param("no se puede abrir el ráster".into()))?;
    let s = crate::terrain::stream(&pyr, &job.output, margin(&params, cell), &mut |g| {
        compute(g, &params, &table, job.product, None)
    })?;
    Ok(summary(s.n, s.lo, s.hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una rejilla de celdas de 1 m cuya altura es `f(x, y)` en los centros de celda.
    fn surface(cols: usize, rows: usize, f: impl Fn(f64, f64) -> f64) -> Grid {
        let mut g = Grid::new(0.0, 0.0, 1.0, cols, rows).unwrap();
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = g.center(c, r);
                g.data[r * cols + c] = f(x, y) as f32;
            }
        }
        g
    }

    fn mid(g: &Grid) -> f32 {
        g.data[(g.rows / 2) * g.cols + g.cols / 2]
    }

    fn params(lat: f64, from: u32, to: u32) -> SolarParams {
        SolarParams {
            latitude: lat,
            longitude: 0.0,
            from_day: from,
            to_day: to,
            day_step: 1,
            step_min: 15,
            radius: 40.0,
            directions: 36,
            ..SolarParams::default()
        }
    }

    #[test]
    fn the_sun_climbs_to_the_expected_noon_height() {
        // el 21 de junio a 45° N: 90 − 45 + 23,44 = 68,44° al mediodía solar, hacia el sur
        let mut best = (0.0f64, 0.0f64);
        for k in 0..288 {
            let jd = JD_2001 + 171.0 + f64::from(k) / 288.0;
            let s = sun_position(jd, 45.0, 0.0);
            if s.elevation > best.0 {
                best = (s.elevation, s.azimuth);
            }
        }
        assert!((best.0 - 68.44).abs() < 0.15, "altura {}", best.0);
        assert!((best.1 - 180.0).abs() < 2.0, "azimut {}", best.1);
    }

    #[test]
    fn at_the_equinox_the_sun_is_overhead_on_the_equator_and_rises_in_the_east() {
        // 20 de marzo de 2001, 13:30 UT (equinoccio a las 13:31): en el ecuador, a 22,5° al oeste
        let jd = JD_2001 + 78.0 + 13.5 / 24.0;
        // (la ecuación del tiempo la desvía unos grados del cénit exacto)
        let el = sun_position(jd, 0.0, -22.5).elevation;
        assert!(el > 87.0, "{el}");
        // por la mañana el Sol sale por el este y por la tarde se pone por el oeste
        let am = sun_position(JD_2001 + 78.0 + 6.0 / 24.0, 0.0, 0.0);
        let pm = sun_position(JD_2001 + 78.0 + 18.0 / 24.0, 0.0, 0.0);
        assert!((am.azimuth - 90.0).abs() < 3.0, "{}", am.azimuth);
        assert!((pm.azimuth - 270.0).abs() < 3.0, "{}", pm.azimuth);
    }

    #[test]
    fn clear_sky_beam_and_diffuse_have_the_expected_size() {
        // sol en el cénit, nivel del mar, turbidez 3: unos 1000 W/m² directos y unos 110 difusos
        let bn = beam_normal(std::f64::consts::FRAC_PI_2, 3.0, 1.0, 1.0);
        assert!((985.0..1015.0).contains(&bn), "{bn}");
        let dh = diffuse_horizontal(std::f64::consts::FRAC_PI_2, 3.0, 1.0);
        assert!((100.0..120.0).contains(&dh), "{dh}");
        // más turbidez, menos directa y más difusa
        assert!(beam_normal(1.0, 5.0, 1.0, 1.0) < beam_normal(1.0, 2.0, 1.0, 1.0));
        assert!(diffuse_horizontal(1.0, 5.0, 1.0) > diffuse_horizontal(1.0, 2.0, 1.0));
        // en altura la atmósfera es más fina: llega más directa
        assert!(beam_normal(0.6, 3.0, 0.8, 1.0) > beam_normal(0.6, 3.0, 1.0, 1.0));
    }

    #[test]
    fn a_flat_open_cell_gets_the_sum_of_its_instants() {
        let g = surface(21, 21, |_, _| 0.0);
        let p = params(40.0, 80, 80);
        let t = SunTable::new(&p);
        let total = mid(&compute(&g, &p, &t, SolarProduct::Total, None).unwrap());
        let mut direct = 0.0f64;
        for s in 0..t.len() {
            direct += f64::from(t.beam[s * NZ]) * f64::from(t.up[s]) * f64::from(t.hours[s]);
        }
        let expected = (direct + t.diffuse_sum) / 1000.0;
        assert!(
            (f64::from(total) - expected).abs() < 0.01 * expected,
            "{total} frente a {expected}"
        );
        // un día de equinoccio a 40° N con cielo limpio: del orden de 5 a 7 kWh/m²
        assert!((4.5..8.0).contains(&total), "{total}");
        // las horas de sol del equinoccio son unas doce
        let h = mid(&compute(&g, &p, &t, SolarProduct::Hours, None).unwrap());
        assert!((11.5..12.5).contains(&h), "{h}");
        // el cielo despejado escala el total
        let half = SolarParams {
            clear: 0.5,
            ..p.clone()
        };
        let t2 = SunTable::new(&half);
        let h2 = mid(&compute(&g, &half, &t2, SolarProduct::Total, None).unwrap());
        assert!((f64::from(h2) - f64::from(total) / 2.0).abs() < 0.01 * f64::from(total));
    }

    #[test]
    fn in_winter_a_south_slope_gets_more_than_flat_and_a_north_slope_less() {
        // enero a 45° N; la pendiente sube 0,5 m por metro hacia el norte (mira al sur) o al sur
        let p = params(45.0, 1, 31);
        let t = SunTable::new(&p);
        let total = |f: &dyn Fn(f64, f64) -> f64| {
            let g = surface(21, 21, f);
            mid(&compute(&g, &p, &t, SolarProduct::Total, None).unwrap())
        };
        let flat = total(&|_, _| 0.0);
        let south_facing = total(&|_, y| 0.4 * y);
        let north_facing = total(&|_, y| -0.4 * y);
        assert!(south_facing > 1.4 * flat, "{south_facing} frente a {flat}");
        assert!(north_facing < 0.6 * flat, "{north_facing} frente a {flat}");
    }

    #[test]
    fn a_wall_to_the_south_leaves_a_cell_in_the_shade_in_winter() {
        // un muro de 20 m a 5 m al sur: el Sol de enero a 45° N, a lo sumo a 24°, no lo supera
        let p = params(45.0, 1, 31);
        let t = SunTable::new(&p);
        let open = surface(41, 41, |_, _| 0.0);
        let walled = surface(41, 41, |_, y| if y < 15.0 { 20.0 } else { 0.0 });
        let hours = |g: &Grid| mid(&compute(g, &p, &t, SolarProduct::Hours, None).unwrap());
        let (open, walled) = (hours(&open), hours(&walled));
        assert!(open > 8.0 * 31.0 * 0.9, "{open}");
        assert!(walled < 0.4 * open, "{walled} frente a {open}");
        // y su difusa baja porque ve menos cielo
        let diffuse = |g: &Grid| mid(&compute(g, &p, &t, SolarProduct::Diffuse, None).unwrap());
        let (o, w) = (
            diffuse(&surface(41, 41, |_, _| 0.0)),
            diffuse(&surface(41, 41, |_, y| if y < 15.0 { 20.0 } else { 0.0 })),
        );
        assert!(w < 0.8 * o, "{w} frente a {o}");
    }

    #[test]
    fn the_reflected_part_needs_a_slope_and_the_heat_load_follows_mccune_and_keon() {
        let p = params(45.0, 1, 365);
        let t = SunTable::new(&p);
        let flat = surface(11, 11, |_, _| 0.0);
        let slope = surface(11, 11, |_, y| 0.5 * y);
        let r = |g: &Grid| mid(&compute(g, &p, &t, SolarProduct::Reflected, None).unwrap());
        assert!(r(&flat).abs() < 1e-6);
        assert!(r(&slope) > 0.0);
        // una celda llana a 45° N: 0,339 + 0,808 cos 45° = 0,9103
        let hl = mid(&compute(&flat, &p, &t, SolarProduct::HeatLoad, None).unwrap());
        assert!(
            (f64::from(hl) - (0.339 + 0.808 * 45f64.to_radians().cos())).abs() < 1e-5,
            "{hl}"
        );
        // la ladera al suroeste carga más calor que la del noreste
        let sw = surface(11, 11, |x, y| 0.4 * (x + y));
        let ne = surface(11, 11, |x, y| -0.4 * (x + y));
        let h = |g: &Grid| mid(&compute(g, &p, &t, SolarProduct::HeatLoad, None).unwrap());
        // sube hacia el noreste: mira al suroeste
        assert!(h(&sw) > h(&ne) + 0.2, "{} frente a {}", h(&sw), h(&ne));
    }

    #[test]
    fn a_given_normal_replaces_the_surface_slope_and_empty_cells_stay_empty() {
        let p = params(45.0, 1, 31);
        let t = SunTable::new(&p);
        let g = surface(9, 9, |_, _| 0.0);
        // un plano que sube al norte (mira al sur) dado como normal, sobre un MDT llano
        let tilt = vec![[0.0f32, 0.4]; g.data.len()];
        let south = mid(&compute(&g, &p, &t, SolarProduct::Total, Some(&tilt)).unwrap());
        let flat = mid(&compute(&g, &p, &t, SolarProduct::Total, None).unwrap());
        assert!(south > 1.4 * flat);
        let mut holes = tilt.clone();
        holes[4 * 9 + 4] = [f32::NAN, f32::NAN];
        assert!(mid(&compute(&g, &p, &t, SolarProduct::Total, Some(&holes)).unwrap()).is_nan());
        assert!(compute(&g, &p, &t, SolarProduct::Total, Some(&tilt[1..])).is_err());
    }

    #[test]
    fn bad_arguments_are_refused() {
        let g = surface(5, 5, |_, _| 0.0);
        let t = SunTable::new(&params(40.0, 1, 5));
        let bad = |f: &dyn Fn(&mut SolarParams)| {
            let mut p = params(40.0, 1, 5);
            f(&mut p);
            compute(&g, &p, &t, SolarProduct::Total, None).is_err()
        };
        assert!(bad(&|p| p.latitude = 95.0));
        assert!(bad(&|p| p.from_day = 0));
        assert!(bad(&|p| p.to_day = 400));
        assert!(bad(&|p| p.linke = 0.5));
        assert!(bad(&|p| p.clear = 1.5));
        assert!(bad(&|p| p.albedo = -0.1));
        assert!(bad(&|p| p.directions = 4));
        assert!(bad(&|p| p.radius = 1.0));
        assert!(bad(&|p| p.z_factor = 0.0));
        // celdas de grados
        let deg = Grid::new(0.0, 0.0, 1e-5, 5, 5).unwrap();
        assert!(compute(&deg, &params(40.0, 1, 5), &t, SolarProduct::Total, None).is_err());
    }

    #[test]
    fn a_period_that_crosses_the_new_year_has_the_right_number_of_days() {
        let p = params(40.0, 355, 10);
        assert_eq!(p.days(), 21);
        let q = params(40.0, 1, 365);
        assert_eq!(q.days(), 365);
        // el periodo de una sola jornada
        assert_eq!(params(40.0, 80, 80).days(), 1);
    }

    #[test]
    fn the_position_of_a_raster_comes_from_its_coordinate_system() {
        // UTM 30N (ETRS89): 500 000 E es el meridiano central, 3° W
        let (lat, lon) = geographic(Some(25830), 500_000.0, 4_649_776.0).unwrap();
        assert!((lat - 42.0).abs() < 0.01, "{lat}");
        assert!((lon + 3.0).abs() < 0.01, "{lon}");
        assert_eq!(geographic(Some(4326), -3.0, 42.0).unwrap(), (42.0, -3.0));
        assert!(geographic(None, 0.0, 0.0).is_err());
    }

    #[test]
    fn strips_give_the_same_cells_as_the_whole_raster() {
        let g = surface(60, 300, |x, y| {
            8.0 * (x / 9.0).sin() + 6.0 * (y / 13.0).cos() + 0.1 * y
        });
        let dir = std::env::temp_dir().join(format!("hipso_solar_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (input, output) = (dir.join("mdt.tif"), dir.join("solar.tif"));
        g.write_tiff(&input, Some(25830)).unwrap();
        let mut p = params(42.0, 1, 40);
        p.day_step = 8;
        p.radius = 6.0;
        let table = SunTable::new(&p);
        let whole = compute(
            &Grid::read(&input).unwrap(),
            &p,
            &table,
            SolarProduct::Total,
            None,
        )
        .unwrap();
        let pyr = crate::pyramid::Pyramid::open(&input).unwrap();
        crate::terrain::stream(&pyr, &output, margin(&p, 1.0), &mut |s| {
            compute(s, &p, &table, SolarProduct::Total, None)
        })
        .unwrap();
        let strips = Grid::read(&output).unwrap();
        assert_eq!(whole.data.len(), strips.data.len());
        for (a, b) in whole.data.iter().zip(&strips.data) {
            assert!(
                a.is_nan() && b.is_nan() || (a - b).abs() < 1e-3,
                "{a} frente a {b}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Tejados solares: los planos de los tejados de una nube clasificada (clase 6, edificios) y la
//! energía solar que recibe cada uno, como estudio previo de potencial fotovoltaico.
//!
//! - **Planos**: crecimiento de regiones con restricción de suavidad (Rabbani, van den Heuvel y
//!   Vosselman, 2006). De cada punto se estima la normal con el análisis de componentes principales
//!   de sus vecinos a menos de un radio y la variación de superficie (la parte de la varianza que
//!   queda fuera del plano). Se siembra por los puntos más lisos y la región crece a los vecinos
//!   cuya normal difiere poco de la del plano y que están cerca de él; el plano se reajusta cada
//!   vez que la región dobla su tamaño.
//! - **Normal real**: cada plano da su pendiente, su orientación y su superficie real (la de su
//!   contorno entre el coseno de la pendiente), no la del modelo de superficie, que en un tejado
//!   inclinado de celdas grandes la escalona.
//! - **Energía**: la de [`crate::solar`] sobre el modelo de superficie de la propia nube (con sus
//!   sombras de edificios y árboles), pero con la normal del plano en cada celda. La superficie
//!   útil es la de las celdas que llegan a la irradiación mínima, y la energía eléctrica estimada
//!   es esa superficie por la irradiación media útil, el rendimiento del panel y las pérdidas.
//!
//! Es un estudio previo: no coloca paneles ni calcula strings, pérdidas eléctricas, temperatura o
//! nieve, y la calidad de los planos depende de la densidad de la nube (conviene 10 puntos/m² o
//! más). Escrito a partir de los métodos publicados.

use std::collections::HashMap;
use std::path::PathBuf;

use rayon::prelude::*;

use crate::grid::Grid;
use crate::solar::{SolarParams, SolarProduct, SunTable};
use crate::tls::{covariance, eigen};
use crate::{Error, Result};

/// Pendiente a partir de la cual un plano es una pared y no un tejado.
const MAX_ROOF_SLOPE: f64 = 75.0;

#[derive(Clone, Debug)]
pub struct RoofParams {
    /// Clase de los puntos de edificio (6 en la norma de ASPRS).
    pub class: u8,
    /// Radio del entorno con el que se estima la normal, m.
    pub radius: f64,
    /// Lo más que puede girar la normal de un punto respecto de la del plano, grados.
    pub angle: f64,
    /// Lo más que un punto puede alejarse del plano, m.
    pub distance: f64,
    /// Menos puntos que estos no son un plano.
    pub min_points: usize,
    /// Menor superficie real de un plano, m².
    pub min_area: f64,
    /// Celda del modelo de superficie sobre el que se calcula la sombra, m.
    pub cell: f64,
    /// Irradiación (kWh/m² del periodo) desde la que una celda es útil.
    pub min_kwh: f64,
    /// Rendimiento del panel, de 0 a 1.
    pub efficiency: f64,
    /// Pérdidas del sistema (cables, inversor, suciedad), de 0 a 1.
    pub losses: f64,
}

impl Default for RoofParams {
    fn default() -> Self {
        Self {
            class: 6,
            radius: 1.0,
            angle: 10.0,
            distance: 0.12,
            min_points: 30,
            min_area: 4.0,
            cell: 0.5,
            min_kwh: 1000.0,
            efficiency: 0.20,
            losses: 0.14,
        }
    }
}

impl RoofParams {
    fn check(&self) -> Result<()> {
        let bad = |m: &str| Err(Error::Param(m.into()));
        if !(self.radius > 0.0) {
            return bad("el radio del entorno de la normal debe ser positivo");
        }
        if !(0.0..=45.0).contains(&self.angle) || !(self.distance > 0.0) {
            return bad(
                "el giro de la normal va de 0 a 45 grados y la distancia al plano debe ser positiva",
            );
        }
        if self.min_points < 3 || !(self.min_area >= 0.0) || !(self.cell > 0.0) {
            return bad(
                "un plano necesita al menos tres puntos, la superficie mínima no puede ser negativa y la celda debe ser positiva",
            );
        }
        if !(0.0..=1.0).contains(&self.efficiency) || !(0.0..1.0).contains(&self.losses) {
            return bad("el rendimiento va de 0 a 1 y las pérdidas de 0 a menos de 1");
        }
        Ok(())
    }
}

/// Un plano de tejado.
#[derive(Clone, Debug)]
pub struct Plane {
    /// Índices de sus puntos en la lista de entrada.
    pub points: Vec<u32>,
    pub centroid: [f64; 3],
    /// Normal unitaria hacia arriba.
    pub normal: [f64; 3],
}

impl Plane {
    /// Pendiente respecto de la horizontal, grados.
    pub fn slope(&self) -> f64 {
        self.normal[2].clamp(-1.0, 1.0).acos().to_degrees()
    }

    /// Hacia dónde mira el plano, grados en el sentido de las agujas del reloj desde el norte; en un
    /// plano casi llano no tiene sentido y es `NaN`.
    pub fn aspect(&self) -> f64 {
        if self.slope() < 1.0 {
            return f64::NAN;
        }
        self.normal[0]
            .atan2(self.normal[1])
            .to_degrees()
            .rem_euclid(360.0)
    }

    /// El gradiente este y norte de una superficie con la normal del plano.
    fn gradient(&self) -> [f32; 2] {
        [
            (-self.normal[0] / self.normal[2]) as f32,
            (-self.normal[1] / self.normal[2]) as f32,
        ]
    }
}

/// Plano y normal (hacia arriba) de unos momentos: `n` puntos, suma de coordenadas y suma de
/// productos, todo respecto de un origen.
fn fit(
    pts: &[[f64; 3]],
    idx: impl Iterator<Item = u32> + Clone,
) -> Option<([f64; 3], [f64; 3], f64)> {
    let (mean, cov, n) = covariance(idx.map(move |i| pts[i as usize]));
    if n < 3 {
        return None;
    }
    let trace = cov[0][0] + cov[1][1] + cov[2][2];
    if !(trace > 0.0) {
        return None;
    }
    // el autovector del menor autovalor de `cov` es el del mayor de `trace·I − cov`
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = if i == j { trace } else { 0.0 } - cov[i][j];
        }
    }
    let (_, mut v) = eigen(m);
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !(len > 0.0) {
        return None;
    }
    for c in &mut v {
        *c /= len;
    }
    if v[2] < 0.0 {
        v = [-v[0], -v[1], -v[2]];
    }
    let (vals, _) = eigen(cov);
    // variación de superficie: la parte de la varianza que queda fuera del plano (el menor
    // autovalor entre la suma)
    let curvature = vals[2].max(0.0) / trace;
    Some((mean, v, curvature))
}

type Cell = (i32, i32, i32);

/// Los planos de los puntos de tejado `pts`.
pub fn segment(pts: &[[f64; 3]], p: &RoofParams) -> Result<Vec<Plane>> {
    p.check()?;
    let r = p.radius;
    let key = |q: &[f64; 3]| -> Cell {
        (
            (q[0] / r).floor() as i32,
            (q[1] / r).floor() as i32,
            (q[2] / r).floor() as i32,
        )
    };
    let mut hash: HashMap<Cell, Vec<u32>> = HashMap::new();
    for (i, q) in pts.iter().enumerate() {
        hash.entry(key(q)).or_default().push(i as u32);
    }
    let near = |i: u32, out: &mut Vec<u32>| {
        out.clear();
        let q = &pts[i as usize];
        let (cx, cy, cz) = key(q);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = hash.get(&(cx + dx, cy + dy, cz + dz)) {
                        for &j in v {
                            let o = &pts[j as usize];
                            let d = (o[0] - q[0]).powi(2)
                                + (o[1] - q[1]).powi(2)
                                + (o[2] - q[2]).powi(2);
                            if d <= r * r {
                                out.push(j);
                            }
                        }
                    }
                }
            }
        }
    };
    // la normal y la variación de superficie de cada punto
    let local: Vec<Option<([f64; 3], f64)>> = (0..pts.len() as u32)
        .into_par_iter()
        .map_init(Vec::new, |buf, i| {
            near(i, buf);
            if buf.len() < 6 {
                return None;
            }
            fit(pts, buf.iter().copied()).map(|(_, n, c)| (n, c))
        })
        .collect();
    crate::check_cancel()?;
    // una semilla es un punto cuyo entorno cabe en la banda de tolerancia del plano: su variación de
    // superficie (menor autovalor entre la suma, que en un disco de radio r es unos 2,5 · σ² / r²,
    // con σ la mitad de la distancia) no pasa de la que da esa banda. La arista de una cubierta a
    // dos aguas, con las dos vertientes en el entorno, queda fuera.
    let max_curvature = 2.5 * (p.distance / 2.0 / r).powi(2);
    let mut order: Vec<u32> = (0..pts.len() as u32)
        .filter(|&i| local[i as usize].is_some_and(|(_, c)| c <= max_curvature))
        .collect();
    order.sort_by(|&a, &b| {
        let (ca, cb) = (
            local[a as usize].map_or(1.0, |l| l.1),
            local[b as usize].map_or(1.0, |l| l.1),
        );
        ca.total_cmp(&cb)
    });
    const NONE: u32 = u32::MAX;
    let mut plane_of = vec![NONE; pts.len()];
    let cos_angle = p.angle.to_radians().cos();
    let mut planes: Vec<Plane> = Vec::new();
    let mut buf = Vec::new();
    for &seed in &order {
        if plane_of[seed as usize] != NONE {
            continue;
        }
        let id = planes.len() as u32;
        let (mut normal, _) = local[seed as usize].unwrap_or(([0.0, 0.0, 1.0], 0.0));
        let mut centroid = pts[seed as usize];
        let mut members: Vec<u32> = vec![seed];
        plane_of[seed as usize] = id;
        let mut head = 0usize;
        let mut refit_at = 16usize;
        while head < members.len() {
            let cur = members[head];
            head += 1;
            near(cur, &mut buf);
            for k in 0..buf.len() {
                let j = buf[k];
                if plane_of[j as usize] != NONE {
                    continue;
                }
                let Some((nj, _)) = local[j as usize] else {
                    continue;
                };
                let q = &pts[j as usize];
                let dist = (q[0] - centroid[0]) * normal[0]
                    + (q[1] - centroid[1]) * normal[1]
                    + (q[2] - centroid[2]) * normal[2];
                let dot = nj[0] * normal[0] + nj[1] * normal[1] + nj[2] * normal[2];
                if dot >= cos_angle && dist.abs() <= p.distance {
                    plane_of[j as usize] = id;
                    members.push(j);
                }
            }
            if members.len() >= refit_at {
                if let Some((c, n, _)) = fit(pts, members.iter().copied()) {
                    (centroid, normal) = (c, n);
                }
                refit_at = members.len() * 2;
            }
        }
        let fitted = if members.len() >= p.min_points {
            fit(pts, members.iter().copied())
        } else {
            None
        };
        match fitted {
            Some((c, n, _)) if n[2].clamp(-1.0, 1.0).acos().to_degrees() <= MAX_ROOF_SLOPE => {
                planes.push(Plane {
                    points: members,
                    centroid: c,
                    normal: n,
                });
            }
            _ => {
                // no es un tejado: sus puntos quedan libres (no vuelven a ser semilla)
                for &m in &members {
                    plane_of[m as usize] = NONE;
                }
                plane_of[seed as usize] = NONE - 1;
            }
        }
        crate::check_cancel()?;
    }
    Ok(planes)
}

/// El resultado de un plano.
#[derive(Clone, Debug)]
pub struct RoofReport {
    pub id: usize,
    pub contour: Vec<Vec<[f64; 2]>>,
    pub points: usize,
    pub slope: f64,
    pub aspect: f64,
    /// Superficie real, m².
    pub area: f64,
    /// Irradiación media de sus celdas, kWh/m².
    pub kwh_m2: f64,
    /// Superficie de las celdas que llegan a la irradiación mínima, m².
    pub useful: f64,
    /// Energía eléctrica estimada del periodo sobre la superficie útil, kWh.
    pub energy: f64,
}

/// La irradiación de los planos sobre el modelo de superficie `dsm`, con la normal de cada plano. La
/// rejilla que sale tiene la irradiación en las celdas de los planos y está vacía en las demás.
pub fn analyse(
    pts: &[[f64; 3]],
    planes: &[Plane],
    dsm: &Grid,
    sun: &SolarParams,
    p: &RoofParams,
) -> Result<(Vec<RoofReport>, Grid)> {
    p.check()?;
    let mut tilt = vec![[f32::NAN; 2]; dsm.data.len()];
    let mut owner = vec![u32::MAX; dsm.data.len()];
    for (k, pl) in planes.iter().enumerate() {
        let g = pl.gradient();
        for &i in &pl.points {
            let q = pts[i as usize];
            if let Some(c) = dsm.index(q[0], q[1]) {
                tilt[c] = g;
                owner[c] = k as u32;
            }
        }
    }
    let table = SunTable::new(sun);
    if table.is_empty() {
        return Err(Error::Param(
            "en esas fechas y a esa latitud el Sol no sale".into(),
        ));
    }
    let irradiation = crate::solar::compute(dsm, sun, &table, SolarProduct::Total, Some(&tilt))?;
    // por plano: celdas, suma de irradiación, celdas útiles y suma de las útiles
    let mut acc = vec![(0usize, 0.0f64, 0usize, 0.0f64); planes.len()];
    for (c, o) in owner.iter().enumerate() {
        let v = irradiation.data[c];
        if *o == u32::MAX || v.is_nan() {
            continue;
        }
        let a = &mut acc[*o as usize];
        a.0 += 1;
        a.1 += f64::from(v);
        if f64::from(v) >= p.min_kwh {
            a.2 += 1;
            a.3 += f64::from(v);
        }
    }
    let mut out = Vec::new();
    for (k, pl) in planes.iter().enumerate() {
        let xy: Vec<[f64; 2]> = {
            let mut v: Vec<[f64; 2]> = pl
                .points
                .iter()
                .map(|&i| [pts[i as usize][0], pts[i as usize][1]])
                .collect();
            v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            v.dedup();
            v
        };
        let Ok(contour) = (if xy.len() >= 3 {
            crate::concavehull::concave_hull(&xy, 1.0)
        } else {
            Err(Error::Param(String::new()))
        }) else {
            continue;
        };
        let (n, sum, nu, sum_u) = acc[k];
        // la superficie son las celdas que tocan los puntos del plano, medida sobre el plano; el
        // contorno (casco convexo) solo se dibuja
        let area = n as f64 * dsm.cell * dsm.cell / pl.normal[2].max(1e-6);
        if area < p.min_area || n == 0 {
            continue;
        }
        let useful = area * nu as f64 / n as f64;
        let mean_useful = if nu > 0 { sum_u / nu as f64 } else { 0.0 };
        out.push(RoofReport {
            id: out.len() + 1,
            contour,
            points: pl.points.len(),
            slope: pl.slope(),
            aspect: pl.aspect(),
            area,
            kwh_m2: sum / n as f64,
            useful,
            energy: useful * mean_useful * p.efficiency * (1.0 - p.losses),
        });
    }
    Ok((out, irradiation))
}

/// Qué pide [`run`].
#[derive(Clone, Debug)]
pub struct RoofJob {
    /// La nube clasificada (con los edificios en la clase de [`RoofParams::class`]).
    pub input: PathBuf,
    /// El shapefile de planos; junto a él se escribe `<nombre>_kwh.tif` con la irradiación de las
    /// celdas de tejado.
    pub output: PathBuf,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub sun: SolarParams,
    pub roofs: RoofParams,
}

/// Segmenta los tejados de la nube, calcula su irradiación y escribe el shapefile de planos y el
/// ráster de irradiación.
pub fn run(job: &RoofJob) -> Result<String> {
    use crate::fieldtype::FieldType;
    use crate::view::{Feature, GeomKind, VectorData};
    crate::paths::guard_output(&[&job.input], &job.output)?;
    job.roofs.check()?;
    let reader = crate::las::Reader::open(&job.input)?;
    let mut pts: Vec<[f64; 3]> = Vec::new();
    reader.scan(|q| {
        if q.class == job.roofs.class && !q.is_noise() {
            pts.push([q.x, q.y, q.z]);
        }
    })?;
    if pts.is_empty() {
        return Err(Error::Param(format!(
            "la nube no tiene puntos de la clase {}: clasifica antes los edificios (Clasificar, con la receta que los incluya)",
            job.roofs.class
        )));
    }
    let planes = segment(&pts, &job.roofs)?;
    if planes.is_empty() {
        return Err(Error::Param(
            "no se ha encontrado ningún plano de tejado: la nube es demasiado poco densa o los edificios no son lisos; prueba con un radio mayor o menos puntos mínimos".into(),
        ));
    }
    let epsg = reader.header.epsg;
    let mut sun = job.sun.clone();
    let (cx, cy) = {
        let b = pts.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, q| {
                [
                    b[0].min(q[0]),
                    b[1].min(q[1]),
                    b[2].max(q[0]),
                    b[3].max(q[1]),
                ]
            },
        );
        ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0)
    };
    if let (Some(lat), Some(lon)) = (job.latitude, job.longitude) {
        sun.latitude = lat;
        sun.longitude = lon;
    } else {
        let (lat, lon) = crate::solar::geographic(epsg, cx, cy)?;
        sun.latitude = job.latitude.unwrap_or(lat);
        sun.longitude = job.longitude.unwrap_or(lon);
    }
    let dsm = crate::chm::dsm(&reader, job.roofs.cell, true)?;
    let (reports, irradiation) = analyse(&pts, &planes, &dsm, &sun, &job.roofs)?;
    if reports.is_empty() {
        return Err(Error::Param(format!(
            "ningún plano llega a {} m² de superficie real",
            job.roofs.min_area
        )));
    }
    let mut d = VectorData {
        polygons: true,
        ..VectorData::default()
    };
    d.fields = [
        "id",
        "area_m2",
        "pend_gr",
        "orient_gr",
        "puntos",
        "kwh_m2",
        "util_m2",
        "kwh_pv",
    ]
    .map(String::from)
    .to_vec();
    d.types = vec![
        FieldType::Integer,
        FieldType::Real,
        FieldType::Real,
        FieldType::Real,
        FieldType::Integer,
        FieldType::Real,
        FieldType::Real,
        FieldType::Real,
    ];
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let (mut area, mut useful, mut energy) = (0.0, 0.0, 0.0);
    for r in &reports {
        for q in r.contour.iter().flatten() {
            b = [
                b[0].min(q[0]),
                b[1].min(q[1]),
                b[2].max(q[0]),
                b[3].max(q[1]),
            ];
        }
        let num = [
            r.id as f64,
            r.area,
            r.slope,
            r.aspect,
            r.points as f64,
            r.kwh_m2,
            r.useful,
            r.energy,
        ];
        d.text.push(
            num.iter()
                .map(|v| {
                    if v.is_nan() {
                        String::new()
                    } else {
                        format!("{v}")
                    }
                })
                .collect(),
        );
        d.num.push(num.to_vec());
        d.features.push(Feature {
            parts: r.contour.clone(),
        });
        area += r.area;
        useful += r.useful;
        energy += r.energy;
    }
    d.bounds = b;
    crate::paths::ensure_parent(&job.output)?;
    let prj = epsg.and_then(crate::vector::prj_for_epsg);
    crate::vector::write_layer(&job.output, &d, GeomKind::Polygon, prj.as_deref())?;
    let tif = job.output.with_file_name(format!(
        "{}_kwh.tif",
        job.output
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("tejados")
    ));
    irradiation.write_tiff(&tif, epsg)?;
    let in_planes: usize = planes.iter().map(|p| p.points.len()).sum();
    Ok(format!(
        "{} planos de tejado (de {} puntos de edificio, {} en planos), {:.0} m² de superficie, {:.0} m² útiles (desde {} kWh/m²) y {:.0} kWh eléctricos estimados en el periodo, latitud {:.3} -> {} y {}",
        reports.len(),
        pts.len(),
        in_planes,
        area,
        useful,
        job.roofs.min_kwh,
        energy,
        sun.latitude,
        job.output.display(),
        tif.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una cubierta a dos aguas de 20 × 10 m con la cumbrera en y = 5 (de este a oeste), de 5 m de
    /// alero y 30° de pendiente; sus puntos a 0,25 m.
    fn gable() -> Vec<[f64; 3]> {
        let mut v = Vec::new();
        for ix in 0..80 {
            for iy in 0..40 {
                let (x, y) = (f64::from(ix) * 0.25 + 0.125, f64::from(iy) * 0.25 + 0.125);
                let z = 5.0 + (30f64.to_radians().tan()) * (5.0 - (y - 5.0).abs());
                v.push([x, y, z]);
            }
        }
        v
    }

    #[test]
    fn a_gable_roof_gives_two_planes_with_their_slope_and_aspect() {
        let pts = gable();
        let planes = segment(&pts, &RoofParams::default()).unwrap();
        assert_eq!(planes.len(), 2, "{} planos", planes.len());
        let mut aspects: Vec<f64> = planes.iter().map(Plane::aspect).collect();
        aspects.sort_by(f64::total_cmp);
        for p in &planes {
            assert!((p.slope() - 30.0).abs() < 1.0, "{}", p.slope());
            assert!(p.points.len() > 1300);
        }
        // el plano del sur (y < 5) sube hacia el norte: mira al sur
        assert!(
            (aspects[0] - 0.0).abs() < 2.0 || (aspects[0] - 360.0).abs() < 2.0,
            "{aspects:?}"
        );
        assert!((aspects[1] - 180.0).abs() < 2.0, "{aspects:?}");
    }

    #[test]
    fn the_south_plane_gets_more_energy_and_the_area_is_the_real_one() {
        let pts = gable();
        let params = RoofParams {
            min_kwh: 800.0,
            ..RoofParams::default()
        };
        let planes = segment(&pts, &params).unwrap();
        // el modelo de superficie: la cubierta en sus celdas y el suelo a 0 alrededor
        let mut dsm = Grid::new(-5.0, -5.0, 0.5, 60, 40).unwrap();
        dsm.data.fill(0.0);
        for q in &pts {
            if let Some(i) = dsm.index(q[0], q[1]) {
                dsm.data[i] = dsm.data[i].max(q[2] as f32);
            }
        }
        let sun = SolarParams {
            latitude: 40.0,
            longitude: 0.0,
            day_step: 15,
            step_min: 60,
            radius: 40.0,
            ..SolarParams::default()
        };
        let (reports, irradiation) = analyse(&pts, &planes, &dsm, &sun, &params).unwrap();
        assert_eq!(reports.len(), 2);
        let south = reports
            .iter()
            .find(|r| (r.aspect - 180.0).abs() < 5.0)
            .unwrap();
        let north = reports
            .iter()
            .find(|r| r.aspect < 5.0 || r.aspect > 355.0)
            .unwrap();
        // 20 × 5 m en planta cada uno, entre cos 30° (el plano pierde la franja de la arista, donde
        // el entorno de un punto abarca las dos vertientes)
        let real = 100.0 / 30f64.to_radians().cos();
        assert!((south.area - real).abs() < 0.15 * real, "{}", south.area);
        assert!((north.area - real).abs() < 0.15 * real, "{}", north.area);
        assert!(
            south.kwh_m2 > 1.3 * north.kwh_m2,
            "{} frente a {}",
            south.kwh_m2,
            north.kwh_m2
        );
        assert!(south.useful > north.useful);
        assert!(south.energy > north.energy && north.energy >= 0.0);
        // el ráster solo tiene valores en las celdas del tejado
        let n = irradiation.data.iter().filter(|v| !v.is_nan()).count();
        assert!((700..=740).contains(&n), "{n}");
    }

    #[test]
    fn a_wall_is_not_a_roof_and_bad_arguments_are_refused() {
        // un muro: puntos en un plano vertical
        let mut wall = Vec::new();
        for ix in 0..60 {
            for iz in 0..40 {
                wall.push([f64::from(ix) * 0.25, 0.0, f64::from(iz) * 0.25]);
            }
        }
        assert!(segment(&wall, &RoofParams::default()).unwrap().is_empty());
        for bad in [
            RoofParams {
                radius: 0.0,
                ..RoofParams::default()
            },
            RoofParams {
                angle: 60.0,
                ..RoofParams::default()
            },
            RoofParams {
                min_points: 1,
                ..RoofParams::default()
            },
            RoofParams {
                efficiency: 1.5,
                ..RoofParams::default()
            },
            RoofParams {
                losses: 1.0,
                ..RoofParams::default()
            },
        ] {
            assert!(segment(&gable(), &bad).is_err());
        }
    }
}

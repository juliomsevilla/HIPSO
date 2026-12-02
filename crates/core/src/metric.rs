//! Medidas en metros sobre datos en grados: una capa en coordenadas geográficas se lleva a su
//! huso UTM para medir o construir, y el resultado vuelve a su sistema.

use std::borrow::Cow;
use std::path::Path;

use hipso_crs::Transformer;

use crate::view::VectorData;
use crate::{Error, Result};

pub struct Metric {
    pub from: u16,
    pub to: u16,
    forward: Transformer,
    back: Transformer,
}

impl Metric {
    /// `None` si el sistema no se declara geográfico ni Web Mercator o la extensión no son coordenadas válidas: en esos casos las
    /// medidas se toman en las unidades de los datos. `bounds` es `[x mín, y mín, x máx, y máx]`.
    pub fn new(epsg: Option<u16>, bounds: [f64; 4]) -> Option<Self> {
        let from = epsg.filter(|e| crate::crs::is_geographic(*e) || *e == 3857)?;
        let (cx, cy) = ((bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0);
        // Web Mercator infla las superficies (×1,7 a 40° de latitud): se mide en el huso UTM del centro
        // 20 037 508 m es la mitad de la vuelta al mundo en Web Mercator
        if from == 3857 && (cx.abs() > 20_037_508.35 || cy.abs() > 20_048_966.11) {
            return None;
        }
        let (lon, lat) = if from == 3857 {
            crate::reproject::transformer(3857, 4326).ok()?.transform(cx, cy).ok()?
        } else {
            (cx, cy)
        };
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return None;
        }
        let zone = (((lon + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60) as u16;
        let to = match (from, lat >= 0.0) {
            // ETRS89 conserva su datum en los husos europeos
            (4258, true) if (28..=38).contains(&zone) => 25800 + zone,
            (_, true) => 32600 + zone,
            (_, false) => 32700 + zone,
        };
        Some(Self {
            from,
            to,
            forward: crate::reproject::transformer(from, to).ok()?,
            back: crate::reproject::transformer(to, from).ok()?,
        })
    }

    pub fn of(path: &Path, bounds: [f64; 4]) -> Option<Self> {
        Self::new(crate::crs::epsg_of(path), bounds)
    }

    pub fn note(&self) -> String {
        let origen = if self.from == 3857 { "en Web Mercator" } else { "en grados" };
        format!(
            "la capa está {origen} (EPSG:{}): las medidas se toman en metros (EPSG:{}) y el resultado vuelve a su sistema",
            self.from, self.to
        )
    }

    /// Un punto que no se puede transformar queda sin valor (`NaN`).
    pub fn point(&self, p: [f64; 2]) -> [f64; 2] {
        self.forward.transform(p[0], p[1]).map_or([f64::NAN; 2], |(x, y)| [x, y])
    }

    pub fn unpoint(&self, p: [f64; 2]) -> [f64; 2] {
        self.back.transform(p[0], p[1]).map_or([f64::NAN; 2], |(x, y)| [x, y])
    }

    pub fn parts<'a>(&self, parts: &'a [Vec<[f64; 2]>]) -> Cow<'a, [Vec<[f64; 2]>]> {
        Cow::Owned(parts.iter().map(|r| r.iter().map(|p| self.point(*p)).collect()).collect())
    }

    /// La extensión en metros que cubre una en grados: sus lados se curvan al proyectarse, así que
    /// se recorren y no bastan las esquinas.
    pub fn extent(&self, b: [f64; 4]) -> [f64; 4] {
        const STEPS: u32 = 32;
        let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for k in 0..=STEPS {
            let t = f64::from(k) / f64::from(STEPS);
            let (x, y) = (b[0] + (b[2] - b[0]) * t, b[1] + (b[3] - b[1]) * t);
            for p in [[x, b[1]], [x, b[3]], [b[0], y], [b[2], y]] {
                let q = self.point(p);
                out = [out[0].min(q[0]), out[1].min(q[1]), out[2].max(q[0]), out[3].max(q[1])];
            }
        }
        out
    }

    /// Pasa a grados las coordenadas guardadas en dos campos de la tabla.
    pub fn unpoint_fields(&self, d: &mut VectorData, x: &str, y: &str) -> Result<()> {
        let find = |name: &str| d.fields.iter().position(|f| f == name);
        let (Some(i), Some(j)) = (find(x), find(y)) else { return Ok(()) };
        for row in 0..d.features.len() {
            let [lon, lat] = self.unpoint([d.num[row][i], d.num[row][j]]);
            d.set_value(row, i, &format!("{lon:.8}")).map_err(Error::Param)?;
            d.set_value(row, j, &format!("{lat:.8}")).map_err(Error::Param)?;
        }
        Ok(())
    }

    pub fn project(&self, d: &VectorData) -> Result<VectorData> {
        let mut out = d.clone();
        crate::reproject::vector_data(&mut out, self.from, self.to)?;
        Ok(out)
    }

    /// Devuelve al sistema geográfico unos datos medidos en metros.
    pub fn restore(&self, d: &mut VectorData) -> Result<()> {
        crate::reproject::vector_data(d, self.to, self.from)
    }

    pub fn polygons(&self, g: &geo::MultiPolygon<f64>, back: bool) -> Result<geo::MultiPolygon<f64>> {
        use geo::MapCoords;
        g.try_map_coords(|c| {
            let p = if back { self.unpoint([c.x, c.y]) } else { self.point([c.x, c.y]) };
            if p[0].is_finite() && p[1].is_finite() {
                Ok(geo::Coord { x: p[0], y: p[1] })
            } else {
                Err(Error::Param(format!("un vértice cae fuera del sistema EPSG:{}", if back { self.from } else { self.to })))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_declared_degrees_are_measured_in_metres() {
        let galicia = [-8.5, 42.0, -7.5, 43.0];
        assert_eq!(Metric::new(Some(4326), galicia).map(|m| m.to), Some(32629));
        assert_eq!(Metric::new(Some(4258), galicia).map(|m| m.to), Some(25829));
        assert_eq!(Metric::new(Some(4326), [151.0, -34.0, 151.2, -33.8]).map(|m| m.to), Some(32756));
        assert!(Metric::new(Some(25829), [500_000.0, 4_700_000.0, 501_000.0, 4_701_000.0]).is_none());
        assert!(Metric::new(None, galicia).is_none());
        assert!(Metric::new(Some(4326), [500_000.0, 4_700_000.0, 501_000.0, 4_701_000.0]).is_none());
    }

    #[test]
    fn web_mercator_is_measured_in_the_utm_zone_of_its_centre() {
        // el centro de Madrid en 3857: x = -412 000, y = 4 925 000
        let m = Metric::new(Some(3857), [-412_100.0, 4_924_900.0, -411_900.0, 4_925_100.0]).expect("Web Mercator");
        assert_eq!((m.from, m.to), (3857, 32630));
        assert!(Metric::new(Some(3857), [1.0e9, 1.0e9, 1.0e9, 1.0e9]).is_none(), "fuera del mundo");
    }

    #[test]
    fn a_point_goes_to_metres_and_back() {
        let m = Metric::new(Some(4326), [-9.0, 42.0, -9.0, 42.0]).expect("geográfico");
        let p = [-8.25, 42.5];
        let utm = m.point(p);
        assert!((utm[0] - 561_600.0).abs() < 2_000.0 && utm[1] > 4_600_000.0, "{utm:?}");
        let back = m.unpoint(utm);
        assert!((back[0] - p[0]).abs() < 1e-8 && (back[1] - p[1]).abs() < 1e-8);
    }
}

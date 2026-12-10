//! La pila de variables: rásteres de distinta resolución, extensión y sistema de coordenadas
//! puestos sobre una única rejilla común, leídos por franjas para no cargar nunca la pila entera.
//!
//! La rejilla común la fija el usuario: la celda más fina, la más gruesa o una dada; la extensión,
//! la zona que cubren todos (intersección) o la que cubre alguno (unión); el sistema, el más
//! repetido entre los rásteres. Los valores se trasladan con el remuestreo que corresponde a cada
//! capa: promedio al reducir, bilineal al ampliar y valores intactos (más cercano o más frecuente)
//! en las capas de clases.

use std::path::PathBuf;

use rayon::prelude::*;

use crate::pyramid::Pyramid;
use crate::rastertools::{self, Dtype, Extent, Frame, Opened, RasterJob, Resample, Source};
use crate::{Error, Result, check_cancel};

/// Qué celda tiene la rejilla común.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellChoice {
    /// La del ráster de celda más pequeña: no pierde detalle, pero inventa valores en los gruesos.
    Finest,
    /// La del ráster de celda más grande: no inventa detalle y hace menos píxeles.
    Coarsest,
    Fixed(f64),
}

#[derive(Clone, Debug)]
pub struct StackSpec {
    pub layers: Vec<Source>,
    pub cell: CellChoice,
    pub extent: Extent,
    /// `None`: el sistema que más rásteres comparten (si empatan, el de la primera).
    pub epsg: Option<u16>,
    /// `None`: según cada capa.
    pub resample: Option<Resample>,
    /// Un valor de las entradas que significa «sin datos» (además de lo que declaren sus archivos).
    pub src_nodata: Option<f32>,
}

impl StackSpec {
    /// La pila que piden los textos de una orden o de una ventana: `cell` es `fine`, `coarse` o un
    /// número; `extent` es `intersection` o `union`.
    pub fn from_options(
        inputs: Vec<PathBuf>,
        cell: &str,
        extent: &str,
        epsg: Option<u16>,
        src_nodata: Option<f32>,
    ) -> Result<Self> {
        let mut spec = Self::new(
            inputs
                .into_iter()
                .map(|path| Source {
                    path,
                    bands: Vec::new(),
                })
                .collect(),
        );
        spec.cell = match cell.trim().to_lowercase().as_str() {
            "" | "fine" | "fina" => CellChoice::Finest,
            "coarse" | "gruesa" => CellChoice::Coarsest,
            n => match n.replace(',', ".").parse::<f64>() {
                Ok(v) if v > 0.0 => CellChoice::Fixed(v),
                _ => {
                    return Err(Error::Param(format!(
                        "la celda debe ser fine, coarse o un número positivo, no «{cell}»"
                    )));
                }
            },
        };
        spec.extent = if extent.trim().eq_ignore_ascii_case("union") {
            Extent::Union
        } else {
            Extent::Intersection
        };
        spec.epsg = epsg;
        spec.src_nodata = src_nodata;
        Ok(spec)
    }

    pub fn new(layers: Vec<Source>) -> Self {
        Self {
            layers,
            cell: CellChoice::Finest,
            extent: Extent::Intersection,
            epsg: None,
            resample: None,
            src_nodata: None,
        }
    }
}

pub struct Stack {
    opened: Vec<Opened>,
    how: Vec<Resample>,
    frame: Frame,
    job: RasterJob,
    pub epsg: Option<u16>,
    /// El nombre de cada variable: el de la banda si el archivo la nombra, y si no el del archivo.
    pub names: Vec<String>,
    /// El archivo de donde sale cada variable y su banda (de 1), para mostrar la correspondencia.
    pub origins: Vec<(String, usize)>,
    /// Lo que se decidió al igualar, para el registro.
    pub notes: Vec<String>,
}

/// El sistema del que más valores hay entre los rásteres; el de la primera entrada si empatan.
/// Pesa por tamaño y no por número de archivos porque los demás se reproyectan a él, y llevar un
/// ráster enorme al sistema de dos pequeños cuesta decenas de GB de temporal.
pub fn dominant_epsg(codes: &[Option<u16>], weights: &[u64]) -> Option<u16> {
    let mut count: Vec<(u16, u64)> = Vec::new();
    for (c, w) in codes.iter().zip(weights) {
        let Some(c) = c else { continue };
        match count.iter_mut().find(|e| e.0 == *c) {
            Some(e) => e.1 += w,
            None => count.push((*c, *w)),
        }
    }
    let top = count.iter().map(|e| e.1).max()?;
    count.iter().find(|e| e.1 == top).map(|e| e.0)
}

fn how_name(r: Resample) -> &'static str {
    match r {
        Resample::Nearest => "valor más cercano",
        Resample::Bilinear => "bilineal",
        Resample::Cubic => "cúbica",
        Resample::Average => "media de las celdas",
        Resample::Mode => "valor más frecuente",
    }
}

fn unique(names: &mut [String]) {
    for i in 0..names.len() {
        let mut n = 1;
        while names[..i].contains(&names[i]) {
            n += 1;
            names[i] = format!(
                "{}_{n}",
                names[i].trim_end_matches(|c: char| c == '_' || c.is_ascii_digit())
            );
        }
    }
}

impl Stack {
    pub fn open(spec: &StackSpec) -> Result<Stack> {
        if spec.layers.is_empty() {
            return Err(Error::Param("hace falta al menos un ráster".into()));
        }
        let mut notes = Vec::new();
        let heads: Vec<Pyramid> = spec
            .layers
            .iter()
            .map(|s| Pyramid::open(&s.path))
            .collect::<Result<_>>()?;
        let codes: Vec<Option<u16>> = heads.iter().map(|p| p.epsg).collect();
        let weights: Vec<u64> = heads
            .iter()
            .map(|p| {
                let l = p.levels[0];
                l.cols as u64 * l.rows as u64 * p.bands as u64
            })
            .collect();
        let epsg = spec.epsg.or_else(|| dominant_epsg(&codes, &weights));
        if let Some(e) = epsg {
            let same = codes.iter().filter(|c| **c == Some(e)).count();
            notes.push(format!(
                "sistema EPSG:{e} ({same} de {} rásteres{})",
                codes.len(),
                if spec.epsg.is_some() {
                    ", el pedido"
                } else {
                    ", el del ráster más grande"
                }
            ));
        }
        drop(heads);
        let mut job = RasterJob::new(spec.layers.clone(), PathBuf::new());
        job.extent = spec.extent;
        job.src_nodata = spec.src_nodata;
        job.resample = spec.resample.unwrap_or(Resample::Bilinear);
        let opened = rastertools::open_all_to(&job, epsg)?;
        for (s, c) in spec.layers.iter().zip(&codes) {
            if let (Some(c), Some(e)) = (c, epsg)
                && *c != e
            {
                notes.push(format!(
                    "«{}» estaba en EPSG:{c} y se ha llevado a EPSG:{e}",
                    crate::paths::stem(&s.path)
                ));
            }
        }
        let cells: Vec<f64> = opened.iter().map(|o| o.pyr.cell).collect();
        let cell = match spec.cell {
            CellChoice::Finest => cells.iter().copied().fold(f64::INFINITY, f64::min),
            CellChoice::Coarsest => cells.iter().copied().fold(0.0, f64::max),
            CellChoice::Fixed(c) => c,
        };
        if !(cell > 0.0 && cell.is_finite()) {
            return Err(Error::Param("la celda debe ser positiva".into()));
        }
        job.cell = Some(cell);
        let frame = rastertools::frame_of(&job, &opened)?;
        if frame.cols < 10 || frame.rows < 10 {
            let geographic = matches!(epsg, Some(4326 | 4258 | 4269 | 4230));
            return Err(Error::Param(format!(
                "la rejilla común sería de {} x {} píxeles: la celda de {} es demasiado grande para la zona{}",
                frame.cols,
                frame.rows,
                crate::paths::num_sig(frame.cell),
                if geographic {
                    " (el sistema es geográfico: la celda va en grados, 0,0009 son unos 100 m)"
                } else {
                    " (la celda va en las unidades del sistema)"
                }
            )));
        }
        notes.push(format!(
            "rejilla común de {} x {} píxeles de {} ({})",
            frame.cols,
            frame.rows,
            crate::paths::num_sig(frame.cell),
            match spec.cell {
                CellChoice::Finest => "la celda más fina",
                CellChoice::Coarsest => "la celda más gruesa",
                CellChoice::Fixed(_) => "la celda pedida",
            }
        ));
        let mut how = Vec::new();
        let mut names = Vec::new();
        let mut origins = Vec::new();
        for (s, o) in spec.layers.iter().zip(&opened) {
            let reducing = o.pyr.cell < frame.cell * (1.0 - 1e-9);
            let r = spec
                .resample
                .unwrap_or_else(|| rastertools::auto_resample(&o.pyr, reducing));
            if (o.pyr.cell - frame.cell).abs() > frame.cell * 1e-9 {
                notes.push(format!(
                    "«{}»: celda de {} a {} ({})",
                    crate::paths::stem(&s.path),
                    crate::paths::num_sig(o.pyr.cell),
                    crate::paths::num_sig(frame.cell),
                    how_name(r)
                ));
            }
            how.push(r);
            let stem = crate::paths::stem(&s.path);
            for &b in &o.bands {
                origins.push((stem.clone(), b + 1));
                let own = o.pyr.band_names.get(b).filter(|n| !n.is_empty());
                names.push(match own {
                    Some(n) => n.clone(),
                    None if o.bands.len() == 1 => stem.clone(),
                    None => format!("{stem}_b{}", b + 1),
                });
            }
        }
        unique(&mut names);
        Ok(Stack {
            opened,
            how,
            frame,
            job,
            epsg,
            names,
            origins,
            notes,
        })
    }

    pub fn cols(&self) -> usize {
        self.frame.cols
    }

    pub fn rows(&self) -> usize {
        self.frame.rows
    }

    pub fn cell(&self) -> f64 {
        self.frame.cell
    }

    pub fn n_vars(&self) -> usize {
        self.names.len()
    }

    /// Centro del píxel de la fila `r` y la columna `c`.
    pub fn center(&self, r: usize, c: usize) -> (f64, f64) {
        (
            self.frame.x0 + (c as f64 + 0.5) * self.frame.cell,
            self.frame.top - (r as f64 + 0.5) * self.frame.cell,
        )
    }

    /// El píxel que contiene el punto; `None` fuera de la rejilla.
    pub fn pixel_of(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        let (fc, fr) = (
            (x - self.frame.x0) / self.frame.cell,
            (self.frame.top - y) / self.frame.cell,
        );
        if fc < 0.0 || fr < 0.0 || fc >= self.frame.cols as f64 || fr >= self.frame.rows as f64 {
            None
        } else {
            Some((fr as usize, fc as usize))
        }
    }

    /// Caja de la rejilla: oeste, sur, este, norte.
    pub fn extent(&self) -> [f64; 4] {
        let f = &self.frame;
        [
            f.x0,
            f.top - f.rows as f64 * f.cell,
            f.x0 + f.cols as f64 * f.cell,
            f.top,
        ]
    }

    /// Filas que conviene pedir de una vez: unos 64 millones de muestras (256 MB) por franja. Los
    /// JPEG 2000 y los GeoTIFF por teselas se decodifican por teselas enteras, de unas mil filas:
    /// con franjas más bajas se decodificaría cada tesela decenas de veces. Cuando caben mil filas o
    /// más, la franja es un múltiplo de 1024 para que sus bordes sigan los de las teselas.
    pub fn block_rows(&self) -> usize {
        let rows = ((1usize << 26) / (self.frame.cols * self.n_vars().max(1))).clamp(8, 4096);
        if rows >= 1024 {
            rows / 1024 * 1024
        } else {
            rows
        }
    }

    /// Las variables de las filas `r0..r1`, de píxel en píxel (`(r1 - r0) * cols * n_vars`
    /// valores); NaN donde un ráster no tiene dato.
    pub fn block(&self, r0: usize, r1: usize) -> Result<Vec<f32>> {
        let f = &self.frame;
        let nv = self.n_vars();
        let mut out = vec![f32::NAN; (r1 - r0) * f.cols * nv];
        let mut base = 0;
        for (o, &how) in self.opened.iter().zip(&self.how) {
            check_cancel()?;
            if let Some(img) = rastertools::read_block(o, f, r0, r1, &self.job)? {
                out.par_chunks_mut(nv).enumerate().for_each(|(i, row)| {
                    let (r, c) = (r0 + i / f.cols, i % f.cols);
                    let (x, y) = (
                        f.x0 + (c as f64 + 0.5) * f.cell,
                        f.top - (r as f64 + 0.5) * f.cell,
                    );
                    for (k, &b) in o.bands.iter().enumerate() {
                        row[base + k] = rastertools::sample(&img, b, x, y, f.cell, how);
                    }
                });
            }
            base += o.bands.len();
        }
        Ok(out)
    }

    /// Las variables en los píxeles dados `(fila, columna)`, en su orden (`n × n_vars`). Solo lee
    /// las franjas que contienen alguno.
    pub fn values_at(&self, pixels: &[(usize, usize)]) -> Result<Vec<f32>> {
        let nv = self.n_vars();
        let mut out = vec![f32::NAN; pixels.len() * nv];
        let mut order: Vec<usize> = (0..pixels.len()).collect();
        order.sort_by_key(|&i| pixels[i].0);
        let f = &self.frame;
        // las muestras están dispersas: leer franjas altas (los JPEG 2000 de Sentinel-2 se
        // decodifican por teselas de 1024 filas) cuesta mucho menos que leer una franja por muestra
        let bands: usize = self.opened.iter().map(|o| o.bands.len()).sum();
        let budget_rows = (1usize << 28) / (f.cols * bands.max(1) * 4);
        let step = budget_rows.clamp(self.block_rows().min(2048), 2048).max(1);
        let mut at = 0;
        while at < order.len() {
            check_cancel()?;
            let r0 = pixels[order[at]].0;
            let mut end = at;
            while end < order.len() && pixels[order[end]].0 < r0 + step {
                end += 1;
            }
            let r1 = pixels[order[end - 1]].0 + 1;
            let group = &order[at..end];
            let mut base = 0;
            for (o, &how) in self.opened.iter().zip(&self.how) {
                if let Some(img) = rastertools::read_block(o, f, r0, r1, &self.job)? {
                    for &i in group {
                        let (r, c) = pixels[i];
                        let (x, y) = self.center(r, c);
                        for (k, &b) in o.bands.iter().enumerate() {
                            out[i * nv + base + k] =
                                rastertools::sample(&img, b, x, y, f.cell, how);
                        }
                    }
                }
                base += o.bands.len();
            }
            at = end;
        }
        Ok(out)
    }

    /// Cómo se escribe un ráster sobre la rejilla común.
    pub fn out_spec(
        &self,
        bands: usize,
        dtype: Dtype,
        nodata: f32,
        categorical: bool,
        band_names: Vec<String>,
    ) -> crate::tiled::Spec {
        let f = &self.frame;
        crate::tiled::Spec {
            cols: f.cols,
            rows: f.rows,
            bands,
            dtype,
            cell: f.cell,
            x0: f.x0,
            top: f.top,
            epsg: self.epsg,
            nodata,
            compression: crate::tiled::auto_compression(dtype, bands),
            nearest: categorical,
            bigtiff: false,
            band_names,
            dataset_xml: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_with_most_values_wins_and_a_tie_goes_to_the_first() {
        assert_eq!(
            dominant_epsg(&[Some(4326), Some(25830), Some(25830)], &[1, 1, 1]),
            Some(25830)
        );
        assert_eq!(
            dominant_epsg(&[Some(25829), Some(25830), Some(25830)], &[100, 1, 1]),
            Some(25829)
        );
        assert_eq!(dominant_epsg(&[Some(4326), Some(25830)], &[1, 1]), Some(4326));
        assert_eq!(dominant_epsg(&[None, Some(25829), None], &[1, 1, 1]), Some(25829));
        assert_eq!(dominant_epsg(&[None, None], &[1, 1]), None);
    }

    #[test]
    fn repeated_names_are_made_unique() {
        let mut n = vec!["B4".to_string(), "B4".to_string(), "B4".to_string()];
        unique(&mut n);
        assert_eq!(n, ["B4", "B_2", "B_3"]);
    }

    fn layer(
        dir: &std::path::Path,
        name: &str,
        g: &crate::grid::Grid,
        epsg: u16,
    ) -> Result<Source> {
        let p = dir.join(name);
        g.write_tiff(&p, Some(epsg))?;
        Ok(Source {
            path: p,
            bands: Vec::new(),
        })
    }

    #[test]
    fn three_rasters_with_other_cell_extent_and_system_share_one_grid() -> Result<()> {
        use crate::grid::Grid;
        let dir = std::env::temp_dir().join(format!("hipso_ml_frame_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // A y B en EPSG:25830; C, en grados, cae sobre la misma zona (Soria, 41,6 N)
        let mut a = Grid::new(500_000.0, 4_605_000.0, 10.0, 200, 200)?;
        a.data.fill(1.0);
        let mut b = Grid::new(500_500.0, 4_605_500.0, 20.0, 100, 100)?;
        b.data.fill(2.0);
        let mut c = Grid::new(-3.01, 41.585, 0.0002, 200, 200)?;
        c.data.fill(3.0);
        let layers = vec![
            layer(&dir, "a.tif", &a, 25830)?,
            layer(&dir, "b.tif", &b, 25830)?,
            layer(&dir, "c.tif", &c, 4326)?,
        ];
        let fine = Stack::open(&StackSpec::new(layers.clone()))?;
        assert_eq!(fine.epsg, Some(25830));
        assert_eq!(fine.cell(), 10.0);
        assert_eq!(fine.names, ["a", "b", "c"]);
        let mut coarse_spec = StackSpec::new(layers.clone());
        coarse_spec.cell = CellChoice::Coarsest;
        let coarse = Stack::open(&coarse_spec)?;
        assert!(coarse.cell() >= 20.0 && coarse.cols() < fine.cols());
        // la intersección es más pequeña que cada ráster y todas las variables tienen dato en ella
        assert!(fine.cols() <= 200 && fine.rows() <= 200);
        let mid = fine.block(fine.rows() / 2, fine.rows() / 2 + 1)?;
        let nv = fine.n_vars();
        let px = &mid[(fine.cols() / 2) * nv..(fine.cols() / 2 + 1) * nv];
        assert_eq!(px[0], 1.0);
        assert_eq!(px[1], 2.0);
        assert!((px[2] - 3.0).abs() < 1e-4, "{px:?}");
        let at = fine.values_at(&[(fine.rows() / 2, fine.cols() / 2)])?;
        assert_eq!(at, px);
        // con la unión, fuera de B no hay dato pero sí de A
        let mut union = StackSpec::new(layers);
        union.extent = Extent::Union;
        let u = Stack::open(&union)?;
        assert!(u.cols() > fine.cols());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

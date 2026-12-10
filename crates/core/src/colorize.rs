//! Color de cada punto a partir de una imagen del mismo lugar (una ortofoto, normalmente): cada
//! punto toma el rojo, el verde y el azul del píxel en que cae, y también el infrarrojo cercano
//! cuando el formato de la nube lo guarda (8 y 10) y la imagen tiene esa banda.
//!
//! Los formatos de punto sin color se escriben en el más cercano que lo tiene: 0 y 1 pasan a 7 (LAS
//! 1.4: se conserva todo atributo, la clase recibe un byte entero), 6 pasa a 7. Los formatos 4 y 9
//! (formas de onda) no se convierten. La imagen se lee una vez por nube, solo sobre la extensión de
//! la nube; una ventana demasiado grande para la memoria se lee de una vista reducida más gruesa, y
//! el informe lo dice.

use std::path::{Path, PathBuf};

use crate::las::{Reader, Writer, WriterOptions};
use crate::pyramid::Pyramid;
use crate::{Error, Result};

/// Máximo de píxeles de la ventana leída de la imagen (unos 1,2 GB con tres bandas).
const MAX_PIXELS: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct ColorizeJob {
    /// La imagen (GeoTIFF, JPEG 2000…) en el sistema de coordenadas de la nube.
    pub image: PathBuf,
    /// Bandas de la imagen (desde 1) para rojo, verde y azul.
    pub rgb: [usize; 3],
    pub nir: Option<usize>,
    /// Cada nube y adónde va su copia coloreada.
    pub inputs: Vec<(PathBuf, PathBuf)>,
    /// Los puntos que la imagen no cubre conservan el color que tenían (si no, quedan negros).
    pub keep_outside: bool,
}

/// Dónde guarda cada formato su color.
fn rgb_at(format: u8) -> Option<usize> {
    match format {
        2 => Some(20),
        3 | 5 => Some(28),
        7 | 8 | 10 => Some(30),
        _ => None,
    }
}

/// El formato en que se escribe una nube: el suyo si tiene color o, si no, el más cercano que lo
/// tiene.
fn coloured_format(format: u8) -> Result<u8> {
    match format {
        2 | 3 | 5 | 7 | 8 | 10 => Ok(format),
        0 | 1 | 6 => Ok(7),
        f => Err(Error::Unsupported(format!(
            "formato de punto {f} (con forma de onda): no se puede añadir color; conviértelo antes a otro formato"
        ))),
    }
}

/// El registro del formato `old` en el formato `new` (solo las conversiones de
/// [`coloured_format`]).
fn convert(old: u8, new: u8, rec: &[u8], out: &mut Vec<u8>) {
    if old == new {
        out.clear();
        out.extend_from_slice(rec);
    } else if old == 6 {
        // 7 es 6 con el color tras sus 30 bytes; siguen los atributos adicionales
        out.clear();
        out.extend_from_slice(&rec[..30.min(rec.len())]);
        out.extend_from_slice(&[0; 6]);
        out.extend_from_slice(rec.get(30..).unwrap_or(&[]));
    } else {
        crate::las::upgrade_record(old, new, rec, out);
    }
}

/// Por cuánto se multiplica una muestra de la imagen para llevarla a los 16 bits del color de LAS.
/// El tipo de dato no basta: hay imágenes de decimales, o de 16 bits, con valores de 0 a 255, y
/// copiados tal cual dejan la nube negra.
fn colour_scale(bits: u8, samples: impl Iterator<Item = f32>) -> f32 {
    if bits <= 8 {
        return 257.0;
    }
    let (mut top, mut fraction) = (0.0f32, false);
    for v in samples.filter(|v| v.is_finite()) {
        top = top.max(v);
        fraction |= v.fract() != 0.0;
    }
    if top <= 1.0 && fraction {
        65535.0
    } else if top <= 255.0 {
        257.0
    } else {
        1.0
    }
}

fn to_u16(v: f32, scale: f32) -> u16 {
    (v * scale).round().clamp(0.0, 65535.0) as u16
}

/// Colorea una nube; devuelve los puntos coloreados, los que quedaron sin colorear y una nota sobre
/// la resolución usada.
fn colour_one(
    pyr: &Pyramid,
    job: &ColorizeJob,
    input: &Path,
    output: &Path,
) -> Result<(u64, u64, Option<f64>, f32)> {
    let r = Reader::open(input)?;
    if let (Some(a), Some(b)) = (r.header.epsg, pyr.epsg)
        && a != b
    {
        return Err(Error::Param(format!(
            "{} está en EPSG {a} y la imagen en EPSG {b}: pasa una de las dos al sistema de la otra",
            input.display()
        )));
    }
    let old = r.header.format;
    let new = coloured_format(old)?;
    let b = r.header.bounds;
    let win = [
        b[0] - pyr.cell,
        b[1] - pyr.cell,
        b[3] + pyr.cell,
        b[4] + pyr.cell,
    ];
    // el nivel más fino cuya ventana cabe en el presupuesto de memoria
    let px = |level: usize| {
        let c = pyr.cell_at(level);
        (((win[2] - win[0]) / c).ceil() * ((win[3] - win[1]) / c).ceil()).max(0.0) as u64
    };
    let level = (0..pyr.levels.len())
        .find(|&l| px(l) <= MAX_PIXELS)
        .unwrap_or(pyr.levels.len() - 1);
    let img = pyr.read(level, win)?;
    let coarse = (level > 0).then(|| pyr.cell_at(level));
    for &band in job.rgb.iter().chain(job.nir.iter()) {
        if band == 0 || band > img.bands.len() {
            return Err(Error::Param(format!(
                "la imagen tiene {} banda(s): no existe la banda {band}",
                img.bands.len()
            )));
        }
    }
    let template = if new == old {
        Reader::open(input)?
    } else {
        Reader::open(input)?.upgraded(new)
    };
    crate::paths::ensure_parent(output)?;
    let mut w = Writer::create_with(output, &template, &WriterOptions::default())?;
    let at = rgb_at(new).unwrap_or(30);
    let nir = job.nir.filter(|_| matches!(new, 8 | 10));
    let scale = colour_scale(
        pyr.bits,
        job.rgb
            .iter()
            .chain(nir.iter())
            .flat_map(|&b| img.bands[b - 1].iter().copied()),
    );
    let top = img.y0 + img.rows as f64 * img.cell;
    let (mut done, mut missed) = (0u64, 0u64);
    let rec_len = usize::from(r.header.record_len);
    let mut out = Vec::with_capacity(rec_len + 8);
    r.scan_raw(|bytes| {
        for rec in bytes.chunks_exact(rec_len) {
            convert(old, new, rec, &mut out);
            let pixel = r.decode(rec).and_then(|p| {
                let (c, row) = (
                    ((p.x - img.x0) / img.cell).floor(),
                    ((top - p.y) / img.cell).floor(),
                );
                (c >= 0.0 && row >= 0.0 && (c as usize) < img.cols && (row as usize) < img.rows)
                    .then(|| row as usize * img.cols + c as usize)
            });
            let values = pixel.and_then(|i| {
                let v: Vec<f32> = job.rgb.iter().map(|&b| img.bands[b - 1][i]).collect();
                v.iter().all(|x| x.is_finite()).then_some((i, v))
            });
            match values {
                Some((i, v)) => {
                    for (k, x) in v.iter().enumerate() {
                        out[at + 2 * k..at + 2 * k + 2]
                            .copy_from_slice(&to_u16(*x, scale).to_le_bytes());
                    }
                    if let Some(n) = nir {
                        let x = img.bands[n - 1][i];
                        if x.is_finite() {
                            out[at + 6..at + 8].copy_from_slice(&to_u16(x, scale).to_le_bytes());
                        }
                    }
                    done += 1;
                }
                None => {
                    if !job.keep_outside {
                        out[at..at + 6].fill(0);
                    }
                    missed += 1;
                }
            }
            w.write(&out)?;
        }
        Ok(())
    })?;
    w.finish()?;
    Ok((done, missed, coarse, scale))
}

pub fn run(job: &ColorizeJob) -> Result<String> {
    if job.inputs.is_empty() {
        return Err(Error::Param("no hay nube de entrada".into()));
    }
    let pyr = Pyramid::open(&job.image)?;
    if pyr.bands < 3 && job.rgb.iter().any(|&b| b > pyr.bands) {
        return Err(Error::Param(format!(
            "la imagen tiene {} banda(s): para colorear hacen falta tres (rojo, verde y azul)",
            pyr.bands
        )));
    }
    let mut lines = Vec::new();
    for (input, output) in &job.inputs {
        crate::check_cancel()?;
        let (done, missed, coarse, scale) = colour_one(&pyr, job, input, output)?;
        let mut line = format!("{done} puntos coloreados");
        if missed > 0 {
            line.push_str(&format!(", {missed} fuera de la imagen (sin color)"));
        }
        if let Some(c) = coarse {
            line.push_str(&format!(
                " (la nube es muy extensa: se usó la imagen reducida a {} m de píxel)",
                crate::paths::num(c)
            ));
        }
        if pyr.bits > 8 && scale > 1.0 {
            let top = if scale > 257.0 { "1" } else { "255" };
            line.push_str(&format!(
                " (los valores de la imagen van de 0 a {top}: se han llevado a la escala de color de LAS)"
            ));
        }
        lines.push(format!("{line}: {}", output.display()));
    }
    if pyr.epsg.is_none() {
        lines.push(
            "Aviso: la imagen no declara su sistema de coordenadas: se ha supuesto el de la nube"
                .into(),
        );
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiled::{Compression, Spec};

    #[test]
    fn the_scale_follows_the_values_and_not_only_the_type() {
        let k = |bits, v: &[f32]| colour_scale(bits, v.iter().copied());
        assert_eq!(k(8, &[0.0, 200.0]), 257.0);
        assert_eq!(k(32, &[0.0, 128.5, 255.0]), 257.0);
        assert_eq!(k(32, &[0.0, 0.5, 1.0, f32::NAN]), 65535.0);
        assert_eq!(k(16, &[0.0, 200.0]), 257.0);
        assert_eq!(k(16, &[0.0, 4000.0]), 1.0);
        assert_eq!(k(32, &[12.0, 60000.0]), 1.0);
    }

    #[test]
    fn points_take_the_colour_of_their_pixel() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("el_colorize_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // una imagen de 20 x 20 m de píxeles de 1 m: el rojo sube hacia el este, el verde hacia el
        // norte, el azul 7
        let img = dir.join("orto.tif");
        let spec = Spec {
            cols: 20,
            rows: 20,
            bands: 3,
            dtype: crate::rastertools::Dtype::U8,
            cell: 1.0,
            x0: 1000.0,
            top: 2020.0,
            epsg: Some(25830),
            nodata: 0.0,
            compression: Compression::Deflate,
            nearest: false,
            bigtiff: false,
            band_names: Vec::new(),
            dataset_xml: String::new(),
        };
        crate::tiled::write(&img, spec, 20, |r0, r1| {
            let mut v = Vec::new();
            for r in r0..r1 {
                for c in 0..20 {
                    v.extend([10.0 * c as f32 + 5.0, 10.0 * (19 - r) as f32 + 5.0, 7.0]);
                }
            }
            Ok(v)
        })?;
        // una nube de formato 1 (sin color) con puntos en píxeles conocidos y uno fuera
        let tpl = crate::ply::template(&dir, 0, 0.01, [1000.0, 2000.0, 0.0], Some(25830))?;
        let cloud = dir.join("nube.las");
        let mut w = Writer::create(&cloud, &tpl)?;
        for (x, y) in [(1000.5, 2000.5), (1012.5, 2017.5), (1050.0, 2050.0)] {
            let mut rec = vec![0u8; 20];
            let xi = ((x - 1000.0) / 0.01f64).round() as i32;
            let yi = ((y - 2000.0) / 0.01f64).round() as i32;
            rec[0..4].copy_from_slice(&xi.to_le_bytes());
            rec[4..8].copy_from_slice(&yi.to_le_bytes());
            rec[14] = 0x09;
            rec[15] = 2;
            w.write(&rec)?;
        }
        w.finish()?;
        let out = dir.join("nube_rgb.las");
        let job = ColorizeJob {
            image: img,
            rgb: [1, 2, 3],
            nir: None,
            inputs: vec![(cloud, out.clone())],
            keep_outside: false,
        };
        let text = run(&job)?;
        assert!(text.contains("2 puntos coloreados"), "{text}");
        let r = Reader::open(&out)?;
        // el formato 0 no tiene color: se escribe como 7
        assert_eq!(r.header.format, 7);
        let rec_len = usize::from(r.header.record_len);
        let mut got = Vec::new();
        r.scan_raw(|bytes| {
            for rec in bytes.chunks_exact(rec_len) {
                let p = r.decode(rec);
                got.push((p.map(|p| p.class), r.decode_extra(rec).rgb));
            }
            Ok(())
        })?;
        assert_eq!(got[0], (Some(2), Some([5 * 257, 5 * 257, 7 * 257])));
        assert_eq!(got[1], (Some(2), Some([125 * 257, 175 * 257, 7 * 257])));
        assert_eq!(got[2].1, Some([0, 0, 0]));
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

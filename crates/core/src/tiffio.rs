//! Lo común a los lectores de GeoTIFF: cuánta memoria puede pedir un archivo y dónde está la esquina
//! de su primer píxel.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use tiff::decoder::{Decoder, Limits};
use tiff::tags::Tag;

use crate::{Error, Result};

/// Lo que se puede descomprimir de cualquier archivo, por pequeño que sea.
const FLOOR: u64 = 256 << 20;
/// La mayor compresión creíble: Deflate y LZW no pasan de unas 1400 veces.
const RATIO: u64 = 1500;
/// El tope absoluto: las celdas de la mayor rejilla admitida en ocho bytes.
const CEILING: u64 = 8 << 32;

/// Los límites de un archivo de `len` bytes. Una cabecera dañada que declare una imagen enorme da un
/// error en lugar de una reserva de memoria que cierra el programa.
pub fn limits(len: u64) -> Limits {
    let bytes = len.saturating_mul(RATIO).clamp(FLOOR, CEILING);
    let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
    let mut l = Limits::default();
    l.decoding_buffer_size = bytes;
    l.intermediate_buffer_size = bytes;
    // las tablas de teselas ocupan lo que ocupen en el archivo, nunca mucho más que él
    l.ifd_value_size = usize::try_from(len.max(64 << 20)).unwrap_or(usize::MAX);
    l
}

/// Un archivo TIFF cuyas imágenes con paleta se leen como de un solo canal. La biblioteca `tiff`
/// rechaza la interpretación fotométrica «paleta» aunque los píxeles sean simples índices de 8 bits,
/// que es justo lo que llevan los mapas de clases (ESA WorldCover, CORINE, SIGPAC...). Se lee como
/// «negro es cero» cambiando al vuelo ese valor de la cabecera, sin tocar el archivo.
pub struct PaletteAsGray {
    file: File,
    pos: u64,
    patches: Vec<u64>,
}

impl PaletteAsGray {
    pub fn new(mut file: File) -> std::io::Result<Self> {
        let patches = palette_tags(&mut file).unwrap_or_default();
        file.seek(SeekFrom::Start(0))?;
        Ok(Self { file, pos: 0, patches })
    }
}

/// Las posiciones del byte que vale 3 en cada etiqueta «interpretación fotométrica» (262) con
/// paleta, en todas las imágenes del archivo (la principal y sus reducciones).
fn palette_tags(f: &mut File) -> std::io::Result<Vec<u64>> {
    let mut head = [0u8; 16];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut head[..8])?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Ok(Vec::new()),
    };
    let u16_at = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let u32_at = |b: &[u8]| {
        let a = [b[0], b[1], b[2], b[3]];
        if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) }
    };
    let u64_at = |b: &[u8]| {
        let a = [b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]];
        if le { u64::from_le_bytes(a) } else { u64::from_be_bytes(a) }
    };
    let big = u16_at(&head[2..4]) == 43;
    let mut next = if big {
        f.read_exact(&mut head[8..16])?;
        u64_at(&head[8..16])
    } else {
        u64::from(u32_at(&head[4..8]))
    };
    let (count_len, entry_len, value_at) = if big { (8usize, 20usize, 12u64) } else { (2, 12, 8) };
    let mut out = Vec::new();
    let mut seen = 0;
    while next != 0 && seen < 64 {
        seen += 1;
        f.seek(SeekFrom::Start(next))?;
        let mut cnt = [0u8; 8];
        f.read_exact(&mut cnt[..count_len])?;
        let n = if big { u64_at(&cnt) } else { u64::from(u16_at(&cnt)) };
        if n > 4096 {
            break;
        }
        let mut raw = vec![0u8; n as usize * entry_len];
        f.read_exact(&mut raw)?;
        for (i, e) in raw.chunks_exact(entry_len).enumerate() {
            // tipo SHORT (3) con un valor: 3 es «paleta»
            if u16_at(&e[0..2]) == 262 && u16_at(&e[2..4]) == 3 && u16_at(&e[value_at as usize..]) == 3 {
                let at = next + count_len as u64 + (i * entry_len) as u64 + value_at;
                out.push(if le { at } else { at + 1 });
            }
        }
        let mut nb = [0u8; 8];
        f.read_exact(&mut nb[..if big { 8 } else { 4 }])?;
        next = if big { u64_at(&nb) } else { u64::from(u32_at(&nb)) };
    }
    Ok(out)
}

impl Read for PaletteAsGray {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        let (from, to) = (self.pos, self.pos + n as u64);
        for &at in &self.patches {
            if at >= from && at < to {
                buf[(at - from) as usize] = 1;
            }
        }
        self.pos = to;
        Ok(n)
    }
}

impl Seek for PaletteAsGray {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = self.file.seek(to)?;
        Ok(self.pos)
    }
}

/// El lector de un archivo TIFF: lo que reciben los decodificadores de esta biblioteca.
pub type TiffReader = BufReader<PaletteAsGray>;

/// Un decodificador de `path` con los límites que corresponden a su tamaño.
pub fn open(path: &Path) -> Result<Decoder<TiffReader>> {
    let file = crate::open_file(path)?;
    let len = file.metadata()?.len();
    Ok(Decoder::new(BufReader::new(PaletteAsGray::new(file)?))
        .map_err(|e| Error::Format(format!("{}: {e}", path.display())))?
        .with_limits(limits(len)))
}

/// La escala de píxel de un GeoTIFF. Un archivo con el sur arriba o girado la lleva en una matriz de
/// transformación en lugar de en la escala: se dice qué hacer con él en vez de fallar con el nombre
/// de una etiqueta.
pub fn pixel_scale<R: Read + Seek>(d: &mut Decoder<R>, path: &Path) -> Result<Vec<f64>> {
    match d.get_tag_f64_vec(Tag::ModelPixelScaleTag) {
        Ok(v) => Ok(v),
        Err(e) => {
            if d.get_tag_f64_vec(Tag::ModelTransformationTag).is_ok() {
                Err(Error::Unsupported(format!(
                    "{}: el GeoTIFF está girado o con el sur arriba (lleva una matriz de transformación, no escala de píxel): no se lee. Reescríbelo orientado al norte con GDAL o QGIS: `gdalwarp entrada.tif salida.tif`",
                    path.display()
                )))
            } else {
                Err(Error::Format(format!("{}: GeoTIFF sin escala de píxel: {e}", path.display())))
            }
        }
    }
}

/// Avisa de un ráster que no declara valor vacío y tiene celdas con -9999, el valor habitual de «sin
/// dato»: se leen como datos y deforman estadísticas, curvas de nivel y derivadas.
pub fn warn_undeclared_nodata(path: &Path, declared: bool, values: impl Iterator<Item = f32>) {
    if declared {
        return;
    }
    let n = values.filter(|v| *v == -9999.0).count();
    if n > 0 {
        eprintln!(
            "aviso: {} no declara valor vacío y tiene {n} celdas con -9999: se leen como datos. Decláralo con `gdal_edit.py -a_nodata -9999 archivo.tif`",
            path.display()
        );
    }
}

/// La esquina superior izquierda de la imagen a partir de su punto de anclaje. Con el tipo de ráster
/// «punto» (GeoKey 1025 igual a 2) el anclaje es el centro del primer píxel.
pub fn corner<R: Read + Seek>(
    d: &mut Decoder<R>,
    tx: f64,
    ty: f64,
    sx: f64,
    sy: f64,
) -> (f64, f64) {
    let point = d
        .get_tag_u32_vec(Tag::GeoKeyDirectoryTag)
        .ok()
        .is_some_and(|k| {
            k.get(4..).is_some_and(|k| {
                k.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|e| e[0] == 1025 && e[1] == 0 && e[3] == 2)
            })
        });
    if point {
        (tx - sx / 2.0, ty + sy / 2.0)
    } else {
        (tx, ty)
    }
}

#[cfg(test)]
mod tests {
    use tiff::encoder::{TiffEncoder, colortype::Gray32Float};

    use super::*;
    use tiff::decoder::DecodingResult;
    use tiff::encoder::colortype;
    use crate::grid::Grid;

    /// Un GeoTIFF de 2 x 2 con celdas de 1 m y el tipo de ráster dado.
    fn write(path: &Path, kind: u16) -> Result<()> {
        let bad = |e: tiff::TiffError| Error::Format(e.to_string());
        let mut enc = TiffEncoder::new(File::create(path)?).map_err(bad)?;
        let mut img = enc.new_image::<Gray32Float>(2, 2).map_err(bad)?;
        let e = img.encoder();
        e.write_tag(Tag::ModelPixelScaleTag, &[1.0, 1.0, 0.0][..])
            .map_err(bad)?;
        e.write_tag(
            Tag::ModelTiepointTag,
            &[0.0, 0.0, 0.0, 500000.0, 4000000.0, 0.0][..],
        )
        .map_err(bad)?;
        e.write_tag(
            Tag::GeoKeyDirectoryTag,
            &[1u16, 1, 0, 1, 1025, 0, 1, kind][..],
        )
        .map_err(bad)?;
        img.write_data(&[1.0f32, 2.0, 3.0, 4.0]).map_err(bad)
    }

    #[test]
    fn a_point_raster_is_anchored_at_the_pixel_centre() -> Result<()> {
        for (kind, x0, y0) in [(1, 500000.0, 3999998.0), (2, 499999.5, 3999998.5)] {
            let p = std::env::temp_dir()
                .join(format!("hipso_tiffio_{kind}_{}.tif", std::process::id()));
            write(&p, kind)?;
            let g = Grid::read_tiff(&p)?;
            assert_eq!((g.x0, g.y0), (x0, y0));
            assert_eq!(Grid::read_extent(&p)?.0[0], x0);
            assert_eq!(crate::raster::read_image(&p)?.x0, x0);
            assert_eq!(crate::pyramid::Pyramid::open(&p)?.extent()[0], x0);
            std::fs::remove_file(&p)?;
        }
        Ok(())
    }

    #[test]
    fn a_small_file_cannot_ask_for_a_huge_image() {
        assert_eq!(limits(200).decoding_buffer_size as u64, FLOOR);
        assert_eq!(
            limits(1 << 20).decoding_buffer_size as u64,
            (1 << 20) * RATIO
        );
        assert_eq!(limits(u64::MAX).decoding_buffer_size as u64, CEILING);
    }

    #[test]
    fn a_palette_image_reads_as_its_indices() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("hipso_palette_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("paleta.tif");
        let data: Vec<u8> = (0..16u8).map(|v| v * 5).collect();
        {
            let mut enc = TiffEncoder::new(File::create(&path)?).map_err(|e| Error::Format(e.to_string()))?;
            enc.write_image::<colortype::Gray8>(4, 4, &data).map_err(|e| Error::Format(e.to_string()))?;
        }
        // se marca la imagen como de paleta: la etiqueta 262 pasa de 1 a 3
        let mut bytes = std::fs::read(&path)?;
        let ifd = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let n = u16::from_le_bytes([bytes[ifd], bytes[ifd + 1]]) as usize;
        let entry = (0..n)
            .map(|i| ifd + 2 + i * 12)
            .find(|&e| u16::from_le_bytes([bytes[e], bytes[e + 1]]) == 262)
            .ok_or_else(|| Error::Format("sin etiqueta fotométrica".into()))?;
        bytes[entry + 8] = 3;
        std::fs::write(&path, &bytes)?;
        assert!(Decoder::new(BufReader::new(File::open(&path)?)).and_then(|mut d| d.read_image()).is_err());
        let mut d = open(&path)?;
        let DecodingResult::U8(px) = d.read_image().map_err(|e| Error::Format(e.to_string()))? else {
            return Err(Error::Format("no son bytes".into()));
        };
        assert_eq!(px, data);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

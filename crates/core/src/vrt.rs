//! Mosaicos virtuales (`.vrt`) según el formato XML de GDAL: un ráster que no guarda píxeles, sino
//! qué rectángulo de cada archivo va en cada rectángulo del mosaico. Se lee lo que escribe un
//! mosaico o una pila de bandas (`SimpleSource` y `ComplexSource`, con su valor vacío, escala y
//! desplazamiento); las vistas deformadas y las bandas calculadas se rechazan por su nombre.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use roxmltree::Node;
use tiff::tags::Tag;

use crate::pyramid::Pyramid;
use crate::raster::Image;
use crate::{Error, Result};

/// Cómo pasa a una banda del mosaico lo que se lee de una banda de un archivo.
#[derive(Debug)]
struct Band {
    to: usize,
    from: usize,
    nodata: Option<f32>,
    ratio: f64,
    offset: f64,
}

/// Un rectángulo de un archivo colocado en un rectángulo del mosaico (columna, fila, ancho y alto en
/// píxeles de cada uno).
#[derive(Debug)]
struct Placement {
    file: usize,
    src: [f64; 4],
    dst: [f64; 4],
    bands: Vec<Band>,
}

#[derive(Debug)]
struct Source {
    path: PathBuf,
    /// Se abre la primera vez que una ventana lo toca.
    open: OnceLock<std::result::Result<Arc<Pyramid>, String>>,
}

#[derive(Debug)]
pub struct Vrt {
    path: PathBuf,
    pub cols: usize,
    pub rows: usize,
    pub x0: f64,
    pub y_top: f64,
    pub cell: f64,
    pub bits: u8,
    pub epsg: Option<u16>,
    pub band_names: Vec<String>,
    nodata: Vec<Option<f32>>,
    sources: Vec<Source>,
    placements: Vec<Placement>,
}

pub fn is_vrt_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("vrt"))
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text_of<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(n, name)?.text().map(str::trim)
}

impl Vrt {
    pub fn open(path: &Path) -> Result<Self> {
        let bad = |what: &str| Error::Format(format!("{}: {what}", path.display()));
        let no = |what: &str| Error::Unsupported(format!("{}: {what}", path.display()));
        let text = std::fs::read_to_string(path)?;
        let doc = roxmltree::Document::parse(&text).map_err(|e| bad(&format!("XML: {e}")))?;
        let root = doc.root_element();
        if !root.has_tag_name("VRTDataset") {
            return Err(bad("no es un mosaico virtual (VRTDataset)"));
        }
        if let Some(kind) = root.attribute("subClass") {
            return Err(no(&format!("un VRT de tipo {kind} no se lee")));
        }
        let size = |name: &str| {
            root.attribute(name)
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|v| (1..=u32::MAX as usize).contains(v))
                .ok_or_else(|| bad(&format!("falta {name}")))
        };
        let (cols, rows) = (size("rasterXSize")?, size("rasterYSize")?);
        let gt: Vec<f64> = text_of(root, "GeoTransform")
            .ok_or_else(|| bad("mosaico sin georreferenciar (falta GeoTransform)"))?
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        let [x0, dx, rx, y_top, ry, dy] = gt[..] else {
            return Err(bad("GeoTransform necesita seis números"));
        };
        if rx != 0.0 || ry != 0.0 || dx <= 0.0 || dy >= 0.0 {
            return Err(no(
                "mosaico girado o invertido; remuestréalo antes a una cuadrícula norte-arriba",
            ));
        }
        if (dx + dy).abs() > dx * 1e-6 {
            return Err(no(&format!("píxeles no cuadrados ({dx} x {})", -dy)));
        }
        let epsg = text_of(root, "SRS").and_then(|s| {
            s.strip_prefix("EPSG:")
                .and_then(|c| c.parse().ok())
                .or_else(|| crate::vector::epsg_from_prj(s))
        });

        let dir = path.parent().unwrap_or(Path::new(""));
        let mut out = Self {
            path: path.to_path_buf(),
            cols,
            rows,
            x0,
            y_top,
            cell: dx,
            bits: 8,
            epsg,
            band_names: Vec::new(),
            nodata: Vec::new(),
            sources: Vec::new(),
            placements: Vec::new(),
        };
        for band in root.children().filter(|c| c.has_tag_name("VRTRasterBand")) {
            if let Some(kind) = band.attribute("subClass") {
                return Err(no(&format!("una banda de tipo {kind} no se lee")));
            }
            let to = out.nodata.len();
            out.bits = out.bits.max(match band.attribute("dataType") {
                Some("Byte") => 8,
                Some("UInt16" | "Int16") => 16,
                _ => 32,
            });
            out.nodata
                .push(text_of(band, "NoDataValue").and_then(|v| v.parse().ok()));
            out.band_names
                .push(text_of(band, "Description").unwrap_or_default().to_string());
            for s in band.children().filter(Node::is_element) {
                let tag = s.tag_name().name();
                match tag {
                    "SimpleSource" | "ComplexSource" => out.add_source(s, to, dir)?,
                    t if t.ends_with("Source") => return Err(no(&format!("{t} no se lee"))),
                    _ => {}
                }
            }
        }
        if out.nodata.is_empty() {
            return Err(bad("el mosaico no tiene bandas"));
        }
        if out.band_names.iter().all(String::is_empty) {
            out.band_names.clear();
        }
        Ok(out)
    }

    pub fn band_count(&self) -> usize {
        self.nodata.len()
    }

    fn add_source(&mut self, s: Node, to: usize, dir: &Path) -> Result<()> {
        let here = self.path.display().to_string();
        let bad = |what: &str| Error::Format(format!("{here}: {what}"));
        let no = |what: &str| Error::Unsupported(format!("{here}: {what}"));
        for t in ["LUT", "Exponent", "ColorTableComponent", "UseMaskBand"] {
            if child(s, t).is_some() {
                return Err(no(&format!("una fuente con {t} no se lee")));
            }
        }
        let name =
            child(s, "SourceFilename").ok_or_else(|| bad("una fuente sin SourceFilename"))?;
        let file = name.text().map(str::trim).unwrap_or_default();
        if file.starts_with("/vsi") {
            return Err(no(&format!(
                "{file}: las rutas /vsi de GDAL no se leen; descarga el archivo"
            )));
        }
        let file = if name.attribute("relativeToVRT") == Some("1") {
            dir.join(file)
        } else {
            PathBuf::from(file)
        };
        if is_vrt_file(&file) {
            return Err(no(&format!(
                "{}: un VRT dentro de otro VRT no se lee",
                file.display()
            )));
        }
        let from = text_of(s, "SourceBand")
            .unwrap_or("1")
            .parse::<usize>()
            .ok()
            .and_then(|b| b.checked_sub(1))
            .ok_or_else(|| {
                no("la banda de una fuente no es un número (las máscaras no se leen)")
            })?;
        let rect = |tag: &str| {
            let n = child(s, tag)?;
            let at = |a: &str| n.attribute(a).and_then(|v| v.parse::<f64>().ok());
            let r = [at("xOff")?, at("yOff")?, at("xSize")?, at("ySize")?];
            (r.iter().all(|v| v.is_finite()) && r[2] > 0.0 && r[3] > 0.0).then_some(r)
        };
        let (Some(src), Some(dst)) = (rect("SrcRect"), rect("DstRect")) else {
            return Err(bad("una fuente sin SrcRect o DstRect"));
        };
        let number = |tag: &str| text_of(s, tag).and_then(|v| v.parse::<f64>().ok());
        let band = Band {
            to,
            from,
            nodata: number("NODATA").map(|v| v as f32),
            ratio: number("ScaleRatio").unwrap_or(1.0),
            offset: number("ScaleOffset").unwrap_or(0.0),
        };
        let file = match self.sources.iter().position(|x| x.path == file) {
            Some(k) => k,
            None => {
                self.sources.push(Source {
                    path: file,
                    open: OnceLock::new(),
                });
                self.sources.len() - 1
            }
        };
        // las bandas de un mismo archivo y rectángulo se leen de una sola vez
        match self
            .placements
            .iter_mut()
            .rev()
            .find(|p| p.file == file && p.src == src && p.dst == dst)
        {
            Some(p) => p.bands.push(band),
            None => self.placements.push(Placement {
                file,
                src,
                dst,
                bands: vec![band],
            }),
        }
        Ok(())
    }

    fn source(&self, k: usize) -> Result<Arc<Pyramid>> {
        let s = &self.sources[k];
        s.open
            .get_or_init(|| {
                Pyramid::open(&s.path)
                    .map(Arc::new)
                    .map_err(|e| e.to_string())
            })
            .clone()
            .map_err(|e| {
                Error::Format(format!(
                    "{}: {}: {e}",
                    self.path.display(),
                    s.path.display()
                ))
            })
    }

    /// `cols` × `rows` píxeles desde el píxel (`c0`, `r0`) del mosaico, uno de cada `step`.
    pub fn read(
        &self,
        c0: usize,
        r0: usize,
        cols: usize,
        rows: usize,
        step: usize,
    ) -> Result<Image> {
        let n = cols * rows;
        let mut bands = Vec::with_capacity(self.nodata.len());
        for _ in &self.nodata {
            let mut v = Vec::new();
            v.try_reserve_exact(n).map_err(|_| {
                Error::Param(format!(
                    "{}: {cols} x {rows} píxeles no caben en memoria",
                    self.path.display()
                ))
            })?;
            v.resize(n, f32::NAN);
            bands.push(v);
        }
        // las columnas (o filas) de salida cuyo centro cae en [off, off + size) del mosaico
        let span = |from: usize, len: usize, off: f64, size: f64| {
            let at = |v: f64| {
                ((v - from as f64 - 0.5) / step as f64)
                    .ceil()
                    .clamp(0.0, len as f64) as usize
            };
            at(off)..at(off + size)
        };
        for p in &self.placements {
            let ox = span(c0, cols, p.dst[0], p.dst[2]);
            let oy = span(r0, rows, p.dst[1], p.dst[3]);
            if ox.is_empty() || oy.is_empty() {
                continue;
            }
            let pyr = self.source(p.file)?;
            let (kx, ky) = (p.src[2] / p.dst[2], p.src[3] / p.dst[3]);
            // en píxeles del archivo a resolución completa
            let sx = |o: usize| p.src[0] + ((c0 + o * step) as f64 + 0.5 - p.dst[0]) * kx;
            let sy = |o: usize| p.src[1] + ((r0 + o * step) as f64 + 0.5 - p.dst[1]) * ky;
            let scale = step as f64 * kx.min(ky);
            let level = pyr.level_for(pyr.cell * scale.max(1.0));
            let thin = ((scale * pyr.cell / pyr.cell_at(level)).floor() as usize).max(1);
            let q = 0.25;
            let win = [
                pyr.x0 + (sx(ox.start).floor() + q) * pyr.cell,
                pyr.y_top - (sy(oy.end - 1).floor() + 1.0 - q) * pyr.cell,
                pyr.x0 + (sx(ox.end - 1).floor() + 1.0 - q) * pyr.cell,
                pyr.y_top - (sy(oy.start).floor() + q) * pyr.cell,
            ];
            let img = pyr.read_step(level, win, thin)?;
            let top = img.y0 + img.rows as f64 * img.cell;
            let columns: Vec<Option<usize>> = ox
                .clone()
                .map(|o| {
                    let c = ((pyr.x0 + sx(o) * pyr.cell - img.x0) / img.cell).floor();
                    (c >= 0.0 && (c as usize) < img.cols).then_some(c as usize)
                })
                .collect();
            for y in oy {
                let r = ((top - (pyr.y_top - sy(y) * pyr.cell)) / img.cell).floor();
                if r < 0.0 || r as usize >= img.rows {
                    continue;
                }
                let row = r as usize * img.cols;
                for b in &p.bands {
                    let Some(from) = img.bands.get(b.from) else {
                        return Err(Error::Format(format!(
                            "{}: {} no tiene la banda {}",
                            self.path.display(),
                            self.sources[p.file].path.display(),
                            b.from + 1
                        )));
                    };
                    let into = &mut bands[b.to][y * cols + ox.start..y * cols + ox.end];
                    for (slot, c) in into.iter_mut().zip(&columns) {
                        let Some(c) = c else { continue };
                        let v = from[row + c];
                        if !v.is_nan() && Some(v) != b.nodata {
                            *slot = (f64::from(v) * b.ratio + b.offset) as f32;
                        }
                    }
                }
            }
        }
        for (band, nodata) in bands.iter_mut().zip(&self.nodata) {
            if let Some(nd) = nodata {
                for v in band.iter_mut().filter(|v| **v == *nd) {
                    *v = f32::NAN;
                }
            }
        }
        Ok(Image {
            x0: self.x0 + c0 as f64 * self.cell,
            y0: self.y_top - (r0 + rows * step) as f64 * self.cell,
            cell: self.cell * step as f64,
            cols,
            rows,
            bands,
        })
    }
}

/// El tipo de dato de GDAL de las muestras de un archivo. La pirámide solo sabe los bits; el signo y
/// la coma los dice el propio TIFF, y sin ello GDAL recortaría los valores negativos.
fn gdal_type(path: &Path, bits: u8) -> &'static str {
    let format = crate::tiffio::open(path)
        .ok()
        .and_then(|mut d| d.get_tag_u32(Tag::SampleFormat).ok());
    let hgt = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hgt"));
    match (bits, format) {
        (..=8, _) => "Byte",
        (16, Some(2)) => "Int16",
        (16, _) if hgt => "Int16",
        (16, _) => "UInt16",
        (32, Some(1)) => "UInt32",
        (32, Some(2)) => "Int32",
        (64, _) => "Float64",
        _ => "Float32",
    }
}

/// El tipo que admite los valores de los dos.
fn widest(a: &'static str, b: &'static str) -> &'static str {
    let rank = |t: &str| match t {
        "Byte" => 0,
        "UInt16" | "Int16" => 1,
        "Int32" | "UInt32" => 3,
        "Float32" => 4,
        _ => 5,
    };
    match (rank(a), rank(b)) {
        (1, 1) | (3, 3) if a != b => {
            if rank(a) == 1 { "Int32" } else { "Float64" }
        }
        (x, y) if x >= y => a,
        _ => b,
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Escribe en `output` un mosaico virtual de `inputs`: una sola imagen (todos con las mismas bandas;
/// donde se solapan manda el primero de la lista) o, con `separate`, una banda por cada banda de
/// cada archivo. No copia píxeles: el resultado depende de que los originales sigan en su sitio.
pub fn build(inputs: &[PathBuf], separate: bool, output: &Path) -> Result<String> {
    if !is_vrt_file(output) {
        return Err(Error::Param(format!("{}: la salida tiene que acabar en .vrt", output.display())));
    }
    if inputs.is_empty() {
        return Err(Error::Param("no hay ráster de entrada".into()));
    }
    let mut files = Vec::with_capacity(inputs.len());
    let mut epsg = None;
    for path in inputs {
        if is_vrt_file(path) {
            return Err(Error::Unsupported(format!(
                "{}: un VRT no puede ir dentro de otro VRT; usa sus archivos",
                path.display()
            )));
        }
        let pyr = Pyramid::open(path)?;
        match (epsg, pyr.epsg) {
            (Some(a), Some(b)) if a != b => {
                return Err(Error::Param(format!(
                    "{}: está en EPSG:{b} y los anteriores en EPSG:{a}; un mosaico virtual no reproyecta",
                    path.display()
                )));
            }
            (None, b) => epsg = b,
            _ => {}
        }
        let kind = gdal_type(path, pyr.bits);
        files.push((std::path::absolute(path)?, pyr, kind));
    }
    let nb = files[0].1.bands;
    if !separate && files.iter().any(|f| f.1.bands != nb) {
        return Err(Error::Param(
            "todos los rásteres de un mosaico necesitan el mismo número de bandas".into(),
        ));
    }

    let cell = files.iter().map(|f| f.1.cell).fold(f64::INFINITY, f64::min);
    let ext = files.iter().map(|f| f.1.extent()).fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |a, e| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])],
    );
    let (x0, top) = (ext[0], ext[3]);
    let size = |d: f64| (d / cell - 1e-6).ceil().max(1.0) as usize;
    let (cols, rows) = (size(ext[2] - x0), size(top - ext[1]));
    // sin el ruido de la coma flotante, para que las hojas de una misma rejilla encajen exactas
    let px = |v: f64| if (v - v.round()).abs() < 1e-6 { v.round() } else { v };

    let out_dir = std::path::absolute(output)?.parent().map(Path::to_path_buf).unwrap_or_default();
    let source = |(path, pyr, _): &(PathBuf, Pyramid, &str), band: usize| {
        let (name, relative) = match path.strip_prefix(&out_dir) {
            Ok(p) => (p.to_string_lossy().replace('\\', "/"), 1),
            Err(_) => (path.to_string_lossy().into_owned(), 0),
        };
        let l = pyr.levels[0];
        let e = pyr.extent();
        let k = pyr.cell / cell;
        let (tag, nodata) = match pyr.nodata() {
            Some(v) => ("ComplexSource", format!("<NODATA>{v}</NODATA>")),
            None => ("SimpleSource", String::new()),
        };
        format!(
            "    <{tag}><SourceFilename relativeToVRT=\"{relative}\">{}</SourceFilename>\
             <SourceBand>{}</SourceBand><SrcRect xOff=\"0\" yOff=\"0\" xSize=\"{}\" ySize=\"{}\"/>\
             <DstRect xOff=\"{}\" yOff=\"{}\" xSize=\"{}\" ySize=\"{}\"/>{nodata}</{tag}>\n",
            escape(&name),
            band + 1,
            l.cols,
            l.rows,
            px((e[0] - x0) / cell),
            px((top - e[3]) / cell),
            px(f64::from(l.cols) * k),
            px(f64::from(l.rows) * k),
        )
    };
    let band = |number: usize, kind: &str, nodata: Option<f32>, name: &str, sources: String| {
        // sin valor vacío declarado, GDAL llenaría de ceros los huecos de un ráster de decimales
        let nodata = nodata.or((kind == "Float32" || kind == "Float64").then_some(-9999.0));
        let nodata = nodata.map_or(String::new(), |v| format!("    <NoDataValue>{v}</NoDataValue>\n"));
        let name = if name.is_empty() {
            String::new()
        } else {
            format!("    <Description>{}</Description>\n", escape(name))
        };
        format!("  <VRTRasterBand dataType=\"{kind}\" band=\"{number}\">\n{nodata}{name}{sources}  </VRTRasterBand>\n")
    };

    let mut bands = String::new();
    let mut count = 0;
    if separate {
        for f in &files {
            let stem = crate::paths::stem(&f.0);
            for b in 0..f.1.bands {
                let own = f.1.band_names.get(b).filter(|n| !n.is_empty());
                let name = match own {
                    Some(n) => n.clone(),
                    None if f.1.bands == 1 => stem.clone(),
                    None => format!("{stem} {}", b + 1),
                };
                count += 1;
                bands += &band(count, f.2, f.1.nodata(), &name, source(f, b));
            }
        }
    } else {
        let kind = files.iter().fold("Byte", |k, f| widest(k, f.2));
        let nodata = files.iter().find_map(|f| f.1.nodata());
        for b in 0..nb {
            let name = files[0].1.band_names.get(b).map_or("", String::as_str);
            // GDAL pinta las fuentes en orden y queda la última: se escriben al revés
            let sources = files.iter().rev().map(|f| source(f, b)).collect();
            count += 1;
            bands += &band(count, kind, nodata, name, sources);
        }
    }
    let srs = epsg.map_or(String::new(), |e| format!("  <SRS>EPSG:{e}</SRS>\n"));
    std::fs::write(
        output,
        format!(
            "<VRTDataset rasterXSize=\"{cols}\" rasterYSize=\"{rows}\">\n{srs}  <GeoTransform>{x0}, {cell}, 0, {top}, 0, -{cell}</GeoTransform>\n{bands}</VRTDataset>\n"
        ),
    )?;
    Ok(format!(
        "mosaico virtual de {} rásteres, {count} banda(s), {cols} x {rows} píxeles de {}: {}",
        files.len(),
        crate::paths::num(cell),
        output.display()
    ))
}

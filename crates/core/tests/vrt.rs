//! Mosaicos virtuales de GDAL (.vrt): lo que se lee del mosaico es lo que dicen sus archivos.

// las funciones de apoyo de una prueba también pueden reventar: `clippy.toml` solo cubre las de `#[test]`
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use hipso_core::grid::Grid;
use hipso_core::pyramid::Pyramid;
use hipso_core::raster::read_image;
use hipso_core::vrt::build;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hipso_vrt_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Una tesela de 4 × 4 celdas de 1 m con el valor de su columna más `base`.
fn tile(path: &Path, x0: f64, base: f32) {
    let mut g = Grid::new(x0, 0.0, 1.0, 4, 4).unwrap();
    for (i, v) in g.data.iter_mut().enumerate() {
        *v = base + (i % 4) as f32;
    }
    g.write_tiff(path, Some(25830)).unwrap();
}

fn source(kind: &str, file: &str, dst: [usize; 4], extra: &str) -> String {
    format!(
        "<{kind}><SourceFilename relativeToVRT=\"1\">{file}</SourceFilename><SourceBand>1</SourceBand>\
         <SrcRect xOff=\"0\" yOff=\"0\" xSize=\"4\" ySize=\"4\"/>\
         <DstRect xOff=\"{}\" yOff=\"{}\" xSize=\"{}\" ySize=\"{}\"/>{extra}</{kind}>",
        dst[0], dst[1], dst[2], dst[3]
    )
}

fn mosaic(dir: &Path, cols: usize, sources: &str) -> PathBuf {
    let path = dir.join("m.vrt");
    let text = format!(
        "<VRTDataset rasterXSize=\"{cols}\" rasterYSize=\"4\"><SRS>EPSG:25830</SRS>\
         <GeoTransform>100.0, 1.0, 0.0, 4.0, 0.0, -1.0</GeoTransform>\
         <VRTRasterBand dataType=\"Float32\" band=\"1\"><NoDataValue>-9999</NoDataValue>{sources}\
         </VRTRasterBand></VRTDataset>"
    );
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_mosaic_places_each_file_where_it_says() {
    let dir = folder("basico");
    tile(&dir.join("a.tif"), 100.0, 10.0);
    tile(&dir.join("b.tif"), 104.0, 20.0);
    // diez columnas: las dos últimas no las cubre ningún archivo
    let path = mosaic(
        &dir,
        10,
        &(source("SimpleSource", "a.tif", [0, 0, 4, 4], "")
            + &source("SimpleSource", "b.tif", [4, 0, 4, 4], "")),
    );
    let img = read_image(&path).unwrap();
    assert_eq!(
        (img.x0, img.y0, img.cell, img.cols, img.rows),
        (100.0, 0.0, 1.0, 10, 4)
    );
    assert_eq!(
        &img.bands[0][..8],
        [10.0, 11.0, 12.0, 13.0, 20.0, 21.0, 22.0, 23.0]
    );
    assert!(img.bands[0][8].is_nan() && img.bands[0][9].is_nan());

    assert_eq!(Grid::read(&path).unwrap().data[5], 21.0);
    assert_eq!(Grid::read_epsg(&path), Some(25830));
    assert_eq!(
        Grid::read_extent(&path).unwrap(),
        ([100.0, 0.0, 110.0, 4.0], 1.0)
    );
    // una ventana solo abre lo que toca, y adelgazar conserva un píxel de cada dos
    let pyr = Pyramid::open(&path).unwrap();
    let thin = pyr.read_step(0, pyr.extent(), 2).unwrap();
    assert_eq!((thin.cols, thin.rows, thin.cell), (5, 2, 2.0));
    assert_eq!(&thin.bands[0][..4], [10.0, 12.0, 20.0, 22.0]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn complex_sources_skip_their_nodata_and_scale_the_values() {
    let dir = folder("complejo");
    tile(&dir.join("a.tif"), 100.0, 10.0);
    tile(&dir.join("b.tif"), 100.0, 0.0);
    // encima de «a», «b» con el 1 como hueco y el resto multiplicado por 2 más 100
    let path = mosaic(
        &dir,
        4,
        &(source("SimpleSource", "a.tif", [0, 0, 4, 4], "")
            + &source(
                "ComplexSource",
                "b.tif",
                [0, 0, 4, 4],
                "<NODATA>1</NODATA><ScaleRatio>2</ScaleRatio><ScaleOffset>100</ScaleOffset>",
            )),
    );
    assert_eq!(
        &read_image(&path).unwrap().bands[0][..4],
        [100.0, 11.0, 104.0, 106.0]
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_source_stretched_to_another_size_takes_the_nearest_pixel() {
    let dir = folder("escala");
    tile(&dir.join("a.tif"), 100.0, 10.0);
    let path = mosaic(&dir, 8, &source("SimpleSource", "a.tif", [0, 0, 8, 4], ""));
    assert_eq!(
        &read_image(&path).unwrap().bands[0][..8],
        [10.0, 10.0, 11.0, 11.0, 12.0, 12.0, 13.0, 13.0]
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn what_is_not_supported_is_said_by_name() {
    let dir = folder("errores");
    let message = |sources: &str| {
        let path = mosaic(&dir, 4, sources);
        read_image(&path).unwrap_err().to_string()
    };
    assert!(
        message(&source("KernelFilteredSource", "a.tif", [0, 0, 4, 4], ""))
            .contains("KernelFilteredSource")
    );
    assert!(message(&source("SimpleSource", "falta.tif", [0, 0, 4, 4], "")).contains("falta.tif"));
    assert!(message(&source("SimpleSource", "m.vrt", [0, 0, 4, 4], "")).contains("otro VRT"));
    assert!(
        message(&source(
            "SimpleSource",
            "/vsicurl/http://x/a.tif",
            [0, 0, 4, 4],
            ""
        ))
        .contains("/vsi")
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_built_mosaic_reads_back_as_its_files_and_the_first_one_wins_where_they_overlap() {
    let dir = folder("crear");
    let (a, b) = (dir.join("a.tif"), dir.join("b.tif"));
    tile(&a, 100.0, 10.0);
    tile(&b, 102.0, 20.0);
    let out = dir.join("m.vrt");
    build(&[a.clone(), b.clone()], false, &out).unwrap();
    let img = read_image(&out).unwrap();
    assert_eq!((img.x0, img.cols, img.rows, img.bands.len()), (100.0, 6, 4, 1));
    assert_eq!(&img.bands[0][..6], [10.0, 11.0, 12.0, 13.0, 22.0, 23.0]);
    assert_eq!(Grid::read_epsg(&out), Some(25830));
    // junto a sus archivos, las rutas son relativas: la carpeta se puede mover entera
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("relativeToVRT=\"1\">a.tif<"), "{text}");
    assert!(text.contains("dataType=\"Float32\""), "{text}");

    let stacked = dir.join("s.vrt");
    build(&[a, b], true, &stacked).unwrap();
    let img = read_image(&stacked).unwrap();
    assert_eq!(img.bands.len(), 2);
    assert_eq!((img.bands[0][0], img.bands[1][2]), (10.0, 20.0));
    assert!(img.bands[1][0].is_nan());
    assert_eq!(Pyramid::open(&stacked).unwrap().band_names, ["a", "b"]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn files_that_cannot_share_a_mosaic_are_refused() {
    let dir = folder("rechazos");
    let (a, b) = (dir.join("a.tif"), dir.join("b.tif"));
    tile(&a, 100.0, 10.0);
    let mut g = Grid::new(100.0, 0.0, 1.0, 4, 4).unwrap();
    g.data.fill(1.0);
    g.write_tiff(&b, Some(25829)).unwrap();
    let message = |inputs: &[PathBuf], out: &str| build(inputs, false, &dir.join(out)).unwrap_err().to_string();
    assert!(message(&[a.clone(), b], "m.vrt").contains("25829"));
    assert!(message(std::slice::from_ref(&a), "m.tif").contains(".vrt"));
    assert!(message(&[dir.join("otro.vrt")], "m.vrt").contains("VRT"));
    assert!(message(&[], "m.vrt").contains("no hay"));
    std::fs::remove_dir_all(&dir).ok();
}

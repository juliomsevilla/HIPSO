//! Lectura de capas guardadas por otro programa: GeoParquet con cada compresión, FlatGeobuf, GPX y
//! DXF. Los archivos de `tests/data` los escribió GDAL; los valores esperados son los que él mismo
//! lee de ellos.

use std::path::PathBuf;

use hipso_core::view::GeomKind;
use hipso_core::{dxf, fgb, gpx, parquet};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

#[test]
fn geoparquet_reads_the_same_points_whatever_the_compression() {
    let mut first: Option<Vec<[f64; 2]>> = None;
    for name in [
        "puntos_snappy.parquet",
        "puntos_gzip.parquet",
        "puntos_zstd.parquet",
    ] {
        let (d, kind, epsg, skipped) = parquet::read_vector(&data(name)).unwrap();
        assert_eq!(
            (kind, epsg, skipped, d.features.len()),
            (GeomKind::Point, Some(25830), 0, 710),
            "{name}"
        );
        assert_eq!(
            d.fields,
            ["id", "w", "sp", "nota", "dia", "vivo", "grande"],
            "{name}"
        );
        // la primera fila de la capa original
        assert_eq!(d.text[0][3], "ñandú 1");
        assert_eq!(d.text[0][4], "2024-03-02");
        assert_eq!(d.text[0][6], "1000000000");
        // cada tercera nota es nula
        assert_eq!(d.text[2][3], "");
        let pts: Vec<[f64; 2]> = d.features.iter().map(|f| f.parts[0][0]).collect();
        assert!((pts[0][0] - 499_996.161_795_673_3).abs() < 1e-6);
        match &first {
            None => first = Some(pts),
            Some(f) => assert_eq!(f, &pts, "{name}"),
        }
    }
}

#[test]
fn geoparquet_keeps_polygons_with_holes_dates_and_booleans() {
    let (d, kind, epsg, _) = parquet::read_vector(&data("poligonos_tipos.parquet")).unwrap();
    assert_eq!(
        (kind, epsg, d.features.len()),
        (GeomKind::Polygon, Some(25830), 2)
    );
    assert_eq!(d.features[0].parts.len(), 2);
    assert_eq!(d.features[1].parts.len(), 2);
    let col = |n: &str| d.fields.iter().position(|f| f == n).unwrap();
    assert_eq!(d.text[0][col("d")], "2024-03-01");
    assert_eq!(d.text[1][col("d")], "1969-12-31");
    assert_eq!(d.text[1][col("t")], "1969-12-31T23:59:59");
    assert_eq!(d.text[0][col("ok")], "Sí");
    assert_eq!(d.text[1][col("ok")], "No");
    assert_eq!(d.text[0][col("n")], "3");
    assert_eq!(d.text[1][col("n")], "-7");
    assert_eq!(d.text[0][col("dec")], "");
    assert_eq!(
        parquet::epsg_hint(&data("poligonos_tipos.parquet")),
        Some(25830)
    );
}

#[test]
fn flatgeobuf_from_gdal_keeps_holes_parts_and_attributes() {
    let (d, kind, epsg, skipped) = fgb::read_vector(&data("poligonos_gdal.fgb")).unwrap();
    assert_eq!(
        (kind, epsg, skipped, d.features.len()),
        (GeomKind::Polygon, Some(25830), 0, 2)
    );
    assert_eq!(d.fields, ["id", "nombre", "ha", "ok"]);
    // GDAL ordena los elementos por Hilbert: se buscan por su identificador
    let row = |id: &str| d.text.iter().position(|r| r[0] == id).unwrap();
    let (a, b) = (row("1"), row("2"));
    assert_eq!(d.features[a].parts.len(), 2);
    assert_eq!(d.features[b].parts.len(), 2);
    assert_eq!(d.text[a][1], "Parcela ñ");
    assert_eq!(d.text[b][2], "1.25");
    assert_eq!(d.text[a][3], "Sí");
    assert_eq!(fgb::epsg_hint(&data("poligonos_gdal.fgb")), Some(25830));
}

#[test]
fn gpx_from_gdal_gives_its_tracks() {
    let (d, kind, epsg, _) = gpx::read_vector(&data("rutas_gdal.gpx")).unwrap();
    assert_eq!(
        (kind, epsg, d.features.len()),
        (GeomKind::Line, Some(4326), 2)
    );
    assert_eq!(d.features[0].parts[0].len(), 3);
    assert_eq!(d.features[1].parts.len(), 2);
}

#[test]
fn dxf_hatches_from_gdal_become_polygons_with_their_hole() {
    let (d, kind, epsg, _) = dxf::read_vector(&data("poligonos_gdal.dxf")).unwrap();
    assert_eq!((kind, epsg, d.features.len()), (GeomKind::Polygon, None, 3));
    assert_eq!(d.features.iter().filter(|f| f.parts.len() == 2).count(), 1);
    let (minx, maxx) = d
        .features
        .iter()
        .flat_map(|f| f.parts.iter().flatten())
        .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
    assert!((minx - 0.0).abs() < 1e-6 && (maxx - 350.0).abs() < 1e-6);
}

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::geom::{Form, decode, heights};
use super::*;
use crate::fieldtype::FieldType;
use crate::view::{Feature, GeomKind, VectorData};
use crate::{Error, Result};

/// Una carpeta temporal que se borra al terminar.
struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Result<Self> {
        let d = std::env::temp_dir().join(format!("hipso_gpkg_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d)?;
        Ok(Self(d))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x, y + s], [x + s, y + s], [x + s, y], [x, y]]
}

fn layer() -> VectorData {
    // exterior en el sentido de las agujas del reloj y hueco en sentido contrario, como los guarda
    // el programa
    let mut hole = square(2.0, 2.0, 2.0);
    hole.reverse();
    VectorData {
        features: vec![
            Feature { parts: vec![square(0.0, 0.0, 10.0), hole] },
            Feature { parts: vec![square(20.0, 0.0, 5.0)] },
        ],
        polygons: true,
        points: false,
        fields: vec!["Nombre".into(), "Area".into(), "Entero".into()],
        types: Vec::new(),
        text: vec![
            vec!["uno".into(), "96.5".into(), "7".into()],
            vec!["dos".into(), "25".into(), "8".into()],
        ],
        num: vec![vec![f64::NAN, 96.5, 7.0], vec![f64::NAN, 25.0, 8.0]],
        bounds: [0.0, 0.0, 25.0, 10.0],
    }
}

fn table<'a>(name: &'a str, data: &'a VectorData) -> Table<'a> {
    Table { name, data, kind: GeomKind::Polygon, epsg: Some(25830) }
}

fn sql(path: &Path, text: &str) -> Result<()> {
    let con = Connection::open(path).map_err(|e| Error::Format(e.to_string()))?;
    super::db::register(&con).map_err(|e| Error::Format(e.to_string()))?;
    con.execute_batch(text).map_err(|e| Error::Format(e.to_string()))
}

fn query<T: rusqlite::types::FromSql>(path: &Path, text: &str) -> Result<T> {
    let con = Connection::open(path).map_err(|e| Error::Format(e.to_string()))?;
    con.query_row(text, [], |r| r.get(0)).map_err(|e| Error::Format(e.to_string()))
}

/// Lee una capa y lo que hace falta para guardarla.
fn open(path: &Path, name: &str) -> Result<(VectorData, HashSet<i64>)> {
    let d = read_vector(path, Some(name))?;
    let ids = fids(path, name, &d)?;
    Ok((d, ids))
}

#[test]
fn a_new_layer_reads_back_with_its_hole_attributes_and_index() -> Result<()> {
    let dir = Dir::new("new")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("parcelas", &layer())])?;
    let l = layers(&path)?;
    assert_eq!(
        (l[0].table.as_str(), l[0].srs_id, l[0].geometry_type.as_str()),
        ("parcelas", 25830, "POLYGON")
    );
    assert_eq!(epsg_hint(&path), Some(25830));
    let back = read_vector(&path, Some("parcelas"))?;
    assert_eq!(back.features[0].parts.len(), 2);
    assert_eq!(back.fields, ["fid", "Nombre", "Area", "Entero"]);
    assert_eq!(back.text[0], ["1", "uno", "96.5", "7"]);
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM rtree_parcelas_geom")?, 2);
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    Ok(())
}

#[test]
fn an_empty_layer_keeps_its_fields_and_kind() -> Result<()> {
    let dir = Dir::new("empty")?;
    let path = dir.file("a.gpkg");
    let mut d = layer();
    d.features.clear();
    d.text.clear();
    d.num.clear();
    d.types = vec![FieldType::Text, FieldType::Real, FieldType::Integer];
    write(&path, &[table("vacia", &d)])?;
    let back = read_vector(&path, None)?;
    assert!(back.polygons && back.features.is_empty());
    assert_eq!(back.fields, ["fid", "Nombre", "Area", "Entero"]);
    Ok(())
}

#[test]
fn adding_and_replacing_a_table_never_touches_the_others() -> Result<()> {
    let dir = Dir::new("put")?;
    let path = dir.file("a.gpkg");
    let d = layer();
    write(&path, &[table("uno", &d)])?;
    sql(&path, "CREATE TABLE layer_styles (f_table_name TEXT, estilo TEXT); INSERT INTO layer_styles VALUES ('uno', 'rojo'); CREATE TABLE notas (id INTEGER PRIMARY KEY, nota TEXT); INSERT INTO notas VALUES (1, 'mía')")?;
    put_table(&path, &table("dos", &d), Put::Add)?;
    // sin pedirlo, no se sustituye ni se pisa una tabla que no es una capa
    assert!(put_table(&path, &table("dos", &d), Put::Add).is_err());
    assert!(put_table(&path, &table("notas", &d), Put::Replace).is_err());
    let mut one = layer();
    one.features.truncate(1);
    one.text.truncate(1);
    one.num.truncate(1);
    put_table(&path, &table("dos", &one), Put::Replace)?;
    assert_eq!(read_vector(&path, Some("uno"))?.features.len(), 2);
    assert_eq!(read_vector(&path, Some("dos"))?.features.len(), 1);
    assert_eq!(query::<String>(&path, "SELECT estilo FROM layer_styles")?, "rojo");
    assert_eq!(query::<String>(&path, "SELECT nota FROM notas")?, "mía");
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    Ok(())
}

#[test]
fn renaming_and_dropping_a_table_carries_its_index_and_styles() -> Result<()> {
    let dir = Dir::new("ren")?;
    let path = dir.file("a.gpkg");
    let d = layer();
    write(&path, &[table("uno", &d), table("dos", &d)])?;
    sql(&path, "CREATE TABLE layer_styles (f_table_name TEXT); INSERT INTO layer_styles VALUES ('uno')")?;
    rename_table(&path, "uno", "montes")?;
    let names: Vec<String> = layers(&path)?.into_iter().map(|l| l.table).collect();
    assert_eq!(names, ["montes", "dos"]);
    assert_eq!(query::<String>(&path, "SELECT f_table_name FROM layer_styles")?, "montes");
    // el índice sigue a la tabla: una fila nueva entra en él
    sql(&path, "INSERT INTO montes (geom, Nombre) SELECT geom, 'copia' FROM montes WHERE fid = 1")?;
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM rtree_montes_geom")?, 3);
    drop_table(&path, "montes")?;
    assert_eq!(layers(&path)?.len(), 1);
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM sqlite_master WHERE name LIKE '%montes%'")?, 0);
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM layer_styles")?, 0);
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    Ok(())
}

#[test]
fn a_style_travels_with_its_table() -> Result<()> {
    let dir = Dir::new("style")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    assert_eq!(style(&path, "uno")?, None);
    set_style(&path, "uno", "{\"a\":1}")?;
    set_style(&path, "uno", "{\"a\":2}")?;
    assert!(set_style(&path, "otra", "{}").is_err());
    // sustituir la tabla conserva su simbología, y renombrarla la lleva consigo
    put_table(&path, &table("uno", &layer()), Put::Replace)?;
    rename_table(&path, "uno", "dos")?;
    assert_eq!(style(&path, "dos")?.as_deref(), Some("{\"a\":2}"));
    drop_table(&path, "dos")?;
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM hipso_styles")?, 0);
    Ok(())
}

#[test]
fn saving_without_changes_writes_nothing() -> Result<()> {
    let dir = Dir::new("same")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    let before = std::fs::read(&path)?;
    let (d, ids) = open(&path, "uno")?;
    let r = save_layer(&path, "uno", &d, GeomKind::Polygon, &ids)?;
    assert_eq!((r.inserted, r.updated, r.deleted, r.fids.clone()), (0, 0, 0, vec![1, 2]));
    assert_eq!(std::fs::read(&path)?, before, "el archivo queda byte a byte como estaba");
    Ok(())
}

#[test]
fn only_what_changed_is_written() -> Result<()> {
    let dir = Dir::new("diff")?;
    let path = dir.file("a.gpkg");
    let mut d = layer();
    d.features.push(Feature { parts: vec![square(40.0, 0.0, 1.0)] });
    d.text.push(vec!["tres".into(), "1".into(), "9".into()]);
    d.num.push(vec![f64::NAN, 1.0, 9.0]);
    write(&path, &[table("uno", &d)])?;
    // una fila sin geometría, que el visor no carga, y una columna con restricciones
    sql(&path, "INSERT INTO uno (fid, Nombre) VALUES (10, 'sin dibujo')")?;
    let (mut d, ids) = open(&path, "uno")?;
    assert_eq!(d.features.len(), 3);
    // cambia un atributo del 1, se borra el 2, el 3 se mueve y se añade uno
    d.text[0][1] = "primero".into();
    d.features.remove(1);
    d.text.remove(1);
    d.num.remove(1);
    for p in d.features[1].parts[0].iter_mut() {
        p[0] += 5.0;
    }
    d.features.push(Feature { parts: vec![square(60.0, 0.0, 2.0)] });
    d.text.push(vec![String::new(), "nuevo".into(), "4".into(), "10".into()]);
    d.num.push(vec![f64::NAN, f64::NAN, 4.0, 10.0]);
    let r = save_layer(&path, "uno", &d, GeomKind::Polygon, &ids)?;
    assert_eq!((r.inserted, r.updated, r.deleted), (1, 2, 1));
    assert_eq!(r.fids, [1, 3, 11]);
    assert_eq!(query::<String>(&path, "SELECT group_concat(fid || ':' || Nombre) FROM uno")?, "1:primero,3:tres,10:sin dibujo,11:nuevo");
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM rtree_uno_geom")?, 3);
    assert_eq!(query::<f64>(&path, "SELECT minx FROM rtree_uno_geom WHERE id = 3")?, 45.0);
    assert_eq!(query::<f64>(&path, "SELECT max_x FROM gpkg_contents")?, 62.0);
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    Ok(())
}

#[test]
fn untouched_rows_keep_their_heights_and_nulls_and_edited_ones_keep_them_too() -> Result<()> {
    let dir = Dir::new("z")?;
    let path = dir.file("a.gpkg");
    let mut d = layer();
    d.features = vec![
        Feature { parts: vec![vec![[0.0, 0.0], [10.0, 0.0]]] },
        Feature { parts: vec![vec![[0.0, 5.0], [10.0, 5.0]]] },
    ];
    d.polygons = false;
    write(&path, &[Table { name: "ejes", data: &d, kind: GeomKind::Line, epsg: Some(25830) }])?;
    // las geometrías pasan a llevar alturas, como las escribiría otro programa
    let high = |p: [f64; 2]| 100.0 + p[0] + p[1];
    let con = Connection::open(&path).map_err(|e| Error::Format(e.to_string()))?;
    super::db::register(&con).map_err(|e| Error::Format(e.to_string()))?;
    for (k, f) in d.features.iter().enumerate() {
        let form = Form { z: Some(&high), ..Form::flat(GeomKind::Line, 25830) };
        con.execute("UPDATE ejes SET geom = ?1, Area = NULL WHERE fid = ?2", rusqlite::params![form.encode(&f.parts), k as i64 + 1])
            .map_err(|e| Error::Format(e.to_string()))?;
    }
    con.execute("UPDATE gpkg_geometry_columns SET z = 1", []).map_err(|e| Error::Format(e.to_string()))?;
    drop(con);
    let first: Vec<u8> = query(&path, "SELECT geom FROM ejes WHERE fid = 1")?;
    let (mut d, ids) = open(&path, "ejes")?;
    // la segunda línea alarga su último vértice
    d.features[1].parts[0][1] = [12.0, 5.0];
    let r = save_layer(&path, "ejes", &d, GeomKind::Line, &ids)?;
    assert_eq!(r.updated, 1);
    assert_eq!(query::<Vec<u8>>(&path, "SELECT geom FROM ejes WHERE fid = 1")?, first);
    let moved: Vec<u8> = query(&path, "SELECT geom FROM ejes WHERE fid = 2")?;
    let z: Vec<f64> = heights(&moved).iter().map(|v| v.1).collect();
    // el vértice quieto conserva su altura; el movido toma la del más cercano
    assert_eq!(z, [105.0, 115.0]);
    assert_eq!(decode(&moved).map(|g| g.1), Some(d.features[1].parts.clone()));
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM ejes WHERE Area IS NULL")?, 2);
    Ok(())
}

#[test]
fn columns_are_added_renamed_retyped_and_dropped() -> Result<()> {
    let dir = Dir::new("cols")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    sql(&path, "INSERT INTO uno (fid, Nombre, Entero) VALUES (10, 'sin dibujo', 99)")?;
    let (mut d, ids) = open(&path, "uno")?;
    let area = d.fields.iter().position(|f| f == "Area").ok_or_else(|| Error::Param("Area".into()))?;
    d.remove_field(area);
    d.rename_field(1, "Rodal").map_err(Error::Param)?;
    let entero = d.fields.iter().position(|f| f == "Entero").ok_or_else(|| Error::Param("Entero".into()))?;
    d.types[entero] = FieldType::Text;
    let nuevo = d.add_field("Fecha", FieldType::Date);
    d.set_value(0, nuevo, "2026-12-01").map_err(Error::Param)?;
    let r = save_layer(&path, "uno", &d, GeomKind::Polygon, &ids)?;
    assert_eq!(r.columns.len(), 4, "{:?}", r.columns);
    assert_eq!((r.inserted, r.deleted), (0, 0));
    let (back, _) = open(&path, "uno")?;
    let mut fields = back.fields.clone();
    fields.sort();
    assert_eq!(fields, ["Entero", "Fecha", "Rodal", "fid"]);
    // la fila que no se carga conserva sus valores a través de los cambios de columna
    assert_eq!(query::<String>(&path, "SELECT Rodal || '/' || Entero FROM uno WHERE fid = 10")?, "sin dibujo/99");
    assert_eq!(query::<String>(&path, "SELECT typeof(Entero) FROM uno WHERE fid = 1")?, "text");
    assert_eq!(query::<String>(&path, "SELECT Fecha FROM uno WHERE fid = 1")?, "2026-12-01");
    Ok(())
}

#[test]
fn copies_become_new_rows_and_multipoints_stay_together() -> Result<()> {
    let dir = Dir::new("multi")?;
    let path = dir.file("a.gpkg");
    let d = VectorData {
        features: vec![Feature { parts: vec![vec![[0.0, 0.0]], vec![[1.0, 1.0]]] }],
        points: true,
        fields: vec!["n".into()],
        text: vec![vec!["par".into()]],
        num: vec![vec![f64::NAN]],
        ..VectorData::default()
    };
    write(&path, &[Table { name: "p", data: &d, kind: GeomKind::Point, epsg: None }])?;
    let (mut d, ids) = open(&path, "p")?;
    // el multipunto se ve como dos puntos con el mismo identificador
    assert_eq!(d.features.len(), 2);
    assert_eq!(save_layer(&path, "p", &d, GeomKind::Point, &ids)?, SaveReport { fids: vec![1, 1], ..SaveReport::default() });
    // una copia cambiada es una fila nueva
    d.features.push(d.features[0].clone());
    let mut copy = d.text[0].clone();
    copy[1] = "copia".into();
    d.text.push(copy);
    d.num.push(d.num[0].clone());
    let r = save_layer(&path, "p", &d, GeomKind::Point, &ids)?;
    assert_eq!((r.inserted, r.updated, r.fids), (1, 0, vec![1, 1, 2]));
    Ok(())
}

#[test]
fn a_locked_file_is_reported_and_left_as_it_was() -> Result<()> {
    let dir = Dir::new("lock")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    let (mut d, ids) = open(&path, "uno")?;
    d.text[0][1] = "cambiado".into();
    let other = Connection::open(&path).map_err(|e| Error::Format(e.to_string()))?;
    other.execute_batch("BEGIN IMMEDIATE").map_err(|e| Error::Format(e.to_string()))?;
    let failed = save_layer(&path, "uno", &d, GeomKind::Polygon, &ids);
    assert!(failed.is_err_and(|e| e.to_string().contains("bloqueado")));
    drop(other);
    assert_eq!(query::<String>(&path, "SELECT Nombre FROM uno WHERE fid = 1")?, "uno");
    Ok(())
}

#[test]
fn a_failed_save_rolls_everything_back() -> Result<()> {
    let dir = Dir::new("roll")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    // un disparador ajeno que rechaza el segundo cambio
    sql(&path, "CREATE TRIGGER veto BEFORE UPDATE ON uno WHEN NEW.fid = 2 BEGIN SELECT RAISE(ABORT, 'no'); END")?;
    let before = std::fs::read(&path)?;
    let (mut d, ids) = open(&path, "uno")?;
    d.text[0][1] = "a".into();
    d.text[1][1] = "b".into();
    assert!(save_layer(&path, "uno", &d, GeomKind::Polygon, &ids).is_err());
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}

#[test]
fn many_rows_and_long_values_survive() -> Result<()> {
    let dir = Dir::new("big")?;
    let path = dir.file("a.gpkg");
    let n = 20_000;
    let long = "x".repeat(20_000);
    let d = VectorData {
        features: (0..n).map(|i| Feature { parts: vec![vec![[i as f64, 2.0 * i as f64]]] }).collect(),
        points: true,
        fields: vec!["nombre muy largo de un campo".into()],
        num: vec![vec![f64::NAN]; n],
        text: (0..n).map(|i| vec![if i == 7 { long.clone() } else { format!("p{i}") }]).collect(),
        ..VectorData::default()
    };
    write(&path, &[Table { name: "puntos", data: &d, kind: GeomKind::Point, epsg: None }])?;
    let back = read_vector(&path, None)?;
    assert_eq!(back.features.len(), n);
    assert_eq!(back.features[n - 1].parts[0][0], [19_999.0, 39_998.0]);
    assert_eq!(back.text[7][1].len(), 20_000);
    assert_eq!(back.fields[1], "nombre muy largo de un campo");
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    Ok(())
}

/// La comprobación de integridad de SQLite para un índice espacial, y una ventana contra el
/// cálculo directo.
#[test]
fn the_bulk_loaded_index_is_sound_and_finds_the_same_rows() -> Result<()> {
    let dir = Dir::new("rtree")?;
    for n in [0usize, 1, 50, 51, 2601, 30_000] {
        let path = dir.file(&format!("{n}.gpkg"));
        let d = VectorData {
            features: (0..n).map(|i| Feature { parts: vec![vec![[(i % 173) as f64, (i / 173) as f64]]] }).collect(),
            points: true,
            fields: vec!["n".into()],
            text: vec![vec![String::new()]; n],
            num: vec![vec![f64::NAN]; n],
            ..VectorData::default()
        };
        write(&path, &[Table { name: "p", data: &d, kind: GeomKind::Point, epsg: None }])?;
        assert_eq!(query::<String>(&path, "SELECT rtreecheck('rtree_p_geom')")?, "ok", "{n}");
        let found: i64 = query(&path, "SELECT count(*) FROM rtree_p_geom WHERE minx >= 10 AND maxx <= 20 AND miny >= 2 AND maxy <= 7")?;
        let expected = d.features.iter().filter(|f| (10.0..=20.0).contains(&f.parts[0][0][0]) && (2.0..=7.0).contains(&f.parts[0][0][1])).count();
        assert_eq!(found as usize, expected, "{n}");
        // el árbol cargado de una vez admite después cambios sueltos
        if n > 0 {
            sql(&path, "DELETE FROM p WHERE fid % 3 = 0; INSERT INTO p (geom, n) SELECT geom, n FROM p LIMIT 100")?;
            assert_eq!(query::<String>(&path, "SELECT rtreecheck('rtree_p_geom')")?, "ok", "{n}");
        }
    }
    Ok(())
}

/// El archivo de ejemplo escrito por otro programa.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/parcelas.gpkg")
}

#[test]
fn a_real_geopackage_is_read_whole() -> Result<()> {
    let l = layers(&fixture())?;
    assert_eq!((l.len(), l[0].table.as_str()), (1, "parcelas"));
    assert_eq!(epsg_hint(&fixture()), Some(25830));
    let layer = read_layer(&fixture(), None)?;
    assert_eq!((layer.feats.len(), layer.skipped, layer.kind), (801, 0, GeomKind::Polygon));
    assert_eq!(layer.feats.last().map(|f| f.parts[0].len()), Some(3001));
    assert_eq!(layer.feats[7].parts.len(), 2);
    let props = &layer.feats[3].props;
    assert!(props.iter().any(|(k, v)| k == "nombre" && v == "P0004"));
    assert!(props.iter().any(|(k, v)| k == "nota" && v == "café"));
    assert!(props.iter().any(|(k, v)| k == "area" && v.starts_with("8100")));
    Ok(())
}

#[test]
fn regions_from_a_geopackage_clip_like_a_shapefile() -> Result<()> {
    let regions = crate::vector::read_regions(
        &fixture(),
        &crate::vector::ReadOptions { name_field: Some("nombre".into()), ..Default::default() },
    )?;
    assert_eq!((regions.len(), regions[0].name.as_str()), (801, "P0001"));
    let crate::vector::Shape2::Polygon(p) = &regions[0].shape else {
        return Err(Error::Param("a polygon".into()));
    };
    assert!(p.contains(500045.0, 4500045.0) && !p.contains(500095.0, 4500045.0));
    Ok(())
}

#[test]
fn editing_a_foreign_file_keeps_it_sound() -> Result<()> {
    let dir = Dir::new("foreign")?;
    let path = dir.file("parcelas.gpkg");
    std::fs::copy(fixture(), &path)?;
    let before = std::fs::read(&path)?;
    let (mut d, ids) = open(&path, "parcelas")?;
    let r = save_layer(&path, "parcelas", &d, GeomKind::Polygon, &ids)?;
    assert_eq!((r.inserted, r.updated, r.deleted), (0, 0, 0));
    assert_eq!(std::fs::read(&path)?, before);
    let name = d.fields.iter().position(|f| f == "nombre").ok_or_else(|| Error::Param("nombre".into()))?;
    d.text[3][name] = "cambiada".into();
    let r = save_layer(&path, "parcelas", &d, GeomKind::Polygon, &ids)?;
    assert_eq!((r.inserted, r.updated, r.deleted), (0, 1, 0));
    assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok");
    assert_eq!(read_vector(&path, None)?.text[3][name], "cambiada");
    Ok(())
}

/// Para `scripts/validar_gpkg.py`: edita la capa `HIPSO_GPKG_CAPA` del archivo `HIPSO_GPKG`
/// (cambia un atributo del primer elemento, mueve el segundo, borra el tercero y añade una copia
/// desplazada del primero) y escribe además la capa como tabla nueva.
#[test]
#[ignore = "necesita un archivo: lo usa scripts/validar_gpkg.py"]
fn edit_the_file_named_in_the_environment() -> Result<()> {
    let var = |n: &str| std::env::var(n).map_err(|_| Error::Param(format!("falta {n}")));
    let path = PathBuf::from(var("HIPSO_GPKG")?);
    let name = var("HIPSO_GPKG_CAPA")?;
    let (mut d, ids) = open(&path, &name)?;
    let kind = if d.points { GeomKind::Point } else if d.polygons { GeomKind::Polygon } else { GeomKind::Line };
    let pk = primary_key(&path, &name)?;
    let text = d.fields.iter().position(|f| f == "nombre").ok_or_else(|| Error::Param("falta el campo nombre".into()))?;
    let key = d.fields.iter().position(|f| *f == pk).ok_or_else(|| Error::Param("falta el identificador".into()))?;
    d.text[0][text] = "cambiado".into();
    for p in d.features[1].parts.iter_mut().flatten() {
        p[0] += 1.0;
    }
    d.features.remove(2);
    d.text.remove(2);
    d.num.remove(2);
    let mut copy = d.features[0].clone();
    for p in copy.parts.iter_mut().flatten() {
        p[1] += 1000.0;
    }
    d.features.push(copy);
    let mut row = d.text[0].clone();
    row[key] = String::new();
    row[text] = "añadido".into();
    d.text.push(row);
    d.num.push(d.num[0].clone());
    let r = save_layer(&path, &name, &d, kind, &ids)?;
    println!("{r:?}");
    let epsg = epsg_of_table(&path, &name);
    put_table(&path, &Table { name: "hipso_copia", data: &d, kind, epsg }, Put::Add)
}

/// Mata el proceso en distintos momentos de un guardado grande y comprueba que el archivo queda
/// entero, con el contenido de antes o con el de después. `HIPSO_GPKG_DIR` elige el disco.
#[test]
#[ignore = "tarda y mata procesos: cargo test -p hipso-core --lib killed -- --ignored --nocapture"]
fn a_killed_save_leaves_the_file_whole() -> Result<()> {
    const ROWS: usize = 200_000;
    // el hijo: cambia todas las filas de la tabla
    if let Ok(path) = std::env::var("HIPSO_GPKG_VICTIMA") {
        let path = PathBuf::from(path);
        let (mut d, ids) = open(&path, "p")?;
        for r in &mut d.text {
            r[1] = "despues".into();
        }
        for f in &mut d.features {
            f.parts[0][0][0] += 1.0;
        }
        println!("GUARDANDO");
        let t = std::time::Instant::now();
        save_layer(&path, "p", &d, GeomKind::Point, &ids)?;
        eprintln!("guardado entero en {:.2} s", t.elapsed().as_secs_f64());
        return Ok(());
    }
    let base = std::env::var("HIPSO_GPKG_DIR").map_or_else(|_| std::env::temp_dir(), PathBuf::from);
    let dir = base.join(format!("hipso_gpkg_corte_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let original = dir.join("original.gpkg");
    let d = VectorData {
        features: (0..ROWS).map(|i| Feature { parts: vec![vec![[i as f64, 0.0]]] }).collect(),
        points: true,
        fields: vec!["estado".into()],
        text: vec![vec!["antes".into()]; ROWS],
        num: vec![vec![f64::NAN]; ROWS],
        ..VectorData::default()
    };
    write(&original, &[Table { name: "p", data: &d, kind: GeomKind::Point, epsg: None }])?;
    let (mut before, mut after) = (0, 0);
    for wait in [5u64, 50, 150, 300, 500, 700, 900, 1200, 1600, 2500, 4000, 6000, 9000, 15000, 30000] {
        let path = dir.join(format!("{wait}.gpkg"));
        std::fs::copy(&original, &path)?;
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args(["a_killed_save_leaves_the_file_whole", "--ignored", "--nocapture"])
            .env("HIPSO_GPKG_VICTIMA", &path)
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        // se espera a que empiece a guardar y entonces se cuenta
        if let Some(out) = child.stdout.take() {
            use std::io::BufRead;
            for line in std::io::BufReader::new(out).lines() {
                if line?.contains("GUARDANDO") {
                    break;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        let _ = child.kill();
        child.wait()?;
        // quien abre el archivo después deshace lo que quedara a medias
        let rows = read_vector(&path, Some("p"))?;
        assert_eq!(rows.features.len(), ROWS, "{wait} ms");
        let changed = rows.text.iter().filter(|r| r[1] == "despues").count();
        assert!(changed == 0 || changed == ROWS, "{wait} ms: {changed} filas cambiadas");
        let moved = rows.features.iter().enumerate().filter(|(i, f)| f.parts[0][0][0] != *i as f64).count();
        assert_eq!(moved, changed, "{wait} ms");
        // escribir de nuevo recupera el diario y deja la base sana
        let ids = fids(&path, "p", &rows)?;
        save_layer(&path, "p", &rows, GeomKind::Point, &ids)?;
        assert_eq!(query::<String>(&path, "PRAGMA integrity_check")?, "ok", "{wait} ms");
        assert_eq!(query::<String>(&path, "SELECT rtreecheck('rtree_p_geom')")?, "ok", "{wait} ms");
        println!("corte a los {wait} ms: {}", if changed == 0 { "como antes" } else { "guardado completo" });
        if changed == 0 {
            before += 1;
        } else {
            after += 1;
        }
        std::fs::remove_file(&path)?;
    }
    println!("{before} cortes dejaron el archivo como antes y {after} con el guardado completo");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn the_streaming_writer_adds_a_table_with_heights_and_leaves_no_trace_if_dropped() -> Result<()> {
    let dir = Dir::new("stream")?;
    let path = dir.file("a.gpkg");
    write(&path, &[table("uno", &layer())])?;
    let before = std::fs::read(&path)?;
    let columns = vec![("nombre".to_string(), FieldType::Text), ("n".to_string(), FieldType::Integer)];
    // abandonado a medias: ni la tabla ni un cambio en el archivo
    {
        let mut w = Stream::create(&path.with_extension("gpkg"), GeomKind::Line, None, &columns, true)?;
        w.push_xyz(&[[0.0, 0.0, 1.0], [1.0, 1.0, 2.0]], &["a", "1"])?;
    }
    assert_eq!(layers(&path)?.len(), 1);
    assert_eq!(std::fs::read(&path)?, before);
    let spec = PathBuf::from(format!("{}:ejes", path.display()));
    let mut w = Stream::create(&spec, GeomKind::Line, Some("PROJCS[\"propio\"]"), &columns, true)?;
    w.push_xyz(&[[0.0, 0.0, 1.0], [1.0, 1.0, 2.0]], &["a", "1"])?;
    w.finish()?;
    let blob: Vec<u8> = query(&path, "SELECT geom FROM ejes")?;
    assert_eq!(heights(&blob).iter().map(|v| v.1).collect::<Vec<_>>(), [1.0, 2.0]);
    // un sistema sin código conserva su texto
    assert_eq!(query::<String>(&path, "SELECT definition FROM gpkg_spatial_ref_sys s JOIN gpkg_contents c ON c.srs_id = s.srs_id WHERE c.table_name = 'ejes'")?, "PROJCS[\"propio\"]");
    assert_eq!(read_vector(&path, Some("uno"))?.features.len(), 2);
    assert_eq!(crate::view::read_vector(&spec)?.features.len(), 1);
    assert_eq!(query::<String>(&path, "SELECT rtreecheck('rtree_ejes_geom')")?, "ok");
    // un archivo nuevo abandonado no llega a existir
    let new = dir.file("b.gpkg");
    drop(Stream::create(&new, GeomKind::Point, None, &columns, false)?);
    assert!(!new.exists());
    assert_eq!(std::fs::read_dir(&dir.0)?.count(), 1);
    Ok(())
}

#[test]
fn a_new_table_may_go_into_the_file_it_was_read_from() {
    use crate::paths::guard_output;
    let p = Path::new;
    assert!(guard_output(&[p("x.gpkg:a")], p("x.gpkg:b")).is_ok());
    assert!(guard_output(&[p("x.gpkg:a")], p("x.gpkg:A")).is_err());
    assert!(guard_output(&[p("x.gpkg:a")], p("x.gpkg")).is_err());
    assert!(guard_output(&[p("x.shp")], p("x.shp")).is_err());
}

/// Un archivo de varios GB: escritura en flujo, índice, ventana, tabla añadida, cambio de nombre y
/// borrado. `HIPSO_GPKG_DIR` elige el disco y `HIPSO_GPKG_FILAS` el tamaño.
#[test]
#[ignore = "escribe varios GB: cargo test --release -p hipso-core --lib several_gigabytes -- --ignored --nocapture"]
fn several_gigabytes_are_written_and_managed() -> Result<()> {
    let rows: usize = std::env::var("HIPSO_GPKG_FILAS").ok().and_then(|v| v.parse().ok()).unwrap_or(30_000_000);
    let base = std::env::var("HIPSO_GPKG_DIR").map_or_else(|_| std::env::temp_dir(), PathBuf::from);
    let dir = base.join(format!("hipso_gpkg_grande_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("grande.gpkg");
    let clock = |what: &str, t: std::time::Instant| println!("{what}: {:.2} s", t.elapsed().as_secs_f64());
    let t = std::time::Instant::now();
    let columns = vec![("clase".to_string(), FieldType::Integer), ("nota".to_string(), FieldType::Text)];
    let mut w = Stream::create(&path, GeomKind::Point, None, &columns, true)?;
    for i in 0..rows {
        let (x, y) = ((i % 10_000) as f64, (i / 10_000) as f64);
        w.push_xyz(&[[x, y, 1.0]], &["2", "punto de prueba con un texto de relleno para que pese"])?;
    }
    w.finish()?;
    clock("escritura", t);
    println!("filas {rows}, archivo {:.2} GB", std::fs::metadata(&path)?.len() as f64 / 1e9);
    let t = std::time::Instant::now();
    assert_eq!(query::<String>(&path, "SELECT rtreecheck('rtree_grande_geom')")?, "ok");
    clock("comprobación del índice", t);
    let t = std::time::Instant::now();
    assert_eq!(query::<i64>(&path, "SELECT count(*) FROM rtree_grande_geom WHERE minx >= 100 AND maxx <= 199 AND miny >= 5 AND maxy <= 14")?, 1000);
    clock("consulta de una ventana", t);
    let t = std::time::Instant::now();
    put_table(&path, &table("pequena", &layer()), Put::Add)?;
    clock("añadir una tabla", t);
    let t = std::time::Instant::now();
    rename_table(&path, "pequena", "otra")?;
    drop_table(&path, "otra")?;
    clock("renombrar y borrar", t);
    assert_eq!(layers(&path)?.len(), 1);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_streamed_copy_keeps_the_identifiers_instead_of_repeating_the_column() -> Result<()> {
    let dir = Dir::new("stream_fid")?;
    let path = dir.file("a.gpkg");
    let columns = vec![("fid".to_string(), FieldType::Integer), ("nombre".to_string(), FieldType::Text)];
    let mut w = Stream::create(&path, GeomKind::Point, None, &columns, true)?;
    for (fid, name) in [("3", "a"), ("7", "b"), ("7", "c"), ("", "d")] {
        w.push_xyz(&[[0.0, 0.0, 1.0]], &[fid, name])?;
    }
    w.finish()?;
    let d = read_vector(&path, None)?;
    assert_eq!(d.fields, ["fid", "nombre"]);
    let rows: Vec<(&str, &str)> = d.text.iter().map(|r| (r[0].as_str(), r[1].as_str())).collect();
    assert_eq!(rows, [("3", "a"), ("7", "b"), ("8", "c"), ("9", "d")]);
    Ok(())
}

//! Registros extendidos de LAS 1.4: el sistema de coordenadas y los atributos adicionales que un
//! archivo guarda allí se leen, y un archivo escrito a partir de él los conserva.

mod common;

use common::write_las;
use hipso_core::Result;
use hipso_core::las::{Reader, Writer};

const WKT: &str = r#"PROJCS["ETRS89 / UTM zone 30N",GEOGCS["ETRS89",DATUM["European_Terrestrial_Reference_System_1989",SPHEROID["GRS 1980",6378137,298.257222101]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",-3],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1],AUTHORITY["EPSG","25830"]]"#;

/// Un LAS 1.4 de formato de punto 1 cuyo WKT está en un registro extendido tras los puntos.
fn las14_with_wkt_evlr(name: &str) -> Result<std::path::PathBuf> {
    let pts: Vec<[f64; 3]> = (0..20).map(|i| [10.0 + f64::from(i), 20.0, 5.0]).collect();
    let src = write_las(&format!("{name}_src"), &pts)?;
    let old = std::fs::read(&src)?;
    let _ = std::fs::remove_file(&src);
    let body = &old[227..];
    let mut head = old[..227].to_vec();
    head.resize(375, 0);
    head[25] = 4;
    head[94..96].copy_from_slice(&375u16.to_le_bytes());
    head[96..100].copy_from_slice(&375u32.to_le_bytes());
    head[100..104].copy_from_slice(&0u32.to_le_bytes());
    let evlr_at = 375 + body.len() as u64;
    head[235..243].copy_from_slice(&evlr_at.to_le_bytes());
    head[243..247].copy_from_slice(&1u32.to_le_bytes());
    head[247..255].copy_from_slice(&(pts.len() as u64).to_le_bytes());
    let mut evlr = vec![0u8; 60];
    evlr[2..17].copy_from_slice(b"LASF_Projection");
    evlr[18..20].copy_from_slice(&2112u16.to_le_bytes());
    evlr[20..28].copy_from_slice(&((WKT.len() + 1) as u64).to_le_bytes());
    let mut file = head;
    file.extend_from_slice(body);
    file.extend_from_slice(&evlr);
    file.extend_from_slice(WKT.as_bytes());
    file.push(0);
    let path = std::env::temp_dir().join(format!("hipso_{name}_{}.las", std::process::id()));
    std::fs::write(&path, file)?;
    Ok(path)
}

#[test]
fn the_crs_in_an_extended_record_is_read_and_kept_on_write() -> Result<()> {
    let path = las14_with_wkt_evlr("evlr_crs")?;
    let r = Reader::open(&path)?;
    assert_eq!(r.header.epsg, Some(25830));
    assert!(r.meta.wkt.is_some());
    let out = std::env::temp_dir().join(format!("hipso_evlr_out_{}.las", std::process::id()));
    let mut w = Writer::create(&out, &r)?;
    let rec = r.header.record_len as usize;
    r.scan_raw(|bytes| {
        for b in bytes.chunks_exact(rec) {
            w.write(b)?;
        }
        Ok(())
    })?;
    w.finish()?;
    let again = Reader::open(&out)?;
    assert_eq!(again.header.epsg, Some(25830));
    for f in [path, out] {
        let _ = std::fs::remove_file(f);
    }
    Ok(())
}

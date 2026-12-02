//! La codificación del texto de un `.dbf`: un shapefile no la dice con certeza, así que se decide
//! en este orden, como hacen GDAL y QGIS: el archivo `.cpg`, el byte de página de códigos del
//! encabezado (LDID) y, si ninguno la dice, mirando los propios bytes (UTF-8 válido o, si no, Windows-1252,
//! que es lo que sale de un programa de Windows en España).

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use shapefile::dbase::{self, ReaderBuilder, UnicodeLossy, encoding::LossyCodePage};
use shapefile::dbase::yore::code_pages::{CP437, CP850, CP852, CP866, CP1250, CP1251, CP1252, CP1253, CP1254};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enc {
    Utf8,
    Cp437,
    Cp850,
    Cp852,
    Cp866,
    Cp1250,
    Cp1251,
    Cp1252,
    Cp1253,
    Cp1254,
}

impl Enc {
    /// El nombre que se escribe en el `.cpg`.
    pub fn cpg_name(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Cp437 => "437",
            Enc::Cp850 => "850",
            Enc::Cp852 => "852",
            Enc::Cp866 => "866",
            Enc::Cp1250 => "1250",
            Enc::Cp1251 => "1251",
            Enc::Cp1252 => "1252",
            Enc::Cp1253 => "1253",
            Enc::Cp1254 => "1254",
        }
    }
}

fn from_cpg(text: &str) -> Option<Enc> {
    let t = text.trim().trim_matches('\u{feff}').to_uppercase();
    if t.is_empty() {
        return None;
    }
    let has = |s: &str| t.contains(s);
    Some(if has("UTF") || has("65001") {
        Enc::Utf8
    } else if has("1252") || has("LATIN1") || has("8859-1") || has("8859-15") || has("ANSI") {
        Enc::Cp1252
    } else if has("1250") {
        Enc::Cp1250
    } else if has("1251") {
        Enc::Cp1251
    } else if has("1253") {
        Enc::Cp1253
    } else if has("1254") {
        Enc::Cp1254
    } else if has("850") {
        Enc::Cp850
    } else if has("852") {
        Enc::Cp852
    } else if has("866") {
        Enc::Cp866
    } else if has("437") {
        Enc::Cp437
    } else {
        return None;
    })
}

fn from_ldid(b: u8) -> Option<Enc> {
    Some(match b {
        0x03 | 0x57 | 0x58 | 0x59 => Enc::Cp1252,
        0x01 | 0x09 | 0x0B | 0x0D | 0x0F | 0x11 | 0x15 | 0x16 | 0x1A | 0x1B | 0x1C => Enc::Cp437,
        0x02 | 0x0A | 0x0E | 0x10 | 0x12 | 0x14 => Enc::Cp850,
        0x64 => Enc::Cp852,
        0x65 => Enc::Cp866,
        0xC8 => Enc::Cp1250,
        0xC9 => Enc::Cp1251,
        0xCA => Enc::Cp1254,
        0xCB => Enc::Cp1253,
        // la marca de UTF-8 de la biblioteca que escribe los .dbf de este programa
        0x26 | 0xF0 => Enc::Utf8,
        _ => return None,
    })
}

/// UTF-8 válido (con una secuencia posiblemente cortada al final de lo leído), o no.
fn looks_utf8(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 >= bytes.len(),
    }
}

/// La codificación del `.dbf` en `dbf`.
pub fn detect(dbf: &Path) -> Enc {
    if let Some(e) = std::fs::read_to_string(dbf.with_extension("cpg")).ok().as_deref().and_then(from_cpg) {
        return e;
    }
    let Ok(mut f) = File::open(dbf) else { return Enc::Utf8 };
    let mut head = [0u8; 32];
    if f.read_exact(&mut head).is_err() {
        return Enc::Utf8;
    }
    if let Some(e) = from_ldid(head[29]) {
        return e;
    }
    // sin .cpg ni página de códigos conocida: se miran los bytes de los registros
    let start = u64::from(u16::from_le_bytes([head[8], head[9]]));
    let mut body = Vec::new();
    let _ = std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(start));
    let _ = f.take(8 << 20).read_to_end(&mut body);
    if looks_utf8(&body) { Enc::Utf8 } else { Enc::Cp1252 }
}

/// Abre un `.dbf` leyendo su texto en su codificación.
pub fn reader(dbf: &Path) -> Result<dbase::Reader<BufReader<File>>, dbase::Error> {
    let b = ReaderBuilder::new();
    match detect(dbf) {
        Enc::Utf8 => b.with_encoding(UnicodeLossy).open(dbf),
        Enc::Cp437 => b.with_encoding(LossyCodePage(CP437)).open(dbf),
        Enc::Cp850 => b.with_encoding(LossyCodePage(CP850)).open(dbf),
        Enc::Cp852 => b.with_encoding(LossyCodePage(CP852)).open(dbf),
        Enc::Cp866 => b.with_encoding(LossyCodePage(CP866)).open(dbf),
        Enc::Cp1250 => b.with_encoding(LossyCodePage(CP1250)).open(dbf),
        Enc::Cp1251 => b.with_encoding(LossyCodePage(CP1251)).open(dbf),
        Enc::Cp1252 => b.with_encoding(LossyCodePage(CP1252)).open(dbf),
        Enc::Cp1253 => b.with_encoding(LossyCodePage(CP1253)).open(dbf),
        Enc::Cp1254 => b.with_encoding(LossyCodePage(CP1254)).open(dbf),
    }
}

/// Escribe el `.cpg` de un shapefile que este programa ha escrito: su texto es UTF-8 y, sin este
/// archivo, otros programas lo leen con la página de códigos que se les antoje.
pub fn write_cpg(shp: &Path) {
    let _ = std::fs::write(shp.with_extension("cpg"), "UTF-8");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cpg_the_ldid_and_the_bytes_decide_in_that_order() {
        assert_eq!(from_cpg("UTF-8\n"), Some(Enc::Utf8));
        assert_eq!(from_cpg("ANSI 1252"), Some(Enc::Cp1252));
        assert_eq!(from_cpg("ISO-8859-1"), Some(Enc::Cp1252));
        assert_eq!(from_cpg("???"), None);
        assert_eq!(from_ldid(0x57), Some(Enc::Cp1252));
        assert_eq!(from_ldid(0x00), None);
        assert!(looks_utf8("Alcalá de Henares".as_bytes()));
        assert!(!looks_utf8(b"Alcal\xE1 de Henares"));
        // una secuencia UTF-8 cortada al final de lo leído no la descalifica
        assert!(looks_utf8(&"Peñ".as_bytes()[..3]));
    }
}

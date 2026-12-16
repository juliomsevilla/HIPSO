//! Filtro de una capa por una condición sobre sus atributos, escrita como la cláusula `WHERE` de
//! SQLite. En un GeoPackage la evalúa la propia base; en los demás formatos se evalúa aquí con la
//! misma sintaxis.

use std::path::Path;

use rusqlite::Connection;
use rusqlite::types::Value;

use crate::fieldtype::{FieldType, parse_date};
use crate::view::VectorData;
use crate::{Error, Result};

/// Marca, junto a una copia filtrada, con la carpeta del original: a ella van los productos.
pub const ORIGIN_MARK: &str = ".hipso_origen";

fn bad(e: rusqlite::Error) -> Error {
    Error::Param(format!("filtro no válido: {e}"))
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn value(text: &str, ty: FieldType) -> Value {
    let t = text.trim();
    if t.is_empty() {
        return Value::Null;
    }
    match ty {
        FieldType::Integer => t.parse().map(Value::Integer).ok(),
        FieldType::Real => t.parse().map(Value::Real).ok(),
        FieldType::Bool => match t {
            "Sí" | "true" | "1" => Some(Value::Integer(1)),
            "No" | "false" | "0" => Some(Value::Integer(0)),
            _ => None,
        },
        // como las guarda un GeoPackage, para que la misma condición valga en cualquier formato
        FieldType::Date => parse_date(t).map(|d| Value::Text(d.to_string())),
        FieldType::Text | FieldType::Link => None,
    }
    .unwrap_or_else(|| Value::Text(text.to_string()))
}

/// Las filas que cumplen la condición, en orden.
pub fn matching(d: &VectorData, condition: &str) -> Result<Vec<usize>> {
    let types: Vec<FieldType> = (0..d.fields.len()).map(|c| d.field_type(c)).collect();
    let mut names: Vec<String> = Vec::with_capacity(d.fields.len());
    for f in &d.fields {
        let mut n = f.clone();
        // SQLite no distingue mayúsculas en los nombres de columna
        while names.iter().any(|m| m.eq_ignore_ascii_case(&n)) {
            n.push('_');
        }
        names.push(n);
    }
    let mut con = Connection::open_in_memory().map_err(bad)?;
    let columns: String = names.iter().map(|n| format!(", {}", quote(n))).collect();
    con.execute(&format!("CREATE TABLE t (\"__fila\" INTEGER{columns})"), [])
        .map_err(bad)?;
    let tx = con.transaction().map_err(bad)?;
    {
        let marks = vec!["?"; names.len() + 1].join(", ");
        let mut insert = tx
            .prepare(&format!("INSERT INTO t VALUES ({marks})"))
            .map_err(bad)?;
        for i in 0..d.features.len() {
            if i.is_multiple_of(100_000) {
                crate::check_cancel()?;
            }
            let row = d.text.get(i);
            let values =
                std::iter::once(Value::Integer(i as i64)).chain(types.iter().enumerate().map(
                    |(c, ty)| value(row.and_then(|r| r.get(c)).map_or("", String::as_str), *ty),
                ));
            insert
                .execute(rusqlite::params_from_iter(values))
                .map_err(bad)?;
        }
    }
    let sql = format!("SELECT \"__fila\" FROM t WHERE ({condition}\n) ORDER BY \"__fila\"");
    let mut st = tx.prepare(&sql).map_err(bad)?;
    let rows = st.query_map([], |r| r.get::<_, i64>(0)).map_err(bad)?;
    rows.map(|r| r.map(|i| i as usize).map_err(bad)).collect()
}

/// Deja en la capa solo los elementos que cumplen la condición.
pub fn apply(d: &mut VectorData, condition: &str) -> Result<()> {
    let keep = matching(d, condition)?;
    // los tipos deducidos de los valores podrían cambiar al quitar filas
    d.types = (0..d.fields.len()).map(|c| d.field_type(c)).collect();
    d.features = keep
        .iter()
        .map(|&i| std::mem::take(&mut d.features[i]))
        .collect();
    d.text = keep
        .iter()
        .map(|&i| d.text.get_mut(i).map(std::mem::take).unwrap_or_default())
        .collect();
    d.num = keep
        .iter()
        .map(|&i| d.num.get_mut(i).map(std::mem::take).unwrap_or_default())
        .collect();
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for q in d.features.iter().flat_map(|f| f.parts.iter().flatten()) {
        b = [
            b[0].min(q[0]),
            b[1].min(q[1]),
            b[2].max(q[0]),
            b[3].max(q[1]),
        ];
    }
    if b[0].is_finite() {
        d.bounds = b;
    }
    Ok(())
}

/// La carpeta del original cuando `input` es una copia filtrada.
pub fn origin_of(input: &Path) -> Option<std::path::PathBuf> {
    let file = crate::paths::file_of(input);
    let text = std::fs::read_to_string(file.parent()?.join(ORIGIN_MARK)).ok()?;
    Some(std::path::PathBuf::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Feature;

    fn layer() -> VectorData {
        VectorData {
            features: (0..3)
                .map(|i| Feature {
                    parts: vec![vec![[f64::from(i), 0.0]]],
                })
                .collect(),
            points: true,
            fields: vec!["provincia".into(), "uso".into(), "alta".into()],
            types: vec![FieldType::Integer, FieldType::Text, FieldType::Bool],
            text: [["15", "FO", "Sí"], ["27", "FO", "No"], ["27", "PA", "Sí"]]
                .iter()
                .map(|r| r.iter().map(|s| (*s).to_string()).collect())
                .collect(),
            num: vec![vec![0.0; 3]; 3],
            bounds: [0.0, 0.0, 2.0, 0.0],
            ..VectorData::default()
        }
    }

    #[test]
    fn keeps_only_the_rows_that_match() -> Result<()> {
        let mut d = layer();
        apply(&mut d, "provincia = 27 AND alta = 1")?;
        assert_eq!(d.features.len(), 1);
        assert_eq!(d.text[0][1], "PA");
        assert_eq!(d.bounds, [2.0, 0.0, 2.0, 0.0]);
        Ok(())
    }

    #[test]
    fn a_wrong_condition_is_an_error_and_cannot_add_statements() {
        assert!(matching(&layer(), "nada = 1").is_err());
        assert!(matching(&layer(), "1); DROP TABLE t; --").is_err());
        assert_eq!(
            matching(&layer(), "uso = 'FO' -- comentario").ok(),
            Some(vec![0, 1])
        );
    }
}

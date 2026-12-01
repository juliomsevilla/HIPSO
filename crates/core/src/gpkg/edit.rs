//! Guardado de una capa editada sobre su tabla: se compara lo que hay en memoria con lo que hay en
//! el archivo y solo se escriben las diferencias.
//!
//! La identidad de cada elemento es el valor de la columna identificadora de la tabla, que la capa
//! lleva como un campo más. Un elemento sin identificador, con uno que no se leyó o con uno
//! repetido es nuevo. Solo se borran las filas que se leyeron y ya no están: las que no se pudieron
//! mostrar (sin geometría o de otro tipo) y las que otro programa haya añadido se quedan.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use super::db::{now_iso, open_write, quote, sql_err};
use super::geom::{self, Form, Zm, extent, pieces};
use super::read::{Column, columns, display, epsg_of_srs, field_type_of, info_of};
use super::write::{sql_type, sql_value};
use crate::fieldtype::FieldType;
use crate::view::{GeomKind, VectorData};
use crate::{Error, Result};

/// Lo que cambió al guardar.
#[derive(Debug, Default, PartialEq)]
pub struct SaveReport {
    pub inserted: usize,
    pub updated: usize,
    pub deleted: usize,
    /// Cambios en las columnas, ya dichos para el registro.
    pub columns: Vec<String>,
    /// El identificador que ha quedado a cada elemento, en su orden.
    pub fids: Vec<i64>,
}

/// Los identificadores de los elementos de una capa recién leída de `path`: lo que hay que pasar a
/// [`save_layer`] para que sepa qué filas puede borrar.
pub fn fids(path: &Path, table: &str, data: &VectorData) -> Result<HashSet<i64>> {
    let pk = super::read::primary_key(path, table)?;
    let Some(c) = data.fields.iter().position(|f| f.eq_ignore_ascii_case(&pk)) else {
        return Ok(HashSet::new());
    };
    Ok(data.text.iter().filter_map(|r| r.get(c)?.trim().parse().ok()).collect())
}

fn cell(d: &VectorData, row: usize, col: usize) -> &str {
    d.text.get(row).and_then(|r| r.get(col)).map_or("", String::as_str)
}

/// Dos valores de la tabla son el mismo si se escriben igual o son el mismo número.
fn same_value(a: &str, b: &str) -> bool {
    if a.trim() == b.trim() {
        return true;
    }
    matches!((a.trim().parse::<f64>(), b.trim().parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

fn close(a: [f64; 2], b: [f64; 2], tol: f64) -> bool {
    (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol
}

fn same_shape(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close(*p, *q, tol)))
}

/// Devuelve a su coordenada original exacta los vértices que no se han movido: pasar la capa a otro
/// sistema y volver deja diferencias ínfimas que no son ediciones.
fn snap(parts: &mut [Vec<[f64; 2]>], original: &[Vec<[f64; 2]>], tol: f64) {
    let key = |p: [f64; 2]| ((p[0] / (tol * 4.0)).round() as i64, (p[1] / (tol * 4.0)).round() as i64);
    let mut grid: HashMap<(i64, i64), [f64; 2]> = HashMap::new();
    for p in original.iter().flatten() {
        grid.insert(key(*p), *p);
    }
    for p in parts.iter_mut().flatten() {
        let (i, j) = key(*p);
        let near = (-1..=1).flat_map(|di| (-1..=1).map(move |dj| (i + di, j + dj))).filter_map(|k| grid.get(&k)).find(|q| close(*p, **q, tol));
        if let Some(q) = near {
            *p = *q;
        }
    }
}

/// La altura o la medida de un vértice: la del vértice original más cercano.
fn nearest(zm: &[Zm], p: [f64; 2], pick: fn(&Zm) -> f64) -> f64 {
    zm.iter()
        .filter(|v| pick(v).is_finite())
        .min_by(|a, b| {
            let d = |v: &Zm| (v.0[0] - p[0]).powi(2) + (v.0[1] - p[1]).powi(2);
            d(a).total_cmp(&d(b))
        })
        .map_or(0.0, pick)
}

/// Iguala las columnas de la tabla a los campos de la capa: añade, renombra, cambia de tipo y borra.
/// Devuelve el nombre de columna de cada campo (sin contar el identificador).
fn sync_columns(
    con: &Connection,
    path: &Path,
    table: &str,
    attributes: &[Column],
    d: &VectorData,
    fields: &[usize],
    rows: &[(i64, usize)],
    report: &mut Vec<String>,
) -> Result<Vec<String>> {
    let err = |e| sql_err(path, e);
    let q = quote(table);
    let mut column_of: Vec<Option<String>> = fields
        .iter()
        .map(|&f| attributes.iter().find(|c| c.name.eq_ignore_ascii_case(d.fields[f].trim())).map(|c| c.name.clone()))
        .collect();
    let mut gone: Vec<&Column> = attributes
        .iter()
        .filter(|c| !column_of.iter().flatten().any(|n| *n == c.name))
        .collect();
    // un campo nuevo cuyos valores son los de una columna que falta es esa columna renombrada
    for (k, &f) in fields.iter().enumerate() {
        if column_of[k].is_some() {
            continue;
        }
        let mut found = None;
        for (g, c) in gone.iter().enumerate() {
            let ty = field_type_of(&c.declared);
            let mut st = con.prepare(&format!("SELECT {} FROM {q} WHERE rowid = ?1", quote(&c.name))).map_err(err)?;
            let (mut equal, mut seen) = (true, false);
            for &(fid, i) in rows {
                let old = st
                    .query_row([fid], |r| Ok(display(r.get_ref(0)?, ty)))
                    .optional()
                    .map_err(err)?;
                let Some(old) = old else { continue };
                seen |= !old.is_empty();
                if !same_value(&old, cell(d, i, f)) {
                    equal = false;
                    break;
                }
            }
            if equal && seen {
                found = Some(g);
                break;
            }
        }
        if let Some(g) = found {
            let old = gone.remove(g).name.clone();
            let new = d.fields[f].trim().to_string();
            con.execute(&format!("ALTER TABLE {q} RENAME COLUMN {} TO {}", quote(&old), quote(&new)), []).map_err(err)?;
            report.push(format!("campo «{old}» renombrado a «{new}»"));
            column_of[k] = Some(new);
        }
    }
    for c in gone {
        con.execute(&format!("ALTER TABLE {q} DROP COLUMN {}", quote(&c.name)), []).map_err(|e| {
            Error::Param(format!("no se puede borrar el campo «{}» de la tabla «{table}»: {e}", c.name))
        })?;
        if con.query_row("SELECT 1 FROM sqlite_master WHERE name = 'gpkg_data_columns'", [], |_| Ok(())).optional().map_err(err)?.is_some() {
            con.execute("DELETE FROM gpkg_data_columns WHERE table_name = ?1 AND column_name = ?2", [table, &c.name]).map_err(err)?;
        }
        report.push(format!("campo «{}» borrado", c.name));
    }
    let mut out = Vec::with_capacity(fields.len());
    for (k, &f) in fields.iter().enumerate() {
        let wanted = d.field_type(f);
        let name = match column_of[k].take() {
            None => {
                let name = d.fields[f].trim().to_string();
                if name.is_empty() {
                    return Err(Error::Param("hay un campo sin nombre".into()));
                }
                con.execute(&format!("ALTER TABLE {q} ADD COLUMN {} {}", quote(&name), sql_type(wanted)), []).map_err(err)?;
                report.push(format!("campo «{name}» añadido"));
                name
            }
            Some(name) => {
                let declared = attributes.iter().find(|c| c.name == name).and_then(|c| field_type_of(&c.declared));
                // solo cambia de tipo una columna que declaraba uno y ahora se quiere otro
                if let Some(old) = declared.filter(|old| *old != wanted && d.types.get(f).is_some()) {
                    let spare = format!("{name}__tipo");
                    con.execute(&format!("ALTER TABLE {q} ADD COLUMN {} {}", quote(&spare), sql_type(wanted)), []).map_err(err)?;
                    // fila a fila, para que cada valor se convierta como lo hace la tabla
                    let mut st = con.prepare(&format!("SELECT rowid, {} FROM {q}", quote(&name))).map_err(err)?;
                    let values: Vec<(i64, String)> = st
                        .query_map([], |r| Ok((r.get(0)?, display(r.get_ref(1)?, Some(old)))))
                        .map_err(err)?
                        .collect::<rusqlite::Result<_>>()
                        .map_err(err)?;
                    drop(st);
                    let mut put = con.prepare(&format!("UPDATE {q} SET {} = ?1 WHERE rowid = ?2", quote(&spare))).map_err(err)?;
                    for (id, text) in values {
                        put.execute(params![sql_value(&text, wanted), id]).map_err(err)?;
                    }
                    drop(put);
                    con.execute(&format!("ALTER TABLE {q} DROP COLUMN {}", quote(&name)), []).map_err(|e| {
                        Error::Param(format!("no se puede cambiar el tipo del campo «{name}»: {e}"))
                    })?;
                    con.execute(&format!("ALTER TABLE {q} RENAME COLUMN {} TO {}", quote(&spare), quote(&name)), []).map_err(err)?;
                    report.push(format!("campo «{name}» pasa a {}", wanted.name()));
                }
                name
            }
        };
        out.push(name);
    }
    Ok(out)
}

/// Guarda una capa sobre la tabla `table` de un GeoPackage. `data` ha de estar en el sistema de la
/// tabla y `loaded` son los identificadores que se leyeron de ella (véase [`fids`]).
pub fn save_layer(path: &Path, table: &str, data: &VectorData, kind: GeomKind, loaded: &HashSet<i64>) -> Result<SaveReport> {
    let err = |e| sql_err(path, e);
    let mut con = open_write(path)?;
    // el cierre de escritura se toma desde el principio: nadie cambia la tabla mientras se compara
    let tx = con.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(err)?;
    let info = info_of(&tx, path, Some(table))?;
    let table = info.table.clone();
    let q = quote(&table);
    let all = columns(&tx, &table).map_err(err)?;
    let pk = all.iter().find(|c| c.pk).ok_or_else(|| Error::Format(format!("la tabla «{table}» no tiene columna identificadora")))?.name.clone();
    let key = data.fields.iter().position(|f| f.trim().eq_ignore_ascii_case(&pk)).ok_or_else(|| {
        Error::Param(format!("a la capa le falta el campo «{pk}», que identifica las filas de la tabla «{table}»"))
    })?;
    let attributes: Vec<Column> = all
        .iter()
        .filter(|c| !c.pk && !c.name.eq_ignore_ascii_case(&info.geometry_column))
        .cloned()
        .collect();
    let fields: Vec<usize> = (0..data.fields.len()).filter(|&f| f != key).collect();
    if let Some(&f) = fields.iter().find(|&&f| data.fields[f].trim().eq_ignore_ascii_case(&info.geometry_column)) {
        return Err(Error::Param(format!("«{}» es el nombre de la columna de geometría: cambia el del campo", data.fields[f])));
    }
    let epsg = epsg_of_srs(&tx, info.srs_id);
    // un milímetro (o su equivalente en grados) separa un movimiento del ruido de reproyectar
    let tol = if epsg.is_some_and(crate::crs::is_geographic) { 1e-8 } else { 1e-3 };

    // qué elementos corresponden a qué fila
    let mut groups: Vec<(i64, Vec<usize>)> = Vec::new();
    let mut group_of: HashMap<i64, usize> = HashMap::new();
    let mut new: Vec<usize> = Vec::new();
    for i in 0..data.features.len() {
        match cell(data, i, key).trim().parse::<i64>().ok().filter(|id| loaded.contains(id)) {
            Some(id) => match group_of.get(&id) {
                None => {
                    group_of.insert(id, groups.len());
                    groups.push((id, vec![i]));
                }
                // los puntos de un multipunto comparten fila y atributos; una copia cambiada es
                // un elemento nuevo
                Some(&g) if kind == GeomKind::Point && fields.iter().all(|&f| cell(data, i, f) == cell(data, groups[g].1[0], f)) => {
                    groups[g].1.push(i)
                }
                Some(_) => new.push(i),
            },
            None => new.push(i),
        }
    }

    let mut report = SaveReport { fids: vec![0; data.features.len()], ..SaveReport::default() };
    let matched: Vec<(i64, usize)> = groups.iter().map(|(id, g)| (*id, g[0])).collect();
    let names = sync_columns(&tx, path, &table, &attributes, data, &fields, &matched, &mut report.columns)?;
    let types: Vec<FieldType> = fields.iter().map(|&f| data.field_type(f)).collect();
    let geom_col = quote(&info.geometry_column);
    let list: String = std::iter::once(geom_col.clone()).chain(names.iter().map(|n| quote(n))).collect::<Vec<_>>().join(", ");
    let mut select = tx.prepare(&format!("SELECT {list} FROM {q} WHERE {} = ?1", quote(&pk))).map_err(err)?;

    // si una geometría escrita no cabe en el tipo que declara la tabla, se declara el general
    let single = matches!(info.geometry_type.as_str(), "POINT" | "LINESTRING" | "POLYGON");
    let declared_multi = info.geometry_type.starts_with("MULTI");
    let mut widen = false;
    let mut changed_box: Option<[f64; 4]> = None;
    let mut grow = |parts: &[Vec<[f64; 2]>]| {
        if let Some(e) = extent(parts.iter().flatten()) {
            changed_box = Some(changed_box.map_or(e, |a| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])]));
        }
    };
    let mut encode = |parts: &[Vec<[f64; 2]>], zm: &[Zm]| -> Option<Vec<u8>> {
        let z = |p: [f64; 2]| nearest(zm, p, |v| v.1);
        let m = |p: [f64; 2]| nearest(zm, p, |v| v.2);
        let has_z = info.z == 1 || (info.z == 2 && zm.iter().any(|v| v.1.is_finite()));
        let has_m = info.m == 1 || (info.m == 2 && zm.iter().any(|v| v.2.is_finite()));
        widen |= single && pieces(parts, kind) > 1;
        let form = Form {
            multi: declared_multi,
            z: has_z.then_some(&z as &dyn Fn([f64; 2]) -> f64),
            m: has_m.then_some(&m as &dyn Fn([f64; 2]) -> f64),
            ..Form::flat(kind, info.srs_id as i32)
        };
        form.encode(parts)
    };

    let mut missing: Vec<(Option<i64>, Vec<usize>)> = Vec::new();
    for (id, members) in &groups {
        let first = members[0];
        let found = select
            .query_row([id], |r| {
                let blob: Option<Vec<u8>> = r.get_ref(0)?.as_blob_or_null()?.map(<[u8]>::to_vec);
                let values = types
                    .iter()
                    .enumerate()
                    .map(|(k, t)| Ok(display(r.get_ref(k + 1)?, Some(*t))))
                    .collect::<rusqlite::Result<Vec<String>>>()?;
                Ok((blob, values))
            })
            .optional()
            .map_err(err)?;
        let Some((blob, values)) = found else {
            // otro programa borró la fila: se vuelve a escribir con su identificador
            missing.push((Some(*id), members.clone()));
            continue;
        };
        let mut set: Vec<(String, Value)> = Vec::new();
        for (k, &f) in fields.iter().enumerate() {
            if !same_value(&values[k], cell(data, first, f)) {
                set.push((names[k].clone(), sql_value(cell(data, first, f), types[k])));
            }
        }
        let mut parts: Vec<Vec<[f64; 2]>> = members.iter().flat_map(|&i| data.features[i].parts.clone()).collect();
        let old = blob.as_deref().and_then(geom::decode);
        let unchanged = old.as_ref().is_some_and(|(k, p)| *k == kind && same_shape(p, &parts, tol));
        if !unchanged {
            if let Some((_, original)) = &old {
                snap(&mut parts, original, tol);
            }
            let zm = blob.as_deref().map_or_else(Vec::new, geom::heights);
            let new_blob = encode(&parts, &zm);
            grow(&parts);
            set.push((info.geometry_column.clone(), new_blob.map_or(Value::Null, Value::Blob)));
        }
        if !set.is_empty() {
            let assignments: String = set.iter().enumerate().map(|(k, (n, _))| format!("{} = ?{}", quote(n), k + 1)).collect::<Vec<_>>().join(", ");
            let sql = format!("UPDATE {q} SET {assignments} WHERE {} = ?{}", quote(&pk), set.len() + 1);
            let values = set.into_iter().map(|(_, v)| v).chain(std::iter::once(Value::Integer(*id)));
            tx.prepare_cached(&sql).map_err(err)?.execute(params_from_iter(values)).map_err(err)?;
            report.updated += 1;
        }
        for &i in members {
            report.fids[i] = *id;
        }
    }
    drop(select);

    for id in loaded.iter().filter(|id| !group_of.contains_key(id)) {
        report.deleted += tx.prepare_cached(&format!("DELETE FROM {q} WHERE {} = ?1", quote(&pk))).map_err(err)?.execute([id]).map_err(err)?;
    }

    // los nuevos, al final: los puntos sueltos van cada uno en su fila
    missing.extend(new.iter().map(|&i| (None, vec![i])));
    let columns_list: String = [pk.clone(), info.geometry_column.clone()].iter().chain(names.iter()).map(|n| quote(n)).collect::<Vec<_>>().join(", ");
    let marks = vec!["?"; names.len() + 2].join(", ");
    let mut insert = tx.prepare(&format!("INSERT INTO {q} ({columns_list}) VALUES ({marks})")).map_err(err)?;
    for (id, members) in missing {
        let first = members[0];
        let parts: Vec<Vec<[f64; 2]>> = members.iter().flat_map(|&i| data.features[i].parts.clone()).collect();
        let blob = encode(&parts, &[]);
        grow(&parts);
        // un identificador escrito a mano se respeta si está libre
        let typed = id.or_else(|| cell(data, first, key).trim().parse::<i64>().ok().filter(|v| *v > 0 && !loaded.contains(v)));
        let free = match typed {
            Some(v) => tx
                .query_row(&format!("SELECT 1 FROM {q} WHERE {} = ?1", quote(&pk)), [v], |_| Ok(()))
                .optional()
                .map_err(err)?
                .is_none()
                .then_some(v),
            None => None,
        };
        let row = [free.map_or(Value::Null, Value::Integer), blob.map_or(Value::Null, Value::Blob)]
            .into_iter()
            .chain(fields.iter().zip(&types).map(|(&f, &t)| sql_value(cell(data, first, f), t)));
        insert.execute(params_from_iter(row)).map_err(err)?;
        let new_id = tx.last_insert_rowid();
        for i in members {
            report.fids[i] = new_id;
        }
        report.inserted += 1;
    }
    drop(insert);

    if widen {
        tx.execute("UPDATE gpkg_geometry_columns SET geometry_type_name = 'GEOMETRY' WHERE table_name = ?1", [&table]).map_err(err)?;
    }
    if report.inserted + report.updated + report.deleted > 0 || !report.columns.is_empty() {
        let b = changed_box;
        tx.execute(
            "UPDATE gpkg_contents SET last_change = ?2, min_x = CASE WHEN ?3 IS NULL THEN min_x ELSE min(coalesce(min_x, ?3), ?3) END, min_y = CASE WHEN ?4 IS NULL THEN min_y ELSE min(coalesce(min_y, ?4), ?4) END, max_x = CASE WHEN ?5 IS NULL THEN max_x ELSE max(coalesce(max_x, ?5), ?5) END, max_y = CASE WHEN ?6 IS NULL THEN max_y ELSE max(coalesce(max_y, ?6), ?6) END WHERE table_name = ?1",
            params![table, now_iso(), b.map(|e| e[0]), b.map(|e| e[1]), b.map(|e| e[2]), b.map(|e| e[3])],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(report)
}

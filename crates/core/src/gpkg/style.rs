//! La simbología de HIPSO guardada dentro del archivo, en una tabla propia (`hipso_styles`, una
//! fila por capa). No toca la tabla `layer_styles` de otros programas.

use std::path::Path;

use rusqlite::{OptionalExtension, params};

use super::db::{now_iso, open_read, open_write, sql_err};
use crate::Result;

/// La simbología guardada de una capa, si la tiene.
pub fn style(path: &Path, table: &str) -> Result<Option<String>> {
    let con = open_read(path)?;
    let read = || -> rusqlite::Result<Option<String>> {
        let there = con
            .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'hipso_styles'", [], |_| Ok(()))
            .optional()?;
        if there.is_none() {
            return Ok(None);
        }
        con.query_row("SELECT style FROM hipso_styles WHERE table_name = ?1 COLLATE NOCASE", [table], |r| r.get(0))
            .optional()
    };
    read().map_err(|e| sql_err(path, e))
}

/// Guarda (o sustituye) la simbología de una capa.
pub fn set_style(path: &Path, table: &str, style: &str) -> Result<()> {
    let mut con = open_write(path)?;
    let info = super::read::info_of(&con, path, Some(table))?;
    let mut write = || -> rusqlite::Result<()> {
        let tx = con.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS hipso_styles (table_name TEXT NOT NULL PRIMARY KEY, style TEXT NOT NULL, last_change DATETIME NOT NULL)",
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO hipso_styles (table_name, style, last_change) VALUES (?1, ?2, ?3)",
            params![info.table, style, now_iso()],
        )?;
        tx.commit()
    };
    write().map_err(|e| sql_err(path, e))
}

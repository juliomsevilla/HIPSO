//! Qué rejillas necesita una transformación entre dos sistemas de coordenadas y dónde están: el
//! informe de `hipso grids`, y su descarga de la CDN de PROJ.

use crate::{Error, Result};
use hipso_crs::{SpatialRef, Transformer};

/// Los directorios en los que se buscan rejillas, con cuántos archivos de rejillas tiene cada uno.
pub fn directories() -> Vec<(std::path::PathBuf, usize)> {
    hipso_crs::grid_search_dirs()
        .into_iter()
        .filter(|d| d.is_dir())
        .map(|d| {
            let n = std::fs::read_dir(&d)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| {
                            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                            n.ends_with(".tif") || n.ends_with(".gsb") || n.ends_with(".gtx")
                        })
                        .count()
                })
                .unwrap_or(0);
            (d, n)
        })
        .collect()
}

fn parse(s: &str) -> Result<SpatialRef> {
    let spec = if s.chars().all(|c| c.is_ascii_digit()) { format!("EPSG:{s}") } else { s.to_string() };
    SpatialRef::parse(&spec).map_err(|e| Error::Param(format!("el sistema «{s}» no se reconoce: {e}")))
}

/// El informe de la transformación de `from` a `to` (códigos EPSG o cualquier definición): las
/// transformaciones candidatas por orden de preferencia y, de cada una, sus rejillas con su ruta o
/// «falta». Con `fetch`, descarga de la CDN de PROJ las rejillas que faltan de las candidatas que
/// solo necesitan rejillas de la CDN, y lo dice. Devuelve el texto y cuántas rejillas faltan aún.
pub fn report(from: &str, to: &str, fetch: bool) -> Result<(String, usize)> {
    let (a, b) = (parse(from)?, parse(to)?);
    let new = || hipso_crs::with_all_grids_assumed(|| Transformer::new(&a, &b)).map_err(|e| Error::Param(e.to_string()));
    let t = new()?;
    let mut text = String::new();
    let mut fetched = Vec::new();
    if fetch {
        for op in t.grid_needs() {
            for g in &op.grids {
                if g.path.is_none() && !g.builtin && !g.optional && g.on_cdn && !fetched.contains(&g.name) {
                    match hipso_crs::fetch_grid(&g.name) {
                        Ok(p) => text.push_str(&format!("descargada {} -> {}\n", g.name, p.display())),
                        Err(e) => text.push_str(&format!("no se pudo descargar {}: {e}\n", g.name)),
                    }
                    fetched.push(g.name.clone());
                }
            }
        }
    }
    let ops = if fetch {
        new()?.grid_needs()
    } else {
        t.grid_needs()
    };
    if ops.is_empty() {
        text.push_str("Sin transformación de datum: los dos sistemas comparten datum o no hay operación registrada.\n");
    }
    let mut missing = 0;
    for (i, op) in ops.iter().enumerate() {
        let acc = if op.accuracy < 0.0 { "precisión desconocida".to_string() } else { format!("±{} m", op.accuracy) };
        let area = op
            .bounds
            .map(|b| format!(" · área {:.2},{:.2},{:.2},{:.2}", b[0], b[1], b[2], b[3]))
            .unwrap_or_default();
        text.push_str(&format!(
            "{}. {}{} ({acc}{area}){}\n",
            i + 1,
            if op.vertical { "[alturas] " } else { "" },
            if op.name.is_empty() { "(sin nombre)" } else { &op.name },
            if op.usable() { "" } else { "  <- no utilizable: faltan rejillas" }
        ));
        for g in &op.grids {
            match &g.path {
                Some(p) => text.push_str(&format!("     {}  {}\n", g.name, p.display())),
                None if g.builtin => text.push_str(&format!("     {}  incluida en HIPSO\n", g.name)),
                None => {
                    if !g.optional {
                        missing += 1;
                    }
                    text.push_str(&format!(
                        "     {}  FALTA{}{}\n",
                        g.name,
                        if g.optional { " (opcional)" } else { "" },
                        if g.on_cdn { " · está en la CDN de PROJ (hipso grids --fetch)" } else { "" }
                    ));
                }
            }
        }
        if op.grids.is_empty() {
            text.push_str("     (sin rejillas)\n");
        }
    }
    Ok((text, missing))
}

/// Los datos de PROJ de otros programas instalados (QGIS, Homebrew, el sistema) que HIPSO usa solo.
pub fn installed_dirs() -> Vec<std::path::PathBuf> {
    hipso_crs::installed_proj_dirs()
}

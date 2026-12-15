//! «Estadísticas de zona»: se arrastra un rectángulo sobre la planta (o se pulsa en una celda) y
//! salen, por capa ráster y por banda, las estadísticas de las celdas cuyo centro queda dentro, con
//! el gráfico espectral de las capas de varias bandas.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use hipso_core::pyramid::Pyramid;
use hipso_core::rasterproc::{self, RasterStats};

use super::*;

/// Celdas por banda que se leen como mucho: de una zona mayor se toma una de cada `step`.
const MOST_CELLS: f64 = 4e6;

pub struct Band {
    pub name: String,
    /// `None` si ninguna celda de la zona tiene valor.
    pub stats: Option<RasterStats>,
}

#[derive(Clone)]
pub struct Table {
    pub layer: String,
    pub bands: std::sync::Arc<Vec<Band>>,
    /// Se leyó una celda de cada `step` por cada lado.
    pub step: usize,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Region {
    /// El rectángulo medido (x mínima, y mínima, x máxima, y máxima), que queda dibujado.
    pub rect: Option<[f64; 4]>,
    job: Option<Receiver<Vec<Table>>>,
    tables: Option<Vec<Table>>,
}

impl Region {
    #[cfg(test)]
    pub fn tables(&self) -> Option<&[Table]> {
        self.tables.as_deref()
    }
}

/// De dónde salen las celdas de una capa.
enum Cells {
    /// Ya recortadas de la rejilla en memoria.
    Ready(Grid),
    /// De su archivo, con el rectángulo en el sistema de la imagen.
    File(Arc<Pyramid>, [f64; 4]),
}

/// Las columnas (o filas) cuyo centro cae entre `a` y `b`, medidos en celdas desde el borde; si el
/// intervalo no alcanza ningún centro (un clic), la celda en la que está.
fn centred(a: f64, b: f64, n: usize) -> Option<(usize, usize)> {
    let (mut from, mut to) = ((a - 0.5).ceil(), (b - 0.5).floor() + 1.0);
    if to <= from {
        from = ((a + b) / 2.0).floor();
        to = from + 1.0;
    }
    let (from, to) = (from.max(0.0), to.min(n as f64));
    (to > from).then_some((from as usize, to as usize))
}

fn crop(g: &Grid, rect: [f64; 4]) -> Option<Grid> {
    let top = g.y0 + g.rows as f64 * g.cell;
    let (c0, c1) = centred((rect[0] - g.x0) / g.cell, (rect[2] - g.x0) / g.cell, g.cols)?;
    let (r0, r1) = centred((top - rect[3]) / g.cell, (top - rect[1]) / g.cell, g.rows)?;
    let data = (r0..r1)
        .flat_map(|r| g.data[r * g.cols + c0..r * g.cols + c1].iter().copied())
        .collect();
    Some(Grid {
        x0: g.x0 + c0 as f64 * g.cell,
        y0: top - r1 as f64 * g.cell,
        cell: g.cell,
        cols: c1 - c0,
        rows: r1 - r0,
        data,
    })
}

fn band_of(name: String, g: &Grid) -> Band {
    Band {
        name,
        stats: rasterproc::stats(g, 1).ok(),
    }
}

fn measure(layer: String, cells: Cells) -> Option<Table> {
    let failed = |layer, error| Table {
        layer,
        bands: Arc::default(),
        step: 1,
        error: Some(error),
    };
    let (bands, step) = match cells {
        Cells::Ready(g) => (vec![band_of("1".into(), &g)], 1),
        Cells::File(pyr, rect) => {
            let l = pyr.levels[0];
            let (c0, c1) = centred(
                (rect[0] - pyr.x0) / pyr.cell,
                (rect[2] - pyr.x0) / pyr.cell,
                l.cols as usize,
            )?;
            let (r0, r1) = centred(
                (pyr.y_top - rect[3]) / pyr.cell,
                (pyr.y_top - rect[1]) / pyr.cell,
                l.rows as usize,
            )?;
            let step = (((c1 - c0) as f64 * (r1 - r0) as f64 / MOST_CELLS)
                .sqrt()
                .ceil() as usize)
                .max(1);
            let at = |c: usize, inset: f64| pyr.x0 + (c as f64 + inset) * pyr.cell;
            let down = |r: usize, inset: f64| pyr.y_top - (r as f64 + inset) * pyr.cell;
            let window = [at(c0, 0.25), down(r1, -0.25), at(c1, -0.25), down(r0, 0.25)];
            let img = match pyr.read_step(0, window, step) {
                Ok(img) => img,
                Err(e) => return Some(failed(layer, e.to_string())),
            };
            let (x0, y0, cell, cols, rows) = (img.x0, img.y0, img.cell, img.cols, img.rows);
            let bands = img
                .bands
                .into_iter()
                .enumerate()
                .map(|(b, data)| {
                    band_of(
                        pyr.band_label(b),
                        &Grid {
                            x0,
                            y0,
                            cell,
                            cols,
                            rows,
                            data,
                        },
                    )
                })
                .collect();
            (bands, step)
        }
    };
    Some(Table {
        layer,
        bands: Arc::new(bands),
        step,
        error: None,
    })
}

const COLUMNS: [&str; 12] = [
    "celdas",
    "vacías",
    "media",
    "mediana",
    "desviación",
    "snr",
    "min",
    "max",
    "p5",
    "p25",
    "p75",
    "p95",
];

fn values(s: &RasterStats) -> [String; 12] {
    let snr = if s.std > 0.0 {
        number(s.mean / s.std)
    } else {
        String::new()
    };
    let [p5, p25, p75, p95] = s.percentiles.map(number);
    [
        s.count.to_string(),
        s.empty.to_string(),
        number(s.mean),
        number(s.median),
        number(s.std),
        snr,
        number(s.min),
        number(s.max),
        p5,
        p25,
        p75,
        p95,
    ]
}

/// Cuatro decimales como mucho, sin ceros de más.
fn number(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Las tablas como texto separado por tabuladores, que una hoja de cálculo pega en columnas.
pub fn text(tables: &[Table]) -> String {
    let mut out = format!("capa\tbanda\t{}\n", COLUMNS.join("\t"));
    for t in tables {
        for b in t.bands.iter() {
            let row = b
                .stats
                .as_ref()
                .map_or_else(|| "\t".repeat(COLUMNS.len() - 1), |s| values(s).join("\t"));
            out += &format!("{}\t{}\t{row}\n", t.layer, b.name);
        }
    }
    out
}

/// Lo mismo separado por comas, con los nombres entre comillas.
pub fn csv(tables: &[Table]) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = format!("capa,banda,{}\n", COLUMNS.join(","));
    for t in tables {
        for b in t.bands.iter() {
            let row = b
                .stats
                .as_ref()
                .map_or_else(|| ",".repeat(COLUMNS.len() - 1), |s| values(s).join(","));
            out += &format!("{},{},{row}\n", quote(&t.layer), quote(&b.name));
        }
    }
    out
}

/// La media de cada banda y, por encima y por debajo, una desviación típica.
fn spectrum(ui: &mut egui::Ui, bands: &[Band], t: &Tokens) {
    let points: Vec<(f64, f64, f64)> = bands
        .iter()
        .enumerate()
        .filter_map(|(k, b)| b.stats.as_ref().map(|s| ((k + 1) as f64, s.mean, s.std)))
        .collect();
    let lo = points
        .iter()
        .map(|p| p.1 - p.2)
        .fold(f64::INFINITY, f64::min);
    let hi = points
        .iter()
        .map(|p| p.1 + p.2)
        .fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return;
    }
    let margin = (hi - lo) * 0.05;
    let frame = crate::charts::frame(
        ui,
        Vec2::new(ui.available_width().clamp(320.0, 620.0), 190.0),
        "Espectro: media ± desviación",
        "banda",
        "valor",
        [0.5, lo - margin],
        [bands.len() as f64 + 0.5, hi + margin],
        false,
        false,
    );
    for (sign, width) in [(0.0, 2.0), (1.0, 0.8), (-1.0, 0.8)] {
        let line: Vec<Pos2> = points
            .iter()
            .map(|p| frame.to(p.0, p.1 + sign * p.2))
            .collect();
        for w in line.windows(2) {
            frame
                .painter
                .line_segment([w[0], w[1]], Stroke::new(width, t.accent));
        }
        if sign == 0.0 {
            for p in line {
                frame.painter.circle_filled(p, 3.0, t.accent);
            }
        }
    }
}

impl App {
    /// Empieza a medir las capas ráster visibles que tocan `rect`; las de archivo se leen aparte.
    pub fn region_start(&mut self, ctx: &egui::Context, rect: [f64; 4]) {
        let work: Vec<(String, Cells)> = self
            .refs
            .iter()
            .rev()
            .filter(|r| r.visible)
            .filter_map(|r| {
                let cells = match &r.kind {
                    RefKind::Raster { grid, full, .. } => {
                        Cells::Ready(crop(full.as_deref().unwrap_or(grid), rect)?)
                    }
                    RefKind::Image(il) => Cells::File(il.pyr.clone(), il.image_rect(rect)?),
                    RefKind::Vector(_) | RefKind::Splat(_) => return None,
                };
                Some((r.name.clone(), cells))
            })
            .collect();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(
                work.into_iter()
                    .filter_map(|(name, c)| measure(name, c))
                    .collect(),
            );
            ctx.request_repaint();
        });
        self.region = Region {
            rect: Some(rect),
            job: Some(rx),
            tables: None,
        };
    }

    pub fn region_window(&mut self, ctx: &egui::Context) {
        if let Some(t) = self.region.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.region.job, self.region.tables) = (None, Some(t));
        }
        let Some(rect) = self.region.rect else {
            return;
        };
        let t = self.tokens();
        let mut open = true;
        let mut export = None;
        egui::Window::new("Estadísticas de zona")
            .open(&mut open)
            .default_pos(egui::pos2(470.0, 110.0))
            .default_width(820.0)
            .default_height(640.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(format!(
                    "X {:.2} a {:.2} · Y {:.2} a {:.2}",
                    rect[0], rect[2], rect[1], rect[3]
                ));
                let Some(tables) = &self.region.tables else {
                    ui.spinner();
                    return;
                };
                if tables.is_empty() {
                    ui.label("No hay ningún ráster visible en esa zona.");
                    return;
                }
                ui.horizontal(|ui| {
                    if ui
                        .button("Copiar")
                        .on_hover_text("Las tablas de todas las capas, al portapapeles")
                        .clicked()
                    {
                        ui.ctx().copy_text(text(tables));
                    }
                    if ui
                        .button("Exportar CSV…")
                        .on_hover_text("Las tablas de todas las capas, a un archivo")
                        .clicked()
                    {
                        export = Some(csv(tables));
                    }
                });
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (k, table) in tables.iter().enumerate() {
                            ui.separator();
                            ui.strong(&table.layer);
                            if let Some(e) = &table.error {
                                ui.label(e);
                                continue;
                            }
                            if table.step > 1 {
                                ui.label(format!(
                                    "Zona grande: se ha leído una celda de cada {} por cada lado.",
                                    table.step
                                ));
                            }
                            egui::Grid::new(("zona", k)).striped(true).show(ui, |ui| {
                                ui.label("banda");
                                for c in COLUMNS {
                                    ui.label(c);
                                }
                                ui.end_row();
                                for b in table.bands.iter() {
                                    ui.label(&b.name);
                                    match &b.stats {
                                        Some(s) => values(s).into_iter().for_each(|v| {
                                            ui.monospace(v);
                                        }),
                                        None => {
                                            ui.label("sin celdas");
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                            if table.bands.len() > 1 {
                                spectrum(ui, &table.bands, &t);
                            }
                        }
                    });
            });
        if let Some(content) = export
            && let Some(p) = crate::prefs::dialog()
                .add_filter("CSV", &["csv"])
                .set_file_name("zona.csv")
                .save_file()
            && let Err(e) = std::fs::write(&p, content)
        {
            self.fail(format!("No se pudo guardar {}: {e}", p.display()));
        }
        if !open {
            self.region = Region::default();
        }
    }
}

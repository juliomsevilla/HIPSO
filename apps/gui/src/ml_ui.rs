//! Lo que las ventanas de aprendizaje automático añaden a las genéricas: la tabla que dice de qué
//! ráster y banda sale cada variable y, al aplicar un modelo, con qué variable del modelo se une.

use std::collections::BTreeMap;
use std::path::PathBuf;

use hipso_core::ml::frame::StackSpec;
use hipso_core::ml::job::{self, Preview};

use super::*;
use crate::theme::Tokens;

/// Las herramientas cuya ventana lleva la tabla de variables.
pub fn has_variables(tool: &str) -> bool {
    matches!(tool, "ml-check" | "ml-cluster" | "ml-train" | "ml-apply")
}

/// Las opciones que van en «Ajustes avanzados»: lo que casi nunca hay que tocar. Quedan a la vista
/// los rásteres, las muestras, el método y los pocos números que cambian el resultado.
pub fn advanced(tool: &str, id: &str) -> bool {
    if !has_variables(tool) {
        return false;
    }
    match id {
        "extent" | "epsg" | "src_nodata" | "seed" => true,
        _ => match tool {
            "ml-train" => matches!(
                id,
                "split" | "block" | "repeats" | "max_per_class" | "max_per_polygon" | "trees" | "max_depth" | "min_leaf" | "mtry"
                    | "tree_sample" | "rounds" | "eta" | "depth" | "lambda" | "gamma" | "min_child_weight" | "subsample"
                    | "colsample" | "early_stop"
            ),
            "ml-cluster" => matches!(id, "min_groups" | "max_groups" | "min_size" | "split_std" | "merge_dist" | "starts" | "sample"),
            _ => false,
        },
    }
}

/// Lo último que se comprobó en una ventana y con qué ajustes: si cambian, la tabla se marca como
/// desactualizada en lugar de enseñar algo que ya no corresponde.
pub struct Checked {
    key: String,
    result: Option<Result<Preview, String>>,
    rx: Option<std::sync::mpsc::Receiver<Result<Preview, String>>>,
    started: std::time::Instant,
}

fn first(args: &BTreeMap<String, Vec<String>>, id: &str) -> String {
    args.get(id)
        .and_then(|v| v.first())
        .cloned()
        .unwrap_or_default()
}

fn key_of(tool: &str, args: &BTreeMap<String, Vec<String>>) -> String {
    let mut k = args.get("inputs").map(|v| v.join("|")).unwrap_or_default();
    for id in ["cell", "extent", "epsg", "src_nodata"] {
        k.push('#');
        k.push_str(&first(args, id));
    }
    if tool == "ml-apply" {
        k.push('#');
        k.push_str(&first(args, "model"));
    }
    k
}

fn spec_of(args: &BTreeMap<String, Vec<String>>) -> Result<StackSpec, String> {
    let inputs: Vec<PathBuf> = args
        .get("inputs")
        .map(|v| v.iter().map(PathBuf::from).collect())
        .unwrap_or_default();
    let epsg = match first(args, "epsg").trim() {
        "" => None,
        t => Some(
            t.parse::<u16>()
                .map_err(|_| format!("el EPSG «{t}» no es un número"))?,
        ),
    };
    let nodata = match first(args, "src_nodata").trim() {
        "" => None,
        t => Some(
            t.replace(',', ".")
                .parse::<f32>()
                .map_err(|_| format!("«{t}» no es un valor sin datos válido"))?,
        ),
    };
    StackSpec::from_options(
        inputs,
        &first(args, "cell"),
        &first(args, "extent"),
        epsg,
        nodata,
    )
    .map_err(|e| e.to_string())
}

fn check(tool: &str, args: &BTreeMap<String, Vec<String>>) -> Result<Preview, String> {
    let spec = spec_of(args)?;
    if tool == "ml-apply" {
        let model = first(args, "model");
        if model.trim().is_empty() {
            return Err("elige el modelo".into());
        }
        job::preview_apply(&spec, &PathBuf::from(model)).map_err(|e| e.to_string())
    } else {
        job::preview_stack(&spec).map_err(|e| e.to_string())
    }
}

/// El bloque «Variables»: el botón que lo calcula y, debajo, la rejilla común y la tabla. Solo
/// abre las cabeceras de los rásteres, sin leer píxeles.
pub fn section(
    ui: &mut egui::Ui,
    t: &Tokens,
    tool: &str,
    args: &BTreeMap<String, Vec<String>>,
    last: &mut Option<Checked>,
) {
    let ready = args.get("inputs").is_some_and(|v| !v.is_empty())
        && (tool != "ml-apply" || !first(args, "model").trim().is_empty());
    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("Variables").strong());
    let what = if tool == "ml-apply" {
        "Enseña con qué variable del modelo se une cada banda y con qué rejilla se aplicaría."
    } else {
        "Enseña la rejilla común y de qué ráster y banda sale cada variable."
    };
    ui.label(egui::RichText::new(what).size(11.0).color(t.weak));
    let waiting = last.as_ref().is_some_and(|c| c.rx.is_some());
    if ui
        .add_enabled(ready && !waiting, egui::Button::new("Comprobar variables y rejilla"))
        .clicked()
    {
        // igualar rásteres de otro sistema puede tardar: va en un hilo para poder pararlo
        let (tx, rx) = std::sync::mpsc::channel();
        let (tool_s, args_c) = (tool.to_string(), args.clone());
        hipso_core::reset_cancel();
        std::thread::spawn(move || {
            let _ = tx.send(check(&tool_s, &args_c));
        });
        *last = Some(Checked {
            key: key_of(tool, args),
            result: None,
            rx: Some(rx),
            started: std::time::Instant::now(),
        });
    }
    if let Some(c) = last.as_mut()
        && let Some(rx) = &c.rx
    {
        match rx.try_recv() {
            Ok(r) => {
                hipso_core::reset_cancel();
                c.result = Some(r);
                c.rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new(format!("Comprobando… {:.0} s", c.started.elapsed().as_secs_f64()))
                            .size(11.0)
                            .color(t.weak),
                    );
                    if ui.small_button("■ Parar").clicked() {
                        hipso_core::request_cancel();
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                c.result = Some(Err("la comprobación se interrumpió".into()));
                c.rx = None;
            }
        }
    }
    let Some(c) = last.as_ref() else { return };
    if c.key != key_of(tool, args) {
        ui.label(
            egui::RichText::new("Los rásteres o los ajustes han cambiado: vuelve a comprobar.")
                .size(11.0)
                .color(t.weak),
        );
        return;
    }
    let Some(result) = &c.result else { return };
    match result {
        Err(e) => {
            ui.label(
                egui::RichText::new(e)
                    .size(11.5)
                    .color(egui::Color32::from_rgb(200, 60, 50)),
            );
        }
        Ok(p) => {
            for n in &p.notes {
                ui.label(egui::RichText::new(n).size(11.0).color(t.weak));
            }
            let apply = tool == "ml-apply";
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .id_salt(("ml_vars", tool))
                .show(ui, |ui| {
                    egui::Grid::new(("ml_vars_grid", tool))
                        .striped(true)
                        .num_columns(if apply { 4 } else { 3 })
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Variable").strong());
                            ui.label(egui::RichText::new("Ráster").strong());
                            ui.label(egui::RichText::new("Banda").strong());
                            if apply {
                                ui.label(egui::RichText::new("Usada por el modelo").strong());
                            }
                            ui.end_row();
                            for r in &p.rows {
                                ui.label(&r.variable);
                                ui.label(&r.raster);
                                ui.label(r.band.to_string());
                                if apply {
                                    ui.label(if r.used { "sí" } else { "no" });
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    }
}

//! Lo que comparten las ventanas de los procesos (LiDAR, ráster, vectorial, terreno…) para que se
//! vean y se manejen igual: dónde aparecen y cuánto miden, el párrafo de ayuda, las filas que eligen
//! archivos (de un archivo o de las capas cargadas) y la barra de ejecutar y detener.
//!
//! El orden de toda ventana de proceso es el mismo: se entiende la herramienta, se decide con las
//! opciones, se elige dónde guardar y se ejecuta.
//! 1. la descripción de lo que hace y, debajo, los avisos en naranja (`begin`, `note`);
//! 2. las entradas, con «Archivo…» y «De las capas cargadas» (`pick::raster`, `pick::vector`,
//!    `pick::path_row`), y los ajustes;
//! 3. al pie, «Guardar en» y la barra de ejecutar y detener (`footer`).

use super::*;

use std::cell::RefCell;
use std::path::PathBuf;

/// Qué capas cargadas ofrece [`pick::path_row`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layers {
    Raster,
    Vector,
    Cloud,
}

type Loaded = Vec<(String, PathBuf)>;

thread_local! {
    /// Los rásteres, las capas vectoriales y las nubes que hay en el mapa; el programa lo renueva cada
    /// fotograma para que cualquier fila de archivo pueda ofrecerlos sin recibirlos por parámetro.
    static LOADED: RefCell<(Loaded, Loaded, Loaded)> = const { RefCell::new((Vec::new(), Vec::new(), Vec::new())) };
}

/// Fija las capas del mapa que ofrecen las filas de archivo.
pub fn set_loaded(rasters: Loaded, vectors: Loaded, clouds: Loaded) {
    LOADED.with(|l| *l.borrow_mut() = (rasters, vectors, clouds));
}

/// Las capas del mapa de un tipo y el texto de cuando no hay ninguna.
pub fn loaded_of(kind: Layers) -> (Loaded, &'static str) {
    LOADED.with(|l| {
        let l = l.borrow();
        match kind {
            Layers::Raster => (l.0.clone(), "No hay rásteres cargados"),
            Layers::Vector => (l.1.clone(), "No hay capas vectoriales cargadas"),
            Layers::Cloud => (l.2.clone(), "No hay nubes cargadas"),
        }
    })
}

/// Un desplegable que sirve dentro de un menú emergente. Allí un `ComboBox` no vale: solo puede
/// haber un emergente abierto y abrir el suyo cierra el menú que lo contiene. Este despliega la
/// lista dentro del propio menú. Devuelve verdadero cuando cambia la elección.
pub fn inline_combo<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    id: &str,
    items: &[(T, String)],
    value: &mut T,
) -> bool {
    let key = ui.make_persistent_id(id);
    let mut open = ui.ctx().data_mut(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let mut changed = false;
    ui.vertical(|ui| {
        let current = items.iter().find(|i| i.0 == *value).map_or("…", |i| i.1.as_str());
        if ui.button(format!("{current}  {}", if open { "⏶" } else { "⏷" })).clicked() {
            open = !open;
        }
        if open {
            egui::ScrollArea::vertical().id_salt(key).max_height(160.0).show(ui, |ui| {
                for (item, text) in items {
                    if ui.selectable_label(*item == *value, text).clicked() {
                        changed = *item != *value;
                        *value = item.clone();
                        open = false;
                    }
                }
            });
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(key, open));
    changed
}

/// Ancho con el que se abren las ventanas de proceso.
pub const WIDTH: f32 = 560.0;

/// La y de la que cuelgan las ventanas de proceso: justo bajo la cinta y los avisos que haya
/// (el aviso de capa añadida o del sistema de coordenadas), no una cifra fija que los tape.
pub fn top_y(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new("free_top")))
        .unwrap_or(182.0)
        + 8.0
}

/// La ventana de un proceso con la posición, el ancho y el desplazamiento de todas: a la derecha,
/// bajo la cinta, fuera del camino del mapa.
pub fn window<'a>(ctx: &egui::Context, title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    let title: egui::WidgetText = title.into();
    let top = top_y(ctx);
    egui::Window::new(title)
        .default_pos([(ctx.content_rect().right() - 600.0).max(320.0), top])
        .vscroll(true)
        // sin esto egui abre con unos 400 puntos y las opciones de abajo quedan sin ver
        .default_height((ctx.content_rect().bottom() - top - 80.0).max(240.0))
        .max_height((ctx.content_rect().height() - 90.0).max(240.0))
        .default_width(WIDTH)
}

/// Los avisos de una ventana: los de este fotograma y los que se enseñan.
#[derive(Default)]
struct Notes {
    new: Vec<String>,
    shown: Vec<String>,
}

thread_local! {
    /// Los avisos de cada ventana de proceso abierta, y la ventana que se está dibujando. Como las
    /// ventanas se dibujan de arriba abajo y los avisos van arriba, se enseñan los del fotograma
    /// anterior (un fotograma de retraso que nadie nota).
    static NOTES: RefCell<(std::collections::HashMap<egui::Id, Notes>, Option<egui::Id>)> =
        RefCell::new((std::collections::HashMap::new(), None));
}

/// Un aviso de la ventana (algo que falta, algo que no cuadra): sale en naranja bajo la descripción,
/// en lugar de en el sitio del control al que se refiere. Se llama cada fotograma mientras el aviso
/// valga, y siempre después de [`begin`], que fija de qué ventana es.
pub fn note(text: impl Into<String>) {
    let text = text.into();
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        let Some(id) = n.1 else { return };
        let notes = n.0.entry(id).or_default();
        if !notes.new.contains(&text) {
            notes.new.push(text);
        }
    });
}

pub const WARNING: egui::Color32 = egui::Color32::from_rgb(230, 160, 60);

/// El principio de toda ventana de proceso: la descripción de lo que hace, en gris y letra pequeña,
/// y debajo los avisos vigentes, en naranja.
pub fn begin(ui: &mut egui::Ui, weak: egui::Color32, description: &str) {
    let id = ui.id();
    let shown = NOTES.with(|n| {
        let mut n = n.borrow_mut();
        n.1 = Some(id);
        n.0.entry(id).or_default().shown.clone()
    });
    ui.label(egui::RichText::new(description).color(weak).size(11.0));
    for n in &shown {
        ui.label(egui::RichText::new(n).color(WARNING).size(11.0));
    }
    ui.add_space(4.0);
    ui.separator();
    let chosen = scope_row(ui);
    BATCH.with(|b| b.borrow_mut().scope = chosen);
}

/// Cierra el fotograma de avisos de la ventana: lo que se avisó ahora es lo que se enseña en el
/// fotograma siguiente. Lo hace [`footer`]; las ventanas sin pie lo llaman a mano.
pub fn end(ctx: &egui::Context) {
    let changed = NOTES.with(|n| {
        let mut n = n.borrow_mut();
        let Some(id) = n.1 else { return false };
        let notes = n.0.entry(id).or_default();
        let new = std::mem::take(&mut notes.new);
        let changed = new != notes.shown;
        notes.shown = new;
        changed
    });
    if changed {
        ctx.request_repaint();
    }
}

/// Si la ventana que se dibuja aún no ha dado ningún aviso en este fotograma.
fn no_notes() -> bool {
    NOTES.with(|n| {
        let n = n.borrow();
        n.1.and_then(|id| n.0.get(&id)).is_none_or(|x| x.new.is_empty())
    })
}

/// El botón principal de una ventana de proceso con el aspecto de la barra de ejecutar, para las
/// ventanas cuyo botón no va al pie.
pub fn primary(label: &str, accent: egui::Color32) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(format!("▶  {label}"))
            .strong()
            .color(egui::Color32::WHITE),
    )
    .fill(accent)
    .min_size(egui::vec2(120.0, 30.0))
}

/// Dibuja `add` donde toca y, si ahí no se vería, pegado al borde inferior de lo visible, por
/// encima de las opciones que queden debajo.
fn pinned<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = ui.id().with("pie");
    // la altura solo se sabe después de dibujar: vale la del fotograma anterior
    let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let natural = ui.cursor().min;
    let top = natural.y.min(ui.clip_rect().bottom() - height);
    let rect = egui::Rect::from_min_size(
        egui::pos2(natural.x, top),
        egui::vec2(ui.available_width(), height),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if height > 0.0 && top < natural.y {
        let back = rect.expand2(egui::vec2(4.0, 2.0));
        // sin esto un clic en un hueco del pie llegaría al control que tapa
        child.interact(back, id.with("fondo"), egui::Sense::click());
        let fill = child.visuals().window_fill;
        child.painter().rect_filled(back, 0.0, fill);
    }
    let out = add(&mut child);
    let used = child.min_rect().size();
    if (used.y - height).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, used.y));
        ui.ctx().request_repaint();
    }
    ui.allocate_space(used);
    out
}

/// El pie de toda ventana de proceso: dónde se guarda el resultado y, debajo, la barra de ejecutar.
/// Es lo último que se dibuja, y cierra el fotograma de avisos. Se entiende la herramienta, se decide
/// con las opciones, se elige dónde guardar y se ejecuta. Queda a la vista aunque la ventana no
/// quepa entera.
#[allow(clippy::too_many_arguments)]
pub fn footer(
    ui: &mut egui::Ui,
    out_dir: &mut String,
    accent: egui::Color32,
    label: &str,
    ready: bool,
    busy: bool,
    why: &str,
    stop: &mut bool,
) -> bool {
    let group = BATCH.with(|b| b.borrow_mut().scope.take());
    if !ready && group.is_none() && !busy && no_notes() {
        note(why);
    }
    end(ui.ctx());
    let go = pinned(ui, |ui| {
        ui.separator();
        crate::tools::output_row(ui, out_dir);
        ui.add_space(2.0);
        match &group {
            Some(g) => group_bar(ui, accent, g),
            None => run_bar(ui, accent, label, ready, busy, why, stop),
        }
    });
    match group {
        Some((id, ..)) if go => {
            BATCH.with(|b| {
                let mut b = b.borrow_mut();
                if let Some((tool, preset)) = b.current.take() {
                    b.pending = Some(Pending { tool, preset, group: id });
                }
            });
            false
        }
        _ => go,
    }
}

/// Un grupo que una ventana puede recibir como entrada.
#[derive(Clone)]
pub struct BatchGroup {
    pub id: u32,
    pub name: String,
    pub files: Vec<PathBuf>,
    /// La selección de varias capas o nubes, y no un grupo con nombre.
    pub selection: bool,
}

/// Lo que pide una ventana al procesar un grupo: la herramienta de la línea de órdenes, sus opciones
/// fijas (el producto de terreno, por ejemplo) y el grupo.
pub struct Pending {
    pub tool: String,
    pub preset: Vec<(String, String)>,
    pub group: u32,
}

#[derive(Default)]
struct BatchState {
    schema: Option<std::sync::Arc<hipso_core::model::Schema>>,
    groups: Vec<BatchGroup>,
    /// El título de la ventana que se abre, hasta que su descripción la identifica.
    /// La herramienta que declara la ventana (las genéricas, que no se reconocen por el título).
    declared: Option<(String, Vec<(String, String)>)>,
    /// Una ventana sin orden equivalente que trabaja con todo a la vez, y por qué.
    whole: Option<String>,
    /// La herramienta y opciones de la ventana cuyo pie se está dibujando.
    current: Option<(String, Vec<(String, String)>)>,
    scope: Option<(u32, String)>,
    /// La capa seleccionada que se acaba de elegir en «Aplicar a», para que la ventana la ponga de entrada.
    single: Option<PathBuf>,
    pending: Option<Pending>,
}

thread_local! {
    static BATCH: RefCell<BatchState> = RefCell::new(BatchState::default());
}

/// Lo que ven los pies de las ventanas: el esquema de las herramientas y los grupos abiertos.
pub fn set_batch_context(schema: Option<std::sync::Arc<hipso_core::model::Schema>>, groups: Vec<BatchGroup>) {
    BATCH.with(|b| {
        let mut b = b.borrow_mut();
        b.schema = schema;
        b.groups = groups;
    });
}

/// La ventana que se dibuja equivale a esta herramienta de la línea de órdenes.
pub fn batch_tool(tool: &str) {
    batch_tool_with(tool, Vec::new());
}

/// Declara una ventana que no tiene sentido capa por capa y no equivale a ninguna orden: su fila
/// «Aplicar a» sale desactivada con este motivo.
pub fn batch_whole(why: &str) {
    BATCH.with(|b| b.borrow_mut().whole = Some(why.to_string()));
}

/// Como [`batch_tool`], con las opciones que la propia ventana fija (el producto de terreno de cada
/// ventana, por ejemplo).
pub fn batch_tool_with(tool: &str, preset: Vec<(String, String)>) {
    BATCH.with(|b| b.borrow_mut().declared = Some((tool.to_string(), preset)));
}

/// Si se pidió procesar un grupo desde la ventana de `tool`, lo pedido.
pub fn take_batch(tool: &str) -> Option<Pending> {
    BATCH.with(|b| {
        let mut b = b.borrow_mut();
        if b.pending.as_ref().is_some_and(|p| p.tool == tool) {
            b.pending.take()
        } else {
            None
        }
    })
}

/// Lo pedido por una ventana que no lo recoge ella misma.
pub fn take_any_batch() -> Option<Pending> {
    BATCH.with(|b| b.borrow_mut().pending.take())
}

/// Las «capas» que no son un grupo: la selección de varias capas o de varias nubes del explorador.
pub const SELECTED_LAYERS: u32 = u32::MAX - 1;
pub const SELECTED_CLOUDS: u32 = u32::MAX - 2;

/// El texto de una opción de la fila «Aplicar a» que es un grupo o una selección.
pub fn scope_label(name: &str, n: usize, selection: bool) -> String {
    if selection && n == 1 {
        "Capa seleccionada".to_string()
    } else if selection {
        format!("Selección ({n})")
    } else {
        format!("Grupo «{name}» ({n})")
    }
}

/// La fila «Aplicar a» de toda ventana de proceso: siempre arriba, justo bajo la descripción, y con
/// el mismo aspecto; los nombres de lo elegido van debajo (véase [`scope_names`]).
pub fn scope_combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, items: &[(Option<u32>, String)], pick: &mut Option<u32>) {
    ui.horizontal(|ui| {
        ui.label("Aplicar a");
        let shown = items.iter().find(|i| i.0 == *pick).map_or("", |i| i.1.as_str()).to_string();
        egui::ComboBox::from_id_salt(id).width(SCOPE_WIDTH).selected_text(shown).show_ui(ui, |ui| {
            for (value, text) in items {
                ui.selectable_value(pick, *value, text);
            }
        });
    });
}

const SCOPE_WIDTH: f32 = 280.0;

/// Los nombres de las capas a las que se aplica la ventana, bajo la fila «Aplicar a».
pub fn scope_names(ui: &mut egui::Ui, names: &[String]) {
    const SHOWN: usize = 4;
    let mut text = names.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > SHOWN {
        text.push_str(&format!(" y {} más", names.len() - SHOWN));
    }
    ui.label(egui::RichText::new(text).strong()).on_hover_text(names.join("\n"));
}

/// Lo que hay que hacer para tener algo más que un elemento que elegir en «Aplicar a».
pub fn scope_hint(ui: &mut egui::Ui) {
    weak_line(ui, "Para aplicarlo a varias a la vez, agrúpalas o selecciónalas en el explorador (Ctrl o Cmd y clic).");
}

fn weak_line(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(11.0).weak());
}

/// «Aplicar a» de las ventanas hechas a mano: un elemento (lo que ya hace la ventana) o un grupo o
/// una selección de los abiertos. Sale en toda ventana que declara su herramienta: si la herramienta
/// no se puede aplicar capa por capa lo dice, en lugar de callar. Devuelve el grupo elegido, si lo hay.
fn scope_row(ui: &mut egui::Ui) -> Option<(u32, String)> {
    let (declared, whole, schema, all) = BATCH.with(|b| {
        let mut b = b.borrow_mut();
        let declared = b.declared.take();
        let whole = b.whole.take();
        b.current = None;
        (declared, whole, b.schema.clone(), b.groups.clone())
    });
    if let Some(why) = whole {
        let items = [(None, "Todas las capas a la vez".to_string())];
        let mut none = None;
        ui.add_enabled_ui(false, |ui| scope_combo(ui, "batch_scope_whole", &items, &mut none));
        weak_line(ui, &format!("No se aplica capa por capa: {why}."));
        return None;
    }
    let (tool, preset) = declared?;
    let spec = schema.as_ref().and_then(|s| s.tool(&tool))?;
    let id = egui::Id::new(("batch_scope", &tool));
    let lead = match crate::batch_ui::lead_or_reason(spec, &[]) {
        Ok(a) => a,
        Err(why) => {
            let items = [(None, "Todas las capas a la vez".to_string())];
            let mut none = None;
            ui.add_enabled_ui(false, |ui| scope_combo(ui, id, &items, &mut none));
            weak_line(ui, &format!("No se aplica capa por capa: {why}."));
            return None;
        }
    };
    let kind = hipso_core::model::arg_kind(&tool, &lead.id);
    let clouds = kind.accepts(std::path::Path::new("a.laz"))
        && !kind.accepts(std::path::Path::new("a.tif"))
        && !kind.accepts(std::path::Path::new("a.shp"));
    let groups: Vec<BatchGroup> = all
        .into_iter()
        .filter(|g| g.files.len() > 1 || !clouds)
        .filter(|g| crate::batch_ui::lead_of(spec, &g.files).is_some())
        .collect();
    let mut pick: Option<u32> = ui.ctx().data_mut(|d| d.get_temp::<Option<u32>>(id)).flatten();
    if pick.is_some_and(|p| !groups.iter().any(|g| g.id == p)) {
        pick = None;
    }
    let mut items = vec![(None, if clouds { "Todas las nubes abiertas" } else { "Un elemento" }.to_string())];
    items.extend(groups.iter().map(|g| (Some(g.id), scope_label(&g.name, g.files.len(), g.selection))));
    scope_combo(ui, id, &items, &mut pick);
    if groups.is_empty() {
        scope_hint(ui);
    }
    if clouds && pick.is_none() {
        let names: Vec<String> = loaded_of(Layers::Cloud).0.iter().map(|(n, _)| n.clone()).collect();
        if !names.is_empty() {
            scope_names(ui, &names);
        }
    }
    // una sola capa seleccionada se pone de entrada y la fila vuelve a «Un elemento»
    if let Some(g) = pick.and_then(|p| groups.iter().find(|g| g.id == p && g.files.len() == 1)) {
        BATCH.with(|b| b.borrow_mut().single = g.files.first().cloned());
        pick = None;
    }
    let chosen = pick.and_then(|p| groups.iter().find(|g| g.id == p));
    if let Some(g) = chosen {
        let names: Vec<String> = g
            .files
            .iter()
            .map(|f| f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))
            .collect();
        scope_names(ui, &names);
        let role = crate::cli_tool_ui::short_label(&tool, &lead.id).unwrap_or_else(|| lead.id.clone());
        weak_line(
            ui,
            &format!("Al pulsar se abre el proceso por lotes con esta herramienta: ahí se eligen sus opciones, y cada capa se procesa por separado y hace de «{role}»."),
        );
        BATCH.with(|b| b.borrow_mut().current = Some((tool, preset)));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, pick));
    chosen.map(|g| (g.id, g.name.clone()))
}

/// La capa seleccionada que se acaba de elegir en «Aplicar a», una sola vez: la ventana la pone como
/// su entrada principal.
pub fn take_selected_layer() -> Option<PathBuf> {
    BATCH.with(|b| b.borrow_mut().single.take())
}

/// Si en «Aplicar a» hay un grupo o una selección elegidos, dibuja el botón que abre el lote y
/// devuelve `true`: la ventana no tiene nada más que enseñar (las entradas de un elemento no valen
/// para un grupo) y debe terminar ahí.
pub fn grouped(ui: &mut egui::Ui, accent: egui::Color32) -> bool {
    let Some(g) = BATCH.with(|b| b.borrow().scope.clone()) else {
        return false;
    };
    ui.add_space(6.0);
    ui.separator();
    if group_bar(ui, accent, &g) {
        BATCH.with(|b| {
            let mut b = b.borrow_mut();
            if let Some((tool, preset)) = b.current.take() {
                b.pending = Some(Pending { tool, preset, group: g.0 });
            }
        });
    }
    end(ui.ctx());
    true
}

fn group_bar(ui: &mut egui::Ui, accent: egui::Color32, g: &(u32, String)) -> bool {
    let mut stop = false;
    let label = if g.0 >= SELECTED_CLOUDS {
        "Procesar la selección".to_string()
    } else {
        format!("Procesar el grupo «{}»", g.1)
    };
    run_bar(ui, accent, &label, true, false, "", &mut stop)
}

/// La barra de ejecutar, al pie: el botón principal a la derecha (con el color de acento) y, mientras
/// hay un proceso en marcha, un botón para detenerlo y la rueda. `ready` es si se puede ejecutar;
/// `why` es lo que dice la ayuda del botón cuando no. Devuelve si se pidió ejecutar. Pedir detener
/// activa `stop`, que el programa convierte en la cancelación del proceso.
pub fn run_bar(
    ui: &mut egui::Ui,
    accent: egui::Color32,
    label: &str,
    ready: bool,
    busy: bool,
    why: &str,
    stop: &mut bool,
) -> bool {
    let mut run = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let go = egui::Button::new(
            egui::RichText::new(format!("▶  {label}"))
                .strong()
                .color(egui::Color32::WHITE),
        )
        .fill(accent)
        .min_size(egui::vec2(120.0, 30.0));
        let hint = if busy { "Hay un proceso en marcha" } else { why };
        if ui
            .add_enabled(ready && !busy, go)
            .on_disabled_hover_text(hint)
            .clicked()
        {
            run = true;
        }
        if busy {
            if ui.button("■ Detener y borrar lo parcial").clicked() {
                *stop = true;
            }
            ui.spinner();
        }
    });
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(id: egui::Id) -> Vec<String> {
        NOTES.with(|n| n.borrow().0.get(&id).map(|x| x.shown.clone()).unwrap_or_default())
    }

    #[test]
    fn each_window_keeps_its_own_notes_and_shows_them_a_frame_later() {
        let ctx = egui::Context::default();
        let ids = std::cell::RefCell::new(Vec::<egui::Id>::new());
        let frame = |warn_a: bool| {
            ids.borrow_mut().clear();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                ..egui::RawInput::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                for (name, warn) in [("A", warn_a), ("B", false)] {
                    egui::Window::new(name).show(&ctx, |ui| {
                        begin(ui, egui::Color32::GRAY, "descripción");
                        ids.borrow_mut().push(ui.id());
                        if warn {
                            note("falta algo");
                        }
                        let mut stop = false;
                        footer(ui, &mut String::new(), egui::Color32::BLUE, "Ejecutar", true, false, "", &mut stop);
                    });
                }
            });
            out.drop_without_applying_deltas();
        };
        frame(true);
        let (a, b) = (ids.borrow()[0], ids.borrow()[1]);
        // el aviso se da en el fotograma 1 y se enseña en el 2, solo en su ventana
        assert!(shown(a) == vec!["falta algo".to_string()] && shown(b).is_empty());
        frame(true);
        assert!(shown(a) == vec!["falta algo".to_string()] && shown(b).is_empty());
        frame(false);
        assert!(shown(a).is_empty());
    }

    #[test]
    fn a_window_that_cannot_run_says_why_when_nothing_else_does() {
        let ctx = egui::Context::default();
        let id = std::cell::Cell::new(egui::Id::NULL);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            ..egui::RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            egui::Window::new("C").show(&ctx, |ui| {
                begin(ui, egui::Color32::GRAY, "descripción");
                id.set(ui.id());
                let mut stop = false;
                footer(ui, &mut String::new(), egui::Color32::BLUE, "Ejecutar", false, false, "Elige un ráster", &mut stop);
            });
        });
        out.drop_without_applying_deltas();
        assert!(shown(id.get()) == vec!["Elige un ráster".to_string()]);
    }
}

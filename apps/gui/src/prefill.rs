//! Al abrir una herramienta, su entrada principal se rellena con la capa seleccionada en
//! Contenido, si es de un tipo que admite. Todas las ventanas de proceso siguen esta regla.

use super::*;
use crate::rasterops_ui::Op as RasterOp;
use crate::vector_ui::Op as VectorOp;
use hipso_core::view::GeomKind;

impl App {
    /// Rellena la entrada de la herramienta que abre `action` con la capa seleccionada. Las listas
    /// de varios archivos solo la reciben cuando están vacías; las entradas de un archivo la toman
    /// siempre, y si la capa no les vale conservan lo que tenían.
    pub fn prefill_tool(&mut self, action: Action) {
        let Some(r) = self.sel_layer.and_then(|k| self.refs.get(k)) else {
            return;
        };
        if r.path.as_os_str().is_empty() {
            return;
        }
        let path = r.path.clone();
        let (bands, geometry) = match &r.kind {
            RefKind::Raster { .. } => (Some(1), None),
            RefKind::Image(il) => (Some(il.pyr.bands), None),
            RefKind::Vector(v) => (None, Some(v.kind)),
            RefKind::Splat(_) => return,
        };
        // un ráster que solo está en memoria (un índice sin guardar) no se puede leer
        if !path.is_file() {
            return;
        }
        let raster = bands.is_some().then(|| path.clone());
        let grid = (bands == Some(1)).then(|| path.clone());
        // una capa filtrada se da por su copia, y una de un GeoPackage con varias, con su tabla
        let source = r.source();
        let vector = geometry.is_some().then(|| source.clone());
        let polygons = (geometry == Some(GeomKind::Polygon)).then(|| source.clone());
        let set = |slot: &mut Option<PathBuf>, value: &Option<PathBuf>| {
            if value.is_some() {
                slot.clone_from(value);
            }
        };
        match action {
            Action::Terrain => set(&mut self.tt[0].input, &grid),
            Action::TerrainProduct(k) => {
                if let Some(t) = self.tt.get_mut(usize::from(k)) {
                    set(&mut t.input, &grid);
                }
            }
            Action::Ponds => set(&mut self.pt.input, &grid),
            Action::Flood => set(&mut self.fl.dtm, &grid),
            Action::Lines => set(&mut self.ln.dtm, &grid),
            Action::Route => set(&mut self.rt_route.dtm, &grid),
            Action::CutFill => {
                set(&mut self.cf.existing, &grid);
                set(&mut self.cf.regions, &polygons);
            }
            Action::Piles => {
                set(&mut self.pl.surface, &grid);
                set(&mut self.pl.piles, &polygons);
            }
            Action::Corridor => set(&mut self.co.dtm, &grid),
            Action::Obia => set(&mut self.ot.chm, &grid),
            Action::Change => set(&mut self.ct.before, &grid),
            Action::Align => {
                if let Some(p) = raster
                    && self.at.inputs.is_empty()
                {
                    let cells = crate::align_ui::describe(&p);
                    self.at.inputs.push((p, cells));
                }
            }
            Action::Reproject => {
                if let Some(p) = raster.or(vector)
                    && self.rp.inputs.is_empty()
                {
                    let info = crate::reproject_ui::info(&p);
                    self.rp.inputs.push((p, info));
                }
            }
            Action::RasterTool(_) => {
                if let Some(p) = raster
                    && self.rt.files.is_empty()
                {
                    self.rt.files.push((p, String::new()));
                }
            }
            Action::RasterOp(k) => {
                let Some(t) = self.ro.get_mut(usize::from(k)) else {
                    return;
                };
                match t.op {
                    RasterOp::Calc => {
                        if let (Some(p), Some(n)) = (raster, bands)
                            && t.calc_inputs.is_empty()
                        {
                            t.calc_inputs.push((p, n));
                        }
                    }
                    op => {
                        let wanted = if matches!(op, RasterOp::Reclass | RasterOp::Clip) { raster } else { grid };
                        if let Some(p) = wanted {
                            t.input = p.display().to_string();
                        }
                    }
                }
            }
            Action::VectorOp(k) => {
                let Some(t) = self.vt.get_mut(usize::from(k)) else {
                    return;
                };
                let fits = match t.op {
                    VectorOp::SpatialJoin => true,
                    VectorOp::Voronoi => geometry == Some(GeomKind::Point),
                    VectorOp::Centroids | VectorOp::PointOnSurface => geometry != Some(GeomKind::Point),
                    VectorOp::Buffer => geometry != Some(GeomKind::Line),
                    _ => geometry == Some(GeomKind::Polygon),
                };
                if fits {
                    set(&mut t.layer, &vector);
                }
                if t.op == VectorOp::Zonal {
                    set(&mut t.raster, &raster);
                }
            }
            _ => {}
        }
    }
}

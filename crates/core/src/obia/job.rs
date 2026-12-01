//! El análisis entero como un solo trabajo: capas → objetos → atributos → clases → archivos.

use std::path::PathBuf;

use super::attributes::{Canopy, attributes_with};
use super::classify::{self, Classified, ForestParams};
use super::layers::{CloudLayer, cloud_layers, fill_empty, local_mean, local_std};
use super::segment::{SegmentParams, segment};
use super::strata;
use super::vectorize::write_polygons;
use super::{Lattice, LayerStack, write_classes_tiff};
use crate::filter::Filter;
use crate::grid::Grid;
use crate::paths::{self, Formats};
use crate::vector::{ReadOptions, read_regions};
use crate::{Error, Result, check_cancel};

/// Cómo reciben su clase los objetos.
#[derive(Clone, Debug, PartialEq)]
pub enum ClassifyBy {
    /// Los objetos solo se describen.
    Nothing,
    /// Un archivo de texto con reglas (véase [`classify::parse_rules`]).
    Rules(PathBuf),
    /// Sin reglas ni muestras: `k` estratos según el parecido de los objetos (k-medias sobre
    /// `features`, las medias y los percentiles de las capas y la cobertura cuando está vacío).
    Kmeans {
        k: usize,
        features: Vec<String>,
        seed: u64,
    },
    /// Polígonos de muestra (un shapefile) cuyo `field` nombra la clase; un bosque aleatorio
    /// aprende de los objetos que cubren.
    Samples {
        file: PathBuf,
        field: String,
        forest: ForestParams,
    },
}

/// Une los objetos clasificados en estratos y reparte parcelas de muestra entre ellos.
#[derive(Clone, Debug, PartialEq)]
pub struct StrataOpts {
    /// Las áreas de menos de tantas celdas toman la clase de sus vecinas.
    pub min_cells: u32,
    /// Parcelas de muestra que repartir entre los estratos (0: ninguna).
    pub plots: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ObiaJob {
    /// Rásteres de una banda sobre las mismas celdas, el modelo de altura de copas el primero; cada
    /// uno es una capa con el nombre de su archivo.
    pub rasters: Vec<PathBuf>,
    /// Nubes de puntos que leer para más capas, y qué capas.
    pub clouds: Vec<PathBuf>,
    pub cloud_layers: Vec<CloudLayer>,
    pub filter: Filter,
    /// Las celdas sin puntos de las capas hechas con las nubes toman el valor de la celda más
    /// cercana que lo tenga, hasta tantas celdas de distancia (0: quedan vacías y dejan un hueco en
    /// los objetos).
    pub cloud_fill: usize,
    /// Esas capas se promedian sobre una ventana de este radio en celdas, lo que uniforma el ruido
    /// de las celdas con pocos puntos (0: no).
    pub cloud_smooth: usize,
    /// Añade la rugosidad local del primer ráster sobre una ventana de tantas celdas alrededor de
    /// cada celda (0: no).
    pub roughness: usize,
    pub segment: SegmentParams,
    pub classify: ClassifyBy,
    /// Ruta base de los resultados (su extensión se sustituye por lo que necesita cada archivo).
    pub output: PathBuf,
    pub formats: Formats,
    /// Escribe además los objetos (y los estratos) en un solo GeoPackage, `<salida>.gpkg`.
    pub gpkg: bool,
    /// Simplifica los polígonos en tantas unidades del mapa (0: contornos exactos).
    pub simplify: f64,
    /// Altura, en las unidades del modelo de altura de copas, a partir de la cual una celda cuenta
    /// como cubierta por el dosel (para el atributo `cobertura`, que usan los estratos).
    pub cover_height: f64,
    /// Une también las clases en estratos.
    pub strata: Option<StrataOpts>,
}

/// Los archivos que escribe un trabajo.
pub struct Outputs {
    /// Polígonos, cuando la salida vectorial está activada.
    pub polygons: Option<PathBuf>,
    pub table: Option<PathBuf>,
    /// El número de objeto de cada celda.
    pub objects: PathBuf,
    /// La clase de cada celda, cuando se clasifican los objetos.
    pub classes: Option<PathBuf>,
    /// Los estratos como polígonos, su tabla resumen y la clase de cada celda.
    pub strata_polygons: Option<PathBuf>,
    pub strata_table: Option<PathBuf>,
    pub strata_classes: Option<PathBuf>,
}

impl ObiaJob {
    pub fn outputs(&self) -> Outputs {
        let f = self.formats.fixed();
        let raster = |tag: &str| {
            let base = paths::swap_ext(&self.output, "tif");
            let stem = base
                .file_stem()
                .map_or(String::new(), |s| s.to_string_lossy().into_owned());
            base.with_file_name(format!("{stem}_{tag}.tif"))
        };
        Outputs {
            polygons: (f.vector || self.gpkg).then(|| paths::vector_path(&self.output)),
            table: f.csv.then(|| paths::swap_ext(&self.output, "csv")),
            objects: raster("objetos"),
            classes: (self.classify != ClassifyBy::Nothing).then(|| raster("clases")),
            strata_polygons: (self.strata.is_some() && (f.vector || self.gpkg)).then(|| {
                let b = paths::vector_path(&self.output);
                let stem = b
                    .file_stem()
                    .map_or(String::new(), |s| s.to_string_lossy().into_owned());
                let ext = b.extension().map_or_else(|| paths::vector_ext().into(), |e| e.to_string_lossy().into_owned());
                b.with_file_name(format!("{stem}_estratos.{ext}"))
            }),
            strata_table: self.strata.is_some().then(|| {
                let b = paths::swap_ext(&self.output, "csv");
                let stem = b
                    .file_stem()
                    .map_or(String::new(), |s| s.to_string_lossy().into_owned());
                b.with_file_name(format!("{stem}_estratos.csv"))
            }),
            strata_classes: self.strata.is_some().then(|| raster("estratos")),
        }
    }
}

pub fn obia(j: &ObiaJob) -> Result<String> {
    let mut inputs: Vec<&PathBuf> = j.rasters.iter().chain(&j.clouds).collect();
    match &j.classify {
        ClassifyBy::Rules(file) | ClassifyBy::Samples { file, .. } => inputs.push(file),
        ClassifyBy::Nothing | ClassifyBy::Kmeans { .. } => {}
    }
    let o = j.outputs();
    for out in [Some(&o.objects)]
        .into_iter()
        .chain(
            [&o.polygons, &o.table, &o.classes, &o.strata_polygons, &o.strata_table, &o.strata_classes]
                .map(Option::as_ref),
        )
        .flatten()
    {
        crate::paths::guard_output(&inputs, out)?;
    }
    if j.gpkg {
        crate::paths::guard_output(&inputs, &crate::paths::swap_ext(&j.output, "gpkg"))?;
    }
    let first = j.rasters.first().ok_or_else(|| {
        Error::Param("hace falta al menos un ráster (el modelo de alturas)".into())
    })?;
    // todo lo que se combina debe estar en un solo sistema de coordenadas
    let mut inputs: Vec<PathBuf> = j.rasters.clone();
    if !j.cloud_layers.is_empty() {
        inputs.extend(j.clouds.iter().cloned());
    }
    if let ClassifyBy::Samples { file, .. } = &j.classify {
        inputs.push(file.clone());
    }
    let unified = crate::crs::unify_like(&inputs, true, Some(first))?;
    let crs_warnings = unified.warnings.clone();
    let rasters = unified.all(&j.rasters);
    let clouds = unified.all(&j.clouds);
    let g = Grid::read(first)?;
    let lat = Lattice::of(&g);
    let epsg = Grid::read_epsg(first);
    let mut stack = LayerStack::new(lat, epsg);
    stack.push_grid(&paths::stem(first), &g)?;
    drop(g);
    for r in rasters.iter().skip(1) {
        // una imagen de varias bandas (una ortofoto, una imagen de satélite) da una capa por banda
        if crate::pyramid::Pyramid::open(r).is_ok_and(|p| p.bands > 1) {
            stack.push_image(&paths::stem(r), &crate::raster::read_image(r)?)?;
        } else {
            stack.push_grid(&paths::stem(r), &Grid::read(r)?)?;
        }
    }
    if !clouds.is_empty() && !j.cloud_layers.is_empty() {
        for mut l in cloud_layers(&clouds, &lat, &j.cloud_layers, &j.filter)? {
            fill_empty(&lat, &mut l.data, j.cloud_fill);
            if j.cloud_smooth > 0 {
                l.data = local_mean(&lat, &l.data, j.cloud_smooth);
            }
            stack.push(&l.name, l.data)?;
        }
    }
    if j.roughness > 0 {
        let rough = local_std(&lat, &stack.layers[0].data, j.roughness);
        stack.push("rugosidad", rough)?;
    }
    check_cancel()?;
    let labels = segment(&stack, &j.segment)?;
    if labels.count == 0 {
        return Err(Error::Param(
            "la segmentación no ha encontrado ningún objeto: revisa el rango de valores o la escala"
                .into(),
        ));
    }
    if j.strata.is_some() && j.classify == ClassifyBy::Nothing {
        return Err(Error::Param(
            "los estratos salen de una clasificación: elige reglas, muestras o agrupar por similitud".into(),
        ));
    }
    let canopy =
        (j.strata.is_some() || matches!(j.classify, ClassifyBy::Kmeans { .. })).then_some(Canopy {
            cover_height: j.cover_height as f32,
        });
    let table = attributes_with(&labels, &stack, &[], canopy)?;
    let classified: Option<Classified> = match &j.classify {
        ClassifyBy::Nothing => None,
        ClassifyBy::Rules(file) => {
            let rules = classify::parse_rules(&std::fs::read_to_string(file)?)?;
            Some(classify::classify_rules(&table, &rules)?)
        }
        ClassifyBy::Kmeans { k, features, seed } => {
            Some(classify::classify_kmeans(&table, *k, features, *seed)?)
        }
        ClassifyBy::Samples {
            file,
            field,
            forest,
        } => {
            let opts = ReadOptions {
                name_field: Some(field.clone()),
                ..Default::default()
            };
            let regions = unified.regions(&read_regions(file, &opts)?, Some(file))?;
            Some(classify::classify_samples(
                &labels, &table, &regions, forest,
            )?)
        }
    };
    check_cancel()?;
    paths::ensure_parent(&j.output)?;
    let mut lines = vec![format!(
        "{} objetos sobre {} celdas ({} capas: {})",
        labels.count,
        lat.len(),
        stack.layers.len(),
        stack
            .layers
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )];
    let out = j.outputs();
    let ids = out.objects.clone();
    labels.write_tiff(&ids, epsg)?;
    lines.push(format!("  objetos (ráster): {}", ids.display()));
    if let Some(path) = &out.polygons {
        let n = write_polygons(path, &labels, &table, classified.as_ref(), j.simplify, epsg)?;
        lines.push(format!("  objetos (polígonos): {} ({n})", path.display()));
    }
    if let Some(path) = &out.table {
        table.write_csv(path)?;
        lines.push(format!("  atributos (tabla): {}", path.display()));
    }
    if let Some(c) = &classified {
        let per_cell: Vec<u16> = labels
            .ids
            .iter()
            .map(|&id| if id == 0 { 0 } else { c.class[id as usize - 1] })
            .collect();
        let path = out.classes.clone().unwrap_or_else(|| j.output.clone());
        write_classes_tiff(&path, &lat, epsg, &per_cell)?;
        lines.push(format!("  clases (ráster): {}", path.display()));
        let legend: Vec<String> = c
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{}={n}", i + 1))
            .collect();
        lines.push(format!("  códigos de clase: {}", legend.join(", ")));
        lines.push(c.report.clone());
        if let Some(opts) = &j.strata {
            lines.extend(write_strata(j, &out, &labels, &stack, c, opts, epsg)?);
        }
    }
    if j.gpkg {
        lines.push(pack_gpkg(j, &out)?);
    }
    Ok(lines.join("\n") + &crate::crs::notes(&crs_warnings))
}

/// Pone los polígonos escritos (objetos, estratos) en un solo GeoPackage; cuando no se pidió el
/// shapefile, solo como paso hacia esto, se borra.
fn pack_gpkg(j: &ObiaJob, out: &Outputs) -> Result<String> {
    let path = paths::swap_ext(&j.output, "gpkg");
    let mut layers = Vec::new();
    for (name, shp) in [("objetos", &out.polygons), ("estratos", &out.strata_polygons)] {
        if let Some(shp) = shp.as_ref().filter(|p| p.is_file()) {
            let (data, kind, prj) = crate::vecops::read_layer(shp)?;
            let epsg = prj.as_deref().and_then(crate::vector::epsg_from_prj);
            layers.push((name, data, kind, epsg, shp.clone()));
        }
    }
    let tables: Vec<crate::gpkg::Table> = layers
        .iter()
        .map(|(name, data, kind, epsg, _)| crate::gpkg::Table {
            name,
            data,
            kind: *kind,
            epsg: *epsg,
        })
        .collect();
    crate::gpkg::write(&path, &tables)?;
    // las capas que quedan reunidas no se dejan además por separado
    for (.., source) in &layers {
        if paths::is_gpkg(source) {
            let (file, table) = crate::gpkg::target(source);
            if file != path {
                // si su archivo no tiene otra capa, sobra entero
                if crate::gpkg::layers(&file)?.len() <= 1 {
                    std::fs::remove_file(&file)?;
                } else {
                    crate::gpkg::drop_table(&file, &table)?;
                }
            } else if !["objetos", "estratos"].contains(&table.as_str()) {
                crate::gpkg::drop_table(&file, &table)?;
            }
        } else if !j.formats.vector {
            for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
                let _ = std::fs::remove_file(source.with_extension(ext));
            }
            let stem = paths::stem(source);
            let _ = std::fs::remove_file(source.with_file_name(format!("{stem}_campos.txt")));
        }
    }
    Ok(format!("  GeoPackage (objetos y estratos): {}", path.display()))
}

/// Une las clases en estratos y los escribe; devuelve las líneas que lo dicen.
fn write_strata(
    j: &ObiaJob,
    out: &Outputs,
    labels: &super::Labels,
    stack: &LayerStack,
    c: &Classified,
    opts: &StrataOpts,
    epsg: Option<u16>,
) -> Result<Vec<String>> {
    let st = strata::dissolve(labels, &c.class, opts.min_cells)?;
    let canopy = Canopy {
        cover_height: j.cover_height as f32,
    };
    let table = attributes_with(&st.labels, stack, &[], Some(canopy))?;
    let stats = strata::summarize(
        &st.cell_class,
        &stack.layers[0].data,
        &st.class,
        c.names.len(),
    );
    let plots = strata::allocate(&stats, opts.plots);
    let cell_ha = st.labels.lat.cell * st.labels.lat.cell / 10_000.0;
    let mut lines = vec![format!(
        "{} estratos (áreas continuas de una misma clase, de al menos {} celdas cuando es posible):",
        st.labels.count, opts.min_cells
    )];
    let layer = &stack.layers[0].name;
    let mut csv = format!("clase,poligonos,area_ha,{layer}_media,{layer}_desv,cv_pct,muestras\n");
    for (s, (name, n_plots)) in stats.iter().zip(c.names.iter().zip(&plots)) {
        if s.cells == 0 {
            continue;
        }
        let area = s.cells as f64 * cell_ha;
        csv.push_str(&format!(
            "{name},{},{area:.2},{:.3},{:.3},{:.1},{n_plots}\n",
            s.polygons,
            s.mean,
            s.sd,
            s.cv()
        ));
        lines.push(format!(
            "  {name}: {} áreas, {area:.1} ha, {layer} {:.2} ± {:.2} (CV {:.0} %){}",
            s.polygons,
            s.mean,
            s.sd,
            s.cv(),
            if opts.plots > 0 {
                format!(", {n_plots} muestras")
            } else {
                String::new()
            }
        ));
    }
    if let Some(path) = &out.strata_table {
        std::fs::write(path, csv)?;
        lines.push(format!("  resumen de estratos: {}", path.display()));
    }
    if let Some(path) = &out.strata_polygons {
        let classified = Classified {
            class: st.class.clone(),
            confidence: vec![1.0; st.class.len()],
            names: c.names.clone(),
            report: String::new(),
        };
        let n = write_polygons(
            path,
            &st.labels,
            &table,
            Some(&classified),
            j.simplify,
            epsg,
        )?;
        lines.push(format!("  estratos (polígonos): {} ({n})", path.display()));
    }
    if let Some(path) = &out.strata_classes {
        write_classes_tiff(path, &st.labels.lat, epsg, &st.cell_class)?;
        lines.push(format!("  estratos (ráster): {}", path.display()));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obia::segment::{MergeParams, Method};

    #[test]
    fn rasters_to_classified_polygons() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("rl_obia_job_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // un modelo de altura de copas: un rodal alto a la izquierda, matorral bajo a la derecha,
        // ruido encima
        let (cols, rows) = (60usize, 40usize);
        let mut chm = Grid::new(500.0, 800.0, 1.0, cols, rows)?;
        for (i, v) in chm.data.iter_mut().enumerate() {
            let (x, y) = (i % cols, i / cols);
            let noise = (((x * 31 + y * 17) % 7) as f32 - 3.0) * 0.05;
            *v = if x < 30 { 15.0 } else { 1.5 } + noise;
        }
        let path = dir.join("chm.tif");
        chm.write_tiff(&path, Some(25830))?;
        let rules = dir.join("reglas.txt");
        std::fs::write(
            &rules,
            "vegetacion_arborea: chm_media >= 8\nvegetacion_arbustiva: chm_media >= 0.5\n",
        )?;
        let job = ObiaJob {
            rasters: vec![path],
            clouds: Vec::new(),
            cloud_layers: Vec::new(),
            filter: Filter::default(),
            cloud_fill: 3,
            cloud_smooth: 1,
            roughness: 2,
            segment: SegmentParams {
                method: Method::Merge(MergeParams {
                    scale: 8.0,
                    weights: vec![("rugosidad".into(), 0.0)],
                    ..Default::default()
                }),
                min_cells: 10,
            },
            classify: ClassifyBy::Rules(rules),
            output: dir.join("resultado.shp"),
            formats: Formats {
                vector: true,
                csv: true,
            },
            gpkg: true,
            simplify: 0.0,
            cover_height: 2.0,
            strata: None,
        };
        let text = obia(&job)?;
        assert!(text.contains("2 objetos"), "{text}");
        assert!(
            text.contains("vegetacion_arborea: 1") && text.contains("vegetacion_arbustiva: 1"),
            "{text}"
        );
        let csv = std::fs::read_to_string(dir.join("resultado.csv"))?;
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.lines().next().is_some_and(|h| h.contains("chm_media")));
        let ids = super::super::Labels::read_tiff(&dir.join("resultado_objetos.tif"))?;
        assert_eq!(ids.count, 2);
        assert!(dir.join("resultado.shp").exists());
        assert!(dir.join("resultado_clases.tif").exists());
        // los rásteres de números enteros se abren como capas (números de objeto y de clase)
        let g = crate::grid::Grid::read(&dir.join("resultado_clases.tif"))?;
        assert!(g.data.contains(&1.0));
        let g = crate::grid::Grid::read(&dir.join("resultado_objetos.tif"))?;
        assert!(g.data.contains(&2.0));
        let gpkg = dir.join("resultado.gpkg");
        assert!(gpkg.exists());
        assert_eq!(crate::view::read_vector(&gpkg)?.features.len(), 2);
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod crs_tests {
    use super::*;
    use crate::obia::segment::{MergeParams, Method};

    fn job(rasters: Vec<PathBuf>, out: PathBuf) -> ObiaJob {
        ObiaJob {
            rasters,
            clouds: Vec::new(),
            cloud_layers: Vec::new(),
            filter: Filter::default(),
            cloud_fill: 3,
            cloud_smooth: 1,
            roughness: 0,
            segment: SegmentParams {
                method: Method::Merge(MergeParams::default()),
                min_cells: 4,
            },
            classify: ClassifyBy::Nothing,
            output: out,
            formats: Formats {
                vector: false,
                csv: true,
            },
            gpkg: false,
            simplify: 0.0,
            cover_height: 2.0,
            strata: None,
        }
    }

    #[test]
    fn layers_in_different_systems_are_moved_onto_the_first() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("rl_obia_crs_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut g = Grid::new(500_000.0, 4_500_000.0, 1.0, 20, 20)?;
        for (i, v) in g.data.iter_mut().enumerate() {
            *v = (i % 20) as f32;
        }
        g.write_tiff(&dir.join("chm.tif"), Some(25830))?;
        g.write_tiff(&dir.join("misma.tif"), Some(25830))?;
        // el mismo terreno en UTM 29N
        crate::reproject::grid(&g, 25830, 25829)?.write_tiff(&dir.join("otra.tif"), Some(25829))?;
        let moved = obia(&job(
            vec![dir.join("chm.tif"), dir.join("otra.tif")],
            dir.join("r.shp"),
        ))?;
        assert!(
            moved.contains("otra.tif") && moved.contains("EPSG:25829"),
            "{moved}"
        );
        let ok = obia(&job(
            vec![dir.join("chm.tif"), dir.join("misma.tif")],
            dir.join("r.shp"),
        ))?;
        assert!(!ok.contains("Aviso"), "{ok}");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod strata_tests {
    use super::*;
    use crate::obia::segment::{MergeParams, Method};

    #[test]
    fn strata_from_kmeans_with_plots() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("rl_obia_strata_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // tres rodales lado a lado: alto, medio, bajo
        let (cols, rows) = (90usize, 40usize);
        let mut chm = Grid::new(500.0, 800.0, 1.0, cols, rows)?;
        for (i, v) in chm.data.iter_mut().enumerate() {
            let (x, y) = (i % cols, i / cols);
            let noise = (((x * 31 + y * 17) % 7) as f32 - 3.0) * 0.1;
            *v = [18.0, 8.0, 1.0][x / 30] + noise;
        }
        let path = dir.join("chm.tif");
        chm.write_tiff(&path, Some(25830))?;
        let job = ObiaJob {
            rasters: vec![path],
            clouds: Vec::new(),
            cloud_layers: Vec::new(),
            filter: Filter::default(),
            cloud_fill: 3,
            cloud_smooth: 1,
            roughness: 0,
            segment: SegmentParams {
                method: Method::Merge(MergeParams {
                    scale: 6.0,
                    ..Default::default()
                }),
                min_cells: 10,
            },
            classify: ClassifyBy::Kmeans {
                k: 3,
                features: Vec::new(),
                seed: 1,
            },
            output: dir.join("est.shp"),
            formats: Formats {
                vector: true,
                csv: false,
            },
            gpkg: false,
            simplify: 0.0,
            cover_height: 2.0,
            strata: Some(StrataOpts {
                min_cells: 50,
                plots: 12,
            }),
        };
        let text = obia(&job)?;
        assert!(text.contains("3 estratos"), "{text}");
        let table = std::fs::read_to_string(dir.join("est_estratos.csv"))?;
        let rows: Vec<&str> = table.lines().collect();
        assert_eq!(rows.len(), 4, "{table}");
        let plots: usize = rows[1..]
            .iter()
            .filter_map(|r| r.rsplit(',').next()?.parse::<usize>().ok())
            .sum();
        assert_eq!(plots, 12);
        assert!(dir.join("est_estratos.shp").exists());
        assert!(dir.join("est_estratos.tif").exists());
        // strata need a classification
        let none = ObiaJob {
            classify: ClassifyBy::Nothing,
            ..job
        };
        assert!(obia(&none).is_err());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

/// Temporización sobre un dosel sintético grande: `cargo test -p hipso-core --release
/// obia::job::bench -- --ignored --nocapture` (fíjese `RL_OBIA_CELLS=20000000` para cambiar el
/// tamaño).
#[cfg(test)]
mod bench {
    use super::*;
    use crate::obia::attributes::attributes;
    use crate::obia::segment::{MergeParams, Method, segment};
    use crate::obia::vectorize::Tracer;
    use std::time::Instant;

    #[test]
    #[ignore]
    fn timings() -> Result<()> {
        let want: usize = std::env::var("RL_OBIA_CELLS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20_000_000);
        let cols = (want as f64 * 1.25).sqrt() as usize;
        let rows = want / cols;
        let lat = Lattice {
            x0: 0.0,
            y0: 0.0,
            cell: 0.5,
            cols,
            rows,
        };
        // copas de unos 5 m: una loma suave por cada 10 x 10 celdas más ruido
        let data: Vec<f32> = (0..cols * rows)
            .map(|i| {
                let (x, y) = ((i % cols) as f32, (i / cols) as f32);
                let (u, v) = ((x % 10.0) - 5.0, (y % 10.0) - 5.0);
                let seed = ((i % cols / 10) * 7919 + (i / cols / 10) * 104_729) % 17;
                let h = 8.0 + seed as f32;
                (h - 0.5 * (u * u + v * v).sqrt() * (h / 8.0)
                    + (((i * 2_654_435_761) >> 7) % 100) as f32 / 400.0)
                    .max(0.0)
            })
            .collect();
        let mut stack = LayerStack::new(lat, None);
        stack.push("chm", data)?;
        let t = Instant::now();
        let rough = crate::obia::layers::local_std(&lat, &stack.layers[0].data, 2);
        println!("rugosidad: {:.2?}", t.elapsed());
        stack.push("rugosidad", rough)?;
        let t = Instant::now();
        let labels = segment(
            &stack,
            &SegmentParams {
                method: Method::Merge(MergeParams {
                    scale: 8.0,
                    ..Default::default()
                }),
                min_cells: 20,
            },
        )?;
        println!(
            "{} celdas -> {} objetos: segmentación {:.2?}",
            cols * rows,
            labels.count,
            t.elapsed()
        );
        let t = Instant::now();
        let table = attributes(&labels, &stack, &[])?;
        println!(
            "atributos: {:.2?} ({} columnas)",
            t.elapsed(),
            table.cols.len()
        );
        let t = Instant::now();
        let tracer = Tracer::new(&labels)?;
        println!("índice de bordes: {:.2?}", t.elapsed());
        let t = Instant::now();
        let n: usize = (1..=labels.count.min(20_000))
            .map(|id| tracer.outline(id, 0.0).outers.len())
            .sum();
        println!(
            "contornos de {} objetos: {:.2?} ({n} anillos)",
            labels.count.min(20_000),
            t.elapsed()
        );
        Ok(())
    }
}

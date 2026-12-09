//! Que lo que sale de cada proceso sea correcto: la escena es sintética y se sabe cuánto tiene que
//! dar. Y que los recorridos de edición y las entradas malas acaben como espera el usuario.

use super::processes::{cli_outputs_of, outputs_of};
use super::*;

fn by_name<'a>(files: &'a [PathBuf], ends: &str) -> Result<&'a PathBuf, String> {
    files
        .iter()
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(ends))
        })
        .ok_or_else(|| {
            format!(
                "no se ha escrito «*{ends}»: {:?}",
                files
                    .iter()
                    .filter_map(|p| p.file_name())
                    .collect::<Vec<_>>()
            )
        })
}

fn close(got: f64, want: f64, tol: f64, what: &str) -> Result<(), String> {
    need(
        (got - want).abs() <= tol,
        &format!("{what}: sale {got:.3}, se esperaba {want:.3} ± {tol}"),
    )
}

struct Point {
    x: f64,
    y: f64,
    z: f64,
    class: u8,
}

/// Los puntos de un LAS sin comprimir.
fn las(path: &Path) -> Result<Vec<Point>, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let f64at = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let (start, len, format) = (u32at(96), u16at(105), b[104]);
    if format & 0x80 != 0 {
        return Err("está comprimida".into());
    }
    let mut n = u32at(107);
    if b[25] >= 4 && n == 0 {
        n = u64::from_le_bytes(b[247..255].try_into().unwrap()) as usize;
    }
    let scale = [f64at(131), f64at(139), f64at(147)];
    let off = [f64at(155), f64at(163), f64at(171)];
    Ok((0..n)
        .map(|i| {
            let r = start + i * len;
            let v = |a: usize| {
                i32::from_le_bytes(b[r + 4 * a..r + 4 * a + 4].try_into().unwrap()) as f64
                    * scale[a]
                    + off[a]
            };
            let class = if format >= 6 {
                b[r + 16]
            } else {
                b[r + 15] & 31
            };
            Point {
                x: v(0),
                y: v(1),
                z: v(2),
                class,
            }
        })
        .collect())
}

fn point_count(path: &Path) -> Result<usize, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let n = u32::from_le_bytes(b[107..111].try_into().unwrap()) as usize;
    Ok(if b[25] >= 4 && n == 0 {
        u64::from_le_bytes(b[247..255].try_into().unwrap()) as usize
    } else {
        n
    })
}

fn grid(path: &Path) -> Result<Grid, String> {
    Grid::read_band(path, 0).map_err(|e| e.to_string())
}

/// El valor de la celda que contiene el punto, en coordenadas de la escena.
fn at(g: &Grid, x: f64, y: f64) -> f64 {
    let col = ((x + X0 - g.x0) / g.cell).floor() as usize;
    let row = g.rows - 1 - ((y + Y0 - g.y0) / g.cell).floor() as usize;
    f64::from(g.data[row * g.cols + col])
}

/// Centro de cada celda en coordenadas de la escena, con su valor.
fn cells(g: &Grid) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
    (0..g.rows * g.cols)
        .filter(|i| g.data[*i].is_finite())
        .map(move |i| {
            let (row, col) = (i / g.cols, i % g.cols);
            let x = g.x0 - X0 + (col as f64 + 0.5) * g.cell;
            let y = g.y0 - Y0 + ((g.rows - row) as f64 - 0.5) * g.cell;
            (x, y, f64::from(g.data[i]))
        })
}

fn ring_area(r: &[[f64; 2]]) -> f64 {
    let (x0, y0) = (r[0][0], r[0][1]);
    r.windows(2)
        .map(|w| (w[0][0] - x0) * (w[1][1] - y0) - (w[1][0] - x0) * (w[0][1] - y0))
        .sum::<f64>()
        / 2.0
}

/// El área de una capa de polígonos; los huecos giran al revés y restan.
fn area(d: &VectorData) -> f64 {
    d.features
        .iter()
        .map(|f| f.parts.iter().map(|p| ring_area(p)).sum::<f64>().abs())
        .sum()
}

fn vector(path: &Path) -> Result<VectorData, String> {
    view::read_vector(path).map_err(|e| e.to_string())
}

fn field(d: &VectorData, row: usize, name: &str) -> Result<f64, String> {
    let c = d
        .fields
        .iter()
        .position(|f| f.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("falta el campo {name}: {:?}", d.fields))?;
    d.text[row][c]
        .trim()
        .parse()
        .map_err(|_| format!("{name} = «{}» no es un número", d.text[row][c]))
}

fn inside(x: f64, y: f64, x0: f64, y0: f64, s: f64) -> bool {
    x > x0 && x < x0 + s && y > y0 && y < y0 + s
}

fn check(report: &mut Report, name: &str, f: impl FnOnce(&Scene) -> Result<(), String>) {
    report.case(name, || {
        let s = Scene::new("valores");
        std::fs::copy(s.dtm(), s.dir.join("nube_mdt.tif")).map_err(|e| e.to_string())?;
        f(&s)
    });
}

#[test]
#[ignore]
fn vector_results() {
    let mut report = Report::new("A_resultados_vectoriales");
    // rodales: 12×12 en (4,4) y 14×14 en (18,18); corta: 14×14 en (10,10); solapan 36 m² con cada uno
    for (name, ends, want) in [
        ("vectorial Disolver", "disuelto.gpkg", 340.0),
        ("vectorial Intersección", "interseccion.gpkg", 72.0),
        ("vectorial Unión", "union.gpkg", 464.0),
        ("vectorial Diferencia", "diferencia.gpkg", 268.0),
        ("vectorial Diferencia simétrica", "difsimetrica.gpkg", 392.0),
        ("vectorial Reparar geometrías", "valido.gpkg", 340.0),
    ] {
        check(&mut report, name, |s| {
            let out = outputs_of(s, name)?;
            close(area(&vector(by_name(&out, ends)?)?), want, 0.01, "área")
        });
    }
    check(&mut report, "Búfer", |s| {
        let out = outputs_of(s, "vectorial Búfer")?;
        let d = vector(by_name(&out, "buffer.gpkg")?)?;
        need(d.features.len() == 2, "dos polígonos")?;
        // 10 m por defecto: s² + 4·s·d + π·d²
        let want: f64 = [12.0f64, 14.0]
            .iter()
            .map(|s| s * s + 40.0 * s + std::f64::consts::PI * 100.0)
            .sum();
        close(area(&d), want, want * 0.005, "área ampliada")
    });
    check(&mut report, "Centroides", |s| {
        let out = outputs_of(s, "vectorial Centroides")?;
        let d = vector(by_name(&out, "centroides.gpkg")?)?;
        for (i, want) in [(0, 10.0), (1, 25.0)] {
            let p = d.features[i].parts[0][0];
            close(p[0] - X0, want, 1e-6, "x del centroide")?;
            close(p[1] - Y0, want, 1e-6, "y del centroide")?;
        }
        need(
            d.text.len() == 2 && d.fields.iter().any(|f| f == "nombre"),
            "conserva la tabla",
        )
    });
    check(&mut report, "Unir por localización", |s| {
        let out = outputs_of(s, "vectorial Unir atributos por localización")
            .or_else(|_| outputs_of(s, "vectorial Unir por localización"))?;
        let d = vector(by_name(&out, "unido.gpkg")?)?;
        // solo los árboles (8,8) y (22,31) caen dentro de algún rodal
        for (row, want) in [1.0, 0.0, 0.0, 0.0, 1.0].into_iter().enumerate() {
            close(
                field(&d, row, "n_coinc")?,
                want,
                0.0,
                &format!("coincidencias del árbol {row}"),
            )?;
        }
        Ok(())
    });
    check(&mut report, "Estadística zonal", |s| {
        let out = outputs_of(s, "vectorial Estadística zonal")?;
        let d = vector(by_name(&out, "zonal.gpkg")?)?;
        let g = grid(&s.chm())?;
        for (row, (x0, side)) in [(4.0, 12.0), (18.0, 14.0)].into_iter().enumerate() {
            let v: Vec<f64> = cells(&g)
                .filter(|c| inside(c.0, c.1, x0, x0, side))
                .map(|c| c.2)
                .collect();
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            let max = v.iter().copied().fold(f64::MIN, f64::max);
            let find = |ends: &str| {
                d.fields
                    .iter()
                    .find(|f| f.to_lowercase().ends_with(ends))
                    .cloned()
                    .ok_or(format!("falta {ends}: {:?}", d.fields))
            };
            close(
                field(&d, row, &find("count")?)?,
                v.len() as f64,
                0.0,
                "celdas",
            )?;
            close(field(&d, row, &find("max")?)?, max, 1e-3, "máximo")?;
            let key = find("mean").or_else(|_| find("media"))?;
            close(field(&d, row, &key)?, mean, 1e-3, "media")?;
        }
        Ok(())
    });
    check(&mut report, "Rasterizar", |s| {
        let out = cli_outputs_of(
            s,
            "rasterize",
            &[
                ("layer", vec![s.polys().display().to_string()]),
                ("cell", vec!["1".into()]),
                ("field", vec!["h".into()]),
            ],
        )?;
        let g = grid(by_name(&out, ".tif")?)?;
        let count = |v: f64| cells(&g).filter(|c| (c.2 - v).abs() < 1e-6).count();
        need(
            count(3.0) == 144 && count(5.0) == 196,
            &format!("celdas por valor: {} y {}", count(3.0), count(5.0)),
        )
    });
    check(&mut report, "Recortar capa de líneas", |s| {
        let out = cli_outputs_of(
            s,
            "clip-vector",
            &[
                ("input", vec![s.lines().display().to_string()]),
                ("mask", vec![s.polys().display().to_string()]),
            ],
        )?;
        let d = vector(by_name(&out, ".gpkg")?)?;
        let all_inside = d
            .features
            .iter()
            .flat_map(|f| f.parts.iter().flatten())
            .all(|p| {
                let (x, y) = (p[0] - X0, p[1] - Y0);
                [(4.0, 12.0), (18.0, 14.0)].iter().any(|(o, s)| {
                    x >= o - 1e-6 && x <= o + s + 1e-6 && y >= o - 1e-6 && y <= o + s + 1e-6
                })
            });
        need(
            !d.features.is_empty() && all_inside,
            "todo lo que queda está dentro de los rodales",
        )
    });
    report.finish();
}

#[test]
#[ignore]
fn raster_results() {
    let mut report = Report::new("B_resultados_raster");
    check(&mut report, "Calculadora MDS − MDT = alturas", |s| {
        let out = outputs_of(s, "ráster Calculadora")?;
        let g = grid(by_name(&out, "calc.tif")?)?;
        // lo primero de la lista es el MDS (A) y lo segundo el MDT (B)
        for (x, y, v) in cells(&g) {
            close(v, canopy(x, y), 1e-3, &format!("altura en {x},{y}"))?;
        }
        need(cells(&g).count() == 1600, "todas las celdas")
    });
    check(&mut report, "Reclasificar", |s| {
        let out = outputs_of(s, "ráster Reclasificar")?;
        let g = grid(by_name(&out, ".tif")?)?;
        let src = grid(&s.classes())?;
        need(
            g.data
                .iter()
                .zip(&src.data)
                .all(|(a, b)| *a == if *b == 1.0 { 5.0 } else { *b }),
            "los 1 pasan a 5 y el resto no cambia",
        )
    });
    check(&mut report, "Cortar por máscara", |s| {
        let out = outputs_of(s, "ráster Cortar por máscara")?;
        let g = grid(by_name(&out, ".tif")?)?;
        need(
            cells(&g).count() == 340,
            &format!(
                "340 celdas dentro de los rodales, salen {}",
                cells(&g).count()
            ),
        )?;
        for (x, y, v) in cells(&g) {
            close(v, ground_z(x, y), 1e-3, "valor sin tocar")?;
        }
        Ok(())
    });
    check(&mut report, "Rellenar huecos", |s| {
        let out = outputs_of(s, "ráster Rellenar huecos")?;
        let g = grid(by_name(&out, ".tif")?)?;
        need(cells(&g).count() == 1600, "no queda ningún hueco")?;
        close(
            at(&g, 20.0, 20.0),
            ground_z(20.5, 20.5),
            1.0,
            "cota rellenada en el centro del hueco",
        )
    });
    check(&mut report, "Desmonte y terraplén", |s| {
        let out = outputs_of(s, "Desmonte y terraplén")?;
        let text = std::fs::read_to_string(by_name(&out, ".csv")?).map_err(|e| e.to_string())?;
        // el diseño es el terreno más el arbolado: todo es terraplén y su volumen es la suma de alturas
        let want: f64 = cells(&grid(&s.dsm())?).map(|c| canopy(c.0, c.1)).sum();
        let found = text
            .split([',', ';', '\n'])
            .filter_map(|v| v.trim().parse::<f64>().ok())
            .any(|v| (v - want).abs() < want * 0.002);
        need(
            found,
            &format!("el terraplén debe ser {want:.1} m³:\n{text}"),
        )
    });
    for (name, want) in [("Pendiente", None), ("Orientación", Some(()))] {
        check(
            &mut report,
            &format!("terreno {name} sobre un plano"),
            |s| {
                // un plano que sube 0,3 m por metro hacia el este: 16,7° y ladera al oeste
                let plane = s.dir.join("plano.tif");
                write_grid(&plane, |x, _| 100.0 + 0.3 * x);
                let mut ui = Ui::new();
                ui.app.tools.out_dir = s.out().display().to_string();
                let k = hipso_core::terrain::Product::ALL
                    .iter()
                    .position(|p| p.name() == name)
                    .ok_or("no existe")?;
                let ctx = ui.ctx.clone();
                ui.app.act(&ctx, Action::TerrainProduct(k as u8));
                ui.app.tt[k].input = Some(plane);
                ui.settle();
                let b = ui.run_button().ok_or("sin botón")?;
                ui.click_at(b.center());
                ui.wait()?;
                let out: Vec<PathBuf> = std::fs::read_dir(s.out())
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .map(|e| e.path())
                    .collect();
                let g = grid(by_name(&out, ".tif")?)?;
                match want {
                    None => close(
                        at(&g, 20.5, 20.5),
                        0.3f64.atan().to_degrees(),
                        0.01,
                        "pendiente (grados)",
                    ),
                    Some(()) => close(at(&g, 20.5, 20.5), 270.0, 0.01, "orientación (grados)"),
                }
            },
        );
    }
    check(&mut report, "Árboles sobre el CHM", |s| {
        let out = outputs_of(s, "Segmentar con CHM")?;
        let tops = out
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "gpkg" || e == "shp"))
            .filter_map(|p| vector(p).ok())
            .find(|d| d.points)
            .ok_or_else(|| format!("no hay capa de ápices: {out:?}"))?;
        need(
            tops.features.len() == TREES.len(),
            &format!("5 árboles, salen {}", tops.features.len()),
        )?;
        for t in TREES {
            let near = tops
                .features
                .iter()
                .any(|f| (f.parts[0][0][0] - X0 - t[0]).hypot(f.parts[0][0][1] - Y0 - t[1]) < 1.0);
            need(near, &format!("falta el árbol de ({}, {})", t[0], t[1]))?;
        }
        Ok(())
    });
    report.finish();
}

#[test]
#[ignore]
fn cloud_results() {
    let mut report = Report::new("C_resultados_nubes");
    let total = points(0.0).len();
    check(&mut report, "MDT contra el terreno verdadero", |s| {
        std::fs::remove_file(s.dir.join("nube_mdt.tif")).ok();
        let out = outputs_of(s, "MDT")?;
        let g = grid(by_name(&out, ".tif")?)?;
        // bajo el tejado el terreno se interpola: ahí no hay puntos de suelo
        let v: Vec<f64> = cells(&g)
            .filter(|c| {
                c.0 > 1.0
                    && c.0 < 39.0
                    && c.1 > 1.0
                    && c.1 < 39.0
                    && !(c.0 > 27.0 && c.0 < 37.0 && c.1 > 25.0 && c.1 < 35.0)
            })
            .map(|c| (c.2 - ground_z(c.0, c.1)).powi(2))
            .collect();
        let rmse = (v.iter().sum::<f64>() / v.len() as f64).sqrt();
        need(
            !v.is_empty() && rmse < 0.15,
            &format!("error cuadrático medio {rmse:.3} m en {} celdas", v.len()),
        )
    });
    check(&mut report, "Alturas del CHM", |s| {
        let out = outputs_of(s, "MDS / CHM")?;
        let g = grid(by_name(&out, "_tin.tif")?)?;
        for t in &TREES[3..] {
            let top = cells(&g)
                .filter(|c| (c.0 - t[0]).hypot(c.1 - t[1]) < 2.0)
                .map(|c| c.2)
                .fold(0.0, f64::max);
            close(
                top,
                t[2],
                0.8,
                &format!("altura del árbol de ({}, {})", t[0], t[1]),
            )?;
        }
        Ok(())
    });
    check(&mut report, "Clasificar recupera el suelo", |s| {
        let out = outputs_of(s, "Clasificar")?;
        let p = las(by_name(&out, ".las")?)?;
        need(
            p.len() == total,
            &format!("ningún punto se pierde: {} de {total}", p.len()),
        )?;
        let low: Vec<&Point> = p
            .iter()
            .filter(|p| (p.z - ground_z(p.x - X0, p.y - Y0)).abs() < 0.05)
            .collect();
        let ok = low.iter().filter(|p| p.class == 2).count() as f64 / low.len() as f64;
        let high = p
            .iter()
            .filter(|p| p.class == 2 && p.z - ground_z(p.x - X0, p.y - Y0) > 1.0)
            .count();
        need(
            ok > 0.9 && high == 0,
            &format!(
                "suelo hallado {:.1} %, puntos altos dados por suelo: {high}",
                ok * 100.0
            ),
        )
    });
    check(&mut report, "Alturas sobre el suelo", |s| {
        let out = outputs_of(s, "Alturas sobre suelo")?;
        let file = by_name(&out, ".las")?;
        need(point_count(file)? == total, "los mismos puntos")
    });
    check(&mut report, "Adelgazar", |s| {
        let out = outputs_of(s, "Adelgazar")?;
        let n = point_count(by_name(&out, ".las")?)?;
        need(
            n > 0 && n < total,
            &format!("quedan menos puntos: {n} de {total}"),
        )
    });
    check(&mut report, "Exportar conserva todos los puntos", |s| {
        let out = outputs_of(s, "Exportar")?;
        let file = out.first().ok_or("nada")?;
        let n = point_count(file)?;
        need(n == total, &format!("{n} de {total} en {}", file.display()))
    });
    check(&mut report, "Recortar con polígonos", |s| {
        let out = outputs_of(s, "Recortar con polígonos")?;
        let n: usize = out
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "las"))
            .map(|p| point_count(p))
            .sum::<Result<usize, _>>()?;
        let want = points(0.0)
            .iter()
            .filter(|p| inside(p.0, p.1, 4.0, 4.0, 12.0) || inside(p.0, p.1, 18.0, 18.0, 14.0))
            .count();
        // los puntos sobre el borde pueden caer a un lado u otro
        need(
            n.abs_diff(want) <= want / 50,
            &format!("{n} puntos recortados, se esperaban unos {want}"),
        )
    });
    check(&mut report, "Asignar proyección", |s| {
        let out = outputs_of(s, "Asignar proyección")?;
        let file = out
            .iter()
            .find(|p| p.extension().is_some_and(|e| e == "las" || e == "laz"))
            .ok_or("no escribe nube")?;
        need(point_count(file)? == total, "los mismos puntos")?;
        let b = std::fs::read(file).map_err(|e| e.to_string())?;
        need(
            b.windows(15).any(|w| w == b"LASF_Projection"),
            "lleva el sistema de coordenadas",
        )
    });
    report.finish();
}

/// Lo que el usuario edita queda en el archivo, y deshacer lo devuelve.
#[test]
#[ignore]
fn editing_round_trips() {
    let mut report = Report::new("D_edicion");
    check(
        &mut report,
        "nube: borrar una zona, guardar y deshacer",
        |s| {
            let original = std::fs::read(s.cloud()).map_err(|e| e.to_string())?;
            let mut ui = Ui::new();
            ui.load(&[s.cloud()]);
            let total = ui.app.store.as_ref().map_or(0, |s| s.len());
            let ring = hipso_core::edit::circle(X0 + 20.0, Y0 + 20.0, 5.0);
            let sel = hipso_core::edit::SelOp {
                mode: hipso_core::edit::Mode::New,
                region: hipso_core::edit::Region::Plan(ring),
                attr: hipso_core::edit::Attr::default(),
            };
            ui.app.queue(editing::Cmd::AddOp(Box::new(sel)));
            ui.settle();
            ui.app.queue(editing::Cmd::Delete);
            ui.settle();
            let removed = |ui: &Ui| {
                ui.app
                    .store
                    .as_ref()
                    .map_or(0, |s| s.deleted.iter().filter(|d| **d).count())
            };
            let ctx = ui.ctx.clone();
            let deleted = removed(&ui);
            need(
                deleted > 0 && ui.app.undo_state().0,
                "hay puntos borrados y se pueden deshacer",
            )?;
            ui.app.undo_active(&ctx, false);
            ui.settle();
            need(
                removed(&ui) == 0 && ui.app.undo_state().1,
                "deshacer los devuelve y deja rehacer",
            )?;
            ui.app.undo_active(&ctx, true);
            ui.settle();
            need(removed(&ui) == deleted, "rehacer los vuelve a borrar")?;
            let edited = s.dir.join("nube_editada.las");
            answer(&[&edited]);
            ui.app.save_edited(&ctx);
            ui.wait()?;
            need(
                edited.is_file(),
                &format!("se escribe nube_editada.las: {:?}", ui.app.log.last()),
            )?;
            let left = point_count(&edited)?;
            need(
                left < total,
                &format!("faltan los borrados: {left} de {total}"),
            )?;
            need(
                las(&edited)?
                    .iter()
                    .all(|p| (p.x - X0 - 20.0).hypot(p.y - Y0 - 20.0) > 4.9),
                "no queda ninguno en el círculo",
            )?;
            need(
                std::fs::read(s.cloud()).map_err(|e| e.to_string())? == original,
                "el original no se toca",
            )
        },
    );
    check(
        &mut report,
        "capa: borrar un elemento, guardar y reabrir",
        |s| {
            let mut ui = Ui::new();
            ui.load(&[s.polys()]);
            activate(&mut ui, "rodales.shp");
            let k = layer(&ui, "rodales.shp");
            ui.app.nav = Nav::VecSelect;
            if let RefKind::Vector(v) = &mut ui.app.refs[k].kind {
                v.selected = std::iter::once(0).collect();
            }
            ui.app.delete_selected();
            ui.app.save_layer(k, false);
            ui.settle();
            let d = vector(&s.polys())?;
            need(d.features.len() == 1, "queda un elemento")?;
            close(area(&d), 196.0, 1e-6, "el que queda es el grande")?;
            close(field(&d, 0, "h")?, 5.0, 0.0, "con sus atributos")
        },
    );
    check(&mut report, "proyecto: guardar, cerrar y reabrir", |s| {
        let mut ui = Ui::new();
        ui.load_scene(s);
        ui.app.style.color_by = ColorBy::Intensity;
        ui.app.layout = Layout::PlanProfile;
        let k = layer(&ui, "lineas.shp");
        ui.app.refs[k].visible = false;
        ui.app.refs[k].opacity = 0.5;
        let names: Vec<String> = ui.app.refs.iter().map(|r| r.name.clone()).collect();
        let file = s.dir.join(format!("p.{}", project::EXT));
        answer(&[&file]);
        let ctx = ui.ctx.clone();
        ui.app.save_project(true);
        let mut other = Ui::new();
        other.app.open_project(&ctx, &file);
        other.wait()?;
        let back: Vec<String> = other.app.refs.iter().map(|r| r.name.clone()).collect();
        need(
            back == names,
            &format!("las capas y su orden: {back:?} frente a {names:?}"),
        )?;
        let k = layer(&other, "lineas.shp");
        need(
            !other.app.refs[k].visible && (other.app.refs[k].opacity - 0.5).abs() < 1e-6,
            "visibilidad y opacidad",
        )?;
        need(
            other.app.layout == Layout::PlanProfile,
            "disposición de ventanas",
        )?;
        need(
            other
                .app
                .store
                .as_ref()
                .is_some_and(|s| s.len() == points(0.0).len()),
            "la nube entera",
        )?;
        need(
            other.app.style.color_by == ColorBy::Intensity,
            &format!("color de la nube: {:?}", other.app.style.color_by),
        )
    });
    check(&mut report, "proyecto: color de una nube con RGB", |s| {
        let colored = s.dir.join("nube_rgb.las");
        let exe = crate::flow_ui::hipso_exe().ok_or("falta hipso")?;
        // el color de LAS son 16 bits y en pantalla se ven los 8 altos
        let band = s.dir.join("banda.tif");
        crate::ui_buttons::write_grid(&band, |_, _| 40000.0);
        let image = s.dir.join("color.tif");
        let stacked = std::process::Command::new(&exe)
            .arg("stack")
            .args([&band, &band, &band])
            .arg("-o")
            .arg(&image)
            .output()
            .map_err(|e| e.to_string())?;
        need(
            stacked.status.success(),
            &String::from_utf8_lossy(&stacked.stderr),
        )?;
        let done = std::process::Command::new(exe)
            .arg("colorize")
            .arg(s.cloud())
            .arg("--image")
            .arg(&image)
            .arg("-o")
            .arg(&colored)
            .output()
            .map_err(|e| e.to_string())?;
        need(
            done.status.success(),
            &String::from_utf8_lossy(&done.stderr),
        )?;
        let mut ui = Ui::new();
        ui.load(std::slice::from_ref(&colored));
        need(
            ui.app.style.color_by == ColorBy::Rgb,
            &format!(
                "entra en color real: {:?}, {:?}",
                ui.app.style.color_by,
                ui.app
                    .store
                    .as_ref()
                    .map(|s| (s.len(), s.rgb.iter().take(3).collect::<Vec<_>>()))
            ),
        )?;
        let ctx = ui.ctx.clone();
        ui.app.act(&ctx, Action::Color(ColorBy::Class));
        let file = s.dir.join(format!("c.{}", project::EXT));
        answer(&[&file]);
        ui.app.save_project(true);
        let mut other = Ui::new();
        other.app.open_project(&ctx, &file);
        other.wait()?;
        need(
            other.app.style.color_by == ColorBy::Class,
            &format!("sale con el color guardado: {:?}", other.app.style.color_by),
        )?;
        // lo que se abra después vuelve a entrar como siempre
        other.load(&[colored]);
        need(
            other.app.style.color_by == ColorBy::Rgb,
            "la siguiente carga no arrastra el del proyecto",
        )
    });
    check(
        &mut report,
        "ir a coordenadas, en el sistema del mapa y en grados",
        |s| {
            let mut ui = Ui::new();
            // la nube no declara sistema: lo pone la capa
            ui.load(&[s.cloud(), s.polys()]);
            let ctx = ui.ctx.clone();
            let (x, y) = (X0 + 12.0, Y0 + 27.0);
            let back =
                hipso_core::reproject::transformer(25830, 4326).map_err(|e| e.to_string())?;
            let (lon, lat) = back.transform(x, y).map_err(|e| e.to_string())?;
            for (gx, gy, epsg) in [
                (format!("{x}"), format!("{y}"), ""),
                (format!("{x};{y}").replace('.', ","), String::new(), ""),
                (format!("{lon}"), format!("{lat}"), "4326"),
            ] {
                ui.app.crd.goto = None;
                ui.app.crd.mark = None;
                ui.app.act(&ctx, Action::GotoCoords);
                let g = ui.app.crd.goto.as_mut().ok_or("no se abre la ventana")?;
                (g.x, g.y, g.epsg) = (gx.clone(), gy, epsg.into());
                ui.settle();
                ui.press("Ir")?;
                ui.settle();
                let m = ui.app.crd.mark.ok_or(format!(
                    "sin marca con «{gx}» {epsg}: {:?}",
                    ui.app
                        .crd
                        .goto
                        .as_ref()
                        .map(|g| (&g.x, &g.y, &g.epsg, &g.msg))
                ))?;
                close(m[0], x, 0.01, "X de la marca")?;
                close(m[1], y, 0.01, "Y de la marca")?;
                close(ui.app.plan.cx, x, 0.5, "centro del mapa en X")?;
                close(ui.app.plan.cy, y, 0.5, "centro del mapa en Y")?;
            }
            let g = ui
                .app
                .crd
                .goto
                .as_mut()
                .ok_or("la ventana se cierra sola")?;
            g.epsg = "abc".into();
            ui.settle();
            ui.press("Ir")?;
            ui.settle();
            need(
                ui.has("el código EPSG no es un número"),
                "avisa del código mal escrito",
            )
        },
    );
    check(
        &mut report,
        "capturar coordenadas con un clic en el mapa",
        |s| {
            let mut ui = Ui::new();
            ui.load(&[s.cloud()]);
            ui.app.nav = Nav::Coords;
            ui.settle();
            let at = Pos2::new(ui.size.x * 0.55, ui.size.y * 0.55);
            ui.click_at(at);
            ui.settle();
            let p = *ui.app.crd.list.first().ok_or("el clic no anota nada")?;
            need(
                (X0 - 20.0..X0 + 60.0).contains(&p[0]) && (Y0 - 20.0..Y0 + 60.0).contains(&p[1]),
                &format!("cae junto a la nube: {p:?}"),
            )?;
            need(ui.has("Coordenadas capturadas"), "sale la lista")?;
            ui.press("Vaciar")?;
            ui.settle();
            need(ui.app.crd.list.is_empty(), "«Vaciar» borra la lista")
        },
    );
    report.finish();
}

/// Entradas que un usuario puede darle sin querer: el programa avisa y sigue, sin dejar basura.
#[test]
#[ignore]
fn bad_inputs() {
    let mut report = Report::new("E_entradas_malas");
    let cases: [(&str, &str, &[u8]); 8] = [
        (
            "texto con extensión .las",
            "mala.las",
            b"esto no es una nube",
        ),
        ("LAS vacío", "vacia.las", b""),
        ("GeoTIFF corrupto", "malo.tif", b"II*\0basura"),
        ("shapefile corrupto", "malo.shp", b"basura"),
        (
            "GeoJSON a medias",
            "malo.geojson",
            b"{\"type\":\"FeatureCollection\",\"features\":[",
        ),
        ("GeoPackage que no lo es", "malo.gpkg", b"nada"),
        ("proyecto corrupto", "malo.hipso", b"{{{"),
        ("extensión desconocida", "cosa.xyzw", b"1 2 3"),
    ];
    for (name, file, bytes) in cases {
        check(&mut report, name, |s| {
            let path = s.dir.join(file);
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            let mut ui = Ui::new();
            ui.load_scene(s);
            let (nr, nc, log) = (ui.app.refs.len(), ui.app.clouds.len(), ui.app.log.len());
            ui.open(&[path]);
            need(
                ui.app.notice.as_ref().is_some_and(|n| ui.has(n)),
                &format!("lo avisa en pantalla: {:?}", &ui.app.log[log..]),
            )?;
            ui.press("Entendido")?;
            ui.settle();
            need(ui.app.refs.len() == nr, "no añade una capa rota")?;
            need(
                ui.app.store.is_some() && ui.app.clouds.len() == nc,
                &format!(
                    "lo que había sigue abierto: {} nubes, antes {nc}",
                    ui.app.clouds.len()
                ),
            )?;
            // y lo que se abra después entra con normalidad
            ui.load(&[s.cloud2()]);
            need(
                ui.app
                    .store
                    .as_ref()
                    .is_some_and(|st| st.len() == 2 * points(0.0).len()),
                "después se puede añadir otra nube",
            )
        });
    }
    check(&mut report, "una nube buena y otra mala a la vez", |s| {
        let path = s.dir.join("mala.las");
        std::fs::write(&path, b"nada").map_err(|e| e.to_string())?;
        let mut ui = Ui::new();
        ui.load(&[s.cloud(), path]);
        need(
            ui.app.clouds.len() == 1
                && ui
                    .app
                    .store
                    .as_ref()
                    .is_some_and(|st| st.len() == points(0.0).len()),
            &format!("la buena se carga: {:?}", ui.app.log),
        )
    });
    check(&mut report, "XYZ que no son puntos", |s| {
        let path = s.dir.join("notas.xyz");
        std::fs::write(&path, "esto no es una nube\n".repeat(20)).map_err(|e| e.to_string())?;
        let mut ui = Ui::new();
        ui.load(std::slice::from_ref(&path));
        ui.load(&[s.cloud()]);
        need(
            ui.app.clouds == [s.cloud()] && ui.app.store.is_some(),
            &format!(
                "no se queda en la lista: {:?}, {:?}",
                ui.app.clouds, ui.app.log
            ),
        )
    });
    check(&mut report, "LAS cortado por la mitad", |s| {
        let all = std::fs::read(s.cloud()).map_err(|e| e.to_string())?;
        let path = s.dir.join("cortada.las");
        std::fs::write(&path, &all[..all.len() / 2]).map_err(|e| e.to_string())?;
        let mut ui = Ui::new();
        let log = ui.app.log.len();
        ui.load(&[path]);
        need(ui.app.log.len() > log, "lo cuenta en el registro")?;
        let warned = ui.app.log[log..].iter().any(|l| {
            let l = l.to_lowercase();
            l.contains("cortad")
                || l.contains("faltan")
                || l.contains("error")
                || l.contains("truncad")
                || l.contains("menos")
                || l.contains("incomplet")
                || l.contains("no se")
        });
        need(
            warned,
            &format!(
                "avisa de que el archivo está incompleto: {:?}",
                &ui.app.log[log..]
            ),
        )
    });
    check(
        &mut report,
        "cabecera buena y puntos que no se pueden leer",
        |s| {
            let whole = s.dir.join("entera.laz");
            let exe = crate::flow_ui::hipso_exe().ok_or("sin hipso")?;
            let made = std::process::Command::new(exe)
                .arg("merge-clouds")
                .args([s.cloud(), s.cloud2()])
                .arg("-o")
                .arg(&whole)
                .output()
                .map_err(|e| e.to_string())?;
            need(made.status.success(), &format!("{made:?}"))?;
            let all = std::fs::read(&whole).map_err(|e| e.to_string())?;
            let path = s.dir.join("rota.laz");
            std::fs::write(&path, &all[..all.len() / 2]).map_err(|e| e.to_string())?;
            need(
                hipso_core::las::Reader::open(&path).is_ok(),
                "la cabecera se lee",
            )?;
            let mut ui = Ui::new();
            ui.load(&[s.cloud()]);
            ui.open(std::slice::from_ref(&path));
            need(
                ui.app.clouds == [s.cloud()],
                &format!("sale de la lista: {:?}", ui.app.clouds),
            )?;
            need(
                ui.app
                    .notice
                    .as_ref()
                    .is_some_and(|n| n.contains("rota.laz")),
                &format!("avisa con su nombre: {:?}", ui.app.notice),
            )?;
            ui.load(&[s.cloud2()]);
            need(
                ui.app
                    .store
                    .as_ref()
                    .is_some_and(|st| st.len() == 2 * points(0.0).len()),
                &format!("después entra otra nube: {:?}", ui.app.log.last()),
            )
        },
    );
    check(&mut report, "archivo que ya no existe", |s| {
        let mut ui = Ui::new();
        let log = ui.app.log.len();
        ui.load(&[s.dir.join("no_esta.las")]);
        need(
            ui.app.store.is_none() && ui.app.log.len() > log,
            "avisa y no carga nada",
        )
    });
    check(
        &mut report,
        "carpetas y nombres con espacios y acentos",
        |s| {
            let dir = s.dir.join("Año 2026 — montaña ñ");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let cloud = dir.join("nube número 1.las");
            std::fs::copy(s.cloud(), &cloud).map_err(|e| e.to_string())?;
            let mut ui = Ui::new();
            ui.load(&[cloud]);
            need(ui.app.store.is_some(), "la nube se abre")?;
            ui.app.tools.out_dir = dir.join("salida").display().to_string();
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, Action::Tool(crate::tools::ToolId::Dtm));
            let b = ui.run_button().ok_or("sin botón")?;
            ui.click_at(b.center());
            ui.wait()?;
            let n = std::fs::read_dir(dir.join("salida"))
                .map(|d| d.flatten().count())
                .unwrap_or(0);
            need(
                n > 0,
                &format!("se escribe el MDT: {:?}", ui.app.log.last()),
            )
        },
    );
    #[cfg(unix)]
    check(
        &mut report,
        "carpeta de resultados sin permiso de escritura",
        |s| {
            use std::os::unix::fs::PermissionsExt;
            let locked = s.dir.join("cerrada");
            std::fs::create_dir_all(&locked).map_err(|e| e.to_string())?;
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500))
                .map_err(|e| e.to_string())?;
            let mut ui = Ui::new();
            ui.load(&[s.cloud()]);
            ui.app.tools.out_dir = locked.display().to_string();
            let ctx = ui.ctx.clone();
            ui.app.act(&ctx, Action::Tool(crate::tools::ToolId::Dtm));
            let b = ui.run_button().ok_or("sin botón")?;
            let log = ui.app.log.len();
            ui.click_at(b.center());
            ui.wait()?;
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
            let said = ui.app.log[log..]
                .iter()
                .any(|l| l.to_lowercase().contains("error"))
                || ui.app.notice.is_some();
            need(
                said,
                &format!("el usuario se entera: {:?}", &ui.app.log[log..]),
            )
        },
    );
    check(
        &mut report,
        "ejecutar dos veces no pisa el primer resultado",
        |s| {
            let first = outputs_of(s, "vectorial Disolver")?;
            let a = by_name(&first, "disuelto.gpkg")?.clone();
            let before = std::fs::read(&a).map_err(|e| e.to_string())?;
            let second = outputs_of(s, "vectorial Disolver")?;
            need(
                std::fs::read(&a).map_err(|e| e.to_string())? == before,
                "el primero queda intacto",
            )?;
            need(
                second.iter().any(|p| p != &a),
                "el segundo lleva otro nombre",
            )
        },
    );
    report.finish();
}

/// En una pantalla de portátil el botón de ejecutar se ve sin desplazar nada.
#[test]
#[ignore]
fn the_run_button_is_in_sight() {
    let mut report = Report::new("F_boton_a_la_vista");
    let windows = [
        ("OBIA", Action::Obia),
        ("Igualar rásteres", Action::Align),
        ("Reproyectar", Action::Reproject),
        ("Cambio de cubierta", Action::Change),
        ("Modelos de transición", Action::Model),
        ("Comparar modelos", Action::ModelCompare),
        ("Corredores", Action::Corridor),
        ("Clasificar", Action::Tool(crate::tools::ToolId::Classify)),
        ("Muestras", Action::Tool(crate::tools::ToolId::Clip)),
    ];
    for height in [860.0, 560.0] {
        for (name, action) in &windows {
            check(&mut report, &format!("{name} a {height}"), |s| {
                let mut ui = Ui::new();
                ui.size = Vec2::new(1360.0, height);
                ui.load_scene(s);
                let ctx = ui.ctx.clone();
                ui.app.act(&ctx, *action);
                for _ in 0..4 {
                    ui.settle();
                }
                let screen = Rect::from_min_size(Pos2::ZERO, ui.size);
                need(
                    ui.texts.iter().any(|t| {
                        t.0.starts_with("▶  ") && t.1.height() > 10.0 && screen.contains_rect(t.1)
                    }),
                    "se ve el botón",
                )
            });
        }
    }
    report.finish();
}

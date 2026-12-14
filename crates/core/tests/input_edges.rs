//! Entradas límite: tablas con fin de línea CR solo, rejillas con valores infinitos y más
//! atributos adicionales de los que cabe en un registro de LAS.

mod common;

use common::write_las;
use hipso_core::Result;
use hipso_core::aba::Table;
use hipso_core::grid::Grid;
use hipso_core::las::{ExtraAttr, ExtraKind, Reader, Writer, WriterOptions};

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("hipso_edges_{name}_{}", std::process::id()))
}

#[test]
fn a_table_reads_the_same_with_any_line_ending() -> Result<()> {
    let mut seen = Vec::new();
    for (name, sep) in [("lf", "\n"), ("crlf", "\r\n"), ("cr", "\r")] {
        let p = temp(&format!("{name}.csv"));
        std::fs::write(&p, format!("x,y,z{sep}1,2,3{sep}4,5,6{sep}"))?;
        let t = Table::read(&p)?;
        let _ = std::fs::remove_file(&p);
        seen.push((t.len(), t.text(1, t.index("z").unwrap()).to_string()));
    }
    assert!(seen.iter().all(|s| *s == (2, "6".to_string())), "{seen:?}");
    Ok(())
}

#[test]
fn an_infinite_ascii_grid_value_is_empty() -> Result<()> {
    let p = temp("inf.asc");
    std::fs::write(
        &p,
        "ncols 2\nnrows 2\nxllcorner 0\nyllcorner 0\ncellsize 1\nNODATA_value -9999\n1 inf\n-inf 4\n",
    )?;
    let g = Grid::read_asc(&p)?;
    let _ = std::fs::remove_file(&p);
    assert_eq!(g.data.iter().filter(|v| v.is_nan()).count(), 2);
    Ok(())
}

#[test]
fn more_extra_attributes_than_a_record_holds_are_refused() -> Result<()> {
    let src = write_las("edges_extra", &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])?;
    let template = Reader::open(&src)?;
    let attrs = |n: usize| -> Vec<ExtraAttr> {
        (0..n)
            .map(|k| ExtraAttr {
                name: format!("a{k}"),
                description: String::new(),
                kind: ExtraKind::F32,
            })
            .collect()
    };
    let out = temp("extra.las");
    let opts = |n| WriterOptions { extra: attrs(n), ..WriterOptions::default() };
    assert!(Writer::create_with(&out, &template, &opts(342)).is_err());
    let w = Writer::create_with(&out, &template, &opts(341))?;
    drop(w);
    for f in [src, out] {
        let _ = std::fs::remove_file(f);
    }
    Ok(())
}

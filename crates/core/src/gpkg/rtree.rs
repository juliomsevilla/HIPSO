//! La carga de una vez del índice espacial (extensión `gpkg_rtree_index`): el árbol se construye
//! por mosaicos ordenados (STR, Leutenegger y otros, 1997) y se escribe directamente en las tablas
//! sombra de la tabla virtual `rtree` de SQLite.

use rusqlite::{Connection, params};

use super::db::quote;

/// Un nodo contiene las 51 celdas que permite SQLite; todo nodo de un árbol tiene el mismo tamaño.
const NODE: usize = 4 + 24 * 51;
/// SQLite nunca pone más de 51 celdas en un nodo (RTREE_MAXCELLS); más lo hace entrar en bucle.
const CAP: usize = 50;

/// Un f32 no mayor que `v`.
fn f32_down(v: f64) -> f32 {
    let f = v as f32;
    if f64::from(f) > v { f.next_down() } else { f }
}

/// Un f32 no menor que `v`.
fn f32_up(v: f64) -> f32 {
    let f = v as f32;
    if f64::from(f) < v { f.next_up() } else { f }
}

fn node_blob(depth: u16, cells: &[(i64, [f64; 4])]) -> Vec<u8> {
    let mut b = vec![0u8; NODE];
    b[..2].copy_from_slice(&depth.to_be_bytes());
    b[2..4].copy_from_slice(&(cells.len() as u16).to_be_bytes());
    for (k, (id, e)) in cells.iter().enumerate() {
        let at = 4 + 24 * k;
        b[at..at + 8].copy_from_slice(&id.to_be_bytes());
        // minx, maxx, miny, maxy, redondeados hacia fuera para que una caja nunca pierda un
        // elemento
        for (j, v) in [f32_down(e[0]), f32_up(e[2]), f32_down(e[1]), f32_up(e[3])]
            .iter()
            .enumerate()
        {
            b[at + 8 + 4 * j..at + 12 + 4 * j].copy_from_slice(&v.to_be_bytes());
        }
    }
    b
}

fn str_sort<T>(items: &mut [(T, [f64; 4])]) {
    let slabs = (items.len().div_ceil(CAP) as f64).sqrt().ceil().max(1.0) as usize;
    items.sort_unstable_by(|a, b| (a.1[0] + a.1[2]).total_cmp(&(b.1[0] + b.1[2])));
    for s in items.chunks_mut(slabs * CAP) {
        s.sort_unstable_by(|a, b| (a.1[1] + a.1[3]).total_cmp(&(b.1[1] + b.1[3])));
    }
}

/// Llena de una vez las tres tablas sombra (`_node`, `_rowid` y `_parent`) de un R-tree recién
/// creado con `items` (identificador de elemento y extensión). Meter las filas una a una cuesta
/// unas diez veces más y da un árbol peor repartido.
pub(super) fn bulk_load(con: &Connection, tree: &str, items: &[(i64, [f64; 4])]) -> rusqlite::Result<()> {
    let mut sorted = items.to_vec();
    str_sort(&mut sorted);
    let mut nodes: Vec<Vec<(i64, [f64; 4])>> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut leaf: Vec<bool> = Vec::new();
    let mut level: Vec<usize> = Vec::new();
    for c in sorted.chunks(CAP) {
        nodes.push(c.to_vec());
        parent.push(usize::MAX);
        leaf.push(true);
        level.push(nodes.len() - 1);
    }
    if nodes.is_empty() {
        nodes.push(Vec::new());
        parent.push(usize::MAX);
        leaf.push(true);
        level.push(0);
    }
    let extent = |cells: &[(i64, [f64; 4])]| {
        cells.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |a, c| {
                [
                    a[0].min(c.1[0]),
                    a[1].min(c.1[1]),
                    a[2].max(c.1[2]),
                    a[3].max(c.1[3]),
                ]
            },
        )
    };
    let mut depth = 0u16;
    while level.len() > 1 {
        let mut keyed: Vec<(usize, [f64; 4])> =
            level.iter().map(|&k| (k, extent(&nodes[k]))).collect();
        str_sort(&mut keyed);
        let mut next = Vec::new();
        for c in keyed.chunks(CAP) {
            nodes.push(c.iter().map(|(k, e)| (*k as i64, *e)).collect());
            parent.push(usize::MAX);
            leaf.push(false);
            let me = nodes.len() - 1;
            for (k, _) in c {
                parent[*k] = me;
            }
            next.push(me);
        }
        level = next;
        depth += 1;
    }
    let root = level[0];
    // la raíz es el nodo 1, los demás siguen en el orden en que se hicieron
    let mut no = vec![0i64; nodes.len()];
    let mut n = 1;
    no[root] = 1;
    for k in (0..nodes.len()).filter(|&k| k != root) {
        n += 1;
        no[k] = n;
    }
    let table = |suffix: &str| quote(&format!("{tree}_{suffix}"));
    con.execute(&format!("DELETE FROM {}", table("node")), [])?;
    let mut node = con.prepare(&format!("INSERT INTO {} (nodeno, data) VALUES (?1, ?2)", table("node")))?;
    let mut rowid = con.prepare(&format!("INSERT INTO {} (rowid, nodeno) VALUES (?1, ?2)", table("rowid")))?;
    let mut up = con.prepare(&format!("INSERT INTO {} (nodeno, parentnode) VALUES (?1, ?2)", table("parent")))?;
    // las filas de `_rowid` se insertan por orden de identificador, que es como crece su árbol
    let mut leaves: Vec<(i64, i64)> = Vec::with_capacity(items.len());
    for k in 0..nodes.len() {
        let cells: Vec<(i64, [f64; 4])> = if leaf[k] {
            leaves.extend(nodes[k].iter().map(|(id, _)| (*id, no[k])));
            nodes[k].clone()
        } else {
            nodes[k].iter().map(|(c, e)| (no[*c as usize], *e)).collect()
        };
        if k != root {
            up.execute(params![no[k], no[parent[k]]])?;
        }
        node.execute(params![no[k], node_blob(if k == root { depth } else { 0 }, &cells)])?;
    }
    leaves.sort_unstable_by_key(|r| r.0);
    for (id, n) in leaves {
        rowid.execute(params![id, n])?;
    }
    Ok(())
}

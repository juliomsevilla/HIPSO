//! Cepas y bifurcaciones. Los troncos que se separan por debajo de la altura del diámetro (1,3 m)
//! son brotes de una cepa y cada uno es un árbol; los que son uno por debajo y se separan por
//! encima son un solo árbol bifurcado. La base común se cuenta una vez y se reparte entre los
//! brotes en proporción al cuadrado de su diámetro.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use crate::geom3::{covariance, eigen};
use crate::pointgraph::NONE;
use crate::tls::model::{Flag, Stool, TreeModel};
use crate::tls::radii::NodeRadius;
use crate::tls::skeleton::{Node, Skeleton};

/// Un tronco que sale por debajo de este ángulo con la vertical puede ser un brote.
const MAX_LEAN: f64 = 45.0;
/// Diámetro (m) a 1,3 m con el que un eje corto cuenta como tronco.
const STEM_DBH: f64 = 0.07;
/// Más allá de esta altura (m) no se busca una sección limpia para el diámetro normal.
const SHIFT_LIMIT: f64 = 1.8;

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rel_z(t: &TreeModel, i: usize) -> f64 {
    t.skeleton.nodes[i].p[2] - t.skeleton.nodes[0].p[2] + t.root_offset
}

fn axis_nodes(t: &TreeModel, axis: u32) -> Vec<usize> {
    (0..t.skeleton.nodes.len())
        .filter(|&i| t.skeleton.nodes[i].axis == axis)
        .collect()
}

fn top_rel(t: &TreeModel, nodes: &[usize]) -> f64 {
    nodes.iter().map(|&i| rel_z(t, i)).fold(f64::MIN, f64::max)
}

/// Diámetro (m) que tiene el eje a una altura relativa `h`, interpolado entre sus nodos.
fn axis_diameter_at(t: &TreeModel, nodes: &[usize], h: f64) -> Option<f64> {
    let k = nodes.partition_point(|&i| rel_z(t, i) < h);
    if k == 0 || k >= nodes.len() {
        return None;
    }
    let (a, b) = (nodes[k - 1], nodes[k]);
    let f = (h - rel_z(t, a)) / (rel_z(t, b) - rel_z(t, a)).max(1e-9);
    Some(2.0 * (f64::from(t.radius[a].r) * (1.0 - f) + f64::from(t.radius[b].r) * f))
}

/// Centro (x, y) y radio del tronco en la cota absoluta `z`, interpolados entre sus nodos.
fn section_at(t: &TreeModel, z: f64) -> Option<([f64; 2], f64)> {
    let trunk = t.trunk();
    let k = trunk.partition_point(|&i| t.skeleton.nodes[i].p[2] < z);
    if k == 0 || k >= trunk.len() {
        return None;
    }
    let (a, b) = (trunk[k - 1], trunk[k]);
    let (pa, pb) = (t.skeleton.nodes[a].p, t.skeleton.nodes[b].p);
    let f = (z - pa[2]) / (pb[2] - pa[2]).max(1e-9);
    let c = [pa[0] + (pb[0] - pa[0]) * f, pa[1] + (pb[1] - pa[1]) * f];
    Some((
        c,
        f64::from(t.radius[a].r) * (1.0 - f) + f64::from(t.radius[b].r) * f,
    ))
}

/// Nuevo árbol cuyo esqueleto nace en el nodo `root` de `t` y lleva todo lo que cuelga de él salvo
/// lo que `drop` aparta. El eje `main` pasa a ser el eje 1.
fn extract(t: &TreeModel, root: usize, main: u32, drop: &dyn Fn(usize) -> bool) -> TreeModel {
    let nodes = &t.skeleton.nodes;
    let mut keep = vec![false; nodes.len()];
    keep[root] = true;
    for i in root + 1..nodes.len() {
        let par = nodes[i].parent;
        keep[i] = par != NONE && keep[par as usize] && !drop(i);
    }
    let main_order = nodes.iter().find(|n| n.axis == main).map_or(1, |n| n.order);
    let mut map = vec![NONE; nodes.len()];
    let (mut out, mut radius): (Vec<Node>, Vec<NodeRadius>) = (Vec::new(), Vec::new());
    for i in 0..nodes.len() {
        if !keep[i] {
            continue;
        }
        map[i] = out.len() as u32;
        let mut n = nodes[i].clone();
        n.parent = if i == root {
            NONE
        } else {
            map[n.parent as usize]
        };
        if i == root || n.axis == main {
            n.axis = 1;
            n.order = 1;
        } else {
            n.order = n.order.saturating_sub(main_order - 1).max(2);
        }
        out.push(n);
        radius.push(t.radius[i]);
    }
    // el nodo de la unión es el hinchado por los dos troncos: el primer tramo toma el radio del
    // siguiente
    if out.len() > 1 {
        radius[0] = radius[1];
    }
    let height = t.height;
    let mut m = TreeModel::new(
        t.id,
        nodes[root].p,
        Skeleton { nodes: out },
        radius,
        height,
        t.points,
    );
    m.root_offset = t.root_offset + (nodes[root].p[2] - nodes[0].p[2]);
    m.flags.extend(
        t.flags
            .iter()
            .copied()
            .filter(|f| matches!(f, Flag::Edge | Flag::AssumedGround)),
    );
    m
}

/// Volumen (m³) del tronco entre el suelo y la altura relativa `h`.
fn trunk_volume_below(t: &TreeModel, h: f64) -> f64 {
    let nodes = &t.skeleton.nodes;
    let mut v = 0.0;
    for i in t.trunk().into_iter().skip(1) {
        let par = nodes[i].parent as usize;
        if rel_z(t, i) > h + 1e-9 {
            break;
        }
        let l = (0..3)
            .map(|d| (nodes[i].p[d] - nodes[par].p[d]).powi(2))
            .sum::<f64>()
            .sqrt();
        let (r1, r2) = (f64::from(t.radius[par].r), f64::from(t.radius[i].r));
        v += PI * l / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
    }
    v
}

/// Troncos que salen de la base común: ejes que nacen del tronco por debajo de `fork_height`, a
/// menos de 45° de la vertical, y que alcanzan la mitad de la altura del más alto o 7 cm a 1,3 m.
fn sprout_axes(t: &TreeModel, fork_height: f64) -> Vec<u32> {
    let nodes = &t.skeleton.nodes;
    let axes: BTreeSet<u32> = nodes.iter().map(|n| n.axis).filter(|&a| a != 1).collect();
    let trunk_top = top_rel(t, &axis_nodes(t, 1));
    let mut cand: Vec<(u32, Vec<usize>)> = Vec::new();
    for a in axes {
        let ns = axis_nodes(t, a);
        let (first, last) = (ns[0], ns[ns.len() - 1]);
        let par = nodes[first].parent as usize;
        if nodes[par].axis != 1 || rel_z(t, par) >= fork_height {
            continue;
        }
        let v = [
            nodes[last].p[0] - nodes[par].p[0],
            nodes[last].p[1] - nodes[par].p[1],
            nodes[last].p[2] - nodes[par].p[2],
        ];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        if (v[2] / len).clamp(-1.0, 1.0).acos().to_degrees() > MAX_LEAN {
            continue;
        }
        cand.push((a, ns));
    }
    let tallest = cand
        .iter()
        .map(|(_, ns)| top_rel(t, ns))
        .fold(trunk_top, f64::max);
    cand.into_iter()
        .filter(|(_, ns)| {
            top_rel(t, ns) >= 0.5 * tallest
                || axis_diameter_at(t, ns, 1.3).is_some_and(|d| d >= STEM_DBH)
        })
        .map(|(a, _)| a)
        .collect()
}

/// Aplica las reglas de cepas dentro de un árbol: si de su tronco salen otros troncos por debajo
/// de `fork_height`, devuelve un árbol por tronco, cada uno con su parte de la base común. Si se
/// bifurca por encima, queda un solo árbol marcado `Forked`.
pub fn split_stems(tree: TreeModel, fork_height: f64) -> Vec<TreeModel> {
    let sprouts = sprout_axes(&tree, fork_height);
    if sprouts.is_empty() {
        let mut t = tree;
        mark_fork_above(&mut t, fork_height);
        return vec![t];
    }
    let nodes = &tree.skeleton.nodes;
    let starts: Vec<usize> = sprouts.iter().map(|&a| axis_nodes(&tree, a)[0]).collect();
    // la base común llega hasta el último brote que se separa
    let hc = starts
        .iter()
        .map(|&s| rel_z(&tree, nodes[s].parent as usize))
        .fold(0.0, f64::max);
    let common = trunk_volume_below(&tree, hc);
    let trunk = tree.trunk();
    let cut = trunk
        .iter()
        .copied()
        .rfind(|&i| rel_z(&tree, i) <= hc + 1e-9)
        .unwrap_or(0);

    let sprout_set: BTreeSet<u32> = sprouts.iter().copied().collect();
    let mut out = Vec::new();
    out.push(extract(&tree, cut, 1, &|i| {
        sprout_set.contains(&nodes[i].axis)
    }));
    for (&a, &s) in sprouts.iter().zip(&starts) {
        out.push(extract(&tree, nodes[s].parent as usize, a, &|i| {
            nodes[i].axis != a && !descends_from_axis(nodes, i, a)
        }));
    }
    finish_stool(&mut out, tree.id, hc, common, &[]);
    out
}

/// `i` cuelga del eje `a` sin ser de otro eje de primer orden.
fn descends_from_axis(nodes: &[Node], i: usize, a: u32) -> bool {
    let mut q = nodes[i].parent;
    while q != NONE {
        if nodes[q as usize].axis == a {
            return true;
        }
        q = nodes[q as usize].parent;
    }
    false
}

/// Numera la cepa, reparte la base común y marca los brotes.
fn finish_stool(members: &mut [TreeModel], id: u32, base_height: f64, common: f64, _extra: &[f64]) {
    let d2: Vec<f64> = members
        .iter()
        .map(|m| m.dbh().map_or(0.0, |d| d.0 * d.0))
        .collect();
    let sum: f64 = d2.iter().sum();
    let n = members.len() as u32;
    for (m, d) in members.iter_mut().zip(&d2) {
        let share = if sum > 0.0 {
            d / sum
        } else {
            1.0 / f64::from(n)
        };
        m.stool = Some(Stool {
            id,
            sprouts: n,
            fork_height: None,
            base_height,
            shared_volume: common * share,
        });
        if !m.flags.contains(&Flag::Sprout) {
            m.flags.push(Flag::Sprout);
        }
    }
}

/// Un tronco que se bifurca por encima de `fork_height` en dos ejes largos es un árbol bifurcado.
fn mark_fork_above(t: &mut TreeModel, fork_height: f64) {
    let nodes = &t.skeleton.nodes;
    let trunk_top = top_rel(t, &axis_nodes(t, 1));
    let forked = nodes.iter().enumerate().any(|(i, n)| {
        if n.axis == 1 || n.order != 2 {
            return false;
        }
        let ns = axis_nodes(t, n.axis);
        let par = n.parent as usize;
        ns[0] == i && rel_z(t, par) >= fork_height && top_rel(t, &ns) >= 0.5 * trunk_top && {
            let last = ns[ns.len() - 1];
            let v = [
                nodes[last].p[0] - nodes[par].p[0],
                nodes[last].p[1] - nodes[par].p[1],
                nodes[last].p[2] - nodes[par].p[2],
            ];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            (v[2] / len).clamp(-1.0, 1.0).acos().to_degrees() <= MAX_LEAN
        }
    });
    if forked && !t.flags.contains(&Flag::Forked) {
        t.flags.push(Flag::Forked);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Relation {
    /// Dos troncos que se separan a esta altura (m sobre el suelo).
    Apart(f64),
    /// Un tronco que se separa en dos por encima de `fork_height`.
    Fork(f64),
    /// El mismo tronco encontrado dos veces.
    Twin,
}

fn same_circle(a: ([f64; 2], f64), b: ([f64; 2], f64)) -> bool {
    let wide = a.1.max(b.1) * 2.0;
    dist2(a.0, b.0) < 0.4 * wide && ((a.1 - b.1) * 2.0).abs() < 0.35 * wide
}

fn apart(a: ([f64; 2], f64), b: ([f64; 2], f64)) -> bool {
    dist2(a.0, b.0) >= 0.95 * (a.1 + b.1)
}

/// Cómo se relacionan dos troncos a partir de las secciones que tienen a las mismas cotas.
fn relation(a: &TreeModel, b: &TreeModel, fork_height: f64) -> Relation {
    let (za, zb) = (trunk_range(a), trunk_range(b));
    let (lo, hi) = (za.0.max(zb.0), za.1.min(zb.1));
    let ground = a.skeleton.nodes[0].p[2].min(b.skeleton.nodes[0].p[2]);
    if hi - lo < 0.2 {
        // sin tramo en común: la recta ajustada a cada tronco, prolongada hasta la mitad del hueco,
        // dice si es el mismo
        let (low, high) = if za.1 <= zb.1 { (a, b) } else { (b, a) };
        let mid = 0.5 * (trunk_range(low).1 + trunk_range(high).0);
        return match (
            trunk_line_at(low, mid, true),
            trunk_line_at(high, mid, false),
        ) {
            (Some(x), Some(y)) if same_circle(x, y) => Relation::Twin,
            _ => Relation::Apart(0.0),
        };
    }
    let mut samples: Vec<(f64, bool, bool)> = Vec::new();
    let mut z = lo + 0.05;
    while z < hi - 0.05 {
        if let (Some(sa), Some(sb)) = (section_at(a, z), section_at(b, z)) {
            samples.push((z - ground, same_circle(sa, sb), apart(sa, sb)));
        }
        z += 0.1;
    }
    let Some(top) = samples.last() else {
        return Relation::Apart(0.0);
    };
    if top.1 {
        return Relation::Twin;
    }
    // desde qué altura quedan separados hasta arriba
    let hs = samples
        .iter()
        .rev()
        .take_while(|s| s.2)
        .last()
        .map_or(top.0, |s| s.0);
    // separados desde la primera sección: no hay base común
    let hs = if samples[0].2 { 0.0 } else { hs };
    if hs < fork_height {
        Relation::Apart(hs)
    } else {
        Relation::Fork(hs)
    }
}

/// Centro y radio del tronco a la cota `z` por la recta ajustada a unos 2 m de su extremo, sin
/// contar los últimos 30 cm, que son un borde.
fn trunk_line_at(t: &TreeModel, z: f64, from_top: bool) -> Option<([f64; 2], f64)> {
    let (z0, z1) = trunk_range(t);
    let nodes: Vec<usize> = t
        .trunk()
        .into_iter()
        .filter(|&i| {
            let h = t.skeleton.nodes[i].p[2];
            if from_top {
                h < z1 - 0.3 && h > z1 - 2.5
            } else {
                h > z0 + 0.3 && h < z0 + 2.5
            }
        })
        .collect();
    if nodes.len() < 4 {
        return None;
    }
    let (m, cov, _) = covariance(nodes.iter().map(|&i| t.skeleton.nodes[i].p));
    let (_, d) = eigen(cov);
    if d[2].abs() < 0.5 {
        return None;
    }
    let k = (z - m[2]) / d[2];
    let mut radii: Vec<f64> = nodes.iter().map(|&i| f64::from(t.radius[i].r)).collect();
    radii.sort_by(f64::total_cmp);
    Some(([m[0] + d[0] * k, m[1] + d[1] * k], radii[radii.len() / 2]))
}

fn trunk_range(t: &TreeModel) -> (f64, f64) {
    let tr = t.trunk();
    (
        t.skeleton.nodes[tr[0]].p[2],
        t.skeleton.nodes[tr[tr.len() - 1]].p[2],
    )
}

/// Añade a `a` el tronco de `b` por encima de la cota `z`, como un eje nuevo (bifurcación) o como
/// su continuación (el mismo tronco medido en otro tramo).
fn graft(a: &mut TreeModel, b: &TreeModel, z: f64, continuation: bool) {
    let a_trunk = a.trunk();
    let at = if continuation {
        *a_trunk.last().unwrap_or(&0)
    } else {
        a_trunk
            .iter()
            .copied()
            .min_by(|&x, &y| {
                (a.skeleton.nodes[x].p[2] - z)
                    .abs()
                    .total_cmp(&(a.skeleton.nodes[y].p[2] - z).abs())
            })
            .unwrap_or(0)
    };
    let b_trunk = b.trunk();
    let Some(&first) = b_trunk.iter().find(|&&i| b.skeleton.nodes[i].p[2] > z) else {
        return;
    };
    let new_axis = a.skeleton.nodes.iter().map(|n| n.axis).max().unwrap_or(1) + 1;
    let mut keep = vec![false; b.skeleton.nodes.len()];
    keep[first] = true;
    for i in first + 1..b.skeleton.nodes.len() {
        let par = b.skeleton.nodes[i].parent;
        keep[i] = par != NONE && keep[par as usize];
    }
    let mut map = vec![NONE; b.skeleton.nodes.len()];
    let base = a.skeleton.nodes.len() as u32;
    let b_main = 1;
    for i in 0..b.skeleton.nodes.len() {
        if !keep[i] {
            continue;
        }
        map[i] = a.skeleton.nodes.len() as u32;
        let mut n = b.skeleton.nodes[i].clone();
        n.parent = if i == first {
            at as u32
        } else {
            map[n.parent as usize]
        };
        if continuation && n.axis == b_main {
            n.axis = 1;
            n.order = 1;
        } else {
            let was_main = n.axis == b_main;
            n.axis = if was_main {
                new_axis
            } else {
                new_axis + n.axis
            };
            n.order = if continuation { n.order } else { n.order + 1 };
        }
        n.bridged = n.bridged || i == first && continuation;
        a.skeleton.nodes.push(n);
        a.radius.push(b.radius[i]);
    }
    let _ = base;
    a.points += b.points;
    a.height = a.height.max(b.height);
}

/// Aplica las reglas de cepas entre árboles distintos: quita los duplicados, une los bifurcados,
/// numera las cepas y reparte su base común. Cada tronco se compara con los demás por las
/// secciones que tienen a las mismas cotas; si no tienen ninguna, por la prolongación de uno hasta
/// la altura del otro, y no por la distancia entre sus bases.
pub fn stools(trees: Vec<TreeModel>, dist: f64, fork_height: f64) -> Vec<TreeModel> {
    let n = trees.len();
    let base_xy: Vec<[f64; 2]> = trees
        .iter()
        .map(|t| [t.skeleton.nodes[0].p[0], t.skeleton.nodes[0].p[1]])
        .collect();
    let mut uf: Vec<usize> = (0..n).collect();
    fn root(uf: &mut [usize], mut i: usize) -> usize {
        while uf[i] != i {
            uf[i] = uf[uf[i]];
            i = uf[i];
        }
        i
    }
    for i in 0..n {
        for j in 0..i {
            if dist2(base_xy[i], base_xy[j]) < dist.max(0.0) + 0.0
                || near_trunks(&trees[i], &trees[j], dist)
            {
                let (a, b) = (root(&mut uf, i), root(&mut uf, j));
                uf[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        groups.entry(root(&mut uf, i)).or_default().push(i);
    }
    let mut slots: Vec<Option<TreeModel>> = trees.into_iter().map(Some).collect();
    let mut out = Vec::new();
    let mut next_stool = 1;
    for (_, ids) in groups {
        let members: Vec<TreeModel> = ids.iter().filter_map(|&i| slots[i].take()).collect();
        if members.len() < 2 {
            out.extend(members);
            continue;
        }
        let resolved = resolve_group(members, fork_height);
        if resolved.len() >= 2 {
            let mut resolved = resolved;
            let (hc, common) = shared_base(&resolved);
            let stool_id = next_stool;
            next_stool += 1;
            for m in &mut resolved {
                trim_base(m, hc);
            }
            finish_stool(&mut resolved, stool_id, hc, common, &[]);
            shift_dbh(&mut resolved);
            out.extend(resolved);
        } else {
            out.extend(resolved);
        }
    }
    out
}

/// Algún nodo de un tronco está a menos de `dist` de la base del otro, medido en planta.
fn near_trunks(a: &TreeModel, b: &TreeModel, dist: f64) -> bool {
    let pb = [b.skeleton.nodes[0].p[0], b.skeleton.nodes[0].p[1]];
    let pa = [a.skeleton.nodes[0].p[0], a.skeleton.nodes[0].p[1]];
    a.trunk().iter().any(|&i| {
        dist2([a.skeleton.nodes[i].p[0], a.skeleton.nodes[i].p[1]], pb) < dist && rel_z(a, i) < 1.5
    }) || b.trunk().iter().any(|&i| {
        dist2([b.skeleton.nodes[i].p[0], b.skeleton.nodes[i].p[1]], pa) < dist && rel_z(b, i) < 1.5
    })
}

/// Funde los gemelos y los bifurcados de un grupo; lo que queda son brotes.
fn resolve_group(mut members: Vec<TreeModel>, fork_height: f64) -> Vec<TreeModel> {
    let mut i = 0;
    while i < members.len() {
        let mut j = i + 1;
        let mut merged = false;
        while j < members.len() {
            match relation(&members[i], &members[j], fork_height) {
                Relation::Twin => {
                    let other = members.remove(j);
                    let (a, b) = (members[i].trunk(), other.trunk());
                    let a_top = members[i].skeleton.nodes[a[a.len() - 1]].p[2];
                    let b_top = other.skeleton.nodes[b[b.len() - 1]].p[2];
                    if b_top > a_top {
                        graft(&mut members[i], &other, a_top, true);
                    }
                    merged = true;
                }
                Relation::Fork(h) => {
                    let other = members.remove(j);
                    let z = members[i].skeleton.nodes[0].p[2] + h;
                    graft(&mut members[i], &other, z, false);
                    if !members[i].flags.contains(&Flag::Forked) {
                        members[i].flags.push(Flag::Forked);
                    }
                    merged = true;
                }
                Relation::Apart(_) => j += 1,
            }
        }
        if !merged {
            i += 1;
        }
    }
    members
}

/// Altura hasta la que los troncos de la cepa se solapan y volumen (m³) de esa base común: la
/// unión de sus secciones, rasterizada a 1 cm, de modo que lo que dos troncos comparten cuenta una
/// vez.
fn shared_base(members: &[TreeModel]) -> (f64, f64) {
    let ground = members
        .iter()
        .map(|m| m.skeleton.nodes[0].p[2])
        .fold(f64::MAX, f64::min);
    let top = members
        .iter()
        .map(|m| trunk_range(m).1)
        .fold(f64::MAX, f64::min);
    let mut hc = 0.0;
    let mut z = ground + 0.05;
    let mut overlapping = Vec::new();
    while z < top {
        let secs: Vec<_> = members.iter().filter_map(|m| section_at(m, z)).collect();
        let touch = secs
            .iter()
            .enumerate()
            .any(|(i, a)| secs.iter().skip(i + 1).any(|b| !apart(*a, *b)));
        if touch {
            hc = z - ground;
            overlapping.push(z);
        } else if secs.len() == members.len() {
            break;
        }
        z += 0.05;
    }
    let mut vol = 0.0;
    for &z in &overlapping {
        let secs: Vec<_> = members.iter().filter_map(|m| section_at(m, z)).collect();
        vol += union_area(&secs) * 0.05;
    }
    (hc, vol)
}

/// Área (m²) de la unión de círculos, por cuadrícula de 1 cm.
fn union_area(circles: &[([f64; 2], f64)]) -> f64 {
    let Some(x0) = circles.iter().map(|c| c.0[0] - c.1).reduce(f64::min) else {
        return 0.0;
    };
    let x1 = circles
        .iter()
        .map(|c| c.0[0] + c.1)
        .fold(f64::MIN, f64::max);
    let y0 = circles
        .iter()
        .map(|c| c.0[1] - c.1)
        .fold(f64::MAX, f64::min);
    let y1 = circles
        .iter()
        .map(|c| c.0[1] + c.1)
        .fold(f64::MIN, f64::max);
    let cell = 0.01;
    let mut cells = 0u64;
    let mut x = x0;
    while x < x1 {
        let mut y = y0;
        while y < y1 {
            if circles.iter().any(|c| dist2([x, y], c.0) < c.1) {
                cells += 1;
            }
            y += cell;
        }
        x += cell;
    }
    cells as f64 * cell * cell
}

/// El esqueleto de un brote empieza en la cota `hc` sobre el suelo: lo de debajo es base común.
fn trim_base(m: &mut TreeModel, hc: f64) {
    if hc <= 0.0 {
        return;
    }
    let tr = m.trunk();
    let Some(cut) = tr.iter().copied().rfind(|&i| rel_z(m, i) <= hc + 1e-9) else {
        return;
    };
    if cut == 0 {
        return;
    }
    *m = extract(m, cut, 1, &|_| false);
}

/// Junto a la unión la sección está hinchada: si a 1,3 m los círculos de dos troncos se tocan, el
/// diámetro normal se toma en la primera altura limpia, hasta 1,8 m.
fn shift_dbh(members: &mut [TreeModel]) {
    let touch_at = |members: &[TreeModel], h: f64| {
        let secs: Vec<_> = members
            .iter()
            .filter_map(|m| section_at(m, m.skeleton.nodes[0].p[2] - m.root_offset + h))
            .collect();
        // junto a la unión los círculos medidos salen algo mayores que los reales
        secs.iter().enumerate().any(|(i, a)| {
            secs.iter()
                .skip(i + 1)
                .any(|b| dist2(a.0, b.0) < 1.2 * (a.1 + b.1))
        })
    };
    if !touch_at(members, 1.3) {
        return;
    }
    let mut h = 1.3;
    while h < SHIFT_LIMIT && touch_at(members, h) {
        h += 0.1;
    }
    for m in members.iter_mut() {
        m.dbh_at = h;
        if !m.flags.contains(&Flag::ShiftedDbh) {
            m.flags.push(Flag::ShiftedDbh);
        }
    }
}

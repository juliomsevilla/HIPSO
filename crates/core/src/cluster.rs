//! Lo que comparten las herramientas que agrupan cosas: la unión-búsqueda que las fusiona, el
//! encadenamiento de puntos que están a una distancia unos de otros y la mediana.

use std::collections::HashMap;

/// Unión-búsqueda sobre `n` elementos (índices guardados como `u32`: se usa en rásteres de cientos
/// de millones de celdas). La raíz de un conjunto es su menor índice, de modo que los grupos salen
/// igual sea cual sea el orden en que se unieron los pares.
pub struct Dsu(Vec<u32>);

impl Dsu {
    pub fn new(n: usize) -> Self {
        assert!(u32::try_from(n).is_ok(), "too many items for a union-find");
        Self((0..n as u32).collect())
    }

    /// Un elemento nuevo, solo en su conjunto; devuelve su índice.
    pub fn push(&mut self) -> Option<usize> {
        let i = u32::try_from(self.0.len()).ok()?;
        self.0.push(i);
        Some(i as usize)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn find(&mut self, i: usize) -> usize {
        let mut x = i as u32;
        while self.0[x as usize] != x {
            let p = self.0[x as usize];
            self.0[x as usize] = self.0[p as usize];
            x = self.0[x as usize];
        }
        x as usize
    }

    pub fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b) as u32;
        }
    }
}

/// El grupo de cada uno de `n` puntos (dados por `at`): dos puntos a menos de `link` uno del otro
/// están en el mismo, y también todo lo encadenado a ellos. `zscale` pesa las alturas frente a las
/// distancias en planta (1: la distancia en el espacio; 0: solo en planta; entre medias, dos puntos
/// separados `link / zscale` en vertical siguen enlazados). Un grupo se nombra por su primer punto.
pub fn link_labels(
    n: usize,
    at: impl Fn(usize) -> [f64; 3] + Sync,
    link: f64,
    zscale: f64,
) -> Vec<usize> {
    let key = |p: &[f64; 3]| -> (i64, i64, i64) {
        (
            (p[0] / link).floor() as i64,
            (p[1] / link).floor() as i64,
            (p[2] * zscale / link).floor() as i64,
        )
    };
    let mut cells: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for j in 0..n {
        cells.entry(key(&at(j))).or_default().push(j);
    }
    let dz = i64::from(zscale > 0.0);
    let l2 = link * link;
    let mut dsu = Dsu::new(n);
    for j in 0..n {
        let q = at(j);
        let (cx, cy, cz) = key(&q);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for ddz in -dz..=dz {
                    for &o in cells
                        .get(&(cx + dx, cy + dy, cz + ddz))
                        .into_iter()
                        .flatten()
                    {
                        if o > j {
                            let w = at(o);
                            let d2 = (w[0] - q[0]).powi(2)
                                + (w[1] - q[1]).powi(2)
                                + ((w[2] - q[2]) * zscale).powi(2);
                            if d2 <= l2 {
                                dsu.union(j, o);
                            }
                        }
                    }
                }
            }
        }
    }
    (0..n).map(|j| dsu.find(j)).collect()
}

/// Coseno del giro en el punto del medio de tres puntos en fila (8°).
pub const STRAIGHT: f64 = 0.99;

/// Une los puntos que están en fila: tres puntos, cada uno como mucho a `max_step` y al menos a
/// `min_step` del siguiente, con el giro en el del medio por debajo de 8° y la pendiente de ambos
/// tramos (|dz| sobre la distancia) dentro de `max_slope`, están en un conjunto. Tres en fila por
/// casualidad, tan separados, apenas ocurre en una copa; los trozos de un conductor que un vuelo ve
/// aquí y allá a lo largo de su longitud están en fila. `straight` es el coseno del mayor giro.
pub fn in_a_row(
    pts: &[[f64; 3]],
    min_step: f64,
    max_step: f64,
    max_slope: f64,
    straight: f64,
) -> Dsu {
    let mut dsu = Dsu::new(pts.len());
    if pts.len() < 3 || max_step <= 0.0 {
        return dsu;
    }
    let cell = |c: &[f64; 3]| -> (i64, i64, i64) {
        (
            (c[0] / max_step).floor() as i64,
            (c[1] / max_step).floor() as i64,
            (c[2] / max_step).floor() as i64,
        )
    };
    let mut by_cell: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (j, p) in pts.iter().enumerate() {
        by_cell.entry(cell(p)).or_default().push(j);
    }
    // el paso unitario de a a b, si es un paso de una fila
    let step = |a: &[f64; 3], b: &[f64; 3]| -> Option<[f64; 3]> {
        let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let d = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (d >= min_step && d <= max_step && (v[2] / d).abs() <= max_slope)
            .then(|| [v[0] / d, v[1] / d, v[2] / d])
    };
    for (j, p) in pts.iter().enumerate() {
        let (cx, cy, cz) = cell(p);
        let mut near: Vec<(usize, [f64; 3])> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &o in by_cell.get(&(cx + dx, cy + dy, cz + dz)).into_iter().flatten() {
                        if let Some(u) = step(p, &pts[o]) {
                            near.push((o, u));
                        }
                    }
                }
            }
        }
        // dos puntos en lados opuestos de este, en la misma línea
        for a in 0..near.len() {
            for b in a + 1..near.len() {
                let (u, v) = (near[a].1, near[b].1);
                if -(u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) >= straight {
                    dsu.union(j, near[a].0);
                    dsu.union(j, near[b].0);
                }
            }
        }
    }
    dsu
}

/// Los grupos de `labels` como listas de índices, ordenados por su primer punto.
pub fn groups(labels: &[usize]) -> Vec<Vec<usize>> {
    let mut by: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, &g) in labels.iter().enumerate() {
        by.entry(g).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = by.into_values().collect();
    out.sort_by_key(|g| g[0]);
    out
}

/// Cuánto se dispersan los valores sin sus rezagados: la distancia entre los percentiles 5 y 95,
/// por 1,25 (de modo que es la anchura de una dispersión uniforme, sean cuales sean los rezagados).
/// La anchura de una torre en planta es esto, y no la caja de sus puntos, que estira lo que cuelga
/// de ella (los conductores que llegan a ella, una rama que la toca).
pub fn core_spread(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    (at(0.95) - at(0.05)) * 1.25
}

/// La mediana de `v` (la del medio superior con un recuento par); reordena `v`.
pub fn median(v: &mut [f64]) -> f64 {
    let m = v.len() / 2;
    v.select_nth_unstable_by(m, |a, b| a.total_cmp(b));
    v[m]
}

/// Etiqueta de los puntos que no son de ningún grupo.
pub const NOISE: i64 = -1;

/// DBSCAN (Ester, Kriegel, Sander y Xu, 1996, *KDD-96*): un punto con al menos `min_pts` vecinos a
/// distancia `eps` o menos (él incluido) es núcleo; los núcleos que se alcanzan entre sí forman un
/// grupo y los puntos de borde, que no son núcleo pero tienen uno cerca, se unen al del núcleo más
/// próximo; el resto es ruido ([`NOISE`]). Los grupos se numeran desde 0 por el primer punto de
/// cada uno, así que el resultado no depende del orden en que se visiten.
///
/// Un punto de borde alcanzable desde dos grupos queda con el más cercano; el algoritmo original
/// lo deja en el primero que lo alcanza, y ese depende del orden de los datos.
pub fn dbscan(pts: &[[f64; 2]], eps: f64, min_pts: usize) -> Vec<i64> {
    use rayon::prelude::*;
    let n = pts.len();
    if n == 0 || !(eps > 0.0) {
        return vec![NOISE; n];
    }
    let key = |p: &[f64; 2]| -> (i64, i64) { ((p[0] / eps).floor() as i64, (p[1] / eps).floor() as i64) };
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in pts.iter().enumerate() {
        cells.entry(key(p)).or_default().push(i);
    }
    let e2 = eps * eps;
    let near = |i: usize, f: &mut dyn FnMut(usize, f64)| {
        let (cx, cy) = key(&pts[i]);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(c) = cells.get(&(cx + dx, cy + dy)) {
                    for &j in c {
                        let d2 = (pts[j][0] - pts[i][0]).powi(2) + (pts[j][1] - pts[i][1]).powi(2);
                        if d2 <= e2 {
                            f(j, d2);
                        }
                    }
                }
            }
        }
    };
    let core: Vec<bool> = (0..n)
        .into_par_iter()
        .map(|i| {
            let mut count = 0usize;
            near(i, &mut |_, _| count += 1);
            count >= min_pts.max(1)
        })
        .collect();
    let mut dsu = Dsu::new(n);
    for i in (0..n).filter(|&i| core[i]) {
        near(i, &mut |j, _| {
            if core[j] {
                dsu.union(i, j);
            }
        });
    }
    // un grupo se numera por su primer punto núcleo en el orden de los datos
    let mut id_of_root: HashMap<usize, i64> = HashMap::new();
    let mut labels = vec![NOISE; n];
    for i in (0..n).filter(|&i| core[i]) {
        let root = dsu.find(i);
        let next = id_of_root.len() as i64;
        labels[i] = *id_of_root.entry(root).or_insert(next);
    }
    for i in (0..n).filter(|&i| !core[i]) {
        let mut best: Option<(f64, usize)> = None;
        near(i, &mut |j, d2| {
            if core[j] && best.is_none_or(|(b, _)| d2 < b) {
                best = Some((d2, j));
            }
        });
        if let Some((_, j)) = best {
            labels[i] = labels[j];
        }
    }
    labels
}

/// Añade a una capa de puntos el campo `cluster` con el grupo de DBSCAN de cada elemento
/// ([`NOISE`] para el ruido). Devuelve la capa nueva y cuántos grupos salieron. Un elemento sin
/// coordenadas finitas queda como ruido.
pub fn dbscan_layer(
    d: &crate::view::VectorData,
    kind: crate::view::GeomKind,
    eps: f64,
    min_pts: usize,
) -> crate::Result<(crate::view::VectorData, usize)> {
    if kind != crate::view::GeomKind::Point {
        return Err(crate::Error::Param(
            "la capa tiene que ser de puntos: para líneas o polígonos usa antes «centroids»".into(),
        ));
    }
    if !(eps > 0.0) {
        return Err(crate::Error::Param("la distancia eps tiene que ser positiva".into()));
    }
    let mut at: Vec<[f64; 2]> = Vec::with_capacity(d.features.len());
    let mut usable = Vec::with_capacity(d.features.len());
    for f in &d.features {
        match f.parts.iter().flatten().next() {
            Some(p) if p[0].is_finite() && p[1].is_finite() => {
                at.push(*p);
                usable.push(true);
            }
            _ => {
                at.push([0.0, 0.0]);
                usable.push(false);
            }
        }
    }
    let ok: Vec<usize> = (0..at.len()).filter(|i| usable[*i]).collect();
    let sub: Vec<[f64; 2]> = ok.iter().map(|i| at[*i]).collect();
    let found = dbscan(&sub, eps, min_pts);
    let mut label = vec![NOISE; at.len()];
    for (k, i) in ok.iter().enumerate() {
        label[*i] = found[k];
    }
    let mut out = d.clone();
    let mut name = "cluster".to_string();
    let mut n = 2;
    while out.fields.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
        name = format!("cluster_{n}");
        n += 1;
    }
    let col = out.add_field(&name, crate::fieldtype::FieldType::Integer);
    for (i, l) in label.iter().enumerate() {
        out.set_value(i, col, &l.to_string()).map_err(crate::Error::Param)?;
    }
    let groups = label.iter().copied().max().map_or(0, |m| (m + 1).max(0) as usize);
    Ok((out, groups))
}

/// Un polígono por cada grupo de una capa que ya lleva el campo `cluster` de DBSCAN: el casco
/// cóncavo de sus puntos, con su área y su número de puntos. El ruido (-1) no forma polígono.
pub fn dbscan_hulls(d: &crate::view::VectorData, ratio: f64) -> crate::Result<crate::view::VectorData> {
    let col = d
        .fields
        .iter()
        .position(|f| f.starts_with("cluster"))
        .ok_or_else(|| crate::Error::Param("la capa no tiene el campo cluster".into()))?;
    let mut grouped = d.clone();
    grouped.features.clear();
    grouped.text.clear();
    grouped.num.clear();
    for (i, f) in d.features.iter().enumerate() {
        if d.num.get(i).and_then(|r| r.get(col)).is_some_and(|v| *v >= 0.0) {
            grouped.features.push(f.clone());
            grouped.text.push(d.text[i].clone());
            grouped.num.push(d.num[i].clone());
        }
    }
    crate::concavehull::hull_layer(&grouped, ratio, Some(&d.fields[col]))
}

/// DBSCAN sobre una nube LAS/LAZ: devuelve una capa de puntos con el campo `cluster` y la clase de
/// cada punto, y cuántos grupos salen. Con `class`, solo agrupa los de esa clase; el ruido y los
/// retenidos no entran.
pub fn dbscan_cloud(
    path: &std::path::Path,
    class: Option<u8>,
    eps: f64,
    min_pts: usize,
) -> crate::Result<(crate::view::VectorData, usize)> {
    use crate::fieldtype::FieldType;
    if !(eps > 0.0) {
        return Err(crate::Error::Param("la distancia eps tiene que ser positiva".into()));
    }
    let mut at: Vec<[f64; 2]> = Vec::new();
    let mut classes: Vec<u8> = Vec::new();
    crate::las::Reader::open(path)?.scan(|p| {
        if !p.is_noise() && class.is_none_or(|c| p.class == c) {
            at.push([p.x, p.y]);
            classes.push(p.class);
        }
    })?;
    if at.is_empty() {
        return Err(crate::Error::Param("la nube no tiene puntos que agrupar".into()));
    }
    let label = dbscan(&at, eps, min_pts);
    let mut out = crate::view::VectorData {
        points: true,
        fields: vec!["cluster".into(), "clase".into()],
        types: vec![FieldType::Integer, FieldType::Integer],
        ..Default::default()
    };
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for ((p, l), c) in at.iter().zip(&label).zip(&classes) {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        out.features.push(crate::view::Feature { parts: vec![vec![*p]] });
        out.text.push(vec![l.to_string(), c.to_string()]);
        out.num.push(vec![*l as f64, f64::from(*c)]);
    }
    out.bounds = b;
    let groups = label.iter().copied().max().map_or(0, |m| (m + 1).max(0) as usize);
    Ok((out, groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbscan_finds_two_blobs_and_leaves_stragglers_as_noise() {
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for i in 0..10 {
            pts.push([f64::from(i) * 0.5, 0.0]);
        }
        for i in 0..10 {
            pts.push([100.0 + f64::from(i) * 0.5, 50.0]);
        }
        pts.push([50.0, 25.0]);
        let l = dbscan(&pts, 1.0, 3);
        assert!(l[..10].iter().all(|x| *x == 0));
        assert!(l[10..20].iter().all(|x| *x == 1));
        assert_eq!(l[20], NOISE);
    }

    #[test]
    fn dbscan_border_points_join_the_nearest_core_and_min_pts_counts_the_point() {
        // tres puntos en línea a 1 de distancia con min_pts 3: el del centro es núcleo (se cuenta a
        // sí mismo) y los extremos son borde
        let pts = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [9.0, 0.0]];
        let l = dbscan(&pts, 1.0, 3);
        assert_eq!(l, vec![0, 0, 0, NOISE]);
        // con min_pts 4 nadie es núcleo
        assert_eq!(dbscan(&pts, 1.0, 4), vec![NOISE; 4]);
        // con min_pts 1 es lo mismo que encadenar por distancia
        assert_eq!(dbscan(&pts, 1.0, 1), vec![0, 0, 0, 1]);
    }

    #[test]
    fn dbscan_separates_two_interleaved_moons() {
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for k in 0..200 {
            let t = f64::from(k) / 199.0 * std::f64::consts::PI;
            pts.push([t.cos(), t.sin()]);
        }
        for k in 0..200 {
            let t = f64::from(k) / 199.0 * std::f64::consts::PI;
            pts.push([1.0 - t.cos(), 0.5 - t.sin()]);
        }
        let l = dbscan(&pts, 0.1, 4);
        assert!(l[..200].iter().all(|x| *x == l[0]));
        assert!(l[200..].iter().all(|x| *x == l[200]));
        assert_ne!(l[0], l[200]);
        assert!(l[0] >= 0 && l[200] >= 0);
    }

    #[test]
    fn chained_points_share_a_group_and_a_far_one_does_not() {
        let p = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 0.0, 5.0],
        ];
        let at = |i: usize| p[i];
        let l = link_labels(5, at, 1.2, 1.0);
        assert_eq!(l[0], l[2]);
        assert_ne!(l[0], l[3]);
        assert_ne!(l[0], l[4], "5 m above is not linked in space");
        assert_eq!(link_labels(5, at, 1.2, 0.0)[4], l[0]);
        assert_eq!(link_labels(5, at, 1.2, 0.2)[4], l[0]);
        assert_eq!(groups(&l).len(), 3);
    }

    #[test]
    fn three_points_in_a_row_join_and_a_bend_or_a_pair_do_not() {
        let p = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.1],
            [20.0, 0.0, 0.0],
            [20.0, 10.0, 0.0],
            [100.0, 100.0, 0.0],
            [110.0, 100.0, 0.0],
        ];
        let mut d = in_a_row(&p, 2.0, 15.0, 0.5, STRAIGHT);
        assert_eq!(d.find(0), d.find(2));
        assert_eq!(d.find(0), d.find(1));
        assert_ne!(d.find(3), d.find(0), "a right-angle bend is not in the row");
        assert_ne!(d.find(4), d.find(5), "two points are not a row");
    }

    #[test]
    fn the_core_spread_leaves_out_a_few_stragglers() {
        let mut v: Vec<f64> = (0..100).map(|i| f64::from(i) * 0.05).collect();
        v.push(40.0);
        v.push(-30.0);
        let w = core_spread(&v);
        assert!((5.5..7.0).contains(&w), "{w}");
        assert_eq!(core_spread(&[]), 0.0);
    }

    #[test]
    fn the_median_of_odd_and_even_counts() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), 3.0);
    }
}

//! Modelo de un árbol: esqueleto con radios, y de él los volúmenes, el perfil del tronco y las
//! trozas. Cada tramo entre dos nodos es un cono truncado.

use std::f64::consts::PI;

use crate::pointgraph::NONE;
use crate::tls::radii::{NodeRadius, RadiusSource};
use crate::tls::section::Grade;
use crate::tls::skeleton::Skeleton;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// Toca el borde de la escena: puede estar cortado.
    Edge,
    /// Menos de 7 cm de diámetro normal o sin él.
    Small,
    /// Más del 20 % del volumen del tronco sale de la curva de perfil o del modelo de tuberías.
    Estimated,
    /// Sin ninguna sección medida: no hay volumen.
    NoMeasure,
    /// El diámetro a 0,3 m supera 1,5 veces el normal: contrafuertes o base deformada.
    WideBase,
    /// El suelo no se halló y se tomó el pie del tronco.
    AssumedGround,
    /// Se bifurca por encima de 1,3 m.
    Forked,
    /// Brote de una cepa.
    Sprout,
    /// El diámetro normal se midió en otra altura porque la unión hincha la sección.
    ShiftedDbh,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stool {
    pub id: u32,
    pub sprouts: u32,
    pub fork_height: Option<f64>,
    /// Altura (m) hasta la que la base es común: el esqueleto de cada brote empieza ahí.
    pub base_height: f64,
    /// Parte (m³) de la base común que se le asigna a este brote.
    pub shared_volume: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeModel {
    pub id: u32,
    pub origin: [f64; 3],
    pub skeleton: Skeleton,
    pub radius: Vec<NodeRadius>,
    pub height: f64,
    pub points: usize,
    pub flags: Vec<Flag>,
    pub stool: Option<Stool>,
    /// Altura (m) sobre el suelo a la que empieza el esqueleto: no es cero en un brote que se
    /// separa de una base común.
    pub root_offset: f64,
    /// Altura sobre el suelo a la que se toma el diámetro normal: 1,3 m salvo que la unión con otro
    /// tronco hinche la sección.
    pub dbh_at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Volumes {
    pub total: f64,
    pub stem: f64,
    pub branches: f64,
    /// Tronco y ramas con diámetro mayor o igual que el pedido.
    pub thick: f64,
    /// Parte del volumen que sale de radios medidos o alisados.
    pub measured_share: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub axis: u32,
    pub h0: f64,
    pub h1: f64,
    pub d0: f64,
    pub d1: f64,
    pub volume: f64,
}

/// Diámetro del tronco a una distancia `breast` de la base a lo largo del eje.
const BREAST: f64 = 1.3;

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn frustum(l: f64, r1: f64, r2: f64) -> f64 {
    PI * l / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

fn area(d: f64) -> f64 {
    PI * d * d / 4.0
}

impl TreeModel {
    /// Crea el modelo y fija los avisos que salen de sus propias medidas.
    pub fn new(
        id: u32,
        origin: [f64; 3],
        skeleton: Skeleton,
        radius: Vec<NodeRadius>,
        height: f64,
        points: usize,
    ) -> Self {
        let mut t = Self {
            id,
            origin,
            skeleton,
            radius,
            height,
            points,
            flags: Vec::new(),
            stool: None,
            root_offset: 0.0,
            dbh_at: BREAST,
        };
        t.assess();
        t
    }

    fn assess(&mut self) {
        self.flags.retain(|f| {
            !matches!(
                f,
                Flag::Estimated | Flag::NoMeasure | Flag::WideBase | Flag::Small
            )
        });
        if self.radius.iter().all(|r| r.r == 0.0) {
            self.flags.push(Flag::NoMeasure);
            return;
        }
        let (mut stem, mut guessed) = (0.0, 0.0);
        for (i, n) in self.skeleton.nodes.iter().enumerate().skip(1) {
            if n.axis != 1 {
                continue;
            }
            let par = n.parent as usize;
            let v = frustum(
                dist(n.p, self.skeleton.nodes[par].p),
                f64::from(self.radius[par].r),
                f64::from(self.radius[i].r),
            );
            stem += v;
            if matches!(
                self.radius[i].source,
                RadiusSource::Taper | RadiusSource::Inferred
            ) {
                guessed += v;
            }
        }
        if stem > 0.0 && guessed > 0.2 * stem {
            self.flags.push(Flag::Estimated);
        }
        match self.dbh() {
            Some((d, _)) => {
                if d < 0.07 {
                    self.flags.push(Flag::Small);
                }
                if self.diameter_at(0.3).is_some_and(|b| b > 1.5 * d) {
                    self.flags.push(Flag::WideBase);
                }
            }
            None => self.flags.push(Flag::Small),
        }
    }

    /// Nodos del tronco (eje 1) de la base a la cima.
    pub(crate) fn trunk(&self) -> Vec<usize> {
        let nodes = &self.skeleton.nodes;
        let mut t = vec![0usize];
        while let Some(next) = (t[t.len() - 1] + 1..nodes.len())
            .find(|&i| nodes[i].parent == t[t.len() - 1] as u32 && nodes[i].axis == 1)
        {
            t.push(next);
        }
        t
    }

    /// Diámetro del tronco con la distancia a la base a lo largo del eje, desde 0 hasta su largo.
    pub fn stem_profile(&self) -> Vec<(f64, f64)> {
        let t = self.trunk();
        let mut s = 0.0;
        let mut out = Vec::with_capacity(t.len());
        for (k, &i) in t.iter().enumerate() {
            if k > 0 {
                s += dist(self.skeleton.nodes[t[k - 1]].p, self.skeleton.nodes[i].p);
            }
            out.push((s, 2.0 * f64::from(self.radius[i].r)));
        }
        out
    }

    pub(crate) fn diameter_at(&self, s: f64) -> Option<f64> {
        let prof = self.stem_profile();
        let k = prof.partition_point(|q| q.0 < s);
        match k {
            0 => prof.first().filter(|q| q.0 >= s).map(|q| q.1),
            k if k >= prof.len() => None,
            k => {
                let (a, b) = (prof[k - 1], prof[k]);
                let f = (s - a.0) / (b.0 - a.0).max(1e-12);
                Some(a.1 + (b.1 - a.1) * f)
            }
        }
    }

    /// Mediana de los diámetros del perfil a menos de `half` metros de `s`: un solo anillo mal
    /// ajustado a esa altura no cambia la medida. Con menos de tres anillos cerca, el valor
    /// interpolado en `s`.
    fn diameter_near(&self, s: f64, half: f64) -> Option<f64> {
        let mut near: Vec<f64> = self
            .stem_profile()
            .iter()
            .filter(|q| (q.0 - s).abs() <= half && q.1 > 0.0)
            .map(|q| q.1)
            .collect();
        if near.len() < 3 {
            return self.diameter_at(s);
        }
        near.sort_by(f64::total_cmp);
        Some(near[near.len() / 2])
    }

    /// Diámetro normal, a 1,3 m a lo largo del eje (o donde `dbh_at` lo desplace), y la altura a la
    /// que se tomó. Un esqueleto que empieza por encima de esa altura se mide en su primer tramo
    /// limpio, 30 cm sobre la raíz.
    pub fn dbh(&self) -> Option<(f64, f64)> {
        let own = self.dbh_at - self.root_offset;
        let s = if self.root_offset > 0.0 {
            own.max(0.3)
        } else {
            own.max(0.0)
        };
        let d = self.diameter_near(s, 0.15).filter(|d| *d > 0.0)?;
        // una horquilla que arranca justo por debajo de 1,3 m estrecha la sección medida: el
        // forestal mide en el último tramo limpio de debajo, antes de que el tronco se parta
        let t = self.trunk();
        let mut arc = 0.0;
        let mut below = None;
        for (k, &i) in t.iter().enumerate() {
            if k > 0 {
                arc += dist(self.skeleton.nodes[t[k - 1]].p, self.skeleton.nodes[i].p);
            }
            if arc > s {
                break;
            }
            let r = &self.radius[i];
            if arc >= s - 0.5 && r.grade == Some(Grade::Good) && 2.0 * f64::from(r.r) > 1.15 * d {
                below = Some((2.0 * f64::from(r.r), arc));
            }
        }
        Some(below.map_or((d, self.root_offset + s), |(w, a)| (w, self.root_offset + a)))
    }

    pub fn volumes(&self, thick_d: f64) -> Volumes {
        let nodes = &self.skeleton.nodes;
        let (mut stem, mut branches, mut thick, mut measured) = (0.0, 0.0, 0.0, 0.0);
        for (i, n) in nodes.iter().enumerate() {
            if n.parent == NONE {
                continue;
            }
            let par = n.parent as usize;
            let v = frustum(
                dist(n.p, nodes[par].p),
                f64::from(self.radius[par].r),
                f64::from(self.radius[i].r),
            );
            if n.axis == 1 {
                stem += v;
            } else {
                branches += v;
            }
            if 2.0 * f64::from(self.radius[i].r) >= thick_d {
                thick += v;
            }
            if matches!(
                self.radius[i].source,
                RadiusSource::Measured | RadiusSource::Smoothed
            ) {
                measured += v;
            }
        }
        let total = stem + branches;
        Volumes {
            total,
            stem,
            branches,
            thick,
            measured_share: if total > 0.0 { measured / total } else { 0.0 },
        }
    }

    /// Trozas de `log_len` desde `base`, la última cortada donde el diámetro baja hasta `top_d`.
    pub fn logs(&self, base: f64, log_len: f64, top_d: f64) -> Vec<Log> {
        smalian(&self.stem_profile(), base, log_len, top_d)
    }
}

/// Diámetro a la altura `h` interpolado en `profile` (alturas ascendentes).
fn diam_at(profile: &[(f64, f64)], h: f64) -> Option<f64> {
    let (first, last) = (profile.first()?, profile.last()?);
    if h < first.0 - 1e-9 || h > last.0 + 1e-9 {
        return None;
    }
    let k = profile.partition_point(|q| q.0 < h);
    if k == 0 {
        return Some(first.1);
    }
    let (a, b) = (profile[k - 1], profile[k.min(profile.len() - 1)]);
    if (b.0 - a.0).abs() < 1e-12 {
        return Some(b.1);
    }
    Some(a.1 + (b.1 - a.1) * (h - a.0) / (b.0 - a.0))
}

/// Cubicación de Smalian: trozas de `log_len` desde `base`, de volumen `(A1 + A2) / 2 · L`, la última
/// cortada donde el diámetro baja hasta `top_d`. Por debajo de la sección más baja vale el
/// diámetro de esa sección.
pub fn smalian(profile: &[(f64, f64)], base: f64, log_len: f64, top_d: f64) -> Vec<Log> {
    let mut logs = Vec::new();
    let Some(&(h_end, _)) = profile.last() else {
        return logs;
    };
    let first = profile[0];
    let pf: Vec<(f64, f64)> = if first.0 > base {
        std::iter::once((base, first.1))
            .chain(profile.iter().copied())
            .collect()
    } else {
        profile.to_vec()
    };
    let Some(mut d) = diam_at(&pf, base) else {
        return logs;
    };
    if d < top_d {
        return logs;
    }
    let mut h = base;
    loop {
        let hn = (h + log_len).min(h_end);
        let dn = diam_at(&pf, hn).unwrap_or(d);
        if dn >= top_d {
            let l = hn - h;
            if l > 1e-9 {
                logs.push(Log {
                    axis: 1,
                    h0: h,
                    h1: hn,
                    d0: d,
                    d1: dn,
                    volume: (area(d) + area(dn)) / 2.0 * l,
                });
            }
            if hn >= h_end - 1e-9 {
                break;
            }
            (h, d) = (hn, dn);
            continue;
        }
        // el diámetro llega al de punta dentro de esta troza: se busca dónde
        let mut cut = hn;
        let mut prev = (h, d);
        for &(ph, pd) in pf.iter().filter(|q| q.0 > h) {
            if pd < top_d {
                cut = prev.0 + (prev.1 - top_d) / (prev.1 - pd).max(1e-12) * (ph - prev.0);
                break;
            }
            prev = (ph, pd);
        }
        let l = cut - h;
        if l > 1e-9 {
            logs.push(Log {
                axis: 1,
                h0: h,
                h1: cut,
                d0: d,
                d1: top_d,
                volume: (area(d) + area(top_d)) / 2.0 * l,
            });
        }
        break;
    }
    logs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tls::skeleton::Node;

    fn straight(r_of: impl Fn(f64) -> f64, h: f64, step: f64) -> TreeModel {
        let n = (h / step) as usize + 1;
        let nodes: Vec<Node> = (0..n)
            .map(|i| Node {
                p: [0.0, 0.0, i as f64 * step],
                parent: if i == 0 { NONE } else { i as u32 - 1 },
                axis: 1,
                order: 1,
                bridged: false,
            })
            .collect();
        let radius = (0..n)
            .map(|i| NodeRadius {
                r: r_of(i as f64 * step) as f32,
                source: RadiusSource::Measured,
                grade: None,
            })
            .collect();
        TreeModel::new(1, [0.0; 3], Skeleton { nodes }, radius, h, 1000)
    }

    #[test]
    fn a_cone_has_its_analytic_volume() {
        let t = straight(|z| 0.2 * (1.0 - z / 20.0) + 0.001, 20.0, 0.1);
        let v = t.volumes(0.07);
        let r0: f64 = 0.201;
        let exact = PI * 20.0 / 3.0 * (r0 * r0 + r0 * 0.001 + 0.001 * 0.001);
        assert!(
            ((v.stem - exact) / exact).abs() < 1e-3,
            "{} {exact}",
            v.stem
        );
        assert_eq!(v.branches, 0.0);
        assert!((v.total - (v.stem + v.branches)).abs() < 1e-12);
        assert!(v.thick <= v.total);
        assert!((v.measured_share - 1.0).abs() < 1e-12);
    }

    #[test]
    fn the_breast_diameter_is_taken_along_the_axis() {
        let t = straight(|_| 0.15, 10.0, 0.1);
        let (d, h) = t.dbh().unwrap_or((0.0, 0.0));
        assert!((d - 0.30).abs() < 1e-6 && (h - 1.3).abs() < 1e-12);
    }

    #[test]
    fn the_logs_add_up_to_the_stem_up_to_the_thin_top() {
        let t = straight(|z| 0.2 * (1.0 - z / 20.0), 20.0, 0.1);
        let logs = t.logs(0.0, 0.5, 0.07);
        let sum: f64 = logs.iter().map(|l| l.volume).sum();
        let top = logs.last().map_or(0.0, |l| l.h1);
        let (r0, r1) = (0.2, 0.2 * (1.0 - top / 20.0));
        let exact = frustum(top, r0, r1);
        assert!(((sum - exact) / exact).abs() < 0.02, "{sum} {exact}");
    }

    #[test]
    fn a_tree_without_radii_is_flagged() {
        let t = straight(|_| 0.0, 5.0, 0.1);
        assert!(t.flags.contains(&Flag::NoMeasure));
        assert_eq!(t.volumes(0.07).total, 0.0);
    }

    #[test]
    fn a_wide_base_is_flagged() {
        let t = straight(|z| if z < 0.5 { 0.30 } else { 0.15 }, 10.0, 0.1);
        assert!(t.flags.contains(&Flag::WideBase));
    }

    #[test]
    fn smalian_is_exact_for_a_cylinder() {
        let prof: Vec<(f64, f64)> = (0..=40).map(|k| (f64::from(k) * 0.25, 0.3)).collect();
        let logs = smalian(&prof, 0.1, 0.5, 0.07);
        let sum: f64 = logs.iter().map(|l| l.volume).sum();
        assert!((sum - area(0.3) * 9.9).abs() < 1e-9);
        assert_eq!(logs.len(), 20);
    }

    #[test]
    fn smalian_cuts_a_cone_at_the_top_diameter() {
        let prof: Vec<(f64, f64)> = (0..=76)
            .map(|k| {
                (
                    f64::from(k) * 0.25,
                    0.4 * (1.0 - f64::from(k) * 0.25 / 20.0),
                )
            })
            .collect();
        let logs = smalian(&prof, 0.1, 0.5, 0.07);
        let top = logs.last().map_or(0.0, |l| l.h1);
        assert!((top - 16.5).abs() < 0.01, "{top}");
        let sum: f64 = logs.iter().map(|l| l.volume).sum();
        let (d0, d1) = (0.4 * (1.0 - 0.1 / 20.0), 0.07);
        let exact = PI * 16.4 / 12.0 * (d0 * d0 + d0 * d1 + d1 * d1);
        assert!((sum - exact).abs() / exact < 0.01);
        assert!(logs.last().is_some_and(|l| (l.d1 - 0.07).abs() < 1e-9));
    }
}

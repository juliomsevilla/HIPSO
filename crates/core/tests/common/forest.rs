//! Bosque sintético para probar la medición de árboles: troncos cónicos con ramas y hojas de
//! volumen conocido, escaneados con ruido, huecos y arcos visibles a elección. Es la única verdad
//! exacta de las pruebas; el volumen se integra numéricamente, sin usar nada de HIPSO.
#![allow(dead_code)]

use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug)]
pub struct SynthTree {
    pub base: [f64; 3],
    pub dbh: f64,
    pub height: f64,
    pub lean_deg: f64,
    /// Rumbo de la inclinación, en grados desde +x.
    pub lean_azimuth: f64,
    /// Razón entre el eje corto y el largo de la sección (1: círculo).
    pub ellipse: f64,
    pub branches: usize,
    pub leaves: usize,
    /// Altura desde la que existe el tronco (el pie de un brote de bifurcación no empieza en el suelo).
    pub from: f64,
    /// Altura hasta la que existe el tronco: menos que `height` si se corta ahí (un tronco que se
    /// bifurca sin afinarse hasta una punta).
    pub to: f64,
}

impl SynthTree {
    pub fn new(x: f64, y: f64, dbh: f64, height: f64) -> Self {
        Self {
            base: [x, y, 0.0],
            dbh,
            height,
            lean_deg: 0.0,
            lean_azimuth: 0.0,
            ellipse: 1.0,
            branches: 0,
            leaves: 0,
            from: 0.0,
            to: height,
        }
    }
    pub fn lean(mut self, deg: f64, azimuth: f64) -> Self {
        (self.lean_deg, self.lean_azimuth) = (deg, azimuth);
        self
    }
    pub fn oval(mut self, ratio: f64) -> Self {
        self.ellipse = ratio;
        self
    }
    pub fn crown(mut self, branches: usize, leaves: usize) -> Self {
        (self.branches, self.leaves) = (branches, leaves);
        self
    }

    /// Diámetro (m) a la altura `h`: cono de exponente 0,7 que vale `dbh` a 1,3 m y cero en la punta.
    pub fn diameter(&self, h: f64) -> f64 {
        if h >= self.height {
            return 0.0;
        }
        self.dbh * ((self.height - h) / (self.height - 1.3)).powf(0.7)
    }

    fn tilt(&self) -> f64 {
        self.lean_deg.to_radians()
    }

    /// Centro del eje (x, y) a la altura `h`.
    pub fn axis_at(&self, h: f64) -> [f64; 2] {
        let (t, a) = (self.tilt().tan(), self.lean_azimuth.to_radians());
        [
            self.base[0] + t * h * a.cos(),
            self.base[1] + t * h * a.sin(),
        ]
    }

    /// Volumen del tronco por integración: el área perpendicular al eje por el largo del eje.
    pub fn stem_volume(&self) -> f64 {
        let n = 4000;
        let (h0, h1) = (self.from, self.to);
        let dh = (h1 - h0) / n as f64;
        let k = self.ellipse / self.tilt().cos();
        (0..n)
            .map(|i| PI * (self.diameter(h0 + (i as f64 + 0.5) * dh) / 2.0).powi(2) * k * dh)
            .sum()
    }
}

#[derive(Clone, Debug)]
pub struct SynthTruth {
    pub dbh: f64,
    pub height: f64,
    pub stem_volume: f64,
    pub branch_volume: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct SynthPoint {
    pub xyz: [f64; 3],
    /// Índice del árbol (desde 1); 0 es suelo.
    pub tree: u32,
    pub wood: bool,
}

#[derive(Clone, Debug)]
pub struct ScanParams {
    pub spacing: f64,
    pub noise: f64,
    /// Arco visible del tronco, en grados, mirado desde el sur (-y); 360: todo.
    pub arc_deg: f64,
    /// Tramos de altura sin puntos de tronco.
    pub gaps: Vec<(f64, f64)>,
    pub seed: u64,
    /// Pendiente del terreno en x (m por m); 0 usa un suave relieve ondulado.
    pub slope: f64,
    /// Fracción de puntos de ruido bajo el suelo, a 1-3 m de profundidad.
    pub low_noise: f64,
    /// Lado del cuadrado de suelo, en m, alrededor del origen.
    pub extent: f64,
}

impl Default for ScanParams {
    fn default() -> Self {
        Self {
            spacing: 0.012,
            noise: 0.005,
            arc_deg: 360.0,
            gaps: vec![],
            seed: 1,
            slope: 0.0,
            low_noise: 0.0,
            extent: 30.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SynthScene {
    pub points: Vec<SynthPoint>,
    pub truth: Vec<SynthTruth>,
    pub trees: Vec<SynthTree>,
    /// Volumen del tronco de cada grupo de troncos unidos, sin contar dos veces la base común.
    pub unions: Vec<(Vec<usize>, f64)>,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        (-2.0 * self.next().max(1e-12).ln()).sqrt() * (TAU * self.next()).cos()
    }
}

pub fn ground_z(x: f64, y: f64, slope: f64) -> f64 {
    if slope != 0.0 {
        slope * x
    } else {
        0.4 * (x / 15.0).sin() + 0.3 * (y / 11.0).cos()
    }
}

/// Dentro de la sección horizontal de `t` a la altura `h` (aproximación válida con poca inclinación).
fn inside(t: &SynthTree, x: f64, y: f64, h: f64) -> bool {
    if h < t.from || h > t.to {
        return false;
    }
    let c = t.axis_at(h);
    let r = t.diameter(h) / 2.0;
    let (dx, dy) = (x - c[0], y - c[1]);
    (dx * dx + dy * dy).sqrt() < r * 0.97
}

pub fn scene(trees: &[SynthTree], scan: &ScanParams) -> SynthScene {
    let mut rng = Rng(scan
        .seed
        .wrapping_mul(2862933555777941757)
        .wrapping_add(3037000493));
    let mut points = Vec::new();
    let mut truth = Vec::new();
    // suelo
    let g = 0.12;
    let n = (scan.extent / g) as i32;
    for i in -n / 2..n / 2 {
        for j in -n / 2..n / 2 {
            let (x, y) = ((i as f64 + rng.next()) * g, (j as f64 + rng.next()) * g);
            let z = ground_z(x, y, scan.slope);
            points.push(SynthPoint {
                xyz: [x, y, z + rng.gauss() * scan.noise],
                tree: 0,
                wood: false,
            });
        }
    }
    let ground_n = points.len();
    for _ in 0..(ground_n as f64 * scan.low_noise) as usize {
        let (x, y) = (
            (rng.next() - 0.5) * scan.extent,
            (rng.next() - 0.5) * scan.extent,
        );
        points.push(SynthPoint {
            xyz: [x, y, ground_z(x, y, scan.slope) - 1.0 - 2.0 * rng.next()],
            tree: 0,
            wood: false,
        });
    }
    for (ti, t) in trees.iter().enumerate() {
        let id = ti as u32 + 1;
        let gz = |x: f64, y: f64| ground_z(x, y, scan.slope);
        let cos_t = t.tilt().cos();
        let lean = t.lean_azimuth.to_radians();
        // eje del tronco (unitario) y marco perpendicular
        let ax = [
            t.tilt().sin() * lean.cos(),
            t.tilt().sin() * lean.sin(),
            cos_t,
        ];
        let u = [-lean.sin(), lean.cos(), 0.0];
        let v = [
            ax[1] * u[2] - ax[2] * u[1],
            ax[2] * u[0] - ax[0] * u[2],
            ax[0] * u[1] - ax[1] * u[0],
        ];
        let s_len = (t.to - t.from) / cos_t;
        let steps = (s_len / scan.spacing) as usize;
        for k in 0..=steps {
            let h = t.from + k as f64 * scan.spacing * cos_t;
            if scan.gaps.iter().any(|g| h >= g.0 && h <= g.1) {
                continue;
            }
            let r = t.diameter(h) / 2.0;
            if r <= 0.0 {
                continue;
            }
            let c = t.axis_at(h);
            let around = ((TAU * r / scan.spacing) as usize).max(10);
            let phase = if k % 2 == 0 { 0.0 } else { 0.5 };
            for a in 0..around {
                let phi = (a as f64 + phase) * TAU / around as f64;
                // visible desde el sur: el ángulo 270° mira a -y
                let from_south = ((phi.to_degrees() - 270.0 + 540.0) % 360.0) - 180.0;
                if from_south.abs() > scan.arc_deg / 2.0 {
                    continue;
                }
                let (cp, sp) = (phi.cos() * r, phi.sin() * r * t.ellipse);
                let mut p = [
                    c[0] + cp * u[0] + sp * v[0],
                    c[1] + cp * u[1] + sp * v[1],
                    t.base[2] + h + (cp * u[2] + sp * v[2]),
                ];
                // el tronco unido a otro no deja ver la parte de su superficie que queda dentro
                if trees
                    .iter()
                    .enumerate()
                    .any(|(oj, o)| oj != ti && inside(o, p[0], p[1], p[2]))
                {
                    continue;
                }
                for q in &mut p {
                    *q += rng.gauss() * scan.noise;
                }
                p[2] += gz(c[0], c[1]);
                points.push(SynthPoint {
                    xyz: p,
                    tree: id,
                    wood: true,
                });
            }
        }
        // ramas: conos rectos que salen del tronco entre el 40 y el 90 % de su altura
        let mut branch_volume = 0.0;
        for b in 0..t.branches {
            let f = 0.4 + 0.5 * (b as f64 + 0.5) / t.branches as f64;
            let h = t.height * f;
            let az = TAU * (b as f64 * 0.618_033_988_75);
            let elev = (50.0f64 + 10.0 * ((b % 3) as f64)).to_radians();
            let len = 0.22 * t.height * (1.0 - f + 0.3);
            let r0 = 0.22 * t.diameter(h) / 2.0;
            branch_volume += PI * r0 * r0 * len / 3.0;
            let c = t.axis_at(h);
            let dir = [elev.sin() * az.cos(), elev.sin() * az.sin(), elev.cos()];
            let bu = [-az.sin(), az.cos(), 0.0];
            let bv = [
                dir[1] * bu[2] - dir[2] * bu[1],
                dir[2] * bu[0] - dir[0] * bu[2],
                dir[0] * bu[1] - dir[1] * bu[0],
            ];
            let m = (len / scan.spacing) as usize;
            for k in 0..=m {
                let s = k as f64 * scan.spacing;
                let r = r0 * (1.0 - s / len);
                if r < 0.004 {
                    break;
                }
                let around = ((TAU * r / scan.spacing) as usize).max(6);
                for a in 0..around {
                    let phi = a as f64 * TAU / around as f64;
                    let mut p = [0.0; 3];
                    for i in 0..3 {
                        p[i] = dir[i] * s + r * (phi.cos() * bu[i] + phi.sin() * bv[i]);
                    }
                    p = [
                        c[0] + p[0] + rng.gauss() * scan.noise,
                        c[1] + p[1] + rng.gauss() * scan.noise,
                        t.base[2] + h + p[2] + gz(c[0], c[1]) + rng.gauss() * scan.noise,
                    ];
                    points.push(SynthPoint {
                        xyz: p,
                        tree: id,
                        wood: true,
                    });
                }
            }
            // hojas: discos de 4 cm al final de la rama
            for _ in 0..t.leaves / t.branches.max(1) {
                let (a, rr) = (TAU * rng.next(), 0.04 * rng.next().sqrt());
                let tip = [
                    c[0] + dir[0] * len,
                    c[1] + dir[1] * len,
                    t.base[2] + h + dir[2] * len + gz(c[0], c[1]),
                ];
                points.push(SynthPoint {
                    xyz: [
                        tip[0] + rr * a.cos(),
                        tip[1] + rr * a.sin(),
                        tip[2] + rng.gauss() * 0.02,
                    ],
                    tree: id,
                    wood: false,
                });
            }
        }
        truth.push(SynthTruth {
            dbh: t.diameter(1.3),
            height: t.height,
            stem_volume: t.stem_volume(),
            branch_volume,
        });
    }
    let unions = union_groups(trees);
    SynthScene {
        points,
        truth,
        trees: trees.to_vec(),
        unions,
    }
}

/// Grupos de troncos cuyas bases están a menos de 0,6 m y su volumen unido: la sección de cada
/// altura es la unión de las suyas, rasterizada a 1 cm, de modo que la base común se cuenta una vez.
fn union_groups(trees: &[SynthTree]) -> Vec<(Vec<usize>, f64)> {
    let mut group: Vec<usize> = (0..trees.len()).collect();
    for i in 0..trees.len() {
        for j in 0..i {
            let d =
                (trees[i].base[0] - trees[j].base[0]).hypot(trees[i].base[1] - trees[j].base[1]);
            if d < 0.6 {
                let (a, b) = (group[i], group[j]);
                for g in &mut group {
                    if *g == a {
                        *g = b;
                    }
                }
            }
        }
    }
    let mut ids: Vec<usize> = group.clone();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .filter_map(|g| {
            let m: Vec<usize> = (0..trees.len()).filter(|&i| group[i] == g).collect();
            if m.len() < 2 {
                return None;
            }
            let top = m.iter().map(|&i| trees[i].height).fold(0.0, f64::max);
            let (cell, dh) = (0.01, 0.05);
            let mut vol = 0.0;
            let mut h = dh / 2.0;
            while h < top {
                let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for &i in &m {
                    let c = trees[i].axis_at(h);
                    let r = trees[i].diameter(h) / 2.0;
                    (x0, x1, y0, y1) = (
                        x0.min(c[0] - r),
                        x1.max(c[0] + r),
                        y0.min(c[1] - r),
                        y1.max(c[1] + r),
                    );
                }
                let mut cells = 0u32;
                let mut x = x0;
                while x < x1 {
                    let mut y = y0;
                    while y < y1 {
                        if m.iter().any(|&i| {
                            let t = &trees[i];
                            let c = t.axis_at(h);
                            h <= t.height
                                && h >= t.from
                                && (x - c[0]).hypot((y - c[1]) / t.ellipse) < t.diameter(h) / 2.0
                        }) {
                            cells += 1;
                        }
                        y += cell;
                    }
                    x += cell;
                }
                vol += cells as f64 * cell * cell * dh;
                h += dh;
            }
            Some((m, vol))
        })
        .collect()
}

pub fn grid_trees(
    n: usize,
    spacing: f64,
    make: impl Fn(usize, f64, f64) -> SynthTree,
) -> Vec<SynthTree> {
    let side = (n as f64).sqrt().ceil() as usize;
    (0..n)
        .map(|i| {
            let (c, r) = (
                (i % side) as f64 - (side as f64 - 1.0) / 2.0,
                (i / side) as f64 - (side as f64 - 1.0) / 2.0,
            );
            make(i, c * spacing, r * spacing)
        })
        .collect()
}

/// Diámetros de 10 a 60 cm en nueve árboles separados 5 m.
fn nine(f: impl Fn(SynthTree) -> SynthTree) -> Vec<SynthTree> {
    grid_trees(9, 5.0, |i, x, y| {
        f(SynthTree::new(x, y, 0.10 + 0.0625 * i as f64, 14.0 + i as f64).crown(5, 400))
    })
}

pub fn clean() -> SynthScene {
    scene(&nine(|t| t), &ScanParams::default())
}
pub fn leaning() -> SynthScene {
    scene(&nine(|t| t.lean(25.0, 30.0)), &ScanParams::default())
}
pub fn oval() -> SynthScene {
    scene(&nine(|t| t.oval(0.75)), &ScanParams::default())
}
pub fn gappy() -> SynthScene {
    scene(
        &nine(|t| t),
        &ScanParams {
            gaps: vec![(3.0, 6.0), (9.0, 11.0)],
            ..ScanParams::default()
        },
    )
}
pub fn one_sided() -> SynthScene {
    scene(
        &nine(|t| t),
        &ScanParams {
            arc_deg: 160.0,
            ..ScanParams::default()
        },
    )
}
pub fn slope() -> SynthScene {
    scene(
        &nine(|t| t),
        &ScanParams {
            slope: 0.4,
            ..ScanParams::default()
        },
    )
}
pub fn low_noise() -> SynthScene {
    scene(
        &nine(|t| t),
        &ScanParams {
            low_noise: 0.001,
            ..ScanParams::default()
        },
    )
}
pub fn touching() -> SynthScene {
    scene(
        &[
            SynthTree::new(0.0, 0.0, 0.30, 16.0),
            SynthTree::new(0.32, 0.0, 0.30, 16.0),
        ],
        &ScanParams::default(),
    )
}
/// Copas que se solapan un 30 %: nueve árboles con ramas largas a 3,5 m.
pub fn crowns() -> SynthScene {
    scene(
        &grid_trees(9, 3.5, |i, x, y| {
            SynthTree::new(x, y, 0.25 + 0.01 * i as f64, 15.0).crown(10, 600)
        }),
        &ScanParams::default(),
    )
}
/// Cepa de cuatro brotes de 8 a 15 cm, separados desde el suelo.
pub fn coppice() -> SynthScene {
    let d = [0.15, 0.12, 0.10, 0.08];
    let t: Vec<SynthTree> = (0..4)
        .map(|i| {
            let a = TAU * i as f64 / 4.0 + 0.3;
            SynthTree::new(0.28 * a.cos(), 0.28 * a.sin(), d[i], 13.0).lean(6.0, a.to_degrees())
        })
        .collect();
    scene(&t, &ScanParams::default())
}
/// Dos troncos que se separan hacia 0,6 m desde un pie común.
pub fn fork_low() -> SynthScene {
    scene(
        &[
            SynthTree::new(0.0, 0.0, 0.28, 16.0).lean(12.0, 0.0),
            SynthTree::new(0.0, 0.0, 0.30, 16.0).lean(12.0, 180.0),
        ],
        &ScanParams::default(),
    )
}
/// Dos troncos que se separan hacia 1,25 m.
pub fn fork_breast() -> SynthScene {
    // a 5,7° los ejes se separan 2 · 1,25 · tan 5,7° = 25 cm, el diámetro, a 1,25 m
    let mut b = SynthTree::new(0.0, 0.0, 0.25, 16.0).lean(5.7, 0.0);
    let mut c = SynthTree::new(0.0, 0.0, 0.25, 16.0).lean(5.7, 180.0);
    (b.base, c.base) = ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
    scene(&[b, c], &ScanParams::default())
}
/// Un tronco de 35 cm que se bifurca a 3 m en dos ramas de 20 cm.
pub fn fork_high() -> SynthScene {
    let mut a = SynthTree::new(0.0, 0.0, 0.35, 15.0);
    let mut b = SynthTree::new(0.0, 0.0, 0.20, 15.0).lean(12.0, 0.0);
    let mut c = SynthTree::new(0.0, 0.0, 0.20, 15.0).lean(12.0, 180.0);
    // los troncos se solapan 30 cm en la horquilla para que su superficie sea continua
    a.to = 3.2;
    (b.from, c.from) = (2.9, 2.9);
    let at = a.axis_at(3.0);
    (b.base, c.base) = (
        [at[0] - 3.0 * 12f64.to_radians().tan(), at[1], 0.0],
        [at[0] + 3.0 * 12f64.to_radians().tan(), at[1], 0.0],
    );
    scene(&[a, b, c], &ScanParams::default())
}
/// Un tronco de 34 cm con un brote de 11 cm pegado hasta 1 m.
pub fn big_and_small() -> SynthScene {
    let mut s = SynthTree::new(0.21, 0.0, 0.11, 1.0 + 1.3);
    s.height = 12.0;
    scene(
        &[SynthTree::new(0.0, 0.0, 0.34, 18.0), s.lean(8.0, 0.0)],
        &ScanParams::default(),
    )
}
/// `fork_low` con matorral denso hasta 1 m que oculta la unión.
pub fn hidden_base() -> SynthScene {
    let mut s = fork_low();
    let mut rng = Rng(77);
    for _ in 0..60_000 {
        let (a, r, h) = (TAU * rng.next(), 0.7 * rng.next().sqrt(), rng.next());
        let x = r * a.cos();
        let y = r * a.sin();
        s.points.push(SynthPoint {
            xyz: [x, y, ground_z(x, y, 0.0) + h],
            tree: 0,
            wood: false,
        });
    }
    s
}

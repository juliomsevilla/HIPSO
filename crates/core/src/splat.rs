//! Escenas de Gaussian Splatting (3DGS): lectura de los formatos habituales y ordenación por
//! profundidad para dibujarlas desde atrás hacia delante.
//!
//! Una escena es un conjunto de gaussianas 3D con posición, covarianza (escala y giro), color y
//! opacidad (Kerbl et al., 2023, *3D Gaussian Splatting for Real-Time Radiance Field Rendering*,
//! ACM Transactions on Graphics 42(4)). Aquí se guarda solo el color de grado 0 de los armónicos
//! esféricos, que es el color medio que se ve sin reflejos dependientes de la vista.
//!
//! Para que el dibujo no tenga que repetir cuentas por fotograma, la covarianza 3D (R·S·Sᵀ·Rᵀ) se
//! calcula una vez al leer. Las posiciones van en `f32` relativas a un origen `f64`, como en el
//! resto del programa, para que las coordenadas de mapa no pierdan precisión.
//!
//! Formatos: PLY de 3DGS (binario, el que escriben los programas de entrenamiento) y `.splat`
//! (32 bytes por gaussiana).

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use rayon::prelude::*;

use crate::ply::{self, Format};
use crate::{Error, Result, check_cancel};

/// Una gaussiana lista para dibujar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splat {
    /// Posición respecto al origen de la escena.
    pub pos: [f32; 3],
    /// Covarianza 3D: xx, xy, xz, yy, yz, zz.
    pub cov: [f32; 6],
    /// Color y opacidad, de 0 a 255 (R, G, B, A).
    pub rgba: [u8; 4],
}

/// Una escena de gaussianas.
#[derive(Clone, Debug, Default)]
pub struct SplatCloud {
    /// Origen en coordenadas del archivo: la posición real de una gaussiana es `origin + pos`.
    pub origin: [f64; 3],
    pub splats: Vec<Splat>,
    /// Caja de la escena (mínimo y máximo) respecto al origen.
    pub bounds: [[f32; 3]; 2],
    /// Centro y radio de lo que se ve, respecto al origen: la mediana de las posiciones y un
    /// percentil de su distancia a ella. Las escenas entrenadas llevan gaussianas sueltas muy
    /// lejos, que harían que la caja entera encuadrase un vacío.
    pub centre: [f32; 3],
    pub radius: f32,
}

/// Palabras de 32 bits por gaussiana en la GPU: posición (3), covarianza (6) y color (1).
pub const WORDS: usize = 10;

impl SplatCloud {
    pub fn len(&self) -> usize {
        self.splats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.splats.is_empty()
    }

    /// Las gaussianas como bytes para un búfer de la GPU, con [`WORDS`] palabras de 4 bytes cada una.
    pub fn gpu_bytes(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.splats.len() * WORDS * 4];
        out.par_chunks_mut(WORDS * 4)
            .zip(self.splats.par_iter())
            .with_min_len(4096)
            .for_each(|(dst, s)| {
                let words = [
                    s.pos[0].to_bits(),
                    s.pos[1].to_bits(),
                    s.pos[2].to_bits(),
                    s.cov[0].to_bits(),
                    s.cov[1].to_bits(),
                    s.cov[2].to_bits(),
                    s.cov[3].to_bits(),
                    s.cov[4].to_bits(),
                    s.cov[5].to_bits(),
                    u32::from_le_bytes(s.rgba),
                ];
                for (k, w) in words.iter().enumerate() {
                    dst[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
                }
            });
        out
    }

    /// Los índices de las gaussianas de la más lejana a la más cercana según la proyección de su
    /// posición sobre `forward`, el eje de mirada de la cámara. Solo cuenta la dirección: la
    /// posición de la cámara suma lo mismo a todas las profundidades. Es una ordenación por cubos
    /// de 16 bits sobre una profundidad comprimida alrededor del centro de la escena. El orden entre
    /// dos gaussianas casi a la misma distancia puede variar, y a ese nivel no se ve.
    pub fn depth_order(&self, forward: [f32; 3], out: &mut Vec<u32>) {
        let n = self.splats.len();
        out.clear();
        if n == 0 {
            return;
        }
        let c = self.centre;
        let depth = |s: &Splat| {
            (s.pos[0] - c[0]) * forward[0]
                + (s.pos[1] - c[1]) * forward[1]
                + (s.pos[2] - c[2]) * forward[2]
        };
        // Cada profundidad, en radios de la escena, pasa por x / (1 + |x|), que es creciente y
        // acotada: lo cercano al centro conserva toda la resolución de los 16 bits y lo lejano
        // (el cielo y el fondo de las escenas al aire libre, que están a cientos de radios) se
        // reparte en cubos propios en lugar de amontonarse en el extremo, donde su orden entre sí
        // quedaría al azar y las gaussianas enormes se mezclarían mal.
        let inv_r = 1.0 / self.radius.max(1e-6);
        let keys: Vec<u16> = self
            .splats
            .par_iter()
            .map(|s| {
                let x = depth(s) * inv_r;
                let u = x / (1.0 + x.abs());
                // de más lejos (clave 0) a más cercano (clave 65535)
                (65535.0 * (0.5 - 0.5 * u)).clamp(0.0, 65535.0) as u16
            })
            .collect();
        let mut start = vec![0u32; 65537];
        for &k in &keys {
            start[k as usize + 1] += 1;
        }
        for i in 1..start.len() {
            start[i] += start[i - 1];
        }
        out.resize(n, 0);
        for (i, &k) in keys.iter().enumerate() {
            let at = &mut start[k as usize];
            out[*at as usize] = i as u32;
            *at += 1;
        }
    }
}

/// Mediana de un conjunto de valores (se reordena).
fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    v.select_nth_unstable_by(mid, f32::total_cmp);
    v[mid]
}

/// Centro y radio de lo que se ve, con una muestra de hasta 200 000 gaussianas.
fn robust_view(splats: &[Splat]) -> ([f32; 3], f32) {
    let step = (splats.len() / 200_000).max(1);
    let sample: Vec<[f32; 3]> = splats.iter().step_by(step).map(|s| s.pos).collect();
    let mut centre = [0.0f32; 3];
    for (k, c) in centre.iter_mut().enumerate() {
        let mut v: Vec<f32> = sample.iter().map(|p| p[k]).collect();
        *c = median(&mut v);
    }
    let mut d: Vec<f32> = sample
        .iter()
        .map(|p| {
            ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2) + (p[2] - centre[2]).powi(2))
                .sqrt()
        })
        .collect();
    d.sort_unstable_by(f32::total_cmp);
    let r = d.get(d.len() * 8 / 10).copied().unwrap_or(0.0) * 1.5;
    (centre, r.max(1e-3))
}

/// Construye la covarianza 3D a partir de la escala (ya exponenciada) y el cuaternión (w, x, y, z).
pub fn covariance(scale: [f32; 3], q: [f32; 4]) -> [f32; 6] {
    let norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    let (w, x, y, z) = if norm > 1e-12 {
        (q[0] / norm, q[1] / norm, q[2] / norm, q[3] / norm)
    } else {
        (1.0, 0.0, 0.0, 0.0)
    };
    // matriz de giro por filas
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    // M = R·S (cada columna de R por su escala); Σ = M·Mᵀ
    let m = |i: usize, j: usize| r[i][j] * scale[j];
    let s = |i: usize, j: usize| (0..3).map(|k| m(i, k) * m(j, k)).sum::<f32>();
    [s(0, 0), s(0, 1), s(0, 2), s(1, 1), s(1, 2), s(2, 2)]
}

const SH_C0: f32 = 0.282_094_8;

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn byte(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn finish(origin: [f64; 3], splats: Vec<Splat>) -> Result<SplatCloud> {
    if splats.is_empty() {
        return Err(Error::Format(
            "no hay gaussianas válidas en el archivo".into(),
        ));
    }
    let (lo, hi) = splats.par_iter().map(|s| (s.pos, s.pos)).reduce(
        || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |a, b| {
            (
                [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
            )
        },
    );
    let (centre, radius) = robust_view(&splats);
    Ok(SplatCloud {
        origin,
        splats,
        bounds: [lo, hi],
        centre,
        radius,
    })
}

/// Si un archivo PLY es una escena de gaussianas (y no una nube de puntos): tiene sus propiedades
/// de escala, giro y opacidad.
pub fn is_splat_ply(path: &Path) -> bool {
    let Ok(f) = File::open(path) else {
        return false;
    };
    let Ok(h) = ply::read_header(&mut BufReader::new(f)) else {
        return false;
    };
    let has = |n: &str| h.props.iter().any(|p| p.name == n);
    has("scale_0") && has("rot_0") && has("opacity") && has("f_dc_0")
}

/// Lee una escena: PLY de 3DGS o `.splat`, según la extensión.
pub fn read(path: &Path) -> Result<SplatCloud> {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .as_deref()
    {
        Some("splat") => read_splat(path),
        _ => read_ply(path),
    }
}

/// Un registro leído: posición en `f64`, covarianza y color.
type Raw = (f64, f64, f64, [f32; 6], [u8; 4]);

fn read_ply(path: &Path) -> Result<SplatCloud> {
    let mut r = BufReader::with_capacity(1 << 20, File::open(path)?);
    let h = ply::read_header(&mut r)?;
    let big = match h.format {
        Format::Little => false,
        Format::Big => true,
        Format::Ascii => {
            return Err(Error::Unsupported(
                "PLY de gaussianas: solo se admite el formato binario".into(),
            ));
        }
    };
    let col = |n: &str| {
        h.props
            .iter()
            .position(|p| p.name == n)
            .ok_or_else(|| ply::bad(&format!("la escena no tiene la propiedad «{n}»")))
    };
    let (cx, cy, cz) = (col("x")?, col("y")?, col("z")?);
    let dc = [col("f_dc_0")?, col("f_dc_1")?, col("f_dc_2")?];
    let op = col("opacity")?;
    let sc = [col("scale_0")?, col("scale_1")?, col("scale_2")?];
    let rot = [col("rot_0")?, col("rot_1")?, col("rot_2")?, col("rot_3")?];

    let per = ((1usize << 22) / h.stride.max(1)).max(1);
    let mut buf = vec![0u8; per * h.stride];
    let mut left = h.vertices;
    let mut raw: Vec<Raw> = Vec::new();
    while left > 0 {
        check_cancel()?;
        let n = left.min(per as u64) as usize;
        r.read_exact(&mut buf[..n * h.stride])
            .map_err(|_| ply::bad("el archivo termina antes de las gaussianas que anuncia"))?;
        let batch: Vec<_> = buf[..n * h.stride]
            .par_chunks_exact(h.stride)
            .filter_map(|rec| {
                let val = |k: usize| h.props[k].kind.read(&rec[h.props[k].offset..], big) as f32;
                let (x, y, z) = (
                    h.props[cx].kind.read(&rec[h.props[cx].offset..], big),
                    h.props[cy].kind.read(&rec[h.props[cy].offset..], big),
                    h.props[cz].kind.read(&rec[h.props[cz].offset..], big),
                );
                let scale = [val(sc[0]).exp(), val(sc[1]).exp(), val(sc[2]).exp()];
                let q = [val(rot[0]), val(rot[1]), val(rot[2]), val(rot[3])];
                let cov = covariance(scale, q);
                let a = sigmoid(val(op));
                let rgba = [
                    byte(0.5 + SH_C0 * val(dc[0])),
                    byte(0.5 + SH_C0 * val(dc[1])),
                    byte(0.5 + SH_C0 * val(dc[2])),
                    byte(a),
                ];
                let finite = x.is_finite()
                    && y.is_finite()
                    && z.is_finite()
                    && cov.iter().all(|c| c.is_finite())
                    && a.is_finite();
                finite.then_some((x, y, z, cov, rgba))
            })
            .collect();
        raw.extend(batch);
        left -= n as u64;
    }
    from_raw(raw)
}

/// Pasa registros con la posición en `f64` a gaussianas relativas a un origen común.
fn from_raw(raw: Vec<Raw>) -> Result<SplatCloud> {
    if raw.is_empty() {
        return Err(Error::Format(
            "no hay gaussianas válidas en el archivo".into(),
        ));
    }
    let (lo, hi) = raw
        .par_iter()
        .map(|r| ([r.0, r.1, r.2], [r.0, r.1, r.2]))
        .reduce(
            || ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |a, b| {
                (
                    [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                    [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
                )
            },
        );
    let origin = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let splats = raw
        .into_par_iter()
        .map(|(x, y, z, cov, rgba)| Splat {
            pos: [
                (x - origin[0]) as f32,
                (y - origin[1]) as f32,
                (z - origin[2]) as f32,
            ],
            cov,
            rgba,
        })
        .collect();
    finish(origin, splats)
}

fn read_splat(path: &Path) -> Result<SplatCloud> {
    let mut data = Vec::new();
    File::open(path)?.read_to_end(&mut data)?;
    if data.len() % 32 != 0 {
        return Err(Error::Format(
            "el archivo .splat no es múltiplo de 32 bytes".into(),
        ));
    }
    let raw: Vec<_> = data
        .par_chunks_exact(32)
        .filter_map(|rec| {
            let f = |i: usize| {
                f32::from_le_bytes([rec[4 * i], rec[4 * i + 1], rec[4 * i + 2], rec[4 * i + 3]])
            };
            let scale = [f(3), f(4), f(5)];
            let q = [
                (f32::from(rec[28]) - 128.0) / 128.0,
                (f32::from(rec[29]) - 128.0) / 128.0,
                (f32::from(rec[30]) - 128.0) / 128.0,
                (f32::from(rec[31]) - 128.0) / 128.0,
            ];
            let cov = covariance(scale, q);
            let (x, y, z) = (f64::from(f(0)), f64::from(f(1)), f64::from(f(2)));
            let ok = x.is_finite()
                && y.is_finite()
                && z.is_finite()
                && cov.iter().all(|c| c.is_finite());
            ok.then_some((x, y, z, cov, [rec[24], rec[25], rec[26], rec[27]]))
        })
        .collect();
    from_raw(raw)
}

/// Lo más que se escribe en una escena: de ahí en adelante la tarjeta gráfica no la mueve con
/// soltura, y la memoria que pide convertirla se dispara.
pub const MAX_POINTS: usize = 40_000_000;

/// Distancia de cada punto a su vecino más cercano, con una rejilla de celdas por dispersión: se
/// miran las 27 celdas alrededor de cada punto, y de cada una a lo sumo 96 puntos (en un hueco muy
/// denso el vecino más cercano está entre los primeros de todas maneras). Un punto sin vecinos
/// recibe el doble del lado de la celda.
fn nearest_distances(pos: &[[f32; 3]]) -> Vec<f32> {
    use std::collections::HashMap;
    let n = pos.len();
    if n < 2 {
        return vec![1.0; n];
    }
    let (lo, hi) = pos.par_iter().map(|p| (*p, *p)).reduce(
        || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |a, b| {
            (
                [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
            )
        },
    );
    // Primer tamaño de celda: el espaciado de una superficie que ocupara las dos dimensiones
    // mayores de la caja (el espesor mínimo es una milésima del lado mayor). Si resulta que hay
    // demasiados puntos por celda, o muy pocos, se corrige abajo.
    let mut side: Vec<f64> = (0..3).map(|k| f64::from(hi[k] - lo[k])).collect();
    let big = side.iter().copied().fold(1e-6, f64::max);
    for v in &mut side {
        *v = v.max(big * 1e-3);
    }
    side.sort_by(f64::total_cmp);
    let mut h = ((side[2] * side[1] / n as f64).sqrt() * 2.0).max(1e-6);
    let hash = |c: [i64; 3]| -> u64 {
        (c[0].wrapping_mul(73_856_093)
            ^ c[1].wrapping_mul(19_349_663)
            ^ c[2].wrapping_mul(83_492_791)) as u64
    };
    let cell_of = |p: &[f32; 3], h: f64| -> [i64; 3] {
        [
            (f64::from(p[0] - lo[0]) / h) as i64,
            (f64::from(p[1] - lo[1]) / h) as i64,
            (f64::from(p[2] - lo[2]) / h) as i64,
        ]
    };
    // Entre 1,5 y 4 puntos por celda ocupada: con más, mirar un puñado de cada celda no basta
    // para dar con el vecino más cercano; con menos, las 27 celdas se quedan cortas.
    for _ in 0..8 {
        let mut keys: Vec<u64> = pos.par_iter().map(|p| hash(cell_of(p, h))).collect();
        keys.par_sort_unstable();
        keys.dedup();
        let per_cell = n as f64 / keys.len() as f64;
        if per_cell > 4.0 {
            h *= 0.55;
        } else if per_cell < 1.5 {
            h *= 1.6;
        } else {
            break;
        }
    }
    let cell = |p: &[f32; 3]| cell_of(p, h);
    let mut keyed: Vec<(u64, u32)> = pos
        .par_iter()
        .enumerate()
        .map(|(i, p)| (hash(cell(p)), i as u32))
        .collect();
    keyed.par_sort_unstable();
    let mut runs: HashMap<u64, (u32, u32)> = HashMap::new();
    let mut start = 0usize;
    for i in 1..=keyed.len() {
        if i == keyed.len() || keyed[i].0 != keyed[start].0 {
            runs.insert(keyed[start].0, (start as u32, (i - start) as u32));
            start = i;
        }
    }
    let found: Vec<(u32, f32)> = keyed
        .par_iter()
        .map(|&(_, i)| {
            let p = pos[i as usize];
            let c = cell(&p);
            let mut best = f32::INFINITY;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(&(a, len)) = runs.get(&hash([c[0] + dx, c[1] + dy, c[2] + dz]))
                        else {
                            continue;
                        };
                        for &(_, j) in keyed[a as usize..(a + len.min(96)) as usize].iter() {
                            if j == i {
                                continue;
                            }
                            let q = pos[j as usize];
                            let d2 = (q[0] - p[0]).powi(2)
                                + (q[1] - p[1]).powi(2)
                                + (q[2] - p[2]).powi(2);
                            // los puntos repetidos no dicen nada del espaciado
                            if d2 > 1e-12 && d2 < best {
                                best = d2;
                            }
                        }
                    }
                }
            }
            // sin ningún vecino en las 27 celdas, el más cercano está más lejos que una celda
            (
                i,
                if best.is_finite() {
                    best.sqrt()
                } else {
                    2.0 * h as f32
                },
            )
        })
        .collect();
    let mut out = vec![0.0f32; n];
    for (i, d) in found {
        out[i as usize] = d;
    }
    out
}

/// Una nube de puntos lista para pasar a gaussianas: posiciones respecto al centro de la caja,
/// radio de cada punto y color.
struct Prepared {
    origin: [f64; 3],
    pos: Vec<[f32; 3]>,
    sigma: Vec<f32>,
    rgb: Vec<[u8; 3]>,
}

/// Calcula, para cada punto, el radio de su gaussiana (0,9 veces la distancia al vecino más
/// cercano, acotado entre un cuarto y cinco veces la mediana, de modo que un punto aislado no hace
/// una mancha enorme ni uno repetido un punto invisible) y su color: el del punto, o una rampa de
/// elevación entre los percentiles 2 y 98 si la nube no lo trae.
fn prepare(xyz: &[[f64; 3]], rgb: Option<&[[u8; 3]]>) -> Result<Prepared> {
    if xyz.is_empty() {
        return Err(Error::Param("no hay puntos que convertir".into()));
    }
    if xyz.len() > MAX_POINTS {
        return Err(Error::Param(format!(
            "{} puntos son demasiados para una escena (el máximo es {MAX_POINTS}): adelgaza la nube o recorta una zona",
            xyz.len()
        )));
    }
    let (lo, hi) = xyz.par_iter().map(|p| (*p, *p)).reduce(
        || ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
        |a, b| {
            (
                [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
            )
        },
    );
    let origin = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let pos: Vec<[f32; 3]> = xyz
        .par_iter()
        .map(|p| {
            [
                (p[0] - origin[0]) as f32,
                (p[1] - origin[1]) as f32,
                (p[2] - origin[2]) as f32,
            ]
        })
        .collect();
    let mut sigma = nearest_distances(&pos);
    let step = (sigma.len() / 100_000).max(1);
    let mut sample: Vec<f32> = sigma.iter().step_by(step).copied().collect();
    let med = median(&mut sample).max(1e-6);
    sigma
        .par_iter_mut()
        .for_each(|s| *s = (*s * 0.9).clamp(0.25 * med, 5.0 * med));
    let rgb = match rgb {
        Some(c) => c.to_vec(),
        None => {
            let mut z: Vec<f32> = pos.iter().step_by(step).map(|p| p[2]).collect();
            z.sort_unstable_by(f32::total_cmp);
            let at = |q: usize| z.get(z.len() * q / 100).copied().unwrap_or(0.0);
            let (a, b) = (at(2), at(98).max(at(2) + 1e-6));
            pos.par_iter()
                .map(|p| crate::view::ramp_color((p[2] - a) / (b - a), false))
                .collect()
        }
    };
    Ok(Prepared {
        origin,
        pos,
        sigma,
        rgb,
    })
}

/// Opacidad de las gaussianas que salen de una nube de puntos.
const POINT_ALPHA: u8 = 235;

/// Convierte una nube de puntos en una escena, sin pasar por un archivo: cada punto es una
/// gaussiana redonda y casi opaca (véase [`write_points`]). Los ejes salen como en un archivo
/// `.splat` (X, −Z, Y), de modo que el eje vertical por omisión del visor la deja derecha.
pub fn from_points(xyz: &[[f64; 3]], rgb: Option<&[[u8; 3]]>) -> Result<SplatCloud> {
    let p = prepare(xyz, rgb)?;
    let splats: Vec<Splat> = (0..p.pos.len())
        .into_par_iter()
        .map(|i| {
            let [x, y, z] = p.pos[i];
            let v = p.sigma[i] * p.sigma[i];
            let c = p.rgb[i];
            Splat {
                pos: [x, -z, y],
                cov: [v, 0.0, 0.0, v, 0.0, v],
                rgba: [c[0], c[1], c[2], POINT_ALPHA],
            }
        })
        .collect();
    finish(p.origin, splats)
}

/// Escribe una nube de puntos como escena `.splat`: cada punto es una gaussiana redonda, casi
/// opaca, cuyo radio sigue la distancia a su vecino más cercano (donde la nube es densa, gaussianas
/// pequeñas; donde es rala, grandes), de modo que la superficie se vea continua. Los colores son los
/// del punto, o una rampa de elevación si no tiene. Las posiciones van respecto al centro de la
/// caja, que devuelve: con coordenadas de mapa, `f32` no guardaría los decímetros.
pub fn write_points(path: &Path, xyz: &[[f64; 3]], rgb: Option<&[[u8; 3]]>) -> Result<[f64; 3]> {
    use std::io::Write;
    let p = prepare(xyz, rgb)?;
    let file = File::create(path)?;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut block = vec![0u8; 32 * 65_536];
    for (chunk, start) in p.pos.chunks(65_536).zip((0..).step_by(65_536)) {
        check_cancel()?;
        let out = &mut block[..chunk.len() * 32];
        out.par_chunks_mut(32).enumerate().for_each(|(k, rec)| {
            let i = start + k;
            let [x, y, z] = p.pos[i];
            let s = p.sigma[i];
            // los visores de escenas tienen la Y hacia abajo (como la fotogrametría): X, −Z, Y deja la
            // escena derecha y con el norte al fondo con el eje vertical por omisión del visor
            let words = [
                x.to_bits(),
                (-z).to_bits(),
                y.to_bits(),
                s.to_bits(),
                s.to_bits(),
                s.to_bits(),
            ];
            for (j, v) in words.iter().enumerate() {
                rec[4 * j..4 * j + 4].copy_from_slice(&v.to_le_bytes());
            }
            rec[24..27].copy_from_slice(&p.rgb[i]);
            rec[27] = POINT_ALPHA;
            // giro nulo: w = 1 (los demás en 128, que es 0)
            rec[28] = 255;
            rec[29..32].copy_from_slice(&[128, 128, 128]);
        });
        w.write_all(out)?;
    }
    w.flush()?;
    Ok(p.origin)
}

/// Resumen para el registro de mensajes.
pub fn describe(c: &SplatCloud) -> String {
    format!("{} gaussianas", c.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rl_splat_{}_{name}", std::process::id()))
    }

    /// Un PLY de 3DGS con las gaussianas dadas: (x, y, z, f_dc, opacidad, escala_log, cuaternión).
    fn write_ply(path: &Path, rows: &[([f32; 3], [f32; 3], f32, [f32; 3], [f32; 4])]) {
        let mut b = Vec::new();
        b.extend_from_slice(b"ply\nformat binary_little_endian 1.0\n");
        b.extend_from_slice(format!("element vertex {}\n", rows.len()).as_bytes());
        for n in [
            "x", "y", "z", "f_dc_0", "f_dc_1", "f_dc_2", "opacity", "scale_0", "scale_1",
            "scale_2", "rot_0", "rot_1", "rot_2", "rot_3",
        ] {
            b.extend_from_slice(format!("property float {n}\n").as_bytes());
        }
        b.extend_from_slice(b"end_header\n");
        for (p, dc, op, sc, q) in rows {
            for v in p.iter().chain(dc).chain([op]).chain(sc).chain(q) {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        std::fs::write(path, b).unwrap_or_default();
    }

    #[test]
    fn covarianza_de_una_esfera_y_de_un_giro() {
        let c = covariance([2.0, 2.0, 2.0], [1.0, 0.0, 0.0, 0.0]);
        assert!(
            (c[0] - 4.0).abs() < 1e-6 && (c[3] - 4.0).abs() < 1e-6 && (c[5] - 4.0).abs() < 1e-6
        );
        assert!(c[1].abs() < 1e-6 && c[2].abs() < 1e-6 && c[4].abs() < 1e-6);
        // un giro de 90° alrededor de Z lleva el eje largo X al Y
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let c = covariance([3.0, 1.0, 1.0], [h, 0.0, 0.0, h]);
        assert!((c[0] - 1.0).abs() < 1e-5, "xx = {}", c[0]);
        assert!((c[3] - 9.0).abs() < 1e-5, "yy = {}", c[3]);
        // el cuaternión sin normalizar da lo mismo
        let d = covariance([3.0, 1.0, 1.0], [2.0 * h, 0.0, 0.0, 2.0 * h]);
        assert!(c.iter().zip(d).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn lee_un_ply_de_gaussianas() {
        let p = tmp("a.ply");
        write_ply(
            &p,
            &[
                (
                    [1000.0, 2000.0, 30.0],
                    [0.0; 3],
                    0.0,
                    [0.0; 3],
                    [1.0, 0.0, 0.0, 0.0],
                ),
                (
                    [1002.0, 2000.0, 30.0],
                    [1.0, -1.0, 0.0],
                    20.0,
                    [0.0; 3],
                    [1.0, 0.0, 0.0, 0.0],
                ),
                (
                    [f32::NAN, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    [0.0; 3],
                    [1.0, 0.0, 0.0, 0.0],
                ),
            ],
        );
        assert!(is_splat_ply(&p));
        let c = read(&p).unwrap();
        // la gaussiana con la posición no finita se descarta
        assert_eq!(c.len(), 2);
        assert!((c.origin[0] - 1001.0).abs() < 1e-9);
        assert!((c.splats[0].pos[0] + 1.0).abs() < 1e-6);
        // f_dc = 0 → gris medio; opacidad 0 → sigmoide 0,5
        assert_eq!(c.splats[0].rgba, [128, 128, 128, 128]);
        // f_dc = 1 → 0,5 + 0,282 ≈ 0,78; f_dc = -1 → 0,218; opacidad 20 → casi 1
        assert_eq!(c.splats[1].rgba, [199, 56, 128, 255]);
        // escala_log 0 → radio 1
        assert!((c.splats[0].cov[0] - 1.0).abs() < 1e-6);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn una_nube_de_puntos_no_es_una_escena() {
        let p = tmp("nube.ply");
        std::fs::write(
            &p,
            b"ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nend_header\n1 2 3\n",
        )
        .unwrap_or_default();
        assert!(!is_splat_ply(&p));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn lee_un_splat() {
        let p = tmp("a.splat");
        let mut b = Vec::new();
        for v in [5.0f32, 6.0, 7.0, 1.0, 2.0, 3.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[10, 20, 30, 200, 255, 128, 128, 128]);
        std::fs::write(&p, b).unwrap_or_default();
        let c = read(&p).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c.splats[0].rgba, [10, 20, 30, 200]);
        // escala 1, 2, 3 y giro nulo (w = 127/128 ≈ 1): la covarianza es diagonal
        assert!((c.splats[0].cov[5] - 9.0).abs() < 0.2);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn el_orden_va_de_lejos_a_cerca() {
        let mk = |z: f32| Splat {
            pos: [0.0, 0.0, z],
            cov: [1.0, 0.0, 0.0, 1.0, 0.0, 1.0],
            rgba: [255; 4],
        };
        let zs = [3.0, -5.0, 0.5, 9.0, -1.0, 7.0];
        let splats: Vec<Splat> = zs.iter().map(|&z| mk(z)).collect();
        let c = finish([0.0; 3], splats).unwrap();
        let mut order = Vec::new();
        // cámara en z = -20 mirando hacia +Z: lo más lejano es la z mayor
        c.depth_order([0.0, 0.0, 1.0], &mut order);
        let got: Vec<f32> = order.iter().map(|&i| zs[i as usize]).collect();
        assert_eq!(got, vec![9.0, 7.0, 3.0, 0.5, -1.0, -5.0]);
        // mirando hacia -Z desde z = 20 el orden es el mismo de lejos a cerca: z menor primero
        c.depth_order([0.0, 0.0, -1.0], &mut order);
        let got: Vec<f32> = order.iter().map(|&i| zs[i as usize]).collect();
        assert_eq!(got, vec![-5.0, -1.0, 0.5, 3.0, 7.0, 9.0]);
    }

    #[test]
    fn los_bytes_para_la_gpu_tienen_el_tamano_esperado() {
        let s = Splat {
            pos: [1.0, 2.0, 3.0],
            cov: [4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
            rgba: [1, 2, 3, 4],
        };
        let c = finish([0.0; 3], vec![s, s]).unwrap();
        let b = c.gpu_bytes();
        assert_eq!(b.len(), 2 * WORDS * 4);
        assert_eq!(f32::from_le_bytes([b[0], b[1], b[2], b[3]]), 1.0);
        assert_eq!(&b[36..40], &[1, 2, 3, 4]);
    }

    #[test]
    fn una_nube_de_puntos_se_escribe_como_escena_y_se_lee_de_vuelta() {
        // un plano de 20 × 20 puntos separados 0,1 m, lejos del origen de coordenadas
        let mut xyz = Vec::new();
        for i in 0..20 {
            for j in 0..20 {
                xyz.push([
                    500_000.0 + f64::from(i) * 0.1,
                    4_500_000.0 + f64::from(j) * 0.1,
                    100.0,
                ]);
            }
        }
        let p = tmp("pts.splat");
        let origin = write_points(&p, &xyz, None).unwrap();
        assert!((origin[0] - 500_000.95).abs() < 1e-6);
        let c = read(&p).unwrap();
        assert_eq!(c.len(), 400);
        // el radio sigue al espaciado: la covarianza es de σ ≈ 0,09 m (σ² ≈ 0,008)
        let var = c.splats[0].cov[0];
        assert!((0.003..0.02).contains(&var), "σ² = {var}");
        // las posiciones se conservan al decímetro pese a estar lejos del origen
        let width = c.bounds[1][0] - c.bounds[0][0];
        assert!((width - 1.9).abs() < 0.05, "ancho {width}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn el_vecino_mas_cercano_ignora_los_puntos_repetidos() {
        let pos = [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
        ];
        let d = nearest_distances(&pos);
        // el repetido no cuenta: el vecino más cercano de los dos primeros está a 1, no a 0
        assert!(
            (d[0] - 1.0).abs() < 1e-5 && (d[1] - 1.0).abs() < 1e-5,
            "{d:?}"
        );
        assert!((d[3] - 1.0).abs() < 1e-5, "{d:?}");
    }

    #[test]
    fn de_puntos_a_escena_sin_archivo_da_lo_mismo_que_con_archivo() {
        let mut xyz = Vec::new();
        for i in 0..10 {
            for j in 0..10 {
                xyz.push([f64::from(i), f64::from(j), 5.0 + f64::from(i + j) * 0.01]);
            }
        }
        let a = from_points(&xyz, None).unwrap();
        let p = tmp("mismo.splat");
        write_points(&p, &xyz, None).unwrap();
        let b = read(&p).unwrap();
        assert_eq!(a.len(), b.len());
        let (sa, sb) = (&a.splats[7], &b.splats[7]);
        assert!(sa.pos.iter().zip(sb.pos).all(|(x, y)| (x - y).abs() < 1e-5));
        assert!((sa.cov[0] - sb.cov[0]).abs() < 1e-4 * sa.cov[0]);
        assert_eq!(sa.rgba[..3], sb.rgba[..3]);
        let _ = std::fs::remove_file(&p);
    }

    /// Mide la lectura y la ordenación de una escena real: `HIPSO_SPLAT_SCENE=ruta cargo test
    /// --release -p hipso-core splat::tests::mide -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita una escena real"]
    fn mide_la_lectura_y_la_ordenacion() {
        let Ok(path) = std::env::var("HIPSO_SPLAT_SCENE") else {
            return;
        };
        let t = std::time::Instant::now();
        let c = read(Path::new(&path)).unwrap();
        eprintln!("lectura de {} gaussianas: {:?}", c.len(), t.elapsed());
        eprintln!("centro {:?}, radio {}, caja {:?}", c.centre, c.radius, c.bounds);
        let r = c.radius;
        let pct = |mut v: Vec<f32>, qs: &[usize]| {
            v.sort_unstable_by(f32::total_cmp);
            qs.iter().map(|q| v[v.len() * q / 100 - usize::from(*q == 100)]).collect::<Vec<_>>()
        };
        let qs = [50, 80, 90, 95, 98, 99, 100];
        let size: Vec<f32> = c.splats.iter().map(|s| (s.cov[0] + s.cov[3] + s.cov[5]).sqrt() / r).collect();
        let dist: Vec<f32> = c.splats.iter().map(|s| {
            ((s.pos[0] - c.centre[0]).powi(2) + (s.pos[1] - c.centre[1]).powi(2) + (s.pos[2] - c.centre[2]).powi(2)).sqrt() / r
        }).collect();
        eprintln!("percentiles {qs:?}\n  tamaño/radio {:?}\n  distancia/radio {:?}", pct(size, &qs), pct(dist, &qs));
        let mut order = Vec::new();
        for _ in 0..3 {
            let t = std::time::Instant::now();
            c.depth_order([0.3, 0.8, -0.5], &mut order);
            eprintln!("ordenación: {:?}", t.elapsed());
        }
        let t = std::time::Instant::now();
        let b = c.gpu_bytes();
        eprintln!(
            "bytes para la GPU ({} MB): {:?}",
            b.len() >> 20,
            t.elapsed()
        );
    }
}

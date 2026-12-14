//! Intensidad normalizada por la distancia: la energía que vuelve cae con el cuadrado de la
//! distancia al escáner (blancos extensos: suelo, dosel), de modo que la misma superficie parece
//! más oscura en el borde de una franja o desde una pasada más alta. Cada intensidad se multiplica
//! por `(R / R_ref)^a` (Höfle y Pfeifer 2007, «Correction of laser scanning intensity data: data
//! and model-driven approaches», ISPRS J. Photogramm. 62: 415–433), con `a = 2` por defecto y
//! `R_ref` la distancia media de la nube salvo que se dé una, de modo que los valores conserven su
//! tamaño habitual.
//!
//! La distancia `R` de cada punto sale de la trayectoria del escáner (tiempo, x, y, z) en el tiempo
//! GPS del punto o, sin ella, de la altura del sensor sobre el punto y el ángulo de barrido: `R =
//! (Z_sensor − z) / cos(ángulo)`.

use std::path::{Path, PathBuf};

use crate::las::{Reader, Writer, WriterOptions};
use crate::{Error, Result};

/// Dónde estaba el escáner.
#[derive(Clone, Debug, PartialEq)]
pub enum Sensor {
    /// Un archivo de texto de la trayectoria: tiempo GPS, x, y, z por línea (coma, punto y coma,
    /// tabulador o espacios; se omite una línea de cabecera), en las coordenadas y el tiempo de la
    /// nube.
    Trajectory(PathBuf),
    /// La altitud del vuelo (mismo datum vertical que los puntos), constante.
    Altitude(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct IntensityJob {
    pub sensor: Sensor,
    /// Exponente de la distancia: 2 para blancos extensos, alrededor de 3 para cables y bordes.
    pub exponent: f64,
    /// Distancia de referencia; la distancia media de cada nube cuando `None`.
    pub reference: Option<f64>,
    pub inputs: Vec<(PathBuf, PathBuf)>,
}

/// Una trayectoria ordenada por tiempo.
struct Track {
    t: Vec<f64>,
    xyz: Vec<[f64; 3]>,
}

impl Track {
    fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("{}: {e}", path.display()),
            ))
        })?;
        let mut rows: Vec<(f64, [f64; 3])> = Vec::new();
        for line in crate::text::lines(&text) {
            let v: Vec<f64> = line
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter(|w| !w.is_empty())
                .map_while(|w| w.parse::<f64>().ok())
                .collect();
            if v.len() >= 4 && v[..4].iter().all(|x| x.is_finite()) {
                rows.push((v[0], [v[1], v[2], v[3]]));
            }
        }
        if rows.len() < 2 {
            return Err(Error::Format(format!(
                "{}: la trayectoria necesita al menos dos líneas de «tiempo x y z»",
                path.display()
            )));
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self {
            t: rows.iter().map(|r| r.0).collect(),
            xyz: rows.iter().map(|r| r.1).collect(),
        })
    }

    /// La posición en el tiempo `t`, interpolada; `None` fuera de la trayectoria (en más de un
    /// segundo).
    fn at(&self, t: f64) -> Option<[f64; 3]> {
        let n = self.t.len();
        if !(t >= self.t[0] - 1.0 && t <= self.t[n - 1] + 1.0) {
            return None;
        }
        let k = self.t.partition_point(|&x| x < t).clamp(1, n - 1);
        let (t0, t1) = (self.t[k - 1], self.t[k]);
        let w = if t1 > t0 {
            ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (self.xyz[k - 1], self.xyz[k]);
        Some([
            a[0] + (b[0] - a[0]) * w,
            a[1] + (b[1] - a[1]) * w,
            a[2] + (b[2] - a[2]) * w,
        ])
    }
}

/// La distancia de un punto al sensor, si se puede saber.
fn range(
    track: Option<&Track>,
    altitude: Option<f64>,
    p: [f64; 3],
    t: f64,
    angle: f32,
    use_angle: bool,
) -> Option<f64> {
    let r = if let Some(tr) = track {
        let s = tr.at(t)?;
        ((s[0] - p[0]).powi(2) + (s[1] - p[1]).powi(2) + (s[2] - p[2]).powi(2)).sqrt()
    } else {
        let h = altitude? - p[2];
        let a = f64::from(angle);
        h / if use_angle { a.to_radians().cos().max(0.2) } else { 1.0 }
    };
    (r.is_finite() && r > 0.5).then_some(r)
}

pub fn run(job: &IntensityJob) -> Result<String> {
    if !(job.exponent > 0.0 && job.exponent <= 6.0) {
        return Err(Error::Param(
            "el exponente va de 0 a 6 (2 para superficies)".into(),
        ));
    }
    if job.reference.is_some_and(|r| !(r > 0.0)) {
        return Err(Error::Param(
            "la distancia de referencia debe ser positiva".into(),
        ));
    }
    let track = match &job.sensor {
        Sensor::Trajectory(p) => Some(Track::read(p)?),
        Sensor::Altitude(_) => None,
    };
    let altitude = match job.sensor {
        Sensor::Altitude(a) => Some(a),
        Sensor::Trajectory(_) => None,
    };
    let mut lines = Vec::new();
    for (input, output) in &job.inputs {
        crate::check_cancel()?;
        let r = Reader::open(input)?;
        let has_time = matches!(r.header.format, 1 | 3 | 4 | 5..=10);
        if track.is_some() && !has_time {
            return Err(Error::Param(format!(
                "{}: su formato de punto ({}) no guarda el tiempo GPS, que hace falta para usar la trayectoria; usa la altura de vuelo",
                input.display(),
                r.header.format
            )));
        }
        if let Some(a) = altitude
            && a <= r.header.bounds[5]
        {
            return Err(Error::Param(format!(
                "la altura de vuelo ({a} m) está por debajo del punto más alto de {} ({:.1} m)",
                input.display(),
                r.header.bounds[5]
            )));
        }
        let rec_len = usize::from(r.header.record_len);
        // Un barrido aéreo no pasa de unos ±60°: si más del 1 % de los puntos lo supera, el campo
        // guarda otra cosa (hay nubes de dron así) y se mide en vertical, no con ese ángulo.
        let use_angle = if altitude.is_some() {
            let (mut total, mut wild) = (0u64, 0u64);
            r.scan_raw(|bytes| {
                for rec in bytes.chunks_exact(rec_len) {
                    if let Some(p) = r.decode(rec) {
                        total += 1;
                        wild += u64::from(f64::from(p.scan_angle).abs() > 60.0);
                    }
                }
                Ok(())
            })?;
            let ok = wild * 100 <= total;
            if !ok {
                lines.push(format!(
                    "AVISO: {}: el {:.0} % de los ángulos de escaneo pasa de 60°, no son un ángulo de escaneo: la distancia se mide en vertical, sin él",
                    input.display(),
                    100.0 * wild as f64 / total.max(1) as f64
                ));
            }
            ok
        } else {
            true
        };
        let point_range = |rec: &[u8]| -> Option<f64> {
            let p = r.decode(rec)?;
            let t = if track.is_some() {
                r.decode_extra(rec).gps_time
            } else {
                0.0
            };
            range(
                track.as_ref(),
                altitude,
                [p.x, p.y, p.z],
                t,
                p.scan_angle,
                use_angle,
            )
        };
        // pasada 1: la distancia media, salvo que se dé una referencia
        let reference = match job.reference {
            Some(v) => v,
            None => {
                let (mut sum, mut n) = (0.0, 0u64);
                r.scan_raw(|bytes| {
                    for rec in bytes.chunks_exact(rec_len) {
                        if let Some(d) = point_range(rec) {
                            sum += d;
                            n += 1;
                        }
                    }
                    Ok(())
                })?;
                if n == 0 {
                    return Err(Error::Param(format!(
                        "{}: no se ha podido calcular la distancia de ningún punto (¿la trayectoria es de otro vuelo o de otro tiempo GPS?)",
                        input.display()
                    )));
                }
                sum / n as f64
            }
        };
        crate::paths::ensure_parent(output)?;
        let mut w = Writer::create_with(output, &Reader::open(input)?, &WriterOptions::default())?;
        let (mut done, mut kept, mut clipped) = (0u64, 0u64, 0u64);
        let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
        let mut out = Vec::with_capacity(rec_len);
        r.scan_raw(|bytes| {
            for rec in bytes.chunks_exact(rec_len) {
                out.clear();
                out.extend_from_slice(rec);
                if let Some(d) = point_range(rec) {
                    let i = f64::from(u16::from_le_bytes([rec[12], rec[13]]));
                    let v = i * (d / reference).powf(job.exponent);
                    if v > 65535.0 {
                        clipped += 1;
                    }
                    out[12..14]
                        .copy_from_slice(&(v.round().clamp(0.0, 65535.0) as u16).to_le_bytes());
                    lo = lo.min(d);
                    hi = hi.max(d);
                    done += 1;
                } else {
                    kept += 1;
                }
                w.write(&out)?;
            }
            Ok(())
        })?;
        w.finish()?;
        let mut line = format!(
            "{done} intensidades normalizadas a {} m (distancias de {:.0} a {:.0} m, exponente {})",
            crate::paths::num((reference * 10.0).round() / 10.0),
            lo,
            hi,
            crate::paths::num(job.exponent)
        );
        if kept > 0 {
            line.push_str(&format!(
                ", {kept} sin distancia conocida (se dejan como estaban)"
            ));
        }
        if clipped > 0 {
            line.push_str(&format!(", {clipped} recortadas a 65535"));
        }
        lines.push(format!("{line}: {}", output.display()));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trajectory_is_interpolated_in_time() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("el_int_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let p = dir.join("tray.txt");
        std::fs::write(&p, "time x y z\n10 0 0 1000\n20 100 0 1000\n")?;
        let t = Track::read(&p)?;
        assert_eq!(t.at(15.0), Some([50.0, 0.0, 1000.0]));
        assert_eq!(t.at(30.0), None);
        // justo debajo a 1000 m, y a 600 m al lado
        let d0 = range(Some(&t), None, [50.0, 0.0, 0.0], 15.0, 0.0, true);
        assert_eq!(d0, Some(1000.0));
        let d1 = range(Some(&t), None, [50.0, 600.0, 200.0], 15.0, 0.0, true).unwrap_or(0.0);
        assert!((d1 - 1000.0).abs() < 1e-9, "{d1}");
        // sin trayectoria: la altitud y el ángulo
        let d2 = range(None, Some(1100.0), [0.0, 0.0, 100.0], 0.0, 60.0, true).unwrap_or(0.0);
        assert!((d2 - 2000.0).abs() < 1e-6, "{d2}");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn a_far_point_gets_brighter_and_a_near_one_darker() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("el_int2_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let tpl = crate::ply::template(&dir, 0, 0.01, [0.0, 0.0, 0.0], Some(25830))?;
        let cloud = dir.join("n.las");
        let mut w = Writer::create(&cloud, &tpl)?;
        // la misma intensidad 1000 a 0 m y a 500 m de altura: sensor a 1000 m
        for z in [0.0f64, 500.0] {
            let mut rec = vec![0u8; 20];
            rec[8..12].copy_from_slice(&((z / 0.01).round() as i32).to_le_bytes());
            rec[12..14].copy_from_slice(&1000u16.to_le_bytes());
            rec[14] = 0x09;
            w.write(&rec)?;
        }
        w.finish()?;
        let out = dir.join("n_int.las");
        let job = IntensityJob {
            sensor: Sensor::Altitude(1000.0),
            exponent: 2.0,
            reference: Some(1000.0),
            inputs: vec![(cloud, out.clone())],
        };
        run(&job)?;
        let mut got = Vec::new();
        Reader::open(&out)?.scan(|p| got.push(p.intensity))?;
        assert_eq!(got, vec![1000, 250]);
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

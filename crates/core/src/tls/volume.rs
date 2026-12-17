//! Cubicación de los árboles de una nube terrestre: de los puntos de un árbol al modelo.

use std::path::Path;

use crate::knn::KdTree;
use crate::las::Reader;
use crate::tls::model::TreeModel;
use crate::tls::radii::{RadiusParams, radii};
use crate::tls::reduce::reduce;
use crate::tls::skeleton::{SkeletonParams, bridge_stem, skeleton};
use crate::tls::stools::split_stems;
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct VolumeParams {
    /// Altura (m) donde empieza la primera troza.
    pub base_height: f64,
    /// Diámetro (m) en la punta delgada.
    pub top_diameter: f64,
    pub log_length: f64,
    /// Diámetro (m) desde el que la madera es gruesa.
    pub thick_diameter: f64,
    /// Altura (m) que separa brotes de bifurcados.
    pub fork_height: f64,
    pub stool_distance: f64,
    /// Lado (m) del vóxel al que se homogeneiza la nube de cada árbol.
    pub voxel: f32,
    /// Alto (m) sobre el punto más bajo cuyos puntos son la base del árbol.
    pub foot: f32,
}

impl Default for VolumeParams {
    fn default() -> Self {
        Self {
            base_height: 0.10,
            top_diameter: 0.07,
            log_length: 0.5,
            thick_diameter: 0.07,
            fork_height: 1.3,
            stool_distance: 0.6,
            voxel: 0.01,
            foot: 0.20,
        }
    }
}

/// Puntos de un archivo en coordenadas relativas a su mínimo, con ese mínimo. Solo las clases
/// `classes` si se dan; ninguna lista las acepta todas.
pub fn read_points(path: &Path, classes: &[u8]) -> Result<(Vec<[f32; 3]>, [f64; 3])> {
    let reader = Reader::open(path)?;
    let mut raw: Vec<[f64; 3]> = Vec::new();
    reader.scan(|p| {
        if !p.is_noise() && (classes.is_empty() || classes.contains(&p.class)) {
            raw.push([p.x, p.y, p.z]);
        }
    })?;
    if raw.is_empty() {
        return Err(Error::Param(format!("{} no tiene puntos que medir", path.display())));
    }
    let mut min = [f64::MAX; 3];
    for p in &raw {
        for d in 0..3 {
            min[d] = min[d].min(p[d]);
        }
    }
    let pts = raw.iter().map(|p| [(p[0] - min[0]) as f32, (p[1] - min[1]) as f32, (p[2] - min[2]) as f32]).collect();
    Ok((pts, min))
}

/// Mide la nube de un árbol, o de varios troncos unidos por la base. `pts` está en coordenadas
/// relativas y su punto más bajo es el pie. Devuelve un modelo por tronco; vacío si no hay un
/// esqueleto que medir.
pub fn measure(id: u32, pts: &[[f32; 3]], p: &VolumeParams) -> Vec<TreeModel> {
    if pts.is_empty() {
        return Vec::new();
    }
    let kept = reduce(pts, p.voxel, 0.10, u64::from(id));
    let wood: Vec<[f32; 3]> = kept.iter().map(|&i| pts[i as usize]).collect();
    let low = wood.iter().map(|q| q[2]).fold(f32::MAX, f32::min);
    let foot: Vec<u32> = (0..wood.len() as u32).filter(|&i| wood[i as usize][2] < low + p.foot).collect();
    let params = SkeletonParams::default();
    let Some(mut sk) = skeleton(&wood, &foot, &params) else { return Vec::new() };
    let top = f64::from(wood.iter().map(|q| q[2]).fold(f32::MIN, f32::max));
    let tree = KdTree::new(&wood);
    bridge_stem(&mut sk, &wood, &tree, top, &params);
    let r = radii(&sk, &wood, &tree, top, &RadiusParams::default());
    let origin = sk.nodes[0].p;
    split_stems(TreeModel::new(id, origin, sk, r, top, pts.len()), p.fork_height)
}

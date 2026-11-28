//! Drenaje sobre un MDT: depresiones rellenadas con la Priority-Flood de Barnes, Lehman y Mulla
//! (2014) o antes desbastadas (un canal mínimo que lleva el agua de una depresión al primer punto
//! más bajo, véase [`breach`]), direcciones de flujo D8 (O'Callaghan y Mark, 1984) o reparto
//! multidireccional (Freeman, 1991), la superficie que drena cada celda, el índice topográfico de
//! humedad de Beven y Kirkby (1979), las cuencas de los tramos de la red de cauces y la altura de
//! cada celda sobre el cauce al que drena (HAND, Nobre et al., 2011). Una pasada inunda desde el borde, así que la memoria son unos pocos bytes por celda y
//! el tiempo es lineal; no se ordena nada. Las celdas vacías y el borde de la rejilla son salidas.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use rayon::prelude::*;

use crate::grid::Grid;
use crate::{Error, Result};

/// Los ocho vecinos como pasos (columna, fila): E, SE, S, SO, O, NO, N, NE.
pub(crate) const STEP: [(isize, isize); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
pub(crate) const NONE: u8 = 255;

/// El índice del vecino de `i` en la dirección `k`, si está dentro de la rejilla.
#[inline]
pub(crate) fn neighbour(g: &Grid, i: usize, k: usize) -> Option<usize> {
    let (c, r) = ((i % g.cols) as isize, (i / g.cols) as isize);
    let (c, r) = (c + STEP[k].0, r + STEP[k].1);
    if c < 0 || r < 0 || c >= g.cols as isize || r >= g.rows as isize {
        None
    } else {
        Some(r as usize * g.cols + c as usize)
    }
}

/// Distancia al vecino en la dirección `k`, en celdas.
#[inline]
pub(crate) fn reach(k: usize) -> f64 {
    if k.is_multiple_of(2) {
        1.0
    } else {
        std::f64::consts::SQRT_2
    }
}

/// Un decimal como entero que ordena igual.
#[inline]
pub(crate) fn key(v: f32) -> u32 {
    let b = v.to_bits();
    if b >> 31 == 1 { !b } else { b | 0x8000_0000 }
}

/// La superficie con sus depresiones rellenadas y, para cada celda, la dirección (0-7) en la que
/// drena, o `NONE` donde sale de la rejilla.
pub struct Drainage {
    pub filled: Vec<f32>,
    pub dir: Vec<u8>,
    /// El orden en que la inundación visitó las celdas, de la más baja a la más alta: de aguas
    /// abajo a aguas arriba. Vacío si no se pidió (véase [`drainage_ordered`]).
    pub order: Vec<u32>,
}

pub fn drainage(g: &Grid, z: f64) -> Result<Drainage> {
    drainage_with(g, z, false)
}

/// Como [`drainage`], con el orden de visita: invertido, recorre cada celda antes que las que
/// reciben su agua (también en los llanos y en los hoyos rellenados).
pub fn drainage_ordered(g: &Grid, z: f64) -> Result<Drainage> {
    drainage_with(g, z, true)
}

fn drainage_with(g: &Grid, z: f64, keep_order: bool) -> Result<Drainage> {
    let n = g.data.len();
    let z = z as f32;
    let mut filled: Vec<f32> = g.data.iter().map(|v| v * z).collect();
    // el camino de vuelta a la celda desde la que se llegó a cada celda: donde drenan los llanos y
    // los hoyos rellenados
    let mut back = vec![NONE; n];
    let mut seen = vec![false; n];
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    let mut flat: VecDeque<u32> = VecDeque::new();
    let index = |i: usize| -> Result<u32> {
        u32::try_from(i).map_err(|_| Error::Param("el ráster tiene demasiadas celdas".into()))
    };
    for i in 0..n {
        if filled[i].is_nan() {
            seen[i] = true;
            continue;
        }
        let outlet = (0..8).any(|k| neighbour(g, i, k).is_none_or(|j| filled[j].is_nan()));
        if outlet {
            seen[i] = true;
            heap.push(Reverse((key(filled[i]), index(i)?)));
        }
    }
    let mut order: Vec<u32> = if keep_order { Vec::with_capacity(n) } else { Vec::new() };
    let mut popped = 0usize;
    while let Some(i) = flat
        .pop_front()
        .map(|i| i as usize)
        .or_else(|| heap.pop().map(|Reverse((_, i))| i as usize))
    {
        popped += 1;
        if popped.is_multiple_of(1 << 20) {
            crate::check_cancel()?;
        }
        if keep_order {
            order.push(i as u32);
        }
        let zi = filled[i];
        for k in 0..8 {
            let Some(j) = neighbour(g, i, k) else {
                continue;
            };
            if seen[j] {
                continue;
            }
            seen[j] = true;
            back[j] = ((k + 4) % 8) as u8;
            if filled[j] <= zi {
                filled[j] = zi;
                flat.push_back(index(j)?);
            } else {
                heap.push(Reverse((key(filled[j]), index(j)?)));
            }
        }
    }
    // descenso más pronunciado sobre la superficie rellena; las celdas sin nada más bajo siguen el
    // camino de vuelta
    let mut dir = vec![NONE; n];
    dir.par_iter_mut().enumerate().for_each(|(i, d)| {
        if filled[i].is_nan() {
            return;
        }
        let mut best = (0.0f64, NONE);
        for k in 0..8 {
            let Some(j) = neighbour(g, i, k) else {
                continue;
            };
            if filled[j].is_nan() || filled[j] >= filled[i] {
                continue;
            }
            let s = f64::from(filled[i] - filled[j]) / reach(k);
            if s > best.0 {
                best = (s, k as u8);
            }
        }
        *d = if best.1 == NONE { back[i] } else { best.1 };
    });
    Ok(Drainage { filled, dir, order })
}

pub fn fill_depth(g: &Grid, z: f64) -> Result<Grid> {
    let mut out = g.like();
    let d = drainage(g, z)?;
    for (o, (f, v)) in out.data.iter_mut().zip(d.filled.iter().zip(&g.data)) {
        if !f.is_nan() {
            *o = (f64::from(*f) - f64::from(*v) * z) as f32;
        }
    }
    Ok(out)
}

/// Celdas que drenan por cada celda (ella misma incluida) y el orden, aguas arriba primero.
pub(crate) fn accumulate(g: &Grid, dir: &[u8]) -> (Vec<u32>, Vec<u32>) {
    let n = dir.len();
    let mut indeg = vec![0u8; n];
    for (i, d) in dir.iter().enumerate() {
        if *d != NONE
            && let Some(j) = neighbour(g, i, usize::from(*d))
        {
            indeg[j] += 1;
        }
    }
    let mut acc: Vec<u32> = g.data.iter().map(|v| u32::from(!v.is_nan())).collect();
    let mut order: Vec<u32> = Vec::with_capacity(n);
    let mut stack: Vec<u32> = (0..n)
        .filter(|i| !g.data[*i].is_nan() && indeg[*i] == 0)
        .map(|i| i as u32)
        .collect();
    while let Some(i) = stack.pop() {
        order.push(i);
        let i = i as usize;
        let d = dir[i];
        if d == NONE {
            continue;
        }
        if let Some(j) = neighbour(g, i, usize::from(d)) {
            acc[j] = acc[j].saturating_add(acc[i]);
            indeg[j] -= 1;
            if indeg[j] == 0 {
                stack.push(j as u32);
            }
        }
    }
    (acc, order)
}

/// Superficie drenada por cada celda, m².
pub fn flow_accumulation(g: &Grid, z: f64) -> Result<Grid> {
    let mut out = g.like();
    let d = drainage(g, z)?;
    let (acc, _) = accumulate(g, &d.dir);
    let a = g.cell * g.cell;
    for (o, (n, v)) in out.data.iter_mut().zip(acc.iter().zip(&g.data)) {
        if !v.is_nan() {
            *o = (f64::from(*n) * a) as f32;
        }
    }
    Ok(out)
}

/// `ln(a / tan β)`, con `a` la superficie drenada por metro de curva de nivel y `β` la pendiente de
/// la dirección de drenaje (nunca más llana que 0,1 %, para que los llanos no se disparen).
pub fn wetness(g: &Grid, z: f64) -> Result<Grid> {
    let mut out = g.like();
    let d = drainage(g, z)?;
    let (acc, _) = accumulate(g, &d.dir);
    let cell = g.cell;
    out.data.par_iter_mut().enumerate().for_each(|(i, o)| {
        if g.data[i].is_nan() {
            return;
        }
        let tan = match d.dir[i] {
            NONE => 0.0,
            k => neighbour(g, i, usize::from(k)).map_or(0.0, |j| {
                f64::from(d.filled[i] - d.filled[j]) / (reach(usize::from(k)) * cell)
            }),
        }
        .max(0.001);
        let a = f64::from(acc[i]) * cell;
        *o = (a / tan).ln() as f32;
    });
    Ok(out)
}

pub(crate) fn threshold_cells(g: &Grid, area: f64) -> Result<u32> {
    if !(area > 0.0) {
        return Err(Error::Param(
            "el área mínima de la red debe ser positiva".into(),
        ));
    }
    Ok((area / (g.cell * g.cell))
        .ceil()
        .clamp(1.0, f64::from(u32::MAX)) as u32)
}

/// 1 donde la superficie drenada alcanza `area` m², vacío en el resto.
pub fn streams(g: &Grid, z: f64, area: f64) -> Result<Grid> {
    let t = threshold_cells(g, area)?;
    let d = drainage(g, z)?;
    let (acc, _) = accumulate(g, &d.dir);
    let mut out = g.like();
    for (o, (n, v)) in out.data.iter_mut().zip(acc.iter().zip(&g.data)) {
        if !v.is_nan() && *n >= t {
            *o = 1.0;
        }
    }
    Ok(out)
}

/// La cuenca de cada tramo de la red de cauces, numerada desde 1. Un tramo va de un nacimiento o
/// una confluencia a la siguiente confluencia; cada celda toma el número del tramo en que drena.
/// Las celdas que salen del mapa sin encontrar un cauce quedan vacías.
pub fn subbasins(g: &Grid, z: f64, area: f64) -> Result<Grid> {
    let t = threshold_cells(g, area)?;
    let d = drainage(g, z)?;
    let (acc, order) = accumulate(g, &d.dir);
    let n = g.data.len();
    let stream = |i: usize| acc[i] >= t && !g.data[i].is_nan();
    let down = |i: usize| match d.dir[i] {
        NONE => None,
        k => neighbour(g, i, usize::from(k)),
    };
    // cauces que desembocan en cada celda de cauce
    let mut inflow = vec![0u8; n];
    for i in 0..n {
        if stream(i)
            && let Some(j) = down(i)
            && stream(j)
        {
            inflow[j] += 1;
        }
    }
    let mut id = vec![0u32; n];
    let mut next = 1u32;
    for &i in &order {
        let i = i as usize;
        if !stream(i) {
            continue;
        }
        if inflow[i] != 1 {
            id[i] = next;
            next += 1;
        }
        if let Some(j) = down(i)
            && stream(j)
            && inflow[j] == 1
        {
            id[j] = id[i];
        }
    }
    // aguas abajo primero, para que la celda de abajo ya esté numerada
    for &i in order.iter().rev() {
        let i = i as usize;
        if !stream(i)
            && let Some(j) = down(i)
        {
            id[i] = id[j];
        }
    }
    let mut out = g.like();
    for (o, v) in out.data.iter_mut().zip(&id) {
        if *v != 0 {
            *o = *v as f32;
        }
    }
    Ok(out)
}

// ----------------------------------------------------------------------------------- opciones

/// Cómo se reparte el agua de una celda entre sus vecinas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Flow {
    /// Toda a la vecina de mayor descenso (O'Callaghan y Mark, 1984): redes limpias, pero en una
    /// ladera llana o convexa el agua no se dispersa.
    #[default]
    D8,
    /// A todas las vecinas más bajas, en proporción a la pendiente elevada a `exponent`
    /// (Freeman, 1991; Freeman da 1,1): el agua se dispersa en las laderas y se reúne en los
    /// valles.
    Fd8 { exponent: f64 },
}

/// El exponente con el que Freeman (1991) reparte el flujo entre las vecinas.
pub const FREEMAN_EXPONENT: f64 = 1.1;

/// Los límites del desbaste de una depresión (véase [`breach`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breach {
    /// Lo más que se rebaja una celda, en las unidades de la altura (después del factor Z).
    pub max_depth: f64,
    /// Lo más lejos que se busca la salida, en celdas desde la depresión.
    pub max_length: usize,
}

impl Default for Breach {
    fn default() -> Self {
        Self {
            max_depth: 5.0,
            max_length: 100,
        }
    }
}

/// Cómo tratan las depresiones y el reparto del agua los productos de drenaje.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Opts {
    pub flow: Flow,
    /// Con `Some`, las depresiones se desbastan antes de rellenar las que no tienen salida cerca.
    pub breach: Option<Breach>,
}

impl Opts {
    /// La superficie con la que se sigue el agua: la misma, o desbastada.
    fn surface<'a>(&self, g: &'a Grid, z: f64) -> Result<std::borrow::Cow<'a, Grid>> {
        Ok(match &self.breach {
            Some(b) => std::borrow::Cow::Owned(breach(g, z, b)?),
            None => std::borrow::Cow::Borrowed(g),
        })
    }
}

// ----------------------------------------------------------------------------------- desbaste

/// Si `i` es una depresión de una sola celda: está rodeada de ocho celdas con valor, todas más
/// altas. Una celda junto a un hueco de datos o al borde ya es una salida.
fn is_pit(g: &Grid, v: &[f32], i: usize) -> bool {
    if v[i].is_nan() {
        return false;
    }
    (0..8).all(|k| neighbour(g, i, k).is_some_and(|j| !v[j].is_nan() && v[j] > v[i]))
}

/// Si el agua sale del mapa por la celda `i`: algún vecino falta o no tiene valor.
fn is_outlet(g: &Grid, v: &[f32], i: usize) -> bool {
    (0..8).any(|k| neighbour(g, i, k).is_none_or(|j| v[j].is_nan()))
}

/// Desbasta las depresiones de una sola celda de un MDT: de cada una, de la más baja a la más
/// alta, se busca el camino de menor coste hasta una celda más baja que ella o hasta el borde (el
/// coste de pasar por una celda es cuánto sube sobre la depresión, de modo que el canal es el que
/// menos tierra mueve), y se excava un canal hasta la cota de la depresión, con una pizca de
/// pendiente por celda, sin subir ninguna celda. Sigue la idea del desbaste de menor coste de Lindsay y Dhun
/// (2015) y del método híbrido de desbaste y relleno de Lindsay (2016), escrita a partir de esa
/// descripción: una depresión que no tiene salida a menos de `max_length` celdas, o a la que se
/// llega por celdas que habría que bajar más de `max_depth`, se deja tal cual, y luego se rellena
/// (véase [`drainage`]). Frente a rellenar todo, un cauce con un puente o una alcantarilla sigue siendo
/// un cauce, y no un lago colmatado.
///
/// Solo se desbastan las depresiones de una celda (las más frecuentes en un MDT de LiDAR); las de
/// fondo llano, de varias celdas iguales, las rellena la inundación.
pub fn breach(g: &Grid, z: f64, o: &Breach) -> Result<Grid> {
    use std::collections::HashMap;
    if !(o.max_depth > 0.0) || o.max_length == 0 {
        return Err(Error::Param(
            "el desbaste necesita una profundidad máxima y una longitud máxima positivas".into(),
        ));
    }
    let zf = z as f32;
    let mut v: Vec<f32> = g.data.iter().map(|x| x * zf).collect();
    let mut pits: Vec<(u32, u32)> = (0..v.len())
        .filter(|&i| is_pit(g, &v, i))
        .map(|i| (key(v[i]), i as u32))
        .collect();
    pits.sort_unstable();
    let max_depth = o.max_depth as f32;
    let radius = o.max_length as isize;
    for (n, &(_, p)) in pits.iter().enumerate() {
        if n.is_multiple_of(1 << 14) {
            crate::check_cancel()?;
        }
        let p = p as usize;
        // otro desbaste ya pudo dar salida a esta depresión
        if !is_pit(g, &v, p) {
            continue;
        }
        let zp = v[p];
        let (pc, pr) = ((p % g.cols) as isize, (p / g.cols) as isize);
        let mut best: HashMap<u32, (f32, u32)> = HashMap::new();
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
        best.insert(p as u32, (0.0, u32::MAX));
        heap.push(Reverse((key(0.0), p as u32)));
        let mut exit = None;
        while let Some(Reverse((c, i))) = heap.pop() {
            let i = i as usize;
            let Some(&(cost, _)) = best.get(&(i as u32)) else {
                continue;
            };
            if key(cost) != c {
                continue; // una entrada vieja
            }
            if i != p && (v[i] < zp || is_outlet(g, &v, i)) {
                exit = Some(i);
                break;
            }
            for k in 0..8 {
                let Some(j) = neighbour(g, i, k) else {
                    continue;
                };
                if v[j].is_nan() {
                    continue;
                }
                let (jc, jr) = ((j % g.cols) as isize, (j / g.cols) as isize);
                if (jc - pc).abs() > radius || (jr - pr).abs() > radius {
                    continue;
                }
                let depth = (v[j] - zp).max(0.0);
                if depth > max_depth {
                    continue;
                }
                // una pizca por celda, para preferir el camino corto entre dos igual de baratos
                let next = cost + (depth + 1e-4) * reach(k) as f32;
                if best.get(&(j as u32)).is_none_or(|&(old, _)| next < old) {
                    best.insert(j as u32, (next, i as u32));
                    heap.push(Reverse((key(next), j as u32)));
                }
            }
        }
        let Some(e) = exit else {
            continue;
        };
        // el camino desde la salida hasta la depresión
        let mut path = vec![e];
        let mut at = e;
        while let Some(&(_, back)) = best.get(&(at as u32)) {
            if back == u32::MAX {
                break;
            }
            at = back as usize;
            if at != p {
                path.push(at);
            }
        }
        path.reverse();
        // El canal se excava justo hasta la cota de la depresión, bajando una pizca por celda para
        // que el agua tenga sentido de marcha: ninguna celda baja más de lo necesario para
        // desaguar la depresión (la salida, que ya es más baja, no se toca).
        let step = (f64::from(zp.abs()) * 1e-6).max(1e-4) as f32;
        for (m, &c) in path.iter().enumerate() {
            let profile = zp - step * (m + 1) as f32;
            if profile < v[c] {
                v[c] = profile;
            }
        }
    }
    let mut out = g.like();
    for (o, x) in out.data.iter_mut().zip(&v) {
        if !x.is_nan() {
            *o = *x / zf;
        }
    }
    Ok(out)
}

/// El MDT sin depresiones: desbastadas las que tienen salida cerca (si `o` lo pide) y rellenadas
/// las demás. Es la superficie con la que se sigue el agua, y sirve también como MDT corregido.
pub fn breached_filled(g: &Grid, z: f64, o: &Breach) -> Result<Grid> {
    let b = breach(g, z, o)?;
    let d = drainage(&b, z)?;
    let mut out = g.like();
    for (o, f) in out.data.iter_mut().zip(&d.filled) {
        if !f.is_nan() {
            *o = (f64::from(*f) / z) as f32;
        }
    }
    Ok(out)
}

// -------------------------------------------------------------------------- flujo multidireccional

/// Las vecinas más bajas de la celda `i` en la superficie rellena, con su peso `pendiente^p`
/// normalizado a suma 1 (`weights[k]`, 0 donde no baja); devuelve también la pendiente efectiva
/// (media de las pendientes ponderada por esos pesos), o `None` si ninguna vecina es más baja.
#[inline]
fn fd8_weights(g: &Grid, filled: &[f32], i: usize, p: f64, weights: &mut [f64; 8]) -> Option<f64> {
    let (mut sum, mut sum_t) = (0.0f64, 0.0f64);
    for (k, w) in weights.iter_mut().enumerate() {
        *w = 0.0;
        let Some(j) = neighbour(g, i, k) else {
            continue;
        };
        if filled[j].is_nan() || filled[j] >= filled[i] {
            continue;
        }
        let t = f64::from(filled[i] - filled[j]) / reach(k);
        let wk = t.powf(p);
        *w = wk;
        sum += wk;
        sum_t += wk * t;
    }
    if sum > 0.0 {
        for w in weights.iter_mut() {
            *w /= sum;
        }
        Some(sum_t / sum)
    } else {
        None
    }
}

/// Celdas que drenan por cada celda (ella misma incluida) con el reparto de Freeman (1991): el agua
/// de una celda baja por todas sus vecinas más bajas, en proporción a su pendiente elevada a `p`. Se
/// recorre el orden de la inundación al revés (de aguas arriba a aguas abajo), y donde una celda no
/// tiene vecinas más bajas (un llano o un hoyo rellenado) sigue el camino de vuelta de la
/// inundación, como en D8.
pub(crate) fn accumulate_fd8(g: &Grid, d: &Drainage, p: f64) -> Result<Vec<f32>> {
    let n = g.data.len();
    let mut acc: Vec<f32> = g.data.iter().map(|v| f32::from(u8::from(!v.is_nan()))).collect();
    let mut w = [0.0f64; 8];
    for (m, &i) in d.order.iter().rev().enumerate() {
        if m.is_multiple_of(1 << 20) {
            crate::check_cancel()?;
        }
        let i = i as usize;
        let a = acc[i];
        if fd8_weights(g, &d.filled, i, p, &mut w).is_some() {
            for (k, wk) in w.iter().enumerate() {
                if *wk > 0.0
                    && let Some(j) = neighbour(g, i, k)
                {
                    acc[j] += a * *wk as f32;
                }
            }
        } else if d.dir[i] != NONE
            && let Some(j) = neighbour(g, i, usize::from(d.dir[i]))
        {
            acc[j] += a;
        }
    }
    debug_assert_eq!(acc.len(), n);
    Ok(acc)
}

/// Superficie drenada por cada celda, m², con las opciones dadas: D8 o reparto multidireccional, y
/// el desbaste previo si se pide.
pub fn flow_accumulation_with(g: &Grid, z: f64, o: &Opts) -> Result<Grid> {
    let surface = o.surface(g, z)?;
    let a = g.cell * g.cell;
    let mut out = g.like();
    match o.flow {
        Flow::D8 => {
            let d = drainage(&surface, z)?;
            let (acc, _) = accumulate(&surface, &d.dir);
            for (o, (n, v)) in out.data.iter_mut().zip(acc.iter().zip(&g.data)) {
                if !v.is_nan() {
                    *o = (f64::from(*n) * a) as f32;
                }
            }
        }
        Flow::Fd8 { exponent } => {
            check_exponent(exponent)?;
            let d = drainage_ordered(&surface, z)?;
            let acc = accumulate_fd8(&surface, &d, exponent)?;
            for (o, (n, v)) in out.data.iter_mut().zip(acc.iter().zip(&g.data)) {
                if !v.is_nan() {
                    *o = (f64::from(*n) * a) as f32;
                }
            }
        }
    }
    Ok(out)
}

fn check_exponent(p: f64) -> Result<()> {
    if !(0.5..=10.0).contains(&p) {
        return Err(Error::Param(
            "el exponente del reparto de flujo debe estar entre 0,5 y 10".into(),
        ));
    }
    Ok(())
}

/// `ln(a / tan β)` con las opciones dadas. Con el reparto multidireccional, `a` es la superficie
/// drenada por metro de curva de nivel que sale del reparto de Freeman y `tan β` la media de las
/// pendientes de las vecinas más bajas ponderada por el mismo reparto.
pub fn wetness_with(g: &Grid, z: f64, o: &Opts) -> Result<Grid> {
    let Flow::Fd8 { exponent } = o.flow else {
        let surface = o.surface(g, z)?;
        return wetness(&surface, z).map(|mut w| {
            for (x, v) in w.data.iter_mut().zip(&g.data) {
                if v.is_nan() {
                    *x = f32::NAN;
                }
            }
            w
        });
    };
    check_exponent(exponent)?;
    let surface = o.surface(g, z)?;
    let d = drainage_ordered(&surface, z)?;
    let acc = accumulate_fd8(&surface, &d, exponent)?;
    let cell = g.cell;
    let mut out = g.like();
    out.data.par_iter_mut().enumerate().for_each(|(i, o)| {
        if g.data[i].is_nan() {
            return;
        }
        let mut w = [0.0f64; 8];
        let tan = match fd8_weights(&surface, &d.filled, i, exponent, &mut w) {
            Some(t) => t / cell,
            None => match d.dir[i] {
                NONE => 0.0,
                k => neighbour(&surface, i, usize::from(k)).map_or(0.0, |j| {
                    f64::from(d.filled[i] - d.filled[j]) / (reach(usize::from(k)) * cell)
                }),
            },
        }
        .max(0.001);
        let a = f64::from(acc[i]) * cell;
        *o = (a / tan).ln() as f32;
    });
    Ok(out)
}

// ------------------------------------------------------------------------------------------ HAND

/// Altura de cada celda sobre el cauce al que drena (HAND, Nobre et al., 2011): se sigue el agua
/// (direcciones D8, con las depresiones tratadas según `o`) hasta la primera celda de la red de
/// cauces (las que recogen al menos `area` m²) y se resta su altura de la de la celda, medidas las
/// dos en el MDT original. Las celdas del cauce valen 0 y las que salen del mapa sin encontrar un
/// cauce quedan vacías. El reparto multidireccional no cambia el resultado: el camino que se
/// sigue es el de mayor descenso.
pub fn hand(g: &Grid, z: f64, area: f64, o: &Opts) -> Result<Grid> {
    let t = threshold_cells(g, area)?;
    let surface = o.surface(g, z)?;
    let d = drainage(&surface, z)?;
    let (acc, order) = accumulate(&surface, &d.dir);
    let n = g.data.len();
    let stream = |i: usize| acc[i] >= t && !g.data[i].is_nan();
    // aguas abajo primero: la celda de abajo ya sabe a qué cauce llega
    let mut target = vec![u32::MAX; n];
    for &i in order.iter().rev() {
        let i = i as usize;
        if stream(i) {
            target[i] = i as u32;
        } else if d.dir[i] != NONE
            && let Some(j) = neighbour(&surface, i, usize::from(d.dir[i]))
        {
            target[i] = target[j];
        }
    }
    let mut out = g.like();
    for i in 0..n {
        if g.data[i].is_nan() || target[i] == u32::MAX {
            continue;
        }
        let low = g.data[target[i] as usize];
        if !low.is_nan() {
            out.data[i] = ((f64::from(g.data[i]) - f64::from(low)) * z).max(0.0) as f32;
        }
    }
    Ok(out)
}

/// Como [`streams`], con las opciones de depresiones.
pub fn streams_with(g: &Grid, z: f64, area: f64, o: &Opts) -> Result<Grid> {
    let surface = o.surface(g, z)?;
    streams(&surface, z, area).map(|s| mask_like(g, s))
}

/// Como [`subbasins`], con las opciones de depresiones.
pub fn subbasins_with(g: &Grid, z: f64, area: f64, o: &Opts) -> Result<Grid> {
    let surface = o.surface(g, z)?;
    subbasins(&surface, z, area).map(|s| mask_like(g, s))
}

/// Deja vacías las celdas que lo estaban en `g` (el desbaste no crea ni quita celdas, pero así es
/// explícito).
fn mask_like(g: &Grid, mut s: Grid) -> Grid {
    for (x, v) in s.data.iter_mut().zip(&g.data) {
        if v.is_nan() {
            *x = f32::NAN;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&[f32]]) -> Result<Grid> {
        let mut g = Grid::new(0.0, 0.0, 1.0, rows[0].len(), rows.len())?;
        for (r, row) in rows.iter().enumerate() {
            g.data[r * rows[0].len()..(r + 1) * rows[0].len()].copy_from_slice(row);
        }
        Ok(g)
    }

    #[test]
    fn a_pit_is_filled_to_its_lowest_exit() -> Result<()> {
        let g = grid(&[
            &[9., 9., 9., 9., 9.],
            &[9., 5., 5., 5., 9.],
            &[9., 5., 1., 5., 3.],
            &[9., 5., 5., 5., 9.],
            &[9., 9., 9., 9., 9.],
        ])?;
        let d = drainage(&g, 1.0)?;
        // el cuenco desborda por el 3 del borde este
        assert_eq!(d.filled[2 * 5 + 2], 5.0);
        assert_eq!(d.filled[2 * 5 + 4], 3.0);
        let depth = fill_depth(&g, 1.0)?;
        assert_eq!(depth.data[2 * 5 + 2], 4.0);
        assert_eq!(depth.data[0], 0.0);
        Ok(())
    }

    #[test]
    fn every_cell_drains_to_the_outlet_and_nothing_loops() -> Result<()> {
        // una cuenca llana con una sola salida
        let mut g = Grid::new(0.0, 0.0, 1.0, 12, 9)?;
        g.data.fill(5.0);
        g.data[4 * 12 + 11] = 4.0;
        let d = drainage(&g, 1.0)?;
        let (acc, order) = accumulate(&g, &d.dir);
        assert_eq!(order.len(), g.data.len(), "a loop leaves cells unvisited");
        // toda la superficie sale por el borde de la rejilla
        let out: u32 = (0..g.data.len())
            .filter(|i| d.dir[*i] == NONE)
            .map(|i| acc[i])
            .sum();
        assert_eq!(out as usize, g.data.len());
        Ok(())
    }

    #[test]
    fn a_v_valley_collects_its_slopes() -> Result<()> {
        // altura = |x - 5| + 0,1 y: el agua corre hasta el eje x = 5 y baja hasta y = 0
        let mut g = Grid::new(0.0, 0.0, 2.0, 11, 11)?;
        for r in 0..11 {
            for c in 0..11 {
                g.data[r * 11 + c] = ((c as f32 - 5.0).abs()) + 0.1 * (10 - r) as f32;
            }
        }
        let acc = flow_accumulation(&g, 1.0)?;
        // la celda del eje en la última fila ha drenado la mayor parte del mapa (celda de 4 m²)
        let axis = acc.data[10 * 11 + 5];
        let side = acc.data[10 * 11 + 1];
        assert!(axis > 30.0 * 4.0, "{axis}");
        assert!(axis > 5.0 * side, "{axis} {side}");
        let s = streams(&g, 1.0, 4.0 * 20.0)?;
        assert_eq!(s.data[10 * 11 + 5], 1.0);
        assert!(s.data[10 * 11 + 1].is_nan());
        let w = wetness(&g, 1.0)?;
        assert!(w.data[10 * 11 + 5] > w.data[5 * 11 + 1]);
        Ok(())
    }

    #[test]
    fn subbasins_split_at_confluences() -> Result<()> {
        // dos valles (x = 2 y x = 8) que se unen a un tronco en la fila de abajo
        let mut g = Grid::new(0.0, 0.0, 1.0, 11, 12)?;
        for r in 0..12 {
            for c in 0..11 {
                let to_axis = ((c as f32 - 2.0).abs()).min((c as f32 - 8.0).abs());
                g.data[r * 11 + c] = if r == 11 {
                    0.5 * (c as f32 - 5.0).abs()
                } else {
                    1.0 + to_axis + 0.5 * (10 - r) as f32
                };
            }
        }
        let b = subbasins(&g, 1.0, 12.0)?;
        let left = b.data[6 * 11 + 2];
        let right = b.data[6 * 11 + 8];
        assert!(left.is_finite() && right.is_finite());
        assert_ne!(left, right);
        // una celda de ladera pertenece al tramo que tiene al lado
        assert_eq!(b.data[6 * 11 + 1], left);
        assert_eq!(b.data[6 * 11 + 9], right);
        Ok(())
    }

    fn dome(n: usize) -> Result<Grid> {
        // una loma suave: el agua se reparte hacia todos los lados
        let mut g = Grid::new(0.0, 0.0, 1.0, n, n)?;
        let c = (n as f32 - 1.0) / 2.0;
        for r in 0..n {
            for k in 0..n {
                let d2 = (k as f32 - c).powi(2) + (r as f32 - c).powi(2);
                g.data[r * n + k] = 20.0 - 0.05 * d2;
            }
        }
        Ok(g)
    }

    #[test]
    fn fd8_conserves_the_water_and_spreads_it_where_d8_does_not() -> Result<()> {
        let g = dome(31)?;
        let d = drainage_ordered(&g, 1.0)?;
        assert_eq!(d.order.len(), g.data.len(), "el orden recorre todas las celdas");
        let acc = accumulate_fd8(&g, &d, FREEMAN_EXPONENT)?;
        // lo que sale del mapa (las celdas sin vecina más baja que no siguen a ninguna) es toda la
        // superficie de la loma
        let mut w = [0.0f64; 8];
        let out: f64 = (0..g.data.len())
            .filter(|&i| {
                fd8_weights(&g, &d.filled, i, FREEMAN_EXPONENT, &mut w).is_none() && d.dir[i] == NONE
            })
            .map(|i| f64::from(acc[i]))
            .sum();
        assert!((out - g.data.len() as f64).abs() < 0.5, "{out}");
        // D8 junta el agua en pocas filas; con el reparto multidireccional el máximo es menor
        let (d8, _) = accumulate(&g, &drainage(&g, 1.0)?.dir);
        let (max8, maxf) = (
            f64::from(*d8.iter().max().unwrap_or(&0)),
            f64::from(acc.iter().copied().fold(0.0, f32::max)),
        );
        assert!(maxf < max8, "fd8 {maxf} d8 {max8}");
        Ok(())
    }

    #[test]
    fn fd8_matches_d8_in_a_channel_of_one_cell() -> Result<()> {
        // un canal hondo en el que el agua solo tiene una salida más baja
        let mut g = Grid::new(0.0, 0.0, 1.0, 9, 9)?;
        for r in 0..9 {
            for c in 0..9 {
                g.data[r * 9 + c] = if c == 4 { 1.0 + 0.1 * (8 - r) as f32 } else { 50.0 + (c as f32 - 4.0).abs() };
            }
        }
        let a = flow_accumulation_with(&g, 1.0, &Opts::default())?;
        let b = flow_accumulation_with(
            &g,
            1.0,
            &Opts {
                flow: Flow::Fd8 { exponent: FREEMAN_EXPONENT },
                breach: None,
            },
        )?;
        assert!((a.data[8 * 9 + 4] - b.data[8 * 9 + 4]).abs() < 1e-3);
        Ok(())
    }

    #[test]
    fn a_pit_in_a_valley_is_breached_not_filled_to_the_rim() -> Result<()> {
        // un valle que baja hacia el este (1 m por celda), con un terraplén de 3 m en la columna 10
        // y una depresión de una celda, de 4 m, justo antes de él, en el eje
        let mut g = Grid::new(0.0, 0.0, 1.0, 21, 9)?;
        for r in 0..9 {
            for c in 0..21 {
                g.data[r * 21 + c] = 20.0 - c as f32 + (r as f32 - 4.0).abs() * 2.0;
            }
        }
        for r in 0..9 {
            g.data[r * 21 + 10] += 3.0;
        }
        let p = 4 * 21 + 9;
        g.data[p] -= 4.0;
        let rim = fill_depth(&g, 1.0)?.data[p];
        assert!(rim > 5.0, "rellenar la sube hasta el borde del terraplén: {rim}");
        let b = breach(&g, 1.0, &Breach { max_depth: 8.0, max_length: 10 })?;
        // nunca se sube una celda y solo cambian las del canal hacia el este
        let changed: Vec<usize> = (0..g.data.len()).filter(|&i| b.data[i] < g.data[i]).collect();
        assert!(!changed.is_empty() && changed.len() <= 5, "{} celdas", changed.len());
        assert!((0..g.data.len()).all(|i| b.data[i] <= g.data[i]));
        assert!(changed.iter().all(|&i| i / 21 == 4 && i % 21 > 9), "{changed:?}");
        // la depresión ya tiene salida: una vecina más baja, y lo que habría que rellenar es nada
        assert!((0..8).any(|k| neighbour(&b, p, k).is_some_and(|j| b.data[j] < b.data[p])));
        assert!(fill_depth(&b, 1.0)?.data[p] < 0.5, "{}", fill_depth(&b, 1.0)?.data[p]);
        // el MDT corregido no tiene depresiones: ninguna celda baja de lo que el agua alcanza
        let fixed = breached_filled(&g, 1.0, &Breach { max_depth: 8.0, max_length: 10 })?;
        assert!(fixed.data[p] <= b.data[p] + 0.5);
        Ok(())
    }

    #[test]
    fn a_pit_beyond_the_limits_is_left_for_the_fill() -> Result<()> {
        // una depresión en el centro de una meseta de 30 m; las salidas están a 10 celdas y 10 m más
        // abajo, y la nube no tiene bordes cerca en vertical
        let mut g = Grid::new(0.0, 0.0, 1.0, 21, 41)?;
        g.data.fill(30.0);
        g.data[20 * 21 + 10] = 20.0;
        // con una profundidad máxima de 3 m no se atraviesan los 10 m de roca
        let b = breach(&g, 1.0, &Breach { max_depth: 3.0, max_length: 15 })?;
        assert_eq!(b.data, g.data);
        // con una longitud máxima de 5 celdas no se llega al borde
        let b = breach(&g, 1.0, &Breach { max_depth: 20.0, max_length: 5 })?;
        assert_eq!(b.data, g.data);
        Ok(())
    }

    #[test]
    fn hand_is_the_height_over_the_stream_the_cell_drains_to() -> Result<()> {
        // altura = |x - 5| + 0,1 (10 - y): el cauce es el eje x = 5
        let mut g = Grid::new(0.0, 0.0, 2.0, 11, 11)?;
        for r in 0..11 {
            for c in 0..11 {
                g.data[r * 11 + c] = ((c as f32 - 5.0).abs()) + 0.1 * (10 - r) as f32;
            }
        }
        let h = hand(&g, 1.0, 4.0 * 12.0, &Opts::default())?;
        // en el cauce vale 0, y en la ladera la distancia al eje (1 m de altura por celda)
        assert_eq!(h.data[5 * 11 + 5], 0.0);
        assert!((h.data[5 * 11 + 1] - 4.0).abs() < 1e-4, "{}", h.data[5 * 11 + 1]);
        assert!((h.data[5 * 11 + 9] - 4.0).abs() < 1e-4);
        assert!(h.data[5 * 11 + 1] > h.data[5 * 11 + 3]);
        Ok(())
    }
}

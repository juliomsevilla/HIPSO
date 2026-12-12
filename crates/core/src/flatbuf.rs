//! Lo mínimo de FlatBuffers (Google) que hace falta para FlatGeobuf: un lector de tablas, cadenas y
//! vectores, y un constructor. Cada acceso del lector comprueba los límites del búfer y devuelve
//! `None` ante un archivo que no cuadra, porque estos archivos llegan de fuera.
//!
//! Formato: un búfer empieza con el desplazamiento (u32) de su tabla raíz; cada tabla empieza con
//! un i32 que dice dónde está su tabla de campos (vtable), que guarda el desplazamiento de cada
//! campo desde el principio de la tabla (0: ausente); cadenas y vectores empiezan con su longitud
//! (u32). Todo en little endian.

#[derive(Clone, Copy)]
pub struct Table<'a> {
    buf: &'a [u8],
    pos: usize,
}

fn rd<const N: usize>(buf: &[u8], at: usize) -> Option<[u8; N]> {
    buf.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    rd::<2>(b, at).map(u16::from_le_bytes)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    rd::<4>(b, at).map(u32::from_le_bytes)
}

impl<'a> Table<'a> {
    /// La tabla raíz de un búfer.
    pub fn root(buf: &'a [u8]) -> Option<Table<'a>> {
        let off = u32_at(buf, 0)? as usize;
        Self::at(buf, off)
    }

    fn at(buf: &'a [u8], pos: usize) -> Option<Table<'a>> {
        (pos.checked_add(4)? <= buf.len()).then_some(Table { buf, pos })
    }

    /// Dónde está el valor del campo `id`, si lo tiene.
    fn field(&self, id: usize) -> Option<usize> {
        let soff = i32::from_le_bytes(rd::<4>(self.buf, self.pos)?) as i64;
        let vt = usize::try_from(self.pos as i64 - soff).ok()?;
        let vt_len = u16_at(self.buf, vt)? as usize;
        let slot = 4 + 2 * id;
        if slot + 2 > vt_len {
            return None;
        }
        let off = u16_at(self.buf, vt + slot)? as usize;
        (off != 0).then(|| self.pos + off)
    }

    pub fn u8(&self, id: usize, default: u8) -> u8 {
        self.field(id)
            .and_then(|p| self.buf.get(p).copied())
            .unwrap_or(default)
    }

    pub fn bool(&self, id: usize, default: bool) -> bool {
        self.u8(id, u8::from(default)) != 0
    }

    pub fn u16(&self, id: usize, default: u16) -> u16 {
        self.field(id)
            .and_then(|p| u16_at(self.buf, p))
            .unwrap_or(default)
    }

    pub fn i32(&self, id: usize, default: i32) -> i32 {
        self.field(id)
            .and_then(|p| rd::<4>(self.buf, p))
            .map_or(default, i32::from_le_bytes)
    }

    pub fn u64(&self, id: usize, default: u64) -> u64 {
        self.field(id)
            .and_then(|p| rd::<8>(self.buf, p))
            .map_or(default, u64::from_le_bytes)
    }

    /// Adonde apunta el desplazamiento guardado en la posición `p`.
    fn follow(&self, p: usize) -> Option<usize> {
        p.checked_add(u32_at(self.buf, p)? as usize)
    }

    pub fn string(&self, id: usize) -> Option<&'a str> {
        let sp = self.follow(self.field(id)?)?;
        let len = u32_at(self.buf, sp)? as usize;
        let bytes = self.buf.get(sp + 4..(sp + 4).checked_add(len)?)?;
        std::str::from_utf8(bytes).ok()
    }

    pub fn vector(&self, id: usize) -> Option<Vector<'a>> {
        let vp = self.follow(self.field(id)?)?;
        let len = u32_at(self.buf, vp)? as usize;
        Some(Vector {
            buf: self.buf,
            start: vp + 4,
            len,
        })
    }

    pub fn table(&self, id: usize) -> Option<Table<'a>> {
        Self::at(self.buf, self.follow(self.field(id)?)?)
    }
}

#[derive(Clone, Copy)]
pub struct Vector<'a> {
    buf: &'a [u8],
    start: usize,
    len: usize,
}

impl<'a> Vector<'a> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Los bytes del vector, si es de `u8` y cabe en el búfer.
    pub fn bytes(&self) -> Option<&'a [u8]> {
        self.buf.get(self.start..self.start.checked_add(self.len)?)
    }

    fn fits(&self, size: usize) -> bool {
        self.len
            .checked_mul(size)
            .and_then(|n| self.start.checked_add(n))
            .is_some_and(|end| end <= self.buf.len())
    }

    pub fn f64_at(&self, i: usize) -> Option<f64> {
        (i < self.len)
            .then(|| rd::<8>(self.buf, self.start + 8 * i).map(f64::from_le_bytes))
            .flatten()
    }

    pub fn u32_at(&self, i: usize) -> Option<u32> {
        (i < self.len)
            .then(|| u32_at(self.buf, self.start + 4 * i))
            .flatten()
    }

    /// Todos los elementos como `f64`, o `None` si el vector se sale del búfer.
    pub fn f64s(&self) -> Option<Vec<f64>> {
        if !self.fits(8) {
            return None;
        }
        (0..self.len).map(|i| self.f64_at(i)).collect()
    }

    pub fn u32s(&self) -> Option<Vec<u32>> {
        if !self.fits(4) {
            return None;
        }
        (0..self.len).map(|i| self.u32_at(i)).collect()
    }

    pub fn table_at(&self, i: usize) -> Option<Table<'a>> {
        if i >= self.len {
            return None;
        }
        let p = self.start.checked_add(4 * i)?;
        Table::at(self.buf, p.checked_add(u32_at(self.buf, p)? as usize)?)
    }
}

/// Un constructor que escribe de atrás hacia delante, como el de Google: guarda los bytes en orden
/// inverso y los da la vuelta al terminar. Una posición («desde el final») es cuántos bytes hay
/// escritos tras ella.
pub struct Builder {
    buf: Vec<u8>,
    min_align: usize,
    fields: Vec<(usize, usize)>,
    table_start: usize,
}

impl Default for Builder {
    fn default() -> Self {
        Self::new()
    }
}

impl Builder {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
            min_align: 1,
            fields: Vec::new(),
            table_start: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Rellena para que, tras escribir `additional` bytes más, la posición sea múltiplo de `size`.
    fn prep(&mut self, size: usize, additional: usize) {
        self.min_align = self.min_align.max(size);
        let pad = (!(self.buf.len() + additional)).wrapping_add(1) & (size - 1);
        self.buf.resize(self.buf.len() + pad, 0);
    }

    fn put(&mut self, le: &[u8]) {
        self.buf.extend(le.iter().rev());
    }

    pub fn push_u8(&mut self, v: u8) {
        self.put(&[v]);
    }

    pub fn push_u16(&mut self, v: u16) {
        self.prep(2, 0);
        self.put(&v.to_le_bytes());
    }

    pub fn push_u32(&mut self, v: u32) {
        self.prep(4, 0);
        self.put(&v.to_le_bytes());
    }

    pub fn push_u64(&mut self, v: u64) {
        self.prep(8, 0);
        self.put(&v.to_le_bytes());
    }

    /// Un desplazamiento hacia lo ya escrito en `target`.
    pub fn push_offset(&mut self, target: usize) {
        self.prep(4, 0);
        let v = (self.buf.len() + 4 - target) as u32;
        self.put(&v.to_le_bytes());
    }

    pub fn string(&mut self, s: &str) -> usize {
        self.prep(4, s.len() + 1);
        self.buf.push(0);
        self.put(s.as_bytes());
        self.push_u32(s.len() as u32);
        self.buf.len()
    }

    pub fn vec_u8(&mut self, v: &[u8]) -> usize {
        self.prep(4, v.len());
        self.put(v);
        self.push_u32(v.len() as u32);
        self.buf.len()
    }

    pub fn vec_u32(&mut self, v: &[u32]) -> usize {
        self.prep(4, 4 * v.len());
        for x in v.iter().rev() {
            self.put(&x.to_le_bytes());
        }
        self.push_u32(v.len() as u32);
        self.buf.len()
    }

    pub fn vec_f64(&mut self, v: &[f64]) -> usize {
        self.prep(4, 8 * v.len());
        self.prep(8, 8 * v.len());
        for x in v.iter().rev() {
            self.put(&x.to_le_bytes());
        }
        self.push_u32(v.len() as u32);
        self.buf.len()
    }

    pub fn vec_offsets(&mut self, targets: &[usize]) -> usize {
        self.prep(4, 4 * targets.len());
        for t in targets.iter().rev() {
            self.push_offset(*t);
        }
        self.push_u32(targets.len() as u32);
        self.buf.len()
    }

    pub fn start_table(&mut self) {
        self.fields.clear();
        self.table_start = self.buf.len();
    }

    pub fn add_u8(&mut self, id: usize, v: u8, default: u8) {
        if v != default {
            self.push_u8(v);
            self.fields.push((id, self.buf.len()));
        }
    }

    pub fn add_u16(&mut self, id: usize, v: u16, default: u16) {
        if v != default {
            self.push_u16(v);
            self.fields.push((id, self.buf.len()));
        }
    }

    pub fn add_i32(&mut self, id: usize, v: i32, default: i32) {
        if v != default {
            self.prep(4, 0);
            self.put(&v.to_le_bytes());
            self.fields.push((id, self.buf.len()));
        }
    }

    pub fn add_u64(&mut self, id: usize, v: u64, default: u64) {
        if v != default {
            self.push_u64(v);
            self.fields.push((id, self.buf.len()));
        }
    }

    pub fn add_offset(&mut self, id: usize, target: usize) {
        self.push_offset(target);
        self.fields.push((id, self.buf.len()));
    }

    /// Cierra la tabla y devuelve su posición.
    pub fn end_table(&mut self) -> usize {
        self.prep(4, 0);
        self.put(&0i32.to_le_bytes());
        let object = self.buf.len();
        let size = object - self.table_start;
        let n = self.fields.iter().map(|f| f.0 + 1).max().unwrap_or(0);
        let mut slots = vec![0u16; n];
        for (id, at) in &self.fields {
            slots[*id] = (object - at) as u16;
        }
        for s in slots.iter().rev() {
            self.push_u16(*s);
        }
        self.push_u16(size as u16);
        self.push_u16((4 + 2 * n) as u16);
        let vtable = self.buf.len();
        // la tabla de campos está antes que la tabla: el desplazamiento se resta
        let soff = (vtable - object) as i32;
        let bytes = soff.to_le_bytes();
        for (k, b) in bytes.iter().enumerate() {
            self.buf[object - 4 + k] = bytes[3 - k];
            let _ = b;
        }
        object
    }

    /// Termina el búfer con `root` como tabla raíz y lo devuelve, con el tamaño por delante.
    pub fn finish_prefixed(mut self, root: usize) -> Vec<u8> {
        self.prep(self.min_align.max(4), 8);
        self.push_offset(root);
        let size = self.buf.len() as u32;
        self.push_u32(size);
        self.buf.reverse();
        self.buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_builder_writes_the_reader_reads() {
        let mut b = Builder::new();
        let name = b.string("hola, ñandú");
        let coords = b.vec_f64(&[1.5, -2.25, 3.0]);
        let ends = b.vec_u32(&[2, 5]);
        let raw = b.vec_u8(&[9, 8, 7]);
        b.start_table();
        b.add_offset(0, name);
        b.add_offset(1, coords);
        b.add_u8(2, 6, 0);
        b.add_u8(3, 0, 0);
        b.add_u64(4, 123_456_789_012, 0);
        b.add_offset(5, ends);
        b.add_u16(6, 16, 16);
        b.add_i32(7, -5, -1);
        b.add_offset(8, raw);
        let t = b.end_table();
        let bytes = b.finish_prefixed(t);
        let size = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        assert_eq!(size, bytes.len() - 4);
        let root = Table::root(&bytes[4..]).unwrap();
        assert_eq!(root.string(0), Some("hola, ñandú"));
        assert_eq!(root.vector(1).unwrap().f64s(), Some(vec![1.5, -2.25, 3.0]));
        assert_eq!(root.u8(2, 0), 6);
        assert_eq!(root.u8(3, 7), 7);
        assert_eq!(root.u64(4, 0), 123_456_789_012);
        assert_eq!(root.vector(5).unwrap().u32s(), Some(vec![2, 5]));
        assert_eq!(root.u16(6, 16), 16);
        assert_eq!(root.i32(7, -1), -5);
        assert_eq!(root.vector(8).unwrap().bytes(), Some(&[9u8, 8, 7][..]));
        assert!(root.string(20).is_none());
    }

    #[test]
    fn tables_inside_vectors_and_alignment() {
        let mut b = Builder::new();
        let mut kids = Vec::new();
        for i in 0..3u64 {
            let s = b.string(&format!("col{i}"));
            b.start_table();
            b.add_offset(0, s);
            b.add_u8(1, i as u8 + 1, 0);
            kids.push(b.end_table());
        }
        let v = b.vec_offsets(&kids);
        b.start_table();
        b.add_offset(0, v);
        b.add_u64(1, 42, 0);
        let t = b.end_table();
        let bytes = b.finish_prefixed(t);
        assert_eq!(bytes.len() % 8, 0);
        let root = Table::root(&bytes[4..]).unwrap();
        let cols = root.vector(0).unwrap();
        assert_eq!(cols.len(), 3);
        for i in 0..3 {
            let c = cols.table_at(i).unwrap();
            assert_eq!(c.string(0), Some(format!("col{i}").as_str()));
            assert_eq!(c.u8(1, 0), i as u8 + 1);
        }
        assert!(cols.table_at(3).is_none());
        assert_eq!(root.u64(1, 0), 42);
    }

    #[test]
    fn a_truncated_or_garbled_buffer_gives_none_and_never_panics() {
        let mut b = Builder::new();
        let s = b.string("abc");
        let v = b.vec_f64(&[1.0, 2.0]);
        b.start_table();
        b.add_offset(0, s);
        b.add_offset(1, v);
        let t = b.end_table();
        let bytes = b.finish_prefixed(t);
        let body = &bytes[4..];
        for cut in 0..body.len() {
            if let Some(r) = Table::root(&body[..cut]) {
                let _ = r.string(0);
                let _ = r.vector(1).and_then(|v| v.f64s());
            }
        }
        let mut junk = body.to_vec();
        for k in 0..junk.len() {
            let keep = junk[k];
            junk[k] = 0xFF;
            if let Some(r) = Table::root(&junk) {
                let _ = r.string(0);
                let _ = r.vector(1).and_then(|v| v.f64s());
                let _ = r.table(1);
            }
            junk[k] = keep;
        }
    }
}

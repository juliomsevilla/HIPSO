//! Lectura de texto escrito por el usuario.

/// Las líneas de `s`, separadas por `\n`, `\r\n` o `\r` solo: las hojas de cálculo exportan como
/// «CSV (Macintosh)» con CR, y `str::lines` las leería como una sola línea.
pub fn lines(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let Some(i) = rest.find(['\r', '\n']) else {
            return Some(std::mem::take(&mut rest));
        };
        let line = &rest[..i];
        let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[i + skip..];
        Some(line)
    })
}

#[cfg(test)]
mod tests {
    use super::lines;

    #[test]
    fn every_line_ending_gives_the_same_lines() {
        for sep in ["\n", "\r\n", "\r"] {
            let t = format!("a,b{sep}1,2{sep}3,4{sep}");
            assert_eq!(lines(&t).collect::<Vec<_>>(), ["a,b", "1,2", "3,4"]);
        }
        assert_eq!(lines("x\r\r y").collect::<Vec<_>>(), ["x", "", " y"]);
        assert_eq!(lines("").count(), 0);
    }
}

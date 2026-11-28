//! Consultas SQL sobre las capas y tablas cargadas, estadísticas por grupos y tablas dinámicas.
//!
//! Se entiende un subconjunto de `SELECT` que cubre lo que se hace con tablas de atributos:
//!
//! ```text
//! SELECT [DISTINCT] columna [AS nombre], …
//! FROM "capa" [AS alias] [[INNER | LEFT] JOIN "otra" [AS alias] ON a.clave = b.clave]…
//! [WHERE condición] [GROUP BY expresión, …] [HAVING condición]
//! [ORDER BY expresión [ASC | DESC], …] [LIMIT n]
//! ```
//!
//! Las condiciones y las columnas son expresiones de la calculadora de campos (`fieldcalc`): se
//! pueden usar sus variables (`$area`, `$length`…), sus funciones y las funciones espaciales y de
//! relación; los agregados son `count`, `sum`, `avg`, `min`, `max`, `stddev`, `variance`, `median` y
//! `group_concat`. Los nombres de capa con espacios o signos se escriben entre comillas dobles. Una
//! columna `geometry` (o `*` con una sola tabla) lleva la geometría de la primera tabla al
//! resultado, que entonces es una capa.
//!
//! El `JOIN` por igualdad (`a.x = b.y`) usa una tabla de claves y vale para relaciones de uno a
//! muchos (cada fila de la tabla de la izquierda se repite por cada fila relacionada). Otra
//! condición se evalúa por pares, con un límite de pares.

use std::collections::HashMap;

use crate::exprenv::{Env, key_of};
use crate::fieldcalc::{self, V};
use crate::fieldtype::FieldType;
use crate::view::{Feature, GeomKind, VectorData};
use crate::{Error, Result};

/// El mayor número de pares que se prueban en un `JOIN` que no es por igualdad.
const MAX_PAIRS: usize = 2_000_000;

fn bad(m: impl Into<String>) -> Error {
    Error::Param(m.into())
}

/// El resultado de una consulta: una tabla y, si la consulta pidió la geometría, de qué capa y de
/// qué fila de ella viene la de cada fila.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub fields: Vec<String>,
    pub types: Vec<FieldType>,
    pub text: Vec<Vec<String>>,
    /// El índice de la capa del entorno cuya geometría se lleva y, por fila, la de esa capa.
    pub geometry: Option<(usize, Vec<Option<usize>>)>,
}

impl Table {
    pub fn rows(&self) -> usize {
        self.text.len()
    }

    /// El resultado como CSV (campos entre comillas cuando hace falta).
    pub fn to_csv(&self) -> String {
        let q = |s: &str| {
            if s.contains([',', '"', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
        };
        let mut out = self.fields.iter().map(|f| q(f)).collect::<Vec<_>>().join(",");
        out.push('\n');
        for r in &self.text {
            // una fila de una sola celda vacía sería una línea en blanco, que casi todo lector de
            // CSV se salta: va entre comillas
            if matches!(r.as_slice(), [only] if only.is_empty()) {
                out.push_str("\"\"\n");
                continue;
            }
            out.push_str(&r.iter().map(|c| q(c)).collect::<Vec<_>>().join(","));
            out.push('\n');
        }
        out
    }

    /// El resultado como capa vectorial, con la geometría que pidió la consulta (o sin ella, con
    /// los elementos vacíos, si no pidió ninguna).
    pub fn to_layer(&self, env: &Env) -> (VectorData, Option<GeomKind>) {
        let mut d = VectorData { fields: self.fields.clone(), types: self.types.clone(), text: self.text.clone(), ..VectorData::default() };
        d.num = self
            .text
            .iter()
            .map(|r| r.iter().map(|t| t.trim().parse::<f64>().unwrap_or(f64::NAN)).collect())
            .collect();
        let mut kind = None;
        match &self.geometry {
            Some((li, rows)) => {
                let l = env.layers[*li];
                kind = Some(l.kind);
                for r in rows {
                    d.features.push(Feature { parts: r.and_then(|k| l.data.features.get(k)).map(|f| f.parts.clone()).unwrap_or_default() });
                }
                d.polygons = l.kind == GeomKind::Polygon;
                d.points = l.kind == GeomKind::Point;
            }
            None => d.features = vec![Feature { parts: Vec::new() }; self.text.len()],
        }
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in d.features.iter().flat_map(|f| f.parts.iter().flatten()) {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        d.bounds = if b[0].is_finite() { b } else { [0.0; 4] };
        (d, kind)
    }
}

// ------------------------------------------------------------------------------------ análisis

/// Los límites de las cláusulas de nivel superior de una consulta: dónde empieza cada palabra
/// clave, sin mirar dentro de paréntesis ni de comillas.
fn top_level(sql: &str, words: &[&str]) -> Vec<(usize, usize, String)> {
    let b: Vec<char> = sql.chars().collect();
    let lower: Vec<char> = sql.to_lowercase().chars().collect();
    let (mut depth, mut i) = (0i32, 0usize);
    let mut out = Vec::new();
    let word_char = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
    while i < b.len() {
        match b[i] {
            '\'' | '"' => {
                let q = b[i];
                i += 1;
                while i < b.len() {
                    if b[i] == q {
                        if b.get(i + 1) == Some(&q) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
                continue;
            }
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 && (i == 0 || !word_char(b[i - 1])) {
            for w in words {
                let wc: Vec<char> = w.chars().collect();
                let end = i + wc.len();
                if end <= b.len() && lower[i..end] == wc[..] && !b.get(end).is_some_and(|c| word_char(*c)) {
                    out.push((i, end, (*w).to_string()));
                    i = end - 1;
                    break;
                }
            }
        }
        i += 1;
    }
    out
}

fn slice(sql: &str, from: usize, to: usize) -> String {
    sql.chars().skip(from).take(to.saturating_sub(from)).collect::<String>().trim().to_string()
}

/// Parte `texto` por las comas de nivel superior.
fn split_commas(text: &str) -> Vec<String> {
    let (mut depth, mut cur, mut out) = (0i32, String::new(), Vec::new());
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                cur.push(c);
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                cur.push(c);
            }
            (None, '(') => {
                depth += 1;
                cur.push(c);
            }
            (None, ')') => {
                depth -= 1;
                cur.push(c);
            }
            (None, ',') if depth == 0 => out.push(std::mem::take(&mut cur).trim().to_string()),
            (None, c) => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Quita las comillas de un nombre (`"capa"`, `'capa'`) y deja el resto.
fn unquote(s: &str) -> String {
    let t = s.trim();
    for q in ['"', '\''] {
        if t.len() >= 2 && t.starts_with(q) && t.ends_with(q) {
            return t[1..t.len() - 1].replace(&format!("{q}{q}"), &q.to_string());
        }
    }
    t.to_string()
}

struct TableRef {
    layer: usize,
    alias: String,
}

struct Join {
    left: bool,
    table: TableRef,
    on: String,
}

struct Select {
    distinct: bool,
    items: Vec<String>,
    from: TableRef,
    joins: Vec<Join>,
    filter: Option<String>,
    group: Vec<String>,
    having: Option<String>,
    order: Vec<(String, bool)>,
    limit: Option<usize>,
}

/// «"capa" AS alias» o «capa alias»: la capa del entorno y el nombre con que se la llama.
fn table_ref(env: &Env, text: &str) -> Result<TableRef> {
    let t = text.trim();
    let (name, rest) = if let Some(q) = t.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let end = t[1..].find(q).map_or(t.len(), |e| e + 2);
        (t[..end].to_string(), t[end..].trim().to_string())
    } else {
        match t.split_once(char::is_whitespace) {
            Some((n, r)) => (n.to_string(), r.trim().to_string()),
            None => (t.to_string(), String::new()),
        }
    };
    let name = unquote(&name);
    let layer = env.layer_index(&name).ok_or_else(|| {
        let have: Vec<&str> = env.layers.iter().map(|l| l.name).collect();
        bad(format!("no hay una capa «{name}» cargada (hay: {})", if have.is_empty() { "ninguna".to_string() } else { have.join(", ") }))
    })?;
    let rest = rest.strip_prefix("as ").or_else(|| rest.strip_prefix("AS ")).or_else(|| rest.strip_prefix("As ")).unwrap_or(&rest).trim();
    let alias = if rest.is_empty() { env.layers[layer].name.split(" · ").next().unwrap_or(&name).to_string() } else { unquote(rest) };
    Ok(TableRef { layer, alias })
}

fn parse_select(env: &Env, sql: &str) -> Result<Select> {
    let sql = sql.trim().trim_end_matches(';').trim();
    let marks = top_level(sql, &["select", "from", "where", "group by", "having", "order by", "limit"]);
    let at = |w: &str| marks.iter().find(|m| m.2 == w).map(|m| (m.0, m.1));
    let (s0, s1) = at("select").ok_or_else(|| bad("la consulta debe empezar por SELECT"))?;
    if s0 != 0 {
        return Err(bad("la consulta debe empezar por SELECT"));
    }
    let (f0, f1) = at("from").ok_or_else(|| bad("falta FROM: ¿de qué capa se consulta?"))?;
    let clause_end = |from_end: usize| marks.iter().filter(|m| m.0 >= from_end).map(|m| m.0).min().unwrap_or(sql.chars().count());
    let end_of = |w: &str| at(w).map(|(_, e)| (e, clause_end(e)));
    let items_text = slice(sql, s1, f0);
    let (distinct, items_text) = match items_text.strip_prefix("distinct ").or_else(|| items_text.strip_prefix("DISTINCT ")) {
        Some(r) => (true, r.trim().to_string()),
        None => (false, items_text),
    };
    let items = split_commas(&items_text);
    if items.is_empty() {
        return Err(bad("SELECT sin columnas"));
    }
    let from_text = slice(sql, f1, clause_end(f1));
    // la tabla de FROM y los JOIN
    let jmarks = top_level(&from_text, &["inner join", "left outer join", "left join", "join"]);
    let first_end = jmarks.first().map_or(from_text.chars().count(), |m| m.0);
    let from = table_ref(env, &slice(&from_text, 0, first_end))?;
    let mut joins = Vec::new();
    for (k, m) in jmarks.iter().enumerate() {
        let to = jmarks.get(k + 1).map_or(from_text.chars().count(), |n| n.0);
        let body = slice(&from_text, m.1, to);
        let on = top_level(&body, &["on"]);
        let (on0, on1) = on.first().map(|o| (o.0, o.1)).ok_or_else(|| bad("un JOIN necesita su condición ON"))?;
        joins.push(Join { left: m.2.starts_with("left"), table: table_ref(env, &slice(&body, 0, on0))?, on: slice(&body, on1, body.chars().count()) });
    }
    let clause = |w: &str| end_of(w).map(|(a, b)| slice(sql, a, b));
    let group = clause("group by").map(|g| split_commas(&g)).unwrap_or_default();
    let order = clause("order by")
        .map(|o| {
            split_commas(&o)
                .into_iter()
                .map(|e| {
                    let l = e.to_lowercase();
                    if l.ends_with(" desc") {
                        (e[..e.len() - 5].trim().to_string(), true)
                    } else if l.ends_with(" asc") {
                        (e[..e.len() - 4].trim().to_string(), false)
                    } else {
                        (e, false)
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let limit = match clause("limit") {
        Some(l) => Some(l.trim().parse::<usize>().map_err(|_| bad(format!("LIMIT espera un número entero, no «{l}»")))?),
        None => None,
    };
    Ok(Select { distinct, items, from, joins, filter: clause("where"), group, having: clause("having"), order, limit })
}

// ------------------------------------------------------------------------------------ ejecución

/// Una tabla de trabajo: las filas del `FROM` y los `JOIN` (para cada una, la fila de cada tabla o
/// ninguna en un `LEFT JOIN` sin pareja) y las columnas que ven las expresiones.
struct Work {
    refs: Vec<TableRef>,
    origin: Vec<Vec<Option<usize>>>,
}

fn field_pos(d: &VectorData, name: &str) -> Option<usize> {
    d.fields.iter().position(|f| f.trim().eq_ignore_ascii_case(name.trim()))
}

/// La columna de una referencia `alias.campo` o `campo`: la tabla y el campo.
fn locate(env: &Env, refs: &[TableRef], name: &str) -> Option<(usize, usize)> {
    let name = unquote(name);
    if let Some((a, f)) = name.split_once('.')
        && let Some(t) = refs.iter().position(|r| r.alias.eq_ignore_ascii_case(a.trim()))
        && let Some(c) = field_pos(env.layers[refs[t].layer].data, f)
    {
        return Some((t, c));
    }
    refs.iter().enumerate().find_map(|(t, r)| field_pos(env.layers[r.layer].data, &name).map(|c| (t, c)))
}

/// Construye la capa de trabajo para evaluar expresiones: cada campo de cada tabla como `alias.campo`
/// y, si no se repite, también como `campo`; la geometría es la de la primera tabla.
fn materialize(env: &Env, w: &Work) -> (VectorData, GeomKind) {
    let first = env.layers[w.refs[0].layer];
    let mut fields: Vec<String> = Vec::new();
    let mut cols: Vec<(usize, usize)> = Vec::new();
    for (t, r) in w.refs.iter().enumerate() {
        let d = env.layers[r.layer].data;
        for (c, f) in d.fields.iter().enumerate() {
            fields.push(format!("{}.{}", r.alias, f.trim()));
            cols.push((t, c));
        }
    }
    let qualified = fields.len();
    for (t, r) in w.refs.iter().enumerate() {
        let d = env.layers[r.layer].data;
        for (c, f) in d.fields.iter().enumerate() {
            if !fields[qualified..].iter().any(|x| x.eq_ignore_ascii_case(f.trim())) {
                fields.push(f.trim().to_string());
                cols.push((t, c));
            }
        }
    }
    let types: Vec<FieldType> = cols.iter().map(|(t, c)| env.layers[w.refs[*t].layer].data.field_type(*c)).collect();
    let mut d = VectorData { fields, types, ..VectorData::default() };
    for row in &w.origin {
        let text: Vec<String> = cols
            .iter()
            .map(|(t, c)| {
                row[*t]
                    .and_then(|k| env.layers[w.refs[*t].layer].data.text.get(k))
                    .and_then(|r| r.get(*c))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        d.num.push(text.iter().map(|s| s.trim().parse::<f64>().unwrap_or(f64::NAN)).collect());
        d.text.push(text);
        d.features.push(Feature { parts: row[0].map(|k| first.data.features[k].parts.clone()).unwrap_or_default() });
    }
    d.polygons = first.kind == GeomKind::Polygon;
    d.points = first.kind == GeomKind::Point;
    (d, first.kind)
}

/// `a.x = b.y` entre dos columnas: las dos referencias, si la condición es solo eso.
fn equi(on: &str) -> Option<(String, String)> {
    let t = on.trim();
    if top_level(t, &["and", "or"]).is_empty() && !t.contains(['(', '<', '>', '!']) {
        let (l, r) = t.split_once('=')?;
        let simple = |s: &str| !s.trim().is_empty() && !s.contains(['\'', '+', '-', '*', '/', '|']);
        if simple(l) && simple(r) {
            return Some((l.trim().to_string(), r.trim().to_string()));
        }
    }
    None
}

fn build_rows(env: &Env, sel: &Select) -> Result<Work> {
    let mut refs = vec![TableRef { layer: sel.from.layer, alias: sel.from.alias.clone() }];
    let n0 = env.layers[sel.from.layer].data.features.len();
    let mut origin: Vec<Vec<Option<usize>>> = (0..n0).map(|k| vec![Some(k)]).collect();
    for j in &sel.joins {
        let right = env.layers[j.table.layer];
        let mut next_refs = refs.iter().map(|r| TableRef { layer: r.layer, alias: r.alias.clone() }).collect::<Vec<_>>();
        next_refs.push(TableRef { layer: j.table.layer, alias: j.table.alias.clone() });
        let mut out: Vec<Vec<Option<usize>>> = Vec::new();
        if let Some((a, b)) = equi(&j.on) {
            // cuál de las dos referencias es de la tabla nueva
            let (lhs, rhs) = (locate(env, &next_refs, &a), locate(env, &next_refs, &b));
            let new_t = refs.len();
            let ((lt, lc), (_, rc)) = match (lhs, rhs) {
                (Some(x), Some(y)) if y.0 == new_t && x.0 != new_t => (x, y),
                (Some(x), Some(y)) if x.0 == new_t && y.0 != new_t => (y, x),
                _ => return Err(bad(format!("la condición «{}» debe unir una columna de la tabla nueva con una de las anteriores", j.on))),
            };
            let mut index: HashMap<String, Vec<usize>> = HashMap::new();
            for (k, r) in right.data.text.iter().enumerate() {
                let t = r.get(rc).map_or("", String::as_str);
                if !t.trim().is_empty() {
                    index.entry(key_of(t)).or_default().push(k);
                }
            }
            let left_data = env.layers[refs[lt].layer].data;
            for row in &origin {
                let key = row[lt].and_then(|k| left_data.text.get(k)).and_then(|r| r.get(lc)).map_or(String::new(), |t| t.trim().to_string());
                let hits = if key.is_empty() { None } else { index.get(&key_of(&key)) };
                match hits {
                    Some(h) => {
                        for &k in h {
                            let mut r = row.clone();
                            r.push(Some(k));
                            out.push(r);
                        }
                    }
                    None if j.left => {
                        let mut r = row.clone();
                        r.push(None);
                        out.push(r);
                    }
                    None => {}
                }
            }
        } else {
            if j.left {
                return Err(bad("un LEFT JOIN solo admite una condición de igualdad entre dos columnas (a.x = b.y)"));
            }
            if origin.len().saturating_mul(right.data.features.len()) > MAX_PAIRS {
                return Err(bad(format!("el JOIN por «{}» probaría más de {MAX_PAIRS} pares: usa una igualdad entre columnas", j.on)));
            }
            let mut all = Vec::new();
            for row in &origin {
                for k in 0..right.data.features.len() {
                    let mut r = row.clone();
                    r.push(Some(k));
                    all.push(r);
                }
            }
            let probe = Work { refs: next_refs.iter().map(|r| TableRef { layer: r.layer, alias: r.alias.clone() }).collect(), origin: all };
            let (d, kind) = materialize(env, &probe);
            let keep = fieldcalc::select_in(env, &d, kind, &j.on)?;
            out = keep.into_iter().map(|i| probe.origin[i].clone()).collect();
        }
        refs = next_refs;
        origin = out;
    }
    Ok(Work { refs, origin })
}

/// El nombre de una columna sin alias: el del campo si la expresión es una columna y, si no, el
/// texto de la expresión.
fn default_name(expr: &str) -> String {
    let t = unquote(expr);
    let simple = t.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    if simple { t.rsplit('.').next().unwrap_or(&t).to_string() } else { expr.trim().to_string() }
}

enum Item {
    Expr { name: String, expr: String },
    Geometry,
}

fn expand_items(env: &Env, sel: &Select, w: &Work) -> Result<Vec<Item>> {
    let mut out = Vec::new();
    for raw in &sel.items {
        let lower = raw.trim().to_lowercase();
        if matches!(lower.as_str(), "geometry" | "geom" | "$geometry") || lower.ends_with(".geometry") || lower.ends_with(".geom") {
            out.push(Item::Geometry);
            continue;
        }
        // `*` y `alias.*`
        let star = raw.trim().strip_suffix('*').map(|p| p.trim().trim_end_matches('.').to_string());
        if let Some(prefix) = star {
            let tables: Vec<usize> = if prefix.is_empty() {
                (0..w.refs.len()).collect()
            } else {
                vec![w.refs.iter().position(|r| r.alias.eq_ignore_ascii_case(&prefix)).ok_or_else(|| bad(format!("no hay una tabla «{prefix}» en FROM")))?]
            };
            if prefix.is_empty() && w.refs.len() == 1 || tables == [0] {
                out.push(Item::Geometry);
            }
            for t in tables {
                for f in &env.layers[w.refs[t].layer].data.fields {
                    out.push(Item::Expr { name: f.trim().to_string(), expr: format!("\"{}.{}\"", w.refs[t].alias, f.trim()) });
                }
            }
            continue;
        }
        // «expresión AS nombre»
        let m = top_level(raw, &["as"]);
        match m.last() {
            Some(a) => out.push(Item::Expr { name: unquote(&slice(raw, a.1, raw.chars().count())), expr: slice(raw, 0, a.0) }),
            None => out.push(Item::Expr { name: default_name(raw), expr: raw.trim().to_string() }),
        }
    }
    Ok(out)
}

/// Ejecuta una consulta sobre las capas de `env`.
pub fn run(env: &Env, sql: &str) -> Result<Table> {
    let sel = parse_select(env, sql)?;
    // las funciones de relación (`rel_*`, `parent`) miran desde la capa del `FROM`: se evalúa en un
    // entorno con las mismas capas y relaciones que dice que está en ella
    let current = env.layers[sel.from.layer].name;
    let env = &Env::new(current, env.layers.clone(), env.links.clone());
    let work = build_rows(env, &sel)?;
    let (d, kind) = materialize(env, &work);
    // WHERE
    let rows: Vec<usize> = match &sel.filter {
        Some(f) => fieldcalc::select_in(env, &d, kind, f)?,
        None => (0..d.features.len()).collect(),
    };
    let items = expand_items(env, &sel, &work)?;
    let compiled: Vec<Option<fieldcalc::Compiled>> = items
        .iter()
        .map(|it| match it {
            Item::Expr { expr, .. } => fieldcalc::compile(expr).map(Some),
            Item::Geometry => Ok(None),
        })
        .collect::<Result<_>>()?;
    let having = sel.having.as_deref().map(fieldcalc::compile).transpose()?;
    let group_by: Vec<fieldcalc::Compiled> = sel.group.iter().map(|g| fieldcalc::compile(g)).collect::<Result<_>>()?;
    let aggregated = !group_by.is_empty() || compiled.iter().flatten().any(fieldcalc::has_aggregate) || having.as_ref().is_some_and(fieldcalc::has_aggregate);
    // los grupos: una fila de trabajo por cada una de salida (con las filas que agrupa)
    let groups: Vec<Vec<usize>> = if !aggregated {
        rows.iter().map(|&r| vec![r]).collect()
    } else if group_by.is_empty() {
        vec![rows.clone()]
    } else {
        let mut order: Vec<Vec<usize>> = Vec::new();
        let mut index: HashMap<Vec<String>, usize> = HashMap::new();
        for &r in &rows {
            let key: Vec<String> = group_by
                .iter()
                .map(|g| fieldcalc::eval_at(g, env, &d, kind, r, None).map(|v| v.text()))
                .collect::<Result<_>>()?;
            let at = *index.entry(key).or_insert_with(|| {
                order.push(Vec::new());
                order.len() - 1
            });
            order[at].push(r);
        }
        order
    };
    let at = |c: &fieldcalc::Compiled, g: &[usize]| -> Result<V> {
        let row = g.first().copied().unwrap_or(0);
        fieldcalc::eval_at(c, env, &d, kind, row, if aggregated { Some(g) } else { None })
    };
    let mut kept: Vec<&Vec<usize>> = Vec::new();
    for g in &groups {
        if let Some(h) = &having
            && !at(h, g)?.truth()
        {
            continue;
        }
        kept.push(g);
    }
    // ORDER BY: se calcula por grupo; un alias de columna ordena por esa columna
    let names: Vec<Option<String>> = items.iter().map(|i| if let Item::Expr { name, .. } = i { Some(name.clone()) } else { None }).collect();
    let mut cells: Vec<Vec<V>> = Vec::new();
    for g in &kept {
        let mut r = Vec::new();
        for c in compiled.iter().flatten() {
            r.push(at(c, g)?);
        }
        cells.push(r);
    }
    let col_of: Vec<usize> = {
        let mut k = 0;
        items.iter().map(|i| if matches!(i, Item::Expr { .. }) { k += 1; k - 1 } else { usize::MAX }).collect()
    };
    let mut keys: Vec<Vec<V>> = Vec::new();
    for (gi, g) in kept.iter().enumerate() {
        let mut k = Vec::new();
        for (e, _) in &sel.order {
            let by_name = names.iter().position(|n| n.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(unquote(e).as_str())));
            match by_name {
                Some(pos) => k.push(cells[gi][col_of[pos]].clone()),
                None => k.push(at(&fieldcalc::compile(e)?, g)?),
            }
        }
        keys.push(k);
    }
    let mut idx: Vec<usize> = (0..kept.len()).collect();
    idx.sort_by(|&a, &b| {
        for (n, (_, desc)) in sel.order.iter().enumerate() {
            let o = fieldcalc::compare(&keys[a][n], &keys[b][n]);
            if o.is_ne() {
                return if *desc { o.reverse() } else { o };
            }
        }
        std::cmp::Ordering::Equal
    });
    // DISTINCT, LIMIT y el texto de las celdas
    let mut table = Table::default();
    let geom_layer = items.iter().any(|i| matches!(i, Item::Geometry)).then_some(work.refs[0].layer);
    let mut geom_rows: Vec<Option<usize>> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut columns: Vec<Vec<V>> = vec![Vec::new(); cells.first().map_or(compiled.iter().flatten().count(), Vec::len)];
    for &i in &idx {
        let text: Vec<String> = cells[i].iter().map(|v| match v { V::N(x) if !x.is_finite() => String::new(), v => v.text() }).collect();
        let origin = work.origin.get(kept[i].first().copied().unwrap_or(usize::MAX)).and_then(|r| r[0]);
        if sel.distinct && !seen.insert((text.clone(), origin.filter(|_| geom_layer.is_some()))) {
            continue;
        }
        for (c, v) in cells[i].iter().enumerate() {
            columns[c].push(v.clone());
        }
        table.text.push(text);
        geom_rows.push(origin);
        if sel.limit.is_some_and(|l| table.text.len() >= l) {
            break;
        }
    }
    table.fields = {
        let mut used: Vec<String> = Vec::new();
        names
            .iter()
            .flatten()
            .map(|n| {
                let mut name = n.clone();
                let mut k = 2;
                while used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
                    name = format!("{n}_{k}");
                    k += 1;
                }
                used.push(name.clone());
                name
            })
            .collect()
    };
    table.types = columns.iter().map(|c| fieldcalc::type_of(c)).collect();
    table.geometry = geom_layer.map(|l| (l, geom_rows));
    Ok(table)
}

// ------------------------------------------------------------------------- estadísticas y dinámicas

fn q(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Las estadísticas disponibles para un campo numérico.
pub const STATS: [(&str, &str); 8] = [
    ("count", "Número de valores"),
    ("sum", "Suma"),
    ("avg", "Media"),
    ("min", "Mínimo"),
    ("max", "Máximo"),
    ("stddev", "Desviación típica"),
    ("median", "Mediana"),
    ("variance", "Varianza"),
];

/// La consulta de estadísticas por grupos: una fila por cada combinación de `groups`, con el
/// número de elementos y cada estadística de cada campo de `values`.
pub fn stats_sql(layer: &str, groups: &[String], values: &[String], stats: &[String]) -> String {
    let mut cols: Vec<String> = groups.iter().map(|g| q(g)).collect();
    cols.push("count(*) AS \"n\"".into());
    for v in values {
        for s in stats {
            cols.push(format!("{s}({}) AS \"{}_{}\"", q(v), s, v.replace('"', "")));
        }
    }
    let mut sql = format!("SELECT {} FROM {}", cols.join(", "), q(layer));
    if !groups.is_empty() {
        sql.push_str(&format!(" GROUP BY {} ORDER BY {}", groups.iter().map(|g| q(g)).collect::<Vec<_>>().join(", "), groups.iter().map(|g| q(g)).collect::<Vec<_>>().join(", ")));
    }
    sql
}

/// La consulta de una tabla dinámica: una fila por cada valor de `rows`, una columna por cada
/// valor distinto de `cols` y, en cada celda, `agg` de `value` (o el número de elementos si no hay
/// campo de valor), más una columna con el total de la fila. `None` si hay demasiados valores
/// distintos en las columnas.
pub fn pivot_sql(d: &VectorData, layer: &str, rows: &[String], cols: &str, value: Option<&str>, agg: &str) -> Result<String> {
    const MAX_COLS: usize = 200;
    let c = field_pos(d, cols).ok_or_else(|| bad(format!("no hay un campo «{cols}»")))?;
    let mut distinct: Vec<String> = Vec::new();
    for r in &d.text {
        let t = r.get(c).map_or("", String::as_str).trim().to_string();
        if !t.is_empty() && !distinct.contains(&t) {
            distinct.push(t);
            if distinct.len() > MAX_COLS {
                return Err(bad(format!("«{cols}» tiene más de {MAX_COLS} valores distintos: una tabla dinámica con tantas columnas no se lee")));
            }
        }
    }
    distinct.sort_by(|a, b| fieldcalc::compare(&V::T(a.clone()), &V::T(b.clone())));
    let lit = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let cell = |when: Option<&str>| -> String {
        let cond = when.map(|w| format!("{} = {}", q(cols), lit(w)));
        match (value, agg) {
            (None, _) | (_, "count") if value.is_none() => match cond {
                Some(c) => format!("sum(if({c}, 1, 0))"),
                None => "count(*)".into(),
            },
            (Some(v), "count") => match cond {
                Some(c) => format!("count(if({c}, {}, ''))", q(v)),
                None => format!("count({})", q(v)),
            },
            (Some(v), a) => match cond {
                Some(c) => format!("{a}(if({c}, {}, ''))", q(v)),
                None => format!("{a}({})", q(v)),
            },
            (None, _) => "count(*)".into(),
        }
    };
    let mut select: Vec<String> = rows.iter().map(|r| q(r)).collect();
    for v in &distinct {
        select.push(format!("{} AS {}", cell(Some(v)), q(v)));
    }
    select.push(format!("{} AS \"Total\"", cell(None)));
    let by = rows.iter().map(|r| q(r)).collect::<Vec<_>>().join(", ");
    let mut sql = format!("SELECT {} FROM {}", select.join(", "), q(layer));
    if !rows.is_empty() {
        sql.push_str(&format!(" GROUP BY {by} ORDER BY {by}"));
    }
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exprenv::{Layer, Link};

    fn parcels() -> VectorData {
        let sq = |x: f64| vec![[x, 0.0], [x, 10.0], [x + 10.0, 10.0], [x + 10.0, 0.0], [x, 0.0]];
        VectorData {
            features: vec![Feature { parts: vec![sq(0.0)] }, Feature { parts: vec![sq(10.0)] }, Feature { parts: vec![sq(40.0)] }],
            polygons: true,
            fields: vec!["id".into(), "dueño".into(), "zona".into()],
            text: vec![
                vec!["1".into(), "Ana".into(), "N".into()],
                vec!["2".into(), "Beto".into(), "S".into()],
                vec!["3".into(), "Cris".into(), "N".into()],
            ],
            num: vec![vec![1.0, f64::NAN, f64::NAN], vec![2.0, f64::NAN, f64::NAN], vec![3.0, f64::NAN, f64::NAN]],
            ..VectorData::default()
        }
    }

    fn trees() -> VectorData {
        let pt = |x: f64, y: f64| Feature { parts: vec![vec![[x, y]]] };
        let rows = [("1", "8", "pino"), ("1", "12", "haya"), ("2", "20", "pino"), ("", "5", "pino"), ("2", "10", "pino")];
        VectorData {
            features: vec![pt(2.0, 2.0), pt(5.0, 5.0), pt(12.0, 3.0), pt(30.0, 5.0), pt(15.0, 5.0)],
            points: true,
            fields: vec!["parcela".into(), "altura".into(), "especie".into()],
            text: rows.iter().map(|r| vec![r.0.into(), r.1.into(), r.2.into()]).collect(),
            num: rows.iter().map(|r| vec![r.0.parse().unwrap_or(f64::NAN), r.1.parse().unwrap_or(f64::NAN), f64::NAN]).collect(),
            ..VectorData::default()
        }
    }

    fn env<'a>(p: &'a VectorData, a: &'a VectorData) -> Env<'a> {
        Env::new(
            "",
            vec![Layer { name: "parcelas", data: p, kind: GeomKind::Polygon }, Layer { name: "arboles", data: a, kind: GeomKind::Point }],
            vec![Link { name: "r".into(), parent: "parcelas".into(), parent_field: "id".into(), child: "arboles".into(), child_field: "parcela".into() }],
        )
    }

    fn rows(t: &Table) -> Vec<String> {
        t.text.iter().map(|r| r.join("|")).collect()
    }

    #[test]
    fn select_where_order_limit_and_aliases() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        let t = run(&e, "SELECT dueño AS nombre, $area / 100 AS ha FROM parcelas WHERE zona = 'N' ORDER BY nombre DESC")?;
        assert_eq!(t.fields, ["nombre", "ha"]);
        assert_eq!(rows(&t), ["Cris|1", "Ana|1"]);
        let t = run(&e, "select altura from arboles order by altura desc limit 2")?;
        assert_eq!(rows(&t), ["20", "12"]);
        // una columna que es un campo se llama como él, y las repetidas se numeran
        let t = run(&e, "SELECT a.altura, altura FROM arboles a LIMIT 1")?;
        assert_eq!(t.fields, ["altura", "altura_2"]);
        Ok(())
    }

    #[test]
    fn group_by_with_aggregates_and_having() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        let t = run(&e, "SELECT especie, count(*) AS n, sum(altura) AS total, avg(altura) AS media, max(altura) AS alto FROM arboles GROUP BY especie ORDER BY n DESC")?;
        assert_eq!(rows(&t), ["pino|4|43|10.75|20", "haya|1|12|12|12"]);
        let t = run(&e, "SELECT especie, count(*) AS n FROM arboles GROUP BY especie HAVING count(*) > 1")?;
        assert_eq!(rows(&t), ["pino|4"]);
        // sin GROUP BY, un agregado resume toda la tabla, también cuando no queda ninguna fila
        assert_eq!(rows(&run(&e, "SELECT count(*) AS n, median(altura) AS m FROM arboles")?), ["5|10"]);
        assert_eq!(rows(&run(&e, "SELECT count(*) AS n, sum(altura) AS s FROM arboles WHERE altura > 100")?), ["0|0"]);
        // un agregado dentro de una operación
        assert_eq!(rows(&run(&e, "SELECT sum(altura) / count(*) AS media FROM arboles")?), ["11"]);
        Ok(())
    }

    #[test]
    fn a_one_to_many_join_repeats_the_parent_for_each_child() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        let t = run(&e, "SELECT p.dueño, a.altura FROM parcelas p JOIN arboles a ON p.id = a.parcela ORDER BY a.altura")?;
        assert_eq!(rows(&t), ["Ana|8", "Beto|10", "Ana|12", "Beto|20"]);
        // un LEFT JOIN conserva las parcelas sin árboles, con las columnas del hijo vacías
        let t = run(&e, "SELECT p.dueño, count(a.altura) AS arboles, sum(a.altura) AS suma FROM parcelas p LEFT JOIN arboles a ON a.parcela = p.id GROUP BY p.dueño ORDER BY p.dueño")?;
        assert_eq!(rows(&t), ["Ana|2|20", "Beto|2|30", "Cris|0|0"]);
        // la condición del JOIN puede no ser una igualdad (por pares)
        let t = run(&e, "SELECT p.dueño, a.altura FROM parcelas p JOIN arboles a ON a.parcela = p.id AND a.altura > 10 ORDER BY a.altura")?;
        assert_eq!(rows(&t), ["Ana|12", "Beto|20"]);
        assert!(run(&e, "SELECT p.dueño FROM parcelas p LEFT JOIN arboles a ON a.parcela = p.id AND a.altura > 10").is_err());
        Ok(())
    }

    #[test]
    fn geometry_is_carried_when_asked_and_spatial_functions_work_in_a_query() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        let t = run(&e, "SELECT *, overlay_count('arboles') AS arboles FROM parcelas WHERE overlay_count('arboles') > 0")?;
        assert_eq!(t.fields, ["id", "dueño", "zona", "arboles"]);
        assert_eq!(rows(&t), ["1|Ana|N|2", "2|Beto|S|2"]);
        let (layer, kind) = t.to_layer(&e);
        assert_eq!((kind, layer.features.len(), layer.features[0].parts.len()), (Some(GeomKind::Polygon), 2, 1));
        assert_eq!(layer.bounds, [0.0, 0.0, 20.0, 10.0]);
        // sin geometría pedida, el resultado es una tabla
        let t = run(&e, "SELECT dueño FROM parcelas")?;
        assert!(t.geometry.is_none());
        assert_eq!(t.to_layer(&e).1, None);
        Ok(())
    }

    #[test]
    fn relation_functions_work_from_the_layer_of_the_from_clause_and_empty_cells_stay_rows() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        // desde los hijos, el padre; el hijo sin clave deja la celda vacía y la fila no se pierde en el CSV
        let t = run(&e, "SELECT parent('r', dueño) AS d FROM arboles")?;
        assert_eq!(rows(&t), ["Ana", "Ana", "Beto", "", "Beto"]);
        assert_eq!(t.to_csv(), "d\nAna\nAna\nBeto\n\"\"\nBeto\n");
        // desde el padre, los hijos
        assert_eq!(rows(&run(&e, "SELECT rel_count('r') AS n FROM parcelas ORDER BY id")?), ["2", "2", "0"]);
        Ok(())
    }

    #[test]
    fn layers_are_found_with_or_without_their_file_extension() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = Env::new(
            "",
            vec![Layer { name: "parcelas.geojson", data: &p, kind: GeomKind::Polygon }, Layer { name: "arboles.geojson", data: &a, kind: GeomKind::Point }],
            vec![Link { name: "r".into(), parent: "parcelas".into(), parent_field: "id".into(), child: "arboles.geojson".into(), child_field: "parcela".into() }],
        );
        assert_eq!(rows(&run(&e, "SELECT count(*) AS n FROM parcelas")?), ["3"]);
        assert_eq!(rows(&run(&e, "SELECT count(*) AS n FROM \"arboles.geojson\"")?), ["5"]);
        // la relación nombra las capas de una y otra manera y funciona igual
        assert_eq!(rows(&run(&e, "SELECT rel_count('r') AS n FROM \"parcelas.geojson\" ORDER BY id")?), ["2", "2", "0"]);
        assert_eq!(rows(&run(&e, "SELECT overlay_count('arboles') AS n FROM parcelas ORDER BY id")?), ["2", "2", "0"]);
        Ok(())
    }

    #[test]
    fn distinct_csv_and_errors() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        assert_eq!(rows(&run(&e, "SELECT DISTINCT especie FROM arboles ORDER BY especie")?), ["haya", "pino"]);
        let csv = run(&e, "SELECT dueño, zona FROM parcelas WHERE id = 1")?.to_csv();
        assert_eq!(csv, "dueño,zona\nAna,N\n");
        let msg = |s: &str| run(&e, s).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(msg("SELECT x FROM nada").contains("no hay una capa «nada»"));
        assert!(msg("dueño FROM parcelas").contains("SELECT"));
        assert!(msg("SELECT dueño").contains("FROM"));
        assert!(msg("SELECT dueño FROM parcelas LIMIT x").contains("LIMIT"));
        assert!(msg("SELECT nada FROM parcelas").contains("no hay un campo"));
        Ok(())
    }

    #[test]
    fn grouped_statistics_and_pivot_tables_are_queries_too() -> Result<()> {
        let (p, a) = (parcels(), trees());
        let e = env(&p, &a);
        let sql = stats_sql("arboles", &["especie".into()], &["altura".into()], &["avg".into(), "max".into()]);
        let t = run(&e, &sql)?;
        assert_eq!(t.fields, ["especie", "n", "avg_altura", "max_altura"]);
        assert_eq!(rows(&t), ["haya|1|12|12", "pino|4|10.75|20"]);
        // una tabla dinámica: parcelas en filas, especies en columnas, suma de alturas
        let sql = pivot_sql(&a, "arboles", &["parcela".into()], "especie", Some("altura"), "sum")?;
        let t = run(&e, &sql)?;
        assert_eq!(t.fields, ["parcela", "haya", "pino", "Total"]);
        assert_eq!(rows(&t), ["|0|5|5", "1|12|8|20", "2|0|30|30"]);
        // contando elementos, sin campo de valor
        let sql = pivot_sql(&a, "arboles", &["parcela".into()], "especie", None, "count")?;
        assert_eq!(rows(&run(&e, &sql)?), ["|0|1|1", "1|1|1|2", "2|0|2|2"]);
        // la media solo cuenta las filas de cada columna
        let sql = pivot_sql(&a, "arboles", &["parcela".into()], "especie", Some("altura"), "avg")?;
        assert_eq!(rows(&run(&e, &sql)?), ["||5|5", "1|12|8|10", "2||15|15"]);
        assert!(pivot_sql(&a, "arboles", &[], "no_hay", None, "count").is_err());
        Ok(())
    }
}

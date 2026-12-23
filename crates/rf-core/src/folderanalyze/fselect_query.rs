//! Lightweight built-in SQL-like query parser and evaluator inspired by
//! `jhspetersson/fselect` (`SELECT ... FROM ... WHERE ... ORDER BY ... LIMIT ...`).
//!
//! Zero external dependencies. Supports:
//! - Optional `SELECT <cols>` prefix and optional `FROM <dir1, dir2>` (defaults to tab root)
//! - `WHERE` expressions with `AND`, `OR`, `NOT`, parentheses, `=`, `!=`/`<>`, `<`, `<=`, `>`, `>=`,
//!   `LIKE` (`%`/`*` wildcards), `IN ('a', 'b', ...)`
//! - Size literals (`500b`, `10kb`, `50mb`, `2gb`, `1tb`)
//! - Fields: `name`, `path`, `ext`, `size`, `is_dir`, `depth`, `modified`, `created`, `accessed`, `hidden`, `readonly`
//! - `ORDER BY <field> [ASC|DESC]` and `LIMIT N`

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::folderanalyze::adv_search::AdvSearchHit;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Num(f64, String),
    LParen,
    RParen,
    Comma,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Star,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, String> {
    let mut toks = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => { toks.push(Tok::LParen); i += 1; }
            ')' => { toks.push(Tok::RParen); i += 1; }
            ',' => { toks.push(Tok::Comma); i += 1; }
            '*' => { toks.push(Tok::Star); i += 1; }
            '=' => { toks.push(Tok::Eq); i += 1; }
            '!' if i + 1 < chars.len() && chars[i + 1] == '=' => { toks.push(Tok::Ne); i += 2; }
            '<' if i + 1 < chars.len() && chars[i + 1] == '>' => { toks.push(Tok::Ne); i += 2; }
            '<' if i + 1 < chars.len() && chars[i + 1] == '=' => { toks.push(Tok::Le); i += 2; }
            '<' => { toks.push(Tok::Lt); i += 1; }
            '>' if i + 1 < chars.len() && chars[i + 1] == '=' => { toks.push(Tok::Ge); i += 2; }
            '>' => { toks.push(Tok::Gt); i += 1; }
            '\'' | '"' => {
                let q = c;
                i += 1;
                let mut s = String::new();
                while i < chars.len() && chars[i] != q {
                    s.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("Unterminated string literal.".into());
                }
                i += 1;
                toks.push(Tok::Str(s));
            }
            _ if c.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                let n = num_str.parse::<f64>().map_err(|_| format!("Invalid number: {num_str}"))?;
                let u_start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let unit: String = chars[u_start..i].iter().collect::<String>().to_ascii_lowercase();
                toks.push(Tok::Num(n, unit));
            }
            _ => {
                let start = i;
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '(' | ')' | ',' | '=' | '!' | '<' | '>' | '\'' | '"')
                {
                    i += 1;
                }
                let w: String = chars[start..i].iter().collect();
                toks.push(Tok::Word(w));
            }
        }
    }
    Ok(toks)
}

#[derive(Debug, Clone)]
enum Val {
    Str(String),
    Num(f64),
    Bool(bool),
}

#[derive(Debug, Clone)]
enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Like,
}

#[derive(Debug, Clone)]
enum Expr {
    Or(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Compare { field: String, cmp: Cmp, val: Val },
    InList { field: String, values: Vec<Val>, negated: bool },
}

#[derive(Debug, Clone)]
pub struct ParsedQuery {
    pub roots: Vec<PathBuf>,
    expr: Option<Expr>,
    pub order_by: Option<(String, bool)>, // (field, desc)
    pub limit: Option<usize>,
}

fn size_multiplier(unit: &str) -> Option<f64> {
    match unit {
        "" => Some(1.0),
        "b" => Some(1.0),
        "k" | "kb" | "kib" => Some(1024.0),
        "m" | "mb" | "mib" => Some(1024.0 * 1024.0),
        "g" | "gb" | "gib" => Some(1024.0 * 1024.0 * 1024.0),
        "t" | "tb" | "tib" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
        _ => None,
    }
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(w)) if w.eq_ignore_ascii_case(kw))
    }
    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_query(&mut self, default_root: &Path) -> Result<ParsedQuery, String> {
        let mut roots = Vec::new();
        let has_select = self.eat_kw("SELECT");
        let has_where_kw = self.toks.iter().any(|t| matches!(t, Tok::Word(w) if w.eq_ignore_ascii_case("WHERE")));
        let has_from_kw = self.toks.iter().any(|t| matches!(t, Tok::Word(w) if w.eq_ignore_ascii_case("FROM")));

        if has_select || has_from_kw {
            // Skip SELECT projection list until FROM / WHERE / ORDER / LIMIT
            while let Some(tok) = self.peek() {
                if self.is_kw("FROM") || self.is_kw("WHERE") || self.is_kw("ORDER") || self.is_kw("LIMIT") {
                    break;
                }
                let _ = tok;
                self.pos += 1;
            }
        }

        if self.eat_kw("FROM") {
            while let Some(tok) = self.peek() {
                if self.is_kw("WHERE") || self.is_kw("ORDER") || self.is_kw("LIMIT") {
                    break;
                }
                match tok.clone() {
                    Tok::Str(s) | Tok::Word(s) => {
                        roots.push(PathBuf::from(s));
                        self.pos += 1;
                    }
                    Tok::Comma => { self.pos += 1; }
                    _ => break,
                }
            }
        }
        if roots.is_empty() {
            roots.push(default_root.to_path_buf());
        }

        let expr = if self.eat_kw("WHERE") {
            Some(self.parse_or()?)
        } else if !has_select && !has_from_kw && !has_where_kw {
            if self.peek().is_none() || self.is_kw("ORDER") || self.is_kw("LIMIT") {
                None
            } else {
                Some(self.parse_or()?)
            }
        } else {
            None
        };

        let mut order_by = None;
        if self.eat_kw("ORDER") {
            let _ = self.eat_kw("BY");
            if let Some(Tok::Word(field)) = self.next() {
                let desc = if self.eat_kw("DESC") {
                    true
                } else {
                    let _ = self.eat_kw("ASC");
                    false
                };
                order_by = Some((field.to_ascii_lowercase(), desc));
            }
        }

        let mut limit = None;
        if self.eat_kw("LIMIT") {
            match self.next() {
                Some(Tok::Num(n, _)) if n >= 0.0 => limit = Some(n as usize),
                _ => return Err("Expected positive integer after LIMIT.".into()),
            }
        }

        if self.peek().is_some() {
            return Err(format!("Unexpected token near position {}.", self.pos + 1));
        }

        Ok(ParsedQuery { roots, expr, order_by, limit })
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and()?;
        while self.eat_kw("OR") {
            let right = self.parse_and()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_not()?;
        while self.eat_kw("AND") {
            let right = self.parse_not()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Expr, String> {
        if self.eat_kw("NOT") {
            return Ok(Expr::Not(Box::new(self.parse_not()?)));
        }
        self.parse_primary()
    }

    fn parse_val(&mut self) -> Result<Val, String> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(Val::Str(s)),
            Some(Tok::Num(n, u)) => {
                let mult = size_multiplier(&u).ok_or_else(|| format!("Unknown unit suffix: {u}"))?;
                Ok(Val::Num(n * mult))
            }
            Some(Tok::Word(w)) => {
                if w.eq_ignore_ascii_case("true") {
                    Ok(Val::Bool(true))
                } else if w.eq_ignore_ascii_case("false") {
                    Ok(Val::Bool(false))
                } else {
                    Ok(Val::Str(w))
                }
            }
            other => Err(format!("Expected value, got {:?}", other)),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        if matches!(self.peek(), Some(Tok::LParen)) {
            self.pos += 1;
            let e = self.parse_or()?;
            if !matches!(self.next(), Some(Tok::RParen)) {
                return Err("Expected closing ')'.".into());
            }
            return Ok(e);
        }
        let field = match self.next() {
            Some(Tok::Word(w)) => w.to_ascii_lowercase(),
            other => return Err(format!("Expected field name, got {:?}", other)),
        };

        let negated = self.eat_kw("NOT");
        if self.eat_kw("IN") {
            if !matches!(self.next(), Some(Tok::LParen)) {
                return Err("Expected '(' after IN.".into());
            }
            let mut values = Vec::new();
            loop {
                values.push(self.parse_val()?);
                if matches!(self.peek(), Some(Tok::Comma)) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if !matches!(self.next(), Some(Tok::RParen)) {
                return Err("Expected ')' to close IN list.".into());
            }
            return Ok(Expr::InList { field, values, negated });
        }
        if negated {
            return Err("Expected IN after field NOT.".into());
        }

        let cmp = match self.next() {
            Some(Tok::Eq) => Cmp::Eq,
            Some(Tok::Ne) => Cmp::Ne,
            Some(Tok::Lt) => Cmp::Lt,
            Some(Tok::Le) => Cmp::Le,
            Some(Tok::Gt) => Cmp::Gt,
            Some(Tok::Ge) => Cmp::Ge,
            Some(Tok::Word(w)) if w.eq_ignore_ascii_case("LIKE") || w.eq_ignore_ascii_case("ILIKE") => Cmp::Like,
            other => return Err(format!("Expected comparison operator, got {:?}", other)),
        };
        let val = self.parse_val()?;
        Ok(Expr::Compare { field, cmp, val })
    }
}

pub fn parse_fselect_query(input: &str, default_root: &Path) -> Result<ParsedQuery, String> {
    let toks = tokenize(input)?;
    let mut p = Parser { toks, pos: 0 };
    p.parse_query(default_root)
}

#[derive(Clone)]
struct EntryMeta {
    path: PathBuf,
    name: String,
    ext: String,
    size: u64,
    is_dir: bool,
    depth: u32,
    modified: u64,
    created: u64,
    accessed: u64,
    hidden: bool,
    readonly: bool,
}

impl EntryMeta {
    fn get_val(&self, field: &str) -> Option<Val> {
        match field {
            "name" => Some(Val::Str(self.name.clone())),
            "path" => Some(Val::Str(self.path.to_string_lossy().into_owned())),
            "ext" | "extension" => Some(Val::Str(self.ext.clone())),
            "size" => Some(Val::Num(self.size as f64)),
            "is_dir" | "isdir" => Some(Val::Bool(self.is_dir)),
            "depth" => Some(Val::Num(self.depth as f64)),
            "modified" | "mtime" => Some(Val::Num(self.modified as f64)),
            "created" | "ctime" => Some(Val::Num(self.created as f64)),
            "accessed" | "atime" => Some(Val::Num(self.accessed as f64)),
            "hidden" | "is_hidden" => Some(Val::Bool(self.hidden)),
            "readonly" | "is_readonly" => Some(Val::Bool(self.readonly)),
            _ => None,
        }
    }
}

fn like_match(pattern: &str, text: &str) -> bool {
    let glob = pattern.replace('%', "*").to_lowercase();
    crate::folderanalyze::empty_dirs::glob_match(&glob, &text.to_lowercase())
}

fn eval_cmp(lhs: &Val, cmp: &Cmp, rhs: &Val) -> bool {
    match (lhs, rhs) {
        (Val::Num(a), Val::Num(b)) => match cmp {
            Cmp::Eq => (a - b).abs() < f64::EPSILON,
            Cmp::Ne => (a - b).abs() >= f64::EPSILON,
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
            Cmp::Like => like_match(&b.to_string(), &a.to_string()),
        },
        (Val::Bool(a), Val::Bool(b)) => match cmp {
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
            _ => false,
        },
        (Val::Str(a), Val::Str(b)) => match cmp {
            Cmp::Eq => a.eq_ignore_ascii_case(b),
            Cmp::Ne => !a.eq_ignore_ascii_case(b),
            Cmp::Lt => a.to_lowercase() < b.to_lowercase(),
            Cmp::Le => a.to_lowercase() <= b.to_lowercase(),
            Cmp::Gt => a.to_lowercase() > b.to_lowercase(),
            Cmp::Ge => a.to_lowercase() >= b.to_lowercase(),
            Cmp::Like => like_match(b, a),
        },
        _ => false,
    }
}

fn eval_expr(expr: &Expr, entry: &EntryMeta) -> bool {
    match expr {
        Expr::Or(a, b) => eval_expr(a, entry) || eval_expr(b, entry),
        Expr::And(a, b) => eval_expr(a, entry) && eval_expr(b, entry),
        Expr::Not(a) => !eval_expr(a, entry),
        Expr::Compare { field, cmp, val } => {
            entry.get_val(field).is_some_and(|lhs| eval_cmp(&lhs, cmp, val))
        }
        Expr::InList { field, values, negated } => {
            let hit = entry
                .get_val(field)
                .is_some_and(|lhs| values.iter().any(|v| eval_cmp(&lhs, &Cmp::Eq, v)));
            if *negated { !hit } else { hit }
        }
    }
}

/// Run a parsed SQL-like query across its roots (bounded to 25,000 scanned entries / 5,000 hits).
pub fn run_fselect_query(input: &str, default_root: &Path) -> Result<Vec<AdvSearchHit>, String> {
    let q = parse_fselect_query(input, default_root)?;
    let mut rows = Vec::new();
    let mut visited = 0usize;
    for root in &q.roots {
        let mut stack = vec![(root.clone(), 0u32)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for ent in rd.flatten() {
                visited += 1;
                if visited > 25_000 {
                    break;
                }
                let p = ent.path();
                let Ok(meta) = ent.metadata() else { continue };
                let is_dir = meta.is_dir();
                if is_dir {
                    stack.push((p.clone(), depth + 1));
                }
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if is_dir {
                    String::new()
                } else {
                    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
                };
                let ts = |t: std::io::Result<std::time::SystemTime>| {
                    t.ok().and_then(|v| v.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
                };
                #[cfg(windows)]
                let (hidden, readonly) = {
                    use std::os::windows::fs::MetadataExt;
                    let a = meta.file_attributes();
                    ((a & 0x0002) != 0, (a & 0x0001) != 0)
                };
                #[cfg(not(windows))]
                let (hidden, readonly) = (name.starts_with('.'), meta.permissions().readonly());

                let item = EntryMeta {
                    path: p,
                    name,
                    ext,
                    size: meta.len(),
                    is_dir,
                    depth,
                    modified: ts(meta.modified()),
                    created: ts(meta.created()),
                    accessed: ts(meta.accessed()),
                    hidden,
                    readonly,
                };
                if q.expr.as_ref().is_none_or(|e| eval_expr(e, &item)) {
                    rows.push(item);
                    if rows.len() >= 5_000 {
                        break;
                    }
                }
            }
            if visited > 25_000 || rows.len() >= 5_000 {
                break;
            }
        }
    }

    if let Some((field, desc)) = q.order_by {
        rows.sort_by(|a, b| {
            let ord = match (a.get_val(&field), b.get_val(&field)) {
                (Some(Val::Num(x)), Some(Val::Num(y))) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                (Some(Val::Str(x)), Some(Val::Str(y))) => x.to_lowercase().cmp(&y.to_lowercase()),
                (Some(Val::Bool(x)), Some(Val::Bool(y))) => x.cmp(&y),
                _ => std::cmp::Ordering::Equal,
            };
            if desc { ord.reverse() } else { ord }
        });
    }

    if let Some(lim) = q.limit {
        rows.truncate(lim);
    }

    Ok(rows.into_iter().map(|r| AdvSearchHit { path: r.path, size: r.size, is_dir: r.is_dir }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, ext: &str, size: u64, is_dir: bool) -> EntryMeta {
        EntryMeta {
            path: PathBuf::from(format!("C:\\test\\{name}")),
            name: name.into(),
            ext: ext.into(),
            size,
            is_dir,
            depth: 1,
            modified: 1000,
            created: 900,
            accessed: 1000,
            hidden: false,
            readonly: false,
        }
    }

    #[test]
    fn parses_where_order_limit_and_size_units() {
        let q = parse_fselect_query(
            "SELECT path, size WHERE size > 10mb AND ext IN ('mp4', 'mkv') ORDER BY size DESC LIMIT 5",
            Path::new("C:\\test"),
        )
        .unwrap();
        assert_eq!(q.order_by, Some(("size".into(), true)));
        assert_eq!(q.limit, Some(5));
        let e = q.expr.unwrap();
        assert!(eval_expr(&e, &sample("movie.mp4", "mp4", 20 * 1024 * 1024, false)));
        assert!(!eval_expr(&e, &sample("clip.mp4", "mp4", 2 * 1024 * 1024, false)));
        assert!(!eval_expr(&e, &sample("song.mp3", "mp3", 20 * 1024 * 1024, false)));
    }

    #[test]
    fn parses_like_not_and_parens() {
        let q = parse_fselect_query(
            "name LIKE 'report%' AND NOT (ext = 'tmp' OR is_dir = true)",
            Path::new("C:\\test"),
        )
        .unwrap();
        let e = q.expr.unwrap();
        assert!(eval_expr(&e, &sample("report_2026.pdf", "pdf", 1024, false)));
        assert!(!eval_expr(&e, &sample("report_2026.tmp", "tmp", 1024, false)));
        assert!(!eval_expr(&e, &sample("report_dir", "", 0, true)));
    }
}

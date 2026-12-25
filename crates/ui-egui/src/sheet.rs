//! The Spreadsheet document's workbook: sheets of cells, each holding text as typed (a number, a
//! word, or a formula starting with `=`), and the formulas' values.
//!
//! Formulas take numbers, "text", TRUE and FALSE, cells (`B3`, `$B$3`, `Sheet2!B3`), ranges
//! (`A1:C9`) and functions (SUM, AVERAGE, IF, COUNTIF and others, [`FUNCTIONS`]), with
//! `+ - * / ^ & %` and the comparisons `= <> < > <= >=`. A formula's value is worked out when it
//! is read and kept until a cell changes.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A cell's place: column, then row, both from 0 (A1 is (0, 0)).
pub type Pos = (u32, u32);

/// The functions a formula can call.
pub const FUNCTIONS: &[&str] = &[
    "ABS",
    "AND",
    "AVERAGE",
    "AVERAGEIF",
    "CONCAT",
    "COUNT",
    "COUNTA",
    "COUNTIF",
    "IF",
    "INT",
    "LEFT",
    "LEN",
    "LOWER",
    "MAX",
    "MEDIAN",
    "MIN",
    "MOD",
    "NOT",
    "OR",
    "PI",
    "POWER",
    "RIGHT",
    "ROUND",
    "SQRT",
    "STDEV",
    "SUM",
    "SUMIF",
    "TRIM",
    "UPPER",
];

/// A value: of a cell, or part of a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Empty,
    Num(f64),
    Text(String),
    Bool(bool),
    Err(&'static str),
}

impl V {
    /// As a cell shows it.
    pub fn show(&self) -> String {
        match self {
            V::Empty => String::new(),
            V::Num(n) => show_num(*n),
            V::Text(s) => s.clone(),
            V::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            V::Err(e) => (*e).to_string(),
        }
    }

    fn num(&self) -> Result<f64, &'static str> {
        match self {
            V::Empty => Ok(0.0),
            V::Num(n) => Ok(*n),
            V::Bool(b) => Ok(f64::from(u8::from(*b))),
            V::Text(s) => s.trim().parse::<f64>().map_err(|_| "#VALUE!"),
            V::Err(e) => Err(e),
        }
    }

    fn truth(&self) -> Result<bool, &'static str> {
        match self {
            V::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            V::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            v => v.num().map(|n| n != 0.0),
        }
    }
}

/// A number as a cell shows it: whole numbers without a decimal point, others to ten places
/// at most, very large or small ones in scientific notation.
pub fn show_num(n: f64) -> String {
    if !n.is_finite() {
        return "#NUM!".into();
    }
    if n == n.trunc() && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    if n.abs() >= 1e15 || n.abs() < 1e-6 {
        return format!("{n:e}");
    }
    let s = format!("{n:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What a typed text is when it isn't a formula: a number, TRUE or FALSE, else text.
pub fn literal(raw: &str) -> V {
    let s = raw.trim();
    if s.is_empty() {
        return V::Empty;
    }
    // A code with a leading zero (a commune's 010201, a phone number) stays as typed.
    if s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) {
        return V::Text(raw.to_string());
    }
    if let Ok(n) = ungrouped(s).parse::<f64>()
        && n.is_finite()
    {
        return V::Num(n);
    }
    if s.eq_ignore_ascii_case("true") {
        return V::Bool(true);
    }
    if s.eq_ignore_ascii_case("false") {
        return V::Bool(false);
    }
    V::Text(raw.to_string())
}

/// A number written with thousands commas (1,234.5) without them; other text as it is.
fn ungrouped(s: &str) -> std::borrow::Cow<'_, str> {
    let whole = s.split('.').next().unwrap_or(s);
    let whole = whole.strip_prefix('-').unwrap_or(whole);
    let groups: Vec<&str> = whole.split(',').collect();
    let grouped = groups.len() > 1
        && groups.first().is_some_and(|g| (1..=3).contains(&g.len()))
        && groups.iter().skip(1).all(|g| g.len() == 3)
        && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()));
    if grouped { std::borrow::Cow::Owned(s.replace(',', "")) } else { std::borrow::Cow::Borrowed(s) }
}

/// A column's letters: A to Z, then AA, AB and on.
pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// A cell's name, as B3.
pub fn cell_name(p: Pos) -> String {
    format!("{}{}", col_name(p.0), p.1 + 1)
}

/// A cell reference (`B3`, `$B$3`): its place, and whether its column and row are fixed ($).
fn parse_ref(s: &str) -> Option<(Pos, bool, bool)> {
    let b = s.as_bytes();
    let mut i = 0;
    let col_abs = b.first() == Some(&b'$');
    i += usize::from(col_abs);
    let cs = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    let letters = &s[cs..i];
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let row_abs = b.get(i) == Some(&b'$');
    i += usize::from(row_abs);
    let digits = &s[i..];
    if digits.is_empty() || !digits.bytes().all(|d| d.is_ascii_digit()) {
        return None;
    }
    let mut col: u32 = 0;
    for ch in letters.bytes() {
        col = col * 26 + u32::from(ch.to_ascii_uppercase() - b'A') + 1;
    }
    let row: u32 = digits.parse().ok()?;
    if row < 1 || col < 1 {
        return None;
    }
    Some(((col - 1, row - 1), col_abs, row_abs))
}

// ---------------------------------------------------------------------------------------------
// Formulas: tokens, then a tree, then a value.

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    /// A cell or range, with its sheet's name if it names one.
    Ref(Option<String>, Pos, Option<Pos>),
    Name(String),
    Op(&'static str),
    Open,
    Close,
    Comma,
}

fn tokens(src: &str) -> Result<Vec<Tok>, &'static str> {
    let c: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let word = |i: &mut usize| {
        let s = *i;
        while *i < c.len() && (c[*i].is_alphanumeric() || matches!(c[*i], '_' | '$' | '.')) {
            *i += 1;
        }
        c[s..*i].iter().collect::<String>()
    };
    while i < c.len() {
        let ch = c[i];
        match ch {
            ' ' | '\t' => i += 1,
            '0'..='9' | '.' => {
                let s = i;
                while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                    i += 1;
                }
                if i < c.len() && matches!(c[i], 'e' | 'E') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                    i += 2;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let s: String = c[s..i].iter().collect();
                out.push(Tok::Num(s.parse().map_err(|_| "#VALUE!")?));
            }
            '"' => {
                let mut s = String::new();
                i += 1;
                loop {
                    match c.get(i) {
                        None => return Err("#VALUE!"),
                        Some('"') if c.get(i + 1) == Some(&'"') => {
                            s.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some(x) => {
                            s.push(*x);
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Str(s));
            }
            '\'' => {
                // A quoted sheet name: 'My Sheet'!A1.
                let s = i + 1;
                i = s;
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                let name: String = c[s..i.min(c.len())].iter().collect();
                i += 1;
                if c.get(i) != Some(&'!') {
                    return Err("#REF!");
                }
                i += 1;
                out.push(reference(Some(name), &word(&mut i), &c, &mut i)?);
            }
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' | ';' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '<' | '>' => {
                let two: String = c[i..(i + 2).min(c.len())].iter().collect();
                let op = match two.as_str() {
                    "<=" => "<=",
                    ">=" => ">=",
                    "<>" => "<>",
                    _ if ch == '<' => "<",
                    _ => ">",
                };
                i += op.len();
                out.push(Tok::Op(op));
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '%' | '=' => {
                out.push(Tok::Op(match ch {
                    '+' => "+",
                    '-' => "-",
                    '*' => "*",
                    '/' => "/",
                    '^' => "^",
                    '&' => "&",
                    '%' => "%",
                    _ => "=",
                }));
                i += 1;
            }
            x if x.is_alphabetic() || x == '$' || x == '_' => {
                let w = word(&mut i);
                if c.get(i) == Some(&'!') {
                    i += 1;
                    let r = word(&mut i);
                    out.push(reference(Some(w), &r, &c, &mut i)?);
                } else if c.get(i) == Some(&'(') {
                    out.push(Tok::Name(w.to_ascii_uppercase()));
                } else if parse_ref(&w).is_some() {
                    out.push(reference(None, &w, &c, &mut i)?);
                } else {
                    out.push(Tok::Name(w.to_ascii_uppercase()));
                }
            }
            _ => return Err("#VALUE!"),
        }
    }
    Ok(out)
}

/// A cell or range token from its first cell `w`, reading `:B9` after it if there is one.
fn reference(sheet: Option<String>, w: &str, c: &[char], i: &mut usize) -> Result<Tok, &'static str> {
    let (a, _, _) = parse_ref(w).ok_or("#REF!")?;
    if c.get(*i) == Some(&':') {
        let s = *i + 1;
        let mut j = s;
        while j < c.len() && (c[j].is_alphanumeric() || c[j] == '$') {
            j += 1;
        }
        let w2: String = c[s..j].iter().collect();
        let (b, _, _) = parse_ref(&w2).ok_or("#REF!")?;
        *i = j;
        return Ok(Tok::Ref(sheet, a, Some(b)));
    }
    Ok(Tok::Ref(sheet, a, None))
}

#[derive(Clone, Debug)]
enum E {
    Lit(V),
    Cell(Option<String>, Pos),
    Range(Option<String>, Pos, Pos),
    Neg(Box<E>),
    Pct(Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Call(String, Vec<E>),
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn op(&mut self, ops: &[&'static str]) -> Option<&'static str> {
        if let Some(Tok::Op(o)) = self.peek()
            && let Some(f) = ops.iter().find(|x| *x == o)
        {
            self.i += 1;
            return Some(*f);
        }
        None
    }

    fn compare(&mut self) -> Result<E, &'static str> {
        let mut l = self.concat()?;
        while let Some(o) = self.op(&["=", "<>", "<", ">", "<=", ">="]) {
            l = E::Bin(o, Box::new(l), Box::new(self.concat()?));
        }
        Ok(l)
    }

    fn concat(&mut self) -> Result<E, &'static str> {
        let mut l = self.sum()?;
        while self.op(&["&"]).is_some() {
            l = E::Bin("&", Box::new(l), Box::new(self.sum()?));
        }
        Ok(l)
    }

    fn sum(&mut self) -> Result<E, &'static str> {
        let mut l = self.product()?;
        while let Some(o) = self.op(&["+", "-"]) {
            l = E::Bin(o, Box::new(l), Box::new(self.product()?));
        }
        Ok(l)
    }

    fn product(&mut self) -> Result<E, &'static str> {
        let mut l = self.power()?;
        while let Some(o) = self.op(&["*", "/"]) {
            l = E::Bin(o, Box::new(l), Box::new(self.power()?));
        }
        Ok(l)
    }

    fn power(&mut self) -> Result<E, &'static str> {
        let mut l = self.unary()?;
        while self.op(&["^"]).is_some() {
            l = E::Bin("^", Box::new(l), Box::new(self.unary()?));
        }
        Ok(l)
    }

    fn unary(&mut self) -> Result<E, &'static str> {
        if self.op(&["-"]).is_some() {
            return Ok(E::Neg(Box::new(self.unary()?)));
        }
        if self.op(&["+"]).is_some() {
            return self.unary();
        }
        let mut e = self.atom()?;
        while self.op(&["%"]).is_some() {
            e = E::Pct(Box::new(e));
        }
        Ok(e)
    }

    fn atom(&mut self) -> Result<E, &'static str> {
        let t = self.t.get(self.i).cloned().ok_or("#VALUE!")?;
        self.i += 1;
        Ok(match t {
            Tok::Num(n) => E::Lit(V::Num(n)),
            Tok::Str(s) => E::Lit(V::Text(s)),
            Tok::Ref(s, a, None) => E::Cell(s, a),
            Tok::Ref(s, a, Some(b)) => E::Range(s, (a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1))),
            Tok::Open => {
                let e = self.compare()?;
                if self.peek() != Some(&Tok::Close) {
                    return Err("#VALUE!");
                }
                self.i += 1;
                e
            }
            Tok::Name(n) if n == "TRUE" && self.peek() != Some(&Tok::Open) => E::Lit(V::Bool(true)),
            Tok::Name(n) if n == "FALSE" && self.peek() != Some(&Tok::Open) => E::Lit(V::Bool(false)),
            Tok::Name(n) => {
                if self.peek() != Some(&Tok::Open) {
                    return Err("#NAME?");
                }
                self.i += 1;
                let mut args = Vec::new();
                if self.peek() == Some(&Tok::Close) {
                    self.i += 1;
                } else {
                    loop {
                        args.push(self.compare()?);
                        match self.peek() {
                            Some(Tok::Comma) => self.i += 1,
                            Some(Tok::Close) => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err("#VALUE!"),
                        }
                    }
                }
                E::Call(n, args)
            }
            _ => return Err("#VALUE!"),
        })
    }
}

fn parse(src: &str) -> Result<E, &'static str> {
    let mut p = Parser { t: tokens(src)?, i: 0 };
    let e = p.compare()?;
    if p.i != p.t.len() {
        return Err("#VALUE!");
    }
    Ok(e)
}

/// How deep formulas may lean on each other in one reading: past it, a cell says #DEPTH!.
/// The workbook reads its formulas top to bottom first ([`Book::warm`]), so a long column of
/// formulas each using the one above stays shallow.
const DEPTH: usize = 200;

struct Ctx<'a> {
    sheets: &'a [Sheet],
    cache: &'a mut HashMap<(usize, Pos), V>,
    stack: Vec<(usize, Pos)>,
}

impl Ctx<'_> {
    fn sheet_of(&self, name: &Option<String>, here: usize) -> Option<usize> {
        match name {
            None => Some(here),
            Some(n) => self.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(n)),
        }
    }

    fn cell(&mut self, s: usize, p: Pos) -> V {
        if let Some(v) = self.cache.get(&(s, p)) {
            return v.clone();
        }
        let sheets = self.sheets;
        let Some(raw) = sheets.get(s).and_then(|sh| sh.cells.get(&p)) else { return V::Empty };
        let Some(f) = raw.strip_prefix('=') else { return literal(raw) };
        if self.stack.contains(&(s, p)) {
            return V::Err("#CYCLE!");
        }
        if self.stack.len() >= DEPTH {
            return V::Err("#DEPTH!");
        }
        self.stack.push((s, p));
        let v = match parse(f) {
            Ok(e) => self.eval(&e, s),
            Err(e) => V::Err(e),
        };
        self.stack.pop();
        self.cache.insert((s, p), v.clone());
        v
    }

    fn eval(&mut self, e: &E, here: usize) -> V {
        match e {
            E::Lit(v) => v.clone(),
            E::Cell(sh, p) => match self.sheet_of(sh, here) {
                Some(s) => self.cell(s, *p),
                None => V::Err("#REF!"),
            },
            E::Range(..) => V::Err("#VALUE!"),
            E::Neg(x) => match self.eval(x, here).num() {
                Ok(n) => V::Num(-n),
                Err(e) => V::Err(e),
            },
            E::Pct(x) => match self.eval(x, here).num() {
                Ok(n) => V::Num(n / 100.0),
                Err(e) => V::Err(e),
            },
            E::Bin(op, a, b) => {
                let (a, b) = (self.eval(a, here), self.eval(b, here));
                binary(op, &a, &b)
            }
            E::Call(name, args) => self.call(name, args, here),
        }
    }

    /// The values of `args`, ranges spread out (their empty cells left out).
    fn spread(&mut self, args: &[E], here: usize) -> Vec<(V, bool)> {
        let mut out = Vec::new();
        for a in args {
            if let E::Range(sh, lo, hi) = a {
                let Some(s) = self.sheet_of(sh, here) else {
                    out.push((V::Err("#REF!"), false));
                    continue;
                };
                for p in self.range_cells(s, *lo, *hi) {
                    let v = self.cell(s, p);
                    if v != V::Empty {
                        out.push((v, true));
                    }
                }
            } else {
                out.push((self.eval(a, here), false));
            }
        }
        out
    }

    /// The cells of a range that hold something, in reading order (a range over a whole sheet
    /// stays as quick as its filled cells).
    fn range_cells(&self, s: usize, lo: Pos, hi: Pos) -> Vec<Pos> {
        let Some(sh) = self.sheets.get(s) else { return Vec::new() };
        let area = u64::from(hi.0 - lo.0 + 1) * u64::from(hi.1 - lo.1 + 1);
        if area <= sh.cells.len() as u64 * 2 {
            let mut v = Vec::new();
            for r in lo.1..=hi.1 {
                for c in lo.0..=hi.0 {
                    if sh.cells.contains_key(&(c, r)) {
                        v.push((c, r));
                    }
                }
            }
            v
        } else {
            let mut v: Vec<Pos> = sh.cells.keys().filter(|p| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1).copied().collect();
            v.sort_by_key(|p| (p.1, p.0));
            v
        }
    }

    /// The numbers among `args`: in ranges, numbers only; given directly, anything that reads as
    /// one. An error among them is the answer.
    fn numbers(&mut self, args: &[E], here: usize) -> Result<Vec<f64>, &'static str> {
        let mut out = Vec::new();
        for (v, in_range) in self.spread(args, here) {
            match (v, in_range) {
                (V::Err(e), _) => return Err(e),
                (V::Num(n), _) => out.push(n),
                (_, true) => {}
                (v, false) => out.push(v.num()?),
            }
        }
        Ok(out)
    }

    fn arg(&mut self, args: &[E], i: usize, here: usize) -> V {
        args.get(i).map_or(V::Empty, |a| self.eval(a, here))
    }

    fn call(&mut self, name: &str, args: &[E], here: usize) -> V {
        self.function(name, args, here).unwrap_or_else(V::Err)
    }

    fn function(&mut self, name: &str, args: &[E], here: usize) -> Result<V, &'static str> {
        let num = |v: V| v.num();
        Ok(match name {
            "SUM" => V::Num(self.numbers(args, here)?.iter().sum()),
            "AVERAGE" => {
                let n = self.numbers(args, here)?;
                if n.is_empty() {
                    return Err("#DIV/0!");
                }
                V::Num(n.iter().sum::<f64>() / n.len() as f64)
            }
            "MIN" => V::Num(self.numbers(args, here)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => V::Num(self.numbers(args, here)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "COUNT" => V::Num(self.spread(args, here).iter().filter(|(v, _)| matches!(v, V::Num(_))).count() as f64),
            "COUNTA" => V::Num(self.spread(args, here).iter().filter(|(v, _)| *v != V::Empty).count() as f64),
            "MEDIAN" => {
                let mut n = self.numbers(args, here)?;
                if n.is_empty() {
                    return Err("#NUM!");
                }
                n.sort_by(f64::total_cmp);
                let m = n.len() / 2;
                V::Num(if n.len() % 2 == 0 { (n[m - 1] + n[m]) / 2.0 } else { n[m] })
            }
            "STDEV" => {
                let n = self.numbers(args, here)?;
                if n.len() < 2 {
                    return Err("#DIV/0!");
                }
                let mean = n.iter().sum::<f64>() / n.len() as f64;
                V::Num((n.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n.len() - 1) as f64).sqrt())
            }
            "ROUND" => {
                let x = num(self.arg(args, 0, here))?;
                let d = num(self.arg(args, 1, here))?.trunc() as i32;
                let f = 10f64.powi(d);
                V::Num((x * f).round() / f)
            }
            "INT" => V::Num(num(self.arg(args, 0, here))?.floor()),
            "ABS" => V::Num(num(self.arg(args, 0, here))?.abs()),
            "SQRT" => {
                let x = num(self.arg(args, 0, here))?;
                if x < 0.0 {
                    return Err("#NUM!");
                }
                V::Num(x.sqrt())
            }
            "POWER" => V::Num(num(self.arg(args, 0, here))?.powf(num(self.arg(args, 1, here))?)),
            "MOD" => {
                let (a, b) = (num(self.arg(args, 0, here))?, num(self.arg(args, 1, here))?);
                if b == 0.0 {
                    return Err("#DIV/0!");
                }
                V::Num(a - b * (a / b).floor())
            }
            "PI" => V::Num(std::f64::consts::PI),
            "IF" => {
                if args.is_empty() {
                    return Err("#VALUE!");
                }
                let c = self.arg(args, 0, here).truth()?;
                if c {
                    self.arg(args, 1, here)
                } else if args.len() > 2 {
                    self.arg(args, 2, here)
                } else {
                    V::Bool(false)
                }
            }
            "AND" | "OR" => {
                let vals = self.spread(args, here);
                let mut all = true;
                let mut any = false;
                for (v, _) in vals {
                    let b = v.truth()?;
                    all &= b;
                    any |= b;
                }
                V::Bool(if name == "AND" { all } else { any })
            }
            "NOT" => V::Bool(!self.arg(args, 0, here).truth()?),
            "CONCAT" => {
                let mut s = String::new();
                for (v, _) in self.spread(args, here) {
                    if let V::Err(e) = v {
                        return Err(e);
                    }
                    s.push_str(&v.show());
                }
                V::Text(s)
            }
            "LEN" => V::Num(text(&self.arg(args, 0, here))?.chars().count() as f64),
            "UPPER" => V::Text(text(&self.arg(args, 0, here))?.to_uppercase()),
            "LOWER" => V::Text(text(&self.arg(args, 0, here))?.to_lowercase()),
            "TRIM" => V::Text(text(&self.arg(args, 0, here))?.split_whitespace().collect::<Vec<_>>().join(" ")),
            "LEFT" | "RIGHT" => {
                let s = text(&self.arg(args, 0, here))?;
                let n = if args.len() > 1 { num(self.arg(args, 1, here))?.max(0.0) as usize } else { 1 };
                let ch: Vec<char> = s.chars().collect();
                let n = n.min(ch.len());
                V::Text(if name == "LEFT" { ch[..n].iter().collect() } else { ch[ch.len() - n..].iter().collect() })
            }
            "COUNTIF" | "SUMIF" | "AVERAGEIF" => {
                let (Some(E::Range(sh, lo, hi)), Some(crit)) = (args.first(), args.get(1)) else { return Err("#VALUE!") };
                let s = self.sheet_of(sh, here).ok_or("#REF!")?;
                let crit = self.eval(crit, here);
                let cells = self.range_cells(s, *lo, *hi);
                // The numbers summed: in the third range, at the same place, else the first.
                let sum_at = match args.get(2) {
                    Some(E::Range(sh2, lo2, _)) => Some((self.sheet_of(sh2, here).ok_or("#REF!")?, *lo2)),
                    Some(_) => return Err("#VALUE!"),
                    None => None,
                };
                let (mut count, mut total) = (0.0, 0.0);
                for p in cells {
                    let v = self.cell(s, p);
                    if !matches_criterion(&v, &crit) {
                        continue;
                    }
                    count += 1.0;
                    let x = match sum_at {
                        Some((s2, lo2)) => self.cell(s2, (lo2.0 + p.0 - lo.0, lo2.1 + p.1 - lo.1)),
                        None => v,
                    };
                    if let V::Num(n) = x {
                        total += n;
                    }
                }
                match name {
                    "COUNTIF" => V::Num(count),
                    "SUMIF" => V::Num(total),
                    _ if count == 0.0 => return Err("#DIV/0!"),
                    _ => V::Num(total / count),
                }
            }
            _ => return Err("#NAME?"),
        })
    }
}

fn text(v: &V) -> Result<String, &'static str> {
    match v {
        V::Err(e) => Err(e),
        v => Ok(v.show()),
    }
}

/// Whether `v` meets a COUNTIF criterion: a value it equals, or text such as ">5", "<>x", "=a".
fn matches_criterion(v: &V, crit: &V) -> bool {
    let (op, rhs) = match crit {
        V::Text(s) => {
            let s = s.trim();
            let op = ["<=", ">=", "<>", "<", ">", "="].into_iter().find(|o| s.starts_with(o)).unwrap_or("=");
            let rest = s.strip_prefix(op).unwrap_or(s);
            (op, literal(rest))
        }
        other => ("=", other.clone()),
    };
    if matches!(v, V::Empty) && op != "<>" {
        return false;
    }
    // A number is compared with numbers, text with text, as spreadsheets count.
    if matches!(v, V::Text(_)) != matches!(rhs, V::Text(_)) {
        return op == "<>";
    }
    match binary(op, v, &rhs) {
        V::Bool(b) => b,
        _ => false,
    }
}

fn binary(op: &str, a: &V, b: &V) -> V {
    if let V::Err(e) = a {
        return V::Err(e);
    }
    if let V::Err(e) = b {
        return V::Err(e);
    }
    match op {
        "&" => V::Text(a.show() + &b.show()),
        "=" | "<>" | "<" | ">" | "<=" | ">=" => {
            let ord = compare(a, b);
            V::Bool(match op {
                "=" => ord.is_eq(),
                "<>" => !ord.is_eq(),
                "<" => ord.is_lt(),
                ">" => ord.is_gt(),
                "<=" => ord.is_le(),
                _ => ord.is_ge(),
            })
        }
        _ => {
            let (x, y) = match (a.num(), b.num()) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(e), _) | (_, Err(e)) => return V::Err(e),
            };
            match op {
                "+" => V::Num(x + y),
                "-" => V::Num(x - y),
                "*" => V::Num(x * y),
                "/" if y == 0.0 => V::Err("#DIV/0!"),
                "/" => V::Num(x / y),
                _ => {
                    let p = x.powf(y);
                    if p.is_finite() { V::Num(p) } else { V::Err("#NUM!") }
                }
            }
        }
    }
}

/// Numbers before text, text without regard to case, as spreadsheets sort.
fn compare(a: &V, b: &V) -> std::cmp::Ordering {
    let is_text = |v: &V| matches!(v, V::Text(_));
    match (is_text(a), is_text(b)) {
        (false, false) => a.num().unwrap_or(0.0).total_cmp(&b.num().unwrap_or(0.0)),
        (true, true) => a.show().to_lowercase().cmp(&b.show().to_lowercase()),
        (false, true) => {
            if matches!(a, V::Empty) && b.show().is_empty() {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Less
            }
        }
        (true, false) => compare(b, a).reverse(),
    }
}

/// Moves the cell references in `formula` (text after the `=`) for `count` rows or columns
/// inserted at `at` (`count` < 0: removed from `at` on): references past `at` move; those to a
/// removed cell become #REF!. Fixed ($) references move too, as in spreadsheets; references to
/// other sheets stay (a row added here isn't added there), and text in quotes is left alone.
pub fn shift_refs(formula: &str, columns: bool, at: u32, count: i64) -> String {
    map_refs(formula, false, &|p, _, _| {
        let (v, keep) = if columns { (p.0, p.1) } else { (p.1, p.0) };
        let moved = if i64::from(v) < i64::from(at) {
            Some(v)
        } else if count < 0 && i64::from(v) < i64::from(at) - count {
            None
        } else {
            u32::try_from(i64::from(v) + count).ok()
        };
        moved.map(|m| if columns { (m, keep) } else { (keep, m) })
    })
}

/// A formula copied `dc` columns and `dr` rows away: its references move as far, but for the
/// fixed ($) parts; one moved off the sheet becomes #REF!.
pub fn move_refs(formula: &str, dc: i64, dr: i64) -> String {
    map_refs(formula, true, &|p, col_fixed, row_fixed| {
        let c = if col_fixed { Some(p.0) } else { u32::try_from(i64::from(p.0) + dc).ok() };
        let r = if row_fixed { Some(p.1) } else { u32::try_from(i64::from(p.1) + dr).ok() };
        c.zip(r)
    })
}

/// `formula` with each cell reference's place replaced by `f`'s (#REF! where it gives none),
/// its $ marks kept; references to other sheets only if `other_sheets`.
fn map_refs(formula: &str, other_sheets: bool, f: &dyn Fn(Pos, bool, bool) -> Option<Pos>) -> String {
    let c: Vec<char> = formula.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut after_sheet = false;
    while i < c.len() {
        let ch = c[i];
        if ch == '"' {
            let s = i;
            i += 1;
            while i < c.len() {
                if c[i] == '"' {
                    if c.get(i + 1) == Some(&'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i = (i + 1).min(c.len());
            out.extend(&c[s..i]);
            continue;
        }
        if ch == '\'' {
            let s = i;
            i += 1;
            while i < c.len() && c[i] != '\'' {
                i += 1;
            }
            i = (i + 1).min(c.len());
            out.extend(&c[s..i]);
            continue;
        }
        if ch.is_alphabetic() || ch == '$' {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || matches!(c[i], '$' | '_' | '.')) {
                i += 1;
            }
            let w: String = c[s..i].iter().collect();
            let next = c.get(i).copied();
            if next == Some('!') {
                out.push_str(&w);
                out.push('!');
                i += 1;
                after_sheet = true;
                continue;
            }
            match parse_ref(&w) {
                Some((p, ca, ra)) if next != Some('(') && (other_sheets || !after_sheet) => match f(p, ca, ra) {
                    Some(p) => {
                        out.push_str(&format!("{}{}{}{}", if ca { "$" } else { "" }, col_name(p.0), if ra { "$" } else { "" }, p.1 + 1));
                    }
                    None => out.push_str("#REF!"),
                },
                _ => out.push_str(&w),
            }
            // A range's second cell is the same sheet's as its first.
            if next != Some(':') {
                after_sheet = false;
            }
            continue;
        }
        out.push(ch);
        if ch != ':' {
            after_sheet = false;
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The workbook.

/// How a cell looks: bold or italic text, its colours, and how its number is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fmt {
    pub bold: bool,
    pub italic: bool,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    /// Decimal places shown (the number itself is kept whole).
    pub dp: Option<u8>,
    pub thousands: bool,
    pub percent: bool,
    /// A currency's sign: before the number (`$`), or after it for the riel (`៛`).
    pub currency: Option<String>,
    /// The number is a day number, shown as a date.
    pub date: bool,
    /// Long text goes on in further lines, within the column.
    pub wrap: bool,
}

impl Fmt {
    pub fn is_plain(&self) -> bool {
        *self == Fmt::default()
    }

    fn to_json(&self) -> serde_json::Value {
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let mut m = serde_json::Map::new();
        if self.bold {
            m.insert("b".into(), true.into());
        }
        if self.italic {
            m.insert("i".into(), true.into());
        }
        if let Some(c) = self.fg {
            m.insert("fg".into(), hex(c).into());
        }
        if let Some(c) = self.bg {
            m.insert("bg".into(), hex(c).into());
        }
        if let Some(d) = self.dp {
            m.insert("dp".into(), d.into());
        }
        if self.thousands {
            m.insert("th".into(), true.into());
        }
        if self.percent {
            m.insert("pct".into(), true.into());
        }
        if let Some(c) = &self.currency {
            m.insert("cur".into(), c.clone().into());
        }
        if self.date {
            m.insert("date".into(), true.into());
        }
        if self.wrap {
            m.insert("wrap".into(), true.into());
        }
        serde_json::Value::Object(m)
    }

    fn from_json(v: &serde_json::Value) -> Fmt {
        let flag = |k: &str| v.get(k).and_then(serde_json::Value::as_bool).unwrap_or(false);
        let color = |k: &str| {
            let s = v.get(k)?.as_str()?.strip_prefix('#')?;
            let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
            Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
        };
        Fmt {
            bold: flag("b"),
            italic: flag("i"),
            fg: color("fg"),
            bg: color("bg"),
            dp: v.get("dp").and_then(serde_json::Value::as_u64).map(|d| d.min(10) as u8),
            thousands: flag("th"),
            percent: flag("pct"),
            currency: v.get("cur").and_then(serde_json::Value::as_str).map(|c| c.chars().take(8).collect()),
            date: flag("date"),
            wrap: flag("wrap"),
        }
    }
}

/// A value as a cell with format `f` shows it.
pub fn shown(v: &V, f: Option<&Fmt>) -> String {
    let (V::Num(n), Some(f)) = (v, f) else { return v.show() };
    if !n.is_finite() {
        return v.show();
    }
    if f.date {
        return date_text(*n);
    }
    let n = if f.percent { n * 100.0 } else { *n };
    let mut s = match f.dp {
        Some(d) => {
            // A half rounds away from nought, as spreadsheets round it: 0.25 is 0.3.
            let scale = 10f64.powi(i32::from(d));
            let up = (n.abs() * scale * (1.0 + 1e-15) + 0.5).floor() / scale;
            let n = if n.abs() * scale < 1e15 { up.copysign(n) } else { n };
            format!("{:.*}", usize::from(d), if n == 0.0 { 0.0 } else { n })
        }
        None => show_num(n),
    };
    if f.thousands && !s.contains('e') {
        let (sign, rest) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
        let (whole, frac) = rest.split_once('.').map_or((rest, None), |(w, f)| (w, Some(f)));
        let mut g = String::new();
        for (i, ch) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(ch);
        }
        s = match frac {
            Some(f) => format!("{sign}{g}.{f}"),
            None => format!("{sign}{g}"),
        };
    }
    if f.percent {
        s.push('%');
    }
    match f.currency.as_deref() {
        Some("៛") => format!("{s} ៛"),
        Some(c) => match s.strip_prefix('-') {
            Some(rest) => format!("-{c}{rest}"),
            None => format!("{c}{s}"),
        },
        None => s,
    }
}

/// The layer or standalone table a sheet was loaded from: it can be loaded again, and its
/// changed cells written back.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub table: bool,
    pub name: String,
}

/// A sheet: its name, the cells that hold something, how they look, and the columns given a
/// width; for a sheet loaded from a layer, the layer and which of its rows each sheet row holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub cells: HashMap<Pos, String>,
    pub widths: BTreeMap<u32, f32>,
    /// Rows given a height; others are as high as their text's lines.
    pub heights: BTreeMap<u32, f32>,
    pub fmt: HashMap<Pos, Fmt>,
    pub link: Option<Link>,
    /// Sheet row → the linked layer's row it holds.
    pub ids: BTreeMap<u32, u64>,
    /// The PivotTable this sheet shows, built again from its source when it changes.
    pub pivot: Option<crate::pivot::Pivot>,
    /// The filter's header row, when the sheet has one (its buttons in that row's cells).
    pub filter_row: Option<u32>,
    /// Filtered columns and the values they show (as the cells show them); other rows hidden.
    pub filters: BTreeMap<u32, BTreeSet<String>>,
    /// Rows kept in view at the top as the rest scroll (Freeze Panes).
    pub freeze: u32,
    /// Conditional formats: colour scales, data bars and highlights over ranges.
    pub rules: Vec<Rule>,
    /// Merged cells: each area shows its top-left cell across it.
    pub merges: Vec<(Pos, Pos)>,
    /// Drop-down lists: the cells of an area take one of these values.
    pub lists: Vec<(Pos, Pos, Vec<String>)>,
}

/// A conditional format of a range: how its cells look follows their values.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub lo: Pos,
    pub hi: Pos,
    pub kind: RuleKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuleKind {
    /// From red at the lowest number through yellow to green at the highest.
    Scale,
    /// A bar in each cell as long as its number is large.
    Bars,
    /// A fill where the value is greater than, less than or equal to this.
    Greater(f64, [u8; 3]),
    Less(f64, [u8; 3]),
    Equal(String, [u8; 3]),
}

impl Rule {
    pub fn covers(&self, p: Pos) -> bool {
        p.0 >= self.lo.0 && p.0 <= self.hi.0 && p.1 >= self.lo.1 && p.1 <= self.hi.1
    }

    fn to_json(&self) -> serde_json::Value {
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let (kind, value, color) = match &self.kind {
            RuleKind::Scale => ("scale", serde_json::Value::Null, None),
            RuleKind::Bars => ("bars", serde_json::Value::Null, None),
            RuleKind::Greater(v, c) => ("greater", serde_json::json!(v), Some(hex(*c))),
            RuleKind::Less(v, c) => ("less", serde_json::json!(v), Some(hex(*c))),
            RuleKind::Equal(v, c) => ("equal", serde_json::json!(v), Some(hex(*c))),
        };
        serde_json::json!({"range": format!("{}:{}", cell_name(self.lo), cell_name(self.hi)), "kind": kind, "value": value, "color": color})
    }

    fn from_json(v: &serde_json::Value) -> Option<Rule> {
        let (lo, hi) = range_of(v.get("range")?.as_str()?)?;
        let color = || {
            let s = v.get("color")?.as_str()?.strip_prefix('#')?;
            let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
            Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
        };
        let num = || v.get("value").and_then(serde_json::Value::as_f64);
        let kind = match v.get("kind")?.as_str()? {
            "scale" => RuleKind::Scale,
            "bars" => RuleKind::Bars,
            "greater" => RuleKind::Greater(num()?, color()?),
            "less" => RuleKind::Less(num()?, color()?),
            "equal" => RuleKind::Equal(v.get("value")?.as_str()?.to_string(), color()?),
            _ => return None,
        };
        Some(Rule { lo, hi, kind })
    }
}

/// `A1:C9` as its corners (a single cell for `B2`).
pub fn range_of(s: &str) -> Option<(Pos, Pos)> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let (a, b) = (parse_ref(a.trim())?.0, parse_ref(b.trim())?.0);
    Some(((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1))))
}

/// A date's text, `2026-12-20`, from a spreadsheet's day number (days since 30 December 1899, as
/// Excel and LibreOffice count them).
pub fn date_text(serial: f64) -> String {
    // Howard Hinnant's civil-from-days, from days since 1970-01-01 (day 25,569).
    let z = serial.clamp(-3.0e6, 3.0e6).floor() as i64 - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Where index `i` goes when `n` rows or columns are inserted at `at` (`n` < 0: removed from
/// `at` on): none if it was removed.
fn moved_index(i: u32, at: u32, n: i64) -> Option<u32> {
    if i < at {
        Some(i)
    } else if n < 0 && i64::from(i) < i64::from(at) - n {
        None
    } else {
        u32::try_from(i64::from(i) + n).ok()
    }
}

impl Sheet {
    pub fn named(name: &str) -> Self {
        Sheet { name: name.to_string(), ..Sheet::default() }
    }

    /// One past the last column and row that hold something.
    pub fn extent(&self) -> (u32, u32) {
        self.cells.keys().fold((0, 0), |(c, r), p| (c.max(p.0 + 1), r.max(p.1 + 1)))
    }

    /// A sheet from rows of text: the first row in row 1.
    pub fn from_rows(name: &str, rows: &[Vec<String>]) -> Self {
        let mut s = Sheet::named(name);
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    s.cells.insert((c as u32, r as u32), v.clone());
                }
            }
        }
        s
    }
}

/// A change that can be undone: cells' earlier texts, or a whole sheet as it was.
#[derive(Clone, Debug)]
pub enum Undo {
    Cells(usize, Vec<(Pos, Option<String>)>),
    Sheet(usize, Box<Sheet>),
    Sheets(Vec<Sheet>, usize),
}

/// The Spreadsheet document: its sheets, the one shown, and the values worked out so far.
#[derive(Debug)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    pub active: usize,
    cache: HashMap<(usize, Pos), V>,
    warmed: bool,
    /// Counts the changes: what is worked out from the cells is kept until it moves.
    pub generation: u64,
    pub undo: Vec<Undo>,
    pub redo: Vec<Undo>,
}

impl Default for Book {
    fn default() -> Self {
        Book {
            sheets: vec![Sheet::named("Sheet1")],
            active: 0,
            cache: HashMap::new(),
            warmed: false,
            generation: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

/// How many changes can be undone.
const UNDO_MAX: usize = 100;

impl Book {
    pub fn sheet(&self) -> &Sheet {
        let i = self.active.min(self.sheets.len().saturating_sub(1));
        &self.sheets[i]
    }

    /// Whether the workbook is as new: one empty sheet.
    pub fn is_blank(&self) -> bool {
        self.sheets.len() == 1 && self.sheets[0].cells.is_empty() && self.sheets[0].widths.is_empty()
    }

    /// What a cell of the sheet shown holds, as typed.
    pub fn raw(&self, p: Pos) -> &str {
        self.sheet().cells.get(&p).map_or("", String::as_str)
    }

    /// Reads every formula once, sheet by sheet, top to bottom, so a formula reads the ones it
    /// uses already worked out (a long chain stays shallow).
    fn warm(&mut self) {
        if self.warmed {
            return;
        }
        self.warmed = true;
        let sheets = &self.sheets;
        let mut ctx = Ctx { sheets, cache: &mut self.cache, stack: Vec::new() };
        for (s, sh) in sheets.iter().enumerate() {
            let mut f: Vec<Pos> = sh.cells.iter().filter(|(_, v)| v.starts_with('=')).map(|(p, _)| *p).collect();
            f.sort_by_key(|p| (p.1, p.0));
            for p in f {
                ctx.cell(s, p);
            }
        }
    }

    /// The cells of a range such as `Sheet1!A1:D10` (or `A1:D10` on the sheet shown) as rows of
    /// text, each as its cell shows it (formats too). A million cells at most.
    pub fn range_rows(&mut self, spec: &str) -> Result<Vec<Vec<String>>, String> {
        self.range_cells(spec, false)
    }

    /// As [`Book::range_rows`], without the rows the sheet's filter hides.
    pub fn range_shown(&mut self, spec: &str) -> Result<Vec<Vec<String>>, String> {
        self.range_cells(spec, true)
    }

    fn range_cells(&mut self, spec: &str, filtered: bool) -> Result<Vec<Vec<String>>, String> {
        let spec = spec.trim();
        let (sheet, cells) = match spec.rsplit_once('!') {
            Some((name, cells)) => {
                let name = name.trim_matches('\'');
                let s = self.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("no sheet {name}"))?;
                (s, cells)
            }
            None => (self.active, spec),
        };
        let (a, b) = cells.split_once(':').unwrap_or((cells, cells));
        let ((a, _, _), (b, _, _)) =
            (parse_ref(a.trim()).ok_or("not a range, as A1:D10")?, parse_ref(b.trim()).ok_or("not a range, as A1:D10")?);
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        if u64::from(hi.0 - lo.0 + 1) * u64::from(hi.1 - lo.1 + 1) > 1_000_000 {
            return Err("the range is larger than a million cells".into());
        }
        let fmt = self.sheets.get(sheet).map(|s| s.fmt.clone()).unwrap_or_default();
        let kept: Option<BTreeSet<u32>> = if filtered { self.shown_rows(sheet).map(|r| r.into_iter().collect()) } else { None };
        let rows = (lo.1..=hi.1).filter(|r| kept.as_ref().is_none_or(|k| k.contains(r)));
        Ok(rows.map(|r| (lo.0..=hi.0).map(|c| shown(&self.value_in(sheet, (c, r)), fmt.get(&(c, r)))).collect()).collect())
    }

    /// What a formula (with its `=` or without) works out to, read as a cell of the sheet shown.
    pub fn formula(&mut self, f: &str) -> V {
        self.warm();
        let here = self.active;
        let f = f.strip_prefix('=').unwrap_or(f);
        let mut ctx = Ctx { sheets: &self.sheets, cache: &mut self.cache, stack: Vec::new() };
        match parse(f) {
            Ok(e) => ctx.eval(&e, here),
            Err(e) => V::Err(e),
        }
    }

    /// A cell's value on sheet `s`.
    pub fn value_in(&mut self, s: usize, p: Pos) -> V {
        self.warm();
        let mut ctx = Ctx { sheets: &self.sheets, cache: &mut self.cache, stack: Vec::new() };
        ctx.cell(s, p)
    }

    /// A cell's value on the sheet shown.
    pub fn value(&mut self, p: Pos) -> V {
        self.value_in(self.active, p)
    }

    fn changed(&mut self) {
        self.cache.clear();
        self.warmed = false;
        self.generation = self.generation.wrapping_add(1);
    }

    /// The rows of sheet `s` its filter leaves shown, up to the last filled row (all rows past
    /// it are shown); none when nothing is filtered.
    pub fn shown_rows(&mut self, s: usize) -> Option<Vec<u32>> {
        let sh = self.sheets.get(s)?;
        let head = sh.filter_row?;
        if sh.filters.is_empty() {
            return None;
        }
        let filters = sh.filters.clone();
        let fmt = sh.fmt.clone();
        let rows = sh.extent().1;
        let mut out = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            let keep = r <= head || filters.iter().all(|(c, set)| set.contains(&shown(&self.value_in(s, (*c, r)), fmt.get(&(*c, r)))));
            if keep {
                out.push(r);
            }
        }
        Some(out)
    }

    /// The values column `c` of sheet `s` shows under its filter's header row, each once, in
    /// order, with how many rows show it (the filter's list). Ten thousand at most.
    pub fn column_values(&mut self, s: usize, c: u32) -> Vec<(String, usize)> {
        let Some(sh) = self.sheets.get(s) else { return Vec::new() };
        let head = sh.filter_row.unwrap_or(0);
        let fmt = sh.fmt.clone();
        let rows = sh.extent().1;
        let mut counts: HashMap<String, usize> = HashMap::new();
        for r in head + 1..rows {
            let v = self.value_in(s, (c, r));
            *counts.entry(shown(&v, fmt.get(&(c, r)))).or_default() += 1;
        }
        let mut v: Vec<(String, usize)> = counts.into_iter().collect();
        v.sort_by(|a, b| match (a.0.replace(',', "").parse::<f64>(), b.0.replace(',', "").parse::<f64>()) {
            (Ok(x), Ok(y)) => x.total_cmp(&y),
            _ => a.0.to_lowercase().cmp(&b.0.to_lowercase()),
        });
        v.truncate(10_000);
        v
    }

    /// Changes sheet `s` with `f`, as one change to undo.
    pub fn edit_sheet_at(&mut self, s: usize, f: impl FnOnce(&mut Sheet)) {
        let Some(sh) = self.sheets.get_mut(s) else { return };
        let before = sh.clone();
        f(sh);
        if *sh != before {
            self.push_undo(Undo::Sheet(s, Box::new(before)));
            self.changed();
        }
    }

    fn push_undo(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Sets cells of the sheet shown (empty text clears one), as one change to undo.
    pub fn set(&mut self, cells: Vec<(Pos, String)>) {
        let s = self.active;
        let mut old = Vec::with_capacity(cells.len());
        for (p, v) in cells {
            let before = self.sheets[s].cells.get(&p).cloned();
            if before.as_deref().unwrap_or("") == v {
                continue;
            }
            old.push((p, before));
            if v.is_empty() {
                self.sheets[s].cells.remove(&p);
            } else {
                self.sheets[s].cells.insert(p, v);
            }
        }
        if !old.is_empty() {
            self.push_undo(Undo::Cells(s, old));
            self.changed();
        }
    }

    /// Changes the sheet shown with `f`, as one change to undo.
    pub fn edit_sheet(&mut self, f: impl FnOnce(&mut Sheet)) {
        self.edit_sheet_at(self.active, f);
    }

    /// Changes the sheets themselves (added, removed, renamed), as one change to undo.
    pub fn edit_sheets(&mut self, f: impl FnOnce(&mut Vec<Sheet>, &mut usize)) {
        let before = (self.sheets.clone(), self.active);
        f(&mut self.sheets, &mut self.active);
        if self.sheets.is_empty() {
            self.sheets.push(Sheet::named("Sheet1"));
        }
        self.active = self.active.min(self.sheets.len() - 1);
        if self.sheets != before.0 || self.active != before.1 {
            self.push_undo(Undo::Sheets(before.0, before.1));
            self.changed();
        }
    }

    fn apply(&mut self, u: Undo) -> Undo {
        self.changed();
        match u {
            Undo::Cells(s, cells) => {
                let mut back = Vec::new();
                if let Some(sh) = self.sheets.get_mut(s) {
                    for (p, v) in cells {
                        back.push((p, sh.cells.get(&p).cloned()));
                        match v {
                            Some(v) => sh.cells.insert(p, v),
                            None => sh.cells.remove(&p),
                        };
                    }
                }
                self.active = s.min(self.sheets.len() - 1);
                Undo::Cells(s, back)
            }
            Undo::Sheet(s, sheet) => {
                let mut sheet = *sheet;
                if let Some(sh) = self.sheets.get_mut(s) {
                    std::mem::swap(sh, &mut sheet);
                }
                self.active = s.min(self.sheets.len() - 1);
                Undo::Sheet(s, Box::new(sheet))
            }
            Undo::Sheets(sheets, active) => {
                let back = Undo::Sheets(std::mem::replace(&mut self.sheets, sheets), self.active);
                self.active = active.min(self.sheets.len().saturating_sub(1));
                back
            }
        }
    }

    /// Undoes the last change; whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(u) = self.undo.pop() else { return false };
        let back = self.apply(u);
        self.redo.push(back);
        true
    }

    /// Redoes the last change undone; whether there was one.
    pub fn redo(&mut self) -> bool {
        let Some(u) = self.redo.pop() else { return false };
        let back = self.apply(u);
        self.undo.push(back);
        true
    }

    /// Inserts `n` rows (or columns) at `at` in the sheet shown, moving the cells and the
    /// formulas' references after it; `n` < 0 removes them.
    pub fn insert(&mut self, columns: bool, at: u32, n: i64) {
        self.edit_sheet(|sh| {
            let place = |p: Pos| {
                let (i, keep) = if columns { (p.0, p.1) } else { (p.1, p.0) };
                moved_index(i, at, n).map(|m| if columns { (m, keep) } else { (keep, m) })
            };
            let fmt = std::mem::take(&mut sh.fmt);
            sh.fmt = fmt.into_iter().filter_map(|(p, f)| place(p).map(|p| (p, f))).collect();
            // Areas move with their corners; one whose corner was removed goes.
            let area = |lo: Pos, hi: Pos| Some((place(lo)?, place(hi)?));
            let rules = std::mem::take(&mut sh.rules);
            sh.rules = rules.into_iter().filter_map(|r| area(r.lo, r.hi).map(|(lo, hi)| Rule { lo, hi, ..r })).collect();
            let merges = std::mem::take(&mut sh.merges);
            sh.merges = merges.into_iter().filter_map(|(lo, hi)| area(lo, hi)).collect();
            let lists = std::mem::take(&mut sh.lists);
            sh.lists = lists.into_iter().filter_map(|(lo, hi, v)| area(lo, hi).map(|(lo, hi)| (lo, hi, v))).collect();
            if !columns {
                let h = std::mem::take(&mut sh.heights);
                sh.heights = h.into_iter().filter_map(|(r, h)| moved_index(r, at, n).map(|r| (r, h))).collect();
                let ids = std::mem::take(&mut sh.ids);
                sh.ids = ids.into_iter().filter_map(|(r, id)| moved_index(r, at, n).map(|r| (r, id))).collect();
                if let Some(h) = sh.filter_row {
                    sh.filter_row = moved_index(h, at, n);
                    if sh.filter_row.is_none() {
                        sh.filters.clear();
                    }
                }
            } else {
                let f = std::mem::take(&mut sh.filters);
                sh.filters = f.into_iter().filter_map(|(c, v)| moved_index(c, at, n).map(|c| (c, v))).collect();
            }
            let cells = std::mem::take(&mut sh.cells);
            for (p, v) in cells {
                let (i, keep) = if columns { (p.0, p.1) } else { (p.1, p.0) };
                let Some(m) = moved_index(i, at, n) else { continue };
                let v = match v.strip_prefix('=') {
                    Some(f) => format!("={}", shift_refs(f, columns, at, n)),
                    None => v,
                };
                sh.cells.insert(if columns { (m, keep) } else { (keep, m) }, v);
            }
            if columns {
                let w = std::mem::take(&mut sh.widths);
                for (c, x) in w {
                    if c < at {
                        sh.widths.insert(c, x);
                    } else if (n > 0 || i64::from(c) >= i64::from(at) - n)
                        && let Ok(m) = u32::try_from(i64::from(c) + n)
                    {
                        sh.widths.insert(m, x);
                    }
                }
            }
        });
    }

    /// Sorts rows `rows` (inclusive) of the sheet shown by column `col`'s values, numbers before
    /// text, empty cells last.
    pub fn sort(&mut self, rows: (u32, u32), col: u32, descending: bool) {
        if rows.1 <= rows.0 {
            return;
        }
        let keys: Vec<(u32, V)> = (rows.0..=rows.1).map(|r| (r, self.value((col, r)))).collect();
        let mut order = keys;
        order.sort_by(|a, b| match (&a.1, &b.1) {
            (V::Empty, V::Empty) => std::cmp::Ordering::Equal,
            (V::Empty, _) => std::cmp::Ordering::Greater,
            (_, V::Empty) => std::cmp::Ordering::Less,
            (x, y) => {
                let o = compare(x, y);
                if descending { o.reverse() } else { o }
            }
        });
        self.edit_sheet(|sh| {
            let mut moved: Vec<(Pos, String)> = Vec::new();
            let mut fmts: Vec<(Pos, Fmt)> = Vec::new();
            let mut ids: Vec<(u32, u64)> = Vec::new();
            for (to, (from, _)) in order.iter().enumerate() {
                let to = rows.0 + to as u32;
                // A formula moved with its row reads the cells it read relative to the row.
                let dr = i64::from(to) - i64::from(*from);
                for (p, v) in sh.cells.iter().filter(|(p, _)| p.1 == *from) {
                    let v = match v.strip_prefix('=') {
                        Some(f) if dr != 0 => format!("={}", move_refs(f, 0, dr)),
                        _ => v.clone(),
                    };
                    moved.push(((p.0, to), v));
                }
                fmts.extend(sh.fmt.iter().filter(|(p, _)| p.1 == *from).map(|(p, f)| ((p.0, to), f.clone())));
                if let Some(id) = sh.ids.get(from) {
                    ids.push((to, *id));
                }
            }
            let outside = |p: &Pos| p.1 < rows.0 || p.1 > rows.1;
            sh.cells.retain(|p, _| outside(p));
            sh.fmt.retain(|p, _| outside(p));
            sh.ids.retain(|r, _| *r < rows.0 || *r > rows.1);
            sh.cells.extend(moved);
            sh.fmt.extend(fmts);
            sh.ids.extend(ids);
        });
    }

    /// Fills `to` from the cells `lo` to `hi` above it (`down`) or left of it: numbers that step
    /// evenly go on stepping, text ending in a number counts on, formulas move as copied, the
    /// rest repeats. `to` is the far corner of the area filled, past `hi`.
    pub fn fill(&mut self, lo: Pos, hi: Pos, to: Pos, down: bool) {
        let mut cells = Vec::new();
        let lines: Vec<u32> = if down { (lo.0..=hi.0).collect() } else { (lo.1..=hi.1).collect() };
        let (first, last, end) = if down { (lo.1, hi.1, to.1) } else { (lo.0, hi.0, to.0) };
        for line in lines {
            let at = |k: u32| if down { (line, k) } else { (k, line) };
            let src: Vec<String> = (first..=last).map(|k| self.raw(at(k)).to_string()).collect();
            let n = src.len().max(1);
            let nums: Option<Vec<f64>> = src
                .iter()
                .map(|r| match literal(r) {
                    V::Num(x) if !r.starts_with('=') => Some(x),
                    _ => None,
                })
                .collect();
            let step = nums.as_ref().filter(|v| v.len() >= 2).and_then(|v| Some((v.last()? - v.first()?) / (v.len() - 1) as f64));
            let base = nums.as_ref().and_then(|v| v.last().copied());
            for (j, k) in (last + 1..=end).enumerate() {
                let i = j % n;
                let raw = src.get(i).cloned().unwrap_or_default();
                let v = if let (Some(base), Some(step)) = (base, step) {
                    show_num(base + step * (j + 1) as f64)
                } else if let Some(f) = raw.strip_prefix('=') {
                    let d = i64::from(k) - i64::from(first + i as u32);
                    format!("={}", if down { move_refs(f, 0, d) } else { move_refs(f, d, 0) })
                } else if src.len() == 1
                    && let Some((head, num)) = trailing_number(&raw)
                {
                    format!("{head}{}", num.saturating_add(j as u64 + 1))
                } else {
                    raw
                };
                cells.push((at(k), v));
            }
        }
        self.set(cells);
    }

    /// Sets the format of the cells `lo` to `hi` of the sheet shown with `f`, as one change.
    /// A whole sheet at most (2 million cells).
    pub fn format(&mut self, lo: Pos, hi: Pos, f: impl Fn(&mut Fmt)) {
        if u64::from(hi.0 - lo.0 + 1) * u64::from(hi.1 - lo.1 + 1) > 2_000_000 {
            return;
        }
        self.edit_sheet(|sh| {
            for r in lo.1..=hi.1 {
                for c in lo.0..=hi.0 {
                    let mut x = sh.fmt.remove(&(c, r)).unwrap_or_default();
                    f(&mut x);
                    if !x.is_plain() {
                        sh.fmt.insert((c, r), x);
                    }
                }
            }
        });
    }

    /// The cells `lo` to `hi` of the sheet shown as tab-separated text (their values).
    pub fn copy_text(&mut self, lo: Pos, hi: Pos, formulas: bool) -> String {
        let mut lines = Vec::new();
        for r in lo.1..=hi.1 {
            let row: Vec<String> =
                (lo.0..=hi.0).map(|c| if formulas { self.raw((c, r)).to_string() } else { self.value((c, r)).show() }).collect();
            lines.push(row.join("\t"));
        }
        lines.join("\n")
    }

    /// The sheet's filled area as rows of shown values.
    pub fn rows(&mut self, s: usize) -> Vec<Vec<String>> {
        let (cols, rows) = self.sheets.get(s).map_or((0, 0), Sheet::extent);
        (0..rows).map(|r| (0..cols).map(|c| self.value_in(s, (c, r)).show()).collect()).collect()
    }

    /// The workbook as kept in a project.
    pub fn to_json(&self) -> serde_json::Value {
        let sheets: Vec<serde_json::Value> = self
            .sheets
            .iter()
            .map(|s| {
                let mut cells: Vec<(&Pos, &String)> = s.cells.iter().collect();
                cells.sort_by_key(|(p, _)| (p.1, p.0));
                let cells: serde_json::Map<String, serde_json::Value> =
                    cells.into_iter().map(|(p, v)| (cell_name(*p), serde_json::Value::String(v.clone()))).collect();
                let widths: serde_json::Map<String, serde_json::Value> =
                    s.widths.iter().map(|(c, w)| (col_name(*c), serde_json::json!(w))).collect();
                let mut fmt: Vec<(&Pos, &Fmt)> = s.fmt.iter().collect();
                fmt.sort_by_key(|(p, _)| (p.1, p.0));
                let fmt: serde_json::Map<String, serde_json::Value> = fmt.into_iter().map(|(p, f)| (cell_name(*p), f.to_json())).collect();
                let mut v = serde_json::json!({"name": s.name, "cells": cells, "widths": widths});
                if !fmt.is_empty() {
                    v["formats"] = serde_json::Value::Object(fmt);
                }
                if let Some(p) = &s.pivot {
                    v["pivot"] = p.to_json();
                }
                if !s.heights.is_empty() {
                    let rows: serde_json::Map<String, serde_json::Value> =
                        s.heights.iter().map(|(r, h)| ((r + 1).to_string(), serde_json::json!(h))).collect();
                    v["heights"] = serde_json::Value::Object(rows);
                }
                if s.freeze > 0 {
                    v["freeze"] = serde_json::json!(s.freeze);
                }
                let area = |lo: Pos, hi: Pos| format!("{}:{}", cell_name(lo), cell_name(hi));
                if !s.rules.is_empty() {
                    v["rules"] = serde_json::Value::Array(s.rules.iter().map(Rule::to_json).collect());
                }
                if !s.merges.is_empty() {
                    v["merges"] = serde_json::json!(s.merges.iter().map(|(lo, hi)| area(*lo, *hi)).collect::<Vec<_>>());
                }
                if !s.lists.is_empty() {
                    v["lists"] = serde_json::json!(
                        s.lists.iter().map(|(lo, hi, l)| serde_json::json!({"range": area(*lo, *hi), "values": l})).collect::<Vec<_>>()
                    );
                }
                if let Some(h) = s.filter_row {
                    let cols: serde_json::Map<String, serde_json::Value> =
                        s.filters.iter().map(|(c, set)| (col_name(*c), serde_json::json!(set))).collect();
                    v["filter"] = serde_json::json!({"row": h, "columns": cols});
                }
                if let Some(l) = &s.link {
                    v["link"] = serde_json::json!({"table": l.table, "name": l.name});
                    v["rows"] = serde_json::json!(s.ids.iter().map(|(r, id)| [u64::from(*r), *id]).collect::<Vec<_>>());
                }
                v
            })
            .collect();
        serde_json::json!({"sheets": sheets, "active": self.active})
    }

    /// A workbook kept in a project; none if `v` isn't one.
    pub fn from_json(v: &serde_json::Value) -> Option<Book> {
        let mut sheets = Vec::new();
        for s in v.get("sheets")?.as_array()? {
            let mut sh = Sheet::named(s.get("name").and_then(|n| n.as_str()).unwrap_or("Sheet"));
            for (k, val) in s.get("cells").and_then(|c| c.as_object()).into_iter().flatten() {
                if let (Some((p, _, _)), Some(t)) = (parse_ref(k), val.as_str()) {
                    sh.cells.insert(p, t.to_string());
                }
            }
            for (k, w) in s.get("widths").and_then(|c| c.as_object()).into_iter().flatten() {
                if let (Some((p, _, _)), Some(w)) = (parse_ref(&format!("{k}1")), w.as_f64()) {
                    sh.widths.insert(p.0, w as f32);
                }
            }
            for (k, h) in s.get("heights").and_then(|c| c.as_object()).into_iter().flatten() {
                if let (Some(r), Some(h)) = (k.parse::<u32>().ok().and_then(|r| r.checked_sub(1)), h.as_f64()) {
                    sh.heights.insert(r, (h as f32).clamp(8.0, 800.0));
                }
            }
            for (k, f) in s.get("formats").and_then(|c| c.as_object()).into_iter().flatten() {
                if let Some((p, _, _)) = parse_ref(k) {
                    let f = Fmt::from_json(f);
                    if !f.is_plain() {
                        sh.fmt.insert(p, f);
                    }
                }
            }
            sh.pivot = s.get("pivot").and_then(crate::pivot::Pivot::from_json);
            sh.freeze = s.get("freeze").and_then(serde_json::Value::as_u64).map_or(0, |n| n.min(1000) as u32);
            let list = |k: &str| s.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
            sh.rules = list("rules").iter().filter_map(Rule::from_json).collect();
            sh.merges = list("merges").iter().filter_map(|m| range_of(m.as_str()?)).collect();
            sh.lists = list("lists")
                .iter()
                .filter_map(|l| {
                    let (lo, hi) = range_of(l.get("range")?.as_str()?)?;
                    let values = l.get("values")?.as_array()?.iter().filter_map(|x| x.as_str().map(str::to_string)).take(500).collect();
                    Some((lo, hi, values))
                })
                .collect();
            if let Some(f) = s.get("filter") {
                sh.filter_row = f.get("row").and_then(serde_json::Value::as_u64).and_then(|r| u32::try_from(r).ok());
                for (k, vals) in f.get("columns").and_then(|c| c.as_object()).into_iter().flatten() {
                    if let (Some((p, _, _)), Some(vals)) = (parse_ref(&format!("{k}1")), vals.as_array()) {
                        let set: BTreeSet<String> = vals.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
                        sh.filters.insert(p.0, set);
                    }
                }
            }
            if let Some(l) = s.get("link") {
                let name = l.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string();
                sh.link = Some(Link { table: l.get("table").and_then(serde_json::Value::as_bool).unwrap_or(false), name });
                for pair in s.get("rows").and_then(|r| r.as_array()).into_iter().flatten() {
                    if let (Some(r), Some(id)) =
                        (pair.get(0).and_then(serde_json::Value::as_u64), pair.get(1).and_then(serde_json::Value::as_u64))
                        && let Ok(r) = u32::try_from(r)
                    {
                        sh.ids.insert(r, id);
                    }
                }
            }
            sheets.push(sh);
        }
        if sheets.is_empty() {
            return None;
        }
        let active = v.get("active").and_then(|a| a.as_u64()).unwrap_or(0) as usize;
        Some(Book { active: active.min(sheets.len() - 1), sheets, ..Book::default() })
    }
}

/// Text ending in a whole number, as its head and the number ("Plot 9" → ("Plot ", 9)).
fn trailing_number(s: &str) -> Option<(&str, u64)> {
    let digits = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits == s.len() || digits > 18 {
        return None;
    }
    let (head, num) = s.split_at(s.len() - digits);
    Some((head, num.parse().ok()?))
}

/// Rows of text from CSV (`sep` ','), or tab-separated text (`sep` '\t'), quotes understood.
pub fn parse_delimited(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(ch) = chars.next() {
        any = true;
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(ch);
            }
        } else if ch == '"' && cell.is_empty() {
            quoted = true;
        } else if ch == sep {
            row.push(std::mem::take(&mut cell));
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
            any = false;
        } else {
            cell.push(ch);
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Rows of text as CSV.
pub fn to_csv(rows: &[Vec<String>]) -> String {
    let mut s = String::new();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .map(|c| if c.contains([',', '"', '\n', '\r']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() })
            .collect();
        s.push_str(&cells.join(","));
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(cells: &[(&str, &str)]) -> Book {
        let mut b = Book::default();
        b.set(cells.iter().map(|(k, v)| (parse_ref(k).map(|r| r.0).unwrap_or((0, 0)), v.to_string())).collect());
        b
    }

    fn val(b: &mut Book, k: &str) -> String {
        b.value(parse_ref(k).map(|r| r.0).unwrap_or((0, 0))).show()
    }

    #[test]
    fn a_half_rounds_as_in_excel() {
        let of = |n: f64, dp: u8| shown(&V::Num(n), Some(&Fmt { dp: Some(dp), ..Fmt::default() }));
        assert_eq!(
            (of(99_500.25, 1), of(-2.5, 0), of(1.005, 2), of(-0.001, 2)),
            ("99500.3".into(), "-3".into(), "1.01".into(), "0.00".into())
        );
    }

    #[test]
    fn names_and_references() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(701), "ZZ");
        assert_eq!(col_name(702), "AAA");
        assert_eq!(parse_ref("$AB$12"), Some(((27, 11), true, true)));
        assert_eq!(parse_ref("A0"), None);
        assert_eq!(cell_name((2, 4)), "C5");
        assert_eq!(literal("1,234.5"), V::Num(1234.5));
        assert_eq!(literal("1,2"), V::Text("1,2".into()));
        assert_eq!(literal("010201"), V::Text("010201".into()), "a code keeps its leading zero");
        assert_eq!(literal("0"), V::Num(0.0));
        assert_eq!(literal("0.5"), V::Num(0.5));
    }

    #[test]
    fn formulas_add_up() {
        let mut b = book(&[("A1", "2"), ("A2", "3"), ("A3", "=A1+A2*2"), ("B1", "=SUM(A1:A3)"), ("B2", "=-2^2"), ("B3", "=(1+2)*3%")]);
        assert_eq!(val(&mut b, "A3"), "8");
        assert_eq!(val(&mut b, "B1"), "13");
        assert_eq!(val(&mut b, "B2"), "4");
        assert_eq!(val(&mut b, "B3"), "0.09");
        b.set(vec![((0, 0), "10".into())]);
        assert_eq!(val(&mut b, "B1"), "29", "a change is read again");
    }

    #[test]
    fn functions_text_and_errors() {
        let mut b = book(&[
            ("A1", "5"),
            ("A2", "x"),
            ("A3", "7"),
            ("B1", "=AVERAGE(A1:A3)"),
            ("B2", "=IF(A1>4,\"big\",\"small\")"),
            ("B3", "=A1/0"),
            ("B4", "=COUNTIF(A1:A3,\">5\")"),
            ("B5", "=A2&\"-\"&UPPER(A2)"),
            ("B6", "=NOPE(1)"),
            ("B7", "=B8"),
            ("B8", "=B7"),
            ("B9", "=SUMIF(A1:A3,\"<>x\")"),
            ("C1", "=ROUND(PI(),2)"),
            ("C2", "=COUNTA(A1:A9)"),
            ("C3", "=MEDIAN(A1:A3)"),
            ("C4", "=AND(TRUE,A1=5)"),
        ]);
        assert_eq!(val(&mut b, "B1"), "6");
        assert_eq!(val(&mut b, "B2"), "big");
        assert_eq!(val(&mut b, "B3"), "#DIV/0!");
        assert_eq!(val(&mut b, "B4"), "1");
        assert_eq!(val(&mut b, "B5"), "x-X");
        assert_eq!(val(&mut b, "B6"), "#NAME?");
        assert_eq!(val(&mut b, "B7"), "#CYCLE!");
        assert_eq!(val(&mut b, "B9"), "12");
        assert_eq!(val(&mut b, "C1"), "3.14");
        assert_eq!(val(&mut b, "C2"), "3");
        assert_eq!(val(&mut b, "C3"), "6");
        assert_eq!(val(&mut b, "C4"), "TRUE");
    }

    #[test]
    fn other_sheets_and_long_chains() {
        let mut b = book(&[("A1", "1")]);
        for r in 1..3000u32 {
            b.sheets[0].cells.insert((0, r), format!("=A{r}+1"));
        }
        b.changed();
        assert_eq!(val(&mut b, "A3000"), "3000");
        b.sheets.push(Sheet::from_rows("Data Two", &[vec!["4".into(), "6".into()]]));
        b.set(vec![((1, 0), "='Data Two'!A1*SUM('Data Two'!A1:B1)".into())]);
        assert_eq!(val(&mut b, "B1"), "40");
    }

    #[test]
    fn inserting_rows_moves_references() {
        assert_eq!(shift_refs("SUM(A1:A5)+B7*$C$3", false, 2, 1), "SUM(A1:A6)+B8*$C$4");
        assert_eq!(shift_refs("A3+\"A3\"+Other!A3", false, 2, -1), "#REF!+\"A3\"+Other!A3");
        assert_eq!(shift_refs("ROUND(C1,1)", true, 0, 2), "ROUND(E1,1)");
        assert_eq!(move_refs("A1+$B2+C$3+Other!D4", 1, 2), "B3+$B4+D$3+Other!E6");
        assert_eq!(move_refs("A1", 0, -1), "#REF!");
        let mut b = book(&[("A1", "1"), ("A2", "2"), ("A3", "=A1+A2")]);
        b.insert(false, 1, 1);
        assert_eq!(b.raw((0, 3)), "=A1+A3");
        assert_eq!(val(&mut b, "A4"), "3");
        assert!(b.undo());
        assert_eq!(b.raw((0, 2)), "=A1+A2");
        assert!(b.redo());
        assert_eq!(b.raw((0, 3)), "=A1+A3");
    }

    #[test]
    fn formats_fill_and_links() {
        let f = Fmt { dp: Some(2), thousands: true, ..Fmt::default() };
        assert_eq!(shown(&V::Num(1234567.891), Some(&f)), "1,234,567.89");
        assert_eq!(shown(&V::Num(-1234.0), Some(&Fmt { thousands: true, ..Fmt::default() })), "-1,234");
        assert_eq!(shown(&V::Num(0.256), Some(&Fmt { percent: true, dp: Some(1), ..Fmt::default() })), "25.6%");
        let mut b = book(&[("A1", "2"), ("A2", "4"), ("B1", "Plot 9"), ("C1", "=A1*10")]);
        b.fill((0, 0), (0, 1), (0, 4), true);
        assert_eq!(b.raw((0, 4)), "10");
        b.fill((1, 0), (2, 0), (2, 2), true);
        assert_eq!(b.raw((1, 2)), "Plot 11");
        assert_eq!(b.raw((2, 2)), "=A3*10");
        assert_eq!(val(&mut b, "C3"), "60");
        b.format((0, 0), (1, 1), |f| f.bold = true);
        b.sheets[0].link = Some(Link { table: false, name: "Roads".into() });
        b.sheets[0].ids.insert(1, 0);
        b.sheets[0].ids.insert(2, 1);
        b.sort((1, 2), 0, true);
        assert_eq!(b.sheets[0].ids.get(&1), Some(&1));
        b.insert(false, 0, 1);
        assert_eq!(b.sheets[0].ids.get(&2), Some(&1));
        assert!(b.sheets[0].fmt.get(&(0, 1)).is_some_and(|f| f.bold));
        let back = Book::from_json(&b.to_json()).unwrap_or_default();
        assert_eq!(back.sheets, b.sheets);
    }

    #[test]
    fn dates_currencies_and_sheet_settings_keep() {
        assert_eq!(date_text(46376.0), "2026-12-20");
        assert_eq!(date_text(61.0), "1900-03-01");
        let riel = Fmt { currency: Some("៛".into()), thousands: true, ..Fmt::default() };
        assert_eq!(shown(&V::Num(40000.0), Some(&riel)), "40,000 ៛");
        let usd = Fmt { currency: Some("$".into()), dp: Some(2), ..Fmt::default() };
        assert_eq!(shown(&V::Num(-3.5), Some(&usd)), "-$3.50");
        let mut b = book(&[("A1", "1"), ("A2", "5")]);
        b.edit_sheet(|sh| {
            sh.freeze = 1;
            sh.rules.push(Rule { lo: (0, 0), hi: (0, 9), kind: RuleKind::Greater(2.0, [255, 0, 0]) });
            sh.rules.push(Rule { lo: (0, 0), hi: (0, 9), kind: RuleKind::Scale });
            sh.merges.push(((1, 0), (3, 0)));
            sh.lists.push(((4, 1), (4, 9), vec!["Yes".into(), "No".into()]));
            sh.fmt.insert((0, 1), usd.clone());
        });
        let back = Book::from_json(&b.to_json()).unwrap_or_default();
        assert_eq!(back.sheets, b.sheets);
        b.insert(false, 0, 1);
        assert_eq!(b.sheets[0].merges, vec![((1, 1), (3, 1))]);
    }

    #[test]
    fn sorting_and_keeping() {
        let mut b = book(&[("A1", "name"), ("A2", "b"), ("A3", "a"), ("B2", "2"), ("B3", "1"), ("A4", "c"), ("B4", "10")]);
        b.set(vec![((2, 1), "=B2*2".into())]);
        b.sort((1, 3), 1, true);
        assert_eq!(b.raw((2, 2)), "=B3*2", "a formula moved with its row reads its row");
        assert_eq!(b.raw((0, 1)), "c");
        assert_eq!(b.raw((0, 3)), "a");
        b.sheets[0].widths.insert(1, 140.0);
        let back = Book::from_json(&b.to_json()).unwrap_or_default();
        assert_eq!(back.sheets, b.sheets);
        let rows = parse_delimited("a,\"b,\"\"c\"\"\"\n1,2\n", ',');
        assert_eq!(rows, vec![vec!["a".to_string(), "b,\"c\"".to_string()], vec!["1".to_string(), "2".to_string()]]);
        assert_eq!(parse_delimited(&to_csv(&rows), ','), rows);
    }
}

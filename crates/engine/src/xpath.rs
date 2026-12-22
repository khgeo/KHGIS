//! The expressions of a survey form (XLSForm, as KoBoToolbox and ODK write them): when a question
//! is asked (`${age} >= 15 and selected(${work}, 'farm')`), what an answer may be
//! (`. >= 0 and . < 120`) and what is worked out (`sum(${income}) div count(${member})`).
//!
//! The part of XPath those forms use. A name or function not known here is an error, never an
//! answer: who asks decides what then (a question is shown rather than hidden).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Where an expression's values come from.
pub trait Answers {
    /// The answers to `${name}`: one for a question here, one a record for a question of a repeated
    /// group, or for the group itself; `.` is the answer being checked. `None`: no such question.
    fn get(&self, name: &str) -> Option<Vec<String>>;
    /// A column of the choice being looked at (a `choice_filter`).
    fn choice(&self, _name: &str) -> Option<String> {
        None
    }
    /// Now, as `2026-12-23T08:30:00`.
    fn now(&self) -> String;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
    Bool(bool),
    Many(Vec<String>),
}

impl Val {
    pub fn truth(&self) -> bool {
        match self {
            Val::Num(n) => *n != 0.0 && !n.is_nan(),
            Val::Text(t) => !t.is_empty(),
            Val::Bool(b) => *b,
            // A question of the form: one answered.
            Val::Many(v) => v.iter().any(|t| !t.is_empty()),
        }
    }

    pub fn number(&self) -> f64 {
        match self {
            Val::Num(n) => *n,
            Val::Text(t) => number_of(t),
            Val::Bool(b) => f64::from(u8::from(*b)),
            Val::Many(v) => v.first().map_or(f64::NAN, |t| number_of(t)),
        }
    }

    /// As an answer holds it: a whole number without a point, nothing for one that isn't.
    pub fn text(&self) -> String {
        match self {
            Val::Num(n) if !n.is_finite() => String::new(),
            Val::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{n:.0}"),
            // As many digits as mean something: 0.1 + 0.2 is 0.3.
            Val::Num(n) => format!("{n:.10}").trim_end_matches('0').trim_end_matches('.').to_string(),
            Val::Text(t) => t.clone(),
            Val::Bool(b) => b.to_string(),
            Val::Many(v) => v.first().cloned().unwrap_or_default(),
        }
    }

    fn all(&self) -> Vec<String> {
        match self {
            Val::Many(v) => v.clone(),
            v => vec![v.text()],
        }
    }
}

/// A number, or a date as its days since 1970.
fn number_of(t: &str) -> f64 {
    let t = t.trim();
    if let Ok(n) = t.parse::<f64>() {
        return n;
    }
    let Some(day) = t.get(..10).and_then(rustgis_data::date::Date::parse) else { return f64::NAN };
    let mut clock = t.get(11..).unwrap_or_default().split(':').map(|p| p.get(..2).unwrap_or(p).parse::<f64>().unwrap_or(0.0));
    let (h, m, s) = (clock.next().unwrap_or(0.0), clock.next().unwrap_or(0.0), clock.next().unwrap_or(0.0));
    f64::from(day.days()) + (h * 3600.0 + m * 60.0 + s) / 86_400.0
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Text(String),
    /// `${name}`, or `.`.
    Answer(String),
    Name(String),
    Sign(&'static str),
}

#[derive(Debug)]
enum Expr {
    Value(Val),
    Answer(String),
    Choice(String),
    Neg(Box<Expr>),
    Two(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
        } else if let Some(r) = rest.strip_prefix("${") {
            let (name, after) = r.split_once('}').ok_or("a ${ without its }")?;
            out.push(Token::Answer(name.trim().trim_start_matches("last-saved#").to_string()));
            rest = after;
        } else if let Some(q) = Some(c).filter(|c| matches!(c, '\'' | '"' | '‘' | '’' | '“' | '”')) {
            // Typed in a word processor, a quote is a curly one.
            let ends = |x: char| match q {
                '\'' | '"' => x == q,
                '‘' | '’' => matches!(x, '‘' | '’'),
                _ => matches!(x, '“' | '”'),
            };
            let r = &rest[c.len_utf8()..];
            let at = r.find(ends).ok_or("a quote isn't closed")?;
            let (t, after) = r.split_at(at);
            out.push(Token::Text(t.to_string()));
            rest = after.get(after.chars().next().map_or(0, char::len_utf8)..).unwrap_or_default();
        } else if c.is_ascii_digit() || c == '.' && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let (n, after) = rest.split_at(end);
            out.push(Token::Num(n.parse().map_err(|_| format!("'{n}' isn't a number"))?));
            rest = after;
        } else if let Some(s) = ["!=", "<=", ">=", "=", "<", ">", "+", "-", "*", "(", ")", ","].into_iter().find(|s| rest.starts_with(s)) {
            out.push(Token::Sign(s));
            rest = &rest[s.len()..];
        } else if c == '.' {
            out.push(Token::Answer(".".into()));
            rest = &rest[1..];
        } else if c.is_alphabetic() || c == '_' {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))).unwrap_or(rest.len());
            let (n, after) = rest.split_at(end);
            out.push(Token::Name(n.to_string()));
            rest = after;
        } else {
            return Err(format!("'{c}' isn't expected"));
        }
    }
    Ok(out)
}

struct Reader {
    all: Vec<Token>,
    at: usize,
    deep: usize,
}

/// The two-sided operators, loosest first.
const LEVELS: [&[&str]; 6] = [&["or"], &["and"], &["=", "!="], &["<", "<=", ">", ">="], &["+", "-"], &["*", "div", "mod"]];

impl Reader {
    fn next(&mut self) -> Option<Token> {
        let t = self.all.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn sign(&mut self, s: &str) -> bool {
        let is = matches!(self.all.get(self.at), Some(Token::Sign(x)) if *x == s);
        self.at += usize::from(is);
        is
    }

    /// The operator of `level` next, passed over.
    fn operator(&mut self, level: &[&'static str]) -> Option<&'static str> {
        let found = match self.all.get(self.at)? {
            Token::Sign(s) => level.iter().copied().find(|x| x == s),
            Token::Name(n) => level.iter().copied().find(|x| n.eq_ignore_ascii_case(x)),
            _ => None,
        }?;
        self.at += 1;
        Some(found)
    }

    fn level(&mut self, n: usize) -> Result<Expr, String> {
        let Some(level) = LEVELS.get(n) else { return self.one() };
        let mut left = self.level(n + 1)?;
        while let Some(op) = self.operator(level) {
            left = Expr::Two(op, Box::new(left), Box::new(self.level(n + 1)?));
        }
        Ok(left)
    }

    fn one(&mut self) -> Result<Expr, String> {
        self.deep += 1;
        if self.deep > 200 {
            return Err("the expression is nested too deeply".into());
        }
        let e = match self.next().ok_or("the expression ends early")? {
            Token::Num(n) => Expr::Value(Val::Num(n)),
            Token::Text(t) => Expr::Value(Val::Text(t)),
            Token::Answer(n) => Expr::Answer(n),
            Token::Sign("-") => Expr::Neg(Box::new(self.one()?)),
            Token::Sign("(") => {
                let e = self.level(0)?;
                if !self.sign(")") {
                    return Err("a ( isn't closed".into());
                }
                e
            }
            Token::Name(n) if self.sign("(") => {
                let mut args = Vec::new();
                while !self.sign(")") {
                    args.push(self.level(0)?);
                    if !self.sign(",") && !matches!(self.all.get(self.at), Some(Token::Sign(")"))) {
                        return Err(format!("{n}( isn't closed"));
                    }
                }
                let known = FUNCTIONS.iter().find(|(f, ..)| *f == n).ok_or_else(|| format!("{n}() isn't known here"))?;
                if args.len() < known.1 || args.len() > known.2 {
                    return Err(format!("{n}() isn't given {} value(s)", args.len()));
                }
                Expr::Call(n, args)
            }
            Token::Name(n) => Expr::Choice(n),
            Token::Sign(s) => return Err(format!("'{s}' isn't expected")),
        };
        self.deep -= 1;
        Ok(e)
    }
}

/// The functions known, with the fewest and most values each takes.
const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("abs", 1, 1),
    ("boolean", 1, 1),
    ("ceiling", 1, 1),
    ("coalesce", 2, 2),
    ("concat", 0, 99),
    ("contains", 2, 2),
    ("count", 1, 1),
    ("count-non-empty", 1, 1),
    ("count-selected", 1, 1),
    ("date", 1, 1),
    ("date-time", 1, 1),
    ("decimal-date-time", 1, 1),
    ("ends-with", 2, 2),
    ("false", 0, 0),
    ("floor", 1, 1),
    ("format-date", 2, 2),
    ("format-date-time", 2, 2),
    ("if", 3, 3),
    ("int", 1, 1),
    ("join", 2, 99),
    ("max", 1, 99),
    ("min", 1, 99),
    ("normalize-space", 1, 1),
    ("not", 1, 1),
    ("now", 0, 0),
    ("number", 1, 1),
    ("once", 1, 1),
    ("pow", 2, 2),
    ("regex", 2, 2),
    ("round", 1, 2),
    ("selected", 2, 2),
    ("selected-at", 2, 2),
    ("sqrt", 1, 1),
    ("starts-with", 2, 2),
    ("string", 1, 1),
    ("string-length", 1, 1),
    ("substr", 2, 3),
    ("sum", 1, 1),
    ("today", 0, 0),
    ("true", 0, 0),
];

fn read(text: &str) -> Result<Expr, String> {
    let mut r = Reader { all: tokens(text)?, at: 0, deep: 0 };
    let e = r.level(0)?;
    if r.at < r.all.len() { Err("the expression goes on after its end".into()) } else { Ok(e) }
}

/// An expression read, or why it couldn't be.
type Known = Result<Rc<Expr>, String>;

thread_local! {
    /// Expressions read before: a form asks for the same ones at every frame.
    static READ: RefCell<HashMap<String, Known>> = RefCell::new(HashMap::new());
}

fn known(text: &str) -> Known {
    READ.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(e) = m.get(text) {
            return e.clone();
        }
        if m.len() > 5000 {
            m.clear();
        }
        let e = read(text).map(Rc::new);
        m.insert(text.to_string(), e.clone());
        e
    })
}

/// The value of `text` with `answers`.
pub fn eval(text: &str, answers: &dyn Answers) -> Result<Val, String> {
    let e = known(text)?;
    value(&e, answers)
}

/// The questions `text` names, or why it can't be read.
pub fn names(text: &str) -> Result<Vec<String>, String> {
    fn walk(e: &Expr, out: &mut Vec<String>) {
        match e {
            Expr::Answer(n) if n != "." && !out.contains(n) => out.push(n.clone()),
            Expr::Neg(a) => walk(a, out),
            Expr::Two(_, a, b) => {
                walk(a, out);
                walk(b, out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| walk(a, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let e = known(text)?;
    walk(&e, &mut out);
    Ok(out)
}

fn value(e: &Expr, a: &dyn Answers) -> Result<Val, String> {
    Ok(match e {
        Expr::Value(v) => v.clone(),
        Expr::Answer(n) => Val::Many(a.get(n).ok_or_else(|| format!("there is no question {n}"))?),
        Expr::Choice(n) => Val::Text(a.choice(n).ok_or_else(|| format!("'{n}' isn't known here"))?),
        Expr::Neg(x) => Val::Num(-value(x, a)?.number()),
        Expr::Two(op, x, y) => {
            let x = value(x, a)?;
            match *op {
                "or" => return Ok(Val::Bool(x.truth() || value(y, a)?.truth())),
                "and" => return Ok(Val::Bool(x.truth() && value(y, a)?.truth())),
                _ => {}
            }
            let y = value(y, a)?;
            let n = || (x.number(), y.number());
            match *op {
                "=" => Val::Bool(same(&x, &y)),
                "!=" => Val::Bool(!same(&x, &y)),
                "<" => Val::Bool(n().0 < n().1),
                "<=" => Val::Bool(n().0 <= n().1),
                ">" => Val::Bool(n().0 > n().1),
                ">=" => Val::Bool(n().0 >= n().1),
                "+" => Val::Num(n().0 + n().1),
                "-" => Val::Num(n().0 - n().1),
                "*" => Val::Num(n().0 * n().1),
                "div" => Val::Num(n().0 / n().1),
                _ => Val::Num(n().0 % n().1),
            }
        }
        Expr::Call(f, args) => call(f, args, a)?,
    })
}

/// Whether two values are the same: as yes or no if one is, as numbers if one is, else as text.
fn same(x: &Val, y: &Val) -> bool {
    match (x, y) {
        (Val::Bool(b), o) | (o, Val::Bool(b)) => match o {
            Val::Many(_) | Val::Text(_) if matches!(o.text().as_str(), "true" | "false") => (o.text() == "true") == *b,
            _ => o.truth() == *b,
        },
        (Val::Num(_), _) | (_, Val::Num(_)) => x.number() == y.number(),
        _ => x.text() == y.text(),
    }
}

fn call(f: &str, args: &[Expr], a: &dyn Answers) -> Result<Val, String> {
    let arg = |i: usize| value(args.get(i).ok_or("a value is missing")?, a);
    let text = |i: usize| arg(i).map(|v| v.text());
    let num = |i: usize| arg(i).map(|v| v.number());
    // Every number given, a repeated question's one by one, blanks left out.
    let nums = || -> Result<Vec<f64>, String> {
        let mut out = Vec::new();
        for i in 0..args.len() {
            out.extend(arg(i)?.all().iter().map(|t| number_of(t)).filter(|n| !n.is_nan()));
        }
        Ok(out)
    };
    Ok(match f {
        "true" => Val::Bool(true),
        "false" => Val::Bool(false),
        "not" => Val::Bool(!arg(0)?.truth()),
        "boolean" => Val::Bool(arg(0)?.truth()),
        "if" => arg(if arg(0)?.truth() { 1 } else { 2 })?,
        "coalesce" => {
            let first = text(0)?;
            if first.is_empty() { arg(1)? } else { Val::Text(first) }
        }
        "once" => match a.get(".").and_then(|v| v.into_iter().next()) {
            Some(t) if !t.is_empty() => Val::Text(t),
            _ => arg(0)?,
        },
        "selected" => {
            let (all, one) = (text(0)?, text(1)?);
            Val::Bool(picked(&all).any(|p| p == one.trim()))
        }
        "selected-at" => {
            let (all, at) = (text(0)?, num(1)?);
            Val::Text(picked(&all).nth(at.max(0.0) as usize).unwrap_or_default().to_string())
        }
        "count-selected" => Val::Num(picked(&text(0)?).count() as f64),
        "count" => Val::Num(arg(0)?.all().len() as f64),
        "count-non-empty" => Val::Num(arg(0)?.all().iter().filter(|t| !t.is_empty()).count() as f64),
        "sum" => Val::Num(nums()?.iter().sum()),
        "min" => Val::Num(nums()?.into_iter().reduce(f64::min).unwrap_or(f64::NAN)),
        "max" => Val::Num(nums()?.into_iter().reduce(f64::max).unwrap_or(f64::NAN)),
        "string-length" => Val::Num(text(0)?.chars().count() as f64),
        "string" => Val::Text(text(0)?),
        "number" => Val::Num(num(0)?),
        "int" => Val::Num(num(0)?.trunc()),
        "floor" => Val::Num(num(0)?.floor()),
        "ceiling" => Val::Num(num(0)?.ceil()),
        "abs" => Val::Num(num(0)?.abs()),
        "sqrt" => Val::Num(num(0)?.sqrt()),
        "pow" => Val::Num(num(0)?.powf(num(1)?)),
        "round" => {
            let k = 10_f64.powi(if args.len() > 1 { num(1)?.clamp(-10.0, 10.0) as i32 } else { 0 });
            Val::Num((num(0)? * k).round() / k)
        }
        "concat" | "join" => {
            let from = usize::from(f == "join");
            let between = if from == 1 { text(0)? } else { String::new() };
            let mut all = Vec::new();
            for i in from..args.len() {
                all.extend(arg(i)?.all());
            }
            Val::Text(all.join(&between))
        }
        "contains" => Val::Bool(text(0)?.contains(&text(1)?)),
        "starts-with" => Val::Bool(text(0)?.starts_with(&text(1)?)),
        "ends-with" => Val::Bool(text(0)?.ends_with(&text(1)?)),
        "normalize-space" => Val::Text(text(0)?.split_whitespace().collect::<Vec<_>>().join(" ")),
        "substr" => {
            let t: Vec<char> = text(0)?.chars().collect();
            let at = |n: f64| (if n < 0.0 { t.len() as f64 + n } else { n }).clamp(0.0, t.len() as f64) as usize;
            let (from, to) = (at(num(1)?), if args.len() > 2 { at(num(2)?) } else { t.len() });
            Val::Text(t.get(from..to.max(from)).unwrap_or_default().iter().collect())
        }
        "today" => Val::Text(a.now().chars().take(10).collect()),
        "now" => Val::Text(a.now()),
        "date" => {
            let v = arg(0)?;
            let day = rustgis_data::date::Date::from_days(v.number().floor() as i64).filter(|_| v.number().is_finite());
            Val::Text(day.map(|d| d.to_string()).unwrap_or_default())
        }
        "date-time" => Val::Text(text(0)?),
        "decimal-date-time" => Val::Num(num(0)?),
        "format-date" | "format-date-time" => Val::Text(dated(&text(0)?, &text(1)?)),
        "regex" => Val::Bool(crate::pattern::matches(&text(1)?, &text(0)?)?),
        f => return Err(format!("{f}() isn't known here")),
    })
}

/// The answers of a question that takes several, kept one after another.
fn picked(all: &str) -> impl Iterator<Item = &str> {
    all.split_whitespace()
}

/// A date written as `form` says: `%d/%m/%Y`.
fn dated(date: &str, form: &str) -> String {
    let part = |from: usize, to: usize| date.get(from..to).unwrap_or_default().to_string();
    let bare = |t: String| t.trim_start_matches('0').to_string();
    let mut out = String::new();
    let mut it = form.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        out.push_str(&match it.next() {
            Some('Y') => part(0, 4),
            Some('y') => part(2, 4),
            Some('m') => part(5, 7),
            Some('n') => bare(part(5, 7)),
            Some('d') => part(8, 10),
            Some('e') => bare(part(8, 10)),
            Some('H') => part(11, 13),
            Some('M') => part(14, 16),
            Some('S') => part(17, 19),
            _ => String::new(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct A;

    impl Answers for A {
        fn get(&self, name: &str) -> Option<Vec<String>> {
            let v: &[&str] = match name {
                "age" => &["34"],
                "work" => &["farm fish"],
                "none" => &[""],
                "born" => &["1990-05-01"],
                "income" => &["10", "", "2.5"],
                "member" => &["1", "1", "1"],
                "." => &["7"],
                _ => return None,
            };
            Some(v.iter().map(|t| (*t).to_string()).collect())
        }
        fn choice(&self, name: &str) -> Option<String> {
            (name == "province").then(|| "12".to_string())
        }
        fn now(&self) -> String {
            "2026-12-23T08:30:00".into()
        }
    }

    #[test]
    fn a_forms_expressions() {
        let t = |e: &str| eval(e, &A).unwrap_or_else(|x| panic!("{e}: {x}")).text();
        for (e, want) in [
            ("${age} >= 18 and selected(${work}, 'farm')", "true"),
            ("not(selected(${work}, 'far')) or false()", "true"),
            ("${age} = '34'", "true"),
            ("${age} = 34.0", "true"),
            ("${none} = '' and ${none} != 1", "true"),
            ("${none} > 5 or ${none} < 5", "false"),
            (". >= 0 and . <= 10", "true"),
            ("if(${age} > 60, 'old', concat('a', 1 + 2 * 3))", "a7"),
            ("10 - 4 - 3", "3"),
            ("-(2 + 3) * 2", "-10"),
            ("7 div 2", "3.5"),
            ("7 mod 4", "3"),
            ("sum(${income}) div count(${member})", "4.1666666667"),
            ("max(${income})", "10"),
            ("round(2.346, 2)", "2.35"),
            ("count-selected(${work})", "2"),
            ("${born} < today()", "true"),
            ("int((today() - ${born}) div 365.25)", "36"),
            ("today() >= '2026-12-23'", "true"),
            ("format-date(${born}, '%e/%n/%Y')", "1/5/1990"),
            ("coalesce(${none}, 'x')", "x"),
            ("province = '12'", "true"),
            ("string-length(‘ខ្មែរ’)", "5"),
            ("regex(., '^[0-9]{1,2}$')", "true"),
            ("0.1 + 0.2", "0.3"),
        ] {
            assert_eq!(t(e), want, "{e}");
        }
        for bad in ["${nobody} = 1", "${age} >", "pulldata('a','b','c','d')", "(1", "'open", "1 2", "if(1,2)"] {
            assert!(eval(bad, &A).is_err(), "{bad}");
        }
        assert_eq!(names("${age} > 1 and sum(${income}) > . or ${age} = 2").unwrap(), ["age", "income"]);
    }
}

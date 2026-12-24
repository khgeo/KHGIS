//! Citations in a text and the list of references, as journals ask for them.
//!
//! In the text, `[@Yam2024]` cites a work, `[@Yam2024, p. 12; @Lee2023]` several and a page,
//! `[-@Yam2024]` its year alone (its author named in the sentence), and `@Yam2024` reads as
//! `Yam (2024)`. `[@fig:map]` is a cross reference, worked out by the document.

use std::collections::HashMap;

use super::{Kind, Name, Reference};
use crate::markup::{BOLD, ITALIC, SUP, plain};

/// A way of citing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Style {
    #[default]
    Apa,
    Harvard,
    Chicago,
    Elsevier,
    Ieee,
    Mdpi,
    Vancouver,
    Nature,
}

impl Style {
    pub const ALL: [Style; 8] =
        [Style::Apa, Style::Harvard, Style::Chicago, Style::Elsevier, Style::Ieee, Style::Mdpi, Style::Vancouver, Style::Nature];

    pub fn label(self) -> &'static str {
        match self {
            Style::Apa => "APA 7",
            Style::Harvard => "Harvard",
            Style::Chicago => "Chicago (author-date)",
            Style::Elsevier => "Elsevier Harvard (Remote Sensing of Environment)",
            Style::Ieee => "IEEE",
            Style::Mdpi => "MDPI (Remote Sensing)",
            Style::Vancouver => "Vancouver",
            Style::Nature => "Nature",
        }
    }

    /// Whether works are cited by number, in the order the text cites them.
    pub fn numbered(self) -> bool {
        matches!(self, Style::Ieee | Style::Mdpi | Style::Vancouver | Style::Nature)
    }
}

/// One work cited: its key, what is said after it (a page), and whether its author is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cite {
    pub key: String,
    pub note: String,
    pub year_only: bool,
}

/// A text's pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    /// `[@a; @b, p. 3]`, and the text as typed.
    Group(Vec<Cite>, String),
    /// `@a`.
    Bare(String),
}

fn key_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')
}

/// The text's words and citations, in order.
pub fn pieces(s: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = s;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some(end) = rest.find(']')
            && let Some(cites) = rest.get(1..end).and_then(group)
        {
            if !text.is_empty() {
                out.push(Piece::Text(std::mem::take(&mut text)));
            }
            out.push(Piece::Group(cites, rest.get(..=end).unwrap_or_default().to_string()));
            rest = rest.get(end + 1..).unwrap_or_default();
            before = ']';
            continue;
        }
        if c == '@' && !before.is_alphanumeric() {
            let tail = rest.get(1..).unwrap_or_default();
            let key: String = tail.chars().take_while(|c| key_char(*c)).collect();
            let key = key.trim_end_matches(['.', ':', '-', '_']);
            if key.chars().next().is_some_and(char::is_alphanumeric) {
                if !text.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut text)));
                }
                out.push(Piece::Bare(key.to_string()));
                rest = tail.get(key.len()..).unwrap_or_default();
                before = 'x';
                continue;
            }
        }
        text.push(c);
        before = c;
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    if !text.is_empty() {
        out.push(Piece::Text(text));
    }
    out
}

/// The citations in brackets; none where it is something else (`[1]`, `[see below]`).
fn group(s: &str) -> Option<Vec<Cite>> {
    s.split(';')
        .map(|p| {
            let p = p.trim();
            let (year_only, p) = p.strip_prefix('-').map_or((false, p), |p| (true, p));
            let p = p.strip_prefix('@')?;
            let key: String = p.chars().take_while(|c| key_char(*c)).collect();
            let note = p.get(key.len()..)?.trim().trim_start_matches(',').trim().to_string();
            let key = key.trim_end_matches(['.', ':']).to_string();
            (!key.is_empty()).then_some(Cite { key, note, year_only })
        })
        .collect()
}

/// Whether a key is of a figure, table, equation or section of the document itself.
pub fn is_cross(key: &str) -> bool {
    key.split_once(':').is_some_and(|k| matches!(k.0, "fig" | "tab" | "eq" | "sec"))
}

/// A document's citations worked out: which works it cites, in what order, and how each reads.
pub struct Citer<'a> {
    style: Style,
    refs: &'a [Reference],
    by_key: HashMap<String, usize>,
    /// The works cited, by place in `refs`, as the list has them.
    order: Vec<usize>,
    number: HashMap<usize, usize>,
    /// `a`, `b`… after the year of works that would read alike.
    letter: HashMap<usize, char>,
    /// Keys cited that no reference has.
    pub missing: Vec<String>,
}

/// How a cited work is written in the text: a cross reference, by its key.
pub type Cross<'a> = &'a dyn Fn(&str) -> Option<String>;

impl<'a> Citer<'a> {
    /// Reads `texts`, the document's in their order; with `all`, the works not cited are listed too.
    pub fn new<'t>(style: Style, refs: &'a [Reference], texts: impl Iterator<Item = &'t str>, all: bool) -> Citer<'a> {
        let by_key: HashMap<String, usize> = refs.iter().enumerate().map(|(i, r)| (r.key.to_lowercase(), i)).collect();
        let mut c = Citer { style, refs, by_key, order: Vec::new(), number: HashMap::new(), letter: HashMap::new(), missing: Vec::new() };
        for t in texts {
            for p in pieces(t) {
                let keys: Vec<(String, bool)> = match p {
                    Piece::Text(_) => continue,
                    Piece::Group(g, _) => g.into_iter().map(|c| (c.key, true)).collect(),
                    Piece::Bare(k) => vec![(k, false)],
                };
                for (k, sure) in keys {
                    match c.by_key.get(&k.to_lowercase()).copied() {
                        Some(i) if !c.order.contains(&i) => c.order.push(i),
                        Some(_) => {}
                        // (`@name` on its own may be anything.)
                        None if sure && !is_cross(&k) && !c.missing.contains(&k) => c.missing.push(k),
                        None => {}
                    }
                }
            }
        }
        if all {
            let rest: Vec<usize> = (0..refs.len()).filter(|i| !c.order.contains(i)).collect();
            c.order.extend(rest);
        }
        if !style.numbered() {
            let sort = |i: &usize| refs.get(*i).map(|r| (sort_name(r), r.year.clone(), r.title.to_lowercase()));
            c.order.sort_by_cached_key(sort);
            let mut alike: HashMap<(String, String), Vec<usize>> = HashMap::new();
            for &i in &c.order {
                if let Some(r) = refs.get(i) {
                    alike.entry((c.who(r, "&"), r.year.clone())).or_default().push(i);
                }
            }
            for same in alike.into_values().filter(|v| v.len() > 1) {
                c.letter.extend(same.into_iter().zip('a'..='z'));
            }
        }
        c.number = c.order.iter().enumerate().map(|(n, i)| (*i, n + 1)).collect();
        c
    }

    /// How many works are cited (or listed).
    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// The works cited, in the list's order.
    pub fn cited(&self) -> impl Iterator<Item = &'a Reference> {
        self.order.iter().filter_map(|i| self.refs.get(*i))
    }

    fn find(&self, key: &str) -> Option<(usize, &'a Reference)> {
        let i = *self.by_key.get(&key.to_lowercase())?;
        self.refs.get(i).map(|r| (i, r))
    }

    /// Who wrote it, as the text says it: `Yam & Lee`, `Yam et al.`
    fn who(&self, r: &Reference, and: &str) -> String {
        let names = if r.authors.is_empty() { &r.editors } else { &r.authors };
        let f = |n: &Name| n.family.clone();
        let et_al = if self.style == Style::Harvard { format!("{ITALIC}et al.{ITALIC}") } else { "et al.".to_string() };
        let most = match self.style {
            Style::Chicago | Style::Harvard => 3,
            _ => 2,
        };
        match names.as_slice() {
            [] => {
                // Without an author, its title.
                let words: Vec<&str> = r.title.split_whitespace().collect();
                let short = words.get(..4.min(words.len())).unwrap_or_default().join(" ");
                format!("{ITALIC}{short}{ITALIC}")
            }
            [a] => f(a),
            [a, b] => format!("{} {and} {}", f(a), f(b)),
            [a, b, c] if most == 3 => {
                let comma = if self.style == Style::Chicago { "," } else { "" };
                format!("{}, {}{comma} {and} {}", f(a), f(b), f(c))
            }
            [a, ..] => format!("{} {et_al}", f(a)),
        }
    }

    fn year(&self, i: usize, r: &Reference) -> String {
        let y = if r.year.is_empty() { "n.d.".to_string() } else { r.year.clone() };
        match self.letter.get(&i) {
            Some(l) if r.year.is_empty() => format!("{y}-{l}"),
            Some(l) => format!("{y}{l}"),
            None => y,
        }
    }

    /// `t` with its citations written out; `cross` answers cross references.
    pub fn write(&self, t: &str, cross: Cross) -> String {
        let mut out = String::with_capacity(t.len());
        for p in pieces(t) {
            match p {
                Piece::Text(s) => out.push_str(&s),
                Piece::Bare(k) => {
                    if let Some(w) = is_cross(&k).then(|| cross(&k)).flatten() {
                        out.push_str(&w);
                        continue;
                    }
                    match self.find(&k) {
                        None => {
                            out.push('@');
                            out.push_str(&k);
                        }
                        Some((i, r)) => {
                            let who = self.who(r, "and");
                            if self.style.numbered() {
                                out.push_str(&format!("{who} {}", self.numbers(&[(self.number_of(i), String::new())], &[])));
                            } else {
                                out.push_str(&format!("{who} ({})", self.year(i, r)));
                            }
                        }
                    }
                }
                Piece::Group(g, _) if g.iter().all(|c| is_cross(&c.key)) => {
                    let said: Vec<String> = g.iter().map(|c| cross(&c.key).unwrap_or_else(|| format!("{BOLD}?{}{BOLD}", c.key))).collect();
                    out.push_str(&said.join(", "));
                }
                Piece::Group(g, _) => {
                    let s = self.group(&g);
                    // A raised number stands against the word before it.
                    if s.starts_with(SUP) && out.ends_with(' ') {
                        out.pop();
                    }
                    out.push_str(&s);
                }
            }
        }
        out
    }

    fn number_of(&self, i: usize) -> usize {
        self.number.get(&i).copied().unwrap_or(0)
    }

    fn group(&self, g: &[Cite]) -> String {
        let mut unknown: Vec<String> = Vec::new();
        let mut found: Vec<(usize, &Reference, &Cite)> = Vec::new();
        for c in g {
            match self.find(&c.key) {
                Some((i, r)) => found.push((i, r, c)),
                None => unknown.push(format!("{BOLD}{}?{BOLD}", c.key)),
            }
        }
        if self.style.numbered() {
            let list: Vec<(usize, String)> = found.iter().map(|(i, _, c)| (self.number_of(*i), c.note.clone())).collect();
            return self.numbers(&list, &unknown);
        }
        // As the list has them.
        found.sort_by_key(|f| self.number_of(f.0));
        let comma = if self.style == Style::Chicago { " " } else { ", " };
        let and = if self.style == Style::Apa { "&" } else { "and" };
        let mut parts: Vec<String> = Vec::new();
        let mut last = String::new();
        for (i, r, c) in found {
            let who = self.who(r, and);
            let note = if c.note.is_empty() { String::new() } else { format!(", {}", c.note) };
            let year = format!("{}{note}", self.year(i, r));
            match parts.last_mut() {
                // Two of one author's: the years together.
                Some(p) if who == last && !c.year_only => {
                    p.push_str(", ");
                    p.push_str(&year);
                }
                _ if c.year_only => parts.push(year),
                _ => parts.push(format!("{who}{comma}{year}")),
            }
            last = who;
        }
        parts.extend(unknown);
        format!("({})", parts.join("; "))
    }

    /// Numbers as the style brackets them, three or more on end as a range.
    fn numbers(&self, list: &[(usize, String)], unknown: &[String]) -> String {
        let mut list = list.to_vec();
        list.sort_by_key(|n| n.0);
        list.dedup_by_key(|n| n.0);
        let mut runs: Vec<(usize, usize, String)> = Vec::new();
        for (n, note) in list {
            match runs.last_mut() {
                Some(r) if r.1 + 1 == n && note.is_empty() && r.2.is_empty() => r.1 = n,
                _ => runs.push((n, n, note)),
            }
        }
        let ieee = self.style == Style::Ieee;
        let mut parts: Vec<String> = Vec::new();
        for (a, b, note) in runs {
            let note = if note.is_empty() { note } else { format!(", {note}") };
            match (b - a, ieee) {
                (0, true) => parts.push(format!("[{a}{note}]")),
                (0, false) => parts.push(format!("{a}{note}")),
                (1, true) => parts.push(format!("[{a}], [{b}]")),
                (1, false) => parts.push(format!("{a},{b}")),
                (_, true) => parts.push(format!("[{a}]–[{b}]")),
                (_, false) => parts.push(format!("{a}–{b}")),
            }
        }
        parts.extend(unknown.iter().cloned());
        match self.style {
            Style::Ieee => parts.join(", "),
            Style::Nature => format!("{SUP}{}{SUP}", parts.join(",")),
            Style::Vancouver => format!("({})", parts.join(",")),
            _ => format!("[{}]", parts.join(",")),
        }
    }

    /// The list of references, each with its number where the style has them.
    pub fn list(&self) -> Vec<(Option<String>, String)> {
        self.order
            .iter()
            .enumerate()
            .filter_map(|(n, i)| {
                let r = self.refs.get(*i)?;
                let n = n + 1;
                let label = match self.style {
                    Style::Ieee => Some(format!("[{n}]")),
                    s if s.numbered() => Some(format!("{n}.")),
                    _ => None,
                };
                Some((label, entry(self.style, r, &self.year(*i, r))))
            })
            .collect()
    }
}

fn sort_name(r: &Reference) -> String {
    let names = if r.authors.is_empty() { &r.editors } else { &r.authors };
    if names.is_empty() {
        return r.title.to_lowercase();
    }
    names.iter().map(|n| format!("{} {}", n.family, n.initials("", ""))).collect::<Vec<_>>().join(" ").to_lowercase()
}

/// With a full stop, unless it ends in a sign of its own.
fn stop(s: &str) -> String {
    if s.is_empty() || plain(s).trim_end_matches(['”', '’', '"']).ends_with(['.', '?', '!']) { s.to_string() } else { format!("{s}.") }
}

fn italic(s: &str) -> String {
    if s.is_empty() { String::new() } else { format!("{ITALIC}{s}{ITALIC}") }
}

fn pages(r: &Reference) -> String {
    r.pages.replace('-', "–")
}

fn link(r: &Reference) -> String {
    if r.doi.is_empty() { r.url.clone() } else { format!("https://doi.org/{}", r.doi) }
}

/// `2nd ed.`; one said in words stays as it is.
fn edition(e: &str) -> String {
    let Ok(n) = e.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>() else {
        return if e.is_empty() || e.contains("ed") { e.to_string() } else { format!("{e} ed.") };
    };
    let end = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{end} ed.")
}

/// Names one after another: `sep` between, `last` before the last of two, `last3` of more; past
/// `most`, the first `keep` and `et al.`
fn join(names: &[Name], one: impl Fn(usize, &Name) -> String, last: &str, last3: &str, most: usize, keep: usize, et_al: &str) -> String {
    let all: Vec<String> = names.iter().enumerate().map(|(i, n)| one(i, n)).collect();
    if all.len() > most {
        return format!("{}{et_al}", all.get(..keep).unwrap_or_default().join(", "));
    }
    match all.as_slice() {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a}{last}{b}"),
        [first @ .., l] => format!("{}{last3}{l}", first.join(", ")),
    }
}

/// `Yam, S.`: the family name and the initials, `glue` between them.
fn turned(n: &Name, glue: &str, dot: &str, space: &str) -> String {
    let i = n.initials(dot, space);
    if i.is_empty() { n.family.clone() } else { format!("{}{glue}{i}", n.family) }
}

/// `S. Yam`.
fn straight(n: &Name) -> String {
    let i = n.initials(".", " ");
    if i.is_empty() { n.family.clone() } else { format!("{i} {}", n.family) }
}

/// The parts that aren't empty, `sep` between them.
fn parts(sep: &str, list: &[String]) -> String {
    list.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(sep)
}

fn when(s: &str, f: impl Fn(&str) -> String) -> String {
    if s.is_empty() { String::new() } else { f(s) }
}

/// A reference as `style` writes it, `year` with its letter.
pub fn entry(style: Style, r: &Reference, year: &str) -> String {
    let names = if r.authors.is_empty() { &r.editors } else { &r.authors };
    let edited = r.authors.is_empty() && !r.editors.is_empty();
    let within = matches!(r.kind, Kind::Chapter | Kind::Conference) && !r.container.is_empty();
    let article = r.kind == Kind::Article;
    // Its own title is the work's: in italics, not the journal's.
    let whole = !article && !within;
    let year = if year.is_empty() { "n.d." } else { year };
    let seen = when(&r.accessed, |a| a.to_string());
    let text = match style {
        Style::Apa => {
            let people = if names.len() > 20 {
                // The first nineteen, and the last.
                let first: Vec<String> = names.iter().take(19).map(|n| turned(n, ", ", ".", " ")).collect();
                let last = names.last().map(|n| turned(n, ", ", ".", " ")).unwrap_or_default();
                format!("{}, … {last}", first.join(", "))
            } else {
                join(names, |_, n| turned(n, ", ", ".", " "), ", & ", ", & ", 20, 19, "")
            };
            let people = if edited { format!("{people} ({}.)", if names.len() > 1 { "Eds" } else { "Ed" }) } else { people };
            let what = match r.kind {
                Kind::Thesis => {
                    let degree = if r.number.is_empty() { "Doctoral dissertation" } else { &r.number };
                    format!(" [{}]", parts(", ", &[degree.to_string(), r.publisher.clone()]))
                }
                Kind::Dataset => format!("{} [Data set]", when(&r.number, |v| format!(" (Version {v})"))),
                Kind::Software => format!("{} [Computer software]", when(&r.number, |v| format!(" (Version {v})"))),
                Kind::Report => when(&r.number, |n| format!(" (Report No. {n})")),
                Kind::Book => when(&edition(&r.edition), |e| format!(" ({e})")),
                _ => String::new(),
            };
            let title = if whole { format!("{}{what}", italic(&r.title)) } else { r.title.clone() };
            let place = if article {
                let issue = when(&r.issue, |i| format!("({i})"));
                parts(", ", &[italic(&r.container), format!("{}{issue}", italic(&r.volume)), pages(r)])
            } else if within {
                let editors = when(&join(&r.editors, |_, n| straight(n), " & ", ", & ", 20, 19, ""), |e| {
                    format!("{e} (Ed{}.), ", if r.editors.len() > 1 { "s" } else { "" })
                });
                let inside = parts(", ", &[edition(&r.edition), when(&pages(r), |p| format!("pp. {p}"))]);
                let inside = when(&inside, |i| format!(" ({i})"));
                parts(" ", &[stop(&format!("In {editors}{}{inside}", italic(&r.container))), r.publisher.clone()])
            } else if r.kind == Kind::Web {
                r.container.clone()
            } else if r.kind == Kind::Thesis {
                String::new()
            } else {
                r.publisher.clone()
            };
            if people.is_empty() {
                parts(" ", &[stop(&title), format!("({year})."), stop(&place), link(r)])
            } else {
                parts(" ", &[stop(&people), format!("({year})."), stop(&title), stop(&place), link(r)])
            }
        }
        Style::Harvard => {
            let people = join(names, |_, n| turned(n, ", ", ".", ""), " and ", " and ", 20, 3, &format!(" {ITALIC}et al.{ITALIC}"));
            let people = if edited { format!("{people} (ed{}.)", if names.len() > 1 { "s" } else { "" }) } else { people };
            let title = if whole { italic(&r.title) } else { format!("‘{}’", r.title) };
            // Without an author, the title comes first.
            let (people, title) = if people.is_empty() { (title, String::new()) } else { (people, title) };
            let place = if article {
                let volume = format!("{}{}", r.volume, when(&r.issue, |i| format!("({i})")));
                parts(", ", &[title, italic(&r.container), volume, when(&pages(r), |p| format!("pp. {p}"))])
            } else if within {
                let editors = when(&join(&r.editors, |_, n| turned(n, ", ", ".", ""), " and ", " and ", 20, 3, " et al."), |e| {
                    format!("{e} (ed{}.) ", if r.editors.len() > 1 { "s" } else { "" })
                });
                let at = parts(": ", &[r.place.clone(), r.publisher.clone()]);
                let first = parts(", ", &[title, format!("in {editors}{}", italic(&r.container))]);
                parts(", ", &[parts(" ", &[stop(&first), at]), when(&pages(r), |p| format!("pp. {p}"))])
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "PhD thesis".into()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Dataset => "Dataset".into(),
                    Kind::Report => r.number.clone(),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition).trim_end_matches('.').to_string(),
                };
                parts(" ", &[stop(&title), stop(&more), parts(": ", &[r.place.clone(), r.publisher.clone()])])
            };
            let at = when(&link(r), |l| format!("Available at: {l}{}", when(&seen, |a| format!(" (Accessed: {a})"))));
            parts(" ", &[people, format!("({year})"), stop(&place), stop(&at)])
        }
        Style::Chicago => {
            // The first name turned, the others straight, in full.
            let full = |i: usize, n: &Name| match (n.given.is_empty(), i) {
                (true, _) => n.family.clone(),
                (_, 0) => format!("{}, {}", n.family, n.given),
                _ => format!("{} {}", n.given, n.family),
            };
            let people = join(names, full, ", and ", ", and ", 10, 7, ", et al.");
            let people = if edited { format!("{people}, ed{}.", if names.len() > 1 { "s" } else { "" }) } else { people };
            let title = if whole { stop(&italic(&r.title)) } else { format!("“{}”", stop(&r.title)) };
            let (people, title) = if people.is_empty() { (title, String::new()) } else { (people, title) };
            let place = if article {
                let issue = when(&r.issue, |i| format!(" ({i})"));
                let volume = format!("{}{issue}", r.volume);
                parts(": ", &[parts(" ", &[italic(&r.container), volume]), pages(r)])
            } else if within {
                let editors = when(
                    &join(&r.editors, |_, n| format!("{} {}", n.given, n.family).trim().to_string(), " and ", ", and ", 10, 7, ", et al."),
                    |e| format!(", edited by {e}"),
                );
                let first = parts(", ", &[format!("In {}{editors}", italic(&r.container)), pages(r)]);
                parts(" ", &[stop(&first), parts(": ", &[r.place.clone(), r.publisher.clone()])])
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "PhD diss.".to_string()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Report => r.number.clone(),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition),
                };
                parts(" ", &[stop(&more), parts(": ", &[r.place.clone(), r.publisher.clone()])])
            };
            parts(" ", &[stop(&people), stop(year), title, stop(&place), stop(&link(r))])
        }
        Style::Elsevier => {
            let people = join(names, |_, n| turned(n, ", ", ".", ""), ", ", ", ", 500, 500, "");
            let people = if edited { format!("{people} (Ed{}.)", if names.len() > 1 { "s" } else { "" }) } else { people };
            let place = if article {
                let journal = if r.short.is_empty() { &r.container } else { &r.short };
                parts(", ", &[parts(" ", &[journal.clone(), r.volume.clone()]), pages(r)])
            } else if within {
                let editors = when(&join(&r.editors, |_, n| turned(n, ", ", ".", ""), ", ", ", ", 500, 500, ""), |e| {
                    format!("{e} (Ed{}.), ", if r.editors.len() > 1 { "s" } else { "" })
                });
                let first = format!("in: {editors}{}", r.container);
                parts(", ", &[parts(" ", &[stop(&first), r.publisher.clone()]), r.place.clone(), when(&pages(r), |p| format!("pp. {p}"))])
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "Ph.D. thesis".to_string()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Report => r.number.clone(),
                    Kind::Dataset => "[dataset]".to_string(),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition),
                };
                parts(" ", &[stop(&more), parts(", ", &[r.publisher.clone(), r.place.clone()])])
            };
            let (people, title) = if people.is_empty() { (r.title.clone(), String::new()) } else { (people, stop(&r.title)) };
            parts(" ", &[stop(&format!("{people}, {year}")), title, stop(&place), stop(&link(r))])
        }
        Style::Ieee => {
            let people = join(names, |_, n| straight(n), " and ", ", and ", 6, 1, &format!(" {ITALIC}et al.{ITALIC}"));
            let people = if edited { format!("{people}, Ed{}.", if names.len() > 1 { "s" } else { "" }) } else { people };
            let doi = if r.doi.is_empty() { when(&r.url, |u| format!("[Online]. Available: {u}")) } else { format!("doi: {}", r.doi) };
            let pp = when(&pages(r), |p| if p.contains('–') { format!("pp. {p}") } else { format!("p. {p}") });
            if article {
                let journal = if r.short.is_empty() { &r.container } else { &r.short };
                let body = parts(
                    ", ",
                    &[
                        italic(journal),
                        when(&r.volume, |v| format!("vol. {v}")),
                        when(&r.issue, |i| format!("no. {i}")),
                        pp,
                        year.to_string(),
                        doi,
                    ],
                );
                stop(&parts(", ", &[people, format!("“{},” {body}", r.title)]))
            } else if within {
                let body =
                    parts(", ", &[format!("in {}", italic(&r.container)), r.place.clone(), r.publisher.clone(), year.to_string(), pp, doi]);
                stop(&parts(", ", &[people, format!("“{},” {body}", r.title)]))
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "Ph.D. dissertation".to_string()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Report => r.number.clone(),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition).trim_end_matches('.').to_string(),
                };
                let at = parts(": ", &[r.place.clone(), r.publisher.clone()]);
                let first = stop(&parts(", ", &[people, italic(&r.title), more]));
                parts(" ", &[first, stop(&parts(", ", &[at, year.to_string()])), stop(&doi)])
            }
        }
        Style::Mdpi => {
            // Semicolons part its names; past ten, `et al.`
            let all: Vec<String> = names.iter().take(10).map(|n| turned(n, ", ", ".", "")).collect();
            let people = format!("{}{}", all.join("; "), if names.len() > 10 { "; et al." } else { "" });
            let people = if edited { format!("{people} (Ed{}.)", if names.len() > 1 { "s" } else { "" }) } else { people };
            let year = format!("{BOLD}{year}{BOLD}");
            let place = if article {
                let journal = if r.short.is_empty() { &r.container } else { &r.short };
                parts(", ", &[parts(" ", &[italic(journal), year]), italic(&r.volume), pages(r)])
            } else if within {
                let at = parts(": ", &[r.publisher.clone(), r.place.clone()]);
                parts(
                    ", ",
                    &[
                        parts("; ", &[format!("In {}", italic(&r.container)), at]),
                        year.replace(BOLD, ""),
                        when(&pages(r), |p| format!("pp. {p}")),
                    ],
                )
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "Ph.D. Thesis".to_string()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Report => r.number.clone(),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition),
                };
                parts(", ", &[more, r.publisher.clone(), r.place.clone(), year.replace(BOLD, "")])
            };
            let title = if whole { italic(&r.title) } else { r.title.clone() };
            let at = if r.doi.is_empty() {
                when(&r.url, |u| format!("Available online: {u}{}", when(&seen, |a| format!(" (accessed on {a})"))))
            } else {
                link(r)
            };
            parts(" ", &[if people.is_empty() { people } else { stop(&people) }, stop(&title), stop(&place), stop(&at)])
        }
        Style::Vancouver => {
            let people = join(names, |_, n| turned(n, " ", "", ""), ", ", ", ", 6, 6, ", et al");
            let people = if edited { format!("{people}, editor{}", if names.len() > 1 { "s" } else { "" }) } else { people };
            let place = if article {
                let journal = if r.short.is_empty() { &r.container } else { &r.short };
                let volume = format!("{}{}", r.volume, when(&r.issue, |i| format!("({i})")));
                let at = parts(":", &[volume, pages(r)]);
                parts(" ", &[stop(journal), parts(";", &[year.to_string(), at])])
            } else {
                let more = match r.kind {
                    Kind::Thesis => {
                        if r.number.is_empty() {
                            "dissertation".to_string()
                        } else {
                            r.number.clone()
                        }
                    }
                    Kind::Report => r.number.clone(),
                    _ if within => format!("In: {}", r.container),
                    Kind::Web => r.container.clone(),
                    _ => edition(&r.edition),
                };
                let at = parts("; ", &[parts(": ", &[r.place.clone(), r.publisher.clone()]), year.to_string()]);
                parts(" ", &[stop(&more), stop(&at), if within { when(&pages(r), |p| format!("p. {p}")) } else { String::new() }])
            };
            let at = if r.doi.is_empty() { when(&r.url, |u| format!("Available from: {u}")) } else { format!("doi:{}", r.doi) };
            parts(" ", &[stop(&people), stop(&r.title), stop(&place), at])
        }
        Style::Nature => {
            let people = join(names, |_, n| turned(n, ", ", ".", " "), " & ", " & ", 5, 1, &format!(" {ITALIC}et al.{ITALIC}"));
            let people = if edited { format!("{people} (ed{}.)", if names.len() > 1 { "s" } else { "" }) } else { people };
            let journal = if r.short.is_empty() { &r.container } else { &r.short };
            let place = if article {
                let volume = when(&r.volume, |v| format!("{BOLD}{v}{BOLD}"));
                parts(" ", &[parts(", ", &[parts(" ", &[italic(journal), volume]), pages(r)]), format!("({year})")])
            } else if within {
                let at = parts(", ", &[r.publisher.clone(), r.place.clone(), year.to_string()]);
                format!("{} ({at})", parts(" ", &[format!("in {}", italic(&r.container)), pages(r)]))
            } else {
                let at = parts(", ", &[r.publisher.clone(), r.place.clone(), year.to_string()]);
                format!("({at})")
            };
            let title = if whole { italic(&r.title) } else { r.title.clone() };
            let first = if whole { title } else { stop(&title) };
            parts(" ", &[if people.is_empty() || people.ends_with(ITALIC) { people } else { stop(&people) }, first, stop(&place), link(r)])
        }
    };
    text.trim().to_string()
}

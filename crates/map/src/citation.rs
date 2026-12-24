//! References of a research paper: read from and written to the files reference managers use
//! (EndNote's XML and `.enw`, RIS, BibTeX, PubMed's `.nbib`), found by their DOI, cited in the
//! text as `[@Yam2024]`, and set in the styles journals ask for ([`style`]).

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod read;
pub mod style;
pub mod write;

/// Most references a document keeps (files are hostile).
pub const MAX_REFERENCES: usize = 10_000;
/// Longest text of a field, in characters.
const MAX_FIELD: usize = 8_000;

/// What a reference is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Article,
    Book,
    Chapter,
    Conference,
    Thesis,
    Report,
    Dataset,
    Web,
    Software,
}

impl Kind {
    pub const ALL: [Kind; 9] =
        [Kind::Article, Kind::Book, Kind::Chapter, Kind::Conference, Kind::Thesis, Kind::Report, Kind::Dataset, Kind::Web, Kind::Software];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Article => "Journal article",
            Kind::Book => "Book",
            Kind::Chapter => "Book chapter",
            Kind::Conference => "Conference paper",
            Kind::Thesis => "Thesis",
            Kind::Report => "Report",
            Kind::Dataset => "Dataset",
            Kind::Web => "Web page",
            Kind::Software => "Software",
        }
    }
}

/// A person, or a body (its whole name the family name).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Name {
    pub family: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub given: String,
}

impl Name {
    /// Read as reference files write it: `Yam, Sarath`; a body has no comma, or ends in one.
    pub fn listed(s: &str) -> Name {
        let s = tidy(s);
        match s.split_once(',') {
            Some((f, g)) => {
                // `Family, Jr., Given`: the suffix stays with the family name.
                let g = g.trim().trim_end_matches(',').trim();
                match g.split_once(',') {
                    Some((suffix, given)) if suffix.trim().len() <= 4 => {
                        Name { family: format!("{} {}", f.trim(), suffix.trim()), given: given.trim().to_string() }
                    }
                    _ => Name { family: f.trim().to_string(), given: g.to_string() },
                }
            }
            None => Name { family: s, given: String::new() },
        }
    }

    /// Read as people write it: `Sarath Yam`, `van der Berg, Jan`, or `{World Food Programme}`.
    pub fn written(s: &str) -> Name {
        let s = s.trim();
        if s.starts_with('{') && s.ends_with('}') {
            return Name { family: tidy(&s.replace(['{', '}'], "")), given: String::new() };
        }
        if s.contains(',') {
            return Name::listed(&s.replace(['{', '}'], ""));
        }
        let s = tidy(&s.replace(['{', '}'], ""));
        let words: Vec<&str> = s.split(' ').collect();
        if words.len() < 2 {
            return Name { family: s, given: String::new() };
        }
        // A particle in lower case begins the family name.
        let last = words.len() - 1;
        let at = words.iter().skip(1).position(|w| w.chars().next().is_some_and(char::is_lowercase)).map_or(last, |k| (k + 1).min(last));
        Name { family: words.get(at..).unwrap_or_default().join(" "), given: words.get(..at).unwrap_or_default().join(" ") }
    }

    /// As it is kept and typed: `Yam, Sarath`; a body with a comma after it.
    pub fn list(&self) -> String {
        if self.given.is_empty() { self.family.clone() } else { format!("{}, {}", self.family, self.given) }
    }

    /// The given names' initials: `J.-P. S.` with `dot` ".", `space` between them.
    pub fn initials(&self, dot: &str, space: &str) -> String {
        let mut out: Vec<String> = Vec::new();
        for word in self.given.split([' ', '.']).filter(|w| !w.is_empty()) {
            // Written as initials already: `JP`.
            let short = word.chars().count() <= 3 && word.chars().all(char::is_uppercase);
            if short && !word.contains('-') {
                out.extend(word.chars().map(|c| format!("{c}{dot}")));
                continue;
            }
            let parts: Vec<String> =
                word.split('-').filter_map(|p| p.chars().next()).map(|c| format!("{}{dot}", c.to_uppercase())).collect();
            out.push(parts.join(if dot.is_empty() { "" } else { "-" }));
        }
        out.join(space)
    }
}

/// One reference.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reference {
    /// What the text cites it by.
    pub key: String,
    pub kind: Kind,
    pub authors: Vec<Name>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub editors: Vec<Name>,
    pub title: String,
    pub year: String,
    /// The journal, book, proceedings or site it is in.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub container: String,
    /// The journal's name shortened.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub short: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub volume: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issue: String,
    /// Its pages, or its article number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pages: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edition: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// A report's number, a thesis's degree, a dataset's or program's version.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub number: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub doi: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// The day a web page was read, as 2026-12-24.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accessed: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Its record number in the EndNote library it came from (0: from elsewhere).
    #[serde(skip_serializing_if = "zero")]
    pub record: u32,
}

fn zero(n: &u32) -> bool {
    *n == 0
}

/// One line, its spaces single, no longer than a field may be.
pub(crate) fn tidy(s: &str) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > MAX_FIELD { t.chars().take(MAX_FIELD).collect() } else { t }
}

/// A DOI alone, out of a link or `doi:…`.
pub fn doi_of(s: &str) -> Option<String> {
    let at = s.find("10.")?;
    let d: String = s.get(at..)?.chars().take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '<' | '>')).collect();
    let d = d.trim_end_matches(['.', ',', ';']);
    let (head, tail) = d.split_once('/')?;
    let digits = head.get(3..)?;
    (digits.len() >= 4 && digits.chars().all(|c| c.is_ascii_digit() || c == '.') && !tail.is_empty()).then(|| d.to_string())
}

/// The year in a date's text.
pub(crate) fn year_of(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let year = c.windows(4).find(|w| w.iter().all(char::is_ascii_digit) && matches!(w.first(), Some('1' | '2')));
    year.map(|w| w.iter().collect()).unwrap_or_else(|| tidy(s))
}

impl Reference {
    /// The key made of its first author and year: `Yam2024`.
    fn stem(&self) -> String {
        let name = self.authors.first().or(self.editors.first()).map(|n| n.family.as_str()).unwrap_or("");
        let from = if name.is_empty() { self.title.as_str() } else { name };
        let word: String = from.split_whitespace().take(if name.is_empty() { 1 } else { 3 }).collect();
        let word: String = word.chars().filter(|c| c.is_alphanumeric()).take(24).collect();
        let year: String = self.year.chars().filter(char::is_ascii_digit).take(4).collect();
        let s = format!("{word}{year}");
        if s.is_empty() { "Reference".into() } else { s }
    }

    /// Whether `other` is the same work: its DOI, or its title and year.
    pub fn same(&self, other: &Reference) -> bool {
        if !self.doi.is_empty() && !other.doi.is_empty() {
            return self.doi.eq_ignore_ascii_case(&other.doi);
        }
        let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let (a, b) = (plain(&self.title), plain(&other.title));
        !a.is_empty() && a == b && (self.year == other.year || self.year.is_empty() || other.year.is_empty())
    }

    /// What a journal would ask for that it lacks.
    pub fn lacks(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.authors.is_empty() && self.editors.is_empty() {
            out.push("author");
        }
        if self.title.is_empty() {
            out.push("title");
        }
        if !self.year.chars().any(|c| c.is_ascii_digit()) {
            out.push("year");
        }
        match self.kind {
            Kind::Article => {
                if self.container.is_empty() {
                    out.push("journal");
                }
                if self.volume.is_empty() && self.doi.is_empty() {
                    out.push("volume");
                }
                if self.pages.is_empty() && self.doi.is_empty() {
                    out.push("pages");
                }
            }
            Kind::Chapter | Kind::Conference if self.container.is_empty() => out.push("book or proceedings"),
            Kind::Book | Kind::Thesis | Kind::Report if self.publisher.is_empty() => out.push("publisher"),
            Kind::Web if self.url.is_empty() => out.push("web address"),
            _ => {}
        }
        out
    }

    /// Tidied, as read from a file.
    pub(crate) fn clean(mut self) -> Reference {
        for f in [
            &mut self.title,
            &mut self.container,
            &mut self.short,
            &mut self.volume,
            &mut self.issue,
            &mut self.pages,
            &mut self.edition,
            &mut self.publisher,
            &mut self.place,
            &mut self.number,
            &mut self.url,
            &mut self.accessed,
            &mut self.summary,
        ] {
            *f = tidy(f);
        }
        self.key = self.key.chars().filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')).take(60).collect();
        self.title = self.title.trim_end_matches('.').to_string();
        self.year = year_of(&self.year);
        self.pages = self.pages.replace("--", "-").replace(['–', '—'], "-").replace(" - ", "-");
        self.doi = doi_of(&self.doi).or_else(|| doi_of(&self.url).filter(|_| self.url.contains("doi.org"))).unwrap_or_default();
        if self.url.contains("doi.org/") {
            self.url.clear();
        }
        self.authors.retain(|n| !n.family.is_empty());
        self.editors.retain(|n| !n.family.is_empty());
        self.authors.truncate(500);
        self.editors.truncate(100);
        self.keywords.truncate(100);
        self
    }

    /// A work as Crossref answers it (`message` of `api.crossref.org/works/<doi>`, or an item of
    /// a search).
    pub fn from_crossref(v: &Value) -> Option<Reference> {
        let first = |k: &str| v[k].get(0).and_then(Value::as_str).unwrap_or_default().to_string();
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let people = |k: &str| -> Vec<Name> {
            let one = |a: &Value| {
                let family = a["family"].as_str().or_else(|| a["name"].as_str())?;
                Some(Name { family: tidy(family), given: tidy(a["given"].as_str().unwrap_or_default()) })
            };
            v[k].as_array().into_iter().flatten().filter_map(one).collect()
        };
        let year = ["published-print", "published", "issued", "published-online", "created"]
            .iter()
            .find_map(|k| v[*k]["date-parts"].get(0)?.get(0)?.as_i64())
            .map(|y| y.to_string())
            .unwrap_or_default();
        let kind = match v["type"].as_str().unwrap_or_default() {
            "book" | "monograph" | "edited-book" | "reference-book" => Kind::Book,
            "book-chapter" | "book-section" | "reference-entry" => Kind::Chapter,
            "proceedings-article" => Kind::Conference,
            "dissertation" => Kind::Thesis,
            "report" | "report-component" => Kind::Report,
            "dataset" => Kind::Dataset,
            _ => Kind::Article,
        };
        let title = strip_tags(&first("title"));
        if title.is_empty() {
            return None;
        }
        // The print issue's year where an article came out online first is the one cited.
        let r = Reference {
            kind,
            authors: people("author"),
            editors: people("editor"),
            title,
            year,
            container: strip_tags(&first("container-title")),
            short: first("short-container-title"),
            volume: text("volume"),
            issue: text("issue"),
            pages: if text("page").is_empty() { text("article-number") } else { text("page") },
            publisher: if kind == Kind::Article { String::new() } else { text("publisher") },
            place: text("publisher-location"),
            doi: text("DOI"),
            summary: strip_tags(&text("abstract")),
            ..Reference::default()
        };
        Some(r.clean())
    }
}

/// A text without its tags (`<i>`, `<jats:p>`), its entities as they read.
pub(crate) fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        let (before, tag) = rest.split_at(i);
        out.push_str(before);
        // A sign of less than isn't a tag.
        let is_tag = tag.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        match tag.find('>').filter(|_| is_tag) {
            Some(j) => rest = tag.get(j + 1..).unwrap_or_default(),
            None => {
                out.push('<');
                rest = tag.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    for (from, to) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        out = out.replace(from, to);
    }
    tidy(&out)
}

/// Adds `new` to `library`, each with a key of its own: how many were added, and how many were
/// there already (what they lacked is filled in).
pub fn add(library: &mut Vec<Reference>, new: Vec<Reference>) -> (usize, usize) {
    let (mut added, mut there) = (0, 0);
    for mut r in new {
        if let Some(old) = library.iter_mut().find(|o| o.same(&r)) {
            fill(old, r);
            there += 1;
            continue;
        }
        if library.len() >= MAX_REFERENCES {
            break;
        }
        let taken = |k: &str| k.is_empty() || library.iter().any(|o| o.key.eq_ignore_ascii_case(k));
        if taken(&r.key) || r.key.chars().all(|c| c.is_ascii_digit()) {
            let stem = r.stem();
            r.key = if taken(&stem) {
                let letter = (b'b'..=b'z').map(|c| format!("{stem}{}", c as char)).find(|k| !taken(k));
                letter.unwrap_or_else(|| (2..).map(|n| format!("{stem}-{n}")).find(|k| !taken(k)).unwrap_or(stem))
            } else {
                stem
            };
        }
        library.push(r);
        added += 1;
    }
    (added, there)
}

/// What `old` lacks, from `new`.
fn fill(old: &mut Reference, new: Reference) {
    let set = |a: &mut String, b: String| {
        if a.is_empty() {
            *a = b;
        }
    };
    set(&mut old.year, new.year);
    set(&mut old.container, new.container);
    set(&mut old.short, new.short);
    set(&mut old.volume, new.volume);
    set(&mut old.issue, new.issue);
    set(&mut old.pages, new.pages);
    set(&mut old.edition, new.edition);
    set(&mut old.publisher, new.publisher);
    set(&mut old.place, new.place);
    set(&mut old.number, new.number);
    set(&mut old.doi, new.doi);
    set(&mut old.url, new.url);
    set(&mut old.summary, new.summary);
    if old.authors.is_empty() {
        old.authors = new.authors;
    }
    if old.record == 0 {
        old.record = new.record;
    }
}

#[cfg(test)]
mod tests;

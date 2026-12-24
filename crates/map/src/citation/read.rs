//! Reading the files reference managers write.

use super::{Kind, Name, Reference, strip_tags, tidy};

/// The files read, by their endings.
pub const EXTENSIONS: [&str; 7] = ["xml", "enw", "ris", "bib", "nbib", "txt", "bibtex"];

/// Reads a file or a pasted text of references, told by what is in it: EndNote's XML or `.enw`
/// (also Mendeley's and Zotero's), RIS, BibTeX or PubMed's `.nbib`.
pub fn any(text: &str) -> Result<Vec<Reference>, String> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    let line = |start: &str| t.lines().any(|l| l.trim_start().starts_with(start));
    let out = if t.starts_with('<') {
        endnote_xml(t)?
    } else if line("TY  -") || line("TY -") {
        ris(t)
    } else if line("%0 ") || line("%A ") || line("%T ") {
        enw(t)
    } else if line("PMID-") || line("TI  -") {
        nbib(t)
    } else if t.contains('@') && t.contains('{') {
        bibtex(t)
    } else {
        return Err("no references were found: EndNote (XML, .enw), RIS, BibTeX and PubMed (.nbib) files are read".into());
    };
    let out: Vec<Reference> = out.into_iter().map(Reference::clean).filter(|r| !r.title.is_empty() || !r.authors.is_empty()).collect();
    if out.is_empty() { Err("the file has no references".into()) } else { Ok(out) }
}

fn endnote_xml(t: &str) -> Result<Vec<Reference>, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(t, options).map_err(|e| format!("the XML can't be read: {e}"))?;
    let text = |n: roxmltree::Node| -> String {
        // In pieces, each in a style of its own.
        n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>()
    };
    let mut out = Vec::new();
    for rec in doc.descendants().filter(|n| n.has_tag_name("record")) {
        let one = |tag: &str| rec.descendants().find(|n| n.has_tag_name(tag)).map(text).unwrap_or_default();
        let people = |tag: &str| -> Vec<Name> {
            let of = rec.descendants().find(|n| n.has_tag_name(tag));
            of.into_iter().flat_map(|n| n.children()).filter(|n| n.has_tag_name("author")).map(|n| Name::listed(&text(n))).collect()
        };
        let kind = rec.descendants().find(|n| n.has_tag_name("ref-type")).and_then(|n| n.attribute("name")).unwrap_or_default();
        let kind = kind_of(kind);
        let periodical = one("full-title");
        let second = one("secondary-title");
        out.push(Reference {
            kind,
            authors: people("authors"),
            editors: people("secondary-authors"),
            title: one("title"),
            year: one("year"),
            container: if second.trim().is_empty() { periodical } else { second },
            short: one("abbr-1"),
            volume: one("volume"),
            issue: if kind == Kind::Report { String::new() } else { one("number") },
            pages: one("pages"),
            edition: one("edition"),
            publisher: one("publisher"),
            place: one("pub-location"),
            number: if kind == Kind::Report { one("number") } else { one("work-type") },
            doi: one("electronic-resource-num"),
            url: one("url"),
            accessed: one("access-date"),
            summary: one("abstract"),
            keywords: rec.descendants().filter(|n| n.has_tag_name("keyword")).map(|n| tidy(&text(n))).collect(),
            record: one("rec-number").trim().parse().unwrap_or(0),
            ..Reference::default()
        });
    }
    Ok(out)
}

/// A kind from the name EndNote (or a RIS or BibTeX type) gives it.
fn kind_of(name: &str) -> Kind {
    let n = name.trim().to_ascii_lowercase();
    match n.as_str() {
        "book" | "edited book" | "electronic book" | "ebook" | "edbook" | "booklet" | "manual" | "classical work" => Kind::Book,
        "book section" | "electronic book section" | "chap" | "echap" | "incollection" | "inbook" | "encyclopedia" | "ency" => {
            Kind::Chapter
        }
        "conference paper" | "conference proceedings" | "conf" | "cpaper" | "inproceedings" | "conference" | "proceedings" => {
            Kind::Conference
        }
        "thesis" | "thes" | "phdthesis" | "mastersthesis" => Kind::Thesis,
        "report" | "rprt" | "techreport" | "government document" | "gen govdoc" | "govdoc" | "standard" | "stand" => Kind::Report,
        "dataset" | "data" | "online database" | "map" => Kind::Dataset,
        "web page" | "elec" | "electronic source" | "blog" | "online" | "electronic" => Kind::Web,
        "computer program" | "comp" | "software" => Kind::Software,
        _ => Kind::Article,
    }
}

/// `%A`, `%T`… a line, records parted by an empty one.
fn enw(t: &str) -> Vec<Reference> {
    let mut out: Vec<Reference> = Vec::new();
    let mut now: Option<Reference> = None;
    let mut last = ' ';
    for l in t.lines() {
        let mut c = l.chars();
        let tag = if c.next() == Some('%') { c.next() } else { None };
        let Some(tag) = tag else {
            if l.trim().is_empty() {
                out.extend(now.take());
            } else if let Some(r) = &mut now {
                // Goes on from the line before.
                match last {
                    'T' => r.title = format!("{} {}", r.title, l.trim()),
                    'X' => r.summary = format!("{} {}", r.summary, l.trim()),
                    'K' => r.keywords.push(tidy(l)),
                    _ => {}
                }
            }
            continue;
        };
        let v = c.as_str().trim().to_string();
        if tag == '0' {
            out.extend(now.take());
        }
        last = tag;
        let r = now.get_or_insert_with(Reference::default);
        match tag {
            '0' => r.kind = kind_of(&v),
            'A' => r.authors.push(Name::listed(&v)),
            'E' => r.editors.push(Name::listed(&v)),
            'T' => r.title = v,
            'J' | 'B' => r.container = v,
            'O' => r.short = v,
            'D' => r.year = v,
            'V' => r.volume = v,
            'N' if r.kind == Kind::Report => r.number = v,
            'N' => r.issue = v,
            'P' => r.pages = v,
            'I' => r.publisher = v,
            'C' => r.place = v,
            'R' => r.doi = v,
            'U' => r.url = v,
            'X' => r.summary = v,
            'K' => r.keywords.push(v),
            '7' => r.edition = v,
            '9' => r.number = v,
            '[' => r.accessed = v,
            _ => {}
        }
    }
    out.extend(now);
    out
}

fn ris(t: &str) -> Vec<Reference> {
    let mut out = Vec::new();
    let mut r = Reference::default();
    let (mut started, mut ends, mut second) = (false, String::new(), String::new());
    let mut last = String::new();
    for l in t.lines() {
        let l = l.trim_start_matches('\u{feff}');
        let head = l.get(..2).filter(|h| h.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        let value = head.and_then(|_| l.get(2..)).map(str::trim_start).and_then(|v| v.strip_prefix('-'));
        let (Some(tag), Some(v)) = (head, value) else {
            if last == "AB" || last == "N2" {
                r.summary = format!("{} {}", r.summary, l.trim());
            }
            continue;
        };
        let v = v.trim().to_string();
        last = tag.to_string();
        match tag {
            "TY" => {
                r = Reference { kind: kind_of(&v), ..Reference::default() };
                (started, ends, second) = (true, String::new(), String::new());
            }
            "AU" | "A1" => r.authors.push(Name::listed(&v)),
            "ED" | "A2" => r.editors.push(Name::listed(&v)),
            "TI" | "T1" => r.title = v,
            "T2" | "JF" | "BT" => {
                if r.container.is_empty() || tag == "JF" {
                    r.container = v;
                }
            }
            "JO" | "JA" | "J2" => second = v,
            "PY" | "Y1" => r.year = v,
            "DA" if r.year.is_empty() => r.year = v,
            "VL" => r.volume = v,
            "IS" => r.issue = v,
            "SP" => r.pages = v,
            "EP" => ends = v,
            "DO" => r.doi = v,
            "UR" | "L2" if r.url.is_empty() => r.url = v,
            "AB" | "N2" => r.summary = v,
            "KW" => r.keywords.push(v),
            "PB" => r.publisher = v,
            "CY" | "PP" => r.place = v,
            "ET" => r.edition = v,
            "M1" | "M3" if matches!(r.kind, Kind::Report | Kind::Thesis | Kind::Dataset | Kind::Software) => r.number = v,
            "C7" if r.pages.is_empty() => r.pages = v,
            "Y2" => r.accessed = v.trim_matches('/').replace('/', "-"),
            "ID" => r.key = v,
            "ER" if started => {
                let mut done = std::mem::take(&mut r);
                if !ends.is_empty() && !done.pages.contains('-') && ends != done.pages {
                    done.pages = if done.pages.is_empty() { ends.clone() } else { format!("{}-{ends}", done.pages) };
                }
                if done.container.is_empty() {
                    done.container = second.clone();
                } else if done.container != second {
                    done.short = second.clone();
                }
                out.push(done);
                started = false;
            }
            _ => {}
        }
    }
    if started {
        out.push(r);
    }
    out
}

/// PubMed's: a tag of up to four letters and a dash, its text going on under it.
fn nbib(t: &str) -> Vec<Reference> {
    let mut out: Vec<Reference> = Vec::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for l in t.lines() {
        match l.split_once('-').filter(|(h, _)| h.len() == 4 && h.trim_end().chars().all(|c| c.is_ascii_uppercase())) {
            Some((h, v)) => pairs.push((h.trim().to_string(), v.trim().to_string())),
            None => {
                if let Some(p) = pairs.last_mut().filter(|_| !l.trim().is_empty()) {
                    p.1 = format!("{} {}", p.1, l.trim());
                }
            }
        }
    }
    let full = pairs.iter().any(|p| p.0 == "FAU");
    for (h, v) in pairs {
        if h == "PMID" || out.is_empty() {
            out.push(Reference::default());
        }
        let Some(r) = out.last_mut() else { continue };
        match h.as_str() {
            "TI" => r.title = v,
            "FAU" => r.authors.push(Name::listed(&v)),
            // `Yam S`: the initials last.
            "AU" if !full => {
                let (f, g) = v.rsplit_once(' ').unwrap_or((&v, ""));
                r.authors.push(Name { family: f.to_string(), given: g.to_string() });
            }
            "CN" => r.authors.push(Name { family: v, given: String::new() }),
            "JT" => r.container = v,
            "TA" => r.short = v,
            "DP" => r.year = v,
            "VI" => r.volume = v,
            "IP" => r.issue = v,
            "PG" => r.pages = v,
            "LID" | "AID" if v.ends_with("[doi]") => r.doi = v.trim_end_matches("[doi]").trim().to_string(),
            "AB" => r.summary = v,
            "OT" | "MH" => r.keywords.push(v),
            _ => {}
        }
    }
    out
}

fn bibtex(t: &str) -> Vec<Reference> {
    let mut out = Vec::new();
    let mut words: Vec<(String, String)> = MONTHS.iter().map(|m| ((*m).to_string(), (*m).to_string())).collect();
    let mut rest = t;
    while let Some(i) = rest.find('@') {
        rest = rest.get(i + 1..).unwrap_or_default();
        let Some(open) = rest.find(['{', '(']) else { break };
        let what = rest.get(..open).unwrap_or_default().trim().to_ascii_lowercase();
        if what.is_empty() || !what.chars().all(char::is_alphanumeric) {
            continue;
        }
        let after = rest.get(open + 1..).unwrap_or_default();
        if what == "comment" || what == "preamble" {
            rest = after;
            continue;
        }
        let (key, mut body) = if what == "string" {
            ("", after)
        } else {
            match after.split_once(',') {
                Some((k, b)) => (k.trim(), b),
                None => break,
            }
        };
        let mut fields: Vec<(String, String)> = Vec::new();
        // `name = value`, until the entry closes.
        loop {
            body = body.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            if body.starts_with(['}', ')']) || body.is_empty() || body.starts_with('@') {
                break;
            }
            let Some((name, v)) = body.split_once('=') else { break };
            let (value, left) = bib_value(v, &words);
            fields.push((name.trim().to_ascii_lowercase(), value));
            body = left;
        }
        rest = body;
        if what == "string" {
            words.extend(fields);
            continue;
        }
        let get = |names: &[&str]| -> String {
            names.iter().find_map(|n| fields.iter().find(|f| f.0 == *n)).map(|f| tidy(&f.1.replace(['{', '}'], ""))).unwrap_or_default()
        };
        let people = |name: &str| -> Vec<Name> {
            let raw = fields.iter().find(|f| f.0 == name).map(|f| tidy(&f.1)).unwrap_or_default();
            apart(&raw).iter().filter(|s| !s.trim().is_empty() && s.trim() != "others").map(|s| Name::written(s)).collect()
        };
        let kind = match what.as_str() {
            "misc" | "unpublished" if !get(&["url", "howpublished"]).is_empty() && get(&["journal"]).is_empty() => Kind::Web,
            k => kind_of(k),
        };
        out.push(Reference {
            key: key.to_string(),
            kind,
            authors: people("author"),
            editors: people("editor"),
            title: get(&["title"]),
            year: get(&["year", "date"]),
            container: get(&["journal", "journaltitle", "booktitle"]),
            short: get(&["shortjournal"]),
            volume: get(&["volume"]),
            issue: if kind == Kind::Article { get(&["number", "issue"]) } else { get(&["issue"]) },
            pages: get(&["pages", "eid", "article-number"]),
            edition: get(&["edition"]),
            publisher: get(&["publisher", "institution", "school", "organization"]),
            place: get(&["address", "location"]),
            number: match kind {
                Kind::Report => get(&["number"]),
                Kind::Thesis if what == "mastersthesis" => "Master's thesis".into(),
                Kind::Thesis => get(&["type"]),
                _ => get(&["version"]),
            },
            doi: get(&["doi"]),
            url: get(&["url", "howpublished"]).trim_start_matches("\\url").to_string(),
            accessed: get(&["urldate"]),
            summary: get(&["abstract"]),
            keywords: get(&["keywords"]).split([',', ';']).map(tidy).filter(|k| !k.is_empty()).collect(),
            ..Reference::default()
        });
    }
    out
}

/// A list of names at its `and`s, but not those within a body's braces.
fn apart(s: &str) -> Vec<String> {
    let (mut out, mut depth) = (vec![String::new()], 0i32);
    for w in s.split(' ') {
        if w == "and" && depth == 0 {
            out.push(String::new());
            continue;
        }
        depth += w.chars().map(|c| i32::from(c == '{') - i32::from(c == '}')).sum::<i32>();
        if let Some(l) = out.last_mut() {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(w);
        }
    }
    out
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// A field's value (in braces or quotes, a number or a name, joined by `#`), and what follows it.
fn bib_value<'a>(s: &'a str, words: &[(String, String)]) -> (String, &'a str) {
    let mut out = String::new();
    let mut rest = s.trim_start();
    loop {
        let first = rest.chars().next().unwrap_or('}');
        if first == '{' || first == '"' {
            let (mut depth, mut end) = (0i32, rest.len());
            let mut escaped = false;
            for (i, c) in rest.char_indices() {
                if escaped {
                    escaped = false;
                    continue;
                }
                match c {
                    '\\' => escaped = true,
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                if (first == '{' && depth == 0) || (first == '"' && c == '"' && depth == 0 && i > 0) {
                    end = i;
                    break;
                }
            }
            out.push_str(&latex(rest.get(1..end).unwrap_or_default()));
            rest = rest.get(end + 1..).unwrap_or_default();
        } else {
            let end = rest.find([',', '}', '#', ')', '\n']).unwrap_or(rest.len());
            let word = rest.get(..end).unwrap_or_default().trim();
            out.push_str(words.iter().find(|w| w.0.eq_ignore_ascii_case(word)).map_or(word, |w| w.1.as_str()));
            rest = rest.get(end..).unwrap_or_default();
        }
        rest = rest.trim_start();
        match rest.strip_prefix('#') {
            Some(r) => rest = r.trim_start(),
            None => return (out, rest),
        }
    }
}

/// LaTeX's accents and signs as letters; its other commands left out, their braces kept (they
/// tell a body's name).
fn latex(s: &str) -> String {
    if !s.contains(['\\', '~', '$']) && !s.contains("--") {
        return strip_tags(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '~' => out.push(' '),
            '$' => {}
            '\\' => {
                let Some(n) = it.next() else { break };
                if let Some(mark) = combining(n) {
                    // `\'e`, `\'{e}`, `\c{c}`.
                    let letter_command = n.is_alphabetic();
                    if letter_command && it.peek().is_some_and(|c| c.is_alphabetic()) {
                        // A longer command: `\cite`, `\version`.
                        skip_command(&mut it);
                        continue;
                    }
                    while it.peek().is_some_and(|c| *c == ' ') {
                        it.next();
                    }
                    let braces = it.next_if_eq(&'{').is_some();
                    it.next_if_eq(&'\\');
                    if let Some(l) = it.next() {
                        let l = if l == 'ı' { 'i' } else { l };
                        match composed(l, mark) {
                            Some(x) => out.push(x),
                            None => out.extend([l, mark]),
                        }
                    }
                    if braces {
                        it.next_if_eq(&'}');
                    }
                } else if n.is_ascii_alphabetic() {
                    let mut name = n.to_string();
                    while let Some(l) = it.next_if(|c| c.is_ascii_alphabetic()) {
                        name.push(l);
                    }
                    it.next_if_eq(&' ');
                    out.push_str(match name.as_str() {
                        "ss" => "ß",
                        "ae" => "æ",
                        "AE" => "Æ",
                        "oe" => "œ",
                        "o" => "ø",
                        "O" => "Ø",
                        "aa" => "å",
                        "AA" => "Å",
                        "l" => "ł",
                        "L" => "Ł",
                        "i" => "i",
                        "textendash" => "–",
                        "textemdash" => "—",
                        "textquoteright" => "’",
                        "textquoteleft" => "‘",
                        "times" => "×",
                        "circ" => "°",
                        "alpha" => "α",
                        "beta" => "β",
                        "mu" => "μ",
                        _ => "",
                    });
                } else {
                    // `\&`, `\%`, `\_`.
                    out.push(n);
                }
            }
            c => out.push(c),
        }
    }
    strip_tags(&out)
}

fn skip_command(it: &mut std::iter::Peekable<std::str::Chars>) {
    while it.next_if(|c| c.is_alphabetic()).is_some() {}
}

/// The accent a LaTeX command puts on a letter.
fn combining(c: char) -> Option<char> {
    Some(match c {
        '\'' => '\u{301}',
        '`' => '\u{300}',
        '^' => '\u{302}',
        '"' => '\u{308}',
        '~' => '\u{303}',
        '=' => '\u{304}',
        '.' => '\u{307}',
        'c' => '\u{327}',
        'v' => '\u{30C}',
        'u' => '\u{306}',
        'H' => '\u{30B}',
        'k' => '\u{328}',
        'r' => '\u{30A}',
        _ => return None,
    })
}

/// A letter and its accent as the one letter they make.
fn composed(l: char, mark: char) -> Option<char> {
    const WITH: [(char, &str, &str); 13] = [
        ('\u{301}', "aeiouyAEIOUYcCnNsSzZ", "áéíóúýÁÉÍÓÚÝćĆńŃśŚźŹ"),
        ('\u{300}', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('\u{302}', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('\u{308}', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('\u{303}', "anoANO", "ãñõÃÑÕ"),
        ('\u{304}', "aeiouAEIOU", "āēīōūĀĒĪŌŪ"),
        ('\u{307}', "zZeEI", "żŻėĖİ"),
        ('\u{327}', "cCsS", "çÇşŞ"),
        ('\u{30C}', "cCsSzZrReEnN", "čČšŠžŽřŘěĚňŇ"),
        ('\u{306}', "aAgG", "ăĂğĞ"),
        ('\u{30B}', "oOuU", "őŐűŰ"),
        ('\u{328}', "aAeE", "ąĄęĘ"),
        ('\u{30A}', "aAuU", "åÅůŮ"),
    ];
    let (_, from, to) = WITH.iter().find(|w| w.0 == mark)?;
    from.chars().position(|c| c == l).and_then(|i| to.chars().nth(i))
}

//! Writing references for reference managers: RIS (EndNote, Zotero, Mendeley) and BibTeX (LaTeX).

use std::fmt::Write as _;

use super::{Kind, Name, Reference};

/// All of `refs` as a RIS file.
pub fn ris(refs: &[Reference]) -> String {
    let mut out = String::new();
    for r in refs {
        let kind = match r.kind {
            Kind::Article => "JOUR",
            Kind::Book => "BOOK",
            Kind::Chapter => "CHAP",
            Kind::Conference => "CONF",
            Kind::Thesis => "THES",
            Kind::Report => "RPRT",
            Kind::Dataset => "DATA",
            Kind::Web => "ELEC",
            Kind::Software => "COMP",
        };
        let mut line = |tag: &str, v: &str| {
            if !v.is_empty() {
                let _ = writeln!(out, "{tag}  - {v}");
            }
        };
        line("TY", kind);
        // A body's name ends in a comma, so it isn't taken for a person's.
        let name = |n: &Name| if n.given.is_empty() { format!("{},", n.family) } else { n.list() };
        r.authors.iter().for_each(|n| line("AU", &name(n)));
        r.editors.iter().for_each(|n| line("A2", &name(n)));
        line("TI", &r.title);
        line("T2", &r.container);
        line("J2", &r.short);
        line("PY", &r.year);
        line("VL", &r.volume);
        line("IS", &r.issue);
        let (first, last) = r.pages.split_once('-').unwrap_or((&r.pages, ""));
        line("SP", first);
        line("EP", last);
        line("ET", &r.edition);
        line("PB", &r.publisher);
        line("CY", &r.place);
        line("M1", &r.number);
        line("DO", &r.doi);
        line("UR", &r.url);
        line("Y2", &r.accessed.replace('-', "/"));
        line("AB", &r.summary);
        r.keywords.iter().for_each(|k| line("KW", k));
        line("ID", &r.key);
        out.push_str("ER  - \n\n");
    }
    out
}

/// All of `refs` as a BibTeX file.
pub fn bibtex(refs: &[Reference]) -> String {
    let mut out = String::new();
    for r in refs {
        let kind = match r.kind {
            Kind::Article => "article",
            Kind::Book => "book",
            Kind::Chapter => "incollection",
            Kind::Conference => "inproceedings",
            Kind::Thesis if r.number.to_lowercase().contains("master") => "mastersthesis",
            Kind::Thesis => "phdthesis",
            Kind::Report => "techreport",
            Kind::Dataset | Kind::Web | Kind::Software => "misc",
        };
        let _ = writeln!(out, "@{kind}{{{},", r.key);
        let people = |list: &[Name]| {
            let one = |n: &Name| if n.given.is_empty() { format!("{{{}}}", escape(&n.family)) } else { escape(&n.list()) };
            list.iter().map(one).collect::<Vec<_>>().join(" and ")
        };
        for (name, list) in [("author", &r.authors), ("editor", &r.editors)] {
            if !list.is_empty() {
                let _ = writeln!(out, "  {name} = {{{}}},", people(list));
            }
        }
        let mut line = |name: &str, v: &str| {
            if !v.is_empty() {
                let _ = writeln!(out, "  {name} = {{{}}},", escape(v));
            }
        };
        line("title", &r.title);
        line(if r.kind == Kind::Article { "journal" } else { "booktitle" }, &r.container);
        line("year", &r.year);
        line("volume", &r.volume);
        line("number", if r.kind == Kind::Report { &r.number } else { &r.issue });
        line("pages", &r.pages.replace('-', "--"));
        line("edition", &r.edition);
        line(
            match r.kind {
                Kind::Thesis => "school",
                Kind::Report => "institution",
                _ => "publisher",
            },
            &r.publisher,
        );
        line("address", &r.place);
        line("doi", &r.doi);
        line("url", &r.url);
        line("urldate", &r.accessed);
        line("keywords", &r.keywords.join(", "));
        line("abstract", &r.summary);
        out.push_str("}\n\n");
    }
    out
}

fn escape(s: &str) -> String {
    s.replace('\\', "").replace('&', "\\&").replace('%', "\\%").replace('#', "\\#")
}

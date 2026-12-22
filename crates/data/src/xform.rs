//! A survey form as an XForm (`.xml`, KoBoToolbox's "Download XML"): set out as the three sheets of
//! the XLSForm it was made from, so one reader takes both.

use std::collections::BTreeMap;

use roxmltree::Node;

use crate::{DataError, Result};

/// A sheet's headings and rows.
pub type Table = (Vec<String>, Vec<Vec<String>>);

/// The `survey`, `choices` and `settings` sheets of a form.
pub struct Sheets {
    pub survey: Table,
    pub choices: Table,
    pub settings: Table,
}

/// The deepest groups read.
const MAX_DEPTH: usize = 40;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

/// An attribute by its name, whatever its prefix (`jr:preload`).
fn attr<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    n.attributes().find(|a| a.name() == name).map_or("", |a| a.value())
}

fn last(path: &str) -> &str {
    path.trim().rsplit('/').next().unwrap_or_default()
}

/// An expression with its paths (`/data/group/age`, `../age`) as an XLSForm names them (`${age}`).
fn named(rule: &str, root: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut rest = rule;
    let full = format!("/{root}/");
    while let Some(c) = rest.chars().next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if rest.starts_with(&full) || rest.starts_with("../") || rest.starts_with("current()/") {
            let from = rest.strip_prefix("current()").unwrap_or(rest);
            let end = from.find(|c: char| !(c.is_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))).unwrap_or(from.len());
            let (path, after) = from.split_at(end);
            out.push_str(&format!("${{{}}}", last(path)));
            rest = after;
            continue;
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    // As it is typed: one space where the paths' own stood.
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Reader {
    root: String,
    langs: Vec<String>,
    /// A text's words in each language, by its id.
    texts: BTreeMap<String, BTreeMap<String, String>>,
    /// Each question's bind: its attributes by name.
    binds: BTreeMap<String, BTreeMap<String, String>>,
    survey: Vec<Vec<String>>,
    choices: Vec<BTreeMap<String, String>>,
    columns: Vec<String>,
    /// The questions the body asks.
    asked: Vec<String>,
}

/// The survey sheet's headings before the labels'.
const HEADS: [&str; 10] =
    ["type", "name", "required", "relevant", "constraint", "calculation", "choice_filter", "default", "appearance", "parameters"];

impl Reader {
    /// What a label or a hint says, one for each language.
    fn said(&self, n: Option<Node<'_, '_>>) -> Vec<String> {
        let Some(n) = n else { return vec![String::new(); self.langs.len().max(1)] };
        let id = attr(n, "ref");
        if let Some(id) = id.strip_prefix("jr:itext(") {
            return self.text(id.trim_end_matches(')').trim_matches(['\'', '"']));
        }
        let mut text = String::new();
        self.words(n, &mut text);
        let mut all = vec![text.trim().to_string()];
        all.resize(self.langs.len().max(1), String::new());
        all
    }

    fn text(&self, id: &str) -> Vec<String> {
        let of = self.texts.get(id);
        if self.langs.is_empty() {
            return vec![String::new()];
        }
        self.langs.iter().map(|l| of.and_then(|t| t.get(l)).cloned().unwrap_or_default()).collect()
    }

    /// The text in `n`, an answer shown in it (`<output value="/data/name"/>`) as `${name}`.
    fn words(&self, n: Node<'_, '_>, out: &mut String) {
        for c in n.descendants().skip(1) {
            if c.is_text() {
                out.push_str(c.text().unwrap_or_default());
            } else if c.tag_name().name() == "output" {
                let v = attr(c, "value");
                out.push_str(&format!("${{{}}}", last(if v.is_empty() { attr(c, "ref") } else { v })));
            }
        }
    }

    fn row(&mut self, kind: &str, name: &str, more: &[(&str, String)], labels: Vec<String>, hints: Vec<String>, said: Vec<String>) {
        let bind = self.binds.get(name);
        let of = |k: &str| bind.and_then(|b| b.get(k)).cloned().unwrap_or_default();
        let mut row: Vec<String> = HEADS
            .iter()
            .map(|h| match *h {
                "type" => kind.to_string(),
                "name" => name.to_string(),
                "required" => of("required"),
                "relevant" | "constraint" => named(&of(h), &self.root),
                "calculation" => named(&of("calculate"), &self.root),
                h => more.iter().find(|m| m.0 == h).map(|m| m.1.clone()).unwrap_or_default(),
            })
            .collect();
        row.extend(labels);
        row.extend(hints);
        row.extend(said);
        self.survey.push(row);
    }

    fn blank(&self) -> Vec<String> {
        vec![String::new(); self.langs.len().max(1)]
    }

    fn body(&mut self, n: Node<'_, '_>, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(DataError::Format("the form's groups are nested too deeply".into()));
        }
        for c in n.children().filter(Node::is_element) {
            let tag = c.tag_name().name();
            let name = last(if attr(c, "ref").is_empty() { attr(c, "nodeset") } else { attr(c, "ref") }).to_string();
            let label = self.said(child(c, "label"));
            let none = self.blank();
            match tag {
                "group" => {
                    if let Some(r) = child(c, "repeat") {
                        // A repeated group is a group with one in it.
                        let of = last(attr(r, "nodeset")).to_string();
                        self.row("begin_repeat", &of, &[], label, none.clone(), none.clone());
                        self.body(r, depth + 1)?;
                        self.row("end_repeat", "", &[], none.clone(), none.clone(), none);
                    } else {
                        self.row("begin_group", &name, &[], label, none.clone(), none.clone());
                        self.body(c, depth + 1)?;
                        self.row("end_group", "", &[], none.clone(), none.clone(), none);
                    }
                }
                "repeat" => self.body(c, depth + 1)?,
                "input" | "select1" | "select" | "upload" | "trigger" | "range" | "rank" | "odk:rank" => {
                    self.question(c, tag, &name, label)
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn question(&mut self, c: Node<'_, '_>, tag: &str, name: &str, label: Vec<String>) {
        let bind = |s: &Self, k: &str| s.binds.get(name).and_then(|b| b.get(k)).cloned().unwrap_or_default();
        let ty = bind(self, "type");
        let mut more = vec![("appearance", attr(c, "appearance").to_string()), ("default", bind(self, "default"))];
        let kind = match tag {
            "select1" | "select" | "rank" | "odk:rank" => {
                let mut list = name.to_string();
                if let Some(set) = child(c, "itemset") {
                    let nodes = attr(set, "nodeset");
                    // instance('communes')/root/item[district = /data/district]
                    if let Some(id) = nodes.split(['\'', '"']).nth(1).filter(|_| nodes.trim_start().starts_with("instance(")) {
                        list = id.to_string();
                    }
                    if let Some((_, f)) = nodes.split_once('[') {
                        more.push(("choice_filter", named(f.rsplit_once(']').map_or(f, |(f, _)| f), &self.root)));
                    }
                } else {
                    for i in c.children().filter(|i| i.tag_name().name() == "item") {
                        let labels = self.said(child(i, "label"));
                        self.choice(&list, child(i, "value").and_then(|v| v.text()).unwrap_or_default(), &labels, BTreeMap::new());
                    }
                }
                format!(
                    "{} {list}",
                    match tag {
                        "select1" => "select_one",
                        "select" => "select_multiple",
                        _ => "rank",
                    }
                )
            }
            "trigger" => "acknowledge".into(),
            "range" => {
                more.push(("parameters", format!("step={}", attr(c, "step"))));
                "range".into()
            }
            "upload" => attr(c, "mediatype").split('/').next().unwrap_or("file").replace('*', "file"),
            _ => match ty.trim_start_matches("xsd:") {
                "" | "string" if bind(self, "readonly").starts_with("true") && bind(self, "calculate").is_empty() => "note".into(),
                "" | "string" => {
                    if bind(self, "calculate").is_empty() {
                        "text".to_string()
                    } else {
                        "calculate".to_string()
                    }
                }
                "int" => "integer".into(),
                t => t.to_string(),
            },
        };
        let hint = self.said(child(c, "hint"));
        let said = bind(self, "constraintMsg");
        let said = match said.strip_prefix("jr:itext(") {
            Some(id) => self.text(id.trim_end_matches(')').trim_matches(['\'', '"'])),
            None => {
                let mut all = self.blank();
                if let Some(first) = all.first_mut() {
                    *first = said;
                }
                all
            }
        };
        self.asked.push(name.to_string());
        self.row(&kind, name, &more, label, hint, said);
    }

    fn choice(&mut self, list: &str, name: &str, labels: &[String], more: BTreeMap<String, String>) {
        let mut row = more;
        for k in row.keys() {
            if !self.columns.contains(k) {
                self.columns.push(k.clone());
            }
        }
        row.insert("list_name".into(), list.into());
        row.insert("name".into(), name.trim().into());
        for (h, l) in self.heads("label").into_iter().zip(labels) {
            row.insert(h, l.clone());
        }
        self.choices.push(row);
    }

    fn heads(&self, what: &str) -> Vec<String> {
        if self.langs.is_empty() { vec![what.to_string()] } else { self.langs.iter().map(|l| format!("{what}::{l}")).collect() }
    }
}

/// Reads an XForm.
pub fn read(text: &str) -> Result<Sheets> {
    let bad = |e: &str| DataError::Format(format!("this isn't a survey form (XForm): {e}"));
    let doc =
        crate::xml::parse(text.trim_start_matches('\u{feff}'), roxmltree::ParsingOptions::default()).map_err(|e| bad(&e.to_string()))?;
    let html = doc.root_element();
    let head = child(html, "head").ok_or_else(|| bad("it has no head"))?;
    let model = child(head, "model").ok_or_else(|| bad("it has no model"))?;
    let instances: Vec<Node<'_, '_>> = model.children().filter(|c| c.tag_name().name() == "instance").collect();
    let data = instances.first().and_then(|i| i.children().find(Node::is_element)).ok_or_else(|| bad("it has no questions"))?;
    let mut r = Reader {
        root: data.tag_name().name().to_string(),
        langs: Vec::new(),
        texts: BTreeMap::new(),
        binds: BTreeMap::new(),
        survey: Vec::new(),
        choices: Vec::new(),
        columns: Vec::new(),
        asked: Vec::new(),
    };
    let mut own = String::new();
    for t in child(model, "itext").iter().flat_map(|i| i.children()).filter(|t| t.tag_name().name() == "translation") {
        let lang = attr(t, "lang").to_string();
        if own.is_empty() || attr(t, "default").starts_with("true") {
            own.clone_from(&lang);
        }
        for w in t.children().filter(|w| w.tag_name().name() == "text") {
            // The words, not the picture or the sound beside them.
            let Some(v) = w.children().find(|v| v.tag_name().name() == "value" && attr(*v, "form").is_empty()) else { continue };
            let mut said = String::new();
            r.words(v, &mut said);
            r.texts.entry(attr(w, "id").to_string()).or_default().insert(lang.clone(), said.trim().to_string());
        }
        r.langs.push(lang);
    }
    let mut order = Vec::new();
    for b in model.children().filter(|c| c.tag_name().name() == "bind") {
        let name = last(attr(b, "nodeset")).to_string();
        let mut of: BTreeMap<String, String> = b.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect();
        // What a new record starts with is in the instance.
        if let Some(v) = data
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == name)
            .and_then(|n| n.text())
            .filter(|t| !t.trim().is_empty())
        {
            of.insert("default".into(), v.trim().to_string());
        }
        order.push(name.clone());
        r.binds.insert(name, of);
    }
    for i in instances.iter().skip(1) {
        let list = attr(*i, "id");
        for item in i.descendants().filter(|n| n.tag_name().name() == "item") {
            let mut more: BTreeMap<String, String> = item
                .children()
                .filter(Node::is_element)
                .map(|c| (c.tag_name().name().to_string(), c.text().unwrap_or_default().trim().to_string()))
                .collect();
            let name = more.remove("name").or_else(|| more.remove("value")).unwrap_or_default();
            let label = more.remove("label").unwrap_or_default();
            let labels = match more.remove("itextId") {
                Some(id) => r.text(&id),
                None => vec![label],
            };
            r.choice(list, &name, &labels, more);
        }
    }
    let none = r.blank();
    for name in &order {
        let of = |k: &str| r.binds.get(name).and_then(|b| b.get(k)).map(String::as_str).unwrap_or_default();
        let kind = match (of("preload"), of("preloadParams")) {
            ("timestamp", "start") => "start",
            ("timestamp", "end") => "end",
            ("date", "today") => "today",
            ("property", "username") => "username",
            _ => continue,
        };
        r.asked.push(name.clone());
        r.row(kind, name, &[], none.clone(), none.clone(), none.clone());
    }
    let body = child(html, "body").ok_or_else(|| bad("it has no body"))?;
    r.body(body, 0)?;
    // What is worked out and not shown has a bind alone.
    for name in &order {
        let calculated = r.binds.get(name).and_then(|b| b.get("calculate")).is_some_and(|c| !c.trim().is_empty());
        if calculated && !r.asked.contains(name) && !matches!(name.as_str(), "instanceID" | "instanceName" | "__version__") {
            r.row("calculate", name, &[], none.clone(), none.clone(), none.clone());
        }
    }
    let mut heads: Vec<String> = HEADS.iter().map(|h| (*h).to_string()).collect();
    for what in ["label", "hint", "constraint_message"] {
        heads.extend(r.heads(what));
    }
    let mut columns = vec!["list_name".to_string(), "name".to_string()];
    columns.extend(r.heads("label"));
    columns.extend(r.columns.iter().cloned());
    let choices = r.choices.iter().map(|c| columns.iter().map(|k| c.get(k).cloned().unwrap_or_default()).collect()).collect();
    let title = child(head, "title").and_then(|t| t.text()).unwrap_or_default().trim().to_string();
    let settings = (vec!["form_title".to_string(), "default_language".to_string()], vec![vec![title, own]]);
    Ok(Sheets { survey: (heads, r.survey), choices: (columns, choices), settings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_xform_is_set_out_as_its_sheets() {
        let text = r#"<?xml version="1.0"?>
<h:html xmlns="http://www.w3.org/2002/xforms" xmlns:h="http://www.w3.org/1999/xhtml" xmlns:jr="http://openrosa.org/javarosa">
<h:head><h:title>Farm Survey</h:title><model>
<itext><translation lang="English (en)"><text id="/d/age:label"><value>Age of <output value=" /d/head "/></value></text><text id="p-0"><value>Kampot</value></text></translation>
<translation lang="Khmer (km)" default="true()"><text id="/d/age:label"><value>អាយុ</value></text><text id="p-0"><value>កំពត</value></text></translation></itext>
<instance><d id="d"><start/><head>Sok</head><g><age/></g><m><n/></m><total/><meta><instanceID/></meta></d></instance>
<instance id="p"><root><item><itextId>p-0</itextId><name>kp</name><zone>s</zone></item></root></instance>
<bind nodeset="/d/start" jr:preload="timestamp" type="dateTime" jr:preloadParams="start"/>
<bind nodeset="/d/head" type="string" required="true()"/>
<bind nodeset="/d/g/age" type="int" relevant=" /d/head  != '/d/x' and  ../n  &gt; 1" constraint=". &gt; 15" jr:constraintMsg="Too young"/>
<bind nodeset="/d/m/n" type="string"/><bind nodeset="/d/total" type="string" calculate="count( /d/m )"/>
<bind nodeset="/d/meta/instanceID" type="string" readonly="true()" jr:preload="uid"/>
</model></h:head>
<h:body><input ref="/d/head"><label>Head</label></input>
<group ref="/d/g"><label>G</label><input ref="/d/g/age"><label ref="jr:itext('/d/age:label')"/></input></group>
<group ref="/d/m"><label>Members</label><repeat nodeset="/d/m"><select1 ref="/d/m/n"><label>P</label><itemset nodeset="instance('p')/root/item[zone= /d/head ]"><value ref="name"/><label ref="jr:itext(itextId)"/></itemset></select1></repeat></group>
</h:body></h:html>"#;
        let s = read(text).unwrap();
        let at = |h: &str| s.survey.0.iter().position(|x| x == h).unwrap();
        let col = |h: &str| s.survey.1.iter().map(|r| r[at(h)].as_str()).collect::<Vec<_>>();
        assert_eq!(
            col("type"),
            ["start", "text", "begin_group", "integer", "end_group", "begin_repeat", "select_one p", "end_repeat", "calculate"]
        );
        assert_eq!(col("relevant")[3], "${head} != '/d/x' and ${n} > 1");
        assert_eq!((col("label::English (en)")[3], col("label::Khmer (km)")[3]), ("Age of ${head}", "អាយុ"));
        assert_eq!((col("choice_filter")[6], col("calculation")[8], col("default")[1]), ("zone= ${head}", "count( ${m} )", "Sok"));
        assert_eq!((col("constraint")[3], col("constraint_message::English (en)")[3]), (". > 15", "Too young"));
        assert_eq!(s.choices.0, ["list_name", "name", "label::English (en)", "label::Khmer (km)", "zone"]);
        assert_eq!(s.choices.1[0], ["p", "kp", "Kampot", "កំពត", "s"]);
        assert_eq!(s.settings.1[0], ["Farm Survey", "Khmer (km)"]);
        assert!(read("<a/>").is_err() && read("hello").is_err());
    }
}

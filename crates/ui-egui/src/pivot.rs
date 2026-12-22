//! PivotTables in the Spreadsheet: a sheet's table (its header in the first row) summed up by
//! the values of some of its columns, as Excel's PivotTable does. Fields go in Rows, Columns,
//! Values (each summed, counted, averaged …) and Slicers, whose chosen values filter the rows
//! counted. The table is written into its own sheet and built again when its settings or source
//! change; a Dashboard card can read it, so a chart there follows the slicers.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::sheet::{self, Book, Fmt, Pos, Sheet, V};

/// How a Values field is summed up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agg {
    Sum,
    Count,
    Average,
    Min,
    Max,
    Distinct,
}

impl Agg {
    pub const ALL: [Agg; 6] = [Agg::Sum, Agg::Count, Agg::Average, Agg::Min, Agg::Max, Agg::Distinct];

    pub fn label(self) -> &'static str {
        match self {
            Agg::Sum => "Sum",
            Agg::Count => "Count",
            Agg::Average => "Average",
            Agg::Min => "Minimum",
            Agg::Max => "Maximum",
            Agg::Distinct => "Distinct Count",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Agg::Sum => "sum",
            Agg::Count => "count",
            Agg::Average => "average",
            Agg::Min => "min",
            Agg::Max => "max",
            Agg::Distinct => "distinct",
        }
    }

    fn from_code(s: &str) -> Option<Agg> {
        Agg::ALL.into_iter().find(|a| a.code() == s)
    }
}

/// A PivotTable's settings: the sheet it reads, and the columns (by their header) in each area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pivot {
    pub source: String,
    pub rows: Vec<String>,
    /// The column field; empty for none.
    pub cols: String,
    pub values: Vec<(String, Agg)>,
    /// Slicers: a field and the values chosen (none chosen: all rows).
    pub slicers: Vec<(String, BTreeSet<String>)>,
}

/// The most rows a PivotTable writes.
const MAX_ROWS: usize = 100_000;
/// The most column-field values it writes across.
const MAX_COLS: usize = 200;

impl Pivot {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "source": self.source,
            "rows": self.rows,
            "columns": self.cols,
            "values": self.values.iter().map(|(f, a)| serde_json::json!([f, a.code()])).collect::<Vec<_>>(),
            "slicers": self.slicers.iter().map(|(f, set)| serde_json::json!([f, set])).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Pivot> {
        let text = |v: &serde_json::Value| v.as_str().map(str::to_string);
        let list = |k: &str| v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
        Some(Pivot {
            source: v.get("source").and_then(text)?,
            rows: list("rows").iter().filter_map(text).collect(),
            cols: v.get("columns").and_then(text).unwrap_or_default(),
            values: list("values")
                .iter()
                .filter_map(|p| Some((p.get(0).and_then(text)?, p.get(1).and_then(|a| a.as_str()).and_then(Agg::from_code)?)))
                .collect(),
            slicers: list("slicers")
                .iter()
                .filter_map(|p| {
                    let set = p.get(1)?.as_array()?.iter().filter_map(text).collect();
                    Some((p.get(0).and_then(text)?, set))
                })
                .collect(),
        })
    }

    /// A Values field's heading: "Sum of AREA".
    pub fn value_name(field: &str, agg: Agg) -> String {
        crate::i18n::fmt("{stat} of {field}", &[("stat", tl!(agg.label())), ("field", field)])
    }
}

/// Running totals of one cell of the table.
#[derive(Clone, Debug, Default)]
struct Acc {
    filled: usize,
    nums: usize,
    sum: f64,
    min: f64,
    max: f64,
    distinct: HashSet<String>,
}

impl Acc {
    fn add(&mut self, text: &str, agg: Agg) {
        if text.trim().is_empty() {
            return;
        }
        self.filled += 1;
        if let V::Num(x) = sheet::literal(text) {
            if self.nums == 0 {
                (self.min, self.max) = (x, x);
            } else {
                self.min = self.min.min(x);
                self.max = self.max.max(x);
            }
            self.nums += 1;
            self.sum += x;
        }
        if agg == Agg::Distinct {
            self.distinct.insert(text.to_string());
        }
    }

    fn result(&self, agg: Agg) -> Option<f64> {
        match agg {
            Agg::Count => Some(self.filled as f64),
            Agg::Distinct => Some(self.distinct.len() as f64),
            _ if self.nums == 0 => None,
            Agg::Sum => Some(self.sum),
            Agg::Average => Some(self.sum / self.nums as f64),
            Agg::Min => Some(self.min),
            Agg::Max => Some(self.max),
        }
    }
}

/// A built PivotTable.
#[derive(Clone, Debug, Default)]
pub struct Built {
    /// Its cells, row by row, the header first.
    pub cells: Vec<Vec<String>>,
    /// Which cells hold numbers (written with thousands), and which an average (two decimals).
    numeric: Vec<(Pos, bool)>,
    pub total_row: usize,
    /// Each body row: its name, its first value's total, and the source sheet's rows it holds.
    pub groups: Vec<(String, f64, Vec<u32>)>,
    /// The first value's grand total.
    pub grand: Option<f64>,
    /// What was left out, to say so.
    pub note: Option<String>,
}

/// Key parts in order: numbers as numbers, then text without regard to case.
fn key_order(a: &[String], b: &[String]) -> std::cmp::Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = match (x.replace(',', "").parse::<f64>(), y.replace(',', "").parse::<f64>()) {
            (Ok(p), Ok(q)) => p.total_cmp(&q),
            _ => x.to_lowercase().cmp(&y.to_lowercase()),
        };
        if o.is_ne() {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// A sheet's index by its name (case aside).
pub fn sheet_index(book: &Book, name: &str) -> Option<usize> {
    book.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(name.trim()))
}

/// The header of sheet `s`: its first row's values.
pub fn header(book: &mut Book, s: usize) -> Vec<String> {
    let cols = book.sheets.get(s).map_or(0, |sh| sh.extent().0);
    (0..cols).map(|c| book.value_in(s, (c, 0)).show().trim().to_string()).collect()
}

/// Builds `p` from its source sheet; `keep`, when given, the source rows counted (the selected
/// features of a linked layer).
pub fn build(book: &mut Book, p: &Pivot, keep: Option<&HashSet<u32>>) -> Result<Built, String> {
    let s = sheet_index(book, &p.source).ok_or_else(|| tl!("Pick the sheet the PivotTable reads.").to_string())?;
    if book.sheets.get(s).is_some_and(|sh| sh.pivot.is_some()) {
        return Err(tl!("A PivotTable reads a sheet of data, not another PivotTable.").to_string());
    }
    let rows = book.rows(s);
    let head: Vec<String> = rows.first().map(|r| r.iter().map(|h| h.trim().to_string()).collect()).unwrap_or_default();
    let field = |name: &str| -> Result<usize, String> {
        head.iter()
            .position(|h| h.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| crate::i18n::fmt("{sheet} has no column {name}.", &[("sheet", &p.source), ("name", name)]))
    };
    let ri: Vec<usize> = p.rows.iter().map(|f| field(f.as_str())).collect::<Result<_, _>>()?;
    let ci = if p.cols.trim().is_empty() { None } else { Some(field(&p.cols)?) };
    let mut vi: Vec<(usize, Agg, String)> =
        p.values.iter().map(|(f, a)| field(f).map(|i| (i, *a, Pivot::value_name(f, *a)))).collect::<Result<_, _>>()?;
    if vi.is_empty() {
        // Rows alone count their rows.
        let Some((&i, name)) = ri.first().zip(p.rows.first()) else {
            return Err(tl!("Add fields to Rows and Values.").to_string());
        };
        vi.push((i, Agg::Count, Pivot::value_name(name, Agg::Count)));
    }
    let sl: Vec<(usize, &BTreeSet<String>)> =
        p.slicers.iter().filter(|(_, set)| !set.is_empty()).map(|(f, set)| field(f).map(|i| (i, set))).collect::<Result<_, _>>()?;
    let blank = tl!("(blank)").to_string();
    let cell = |row: &Vec<String>, i: usize| -> String {
        let v = row.get(i).map_or("", |v| v.trim());
        if v.is_empty() { blank.clone() } else { v.to_string() }
    };

    let mut row_keys: Vec<Vec<String>> = Vec::new();
    let mut row_of: HashMap<Vec<String>, usize> = HashMap::new();
    let mut col_keys: Vec<String> = Vec::new();
    let mut col_of: HashMap<String, usize> = HashMap::new();
    let mut body: HashMap<(usize, usize), Vec<Acc>> = HashMap::new();
    let mut row_tot: Vec<Vec<Acc>> = Vec::new();
    let mut col_tot: Vec<Vec<Acc>> = Vec::new();
    let mut grand: Vec<Acc> = vec![Acc::default(); vi.len()];
    let mut members: Vec<Vec<u32>> = Vec::new();
    for (r, row) in rows.iter().enumerate().skip(1) {
        let r32 = r as u32;
        if row.iter().all(|v| v.trim().is_empty()) || keep.is_some_and(|k| !k.contains(&r32)) {
            continue;
        }
        if !sl.iter().all(|(i, set)| set.contains(&cell(row, *i))) {
            continue;
        }
        let rk: Vec<String> = ri.iter().map(|i| cell(row, *i)).collect();
        let rn = *row_of.entry(rk.clone()).or_insert_with(|| {
            row_keys.push(rk);
            row_tot.push(vec![Acc::default(); vi.len()]);
            members.push(Vec::new());
            row_keys.len() - 1
        });
        let cn = match ci {
            Some(i) => {
                let ck = cell(row, i);
                *col_of.entry(ck.clone()).or_insert_with(|| {
                    col_keys.push(ck);
                    col_tot.push(vec![Acc::default(); vi.len()]);
                    col_keys.len() - 1
                })
            }
            None => 0,
        };
        if let Some(m) = members.get_mut(rn) {
            m.push(r32);
        }
        let b = body.entry((rn, cn)).or_insert_with(|| vec![Acc::default(); vi.len()]);
        for (k, (i, agg, _)) in vi.iter().enumerate() {
            let v = row.get(*i).map_or("", String::as_str);
            for acc in [b.get_mut(k), row_tot.get_mut(rn).and_then(|x| x.get_mut(k)), grand.get_mut(k)].into_iter().flatten() {
                acc.add(v, *agg);
            }
            if ci.is_some()
                && let Some(acc) = col_tot.get_mut(cn).and_then(|x| x.get_mut(k))
            {
                acc.add(v, *agg);
            }
        }
    }

    // In order: rows and columns by their values.
    let mut order: Vec<usize> = (0..row_keys.len()).collect();
    order.sort_by(|a, b| key_order(&row_keys[*a], &row_keys[*b]));
    let mut note = None;
    if order.len() > MAX_ROWS {
        note = Some(crate::i18n::fmt("The first {n} rows of the PivotTable are shown.", &[("n", &MAX_ROWS.to_string())]));
        order.truncate(MAX_ROWS);
    }
    let mut corder: Vec<usize> = (0..col_keys.len()).collect();
    corder.sort_by(|a, b| key_order(std::slice::from_ref(&col_keys[*a]), std::slice::from_ref(&col_keys[*b])));
    if corder.len() > MAX_COLS {
        note = Some(crate::i18n::fmt("The first {n} column values of the PivotTable are shown.", &[("n", &MAX_COLS.to_string())]));
        corder.truncate(MAX_COLS);
    }

    let label_cols = ri.len().max(1);
    let mut out = Built { note, ..Built::default() };
    // The header.
    let mut h: Vec<String> = if p.rows.is_empty() { vec![String::new()] } else { p.rows.clone() };
    if ci.is_some() {
        for c in &corder {
            for (_, _, name) in &vi {
                let ck = col_keys.get(*c).cloned().unwrap_or_default();
                h.push(if vi.len() > 1 { format!("{ck}: {name}") } else { ck });
            }
        }
        for (_, _, name) in &vi {
            h.push(if vi.len() > 1 { crate::i18n::fmt("Total {name}", &[("name", name)]) } else { tl!("Grand Total").to_string() });
        }
    } else {
        h.extend(vi.iter().map(|v| v.2.clone()));
    }
    out.cells.push(h);
    let num = |out: &mut Built, r: usize, c: usize, v: Option<f64>, agg: Agg| -> String {
        match v {
            Some(x) => {
                out.numeric.push(((c as u32, r as u32), agg == Agg::Average));
                sheet::show_num(x)
            }
            None => String::new(),
        }
    };
    let values_row = |out: &mut Built, r: usize, line: &mut Vec<String>, at: &dyn Fn(usize) -> Option<Vec<Acc>>, tot: &[Acc]| {
        if ci.is_some() {
            for c in &corder {
                let accs = at(*c);
                for (k, (_, agg, _)) in vi.iter().enumerate() {
                    let v = accs.as_ref().and_then(|a| a.get(k)).and_then(|a| a.result(*agg));
                    let x = num(out, r, line.len(), v, *agg);
                    line.push(x);
                }
            }
        }
        for (k, (_, agg, _)) in vi.iter().enumerate() {
            let v = tot.get(k).and_then(|a| a.result(*agg));
            let x = num(out, r, line.len(), v, *agg);
            line.push(x);
        }
    };
    for rn in &order {
        let r = out.cells.len();
        let key = row_keys.get(*rn).cloned().unwrap_or_default();
        let mut line: Vec<String> = if key.is_empty() { vec![tl!("Total").to_string()] } else { key.clone() };
        line.resize(label_cols, String::new());
        let tot = row_tot.get(*rn).cloned().unwrap_or_default();
        values_row(&mut out, r, &mut line, &|c| body.get(&(*rn, c)).cloned(), &tot);
        out.cells.push(line);
        let first = tot.first().and_then(|a| a.result(vi[0].1)).unwrap_or(0.0);
        let name = if key.is_empty() { tl!("Total").to_string() } else { key.join(" / ") };
        out.groups.push((name, first, members.get(*rn).cloned().unwrap_or_default()));
    }
    let r = out.cells.len();
    out.total_row = r;
    let mut line = vec![tl!("Grand Total").to_string()];
    line.resize(label_cols, String::new());
    values_row(&mut out, r, &mut line, &|c| col_tot.get(c).cloned(), &grand);
    out.cells.push(line);
    out.grand = grand.first().and_then(|a| a.result(vi[0].1));
    Ok(out)
}

/// The cells `p` makes now, its numbers as its sheet shows them: with thousands, an average with
/// two decimals.
pub fn shown(book: &mut Book, p: &Pivot) -> Result<Vec<Vec<String>>, String> {
    let mut built = build(book, p, None)?;
    for ((c, r), avg) in &built.numeric {
        let cell = built.cells.get_mut(*r as usize).and_then(|row| row.get_mut(*c as usize));
        if let Some(cell) = cell
            && let Ok(v) = cell.parse::<f64>()
        {
            *cell = rustgis_engine::map::layout::chart_value_text(v, avg.then_some(2));
        }
    }
    Ok(built.cells)
}

/// Builds the PivotTable of sheet `s` again and writes it there (one change to undo): its header
/// and total in bold, its numbers with thousands. What was left out, if anything.
pub fn refresh(book: &mut Book, s: usize) -> Result<Option<String>, String> {
    let Some(p) = book.sheets.get(s).and_then(|sh| sh.pivot.clone()) else { return Ok(None) };
    let built = build(book, &p, None)?;
    let head = Fmt { bold: true, bg: Some([221, 235, 247]), ..Fmt::default() };
    book.edit_sheet_at(s, |sh| {
        sh.cells.clear();
        sh.fmt.clear();
        sh.filter_row = None;
        sh.filters.clear();
        for (r, row) in built.cells.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    sh.cells.insert((c as u32, r as u32), v.clone());
                }
                if r == 0 || r == built.total_row {
                    sh.fmt.insert((c as u32, r as u32), Fmt { bold: true, bg: head.bg.filter(|_| r == 0), ..Fmt::default() });
                }
            }
        }
        for ((c, r), avg) in &built.numeric {
            let f = sh.fmt.entry((*c, *r)).or_default();
            f.thousands = true;
            if *avg {
                f.dp = Some(2);
            }
        }
    });
    Ok(built.note)
}

/// A new PivotTable of sheet `source` in a sheet of its own after the sheets, shown: its first
/// text column in Rows and the sum of its first number column in Values, as a start.
pub fn insert(book: &mut Book, source: usize) -> Result<usize, String> {
    let Some(src) = book.sheets.get(source).map(|s| s.name.clone()) else { return Err(tl!("No such sheet.").to_string()) };
    if book.sheets.get(source).is_some_and(|s| s.pivot.is_some()) {
        return Err(tl!("A PivotTable reads a sheet of data, not another PivotTable.").to_string());
    }
    let head = header(book, source);
    if head.iter().all(String::is_empty) {
        return Err(tl!("The sheet needs a header row of column names first.").to_string());
    }
    let rows = book.sheets.get(source).map_or(0, |s| s.extent().1).min(1000);
    let numeric = |book: &mut Book, c: u32| {
        let mut any = false;
        for r in 1..rows {
            match book.value_in(source, (c, r)) {
                V::Num(_) => any = true,
                V::Empty => {}
                _ => return false,
            }
        }
        any
    };
    // Rows: the text column that groups the rows best, the one with the fewest values of more
    // than one (a province's name, not a commune's code).
    let mut text: Option<(usize, String)> = None;
    let mut number = None;
    for (c, name) in head.iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        let id_like = ["fid", "id", "objectid"].iter().any(|x| name.eq_ignore_ascii_case(x));
        if numeric(book, c as u32) {
            if number.is_none() && !id_like {
                number = Some(name.clone());
            }
        } else {
            let mut seen = std::collections::HashSet::new();
            for r in 1..rows {
                seen.insert(book.value_in(source, (c as u32, r)).show());
            }
            let n = seen.len();
            if n >= 2 && text.as_ref().is_none_or(|(m, _)| n < *m) {
                text = Some((n, name.clone()));
            }
        }
    }
    // A column with one value only, when no other: still a start.
    if text.is_none() {
        text = head.iter().enumerate().find(|(c, h)| !h.is_empty() && !numeric(book, *c as u32)).map(|(_, h)| (1, h.clone()));
    }
    let text = text.map(|(_, name)| name);
    let mut p = Pivot { source: src, ..Pivot::default() };
    p.rows.extend(text);
    if let Some(n) = number {
        p.values.push((n, Agg::Sum));
    }
    let mut k = 1;
    while book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&format!("PivotTable{k}"))) {
        k += 1;
    }
    let mut sheet = Sheet::named(&format!("PivotTable{k}"));
    sheet.pivot = Some(p);
    sheet.widths.insert(0, 160.0);
    book.edit_sheets(|sheets, active| {
        sheets.push(sheet);
        *active = sheets.len() - 1;
    });
    let at = book.active;
    refresh(book, at).map(|_| at)
}

/// The sheets a PivotTable reads from its source's new name when that sheet is renamed.
pub fn renamed(book: &mut Book, old: &str, new: &str) {
    for sh in &mut book.sheets {
        if let Some(p) = sh.pivot.as_mut()
            && p.source.eq_ignore_ascii_case(old)
        {
            p.source = new.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Book {
        let rows: Vec<Vec<String>> = [
            ["Province", "District", "Pop", "Code"],
            ["Kandal", "A", "100", "010201"],
            ["Kandal", "B", "50", "010202"],
            ["Takeo", "C", "70", "020101"],
            ["Takeo", "C", "", "020102"],
        ]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
        let mut b = Book::default();
        b.edit_sheets(|sheets, _| *sheets = vec![Sheet::from_rows("Data", &rows)]);
        b
    }

    #[test]
    fn pivots_sum_count_and_slice() {
        let mut b = data();
        let at = insert(&mut b, 0).unwrap_or(0);
        assert_eq!(at, 1);
        let p = b.sheets[1].pivot.clone().unwrap_or_default();
        assert_eq!(p.rows, vec!["Province".to_string()]);
        assert_eq!(p.values, vec![("Pop".to_string(), Agg::Sum)], "the code column isn't a number to sum");
        assert_eq!(b.raw((0, 1)), "Kandal");
        assert_eq!(b.raw((1, 1)), "150");
        assert_eq!(b.raw((1, 2)), "70");
        assert_eq!(b.raw((0, 3)), "Grand Total");
        assert_eq!(b.raw((1, 3)), "220");
        // Columns, two values, and a slicer.
        let p = Pivot {
            source: "data".into(),
            rows: vec!["Province".into()],
            cols: "District".into(),
            values: vec![("Pop".into(), Agg::Count), ("Code".into(), Agg::Distinct)],
            slicers: vec![("Province".into(), ["Takeo".to_string()].into_iter().collect())],
        };
        let built = build(&mut b, &p, None).unwrap_or_default();
        assert_eq!(built.cells.len(), 3, "Takeo and the grand total");
        assert_eq!(built.cells[1][0], "Takeo");
        assert_eq!(built.cells[1][1], "1", "one Pop filled in C");
        assert_eq!(built.cells[1][2], "2", "two codes in C");
        assert_eq!(built.groups, vec![("Takeo".to_string(), 1.0, vec![3, 4])]);
        let back = Pivot::from_json(&p.to_json());
        assert_eq!(back.as_ref(), Some(&p));
        // Only the rows kept.
        let keep: HashSet<u32> = [1].into_iter().collect();
        let p = Pivot { source: "Data".into(), rows: vec!["Province".into()], values: vec![("Pop".into(), Agg::Sum)], ..Pivot::default() };
        let built = build(&mut b, &p, Some(&keep)).unwrap_or_default();
        assert_eq!(built.grand, Some(100.0));
        assert!(build(&mut b, &Pivot { source: "Nope".into(), ..Pivot::default() }, None).is_err());
    }
}

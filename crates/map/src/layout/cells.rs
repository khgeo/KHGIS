//! A table or chart of cells on a layout: a PivotTable or a range of the Spreadsheet, kept with
//! the layout as text, so the page draws the same wherever it is opened. The app fills it again
//! from its source as that changes, unless it is frozen.

use super::*;

/// The most rows, columns and characters a cell keeps.
pub const MAX_CELL_ROWS: usize = 500;
pub const MAX_CELL_COLUMNS: usize = 40;
pub const MAX_CELL_CHARS: usize = 200;
/// The text's size in points, unless given.
pub const CELLS_TEXT_PT: f64 = 8.0;
/// The header's and the first series' colour, unless given.
pub const CELLS_ACCENT: Rgba = Rgba::rgb(0x2F, 0x6E, 0xA5);

/// How the cells are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CellsShow {
    #[default]
    Table,
    /// Upright bars.
    Columns,
    /// Bars across.
    Bars,
    Line,
    Pie,
}

impl CellsShow {
    pub const ALL: [CellsShow; 5] = [CellsShow::Table, CellsShow::Columns, CellsShow::Bars, CellsShow::Line, CellsShow::Pie];

    pub fn code(self) -> &'static str {
        match self {
            CellsShow::Table => "table",
            CellsShow::Columns => "columns",
            CellsShow::Bars => "bars",
            CellsShow::Line => "line",
            CellsShow::Pie => "pie",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CellsShow::Table => "Table",
            CellsShow::Columns => "Column Chart",
            CellsShow::Bars => "Bar Chart",
            CellsShow::Line => "Line Chart",
            CellsShow::Pie => "Pie Chart",
        }
    }

    pub fn from_code(s: &str) -> Option<CellsShow> {
        CellsShow::ALL.into_iter().find(|v| v.code().eq_ignore_ascii_case(s.trim()))
    }
}

/// Cells on a page: the header first, each as its text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cells {
    /// Where they come from: `sheet:` and a PivotTable's sheet, or a range such as
    /// `Sheet1!A1:D10`; empty, nowhere.
    pub source: String,
    /// Kept as they are when the source changes.
    pub frozen: bool,
    pub rows: Vec<Vec<String>>,
    /// The rows left out past [`MAX_CELL_ROWS`].
    pub left_out: usize,
    pub show: CellsShow,
    pub title: String,
    pub text_size: f64,
    /// The first row is a header; the last, totals (bold, and in no chart), as the last
    /// `total_columns` columns are.
    pub header: bool,
    pub total: bool,
    pub total_columns: usize,
    /// Every other row tinted.
    pub stripes: bool,
    pub accent: Rgba,
    /// Its text's colour; none, dark grey.
    pub color: Option<Rgba>,
    /// The numbers' decimals; none, as the cells have them.
    pub decimals: Option<u8>,
    /// A chart's values written on it, and its series on top of each other.
    pub values: bool,
    pub stacked: bool,
}

impl Default for Cells {
    fn default() -> Self {
        Cells {
            source: String::new(),
            frozen: false,
            rows: Vec::new(),
            left_out: 0,
            show: CellsShow::Table,
            title: String::new(),
            text_size: CELLS_TEXT_PT,
            header: true,
            total: false,
            total_columns: 0,
            stripes: true,
            accent: CELLS_ACCENT,
            color: None,
            decimals: None,
            values: true,
            stacked: false,
        }
    }
}

/// The number a cell's text says, its thousands' commas aside.
pub fn cell_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if !t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) {
        return None;
    }
    t.replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// What a chart of the cells draws: each name, and each series' name and values by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellSeries {
    pub names: Vec<String>,
    pub series: Vec<(String, Vec<Option<f64>>)>,
}

impl Cells {
    /// Takes `rows` in place of its own, held to what is kept: the totals' row stays last.
    pub fn fill(&mut self, mut rows: Vec<Vec<String>>) {
        self.left_out = 0;
        if rows.len() > MAX_CELL_ROWS {
            self.left_out = rows.len() - MAX_CELL_ROWS;
            let last = if self.total { rows.pop() } else { None };
            rows.truncate(MAX_CELL_ROWS - usize::from(last.is_some()));
            rows.extend(last);
        }
        for row in &mut rows {
            if row.len() > MAX_CELL_COLUMNS {
                // The totals' columns stay last, as the totals' row does.
                let totals = row.split_off(row.len() - self.total_columns.min(MAX_CELL_COLUMNS - 1));
                row.truncate(MAX_CELL_COLUMNS - totals.len());
                row.extend(totals);
            }
            for c in row {
                if let Some((at, _)) = c.char_indices().nth(MAX_CELL_CHARS) {
                    c.truncate(at);
                }
            }
        }
        self.rows = rows;
    }

    /// Brings what a file holds into range; whether anything was cut.
    pub fn clamp(&mut self) -> bool {
        let before = self.rows.iter().map(Vec::len).sum::<usize>();
        let left = self.left_out;
        let rows = std::mem::take(&mut self.rows);
        self.fill(rows);
        let cut = before != self.rows.iter().map(Vec::len).sum::<usize>();
        self.left_out = self.left_out.saturating_add(left).min(10_000_000);
        self.text_size = layout_text_in_range(self.text_size, CELLS_TEXT_PT);
        self.total_columns = self.total_columns.min(MAX_CELL_COLUMNS);
        self.decimals = self.decimals.map(|d| d.min(6));
        cut
    }

    /// A cell as it is written: a number with the decimals asked for.
    pub fn text(&self, cell: &str) -> String {
        match (self.decimals, cell_number(cell)) {
            (Some(d), Some(v)) => chart_value_text(v, Some(d)),
            _ => cell.to_string(),
        }
    }

    /// The rows under the header and over the totals.
    pub fn body(&self) -> &[Vec<String>] {
        let from = usize::from(self.header).min(self.rows.len());
        let to = self.rows.len().saturating_sub(usize::from(self.total)).max(from);
        self.rows.get(from..to).unwrap_or_default()
    }

    /// Whether column `c` holds numbers: each of its cells one or blank, and one at least.
    pub fn numeric(&self, c: usize) -> bool {
        let mut any = false;
        for row in self.body() {
            let t = row.get(c).map_or("", |t| t.trim());
            match cell_number(t) {
                Some(_) => any = true,
                None if t.is_empty() => {}
                None => return false,
            }
        }
        any
    }

    /// The chart the cells make: the columns before the first of numbers name the bars, and each
    /// column of numbers after them is a series. The first column names them, whatever it holds.
    pub fn series(&self) -> CellSeries {
        let body = self.body();
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let columns = if columns > self.total_columns + 1 { columns - self.total_columns } else { columns };
        let first = (1..columns).find(|c| self.numeric(*c)).unwrap_or(columns);
        let names =
            body.iter().map(|r| r.iter().take(first).map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" / ")).collect();
        let series = (first..columns)
            .filter(|c| self.numeric(*c))
            .map(|c| {
                let head = self.rows.first().filter(|_| self.header).and_then(|r| r.get(c)).cloned().unwrap_or_default();
                (head, body.iter().map(|r| r.get(c).and_then(|t| cell_number(t))).collect())
            })
            .collect();
        CellSeries { names, series }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        text.lines().map(|l| l.split('|').map(str::to_string).collect()).collect()
    }

    #[test]
    fn a_pivot_makes_series_without_its_totals() {
        let mut c = Cells { total: true, total_columns: 1, ..Cells::default() };
        c.fill(rows("Province|District|Rice|Maize|Grand Total\nTakeo|Bati|1,200|3|1,203\nTakeo|Tram Kak||5|5\nGrand Total||1,200|8|1,208"));
        let s = c.series();
        assert_eq!(s.names, ["Takeo / Bati", "Takeo / Tram Kak"]);
        assert_eq!(s.series, [("Rice".to_string(), vec![Some(1200.0), None]), ("Maize".to_string(), vec![Some(3.0), Some(5.0)])]);
        c.decimals = Some(1);
        assert_eq!((c.text("1,200"), c.text("Bati")), ("1,200.0".to_string(), "Bati".to_string()));
        assert_eq!((cell_number("-3.5"), cell_number("inf"), cell_number("12 ha")), (Some(-3.5), None, None));
        // Years name the bars though they are numbers.
        let mut y = Cells::default();
        y.fill(rows("Year|Area\n2024|5\n2025|6"));
        assert_eq!(y.series().names, ["2024", "2025"]);
        assert_eq!(y.series().series.len(), 1);
    }

    #[test]
    fn long_cells_are_held_and_the_total_stays() {
        let mut c = Cells { total: true, ..Cells::default() };
        let mut all: Vec<Vec<String>> = (0..900).map(|i| vec![i.to_string(), "ខ".repeat(300)]).collect();
        all.push(vec!["Total".into(), "9".into()]);
        c.fill(all);
        assert_eq!((c.rows.len(), c.left_out), (MAX_CELL_ROWS, 401));
        assert_eq!(c.rows.last().unwrap()[0], "Total");
        assert_eq!(c.rows[3][1].chars().count(), MAX_CELL_CHARS);
        assert!(!c.clamp(), "nothing more to cut");
        assert_eq!(c.left_out, 401);
        let back: Cells = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}

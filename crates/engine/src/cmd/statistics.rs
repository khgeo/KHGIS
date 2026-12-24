//! The Statistics tab's commands: `stats.run` answers a question about the columns of a layer or
//! of a table given as text (a sheet's), with what it found in a sentence, its tables and a chart
//! that shows it; `stats.toLayer` puts what each feature got (its cluster, its hot spot, its
//! residual) in a new layer, coloured by it; `stats.tests` lists them. The definitions are R's
//! (`rustgis_analysis::inference`) and PySAL's (`rustgis_analysis::spatialstats`).

use rustgis_analysis::inference::{self as inf, Correlation, Pair};
use rustgis_analysis::spatialstats::{self as sp, Local, Neighbours};
use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value as V};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::fromtable::{Rows, number};
use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// What a test asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// One column of numbers, or of numbers to explain (`y`).
    Y,
    /// A column of names or codes that makes groups (`by`).
    By,
    /// One of numbers in the order of time (`x`).
    X,
    /// Several columns of numbers (`fields`).
    Fields,
    /// The value a mean is tested against (`mu`).
    Mu,
    /// How many groups (`k`).
    K,
    /// Who are neighbours (`neighbours`).
    Near,
}

/// A test, as the tab lists it.
pub struct Test {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub what: &'static str,
    pub needs: &'static [Need],
}

const fn t(id: &'static str, name: &'static str, group: &'static str, what: &'static str, needs: &'static [Need]) -> Test {
    Test { id, name, group, what, needs }
}

use Need::{By, Fields, K, Mu, Near, X, Y};

/// Every test, by its group.
pub const TESTS: &[Test] = &[
    t("summary", "Summary", "Describe", "Mean, median, spread and shape of columns of numbers", &[Fields]),
    t("normality", "Normality (Shapiro-Wilk)", "Describe", "Whether values follow a normal distribution, which many tests expect", &[Y]),
    t(
        "compare",
        "Compare Groups (picks the test)",
        "Compare",
        "Looks at the data and picks the t-test, ANOVA, Mann-Whitney or Kruskal-Wallis",
        &[Y, By],
    ),
    t("ttest", "t-test: two groups", "Compare", "Whether two groups' means differ (Welch)", &[Y, By]),
    t("onesample", "t-test: against a value", "Compare", "Whether a mean differs from a value you give", &[Y, Mu]),
    t("paired", "Paired: before and after", "Compare", "Whether two columns of the same rows differ (paired t and Wilcoxon)", &[Y, X]),
    t("mannwhitney", "Mann-Whitney", "Compare", "Whether two groups differ, for values that aren't normal", &[Y, By]),
    t("anova", "ANOVA with Tukey", "Compare", "Whether the means of several groups differ, and which", &[Y, By]),
    t("kruskal", "Kruskal-Wallis with Dunn", "Compare", "Whether several groups differ, for values that aren't normal", &[Y, By]),
    t("chisquare", "Chi-square", "Compare", "Whether two columns of categories go together", &[By, X]),
    t(
        "accuracy",
        "Accuracy of a Classification",
        "Compare",
        "How well a map's or a model's classes match the true ones: error matrix, user's and producer's accuracy, areas with their error",
        &[By, X],
    ),
    t("correlation", "Correlation", "Relate", "How columns of numbers rise and fall together (Pearson, Spearman, Kendall)", &[Fields]),
    t("linear", "Linear Regression", "Relate", "How much of a number others explain, and by how much each", &[Y, Fields]),
    t("logistic", "Logistic Regression", "Relate", "What makes a yes or no more likely", &[Y, Fields]),
    t("trend", "Trend over Time (Mann-Kendall)", "Relate", "Whether a value rises or falls with time, and how fast (Sen's slope)", &[Y, X]),
    t("pca", "Principal Components", "Reduce and Group", "Many columns told by a few", &[Fields]),
    t("kmeans", "K-means Clusters", "Reduce and Group", "Rows put in groups of like ones", &[Fields, K]),
    t("moran", "Moran's I", "On the Map", "Whether near places have like values", &[Y, Near]),
    t("lisa", "Local Clusters (LISA)", "On the Map", "Where high values lie together, where low ones do, and the outliers", &[Y, Near]),
    t(
        "hotspots",
        "Hot Spots (Getis-Ord Gi*)",
        "On the Map",
        "Where high or low values gather more than chance would have them",
        &[Y, Near],
    ),
    t("nearest", "Nearest Neighbour", "On the Map", "Whether places are clustered, by chance or evenly spread", &[]),
    t("centre", "Centre and Spread", "On the Map", "The mean centre, standard distance and directional ellipse", &[]),
    t("variogram", "Variogram", "On the Map", "How far away places still resemble each other, before kriging", &[Y]),
];

pub fn commands() -> Vec<C> {
    const PARAMS: &str = r#"{"test": a test's id (stats.tests lists them and what each needs), "layer"?: name|id (default the active one) | "table"?: {"name", "heads": [text], "rows": [[text]]} (a sheet's), "y"?: a column of numbers, "by"?: a column of categories, "x"?: a second column, "fields"?: [columns of numbers], "mu"?: the value a mean is tested against, "k"?: groups, 2 to 12, "neighbours"?: "touching" (areas that share an edge or corner; the default for polygons)|"nearest" (the default for points)|"distance", "nearest"?: how many (default 8), "reach"?: metres, "method"?: "pearson"|"spearman"|"kendall", "areas"?: {class: hectares the map gives it} (accuracy: weights by them and estimates the areas), "area"?: square metres the places could be in (nearest neighbour; default their hull's), "alpha"?: the level found significant (default 0.05), "selected"?: bool (only the selected features)}"#;
    vec![
        C::new("stats.run", "Run Statistics", "Analyze › Statistics", |s, p| Ok(run(s, p)?.answer())).roles(&[]).effects(crate::policy::Effects::NONE).view().params(PARAMS),
        C::new("stats.toLayer", "Statistics to a Layer", "Analyze › Statistics", to_layer).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer)
            .params(PARAMS),
        C::new("stats.tests", "Statistical Tests", "Analyze › Statistics", |_, _| {
            Ok(json!({"tests": TESTS.iter().map(|t| json!({"id": t.id, "name": t.name, "group": t.group, "what": t.what, "needs": t.needs.iter().map(|n| match n {
                Y => "y", By => "by", X => "x", Fields => "fields", Mu => "mu", K => "k", Near => "neighbours",
            }).collect::<Vec<_>>()})).collect::<Vec<_>>()}))
        }).roles(&[]).effects(crate::policy::Effects::NONE).view(),
    ]
}

/// The data a test reads: a table's text or a layer's features.
enum Data<'a> {
    Table(&'a Rows),
    Layer(&'a rustgis_map::Layer, Vec<usize>),
}

impl Data<'_> {
    fn heads(&self) -> Vec<String> {
        match self {
            Data::Table(t) => t.heads.clone(),
            Data::Layer(l, _) => l.dataset.fields.iter().map(|f| f.name.clone()).collect(),
        }
    }

    fn len(&self) -> usize {
        match self {
            Data::Table(t) => t.rows.len(),
            Data::Layer(_, r) => r.len(),
        }
    }

    fn at(&self, name: &str) -> Result<usize, String> {
        self.heads().iter().position(|h| h.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("no column '{name}'"))
    }

    fn numbers(&self, name: &str) -> Result<Vec<Option<f64>>, String> {
        let c = self.at(name)?;
        let out: Vec<Option<f64>> = match self {
            Data::Table(t) => t.rows.iter().map(|r| r.get(c).and_then(|v| number(v.trim_end_matches('%')))).collect(),
            Data::Layer(l, rows) => {
                rows.iter().map(|r| l.dataset.features.value(*r, c)).map(|v| v.as_f64().filter(|n| n.is_finite())).collect()
            }
        };
        if out.iter().all(Option::is_none) { Err(format!("'{name}' has no numbers")) } else { Ok(out) }
    }

    fn texts(&self, name: &str) -> Result<Vec<String>, String> {
        let c = self.at(name)?;
        Ok(match self {
            Data::Table(t) => t.rows.iter().map(|r| r.get(c).map_or(String::new(), |v| v.trim().to_string())).collect(),
            Data::Layer(l, rows) => rows
                .iter()
                .map(|r| l.dataset.features.value(*r, c))
                .map(|v| if v.is_null() { String::new() } else { v.to_string() })
                .collect(),
        })
    }
}

/// A table of what was found.
struct Table {
    title: &'static str,
    heads: Vec<String>,
    rows: Vec<Vec<String>>,
}

/// What each row got, for a layer: a column's name, type and values by the rows read.
type Got = (String, FieldType, Vec<(usize, V)>);

/// What a test found.
#[derive(Default)]
pub(crate) struct Found {
    title: String,
    /// Sentences: templates with what goes in them, so each language says its own.
    say: Vec<(&'static str, Vec<(&'static str, String)>)>,
    tables: Vec<Table>,
    /// `chart.plot`'s parameters.
    chart: Option<Value>,
    used: usize,
    skipped: usize,
    got: Vec<Got>,
    /// The column a layer of it is coloured by.
    color: Option<&'static str>,
    /// Shapes made: the ellipse and the centre.
    shapes: Vec<(String, Geometry)>,
}

impl Found {
    fn say(&mut self, text: &'static str, with: Vec<(&'static str, String)>) {
        self.say.push((text, with));
    }

    /// Something to beware of.
    pub(crate) fn caution(&mut self, text: &'static str) {
        self.say(text, Vec::new());
    }

    fn table(&mut self, title: &'static str, heads: &[&str], rows: Vec<Vec<String>>) {
        self.tables.push(Table { title, heads: heads.iter().map(|h| (*h).to_string()).collect(), rows });
    }

    pub(crate) fn answer(self) -> Value {
        let filled = |t: &str, with: &[(&str, String)]| with.iter().fold(t.to_string(), |t, (k, v)| t.replace(&format!("{{{k}}}"), v));
        json!({
            "title": self.title,
            "finding": self.say.iter().map(|(t, w)| filled(t, w)).collect::<Vec<_>>().join(" "),
            "say": self.say.iter().map(|(t, w)| json!([t, w.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect::<serde_json::Map<_, _>>()])).collect::<Vec<_>>(),
            "tables": self.tables.iter().map(|t| json!({"title": t.title, "heads": t.heads, "rows": t.rows})).collect::<Vec<_>>(),
            "chart": self.chart,
            "used": self.used,
            "skipped": self.skipped,
            "toLayer": !self.got.is_empty() || !self.shapes.is_empty(),
        })
    }
}

/// A number with four figures that say something.
fn fig(v: f64) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let a = v.abs();
    if a >= 1000.0 || v == v.trunc() && a < 1e12 {
        let t = format!("{:.*}", usize::from(v != v.trunc()), a);
        let (whole, rest) = t.split_once('.').map_or((t.as_str(), String::new()), |(w, r)| (w, format!(".{r}")));
        let grouped: String = whole
            .chars()
            .enumerate()
            .flat_map(|(i, c)| (i > 0 && (whole.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c]))
            .collect();
        return format!("{}{grouped}{rest}", if v < 0.0 { "-" } else { "" });
    }
    let places = if a >= 100.0 {
        1
    } else if a >= 10.0 {
        2
    } else if a >= 0.01 {
        3
    } else {
        5
    };
    format!("{v:.places$}")
}

/// A p value as papers write it.
fn p_text(p: f64) -> String {
    if !p.is_finite() {
        "–".into()
    } else if p < 0.001 {
        "< 0.001".into()
    } else {
        format!("{p:.3}")
    }
}

/// `p = 0.012` or `p < 0.001`.
fn p_said(p: f64) -> String {
    if p < 0.001 { "p < 0.001".into() } else { format!("p = {p:.3}") }
}

fn stars(p: f64) -> &'static str {
    match p {
        p if p < 0.001 => "***",
        p if p < 0.01 => "**",
        p if p < 0.05 => "*",
        _ => "",
    }
}

/// The values of `y` in the groups `by` makes, the groups in order, with how many rows are left
/// out for lacking either.
fn grouped(d: &Data, y: &str, by: &str) -> Result<(Vec<String>, Vec<Vec<f64>>, usize), String> {
    let (values, names) = (d.numbers(y)?, d.texts(by)?);
    let mut of: std::collections::BTreeMap<String, Vec<f64>> = std::collections::BTreeMap::new();
    let mut out = 0;
    for (v, n) in values.into_iter().zip(names) {
        match v {
            Some(v) if !n.is_empty() => of.entry(n).or_default().push(v),
            _ => out += 1,
        }
    }
    if of.len() > 60 {
        return Err(format!("'{by}' makes {} groups: pick a column with fewer values", of.len()));
    }
    let (names, groups): (Vec<String>, Vec<Vec<f64>>) = of.into_iter().unzip();
    if groups.len() < 2 {
        return Err(format!("'{by}' makes one group only"));
    }
    Ok((names, groups, out))
}

/// Several columns of numbers, only the rows that have them all, and which those are.
fn columns(d: &Data, names: &[String]) -> Result<(Vec<Vec<f64>>, Vec<usize>), String> {
    let all: Vec<Vec<Option<f64>>> = names.iter().map(|n| d.numbers(n)).collect::<Result<_, _>>()?;
    let rows: Vec<usize> = (0..d.len()).filter(|r| all.iter().all(|c| c.get(*r).is_some_and(Option::is_some))).collect();
    let cols = all.iter().map(|c| rows.iter().filter_map(|r| c.get(*r).copied().flatten()).collect()).collect();
    if rows.len() < 3 { Err("fewer than three rows have a number in every column".into()) } else { Ok((cols, rows)) }
}

fn field(p: &Value, k: &str) -> Result<String, String> {
    ps(p, k).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).ok_or_else(|| format!("{k} is required: a column"))
}

fn fields(p: &Value, least: usize) -> Result<Vec<String>, String> {
    let list: Vec<String> =
        p.get("fields").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    if list.len() < least {
        return Err(if least == 1 { "pick a column of numbers".into() } else { format!("pick {least} columns of numbers or more") });
    }
    if list.len() > 40 { Err("at most 40 columns".into()) } else { Ok(list) }
}

fn run(s: &Session, p: &Value) -> Result<Found, String> {
    let test = ps(p, "test").ok_or("test is required: stats.tests lists them")?;
    let about =
        TESTS.iter().find(|t| t.id.eq_ignore_ascii_case(test)).ok_or_else(|| format!("no test '{test}': stats.tests lists them"))?;
    let table;
    let d = if let Some(t) = p.get("table").filter(|t| !t.is_null()) {
        let text = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string);
        let list = |v: &Value| v.as_array().into_iter().flatten().map(text).collect::<Vec<_>>();
        table = Rows {
            name: ps(t, "name").unwrap_or("Table").to_string(),
            heads: list(&t["heads"]),
            rows: t["rows"].as_array().ok_or("table is {name, heads, rows}")?.iter().map(list).collect(),
        };
        Data::Table(&table)
    } else {
        let l = s.map().layer(s.layer_id(p)?).ok_or("no such layer")?;
        let some = b(p, "selected") == Some(true) && !l.selection.is_empty();
        Data::Layer(l, if some { l.selection.clone() } else { (0..l.dataset.features.len()).collect() })
    };
    if d.len() < 3 {
        return Err("three rows are needed at least".into());
    }
    let alpha = f(p, "alpha").unwrap_or(0.05).clamp(0.0001, 0.5);
    let mut out = match about.id {
        "summary" => summary(&d, &fields(p, 1)?),
        "normality" => normality(&d, &field(p, "y")?, alpha),
        "compare" => compare(&d, p, alpha),
        "ttest" => two_groups(&d, &field(p, "y")?, &field(p, "by")?, alpha, true),
        "mannwhitney" => two_groups(&d, &field(p, "y")?, &field(p, "by")?, alpha, false),
        "onesample" => one_sample(&d, &field(p, "y")?, f(p, "mu").unwrap_or(0.0), alpha),
        "paired" => paired(&d, &field(p, "y")?, &field(p, "x")?, alpha),
        "anova" => many_groups(&d, &field(p, "y")?, &field(p, "by")?, alpha, true),
        "kruskal" => many_groups(&d, &field(p, "y")?, &field(p, "by")?, alpha, false),
        "chisquare" => chi_square(&d, &field(p, "by")?, &field(p, "x")?, alpha),
        "accuracy" => accuracy(&d, &field(p, "by")?, &field(p, "x")?, p),
        "correlation" => correlation(&d, &fields(p, 2)?, ps(p, "method"), alpha),
        "linear" => linear(&d, &field(p, "y")?, &fields(p, 1)?, alpha),
        "logistic" => logistic(&d, &field(p, "y")?, &fields(p, 1)?, alpha),
        "trend" => trend(&d, &field(p, "y")?, &field(p, "x")?, alpha),
        "pca" => pca(&d, &fields(p, 2)?),
        "kmeans" => kmeans(&d, &fields(p, 1)?, f(p, "k").unwrap_or(3.0).clamp(2.0, 12.0) as usize),
        "nearest" | "centre" => places(&d, about.id, p, alpha),
        _ => on_the_map(&d, about.id, &field(p, "y")?, p, alpha),
    }?;
    out.title = about.name.to_string();
    if out.skipped > 0 {
        out.say("{n} rows were left out, without the values it needs.", vec![("n", fig(out.skipped as f64))]);
    }
    Ok(out)
}

fn summary(d: &Data, names: &[String]) -> Result<Found, String> {
    let mut out = Found { used: d.len(), ..Found::default() };
    let mut rows = Vec::new();
    for n in names {
        let v: Vec<f64> = d.numbers(n)?.into_iter().flatten().collect();
        let s = inf::summary(&v).ok_or_else(|| format!("'{n}' has no numbers"))?;
        rows.push(
            [vec![n.clone()], [s.n as f64, s.mean, s.sd, s.min, s.q1, s.median, s.q3, s.max, s.sum, s.skew, s.kurtosis].map(fig).to_vec()]
                .concat(),
        );
        if names.len() <= 3 {
            out.say(
                "{field}: {n} values with a mean of {mean} (95% between {low} and {high}) and a median of {median}.",
                vec![
                    ("field", n.clone()),
                    ("n", fig(s.n as f64)),
                    ("mean", fig(s.mean)),
                    ("low", fig(s.mean - s.ci)),
                    ("high", fig(s.mean + s.ci)),
                    ("median", fig(s.median)),
                ],
            );
            if s.skew.abs() > 1.0 {
                out.say("Its values lean to one side (skew {skew}), so the median says more than the mean.", vec![("skew", fig(s.skew))]);
            }
        }
    }
    out.table("Summary", &["Column", "n", "Mean", "SD", "Min", "Q1", "Median", "Q3", "Max", "Sum", "Skew", "Kurtosis"], rows);
    out.chart = names.first().map(|n| json!({"kind": "histogram", "x": n}));
    Ok(out)
}

fn normality(d: &Data, y: &str, alpha: f64) -> Result<Found, String> {
    let v: Vec<f64> = d.numbers(y)?.into_iter().flatten().collect();
    let (w, p) = inf::shapiro(&v).ok_or("the values don't differ, or there are fewer than three")?;
    let mut out = Found { used: v.len(), skipped: d.len() - v.len(), ..Found::default() };
    let with = vec![("field", y.to_string()), ("p", p_said(p))];
    if p < alpha {
        out.say("{field} is not normally distributed ({p}): prefer Mann-Whitney, Kruskal-Wallis or Spearman.", with);
        if v.len() > 300 {
            out.say("With this many values even a slight departure is found: look at the chart too.", Vec::new());
        }
    } else {
        out.say("Nothing says {field} isn't normally distributed ({p}): the t-test, ANOVA and Pearson suit it.", with);
    }
    let s = inf::summary(&v).ok_or("no numbers")?;
    out.table(
        "Shapiro-Wilk",
        &["n", "W", "p", "Skew", "Kurtosis"],
        vec![vec![fig(v.len() as f64), format!("{w:.4}"), p_text(p), fig(s.skew), fig(s.kurtosis)]],
    );
    out.chart = Some(json!({"kind": "qq", "x": y}));
    Ok(out)
}

/// Picks the test the data calls for, and says why.
fn compare(d: &Data, p: &Value, alpha: f64) -> Result<Found, String> {
    let (y, by) = (field(p, "y")?, field(p, "by")?);
    let (_, groups, _) = grouped(d, &y, &by)?;
    // Large groups' means are near normal whatever the values are.
    let normal = groups.iter().all(|g| g.len() >= 30 || inf::shapiro(g).is_some_and(|s| s.1 >= 0.05));
    let two = groups.len() == 2;
    let mut out = if two { two_groups(d, &y, &by, alpha, normal)? } else { many_groups(d, &y, &by, alpha, normal)? };
    let why = match (two, normal) {
        (true, true) => "Two groups, near enough normal or large: Welch's t-test.",
        (true, false) => "Two groups that aren't normal: the Mann-Whitney test.",
        (false, true) => "Several groups, near enough normal or large: ANOVA.",
        (false, false) => "Several groups that aren't normal: the Kruskal-Wallis test.",
    };
    out.say.insert(0, (why, Vec::new()));
    Ok(out)
}

/// The groups' table, by which both comparisons are read.
fn group_table(out: &mut Found, names: &[String], groups: &[Vec<f64>]) {
    let rows = names
        .iter()
        .zip(groups)
        .filter_map(|(n, g)| inf::summary(g).map(|s| (n, s)))
        .map(|(n, s)| [vec![n.clone()], [s.n as f64, s.mean, s.sd, s.median, s.min, s.max].map(fig).to_vec()].concat())
        .collect();
    out.table("Groups", &["Group", "n", "Mean", "SD", "Median", "Min", "Max"], rows);
}

fn two_groups(d: &Data, y: &str, by: &str, alpha: f64, means: bool) -> Result<Found, String> {
    let (names, groups, skipped) = grouped(d, y, by)?;
    let ([a, b], [an, bn]) = (groups.as_slice(), names.as_slice()) else {
        return Err(format!("'{by}' makes {} groups, and this compares two: use ANOVA or Kruskal-Wallis", names.len()));
    };
    let mut out = Found { used: a.len() + b.len(), skipped, ..Found::default() };
    let few = "each group needs two values that differ";
    if means {
        let t = inf::t_welch(a, b).ok_or(few)?;
        let (more, less) = if t.diff > 0.0 { (an, bn) } else { (bn, an) };
        let with =
            vec![("field", y.to_string()), ("a", more.clone()), ("b", less.clone()), ("diff", fig(t.diff.abs())), ("p", p_said(t.p))];
        out.say(
            if t.p < alpha {
                "The mean {field} of {a} is higher than that of {b} by {diff} ({p})."
            } else {
                "The mean {field} of {a} and {b} do not differ significantly ({p})."
            },
            with,
        );
        if t.p < alpha {
            out.say(size_said(t.d.abs(), [0.2, 0.5, 0.8]), vec![("size", format!("Cohen's d = {:.2}", t.d.abs()))]);
        }
        out.table(
            "Welch's t-test",
            &["Difference", "95% low", "95% high", "t", "df", "p", "Cohen's d"],
            vec![vec![fig(t.diff), fig(t.ci.0), fig(t.ci.1), fig(t.t), fig(t.df), p_text(t.p), fig(t.d)]],
        );
    } else {
        let (u, z, p, share) = inf::mann_whitney(a, b).ok_or(few)?;
        let (more, less, share) = if share >= 0.5 { (an, bn, share) } else { (bn, an, 1.0 - share) };
        let with = vec![
            ("field", y.to_string()),
            ("a", more.clone()),
            ("b", less.clone()),
            ("share", format!("{:.0}%", share * 100.0)),
            ("p", p_said(p)),
        ];
        out.say(
            if p < alpha {
                "{field} is higher in {a} than in {b} ({p}): one of {a} is above one of {b} {share} of the time."
            } else {
                "{field} in {a} and {b} does not differ significantly ({p})."
            },
            with,
        );
        out.table("Mann-Whitney", &["U", "z", "p"], vec![vec![fig(u), fig(z), p_text(p)]]);
    }
    group_table(&mut out, &names, &groups);
    out.chart = Some(json!({"kind": "boxplot", "y": y, "group": by}));
    Ok(out)
}

/// How large an effect is, by the usual bounds.
fn size_said(v: f64, at: [f64; 3]) -> &'static str {
    match v {
        v if v < at[0] => "The difference is very small ({size}).",
        v if v < at[1] => "The difference is small ({size}).",
        v if v < at[2] => "The difference is moderate ({size}).",
        _ => "The difference is large ({size}).",
    }
}

fn one_sample(d: &Data, y: &str, mu: f64, alpha: f64) -> Result<Found, String> {
    let v: Vec<f64> = d.numbers(y)?.into_iter().flatten().collect();
    let t = inf::t_one(&v, mu).ok_or("the values don't differ, or there are too few")?;
    let mut out = Found { used: v.len(), skipped: d.len() - v.len(), ..Found::default() };
    let with = vec![("field", y.to_string()), ("mean", fig(inf::mean(&v))), ("value", fig(mu)), ("p", p_said(t.p))];
    out.say(
        match (t.p < alpha, t.diff > 0.0) {
            (true, true) => "The mean {field}, {mean}, is higher than {value} ({p}).",
            (true, false) => "The mean {field}, {mean}, is lower than {value} ({p}).",
            _ => "The mean {field}, {mean}, does not differ significantly from {value} ({p}).",
        },
        with,
    );
    out.table(
        "One-sample t-test",
        &["n", "Mean", "Against", "95% low", "95% high", "t", "df", "p"],
        vec![vec![fig(v.len() as f64), fig(inf::mean(&v)), fig(mu), fig(mu + t.ci.0), fig(mu + t.ci.1), fig(t.t), fig(t.df), p_text(t.p)]],
    );
    out.chart = Some(json!({"kind": "histogram", "x": y}));
    Ok(out)
}

fn paired(d: &Data, y: &str, x: &str, alpha: f64) -> Result<Found, String> {
    let (cols, rows) = columns(d, &[y.to_string(), x.to_string()])?;
    let [a, b] = cols.as_slice() else { return Err("two columns are needed".into()) };
    let diff: Vec<f64> = a.iter().zip(b).map(|(a, b)| b - a).collect();
    let t = inf::t_one(&diff, 0.0).ok_or("the two columns are the same")?;
    let mut out = Found { used: rows.len(), skipped: d.len() - rows.len(), ..Found::default() };
    let with = vec![("a", y.to_string()), ("b", x.to_string()), ("diff", fig(t.diff.abs())), ("p", p_said(t.p))];
    out.say(
        match (t.p < alpha, t.diff > 0.0) {
            (true, true) => "{b} is higher than {a} by {diff} on average ({p}).",
            (true, false) => "{b} is lower than {a} by {diff} on average ({p}).",
            _ => "{a} and {b} do not differ significantly ({p}).",
        },
        with,
    );
    let mut table = vec![vec!["Paired t".to_string(), fig(t.diff), fig(t.t), fig(t.df), p_text(t.p)]];
    if let Some((w, _, p)) = inf::wilcoxon(&diff) {
        table.push(vec!["Wilcoxon".into(), fig(t.diff), fig(w), String::new(), p_text(p)]);
        if (p < alpha) != (t.p < alpha) {
            out.say("Wilcoxon's test, which doesn't expect normal values, disagrees ({p}).", vec![("p", p_said(p))]);
        }
    }
    out.table("Before and after", &["Test", "Mean difference", "Statistic", "df", "p"], table);
    out.chart = Some(json!({"kind": "scatter", "x": y, "y": x}));
    Ok(out)
}

fn many_groups(d: &Data, y: &str, by: &str, alpha: f64, means: bool) -> Result<Found, String> {
    let (names, groups, skipped) = grouped(d, y, by)?;
    let mut out = Found { used: groups.iter().map(Vec::len).sum(), skipped, ..Found::default() };
    let few = "too few values, or none that differ within a group";
    let (p, pairs): (f64, Vec<Pair>) = if means {
        let a = inf::anova(&groups).ok_or(few)?;
        out.table(
            "ANOVA",
            &["Source", "SS", "df", "MS", "F", "p"],
            vec![
                vec!["Between groups".into(), fig(a.ss.0), fig(a.df.0), fig(a.ss.0 / a.df.0), fig(a.f), p_text(a.p)],
                vec!["Within groups".into(), fig(a.ss.1), fig(a.df.1), fig(a.ss.1 / a.df.1), String::new(), String::new()],
            ],
        );
        let with = vec![("field", y.to_string()), ("by", by.to_string()), ("p", p_said(a.p)), ("share", format!("{:.0}%", a.eta2 * 100.0))];
        out.say(
            if a.p < alpha {
                "{field} differs between the groups of {by} ({p}); they account for {share} of its variation."
            } else {
                "{field} does not differ significantly between the groups of {by} ({p})."
            },
            with,
        );
        if a.levene_p < alpha {
            out.say("The groups do not spread alike (Levene, {p}): check with Kruskal-Wallis.", vec![("p", p_said(a.levene_p))]);
        }
        (a.p, a.pairs)
    } else {
        let (h, df, p, pairs) = inf::kruskal(&groups).ok_or(few)?;
        out.table("Kruskal-Wallis", &["H", "df", "p"], vec![vec![fig(h), fig(df), p_text(p)]]);
        out.say(
            if p < alpha {
                "{field} differs between the groups of {by} ({p})."
            } else {
                "{field} does not differ significantly between the groups of {by} ({p})."
            },
            vec![("field", y.to_string()), ("by", by.to_string()), ("p", p_said(p))],
        );
        (p, pairs)
    };
    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
    if p < alpha && names.len() > 2 {
        let apart: Vec<&Pair> = pairs.iter().filter(|p| p.p < alpha).collect();
        let said: Vec<String> = apart
            .iter()
            .take(4)
            .map(|p| if p.diff > 0.0 { format!("{} > {}", name(p.a), name(p.b)) } else { format!("{} > {}", name(p.b), name(p.a)) })
            .collect();
        if !said.is_empty() {
            let more = if apart.len() > said.len() { format!(" +{}", apart.len() - said.len()) } else { String::new() };
            out.say("Pairs that differ: {pairs}.", vec![("pairs", said.join(", ") + &more)]);
        }
    }
    group_table(&mut out, &names, &groups);
    let mut order = pairs;
    order.sort_by(|a, b| a.p.total_cmp(&b.p));
    let rows = order.iter().take(100).map(|q| vec![name(q.a), name(q.b), fig(q.diff), p_text(q.p), stars(q.p).to_string()]).collect();
    if means {
        out.table("Tukey's comparisons", &["Group", "With", "Difference of means", "p", ""], rows);
    } else {
        out.table("Dunn's comparisons", &["Group", "With", "Difference of mean ranks", "p (Holm)", ""], rows);
    }
    out.chart = Some(json!({"kind": "boxplot", "y": y, "group": by}));
    Ok(out)
}

fn chi_square(d: &Data, a: &str, b: &str, alpha: f64) -> Result<Found, String> {
    let (x, y) = (d.texts(a)?, d.texts(b)?);
    let distinct = |v: &[String]| {
        v.iter().filter(|t| !t.is_empty()).cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>()
    };
    let (rows, cols) = (distinct(&x), distinct(&y));
    if rows.len() > 40 || cols.len() > 40 {
        return Err("a column has more than 40 categories: pick ones with fewer".into());
    }
    let mut counts = vec![vec![0.0; cols.len()]; rows.len()];
    let mut used = 0;
    for (p, q) in x.iter().zip(&y) {
        if let (Some(i), Some(j)) = (rows.iter().position(|r| r == p), cols.iter().position(|c| c == q))
            && let Some(n) = counts.get_mut(i).and_then(|r| r.get_mut(j))
        {
            *n += 1.0;
            used += 1;
        }
    }
    let (stat, df, p, v, expected) = inf::chi_square(&counts).ok_or("each column needs two categories or more")?;
    let mut out = Found { used, skipped: d.len() - used, ..Found::default() };
    out.say(
        if p < alpha { "{a} and {b} go together ({p})." } else { "Nothing says {a} and {b} go together ({p})." },
        vec![("a", a.to_string()), ("b", b.to_string()), ("p", p_said(p))],
    );
    if p < alpha {
        // The cell furthest above what chance gives.
        let most = counts
            .iter()
            .zip(&expected)
            .enumerate()
            .flat_map(|(i, (o, e))| o.iter().zip(e).enumerate().map(move |(j, (o, e))| (i, j, *o, *e, (o - e) / e.sqrt())));
        if let Some((i, j, o, e, _)) = most.max_by(|x, y| x.4.total_cmp(&y.4)) {
            out.say(
                "Most of all {row} with {col}: {seen} rows, where chance would give {chance}.",
                vec![
                    ("row", rows.get(i).cloned().unwrap_or_default()),
                    ("col", cols.get(j).cloned().unwrap_or_default()),
                    ("seen", fig(o)),
                    ("chance", fig(e)),
                ],
            );
        }
        out.say(
            match v {
                v if v < 0.1 => "The link is very weak ({size}).",
                v if v < 0.3 => "The link is weak ({size}).",
                v if v < 0.5 => "The link is moderate ({size}).",
                _ => "The link is strong ({size}).",
            },
            vec![("size", format!("Cramer's V = {v:.2}"))],
        );
    }
    let low = expected.iter().flatten().filter(|e| **e < 5.0).count();
    if low * 5 > rows.len() * cols.len() {
        out.say("Many cells expect fewer than 5 rows, so p is rough: join small categories.", Vec::new());
    }
    out.table("Chi-square", &["Chi-square", "df", "p", "Cramer's V"], vec![vec![fig(stat), fig(df), p_text(p), format!("{v:.3}")]]);
    let heads: Vec<&str> = std::iter::once(a).chain(cols.iter().map(String::as_str)).collect();
    let body = rows.iter().zip(&counts).map(|(r, c)| [vec![r.clone()], c.iter().map(|v| fig(*v)).collect()].concat()).collect();
    out.table("Counts", &heads, body);
    out.chart = Some(json!({"kind": "stackedBar", "x": a, "group": b, "statistic": "count"}));
    Ok(out)
}

/// A map's or a model's classes against the true ones, row by row.
fn accuracy(d: &Data, map: &str, truth: &str, p: &Value) -> Result<Found, String> {
    let (x, y) = (d.texts(map)?, d.texts(truth)?);
    let same = |a: &str, b: &str| {
        a.eq_ignore_ascii_case(b) || a.parse::<f64>().ok().zip(b.parse::<f64>().ok()).is_some_and(|(a, b)| (a - b).abs() < 1e-9)
    };
    let mut classes: Vec<String> = Vec::new();
    for t in x.iter().chain(&y).filter(|t| !t.is_empty()) {
        if !classes.iter().any(|c| same(c, t)) {
            classes.push(t.clone());
        }
        if classes.len() > 40 {
            return Err("a column has more than 40 classes: pick the map's class and the true one".into());
        }
    }
    classes.sort_by(|a, b| match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => a.total_cmp(&b),
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    });
    let at = |t: &String| if t.is_empty() { None } else { classes.iter().position(|c| same(c, t)) };
    let pairs: Vec<(usize, usize)> = x.iter().zip(&y).filter_map(|(a, b)| at(a).zip(at(b))).collect();
    if pairs.is_empty() || classes.len() < 2 {
        return Err("two classes are needed at least, in both columns".into());
    }
    let mut areas = Vec::new();
    if let Some(given) = p.get("areas").and_then(Value::as_object).filter(|a| !a.is_empty()) {
        for (name, v) in given {
            if !classes.iter().any(|c| same(c, name.trim())) {
                return Err(format!("no class '{name}' in the data"));
            }
            v.as_f64().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| format!("the area of {name} is a number of hectares"))?;
        }
        areas =
            classes.iter().map(|c| given.iter().find(|(n, _)| same(c, n.trim())).and_then(|(_, v)| v.as_f64()).unwrap_or(0.0)).collect();
    }
    let mut out = accuracy_found(&rustgis_analysis::rslab::accuracy(&classes, &pairs, &areas));
    out.skipped = d.len() - pairs.len();
    Ok(out)
}

/// An accuracy assessment as a paper gives it: the matrix, each class's user's and producer's
/// accuracy and area with their 95 % intervals, and what they rest on.
pub(crate) fn accuracy_found(a: &rustgis_analysis::rslab::Accuracy) -> Found {
    let k = a.classes.len();
    let row = |i: usize| a.matrix.get(i).map_or(0, |r| r.iter().sum::<usize>());
    let col = |j: usize| a.matrix.iter().filter_map(|r| r.get(j)).sum::<usize>();
    let n: usize = (0..k).map(row).sum();
    let weighted = a.weighted();
    let total: f64 = a.mapped_ha.iter().sum();
    let share = |i: usize| if weighted { a.mapped_ha.get(i).copied().unwrap_or(0.0) / total } else { 0.0 };
    let pc = |v: f64, ci: Option<f64>| match ci {
        Some(ci) => format!("{:.1} ± {:.1}", v * 100.0, ci * 100.0),
        None => format!("{:.1}", v * 100.0),
    };
    let mut out = Found { title: "Accuracy of a Classification".into(), used: n, ..Found::default() };
    let overall = if weighted { a.weighted_overall } else { a.overall };
    out.say(
        match (weighted, a.overall_ci.is_some()) {
            (true, true) => {
                "Overall accuracy is {all}% ± {ci}% (95% confidence) from {n} reference samples, each class weighted by its mapped area (Olofsson et al. 2014)."
            }
            (true, false) => "Overall accuracy is {all}% from {n} reference samples, each class weighted by its mapped area (Olofsson et al. 2014).",
            (false, _) => {
                "Overall accuracy is {all}% ± {ci}% (95% confidence) from {n} reference samples, as those of a simple random sample: the classes' mapped areas aren't given."
            }
        },
        vec![
            ("all", format!("{:.1}", overall * 100.0)),
            ("ci", format!("{:.1}", a.overall_ci.unwrap_or(0.0) * 100.0)),
            ("n", fig(n as f64)),
        ],
    );
    let shown: Vec<usize> = (0..k).filter(|i| row(*i) + col(*i) > 0).collect();
    let producers = if weighted { &a.weighted_producers } else { &a.producers };
    let value = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
    let half = |v: &[Option<f64>], i: usize| v.get(i).copied().flatten();
    // The class most often wrong on the map, and the one most often missed.
    let least = |v: &[f64], of: &dyn Fn(usize) -> usize| {
        shown.iter().copied().filter(|i| of(*i) > 0).min_by(|x, y| value(v, *x).total_cmp(&value(v, *y)))
    };
    if let (Some(u), Some(q)) = (least(&a.users, &row), least(producers, &col))
        && (value(&a.users, u) < 0.999 || value(producers, q) < 0.999)
    {
        out.say(
            "The map is least right where it says {wrong} (user's accuracy {u}%) and misses most of {missed} (producer's accuracy {p}%).",
            vec![
                ("wrong", a.classes.get(u).cloned().unwrap_or_default()),
                ("u", format!("{:.1}", value(&a.users, u) * 100.0)),
                ("missed", a.classes.get(q).cloned().unwrap_or_default()),
                ("p", format!("{:.1}", value(producers, q) * 100.0)),
            ],
        );
    }
    let names = |v: Vec<usize>| v.iter().filter_map(|i| a.classes.get(*i).cloned()).collect::<Vec<_>>().join(", ");
    let few: Vec<usize> = (0..k).filter(|i| (1..30).contains(&row(*i))).collect();
    if !few.is_empty() {
        out.say("Fewer than 30 samples: {classes}. Their intervals are rough.", vec![("classes", names(few))]);
    }
    if (0..k).any(|i| row(i) > 0 && value(&a.users, i) >= 1.0) {
        out.say("Where every sample agrees the interval comes out as 0: that is how it is worked out, not proof of no error.", Vec::new());
    }
    let unseen: Vec<usize> = (0..k).filter(|i| row(*i) == 0 && share(*i) > 0.0).collect();
    if !unseen.is_empty() {
        let part: f64 = unseen.iter().map(|i| share(*i)).sum();
        out.say(
            "No sample lies on {classes}, {part}% of the map: the weighted figures count it as wrong and its area is missing from the estimates.",
            vec![("classes", names(unseen)), ("part", format!("{:.1}", part * 100.0))],
        );
    }
    let mut heads = vec!["Class", "User's accuracy (%)", "Producer's accuracy (%)", "Samples on the map", "Samples in truth"];
    if weighted {
        heads.extend(["Mapped area (ha)", "Estimated area (ha)"]);
    }
    let mut rows: Vec<Vec<String>> = shown
        .iter()
        .map(|&i| {
            let none = || "–".to_string();
            let mut r = vec![
                a.classes.get(i).cloned().unwrap_or_default(),
                if row(i) > 0 { pc(value(&a.users, i), half(&a.users_ci, i)) } else { none() },
                if col(i) > 0 { pc(value(producers, i), half(&a.producers_ci, i)) } else { none() },
                fig(row(i) as f64),
                fig(col(i) as f64),
            ];
            if weighted {
                r.push(fig(value(&a.mapped_ha, i).round()));
                r.push(format!("{} ± {}", fig(value(&a.estimated_ha, i).round()), fig(value(&a.ci95_ha, i).round())));
            }
            r
        })
        .collect();
    let mut last = vec!["Overall".to_string(), pc(overall, a.overall_ci), String::new(), fig(n as f64), fig(n as f64)];
    if weighted {
        last.extend([fig(total.round()), String::new()]);
    }
    rows.push(last);
    out.table("Accuracy with 95% confidence intervals", &heads, rows);
    // Rows are the map's classes and columns the true ones.
    let across: Vec<&str> = std::iter::once("Map \\ Truth")
        .chain(shown.iter().filter_map(|i| a.classes.get(*i).map(String::as_str)))
        .chain(["Total"])
        .collect();
    let mut counts: Vec<Vec<String>> = shown
        .iter()
        .map(|&i| {
            let cells = shown.iter().map(|&j| fig(a.matrix.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0) as f64));
            std::iter::once(a.classes.get(i).cloned().unwrap_or_default()).chain(cells).chain([fig(row(i) as f64)]).collect()
        })
        .collect();
    counts.push(std::iter::once("Total".to_string()).chain(shown.iter().map(|&j| fig(col(j) as f64))).chain([fig(n as f64)]).collect());
    out.table("Error matrix (samples)", &across, counts);
    if weighted {
        let mut parts: Vec<Vec<String>> = shown
            .iter()
            .map(|&i| {
                let cells = shown.iter().map(|&j| {
                    let c = a.matrix.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0) as f64;
                    format!("{:.4}", if row(i) > 0 { share(i) * c / row(i) as f64 } else { 0.0 })
                });
                std::iter::once(a.classes.get(i).cloned().unwrap_or_default()).chain(cells).chain([format!("{:.4}", share(i))]).collect()
            })
            .collect();
        let down = |j: usize| -> f64 { value(&a.estimated_ha, j) / total };
        parts.push(
            std::iter::once("Total".to_string())
                .chain(shown.iter().map(|&j| format!("{:.4}", down(j))))
                .chain([format!("{:.4}", shown.iter().map(|&j| down(j)).sum::<f64>())])
                .collect(),
        );
        out.table("Error matrix (share of the area)", &across, parts);
    }
    out.table(
        "Other figures",
        &["Kappa", "Overall accuracy of the samples (%)", "Samples"],
        vec![vec![format!("{:.3}", a.kappa), format!("{:.1}", a.overall * 100.0), fig(n as f64)]],
    );
    let class = |i: usize| a.classes.get(i).cloned().unwrap_or_default();
    let cells: Vec<Value> = shown
        .iter()
        .flat_map(|&i| shown.iter().map(move |&j| (i, j)))
        .map(|(i, j)| json!([class(i), class(j), a.matrix.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0).to_string()]))
        .collect();
    out.chart = Some(json!({
        "kind": "heatmap", "title": "Error matrix (samples)", "x": "Truth", "y": "Map", "value": "Samples", "statistic": "sum",
        "table": {"name": "Error matrix", "heads": ["Map", "Truth", "Samples"], "rows": cells},
    }));
    out
}

fn correlation(d: &Data, names: &[String], how: Option<&str>, alpha: f64) -> Result<Found, String> {
    let how = match how.unwrap_or("pearson") {
        "pearson" => Correlation::Pearson,
        "spearman" => Correlation::Spearman,
        "kendall" => Correlation::Kendall,
        other => return Err(format!("no method '{other}': pearson, spearman or kendall")),
    };
    let all: Vec<Vec<Option<f64>>> = names.iter().map(|n| d.numbers(n)).collect::<Result<_, _>>()?;
    let mut out = Found { used: d.len(), ..Found::default() };
    let mut pairs = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate().skip(i + 1) {
            let (x, y): (Vec<f64>, Vec<f64>) = a.iter().zip(b).filter_map(|(a, b)| a.zip(*b)).unzip();
            if let Some((r, p)) = inf::correlation(&x, &y, how) {
                pairs.push((i, j, r, p, x.len()));
            }
        }
    }
    if pairs.is_empty() {
        return Err("no two columns have three rows of numbers that differ".into());
    }
    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
    pairs.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    for (i, j, r, p, _) in pairs.iter().take(3) {
        let with = vec![("a", name(*i)), ("b", name(*j)), ("r", format!("r = {r:.2}")), ("p", p_said(*p))];
        out.say(
            match (*p < alpha, r.abs(), *r > 0.0) {
                (false, ..) => "{a} and {b} show no significant link ({r}, {p}).",
                (_, s, true) if s >= 0.7 => "{a} and {b} rise together strongly ({r}, {p}).",
                (_, s, true) if s >= 0.4 => "{a} and {b} rise together moderately ({r}, {p}).",
                (_, _, true) => "{a} and {b} rise together weakly ({r}, {p}).",
                (_, s, false) if s >= 0.7 => "When {a} rises, {b} falls, strongly ({r}, {p}).",
                (_, s, false) if s >= 0.4 => "When {a} rises, {b} falls, moderately ({r}, {p}).",
                _ => "When {a} rises, {b} falls, weakly ({r}, {p}).",
            },
            with,
        );
    }
    let rows = pairs
        .iter()
        .map(|(i, j, r, p, n)| vec![name(*i), name(*j), format!("{r:.3}"), p_text(*p), stars(*p).to_string(), fig(*n as f64)])
        .collect();
    out.table("Correlations", &["Column", "With", "r", "p", "", "n"], rows);
    out.chart = Some(match names {
        [a, b] => json!({"kind": "scatter", "x": a, "y": b}),
        _ => json!({"kind": "correlogram", "fields": names}),
    });
    Ok(out)
}

fn linear(d: &Data, y: &str, names: &[String], alpha: f64) -> Result<Found, String> {
    let names: Vec<String> = names.iter().filter(|n| *n != y).cloned().collect();
    let all: Vec<String> = std::iter::once(y.to_string()).chain(names.iter().cloned()).collect();
    let (cols, rows) = columns(d, &all)?;
    let (v, x) = cols.split_first().ok_or("no columns")?;
    let m = inf::linear(v, x).ok_or("no regression: too few rows, a column that doesn't change, or two that say the same")?;
    let mut out = Found { used: rows.len(), skipped: d.len() - rows.len(), ..Found::default() };
    let share = format!("{:.0}%", m.r2 * 100.0);
    out.say(
        if m.p < alpha {
            "These columns explain {share} of the variation of {field} ({p})."
        } else {
            "These columns do not explain {field} significantly ({p}, {share} of its variation)."
        },
        vec![("share", share), ("field", y.to_string()), ("p", p_said(m.p))],
    );
    for (n, c) in names.iter().zip(m.coefficients.iter().skip(1)).filter(|(_, c)| c.p < alpha).take(5) {
        out.say(
            if c.value > 0.0 {
                "One more of {x} goes with {b} more {field} ({p})."
            } else {
                "One more of {x} goes with {b} less {field} ({p})."
            },
            vec![("x", n.clone()), ("b", fig(c.value.abs())), ("field", y.to_string()), ("p", p_said(c.p))],
        );
    }
    if let Some((n, _)) = names.iter().zip(&m.vif).find(|(_, v)| **v > 10.0) {
        out.say("{x} says much the same as the other columns: leave one out to read the coefficients.", vec![("x", n.clone())]);
    }
    let table = std::iter::once("(Intercept)".to_string())
        .chain(names.iter().cloned())
        .zip(&m.coefficients)
        .enumerate()
        .map(|(i, (n, c))| {
            let vif = i.checked_sub(1).and_then(|k| m.vif.get(k)).map_or(String::new(), |v| fig(*v));
            vec![n, fig(c.value), fig(c.se), fig(c.t), p_text(c.p), stars(c.p).to_string(), vif]
        })
        .collect();
    out.table("Coefficients", &["Term", "Estimate", "Std. error", "t", "p", "", "VIF"], table);
    out.table(
        "Model",
        &["n", "R²", "Adjusted R²", "F", "p", "Residual error"],
        vec![vec![fig(rows.len() as f64), format!("{:.3}", m.r2), format!("{:.3}", m.adjusted), fig(m.f), p_text(m.p), fig(m.se)]],
    );
    out.got = vec![
        ("predicted".into(), FieldType::Double, rows.iter().zip(&m.fitted).map(|(r, f)| (*r, V::Float(*f))).collect()),
        ("residual".into(), FieldType::Double, rows.iter().zip(v.iter().zip(&m.fitted)).map(|(r, (y, f))| (*r, V::Float(y - f))).collect()),
    ];
    out.color = Some("residual");
    out.chart = names.first().map(|n| json!({"kind": "scatter", "x": n, "y": y}));
    Ok(out)
}

fn logistic(d: &Data, y: &str, names: &[String], alpha: f64) -> Result<Found, String> {
    let names: Vec<String> = names.iter().filter(|n| *n != y).cloned().collect();
    let (cols, rows) = columns(d, &names)?;
    let said = d.texts(y)?;
    let of: Vec<&str> = rows.iter().map(|r| said.get(*r).map_or("", String::as_str)).collect();
    let kinds: std::collections::BTreeSet<&str> = of.iter().copied().filter(|t| !t.is_empty()).collect();
    let kinds: Vec<&str> = kinds.into_iter().collect();
    let [a, b] = kinds.as_slice() else { return Err(format!("'{y}' must have two values, such as yes and no: it has {}", kinds.len())) };
    // The one that says yes.
    let no = |t: &str| matches!(t.to_lowercase().as_str(), "no" | "0" | "false" | "ទេ" | "absent");
    let yes = if no(b) { *a } else { *b };
    let keep: Vec<usize> = (0..of.len()).filter(|i| !of[*i].is_empty()).collect();
    let v: Vec<bool> = keep.iter().map(|i| of[*i] == yes).collect();
    let x: Vec<Vec<f64>> = cols.iter().map(|c| keep.iter().filter_map(|i| c.get(*i).copied()).collect()).collect();
    let m = inf::logistic(&v, &x)
        .ok_or("no regression: too few rows, a column that doesn't change, or columns that tell the two apart completely")?;
    let mut out = Found { used: v.len(), skipped: d.len() - v.len(), ..Found::default() };
    out.say(
        if m.p < alpha {
            "These columns tell {yes} from {no} better than chance ({p}): right for {share} of the rows."
        } else {
            "These columns do not tell {yes} from {no} significantly ({p})."
        },
        vec![
            ("yes", yes.to_string()),
            ("no", if yes == *a { *b } else { *a }.to_string()),
            ("p", p_said(m.p)),
            ("share", format!("{:.0}%", m.accuracy * 100.0)),
        ],
    );
    for (n, c) in names.iter().zip(m.coefficients.iter().skip(1)).filter(|(_, c)| c.p < alpha).take(5) {
        out.say(
            "One more of {x} multiplies the odds of {yes} by {odds} ({p}).",
            vec![("x", n.clone()), ("yes", yes.to_string()), ("odds", fig(c.value.exp())), ("p", p_said(c.p))],
        );
    }
    let table = std::iter::once("(Intercept)".to_string())
        .chain(names.iter().cloned())
        .zip(&m.coefficients)
        .map(|(n, c)| vec![n, fig(c.value), fig(c.se), fig(c.t), p_text(c.p), stars(c.p).to_string(), fig(c.value.exp())])
        .collect();
    out.table("Coefficients", &["Term", "Estimate", "Std. error", "z", "p", "", "Odds ratio"], table);
    out.table(
        "Model",
        &["n", "McFadden's R²", "Chi-square", "p", "Right"],
        vec![vec![fig(v.len() as f64), format!("{:.3}", m.r2), fig(m.chi2), p_text(m.p), format!("{:.0}%", m.accuracy * 100.0)]],
    );
    out.got = vec![(
        "probability".into(),
        FieldType::Double,
        keep.iter().zip(&m.fitted).filter_map(|(i, f)| Some((*rows.get(*i)?, V::Float(*f)))).collect(),
    )];
    out.color = Some("probability");
    out.chart = names.first().map(|n| json!({"kind": "boxplot", "y": n, "group": y}));
    Ok(out)
}

/// A time as a number: a year, or a date's year and part of it.
fn time_of(t: &str) -> Option<f64> {
    let parts: Vec<f64> = t.split(['-', '/', 'T', ' ']).take(3).map_while(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [y, m, rest @ ..] if *y > 999.0 && (1.0..=12.0).contains(m) => {
            Some(y + (m - 1.0) / 12.0 + rest.first().map_or(0.0, |d| (d - 1.0) / 365.25))
        }
        _ => number(t),
    }
}

fn trend(d: &Data, y: &str, x: &str, alpha: f64) -> Result<Found, String> {
    let (v, times) = (d.numbers(y)?, d.texts(x)?);
    // One value to a time: their mean.
    let mut by: Vec<(f64, f64, f64)> = Vec::new();
    let mut used = 0;
    for (v, t) in v.iter().zip(&times) {
        if let Some((v, t)) = v.zip(time_of(t)) {
            used += 1;
            match by.iter_mut().find(|b| b.0 == t) {
                Some(b) => (b.1, b.2) = (b.1 + v, b.2 + 1.0),
                None => by.push((t, v, 1.0)),
            }
        }
    }
    by.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (t, v): (Vec<f64>, Vec<f64>) = by.iter().map(|b| (b.0, b.1 / b.2)).unzip();
    if t.len() < 4 {
        return Err(format!("'{x}' has {} times: a trend needs four or more", t.len()));
    }
    let r = rustgis_analysis::trend::trend(&t, &v, rustgis_analysis::trend::Test::Original, alpha).ok_or("no trend can be worked out")?;
    let mut out = Found { used, skipped: d.len() - used, ..Found::default() };
    let with = vec![("field", y.to_string()), ("slope", fig(r.slope.abs())), ("x", x.to_string()), ("p", p_said(r.p))];
    out.say(
        match (r.p < alpha, r.slope > 0.0) {
            (true, true) => "{field} rises by {slope} for each 1 of {x} ({p}).",
            (true, false) => "{field} falls by {slope} for each 1 of {x} ({p}).",
            _ => "{field} shows no significant trend ({p}).",
        },
        with,
    );
    if used > t.len() {
        out.say("Rows of the same time were averaged: {n} times.", vec![("n", fig(t.len() as f64))]);
    }
    let first = (v.first().copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0));
    out.table(
        "Mann-Kendall",
        &["Times", "Sen's slope", "z", "p", "First", "Last", "Change"],
        vec![vec![
            fig(t.len() as f64),
            fig(r.slope),
            fig(r.z),
            p_text(r.p),
            fig(first.0),
            fig(first.1),
            if first.0 == 0.0 { String::new() } else { format!("{:+.1}%", (first.1 / first.0 - 1.0) * 100.0) },
        ]],
    );
    out.chart = Some(json!({"kind": "line", "x": x, "y": y, "statistic": "mean"}));
    Ok(out)
}

fn pca(d: &Data, names: &[String]) -> Result<Found, String> {
    let (cols, rows) = columns(d, names)?;
    let m = inf::components(&cols).ok_or("each column must have values that differ")?;
    let total: f64 = m.variance.iter().sum();
    let mut out = Found { used: rows.len(), skipped: d.len() - rows.len(), ..Found::default() };
    let share = |k: usize| m.variance.iter().take(k).sum::<f64>() / total;
    out.say(
        "The first two components hold {share} of what the {n} columns say.",
        vec![("share", format!("{:.0}%", share(2) * 100.0)), ("n", fig(names.len() as f64))],
    );
    for (k, load) in m.loadings.iter().enumerate().take(2) {
        let mut order: Vec<(&String, f64)> = names.iter().zip(load.iter().copied()).collect();
        order.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let said: Vec<String> = order.iter().take(3).map(|(n, v)| format!("{}{n}", if *v < 0.0 { "−" } else { "+" })).collect();
        out.say("Component {k} is mostly {names}.", vec![("k", (k + 1).to_string()), ("names", said.join(", "))]);
    }
    let shown = m.variance.len().min(6);
    out.table(
        "Components",
        &["Component", "Variance", "Share", "Together"],
        (0..shown)
            .map(|k| {
                vec![
                    format!("PC{}", k + 1),
                    fig(m.variance[k]),
                    format!("{:.1}%", m.variance[k] / total * 100.0),
                    format!("{:.1}%", share(k + 1) * 100.0),
                ]
            })
            .collect(),
    );
    let heads: Vec<String> = std::iter::once("Column".to_string()).chain((0..shown).map(|k| format!("PC{}", k + 1))).collect();
    out.table(
        "Loadings",
        &heads.iter().map(String::as_str).collect::<Vec<_>>(),
        names
            .iter()
            .enumerate()
            .map(|(i, n)| [vec![n.clone()], (0..shown).map(|k| format!("{:.3}", m.loadings[k][i])).collect()].concat())
            .collect(),
    );
    out.got = m
        .scores
        .iter()
        .take(3)
        .enumerate()
        .map(|(k, s)| (format!("PC{}", k + 1), FieldType::Double, rows.iter().zip(s).map(|(r, v)| (*r, V::Float(*v))).collect()))
        .collect();
    out.color = Some("PC1");
    out.chart = Some(json!({"kind": "correlogram", "fields": names}));
    Ok(out)
}

fn kmeans(d: &Data, names: &[String], k: usize) -> Result<Found, String> {
    let (cols, rows) = columns(d, names)?;
    if rows.len() > 50_000 {
        return Err("at most 50,000 rows".into());
    }
    let m = inf::k_means(&cols, k).ok_or("too few rows for that many groups, or a column that doesn't change")?;
    let mut out = Found { used: rows.len(), skipped: d.len() - rows.len(), ..Found::default() };
    out.say(
        "{k} groups account for {share} of how the rows differ.",
        vec![("k", fig(m.sizes.len() as f64)), ("share", format!("{:.0}%", m.explained * 100.0))],
    );
    let all: Vec<f64> = cols.iter().map(|c| inf::mean(c)).collect();
    let sd: Vec<f64> = cols.iter().map(|c| inf::variance(c).sqrt()).collect();
    for (g, c) in m.centers.iter().enumerate().take(6) {
        // The columns it stands out by.
        let mut off: Vec<(usize, f64)> = c.iter().enumerate().map(|(i, v)| (i, (v - all[i]) / sd[i])).collect();
        off.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let said: Vec<String> = off.iter().take(2).map(|(i, z)| format!("{} {}", names[*i], if *z > 0.0 { "↑" } else { "↓" })).collect();
        out.say(
            "Group {g} ({n} rows): {names}.",
            vec![("g", (g + 1).to_string()), ("n", fig(m.sizes[g] as f64)), ("names", said.join(", "))],
        );
    }
    let heads: Vec<&str> = ["Group", "Rows"].into_iter().chain(names.iter().map(String::as_str)).collect();
    out.table(
        "Groups' means",
        &heads,
        m.centers
            .iter()
            .enumerate()
            .map(|(g, c)| [vec![(g + 1).to_string(), fig(m.sizes[g] as f64)], c.iter().map(|v| fig(*v)).collect()].concat())
            .collect(),
    );
    out.got = vec![(
        "cluster".into(),
        FieldType::Text,
        rows.iter().zip(&m.group).map(|(r, g)| (*r, V::Text(format!("Group {}", g + 1)))).collect(),
    )];
    out.color = Some("cluster");
    out.chart = match names {
        [a, b, ..] => Some(json!({"kind": "scatter", "x": a, "y": b})),
        [a] => Some(json!({"kind": "histogram", "x": a})),
        _ => None,
    };
    Ok(out)
}

/// Features' places in metres on a plane about their middle (points, or areas' centres), and
/// their corners.
struct Placed {
    at: Vec<Coord>,
    corners: Vec<Vec<Coord>>,
    /// The rows they are of.
    rows: Vec<usize>,
    /// Back to longitude and latitude: the middle, and metres to a degree.
    middle: (f64, f64),
    scale: (f64, f64),
}

fn placed(d: &Data) -> Result<Placed, String> {
    let Data::Layer(l, rows) = d else {
        return Err("this needs places: put the sheet on the map first (To Map), then use the layer".into());
    };
    let mut found: Vec<(usize, Vec<Coord>, Coord)> = Vec::new();
    for (k, r) in rows.iter().enumerate() {
        let Some(g) = l.lonlat_cache().get(*r).and_then(Option::as_ref).or(l.dataset.features.geometry(*r)) else { continue };
        let mut corners = Vec::new();
        g.for_each_coord(|c| corners.push(c));
        let centre = match g {
            Geometry::Polygon(ps) => ring_centre(ps.iter().filter_map(|p| p.first())),
            _ => None,
        };
        let centre = centre.or_else(|| {
            let n = corners.len() as f64;
            (n > 0.0).then(|| Coord::new(corners.iter().map(|c| c.x).sum::<f64>() / n, corners.iter().map(|c| c.y).sum::<f64>() / n))
        });
        if let Some(c) = centre.filter(|c| c.x.is_finite() && c.y.is_finite()) {
            found.push((k, corners, c));
        }
    }
    if found.len() < 5 {
        return Err("five features with a place are needed at least".into());
    }
    let n = found.len() as f64;
    let middle = (found.iter().map(|f| f.2.x).sum::<f64>() / n, found.iter().map(|f| f.2.y).sum::<f64>() / n);
    let lat = middle.1.to_radians();
    // On the WGS 84 ellipsoid, at that latitude.
    let scale = (
        111_412.84 * lat.cos() - 93.5 * (3.0 * lat).cos() + 0.118 * (5.0 * lat).cos(),
        111_132.954 - 559.822 * (2.0 * lat).cos() + 1.175 * (4.0 * lat).cos(),
    );
    let to = |c: &Coord| Coord::new((c.x - middle.0) * scale.0, (c.y - middle.1) * scale.1);
    Ok(Placed {
        at: found.iter().map(|f| to(&f.2)).collect(),
        corners: found.iter().map(|f| f.1.iter().map(to).collect()).collect(),
        rows: found.into_iter().map(|f| f.0).collect(),
        middle,
        scale,
    })
}

/// The centre of the area within rings.
fn ring_centre<'a>(rings: impl Iterator<Item = &'a Vec<Coord>>) -> Option<Coord> {
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    for r in rings {
        let o = r.first()?;
        let (mut ra, mut rx, mut ry) = (0.0, 0.0, 0.0);
        for w in r.windows(2) {
            let [p, q] = w else { continue };
            let (p, q) = ((p.x - o.x, p.y - o.y), (q.x - o.x, q.y - o.y));
            let c = p.0 * q.1 - q.0 * p.1;
            ra += c;
            rx += (p.0 + q.0) * c;
            ry += (p.1 + q.1) * c;
        }
        let sign = if ra < 0.0 { -1.0 } else { 1.0 };
        a += ra * sign;
        x += (rx / 3.0 + o.x * ra) * sign;
        y += (ry / 3.0 + o.y * ra) * sign;
    }
    (a > 0.0).then(|| Coord::new(x / a, y / a))
}

/// Who are neighbours, as `p` asks, and how that is said.
fn neighbours(d: &Data, at: &Placed, p: &Value) -> Result<(Neighbours, String), String> {
    let areas = matches!(d, Data::Layer(l, _) if l.geometry_type() == GeometryType::Polygon);
    let k = f(p, "nearest").unwrap_or(8.0).clamp(1.0, 50.0) as usize;
    match ps(p, "neighbours").unwrap_or(if areas { "touching" } else { "nearest" }) {
        "touching" if areas => {
            let mut n = sp::touching(&at.corners, 2.0);
            // An island, or areas whose edges don't meet, has its nearest three.
            if n.iter().any(Vec::is_empty) {
                let near = sp::nearest(&at.at, 3);
                n.iter_mut().zip(near).filter(|(n, _)| n.is_empty()).for_each(|(n, k)| *n = k);
            }
            Ok((n, "areas that touch".into()))
        }
        "touching" | "nearest" => Ok((sp::nearest(&at.at, k.min(at.at.len() - 1)), format!("the {k} nearest"))),
        "distance" => {
            let reach = f(p, "reach").filter(|r| *r > 0.0).ok_or("reach is a distance in metres")?;
            let n = sp::within(&at.at, reach);
            if n.iter().map(Vec::len).sum::<usize>() > 20_000_000 {
                return Err("too many are within that distance: give a shorter one".into());
            }
            if n.iter().filter(|n| !n.is_empty()).count() < 3 {
                return Err("hardly any places are within that distance of each other: give a longer one".into());
            }
            Ok((n, format!("within {} m", fig(reach))))
        }
        other => Err(format!("neighbours is touching, nearest or distance, not '{other}'")),
    }
}

fn on_the_map(d: &Data, test: &str, y: &str, p: &Value, alpha: f64) -> Result<Found, String> {
    let at = placed(d)?;
    let v = d.numbers(y)?;
    // Those with a place and a number.
    let keep: Vec<usize> = (0..at.rows.len()).filter(|i| v.get(at.rows[*i]).copied().flatten().is_some()).collect();
    let values: Vec<f64> = keep.iter().filter_map(|i| v.get(at.rows[*i]).copied().flatten()).collect();
    let at = Placed {
        at: keep.iter().map(|i| at.at[*i]).collect(),
        corners: keep.iter().map(|i| at.corners[*i].clone()).collect(),
        rows: keep.iter().map(|i| at.rows[*i]).collect(),
        ..at
    };
    let n = values.len();
    if n < 8 {
        return Err("eight places with a number are needed at least".into());
    }
    let mut out = Found { used: n, skipped: d.len() - n, ..Found::default() };
    let same = "the values don't differ, or no places are neighbours";
    if test == "variogram" {
        let g = sp::variogram(&at.at, &values).ok_or("too few places, or values that don't differ")?;
        let share = if g.sill > 0.0 { 1.0 - g.nugget / g.sill } else { 0.0 };
        out.say("Places resemble each other up to about {range} apart.", vec![("range", metres(g.range))]);
        out.say(
            match share {
                s if s > 0.75 => "Nearness explains most of the differences ({share}): kriging suits these values.",
                s if s > 0.25 => "Nearness explains part of the differences ({share}): kriging is usable, with care.",
                _ => "Nearness explains little of the differences ({share}): kriging would mostly give the mean.",
            },
            vec![("share", format!("{:.0}%", share * 100.0))],
        );
        out.table(
            "Model",
            &["Model", "Nugget", "Sill", "Range (m)"],
            vec![vec![g.model.label().into(), fig(g.nugget), fig(g.sill), fig(g.range)]],
        );
        let rows: Vec<Vec<String>> = g
            .lags
            .iter()
            .map(|l| vec![fig(l.0), fig(l.1), fig(g.nugget + (g.sill - g.nugget) * g.model.shape(l.0, g.range)), fig(l.2 as f64)])
            .collect();
        // Drawn from its own table: the lags, and the model through them.
        let points: Vec<Vec<String>> = g.lags.iter().map(|l| vec![format!("{:.4}", l.0), format!("{}", l.1), "Lags".to_string()]).collect();
        let far = g.lags.last().map_or(1.0, |l| l.0);
        let line = (0..=60).map(|i| far * f64::from(i) / 60.0).map(|h| {
            vec![format!("{h:.4}"), format!("{}", g.nugget + (g.sill - g.nugget) * g.model.shape(h, g.range)), "Model".to_string()]
        });
        out.chart = Some(json!({"kind": "scatter", "x": "Distance (m)", "y": "Semivariance", "group": "Of",
            "table": {"name": "Variogram", "heads": ["Distance (m)", "Semivariance", "Of"], "rows": points.into_iter().chain(line).collect::<Vec<_>>()}}));
        out.table("Lags", &["Distance (m)", "Semivariance", "Model", "Pairs"], rows);
        return Ok(out);
    }
    let (near, who) = neighbours(d, &at, p)?;
    out.chart = Some(json!({"kind": "histogram", "x": y}));
    match test {
        "moran" => {
            let m = sp::moran(&values, &near).ok_or(same)?;
            let with = vec![("field", y.to_string()), ("i", format!("I = {:.3}", m.i)), ("p", p_said(m.p))];
            out.say(
                match (m.p < alpha, m.z > 0.0) {
                    (true, true) => "Near places have like values of {field}: they are clustered ({i}, {p}).",
                    (true, false) => "Near places have unlike values of {field}: they alternate ({i}, {p}).",
                    _ => "{field} is spread as chance would have it ({i}, {p}).",
                },
                with,
            );
            if m.p < alpha && m.z > 0.0 {
                out.say("Run Local Clusters or Hot Spots to see where.", Vec::new());
            }
            out.table(
                "Moran's I",
                &["I", "Expected", "z", "p", "Neighbours", "n"],
                vec![vec![format!("{:.4}", m.i), format!("{:.4}", m.expected), fig(m.z), p_text(m.p), who, fig(n as f64)]],
            );
        }
        "lisa" => {
            let l = sp::local_moran(&values, &near, alpha).ok_or(same)?;
            let count = |k: Local| l.iter().filter(|x| x.2 == k).count() as f64;
            out.say(
                "{high} places are high among high ones, {low} are low among low ones, and {odd} differ from those around them.",
                vec![
                    ("high", fig(count(Local::HighHigh))),
                    ("low", fig(count(Local::LowLow))),
                    ("odd", fig(count(Local::HighLow) + count(Local::LowHigh))),
                ],
            );
            let kinds = [Local::HighHigh, Local::LowLow, Local::HighLow, Local::LowHigh, Local::NotSignificant];
            out.table("Local clusters", &["Kind", "Places"], kinds.map(|k| vec![k.label().to_string(), fig(count(k))]).to_vec());
            let column = |g: &dyn Fn(&(f64, f64, Local)) -> V| at.rows.iter().zip(&l).map(|(r, x)| (*r, g(x))).collect::<Vec<_>>();
            out.got = vec![
                ("cluster".into(), FieldType::Text, column(&|x| V::Text(x.2.label().into()))),
                ("local_I".into(), FieldType::Double, column(&|x| V::Float(x.0))),
                ("p_value".into(), FieldType::Double, column(&|x| V::Float(x.1))),
            ];
            out.color = Some("cluster");
        }
        _ => {
            let g = sp::hot_spots(&values, &near).ok_or(same)?;
            let bin = |z: f64| match z {
                z if z >= 2.576 => "Hot spot 99%",
                z if z >= 1.96 => "Hot spot 95%",
                z if z >= 1.645 => "Hot spot 90%",
                z if z <= -2.576 => "Cold spot 99%",
                z if z <= -1.96 => "Cold spot 95%",
                z if z <= -1.645 => "Cold spot 90%",
                _ => "Not significant",
            };
            let count = |t: &str| g.iter().filter(|z| bin(**z).starts_with(t)).count() as f64;
            out.say(
                "{hot} places are in hot spots of {field} and {cold} in cold spots.",
                vec![("hot", fig(count("Hot"))), ("cold", fig(count("Cold"))), ("field", y.to_string())],
            );
            let kinds =
                ["Hot spot 99%", "Hot spot 95%", "Hot spot 90%", "Not significant", "Cold spot 90%", "Cold spot 95%", "Cold spot 99%"];
            out.table("Hot spots", &["Kind", "Places"], kinds.map(|k| vec![k.to_string(), fig(count(k))]).to_vec());
            let p: Vec<f64> = g.iter().map(|z| inf::normal_p(*z)).collect();
            let kept = inf::fdr(&p).iter().filter(|p| **p < alpha).count() as f64;
            out.say(
                "With many places tested at once, {n} of them remain after the false discovery rate correction.",
                vec![("n", fig(kept))],
            );
            out.got = vec![
                ("hot_spot".into(), FieldType::Text, at.rows.iter().zip(&g).map(|(r, z)| (*r, V::Text(bin(*z).into()))).collect()),
                ("gi_z".into(), FieldType::Double, at.rows.iter().zip(&g).map(|(r, z)| (*r, V::Float(*z))).collect()),
            ];
            out.color = Some("hot_spot");
        }
    }
    Ok(out)
}

fn metres(m: f64) -> String {
    if m >= 1000.0 { format!("{} km", fig((m / 100.0).round() / 10.0)) } else { format!("{} m", fig(m.round())) }
}

fn places(d: &Data, test: &str, p: &Value, alpha: f64) -> Result<Found, String> {
    let at = placed(d)?;
    let n = at.at.len();
    let mut out = Found { used: n, skipped: d.len() - n, ..Found::default() };
    if test == "nearest" {
        let area = f(p, "area").filter(|a| *a > 0.0).unwrap_or_else(|| hull_area(&at.at));
        let (seen, chance, ratio, z, q) = sp::clark_evans(&at.at, area).ok_or("the places are all on one line")?;
        out.say(
            match (q < alpha, ratio < 1.0) {
                (true, true) => "The places are clustered: the nearest one is {seen} away, where chance would give {chance} ({p}).",
                (true, false) => "The places are evenly spread: the nearest one is {seen} away, where chance would give {chance} ({p}).",
                _ => "The places lie as chance would have them: the nearest one is {seen} away, where chance would give {chance} ({p}).",
            },
            vec![("seen", metres(seen)), ("chance", metres(chance)), ("p", p_said(q))],
        );
        out.table(
            "Nearest neighbour",
            &["n", "Mean distance (m)", "By chance (m)", "Ratio", "z", "p", "Area (ha)"],
            vec![vec![fig(n as f64), fig(seen), fig(chance), format!("{ratio:.3}"), fig(z), p_text(q), fig(area / 1e4)]],
        );
        return Ok(out);
    }
    let weight = match ps(p, "y").filter(|y| !y.trim().is_empty()) {
        Some(y) => {
            let v = d.numbers(y)?;
            at.rows.iter().map(|r| v.get(*r).copied().flatten().unwrap_or(0.0).max(0.0)).collect()
        }
        None => vec![1.0; n],
    };
    let m = sp::spread(&at.at, &weight).ok_or("too few places")?;
    let back = |x: f64, y: f64| Coord::new(x / at.scale.0 + at.middle.0, y / at.scale.1 + at.middle.1);
    let c = back(m.center.x, m.center.y);
    // Clockwise from north, as a bearing.
    let bearing = (90.0 - m.angle.to_degrees()).rem_euclid(180.0);
    out.say(
        "Their centre is at {lat}, {lon}; most lie within {distance} of it.",
        vec![("lat", format!("{:.5}", c.y)), ("lon", format!("{:.5}", c.x)), ("distance", metres(m.distance))],
    );
    if m.axes.1 < m.axes.0 * 0.7 {
        out.say("They stretch along a line bearing {bearing}° from north.", vec![("bearing", format!("{bearing:.0}"))]);
    }
    out.table(
        "Centre and spread",
        &["n", "Latitude", "Longitude", "Standard distance (m)", "Long axis (m)", "Short axis (m)", "Bearing (°)"],
        vec![vec![
            fig(n as f64),
            format!("{:.6}", c.y),
            format!("{:.6}", c.x),
            fig(m.distance),
            fig(m.axes.0),
            fig(m.axes.1),
            format!("{bearing:.1}"),
        ]],
    );
    let mut ring: Vec<Coord> = (0..72)
        .map(|i| f64::from(i) * std::f64::consts::TAU / 72.0)
        .map(|a| (m.axes.0 * a.cos(), m.axes.1 * a.sin()))
        .map(|(u, v)| back(m.center.x + u * m.angle.cos() - v * m.angle.sin(), m.center.y + u * m.angle.sin() + v * m.angle.cos()))
        .collect();
    ring.extend(ring.first().copied());
    out.shapes = vec![("Directional ellipse".into(), Geometry::Polygon(vec![vec![ring]])), ("Mean centre".into(), Geometry::Point(c))];
    Ok(out)
}

/// The area of the convex hull of places (Andrew's monotone chain).
fn hull_area(at: &[Coord]) -> f64 {
    let mut p: Vec<(f64, f64)> = at.iter().map(|c| (c.x, c.y)).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let chain = |it: &mut dyn Iterator<Item = (f64, f64)>| {
        let mut h: Vec<(f64, f64)> = Vec::new();
        for q in it {
            while h.len() > 1 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let hull = [chain(&mut p.iter().copied()), chain(&mut p.iter().rev().copied())].concat();
    (0..hull.len()).map(|i| (hull[i], hull[(i + 1) % hull.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0
}

/// The colours of what a feature can be, where they mean something.
const COLOURS: [(&str, &str); 11] = [
    ("High-High", "#D7191C"),
    ("Low-Low", "#2C7BB6"),
    ("High-Low", "#FDAE61"),
    ("Low-High", "#ABD9E9"),
    ("Not significant", "#E8E8E8"),
    ("Hot spot 99%", "#B2182B"),
    ("Hot spot 95%", "#EF8A62"),
    ("Hot spot 90%", "#FDDBC7"),
    ("Cold spot 90%", "#D1E5F0"),
    ("Cold spot 95%", "#67A9CF"),
    ("Cold spot 99%", "#2166AC"),
];

fn to_layer(s: &mut Session, p: &Value) -> CmdResult {
    let found = run(s, p)?;
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let some = b(p, "selected") == Some(true) && !l.selection.is_empty();
    let title = TESTS.iter().find(|t| ps(p, "test").is_some_and(|x| x.eq_ignore_ascii_case(t.id))).map_or("Statistics", |t| t.name);
    let title = title.split(" (").next().unwrap_or(title);
    if !found.shapes.is_empty() {
        let mut made = Vec::new();
        let of = l.dataset.name.clone();
        for (name, g) in found.shapes {
            let mut ds = Dataset::new(format!("{of}: {name}"), g.kind(), vec![Field::new("name", FieldType::Text)]);
            ds.push(Some(g), vec![V::Text(name)]);
            made.push(super::layer::add_dataset(s, ds));
        }
        return Ok(json!({"layers": made}));
    }
    if found.got.is_empty() {
        return Err("this test gives nothing for each feature: it answers for them all".into());
    }
    let rows: Vec<usize> = if some { l.selection.clone() } else { (0..l.dataset.features.len()).collect() };
    let mut ds = l.dataset.clone();
    ds.name = format!("{}: {title}", l.dataset.name);
    let mut color = None;
    // The kinds the layer has, which are its classes.
    let mut kinds = std::collections::BTreeSet::new();
    for (name, ty, values) in found.got {
        // Beside a column of that name, not over it.
        let mut own = name.clone();
        let mut n = 1;
        while ds.fields.iter().any(|f| f.name.eq_ignore_ascii_case(&own)) {
            n += 1;
            own = format!("{name}_{n}");
        }
        if found.color == Some(name.as_str()) {
            color = Some((own.clone(), ty));
            kinds.extend(values.iter().filter_map(|(_, v)| if let V::Text(t) = v { Some(t.to_string()) } else { None }));
        }
        let at = ds.fields.len();
        ds.fields.push(Field::new(own, ty));
        ds.features.add_column(V::Null);
        for (k, v) in values {
            if let Some(r) = rows.get(k) {
                ds.features.set_value(*r, at, v);
            }
        }
    }
    let made = super::layer::add_dataset(s, ds);
    if let Some((c, ty)) = color {
        if ty == FieldType::Text {
            s.run("layer.symbology", &json!({"layer": made, "type": "unique", "field": c}))?;
            for (v, hex) in COLOURS.iter().filter(|c| kinds.contains(c.0)) {
                s.run("layer.classStyle", &json!({"layer": made, "value": v, "color": hex}))?;
            }
        } else {
            s.run("layer.symbology", &json!({"layer": made, "type": "graduated", "field": c, "classes": 5}))?;
        }
    }
    Ok(json!({"layer": made}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two crops' yields in three provinces over ten years, as a sheet has them.
    fn table() -> Value {
        let mut rows = Vec::new();
        for i in 0..60 {
            let (crop, year) = (if i % 2 == 0 { "Rice" } else { "Maize" }, 2010 + i / 6);
            let y = 3.0 + f64::from(i % 7) * 0.1 + if i % 2 == 0 { 0.0 } else { 1.5 } + f64::from(i / 6) * 0.05;
            let rain = 900.0 + y * 100.0 + f64::from((i * 13) % 11) * 5.0;
            let province = ["Takeo", "Kampot", "Kandal"][i as usize % 3];
            let flood = if i % 5 == 0 { "yes" } else { "no" };
            rows.push(json!([province, crop, year.to_string(), format!("{y:.2}"), format!("{rain:.0}"), flood]));
        }
        json!({"name": "Yields", "heads": ["Province", "Crop", "Year", "Yield", "Rain", "Flood"], "rows": rows})
    }

    fn ask(s: &mut Session, p: Value) -> Value {
        s.run("stats.run", &p).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    #[test]
    fn a_sheets_questions_are_answered() {
        let mut s = Session::new(crate::Project::default());
        let t = table();
        let r = ask(&mut s, json!({"test": "ttest", "table": t, "y": "Yield", "by": "Crop"}));
        let said = r["finding"].as_str().unwrap_or_default();
        assert!(
            said.starts_with("The mean Yield of Maize is higher than that of Rice by 1.")
                && said.contains("p < 0.001")
                && said.contains("large"),
            "{said}"
        );
        assert_eq!(r["tables"][1]["rows"][0][1], "30");
        let r = ask(&mut s, json!({"test": "compare", "table": t, "y": "Yield", "by": "Province"}));
        assert!(
            r["finding"].as_str().unwrap_or_default().contains("does not differ significantly between the groups of Province"),
            "{}",
            r["finding"]
        );
        let r = ask(&mut s, json!({"test": "linear", "table": t, "y": "Rain", "fields": ["Yield", "Year"]}));
        assert!(r["finding"].as_str().unwrap_or_default().starts_with("These columns explain 9"), "{}", r["finding"]);
        let r = ask(&mut s, json!({"test": "trend", "table": t, "y": "Yield", "x": "Year"}));
        assert!(r["finding"].as_str().unwrap_or_default().starts_with("Yield rises by 0.0"), "{}", r["finding"]);
        // Every other one that a table can answer, each with its chart drawn.
        for (test, more) in [
            ("summary", json!({"fields": ["Yield", "Rain"]})),
            ("normality", json!({"y": "Yield"})),
            ("onesample", json!({"y": "Yield", "mu": 3.0})),
            ("paired", json!({"y": "Yield", "x": "Rain"})),
            ("mannwhitney", json!({"y": "Yield", "by": "Crop"})),
            ("anova", json!({"y": "Yield", "by": "Province"})),
            ("kruskal", json!({"y": "Yield", "by": "Province"})),
            ("chisquare", json!({"by": "Crop", "x": "Province"})),
            ("correlation", json!({"fields": ["Yield", "Rain", "Year"], "method": "spearman"})),
            ("logistic", json!({"y": "Flood", "fields": ["Yield", "Rain"]})),
            ("pca", json!({"fields": ["Yield", "Rain", "Year"]})),
            ("kmeans", json!({"fields": ["Yield", "Rain"], "k": 2})),
        ] {
            let mut p = more;
            p["test"] = json!(test);
            p["table"] = t.clone();
            let r = ask(&mut s, p);
            assert!(!r["finding"].as_str().unwrap_or_default().contains('{') && r["tables"][0]["rows"][0][0].is_string(), "{test}: {r}");
            let mut c = r["chart"].clone();
            c["table"] = t.clone();
            s.run("chart.plot", &c).unwrap_or_else(|e| panic!("{test}: {c}: {e}"));
        }
        // A map's classes against the true ones, with the areas and without.
        let mut rows = vec![json!(["Forest", ""])];
        for (map, truth, n) in [("Forest", "Forest", 45), ("Forest", "Rice", 5), ("Rice", "rice", 38), ("Rice", "Forest", 2)] {
            rows.extend(std::iter::repeat_n(json!([map, truth]), n));
        }
        let c = json!({"name": "Checked", "heads": ["Map", "Seen"], "rows": rows});
        let mut p = json!({"test": "accuracy", "table": c, "by": "Map", "x": "Seen"});
        let r = ask(&mut s, p.clone());
        assert!(r["finding"].as_str().unwrap_or_default().starts_with("Overall accuracy is 92.2% ± 5.6%"), "{}", r["finding"]);
        assert_eq!((r["skipped"].as_u64(), r["tables"][1]["rows"][0].clone()), (Some(1), json!(["Forest", "45", "5", "50"])));
        p["areas"] = json!({"Forest": 900, "rice": 100});
        let r = ask(&mut s, p.clone());
        // 0.9 × 0.9 + 0.1 × 0.95, and 900 × 0.9 + 100 × 0.05 hectares of forest.
        assert!(r["finding"].as_str().unwrap_or_default().starts_with("Overall accuracy is 90.5%"), "{}", r["finding"]);
        assert!(r["tables"][0]["rows"][0][6].as_str().is_some_and(|t| t.starts_with("815 ± ")), "{r}");
        assert_eq!(r["tables"].as_array().map(Vec::len), Some(4));
        s.run("chart.plot", &r["chart"]).unwrap();
        p["areas"] = json!({"Water": 900});
        assert!(s.run("stats.run", &p).unwrap_err().contains("no class 'Water'"));
        assert!(s.run("stats.run", &json!({"test": "ttest", "table": t, "y": "Yield", "by": "Province"})).unwrap_err().contains("ANOVA"));
        assert!(s.run("stats.run", &json!({"test": "moran", "table": t, "y": "Yield"})).unwrap_err().contains("places"));
        assert_eq!((fig(1_234_567.0), fig(0.123_45), fig(-1500.5)), ("1,234,567".into(), "0.123".into(), "-1,500.5".into()));
    }

    #[test]
    fn places_are_clustered_and_mapped() {
        let mut s = Session::new(crate::Project::default());
        // Twelve by twelve cells, high in one corner.
        let cells: Vec<Value> = (0..144)
            .map(|i| {
                let (x, y) = (104.0 + f64::from(i % 12) * 0.01, 11.0 + f64::from(i / 12) * 0.01);
                let v = f64::from((i * 7) % 5) + if i % 12 < 4 && i / 12 < 4 { 30.0 } else { 0.0 };
                json!({"type": "Feature", "properties": {"v": v}, "geometry": {"type": "Polygon", "coordinates": [[[x, y], [x + 0.01, y], [x + 0.01, y + 0.01], [x, y + 0.01], [x, y]]]}})
            })
            .collect();
        let fc = json!({"type": "FeatureCollection", "features": cells}).to_string();
        s.run("layer.addDataText", &json!({"fileName": "c.geojson", "text": fc, "name": "Cells"})).unwrap();
        let r = ask(&mut s, json!({"test": "moran", "layer": "Cells", "y": "v"}));
        assert!(r["finding"].as_str().unwrap_or_default().starts_with("Near places have like values of v"), "{}", r["finding"]);
        for (test, column, kind) in [("lisa", "cluster", "High-High"), ("hotspots", "hot_spot", "Hot spot 99%")] {
            let r = s.run("stats.toLayer", &json!({"test": test, "layer": "Cells", "y": "v"})).unwrap();
            let l = s.map().layer(r["layer"].as_u64().unwrap() as u32).unwrap();
            let c = l.dataset.field_index(column).unwrap();
            assert_eq!(l.dataset.value(0, c).to_string(), kind);
            assert_eq!(l.dataset.value(143, c).to_string(), "Not significant");
            assert!(serde_json::to_string(&l.renderer).unwrap().contains(column));
        }
        let r = s.run("stats.toLayer", &json!({"test": "centre", "layer": "Cells"})).unwrap();
        assert_eq!(r["layers"].as_array().map(Vec::len), Some(2));
        for test in ["nearest", "variogram"] {
            let r = ask(&mut s, json!({"test": test, "layer": "Cells", "y": "v"}));
            assert!(r["tables"][0]["rows"][0][0].is_string(), "{r}");
            if r["chart"].is_object() {
                s.run("chart.plot", &r["chart"]).unwrap();
            }
        }
        assert!(s.run("stats.toLayer", &json!({"test": "summary", "layer": "Cells", "fields": ["v"]})).is_err());
    }
}

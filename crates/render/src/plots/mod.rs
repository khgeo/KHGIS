//! Charts of a layer's attributes, as the R Graph Gallery sorts them: distribution, correlation,
//! ranking, part of a whole, evolution and flow, with those in three dimensions beside them (`chart.plot`, the Chart Gallery pane). Each is
//! drawn on a [`Canvas`] from a [`PlotSpec`] naming the layer's fields in their roles: what goes
//! across (`x`), up (`y`), the groups, sizes, values, labels, the fields compared, and the source
//! and target of a flow.

// Charts index parallel columns (values, places, colours) by row and node.
#![allow(clippy::needless_range_loop, reason = "the charts index several parallel columns by row and node")]

pub(crate) mod draw;
pub mod file;
mod flow;
pub mod formula;
mod kinds;
mod more;
mod solid;
mod stats;

use rustgis_data::Value;
use rustgis_map::{Layer, Rgba};

use crate::canvas::Canvas;

pub use stats::{Order, Stat, Whisker, grouped};

/// A chart's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlotKind {
    Histogram,
    Density,
    Boxplot,
    Violin,
    Ridgeline,
    Beeswarm,
    Scatter,
    Bubble,
    ConnectedScatter,
    Density2d,
    Heatmap,
    Correlogram,
    Bar,
    Lollipop,
    CircularBar,
    Radar,
    Parallel,
    Wordcloud,
    Table,
    GroupedBar,
    StackedBar,
    Pie,
    Doughnut,
    Treemap,
    Waffle,
    Dendrogram,
    CirclePacking,
    Line,
    Area,
    StackedArea,
    Stream,
    Sankey,
    Chord,
    Arc,
    Network,
    EdgeBundling,
    Qq,
    Ecdf,
    Contour,
    DivergingBar,
    Pyramid,
    Marimekko,
    Sunburst,
    Icicle,
    Tree,
    PolarArea,
    Slope,
    Bump,
    Calendar,
    Horizon,
    Gantt,
    Surface3d,
    Function3d,
    Bars3d,
    Histogram3d,
    Scatter3d,
    Path3d,
    Ribbon3d,
    Pie3d,
    Pyramid3d,
    Infographic3d,
    Network3d,
    Cylinders3d,
    Cones3d,
    Lollipops3d,
    StackedBars3d,
    Donut3d,
    Area3d,
    Flowchart,
}

/// A field's role in a chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    X,
    Y,
    Group,
    Size,
    Value,
    Label,
    Fields,
    Source,
    Target,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::X => "x",
            Role::Y => "y",
            Role::Group => "group",
            Role::Size => "size",
            Role::Value => "value",
            Role::Label => "label",
            Role::Fields => "fields",
            Role::Source => "source",
            Role::Target => "target",
        }
    }
}

/// The families of charts, as the gallery sorts them.
pub const FAMILIES: [&str; 7] = ["Distribution", "Correlation", "Ranking", "Part of a whole", "Evolution", "Flow", "3D"];

/// What a kind needs: its id, name, family, the roles it must have and those it may, and what it
/// shows (each role: `x!` is needed, `x` may be given; `#` numeric, `@` a category).
struct About {
    id: &'static str,
    name: &'static str,
    family: usize,
    roles: &'static [(Role, bool, char)],
    what: &'static str,
}

use Role::*;

const ABOUT: [(PlotKind, About); 69] = [
    (
        PlotKind::Histogram,
        About {
            id: "histogram",
            name: "Histogram",
            family: 0,
            roles: &[(X, true, '#'), (Group, false, '@')],
            what: "How a numeric field's values spread: bars counting the features in each of equal bins.",
        },
    ),
    (
        PlotKind::Density,
        About {
            id: "density",
            name: "Density",
            family: 0,
            roles: &[(X, true, '#'), (Group, false, '@')],
            what: "A smoothed histogram: the shape of a numeric field's spread, a curve per group.",
        },
    ),
    (
        PlotKind::Boxplot,
        About {
            id: "boxplot",
            name: "Boxplot",
            family: 0,
            roles: &[(Y, true, '#'), (Group, false, '@')],
            what: "Median, quartiles, whiskers and outliers of a numeric field, a box per group.",
        },
    ),
    (
        PlotKind::Violin,
        About {
            id: "violin",
            name: "Violin",
            family: 0,
            roles: &[(Y, true, '#'), (Group, false, '@')],
            what: "Each group's spread as a mirrored density, with its median and quartiles.",
        },
    ),
    (
        PlotKind::Ridgeline,
        About {
            id: "ridgeline",
            name: "Ridgeline",
            family: 0,
            roles: &[(X, true, '#'), (Group, true, '@')],
            what: "A density per group, stacked and overlapping as a mountain range.",
        },
    ),
    (
        PlotKind::Beeswarm,
        About {
            id: "beeswarm",
            name: "Beeswarm",
            family: 0,
            roles: &[(Y, true, '#'), (Group, false, '@')],
            what: "Every feature a dot by its value, the dots pushed aside so none hide another.",
        },
    ),
    (
        PlotKind::Scatter,
        About {
            id: "scatter",
            name: "Scatter",
            family: 1,
            roles: &[(X, true, '#'), (Y, true, '#'), (Group, false, '@'), (Label, false, ' ')],
            what: "Two numeric fields against each other: a dot per feature, coloured by group, with a trend line.",
        },
    ),
    (
        PlotKind::Bubble,
        About {
            id: "bubble",
            name: "Bubble",
            family: 1,
            roles: &[(X, true, '#'), (Y, true, '#'), (Size, true, '#'), (Group, false, '@'), (Label, false, ' ')],
            what: "A scatter whose dots' areas show a third numeric field.",
        },
    ),
    (
        PlotKind::ConnectedScatter,
        About {
            id: "connectedScatter",
            name: "Connected scatter",
            family: 1,
            roles: &[(X, true, '#'), (Y, true, '#'), (Label, false, ' ')],
            what: "A scatter whose dots are joined in the features' order: a path through two fields.",
        },
    ),
    (
        PlotKind::Density2d,
        About {
            id: "density2d",
            name: "2D density",
            family: 1,
            roles: &[(X, true, '#'), (Y, true, '#')],
            what: "Where features crowd in two numeric fields: hexagons shaded by how many fall in each.",
        },
    ),
    (
        PlotKind::Heatmap,
        About {
            id: "heatmap",
            name: "Heatmap",
            family: 1,
            roles: &[(X, true, '@'), (Y, true, '@'), (Value, false, '#')],
            what: "A grid of two categories, each cell shaded by its count, or a statistic of a value.",
        },
    ),
    (
        PlotKind::Correlogram,
        About {
            id: "correlogram",
            name: "Correlogram",
            family: 1,
            roles: &[(Fields, false, '#')],
            what: "How numeric fields go together: a matrix of their correlations, red to blue.",
        },
    ),
    (
        PlotKind::Bar,
        About {
            id: "bar",
            name: "Barplot",
            family: 2,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A bar per category, its length the count of features or a statistic of a value, ranked.",
        },
    ),
    (
        PlotKind::Lollipop,
        About {
            id: "lollipop",
            name: "Lollipop",
            family: 2,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A barplot drawn as stems and dots: lighter for many categories.",
        },
    ),
    (
        PlotKind::CircularBar,
        About {
            id: "circularBar",
            name: "Circular barplot",
            family: 2,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "Bars standing out from a circle, ranked round it.",
        },
    ),
    (
        PlotKind::Radar,
        About {
            id: "radar",
            name: "Spider / Radar",
            family: 2,
            roles: &[(Fields, true, '#'), (Label, false, ' '), (Group, false, '@')],
            what: "Several numeric fields on spokes round a centre, a polygon per feature (or group mean).",
        },
    ),
    (
        PlotKind::Parallel,
        About {
            id: "parallel",
            name: "Parallel",
            family: 2,
            roles: &[(Fields, true, '#'), (Group, false, '@')],
            what: "Several numeric fields as upright axes side by side, a line per feature across them.",
        },
    ),
    (
        PlotKind::Wordcloud,
        About {
            id: "wordcloud",
            name: "Wordcloud",
            family: 2,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "Each category's name, as large as its count or value.",
        },
    ),
    (
        PlotKind::Table,
        About {
            id: "table",
            name: "Table",
            family: 2,
            roles: &[(Fields, false, ' '), (Value, false, '#')],
            what: "The features' fields as a table, ranked by a value, its column shaded as bars.",
        },
    ),
    (
        PlotKind::GroupedBar,
        About {
            id: "groupedBar",
            name: "Grouped barplot",
            family: 3,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "A bar per category, split into side-by-side bars by a second category.",
        },
    ),
    (
        PlotKind::StackedBar,
        About {
            id: "stackedBar",
            name: "Stacked barplot",
            family: 3,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "A bar per category, stacked from parts of a second category.",
        },
    ),
    (
        PlotKind::Pie,
        About {
            id: "pie",
            name: "Pie chart",
            family: 3,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "Each category's share of the whole as a slice.",
        },
    ),
    (
        PlotKind::Doughnut,
        About {
            id: "doughnut",
            name: "Doughnut",
            family: 3,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A pie with a hole holding the total.",
        },
    ),
    (
        PlotKind::Treemap,
        About {
            id: "treemap",
            name: "Treemap",
            family: 3,
            roles: &[(X, true, '@'), (Value, false, '#'), (Group, false, '@')],
            what: "Each category a rectangle as large as its share, inside its group's.",
        },
    ),
    (
        PlotKind::Waffle,
        About {
            id: "waffle",
            name: "Waffle",
            family: 3,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A 10 × 10 grid of squares, each category taking its share of the hundred.",
        },
    ),
    (
        PlotKind::Dendrogram,
        About {
            id: "dendrogram",
            name: "Dendrogram",
            family: 3,
            roles: &[(Fields, true, '#'), (Label, false, ' ')],
            what: "Features clustered by how alike their numeric fields are, as a tree.",
        },
    ),
    (
        PlotKind::CirclePacking,
        About {
            id: "circlePacking",
            name: "Circular packing",
            family: 3,
            roles: &[(X, true, '@'), (Value, false, '#'), (Group, false, '@')],
            what: "Each category a circle as large as its share, packed inside its group's.",
        },
    ),
    (
        PlotKind::Line,
        About {
            id: "line",
            name: "Line plot",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, false, '@')],
            what: "A numeric field over a number, a date or an order: a line per group (a time series by date).",
        },
    ),
    (
        PlotKind::Area,
        About {
            id: "area",
            name: "Area",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, false, '@')],
            what: "A line plot filled down to zero.",
        },
    ),
    (
        PlotKind::StackedArea,
        About {
            id: "stackedArea",
            name: "Stacked area",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "Groups' values over x stacked on each other: their sum and their parts.",
        },
    ),
    (
        PlotKind::Stream,
        About {
            id: "stream",
            name: "Streamchart",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "A stacked area flowing round a middle line.",
        },
    ),
    (
        PlotKind::Sankey,
        About {
            id: "sankey",
            name: "Sankey",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Value, false, '#')],
            what: "Flows from sources to targets, as bands as wide as their counts or values.",
        },
    ),
    (
        PlotKind::Chord,
        About {
            id: "chord",
            name: "Chord diagram",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Value, false, '#')],
            what: "Flows between places round a circle, as ribbons.",
        },
    ),
    (
        PlotKind::Arc,
        About {
            id: "arc",
            name: "Arc diagram",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Value, false, '#')],
            what: "Places on a line, the links between them arcs above it.",
        },
    ),
    (
        PlotKind::Network,
        About {
            id: "network",
            name: "Network",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Value, false, '#')],
            what: "Places as nodes, the links between them as lines, laid out by their pull on each other.",
        },
    ),
    (
        PlotKind::EdgeBundling,
        About {
            id: "edgeBundling",
            name: "Edge bundling",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Group, false, '@')],
            what: "Places round a circle by group, their links curved and bundled through their groups.",
        },
    ),
    (
        PlotKind::Qq,
        About {
            id: "qq",
            name: "Normal Q-Q",
            family: 0,
            roles: &[(X, true, '#'), (Group, false, '@')],
            what: "Whether values are normally distributed: they lie along the line where they are.",
        },
    ),
    (
        PlotKind::Ecdf,
        About {
            id: "ecdf",
            name: "Cumulative",
            family: 0,
            roles: &[(X, true, '#'), (Group, false, '@')],
            what: "The share of features at or below each value, a line per group.",
        },
    ),
    (
        PlotKind::Contour,
        About {
            id: "contour",
            name: "Contours",
            family: 1,
            roles: &[(X, true, '#'), (Y, true, '#')],
            what: "Where the points of two numeric fields lie thickest, in bands.",
        },
    ),
    (
        PlotKind::DivergingBar,
        About {
            id: "divergingBar",
            name: "Diverging bars",
            family: 2,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "Categories either side of nought, or of their mean.",
        },
    ),
    (
        PlotKind::Pyramid,
        About {
            id: "pyramid",
            name: "Pyramid",
            family: 2,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "Two groups back to back over ordered categories: a population's ages by sex.",
        },
    ),
    (
        PlotKind::Marimekko,
        About {
            id: "marimekko",
            name: "Marimekko",
            family: 3,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "Categories as wide as their totals, each split into its groups' shares.",
        },
    ),
    (
        PlotKind::Sunburst,
        About {
            id: "sunburst",
            name: "Sunburst",
            family: 3,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "Groups in a ring, their categories in a ring round them.",
        },
    ),
    (
        PlotKind::Icicle,
        About {
            id: "icicle",
            name: "Icicle",
            family: 3,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "The whole, its groups and their categories, each as tall as its value.",
        },
    ),
    (
        PlotKind::Tree,
        About {
            id: "tree",
            name: "Tidy tree",
            family: 3,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "Groups branching into their categories, each node as large as its value.",
        },
    ),
    (
        PlotKind::PolarArea,
        About {
            id: "polarArea",
            name: "Polar area",
            family: 3,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "Petals round a circle as large as their values: a wind rose, months of a year.",
        },
    ),
    (
        PlotKind::Slope,
        About {
            id: "slope",
            name: "Slope",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "Each group's value from one time to the next, named at both ends.",
        },
    ),
    (
        PlotKind::Bump,
        About {
            id: "bump",
            name: "Bump (ranks)",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "How groups' ranks change from one time to the next.",
        },
    ),
    (
        PlotKind::Calendar,
        About {
            id: "calendar",
            name: "Calendar",
            family: 4,
            roles: &[(X, true, ' '), (Value, false, '#')],
            what: "Every day of the years, coloured by its value.",
        },
    ),
    (
        PlotKind::Horizon,
        About {
            id: "horizon",
            name: "Horizon",
            family: 4,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, false, '@')],
            what: "Many series over time in little room: each folded in three, deeper the higher.",
        },
    ),
    (
        PlotKind::Gantt,
        About {
            id: "gantt",
            name: "Gantt (plan)",
            family: 4,
            roles: &[(Label, true, ' '), (X, true, ' '), (Y, true, ' '), (Group, false, '@'), (Value, false, '#')],
            what: "Tasks as bars from the day each starts (x) to the day it ends (y), filled as far as they are done; one that ends as it starts is a milestone.",
        },
    ),
    (
        PlotKind::Surface3d,
        About {
            id: "surface3d",
            name: "3D surface",
            family: 6,
            roles: &[(Value, true, '#'), (X, false, '#'), (Y, false, '#')],
            what: "A value as hills and hollows over two numbers, or over the features' own places, filled in between them, its contours on the floor.",
        },
    ),
    (
        PlotKind::Function3d,
        About {
            id: "function3d",
            name: "3D function",
            family: 6,
            roles: &[],
            what: "A formula of x and y as a surface: peaks, waves, a saddle, or one you write.",
        },
    ),
    (
        PlotKind::Bars3d,
        About {
            id: "bars3d",
            name: "3D bars",
            family: 6,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "Upright bars on a floor, one per category, or a row of them per second category.",
        },
    ),
    (
        PlotKind::Histogram3d,
        About {
            id: "histogram3d",
            name: "3D histogram",
            family: 6,
            roles: &[(X, true, '#'), (Y, true, '#')],
            what: "How many features fall together in two numeric fields, as bars on a grid.",
        },
    ),
    (
        PlotKind::Scatter3d,
        About {
            id: "scatter3d",
            name: "3D scatter",
            family: 6,
            roles: &[(Value, true, '#'), (X, false, '#'), (Y, false, '#'), (Group, false, '@'), (Size, false, '#')],
            what: "Three numeric fields as balls in a box (or a value over the features' places), with the plane that fits them best.",
        },
    ),
    (
        PlotKind::Path3d,
        About {
            id: "path3d",
            name: "3D path",
            family: 6,
            roles: &[(Value, true, '#'), (X, false, '#'), (Y, false, '#')],
            what: "The features joined in their order through three numbers: a track, a flight, a well.",
        },
    ),
    (
        PlotKind::Ribbon3d,
        About {
            id: "ribbon3d",
            name: "3D ribbons",
            family: 6,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "A line plot whose groups stand one behind another as ribbons.",
        },
    ),
    (
        PlotKind::Pie3d,
        About {
            id: "pie3d",
            name: "3D pie",
            family: 6,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A thick pie, its slices pulled apart. Tilting makes the nearer slices look larger, so their shares are written.",
        },
    ),
    (
        PlotKind::Pyramid3d,
        About {
            id: "pyramid3d",
            name: "3D pyramid",
            family: 6,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A pyramid cut in layers, each as high as its category's share, the largest at the foot.",
        },
    ),
    (
        PlotKind::Infographic3d,
        About {
            id: "infographic3d",
            name: "3D infographic",
            family: 6,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A pie and bars of the same categories standing on one disc, for a poster or a title slide.",
        },
    ),
    (
        PlotKind::Network3d,
        About {
            id: "network3d",
            name: "3D network",
            family: 6,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Value, false, '#')],
            what: "Places on a ball, joined by the flows between them.",
        },
    ),
    (
        PlotKind::Cylinders3d,
        About {
            id: "cylinders3d",
            name: "3D cylinders",
            family: 6,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "Round columns on a floor, one per category, or a row of them per second category.",
        },
    ),
    (
        PlotKind::Cones3d,
        About {
            id: "cones3d",
            name: "3D cones",
            family: 6,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "Cones on a floor, each as high as its category measures.",
        },
    ),
    (
        PlotKind::Lollipops3d,
        About {
            id: "lollipops3d",
            name: "3D pins",
            family: 6,
            roles: &[(X, true, '@'), (Group, false, '@'), (Value, false, '#')],
            what: "A ball on a thin stem per category: as bars, but hiding less of what stands behind.",
        },
    ),
    (
        PlotKind::StackedBars3d,
        About {
            id: "stackedBars3d",
            name: "3D stacked bars",
            family: 6,
            roles: &[(X, true, '@'), (Group, true, '@'), (Value, false, '#')],
            what: "Upright bars whose layers are a second category, one on another, to the whole.",
        },
    ),
    (
        PlotKind::Donut3d,
        About {
            id: "donut3d",
            name: "3D doughnut",
            family: 6,
            roles: &[(X, true, '@'), (Value, false, '#')],
            what: "A thick ring cut into slices, their shares written on them.",
        },
    ),
    (
        PlotKind::Area3d,
        About {
            id: "area3d",
            name: "3D areas",
            family: 6,
            roles: &[(X, true, ' '), (Y, true, '#'), (Group, true, '@')],
            what: "Each group a solid slab under its line, one behind another as a range of hills.",
        },
    ),
    (
        PlotKind::Flowchart,
        About {
            id: "flowchart",
            name: "Diagram (flowchart)",
            family: 5,
            roles: &[(Source, true, '@'), (Target, true, '@'), (Group, false, '@')],
            what: "Boxes joined by arrows, from rows that each say from which box to which: a method, a workflow, who reports to whom. A box's first line is its name, the others under it small.",
        },
    ),
];

impl PlotKind {
    /// Whether it is drawn in three dimensions, to be turned and tilted.
    pub fn is_3d(self) -> bool {
        self.about().family == 6
    }
    pub fn all() -> impl Iterator<Item = PlotKind> {
        ABOUT.iter().map(|(k, _)| *k)
    }
    fn about(self) -> &'static About {
        // Every kind is in the table (the test `every_kind_is_described`).
        &ABOUT.iter().find(|(k, _)| *k == self).unwrap_or(&ABOUT[0]).1
    }
    pub fn id(self) -> &'static str {
        self.about().id
    }
    pub fn name(self) -> &'static str {
        self.about().name
    }
    pub fn family(self) -> &'static str {
        FAMILIES[self.about().family]
    }
    pub fn what(self) -> &'static str {
        self.about().what
    }
    /// Its roles: each, whether needed, and `#` numeric, `@` a category, ` ` either.
    pub fn roles(self) -> &'static [(Role, bool, char)] {
        self.about().roles
    }
    pub fn parse(s: &str) -> Option<PlotKind> {
        let s = s.trim();
        PlotKind::all().find(|k| k.id().eq_ignore_ascii_case(s) || k.name().eq_ignore_ascii_case(s)).or_else(|| {
            match s.to_ascii_lowercase().as_str() {
                "timeseries" | "time series" | "time-series" => Some(PlotKind::Line),
                "spider" | "radar chart" => Some(PlotKind::Radar),
                "donut" => Some(PlotKind::Doughnut),
                "streamgraph" => Some(PlotKind::Stream),
                "barplot" | "bar chart" => Some(PlotKind::Bar),
                "population pyramid" => Some(PlotKind::Pyramid),
                "mosaic" => Some(PlotKind::Marimekko),
                "wind rose" | "windrose" => Some(PlotKind::PolarArea),
                "hexbin" => Some(PlotKind::Density2d),
                "timeline" | "plan" => Some(PlotKind::Gantt),
                "diagram" | "flow chart" | "workflow" => Some(PlotKind::Flowchart),
                "cylinder3d" | "cylinders" => Some(PlotKind::Cylinders3d),
                "doughnut3d" => Some(PlotKind::Donut3d),
                "surface" | "mesh" => Some(PlotKind::Surface3d),
                "function" | "formula" => Some(PlotKind::Function3d),
                _ => None,
            }
        })
    }
}

/// What to draw: a kind and the layer's fields in their roles.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotSpec {
    pub kind: PlotKind,
    pub x: Option<String>,
    pub y: Option<String>,
    pub group: Option<String>,
    pub size: Option<String>,
    pub value: Option<String>,
    pub label: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub fields: Vec<String>,
    /// What a category's bar (cell, slice…) measures: the count of its features, or a statistic
    /// of `value` over them.
    pub stat: Stat,
    /// Histogram bins, 2 to [`MAX_BINS`]; 0: chosen from the count (Sturges).
    pub bins: usize,
    /// The most categories, features or nodes drawn, the rest gathered or left out.
    pub most: usize,
    pub title: Option<String>,
    /// Light text on a dark ground.
    pub dark: bool,
    /// The colours, from [`PALETTES`].
    pub palette: String,
    /// A chart in three dimensions turned about its upright axis and tilted to the eye, in degrees.
    pub turn: f64,
    pub tilt: f64,
    /// A surface's mesh, a scatter's fitted plane, a pie's slices pulled apart.
    pub mesh: bool,
    /// On the floor: a surface's contours, a scatter's feet, a path's shadow.
    pub contours: bool,
    /// The function drawn, and how far from nought each way.
    pub formula: String,
    pub span: f64,
    /// Drawn as journals ask: white, black axes, colours everyone can tell apart, no title, what
    /// was measured written on it.
    pub paper: bool,
    /// The axes' names, with their units, in place of the fields'.
    pub x_name: Option<String>,
    pub y_name: Option<String>,
    /// What a mean's whiskers show.
    pub whisker: Whisker,
    /// The order the categories stand in.
    pub order: Order,
    /// Each category (of each group) has one row: found when drawn.
    pub plain: bool,
    /// Colours categories have elsewhere (a map's classes), by their names in small letters: used
    /// where every one charted has one, so water is as blue in a chart as on the map.
    pub known: Vec<(String, rustgis_map::Rgba)>,
}

/// The most histogram bins.
pub const MAX_BINS: usize = 200;
/// The most features read: a sample spread evenly through bigger layers.
pub const MOST_ROWS: usize = 200_000;
/// The named palettes.
pub const PALETTES: [(&str, &[u32]); 9] = [
    // Okabe and Ito's: told apart whatever one's sight for colours.
    ("okabe", &[0x0072B2, 0xD55E00, 0x009E73, 0xE69F00, 0x56B4E9, 0xCC79A7, 0xF0E442, 0x000000]),
    ("greys", &[0x252525, 0x969696, 0x525252, 0xBDBDBD, 0x737373, 0xD9D9D9]),
    ("gallery", &[0x69b3a2, 0x404080, 0xE69F00, 0xD55E00, 0x0072B2, 0xCC79A7, 0x56B4E9, 0x009E73, 0xF0E442, 0x999999, 0x8E6C8A, 0xB15928]),
    ("viridis", &[0x440154, 0x482878, 0x3E4A89, 0x31688E, 0x26828E, 0x1F9E89, 0x35B779, 0x6DCD59, 0xB4DE2C, 0xFDE725]),
    ("magma", &[0x000004, 0x1D1147, 0x51127C, 0x822681, 0xB63679, 0xE65164, 0xFB8861, 0xFEC287, 0xFCFDBF]),
    ("set2", &[0x66C2A5, 0xFC8D62, 0x8DA0CB, 0xE78AC3, 0xA6D854, 0xFFD92F, 0xE5C494, 0xB3B3B3]),
    ("neon", &[0x22E4FF, 0xFFC83D, 0xFF2FB4, 0x4D7CFF, 0x9BFF6A, 0xB46BFF]),
    ("earth", &[0x8C510A, 0xBF812D, 0xDFC27D, 0x80CDC1, 0x35978F, 0x01665E, 0x543005, 0x003C30]),
    ("turbo", &[0x4454C4, 0xFE922A, 0x1FC8DE, 0xEA4F0D, 0x7DD14E, 0x4490FE, 0xF1CA3A, 0x990C0A]),
];

impl PlotSpec {
    pub fn new(kind: PlotKind) -> PlotSpec {
        PlotSpec {
            kind,
            x: None,
            y: None,
            group: None,
            size: None,
            value: None,
            label: None,
            source: None,
            target: None,
            fields: Vec::new(),
            stat: Stat::Count,
            bins: 0,
            most: 30,
            title: None,
            dark: false,
            palette: "gallery".into(),
            turn: 35.0,
            tilt: 28.0,
            mesh: true,
            contours: true,
            formula: formula::READY[0].1.into(),
            span: formula::READY[0].2,
            paper: false,
            x_name: None,
            y_name: None,
            whisker: Whisker::None,
            order: Order::Auto,
            plain: false,
            known: Vec::new(),
        }
    }

    /// The field in `role`.
    pub fn field(&self, role: Role) -> Option<&str> {
        match role {
            Role::X => self.x.as_deref(),
            Role::Y => self.y.as_deref(),
            Role::Group => self.group.as_deref(),
            Role::Size => self.size.as_deref(),
            Role::Value => self.value.as_deref(),
            Role::Label => self.label.as_deref(),
            Role::Source => self.source.as_deref(),
            Role::Target => self.target.as_deref(),
            Role::Fields => None,
        }
    }

    /// Whether `layer` has what the kind needs: each needed field, each field named, numeric
    /// where it must be. Errs saying what's missing.
    pub fn check(&self, layer: &Layer) -> Result<(), String> {
        let ds = &layer.dataset;
        for &(role, needed, ty) in self.kind.roles() {
            if role == Role::Fields {
                if needed && numeric_fields(layer, &self.fields).len() < 2 {
                    return Err(format!("a {} needs two or more numeric fields", self.kind.name()));
                }
                continue;
            }
            match self.field(role) {
                None if needed => return Err(format!("a {} needs a field for {}", self.kind.name(), role.name())),
                None => {}
                Some(f) => {
                    let i = ds.field_index(f).ok_or_else(|| format!("no field '{f}' in '{}'", layer.name))?;
                    if ty == '#' && !ds.fields.get(i).is_some_and(|f| f.ty.is_numeric()) {
                        return Err(format!("{} takes a numeric field: '{f}' isn't", role.name()));
                    }
                }
            }
        }
        for f in &self.fields {
            if ds.field_index(f).is_none() {
                return Err(format!("no field '{f}' in '{}'", layer.name));
            }
        }
        Ok(())
    }

    fn colors(&self) -> Vec<Rgba> {
        // The gallery's own colours aren't all told apart by everyone.
        let name = if self.paper && self.palette == "gallery" { "okabe" } else { self.palette.as_str() };
        let named = |n: &str| PALETTES.iter().find(|p| p.0.eq_ignore_ascii_case(n)).map(|p| p.1);
        let p = named(name).or_else(|| named("gallery")).unwrap_or(&[]);
        p.iter().map(|c| Rgba::rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8)).collect()
    }

    /// Its title: the one given, else the kind and its fields.
    pub fn heading(&self) -> String {
        if let Some(t) = &self.title {
            return t.clone();
        }
        if let (Some(a), Some(b)) = (&self.source, &self.target) {
            return format!("{}: {a} → {b}", self.kind.name());
        }
        if self.kind == PlotKind::Function3d {
            let f = self.formula.trim();
            if let Some((name, _, _)) = formula::READY.iter().find(|r| r.1 == f) {
                return (*name).to_string();
            }
            return if f.contains('=') { f.to_string() } else { format!("z = {f}") };
        }
        let mut parts: Vec<&str> = [&self.y, &self.value, &self.x, &self.source].iter().filter_map(|f| f.as_deref()).collect();
        parts.dedup();
        let of = match (parts.as_slice(), self.group.as_deref()) {
            ([], _) => String::new(),
            (p, Some(g)) => format!(": {} by {g}", p.join(" × ")),
            (p, None) => format!(": {}", p.join(" × ")),
        };
        format!("{}{of}", self.kind.name())
    }
}

/// The layer's numeric fields among `names` (all its numeric fields for none).
pub fn numeric_fields(layer: &Layer, names: &[String]) -> Vec<String> {
    let ds = &layer.dataset;
    ds.fields
        .iter()
        .filter(|f| f.ty.is_numeric() && (names.is_empty() || names.iter().any(|n| n.eq_ignore_ascii_case(&f.name))))
        .map(|f| f.name.clone())
        .collect()
}

/// A cell read from a feature: a number, a text, or none.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Num(f64),
    Text(String),
    None,
}

impl Cell {
    fn of(v: &Value) -> Cell {
        match v {
            Value::Null => Cell::None,
            Value::Int(_) | Value::Float(_) | Value::Bool(_) => v.as_f64().map_or(Cell::None, Cell::Num),
            // A date reads as days since 1970, for a time series across.
            Value::Date(_) | Value::DateTime(_) => v.temporal_key().map_or(Cell::None, |k| Cell::Num(k as f64 / 86_400_000_000.0)),
            Value::Text(t) => Cell::Text(t.clone()),
        }
    }
    pub(crate) fn num(&self) -> Option<f64> {
        match self {
            Cell::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Cell::Num(n) => Some(if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{n:.0}")
            } else {
                // A few decimals, enough to read.
                let s = format!("{n:.3}");
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }),
            Cell::Text(t) => Some(t.clone()),
            Cell::None => None,
        }
    }
}

/// The features read for a chart: a column per role named (a sample spread evenly through more
/// than [`MOST_ROWS`]).
pub(crate) struct Frame {
    pub rows: usize,
    /// Whether the layer had more rows than were read.
    pub sampled: bool,
    pub x: Vec<Cell>,
    pub y: Vec<Cell>,
    pub group: Vec<Cell>,
    pub size: Vec<Cell>,
    pub value: Vec<Cell>,
    pub label: Vec<Cell>,
    pub source: Vec<Cell>,
    pub target: Vec<Cell>,
    pub fields: Vec<(String, Vec<Cell>)>,
    /// Whether `x` holds dates (days since 1970), and whether `y` does.
    pub x_dates: bool,
    pub y_dates: bool,
    /// Where each feature is (longitude, latitude), read for a 3D chart without fields across
    /// and along.
    pub place: Vec<Option<(f64, f64)>>,
}

impl Frame {
    /// Whether every category (of every group) has one row, so a value drawn is a row's own.
    fn one_each(&self) -> bool {
        let mut seen = std::collections::HashSet::new();
        let text = |c: &[Cell], r: usize| c.get(r).and_then(Cell::text);
        !self.value.is_empty()
            && (!self.x.is_empty() || !self.y.is_empty())
            && (0..self.rows).all(|r| seen.insert((text(&self.x, r), text(&self.y, r), text(&self.group, r))))
    }

    fn read(layer: &Layer, spec: &PlotSpec) -> Frame {
        let ds = &layer.dataset;
        let n = ds.features.len();
        let step = (n as f64 / MOST_ROWS as f64).max(1.0);
        let rows: Vec<usize> = (0..n.min(MOST_ROWS)).map(|i| ((i as f64 * step) as usize).min(n.saturating_sub(1))).collect();
        let col = |f: Option<&str>| -> Vec<Cell> {
            match f.and_then(|f| ds.field_index(f)) {
                Some(i) => rows.iter().map(|&r| Cell::of(ds.value(r, i))).collect(),
                None => Vec::new(),
            }
        };
        let dates = |f: &Option<String>| {
            f.as_deref()
                .and_then(|f| ds.field_index(f))
                .and_then(|i| ds.fields.get(i))
                .is_some_and(|f| matches!(f.ty, rustgis_data::FieldType::Date | rustgis_data::FieldType::DateTime))
        };
        let wanted: Vec<String> = match spec.kind {
            PlotKind::Table if spec.fields.is_empty() => ds.fields.iter().take(6).map(|f| f.name.clone()).collect(),
            PlotKind::Table => spec.fields.clone(),
            _ if spec.kind.roles().iter().any(|r| r.0 == Role::Fields) => {
                numeric_fields(layer, &spec.fields).into_iter().take(12).collect()
            }
            _ => Vec::new(),
        };
        let placed = matches!(spec.kind, PlotKind::Surface3d | PlotKind::Scatter3d | PlotKind::Path3d);
        let place = if placed && (spec.x.is_none() || spec.y.is_none()) {
            let of = |r: usize| {
                let c = ds.geometry_to_lonlat(ds.features.geometry(r)?).ok()?.label_point()?;
                c.is_finite().then_some((c.x, c.y))
            };
            rows.iter().map(|&r| of(r)).collect()
        } else {
            Vec::new()
        };
        Frame {
            place,
            rows: rows.len(),
            sampled: n > MOST_ROWS,
            x: col(spec.x.as_deref()),
            y: col(spec.y.as_deref()),
            group: col(spec.group.as_deref()),
            size: col(spec.size.as_deref()),
            value: col(spec.value.as_deref()),
            label: col(spec.label.as_deref()),
            source: col(spec.source.as_deref()),
            target: col(spec.target.as_deref()),
            fields: wanted.iter().map(|f| (f.clone(), col(Some(f)))).collect(),
            x_dates: dates(&spec.x),
            y_dates: dates(&spec.y),
        }
    }
}

/// How a chart came out: what it left out or gathered, for the notices.
#[derive(Clone, Debug, Default)]
pub struct PlotNotes {
    /// Features read (a sample when `sampled`).
    pub rows: usize,
    pub sampled: bool,
    /// Features without the values the chart needs, left out.
    pub skipped: usize,
    /// Categories past `most`, gathered in "Other" or left out.
    pub gathered: usize,
    /// What a caption has to say of it: how many it is of, what its marks and whiskers are, a
    /// line's equation and how good it is.
    pub words: Vec<String>,
}

/// Draws `spec`'s chart of `layer` on a `width` × `height` pixel canvas at `scale` pixels to the
/// point. Errs when the layer lacks what the kind needs, or has nothing to draw.
pub fn draw(layer: &Layer, spec: &PlotSpec, canvas: &mut Canvas, scale: f32) -> Result<PlotNotes, String> {
    if layer.is_raster() {
        return Err(format!("'{}' is a raster: a chart reads a layer's features", layer.name));
    }
    spec.check(layer)?;
    // A formula's chart reads nothing.
    let frame = Frame::read(layer, spec);
    let mut notes = PlotNotes { rows: frame.rows, sampled: frame.sampled, ..Default::default() };
    if frame.rows == 0 && spec.kind != PlotKind::Function3d {
        return Err(format!("'{}' has no features to chart", layer.name));
    }
    let spec = &PlotSpec { plain: frame.one_each(), ..spec.clone() };
    let mut p = draw::Pen::new(canvas, scale, spec.dark, spec.colors());
    (p.paper, p.names) = (spec.paper, (spec.x_name.clone(), spec.y_name.clone()));
    p.known.clone_from(&spec.known);
    p.background();
    let plot = p.title(&spec.heading()).ok_or("too small a chart")?;
    kinds::draw(&mut p, plot, spec, &frame, &mut notes)?;
    if spec.kind != PlotKind::Function3d {
        let read = frame.rows.saturating_sub(notes.skipped);
        notes.words.insert(0, format!("n = {}", stats::grouped(read)));
        if notes.skipped > 0 {
            notes.words.push(format!("{} without a value left out", stats::grouped(notes.skipped)));
        }
        if notes.gathered > 0 {
            notes.words.push(format!("{} smaller categories gathered in Other or left out", stats::grouped(notes.gathered)));
        }
        if frame.sampled {
            notes.words.push(format!("a sample of {}", stats::grouped(layer.dataset.features.len())));
        }
    }
    if frame.sampled {
        p.note(&format!("a sample of {} features", frame.rows));
    }
    Ok(notes)
}

/// Draws `spec`'s chart of `layer` into a new picture `width` × `height` points at `ppp` pixels
/// to the point.
pub fn picture(layer: &Layer, spec: &PlotSpec, width: f32, height: f32, ppp: f32) -> Result<(tiny_skia::Pixmap, PlotNotes), String> {
    let (w, h) = ((width * ppp).round().clamp(16.0, 8000.0) as u32, (height * ppp).round().clamp(16.0, 8000.0) as u32);
    let mut c = Canvas::new(w, h).ok_or("too large a chart")?;
    let notes = draw(layer, spec, &mut c, ppp)?;
    Ok((c.into_pixmap(), notes))
}

#[cfg(test)]
mod tests;

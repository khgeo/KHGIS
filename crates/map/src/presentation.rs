//! Presentations: pages shown one after another, each a map view, text, an image or a video,
//! with a title, speaker notes and a duration.

use rustgis_geom::Coord;
use serde::{Deserialize, Serialize};

use crate::Rgba;

/// Most pages a presentation keeps (files are hostile).
pub const MAX_PAGES: usize = 500;
/// Longest page title, page text and speaker notes, caption and video source, in characters.
pub const MAX_TITLE: usize = 500;
pub const MAX_TEXT: usize = 20_000;
pub const MAX_CAPTION: usize = 2000;
pub const MAX_SOURCE: usize = 4000;
/// Largest base64 picture: a 16 MB file.
pub const MAX_IMAGE: usize = 22 << 20;
/// The default page: 16:9, 254 × 142.875 mm (10 × 5.625 in).
pub const WIDTH: f64 = 254.0;
pub const HEIGHT: f64 = 142.875;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Presentation {
    pub name: String,
    /// Page size in millimetres.
    pub width: f64,
    pub height: f64,
    pub pages: Vec<Page>,
}

impl Default for Presentation {
    fn default() -> Self {
        Presentation { name: "Presentation".into(), width: WIDTH, height: HEIGHT, pages: Vec::new() }
    }
}

impl Presentation {
    /// Bounds a presentation read from a file, returning counts of discarded content.
    pub fn clamp(&mut self) -> crate::content::ContentRepairs {
        let mut repairs = crate::content::ContentRepairs::default();
        let side = |v: f64, d: f64| if v.is_finite() { v.clamp(50.0, 2000.0) } else { d };
        let dimensions = (self.width, self.height);
        self.width = side(self.width, WIDTH);
        self.height = side(self.height, HEIGHT);
        repairs.settings += usize::from(dimensions.0 != self.width) + usize::from(dimensions.1 != self.height);
        repairs.cut(&mut self.name, 200);
        repairs.truncate(&mut self.pages, MAX_PAGES);
        for p in &mut self.pages {
            repairs.cut(&mut p.title, MAX_TITLE);
            repairs.cut(&mut p.notes, MAX_TEXT);
            let seconds = p.seconds;
            p.seconds = if p.seconds.is_finite() { p.seconds.clamp(0.5, 3600.0) } else { 5.0 };
            repairs.settings += usize::from(seconds != p.seconds);
            if let Some(show) = &mut p.show {
                repairs.settings += show.clamp();
            }
            match &mut p.kind {
                PageKind::Map { map, center, width_m } => {
                    repairs.cut(map, MAX_TITLE);
                    let view = (center.x, center.y, *width_m);
                    if !(center.x.is_finite() && center.y.is_finite()) {
                        *center = Coord::new(0.0, 0.0);
                    }
                    center.x = center.x.clamp(-180.0, 180.0);
                    center.y = center.y.clamp(-85.0, 85.0);
                    *width_m = if width_m.is_finite() { width_m.clamp(10.0, 4e7) } else { 4e7 };
                    repairs.settings += usize::from(view.0 != center.x) + usize::from(view.1 != center.y) + usize::from(view.2 != *width_m);
                }
                PageKind::Blank { text, .. } => repairs.cut(text, MAX_TEXT),
                // A picture too large to be one the commands accept is dropped.
                PageKind::Image { image, caption } => {
                    if image.len() > MAX_IMAGE {
                        image.clear();
                        repairs.images += 1;
                    }
                    repairs.cut(caption, MAX_CAPTION);
                }
                PageKind::Video { source, poster, caption } => {
                    repairs.cut(source, MAX_SOURCE);
                    if poster.as_ref().is_some_and(|x| x.len() > MAX_IMAGE) {
                        *poster = None;
                        repairs.images += 1;
                    }
                    repairs.cut(caption, MAX_CAPTION);
                }
            }
        }
        repairs
    }
}

/// One page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(default)]
    pub title: String,
    pub kind: PageKind,
    /// Speaker notes (not drawn).
    #[serde(default)]
    pub notes: String,
    /// How long the page shows when the presentation plays.
    #[serde(default = "five")]
    pub seconds: f64,
    /// What it shows beside its kind, which is what an older reader shows of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Show>,
}

/// Most steps of a change over time, cards on a page, and values of a card.
pub const MAX_FRAMES: usize = 200;
pub const MAX_CARDS: usize = 40;
pub const MAX_ITEMS: usize = 2_000;
/// Most rows of a table a turning chart keeps with it.
pub const MAX_TURNING: usize = 5_000;

/// A page linked to something else of the project, or that changes while it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Show {
    /// A map page whose layers change, step by step.
    Frames {
        /// The layers that take turns; the map's others show as they are.
        layers: Vec<String>,
        frames: Vec<Frame>,
        #[serde(default)]
        style: Change,
        /// The legend of what each step shows.
        #[serde(default)]
        legend: bool,
    },
    /// Charts, as the Dashboard draws them: what they last said, and the cards they come from.
    Cards {
        cards: Vec<Chart>,
        /// The same cards for each of a column's values, one after another.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<Step>,
        /// The Dashboard's own cards, and the column played: read again where they can be.
        #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
        link: serde_json::Value,
    },
    /// The first page: its title and words beside, or over, the page's map or picture. Its colours
    /// are the presentation's: the other pages' titles, rules and feet take them.
    Cover {
        #[serde(default)]
        style: Cover,
        /// Under the title: what it is about, then after an empty line who and where.
        #[serde(default)]
        text: String,
        background: Rgba,
        accent: Rgba,
    },
    /// A map layout's page.
    Layout { layout: String },
    /// A 3D chart that turns slowly in place of the page's picture of it.
    Turning {
        /// `chart.plot`'s parameters, its data with them (`layer` or `table`).
        chart: serde_json::Value,
        /// Whether it turns, or stands as its picture does.
        on: bool,
        /// How long once round takes, in seconds.
        round: f64,
    },
}

/// How a first page is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cover {
    /// Words at the left, the map or picture at the right.
    #[default]
    Split,
    /// The map or picture over the whole page, the words on a band at its foot.
    Full,
    /// Words alone, on the colour.
    Plain,
}

impl Cover {
    pub const ALL: [Cover; 3] = [Cover::Split, Cover::Full, Cover::Plain];

    pub fn code(self) -> &'static str {
        match self {
            Cover::Split => "split",
            Cover::Full => "full",
            Cover::Plain => "plain",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cover::Split => "Side by Side",
            Cover::Full => "Whole Page",
            Cover::Plain => "Words Only",
        }
    }

    pub fn from_code(c: &str) -> Option<Cover> {
        Cover::ALL.into_iter().find(|x| x.code().eq_ignore_ascii_case(c.trim()))
    }
}

/// One step of a change over time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    /// Said over the map: a year.
    pub label: String,
    /// Those of the page's layers that show.
    pub show: Vec<String>,
    /// The time slider's date, in milliseconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<f64>,
}

/// How one step gives way to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    #[default]
    Fade,
    /// The next comes in from the left, a line between them.
    Swipe,
    Cut,
}

impl Change {
    pub const ALL: [Change; 3] = [Change::Fade, Change::Swipe, Change::Cut];

    pub fn code(self) -> &'static str {
        match self {
            Change::Fade => "fade",
            Change::Swipe => "swipe",
            Change::Cut => "cut",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Change::Fade => "Fade",
            Change::Swipe => "Swipe",
            Change::Cut => "Cut",
        }
    }

    pub fn from_code(c: &str) -> Option<Change> {
        Change::ALL.into_iter().find(|x| x.code().eq_ignore_ascii_case(c.trim()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub label: String,
    pub cards: Vec<Chart>,
}

/// A chart's values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    /// `number`, `bar`, `pie`, `line`, `table` or `map`.
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
    /// Names and values; a map's, places' codes and values.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<(String, f64)>,
    /// Columns of the page's four it takes, and whether two rows.
    pub span: u8,
    pub tall: bool,
    /// The least and greatest of the scale, one for every step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<(f64, f64)>,
    /// The item lit: a line's year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// Where each bar is while they change places, in rows; empty when they are still.
    #[serde(skip)]
    pub rows: Vec<f64>,
    /// How many bars there is room for then; 0 for as many as there are.
    #[serde(skip)]
    pub room: f64,
}

impl Show {
    /// Bounds it as a file may hold anything; how much was left out.
    fn clamp(&mut self) -> usize {
        fn short(t: &mut String) {
            if t.chars().count() > MAX_TITLE {
                *t = t.chars().take(MAX_TITLE).collect();
            }
        }
        fn charts(all: &mut Vec<Chart>) -> usize {
            let over = all.len().saturating_sub(MAX_CARDS);
            all.truncate(MAX_CARDS);
            for c in all {
                short(&mut c.title);
                short(&mut c.kind);
                c.mark.iter_mut().for_each(short);
                c.items.truncate(MAX_ITEMS);
                c.items.iter_mut().for_each(|i| short(&mut i.0));
                c.items.retain(|i| i.1.is_finite());
                c.number = c.number.filter(|n| n.is_finite());
                c.scale = c.scale.filter(|s| s.0.is_finite() && s.1.is_finite());
                c.span = c.span.clamp(1, 4);
            }
            over
        }
        match self {
            Show::Frames { layers, frames, .. } => {
                let over = frames.len().saturating_sub(MAX_FRAMES) + layers.len().saturating_sub(MAX_FRAMES);
                frames.truncate(MAX_FRAMES);
                layers.truncate(MAX_FRAMES);
                layers.iter_mut().for_each(short);
                for f in frames {
                    short(&mut f.label);
                    f.show.truncate(MAX_FRAMES);
                    f.show.iter_mut().for_each(short);
                    f.date = f.date.filter(|d| d.is_finite());
                }
                over
            }
            Show::Cards { cards, steps, .. } => {
                let mut over = charts(cards) + steps.len().saturating_sub(MAX_FRAMES);
                steps.truncate(MAX_FRAMES);
                for s in steps {
                    short(&mut s.label);
                    over += charts(&mut s.cards);
                }
                over
            }
            Show::Layout { layout } => {
                short(layout);
                0
            }
            Show::Cover { text, .. } => {
                let over = text.chars().count().saturating_sub(MAX_TEXT);
                if over > 0 {
                    *text = text.chars().take(MAX_TEXT).collect();
                }
                usize::from(over > 0)
            }
            Show::Turning { chart, round, .. } => {
                *round = if round.is_finite() { round.clamp(4.0, 120.0) } else { 20.0 };
                let rows = chart["table"]["rows"].as_array().map_or(0, Vec::len);
                if rows > MAX_TURNING {
                    // Its picture stands in its place.
                    *chart = serde_json::Value::Null;
                }
                usize::from(rows > MAX_TURNING)
            }
        }
    }

    /// How many steps it shows, one after another.
    pub fn steps(&self) -> usize {
        match self {
            Show::Frames { frames, .. } => frames.len().max(1),
            Show::Cards { steps, .. } => steps.len().max(1),
            Show::Layout { .. } | Show::Turning { .. } | Show::Cover { .. } => 1,
        }
    }
}

fn five() -> f64 {
    5.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PageKind {
    /// A map at a place: its centre (longitude/latitude) and the ground width shown, in metres.
    #[serde(rename_all = "camelCase")]
    Map { map: String, center: Coord, width_m: f64 },
    /// Text on a coloured page.
    Blank {
        #[serde(default)]
        text: String,
        background: Rgba,
    },
    /// A picture (base64 PNG/JPEG) with a caption.
    Image {
        image: String,
        #[serde(default)]
        caption: String,
    },
    /// A video (a file path or URL), shown by its poster picture until played.
    Video {
        source: String,
        #[serde(default)]
        poster: Option<String>,
        #[serde(default)]
        caption: String,
    },
}

impl PageKind {
    pub fn code(&self) -> &'static str {
        match self {
            PageKind::Map { .. } => "map",
            PageKind::Blank { .. } => "blank",
            PageKind::Image { .. } => "image",
            PageKind::Video { .. } => "video",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_and_round_trips() {
        let mut p = Presentation {
            width: f64::NAN,
            pages: vec![Page {
                title: "Rome".into(),
                kind: PageKind::Map { map: "World".into(), center: Coord::new(f64::NAN, 95.0), width_m: -1.0 },
                notes: String::new(),
                seconds: f64::INFINITY,
                show: None,
            }],
            ..Presentation::default()
        };
        p.pages.push(Page {
            title: String::new(),
            kind: PageKind::Video { source: "v".repeat(MAX_SOURCE + 9), poster: Some("x".repeat(MAX_IMAGE + 1)), caption: String::new() },
            notes: String::new(),
            seconds: 5.0,
            show: Some(Show::Frames {
                layers: vec!["L".into()],
                frames: vec![Frame::default(); MAX_FRAMES + 3],
                style: Change::Swipe,
                legend: true,
            }),
        });
        let repairs = p.clamp();
        assert_eq!((repairs.text, repairs.images), (1, 1));
        assert_eq!(p.pages[1].show.as_ref().map(Show::steps), Some(MAX_FRAMES));
        assert!(
            matches!(&p.pages[1].kind, PageKind::Video { source, poster: None, .. } if source.len() == MAX_SOURCE),
            "long sources are cut and oversized posters dropped"
        );
        assert_eq!(p.width, WIDTH);
        assert_eq!(p.pages[0].seconds, 5.0);
        assert!(matches!(p.pages[0].kind, PageKind::Map { center, width_m, .. } if center.y == 0.0 && width_m == 10.0));
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Presentation>(&json).unwrap(), p);
    }
}

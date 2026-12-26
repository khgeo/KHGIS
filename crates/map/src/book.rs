//! Books: map layouts bound in order, read two facing pages at a time and printed as pages,
//! spreads or folded sheets.

use serde::{Deserialize, Serialize};

use crate::Rgba;

/// Most pages a book keeps (files are hostile).
pub const MAX_PAGES: usize = 1000;
/// Longest title of a page, in characters.
pub const MAX_TITLE: usize = 300;

/// What a page shows of its layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    #[default]
    Whole,
    /// The left or right half of a layout two pages wide, over two facing pages.
    Left,
    Right,
}

/// A page: a map layout, a page of its map series, or half of one across two pages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BookPage {
    /// The layout's name; empty for a blank page.
    pub layout: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    pub part: Part,
    /// Its name in the contents; empty, it is left out of them.
    pub title: String,
    /// Starts a chapter: stands out in the contents, and heads the pages after it.
    pub chapter: bool,
    /// Without its number and running head (a cover, a full-page picture).
    pub plain: bool,
}

impl BookPage {
    pub fn of(layout: impl Into<String>, title: impl Into<String>) -> BookPage {
        BookPage { layout: layout.into(), title: title.into(), ..BookPage::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Book {
    pub name: String,
    /// A page's size in millimetres.
    pub width: f64,
    pub height: f64,
    pub pages: Vec<BookPage>,
    /// Page numbers at the outer corners of the foot.
    pub numbers: bool,
    /// The book's name over left pages and the chapter's over right ones.
    pub heads: bool,
    /// The colour of its numbers, heads and the pages made for it.
    pub accent: Rgba,
}

impl Default for Book {
    fn default() -> Self {
        Book {
            name: "Map Book".into(),
            width: 210.0,
            height: 297.0,
            pages: Vec::new(),
            numbers: true,
            heads: true,
            accent: Rgba::rgb(0x1B, 0x4D, 0x6B),
        }
    }
}

impl Book {
    /// Bounds a book read from a file, returning counts of discarded content.
    pub fn clamp(&mut self) -> crate::content::ContentRepairs {
        let mut repairs = crate::content::ContentRepairs::default();
        let side = |v: f64, d: f64| if v.is_finite() { v.clamp(20.0, 2000.0) } else { d };
        let given = (self.width, self.height);
        (self.width, self.height) = (side(self.width, 210.0), side(self.height, 297.0));
        repairs.settings += usize::from(given.0 != self.width) + usize::from(given.1 != self.height);
        repairs.cut(&mut self.name, 200);
        repairs.truncate(&mut self.pages, MAX_PAGES);
        for p in &mut self.pages {
            repairs.cut(&mut p.title, MAX_TITLE);
            repairs.cut(&mut p.layout, MAX_TITLE);
        }
        repairs
    }

    /// Whether page `i` (from 0) lies on the left of the open book: the cover is alone on the
    /// right, then pages two by two.
    pub fn on_left(i: usize) -> bool {
        i % 2 == 1
    }

    /// The openings: the pages seen together, left and right. The first is the cover alone, and
    /// the last may be the back cover alone.
    pub fn opening(&self, k: usize) -> (Option<usize>, Option<usize>) {
        let n = self.pages.len();
        let right = 2 * k;
        (right.checked_sub(1).filter(|i| *i < n), Some(right).filter(|i| *i < n))
    }

    pub fn openings(&self) -> usize {
        self.pages.len() / 2 + 1 - usize::from(self.pages.is_empty())
    }

    /// The name of the last chapter begun by page `i`.
    pub fn chapter_at(&self, i: usize) -> Option<&str> {
        self.pages.iter().take(i + 1).rev().find(|p| p.chapter && !p.title.is_empty()).map(|p| p.title.as_str())
    }

    /// A page two wide is on facing pages only from a left one: blank pages go in before those
    /// that aren't, and a half left alone is dropped. How many pages were added or dropped.
    pub fn settle(&mut self) -> usize {
        let mut out: Vec<BookPage> = Vec::with_capacity(self.pages.len());
        let mut changed = 0;
        let mut rest = std::mem::take(&mut self.pages).into_iter().peekable();
        while let Some(p) = rest.next() {
            match p.part {
                Part::Whole => out.push(p),
                Part::Left if rest.peek().is_some_and(|q| q.part == Part::Right && q.layout == p.layout && q.row == p.row) => {
                    if !Self::on_left(out.len()) {
                        // A blank put in before is of no use on the other side.
                        if out.last().is_some_and(|b| b.layout.is_empty() && b.title.is_empty()) && out.len() > 1 {
                            out.pop();
                        } else {
                            out.push(BookPage::default());
                        }
                        changed += 1;
                    }
                    out.push(p);
                    out.extend(rest.next());
                }
                Part::Left | Part::Right => changed += 1,
            }
        }
        self.pages = out;
        changed
    }
}

/// The sheets of a folded booklet of `n` pages, printed on both sides: each side's left and right
/// page (none: blank), front then back, for a printer that turns the sheet over its short edge.
/// `section` pages a section (a multiple of four) for a thick book sewn or glued by sections;
/// 0 for one booklet, stapled in its fold.
pub fn booklet(n: usize, section: usize) -> Vec<[Option<usize>; 2]> {
    let full = n.div_ceil(4) * 4;
    let each = if section == 0 { full } else { section.div_ceil(4) * 4 };
    let mut out = Vec::new();
    let mut from = 0;
    while from < full {
        let m = each.min(full - from);
        let at = |k: usize| Some(from + k).filter(|i| *i < n);
        for s in 0..m / 4 {
            out.push([at(m - 1 - 2 * s), at(2 * s)]);
            out.push([at(2 * s + 1), at(m - 2 - 2 * s)]);
        }
        from += m;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_booklet_folds_into_order() {
        assert_eq!(booklet(8, 0), [[Some(7), Some(0)], [Some(1), Some(6)], [Some(5), Some(2)], [Some(3), Some(4)]]);
        // Short of a sheet, its last pages are blank; by sections, each folds by itself.
        assert_eq!(booklet(3, 0), [[None, Some(0)], [Some(1), Some(2)]]);
        assert_eq!(booklet(8, 4), [[Some(3), Some(0)], [Some(1), Some(2)], [Some(7), Some(4)], [Some(5), Some(6)]]);
        assert!(booklet(0, 0).is_empty());
    }

    #[test]
    fn a_page_two_wide_lies_open() {
        let half = |part| BookPage { part, ..BookPage::of("Wide", "") };
        let mut b =
            Book { pages: vec![BookPage::of("Cover", ""), BookPage::of("A", "A"), half(Part::Left), half(Part::Right)], ..Book::default() };
        assert_eq!(b.settle(), 1);
        assert_eq!((b.pages.len(), b.pages[2].layout.as_str(), b.pages[3].part), (5, "", Part::Left));
        assert_eq!(b.opening(0), (None, Some(0)));
        assert_eq!(b.opening(2), (Some(3), Some(4)));
        // The page before taken out, the blank goes with it.
        b.pages.remove(1);
        b.settle();
        assert_eq!(b.pages.iter().map(|p| p.part).collect::<Vec<_>>(), [Part::Whole, Part::Left, Part::Right]);
        b.pages.remove(1);
        assert_eq!((b.settle(), b.pages.len()), (1, 1));
        assert_eq!(b.openings(), 1);
    }
}

//! Layouts of several pages. Each page is a layout of its own (its size, its elements), kept with
//! the others under one name ([`Layout::pages_of`]) and shown as one tab: so every command that
//! works on a layout works on a page. The pages follow in the order the project holds them, the
//! first under the layout's own name.

use super::*;
use crate::cmd::uint;

/// Where layout `li`'s pages are among the project's, in order: itself alone when it has one page.
pub fn pages_of(s: &Session, li: usize) -> Vec<usize> {
    let ls = &s.project.layouts;
    match ls.get(li).and_then(|l| l.pages_of.as_deref()) {
        Some(of) => (0..ls.len()).filter(|i| ls[*i].pages_of.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(of))).collect(),
        None => vec![li],
    }
}

/// How many pages come before layout `li` and how many there are in all, a map series counting a
/// page a row.
fn counted(s: &Session, li: usize) -> (usize, usize) {
    let all = pages_of(s, li);
    if all.len() < 2 {
        return (0, series_info(s, li, 0).map_or(1, |i| i.0));
    }
    let count = |i: usize| series_info(s, i, 0).map_or(1, |x| x.0.max(1));
    let before = all.iter().take_while(|i| **i != li).map(|i| count(*i)).sum();
    (before, all.iter().map(|i| count(*i)).sum())
}

/// What `{page}`, `{pages}` and `{pageName}` say on layout `li`, its map series (if it has one)
/// at `row`.
pub fn page_info(s: &Session, li: usize, row: usize) -> rustgis_render::layout::PageInfo {
    let (before, pages) = counted(s, li);
    let page_name = series_info(s, li, row).map(|i| i.1).unwrap_or_default();
    rustgis_render::layout::PageInfo { page: before + row + 1, pages, page_name }
}

/// A page's name: the first has the layout's own.
fn page_name(of: &str, k: usize) -> String {
    if k == 0 { of.to_string() } else { format!("{of}, page {}", k + 1) }
}

/// Names the pages at `all` after their place in the layout `of`, whatever shows them (books,
/// presentations) following; one page left is a plain layout again.
pub(in crate::cmd::layout) fn settle(s: &mut Session, all: &[usize], of: &str) {
    // The layout's name, free of any other layout's.
    let of = numbered(of, |n| {
        let taken = |x: &str| s.project.layouts.iter().enumerate().any(|(j, l)| !all.contains(&j) && l.name.eq_ignore_ascii_case(x));
        taken(n) || (1..all.len()).any(|k| taken(&page_name(n, k)))
    });
    let mut renamed = Vec::new();
    for (k, i) in all.iter().enumerate() {
        if let Some(l) = s.project.layouts.get_mut(*i) {
            let name = page_name(&of, k);
            l.pages_of = (all.len() > 1).then(|| of.clone());
            let old = std::mem::replace(&mut l.name, name.clone());
            if old != name {
                renamed.push((old, name));
            }
        }
    }
    follow_names(s, &renamed);
}

/// Points what shows layouts by name (presentations' and books' pages) at their new ones, all at
/// once: two pages may have swapped names.
pub(in crate::cmd::layout) fn follow_names(s: &mut Session, renamed: &[(String, String)]) {
    use rustgis_map::presentation::{PageKind, Show};
    let new = |old: &str| renamed.iter().find(|r| r.0.eq_ignore_ascii_case(old)).map(|r| r.1.clone());
    for page in s.project.presentations.iter_mut().flat_map(|x| &mut x.pages) {
        if let Some(Show::Layout { layout }) = &mut page.show
            && let Some(name) = new(layout)
        {
            if let PageKind::Blank { text, .. } = &mut page.kind
                && text.eq_ignore_ascii_case(layout)
            {
                text.clone_from(&name);
            }
            *layout = name;
        }
    }
    for page in s.project.books.iter_mut().flat_map(|x| &mut x.pages) {
        if let Some(name) = new(&page.layout) {
            page.layout = name;
        }
    }
}

/// The room left for `n` more layouts, or why there is none.
fn room(s: &Session, n: usize) -> Result<(), String> {
    match s.project.layouts.len() + n <= crate::project::MAX_LAYOUTS {
        true => Ok(()),
        false => Err(format!("a project holds at most {} layouts and pages; remove one first", crate::project::MAX_LAYOUTS)),
    }
}

/// The layout's name whose page `li` is.
fn title(s: &Session, li: usize) -> Result<String, String> {
    s.project.layouts.get(li).map(|l| l.title().to_string()).ok_or_else(|| "open a layout first".into())
}

/// `layout.addPage`.
pub(in crate::cmd::layout) fn add_page(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let of = title(s, li)?;
    let count = uint(p, "count").map_or(1, |n| n.clamp(1, 100) as usize);
    room(s, count)?;
    let now = s.project.layouts.get(li).ok_or("no layout")?;
    let (w, h) = page_size(p, Some((now.width, now.height)))?;
    let with = ps(p, "with").unwrap_or("nothing").to_ascii_lowercase();
    let mut page = match with.as_str() {
        "copy" => {
            let mut l = now.clone();
            l.series = None;
            l
        }
        "nothing" | "map" => {
            let mut l = Layout::new("", w, h);
            (l.decimal_comma, l.paper) = (now.decimal_comma, now.paper);
            l
        }
        o => return Err(format!("unknown \"with\" '{o}' (nothing, map, copy)")),
    };
    (page.width, page.height) = (w, h);
    // After the page given, or at a place among them.
    let all = pages_of(s, li);
    let after = match uint(p, "at") {
        Some(n) => usize::try_from(n).unwrap_or(usize::MAX).clamp(1, all.len() + 1) - 1,
        None => all.iter().position(|i| *i == li).map_or(all.len(), |k| k + 1),
    };
    let at = match after.checked_sub(1).and_then(|k| all.get(k)) {
        Some(i) => i + 1,
        None => all.first().copied().unwrap_or(li),
    };
    for k in 0..count {
        let mut l = page.clone();
        l.renew_instance_id();
        l.pages_of = Some(of.clone());
        s.project.layouts.insert(at + k, l);
    }
    if let Some(l) = s.project.layouts.get_mut(if at <= li { li + count } else { li }) {
        l.pages_of = Some(of.clone());
    }
    let all = pages_of(s, at);
    settle(s, &all, &of);
    s.active_layout = Some(at);
    if with == "map" {
        // The map in view, as large as the page allows.
        let m = (w.min(h) * 0.05).max(5.0);
        for k in 0..count {
            s.run("layout.addFrame", &json!({"layout": at + k, "x": m, "y": m, "w": w - 2.0 * m, "h": h - 2.0 * m}))?;
        }
        s.active_layout = Some(at);
    }
    said(s, at)
}

/// A page's answer: its place among the layouts, its number and how many there are.
fn said(s: &Session, li: usize) -> CmdResult {
    let all = pages_of(s, li);
    let page = all.iter().position(|i| *i == li).map_or(1, |k| k + 1);
    let l = s.project.layouts.get(li).ok_or("no layout")?;
    Ok(json!({"layout": li, "name": l.name, "page": page, "pages": all.len()}))
}

/// `layout.goToPage`.
pub(in crate::cmd::layout) fn go_to_page(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    let k = uint(p, "page").ok_or("page is a page's number, from 1")?;
    let to = usize::try_from(k).ok().and_then(|k| all.get(k.checked_sub(1)?)).copied();
    let to = to.ok_or_else(|| format!("the layout has {} page(s)", all.len()))?;
    s.active_layout = Some(to);
    said(s, to)
}

/// `layout.movePage`: the pages change places among the places they have.
pub(in crate::cmd::layout) fn move_page(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    let from = all.iter().position(|i| *i == li).ok_or("no such page")?;
    let to = uint(p, "to").ok_or("to is a page's number, from 1")?;
    let to = usize::try_from(to).unwrap_or(usize::MAX).clamp(1, all.len()) - 1;
    if to == from {
        s.request_only = true;
        return said(s, li);
    }
    let of = title(s, li)?;
    let step: isize = if to > from { 1 } else { -1 };
    let mut k = from;
    while k != to {
        let next = k.wrapping_add_signed(step);
        s.project.layouts.swap(all[k], all[next]);
        k = next;
    }
    settle(s, &all, &of);
    s.active_layout = Some(all[to]);
    said(s, all[to])
}

/// `layout.removePage`.
pub(in crate::cmd::layout) fn remove_page(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    if all.len() < 2 {
        return Err("a layout keeps at least one page; delete the layout instead".into());
    }
    let of = title(s, li)?;
    let k = all.iter().position(|i| *i == li).unwrap_or(0);
    take_out(s, &[li]);
    let left: Vec<usize> = all.iter().filter(|i| **i != li).map(|i| i - usize::from(*i > li)).collect();
    settle(s, &left, &of);
    let open = left[k.min(left.len() - 1)];
    s.active_layout = Some(open);
    said(s, open)
}

/// Takes layouts out of the project, with the books' pages that showed them; the open one stays
/// open if it is not among them.
pub(in crate::cmd::layout) fn take_out(s: &mut Session, which: &[usize]) {
    let mut which = which.to_vec();
    which.sort_unstable();
    for i in which.iter().rev() {
        if *i >= s.project.layouts.len() {
            continue;
        }
        let gone = s.project.layouts.remove(*i).name;
        for book in &mut s.project.books {
            book.pages.retain(|x| x.layout.is_empty() || !x.layout.eq_ignore_ascii_case(&gone));
            book.settle();
        }
        s.active_layout = match s.active_layout {
            Some(a) if a > *i => Some(a - 1),
            Some(a) if a < *i => Some(a),
            _ => None,
        };
    }
}

/// `layout.splitPage`: a page as a layout of its own.
pub(in crate::cmd::layout) fn split_page(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    if all.len() < 2 {
        return Err("it is a layout of its own already".into());
    }
    let of = title(s, li)?;
    if let Some(l) = s.project.layouts.get_mut(li) {
        l.pages_of = None;
        // Named past the pages, for them to be named first.
        l.name = format!("{of} \u{1}");
    }
    let left: Vec<usize> = all.into_iter().filter(|i| *i != li).collect();
    settle(s, &left, &of);
    settle(s, &[li], &of);
    s.active_layout = Some(li);
    said(s, li)
}

/// `layout.joinPages`: other layouts, with all their pages, as pages after this one's.
pub(in crate::cmd::layout) fn join_pages(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let of = title(s, li)?;
    let mine = pages_of(s, li);
    let names: Vec<&str> = match p.get("add") {
        Some(Value::String(n)) => vec![n.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => return Err("add is a layout's name, or a list of them".into()),
    };
    let mut more = Vec::new();
    for n in names {
        let i = index(s, &json!({"layout": n}))?;
        for k in pages_of(s, i) {
            if !mine.contains(&k) && !more.contains(&k) {
                more.push(k);
            }
        }
    }
    if more.is_empty() {
        return Err("give a layout that isn't one of its pages already".into());
    }
    // Taken out and put after its last page, in the order given.
    let open = s.project.layouts.get(li).map(Layout::instance_id);
    let taken: Vec<Layout> = more.iter().filter_map(|i| s.project.layouts.get(*i).cloned()).collect();
    let mut old = more.clone();
    old.sort_unstable();
    for i in old.iter().rev() {
        s.project.layouts.remove(*i);
    }
    let last = mine.last().copied().unwrap_or(li);
    let at = last - old.iter().filter(|i| **i < last).count() + 1;
    for (k, mut l) in taken.into_iter().enumerate() {
        l.pages_of = Some(of.clone());
        s.project.layouts.insert(at + k, l);
    }
    let li = s.project.layouts.iter().position(|l| Some(l.instance_id()) == open).ok_or("no layout")?;
    if let Some(l) = s.project.layouts.get_mut(li) {
        l.pages_of = Some(of.clone());
    }
    let all = pages_of(s, li);
    settle(s, &all, &of);
    s.active_layout = Some(li);
    said(s, li)
}

/// `layout.repeatElement`: elements put on the other pages where they are on this one, in place of
/// those of the same name and kind there, so repeating again brings the pages up to date.
pub(in crate::cmd::layout) fn repeat_element(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    if all.len() < 2 {
        return Err("the layout has one page: add another first".into());
    }
    let ids: Vec<u32> = match p.get("elements").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).filter_map(|v| u32::try_from(v).ok()).collect(),
        None => vec![element_id(p)?],
    };
    let to: Vec<usize> = match p.get("pages") {
        None | Some(Value::Null) => all.iter().copied().filter(|i| *i != li).collect(),
        Some(Value::Array(a)) => {
            let page = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| all.get(n.checked_sub(1)?)).copied();
            let to = a.iter().map(|v| page(v).ok_or_else(|| format!("the layout has {} pages, not a page {v}", all.len())));
            to.collect::<Result<Vec<_>, _>>()?.into_iter().filter(|i| *i != li).collect()
        }
        Some(_) => return Err("pages is a list of pages' numbers, from 1".into()),
    };
    let from = s.project.layouts.get(li).ok_or("no layout")?.clone();
    let items: Vec<&rustgis_map::layout::Element> = from.elements.iter().filter(|e| ids.contains(&e.id)).collect();
    if items.is_empty() {
        return Err("no such element".into());
    }
    let (mut put, mut left) = (0usize, 0usize);
    for i in &to {
        let Some(l) = s.project.layouts.get_mut(*i) else { continue };
        for e in &items {
            let mut kind = e.kind.clone();
            // What belongs to a map frame goes with the frame of the same name there, or the first.
            if let Some(frame) = e.kind.frame() {
                let name = from.element(frame).map(|f| f.name.as_str());
                let frames = || l.elements.iter().filter(|x| matches!(x.kind, ElementKind::MapFrame { .. }));
                let there = frames().find(|x| Some(x.name.as_str()) == name).or_else(|| frames().next()).map(|x| x.id);
                // (One repeated with it is there already, put before what belongs to it.)
                match there {
                    Some(id) => kind.set_frame(id),
                    None => {
                        left += 1;
                        continue;
                    }
                }
            }
            let same =
                |x: &rustgis_map::layout::Element| x.name == e.name && std::mem::discriminant(&x.kind) == std::mem::discriminant(&e.kind);
            let id = match l.elements.iter().find(|x| same(x)).map(|x| x.id) {
                Some(id) => id,
                None => l.add(e.name.clone(), (e.x, e.y, e.w, e.h), kind.clone()),
            };
            if let Some(x) = l.element_mut(id) {
                let layers = (x.id, x.group);
                *x = rustgis_map::layout::Element { kind, ..(*e).clone() };
                (x.id, x.group) = layers;
            }
            put += 1;
        }
    }
    if left > 0 {
        s.notify(format!("{left} item(s) weren't repeated: they belong to a map frame, and those pages have none"), false);
    }
    Ok(json!({"pages": to.len(), "put": put, "left": left}))
}

/// `layout.pageNumbers`: a text saying the page's number, on every page.
pub(in crate::cmd::layout) fn page_numbers(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let all = pages_of(s, li);
    const NAME: &str = "Page Number";
    let off = b(p, "on") == Some(false);
    let text = ps(p, "text").unwrap_or("{page} / {pages}").to_string();
    let size = f(p, "size").unwrap_or(9.0);
    if !(4.0..=72.0).contains(&size) {
        return Err("size is 4 to 72 points".into());
    }
    let place = ps(p, "place").unwrap_or("bottom").to_ascii_lowercase();
    let (top, align) = match place.as_str() {
        "bottom" => (false, TextAlign::Center),
        "bottom-left" => (false, TextAlign::Left),
        "bottom-right" => (false, TextAlign::Right),
        "top" => (true, TextAlign::Center),
        "top-left" => (true, TextAlign::Left),
        "top-right" => (true, TextAlign::Right),
        o => return Err(format!("unknown place '{o}' (bottom, bottom-left, bottom-right, top, top-left, top-right)")),
    };
    // From the page given on: a cover goes without.
    let from = uint(p, "from").map_or(1, |n| n.max(1)) as usize;
    for (k, i) in all.iter().enumerate() {
        let Some(l) = s.project.layouts.get_mut(*i) else { continue };
        l.elements.retain(|e| !(e.name == NAME && matches!(e.kind, ElementKind::Text { .. })));
        if off || k + 1 < from {
            continue;
        }
        let (w, h) = (l.width, l.height);
        let (m, tall) = ((w.min(h) * 0.04).max(4.0), size * 0.55);
        let ink = if l.paper.is_some_and(|c| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b()) < 330) { 0xEE } else { 0x44 };
        let mut kind = ElementKind::text(text.as_str(), size, Rgba::rgb(ink, ink, ink), false);
        if let ElementKind::Text { align: a, .. } = &mut kind {
            *a = align;
        }
        l.add(NAME, (m, if top { m * 0.4 } else { h - m * 0.4 - tall }, w - 2.0 * m, tall), kind);
    }
    Ok(json!({"pages": all.len(), "on": !off}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &Session) -> Vec<String> {
        s.project.layouts.iter().map(|l| l.name.clone()).collect()
    }

    /// A project with a layout "Sheet" beside another, "Other".
    fn two() -> Session {
        let mut s = Session::new(crate::Project::default());
        s.run("layout.new", &json!({"template": "blank", "name": "Other"})).unwrap();
        s.run("layout.new", &json!({"template": "blank", "name": "Sheet"})).unwrap();
        s
    }

    #[test]
    fn pages_are_added_moved_and_removed() {
        let mut s = two();
        let r = s.run("layout.addPage", &json!({})).unwrap();
        assert_eq!(r, json!({"layout": 2, "name": "Sheet, page 2", "page": 2, "pages": 2}));
        // A map's page, portrait, between them.
        let r = s.run("layout.addPage", &json!({"at": 2, "with": "map", "orientation": "portrait"})).unwrap();
        assert_eq!((r["page"].as_u64(), r["pages"].as_u64()), (Some(2), Some(3)));
        assert_eq!(names(&s), ["Other", "Sheet", "Sheet, page 2", "Sheet, page 3"]);
        let l = &s.project.layouts[2];
        assert!(l.height > l.width && matches!(l.elements[0].kind, ElementKind::MapFrame { .. }));
        assert_eq!(page_info(&s, 2, 0).page, 2);
        assert_eq!(page_info(&s, 2, 0).pages, 3);
        assert_eq!((page_info(&s, 0, 0).page, page_info(&s, 0, 0).pages), (1, 1));
        // The map's page first: it takes the layout's name.
        s.run("layout.movePage", &json!({"to": 1})).unwrap();
        assert_eq!(names(&s), ["Other", "Sheet", "Sheet, page 2", "Sheet, page 3"]);
        assert_eq!((s.project.layouts[1].elements.len(), s.active_layout), (1, Some(1)));
        s.run("layout.goToPage", &json!({"page": 3})).unwrap();
        s.run("layout.removePage", &json!({})).unwrap();
        assert_eq!((names(&s), s.active_layout), (vec!["Other".into(), "Sheet".into(), "Sheet, page 2".into()], Some(2)));
        // One page left is a plain layout; it keeps that one.
        s.run("layout.removePage", &json!({})).unwrap();
        assert_eq!((names(&s), s.project.layouts[1].pages_of.clone()), (vec!["Other".into(), "Sheet".into()], None));
        assert!(s.run("layout.removePage", &json!({})).unwrap_err().contains("at least one page"));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(names(&s).len(), 3);
    }

    #[test]
    fn a_layout_is_renamed_copied_moved_and_removed_with_its_pages() {
        let mut s = two();
        s.run("layout.addPage", &json!({"count": 2})).unwrap();
        s.run("layout.rename", &json!({"layout": "Sheet, page 2", "newName": "Atlas"})).unwrap();
        assert_eq!(names(&s), ["Other", "Atlas", "Atlas, page 2", "Atlas, page 3"]);
        s.run("layout.duplicate", &json!({"layout": "Atlas"})).unwrap();
        assert_eq!(s.project.layouts.len(), 7);
        let copy = s.project.layouts[4].name.clone();
        assert_ne!(copy, "Atlas");
        assert_eq!(names(&s)[5..], [format!("{copy}, page 2"), format!("{copy}, page 3")]);
        assert_eq!((pages_of(&s, 1), pages_of(&s, 6)), (vec![1, 2, 3], vec![4, 5, 6]));
        s.run("layout.move", &json!({"name": "Atlas", "to": 0})).unwrap();
        assert_eq!(names(&s)[..4], ["Atlas", "Atlas, page 2", "Atlas, page 3", "Other"]);
        s.run("layout.move", &json!({"name": "Atlas", "to": 3})).unwrap();
        assert_eq!(names(&s)[..4], ["Other", "Atlas", "Atlas, page 2", "Atlas, page 3"]);
        s.run("layout.remove", &json!({"name": "Atlas"})).unwrap();
        assert_eq!(names(&s).len(), 4);
        assert_eq!(s.project.layouts[s.active_layout.unwrap()].name, copy);
    }

    #[test]
    fn a_page_leaves_and_layouts_join() {
        let mut s = two();
        s.run("layout.addPage", &json!({"count": 2})).unwrap();
        s.run("layout.goToPage", &json!({"page": 1})).unwrap();
        s.run("layout.splitPage", &json!({})).unwrap();
        assert_eq!(names(&s), ["Other", "Sheet 2", "Sheet", "Sheet, page 2"]);
        s.run("layout.joinPages", &json!({"layout": "Sheet", "add": ["Other", "Sheet 2"]})).unwrap();
        assert_eq!(names(&s), ["Sheet", "Sheet, page 2", "Sheet, page 3", "Sheet, page 4"]);
        assert_eq!(s.active_layout, Some(0));
        assert!(s.run("layout.joinPages", &json!({"add": "Sheet, page 3"})).is_err());
    }

    #[test]
    fn items_repeat_and_pages_are_numbered() {
        let mut s = two();
        s.run("layout.addElement", &json!({"kind": "text", "text": "Ministry", "x": 10, "y": 5})).unwrap();
        s.run("layout.addPage", &json!({"count": 2})).unwrap();
        s.run("layout.goToPage", &json!({"page": 1})).unwrap();
        let id = s.project.layouts[1].elements[0].id;
        for _ in 0..2 {
            assert_eq!(s.run("layout.repeatElement", &json!({"element": id})).unwrap()["put"], 2);
        }
        assert!(s.project.layouts[1..].iter().all(|l| l.elements.len() == 1 && l.elements[0].x == 10.0));
        s.run("layout.pageNumbers", &json!({"from": 2, "place": "bottom-right"})).unwrap();
        assert_eq!(s.project.layouts[1..].iter().map(|l| l.elements.len()).collect::<Vec<_>>(), [1, 2, 2]);
        s.run("layout.pageNumbers", &json!({"on": false})).unwrap();
        assert!(s.project.layouts[1..].iter().all(|l| l.elements.len() == 1));
    }

    #[test]
    fn a_pdf_has_every_page_at_its_own_size() {
        let mut s = two();
        s.run("layout.addPage", &json!({"orientation": "portrait"})).unwrap();
        s.run("layout.pageNumbers", &json!({})).unwrap();
        let path = std::env::temp_dir().join(format!("rustgis-pages-{}.pdf", std::process::id()));
        let count = |s: &mut Session, all: bool| {
            s.run("layout.export", &json!({"path": path, "allPages": all, "overwrite": true})).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            text.matches("/Type /Page").count() - text.matches("/Type /Pages").count()
        };
        assert_eq!((count(&mut s, true), count(&mut s, false)), (2, 1));
        let _ = std::fs::remove_file(&path);
    }
}

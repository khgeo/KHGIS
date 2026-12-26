//! Publish › Presentation (New and Import Presentation), Publish › Page (Map, Blank, Image, Video), and
//! Publish › Save As (Presentation File) and Output (Export Presentation): presentations.

use rustgis_geom::Coord;
use rustgis_map::Rgba;
use rustgis_map::layout::{ElementKind, FrameShape, Layout};
use rustgis_map::presentation::{
    Change, Chart, Cover, MAX_CAPTION, MAX_PAGES, MAX_SOURCE, MAX_TEXT, MAX_TITLE, Page, PageKind, Presentation, Show, Step,
};
use serde_json::{Value, json};

use super::{f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// Presentation files: JSON with this extension.
pub const EXTENSION: &str = "rgispres";
/// Largest export held in memory (less in the browser).
const BUDGET: usize = if cfg!(target_arch = "wasm32") { 256 << 20 } else { 1 << 30 };

fn need_presentation(s: &Session) -> Option<&'static str> {
    if s.project.presentations.is_empty() { Some("add a presentation first (Publish › New Presentation)") } else { None }
}

/// Registers presentation actions, with public generated video labels and guarded outputs.
pub fn commands() -> Vec<C> {
    vec![
        C::new("presentation.new", "New Presentation", "Publish › Presentation", |s, p| {
            let given = super::within("name", "a presentation's name", ps(p, "name").unwrap_or("Presentation").trim(), 200)?;
            let title = page_title(ps(p, "title").unwrap_or(&s.project.name))?;
            let (name, cut) = unique_name(s, "New Presentation", "the name given", &given);
            let mut pres = Presentation { name: name.clone(), ..Presentation::default() };
            // A title page to start from.
            pres.pages.push(Page {
                title,
                kind: PageKind::Blank { text: String::new(), background: Rgba::rgb(0x1F, 0x3A, 0x5F) },
                notes: String::new(),
                seconds: 5.0,
                show: None,
            });
            if s.project.presentations.len() >= crate::project::MAX_ITEMS {
                return Err(format!("a project holds at most {} presentations", crate::project::MAX_ITEMS));
            }
            s.project.presentations.push(pres);
            let i = s.project.presentations.len() - 1;
            s.active_presentation = Some(i);
            if let Some(cut) = cut {
                s.notify(cut, false);
            }
            Ok(json!({"presentation": i, "name": name}))
        }).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"name"?, "title"?: the title page's text}"#),
        C::new("presentation.import", "Import Presentation", "Publish › Presentation", |s, p| {
            let text = super::items::read_text(p)?;
            crate::project::check_format(&text, "presentation")?;
            let mut pres: Presentation = serde_json::from_str(&text).map_err(|e| format!("not a KHGIS presentation: {e}"))?;
            let repairs = pres.clamp();
            let (name, cut) = unique_name(s, "Import Presentation", "the name from the file", &pres.name);
            pres.name = name;
            let name = pres.name.clone();
            if s.project.presentations.len() >= crate::project::MAX_ITEMS {
                return Err(format!("a project holds at most {} presentations", crate::project::MAX_ITEMS));
            }
            bring_layouts(s, &text, &mut pres)?;
            s.project.presentations.push(pres);
            let i = s.project.presentations.len() - 1;
            s.active_presentation = Some(i);
            for notice in crate::project::content_notices(repairs, &name) {
                s.notify_text(notice, false);
            }
            if let Some(cut) = cut {
                s.notify(cut, false);
            }
            say_pages_without_their_map(s, PagesOf::Presentation(i));
            // Pages often share a title's figure: each warning once, with its count of pages.
            let mut said: Vec<(String, usize)> = Vec::new();
            for k in 0..s.project.presentations[i].pages.len() {
                for w in title_statistic_notices(s, i, k) {
                    match said.iter_mut().find(|(text, _)| *text == w) {
                        Some((_, pages)) => *pages += 1,
                        None => said.push((w, 1)),
                    }
                }
            }
            for (w, pages) in said {
                s.warn(if pages > 1 { format!("{w} (in {pages} map pages)") } else { w });
            }
            Ok(json!({"presentation": i, "name": name}))
        }).roles(&[crate::ParamRole { key: "text", role: crate::Role::Document(crate::Document::Presentation) }]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .params(r#"{"path"?: "*.rgispres", "text"?: presentation JSON, "data"?: base64 file}"#),
        C::new("presentation.activate", "Open Presentation", "Browser", |s, p| {
            let i = index(s, p)?;
            s.active_presentation = Some(i);
            Ok(json!({"presentation": i}))
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .view()
        .when(need_presentation)
        .params(r#"{"presentation": name|index}"#),
        C::new("presentation.remove", "Delete Presentation", "Browser", |s, p| {
            let i = index(s, p)?;
            s.project.presentations.remove(i);
            s.active_presentation = None;
            Ok(Value::Null)
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?}"#),
        C::new("presentation.mapPage", "Map Page", "Publish › Page", |s, p| {
            let map = map_page_source(s,p)?;
            let name = map.name.clone();
            // The map view as it is now, unless a place is given.
            let c = map.center_lonlat();
            let center = Coord::new(f(p, "lon").unwrap_or(c.x).clamp(-180.0, 180.0), f(p, "lat").unwrap_or(c.y).clamp(-85.0, 85.0));
            let width_m = f(p, "widthM").unwrap_or(s.view_size.0 * map.ground_res()).clamp(10.0, 4e7);
            let title = page_title(ps(p, "title").unwrap_or(&name))?;
            let added = add_page(s, p, title, PageKind::Map { map: name, center, width_m })?;
            if let (Some(i), Some(k)) = (added["presentation"].as_u64(), added["page"].as_u64()) {
                say_title_statistics(s, i as usize, k as usize);
            }
            Ok(added)
        }).inputs(map_page_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "map"?: name (default: the active map, at its current view), "lon"?, "lat"?, "widthM"?: ground width shown (m), "title"? (a layer's figure may be written in it: {count:Layer}, {sum:Layer:field}, {mean:…}, {min:…}, {max:…}, filled in when the page is drawn; one with no figure is drawn as written, with a warning), "at"?: page index}"#),
        C::new("presentation.framesPage", "Change over Time Page", "Publish › Page", |s, p| {
            let map = map_page_source(s, p)?;
            let (layers, frames, name) = super::slides::frames(map, p.get("layers").and_then(Value::as_array), ps(p, "series"))?;
            let of = map.name.clone();
            let c = map.center_lonlat();
            let center = Coord::new(f(p, "lon").unwrap_or(c.x).clamp(-180.0, 180.0), f(p, "lat").unwrap_or(c.y).clamp(-85.0, 85.0));
            let width_m = f(p, "widthM").unwrap_or(s.view_size.0 * map.ground_res()).clamp(10.0, 4e7);
            let style = match ps(p, "style") {
                Some(c) => Change::from_code(c).ok_or("style is \"fade\", \"swipe\" or \"cut\"")?,
                None => Change::Fade,
            };
            let legend = super::b(p, "legend").unwrap_or(true) && !layers.is_empty();
            let span = match (frames.first(), frames.last()) {
                (Some(a), Some(b)) => format!("{name} {} – {}", a.label, b.label),
                _ => name,
            };
            let title = page_title(ps(p, "title").unwrap_or(span.trim()))?;
            let n = frames.len();
            // Two seconds a step, unless told.
            let seconds = f(p, "seconds").unwrap_or(n as f64 * 2.0).clamp(0.5, 3600.0);
            let mut added = add_page(s, p, title, PageKind::Map { map: of, center, width_m })?;
            showing(s, &added, Show::Frames { layers, frames, style, legend }, Some(seconds))?;
            added["frames"] = json!(n);
            Ok(added)
        }).inputs(map_page_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "map"?: name (default: the active map, at its current view), "layers"?: [names] (shown one after another, in this order), "series"?: the name layers share but for a year (LULC of "LULC 2015" and "LULC 2020"; default the longest there is, else the map's time slider), "style"?: "fade"|"swipe"|"cut", "legend"?: bool (default true), "seconds"?: for them all (default two each), "lon"?, "lat"?, "widthM"?, "title"?, "at"?: page index} → the page and how many frames"#),
        C::new("presentation.cardsPage", "Charts Page", "Publish › Page", |s, p| {
            let (cards, steps) = charts_given(p)?;
            if cards.is_empty() && steps.is_empty() {
                return Err("cards is required: the charts' values".into());
            }
            let title = page_title(ps(p, "title").unwrap_or(""))?;
            let n = steps.len();
            let link = p.get("link").cloned().unwrap_or(Value::Null);
            let kind = PageKind::Blank { text: String::new(), background: Rgba::rgb(0xFF, 0xFF, 0xFF) };
            let added = add_page(s, p, title, kind)?;
            showing(s, &added, Show::Cards { cards, steps, link }, (n > 1).then_some((n as f64 * 2.0).min(3600.0)))?;
            Ok(added)
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "cards": [{"kind": "number"|"bar"|"pie"|"line"|"table"|"map", "title", "number"?, "items"?: [[name, value]] (a map's: [a province's, district's or commune's code, value]), "span": 1 to 4 columns, "tall": bool, "scale"?: [least, greatest]}], "steps"?: [{"label", "cards"}] (shown one after another), "link"?: the Dashboard's cards they are read from, "title"?, "at"?}"#),
        C::new("presentation.coverPage", "Cover Page", "Publish › Page", |s, p| {
            let given = ps(p, "style").map(|c| Cover::from_code(c).ok_or("style is \"split\", \"full\" or \"plain\"")).transpose()?;
            let title = page_title(ps(p, "title").unwrap_or(&s.project.name))?;
            let text = super::within("text", "a page's text", ps(p, "text").unwrap_or(""), MAX_TEXT)?;
            let background = super::layout::color(p, "background", Rgba::rgb(0x12, 0x2B, 0x45))?;
            let accent = super::layout::color(p, "accent", Rgba::rgb(0xF2, 0xA5, 0x41))?;
            let map = map_page_source(s, p)?;
            // A picture given, or the map as it is in view; words alone where there is neither.
            let picture = ["image", "path", "data"].iter().any(|k| p.get(k).is_some_and(|v| !v.is_null()));
            let empty = ps(p, "map").is_none() && !map.layers.iter().any(|l| l.visible);
            let (kind, style) = if given == Some(Cover::Plain) || (empty && !picture) {
                (PageKind::Blank { text: String::new(), background }, Cover::Plain)
            } else if picture {
                let image = match ps(p, "data") {
                    Some(d) => super::graphics::picture(&json!({"image": d}))?,
                    None => super::graphics::picture(p)?,
                };
                (PageKind::Image { image, caption: String::new() }, given.unwrap_or_default())
            } else {
                let c = map.center_lonlat();
                let center = Coord::new(f(p, "lon").unwrap_or(c.x).clamp(-180.0, 180.0), f(p, "lat").unwrap_or(c.y).clamp(-85.0, 85.0));
                let width_m = f(p, "widthM").unwrap_or(s.view_size.0 * map.ground_res()).clamp(10.0, 4e7);
                (PageKind::Map { map: map.name.clone(), center, width_m }, given.unwrap_or_default())
            };
            let mut p = p.clone();
            if p.get("at").is_none_or(Value::is_null) {
                p["at"] = json!(0);
            }
            let added = add_page(s, &p, title, kind)?;
            showing(s, &added, Show::Cover { style, text, background, accent }, None)?;
            Ok(added)
        }).inputs(map_page_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .when(need_presentation)
        .params(r##"{"presentation"?, "title"?, "text"?: what it is about, then after an empty line who and where, "style"?: "split" (words beside the map)|"full" (the map over the whole page)|"plain", "map"?: name (default: the active map, at its current view), "lon"?, "lat"?, "widthM"?, "path"?: PNG/JPEG file | "image"?: base64 | "data"?: base64 (a picture in the map's place), "background"?: "#RRGGBB", "accent"?: "#RRGGBB" (the colours the other pages' titles and feet take too), "at"?: page index (default 0)}"##),
        C::new("presentation.layoutPage", "Layout Page", "Publish › Page", |s, p| {
            let name = ps(p, "layout").ok_or("layout is required")?;
            let layout = s.project.layouts.iter().find(|l| l.name.eq_ignore_ascii_case(name)).map(|l| l.name.clone()).ok_or_else(|| format!("no layout '{name}'"))?;
            let title = page_title(ps(p, "title").unwrap_or(&layout))?;
            let kind = PageKind::Blank { text: layout.clone(), background: Rgba::rgb(0xFF, 0xFF, 0xFF) };
            let added = add_page(s, p, title, kind)?;
            showing(s, &added, Show::Layout { layout }, None)?;
            Ok(added)
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "layout": a map layout's name (drawn as it is when the page shows), "title"?, "at"?}"#),
        C::new("presentation.designPage", "Design Slide", "Presentation", design_page).inputs(page_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "page": index (its title, texts, map and picture become the items of a map layout, which the page then shows: move, mask, blend and draw on them as on any layout. A page that is one already gives its layout)}"#),
        C::new("presentation.blankPage", "Blank Page", "Publish › Page", |s, p| {
            let background = super::layout::color(p, "background", Rgba::rgb(0xFF, 0xFF, 0xFF))?;
            let text = super::within("text", "a page's text", ps(p, "text").unwrap_or(""), MAX_TEXT)?;
            add_page(s, p, page_title(ps(p, "title").unwrap_or(""))?, PageKind::Blank { text, background })
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r##"{"presentation"?, "title"?, "text"?, "background"?: "#RRGGBB"|"#RRGGBBAA", "at"?}"##),
        C::new("presentation.imagePage", "Image Page", "Publish › Page", |s, p| {
            // The texts are checked before the picture is read.
            let title = page_title(ps(p, "title").unwrap_or(""))?;
            let caption = super::within("caption", "a page's caption", ps(p, "caption").unwrap_or(""), MAX_CAPTION)?;
            // A picture opened in the browser arrives as base64 `data`.
            let image = match ps(p, "data") {
                Some(d) => super::graphics::picture(&json!({"image": d}))?,
                None => super::graphics::picture(p)?,
            };
            let chart = p.get("turning").filter(|c| c.is_object()).cloned();
            if let Some(c) = &chart
                && !super::chart::spec_of(c)?.kind.is_3d()
            {
                return Err("turning is a 3D chart's chart.plot parameters".into());
            }
            let added = add_page(s, p, title, PageKind::Image { image, caption })?;
            if let Some(chart) = chart {
                showing(s, &added, Show::Turning { chart, on: true, round: 20.0 }, Some(20.0))?;
            }
            Ok(added)
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .when(need_presentation)
        .params(r#"{"presentation"?, "path"?: PNG/JPEG file, "image"?: base64, "data"?: base64, "title"?, "caption"?, "turning"?: a 3D chart's chart.plot parameters with their layer or table (it turns slowly in the picture's place), "at"?}"#),
        C::new("presentation.videoPage", "Video Page", "Publish › Page", |s, p| {
            let source = ps(p, "source").map(str::trim).filter(|v| !v.is_empty()).ok_or("source is required (a video file or URL)")?;
            let source = super::within("source", "a video page's source", source, MAX_SOURCE)?;
            // The texts are checked before the poster is read.
            let title = match ps(p, "title") {
                Some(t) => page_title(t)?,
                None => video_label(&source),
            };
            let caption = super::within("caption", "a page's caption", ps(p, "caption").unwrap_or(""), MAX_CAPTION)?;
            let poster = match (ps(p, "poster"), ps(p, "posterImage")) {
                (Some(path), _) => Some(super::graphics::picture(&json!({"path": path}))?),
                (None, Some(b64)) => Some(super::graphics::picture(&json!({"image": b64}))?),
                (None, None) => None,
            };
            add_page(s, p, title, PageKind::Video { source, poster, caption })
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .when(need_presentation)
        .params(r#"{"presentation"?, "source": video file or URL, "poster"?: PNG/JPEG file, "posterImage"?: base64, "title"?, "caption"?, "at"?}"#),
        C::new("presentation.updatePage", "Page Properties", "Presentation", update_page).inputs(page_inputs).roles(&[]).effects(crate::policy::Effects::NONE).when(need_presentation).params(
            r##"{"presentation"?, "page": index, "title"? (a map page's title may hold a layer's figure, as mapPage's), "text"?, "caption"?, "notes"?, "seconds"?, "background"?: "#RRGGBB"|"#RRGGBBAA", "moveTo"?: index, "style"?: "fade"|"swipe"|"cut" (a change over time), "legend"?: bool (the same), "cover"?: "split"|"full"|"plain" (how a cover is laid out), "accent"?: "#RRGGBB" (a cover's), "turns"?: bool (a 3D chart that turns), "round"?: 4 to 120 seconds once round, "cards"?: a charts page's values (as cardsPage's), "steps"?: the same}"##,
        ),
        C::new("presentation.removePage", "Delete Page", "Presentation", |s, p| {
            let (i, k) = page_of(s, p)?;
            let pres = s.project.presentations.get_mut(i).ok_or("no presentation")?;
            pres.pages.remove(k);
            Ok(json!({"pages": pres.pages.len()}))
        }).inputs(page_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .when(need_presentation)
        .params(r#"{"presentation"?, "page": index}"#),
        C::new("presentation.save", "Presentation File", "Publish › Save As", |s, p| {
            super::exports::file_command(s, "presentation.save", p, |s, out| {
                let i = index(s, p)?;
                Ok(super::exports::Made::new(presentation_within(s, i, out)?, json!({"path": out.path})))
            })
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .view()
        .when(need_presentation)
        .params(r#"{"presentation"?, "path": "*.rgispres"}"#),
        C::new("presentation.export", "Export Presentation", "Publish › Output", |s, p| {
            super::exports::file_command(s, "presentation.export", p, |s, out| {
                let path = out.path;
                let i = index(s, p)?;
                let dpi = f(p, "dpi").unwrap_or(120.0).clamp(48.0, 300.0);
                let lower = path.to_ascii_lowercase();
                let format = if lower.ends_with(".html") || lower.ends_with(".htm") {
                    "html"
                } else if lower.ends_with(".png") {
                    "png"
                } else if lower.ends_with(".pdf") {
                    "pdf"
                } else {
                    return Err("export to a .pdf, .html or .png file".into());
                };
                let (bytes, pages) = export_within(s, i, format, dpi, out)?;
                let answer = json!({"path": path, "pages": pages, "bytes": bytes.len()});
                Ok(super::exports::Made::new(bytes, answer))
            })
        }).inputs(export_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .view()
        .when(need_presentation)
        .params(r#"{"presentation"?, "path": "*.pdf (a page for each step of one that changes)|*.html (a self-contained slideshow, its changes and videos played)|*.png (the first page)", "dpi"?: 48..300}"#),
    ]
}

/// Derives generated labels from the public address before extracting a path or host. User
/// titles/captions and local filenames (including '?' and '#') are data and retain their bytes.
pub(crate) fn video_label(source: &str) -> String {
    use crate::durable::{Kept, public_address};
    let clean = match public_address(source) {
        Kept::Unchanged => source.to_string(),
        Kept::Changed(s) => s,
        Kept::Withheld(_) => return "Video".into(),
    };
    let inner = crate::sources::template_archive(&clean).map_or(clean.as_str(), |(_, a)| a);
    let inner = rustgis_data::s3_address::parse(inner).ok().flatten().map_or(inner, |b| b.url);
    let inner = inner.strip_prefix(crate::render::rustgis_tiles::s3::ANONYMOUS).unwrap_or(inner);
    let remote = inner.split_once("://").filter(|(s, _)| ["http", "https", "s3"].iter().any(|p| p.eq_ignore_ascii_case(s)));
    let name = if let Some((_, rest)) = remote {
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        rest.rsplit('/').find(|s| !s.is_empty()).unwrap_or("Video")
    } else {
        inner.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(inner)
    };
    name.chars().take(200).collect()
}

/// The presentation named or numbered by `presentation`, else the active one, else the last.
fn index_input(input: &impl super::InputSource, p: &Value) -> Result<usize, String> {
    let context = input.input_context();
    let s = &context;
    let ps_ = &s.project.presentations;
    match p.get("presentation") {
        Some(Value::Number(n)) => {
            n.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|i| *i < ps_.len()).ok_or_else(|| format!("no presentation {n}"))
        }
        Some(Value::String(n)) => ps_
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(n))
            .or_else(|| n.parse::<usize>().ok().filter(|i| *i < ps_.len()))
            .ok_or_else(|| format!("no presentation named '{n}'")),
        _ => s
            .active_presentation
            .filter(|i| *i < ps_.len())
            .or(ps_.len().checked_sub(1))
            .ok_or_else(|| "no presentations yet: add one with presentation.new".to_string()),
    }
}

fn page_of(input: &impl super::InputSource, p: &Value) -> Result<(usize, usize), String> {
    let context = input.input_context();
    let s = &context;
    let i = index_input(input, p)?;
    let n = s.project.presentations.get(i).map_or(0, |x| x.pages.len());
    let k = p.get("page").and_then(Value::as_u64).and_then(|k| usize::try_from(k).ok()).ok_or("page is required")?;
    if k >= n {
        return Err(format!("no page {k}"));
    }
    Ok((i, k))
}

/// A presentation's name told apart by a number (see [`super::numbered_saying`]), with the notice to
/// give when the number cuts it.
fn unique_name(s: &Session, command: &str, whose: &str, base: &str) -> (String, Option<String>) {
    let base = base.trim();
    let base = if base.is_empty() { "Presentation" } else { base };
    let taken = |n: &str| s.project.presentations.iter().any(|r| r.name.eq_ignore_ascii_case(n));
    super::numbered_saying(command, "a presentation", whose, base, 200, taken)
}

/// A page's title of at most [`MAX_TITLE`] characters. A longer one is refused, not cut.
fn page_title(title: &str) -> Result<String, String> {
    super::within("title", "a page's title", title, MAX_TITLE)
}

/// Sets what the page just added shows, and how long.
fn showing(s: &mut Session, added: &Value, show: Show, seconds: Option<f64>) -> Result<(), String> {
    let at = |k: &str| added[k].as_u64().and_then(|n| usize::try_from(n).ok());
    let page =
        at("presentation").and_then(|i| s.project.presentations.get_mut(i)).and_then(|p| p.pages.get_mut(at("page")?)).ok_or("no page")?;
    page.show = Some(show);
    if let Some(n) = seconds {
        page.seconds = n;
    }
    // Within what a page holds, whatever was given.
    s.project.presentations.iter_mut().for_each(|p| {
        p.clamp();
    });
    Ok(())
}

fn charts_given(p: &Value) -> Result<(Vec<Chart>, Vec<Step>), String> {
    let read = |k: &str| p.get(k).cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!([]));
    let cards = serde_json::from_value(read("cards")).map_err(|e| format!("cards: {e}"))?;
    let steps = serde_json::from_value(read("steps")).map_err(|e| format!("steps: {e}"))?;
    Ok((cards, steps))
}

/// Adds a page titled `title`. The caller has checked it against [`MAX_TITLE`].
fn add_page(s: &mut Session, p: &Value, title: String, kind: PageKind) -> CmdResult {
    let i = index(s, p)?;
    let pres = s.project.presentations.get_mut(i).ok_or("no presentation")?;
    if pres.pages.len() >= MAX_PAGES {
        return Err(format!("presentations hold at most {MAX_PAGES} pages"));
    }
    let at = p.get("at").and_then(Value::as_u64).and_then(|k| usize::try_from(k).ok()).unwrap_or(pres.pages.len()).min(pres.pages.len());
    pres.pages.insert(at, Page { title, kind, notes: String::new(), seconds: 5.0, show: None });
    Ok(json!({"presentation": i, "page": at, "pages": pres.pages.len()}))
}

/// The layouts a presentation's file has for its pages, added to the project, and its pages turned to
/// the names they took.
fn bring_layouts(s: &mut Session, text: &str, pres: &mut Presentation) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct Held {
        #[serde(default)]
        layouts: Vec<Value>,
    }
    let held: Held = serde_json::from_str(text).map_err(|e| format!("not a KHGIS presentation: {e}"))?;
    let open = s.active_layout;
    let mut names = Vec::new();
    for l in held.layouts {
        let old = l["name"].as_str().unwrap_or_default().to_string();
        let made = super::layout::import(s, &l.to_string())?;
        names.push((old, made["name"].as_str().unwrap_or_default().to_string()));
    }
    s.active_layout = open;
    for p in &mut pres.pages {
        if let Some(Show::Layout { layout }) = &mut p.show
            && let Some((old, new)) = names.iter().find(|(old, _)| old.eq_ignore_ascii_case(layout))
        {
            if let PageKind::Blank { text, .. } = &mut p.kind
                && text.eq_ignore_ascii_case(old)
            {
                text.clone_from(new);
            }
            layout.clone_from(new);
        }
    }
    Ok(())
}

/// Whether a page moves as it shows (steps, a turning chart, a video): laid out as items it would
/// stand still.
pub fn moves(page: &Page) -> bool {
    let shown = page.show.as_ref().is_some_and(|w| w.steps() > 1 || matches!(w, Show::Turning { .. } | Show::Frames { .. }));
    shown || matches!(page.kind, PageKind::Video { .. })
}

/// `presentation.designPage`: the page's items as a map layout of its own, which it shows from
/// then on. What the page was stays under it, for a reader without the layout.
fn design_page(s: &mut Session, p: &Value) -> CmdResult {
    let (i, k) = page_of(s, p)?;
    let pres = s.project.presentations.get(i).ok_or("no presentation")?;
    let page = pres.pages.get(k).ok_or("no page")?;
    if let Some(Show::Layout { layout }) = &page.show
        && let Some(li) = s.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(layout))
    {
        return Ok(json!({"presentation": i, "page": k, "layout": li, "name": s.project.layouts.get(li).map(|l| &l.name), "made": false}));
    }
    if moves(page) {
        return Err("this page moves as it shows (steps, a turning chart or a video); laid out as items it would stand still".into());
    }
    if s.project.layouts.len() >= crate::project::MAX_LAYOUTS {
        return Err(format!("a project holds at most {} layouts; remove one first", crate::project::MAX_LAYOUTS));
    }
    let mut layout = page_layout(s, pres, page);
    let title = page.title.trim();
    let base = if title.is_empty() { format!("Slide {}", k + 1) } else { format!("Slide {}: {title}", k + 1) };
    // Short enough that a number still tells it from another.
    let base: String = base.chars().take(super::MAX_NAME.min(80)).collect();
    layout.name = super::numbered(base.trim(), |n| s.project.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(n)));
    let name = layout.name.clone();
    s.project.layouts.push(layout);
    let page = s.project.presentations.get_mut(i).and_then(|x| x.pages.get_mut(k)).ok_or("no page")?;
    page.show = Some(Show::Layout { layout: name.clone() });
    Ok(json!({"presentation": i, "page": k, "layout": s.project.layouts.len() - 1, "name": name, "made": true}))
}

fn update_page(s: &mut Session, p: &Value) -> CmdResult {
    let (i, k) = page_of(s, p)?;
    let background = match ps(p, "background") {
        Some(_) => Some(super::layout::color(p, "background", Rgba::rgb(0xFF, 0xFF, 0xFF))?),
        None => None,
    };
    // A text over its limit is refused, not cut, before the page changes.
    let checked = |k: &str, of: &str, limit: usize| ps(p, k).map(|t| super::within(k, of, t, limit)).transpose();
    let new_title = checked("title", "a page's title", MAX_TITLE)?;
    let new_notes = checked("notes", "a page's notes", MAX_TEXT)?;
    let new_text = checked("text", "a page's text", MAX_TEXT)?;
    let new_caption = checked("caption", "a page's caption", MAX_CAPTION)?;
    let titled = new_title.is_some();
    let style = ps(p, "style").map(|c| Change::from_code(c).ok_or("style is \"fade\", \"swipe\" or \"cut\"")).transpose()?;
    let cover = ps(p, "cover").map(|c| Cover::from_code(c).ok_or("cover is \"split\", \"full\" or \"plain\"")).transpose()?;
    let accent = match ps(p, "accent") {
        Some(_) => Some(super::layout::color(p, "accent", Rgba::rgb(0, 0, 0))?),
        None => None,
    };
    let charts = if p.get("cards").is_some() { Some(charts_given(p)?) } else { None };
    let pres = s.project.presentations.get_mut(i).ok_or("no presentation")?;
    let n = pres.pages.len();
    let page = pres.pages.get_mut(k).ok_or("no page")?;
    if let Some(t) = new_title {
        // A designed page's own title follows, where it still says what the page's did.
        if let Some(Show::Layout { layout }) = &page.show
            && let Some(l) = s.project.layouts.iter_mut().find(|l| l.name.eq_ignore_ascii_case(layout))
        {
            let old = page.title.trim();
            let titled = |e: &&mut rustgis_map::layout::Element| {
                e.name == "Title" && matches!(&e.kind, ElementKind::Text { text, .. } if text.trim() == old)
            };
            if let Some(ElementKind::Text { text, .. }) = l.elements.iter_mut().find(titled).map(|e| &mut e.kind) {
                text.clone_from(&t);
            }
        }
        page.title = t;
    }
    if let Some(t) = new_notes {
        page.notes = t;
    }
    if let Some(v) = f(p, "seconds") {
        page.seconds = v.clamp(0.5, 3600.0);
    }
    if let Some(Show::Cover { style, text, background: bg, accent: ac }) = &mut page.show {
        *style = cover.unwrap_or(*style);
        *bg = background.unwrap_or(*bg);
        *ac = accent.unwrap_or(*ac);
        if let Some(t) = &new_text {
            text.clone_from(t);
        }
    }
    match &mut page.kind {
        PageKind::Blank { text, background: bg } => {
            if let Some(t) = new_text {
                *text = t;
            }
            if let Some(c) = background {
                *bg = c;
            }
        }
        PageKind::Image { caption, .. } | PageKind::Video { caption, .. } => {
            if let Some(t) = new_caption {
                *caption = t;
            }
        }
        PageKind::Map { .. } => {}
    }
    match &mut page.show {
        Some(Show::Frames { style: now, legend, .. }) => {
            *now = style.unwrap_or(*now);
            *legend = super::b(p, "legend").unwrap_or(*legend);
        }
        Some(Show::Cards { cards, steps, .. }) => {
            if let Some((c, s)) = charts {
                (*cards, *steps) = (c, s);
            }
        }
        Some(Show::Turning { on, round, .. }) => {
            *on = super::b(p, "turns").unwrap_or(*on);
            *round = f(p, "round").map_or(*round, |v| v.clamp(4.0, 120.0));
        }
        _ => {}
    }
    let mut at = k;
    if let Some(to) = p.get("moveTo").and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok()) {
        at = to.min(n - 1);
        let page = pres.pages.remove(k);
        pres.pages.insert(at, page);
    }
    if titled {
        say_title_statistics(s, i, at);
    }
    Ok(json!({"page": at}))
}

/// Which layer statistics (#2853) in the title of the page `k` of the presentation `i` are drawn
/// as written, and what each misses: only a map page fills them in, from the map [`page_layout`]
/// draws it over. One pass over each layer the title names, as a layout text's notices make, so an
/// import makes one per map page that holds a figure.
fn title_statistic_notices(s: &Session, i: usize, k: usize) -> Vec<String> {
    let Some(page) = s.project.presentations.get(i).and_then(|p| p.pages.get(k)) else { return Vec::new() };
    let PageKind::Map { map, .. } = &page.kind else { return Vec::new() };
    rustgis_render::layout::map_statistic_notices(page_map(s, map), "the page's map", &page.title)
}

/// Warns with each of [`title_statistic_notices`] for one page.
fn say_title_statistics(s: &mut Session, i: usize, k: usize) {
    for w in title_statistic_notices(s, i, k) {
        s.warn(w);
    }
}

/// A presentation file.
pub fn presentation_file(s: &mut Session, i: usize) -> Result<Vec<u8>, String> {
    presentation_within(s, i, super::exports::Output::UNLIMITED)
}

/// [`presentation_file`] for the file `out` describes.
pub(super) fn presentation_within(s: &mut Session, i: usize, out: super::exports::Output<'_>) -> Result<Vec<u8>, String> {
    let pres = s.project.presentations.get_mut(i).ok_or("no presentation")?;
    let (bytes, report) = crate::durable::output(pres, None, |p| out.json_pretty(p))?;
    crate::durable::notify(s, &report);
    // The layouts its pages show go with it, each as a layout file.
    let shown = |p: &Page| if let Some(Show::Layout { layout }) = &p.show { Some(layout.to_lowercase()) } else { None };
    let names: std::collections::HashSet<String> =
        s.project.presentations.get(i).into_iter().flat_map(|p| &p.pages).filter_map(shown).collect();
    let mut layouts = Vec::new();
    for l in s.project.layouts.iter().filter(|l| names.contains(&l.name.to_lowercase())) {
        let file = crate::project::layout_file_within(l, out)?;
        layouts.push(serde_json::from_slice::<Value>(&file).map_err(|e| e.to_string())?);
    }
    if layouts.is_empty() {
        return Ok(bytes);
    }
    let mut whole: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    whole["layouts"] = Value::Array(layouts);
    out.json_pretty(&whole)
}

/// A page drawn as a page layout: its title across the top and its content below.
pub fn page_layout(s: &Session, pres: &Presentation, page: &Page) -> Layout {
    step_layout(s, pres, page, usize::MAX)
}

/// [`page_layout`] of a page that changes, at one of its steps (past the last: the last).
fn step_layout(s: &Session, pres: &Presentation, page: &Page, step: usize) -> Layout {
    if let Some(Show::Cover { style, text, background, accent }) = &page.show {
        return cover(s, pres, page, *style, text, (*background, *accent));
    }
    let mut l = plain_layout(s, pres, page, step);
    // The cover's colours on the pages after it.
    let first = pres.pages.first().filter(|p| !matches!(page.show, Some(Show::Layout { .. })) && !std::ptr::eq(*p, page));
    if let Some((first, colors)) = first.and_then(|p| Some((p, cover_colors(s, p)?))) {
        dressed(&mut l, page, &first.title, colors);
    }
    l
}

/// A cover's ground and accent; of one designed as a layout, those of its items made from them.
fn cover_colors(s: &Session, page: &Page) -> Option<(Rgba, Rgba)> {
    match page.show.as_ref()? {
        Show::Cover { background, accent, .. } => Some((*background, *accent)),
        Show::Layout { layout } => {
            let l = s.project.layouts.iter().find(|l| l.name.eq_ignore_ascii_case(layout))?;
            let fill = |names: &[&str]| {
                l.elements.iter().find(|e| names.contains(&e.name.as_str())).and_then(|e| match &e.kind {
                    ElementKind::Rectangle { fill, .. } => Some(*fill),
                    _ => None,
                })
            };
            Some((fill(&["Background"])?, fill(&["Accent", "Rule"])?))
        }
        _ => None,
    }
}

fn block(l: &mut Layout, name: &str, at: (f64, f64, f64, f64), fill: Rgba, radius: f64) {
    l.add(name, at, ElementKind::Rectangle { fill, outline: fill, width: 0.0, radius, dash: None });
}

/// How light a colour is, 0 to 255.
fn light(c: Rgba) -> f64 {
    0.299 * f64::from(c.r()) + 0.587 * f64::from(c.g()) + 0.114 * f64::from(c.b())
}

/// A page's title, rule and foot in the presentation's colours.
fn dressed(l: &mut Layout, page: &Page, name: &str, (ground, accent): (Rgba, Rgba)) {
    let (w, h) = (l.width, l.height);
    let m = w * 0.04;
    let dark_page = matches!((&page.kind, &page.show), (PageKind::Blank { background, .. }, None) if light(*background) < 140.0);
    let title = l.elements.iter_mut().find(|e| e.name == "Title");
    if let (Some(e), false) = (title, dark_page) {
        // A pale colour can't be read on white.
        if let (ElementKind::Text { color, .. }, true) = (&mut e.kind, light(ground) < 140.0) {
            *color = ground;
        }
        let y = (e.y - 2.6).max(1.5);
        block(l, "Accent", (m, y, 15.0, 1.1), accent, 0.0);
    }
    if !dark_page {
        let grey = Rgba::rgb(0x7A, 0x84, 0x90);
        let (y, high) = (h - m * 0.62, m * 0.5);
        l.add("Foot", (m, y, w * 0.7, high), ElementKind::text(name, 7.5, grey, false));
        l.add("Page Number", (w - m - 12.0, y, 12.0, high), ElementKind::text("{page}", 7.5, grey, false));
        if let Some(ElementKind::Text { align, .. }) = l.elements.last_mut().map(|e| &mut e.kind) {
            *align = rustgis_map::layout::TextAlign::Right;
        }
    }
}

/// Words that go on in the next line where the box ends.
fn wrapped(text: &str, size: f64, color: Rgba, bold: bool) -> ElementKind {
    let mut e = ElementKind::text(text, size, color, bold);
    if let ElementKind::Text { wrap, .. } = &mut e {
        *wrap = true;
    }
    e
}

/// The first page: its words, and the page's map or picture.
fn cover(s: &Session, pres: &Presentation, page: &Page, style: Cover, text: &str, (ground, accent): (Rgba, Rgba)) -> Layout {
    let (w, h) = (pres.width, pres.height);
    let mut l = Layout::new(page.title.clone(), w, h);
    let m = w * 0.05;
    let on_dark = light(ground) < 150.0;
    let ink = if on_dark { Rgba::rgb(0xFF, 0xFF, 0xFF) } else { Rgba::rgb(0x1B, 0x24, 0x30) };
    let soft = ink.lerp(ground, 0.22);
    let style = if matches!(page.kind, PageKind::Blank { .. }) { Cover::Plain } else { style };
    let (about, who) = text.trim().split_once("\n\n").map_or((text.trim(), ""), |(a, b)| (a.trim(), b.trim()));
    // The title as large as its box takes, by about how many lines it makes.
    let fitted = |t: &str, wide: f64, high: f64, most: f64| -> f64 {
        let n = t.chars().count().max(1) as f64;
        let mut pt = most;
        while pt > 12.0 {
            let mm = pt * 0.3528;
            let lines = (n * mm * 0.56 / wide).ceil();
            if lines * mm * 1.25 <= high && t.split_whitespace().all(|x| x.chars().count() as f64 * mm * 0.6 <= wide) {
                break;
            }
            pt -= 1.0;
        }
        pt
    };
    let view = |l: &mut Layout, (x, y, fw, fh): (f64, f64, f64, f64)| match &page.kind {
        PageKind::Map { map, center, width_m } => {
            let map = page_map(s, map).name.clone();
            // A map window's height is about two thirds of its width: all of it shows, whether
            // the place is wide or tall.
            let scale = (width_m / (fw / 1000.0))
                .max(width_m * 0.66 / (fh / 1000.0))
                .clamp(rustgis_map::layout::MIN_FRAME_SCALE, rustgis_map::layout::MAX_FRAME_SCALE);
            l.add(
                "Map",
                (x, y, fw, fh),
                ElementKind::MapFrame {
                    map,
                    center: *center,
                    scale,
                    shape: FrameShape::Rectangle,
                    grid: None,
                    sections: Vec::new(),
                    extent_of: None,
                    extent_color: rustgis_map::layout::INDICATOR_COLOR,
                    extent_width: rustgis_map::layout::INDICATOR_WIDTH,
                    border_color: rustgis_map::layout::FRAME_BORDER_COLOR,
                    border_width: 0.0,
                    bearing: 0.0,
                    pitch: 0.0,
                },
            );
        }
        PageKind::Image { image, .. } => {
            block(l, "Behind", (x, y, fw, fh), Rgba::rgb(0xF4, 0xF6, 0xF9), 0.0);
            let (iw, ih) = rustgis_render::picture_size(image).unwrap_or((16, 9));
            let k = (fw / f64::from(iw.max(1))).min(fh / f64::from(ih.max(1)));
            let (pw, ph) = (f64::from(iw) * k, f64::from(ih) * k);
            let at = (x + (fw - pw) / 2.0, y + (fh - ph) / 2.0, pw, ph);
            l.add("Picture", at, ElementKind::Picture { image: image.clone(), source: None });
        }
        _ => {}
    };
    match style {
        Cover::Split => {
            let side = w * 0.46;
            view(&mut l, (side, 0.0, w - side, h));
            block(&mut l, "Background", (0.0, 0.0, side, h), ground, 0.0);
            block(&mut l, "Accent", (side - 1.4, 0.0, 1.4, h), accent, 0.0);
            let wide = side - 1.75 * m;
            block(&mut l, "Rule", (m, h * 0.15, 18.0, 1.5), accent, 0.0);
            let high = h * 0.35;
            l.add("Title", (m, h * 0.2, wide, high), wrapped(&page.title, fitted(&page.title, wide, high, 34.0), ink, true));
            l.add("Text", (m, h * 0.57, wide, h * 0.17), wrapped(about, 13.5, soft, false));
            l.add("Authors", (m, h * 0.76, wide, h * 0.19), wrapped(who, 10.5, soft, false));
        }
        Cover::Full => {
            let top = h * 0.62;
            view(&mut l, (0.0, 0.0, w, top));
            block(&mut l, "Background", (0.0, top, w, h - top), ground, 0.0);
            block(&mut l, "Accent", (0.0, top, w, 1.3), accent, 0.0);
            let (wide, high) = (w * 0.55, h * 0.2);
            l.add("Title", (m, top + 6.0, wide, high), wrapped(&page.title, fitted(&page.title, wide, high, 30.0), ink, true));
            l.add("Text", (m, top + h * 0.25, wide, h * 0.11), wrapped(about, 12.0, soft, false));
            l.add("Authors", (w * 0.66, top + 8.0, w * 0.3, h * 0.3), wrapped(who, 10.5, soft, false));
        }
        Cover::Plain => {
            block(&mut l, "Background", (0.0, 0.0, w, h), ground, 0.0);
            // Rings, as heights are drawn.
            for k in (1..=6).rev() {
                let r = h * 0.13 * f64::from(k);
                let line = accent.with_alpha(210 - 28 * u8::try_from(k).unwrap_or(6));
                let kind = ElementKind::Ellipse { fill: accent.with_alpha(9), outline: line, width: 0.9, dash: None };
                l.add("Ring", (w * 0.87 - r, h * 0.56 - r, 2.0 * r, 2.0 * r), kind);
            }
            block(&mut l, "Rule", (m, h * 0.2, 22.0, 1.7), accent, 0.0);
            let (wide, high) = (w * 0.62, h * 0.34);
            l.add("Title", (m, h * 0.25, wide, high), wrapped(&page.title, fitted(&page.title, wide, high, 42.0), ink, true));
            l.add("Text", (m, h * 0.61, wide, h * 0.14), wrapped(about, 16.0, soft, false));
            l.add("Authors", (m, h * 0.77, wide, h * 0.18), wrapped(who, 11.5, soft, false));
        }
    }
    l.elements.retain(|e| !matches!(&e.kind, ElementKind::Text { text, .. } if text.trim().is_empty()));
    l
}

fn plain_layout(s: &Session, pres: &Presentation, page: &Page, step: usize) -> Layout {
    let (w, h) = (pres.width, pres.height);
    match &page.show {
        Some(Show::Layout { layout }) => {
            if let Some(l) = s.project.layouts.iter().find(|l| l.name.eq_ignore_ascii_case(layout)) {
                return l.clone();
            }
            // A page designed as a layout that went: as it was before.
            if !matches!(&page.kind, PageKind::Blank { text, .. } if text.eq_ignore_ascii_case(layout)) {
                return plain_layout(s, pres, &Page { show: None, ..page.clone() }, step);
            }
            let mut l = Layout::new(page.title.clone(), w, h);
            let gone = format!("The layout '{layout}' is no longer in the project");
            l.add("Text", (w * 0.1, h * 0.45, w * 0.8, h * 0.2), ElementKind::text(gone, 18.0, Rgba::rgb(0x6B, 0x72, 0x80), false));
            return l;
        }
        Some(Show::Cards { cards, steps, .. }) => {
            let mut l = Layout::new(page.title.clone(), w, h);
            let at = steps.get(step.min(steps.len().saturating_sub(1)));
            super::slides::cards_on(&mut l, &page.title, at.map_or("", |s| &s.label), at.map_or(cards, |s| &s.cards));
            return l;
        }
        _ => {}
    }
    let mut l = Layout::new(page.title.clone(), w, h);
    let m = w * 0.04;
    let dark = Rgba::rgb(0x1F, 0x29, 0x37);
    let has_title = !page.title.trim().is_empty();
    let top = if has_title { m + h * 0.14 } else { m };
    let text = |text: &str, size: f64, color: Rgba, bold: bool| ElementKind::text(text, size, color, bold);
    match &page.kind {
        PageKind::Blank { text: body, background } => {
            l.add(
                "Background",
                (0.0, 0.0, w, h),
                ElementKind::Rectangle { fill: *background, outline: *background, width: 0.0, radius: 0.0, dash: None },
            );
            // Light text on dark pages.
            let lum = 0.299 * background.r() as f64 + 0.587 * background.g() as f64 + 0.114 * background.b() as f64;
            let fg = if lum < 140.0 { Rgba::rgb(0xFF, 0xFF, 0xFF) } else { dark };
            if body.trim().is_empty() && has_title {
                // A title page: the title large, in the middle.
                l.add("Title", (m, h * 0.38, w - 2.0 * m, h * 0.2), text(&page.title, 44.0, fg, true));
                return l;
            }
            if has_title {
                l.add("Title", (m, m, w - 2.0 * m, h * 0.12), text(&page.title, 30.0, fg, true));
            }
            l.add("Text", (m, top, w - 2.0 * m, h - top - m), wrapped(body, 20.0, fg, false));
        }
        PageKind::Map { map, center, width_m } => {
            if has_title {
                l.add("Title", (m, m, w - 2.0 * m, h * 0.12), text(&page.title, 30.0, dark, true));
            }
            let (fw, fh) = (w - 2.0 * m, h - top - m);
            let others = super::slides::layer_names(page_map(s, map));
            // The rows of a layer's classes in a legend: none for one drawn all alike.
            let classes = |n: &String| {
                let l = page_map(s, map).layers.iter().find(|l| l.name.eq_ignore_ascii_case(n));
                l.and_then(|l| l.shown_legend(1.0)).map_or(5, |c| if c.len() == 1 { 0 } else { c.len() })
            };
            let classes = match &page.show {
                Some(Show::Frames { frames, legend: true, .. }) => {
                    frames.get(step.min(frames.len().saturating_sub(1))).map_or(0, |f| f.show.iter().map(classes).sum())
                }
                _ => 0,
            };
            let map = page_map(s, map).name.clone();
            let scale = (width_m / (fw / 1000.0)).clamp(rustgis_map::layout::MIN_FRAME_SCALE, rustgis_map::layout::MAX_FRAME_SCALE);
            let frame = l.add(
                "Map",
                (m, top, fw, fh),
                ElementKind::MapFrame {
                    map,
                    center: *center,
                    scale,
                    shape: FrameShape::Rectangle,
                    grid: None,
                    sections: Vec::new(),
                    extent_of: None,
                    extent_color: rustgis_map::layout::INDICATOR_COLOR,
                    extent_width: rustgis_map::layout::INDICATOR_WIDTH,
                    border_color: rustgis_map::layout::FRAME_BORDER_COLOR,
                    border_width: rustgis_map::layout::FRAME_BORDER_WIDTH,
                    bearing: 0.0,
                    pitch: 0.0,
                },
            );
            if let Some(Show::Frames { frames, legend, .. }) = &page.show
                && let Some(f) = frames.get(step.min(frames.len().saturating_sub(1)))
            {
                super::slides::label_on(&mut l, &f.label, [m, top, fw, fh]);
                if *legend {
                    super::slides::legend_on(&mut l, frame, &f.show, &others, classes, [m, top, fw, fh]);
                }
            }
        }
        PageKind::Image { image, caption } | PageKind::Video { poster: Some(image), caption, .. } => {
            if has_title {
                l.add("Title", (m, m, w - 2.0 * m, h * 0.12), text(&page.title, 30.0, dark, true));
            }
            let (caption, lines) = caption_lines(caption, w - 2.0 * m);
            let cap_h = if lines == 0 { 0.0 } else { (h * 0.08).max(lines as f64 * 6.8) };
            let (bw, bh) = (w - 2.0 * m, h - top - m - cap_h);
            let (pw, ph) = rustgis_render::picture_size(image).map_or((bw, bh), |(iw, ih)| {
                let k = (bw / iw.max(1) as f64).min(bh / ih.max(1) as f64);
                (iw as f64 * k, ih as f64 * k)
            });
            l.add(
                "Picture",
                (m + (bw - pw) / 2.0, top + (bh - ph) / 2.0, pw, ph),
                ElementKind::Picture { image: image.clone(), source: None },
            );
            if let PageKind::Video { source, .. } = &page.kind {
                l.add(
                    "Play",
                    (m + bw * 0.3, top + bh / 2.0 - 6.0, bw * 0.4, 12.0),
                    text(&format!("Video: {}", video_label(source)), 18.0, dark, true),
                );
            }
            if cap_h > 0.0 {
                l.add("Caption", (m, h - m - cap_h, w - 2.0 * m, cap_h), text(&caption, 15.0, Rgba::rgb(0x55, 0x5B, 0x66), false));
            }
        }
        PageKind::Video { source, poster: None, caption } => {
            if has_title {
                l.add("Title", (m, m, w - 2.0 * m, h * 0.12), text(&page.title, 30.0, dark, true));
            }
            let (bw, bh) = (w - 2.0 * m, h - top - m - h * 0.08);
            let bg = Rgba::rgb(0x11, 0x18, 0x27);
            l.add("Video", (m, top, bw, bh), ElementKind::Rectangle { fill: bg, outline: bg, width: 0.0, radius: 0.0, dash: None });
            l.add(
                "Play",
                (m + bw * 0.3, top + bh / 2.0 - 6.0, bw * 0.4, 12.0),
                text(&format!("Video: {}", video_label(source)), 20.0, Rgba::rgb(0xFF, 0xFF, 0xFF), true),
            );
            if !caption.trim().is_empty() {
                l.add("Caption", (m, h - m - h * 0.07, w - 2.0 * m, h * 0.07), text(caption, 15.0, Rgba::rgb(0x55, 0x5B, 0x66), false));
            }
        }
    }
    l
}

/// The sides a turning chart is drawn from in a slideshow file.
const SIDES: usize = 60;

/// A page's title, notes and seconds, how long its chart takes to go round, and the page drawn
/// with the chart from each side.
type Turning = (String, String, f64, f64, Vec<rustgis_render::Pixmap>);

/// Page `k` where a chart turns on it.
fn turning(s: &mut Session, i: usize, k: usize, dpi: f64) -> Result<Option<Turning>, String> {
    let Some(pres) = s.project.presentations.get(i) else { return Ok(None) };
    let Some(page) = pres.pages.get(k) else { return Ok(None) };
    let Some(Show::Turning { chart, on: true, round }) = page.show.clone().filter(|_| matches!(page.kind, PageKind::Image { .. })) else {
        return Ok(None);
    };
    let Ok(own) = super::chart::own_data(&chart) else { return Ok(None) };
    let (title, notes, seconds) = (page.title.clone(), page.notes.clone(), page.seconds);
    let Some([_, _, w, h]) = picture_place(s, pres, page) else { return Ok(None) };
    // No sharper than a screen.
    let dpi = dpi.min(110.0);
    let (pw, ph) = (CHART_POINTS, CHART_POINTS * (h / w.max(1.0)) as f32);
    let ppp = (w / 25.4 * dpi) as f32 / pw;
    let mut out = Vec::with_capacity(SIDES);
    for n in 0..SIDES {
        let by = 360.0 * n as f64 / SIDES as f64;
        // Its layer gone: the picture stands.
        let Ok(pm) = super::chart::turned(&s.project.maps, own.as_ref(), &chart, by, (pw, ph, ppp)) else { return Ok(None) };
        let png = pm.encode_png().map_err(|e| e.to_string())?;
        let image = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png);
        let Some(pres) = s.project.presentations.get(i) else { return Ok(None) };
        let Some(mut page) = pres.pages.get(k).cloned() else { return Ok(None) };
        if let PageKind::Image { image: now, .. } = &mut page.kind {
            *now = image;
        }
        let layout = step_layout(s, pres, &page, 0);
        let info = rustgis_render::layout::PageInfo { page: k + 1, pages: pres.pages.len(), page_name: title.clone() };
        out.push(rustgis_render::layout::render(&layout, &mut s.project.maps, dpi, &info)?);
    }
    Ok(Some((title, notes, seconds, round, out)))
}

/// How wide a turning chart is, in points: the smaller, the larger its words.
pub const CHART_POINTS: f32 = 500.0;

/// Where a page's picture is on it, in millimetres.
pub fn picture_place(s: &Session, pres: &Presentation, page: &Page) -> Option<[f64; 4]> {
    let l = step_layout(s, pres, page, 0);
    l.elements.iter().find(|e| matches!(e.kind, ElementKind::Picture { .. })).map(|e| [e.x, e.y, e.w, e.h])
}

/// Draws page `k` at `dpi`, one that changes at its last step.
pub fn draw_page(s: &mut Session, i: usize, k: usize, dpi: f64) -> Result<rustgis_render::Pixmap, String> {
    draw_step(s, i, k, usize::MAX, dpi)
}

/// Draws a step of page `k` at `dpi`.
pub fn draw_step(s: &mut Session, i: usize, k: usize, step: usize, dpi: f64) -> Result<rustgis_render::Pixmap, String> {
    on_step(s, i, k, step, |s, layout, info| rustgis_render::layout::render(layout, &mut s.project.maps, dpi, info))
}

/// How many steps page `k` shows, one after another.
fn steps_of(s: &Session, i: usize, k: usize) -> usize {
    s.project.presentations.get(i).and_then(|p| p.pages.get(k)).and_then(|p| p.show.as_ref()).map_or(1, Show::steps)
}

/// Runs `f` on a step of page `k` laid out, its map showing what the step does.
fn on_step<T>(
    s: &mut Session,
    i: usize,
    k: usize,
    step: usize,
    f: impl FnOnce(&mut Session, &Layout, &rustgis_render::layout::PageInfo) -> Result<T, String>,
) -> Result<T, String> {
    let pres = s.project.presentations.get(i).ok_or("no presentation")?;
    let n = pres.pages.len();
    let page = pres.pages.get(k).ok_or_else(|| format!("no page {k}"))?;
    let layout = step_layout(s, pres, page, step);
    let info = rustgis_render::layout::PageInfo { page: k + 1, pages: n, page_name: page.title.clone() };
    let (map, show) = match &page.kind {
        PageKind::Map { map, .. } => (map.clone(), page.show.clone()),
        _ => (String::new(), None),
    };
    super::slides::with_step(s, &map, show.as_ref(), step, |s| f(s, &layout, &info))
}

/// A step of page `k` of presentation `i` as a vector PDF page at `dpi` (see
/// [`rustgis_render::layout::render_drawing`]), and the frames on it drawn as pictures.
fn pdf_page(s: &mut Session, i: usize, k: usize, step: usize, dpi: f64) -> Result<(rustgis_render::pdf::Page, Vec<(u32, String)>), String> {
    on_step(s, i, k, step, |s, layout, info| {
        let (drawing, pictured) = rustgis_render::layout::render_drawing(layout, &mut s.project.maps, dpi, info)?;
        Ok((rustgis_render::pdf::Page::drawing(drawing, layout.width, layout.height), pictured))
    })
}

fn html_escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A video source the slideshow may play: a web address (http or https) or a file path. Any
/// other scheme (an imported file's author's choice) plays nothing.
pub(crate) fn playable(source: &str) -> &str {
    let lower = source.trim().to_ascii_lowercase();
    let scheme = lower.split_once(':').map(|(s, _)| s).filter(|s| !s.contains(['/', '\\']));
    match scheme {
        // A Windows drive letter is a path.
        Some(s) if s.len() > 1 && s != "http" && s != "https" => "",
        _ => source,
    }
}

/// The presentation as a PDF, a self-contained HTML slideshow or a PNG of its first page, and
/// the number of pages written.
pub fn export_bytes(s: &mut Session, i: usize, format: &str, dpi: f64) -> Result<(Vec<u8>, usize), String> {
    export_within(s, i, format, dpi, super::exports::Output::UNLIMITED)
}

/// [`export_bytes`] for the file `out` describes: a downloaded file, and the pages of a PDF or
/// slideshow as they are drawn, are stopped as they pass its room.
fn export_within(s: &mut Session, i: usize, format: &str, dpi: f64, out: super::exports::Output<'_>) -> Result<(Vec<u8>, usize), String> {
    let revision = |s: &Session| {
        rustgis_render::archive_revisions(s.project.presentations.get(i).into_iter().flat_map(|p| {
            p.pages
                .iter()
                .take(if format == "png" { 1 } else { usize::MAX })
                .filter_map(|page| if let PageKind::Map { map, .. } = &page.kind { Some(page_map(s, map)) } else { None })
        }))
    };
    let before = revision(s);
    let result = super::share::saying_shadows(s, "The presentation", |s| export_bytes_inner(s, i, format, dpi, out));
    let (bytes, pages) = before.finish_revision(revision(s), Some(result), "could not draw the presentation")??;
    // With what a PDF or a slideshow holds around its pages.
    out.check(bytes.len())?;
    Ok((bytes, pages))
}

fn export_bytes_inner(
    s: &mut Session,
    i: usize,
    format: &str,
    dpi: f64,
    out: super::exports::Output<'_>,
) -> Result<(Vec<u8>, usize), String> {
    // Only the size and name are copied: the pages can hold many megabytes of pictures, so each
    // is read in place after it's drawn.
    let (name, width, height, n) =
        s.project.presentations.get(i).map(|p| (p.name.clone(), p.width, p.height, p.pages.len())).ok_or("no presentation")?;
    if n == 0 {
        return Err("the presentation has no pages".into());
    }
    if format == "png" {
        let img = draw_page(s, i, 0, dpi)?;
        return Ok((out.held_to(|limit| rustgis_render::png::within(&img, limit))?, 1));
    }
    let mut pdf_pages = Vec::new();
    let mut slides = String::new();
    let mut output_report = crate::durable::Report::default();
    let mut held = 0usize;
    let (mut frames_pictured, mut pages_pictured) = (Vec::new(), Vec::new());
    for k in 0..n {
        if format == "pdf" {
            // A page for each step of one that changes.
            for step in 0..steps_of(s, i, k) {
                let (page, pictured) = pdf_page(s, i, k, step, dpi)?;
                if page.overflowed() {
                    // Too large for vectors all the same: the page as one picture.
                    pages_pictured.push(k + 1);
                    pdf_pages.push(rustgis_render::pdf::Page::new(&draw_step(s, i, k, step, dpi)?, width, height));
                } else {
                    frames_pictured.extend(pictured);
                    pdf_pages.push(page);
                }
                held += pdf_pages.last().map_or(0, rustgis_render::pdf::Page::len);
                if held > BUDGET {
                    return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
                }
            }
        } else if let Some((title, notes, seconds, round, frames)) = turning(s, i, k, dpi)? {
            // Its picture from each side, one after another, round and round.
            let mut body = String::new();
            for img in frames {
                let png = out.held_to(|limit| rustgis_render::png::base64_within(&img, limit, slides.len() + body.len()))?;
                held += png.len();
                if held > BUDGET {
                    return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
                }
                body.push_str(&format!(
                    "<div class=\"step\"><img alt=\"{}\" src=\"data:image/png;base64,{png}\"></div>",
                    html_escape(&title)
                ));
                out.check(slides.len() + body.len())?;
            }
            let notes = if notes.is_empty() { String::new() } else { format!("<aside>{}</aside>", html_escape(&notes)) };
            slides.push_str(&format!(
                "<section data-seconds=\"{seconds}\" data-round=\"{round}\"><div class=\"steps\" data-style=\"cut\">{body}</div>{notes}</section>\n"
            ));
        } else if let Some(show) = s
            .project
            .presentations
            .get(i)
            .and_then(|p| p.pages.get(k))
            .and_then(|p| p.show.clone())
            .filter(|x| !matches!(x, Show::Layout { .. } | Show::Turning { .. }))
        {
            let n = show.steps();
            let mut body = String::new();
            let page = s.project.presentations.get(i).and_then(|p| p.pages.get(k)).ok_or("no page")?;
            let (title, notes, seconds) = (page.title.clone(), page.notes.clone(), page.seconds);
            let style = if let Show::Frames { style, .. } = &show { style.code() } else { "fade" };
            for step in 0..n {
                let one = match &show {
                    Show::Cards { cards, steps, .. } => {
                        let at = steps.get(step);
                        super::slides::cards_svg(
                            &title,
                            at.map_or("", |s| &s.label),
                            at.map_or(cards, |s| &s.cards),
                            (width, height),
                            step == 0,
                        )
                    }
                    _ => {
                        let img = draw_step(s, i, k, step, dpi)?;
                        let png = out.held_to(|limit| rustgis_render::png::base64_within(&img, limit, slides.len() + body.len()))?;
                        format!("<img alt=\"{}\" src=\"data:image/png;base64,{png}\">", html_escape(&title))
                    }
                };
                body.push_str(&format!("<div class=\"step\">{one}</div>"));
                held += one.len();
                out.check(slides.len() + body.len())?;
                if held > BUDGET {
                    return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
                }
            }
            let notes = if notes.is_empty() { String::new() } else { format!("<aside>{}</aside>", html_escape(&notes)) };
            slides.push_str(&format!(
                "<section data-seconds=\"{seconds}\"><div class=\"steps\" data-style=\"{style}\">{body}</div>{notes}</section>\n"
            ));
        } else {
            let img = draw_page(s, i, k, dpi)?;
            let page = s.project.presentations.get(i).and_then(|p| p.pages.get(k)).ok_or("no page")?;
            let png = out.held_to(|limit| rustgis_render::png::base64_within(&img, limit, slides.len()))?;
            held += png.len();
            let body = match &page.kind {
                // The poster is the drawn page, which already shows the title and caption. The
                // source is played as given (a file next to the slideshow or a web address).
                PageKind::Video { source, .. } => {
                    let source = match crate::durable::public_address(source) {
                        crate::durable::Kept::Unchanged => source.clone(),
                        crate::durable::Kept::Changed(s) => {
                            output_report.videos = output_report.videos.saturating_add(1);
                            s
                        }
                        crate::durable::Kept::Withheld(prefix) => {
                            output_report.videos = output_report.videos.saturating_add(1);
                            output_report.withheld = output_report.withheld.saturating_add(1);
                            prefix.into()
                        }
                    };
                    format!(
                        "<video controls preload=\"metadata\" title=\"{}\" poster=\"data:image/png;base64,{png}\" src=\"{}\"></video>",
                        html_escape(&page.title),
                        html_escape(playable(&source))
                    )
                }
                _ => format!("<img alt=\"{}\" src=\"data:image/png;base64,{png}\">", html_escape(&page.title)),
            };
            let notes = if page.notes.is_empty() { String::new() } else { format!("<aside>{}</aside>", html_escape(&page.notes)) };
            slides.push_str(&format!("<section data-seconds=\"{}\">{body}{notes}</section>\n", page.seconds));
        }
        // Where the file is downloaded, what it holds so far is held to the room it has too.
        out.check(if format == "pdf" { held } else { slides.len() })?;
        if held > BUDGET {
            return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
        }
    }
    crate::durable::notify(s, &output_report);
    if format == "pdf" {
        super::layout::pictured_notices(s, &frames_pictured, &pages_pictured);
        let n = pdf_pages.len();
        return Ok((out.held_to(|limit| rustgis_render::pdf::write_within(&pdf_pages, &name, limit))?, n));
    }
    let html = format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title>
<style>
html,body{{margin:0;height:100%;background:#111;color:#eee;font-family:system-ui,sans-serif}}
section{{display:none;height:100%;box-sizing:border-box;padding:2vh;flex-direction:column;align-items:center;justify-content:center}}
section.on{{display:flex}}
section img,section video{{max-width:100%;max-height:86vh;object-fit:contain;background:#fff}}
aside{{display:none}} body.notes aside{{display:block;max-width:80ch;opacity:.8}}
nav{{position:fixed;bottom:1vh;right:2vw;opacity:.6;font-size:14px}}
.steps{{position:relative;height:88vh;aspect-ratio:{width}/{height};max-width:96vw;background:#fff;overflow:hidden}}
.step{{position:absolute;inset:0;opacity:0}} .step.past,.step.at{{opacity:1}} .step>*{{width:100%;height:100%;max-height:none!important;object-fit:contain}}
.steps[data-style=fade] .step.at{{animation:fade .9s}} .steps[data-style=swipe] .step.at{{animation:swipe 1.2s ease-in-out;border-right:3px solid #fff}}
.first .grow{{transform-box:fill-box;transform-origin:left;animation:grow .9s ease-out}} .draw{{stroke-dasharray:1;animation:draw 1.2s ease-out}}
@keyframes fade{{from{{opacity:0}}}} @keyframes swipe{{from{{clip-path:inset(0 100% 0 0)}}to{{clip-path:inset(0)}}}}
@keyframes grow{{from{{transform:scaleX(0)}}}} @keyframes draw{{from{{stroke-dashoffset:1}}to{{stroke-dashoffset:0}}}}
</style></head><body>
{slides}<nav><span id="n"></span>&emsp;←/→ pages, N notes, P play</nav>
<script>
const s=[...document.querySelectorAll('section')];let i=0,t=null,u=null;
function run(){{clearInterval(u);const p=[...s[i].querySelectorAll('.step')];if(!p.length)return;let k=0;const at=n=>p.forEach((x,j)=>x.className='step'+(j<n?' past':j===n?' at':''));at(0);
const r=s[i].dataset.round;if(r){{u=setInterval(()=>at(k=(k+1)%p.length),1000*r/p.length);return}}
if(p.length>1)u=setInterval(()=>{{if(++k<p.length)at(k);else clearInterval(u)}},1000*s[i].dataset.seconds/p.length)}}
function go(k){{i=Math.max(0,Math.min(s.length-1,k));s.forEach((x,j)=>x.classList.toggle('on',j===i));document.getElementById('n').textContent=(i+1)+' / '+s.length;run()}}
function play(){{if(t){{clearTimeout(t);t=null;return}}const next=()=>{{if(i<s.length-1){{go(i+1);t=setTimeout(next,1000*s[i].dataset.seconds)}}else t=null}};t=setTimeout(next,1000*s[i].dataset.seconds)}}
document.addEventListener('keydown',e=>{{if(e.key==='ArrowRight'||e.key===' ')go(i+1);else if(e.key==='ArrowLeft')go(i-1);else if(e.key==='n'||e.key==='N')document.body.classList.toggle('notes');else if(e.key==='p'||e.key==='P')play()}});
document.addEventListener('click',e=>{{if(e.target.tagName!=='VIDEO')go(i+1)}});go(0);
</script></body></html>
"#,
        title = html_escape(&name)
    );
    Ok((html.into_bytes(), n))
}

/// Resolves a supplied string map or the active-map default used to initialize a page.
fn map_page_source<'a>(input: &'a impl super::InputSource, p: &Value) -> Result<&'a rustgis_map::Map, String> {
    let context = input.input_context();
    let s = &context;
    match ps(p, "map") {
        Some(name) => s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("no map '{name}'")),
        None => Ok(s.map()),
    }
}
/// Stored page map names fall back to the active map when absent, matching rendering.
fn page_map<'a>(input: &'a impl super::InputSource, name: &str) -> &'a rustgis_map::Map {
    let context = input.input_context();
    let s = &context;
    s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| s.map())
}

/// Most map names, presentations and page numbers [`pages_without_their_map`] lists: an
/// imported file may hold hundreds of pages, each naming another map.
const MISSING_MAPS_NAMED: usize = 3;
const PRESENTATIONS_LISTED: usize = 3;
const PAGES_LISTED: usize = 5;

/// The map pages [`pages_without_their_map`] looks at.
pub(crate) enum PagesOf<'a> {
    /// Every one: the project has just been opened.
    All,
    /// Those naming this map, in every presentation: it has just gone.
    Map(&'a str),
    /// Those of the presentation at this index, whatever they name: it has just come in.
    Presentation(usize),
}

/// Says [`pages_without_their_map`], if there is anything to say.
pub(crate) fn say_pages_without_their_map(s: &mut Session, which: PagesOf<'_>) {
    if let Some(notice) = pages_without_their_map(&s.project, which) {
        s.notify_text(notice, false);
    }
}

/// One notice of which of the map pages `which` name a map the project doesn't have, which
/// [`page_map`] draws over the active map (#3047). Pages are numbered from 1, as the Presentation
/// pane shows them. The pages keep the name.
pub(crate) fn pages_without_their_map(project: &crate::Project, which: PagesOf<'_>) -> Option<crate::notice_text::NoticeText> {
    use crate::notice_text::NoticeText;

    /// A presentation listed: where it is, its name, its first pages and how many it has.
    struct Place<'a> {
        at: usize,
        name: &'a str,
        numbers: Vec<String>,
        pages: usize,
    }

    let (mut pages, mut places) = (0usize, Vec::<Place<'_>>::new());
    let (mut named, mut more_maps, mut more_places) = (Vec::<&str>::new(), false, false);
    for (i, pres) in project.presentations.iter().enumerate() {
        for (k, page) in pres.pages.iter().enumerate() {
            let PageKind::Map { map, .. } = &page.kind else { continue };
            let looked_at = match which {
                PagesOf::All => true,
                PagesOf::Map(gone) => map.eq_ignore_ascii_case(gone),
                PagesOf::Presentation(own) => i == own,
            };
            if !looked_at || project.maps.iter().any(|m| m.name.eq_ignore_ascii_case(map)) {
                continue;
            }
            pages += 1;
            if !named.iter().any(|n| n.eq_ignore_ascii_case(map)) {
                if named.len() < MISSING_MAPS_NAMED {
                    named.push(map);
                } else {
                    more_maps = true;
                }
            }
            if places.last().is_none_or(|place| place.at != i) {
                if places.len() == PRESENTATIONS_LISTED {
                    more_places = true;
                    continue;
                }
                places.push(Place { at: i, name: &pres.name, numbers: Vec::new(), pages: 0 });
            }
            if let Some(place) = places.last_mut() {
                place.pages += 1;
                if place.numbers.len() < PAGES_LISTED {
                    place.numbers.push((k + 1).to_string());
                }
            }
        }
    }
    let listed = places.into_iter().map(|place| {
        let key = if place.pages == 1 { "presentation '{name}', page {numbers}" } else { "presentation '{name}', pages {numbers}" };
        let mut numbers = place.numbers.join(", ");
        if place.pages > PAGES_LISTED {
            numbers.push_str(", …");
        }
        NoticeText::format(key, [("name", place.name.to_string().into()), ("numbers", numbers.into())])
    });
    let mut places = listed.reduce(|first, next| NoticeText::format("{first}; {next}", [("first", first), ("next", next)]))?;
    if more_places {
        places = NoticeText::format("{first}; {next}", [("first", places), ("next", "…".to_string().into())]);
    }
    let key = match (pages, named.len()) {
        (1, _) => {
            "{count} map page shows {names}, which the project doesn't have, so it is drawn over the active map until a map of that name comes back: {places}"
        }
        (_, 1) => {
            "{count} map pages show {names}, which the project doesn't have, so they are drawn over the active map until a map of that name comes back: {places}"
        }
        _ => {
            "{count} map pages show {names}, which the project doesn't have, so they are drawn over the active map until maps of those names come back: {places}"
        }
    };
    let mut names = named.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
    if more_maps {
        names.push_str(", …");
    }
    Some(NoticeText::format(key, [("count", pages.to_string().into()), ("names", names.into()), ("places", places)]))
}

/// Binds the map whose current view initializes the page.
fn map_page_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let map = map_page_source(input, p)?;
    let mut inputs = object_inputs(input, p)?;
    inputs.maps.push(map.instance_id());
    Ok(inputs)
}
/// PNG consumes page zero; PDF/HTML consume all pages, using the renderer's stored-map fallback.
fn export_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let s = input;
    let i = index_input(input, p)?;
    let pres = s.project.presentations.get(i).ok_or("no presentation")?;
    let png = ps(p, "path").is_some_and(|p| p.to_ascii_lowercase().ends_with(".png"));
    let mut inputs = super::Inputs::layers(std::iter::empty());
    for page in pres.pages.iter().take(if png { 1 } else { usize::MAX }) {
        if let PageKind::Map { map, .. } = &page.kind {
            let map = page_map(input, map);
            inputs.extend(super::tiles::render_inputs(map));
        }
    }
    inputs.state = json!({"presentation":i,"name":pres.name,"maps":pres.pages.iter().take(if png {1}else {usize::MAX}).enumerate().filter_map(|(i,p)|match &p.kind {PageKind::Map{map,..}=>Some((i,map)),_=>None}).collect::<Vec<_>>(),"tiles":inputs.state});
    Ok(inputs)
}

/// Stored page references are not read by ordinary object edits or serialization.
fn object_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let s = input;
    let i = index_input(input, p)?;
    let mut inputs = super::Inputs::layers(std::iter::empty());
    inputs.state = json!({"presentation":i,"name":s.project.presentations.get(i).map(|p|&p.name)});
    Ok(inputs)
}
/// Page editing uses the executor's required numeric page selector.
fn page_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let mut inputs = object_inputs(input, p)?;
    inputs.state["page"] = json!(page_of(input, p)?.1);
    Ok(inputs)
}

/// The presentation/report selected by the live session, using the same pure resolver as approval.
pub fn index(s: &Session, p: &Value) -> Result<usize, String> {
    index_input(s, p)
}

/// A caption broken into lines that fit `w` millimetres, four at most, and how many they are.
fn caption_lines(caption: &str, w: f64) -> (String, usize) {
    // The measure is of pixels, a third more than points; a little is kept back.
    let mut lines: Vec<String> = caption
        .trim()
        .lines()
        .flat_map(|l| rustgis_render::wrap_text(l, 15.0, false, 0.0, (w * 1.25 / 0.3528) as f32))
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.len() > 4 {
        lines.truncate(4);
        if let Some(l) = lines.last_mut() {
            l.push('…');
        }
    }
    (lines.join("\n"), lines.len())
}

#[cfg(test)]
mod caption_tests {
    use super::caption_lines;

    #[test]
    fn a_long_caption_takes_the_lines_it_needs() {
        assert_eq!(caption_lines("  ", 200.0), (String::new(), 0));
        assert_eq!(caption_lines("Short", 200.0), ("Short".into(), 1));
        let long = "33 places are in hot spots of poverty and 0 in cold spots. ".repeat(3);
        let (t, n) = caption_lines(&long, 220.0);
        assert!((2..=4).contains(&n) && t.lines().count() == n, "{n}: {t}");
        assert_eq!(caption_lines(&long.repeat(9), 220.0).1, 4);
    }
}

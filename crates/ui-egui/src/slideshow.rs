//! A presentation full screen: its pages one after another, a map changing year by year, charts
//! whose bars grow and change places. Arrow keys, a click or a tap turn the pages.

use std::collections::HashMap;

use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::Value;

use crate::RustGisApp;
use crate::placemap;
use rustgis_engine::cmd::slides::{self, Canvas};
use rustgis_engine::map::presentation::{Change, Chart, Show};
use rustgis_engine::map::{Layer, Rgba};

/// A step drawn, and what had landed (tiles, streamed layers) when it was.
struct Drawn {
    tex: Result<egui::TextureHandle, String>,
    landed: (u64, u64),
    at: f64,
}

/// The show going on.
pub struct Playing {
    presentation: usize,
    page: usize,
    step: usize,
    /// When the step came; its change from the one before runs from then.
    since: f64,
    /// What it came from: a page and its step.
    from: Option<(usize, usize)>,
    /// Pages turn by themselves.
    auto: bool,
    /// The steps wait for a key.
    held: bool,
    notes: bool,
    drawn: HashMap<(usize, usize), Drawn>,
    /// The size they were drawn for.
    wide: f32,
    pointer: f64,
    turning: Option<Turning>,
}

/// A 3D chart turning on a page: its data where it isn't a layer's, and the side last drawn.
struct Turning {
    page: usize,
    own: Option<Layer>,
    tex: Option<(egui::TextureHandle, f64)>,
}

/// How long a change takes, in seconds.
const CHANGE_S: f64 = 0.9;
/// The most pixels kept of a page's steps.
const MOST_PIXELS: f64 = 60_000_000.0;

/// Starts the active presentation at a page (default the one shown in the pane).
pub(crate) fn start(app: &mut RustGisApp, p: &Value) -> Result<(), String> {
    let i = rustgis_engine::cmd::presentation::index(&app.session, p)?;
    let n = app.session.project.presentations.get(i).map_or(0, |p| p.pages.len());
    if n == 0 {
        return Err(tl!("This presentation has no pages yet.").to_string());
    }
    let page = p.get("page").and_then(Value::as_u64).and_then(|k| usize::try_from(k).ok()).unwrap_or(app.docs.page).min(n - 1);
    crate::docpanes::refresh(app, i, None);
    app.docs.playing = None;
    app.docs.show = Some(Playing {
        presentation: i,
        page,
        step: 0,
        since: f64::NAN,
        from: None,
        auto: false,
        held: false,
        notes: false,
        drawn: HashMap::new(),
        wide: 0.0,
        pointer: f64::NAN,
        turning: None,
    });
    full(app, None, true);
    Ok(())
}

fn full(app: &RustGisApp, ctx: Option<&egui::Context>, on: bool) {
    if let Some(f) = &app.services.full_screen {
        f(on);
    } else if let Some(ctx) = ctx {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }
}

/// What a key or a click asks for.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Page(i64),
    First,
    Last,
    Step(i64),
    Auto,
    Notes,
    End,
}

fn asked(k: Key) -> Option<Ask> {
    Some(match k {
        Key::ArrowRight | Key::Space | Key::PageDown | Key::Enter => Ask::Page(1),
        Key::ArrowLeft | Key::Backspace | Key::PageUp => Ask::Page(-1),
        Key::ArrowDown => Ask::Step(1),
        Key::ArrowUp => Ask::Step(-1),
        Key::Home => Ask::First,
        Key::End => Ask::Last,
        Key::P => Ask::Auto,
        Key::N => Ask::Notes,
        Key::Escape => Ask::End,
        _ => return None,
    })
}

/// The show, over everything; whether one is going on.
pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui) -> bool {
    let Some(mut s) = app.docs.show.take() else { return false };
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let pages = app.session.project.presentations.get(s.presentation).map_or(0, |p| p.pages.len());
    if s.since.is_nan() {
        // Its first frame: the desktop's window fills the screen from here.
        (s.since, s.pointer) = (now, now);
        full(app, Some(&ctx), true);
    }
    // The keys are the show's: nothing under it takes them.
    let mut asks = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key { key, pressed, .. } => {
                if *pressed {
                    asks.extend(asked(*key));
                }
                false
            }
            egui::Event::Text(_) => false,
            _ => true,
        });
        if i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down() {
            s.pointer = now;
        }
    });
    let screen = ctx.content_rect();
    let resp = ui.interact(screen, egui::Id::unique("slideshow"), Sense::click());
    let bar = Rect::from_min_max(pos2(screen.min.x, screen.max.y - 44.0), screen.max);
    let bar_on = now - s.pointer < 2.5;
    if let Some(p) = resp.interact_pointer_pos().filter(|p| resp.clicked() && !(bar_on && bar.contains(*p))) {
        asks.push(Ask::Page(if p.x < screen.min.x + screen.width() * 0.3 { -1 } else { 1 }));
    }
    ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
    draw(app, ui, &mut s, screen, now);
    turn_chart(app, ui, &mut s, screen, now);
    if bar_on {
        asks.extend(controls(app, ui, &mut s, bar, pages, now));
    } else {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }
    for a in asks {
        if !act(app, &mut s, a, pages, now) {
            full(app, Some(&ctx), false);
            (app.docs.page, app.docs.step) = (s.page, 0);
            ctx.request_repaint();
            return true;
        }
    }
    advance(app, &mut s, pages, now);
    ctx.request_repaint_after(std::time::Duration::from_millis(60));
    app.docs.show = Some(s);
    true
}

fn steps_of(app: &RustGisApp, s: &Playing, page: usize) -> usize {
    let p = app.session.project.presentations.get(s.presentation).and_then(|p| p.pages.get(page));
    p.and_then(|p| p.show.as_ref()).map_or(1, Show::steps)
}

fn turn(s: &mut Playing, page: usize, step: usize, now: f64) {
    if (page, step) != (s.page, s.step) {
        s.from = Some((s.page, s.step));
        (s.page, s.step, s.since) = (page, step, now);
    }
}

/// Does what was asked; false to end the show.
fn act(app: &RustGisApp, s: &mut Playing, a: Ask, pages: usize, now: f64) -> bool {
    let last = pages.saturating_sub(1);
    match a {
        Ask::Page(d) => {
            s.held = false;
            let to = if d < 0 { s.page.saturating_sub(1) } else { (s.page + 1).min(last) };
            turn(s, to, if to == s.page { s.step } else { 0 }, now);
        }
        Ask::First => turn(s, 0, 0, now),
        Ask::Last => turn(s, last, 0, now),
        Ask::Step(d) => {
            s.held = true;
            let n = steps_of(app, s, s.page);
            let to = if d < 0 { s.step.saturating_sub(1) } else { (s.step + 1).min(n - 1) };
            turn(s, s.page, to, now);
        }
        Ask::Auto => {
            s.auto = !s.auto;
            s.held = false;
            s.since = s.since.max(now - CHANGE_S);
        }
        Ask::Notes => s.notes = !s.notes,
        Ask::End => return false,
    }
    true
}

/// The next step when this one's time is up, and the next page where they turn by themselves.
fn advance(app: &RustGisApp, s: &mut Playing, pages: usize, now: f64) {
    let Some(p) = app.session.project.presentations.get(s.presentation).and_then(|p| p.pages.get(s.page)) else { return };
    let n = p.show.as_ref().map_or(1, Show::steps);
    // Not before it is drawn.
    let ready = matches!(p.show, Some(Show::Cards { .. })) || s.drawn.contains_key(&(s.page, s.step));
    if !ready {
        s.since = now;
        return;
    }
    if s.held || now - s.since < (p.seconds / n as f64).max(0.3) {
        return;
    }
    if s.step + 1 < n {
        // The next one is waited for, so the change is smooth.
        if matches!(p.show, Some(Show::Cards { .. })) || s.drawn.contains_key(&(s.page, s.step + 1)) {
            turn(s, s.page, s.step + 1, now);
        }
    } else if s.auto {
        if s.page + 1 < pages {
            turn(s, s.page + 1, 0, now);
        } else {
            s.auto = false;
        }
    }
}

fn is_cards(app: &RustGisApp, s: &Playing, page: usize) -> bool {
    let p = app.session.project.presentations.get(s.presentation).and_then(|p| p.pages.get(page));
    p.is_some_and(|p| matches!(p.show, Some(Show::Cards { .. })))
}

/// Draws one step that isn't yet: this one, then the page's others, then the next page's first.
fn prepare(app: &mut RustGisApp, ctx: &egui::Context, s: &mut Playing, screen: Rect, now: f64) {
    let wide = screen.width() * ctx.pixels_per_point();
    if (s.wide - wide).abs() > 1.0 {
        s.wide = wide;
        s.drawn.clear();
    }
    let kept = s.page;
    s.drawn.retain(|k, _| k.0.abs_diff(kept) <= 1);
    let mut wanted: Vec<(usize, usize)> = vec![(s.page, s.step)];
    let n = steps_of(app, s, s.page);
    wanted.extend((1..n).map(|k| (s.page, (s.step + k) % n)));
    wanted.push((s.page + 1, 0));
    let landed = crate::layoutview::landings();
    // Again where tiles came since, a second apart.
    let stale = |d: &Drawn| d.landed != landed && now - d.at > 1.0;
    let next = wanted.iter().find(|k| !is_cards(app, s, k.0) && !s.drawn.contains_key(k)).copied();
    let again = || wanted.iter().find(|k| s.drawn.get(k).is_some_and(stale)).copied();
    let Some((page, step)) = next.or_else(again) else { return };
    let Some(p) = app.session.project.presentations.get(s.presentation).filter(|p| page < p.pages.len()) else { return };
    let across = p
        .pages
        .get(page)
        .and_then(|g| match &g.show {
            Some(Show::Layout { layout }) => {
                app.session.project.layouts.iter().find(|l| l.name.eq_ignore_ascii_case(layout)).map(|l| (l.width, l.height))
            }
            _ => None,
        })
        .unwrap_or((p.width, p.height));
    // As sharp as the screen, within what a page's steps may take together.
    let steps = steps_of(app, s, page) as f64;
    let fit = f64::from(wide).min(f64::from(screen.height() * ctx.pixels_per_point()) * across.0 / across.1.max(1.0));
    let most = (MOST_PIXELS / steps * across.0 / across.1.max(1.0)).sqrt();
    let dpi = (fit.min(most).min(2560.0) / across.0.max(1.0) * 25.4).clamp(20.0, 400.0);
    let (_, tex) = crate::docpanes::drawn(app, ctx, (s.presentation, page, step), dpi);
    s.drawn.insert((page, step), Drawn { tex, landed, at: ctx.input(|i| i.time) });
    ctx.request_repaint();
}

fn fitted(room: Rect, w: f64, h: f64) -> Rect {
    let k = (f64::from(room.width()) / w.max(1.0)).min(f64::from(room.height()) / h.max(1.0));
    Rect::from_center_size(room.center(), vec2((w * k) as f32, (h * k) as f32))
}

fn draw(app: &mut RustGisApp, ui: &Ui, s: &mut Playing, screen: Rect, now: f64) {
    prepare(app, ui.ctx(), s, screen, now);
    crate::docpanes::follow(app, s.presentation, s.page);
    let Some(pres) = app.session.project.presentations.get(s.presentation) else { return };
    let Some(page) = pres.pages.get(s.page) else { return };
    let room = if s.notes && !page.notes.is_empty() { screen.with_max_y(screen.max.y - screen.height() * 0.2) } else { screen };
    let p = ui.painter_at(screen);
    let t = ((now - s.since) / CHANGE_S).clamp(0.0, 1.0);
    let ease = t * t * (3.0 - 2.0 * t);
    let from = s.from.filter(|_| t < 1.0);
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    let one = |at: (usize, usize), alpha: f32, clip: Rect| {
        let p = p.with_clip_rect(clip);
        let Some(g) = pres.pages.get(at.0) else { return };
        if let Some(Show::Cards { cards, steps, .. }) = &g.show {
            let r = fitted(room, pres.width, pres.height);
            let mut p = p;
            p.set_opacity(alpha);
            let step = steps.get(at.1);
            let label = step.map_or("", |s| s.label.as_str());
            let to = step.map_or(cards, |s| &s.cards);
            // Within a page, the charts themselves move.
            let was = from.filter(|f| f.0 == at.0 && at == (s.page, s.step)).and_then(|f| steps.get(f.1)).map(|s| &s.cards);
            // A page's first charts grow from nothing.
            let none: Vec<Chart> = to
                .iter()
                .map(|c| Chart {
                    kind: c.kind.clone(),
                    number: c.number.map(|_| 0.0),
                    items: c.items.iter().map(|i| (i.0.clone(), 0.0)).collect(),
                    ..Chart::default()
                })
                .collect();
            let grows = at == (s.page, s.step) && (from.is_none() || from.is_some_and(|f| f.0 != at.0));
            let shown = match was {
                Some(w) => slides::between_steps(w, to, ease),
                None if grows => to
                    .iter()
                    .zip(slides::between_steps(&none, to, ease))
                    .map(|(c, m)| if matches!(c.kind.as_str(), "bar" | "number" | "table") { m } else { c.clone() })
                    .collect(),
                None => to.clone(),
            };
            // The scale is the whole's, or the numbers' own at the end.
            let shown: Vec<Chart> = shown
                .into_iter()
                .zip(to)
                .map(|(mut m, c)| {
                    if m.scale.is_none() && matches!(c.kind.as_str(), "bar" | "table") {
                        m.scale = Some((0.0, c.items.iter().map(|i| i.1).fold(0.0, f64::max)));
                    }
                    m
                })
                .collect();
            charts_page(&p, r, (pres.width, pres.height), &g.title, label, &shown);
            return;
        }
        match s.drawn.get(&at).map(|d| &d.tex) {
            Some(Ok(tex)) => {
                let size = tex.size_vec2();
                let r = fitted(room, f64::from(size.x), f64::from(size.y));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.image(tex.id(), r, uv, Color32::from_white_alpha((alpha * 255.0) as u8));
            }
            Some(Err(e)) => {
                p.text(room.center(), Align2::CENTER_CENTER, e, FontId::proportional(16.0), Color32::from_gray(200));
            }
            None => {}
        }
    };
    let here = (s.page, s.step);
    let style = match &page.show {
        Some(Show::Frames { style, .. }) if from.is_some_and(|f| f.0 == s.page) => *style,
        _ => Change::Fade,
    };
    let within = is_cards(app, s, s.page) && from.is_some_and(|f| f.0 == s.page);
    match from {
        // The one before stays under it, so nothing dark shows between two alike.
        Some(f) if !within => {
            one(f, 1.0, screen);
            match style {
                Change::Fade => one(here, ease as f32, screen),
                Change::Cut => one(here, 1.0, screen),
                Change::Swipe => {
                    let r = fitted(room, pres.width, pres.height);
                    let x = r.min.x + r.width() * ease as f32;
                    one(here, 1.0, Rect::from_min_max(screen.min, pos2(x, screen.max.y)));
                    p.line_segment([pos2(x, r.min.y), pos2(x, r.max.y)], Stroke::new(3.0, Color32::WHITE));
                }
            }
        }
        _ => one(here, 1.0, screen),
    }
    if !is_cards(app, s, s.page) && !s.drawn.contains_key(&here) {
        p.text(room.center(), Align2::CENTER_CENTER, tl!("Drawing…"), FontId::proportional(16.0), Color32::from_gray(180));
    }
    if room != screen {
        let r = Rect::from_min_max(pos2(screen.min.x, room.max.y), screen.max).shrink2(vec2(24.0, 10.0));
        let g = p.layout(page.notes.clone(), FontId::proportional(17.0), Color32::from_gray(225), r.width());
        p.with_clip_rect(r).galley(r.min, g, Color32::WHITE);
    }
}

/// Seconds between a turning chart's sides.
const SIDE_S: f64 = 0.05;

/// Draws a page's 3D chart over its picture, further round as time goes.
fn turn_chart(app: &RustGisApp, ui: &Ui, s: &mut Playing, screen: Rect, now: f64) {
    let Some(pres) = app.session.project.presentations.get(s.presentation) else { return };
    let Some(page) = pres.pages.get(s.page) else { return };
    let Some(Show::Turning { chart, on: true, round }) = &page.show else {
        s.turning = None;
        return;
    };
    let since = now - s.since - CHANGE_S;
    // Its picture alone while the page comes in.
    let Some(Drawn { tex: Ok(under), .. }) = s.drawn.get(&(s.page, s.step)).filter(|_| since > 0.0) else { return };
    let Some([x, y, w, h]) = rustgis_engine::cmd::presentation::picture_place(&app.session, pres, page) else { return };
    let room = if s.notes && !page.notes.is_empty() { screen.with_max_y(screen.max.y - screen.height() * 0.2) } else { screen };
    let r = fitted(room, f64::from(under.size_vec2().x), f64::from(under.size_vec2().y));
    let k = r.width() / pres.width.max(1.0) as f32;
    let at = Rect::from_min_size(r.min + vec2(x as f32, y as f32) * k, vec2(w as f32, h as f32) * k);
    if s.turning.as_ref().is_none_or(|t| t.page != s.page) {
        let Ok(own) = rustgis_engine::cmd::chart::own_data(chart) else { return };
        s.turning = Some(Turning { page: s.page, own, tex: None });
    }
    let Some(t) = &mut s.turning else { return };
    if t.tex.as_ref().is_none_or(|x| now - x.1 >= SIDE_S) {
        let wide = rustgis_engine::cmd::presentation::CHART_POINTS;
        let ppp = (at.width() * ui.ctx().pixels_per_point() / wide).clamp(0.5, 2.5);
        let size = (wide, wide * at.height() / at.width().max(1.0), ppp);
        let by = since / round.max(1.0) * 360.0;
        match rustgis_engine::cmd::chart::turned(&app.session.project.maps, t.own.as_ref(), chart, by, size) {
            Ok(pm) => {
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                match &mut t.tex {
                    Some((tex, when)) => {
                        tex.set(img, egui::TextureOptions::LINEAR);
                        *when = now;
                    }
                    None => t.tex = Some((ui.ctx().load_texture("turning_chart", img, egui::TextureOptions::LINEAR), now)),
                }
            }
            // Its layer gone: the picture stands.
            Err(_) => return,
        }
    }
    if let Some((tex, _)) = &t.tex {
        ui.painter_at(screen).image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
}

/// The bar along the bottom, while the pointer moves.
fn controls(app: &RustGisApp, ui: &mut Ui, s: &mut Playing, bar: Rect, pages: usize, now: f64) -> Option<Ask> {
    let mut ask = None;
    let n = steps_of(app, s, s.page);
    let ready = (0..n).filter(|k| s.drawn.contains_key(&(s.page, *k))).count();
    let waits = n > 1 && ready < n && !is_cards(app, s, s.page);
    ui.painter().rect_filled(bar, 0.0, Color32::from_black_alpha(170));
    let mut ui = ui
        .new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.visuals_mut().override_text_color = Some(Color32::from_gray(235));
    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_gray(60);
    ui.visuals_mut().widgets.hovered.weak_bg_fill = Color32::from_gray(90);
    let mut button = |ui: &mut Ui, label: &str, tip: &str, a: Ask| {
        if ui.button(label).on_hover_text(tip).clicked() {
            ask = Some(a);
        }
    };
    button(&mut ui, "◀", tl!("Page before"), Ask::Page(-1));
    ui.label(format!("{} / {pages}", s.page + 1));
    button(&mut ui, "▶", tl!("Next page"), Ask::Page(1));
    let auto = if s.auto { tl!("Pause") } else { tl!("Play all") };
    button(&mut ui, auto, tl!("The pages turn by themselves (P)"), Ask::Auto);
    button(&mut ui, tl!("Notes"), tl!("The speaker notes under the page (N)"), Ask::Notes);
    button(&mut ui, tl!("End"), tl!("Esc"), Ask::End);
    if n > 1 {
        let mut at = s.step;
        let r = ui.add(egui::Slider::new(&mut at, 0..=n - 1).show_value(false));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Step")));
        if r.changed() {
            s.held = true;
            turn(s, s.page, at, now);
        }
    }
    if waits {
        ui.label(crate::i18n::fmt("Drawing {n} of {total}", &[("n", &ready.to_string()), ("total", &n.to_string())]));
    }
    ask
}

/// Charts drawn on the screen: a page's millimetres in `rect`.
struct OnScreen<'a> {
    p: &'a egui::Painter,
    min: Pos2,
    k: f32,
}

fn color(c: Rgba) -> Color32 {
    Color32::from_rgb(c.r(), c.g(), c.b())
}

impl OnScreen<'_> {
    fn to(&self, x: f64, y: f64) -> Pos2 {
        self.min + vec2(x as f32, y as f32) * self.k
    }
}

impl Canvas for OnScreen<'_> {
    fn rect(&mut self, [x, y, w, h]: [f64; 4], fill: Rgba, _: bool) {
        self.p.rect_filled(Rect::from_min_max(self.to(x, y), self.to(x + w, y + h)), 0.0, color(fill));
    }

    fn text(&mut self, [x, y, w, h]: [f64; 4], size: f64, t: &str, c: Rgba, bold: bool, align: i8) {
        let size = (size as f32 * self.k).max(1.0);
        let font = if bold { crate::theme::semibold(size) } else { FontId::proportional(size) };
        let mid = y + h / 2.0;
        let (at, anchor) = match align {
            0 => (self.to(x + w / 2.0, mid), Align2::CENTER_CENTER),
            1 => (self.to(x + w, mid), Align2::RIGHT_CENTER),
            _ => (self.to(x, mid), Align2::LEFT_CENTER),
        };
        self.p.text(at, anchor, t, font, color(c));
    }

    fn shape(&mut self, rings: &[Vec<[f64; 2]>], fill: Rgba, stroke: Option<Rgba>) {
        // A slice: a fan round its first point.
        for r in rings {
            let pts: Vec<Pos2> = r.iter().map(|p| self.to(p[0], p[1])).collect();
            let mut m = egui::Mesh::default();
            pts.iter().for_each(|q| m.colored_vertex(*q, color(fill)));
            (1..pts.len().saturating_sub(1) as u32).for_each(|i| m.add_triangle(0, i, i + 1));
            self.p.add(egui::Shape::mesh(m));
            if let Some(s) = stroke {
                self.p.add(egui::Shape::closed_line(pts, Stroke::new(1.0, color(s))));
            }
        }
    }

    fn line(&mut self, pts: &[[f64; 2]], c: Rgba) {
        let pts = pts.iter().map(|p| self.to(p[0], p[1])).collect();
        self.p.add(egui::Shape::line(pts, Stroke::new(0.8 * self.k, color(c))));
    }

    fn map(&mut self, items: &[(String, f64)], [x, y, w, h]: [f64; 4], of: &dyn Fn(f64) -> Rgba) -> bool {
        let long = items.iter().map(|i| i.0.len()).max().unwrap_or(2);
        let n = if long <= 2 { 0 } else { usize::from(long > 4) + 1 };
        let Some(level) = placemap::level(n) else { return false };
        let values: HashMap<&str, f64> = items.iter().map(|i| (i.0.as_str(), i.1)).collect();
        let near = |code: &str| n == 0 || values.keys().any(|k| k.get(..2) == code.get(..2));
        let all: Vec<_> =
            level.places.iter().filter(|p| near(&p.code)).map(|p| (values.get(p.code.as_str()).copied(), p.shape())).collect();
        let e = all
            .iter()
            .map(|a| a.1.bbox)
            .filter(|b| b[0].is_finite())
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, b| [e[0].min(b[0]), e[1].min(b[1]), e[2].max(b[2]), e[3].max(b[3])]);
        if e[2] <= e[0] {
            return true;
        }
        let across = ((e[1] + e[3]) / 2.0).to_radians().cos();
        let s = (w / ((e[2] - e[0]) * across)).min(h / (e[3] - e[1]));
        let (x0, y0) = (x + (w - (e[2] - e[0]) * across * s) / 2.0, y + (h + (e[3] - e[1]) * s) / 2.0);
        let to = |q: &[f64; 2]| self.to(x0 + (q[0] - e[0]) * across * s, y0 - (q[1] - e[1]) * s);
        let mut mesh = egui::Mesh::default();
        let mut fill = |s: &placemap::Shape, c: Color32| {
            let start = mesh.vertices.len() as u32;
            s.pts.iter().for_each(|q| mesh.colored_vertex(to(q), c));
            s.tris.iter().for_each(|v| mesh.add_triangle(start + v[0], start + v[1], start + v[2]));
        };
        for l in placemap::lake().iter().filter(|l| l.bbox[0] > e[0] && l.bbox[2] < e[2] && l.bbox[1] > e[1] && l.bbox[3] < e[3]) {
            fill(l, placemap::WATER);
        }
        for (v, s) in &all {
            fill(s, v.map_or(Color32::from_rgb(228, 231, 235), |v| color(of(v))));
        }
        self.p.add(egui::Shape::mesh(mesh));
        for r in all.iter().flat_map(|a| &a.1.rings) {
            let mut pts: Vec<Pos2> = Vec::new();
            for q in r.iter().map(to) {
                if pts.last().is_none_or(|l| l.distance_sq(q) > 0.5) {
                    pts.push(q);
                }
            }
            if pts.len() > 2 {
                self.p.add(egui::Shape::closed_line(pts, Stroke::new(0.7, Color32::WHITE)));
            }
        }
        true
    }
}

/// A page of charts in `rect`: its title, its step's label, large, and the charts.
pub(crate) fn charts_page(p: &egui::Painter, rect: Rect, (w, h): (f64, f64), title: &str, label: &str, cards: &[Chart]) {
    p.rect_filled(rect, 0.0, Color32::WHITE);
    let mut on = OnScreen { p, min: rect.min, k: rect.width() / w.max(1.0) as f32 };
    slides::cards_page(&mut on, title, label, cards, (w, h));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_show_plays_its_steps_and_pages() {
        let mut app = RustGisApp::with_sample();
        app.run("presentation.new", json!({"name": "Talk"})).unwrap();
        app.run("presentation.blankPage", json!({"title": "End"})).unwrap();
        let card = |v: f64| json!([{"kind": "bar", "title": "Area", "items": [["Forest", v], ["Rice", 9.0]], "span": 2, "tall": false}, {"kind": "map", "title": "Map", "items": [["08", v]], "span": 2, "tall": false}]);
        let steps = json!([{"label": "2015", "cards": card(3.0)}, {"label": "2024", "cards": card(12.0)}]);
        app.run("presentation.cardsPage", json!({"title": "Area", "cards": card(3.0), "steps": steps, "at": 1})).unwrap();
        app.run("ui.present", json!({"page": 1})).unwrap();
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(900.0, 520.0)).build_ui_state(
            move |ui, app: &mut RustGisApp| {
                if !fonts {
                    crate::theme::install_fonts(ui.ctx(), &[], None);
                    fonts = true;
                    return;
                }
                show(app, ui);
            },
            app,
        );
        h.run_steps(3);
        let at = |h: &egui_kittest::Harness<'_, RustGisApp>| h.state().docs.show.as_ref().map(|s| (s.page, s.step));
        assert_eq!(at(&h), Some((1, 0)));
        h.key_press(Key::ArrowDown);
        h.run_steps(3);
        assert_eq!(at(&h), Some((1, 1)), "a step by hand");
        h.key_press(Key::ArrowRight);
        h.run_steps(3);
        assert_eq!(at(&h), Some((2, 0)));
        assert!(h.state().docs.show.as_ref().is_some_and(|s| s.drawn.contains_key(&(2, 0))));
        h.key_press(Key::Home);
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!((at(&h), h.state().docs.page), (None, 0));
    }

    #[test]
    fn steps_wait_for_their_time() {
        let mut app = RustGisApp::with_sample();
        app.run("presentation.new", json!({"name": "Talk"})).unwrap();
        let cards = json!([{"kind": "number", "title": "N", "number": 1.0, "span": 1, "tall": false}]);
        let steps = json!([{"label": "a", "cards": cards}, {"label": "b", "cards": cards}]);
        app.run("presentation.cardsPage", json!({"title": "N", "cards": cards, "steps": steps, "at": 0})).unwrap();
        start(&mut app, &json!({"page": 0})).unwrap();
        let mut s = app.docs.show.take().unwrap();
        s.since = 0.0;
        advance(&app, &mut s, 2, 1.0);
        assert_eq!(s.step, 0);
        advance(&app, &mut s, 2, 2.1);
        assert_eq!((s.page, s.step), (0, 1));
        // It stays on the last, unless the pages turn by themselves.
        advance(&app, &mut s, 2, 9.0);
        assert_eq!(s.page, 0);
        assert!(act(&app, &mut s, Ask::Auto, 2, 9.0));
        advance(&app, &mut s, 2, 12.0);
        assert_eq!((s.page, s.step), (1, 0));
        assert!(!act(&app, &mut s, Ask::End, 2, 12.0));
    }
}

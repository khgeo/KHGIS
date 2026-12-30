//! The Layer Room: the Layer Explorer's layers as sheets of glass over a table, in the same room
//! high over a city as the 3D Model tab's Hologram Room. Pulled apart they are seen one by one;
//! put together they are the map again, flat on the table.

use egui::{Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::Rgba;
use rustgis_engine::render::layout::SlabPicture;

use crate::RustGisApp;
use crate::document::save;
use crate::model3d::{Camera, Eye, Room, V3, add, ink, mul, png};

/// Half of the table's side, in the room's metres.
const HALF: f64 = 5.0;
/// The bottom sheet lies this far over the table.
const LOW: f64 = 0.03;
/// A picture slower than this, in seconds, is made coarser while things move.
const SLOW: f64 = 0.03;
const CHIP: u32 = 44;

/// A sheet's picture and its halves, quarters and so on, for what is seen smaller.
struct Sheet {
    name: String,
    color: [f32; 3],
    whole: bool,
    levels: Vec<(usize, Vec<[f32; 4]>)>,
}

impl Sheet {
    fn new(s: &SlabPicture, whole: bool) -> Sheet {
        let n = s.pixmap.width().min(s.pixmap.height()) as usize;
        let wide = s.pixmap.width() as usize;
        let px = s.pixmap.pixels();
        let first: Vec<[f32; 4]> = (0..n * n)
            .map(|i| {
                let c = px[i / n * wide + i % n];
                // What is dark as ink is lit a little, to be seen against the room.
                let a = f32::from(c.alpha());
                let c = [c.red(), c.green(), c.blue()].map(f32::from);
                let dim = (1.0 - (c[0].max(c[1]).max(c[2]) / a.max(1.0)) / 0.5).clamp(0.0, 1.0);
                let lift = if whole { 0.0 } else { dim * 0.42 * a };
                [c[0] + lift * 0.62, c[1] + lift * 0.9, c[2] + lift, a]
            })
            .collect();
        let mut levels = vec![(n, first)];
        while levels.len() < 7 && levels.last().is_some_and(|l| l.0 >= 16) {
            let Some((n, p)) = levels.last() else { break };
            let m = n / 2;
            let at = |x: usize, y: usize| p[y * n + x];
            let half = (0..m * m)
                .map(|i| {
                    let (x, y) = (i % m * 2, i / m * 2);
                    let all = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
                    [0, 1, 2, 3].map(|k| all.iter().map(|c| c[k]).sum::<f32>() / 4.0)
                })
                .collect();
            levels.push((m, half));
        }
        Sheet { name: s.name.clone(), color: [s.color.r(), s.color.g(), s.color.b()].map(f32::from), whole, levels }
    }

    /// Its colour and how much it covers, at a place from its north-west corner (0 to 1 each way),
    /// where a pixel is so large a share of its side.
    fn at(&self, u: f64, v: f64, pixel: f64) -> [f32; 4] {
        let n = self.levels.first().map_or(1, |l| l.0) as f64;
        let level = ((pixel * n).max(1.0).log2() - 0.25).max(0.0).round() as usize;
        let Some((n, p)) = self.levels.get(level.min(self.levels.len().saturating_sub(1))) else { return [0.0; 4] };
        let last = (*n - 1) as f64;
        let (x, y) = ((u * *n as f64 - 0.5).clamp(0.0, last), (v * *n as f64 - 0.5).clamp(0.0, last));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = ((x - i as f64) as f32, (y - j as f64) as f32);
        let (i1, j1) = ((i + 1).min(n - 1), (j + 1).min(n - 1));
        let (a, b, c, d) = (p[j * n + i], p[j * n + i1], p[j1 * n + i], p[j1 * n + i1]);
        [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

/// What the picture is of: made again when any of it changes.
#[derive(Clone, PartialEq)]
struct Made {
    camera: Camera,
    size: [usize; 2],
    drawn: u64,
    apart: f64,
    show: Vec<f32>,
    over: Option<usize>,
    coarse: u8,
}

/// A name on glass, as the text engine sets it (Khmer among others).
struct Chip {
    name: String,
    image: egui::TextureHandle,
    rgba: Vec<u8>,
    size: [usize; 2],
}

#[derive(Default)]
pub struct LayerRoom {
    camera: Option<Camera>,
    /// The drawing of the layers the sheets are of.
    of: u64,
    sheets: Vec<Sheet>,
    chips: Vec<Chip>,
    /// How much of each sheet shows, on its way to what it is to be.
    show: Vec<f32>,
    made: Option<Made>,
    image: Option<egui::TextureHandle>,
    took: f64,
}

/// How the stack stands: how far apart (0 to 1), how much of each sheet is to show, the one
/// brought forward, and whether it turns by itself.
pub struct Stand {
    pub apart: f32,
    pub opacity: Vec<f32>,
    pub alone: Option<usize>,
    pub spin: bool,
}

/// How high a sheet lies, counted from the top.
fn height(i: usize, n: usize, apart: f64) -> f64 {
    let gap = (5.8 / n.saturating_sub(1).max(1) as f64).min(1.5);
    LOW + (n - 1 - i) as f64 * (gap * apart + 0.004)
}

fn room(n: usize) -> Room {
    Room::about(HALF, height(0, n.max(1), 1.0))
}

fn beginning(n: usize, w: f64, h: f64) -> Camera {
    let mut c = Camera { round: -1.86, above: 0.5, ..Camera::default() };
    let top = height(0, n.max(1), 1.0);
    c.fit([[-HALF, -HALF, -0.2], [HALF, HALF, top]], w, h);
    // (A box's corners take more room than what is seen of it.)
    c.far *= 0.9;
    c
}

/// The sheets a line of sight goes through, the nearest first: which, how far, and where on it
/// from its north-west corner.
fn through(o: V3, d: V3, n: usize, apart: f64) -> impl Iterator<Item = (usize, f64, f64, f64)> {
    let down = d[2] < 0.0;
    (0..n).filter_map(move |k| {
        let i = if down { k } else { n - 1 - k };
        if d[2].abs() < 1e-6 {
            return None;
        }
        let t = (height(i, n, apart) - o[2]) / d[2];
        let (u, v) = ((o[0] + d[0] * t + HALF) / (2.0 * HALF), (HALF - o[1] - d[1] * t) / (2.0 * HALF));
        (t > 0.05 && (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then_some((i, t, u, v))
    })
}

impl LayerRoom {
    /// Forgets its pictures (the explorer was closed), not where it was looked at from.
    pub fn rest(&mut self) {
        *self = LayerRoom { camera: self.camera, ..LayerRoom::default() };
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.sheets.len()
    }

    pub fn look_again(&mut self) {
        self.camera = None;
    }

    pub fn look_down(&mut self) {
        if let Some(c) = &mut self.camera {
            (c.round, c.above) = (-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        }
    }

    /// Takes the layers as they were last drawn.
    pub fn follow(&mut self, ctx: &egui::Context, slabs: &[SlabPicture], whole: bool, drawing: u64) {
        if self.of != drawing || self.sheets.len() != slabs.len() {
            let n = slabs.len();
            self.sheets = slabs.iter().enumerate().map(|(i, s)| Sheet::new(s, whole && i + 1 == n)).collect();
            self.of = drawing;
            if self.show.len() != n {
                self.show = vec![1.0; n];
                self.camera = None;
            }
        }
        // (On the web a script's letters come when first asked for: made again until they have.)
        let whole = |c: &Chip, s: &Sheet| c.name == s.name;
        if self.chips.len() != self.sheets.len() || !self.chips.iter().zip(&self.sheets).all(|(c, s)| whole(c, s)) {
            let mut missing = false;
            self.chips = self
                .sheets
                .iter()
                .filter_map(|s| {
                    let short: String =
                        if s.name.chars().count() > 34 { s.name.chars().take(32).chain(['…']).collect() } else { s.name.clone() };
                    let (b, w, h) = rustgis_engine::render::sign_png(&short, CHIP, Rgba::rgb(234, 250, 252), Some(Rgba::rgb(14, 38, 48)))?;
                    let gone = rustgis_engine::render::fonts::peek_missing_text();
                    let lacks = gone.iter().any(|(_, c)| c.iter().any(|c| short.contains(*c)));
                    missing |= lacks;
                    let rgba = image::load_from_memory(&b).ok()?.to_rgba8().into_raw();
                    let size = [w as usize, h as usize];
                    let im = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                    let image = ctx.load_texture("layer_room_name", im, egui::TextureOptions::LINEAR);
                    // (A name that lacks letters doesn't pass for made.)
                    Some(Chip { name: if lacks { String::new() } else { s.name.clone() }, image, rgba, size })
                })
                .collect();
            if missing {
                ctx.request_repaint_after(std::time::Duration::from_millis(400));
            }
        }
    }

    /// Where each name goes: at the end of its sheet nearest the picture's left side, apart from
    /// one another, and the place on its sheet it speaks for.
    fn names(&self, eye: &Eye, apart: f64, high: f32) -> Vec<(usize, Pos2, Pos2)> {
        let n = self.sheets.len();
        // (The same corner for all, by where the table's is.)
        let corners = [[-HALF, -HALF], [HALF, -HALF], [HALF, HALF], [-HALF, HALF]];
        let left = |c: &[f64; 2]| eye.see([c[0], c[1], LOW]).map_or(f64::INFINITY, |p| p[0]);
        let [x, y] = corners.into_iter().min_by(|a, b| left(a).total_cmp(&left(b))).unwrap_or(corners[0]);
        let mut out: Vec<(usize, Pos2, Pos2)> = (0..n)
            .filter_map(|i| {
                let at = eye.see([x, y, height(i, n, apart)])?;
                let at = pos2(at[0] as f32, at[1] as f32);
                Some((i, at, at))
            })
            .collect();
        // From the lowest up: none over another.
        let mut last = f32::INFINITY;
        for (_, p, _) in out.iter_mut().rev() {
            p.y = p.y.min(last - high * 1.12);
            last = p.y;
        }
        out
    }

    /// The room and its sheets, seen by an eye.
    fn picture(&self, eye: &Eye, apart: f64, over: Option<usize>) -> Vec<u8> {
        let (w, h) = (eye.size[0] as usize, eye.size[1] as usize);
        let n = self.sheets.len();
        let room = room(n);
        let grain = 1.0 / eye.grain(add(eye.at, eye.fore));
        let pixel = |t: f64| grain * t;
        let mut out = vec![255u8; w * h * 4];
        // (Together they are the map as it is, not seen through so much glass.)
        let thick = (apart * 4.0).min(1.0) as f32;
        for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (o, d) = eye.ray((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let (mut c, mut left) = ([0.0f32; 3], 1.0f32);
            for (k, t, u, v) in through(o, d, n, apart) {
                let (Some(s), show) = (self.sheets.get(k), self.show.get(k).copied().unwrap_or(1.0)) else { continue };
                if show < 0.004 {
                    continue;
                }
                let foot = pixel(t) / d[2].abs().max(0.5);
                let of = s.at(u, v, foot / (2.0 * HALF));
                let mut own = [of[0], of[1], of[2]].map(|v| v * show);
                let mut a = of[3] / 255.0 * show;
                if !s.whole {
                    // Glass: a breath of its own light, and less of what is under it.
                    let k = (1.0 - a) * show;
                    for (v, g) in own.iter_mut().zip([15.0, 40.0, 46.0]) {
                        *v += g * k * 0.5 * thick;
                    }
                    a += k * 0.07 * thick;
                }
                // Its edges are lit, in its layer's colour and the room's.
                let edge = u.min(v).min(1.0 - u).min(1.0 - v) * 2.0 * HALF;
                let lit = if over == Some(k) { 1.0 } else { 0.62 };
                let line =
                    (((0.03 - edge) / foot.max(1e-6) + 0.5).clamp(0.0, 1.0) as f32).max(0.5 * (-edge / 0.05).exp() as f32) * lit * show;
                let rim = [126.0, 234.0, 242.0];
                for i in 0..3 {
                    own[i] = own[i] * (1.0 - line) + (s.color[i] * 0.45 + rim[i] * 0.62).min(255.0) * line;
                }
                a = a + (1.0 - a) * line;
                for i in 0..3 {
                    c[i] += own[i] * left;
                }
                left *= 1.0 - a;
                if left < 0.004 {
                    break;
                }
            }
            if left >= 0.004 {
                let (_, back) = room.seen(o, d, &pixel);
                for i in 0..3 {
                    // (Dimmer behind the glass, for it to stand out.)
                    c[i] += back[i] * left * (1.0 - 0.28 * thick);
                }
            }
            for i in 0..3 {
                px[i] = c[i].clamp(0.0, 255.0) as u8;
            }
        }
        out
    }

    /// The sheet at a place in the picture: the nearest with something drawn there, or the
    /// nearest of all.
    fn hit(&self, eye: &Eye, x: f64, y: f64, apart: f64) -> Option<usize> {
        let (o, d) = eye.ray(x, y);
        let n = self.sheets.len();
        let shows = |i: usize| self.show.get(i).is_none_or(|s| *s > 0.4);
        let on = through(o, d, n, apart).filter(|s| shows(s.0)).find(|(i, _, u, v)| self.sheets[*i].at(*u, *v, 0.004)[3] > 60.0);
        on.or_else(|| through(o, d, n, apart).find(|s| shows(s.0))).map(|s| s.0)
    }

    /// Draws the room in `rect`. A sheet that was clicked comes back.
    pub fn show(&mut self, ui: &Ui, rect: Rect, stand: &Stand) -> Option<usize> {
        let size = [rect.width().max(1.0) as usize, rect.height().max(1.0) as usize];
        let (w, h) = (size[0] as f64, size[1] as f64);
        let r = ui.interact(rect, egui::Id::unique("layer_room"), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, tl!("Layer Room")));
        let n = self.sheets.len();
        let mut camera = self.camera.unwrap_or_else(|| beginning(n, w, h));
        let was = camera;
        // Turned, moved and neared, as in the 3D Model tab.
        let dt = f64::from(ui.input(|i| i.stable_dt)).min(0.1);
        let (delta, shift) = (r.drag_delta(), ui.input(|i| i.modifiers.shift));
        let fingers = ui.input(|i| i.multi_touch());
        if let Some(f) = fingers.filter(|_| r.dragged() || r.hovered()) {
            camera.far /= f64::from(f.zoom_delta.max(0.2));
        } else if r.dragged_by(PointerButton::Primary) && !shift {
            camera.turn(f64::from(delta.x), f64::from(delta.y));
        } else if r.dragged() {
            let eye = camera.over(w, h);
            let k = 1.0 / eye.grain(camera.target);
            camera.target = add(camera.target, add(mul(eye.right, -f64::from(delta.x) * k), mul(eye.up, f64::from(delta.y) * k)));
        }
        if r.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            camera.far *= (-f64::from(scroll) * 0.0016).exp() / f64::from(zoom.max(0.2));
        }
        if stand.spin {
            camera.round += dt * 0.22;
            ui.ctx().request_repaint();
        }
        camera.far = camera.far.clamp(3.0, 60.0);
        // Not from under the table.
        camera.above = camera.above.clamp(0.06, std::f64::consts::FRAC_PI_2);
        self.camera = Some(camera);
        // Each sheet comes and goes softly.
        let mut moving = camera != was || stand.spin;
        for (i, s) in self.show.iter_mut().enumerate() {
            let base = self.sheets.get(i).is_some_and(|s| s.whole);
            // (Under one alone the whole map stays, faint, to tell the place by.)
            let part = if stand.alone.is_none_or(|k| k == i) {
                1.0
            } else if base {
                0.38
            } else {
                0.05
            };
            let to = stand.opacity.get(i).copied().unwrap_or(1.0) * part;
            let step = dt as f32 * 4.0;
            if (*s - to).abs() > 1e-3 {
                *s = if (*s - to).abs() <= step { to } else { *s + step * (to - *s).signum() };
                moving = true;
                ui.ctx().request_repaint();
            }
        }
        let apart = f64::from(stand.apart);
        moving |= self.made.as_ref().is_some_and(|m| m.apart != apart);
        let eye = camera.over(w, h);
        let ppp = ui.ctx().pixels_per_point();
        let high = 20.0f32;
        let names = self.names(&eye, apart, high);
        let place = |i: usize, p: Pos2| {
            let c = self.chips.get(i)?;
            let wide = high * c.size[0] as f32 / c.size[1] as f32;
            let x = (p.x - wide - 14.0).clamp(4.0, (rect.width() - wide - 4.0).max(4.0));
            Some(Rect::from_min_size(rect.min + vec2(x, p.y - high * 0.5), vec2(wide, high)))
        };
        // Pointed at: a name, or a sheet.
        let named = stand.apart > 0.12;
        let at = r.hover_pos().filter(|_| !r.dragged());
        let over = at.and_then(|p| {
            let on = names.iter().filter(|_| named).find(|(i, q, _)| place(*i, *q).is_some_and(|r| r.expand(2.0).contains(p)));
            on.map(|n| n.0).or_else(|| {
                let q = p - rect.min;
                self.hit(&eye, f64::from(q.x), f64::from(q.y), apart).filter(|_| named)
            })
        });
        let by = if self.took > SLOW * 4.0 { 3 } else { 2 };
        let mut of = Made { camera, size, drawn: self.of, apart, show: self.show.clone(), over: over.or(stand.alone), coarse: 1 };
        if moving && self.took > SLOW {
            of.coarse = by;
        }
        if self.made.as_ref() != Some(&of) {
            let clock = web_time::Instant::now();
            // (As fine as the screen, on one that has more pixels to a point.)
            let k = if of.coarse > 1 { 1.0 / f64::from(of.coarse) } else { f64::from(ppp).clamp(1.0, 1.5) };
            let fine = camera.over((w * k).floor().max(1.0), (h * k).floor().max(1.0));
            let rgba = self.picture(&fine, apart, of.over);
            let im = egui::ColorImage::from_rgba_unmultiplied([fine.size[0] as usize, fine.size[1] as usize], &rgba);
            match &mut self.image {
                Some(t) => t.set(im, egui::TextureOptions::LINEAR),
                None => self.image = Some(ui.ctx().load_texture("layer_room", im, egui::TextureOptions::LINEAR)),
            }
            if of.coarse == 1 {
                self.took = clock.elapsed().as_secs_f64();
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(90));
            }
            self.made = Some(of);
        }
        let p = ui.painter().with_clip_rect(rect);
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if let Some(t) = &self.image {
            p.image(t.id(), rect, all, Color32::WHITE);
        }
        if named {
            for [a, b] in self.threads(&eye, apart) {
                p.line_segment(
                    [a + rect.min.to_vec2(), b + rect.min.to_vec2()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 236, 244, 70)),
                );
            }
            for (i, q, on) in &names {
                let (Some(c), Some(b)) = (self.chips.get(*i), place(*i, *q)) else { continue };
                let faint = if stand.alone.is_some_and(|k| k != *i) { 0.35 } else { 1.0 };
                let tint = |c: Color32| c.gamma_multiply(faint);
                p.line_segment(
                    [pos2(b.max.x, b.center().y), rect.min + on.to_vec2()],
                    Stroke::new(1.0, tint(Color32::from_rgba_unmultiplied(150, 236, 244, 130))),
                );
                p.image(c.image.id(), b, all, tint(Color32::WHITE));
                let [x, y, z] = self.sheets.get(*i).map_or([255.0; 3], |s| s.color).map(|v| v as u8);
                p.rect_filled(Rect::from_min_max(b.min, pos2(b.min.x + 3.0, b.max.y)), 0.0, tint(Color32::from_rgb(x, y, z)));
                if over == Some(*i) {
                    p.rect_stroke(b, 0.0, Stroke::new(1.0, Color32::from_rgb(126, 234, 242)), egui::StrokeKind::Outside);
                }
            }
        }
        if self.sheets.is_empty() {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tl!("Turn on a layer to explore it"),
                FontId::proportional(14.0),
                Color32::from_gray(220),
            );
        }
        if over.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        r.clicked().then_some(over).flatten()
    }

    /// The threads the sheets hang on, at their corners.
    fn threads(&self, eye: &Eye, apart: f64) -> Vec<[Pos2; 2]> {
        let top = height(0, self.sheets.len().max(1), apart);
        [[-HALF, -HALF], [HALF, -HALF], [HALF, HALF], [-HALF, HALF]]
            .into_iter()
            .filter_map(|[x, y]| eye.line([x, y, LOW], [x, y, top]))
            .map(|l| l.map(|q| pos2(q[0] as f32, q[1] as f32)))
            .collect()
    }

    /// The room as it is seen, with its names, as a PNG so many pixels wide.
    pub fn photo(&self, wide: usize, stand: &Stand) -> Option<Result<Vec<u8>, String>> {
        let m = self.made.as_ref()?;
        let k = wide as f64 / m.size[0].max(1) as f64;
        let (w, h) = (wide, (m.size[1] as f64 * k) as usize);
        let eye = m.camera.over(w as f64, h as f64);
        let mut out = self.picture(&eye, m.apart, stand.alone);
        if stand.apart > 0.12 {
            for [a, b] in self.threads(&eye, m.apart) {
                ink(&mut out, w, h, [[a.x, a.y], [b.x, b.y]], k as f32, [150, 236, 244, 70]);
            }
            let high = 20.0 * k as f32;
            for (i, p, on) in self.names(&eye, m.apart, high) {
                let Some(c) = self.chips.get(i) else { continue };
                if stand.alone.is_some_and(|k| k != i) {
                    continue;
                }
                let long = high * c.size[0] as f32 / c.size[1] as f32;
                let (x0, y0) = ((p.x - long - 14.0 * k as f32).max(4.0), p.y - high / 2.0);
                ink(&mut out, w, h, [[x0 + long, p.y], [on.x, on.y]], k as f32, [150, 236, 244, 130]);
                for y in 0..high as usize {
                    for x in 0..long as usize {
                        let (px, py) = (x0 as i64 + x as i64, y0 as i64 + y as i64);
                        if px < 0 || py < 0 || px as usize >= w || py as usize >= h {
                            continue;
                        }
                        let (sx, sy) = (x * c.size[0] / long.max(1.0) as usize, y * c.size[1] / high.max(1.0) as usize);
                        let from = (sy.min(c.size[1] - 1) * c.size[0] + sx.min(c.size[0] - 1)) * 4;
                        let to = (py as usize * w + px as usize) * 4;
                        out[to..to + 3].copy_from_slice(&c.rgba[from..from + 3]);
                    }
                }
            }
        }
        Some(png(&out, w, h))
    }
}

/// Saves the room as it is seen as a picture.
pub fn save_picture(app: &mut RustGisApp, stand: &Stand) {
    let name = app.session.map().name.clone();
    match app.ws.explode.glass.photo(2400, stand) {
        Some(Ok(b)) => save(app, &format!("{name} {}.png", tl!("Layers")), "png", tl!("Layer Room"), b),
        Some(Err(e)) => app.session.notify(e, true),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets_are_met_nearest_first_and_lie_flat_together() {
        assert!(height(0, 5, 0.0) < 0.1 && height(0, 5, 1.0) > 4.0 && height(4, 5, 1.0) == LOW);
        // From above the top one comes first, from below the lowest; the north-west corner is 0, 0.
        let down: Vec<_> = through([-4.9, 4.9, 20.0], [0.0, 0.0, -1.0], 3, 1.0).collect();
        assert_eq!(down.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(down[0].2 < 0.02 && down[0].3 < 0.02);
        let up: Vec<_> = through([0.0, 0.0, -1.0], [0.0, 0.0, 1.0], 3, 1.0).map(|s| s.0).collect();
        assert_eq!(up, [2, 1, 0]);
        assert_eq!(through([9.0, 0.0, 20.0], [0.0, 0.0, -1.0], 3, 1.0).count(), 0, "beside them");
    }
}

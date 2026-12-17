//! Motion Studio's composition: a map video made of keyframes on a timeline, as After Effects
//! and Google Earth Studio make one. The camera moves through its keyframes (where, how near,
//! which way it faces and how far it tilts), layers fade in and out and lines draw themselves
//! along their length, and titles come and go over the picture.
//!
//! Everything here is plain values: [`Motion::at`] says what the frame at a time shows, and
//! [`Motion::apply`] puts it on a map (a copy, for an export) to be drawn.

use rustgis_geom::Coord;
use serde::{Deserialize, Serialize};

/// The least and most a composition lasts, in seconds.
pub const DURATION: (f64, f64) = (1.0, 600.0);
/// The frame rates offered.
pub const FPS: [f64; 4] = [12.0, 24.0, 25.0, 30.0];
/// The most keyframes on a track, and the most titles.
pub const MOST_KEYS: usize = 500;

/// How a keyframe is reached from the one before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ease {
    /// Slow out and slow in (After Effects' Easy Ease).
    #[default]
    Smooth,
    /// At an even speed.
    Linear,
    /// Holds the previous keyframe, then jumps.
    Hold,
    /// Rises and comes down again on the way (Google Earth Studio's fly-to): between two places
    /// far apart the camera climbs to see both, then descends.
    Fly,
}

impl Ease {
    pub fn code(self) -> &'static str {
        match self {
            Ease::Smooth => "smooth",
            Ease::Linear => "linear",
            Ease::Hold => "hold",
            Ease::Fly => "fly",
        }
    }

    pub fn parse(s: &str) -> Option<Ease> {
        match s {
            "smooth" => Some(Ease::Smooth),
            "linear" => Some(Ease::Linear),
            "hold" => Some(Ease::Hold),
            "fly" => Some(Ease::Fly),
            _ => None,
        }
    }

    /// The share of the way done at `t` (0–1) of the time.
    pub fn shape(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::Hold => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Smooth | Ease::Fly => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// A camera keyframe: at `t` seconds the view is centred on (`lon`, `lat`) at 1:`scale`, facing
/// `bearing` degrees and tilted `pitch` degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamKey {
    pub t: f64,
    pub lon: f64,
    pub lat: f64,
    pub scale: f64,
    #[serde(default)]
    pub bearing: f64,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub ease: Ease,
}

/// A value keyframe (a layer's opacity, 0–100 %).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValKey {
    pub t: f64,
    pub value: f64,
    #[serde(default)]
    pub ease: Ease,
}

/// A layer's track: its opacity over time, and when its lines draw themselves (its points and
/// polygons appear one after another) from `reveal.0` to `reveal.1` seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerTrack {
    pub layer: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opacity: Vec<ValKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<(f64, f64)>,
}

/// Where a title stands in the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// A lower third: bottom left, on a band.
    #[default]
    LowerLeft,
    /// In the middle, large (an opening title).
    Center,
    /// Along the top.
    Top,
}

impl Place {
    pub fn code(self) -> &'static str {
        match self {
            Place::LowerLeft => "lowerLeft",
            Place::Center => "center",
            Place::Top => "top",
        }
    }

    pub fn parse(s: &str) -> Option<Place> {
        match s {
            "lowerLeft" => Some(Place::LowerLeft),
            "center" => Some(Place::Center),
            "top" => Some(Place::Top),
            _ => None,
        }
    }
}

/// A title shown from `start` to `end` seconds, fading in and out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Title {
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sub: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub place: Place,
    /// Its size as a share of the frame's height (the subtitle is 60 % of it).
    #[serde(default = "title_size")]
    pub size: f64,
}

fn title_size() -> f64 {
    0.06
}

/// The seconds a title takes to fade in, and out.
pub const FADE: f64 = 0.4;

/// A composition: how long it lasts, its frame rate and size, and its tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    #[serde(default = "ten")]
    pub duration: f64,
    #[serde(default = "twenty_five")]
    pub fps: f64,
    /// The frame's size in pixels.
    #[serde(default = "hd_w")]
    pub width: u32,
    #[serde(default = "hd_h")]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub camera: Vec<CamKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<LayerTrack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<Title>,
}

fn ten() -> f64 {
    10.0
}
fn twenty_five() -> f64 {
    25.0
}
fn hd_w() -> u32 {
    1920
}
fn hd_h() -> u32 {
    1080
}

impl Default for Motion {
    fn default() -> Self {
        Motion { duration: 10.0, fps: 25.0, width: 1920, height: 1080, camera: Vec::new(), tracks: Vec::new(), titles: Vec::new() }
    }
}

/// The view at a moment: where, how near, facing and tilted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub lon: f64,
    pub lat: f64,
    pub scale: f64,
    pub bearing: f64,
    pub pitch: f64,
}

/// The frame sizes offered: name, width and height.
pub const SIZES: [(&str, u32, u32); 6] = [
    ("HD 1080p (16:9)", 1920, 1080),
    ("HD 720p (16:9)", 1280, 720),
    ("4K UHD (16:9)", 3840, 2160),
    ("Square (1:1)", 1080, 1080),
    ("Vertical (9:16)", 1080, 1920),
    ("Cinema (21:9)", 2560, 1080),
];

impl Motion {
    /// Whether there is nothing to save: the default settings and no tracks.
    pub fn is_empty(&self) -> bool {
        *self == Motion::default()
    }

    /// Keeps the values in their ranges (a hand-edited project's included) and each track's keys
    /// in time order.
    pub fn check(&mut self) {
        let fin = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.duration = fin(self.duration, 10.0).clamp(DURATION.0, DURATION.1);
        self.fps = fin(self.fps, 25.0).clamp(1.0, 60.0);
        self.width = self.width.clamp(64, 7680);
        self.height = self.height.clamp(64, 7680);
        let d = self.duration;
        self.camera.retain(|k| k.lon.is_finite() && k.lat.is_finite() && k.scale.is_finite() && k.scale > 0.0);
        for k in &mut self.camera {
            k.t = fin(k.t, 0.0).clamp(0.0, d);
            k.bearing = fin(k.bearing, 0.0);
            k.pitch = fin(k.pitch, 0.0).clamp(0.0, crate::camera::MAX_PITCH);
        }
        self.camera.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.camera.truncate(MOST_KEYS);
        for tr in &mut self.tracks {
            for k in &mut tr.opacity {
                k.t = fin(k.t, 0.0).clamp(0.0, d);
                k.value = fin(k.value, 100.0).clamp(0.0, 100.0);
            }
            tr.opacity.sort_by(|a, b| a.t.total_cmp(&b.t));
            tr.opacity.truncate(MOST_KEYS);
            tr.reveal = tr.reveal.map(|(a, b)| {
                let a = fin(a, 0.0).clamp(0.0, d);
                (a, fin(b, a + 1.0).clamp(a, d))
            });
        }
        self.tracks.retain(|tr| !tr.opacity.is_empty() || tr.reveal.is_some());
        for ti in &mut self.titles {
            ti.start = fin(ti.start, 0.0).clamp(0.0, d);
            ti.end = fin(ti.end, ti.start + 3.0).clamp(ti.start, d);
            ti.size = fin(ti.size, 0.06).clamp(0.01, 0.3);
            ti.text = ti.text.chars().take(200).collect();
            ti.sub = ti.sub.chars().take(300).collect();
        }
        self.titles.truncate(MOST_KEYS);
    }

    /// How many frames the composition has.
    pub fn frames(&self) -> usize {
        ((self.duration * self.fps).round() as usize).max(1)
    }

    /// The camera at `t` seconds: the keyframes before and after it, eased; before the first or
    /// after the last, that one; none without keyframes.
    pub fn shot(&self, t: f64) -> Option<Shot> {
        let keys = &self.camera;
        let first = keys.first()?;
        let shot = |k: &CamKey| Shot { lon: k.lon, lat: k.lat, scale: k.scale, bearing: k.bearing, pitch: k.pitch };
        if t <= first.t || keys.len() == 1 {
            return Some(shot(first));
        }
        let i = keys.iter().rposition(|k| k.t <= t)?;
        let (a, Some(b)) = (&keys[i], keys.get(i + 1)) else { return Some(shot(&keys[i])) };
        let span = (b.t - a.t).max(1e-9);
        let u = ((t - a.t) / span).clamp(0.0, 1.0);
        let e = b.ease.shape(u);
        let lerp = |x: f64, y: f64| x + (y - x) * e;
        // The bearing turns the short way round.
        let mut db = (b.bearing - a.bearing) % 360.0;
        if db > 180.0 {
            db -= 360.0;
        } else if db < -180.0 {
            db += 360.0;
        }
        let mut scale = crate::camera::scale_between(a.scale, b.scale, e);
        if b.ease == Ease::Fly {
            // Up to see both ends of the way at once, at most 1:50 million.
            let (dx, dy) = ((b.lon - a.lon) * a.lat.to_radians().cos().abs().max(0.2), b.lat - a.lat);
            let degrees = (dx * dx + dy * dy).sqrt();
            // About 111 km a degree over a 1000-pixel-wide view of 0.28 mm pixels.
            let needed = (degrees * 111_000.0 / 0.28).min(5.0e7);
            let top = needed.max(a.scale.max(b.scale));
            let bump = (std::f64::consts::PI * e).sin();
            scale = (scale.ln() + (top.ln() - scale.ln()).max(0.0) * bump).exp();
        }
        Some(Shot { lon: lerp(a.lon, b.lon), lat: lerp(a.lat, b.lat), scale, bearing: a.bearing + db * e, pitch: lerp(a.pitch, b.pitch) })
    }

    /// A layer's opacity (0–100 %) at `t`, when its track has keyframes.
    pub fn opacity(&self, layer: &str, t: f64) -> Option<f64> {
        let keys = &self.tracks.iter().find(|tr| tr.layer == layer)?.opacity;
        value_at(keys, t)
    }

    /// The share (0–1) of a layer drawn at `t`, when its track reveals it.
    pub fn revealed(&self, layer: &str, t: f64) -> Option<f64> {
        let (a, b) = self.tracks.iter().find(|tr| tr.layer == layer)?.reveal?;
        Some(if b <= a { if t >= a { 1.0 } else { 0.0 } } else { ((t - a) / (b - a)).clamp(0.0, 1.0) })
    }

    /// A title's opacity (0–1) at `t`: fading in over [`FADE`] seconds and out again.
    pub fn title_alpha(title: &Title, t: f64) -> f64 {
        if t < title.start || t > title.end {
            return 0.0;
        }
        let fade = FADE.min((title.end - title.start) / 2.0).max(1e-6);
        ((t - title.start) / fade).min((title.end - t) / fade).clamp(0.0, 1.0)
    }

    /// The track of `layer`, made if it has none.
    pub fn track_mut(&mut self, layer: &str) -> &mut LayerTrack {
        if let Some(i) = self.tracks.iter().position(|tr| tr.layer == layer) {
            return &mut self.tracks[i];
        }
        self.tracks.push(LayerTrack { layer: layer.to_string(), opacity: Vec::new(), reveal: None });
        let last = self.tracks.len() - 1;
        &mut self.tracks[last]
    }

    /// Puts the frame at `t` on `map`: its camera, each tracked layer's opacity and, with
    /// `reveal`, each revealed layer cut to the share drawn (for an export, on a copy of the map:
    /// the rows are changed).
    pub fn apply(&self, map: &mut crate::Map, t: f64, reveal: bool) {
        if let Some(s) = self.shot(t) {
            if let Some(c) = map.to_map(Coord::new(s.lon, s.lat)) {
                map.camera.center = c;
            }
            map.set_scale(s.scale);
            map.camera.set_bearing(s.bearing);
            map.camera.set_pitch(s.pitch);
        }
        for tr in &self.tracks {
            let Some(layer) = map.layers.iter_mut().find(|l| l.name == tr.layer) else { continue };
            if let Some(o) = value_at(&tr.opacity, t) {
                layer.transparency = (100.0 - o) as f32;
            }
            if reveal && let Some(share) = self.revealed(&tr.layer, t) {
                reveal_rows(&mut layer.dataset, share);
            }
        }
    }
}

/// A value track's value at `t`: the keyframes around it, eased.
pub fn value_at(keys: &[ValKey], t: f64) -> Option<f64> {
    let first = keys.first()?;
    if t <= first.t {
        return Some(first.value);
    }
    let i = keys.iter().rposition(|k| k.t <= t)?;
    let (a, Some(b)) = (&keys[i], keys.get(i + 1)) else { return Some(keys[i].value) };
    let u = ((t - a.t) / (b.t - a.t).max(1e-9)).clamp(0.0, 1.0);
    Some(a.value + (b.value - a.value) * b.ease.shape(u))
}

/// Cuts a layer's rows to the share drawn: each line to that share of its length (from its
/// start), and of points and polygons the first that share of them, in order.
pub fn reveal_rows(ds: &mut rustgis_data::Dataset, share: f64) {
    use rustgis_data::Geometry;
    if share >= 1.0 {
        return;
    }
    let n = ds.features.len();
    let shown = (share.max(0.0) * n as f64).ceil() as usize;
    for i in 0..n {
        let cut = match ds.features.geometry(i) {
            Some(Geometry::Line(parts)) => {
                let total: f64 = parts.iter().map(|p| length(p)).sum();
                let mut left = total * share.max(0.0);
                let mut kept = Vec::new();
                for p in parts {
                    if left <= 0.0 {
                        break;
                    }
                    let (part, used) = head(p, left);
                    left -= used;
                    if part.len() >= 2 {
                        kept.push(part);
                    }
                }
                Some(if kept.is_empty() { None } else { Some(Geometry::Line(kept)) })
            }
            Some(_) if i >= shown => Some(None),
            _ => None,
        };
        if let Some(g) = cut {
            ds.features.set_geometry(i, g);
        }
    }
}

fn length(p: &[Coord]) -> f64 {
    p.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum()
}

/// The first `len` of a line, and how much of `len` it used.
fn head(p: &[Coord], len: f64) -> (Vec<Coord>, f64) {
    let mut out = Vec::new();
    let mut used = 0.0;
    let Some(&first) = p.first() else { return (out, 0.0) };
    out.push(first);
    for w in p.windows(2) {
        let d = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
        if used + d >= len {
            let f = if d > 0.0 { (len - used) / d } else { 0.0 };
            out.push(Coord::new(w[0].x + (w[1].x - w[0].x) * f, w[0].y + (w[1].y - w[0].y) * f));
            return (out, len);
        }
        used += d;
        out.push(w[1]);
    }
    (out, used)
}

/// What a title draws in a frame `w` × `h` pixels: bands behind it (`[x, y, w, h]` and an RGBA
/// colour) and its lines of text (text, x, y of the line's middle, height, bold, align 0 left /
/// 1 centre). The text is white.
pub struct TitleMarks {
    pub bands: Vec<([f64; 4], [u8; 4])>,
    pub lines: Vec<(String, f64, f64, f64, bool, u8)>,
}

/// The accent of a lower third's edge.
pub const ACCENT: [u8; 4] = [45, 140, 235, 255];

/// Where a title's band and lines go in a frame `w` × `h` (see [`TitleMarks`]).
pub fn title_marks(ti: &Title, w: f64, h: f64) -> TitleMarks {
    let px = (ti.size * h).max(6.0);
    let sp = px * 0.6;
    let has_sub = !ti.sub.trim().is_empty();
    // About how wide a line is: half its height a character, a little more for capitals.
    let wide = |t: &str, size: f64| t.chars().count() as f64 * size * 0.56;
    let shade = [0, 0, 0, 150];
    let mut lines = Vec::new();
    let mut bands = Vec::new();
    match ti.place {
        Place::LowerLeft => {
            let x = w * 0.06;
            let bh = px * 1.5 + if has_sub { sp * 1.5 } else { 0.0 };
            let top = h * 0.9 - bh;
            let bw = wide(&ti.text, px).max(if has_sub { wide(&ti.sub, sp) } else { 0.0 }) + px;
            bands.push(([x, top, bw.min(w * 0.88 - x), bh], shade));
            bands.push(([x - px * 0.18, top, px * 0.12, bh], ACCENT));
            lines.push((ti.text.clone(), x + px * 0.5, top + px * 0.78, px, true, 0));
            if has_sub {
                lines.push((ti.sub.clone(), x + px * 0.5, top + px * 1.5 + sp * 0.62, sp, false, 0));
            }
        }
        Place::Center => {
            let bh = px * 1.8 + if has_sub { sp * 1.6 } else { 0.0 };
            let top = (h - bh) / 2.0;
            bands.push(([0.0, top, w, bh], shade));
            lines.push((ti.text.clone(), w / 2.0, top + px * 0.95, px * 1.25, true, 1));
            if has_sub {
                lines.push((ti.sub.clone(), w / 2.0, top + px * 1.8 + sp * 0.6, sp, false, 1));
            }
        }
        Place::Top => {
            let bh = px * 1.6 + if has_sub { sp * 1.4 } else { 0.0 };
            bands.push(([0.0, 0.0, w, bh], shade));
            lines.push((ti.text.clone(), w / 2.0, px * 0.85, px, true, 1));
            if has_sub {
                lines.push((ti.sub.clone(), w / 2.0, px * 1.6 + sp * 0.55, sp, false, 1));
            }
        }
    }
    TitleMarks { bands, lines }
}

/// The frame guide: the largest `w`:`h` box inside a view `vw` × `vh` with a margin, centred,
/// as (left, top, width, height) in the view's points.
pub fn guide(vw: f64, vh: f64, w: u32, h: u32) -> (f64, f64, f64, f64) {
    let (mw, mh) = ((vw - 40.0).max(16.0), (vh - 40.0).max(16.0));
    let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
    let (gw, gh) = if mw / mh > aspect { (mh * aspect, mh) } else { (mw, mw / aspect) };
    ((vw - gw) / 2.0, (vh - gh) / 2.0, gw, gh)
}

/// The frame's time as After Effects writes it: hours, minutes, seconds and frames.
pub fn timecode(t: f64, fps: f64) -> String {
    let fps = fps.max(1.0);
    let frames = (t.max(0.0) * fps).round() as u64;
    let per = fps.round().max(1.0) as u64;
    let (s, fr) = (frames / per, frames % per);
    format!("{}:{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60, fr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(t: f64, lon: f64, scale: f64, ease: Ease) -> CamKey {
        CamKey { t, lon, lat: 11.5, scale, bearing: 0.0, pitch: 0.0, ease }
    }

    #[test]
    fn the_camera_eases_between_its_keyframes() {
        let m =
            Motion { camera: vec![key(0.0, 104.0, 10_000.0, Ease::Smooth), key(4.0, 105.0, 1_000.0, Ease::Linear)], ..Motion::default() };
        let s = m.shot(2.0).unwrap();
        assert!((s.lon - 104.5).abs() < 1e-9);
        assert!((s.scale - 10_000f64.sqrt() * 1_000f64.sqrt()).abs() < 1e-6, "geometric zoom");
        assert_eq!(m.shot(-1.0).unwrap().lon, 104.0);
        assert_eq!(m.shot(9.0).unwrap().lon, 105.0);
        // A fly-to rises on the way.
        let fly =
            Motion { camera: vec![key(0.0, 104.0, 10_000.0, Ease::Smooth), key(4.0, 106.0, 10_000.0, Ease::Fly)], ..Motion::default() };
        assert!(fly.shot(2.0).unwrap().scale > 100_000.0);
        assert!((fly.shot(4.0).unwrap().scale - 10_000.0).abs() < 1e-6);
        // Hold jumps at the keyframe.
        let hold = Motion { camera: vec![key(0.0, 104.0, 1e4, Ease::Smooth), key(4.0, 105.0, 1e4, Ease::Hold)], ..Motion::default() };
        assert_eq!(hold.shot(3.9).unwrap().lon, 104.0);
    }

    #[test]
    fn the_bearing_turns_the_short_way() {
        let mut a = key(0.0, 104.0, 1e4, Ease::Smooth);
        a.bearing = 350.0;
        let mut b = key(2.0, 104.0, 1e4, Ease::Linear);
        b.bearing = 10.0;
        let m = Motion { camera: vec![a, b], ..Motion::default() };
        assert!((m.shot(1.0).unwrap().bearing - 360.0).abs() < 1e-9);
    }

    #[test]
    fn layers_fade_titles_fade_and_lines_draw_themselves() {
        let mut m = Motion::default();
        m.track_mut("roads").opacity =
            vec![ValKey { t: 1.0, value: 0.0, ease: Ease::Linear }, ValKey { t: 3.0, value: 100.0, ease: Ease::Linear }];
        assert_eq!(m.opacity("roads", 2.0), Some(50.0));
        assert_eq!(m.opacity("rivers", 2.0), None);
        m.track_mut("route").reveal = Some((2.0, 6.0));
        assert_eq!(m.revealed("route", 4.0), Some(0.5));
        let ti = Title { text: "Phnom Penh".into(), sub: String::new(), start: 1.0, end: 5.0, place: Place::LowerLeft, size: 0.06 };
        assert_eq!(Motion::title_alpha(&ti, 0.5), 0.0);
        assert!((Motion::title_alpha(&ti, 1.2) - 0.5).abs() < 1e-9);
        assert_eq!(Motion::title_alpha(&ti, 3.0), 1.0);
        let mut ds = rustgis_data::Dataset::new("route", rustgis_data::GeometryType::Polyline, Vec::new());
        ds.push(
            Some(rustgis_data::Geometry::Line(vec![vec![Coord::new(0.0, 0.0), Coord::new(10.0, 0.0), Coord::new(10.0, 10.0)]])),
            Vec::new(),
        );
        reveal_rows(&mut ds, 0.75);
        assert_eq!(
            ds.features.geometry(0).cloned(),
            Some(rustgis_data::Geometry::Line(vec![vec![Coord::new(0.0, 0.0), Coord::new(10.0, 0.0), Coord::new(10.0, 5.0)]]))
        );
    }

    #[test]
    fn the_guide_keeps_the_frame_shape_and_the_timecode_counts_frames() {
        let (_, _, w, h) = guide(1040.0, 640.0, 1920, 1080);
        assert!((w / h - 16.0 / 9.0).abs() < 1e-9 && h <= 600.0);
        assert_eq!(timecode(3.88, 25.0), "0:00:03:22");
        let mut m = Motion { duration: 5.0, ..Motion::default() };
        m.titles.push(Title { text: "x".into(), sub: String::new(), start: 4.0, end: 99.0, place: Place::Top, size: 9.0 });
        m.track_mut("empty");
        m.check();
        assert_eq!((m.titles[0].end, m.titles[0].size), (5.0, 0.3));
        assert!(m.tracks.is_empty(), "a track with nothing on it isn't kept");
    }
}

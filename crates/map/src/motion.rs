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
    /// Places marked on the map: pins dropping in, pulsing dots, callouts and floating text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// Icons travelling along a line layer's line (a route), leaving a trail.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub movers: Vec<Mover>,
    /// Pictures over the frame, or pinned to a place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Picture>,
    /// Video clips and sounds (voice over, music) by their files: put in an MP4 by ffmpeg.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<Media>,
}

/// How a pin shows its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PinStyle {
    /// A map pin dropping in with a bounce, a ring pulsing under it and its label beside it.
    #[default]
    Drop,
    /// A dot with rings pulsing out of it.
    Pulse,
    /// A line drawn out from the place to a box with the label.
    Callout,
    /// Floating text, rising into place.
    Label,
}

impl PinStyle {
    pub const ALL: [PinStyle; 4] = [PinStyle::Drop, PinStyle::Pulse, PinStyle::Callout, PinStyle::Label];
    pub fn code(self) -> &'static str {
        match self {
            PinStyle::Drop => "drop",
            PinStyle::Pulse => "pulse",
            PinStyle::Callout => "callout",
            PinStyle::Label => "label",
        }
    }
    pub fn parse(s: &str) -> Option<PinStyle> {
        PinStyle::ALL.into_iter().find(|p| p.code() == s)
    }
}

/// A place marked from `start` to `end` seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub lon: f64,
    pub lat: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sub: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub style: PinStyle,
    /// Its colour, `[r, g, b]`.
    #[serde(default = "pin_red")]
    pub color: [u8; 3],
}

fn pin_red() -> [u8; 3] {
    [229, 57, 53]
}

/// What travels along a route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Icon {
    #[default]
    Dot,
    Plane,
    Car,
    Boat,
    Walker,
}

impl Icon {
    pub const ALL: [Icon; 5] = [Icon::Dot, Icon::Plane, Icon::Car, Icon::Boat, Icon::Walker];
    pub fn code(self) -> &'static str {
        match self {
            Icon::Dot => "dot",
            Icon::Plane => "plane",
            Icon::Car => "car",
            Icon::Boat => "boat",
            Icon::Walker => "walker",
        }
    }
    pub fn parse(s: &str) -> Option<Icon> {
        Icon::ALL.into_iter().find(|i| i.code() == s)
    }
}

/// An icon going along `layer`'s longest line from `start` to `end` seconds (slowing in and out
/// with `ease`), a trail behind it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mover {
    pub layer: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub icon: Icon,
    #[serde(default = "yes")]
    pub trail: bool,
    #[serde(default = "mover_color")]
    pub color: [u8; 3],
    /// Goes the line's way backwards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// Its own way (longitude, latitude), in place of a layer's line (a template's arc between
    /// two places).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<(f64, f64)>,
}

fn yes() -> bool {
    true
}
fn mover_color() -> [u8; 3] {
    [255, 196, 0]
}

/// A picture (base64 PNG or JPEG) shown from `start` to `end`: centred at (`x`, `y`) shares of
/// the frame `width` of its width across, or at a place (`at`, longitude and latitude); `zoom`
/// grows it slowly over its time (a Ken Burns move).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    #[serde(default)]
    pub name: String,
    pub data: String,
    pub start: f64,
    pub end: f64,
    #[serde(default = "half")]
    pub x: f64,
    #[serde(default = "half")]
    pub y: f64,
    #[serde(default = "quarter")]
    pub width: f64,
    #[serde(default = "full")]
    pub opacity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<(f64, f64)>,
    #[serde(default)]
    pub zoom: f64,
}

fn half() -> f64 {
    0.5
}
fn quarter() -> f64 {
    0.25
}
fn full() -> f64 {
    1.0
}

/// Video or sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    #[default]
    Video,
    Sound,
}

/// A video clip or a sound (a voice over, music) by its file, from `start` seconds: a video to
/// `end`, at (`x`, `y`) shares of the frame, `width` across; a sound at `volume` (1 as it is).
/// Only ffmpeg reads them, when an MP4 is made; elsewhere a video shows as a placeholder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub kind: MediaKind,
    pub path: String,
    pub start: f64,
    pub end: f64,
    #[serde(default = "half")]
    pub x: f64,
    #[serde(default = "half")]
    pub y: f64,
    #[serde(default = "third")]
    pub width: f64,
    #[serde(default = "full")]
    pub volume: f64,
}

fn third() -> f64 {
    0.33
}

/// The most pictures, and the base64 a picture takes.
pub const MOST_PICTURES: usize = 12;
pub const PICTURE_BYTES: usize = 8_000_000;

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
        Motion {
            duration: 10.0,
            fps: 25.0,
            width: 1920,
            height: 1080,
            camera: Vec::new(),
            tracks: Vec::new(),
            titles: Vec::new(),
            pins: Vec::new(),
            movers: Vec::new(),
            images: Vec::new(),
            media: Vec::new(),
        }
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
        let span = |a: &mut f64, b: &mut f64| {
            *a = fin(*a, 0.0).clamp(0.0, d);
            *b = fin(*b, *a + 3.0).clamp(*a, d);
        };
        self.pins.retain(|p| p.lon.is_finite() && p.lat.is_finite());
        for p in &mut self.pins {
            span(&mut p.start, &mut p.end);
            p.lat = p.lat.clamp(-89.9, 89.9);
            p.text = p.text.chars().take(200).collect();
            p.sub = p.sub.chars().take(300).collect();
        }
        self.pins.truncate(MOST_KEYS);
        for m in &mut self.movers {
            span(&mut m.start, &mut m.end);
            m.path.retain(|(x, y)| x.is_finite() && y.is_finite());
            m.path.truncate(20_000);
        }
        self.movers.truncate(MOST_KEYS);
        // A picture too large is dropped, as is one past the count.
        self.images.retain(|p| p.data.len() <= PICTURE_BYTES);
        self.images.truncate(MOST_PICTURES);
        for p in &mut self.images {
            span(&mut p.start, &mut p.end);
            p.x = fin(p.x, 0.5).clamp(-0.5, 1.5);
            p.y = fin(p.y, 0.5).clamp(-0.5, 1.5);
            p.width = fin(p.width, 0.25).clamp(0.02, 2.0);
            p.opacity = fin(p.opacity, 1.0).clamp(0.0, 1.0);
            p.zoom = fin(p.zoom, 0.0).clamp(0.0, 1.0);
            p.at = p.at.filter(|(x, y)| x.is_finite() && y.is_finite());
        }
        for m in &mut self.media {
            span(&mut m.start, &mut m.end);
            m.x = fin(m.x, 0.5).clamp(-0.5, 1.5);
            m.y = fin(m.y, 0.5).clamp(-0.5, 1.5);
            m.width = fin(m.width, 0.33).clamp(0.02, 2.0);
            m.volume = fin(m.volume, 1.0).clamp(0.0, 4.0);
        }
        self.media.truncate(64);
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
    let wide = |t: &str, size: f64| t.chars().count() as f64 * size * 0.64;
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

/// Something drawn over a frame, in its pixels (`x` right, `y` down), colours RGBA.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A rectangle `[x, y, w, h]` with corners rounded `round`.
    Rect {
        r: [f64; 4],
        fill: [u8; 4],
        round: f64,
    },
    /// A filled shape, outlined with `stroke` (its width and colour) when given.
    Poly {
        pts: Vec<(f64, f64)>,
        fill: [u8; 4],
        stroke: Option<(f64, [u8; 4])>,
    },
    Line {
        pts: Vec<(f64, f64)>,
        width: f64,
        color: [u8; 4],
    },
    /// A circle's outline.
    Ring {
        c: (f64, f64),
        r: f64,
        width: f64,
        color: [u8; 4],
    },
    /// A line of text, `y` its middle, `align` 0 left, 1 centre, 2 right of `x`.
    Text {
        text: String,
        x: f64,
        y: f64,
        px: f64,
        color: [u8; 4],
        bold: bool,
        align: u8,
    },
    /// Picture `index` of [`Motion::images`] filling `r`.
    Image {
        index: usize,
        r: [f64; 4],
        alpha: f64,
    },
    /// Where video `index` of [`Motion::media`] shows (a placeholder in the preview; ffmpeg puts
    /// the clip there in an MP4).
    Video {
        index: usize,
        r: [f64; 4],
    },
}

/// About how wide a line of text `px` tall is.
pub fn text_width(t: &str, px: f64) -> f64 {
    t.chars().count() as f64 * px * 0.64
}

fn with_alpha(c: [u8; 3], a: f64) -> [u8; 4] {
    [c[0], c[1], c[2], (255.0 * a.clamp(0.0, 1.0)).round() as u8]
}

fn grey(v: u8, a: f64) -> [u8; 4] {
    [v, v, v, (255.0 * a.clamp(0.0, 1.0)).round() as u8]
}

/// The points round an ellipse.
fn ellipse(c: (f64, f64), rx: f64, ry: f64) -> Vec<(f64, f64)> {
    (0..32).map(|i| f64::from(i) / 32.0 * std::f64::consts::TAU).map(|a| (c.0 + rx * a.cos(), c.1 + ry * a.sin())).collect()
}

/// How far a bounce has come at `x` (0–1): falling, then two smaller bounces.
fn bounce(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    let (n, d) = (7.5625, 2.75);
    if x < 1.0 / d {
        n * x * x
    } else if x < 2.0 / d {
        let x = x - 1.5 / d;
        n * x * x + 0.75
    } else if x < 2.5 / d {
        let x = x - 2.25 / d;
        n * x * x + 0.9375
    } else {
        let x = x - 2.625 / d;
        n * x * x + 0.984375
    }
}

/// An element's opacity at `t`, fading in and out over `fade` seconds; 0 outside its time.
fn faded(t: f64, start: f64, end: f64, fade: f64) -> f64 {
    if t < start || t > end {
        return 0.0;
    }
    let f = fade.min((end - start) / 2.0).max(1e-6);
    ((t - start) / f).min((end - t) / f).clamp(0.0, 1.0)
}

/// A label card: bold text and a second line on a dark rounded band, its left middle at (`x`, `y`).
fn card(out: &mut Vec<Mark>, x: f64, y: f64, text: &str, sub: &str, u: f64, a: f64, accent: [u8; 3]) {
    let (px, sp) = (15.0 * u, 11.0 * u);
    let has_sub = !sub.trim().is_empty();
    let w = text_width(text, px).max(if has_sub { text_width(sub, sp) } else { 0.0 }) + 16.0 * u;
    let h = px * 1.5 + if has_sub { sp * 1.4 } else { 0.0 };
    let top = y - h / 2.0;
    out.push(Mark::Rect { r: [x, top, w, h], fill: [20, 22, 28, (215.0 * a) as u8], round: 5.0 * u });
    out.push(Mark::Rect { r: [x, top, 3.0 * u, h], fill: with_alpha(accent, a), round: 0.0 });
    out.push(Mark::Text { text: text.to_string(), x: x + 9.0 * u, y: top + px * 0.78, px, color: grey(255, a), bold: true, align: 0 });
    if has_sub {
        out.push(Mark::Text {
            text: sub.to_string(),
            x: x + 9.0 * u,
            y: top + px * 1.5 + sp * 0.55,
            px: sp,
            color: grey(225, a),
            bold: false,
            align: 0,
        });
    }
}

/// A traveller's outline, pointing up, a unit long: rotated to `heading` (radians clockwise from
/// up), `size` pixels long, at `c`.
fn icon_shape(icon: Icon, c: (f64, f64), heading: f64, size: f64) -> Vec<(f64, f64)> {
    let half: &[(f64, f64)] = match icon {
        Icon::Plane => &[
            (0.0, -0.5),
            (0.06, -0.42),
            (0.07, -0.1),
            (0.48, 0.08),
            (0.48, 0.15),
            (0.07, 0.06),
            (0.05, 0.3),
            (0.2, 0.42),
            (0.2, 0.48),
            (0.0, 0.43),
        ],
        Icon::Car => &[(0.0, -0.5), (0.18, -0.46), (0.24, -0.36), (0.24, 0.42), (0.2, 0.5)],
        Icon::Boat => &[(0.0, -0.5), (0.14, -0.3), (0.2, 0.0), (0.2, 0.42), (0.16, 0.5)],
        Icon::Walker | Icon::Dot => &[(0.0, -0.5), (0.3, 0.3), (0.0, 0.15)],
    };
    // The right half, then the left mirrored, back to the nose.
    let mut pts: Vec<(f64, f64)> = half.to_vec();
    pts.extend(half.iter().rev().filter(|p| p.0 != 0.0).map(|p| (-p.0, p.1)));
    let (sn, cs) = heading.sin_cos();
    pts.into_iter().map(|(x, y)| (c.0 + (x * cs - y * sn) * size, c.1 + (x * sn + y * cs) * size)).collect()
}

impl Motion {
    /// What is drawn over frame `t`, `w` × `h` pixels: pictures pinned to places, routes and
    /// their travellers, pins, pictures and (in the `preview`) video placeholders, and titles on
    /// top. `to_px` puts a longitude and latitude in the frame's pixels; `route` gives a layer's
    /// longest line in longitude and latitude; `aspect` a picture's height for its width.
    pub fn marks(
        &self,
        t: f64,
        w: f64,
        h: f64,
        preview: bool,
        to_px: &dyn Fn(f64, f64) -> Option<(f64, f64)>,
        route: &dyn Fn(&str) -> Option<Vec<Coord>>,
        aspect: &dyn Fn(usize) -> Option<f64>,
    ) -> Vec<Mark> {
        let u = (h / 600.0).max(0.2);
        let mut out = Vec::new();
        // Pictures pinned to places, framed as photos on a stem.
        for (i, p) in self.images.iter().enumerate() {
            let (Some((lon, lat)), a) = (p.at, faded(t, p.start, p.end, 0.4) * p.opacity) else { continue };
            if a <= 0.0 {
                continue;
            }
            let Some((x, y)) = to_px(lon, lat) else { continue };
            let pw = p.width * w * (1.0 + p.zoom * ((t - p.start) / (p.end - p.start).max(1e-6)));
            let ph = pw * aspect(i).unwrap_or(0.75);
            let pad = 4.0 * u;
            let rise = 14.0 * u * (1.0 - a);
            let r = [x - pw / 2.0, y - 18.0 * u - ph - pad + rise, pw, ph];
            out.push(Mark::Line { pts: vec![(x, y), (x, r[1] + ph + pad)], width: 2.0 * u, color: grey(255, a) });
            out.push(Mark::Rect { r: [r[0] - pad, r[1] - pad, pw + 2.0 * pad, ph + 2.0 * pad], fill: grey(255, a), round: 3.0 * u });
            out.push(Mark::Image { index: i, r, alpha: a });
        }
        // Routes and their travellers.
        for m in &self.movers {
            if t < m.start {
                continue;
            }
            let line = if m.path.is_empty() {
                let Some(line) = route(&m.layer) else { continue };
                line
            } else {
                m.path.iter().map(|(x, y)| Coord::new(*x, *y)).collect()
            };
            let mut pts: Vec<(f64, f64)> = line.iter().filter_map(|c| to_px(c.x, c.y)).collect();
            if m.reverse {
                pts.reverse();
            }
            if pts.len() < 2 {
                continue;
            }
            let total: f64 = pts.windows(2).map(|s| (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1)).sum();
            let share = Ease::Smooth.shape(((t - m.start) / (m.end - m.start).max(1e-6)).clamp(0.0, 1.0));
            let mut left = total * share;
            let mut trail = vec![pts[0]];
            let mut at = pts[0];
            let mut heading = 0.0;
            for s in pts.windows(2) {
                let d = (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1);
                if d <= 0.0 {
                    continue;
                }
                heading = (s[1].0 - s[0].0).atan2(-(s[1].1 - s[0].1));
                if left <= d {
                    let f = left / d;
                    at = (s[0].0 + (s[1].0 - s[0].0) * f, s[0].1 + (s[1].1 - s[0].1) * f);
                    trail.push(at);
                    break;
                }
                left -= d;
                trail.push(s[1]);
                at = s[1];
            }
            if m.trail && trail.len() >= 2 {
                out.push(Mark::Line { pts: trail.clone(), width: 8.0 * u, color: [0, 0, 0, 90] });
                out.push(Mark::Line { pts: trail, width: 4.5 * u, color: with_alpha(m.color, 1.0) });
            }
            match m.icon {
                Icon::Dot => {
                    out.push(Mark::Poly {
                        pts: ellipse(at, 8.0 * u, 8.0 * u),
                        fill: with_alpha(m.color, 1.0),
                        stroke: Some((2.5 * u, [255, 255, 255, 255])),
                    });
                }
                Icon::Walker => {
                    out.push(Mark::Poly {
                        pts: ellipse(at, 11.0 * u, 11.0 * u),
                        fill: [255, 255, 255, 235],
                        stroke: Some((2.0 * u, with_alpha(m.color, 1.0))),
                    });
                    out.push(Mark::Poly {
                        pts: icon_shape(Icon::Walker, at, heading, 14.0 * u),
                        fill: with_alpha(m.color, 1.0),
                        stroke: None,
                    });
                }
                icon => {
                    let size = if icon == Icon::Plane { 34.0 } else { 26.0 } * u;
                    let fill = if icon == Icon::Plane { [255, 255, 255, 255] } else { with_alpha(m.color, 1.0) };
                    let shadow: Vec<(f64, f64)> =
                        icon_shape(icon, at, heading, size).into_iter().map(|(x, y)| (x + 3.0 * u, y + 4.0 * u)).collect();
                    out.push(Mark::Poly { pts: shadow, fill: [0, 0, 0, 70], stroke: None });
                    out.push(Mark::Poly { pts: icon_shape(icon, at, heading, size), fill, stroke: Some((1.5 * u, [30, 30, 30, 230])) });
                }
            }
        }
        // Places.
        for p in &self.pins {
            let a = faded(t, p.start, p.end, 0.3);
            if a <= 0.0 {
                continue;
            }
            let Some((x, y)) = to_px(p.lon, p.lat) else { continue };
            let d = t - p.start;
            let ring = |out: &mut Vec<Mark>, phase: f64, base: f64| {
                let ph = ((d + phase) % 1.6) / 1.6;
                out.push(Mark::Ring {
                    c: (x, y),
                    r: base + 26.0 * u * ph,
                    width: 2.5 * u,
                    color: with_alpha(p.color, a * (1.0 - ph) * 0.8),
                });
            };
            match p.style {
                PinStyle::Drop => {
                    let fall = 1.0 - bounce(d / 0.7);
                    let lift = fall * 90.0 * u;
                    out.push(Mark::Poly {
                        pts: ellipse((x, y), 9.0 * u * (1.0 - fall * 0.5), 3.5 * u),
                        fill: [0, 0, 0, (90.0 * a) as u8],
                        stroke: None,
                    });
                    if d > 0.7 {
                        ring(&mut out, 0.0, 4.0 * u);
                    }
                    let r = 12.0 * u;
                    let c = (x, y - 30.0 * u - lift);
                    let mut pts: Vec<(f64, f64)> = (0..=24)
                        .map(|k| (210.0 - 240.0 * f64::from(k) / 24.0).to_radians())
                        .map(|an| (c.0 + r * an.cos(), c.1 - r * an.sin()))
                        .collect();
                    pts.push((x, y - lift));
                    out.push(Mark::Poly { pts, fill: with_alpha(p.color, a), stroke: Some((1.5 * u, grey(255, a))) });
                    out.push(Mark::Poly { pts: ellipse(c, r * 0.42, r * 0.42), fill: grey(255, a), stroke: None });
                    if !p.text.trim().is_empty() {
                        let ca = a * ((d - 0.6) / 0.4).clamp(0.0, 1.0);
                        if ca > 0.0 {
                            card(&mut out, x + r + 8.0 * u + 10.0 * u * (1.0 - ca), c.1, &p.text, &p.sub, u, ca, p.color);
                        }
                    }
                }
                PinStyle::Pulse => {
                    ring(&mut out, 0.0, 6.0 * u);
                    ring(&mut out, 0.8, 6.0 * u);
                    let grow = ((d / 0.35).clamp(0.0, 1.0)).sqrt();
                    out.push(Mark::Poly {
                        pts: ellipse((x, y), 8.0 * u * grow, 8.0 * u * grow),
                        fill: with_alpha(p.color, a),
                        stroke: Some((2.5 * u, grey(255, a))),
                    });
                    if !p.text.trim().is_empty() {
                        let ca = a * ((d - 0.3) / 0.4).clamp(0.0, 1.0);
                        if ca > 0.0 {
                            card(&mut out, x + 18.0 * u, y, &p.text, &p.sub, u, ca, p.color);
                        }
                    }
                }
                PinStyle::Callout => {
                    let grow = (d / 0.5).clamp(0.0, 1.0);
                    let end = (x + 70.0 * u * grow, y - 70.0 * u * grow);
                    out.push(Mark::Poly {
                        pts: ellipse((x, y), 5.0 * u, 5.0 * u),
                        fill: with_alpha(p.color, a),
                        stroke: Some((2.0 * u, grey(255, a))),
                    });
                    out.push(Mark::Line { pts: vec![(x, y), end, (end.0 + 20.0 * u * grow, end.1)], width: 2.0 * u, color: grey(255, a) });
                    let ca = a * ((d - 0.45) / 0.35).clamp(0.0, 1.0);
                    if ca > 0.0 {
                        card(&mut out, end.0 + 20.0 * u, end.1, &p.text, &p.sub, u, ca, p.color);
                    }
                }
                PinStyle::Label => {
                    let rise = (1.0 - (d / 0.6).clamp(0.0, 1.0)).powi(2) * 24.0 * u;
                    let px = 18.0 * u;
                    for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
                        out.push(Mark::Text {
                            text: p.text.clone(),
                            x: x + dx * u,
                            y: y + rise + dy * u,
                            px,
                            color: grey(0, a * 0.7),
                            bold: true,
                            align: 1,
                        });
                    }
                    out.push(Mark::Text { text: p.text.clone(), x, y: y + rise, px, color: grey(255, a), bold: true, align: 1 });
                    if !p.sub.trim().is_empty() {
                        out.push(Mark::Text {
                            text: p.sub.clone(),
                            x,
                            y: y + rise + px * 1.05,
                            px: px * 0.65,
                            color: grey(235, a),
                            bold: false,
                            align: 1,
                        });
                    }
                }
            }
        }
        // Pictures over the frame.
        for (i, p) in self.images.iter().enumerate() {
            if p.at.is_some() {
                continue;
            }
            let a = faded(t, p.start, p.end, 0.4) * p.opacity;
            if a <= 0.0 {
                continue;
            }
            let grow = 1.0 + p.zoom * ((t - p.start) / (p.end - p.start).max(1e-6));
            let pw = p.width * w * grow;
            let ph = pw * aspect(i).unwrap_or(0.75);
            out.push(Mark::Image { index: i, r: [p.x * w - pw / 2.0, p.y * h - ph / 2.0, pw, ph], alpha: a });
        }
        // Videos: where they show.
        for (i, m) in self.media.iter().enumerate() {
            if m.kind != MediaKind::Video || t < m.start || t > m.end {
                continue;
            }
            let vw = m.width * w;
            let vh = vw * 9.0 / 16.0;
            let r = [m.x * w - vw / 2.0, m.y * h - vh / 2.0, vw, vh];
            if preview {
                out.push(Mark::Video { index: i, r });
            }
        }
        // Titles on top.
        for ti in &self.titles {
            let a = Motion::title_alpha(ti, t);
            if a <= 0.0 {
                continue;
            }
            let marks = title_marks(ti, w, h);
            for (r, c) in marks.bands {
                out.push(Mark::Rect { r, fill: [c[0], c[1], c[2], (f64::from(c[3]) * a) as u8], round: 0.0 });
            }
            for (text, x, y, px, bold, align) in marks.lines {
                out.push(Mark::Text { text, x, y, px, color: grey(255, a), bold, align });
            }
        }
        out
    }

    /// Where video `index` shows in a frame `w` × `h`, as `[x, y, w, h]` pixels (16:9 boxes).
    pub fn video_box(&self, index: usize, w: f64, h: f64) -> Option<[f64; 4]> {
        let m = self.media.get(index)?;
        let vw = m.width * w;
        let vh = vw * 9.0 / 16.0;
        Some([m.x * w - vw / 2.0, m.y * h - vh / 2.0, vw, vh])
    }
}

/// A curved way from `a` to `b` (longitude, latitude), bowed to the side by `bow` of its length,
/// as a flight's arc is drawn: `n` points.
pub fn arc(a: (f64, f64), b: (f64, f64), bow: f64, n: usize) -> Vec<(f64, f64)> {
    let k = ((a.1 + b.1) / 2.0).to_radians().cos().abs().max(0.2);
    let (dx, dy) = ((b.0 - a.0) * k, b.1 - a.1);
    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    // The control point to the left of the way, its sideways step scaled back to longitude.
    let ctrl = (mid.0 - dy * bow / k, mid.1 + dx * bow);
    let n = n.max(2);
    (0..n)
        .map(|i| {
            let t = i as f64 / (n - 1) as f64;
            let u = 1.0 - t;
            (u * u * a.0 + 2.0 * u * t * ctrl.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * ctrl.1 + t * t * b.1)
        })
        .collect()
}

/// A look for a template: its colours, how places and titles show and what travels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub code: &'static str,
    pub name: &'static str,
    pub pin: [u8; 3],
    pub route: [u8; 3],
    pub pin_style: PinStyle,
    pub title: Place,
    pub icon: Icon,
    /// The tilt the camera keeps, in degrees.
    pub pitch: f64,
}

/// The looks the templates come in.
pub const LOOKS: [Look; 8] = [
    Look {
        code: "classic",
        name: "Classic",
        pin: [229, 57, 53],
        route: [255, 196, 0],
        pin_style: PinStyle::Drop,
        title: Place::LowerLeft,
        icon: Icon::Plane,
        pitch: 35.0,
    },
    Look {
        code: "neon",
        name: "Neon night",
        pin: [0, 229, 255],
        route: [255, 43, 214],
        pin_style: PinStyle::Pulse,
        title: Place::Center,
        icon: Icon::Plane,
        pitch: 50.0,
    },
    Look {
        code: "documentary",
        name: "Documentary",
        pin: [250, 250, 250],
        route: [250, 250, 250],
        pin_style: PinStyle::Callout,
        title: Place::LowerLeft,
        icon: Icon::Dot,
        pitch: 25.0,
    },
    Look {
        code: "travel",
        name: "Travel vlog",
        pin: [255, 112, 67],
        route: [255, 213, 79],
        pin_style: PinStyle::Drop,
        title: Place::Top,
        icon: Icon::Plane,
        pitch: 45.0,
    },
    Look {
        code: "news",
        name: "News report",
        pin: [213, 0, 0],
        route: [255, 255, 255],
        pin_style: PinStyle::Pulse,
        title: Place::Top,
        icon: Icon::Car,
        pitch: 0.0,
    },
    Look {
        code: "nature",
        name: "Nature",
        pin: [67, 160, 71],
        route: [139, 195, 74],
        pin_style: PinStyle::Label,
        title: Place::LowerLeft,
        icon: Icon::Walker,
        pitch: 55.0,
    },
    Look {
        code: "ocean",
        name: "Ocean",
        pin: [41, 182, 246],
        route: [77, 208, 225],
        pin_style: PinStyle::Pulse,
        title: Place::Center,
        icon: Icon::Boat,
        pitch: 40.0,
    },
    Look {
        code: "royal",
        name: "Royal gold",
        pin: [255, 193, 7],
        route: [255, 214, 0],
        pin_style: PinStyle::Callout,
        title: Place::Center,
        icon: Icon::Plane,
        pitch: 45.0,
    },
];

/// The look named `code`, else the classic one.
pub fn look(code: &str) -> Look {
    LOOKS.iter().find(|l| l.code == code).copied().unwrap_or(LOOKS[0])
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
    fn pins_routes_and_pictures_are_drawn_in_their_time() {
        let mut m = Motion::default();
        m.pins.push(Pin {
            lon: 104.9,
            lat: 11.5,
            text: "Phnom Penh".into(),
            sub: String::new(),
            start: 1.0,
            end: 5.0,
            style: PinStyle::Drop,
            color: [200, 0, 0],
        });
        m.movers.push(Mover {
            layer: "route".into(),
            start: 0.0,
            end: 4.0,
            icon: Icon::Plane,
            trail: true,
            color: [255, 200, 0],
            reverse: false,
            path: Vec::new(),
        });
        m.images.push(Picture {
            name: "logo".into(),
            data: "x".into(),
            start: 0.0,
            end: 9.0,
            x: 0.9,
            y: 0.1,
            width: 0.1,
            opacity: 1.0,
            at: None,
            zoom: 0.0,
        });
        let to_px = |lon: f64, lat: f64| Some(((lon - 100.0) * 100.0, (20.0 - lat) * 100.0));
        let route = |_: &str| Some(vec![Coord::new(101.0, 12.0), Coord::new(105.0, 12.0)]);
        let aspect = |_: usize| Some(0.5);
        let early = m.marks(0.5, 1920.0, 1080.0, false, &to_px, &route, &aspect);
        assert!(!early.iter().any(|k| matches!(k, Mark::Text { text, .. } if text == "Phnom Penh")), "the pin isn't in yet");
        assert!(early.iter().any(|k| matches!(k, Mark::Image { index: 0, .. })));
        let later = m.marks(3.0, 1920.0, 1080.0, false, &to_px, &route, &aspect);
        assert!(later.iter().any(|k| matches!(k, Mark::Text { text, .. } if text == "Phnom Penh")), "its card, once it has landed");
        // Half way (eased) along the route, the trail ends where the plane is.
        let mid = m.marks(2.0, 1920.0, 1080.0, false, &to_px, &route, &aspect);
        let trail = mid.iter().find_map(|k| match k {
            Mark::Line { pts, width, .. } if *width < 10.0 && *width > 8.0 => None,
            Mark::Line { pts, .. } => Some(pts.clone()),
            _ => None,
        });
        let end = trail.and_then(|p| p.last().copied()).unwrap();
        assert!((end.0 - 300.0).abs() < 1e-6, "{end:?}");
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

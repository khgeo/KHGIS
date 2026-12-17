//! Motion Studio (View › Motion Studio): a map video on a timeline, as After Effects and Google
//! Earth Studio make one. Camera keyframes, each layer's opacity and line drawing, and titles;
//! moves made for you (orbit, fly to, zoom in from space, a tour of a layer's features, a flight
//! along a line); and the frames drawn and written as an animated GIF, PNG frames or (on the
//! desktop, with ffmpeg) an MP4 video.

use rustgis_geom::Coord;
use rustgis_map::motion::{CamKey, Ease, Motion, Place, Title, ValKey};
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The composition's answer: its settings and how many keyframes and titles it has.
fn summary(m: &Motion) -> Value {
    json!({
        "duration": m.duration, "fps": m.fps, "width": m.width, "height": m.height,
        "cameraKeys": m.camera.len(),
        "layerTracks": m.tracks.len(),
        "titles": m.titles.len(),
    })
}

fn ease_of(p: &Value) -> Result<Option<Ease>, String> {
    match ps(p, "ease") {
        None => Ok(None),
        Some(e) => Ease::parse(e).map(Some).ok_or_else(|| format!("ease is smooth, linear, hold or fly, not '{e}'")),
    }
}

/// The current view as a keyframe at `t`.
fn here(s: &Session, t: f64) -> CamKey {
    let m = s.map();
    let c = m.center_lonlat();
    CamKey { t, lon: c.x, lat: c.y, scale: m.scale(), bearing: m.camera.bearing, pitch: m.camera.pitch, ease: Ease::Smooth }
}

/// The time a new move starts at: `at`, else the last camera keyframe's.
fn start_at(m: &Motion, p: &Value) -> f64 {
    f(p, "at").unwrap_or_else(|| m.camera.last().map_or(0.0, |k| k.t)).max(0.0)
}

/// Puts `k` on the camera track, in place of one within half a frame of its time.
fn put_key(m: &mut Motion, k: CamKey) -> Result<(), String> {
    let half = 0.5 / m.fps.max(1.0);
    m.camera.retain(|o| (o.t - k.t).abs() >= half);
    if m.camera.len() >= rustgis_map::motion::MOST_KEYS {
        return Err(format!("a track has at most {} keyframes", rustgis_map::motion::MOST_KEYS));
    }
    if k.t > m.duration {
        m.duration = k.t.min(rustgis_map::motion::DURATION.1);
    }
    m.camera.push(k);
    m.camera.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(())
}

/// Sets or edits a camera keyframe.
fn key(s: &mut Session, p: &Value) -> CmdResult {
    let ease = ease_of(p)?;
    let index = p.get("index").and_then(Value::as_u64).map(|i| i as usize);
    let mut m = s.map().motion.clone();
    match index {
        Some(i) => {
            if i >= m.camera.len() {
                return Err(format!("no camera keyframe {i} (there are {})", m.camera.len()));
            }
            if b(p, "remove").unwrap_or(false) {
                m.camera.remove(i);
            } else {
                let mut k = m.camera.remove(i);
                if b(p, "fromView").unwrap_or(false) {
                    let h = here(s, k.t);
                    (k.lon, k.lat, k.scale, k.bearing, k.pitch) = (h.lon, h.lat, h.scale, h.bearing, h.pitch);
                }
                edit(&mut k, p, ease);
                put_key(&mut m, k)?;
            }
        }
        None => {
            let t = f(p, "t").ok_or("t (seconds) is required, or index to edit a keyframe")?.max(0.0);
            if b(p, "remove").unwrap_or(false) {
                let half = 0.5 / m.fps.max(1.0);
                let before = m.camera.len();
                m.camera.retain(|o| (o.t - t).abs() >= half);
                if m.camera.len() == before {
                    return Err(format!("no camera keyframe at {t} s"));
                }
            } else {
                let mut k = here(s, t);
                edit(&mut k, p, ease);
                put_key(&mut m, k)?;
            }
        }
    }
    m.check();
    s.map_mut().motion = m;
    Ok(summary(&s.map().motion))
}

fn edit(k: &mut CamKey, p: &Value, ease: Option<Ease>) {
    let set = |v: &mut f64, key: &str| {
        if let Some(x) = f(p, key).filter(|x| x.is_finite()) {
            *v = x;
        }
    };
    set(&mut k.t, "t");
    set(&mut k.lon, "lon");
    set(&mut k.lat, "lat");
    set(&mut k.bearing, "bearing");
    set(&mut k.pitch, "pitch");
    if let Some(sc) = f(p, "scale").filter(|x| x.is_finite() && *x > 0.0) {
        k.scale = sc;
    }
    k.t = k.t.max(0.0);
    k.lat = k.lat.clamp(-89.9, 89.9);
    k.pitch = k.pitch.clamp(0.0, rustgis_map::camera::MAX_PITCH);
    if let Some(e) = ease {
        k.ease = e;
    }
}

/// A layer's track: an opacity keyframe set or removed, or its reveal.
fn layer_track(s: &mut Session, p: &Value) -> CmdResult {
    let name = ps(p, "layer").ok_or("layer is required")?.to_string();
    if s.map().layer_by_name(&name).is_none() {
        return Err(format!("no layer '{name}'"));
    }
    let ease = ease_of(p)?.unwrap_or(Ease::Smooth);
    let mut m = s.map().motion.clone();
    let half = 0.5 / m.fps.max(1.0);
    if let Some(t) = f(p, "t") {
        let t = t.max(0.0);
        let tr = m.track_mut(&name);
        if b(p, "remove").unwrap_or(false) {
            let before = tr.opacity.len();
            tr.opacity.retain(|k| (k.t - t).abs() >= half);
            if tr.opacity.len() == before {
                return Err(format!("'{name}' has no opacity keyframe at {t} s"));
            }
        } else {
            let value = match f(p, "opacity") {
                Some(v) => v,
                None => s.map().layer_by_name(&name).map_or(100.0, |l| 100.0 - f64::from(l.transparency)),
            };
            tr.opacity.retain(|k| (k.t - t).abs() >= half);
            tr.opacity.push(ValKey { t, value: value.clamp(0.0, 100.0), ease });
            tr.opacity.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
    }
    match p.get("reveal") {
        None => {}
        Some(Value::Null) => m.track_mut(&name).reveal = None,
        Some(Value::Array(a)) => {
            let (Some(a0), Some(a1)) = (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64)) else {
                return Err("reveal is [start, end] in seconds, or null".into());
            };
            m.track_mut(&name).reveal = Some((a0.max(0.0), a1.max(a0)));
        }
        Some(_) => return Err("reveal is [start, end] in seconds, or null".into()),
    }
    if f(p, "t").is_none() && p.get("reveal").is_none() {
        return Err("give t (with opacity, or remove) or reveal".into());
    }
    m.check();
    s.map_mut().motion = m;
    Ok(summary(&s.map().motion))
}

/// Adds, edits or removes a title.
fn title(s: &mut Session, p: &Value) -> CmdResult {
    let mut m = s.map().motion.clone();
    let place = match ps(p, "place") {
        None => None,
        Some(x) => Some(Place::parse(x).ok_or_else(|| format!("place is lowerLeft, center or top, not '{x}'"))?),
    };
    let index = p.get("index").and_then(Value::as_u64).map(|i| i as usize);
    let i = match index {
        Some(i) if i >= m.titles.len() => return Err(format!("no title {i} (there are {})", m.titles.len())),
        Some(i) if b(p, "remove").unwrap_or(false) => {
            m.titles.remove(i);
            s.map_mut().motion = m;
            return Ok(summary(&s.map().motion));
        }
        Some(i) => i,
        None => {
            let text = ps(p, "text").ok_or("text is required for a new title")?;
            let start = f(p, "start").unwrap_or(0.0).max(0.0);
            if m.titles.len() >= rustgis_map::motion::MOST_KEYS {
                return Err("too many titles".into());
            }
            m.titles.push(Title {
                text: text.to_string(),
                sub: String::new(),
                start,
                end: start + 3.0,
                place: Place::LowerLeft,
                size: 0.06,
            });
            m.titles.len() - 1
        }
    };
    let ti = &mut m.titles[i];
    if let Some(t) = ps(p, "text") {
        ti.text = t.to_string();
    }
    if let Some(t) = ps(p, "sub") {
        ti.sub = t.to_string();
    }
    if let Some(v) = f(p, "start") {
        let len = ti.end - ti.start;
        ti.start = v.max(0.0);
        if f(p, "end").is_none() {
            ti.end = ti.start + len;
        }
    }
    if let Some(v) = f(p, "end") {
        ti.end = v;
    }
    if let Some(v) = f(p, "size") {
        ti.size = v;
    }
    if let Some(pl) = place {
        ti.place = pl;
    }
    if ti.end > m.duration {
        m.duration = ti.end.min(rustgis_map::motion::DURATION.1);
    }
    m.check();
    s.map_mut().motion = m;
    Ok(json!({"index": i, "titles": s.map().motion.titles.len()}))
}

/// The view that fits a layer: its centre and scale, the camera left as it was.
fn fitting(s: &mut Session, name: &str) -> Result<(Coord, f64), String> {
    let id = s.map().layer_by_name(name).map(|l| l.id).ok_or_else(|| format!("no layer '{name}'"))?;
    let saved = s.map().camera;
    let fitted = s.zoom_to_layers(&[id], rustgis_map::ExtentOf::All);
    let out = (s.map().center_lonlat(), s.map().scale());
    s.map_mut().camera = saved;
    match fitted {
        Some(true) => Ok(out),
        _ => Err(format!("'{name}' has nothing to fly to")),
    }
}

/// Each feature's middle in longitude/latitude, and the text of `field` (if given), at most `most`.
fn feature_places(s: &Session, name: &str, field: Option<&str>, most: usize) -> Result<Vec<(Coord, String)>, String> {
    let layer = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    let ds = layer.dataset.in_lonlat()?;
    let fi = match field {
        Some(fl) => Some(ds.field_index(fl).ok_or_else(|| format!("'{name}' has no field '{fl}'"))?),
        None => None,
    };
    let mut out = Vec::new();
    for i in 0..ds.features.len() {
        let Some(g) = ds.features.geometry(i) else { continue };
        let e = g.extent();
        if e.is_empty() {
            continue;
        }
        let text = fi.map(|fi| ds.value(i, fi).to_string()).unwrap_or_default();
        out.push((e.center(), text));
        if out.len() >= most {
            break;
        }
    }
    Ok(out)
}

/// The first line of a layer, in longitude/latitude.
fn first_line(s: &Session, name: &str) -> Result<Vec<Coord>, String> {
    let layer = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    let ds = layer.dataset.in_lonlat()?;
    for i in 0..ds.features.len() {
        if let Some(rustgis_data::Geometry::Line(parts)) = ds.features.geometry(i)
            && let Some(longest) = parts.iter().max_by_key(|p| p.len())
            && longest.len() >= 2
        {
            return Ok(longest.clone());
        }
    }
    Err(format!("'{name}' has no line to follow"))
}

/// The compass direction from `a` to `b`, in degrees clockwise from north.
fn heading(a: Coord, b: Coord) -> f64 {
    let dx = (b.x - a.x) * a.y.to_radians().cos();
    let dy = b.y - a.y;
    dx.atan2(dy).to_degrees().rem_euclid(360.0)
}

/// Moves made for you, as Google Earth Studio's quick-start projects: an orbit, a fly-to, a zoom
/// in from space, a tour of a layer's features and a flight along a line.
fn generate(s: &mut Session, p: &Value) -> CmdResult {
    let kind = ps(p, "kind").ok_or("kind is required: orbit, flyTo, zoomIn, tour or follow")?;
    let mut m = s.map().motion.clone();
    let at = start_at(&m, p);
    let view = here(s, at);
    let secs = |d: f64| f(p, "seconds").unwrap_or(d).clamp(0.5, 300.0);
    let mut keys: Vec<CamKey> = Vec::new();
    let mut titles: Vec<Title> = Vec::new();
    let pitch = f(p, "pitch").map(|v| v.clamp(0.0, rustgis_map::camera::MAX_PITCH));
    match kind {
        "orbit" => {
            let d = secs(12.0);
            let turn = f(p, "turn").unwrap_or(360.0).clamp(-1080.0, 1080.0);
            let tilt = pitch.unwrap_or(view.pitch.max(45.0));
            // A keyframe each quarter turn, at an even speed.
            let steps = ((turn.abs() / 90.0).ceil() as usize).max(1);
            for i in 0..=steps {
                let u = i as f64 / steps as f64;
                keys.push(CamKey {
                    t: at + d * u,
                    bearing: view.bearing + turn * u,
                    pitch: tilt,
                    ease: if i == 0 { Ease::Smooth } else { Ease::Linear },
                    ..view.clone()
                });
            }
        }
        "flyTo" => {
            let d = secs(6.0);
            let (c, scale) = match ps(p, "layer") {
                Some(l) => fitting(s, l)?,
                None => {
                    let (Some(lon), Some(lat)) = (f(p, "lon"), f(p, "lat")) else {
                        return Err("flyTo needs a layer, or lon and lat".into());
                    };
                    (Coord::new(lon, lat), f(p, "scale").unwrap_or(view.scale))
                }
            };
            keys.push(view.clone());
            keys.push(CamKey { t: at + d, lon: c.x, lat: c.y, scale, bearing: 0.0, pitch: pitch.unwrap_or(view.pitch), ease: Ease::Fly });
        }
        "zoomIn" => {
            let d = secs(8.0);
            keys.push(CamKey { t: at, scale: 3.0e7, bearing: 0.0, pitch: 0.0, ease: Ease::Smooth, ..view.clone() });
            keys.push(CamKey { t: at + d, pitch: pitch.unwrap_or(view.pitch), ease: Ease::Smooth, ..view.clone() });
        }
        "tour" => {
            let name = ps(p, "layer").ok_or("tour needs a layer")?;
            let each = secs(4.0);
            let hold = f(p, "hold").unwrap_or(1.5).clamp(0.0, 60.0);
            let places = feature_places(s, name, ps(p, "labelField"), 50)?;
            if places.is_empty() {
                return Err(format!("'{name}' has no features to tour"));
            }
            let scale = f(p, "scale").unwrap_or(view.scale);
            let tilt = pitch.unwrap_or(view.pitch);
            let mut t = at;
            keys.push(view.clone());
            for (c, text) in places {
                t += each;
                keys.push(CamKey { t, lon: c.x, lat: c.y, scale, bearing: 0.0, pitch: tilt, ease: Ease::Fly });
                if hold > 0.0 {
                    keys.push(CamKey { t: t + hold, lon: c.x, lat: c.y, scale, bearing: 0.0, pitch: tilt, ease: Ease::Linear });
                }
                if !text.trim().is_empty() {
                    titles.push(Title {
                        text,
                        sub: String::new(),
                        start: t - 0.3,
                        end: t + hold.max(1.0),
                        place: Place::LowerLeft,
                        size: 0.06,
                    });
                }
                t += hold;
            }
        }
        "follow" => {
            let name = ps(p, "layer").ok_or("follow needs a line layer")?;
            let d = secs(15.0);
            let line = first_line(s, name)?;
            // At most 40 keyframes along it, each facing the way on (the next point a little
            // ahead, so the turns are gentle).
            let n = line.len().min(40);
            let pick: Vec<Coord> = (0..n).filter_map(|i| line.get(i * (line.len() - 1) / (n - 1).max(1)).copied()).collect();
            let tilt = pitch.unwrap_or(60.0);
            let scale = f(p, "scale").unwrap_or(view.scale.min(25_000.0));
            let mut bearing = 0.0;
            for (i, c) in pick.iter().enumerate() {
                if let Some(next) = pick.get(i + 1) {
                    bearing = heading(*c, *next);
                }
                let u = i as f64 / (pick.len() - 1).max(1) as f64;
                keys.push(CamKey {
                    t: at + d * u,
                    lon: c.x,
                    lat: c.y,
                    scale,
                    bearing,
                    pitch: tilt,
                    ease: if i == 0 { Ease::Smooth } else { Ease::Linear },
                });
            }
            // The line draws itself as the camera goes along it.
            m.track_mut(name).reveal = Some((at, at + d));
        }
        other => return Err(format!("kind is orbit, flyTo, zoomIn, tour or follow, not '{other}'")),
    }
    let made = keys.len();
    for k in keys {
        put_key(&mut m, k)?;
    }
    for ti in titles {
        if ti.end > m.duration {
            m.duration = ti.end.min(rustgis_map::motion::DURATION.1);
        }
        m.titles.push(ti);
    }
    m.check();
    s.map_mut().motion = m;
    let mut out = summary(&s.map().motion);
    out["made"] = json!(made);
    Ok(out)
}

fn settings(s: &mut Session, p: &Value) -> CmdResult {
    let mut m = s.map().motion.clone();
    if let Some(d) = f(p, "duration") {
        m.duration = d;
    }
    if let Some(v) = f(p, "fps") {
        m.fps = v;
    }
    if let Some(w) = p.get("width").and_then(Value::as_u64) {
        m.width = w.min(7680) as u32;
    }
    if let Some(h) = p.get("height").and_then(Value::as_u64) {
        m.height = h.min(7680) as u32;
    }
    m.check();
    s.map_mut().motion = m;
    Ok(summary(&s.map().motion))
}

fn clear(s: &mut Session, p: &Value) -> CmdResult {
    let m = &mut s.map_mut().motion;
    match ps(p, "what") {
        None | Some("all") => {
            m.camera.clear();
            m.tracks.clear();
            m.titles.clear();
        }
        Some("camera") => m.camera.clear(),
        Some("layers") => m.tracks.clear(),
        Some("titles") => m.titles.clear(),
        Some(o) => return Err(format!("what is all, camera, layers or titles, not '{o}'")),
    }
    Ok(summary(m))
}

/// The view size a frame is drawn at, in points: the frame guide inside the map's view, so the
/// frame shows what the guide on the map shows.
pub fn guide_size(m: &Motion, view: (f64, f64)) -> (f64, f64) {
    let (_, _, w, h) = rustgis_map::motion::guide(view.0, view.1, m.width, m.height);
    (w, h)
}

/// Draws frame `t` of `motion` on `map` (a copy: its camera, opacities and rows change) as a PNG
/// `motion.width` × `motion.height` pixels, showing what the frame guide of a view `guide` points
/// shows, with the titles over it.
pub fn frame_png(map: &mut rustgis_map::Map, motion: &Motion, t: f64, guide: (f64, f64)) -> Result<Vec<u8>, String> {
    let pixmap = frame_pixmap(map, motion, t, guide)?;
    rustgis_render::png::within(&pixmap, &rustgis_data::capped::Limit::none())
}

fn frame_pixmap(map: &mut rustgis_map::Map, motion: &Motion, t: f64, guide: (f64, f64)) -> Result<rustgis_render::Pixmap, String> {
    motion.apply(map, t, true);
    let (gw, gh) = (guide.0.max(16.0), guide.1.max(16.0));
    let view =
        rustgis_render::View { width: gw, height: gh, pixels_per_point: f64::from(motion.width) / gw, camera: map.camera, sky: false };
    let pixmap = rustgis_render::render_pixmap(map, &view)?;
    let (w, h) = (f64::from(pixmap.width()), f64::from(pixmap.height()));
    let mut bands = Vec::new();
    let mut caps = Vec::new();
    for ti in &motion.titles {
        let a = Motion::title_alpha(ti, t);
        if a <= 0.0 {
            continue;
        }
        let marks = rustgis_map::motion::title_marks(ti, w, h);
        for (r, c) in marks.bands {
            let alpha = (f64::from(c[3]) * a).round() as u8;
            bands.push(([r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32], rustgis_map::Rgba::new(c[0], c[1], c[2], alpha)));
        }
        for (text, x, y, px, bold, align) in marks.lines {
            let alpha = (255.0 * a).round() as u8;
            caps.push(rustgis_render::Caption {
                text,
                x: x as f32,
                y: y as f32,
                px: px as f32,
                color: rustgis_map::Rgba::new(255, 255, 255, alpha),
                bold,
                align,
            });
        }
    }
    Ok(rustgis_render::draw_captions(pixmap, &bands, &caps))
}

/// Checks Export Motion's parameters before a file is picked: a composition to draw, and its
/// frames within what an export draws.
pub fn check_export(m: &Motion) -> Result<(), String> {
    if m.camera.is_empty() && m.tracks.is_empty() && m.titles.is_empty() {
        return Err("the composition is empty: add a camera keyframe, a layer track or a title first".into());
    }
    let n = m.frames();
    if n > 18_000 {
        return Err(format!("{n} frames is more than the 18000 an export draws: shorten it or lower the frame rate"));
    }
    if m.width.max(m.height) > rustgis_render::MAX_SIDE {
        return Err(format!("a frame {} × {} is more than the {} pixels a side drawn", m.width, m.height, rustgis_render::MAX_SIDE));
    }
    Ok(())
}

/// Export Motion: every frame drawn on another thread and written as an animated GIF, a zip of
/// PNG frames, or an MP4 video made by ffmpeg (on the desktop, when it is installed).
pub(crate) fn export_work(s: &Session, p: &Value) -> Result<super::exports::Work, String> {
    if s.downloads_files() {
        return Err("the web app exports motion from Motion Studio's Render button, frame by frame".into());
    }
    let path = ps(p, "path").ok_or("path is required (a .gif, .zip of PNG frames, or .mp4)")?.to_string();
    let lower = path.to_ascii_lowercase();
    let format = if lower.ends_with(".gif") {
        "gif"
    } else if lower.ends_with(".zip") {
        "zip"
    } else if lower.ends_with(".mp4") {
        "mp4"
    } else {
        return Err("path must end in .gif, .zip (PNG frames) or .mp4".into());
    };
    let motion = s.map().motion.clone();
    check_export(&motion)?;
    #[cfg(not(target_arch = "wasm32"))]
    if format == "mp4" && !has_ffmpeg() {
        return Err("an MP4 needs ffmpeg installed (ffmpeg.org); export a .zip of PNG frames or a .gif instead".into());
    }
    let guide = match p.get("guide").and_then(Value::as_array) {
        Some(a) => (a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0)),
        None => guide_size(&motion, s.view_size),
    };
    if !(guide.0 >= 16.0 && guide.1 >= 16.0) {
        return Err("guide is [width, height] in points, at least 16 each".into());
    }
    let base = s.map().detached();
    Ok(Box::new(move || {
        let n = motion.frames();
        let draw = |i: usize| -> Result<Vec<u8>, String> {
            let mut map = base.clone();
            frame_png(&mut map, &motion, i as f64 / motion.fps, guide)
        };
        let written: Result<Value, String> = (|| {
            let bytes_len = match format {
                "mp4" => mp4(&path, n, motion.fps, draw)?,
                _ => {
                    let ms = (1000.0 / motion.fps).round().max(10.0) as u32;
                    let bytes = super::time::animate(n, (format == "gif").then_some(ms), draw)?;
                    rustgis_data::io::write_atomic(std::path::Path::new(&path), &bytes).map_err(|e| format!("{path}: {e}"))?;
                    bytes.len()
                }
            };
            Ok(json!({"path": path, "frames": n, "bytes": bytes_len}))
        })();
        super::exports::drawn(std::slice::from_ref(&base), Vec::new(), written, path)
    }))
}

#[cfg(not(target_arch = "wasm32"))]
fn has_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The frames written to a folder of their own, then made into an H.264 MP4 by ffmpeg; the
/// folder is removed after. Its size.
#[cfg(not(target_arch = "wasm32"))]
fn mp4(path: &str, n: usize, fps: f64, mut draw: impl FnMut(usize) -> Result<Vec<u8>, String>) -> Result<usize, String> {
    let dir = std::env::temp_dir().join(format!(
        "khgis-motion-{}-{}",
        std::process::id(),
        web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
    ));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| {
        rustgis_data::progress::begin(n + 1);
        for i in 0..n {
            rustgis_data::progress::check().map_err(|e| e.to_string())?;
            let png = draw(i)?;
            std::fs::write(dir.join(format!("frame_{:05}.png", i + 1)), png).map_err(|e| e.to_string())?;
            rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
        }
        rustgis_data::progress::check().map_err(|e| e.to_string())?;
        let out = std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-framerate", &format!("{fps}"), "-i"])
            .arg(dir.join("frame_%05d.png"))
            // Even sides, as H.264 needs, and a pixel format every player opens.
            .args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p"])
            .arg(path)
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if !out.status.success() {
            return Err(format!("ffmpeg could not make the video: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
        std::fs::metadata(path).map(|m| m.len() as usize).map_err(|e| format!("{path}: {e}"))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[cfg(target_arch = "wasm32")]
fn mp4(_: &str, _: usize, _: f64, _: impl FnMut(usize) -> Result<Vec<u8>, String>) -> Result<usize, String> {
    Err("an MP4 needs the desktop app".into())
}

fn render_inputs(input: &super::InputContext<'_>, _: &Value) -> Result<super::Inputs, String> {
    Ok(super::tiles::render_inputs(input.map()))
}

pub fn commands() -> Vec<C> {
    vec![
        C::new("motion.settings", "Composition Settings", "View › Motion Studio", settings)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"duration"?: seconds (1..600), "fps"?: frames a second (1..60), "width"?, "height"?: the frame in pixels (64..7680)}"#),
        C::new("motion.key", "Camera Keyframe", "View › Motion Studio", key)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"t"?: seconds (a new keyframe there, from the current view for what's left out, in place of one within half a frame), "index"?: number (edits that keyframe instead), "lon"?, "lat"?, "scale"?: denominator, "bearing"?: degrees clockwise from north, "pitch"?: degrees of tilt (0..85), "ease"?: "smooth"|"linear"|"hold"|"fly" (how it is reached from the one before; fly rises on the way), "fromView"?: bool (with index: the current view's place, scale, bearing and tilt), "remove"?: bool}"#),
        C::new("motion.layer", "Layer Track", "View › Motion Studio", layer_track)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": name, "t"?: seconds (an opacity keyframe there), "opacity"?: 0..100 (default: the layer's now), "ease"?: "smooth"|"linear"|"hold", "remove"?: bool (the keyframe at t), "reveal"?: [start, end] seconds (its lines draw themselves along their length, its points and polygons appear in turn) | null}"#),
        C::new("motion.title", "Title", "View › Motion Studio", title)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"index"?: number (edits that title; none adds one), "text"?, "sub"?: a second, smaller line, "start"?, "end"?: seconds, "place"?: "lowerLeft"|"center"|"top", "size"?: a share of the frame's height (0.01..0.3), "remove"?: bool}"#),
        C::new("motion.generate", "Make a Camera Move", "View › Motion Studio", generate)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"kind": "orbit"|"flyTo"|"zoomIn"|"tour"|"follow", "at"?: seconds (default: the last camera keyframe), "seconds"?: how long (a tour: each flight), "layer"?: name (flyTo: fits it; tour: its features; follow: its first line, which draws itself on the way), "lon"?, "lat"?, "scale"?, "pitch"?: degrees, "turn"?: degrees (orbit, default 360), "hold"?: seconds at each place (tour), "labelField"?: field (tour: a title with each feature's value)}"#),
        C::new("motion.clear", "Clear Composition", "View › Motion Studio", clear)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"what"?: "all"|"camera"|"layers"|"titles"}"#),
        C::new("map.exportMotion", "Export Motion", "View › Motion Studio", |s, p| super::exports::write_here(s, p, "map.exportMotion"))
            .inputs(render_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
            .view()
            .params(r#"{"path": "*.gif"|"*.zip"|"*.mp4" (an MP4 needs ffmpeg), "guide"?: [width, height] points (the frame guide drawn; default: in the map's view)}"#),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new(crate::sample::cambodia_project(false));
        s.view_size = (960.0, 600.0);
        s
    }

    #[test]
    fn keyframes_moves_tracks_and_titles_are_made_and_drawn() {
        let mut s = session();
        s.run("motion.key", &json!({"t": 0})).unwrap();
        s.run("motion.key", &json!({"t": 4, "scale": 50000, "bearing": 90, "pitch": 40, "ease": "fly"})).unwrap();
        assert_eq!(s.map().motion.camera.len(), 2);
        // The same time again replaces it.
        s.run("motion.key", &json!({"t": 4.01, "pitch": 30})).unwrap();
        assert_eq!(s.map().motion.camera.len(), 2);
        s.run("motion.key", &json!({"index": 1, "ease": "linear"})).unwrap();
        assert_eq!(s.map().motion.camera[1].ease, Ease::Linear);
        let r = s.run("motion.generate", &json!({"kind": "orbit", "seconds": 8})).unwrap();
        assert_eq!(r["made"], 5);
        // From the last keyframe (moved to 4.01 s by the replacement), eight seconds on.
        assert!((s.map().motion.duration - 12.01).abs() < 1e-9, "lengthened to hold the orbit");
        let layer = s.map().layers.iter().find(|l| !l.is_raster()).map(|l| l.name.clone()).unwrap();
        s.run("motion.layer", &json!({"layer": layer, "t": 0, "opacity": 0})).unwrap();
        s.run("motion.layer", &json!({"layer": layer, "t": 2, "opacity": 100, "reveal": [0, 3]})).unwrap();
        assert_eq!(s.map().motion.opacity(&layer, 1.0), Some(50.0));
        s.run("motion.title", &json!({"text": "Cambodia", "sub": "Kingdom of Wonder", "place": "center"})).unwrap();
        assert!(s.run("motion.title", &json!({"index": 3, "text": "x"})).is_err());
        assert!(s.run("motion.key", &json!({"t": 1, "ease": "bounce"})).is_err());
        // A frame, with the title over it, at the composition's size.
        let mut s2 = s.map().detached();
        let m = s.map().motion.clone();
        let png = frame_png(&mut s2, &m, 1.0, (320.0, 180.0)).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (1920, 1080));
        assert!(check_export(&m).is_ok());
        s.run("motion.clear", &json!({})).unwrap();
        assert!(check_export(&s.map().motion).is_err());
    }

    #[test]
    fn a_tour_and_a_flight_along_a_line() {
        let mut s = session();
        let points = s
            .map()
            .layers
            .iter()
            .find(|l| l.dataset.geometry_type == rustgis_data::GeometryType::Point && !l.is_raster())
            .map(|l| l.name.clone());
        if let Some(points) = points {
            let r = s.run("motion.generate", &json!({"kind": "tour", "layer": points, "seconds": 3, "hold": 1})).unwrap();
            assert!(r["made"].as_u64().unwrap() >= 3);
            assert!(s.map().motion.camera.iter().any(|k| k.ease == Ease::Fly));
        }
        let lines = s
            .map()
            .layers
            .iter()
            .find(|l| l.dataset.geometry_type == rustgis_data::GeometryType::Polyline && !l.is_raster())
            .map(|l| l.name.clone());
        if let Some(lines) = lines {
            s.run("motion.generate", &json!({"kind": "follow", "layer": lines, "at": 0, "seconds": 10})).unwrap();
            assert!(s.map().motion.revealed(&lines, 5.0).is_some());
        }
        assert!(s.run("motion.generate", &json!({"kind": "spin"})).is_err());
        assert!(s.run("motion.generate", &json!({"kind": "flyTo"})).is_err());
    }
}

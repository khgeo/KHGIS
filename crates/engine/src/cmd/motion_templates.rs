//! Motion Studio's templates: a whole video made from the map's data in one go, in a look.
//! A template replaces the composition's camera, layer tracks, titles, pins and routes (the
//! pictures, videos and sounds stay), and everything it makes can be edited after.

use rustgis_map::motion::{self, CamKey, Ease, Icon, Look, Mover, Pin, PinStyle, Place, Title, ValKey};
use serde_json::{Value, json};

use super::ps;
use crate::{CmdResult, Session};

/// The templates: code, name and what each makes.
pub const TEMPLATES: [(&str, &str, &str); 9] = [
    ("spotlight", "Spotlight a place", "From space down to the place, a pin, a slow turn round it"),
    ("tour", "Tour of places", "Fly from place to place of a point layer, a pin and its name at each"),
    ("journey", "Journey A → B → C", "A route from the first place to the next and on, drawn as it travels, pins as it arrives"),
    ("hub", "Connections from a hub", "Arcs from the first place out to all the others, as a flight map"),
    ("ranking", "Top 10 countdown", "The places with the largest values of a field, from 10th to 1st"),
    ("route", "Follow a route", "The camera along a line layer, a traveller on it, start and finish"),
    ("layers", "Layer by layer story", "Each layer fading or drawing in turn, its name as a title"),
    ("flyover3d", "3D terrain flyover", "A tilted flight and turn over the ground's relief (terrain on)"),
    ("network", "Growing network", "A line layer (rivers, roads) drawing itself as the camera pulls back"),
];

/// A place of a layer: longitude, latitude, its label and its value.
struct Spot {
    lon: f64,
    lat: f64,
    label: String,
    value: Option<f64>,
}

/// The field a label is read from: the one given, else a likely name field, else none.
fn label_field(ds: &rustgis_data::Dataset, given: Option<&str>) -> Result<Option<usize>, String> {
    if let Some(g) = given.filter(|g| !g.is_empty()) {
        return ds.field_index(g).map(Some).ok_or_else(|| format!("no field '{g}'"));
    }
    let names = ["name", "name_en", "name_km", "label", "title", "place", "city", "province", "commune", "district", "village"];
    for n in names {
        if let Some(i) = ds.fields.iter().position(|fl| fl.name.eq_ignore_ascii_case(n)) {
            return Ok(Some(i));
        }
    }
    Ok(ds.fields.iter().position(|fl| fl.ty == rustgis_data::FieldType::Text))
}

/// A layer's places (each feature's middle), with labels and values, at most `most`.
fn spots(s: &Session, name: &str, label: Option<&str>, value: Option<&str>, most: usize) -> Result<Vec<Spot>, String> {
    let layer = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    if layer.is_raster() {
        return Err(format!("'{name}' is a raster: a template takes its places from a vector layer"));
    }
    let ds = layer.dataset.in_lonlat()?;
    let li = label_field(&ds, label)?;
    let vi = match value.filter(|v| !v.is_empty()) {
        Some(v) => {
            let i = ds.field_index(v).ok_or_else(|| format!("'{name}' has no field '{v}'"))?;
            if !ds.fields.get(i).is_some_and(|fl| fl.ty.is_numeric()) {
                return Err(format!("'{v}' isn't a number field"));
            }
            Some(i)
        }
        None => None,
    };
    let mut out = Vec::new();
    for i in 0..ds.features.len() {
        let Some(g) = ds.features.geometry(i) else { continue };
        let e = g.extent();
        if e.is_empty() {
            continue;
        }
        let c = e.center();
        out.push(Spot {
            lon: c.x,
            lat: c.y,
            label: li.map(|fi| ds.value(i, fi).to_string()).unwrap_or_default(),
            value: vi.and_then(|fi| ds.value(i, fi).as_f64()),
        });
        // Read no further than a template can use, past a value's sort.
        if vi.is_none() && out.len() >= most {
            break;
        }
    }
    if out.is_empty() {
        return Err(format!("'{name}' has no features with places"));
    }
    Ok(out)
}

/// The middle and scale that fit `pts` in a frame `gw` × `gh` points, with a margin.
fn fit(pts: &[(f64, f64)], gw: f64, gh: f64, margin: f64) -> (f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in pts {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    if x0 > x1 {
        return (0.0, 0.0, 5.0e7);
    }
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let dx = (x1 - x0) * 111_320.0 * cy.to_radians().cos().abs();
    let dy = (y1 - y0) * 110_540.0;
    let per_px = (dx / gw.max(1.0)).max(dy / gh.max(1.0)) * margin;
    let scale = (per_px / rustgis_geom::PIXEL_M).clamp(8_000.0, 5.0e7);
    (cx, cy, scale)
}

fn key(t: f64, (lon, lat, scale): (f64, f64, f64), bearing: f64, pitch: f64, ease: Ease) -> CamKey {
    CamKey { t, lon, lat, scale, bearing, pitch, ease }
}

fn title(text: &str, sub: &str, start: f64, end: f64, place: Place) -> Title {
    Title { text: text.to_string(), sub: sub.to_string(), start, end, place, size: if place == Place::Center { 0.075 } else { 0.06 } }
}

fn pin(sp: &Spot, text: String, sub: String, start: f64, end: f64, look: &Look, style: PinStyle) -> Pin {
    Pin { lon: sp.lon, lat: sp.lat, text, sub, start, end, style, color: look.pin }
}

/// A number written with thousands separated and at most two decimals.
fn number(v: f64) -> String {
    let neg = v < 0.0;
    let v = v.abs();
    let whole = v.trunc() as u64;
    let frac = v - v.trunc();
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let dec = if frac > 0.005 && whole < 100_000 {
        format!("{:.2}", frac).trim_start_matches('0').trim_end_matches('0').to_string()
    } else {
        String::new()
    };
    format!("{}{grouped}{}", if neg { "-" } else { "" }, if dec == "." { String::new() } else { dec })
}

/// Makes a composition from a template (`motion.template`).
pub fn template(s: &mut Session, p: &Value) -> CmdResult {
    let code = ps(p, "template").ok_or("template is required")?;
    if !TEMPLATES.iter().any(|t| t.0 == code) {
        return Err(format!("template is one of {}, not '{code}'", TEMPLATES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")));
    }
    let look = motion::look(ps(p, "look").unwrap_or("classic"));
    if let Some(l) = ps(p, "look")
        && !motion::LOOKS.iter().any(|k| k.code == l)
    {
        return Err(format!("look is one of {}, not '{l}'", motion::LOOKS.iter().map(|k| k.code).collect::<Vec<_>>().join(", ")));
    }
    let pace = match ps(p, "pace") {
        None | Some("normal") => 1.0,
        Some("slow") => 1.4,
        Some("fast") => 0.7,
        Some(o) => return Err(format!("pace is slow, normal or fast, not '{o}'")),
    };
    let mut m = s.map().motion.clone();
    match ps(p, "frame") {
        None => {}
        Some("landscape") => (m.width, m.height) = (1920, 1080),
        Some("vertical") => (m.width, m.height) = (1080, 1920),
        Some("square") => (m.width, m.height) = (1080, 1080),
        Some(o) => return Err(format!("frame is landscape, vertical or square, not '{o}'")),
    }
    let (gw, gh) = super::motion::guide_size(&m, s.view_size);
    let layer = ps(p, "layer");
    let heading = ps(p, "title").map(str::to_string).filter(|t| !t.trim().is_empty());
    let label = ps(p, "labelField");
    let value = ps(p, "valueField");
    let view = {
        let c = s.map().center_lonlat();
        (c.x, c.y, s.map().scale())
    };
    let need = |what: &str| -> Result<&str, String> { layer.ok_or_else(|| format!("the {what} template needs a layer")) };
    let d = |x: f64| x * pace;
    let mut camera: Vec<CamKey> = Vec::new();
    let mut titles: Vec<Title> = Vec::new();
    let mut pins: Vec<Pin> = Vec::new();
    let mut movers: Vec<Mover> = Vec::new();
    let mut tracks: Vec<(String, Vec<ValKey>, Option<(f64, f64)>)> = Vec::new();
    let name_of = |l: Option<&str>| heading.clone().unwrap_or_else(|| l.map_or_else(|| s.map().name.clone(), str::to_string));
    let duration;
    let mover = |path: Vec<(f64, f64)>, layer: &str, a: f64, b: f64| Mover {
        layer: layer.to_string(),
        start: a,
        end: b,
        icon: look.icon,
        trail: true,
        color: look.route,
        reverse: false,
        path,
    };
    match code {
        "spotlight" => {
            let (target, label_text) = match layer {
                Some(l) => {
                    let sp = spots(s, l, label, None, 2000)?;
                    let pts: Vec<(f64, f64)> = sp.iter().map(|x| (x.lon, x.lat)).collect();
                    let f = fit(&pts, gw, gh, 1.4);
                    let one = if sp.len() == 1 { sp[0].label.clone() } else { String::new() };
                    (if sp.len() == 1 { (f.0, f.1, f.2.max(25_000.0)) } else { f }, one)
                }
                None => (view, String::new()),
            };
            let here = Spot { lon: target.0, lat: target.1, label: label_text.clone(), value: None };
            camera.push(key(0.0, (target.0, target.1, 3.0e7), 0.0, 0.0, Ease::Smooth));
            camera.push(key(d(5.0), target, 0.0, look.pitch, Ease::Smooth));
            camera.push(key(d(12.0), target, 90.0, look.pitch, Ease::Linear));
            let text = if label_text.is_empty() { name_of(layer) } else { label_text.clone() };
            titles.push(title(&name_of(layer), "", d(0.3), d(3.8), look.title));
            pins.push(pin(&here, text, String::new(), d(4.6), d(12.0), &look, look.pin_style));
            duration = d(12.5);
        }
        "tour" | "ranking" => {
            let l = need(if code == "tour" { "tour" } else { "ranking" })?;
            let mut sp = spots(s, l, label, value, 30)?;
            if code == "ranking" {
                if value.is_none() {
                    return Err("the countdown needs valueField: a number field to rank by".into());
                }
                sp.retain(|x| x.value.is_some());
                sp.sort_by(|a, b| b.value.unwrap_or(0.0).total_cmp(&a.value.unwrap_or(0.0)));
                sp.truncate(10);
                // From the last of the top ten to the first.
                sp.reverse();
            } else {
                sp.truncate(12);
            }
            if sp.is_empty() {
                return Err(format!("'{l}' has no places with a value to rank"));
            }
            let pts: Vec<(f64, f64)> = sp.iter().map(|x| (x.lon, x.lat)).collect();
            let all = fit(&pts, gw, gh, 1.35);
            let near = (all.2 / 8.0).clamp(15_000.0, 400_000.0);
            camera.push(key(0.0, all, 0.0, 0.0, Ease::Smooth));
            let top = if code == "ranking" { format!("Top {} by {}", sp.len(), value.unwrap_or("")) } else { name_of(Some(l)) };
            titles.push(title(heading.as_deref().unwrap_or(&top), "", d(0.3), d(3.0), look.title));
            let (fly, hold) = (d(3.2), d(2.2));
            let mut t = d(3.0);
            let n = sp.len();
            for (i, x) in sp.iter().enumerate() {
                let arrive = t + fly;
                camera.push(key(arrive, (x.lon, x.lat, near), 0.0, look.pitch, Ease::Fly));
                camera.push(key(arrive + hold, (x.lon, x.lat, near), 8.0, look.pitch, Ease::Linear));
                let (text, sub) = if code == "ranking" {
                    (format!("#{}  {}", n - i, x.label), x.value.map(number).unwrap_or_default())
                } else {
                    (x.label.clone(), String::new())
                };
                let style = if code == "ranking" { PinStyle::Callout } else { look.pin_style };
                pins.push(pin(x, text, sub, arrive - d(0.4), arrive + hold + d(0.3), &look, style));
                t = arrive + hold;
            }
            // The whole of them again, each marked.
            camera.push(key(t + fly, all, 0.0, 0.0, Ease::Fly));
            for (i, x) in sp.iter().enumerate() {
                let text = if code == "ranking" { format!("#{}", n - i) } else { x.label.clone() };
                pins.push(pin(x, text, String::new(), t + fly - d(0.5), t + fly + d(3.0), &look, PinStyle::Label));
            }
            duration = t + fly + d(3.0);
        }
        "journey" | "hub" => {
            let l = need(code)?;
            let mut sp = spots(s, l, label, value, 30)?;
            if code == "journey" && value.is_some() {
                // In order of the value (a stop's number, a date as a number).
                sp.sort_by(|a, b| a.value.unwrap_or(f64::MAX).total_cmp(&b.value.unwrap_or(f64::MAX)));
            }
            sp.truncate(if code == "hub" { 30 } else { 15 });
            if sp.len() < 2 {
                return Err(format!("the {code} template needs at least two places in '{l}'"));
            }
            let pts: Vec<(f64, f64)> = sp.iter().map(|x| (x.lon, x.lat)).collect();
            let all = fit(&pts, gw, gh, 1.35);
            titles.push(title(&name_of(Some(l)), "", d(0.3), d(3.0), look.title));
            if code == "journey" {
                camera.push(key(0.0, all, 0.0, 0.0, Ease::Smooth));
                let first = &sp[0];
                pins.push(pin(first, first.label.clone(), String::new(), d(1.5), f64::MAX, &look, look.pin_style));
                let mut t = d(3.0);
                for w in sp.windows(2) {
                    let (a, b) = (&w[0], &w[1]);
                    let leg = fit(&[(a.lon, a.lat), (b.lon, b.lat)], gw, gh, 1.6);
                    let go = d(4.0);
                    camera.push(key(t + d(1.0), leg, 0.0, look.pitch, Ease::Smooth));
                    camera.push(key(t + go, (leg.0, leg.1, leg.2 * 1.05), 0.0, look.pitch, Ease::Linear));
                    movers.push(mover(motion::arc((a.lon, a.lat), (b.lon, b.lat), 0.18, 64), l, t + d(0.8), t + go));
                    pins.push(pin(b, b.label.clone(), String::new(), t + go - d(0.2), f64::MAX, &look, look.pin_style));
                    t += go + d(0.6);
                }
                camera.push(key(t + d(2.5), all, 0.0, 0.0, Ease::Smooth));
                duration = t + d(5.0);
                for p in &mut pins {
                    p.end = p.end.min(duration);
                }
            } else {
                let hub = &sp[0];
                camera.push(key(0.0, (all.0, all.1, all.2 * 1.8), 0.0, 0.0, Ease::Smooth));
                camera.push(key(d(3.0), all, 0.0, 0.0, Ease::Smooth));
                pins.push(pin(hub, hub.label.clone(), String::new(), d(1.5), f64::MAX, &look, PinStyle::Pulse));
                let mut last: f64 = d(3.0);
                for (i, b) in sp.iter().enumerate().skip(1) {
                    let a0 = d(3.0) + d(0.35) * i as f64;
                    let a1 = a0 + d(2.6);
                    let bow = if i % 2 == 0 { 0.2 } else { -0.2 };
                    movers.push(Mover { icon: Icon::Dot, ..mover(motion::arc((hub.lon, hub.lat), (b.lon, b.lat), bow, 48), l, a0, a1) });
                    pins.push(pin(b, b.label.clone(), String::new(), a1, f64::MAX, &look, PinStyle::Label));
                    last = last.max(a1);
                }
                camera.push(key(last + d(1.0), all, 25.0, look.pitch.min(40.0), Ease::Smooth));
                duration = last + d(4.0);
                for p in &mut pins {
                    p.end = p.end.min(duration);
                }
            }
        }
        "route" => {
            let l = need("route")?;
            let line = super::motion::route_of(s.map(), l)?;
            let pts: Vec<(f64, f64)> = line.iter().map(|c| (c.x, c.y)).collect();
            let all = fit(&pts, gw, gh, 1.3);
            let go = d(14.0);
            camera.push(key(0.0, all, 0.0, 0.0, Ease::Smooth));
            titles.push(title(&name_of(Some(l)), "", d(0.3), d(2.8), look.title));
            // Along the line, facing the way on, nearer than the whole.
            let n = pts.len().min(30);
            let near = (all.2 / 6.0).clamp(8_000.0, 300_000.0);
            let pick: Vec<(f64, f64)> = (0..n).filter_map(|i| pts.get(i * (pts.len() - 1) / (n - 1).max(1)).copied()).collect();
            let mut bearing = 0.0;
            for (i, c) in pick.iter().enumerate() {
                if let Some(nx) = pick.get(i + 1) {
                    let dx = (nx.0 - c.0) * c.1.to_radians().cos();
                    bearing = dx.atan2(nx.1 - c.1).to_degrees().rem_euclid(360.0);
                }
                let u = i as f64 / (pick.len() - 1).max(1) as f64;
                camera.push(key(
                    d(3.0) + go * u,
                    (c.0, c.1, near),
                    bearing,
                    look.pitch.max(45.0),
                    if i == 0 { Ease::Fly } else { Ease::Linear },
                ));
            }
            movers.push(mover(Vec::new(), l, d(3.0), d(3.0) + go));
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let start = Spot { lon: a.0, lat: a.1, label: String::new(), value: None };
            let end = Spot { lon: b.0, lat: b.1, label: String::new(), value: None };
            pins.push(pin(&start, "Start".into(), String::new(), d(2.5), d(3.0) + go + d(4.0), &look, look.pin_style));
            pins.push(pin(&end, "Finish".into(), String::new(), d(3.0) + go - d(0.3), d(3.0) + go + d(4.0), &look, look.pin_style));
            camera.push(key(d(3.0) + go + d(3.0), all, 0.0, 0.0, Ease::Fly));
            duration = d(3.0) + go + d(4.0);
        }
        "layers" => {
            let names: Vec<(String, bool)> = s
                .map()
                .layers
                .iter()
                .filter(|l| l.visible && !l.is_raster() && !l.dataset.features.is_empty())
                .map(|l| (l.name.clone(), l.dataset.geometry_type == rustgis_data::GeometryType::Polyline))
                .collect();
            if names.is_empty() {
                return Err("no shown vector layer to tell the story of".into());
            }
            let fitted = match layer {
                Some(l) => super::motion::route_of(s.map(), l)
                    .ok()
                    .map(|line| fit(&line.iter().map(|c| (c.x, c.y)).collect::<Vec<_>>(), gw, gh, 1.3)),
                None => None,
            }
            .unwrap_or(view);
            camera.push(key(0.0, (fitted.0, fitted.1, fitted.2 * 1.3), 0.0, 0.0, Ease::Smooth));
            titles.push(title(&name_of(None), "", d(0.3), d(2.8), look.title));
            let mut t = d(2.5);
            for (name, line) in &names {
                let mut keys = vec![ValKey { t: 0.0, value: 0.0, ease: Ease::Hold }, ValKey { t, value: 0.0, ease: Ease::Hold }];
                let reveal = if *line {
                    keys.push(ValKey { t: t + 0.01, value: 100.0, ease: Ease::Hold });
                    Some((t, t + d(2.5)))
                } else {
                    keys.push(ValKey { t: t + d(1.0), value: 100.0, ease: Ease::Smooth });
                    None
                };
                tracks.push((name.clone(), keys, reveal));
                titles.push(title(name, "", t + d(0.2), t + d(2.8), Place::LowerLeft));
                t += d(3.0);
            }
            camera.push(key(t + d(1.0), fitted, 0.0, look.pitch.min(30.0), Ease::Smooth));
            duration = t + d(2.0);
        }
        "flyover3d" => {
            let target = match layer {
                Some(l) => fitting_spots(s, l, gw, gh)?,
                None => view,
            };
            camera.push(key(0.0, (target.0, target.1, target.2 * 1.6), -40.0, 15.0, Ease::Smooth));
            camera.push(key(d(6.0), (target.0, target.1, target.2 * 0.8), 20.0, 65.0, Ease::Smooth));
            camera.push(key(d(15.0), (target.0, target.1, target.2 * 0.7), 140.0, 70.0, Ease::Linear));
            titles.push(title(&name_of(layer), "", d(0.5), d(4.0), look.title));
            duration = d(15.5);
        }
        "network" => {
            let l = need("network")?;
            let line = super::motion::route_of(s.map(), l)?;
            let whole = fitting_spots(s, l, gw, gh)?;
            let a = line.first().map_or((whole.0, whole.1), |c| (c.x, c.y));
            camera.push(key(0.0, (a.0, a.1, whole.2 / 6.0), 0.0, look.pitch, Ease::Smooth));
            camera.push(key(d(12.0), whole, 0.0, 0.0, Ease::Smooth));
            tracks.push((l.to_string(), Vec::new(), Some((d(0.5), d(11.0)))));
            titles.push(title(&name_of(Some(l)), "", d(0.5), d(4.0), look.title));
            duration = d(13.0);
        }
        _ => return Err(format!("no template '{code}'")),
    }
    m.duration = duration.clamp(motion::DURATION.0, motion::DURATION.1);
    m.camera = camera;
    m.titles = titles;
    for p in &mut pins {
        if p.end > m.duration {
            p.end = m.duration;
        }
    }
    m.pins = pins;
    m.movers = movers;
    m.tracks.clear();
    for (name, keys, reveal) in tracks {
        let tr = m.track_mut(&name);
        tr.opacity = keys;
        tr.reveal = reveal;
    }
    m.check();
    s.map_mut().motion = m;
    let m = &s.map().motion;
    Ok(json!({
        "template": code, "look": look.code, "duration": m.duration,
        "cameraKeys": m.camera.len(), "pins": m.pins.len(), "routes": m.movers.len(), "titles": m.titles.len(),
    }))
}

/// The view fitting all of a layer's places (or its line).
fn fitting_spots(s: &Session, l: &str, gw: f64, gh: f64) -> Result<(f64, f64, f64), String> {
    let pts: Vec<(f64, f64)> = match super::motion::route_of(s.map(), l) {
        Ok(line) => line.iter().map(|c| (c.x, c.y)).collect(),
        Err(_) => spots(s, l, None, None, 5000)?.iter().map(|x| (x.lon, x.lat)).collect(),
    };
    Ok(fit(&pts, gw, gh, 1.3))
}

pub fn command() -> crate::CommandSpec {
    crate::CommandSpec::new("motion.template", "Video from a Template", "View › Motion Studio", template)
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .params(r#"{"template": "spotlight"|"tour"|"journey"|"hub"|"ranking"|"route"|"layers"|"flyover3d"|"network", "layer"?: the layer it is made from (points for tour, journey, hub and ranking; a line for route and network), "look"?: "classic"|"neon"|"documentary"|"travel"|"news"|"nature"|"ocean"|"royal", "labelField"?: field (default: a name field), "valueField"?: a number field (ranking: ranked by; journey: the stops' order), "title"?: text (default: the layer's or the map's name), "pace"?: "slow"|"normal"|"fast", "frame"?: "landscape"|"vertical"|"square"} (replaces the camera, tracks, titles, pins and routes; pictures, videos and sounds stay)"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_makes_a_video_from_the_sample_data() {
        let mut s = Session::new(crate::sample::cambodia_project(false));
        s.view_size = (960.0, 600.0);
        let points = s
            .map()
            .layers
            .iter()
            .find(|l| !l.is_raster() && l.dataset.geometry_type == rustgis_data::GeometryType::Point)
            .map(|l| l.name.clone());
        let lines = s
            .map()
            .layers
            .iter()
            .find(|l| !l.is_raster() && l.dataset.geometry_type == rustgis_data::GeometryType::Polyline)
            .map(|l| l.name.clone());
        let polys = s
            .map()
            .layers
            .iter()
            .filter(|l| !l.is_raster() && l.dataset.geometry_type == rustgis_data::GeometryType::Polygon)
            // The one with the most features (provinces, not the country's outline).
            .max_by_key(|l| l.dataset.features.len())
            .map(|l| l.name.clone())
            .unwrap();
        // Polygons serve as places (their middles) for the place templates.
        let places = points.unwrap_or(polys.clone());
        for (t, layer) in [
            ("spotlight", Some(places.clone())),
            ("tour", Some(places.clone())),
            ("journey", Some(places.clone())),
            ("hub", Some(places.clone())),
            ("layers", None),
            ("flyover3d", None),
        ] {
            for look in ["classic", "neon", "ocean"] {
                let mut p = json!({"template": t, "look": look, "pace": "fast"});
                if let Some(l) = &layer {
                    p["layer"] = json!(l);
                }
                let r = s.run("motion.template", &p).unwrap_or_else(|e| panic!("{t}: {e}"));
                assert!(r["cameraKeys"].as_u64().unwrap() >= 2, "{t}: {r}");
                assert!(s.map().motion.duration > 3.0);
            }
        }
        if let Some(lines) = lines {
            for t in ["route", "network"] {
                s.run("motion.template", &json!({"template": t, "layer": lines, "frame": "vertical"})).unwrap();
            }
            assert_eq!((s.map().motion.width, s.map().motion.height), (1080, 1920));
        }
        // A countdown needs a number field.
        assert!(s.run("motion.template", &json!({"template": "ranking", "layer": places})).is_err());
        let num = s.map().layer_by_name(&places).and_then(|l| l.dataset.fields.iter().find(|f| f.ty.is_numeric()).map(|f| f.name.clone()));
        if let Some(num) = num {
            let r = s.run("motion.template", &json!({"template": "ranking", "layer": places, "valueField": num, "look": "news"})).unwrap();
            assert!(r["pins"].as_u64().unwrap() >= 2);
            assert!(s.map().motion.pins.iter().any(|p| p.text.starts_with("#1")));
        }
        assert!(s.run("motion.template", &json!({"template": "explode"})).is_err());
        assert!(s.run("motion.template", &json!({"template": "tour", "look": "pastel", "layer": places})).is_err());
        assert_eq!(number(1234567.0), "1,234,567");
        assert_eq!(number(12.5), "12.5");
    }
}

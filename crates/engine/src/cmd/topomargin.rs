//! The margin of a topographic or military map sheet, drawn as a layout's own elements, each one
//! the user can then move, restyle, align or delete with the layout tools: a declination diagram
//! (true, grid and magnetic north), an index to the adjoining sheets, a legend row with a symbol
//! of the user's own, and a whole sheet margin built at once — a legend laid out as a topographic
//! sheet's, the scale, the contour interval, the declination diagram, the sheet index, the
//! projection notes and who made it.

use rustgis_map::layout::ElementKind;
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("layout.declination", "Declination Diagram", "Layout › Insert", declination).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: name|index, "x"?: mm, "y"?: mm (its top-left corner; default the page's lower right), "size"?: mm (its height, 20 to 200; default 45), "magnetic"?: degrees (the magnetic declination at the sheet's centre, east positive, west negative; default 0), "year"?: string (the date the declination is for, as 2026), "change"?: string (its yearly change, as 0°01′ W), "convergence"?: degrees (the grid convergence, east positive; default worked out at the first frame's centre for its UTM zone), "lang"?: "km"|"en"} → a declination diagram of lines and texts: true north (a star), grid north (GN) and magnetic north (MN, a half arrow) with the angles between them, and notes under it. Angles under 10° are drawn at 10° and said not to scale. Answers elements (their ids), convergence and magnetic (degrees)"#),
        C::new("layout.sheetIndex", "Adjoining Sheets Index", "Layout › Insert", sheet_index).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: name|index, "center": string (this sheet's number, as 5933: four digits, the first two counting east and the last two north, give its neighbours), "sheets"?: [9 strings] (the sheets row by row from the north-west, this one in the middle, instead of those worked out), "x"?: mm, "y"?: mm, "size"?: mm (its width, 20 to 150; default 40), "title"?: string, "lang"?: "km"|"en"} → a three-by-three index of the adjoining sheets, this sheet's cell outlined heavier; answers elements (their ids) and sheets"#),
        C::new("layout.legendItem", "Legend Item", "Layout › Insert", legend_item).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r##"{"layout"?: name|index, "label": string, "symbol"?: {"kind"?: "line" (default)|"fill"|"point"|"text", "color"?: "#RRGGBB", "width"?: points (a line's, or a fill's or point's outline), "dash"?: [points] (a line's or outline's dashes), "casing"?: "#RRGGBB" (a line drawn over a wider one in this colour, as a road), "outline"?: "#RRGGBB" (a fill's or point's outline), "text"?: string (kind text: the symbol is this text, as ⚓ or 543)}, "x"?: mm, "y"?: mm (default under the page's last legend item, else its lower left), "w"?: mm (the row's width, 30 to 300; default 80), "size"?: points (its label's text, 5 to 24; default 8)} → a legend row of the user's own, as a topographic sheet's: its label on the left, a dotted leader, its symbol at the right, each an element of the layout; answers elements (their ids)""##),
        C::new("layout.topoSheet", "Topographic Sheet Margin", "Layout › Insert", topo_sheet).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: name|index, "title"?: string (the sheet's name), "sheet"?: string (its number, for the adjoining sheets index; none leaves the index out), "contour"?: metres (the contour interval, said under the scale; none leaves it out), "magnetic"?: degrees (as layout.declination), "year"?: string, "producer"?: string (who made the map; default Geoinformatics and Research Lab), "columns"?: 1..6 (the legend's, default 3), "share"?: 0.2..0.45 (the share of the page's height the margin takes, default 0.3), "lang"?: "km"|"en"} → makes room under the first map frame and lays out a topographic sheet's margin there: the legend in the topographic look, the scale as a ratio and a bar in kilometres, the contour interval, a declination diagram, the adjoining sheets index, the projection, datum, grid and date, and who made it. Each part is an element the layout tools can move, change or delete. Answers elements (their ids)"#),
    ]
}

/// The degrees `d` as degrees and minutes, with E or W (`0°26′ E`), or in Khmer digits and words.
pub fn dms(d: f64, khmer: bool) -> String {
    let side = if d < 0.0 {
        if khmer { "ខាងលិច" } else { "W" }
    } else if khmer {
        "ខាងកើត"
    } else {
        "E"
    };
    let total = (d.abs() * 60.0).round() as i64;
    let text = format!("{}°{:02}′ {side}", total / 60, total % 60);
    if khmer { khmer_digits(&text) } else { text }
}

fn khmer_digits(t: &str) -> String {
    const K: [char; 10] = ['០', '១', '២', '៣', '៤', '៥', '៦', '៧', '៨', '៩'];
    t.chars().map(|c| c.to_digit(10).and_then(|d| K.get(d as usize).copied()).unwrap_or(c)).collect()
}

/// The grid convergence at `lon`, `lat` (degrees) for UTM zone `zone`: the angle from true north
/// to grid north, east positive: atan(tan(λ − λ0) · sin φ).
pub fn grid_convergence(lon: f64, lat: f64, zone: u8) -> f64 {
    let central = f64::from(zone) * 6.0 - 183.0;
    ((lon - central).to_radians().tan() * lat.to_radians().sin()).atan().to_degrees()
}

/// The layout's first map frame's centre in longitude and latitude, and the UTM zone its map is
/// in (or the centre's).
fn frame_place(s: &Session, li: usize) -> Option<(f64, f64, u8)> {
    let l = s.project.layouts.get(li)?;
    let frame = l.element(l.first_frame()?)?;
    let ElementKind::MapFrame { map, center, .. } = &frame.kind else { return None };
    // A frame's centre is in longitude and latitude.
    let c = *center;
    let zone = s
        .project
        .maps
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(map))
        .and_then(utm_zone_of)
        .or_else(|| rustgis_geom::utm::utm_zone(c))?;
    Some((c.x, c.y, zone))
}

/// The EPSG code a map's projection names, if it names one.
fn epsg_of(m: &rustgis_map::Map) -> Option<u32> {
    m.projection.code().trim().to_ascii_uppercase().strip_prefix("EPSG:")?.trim().parse().ok()
}

/// The UTM zone a map's projection is, from its EPSG code (326zz north, 327zz south).
fn utm_zone_of(m: &rustgis_map::Map) -> Option<u8> {
    let code = epsg_of(m)?;
    ((32601..=32660).contains(&code) || (32701..=32760).contains(&code)).then_some((code % 100) as u8)
}

fn f(p: &Value, k: &str) -> Option<f64> {
    p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn text_param(p: &Value, k: &str) -> Option<String> {
    p.get(k).and_then(Value::as_str).map(str::to_string)
}

/// Adds an element through `layout.addElement`, named `name` when given; its id.
fn add(s: &mut Session, li: usize, mut q: Value, name: Option<&str>) -> Result<u32, String> {
    q["layout"] = json!(li);
    let r = s.run("layout.addElement", &q)?;
    let id = r.get("element").and_then(Value::as_u64).and_then(|i| u32::try_from(i).ok()).ok_or("an element wasn't added")?;
    if let Some(n) = name {
        s.run("layout.update", &json!({"layout": li, "element": id, "name": n}))?;
    }
    Ok(id)
}

/// A text element at (`x`, `y`), `w` mm wide, one line of `size` points high (or `lines`).
fn text(
    s: &mut Session,
    li: usize,
    (x, y, w): (f64, f64, f64),
    (t, size, bold, align): (&str, f64, bool, &str),
    name: &str,
) -> Result<u32, String> {
    let lines = t.lines().count().max(1) as f64;
    let h = (size * 0.3528 * 1.45 * lines).max(2.0);
    add(
        s,
        li,
        json!({"kind": "text", "text": t, "size": size, "bold": bold, "align": align, "x": x, "y": y, "w": w.max(2.0), "h": h}),
        Some(name),
    )
}

fn page(s: &Session, li: usize) -> Result<(f64, f64), String> {
    s.project.layouts.get(li).map(|l| (l.width, l.height)).ok_or_else(|| "no such layout".to_string())
}

// ---------------------------------------------------------------------------------------------

fn declination(s: &mut Session, p: &Value) -> CmdResult {
    let li = super::layout::index(s, p)?;
    let (pw, ph) = page(s, li)?;
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let size = f(p, "size").unwrap_or(45.0).clamp(20.0, 200.0);
    let (x, y) = (f(p, "x").unwrap_or(pw - size - 15.0), f(p, "y").unwrap_or(ph - size - 15.0));
    let place = frame_place(s, li);
    let convergence = f(p, "convergence").or_else(|| place.map(|(lon, lat, zone)| grid_convergence(lon, lat, zone))).unwrap_or(0.0);
    let magnetic = f(p, "magnetic").unwrap_or(0.0).clamp(-180.0, 180.0);
    let year = text_param(p, "year").unwrap_or_default();
    let change = text_param(p, "change").unwrap_or_default();
    let ids = draw_declination(s, li, (x, y, size), (convergence, magnetic), (&year, &change), khmer)?;
    Ok(json!({"elements": ids, "convergence": convergence, "magnetic": magnetic}))
}

/// The least angle a declination diagram draws between two of its lines, in degrees.
const LEAST_ANGLE: f64 = 10.0;

/// The angles from true north a declination diagram draws grid north and magnetic north at, for
/// the `convergence` and `magnetic` declination (east positive): each as it is when the lines stay
/// [`LEAST_ANGLE`] apart (from true north and from each other), else pushed out on its own side
/// until they do, keeping their order.
pub fn drawn_angles(convergence: f64, magnetic: f64) -> (f64, f64) {
    let side = |a: f64| if a < 0.0 { -1.0 } else { 1.0 };
    if side(convergence) != side(magnetic) {
        let out = |a: f64| side(a) * a.abs().max(LEAST_ANGLE);
        return (out(convergence), out(magnetic));
    }
    // On one side: the nearer first, the farther at least LEAST_ANGLE past it.
    let (near, far) = if convergence.abs() <= magnetic.abs() { (convergence, magnetic) } else { (magnetic, convergence) };
    let s = side(near);
    let near_shown = near.abs().max(LEAST_ANGLE);
    let far_shown = far.abs().max(near_shown + LEAST_ANGLE);
    if convergence.abs() <= magnetic.abs() { (s * near_shown, s * far_shown) } else { (s * far_shown, s * near_shown) }
}

/// The diagram's elements in the box at (`x`, `y`), `size` mm high (its notes under it).
fn draw_declination(
    s: &mut Session,
    li: usize,
    (x, y, size): (f64, f64, f64),
    (convergence, magnetic): (f64, f64),
    (year, change): (&str, &str),
    khmer: bool,
) -> Result<Vec<u32>, String> {
    let mut ids = Vec::new();
    let (gn, mn) = drawn_angles(convergence, magnetic);
    let not_to_scale = (gn - convergence).abs() > 1e-9 || (mn - magnetic).abs() > 1e-9;
    let length = size * 0.78;
    let base = (x + size * 0.5, y + size * 0.9);
    let ink = "#1A1A1A";
    let tip = |a: f64| (base.0 + length * (90.0 - a).to_radians().cos(), base.1 - length * (90.0 - a).to_radians().sin());
    let line = |s: &mut Session, a: f64, head: &str, width: f64, name: &str| -> Result<u32, String> {
        let (tx, ty) = tip(a);
        let center = ((base.0 + tx) / 2.0, (base.1 + ty) / 2.0);
        // `angle` lines are centred on the page unless placed: the box comes from x and y.
        let id = add(
            s,
            li,
            json!({"kind": "line", "angle": 90.0 - a, "length": length, "color": ink, "width": width, "head": head}),
            Some(name),
        )?;
        // Moved so its middle is where it belongs.
        let (ex, ey, ew, eh) =
            s.project.layouts.get(li).and_then(|l| l.element(id)).map(|e| (e.x, e.y, e.w, e.h)).ok_or("a line wasn't added")?;
        s.run(
            "layout.update",
            &json!({"layout": li, "element": id, "x": ex + center.0 - (ex + ew / 2.0), "y": ey + center.1 - (ey + eh / 2.0)}),
        )?;
        Ok(id)
    };
    ids.push(line(s, 0.0, "none", 0.8, "Declination: true north")?);
    ids.push(line(s, gn, "none", 0.8, "Declination: grid north")?);
    ids.push(line(s, mn, "end", 0.8, "Declination: magnetic north")?);
    let label = |s: &mut Session, a: f64, t: &str, name: &str| -> Result<u32, String> {
        let (tx, ty) = tip(a);
        text(s, li, (tx - 8.0, ty - 5.5, 16.0), (t, 7.0, true, "center"), name)
    };
    // True north: a star, as Polaris (the first frame's north arrow in its star style), else TN.
    let (tx, ty) = tip(0.0);
    match s.project.layouts.get(li).and_then(|l| l.first_frame()) {
        Some(frame) => ids.push(add(
            s,
            li,
            json!({"kind": "northArrow", "frame": frame, "style": "star", "fill": ink, "outline": ink, "x": tx - 3.0, "y": ty - 6.5, "w": 6.0, "h": 6.0}),
            Some("Declination: star"),
        )?),
        None => ids.push(label(s, 0.0, "TN", "Declination: TN")?),
    }
    ids.push(label(s, gn, "GN", "Declination: GN")?);
    ids.push(label(s, mn, "MN", "Declination: MN")?);
    // The angles, beside their lines' middles.
    let angle_text = |s: &mut Session, a: f64, v: f64, along: f64, name: &str| -> Result<u32, String> {
        let (tx, ty) = tip(a);
        let (mx, my) = (base.0 + (tx - base.0) * along, base.1 + (ty - base.1) * along);
        let dx = if a >= 0.0 { 1.5 } else { -19.5 };
        text(s, li, (mx + dx, my, 18.0), (&dms(v, khmer), 6.0, false, if a >= 0.0 { "left" } else { "right" }), name)
    };
    // At different heights, so two on one side don't meet.
    ids.push(angle_text(s, gn, convergence, 0.72, "Declination: convergence")?);
    ids.push(angle_text(s, mn, magnetic, 0.42, "Declination: magnetic angle")?);
    // The notes under it.
    let gm = magnetic - convergence;
    let mut notes = if khmer {
        vec![
            format!("ចំណុះទិសក្រឡាចត្រង្គ (GN) {}", dms(convergence, true)),
            format!(
                "ទិសម៉ាញេទិច (MN) {}{}",
                dms(magnetic, true),
                if year.is_empty() { String::new() } else { format!(" ឆ្នាំ{}", khmer_digits(year)) }
            ),
            format!("មុំក្រឡាចត្រង្គ-ម៉ាញេទិច {}", dms(gm, true)),
        ]
    } else {
        vec![
            format!("Grid convergence (GN) {} at the sheet's centre", dms(convergence, false)),
            format!(
                "Magnetic declination (MN) {}{}",
                dms(magnetic, false),
                if year.is_empty() { String::new() } else { format!(" in {year}") }
            ),
            format!("Grid–magnetic angle {}", dms(gm, false)),
        ]
    };
    if !change.is_empty() {
        notes.push(if khmer {
            format!("បម្រែបម្រួលប្រចាំឆ្នាំ {change}")
        } else {
            format!("Annual change {change}")
        });
    }
    if not_to_scale {
        notes.push(if khmer {
            "មុំមិនគូរតាមមាត្រដ្ឋាន".into()
        } else {
            "Angles not drawn to scale".into()
        });
    }
    ids.push(text(s, li, (x - size * 0.4, y + size + 1.0, size * 1.8), (&notes.join("\n"), 5.5, false, "center"), "Declination: notes")?);
    Ok(ids)
}

// ---------------------------------------------------------------------------------------------

/// The nine sheets around `center` (row by row from the north-west), when it is four digits: the
/// first two counting east, the last two north. `None` otherwise.
pub fn adjoining(center: &str) -> Option<[String; 9]> {
    let c = center.trim();
    if c.len() != 4 || !c.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let (e, n): (i32, i32) = (c.get(..2)?.parse().ok()?, c.get(2..)?.parse().ok()?);
    let cell = |de: i32, dn: i32| {
        let (a, b) = (e + de, n + dn);
        if (0..100).contains(&a) && (0..100).contains(&b) { format!("{a:02}{b:02}") } else { String::new() }
    };
    Some([cell(-1, 1), cell(0, 1), cell(1, 1), cell(-1, 0), cell(0, 0), cell(1, 0), cell(-1, -1), cell(0, -1), cell(1, -1)])
}

fn sheet_index(s: &mut Session, p: &Value) -> CmdResult {
    let li = super::layout::index(s, p)?;
    let (pw, ph) = page(s, li)?;
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let center = text_param(p, "center").unwrap_or_default();
    let sheets: Vec<String> = match p.get("sheets").and_then(Value::as_array) {
        Some(a) if a.len() == 9 => a.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect(),
        Some(_) => return Err("sheets: give nine, row by row from the north-west".into()),
        None => adjoining(&center).map(Vec::from).ok_or("center: give a four-digit sheet number, or the nine sheets")?,
    };
    let size = f(p, "size").unwrap_or(40.0).clamp(20.0, 150.0);
    let (x, y) = (f(p, "x").unwrap_or(pw - size - 15.0), f(p, "y").unwrap_or(ph - size * 0.75 - 25.0));
    let title = text_param(p, "title")
        .unwrap_or_else(|| if khmer { "ក្ដារផែនទីជាប់គ្នា".into() } else { "Adjoining sheets".into() });
    let ids = draw_index(s, li, (x, y, size), &sheets, &title)?;
    Ok(json!({"elements": ids, "sheets": sheets}))
}

fn draw_index(s: &mut Session, li: usize, (x, y, size): (f64, f64, f64), sheets: &[String], title: &str) -> Result<Vec<u32>, String> {
    let mut ids = Vec::new();
    let (cw, ch) = (size / 3.0, size / 4.0);
    let top = y + 6.0;
    if !title.is_empty() {
        ids.push(text(s, li, (x, y, size), (title, 7.0, true, "center"), "Sheet index: title")?);
    }
    ids.push(add(
        s,
        li,
        json!({"kind": "rectangle", "x": x, "y": top, "w": size, "h": ch * 3.0, "outline": "#1A1A1A", "width": 0.8}),
        Some("Sheet index: frame"),
    )?);
    for (k, sheet) in sheets.iter().enumerate().take(9) {
        let (col, row) = ((k % 3) as f64, (k / 3) as f64);
        let (cx, cy) = (x + col * cw, top + row * ch);
        if k == 4 {
            ids.push(add(
                s,
                li,
                json!({"kind": "rectangle", "x": cx, "y": cy, "w": cw, "h": ch, "outline": "#000000", "width": 1.8}),
                Some("Sheet index: this sheet"),
            )?);
        } else {
            ids.push(add(
                s,
                li,
                json!({"kind": "rectangle", "x": cx, "y": cy, "w": cw, "h": ch, "outline": "#555555", "width": 0.4, "dash": [2, 1.5]}),
                Some("Sheet index: cell"),
            )?);
        }
        if !sheet.is_empty() {
            let pt = (ch * 0.42 / 0.3528).clamp(5.0, 12.0);
            let h = pt * 0.3528 * 1.4;
            ids.push(add(
                s,
                li,
                json!({"kind": "text", "text": sheet, "size": pt, "bold": k == 4, "align": "center", "valign": "middle", "x": cx, "y": cy + (ch - h) / 2.0, "w": cw, "h": h}),
                Some("Sheet index: number"),
            )?);
        }
    }
    Ok(ids)
}

// ---------------------------------------------------------------------------------------------

fn legend_item(s: &mut Session, p: &Value) -> CmdResult {
    let li = super::layout::index(s, p)?;
    let (pw, ph) = page(s, li)?;
    let label = text_param(p, "label").filter(|l| !l.trim().is_empty()).ok_or("label is required")?;
    let w = f(p, "w").unwrap_or(80.0).clamp(30.0, 300.0);
    let size = f(p, "size").unwrap_or(8.0).clamp(5.0, 24.0);
    let row_h = (size * 0.3528 * 1.9).max(4.0);
    // Under the page's last legend item, else at the lower left.
    let last = s.project.layouts.get(li).and_then(|l| {
        l.elements.iter().filter(|e| e.name.starts_with("Legend item: label")).map(|e| (e.x, e.y + e.h.max(row_h))).next_back()
    });
    let (x, y) = match (f(p, "x"), f(p, "y"), last) {
        (Some(x), Some(y), _) => (x, y),
        (None, None, Some((lx, ly))) => (lx, ly + 1.0),
        (x, y, _) => (x.unwrap_or(15.0), y.unwrap_or(ph - 60.0)),
    };
    let _ = pw;
    let symbol = p.get("symbol").cloned().unwrap_or(json!({}));
    let ids = draw_item(s, li, (x, y, w, row_h), (&label, size), &symbol)?;
    Ok(json!({"elements": ids}))
}

/// A legend row's elements: label, dotted leader, symbol.
fn draw_item(
    s: &mut Session,
    li: usize,
    (x, y, w, row_h): (f64, f64, f64, f64),
    (label, size): (&str, f64),
    symbol: &Value,
) -> Result<Vec<u32>, String> {
    let mut ids = Vec::new();
    let kind = symbol.get("kind").and_then(Value::as_str).unwrap_or("line");
    let color = symbol.get("color").and_then(Value::as_str).unwrap_or("#1A1A1A").to_string();
    let width = f(symbol, "width").unwrap_or(if kind == "line" { 1.2 } else { 0.5 }).clamp(0.1, 20.0);
    let swatch_w = if kind == "point" || kind == "text" { row_h * 1.2 } else { (w * 0.22).clamp(10.0, 30.0) };
    let label_w = (w - swatch_w - 2.0).max(10.0);
    let text_h = size * 0.3528 * 1.4;
    let ty = y + (row_h - text_h) / 2.0;
    ids.push(add(
        s,
        li,
        json!({"kind": "text", "text": label, "size": size, "x": x, "y": ty, "w": label_w, "h": text_h}),
        Some("Legend item: label"),
    )?);
    // The leader: from after the label's words to the symbol, dotted.
    let words = (label.chars().count() as f64 * size * 0.3528 * 0.52).min(label_w - 4.0);
    let (lx0, lx1) = (x + words + 1.5, x + w - swatch_w - 1.5);
    if lx1 - lx0 > 3.0 {
        let ly = ty + text_h * 0.78;
        ids.push(add(
            s,
            li,
            json!({"kind": "line", "dir": "horizontal", "x": lx0, "y": ly - 1.0, "w": lx1 - lx0, "h": 2.0, "color": "#333333", "width": 0.6, "dash": [0.6, 1.8]}),
            Some("Legend item: leader"),
        )?);
    }
    let sx = x + w - swatch_w;
    let mid = y + row_h / 2.0;
    match kind {
        "fill" => {
            let outline = symbol.get("outline").and_then(Value::as_str).unwrap_or("#333333");
            let mut q = json!({"kind": "rectangle", "x": sx, "y": y + row_h * 0.15, "w": swatch_w, "h": row_h * 0.7, "fill": color, "outline": outline, "width": width});
            if let Some(d) = symbol.get("dash").filter(|d| d.is_array()) {
                q["dash"] = d.clone();
            }
            ids.push(add(s, li, q, Some("Legend item: symbol"))?);
        }
        "point" => {
            let outline = symbol.get("outline").and_then(Value::as_str).unwrap_or("#1A1A1A");
            let d = row_h * 0.6;
            ids.push(add(
                s,
                li,
                json!({"kind": "circle", "x": sx + (swatch_w - d) / 2.0, "y": mid - d / 2.0, "w": d, "h": d, "fill": color, "outline": outline, "width": width}),
                Some("Legend item: symbol"),
            )?);
        }
        "text" => {
            let t = symbol.get("text").and_then(Value::as_str).unwrap_or("•");
            ids.push(add(
                s,
                li,
                json!({"kind": "text", "text": t, "size": size * 1.2, "align": "center", "color": color, "x": sx, "y": mid - size * 0.3528 * 0.8, "w": swatch_w, "h": size * 0.3528 * 1.6}),
                Some("Legend item: symbol"),
            )?);
        }
        _ => {
            // A road's casing under it, wider.
            if let Some(casing) = symbol.get("casing").and_then(Value::as_str) {
                ids.push(add(
                    s,
                    li,
                    json!({"kind": "line", "dir": "horizontal", "x": sx, "y": mid - 2.0, "w": swatch_w, "h": 4.0, "color": casing, "width": width + 1.4}),
                    Some("Legend item: casing"),
                )?);
            }
            let mut q = json!({"kind": "line", "dir": "horizontal", "x": sx, "y": mid - 2.0, "w": swatch_w, "h": 4.0, "color": color, "width": width});
            if let Some(d) = symbol.get("dash").filter(|d| d.is_array()) {
                q["dash"] = d.clone();
            }
            ids.push(add(s, li, q, Some("Legend item: symbol"))?);
        }
    }
    Ok(ids)
}

// ---------------------------------------------------------------------------------------------

/// The projection notes of the layout's first frame's map: its projection's name, and the UTM
/// zone its grid is in (its own, or the zone of the frame's centre).
fn projection_note(s: &Session, li: usize) -> (String, Option<u8>) {
    let m = s.project.layouts.get(li).and_then(|l| {
        let frame = l.element(l.first_frame()?)?;
        let ElementKind::MapFrame { map, .. } = &frame.kind else { return None };
        s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(map))
    });
    let zone = frame_place(s, li).map(|p| p.2);
    match m {
        Some(m) => {
            let name = match (utm_zone_of(m), epsg_of(m)) {
                (Some(z), Some(c)) => format!("Universal Transverse Mercator, zone {z}{} (EPSG:{c})", if c >= 32700 { "S" } else { "N" }),
                (None, Some(c)) => format!("{} (EPSG:{c})", m.projection.label()),
                _ => m.projection.label(),
            };
            (name, zone)
        }
        None => (String::new(), zone),
    }
}

fn topo_sheet(s: &mut Session, p: &Value) -> CmdResult {
    let li = super::layout::index(s, p)?;
    let (pw, ph) = page(s, li)?;
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let frame_id = s.project.layouts.get(li).and_then(|l| l.first_frame()).ok_or("the layout has no map frame: add one first")?;
    let share = f(p, "share").unwrap_or(0.3).clamp(0.2, 0.45);
    let margin = 10.0;
    let strip_h = ph * share;
    let strip_y = ph - strip_h - margin + 4.0;
    // Room for the margin: the frame ends above it.
    let (fx, fy, fw, fh) = s.project.layouts.get(li).and_then(|l| l.element(frame_id)).map(|e| (e.x, e.y, e.w, e.h)).ok_or("no frame")?;
    let room = strip_y - 4.0 - fy;
    if room < 30.0 {
        return Err("the page has too little room under the frame's top for a margin: use a larger page or a smaller share".into());
    }
    // The frame across the page, ending above the margin.
    s.run("layout.update", &json!({"layout": li, "element": frame_id, "x": margin, "w": pw - 2.0 * margin, "h": room}))?;
    // Elements already in the strip go: an earlier margin, a legend or scale bar the template put
    // there (the frame's own grid and extents stay with it).
    let doomed: Vec<u32> = s
        .project
        .layouts
        .get(li)
        .map(|l| {
            l.elements
                .iter()
                .filter(|e| {
                    e.id != frame_id
                        && !matches!(e.kind, ElementKind::MapFrame { .. })
                        && (e.y >= strip_y - 6.0
                            || matches!(e.kind, ElementKind::Legend { .. } | ElementKind::ScaleBar { .. } | ElementKind::NorthArrow { .. }))
                })
                .map(|e| e.id)
                .collect()
        })
        .unwrap_or_default();
    if !doomed.is_empty() {
        s.run("layout.removeElements", &json!({"layout": li, "elements": doomed}))?;
    }
    let _ = (fx, fw, fh);
    let mut ids = Vec::new();
    let usable = pw - 2.0 * margin;
    let (lx, lw) = (margin, usable * 0.5);
    let (cx, cw) = (margin + usable * 0.52, usable * 0.22);
    let (rx, rw) = (margin + usable * 0.76, usable * 0.24);
    // The title over the legend.
    let title = text_param(p, "title").unwrap_or_else(|| if khmer { "សញ្ញាផែនទី".into() } else { "LEGEND".into() });
    ids.push(text(s, li, (lx, strip_y, lw), (&title, 11.0, true, "center"), "Topographic margin: legend title")?);
    let columns = p.get("columns").and_then(Value::as_u64).unwrap_or(3).clamp(1, 6);
    let legend = add(
        s,
        li,
        json!({"kind": "legend", "frame": frame_id, "title": "", "look": "topographic", "columns": columns, "fit": "adjustSize", "textSize": 9,
            "x": lx, "y": strip_y + 7.0, "w": lw, "h": strip_h - 9.0}),
        Some("Topographic margin: legend"),
    )?;
    ids.push(legend);
    // The scale: its ratio, a bar in kilometres, the contour interval.
    let scale_head = if khmer { "មាត្រដ្ឋាន {scale}" } else { "Scale {scale}" };
    ids.push(text(s, li, (cx, strip_y, cw), (scale_head, 12.0, true, "center"), "Topographic margin: scale")?);
    ids.push(add(
        s,
        li,
        json!({"kind": "scaleBar", "frame": frame_id, "style": "alternating", "units": "km", "divisions": 4, "divisionsBeforeZero": 1,
            "x": cx, "y": strip_y + 8.0, "w": cw, "h": 10.0}),
        Some("Topographic margin: scale bar"),
    )?);
    let mut y = strip_y + 20.0;
    if let Some(contour) = f(p, "contour").filter(|c| *c > 0.0) {
        let note = if khmer {
            khmer_digits(&format!("ខ្សែវណ្ឌកម្ពស់ចន្លោះ {contour} ម៉ែត្រ"))
        } else {
            format!("Contour interval {contour} metres")
        };
        ids.push(text(s, li, (cx, y, cw), (&note, 7.0, false, "center"), "Topographic margin: contour interval")?);
        y += 6.0;
    }
    // The declination diagram under the scale.
    let place = frame_place(s, li);
    let convergence = place.map(|(lon, lat, zone)| grid_convergence(lon, lat, zone)).unwrap_or(0.0);
    let magnetic = f(p, "magnetic").unwrap_or(0.0).clamp(-180.0, 180.0);
    let year = text_param(p, "year").unwrap_or_default();
    let dsize = (strip_y + strip_h - y - 18.0).clamp(18.0, 45.0);
    ids.extend(draw_declination(s, li, (cx + cw / 2.0 - dsize / 2.0, y + 1.0, dsize), (convergence, magnetic), (&year, ""), khmer)?);
    // The sheet index, at the right.
    let mut ry = strip_y;
    if let Some(sheet) = text_param(p, "sheet").filter(|t| !t.trim().is_empty()) {
        let sheets = adjoining(&sheet).map(Vec::from).unwrap_or_else(|| {
            let mut v = vec![String::new(); 9];
            if let Some(c) = v.get_mut(4) {
                *c = sheet.clone();
            }
            v
        });
        let size = (rw * 0.62).min(strip_h * 0.5);
        let title = if khmer { "ក្ដារផែនទីជាប់គ្នា" } else { "Adjoining sheets" };
        ids.extend(draw_index(s, li, (rx + (rw - size) / 2.0, ry, size), &sheets, title)?);
        ry += 6.0 + size * 0.75 + 4.0;
    }
    // The projection notes and who made it.
    let (projection, zone) = projection_note(s, li);
    let producer = text_param(p, "producer").unwrap_or_else(|| "Geoinformatics and Research Lab".into());
    let notes = if khmer {
        let mut v = vec![format!("ប្រព័ន្ធចំណោល៖ {projection}"), "ដាតូម៖ WGS 84".to_string()];
        if let Some(z) = zone {
            v.push(khmer_digits(&format!("ក្រឡាចត្រង្គ UTM តំបន់ {z} ១០០០ ម៉ែត្រ")));
        }
        v.push("កាលបរិច្ឆេទបោះពុម្ព៖ {date}".to_string());
        v.push(format!("រៀបចំដោយ៖ {producer}"));
        v
    } else {
        let mut v = vec![format!("Projection: {projection}"), "Datum: WGS 84".to_string()];
        if let Some(z) = zone {
            v.push(format!("Grid: 1000 metre UTM, zone {z}"));
        }
        v.push("Printed: {date}".to_string());
        v.push(format!("Produced by {producer}"));
        v
    };
    let notes = notes.join("\n");
    ids.push(text(s, li, (rx, ry.max(strip_y + strip_h * 0.55), rw), (&notes, 6.5, false, "left"), "Topographic margin: notes")?);
    Ok(json!({"elements": ids, "legend": legend}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new(crate::sample::cambodia_project(true));
        s.run("layout.new", &json!({"name": "Sheet", "template": "map", "page": "a3", "orientation": "landscape"})).unwrap();
        s
    }

    #[test]
    fn angles_and_sheets_are_worked_out() {
        assert_eq!(dms(0.4333, false), "0°26′ E");
        assert_eq!(dms(-0.714, false), "0°43′ W");
        assert_eq!(dms(-0.714, true), "០°៤៣′ ខាងលិច");
        // Phnom Penh, zone 48 (central meridian 105° E): grid north a little west of true north.
        let g = grid_convergence(104.92, 11.56, 48);
        assert!((g + 0.016).abs() < 0.005, "{g}");
        assert!(grid_convergence(102.0, 13.0, 48) < -0.6);
        let a = adjoining("5933").unwrap();
        assert_eq!(a, ["5834", "5934", "6034", "5833", "5933", "6033", "5832", "5932", "6032"].map(String::from));
        assert!(adjoining("A12").is_none());
        // Lines kept apart, in their order, on their sides.
        assert_eq!(drawn_angles(-0.02, -0.714), (-10.0, -20.0));
        assert_eq!(drawn_angles(0.43, -0.714), (10.0, -10.0));
        assert_eq!(drawn_angles(-20.0, -1.0), (-20.0, -10.0));
        assert_eq!(drawn_angles(10.0, 30.0), (10.0, 30.0));
    }

    #[test]
    fn the_margin_parts_are_layout_elements() {
        let mut s = session();
        let n = s.project.layouts[0].elements.len();
        let r = s.run("layout.declination", &json!({"magnetic": -0.714, "year": "2026"})).unwrap();
        assert_eq!(r["elements"].as_array().unwrap().len(), 9);
        assert!(r["convergence"].as_f64().unwrap().abs() < 3.0);
        let r = s.run("layout.sheetIndex", &json!({"center": "5933"})).unwrap();
        assert_eq!(r["sheets"][0], "5834");
        assert!(s.run("layout.sheetIndex", &json!({"center": "x"})).is_err());
        let r = s
            .run(
                "layout.legendItem",
                &json!({"label": "National road", "symbol": {"kind": "line", "color": "#E8743B", "width": 2.5, "casing": "#333333"}}),
            )
            .unwrap();
        assert_eq!(r["elements"].as_array().unwrap().len(), 4);
        s.run("layout.legendItem", &json!({"label": "Rice field", "symbol": {"kind": "fill", "color": "#F4F1C1"}})).unwrap();
        s.run("layout.legendItem", &json!({"label": "Anchorage", "symbol": {"kind": "text", "text": "⚓"}})).unwrap();
        assert!(s.run("layout.legendItem", &json!({"label": " "})).is_err());
        assert!(s.project.layouts[0].elements.len() > n + 20);
        // Each part can be moved and changed as any element.
        let id = s.project.layouts[0].elements.iter().find(|e| e.name == "Declination: GN").map(|e| e.id).unwrap();
        s.run("layout.update", &json!({"element": id, "text": "GRID N"})).unwrap();
    }

    #[test]
    fn a_legend_takes_the_topographic_look_and_its_capability() {
        let mut s = session();
        let frame = s.project.layouts[0].first_frame().unwrap();
        let r = s.run("layout.addElement", &json!({"kind": "legend", "frame": frame, "look": "topographic"})).unwrap();
        let id = r["element"].as_u64().unwrap() as u32;
        assert!(s.project.layouts[0].element(id).unwrap().kind.legend_topographic_features());
        let requires = |s: &Session| {
            serde_json::to_value(&s.project).unwrap()["requires"]
                .as_array()
                .is_some_and(|r| r.contains(&json!("layout-legend-topographic")))
        };
        assert!(requires(&s));
        // Saved and read back the same.
        let text = serde_json::to_string(&s.project).unwrap();
        let again: crate::Project = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&again).unwrap(), text);
        s.run("layout.update", &json!({"element": id, "look": "standard"})).unwrap();
        assert!(!requires(&s));
        assert!(s.run("layout.update", &json!({"element": id, "look": "fancy"})).is_err());
        assert!(s.run("layout.update", &json!({"element": frame, "look": "topographic"})).is_err());
    }

    #[test]
    fn a_topographic_sheet_margin_lays_out_under_the_frame() {
        let mut s = session();
        let r =
            s.run("layout.topoSheet", &json!({"sheet": "5933", "contour": 20, "magnetic": -0.7, "year": "2026", "lang": "km"})).unwrap();
        let l = &s.project.layouts[0];
        let legend = l.element(r["legend"].as_u64().unwrap() as u32).unwrap();
        assert!(legend.kind.legend_topographic_features());
        let frame = l.element(l.first_frame().unwrap()).unwrap();
        assert!(frame.y + frame.h <= legend.y, "the frame ends above the margin");
        assert!(l.elements.iter().any(|e| e.name == "Sheet index: this sheet"));
        assert!(l.elements.iter().any(|e| matches!(&e.kind, ElementKind::Text { text, .. } if text.contains("UTM"))));
        // Again: the old margin goes, a new one comes.
        let before = s.project.layouts[0].elements.len();
        s.run("layout.topoSheet", &json!({"sheet": "5933", "contour": 20})).unwrap();
        assert_eq!(s.project.layouts[0].elements.len(), before);
    }
}

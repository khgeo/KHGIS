//! Icons, all original and drawn in code on a 24-unit grid: neutral ink strokes with accent fills.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

struct P<'a> {
    p: &'a Painter,
    r: Rect,
    ink: Color32,
    acc: Color32,
}

impl P<'_> {
    fn s(&self) -> f32 {
        self.r.width() / 24.0
    }
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.r.min.x + x * self.s(), self.r.min.y + y * self.s())
    }
    fn w(&self, w: f32) -> f32 {
        (w * self.s()).max(1.0)
    }
    fn line(&self, pts: &[(f32, f32)], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::line(v, Stroke::new(self.w(w), c)));
    }
    fn closed(&self, pts: &[(f32, f32)], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::closed_line(v, Stroke::new(self.w(w), c)));
    }
    /// Convex fill.
    fn fill(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::convex_polygon(v, c, Stroke::NONE));
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>, round: f32) {
        let r = Rect::from_min_max(self.pt(x, y), self.pt(x + w, y + h));
        if let Some(f) = fill {
            self.p.rect_filled(r, round * self.s(), f);
        }
        if let Some((sw, c)) = stroke {
            self.p.rect_stroke(r, round * self.s(), Stroke::new(self.w(sw), c), egui::StrokeKind::Middle);
        }
    }
    fn circle(&self, x: f32, y: f32, rad: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>) {
        let c = self.pt(x, y);
        if let Some(f) = fill {
            self.p.circle_filled(c, rad * self.s(), f);
        }
        if let Some((sw, col)) = stroke {
            self.p.circle_stroke(c, rad * self.s(), Stroke::new(self.w(sw), col));
        }
    }
    fn arc(&self, cx: f32, cy: f32, rad: f32, a0: f32, a1: f32, w: f32, c: Color32) {
        let n = 24;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                (cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        self.line(&pts, w, c);
    }
    fn dashed_rect(&self, x: f32, y: f32, w: f32, h: f32, c: Color32) {
        let pts = [self.pt(x, y), self.pt(x + w, y), self.pt(x + w, y + h), self.pt(x, y + h), self.pt(x, y)];
        self.p.extend(Shape::dashed_line(&pts, Stroke::new(self.w(1.3), c), 2.2 * self.s(), 1.6 * self.s()));
    }
    fn text(&self, x: f32, y: f32, s: &str, size: f32, c: Color32) {
        self.p.text(self.pt(x, y), egui::Align2::CENTER_CENTER, s, crate::theme::semibold(size * self.s()), c);
    }
    fn tint(&self, a: u8) -> Color32 {
        self.acc.gamma_multiply(a as f32 / 255.0)
    }

    // Composite pieces.
    fn globe(&self, cx: f32, cy: f32, r: f32) {
        self.circle(cx, cy, r, Some(self.tint(60)), Some((1.4, self.ink)));
        self.line(&[(cx - r, cy), (cx + r, cy)], 1.1, self.ink);
        let n = 16;
        let mer: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = (-90.0 + 180.0 * i as f32 / n as f32).to_radians();
                (cx + r * 0.45 * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.line(&mer, 1.1, self.ink);
        let mer2: Vec<(f32, f32)> = mer.iter().map(|(x, y)| (2.0 * cx - x, *y)).collect();
        self.line(&mer2, 1.1, self.ink);
    }
    fn magnifier(&self, cx: f32, cy: f32, r: f32) {
        self.circle(cx, cy, r, Some(self.tint(45)), Some((1.6, self.ink)));
        let d = r * 0.72;
        self.line(&[(cx + d, cy + d), (cx + d + 5.0, cy + d + 5.0)], 2.4, self.ink);
    }
    fn cursor(&self, x: f32, y: f32, k: f32) {
        let pts = [
            (x, y),
            (x, y + 11.0 * k),
            (x + 3.0 * k, y + 8.2 * k),
            (x + 5.2 * k, y + 12.5 * k),
            (x + 7.0 * k, y + 11.6 * k),
            (x + 4.9 * k, y + 7.4 * k),
            (x + 8.5 * k, y + 7.2 * k),
        ];
        let v: Vec<Pos2> = pts.iter().map(|(a, b)| self.pt(*a, *b)).collect();
        self.p.add(Shape::Path(egui::epaint::PathShape {
            points: v,
            closed: true,
            fill: Color32::WHITE,
            stroke: Stroke::new(self.w(1.2), self.ink).into(),
        }));
    }
    /// Paper: a page or a table's white, dark grey in the dark theme. Asked of the theme, not
    /// guessed from the ink, which may be a mid grey (the light theme's disabled text).
    fn paper(&self) -> Color32 {
        if self.p.ctx().global_style().visuals.dark_mode { Color32::from_gray(40) } else { Color32::WHITE }
    }
    fn page(&self, x: f32, y: f32, w: f32, h: f32) {
        let f = 4.0;
        self.fill(&[(x, y), (x + w - f, y), (x + w, y + f), (x + w, y + h), (x, y + h)], self.paper());
        self.closed(&[(x, y), (x + w - f, y), (x + w, y + f), (x + w, y + h), (x, y + h)], 1.3, self.ink);
        self.line(&[(x + w - f, y), (x + w - f, y + f), (x + w, y + f)], 1.1, self.ink);
    }
    fn table(&self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, Some(self.paper()), None, 1.0);
        self.rect(x, y, w, 3.5, Some(self.acc), None, 1.0);
        self.rect(x, y, w, h, None, Some((1.3, self.ink)), 1.0);
        let rows = 3;
        for i in 1..rows {
            let yy = y + 3.5 + (h - 3.5) * i as f32 / rows as f32;
            self.line(&[(x, yy), (x + w, yy)], 0.9, self.ink);
        }
        self.line(&[(x + w * 0.4, y + 3.5), (x + w * 0.4, y + h)], 0.9, self.ink);
    }
    /// A bookmark ribbon in the box `x, y, w, h` (the tab's notch and accent band scale with it).
    fn bookmark(&self, x: f32, y: f32, w: f32, h: f32) {
        let k = h / 18.0;
        let outline = [(x, y), (x + w, y), (x + w, y + h), (x + w / 2.0, y + h - 5.0 * k), (x, y + h)];
        self.fill(&outline, self.tint(60));
        self.fill(&[(x, y), (x + w, y), (x + w, y + 5.0 * k), (x, y + 5.0 * k)], self.acc);
        self.closed(&outline, 1.5, self.ink);
    }
    fn plus_badge(&self, x: f32, y: f32) {
        self.circle(x, y, 4.2, Some(Color32::from_rgb(0x16, 0x9A, 0x5A)), None);
        self.line(&[(x - 2.2, y), (x + 2.2, y)], 1.5, Color32::WHITE);
        self.line(&[(x, y - 2.2), (x, y + 2.2)], 1.5, Color32::WHITE);
    }
    fn layers(&self, x: f32, y: f32, k: f32) {
        for (i, a) in [(2.0, 90u8), (0.0, 170u8)] {
            let yy = y + i * k * 2.0;
            let pts = [(x + 10.0 * k, yy), (x + 20.0 * k, yy + 5.0 * k), (x + 10.0 * k, yy + 10.0 * k), (x, yy + 5.0 * k)];
            self.fill(&pts, self.tint(a));
            self.closed(&pts, 1.3, self.ink);
        }
    }
    fn polygon_shape(&self, pts: &[(f32, f32)], a: u8) {
        // A fan from its middle, as one mesh: triangles drawn one by one have soft edges of their
        // own, which a thin one draws as a long spike.
        if pts.is_empty() {
            return;
        }
        let n = pts.len() as f32;
        let (x, y) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.pt(x, y), self.tint(a));
        for (px, py) in pts {
            mesh.colored_vertex(self.pt(*px, *py), self.tint(a));
        }
        let count = pts.len() as u32;
        for k in 0..count {
            mesh.add_triangle(0, k + 1, (k + 1) % count + 1);
        }
        self.p.add(Shape::mesh(mesh));
        self.closed(pts, 1.4, self.ink);
    }
}

/// The arrow for a route's maneuver (ink only): `straight`, `slight_right`, `right`,
/// `sharp_right`, `uturn` and their left twins, `depart`, `arrive`, `roundabout`, `merge`.
fn maneuver(p: &P, kind: &str) {
    let ink = p.ink;
    // An arrow head at `(x, y)` pointing along `a` (degrees clockwise from up).
    let head = |x: f32, y: f32, a: f32| {
        let (s, c) = (a.to_radians().sin(), a.to_radians().cos());
        let at = |f: f32, side: f32| (x + s * f + c * side, y - c * f + s * side);
        p.fill(&[at(2.2, 0.0), at(-3.0, 3.6), at(-3.0, -3.6)], ink);
    };
    match kind {
        "depart" => {
            p.fill(&[(12.0, 3.0), (19.0, 20.0), (12.0, 16.0)], ink);
            p.fill(&[(12.0, 3.0), (12.0, 16.0), (5.0, 20.0)], ink);
        }
        "arrive" => {
            p.line(&[(7.0, 21.0), (7.0, 3.0)], 2.0, ink);
            p.fill(&[(7.0, 3.5), (18.0, 6.5), (7.0, 10.5)], ink);
        }
        "roundabout" => {
            p.arc(12.0, 11.0, 5.0, 30.0, 300.0, 2.2, ink);
            p.line(&[(12.0, 21.0), (12.0, 16.0)], 2.2, ink);
            head(16.6, 6.6, 50.0);
        }
        "merge" => {
            p.line(&[(7.0, 21.0), (7.0, 16.0), (12.0, 10.0), (12.0, 5.0)], 2.2, ink);
            p.line(&[(17.0, 21.0), (17.0, 16.0), (12.0, 10.0)], 2.2, ink);
            head(12.0, 4.5, 0.0);
        }
        "uturn_left" | "uturn" | "uturn_right" => {
            // Up, around, and back down on the left (or the right).
            let d = if kind == "uturn_right" { 1.0 } else { -1.0 };
            p.line(&[(12.0 - 3.5 * d, 21.0), (12.0 - 3.5 * d, 10.0)], 2.2, ink);
            let (a0, a1) = if d < 0.0 { (0.0, -180.0) } else { (180.0, 360.0) };
            p.arc(12.0, 10.0, 3.5, a0, a1, 2.2, ink);
            p.line(&[(12.0 + 3.5 * d, 10.0), (12.0 + 3.5 * d, 15.0)], 2.2, ink);
            head(12.0 + 3.5 * d, 16.5, 180.0);
        }
        _ => {
            let a: f32 = match kind {
                "slight_right" => 40.0,
                "right" => 90.0,
                "sharp_right" => 135.0,
                "slight_left" => -40.0,
                "left" => -90.0,
                "sharp_left" => -135.0,
                _ => 0.0,
            };
            // A stem up from the bottom, then off in the new direction.
            // Off-centre away from the turn (`signum` of 0 is 1: straight stays centred).
            let side = if a == 0.0 { 0.0 } else { a.signum() * 2.5 };
            let (x0, y0) = (12.0 - side, 12.5);
            let len = if a.abs() > 100.0 { 6.0 } else { 7.5 };
            let (x1, y1) = (x0 + a.to_radians().sin() * len, y0 - a.to_radians().cos() * len);
            p.line(&[(x0, 21.0), (x0, y0), (x1, y1)], 2.2, ink);
            head(x1, y1, a);
        }
    }
}

/// A key filled with `fill` and outlined with `ink`, on a disc of `backdrop` that keeps it clear of
/// the icon it sits on: a command's sign-in, kept (green) or missing (red, and struck through, so
/// the state doesn't rest on colour alone).
pub fn key_badge(painter: &Painter, r: Rect, fill: Color32, ink: Color32, backdrop: Color32, missing: bool) {
    let p = P { p: painter, r, ink, acc: fill };
    p.circle(12.0, 12.0, 12.0, Some(backdrop), None);
    // The bow, then the shaft and its two teeth: the outline first, the fill over it.
    let shaft = [(9.5, 9.5), (19.5, 19.5)];
    let teeth = [[(16.0, 16.0), (18.5, 13.5)], [(19.5, 19.5), (21.5, 17.5)]];
    for (w, c) in [(4.6, ink), (2.4, fill)] {
        p.line(&shaft, w, c);
        for t in &teeth {
            p.line(t, w, c);
        }
    }
    p.circle(8.0, 8.0, 5.0, Some(fill), Some((1.4, ink)));
    p.circle(7.0, 7.0, 1.6, Some(backdrop), None);
    if missing {
        // Across the key, on a gap of the backdrop that keeps it readable over the fill.
        let slash = [(4.0, 20.0), (20.0, 4.0)];
        p.line(&slash, 5.0, backdrop);
        p.line(&slash, 2.2, ink);
    }
}

/// Paints icon `name` into `r`. `ink` draws outlines, `accent` the colour parts.
/// Cambodia's national outline (ADM0), traced from the bundled boundary and reduced to the
/// 24-unit icon grid.
const CAMBODIA: [(f32, f32); 32] = [
    (7.7, 19.7),
    (7.2, 20.5),
    (6.6, 20.3),
    (6.1, 19.8),
    (7.0, 18.8),
    (6.3, 17.6),
    (5.8, 18.7),
    (4.6, 18.8),
    (4.7, 17.0),
    (4.3, 16.5),
    (4.1, 17.2),
    (1.5, 7.9),
    (2.6, 7.7),
    (4.4, 4.9),
    (6.4, 4.3),
    (11.3, 4.3),
    (16.5, 6.4),
    (16.1, 4.6),
    (18.2, 3.7),
    (19.9, 4.8),
    (22.2, 3.3),
    (21.4, 5.6),
    (22.5, 8.0),
    (22.2, 12.8),
    (17.7, 14.3),
    (17.9, 15.6),
    (15.4, 15.7),
    (16.8, 19.1),
    (15.2, 18.2),
    (12.4, 18.5),
    (12.5, 19.4),
    (10.1, 20.7),
];
/// Triangles indexing `CAMBODIA`, drawn as one mesh. epaint fills a path as a fan from its
/// first point, which only fills convex shapes, and filling triangle by triangle leaves
/// anti-aliased seams between them; one mesh shares its vertices and has neither problem.
const CAMBODIA_TRIS: [[u8; 3]; 30] = [
    [0, 1, 2],
    [0, 2, 3],
    [0, 3, 4],
    [31, 0, 4],
    [31, 4, 5],
    [5, 6, 7],
    [5, 7, 8],
    [5, 8, 9],
    [9, 10, 11],
    [5, 9, 11],
    [31, 5, 11],
    [31, 11, 12],
    [31, 12, 13],
    [31, 13, 14],
    [31, 14, 15],
    [31, 15, 16],
    [16, 17, 18],
    [31, 16, 18],
    [31, 18, 19],
    [31, 19, 20],
    [31, 20, 21],
    [31, 21, 22],
    [22, 23, 24],
    [24, 25, 26],
    [22, 24, 26],
    [26, 27, 28],
    [26, 28, 29],
    [22, 26, 29],
    [31, 22, 29],
    [29, 30, 31],
];

pub fn paint(painter: &Painter, r: Rect, name: &str, ink: Color32, accent: Color32) {
    let p = P { p: painter, r, ink, acc: accent };
    let green = Color32::from_rgb(0x16, 0x9A, 0x5A);
    let red = Color32::from_rgb(0xD1, 0x3C, 0x3C);
    let amber = Color32::from_rgb(0xE5, 0x9E, 0x1A);
    let teal = Color32::from_rgb(0x0E, 0x93, 0x84);
    match name {
        "directions" => {
            // A road sign: a diamond with a turning arrow.
            p.fill(&[(12.0, 2.0), (22.0, 12.0), (12.0, 22.0), (2.0, 12.0)], accent);
            p.closed(&[(12.0, 2.0), (22.0, 12.0), (12.0, 22.0), (2.0, 12.0)], 1.4, ink);
            let w = Color32::WHITE;
            p.line(&[(9.0, 17.0), (9.0, 12.5), (10.0, 11.0), (15.0, 11.0)], 1.8, w);
            p.fill(&[(14.0, 8.0), (17.5, 11.0), (14.0, 14.0)], w);
        }
        n if n.starts_with("maneuver_") => maneuver(&p, &n["maneuver_".len()..]),
        // An open hand, as every map program's Pan.
        "pan" => {
            for (x, top) in [(7.6, 6.2), (10.9, 3.6), (14.2, 4.2), (17.4, 7.0)] {
                p.line(&[(x, 14.0), (x, top)], 2.6, ink);
            }
            p.line(&[(8.0, 17.5), (3.6, 12.6)], 2.6, ink);
            p.fill(&[(6.3, 12.0), (18.7, 12.0), (18.7, 16.5), (16.2, 21.5), (9.6, 21.5), (6.3, 17.5)], ink);
            for (x, top) in [(7.6, 6.2), (10.9, 3.6), (14.2, 4.2), (17.4, 7.0)] {
                p.circle(x, top, 1.3, Some(ink), None);
                p.line(&[(x, 14.0), (x, top)], 1.2, Color32::WHITE);
            }
            p.circle(3.6, 12.6, 1.3, Some(ink), None);
            p.line(&[(8.0, 17.5), (3.6, 12.6)], 1.2, Color32::WHITE);
            p.fill(&[(7.2, 12.9), (17.8, 12.9), (17.8, 16.3), (15.6, 20.6), (10.1, 20.6), (7.2, 17.1)], Color32::WHITE);
        }
        "explore" => {
            p.globe(10.0, 10.0, 7.5);
            p.cursor(12.5, 10.5, 0.85);
        }
        "zoom_full" => {
            p.globe(12.0, 12.0, 6.0);
            for (x, y, dx, dy) in [(3.0, 3.0, 1.0, 1.0), (21.0, 3.0, -1.0, 1.0), (3.0, 21.0, 1.0, -1.0), (21.0, 21.0, -1.0, -1.0)] {
                p.line(&[(x, y + 4.0 * dy), (x, y), (x + 4.0 * dx, y)], 1.6, ink);
            }
        }
        "zoom_world" => p.globe(12.0, 12.0, 9.0),
        "tilt_more" | "tilt_less" => {
            // The ground as a plane: leaning far back (more 3D) or nearly square (flatter), and
            // a tree standing on it.
            let plane: &[(f32, f32)] = if name == "tilt_more" {
                &[(2.0, 21.0), (22.0, 21.0), (17.0, 13.0), (7.0, 13.0)]
            } else {
                &[(3.0, 22.0), (21.0, 22.0), (20.0, 11.0), (4.0, 11.0)]
            };
            p.fill(plane, p.tint(40));
            p.closed(plane, 1.3, ink);
            p.line(&[(12.0, 17.0), (12.0, 9.0)], 1.6, green);
            p.circle(12.0, 6.5, 3.5, Some(green), None);
            // Which way it tilts.
            let (y0, y1) = if name == "tilt_more" { (9.0, 3.0) } else { (3.0, 9.0) };
            p.line(&[(20.0, y0), (20.0, y1)], 1.5, accent);
            let tip = if name == "tilt_more" { [(18.0, 5.0), (20.0, 2.5), (22.0, 5.0)] } else { [(18.0, 7.0), (20.0, 9.5), (22.0, 7.0)] };
            p.line(&tip, 1.5, accent);
        }
        "turn_left" | "turn_right" => {
            // A turning arrow round the view's centre.
            p.circle(12.0, 12.0, 2.2, Some(ink), None);
            if name == "turn_left" {
                p.arc(12.0, 12.0, 8.0, -20.0, 250.0, 1.7, ink);
                p.fill(&[(19.5, 6.0), (22.5, 10.5), (16.5, 10.5)], accent);
            } else {
                p.arc(12.0, 12.0, 8.0, -70.0, 200.0, 1.7, ink);
                p.fill(&[(4.5, 6.0), (1.5, 10.5), (7.5, 10.5)], accent);
            }
        }
        "orbit" => {
            // A path round a tree, seen at a slant.
            let ring: Vec<(f32, f32)> = (0..=32)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 32.0;
                    (12.0 + 10.0 * a.cos(), 16.0 + 4.0 * a.sin())
                })
                .collect();
            p.line(&ring, 1.4, ink);
            p.line(&[(12.0, 17.0), (12.0, 10.0)], 1.6, Color32::from_rgb(0x8B, 0x5A, 0x2B));
            p.circle(12.0, 7.0, 4.0, Some(green), None);
            p.circle(21.0, 18.0, 2.2, Some(accent), None);
        }
        "zoom_in" | "zoom_out" => {
            p.magnifier(10.0, 10.0, 6.5);
            p.line(&[(7.0, 10.0), (13.0, 10.0)], 1.7, ink);
            if name == "zoom_in" {
                p.line(&[(10.0, 7.0), (10.0, 13.0)], 1.7, ink);
            }
        }
        "zoom_box" => {
            p.dashed_rect(3.0, 3.0, 13.0, 11.0, ink);
            p.magnifier(15.0, 14.0, 4.5);
        }
        "prev_extent" | "next_extent" => {
            p.circle(12.0, 12.0, 9.0, Some(p.tint(45)), Some((1.4, ink)));
            let d = if name == "prev_extent" { -1.0 } else { 1.0 };
            p.line(&[(12.0 - 4.5 * d, 12.0), (12.0 + 4.5 * d, 12.0)], 1.8, ink);
            p.line(&[(12.0 + 1.0 * d, 8.5), (12.0 + 4.5 * d, 12.0), (12.0 + 1.0 * d, 15.5)], 1.8, ink);
        }
        "bookmark" => p.bookmark(6.0, 3.0, 12.0, 18.0),
        // Export and Import Bookmarks (#351): the export arrow of Export Map and Export Layer,
        // leaving the bookmark over its corner, or turned round, coming into it. A halo of paper
        // keeps the arrow off the bookmark's outline.
        "bookmark_export" | "bookmark_import" => {
            p.bookmark(3.0, 2.0, 13.0, 18.0);
            let (shaft, head) = if name == "bookmark_export" {
                ([(14.0, 20.0), (21.5, 12.5)], [(17.0, 12.5), (21.5, 12.5), (21.5, 17.0)])
            } else {
                ([(21.5, 12.5), (14.0, 20.0)], [(14.0, 15.5), (14.0, 20.0), (18.5, 20.0)])
            };
            for (w, c) in [(3.6, p.paper()), (2.0, green)] {
                p.line(&shaft, w, c);
                p.line(&head, w, c);
            }
        }
        // New and Update Bookmark (#351): the bookmark with a green badge on its corner, as New
        // wears its plus: a plus, or an arrow turning.
        "bookmark_new" | "bookmark_update" => {
            p.bookmark(5.0, 2.0, 12.0, 18.0);
            let (cx, cy, white) = (18.0, 18.0, Color32::WHITE);
            p.circle(cx, cy, 5.0, Some(green), None);
            if name == "bookmark_new" {
                p.line(&[(cx - 2.8, cy), (cx + 2.8, cy)], 1.9, white);
                p.line(&[(cx, cy - 2.8), (cx, cy + 2.8)], 1.9, white);
            } else {
                let r = 2.9;
                p.arc(cx, cy, r, -150.0, 120.0, 1.6, white);
                // The head at the arc's end, pointing on round the circle.
                let a = 120.0f32.to_radians();
                let (ex, ey) = (cx + r * a.cos(), cy + r * a.sin());
                let (tx, ty, nx, ny) = (-a.sin(), a.cos(), a.cos(), a.sin());
                p.fill(&[(ex + tx * 2.1, ey + ty * 2.1), (ex + nx * 1.8, ey + ny * 1.8), (ex - nx * 1.8, ey - ny * 1.8)], white);
            }
        }
        "goto_xy" | "locate" => {
            p.circle(12.0, 9.0, 6.0, Some(if name == "locate" { red } else { accent }), Some((1.4, ink)));
            p.fill(&[(7.0, 11.5), (17.0, 11.5), (12.0, 21.0)], if name == "locate" { red } else { accent });
            p.line(&[(7.0, 11.5), (12.0, 21.0), (17.0, 11.5)], 1.4, ink);
            p.circle(12.0, 9.0, 2.3, Some(Color32::WHITE), None);
            if name == "goto_xy" {
                p.text(20.0, 19.5, "XY", 6.5, ink);
            }
        }
        "basemap" => {
            p.fill(&[(2.0, 6.0), (8.0, 3.5), (8.0, 18.0), (2.0, 20.5)], p.tint(80));
            p.fill(&[(8.0, 3.5), (16.0, 6.0), (16.0, 20.5), (8.0, 18.0)], p.tint(150));
            p.fill(&[(16.0, 6.0), (22.0, 3.5), (22.0, 18.0), (16.0, 20.5)], p.tint(80));
            p.closed(&[(2.0, 6.0), (8.0, 3.5), (16.0, 6.0), (22.0, 3.5), (22.0, 18.0), (16.0, 20.5), (8.0, 18.0), (2.0, 20.5)], 1.4, ink);
            p.line(&[(8.0, 3.5), (8.0, 18.0)], 1.1, ink);
            p.line(&[(16.0, 6.0), (16.0, 20.5)], 1.1, ink);
            p.line(&[(4.0, 13.0), (7.0, 11.0), (11.0, 13.5), (14.0, 10.0), (19.0, 12.0)], 1.3, green);
        }
        "add_data" => {
            p.layers(2.0, 5.0, 0.9);
            p.plus_badge(18.0, 17.5);
        }
        "web_data" => {
            p.globe(10.0, 10.0, 7.5);
            p.plus_badge(18.0, 17.5);
        }
        // Open: an amber folder, its front lifted open.
        "open" => {
            p.fill(&[(2.0, 5.0), (9.0, 5.0), (11.0, 7.5), (20.0, 7.5), (20.0, 19.0), (2.0, 19.0)], amber.gamma_multiply(0.75));
            p.closed(&[(2.0, 5.0), (9.0, 5.0), (11.0, 7.5), (20.0, 7.5), (20.0, 10.0)], 1.3, ink);
            p.fill(&[(5.0, 10.0), (23.0, 10.0), (20.0, 19.0), (2.0, 19.0)], amber);
            p.closed(&[(5.0, 10.0), (23.0, 10.0), (20.0, 19.0), (2.0, 19.0)], 1.3, ink);
        }
        // Add Folder: the folder with a plus.
        "add_folder" => {
            p.fill(&[(2.0, 6.0), (9.0, 6.0), (11.0, 8.0), (22.0, 8.0), (22.0, 19.0), (2.0, 19.0)], amber);
            p.closed(&[(2.0, 5.0), (9.0, 5.0), (11.0, 7.5), (22.0, 7.5), (22.0, 19.0), (2.0, 19.0)], 1.3, ink);
            p.line(&[(2.0, 10.0), (22.0, 10.0)], 1.0, ink);
            p.plus_badge(18.5, 17.5);
        }
        "select" => {
            p.dashed_rect(3.0, 3.0, 14.0, 12.0, accent);
            p.rect(3.0, 3.0, 14.0, 12.0, Some(p.tint(40)), None, 0.0);
            p.cursor(12.0, 9.0, 1.0);
        }
        "select_attr" => {
            p.table(2.0, 3.0, 15.0, 13.0);
            p.fill(&[(12.0, 12.0), (22.0, 12.0), (18.5, 16.5), (15.5, 16.5)], accent);
            p.rect(15.5, 16.0, 3.0, 5.0, Some(accent), None, 0.0);
            p.closed(&[(12.0, 12.0), (22.0, 12.0), (18.5, 16.5), (18.5, 21.0), (15.5, 21.0), (15.5, 16.5)], 1.2, ink);
        }
        "select_loc" => {
            p.polygon_shape(&[(2.0, 8.0), (9.0, 3.0), (15.0, 7.0), (13.0, 15.0), (4.0, 15.0)], 90);
            p.circle(16.0, 15.0, 5.5, Some(p.tint(170)), Some((1.4, ink)));
        }
        "clear_sel" => {
            p.dashed_rect(3.0, 3.0, 14.0, 12.0, ink);
            p.circle(17.5, 17.5, 5.0, Some(red), None);
            p.line(&[(15.5, 15.5), (19.5, 19.5)], 1.6, Color32::WHITE);
            p.line(&[(19.5, 15.5), (15.5, 19.5)], 1.6, Color32::WHITE);
        }
        "zoom_sel" => {
            p.rect(
                3.0,
                3.0,
                11.0,
                9.0,
                Some(Color32::from_rgb(0x00, 0xC8, 0xE0).gamma_multiply(0.35)),
                Some((1.4, Color32::from_rgb(0x00, 0xA8, 0xC0))),
                0.0,
            );
            p.magnifier(12.5, 12.5, 5.0);
        }
        "measure" => {
            p.fill(&[(2.0, 15.0), (15.0, 2.0), (22.0, 9.0), (9.0, 22.0)], amber);
            p.closed(&[(2.0, 15.0), (15.0, 2.0), (22.0, 9.0), (9.0, 22.0)], 1.3, ink);
            for i in 0..5 {
                let t = 3.5 + i as f32 * 2.6;
                let l = if i % 2 == 0 { 3.2 } else { 2.0 };
                p.line(&[(2.0 + t, 15.0 - t), (2.0 + t + l * 0.7, 15.0 - t + l * 0.7)], 1.1, ink);
            }
        }
        "measure_area" => {
            // An area outlined over a ruler: unlike Add Polygon Feature (vertex handles), it
            // reads as measuring, as Measure Line's ruler does.
            let area = [(4.0, 13.0), (6.0, 3.5), (15.0, 2.0), (20.5, 8.0), (16.0, 13.0)];
            p.fill(&area, amber.gamma_multiply(0.45));
            p.closed(&area, 1.3, ink);
            p.rect(2.0, 16.0, 20.0, 6.0, Some(amber), Some((1.1, ink)), 1.0);
            for i in 0..7 {
                let x = 4.5 + i as f32 * 2.6;
                let l = if i % 2 == 0 { 2.8 } else { 1.8 };
                p.line(&[(x, 16.0), (x, 16.0 + l)], 1.0, ink);
            }
        }
        "about" => {
            p.circle(12.0, 12.0, 9.0, Some(accent), None);
            p.circle(12.0, 7.5, 1.4, Some(Color32::WHITE), None);
            p.line(&[(12.0, 10.5), (12.0, 17.0)], 2.2, Color32::WHITE);
        }
        // Identify Features: the pointer over the information mark.
        "identify" => {
            p.circle(14.5, 9.5, 7.0, Some(accent), None);
            p.circle(14.5, 6.0, 1.2, Some(Color32::WHITE), None);
            p.line(&[(14.5, 8.5), (14.5, 13.5)], 1.9, Color32::WHITE);
            p.cursor(3.0, 10.0, 1.0);
        }
        "message_log" => {
            // A message bubble containing a log's severity dots and text lines.
            p.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 17.0), (11.0, 17.0), (6.0, 21.0), (6.0, 17.0), (3.0, 17.0)], 1.4, ink);
            for (y, color) in [(7.0, red), (10.5, amber), (14.0, accent)] {
                p.circle(6.5, y, 1.0, Some(color), None);
                p.line(&[(10.0, y), (18.0, y)], 1.3, ink);
            }
        }
        "help" => {
            p.circle(12.0, 12.0, 9.0, Some(accent), None);
            p.text(12.0, 12.3, "?", 12.0, Color32::WHITE);
        }
        "label" => {
            p.fill(&[(2.0, 7.0), (17.0, 7.0), (22.0, 12.0), (17.0, 17.0), (2.0, 17.0)], p.tint(70));
            p.closed(&[(2.0, 7.0), (17.0, 7.0), (22.0, 12.0), (17.0, 17.0), (2.0, 17.0)], 1.3, ink);
            p.text(10.0, 12.0, "Abc", 6.8, ink);
        }
        "label_off" => {
            paint(painter, r, "label", ink, accent);
            p.line(&[(3.0, 21.0), (21.0, 3.0)], 1.8, red);
        }
        "new_map" | "map" => {
            p.fill(&[(2.0, 5.0), (8.0, 3.0), (16.0, 5.0), (22.0, 3.0), (22.0, 19.0), (16.0, 21.0), (8.0, 19.0), (2.0, 21.0)], p.tint(50));
            p.closed(&[(2.0, 5.0), (8.0, 3.0), (16.0, 5.0), (22.0, 3.0), (22.0, 19.0), (16.0, 21.0), (8.0, 19.0), (2.0, 21.0)], 1.3, ink);
            p.line(&[(8.0, 3.0), (8.0, 19.0)], 1.0, ink);
            p.line(&[(16.0, 5.0), (16.0, 21.0)], 1.0, ink);
            p.polygon_shape(&[(10.0, 8.0), (14.0, 9.0), (13.0, 14.0), (9.5, 13.0)], 200);
            if name == "new_map" {
                p.plus_badge(19.0, 18.5);
            }
        }
        "new_layout" => {
            p.page(4.0, 2.0, 15.0, 20.0);
            p.rect(6.5, 5.0, 10.0, 8.0, Some(p.tint(90)), Some((1.0, ink)), 0.0);
            p.line(&[(6.5, 16.0), (16.5, 16.0)], 1.0, ink);
            p.line(&[(6.5, 18.5), (13.0, 18.5)], 1.0, ink);
            p.plus_badge(19.0, 18.5);
        }
        // A page laid out by itself: its map, title and lines, a four-point spark at its corner.
        "auto_layout" => {
            p.page(3.0, 2.0, 15.0, 20.0);
            p.rect(5.5, 7.0, 10.0, 7.5, Some(p.tint(90)), Some((1.0, ink)), 0.0);
            p.line(&[(5.5, 4.5), (12.5, 4.5)], 1.4, ink);
            p.line(&[(5.5, 17.0), (11.0, 17.0)], 1.0, ink);
            let (cx, cy) = (18.5, 17.5);
            // Two thin diamonds across each other (each convex, as `fill` takes).
            p.fill(&[(cx, cy - 5.0), (cx + 1.4, cy), (cx, cy + 5.0), (cx - 1.4, cy)], accent);
            p.fill(&[(cx - 5.0, cy), (cx, cy - 1.4), (cx + 5.0, cy), (cx, cy + 1.4)], accent);
        }
        "toolbox" => {
            p.rect(2.0, 8.0, 20.0, 13.0, Some(red), Some((1.3, ink)), 1.5);
            p.line(&[(8.0, 8.0), (8.0, 5.0), (16.0, 5.0), (16.0, 8.0)], 1.5, ink);
            p.rect(2.0, 12.0, 20.0, 2.0, Some(Color32::from_rgb(0x9C, 0x2A, 0x2A)), None, 0.0);
            p.rect(10.5, 11.0, 3.0, 4.0, Some(Color32::from_gray(230)), Some((1.0, ink)), 0.5);
        }
        // QGIS's algorithms and plugins through the bridge: two meshed gears.
        "geoprocessing" => {
            for (cx, cy, r, c) in [(8.5, 9.5, 5.5, accent), (16.0, 16.0, 4.5, green)] {
                for i in 0..8 {
                    let a = (i as f32 * 45.0).to_radians();
                    p.line(
                        &[(cx + (r - 0.5) * a.cos(), cy + (r - 0.5) * a.sin()), (cx + (r + 1.6) * a.cos(), cy + (r + 1.6) * a.sin())],
                        2.0,
                        ink,
                    );
                }
                p.circle(cx, cy, r, Some(c), Some((1.2, ink)));
                p.circle(cx, cy, r * 0.35, Some(Color32::WHITE), None);
            }
        }
        "tools" => {
            p.line(&[(4.0, 20.0), (13.0, 11.0)], 3.0, ink);
            p.circle(15.5, 8.5, 5.0, Some(accent), Some((1.3, ink)));
            p.circle(15.5, 8.5, 1.8, Some(Color32::WHITE), None);
            p.line(&[(15.0, 15.0), (20.0, 20.0)], 3.0, amber);
        }
        "modelbuilder" => {
            p.circle(5.5, 6.0, 3.5, Some(accent), Some((1.2, ink)));
            p.rect(9.5, 9.5, 6.0, 5.0, Some(amber), Some((1.2, ink)), 1.0);
            p.circle(18.5, 18.0, 3.5, Some(green), Some((1.2, ink)));
            p.line(&[(8.0, 8.0), (10.0, 10.0)], 1.3, ink);
            p.line(&[(15.0, 14.5), (16.5, 16.0)], 1.3, ink);
        }
        "python" => {
            p.rect(3.0, 4.0, 18.0, 16.0, Some(Color32::from_rgb(0x2B, 0x32, 0x3C)), Some((1.2, ink)), 2.0);
            p.line(&[(6.0, 9.0), (9.0, 12.0), (6.0, 15.0)], 1.6, Color32::from_rgb(0x8F, 0xD1, 0x8F));
            p.line(&[(11.0, 15.0), (17.0, 15.0)], 1.6, Color32::WHITE);
        }
        "assistant" => {
            // A speech bubble with a sparkle.
            p.rect(2.0, 5.0, 15.5, 11.5, Some(p.tint(40)), Some((1.4, ink)), 3.0);
            p.fill(&[(5.5, 16.0), (10.0, 16.0), (5.5, 20.5)], ink);
            for x in [6.0, 9.75, 13.5] {
                p.circle(x, 10.75, 1.1, Some(ink), None);
            }
            p.fill(&[(19.0, 1.0), (20.2, 5.3), (19.0, 9.6), (17.8, 5.3)], p.acc);
            p.fill(&[(14.7, 5.3), (19.0, 4.1), (23.3, 5.3), (19.0, 6.5)], p.acc);
        }
        "history" => {
            p.circle(12.5, 12.0, 8.5, Some(p.tint(40)), Some((1.4, ink)));
            p.line(&[(12.5, 7.0), (12.5, 12.0), (16.0, 14.0)], 1.6, ink);
            p.fill(&[(1.5, 9.5), (6.0, 9.5), (3.5, 13.5)], ink);
        }
        "crop_monitor" => {
            // An ear of rice over the bunds of a field.
            p.line(&[(2.0, 20.5), (22.0, 20.5)], 1.6, ink);
            p.line(&[(5.0, 16.5), (19.0, 16.5)], 1.4, ink);
            p.line(&[(12.0, 16.5), (12.0, 7.0), (16.5, 2.5)], 1.6, p.acc);
            for (x, y) in [(9.3, 12.0), (14.7, 12.0), (9.3, 8.0), (14.9, 7.6), (18.0, 4.0)] {
                p.circle(x, y, 1.9, Some(p.acc), None);
            }
        }
        "m3_model" | "m3_push" => {
            // A box; pushed or pulled, its top on the way up.
            let top = if name == "m3_push" { 5.0 } else { 0.0 };
            let lid = [(12.0, 4.0 + top), (21.0, 8.0 + top), (12.0, 12.5 + top), (3.0, 8.0 + top)];
            p.fill(&lid, if name == "m3_push" { p.acc } else { p.tint(70) });
            p.closed(&lid, 1.4, ink);
            p.line(&[(3.0, 8.0 + top), (3.0, 17.0), (12.0, 21.5), (21.0, 17.0), (21.0, 8.0 + top)], 1.4, ink);
            p.line(&[(12.0, 12.5 + top), (12.0, 21.5)], 1.4, ink);
            if name == "m3_push" {
                p.line(&[(12.0, 12.0), (12.0, 1.5)], 1.8, ink);
                p.line(&[(9.0, 4.5), (12.0, 1.5), (15.0, 4.5)], 1.8, ink);
            }
        }
        "m3_select" => {
            p.fill(&[(6.0, 3.0), (18.0, 13.5), (6.0, 18.5)], ink);
            p.line(&[(11.0, 13.0), (14.5, 21.0)], 2.6, ink);
        }
        "m3_line" => {
            p.line(&[(5.0, 19.0), (19.0, 5.0)], 1.8, ink);
            p.circle(5.0, 19.0, 2.4, Some(p.acc), None);
            p.circle(19.0, 5.0, 2.4, Some(p.acc), None);
        }
        "m3_rect" => {
            p.rect(4.0, 6.0, 16.0, 12.0, Some(p.tint(50)), Some((1.7, ink)), 0.0);
            p.circle(4.0, 18.0, 2.2, Some(p.acc), None);
            p.circle(20.0, 6.0, 2.2, Some(p.acc), None);
        }
        "m3_circle" => {
            p.circle(12.0, 12.0, 8.5, Some(p.tint(50)), Some((1.7, ink)));
            p.circle(12.0, 12.0, 2.0, Some(p.acc), None);
        }
        "m3_polygon" => {
            let six = [(20.5, 12.0), (16.2, 19.4), (7.8, 19.4), (3.5, 12.0), (7.8, 4.6), (16.2, 4.6)];
            p.fill(&six, p.tint(50));
            p.closed(&six, 1.7, ink);
            p.circle(12.0, 12.0, 2.0, Some(p.acc), None);
        }
        "m3_offset" => {
            p.rect(3.5, 3.5, 17.0, 17.0, None, Some((1.7, ink)), 0.0);
            p.rect(8.0, 8.0, 8.0, 8.0, Some(p.tint(50)), Some((1.7, p.acc)), 0.0);
        }
        "m3_move" => {
            p.line(&[(12.0, 3.0), (12.0, 21.0)], 1.7, ink);
            p.line(&[(3.0, 12.0), (21.0, 12.0)], 1.7, ink);
            for t in [
                [(9.0, 6.0), (12.0, 2.5), (15.0, 6.0)],
                [(9.0, 18.0), (12.0, 21.5), (15.0, 18.0)],
                [(6.0, 9.0), (2.5, 12.0), (6.0, 15.0)],
                [(18.0, 9.0), (21.5, 12.0), (18.0, 15.0)],
            ] {
                p.line(&t, 1.7, p.acc);
            }
        }
        "m3_rotate" => {
            p.arc(12.0, 12.0, 8.0, -50.0, 230.0, 1.9, ink);
            p.fill(&[(13.5, 2.5), (20.5, 5.0), (15.0, 10.0)], p.acc);
        }
        "m3_scale" => {
            p.rect(3.5, 11.0, 9.5, 9.5, Some(p.tint(50)), Some((1.7, ink)), 0.0);
            p.line(&[(13.5, 10.5), (20.0, 4.0)], 1.8, p.acc);
            p.line(&[(14.5, 4.0), (20.0, 4.0), (20.0, 9.5)], 1.8, p.acc);
        }
        "m3_tape" => {
            p.circle(9.5, 10.0, 6.5, Some(p.acc), Some((1.4, ink)));
            p.circle(9.5, 10.0, 2.2, Some(Color32::WHITE), None);
            p.line(&[(9.5, 16.5), (21.5, 16.5), (21.5, 19.5)], 1.7, ink);
            p.line(&[(13.5, 16.5), (13.5, 19.0)], 1.3, ink);
            p.line(&[(17.5, 16.5), (17.5, 19.0)], 1.3, ink);
        }
        "m3_eraser" => {
            let whole = [(9.5, 19.5), (3.5, 13.5), (13.5, 3.5), (20.5, 10.5), (11.5, 19.5)];
            p.fill(&whole, Color32::WHITE);
            p.fill(&[(8.5, 8.5), (13.5, 3.5), (20.5, 10.5), (15.5, 15.5)], Color32::from_rgb(238, 130, 150));
            p.closed(&whole, 1.5, ink);
            p.line(&[(6.0, 21.0), (20.0, 21.0)], 1.5, ink);
        }
        "m3_orbit" => {
            p.circle(12.0, 12.0, 3.2, Some(p.acc), None);
            let ring: Vec<(f32, f32)> =
                (0..=32).map(|k| k as f32 / 32.0 * std::f32::consts::TAU).map(|a| (12.0 + 9.5 * a.cos(), 12.0 + 4.0 * a.sin())).collect();
            p.line(&ring, 1.5, ink);
            let ring: Vec<(f32, f32)> = ring.iter().map(|(x, y)| (*y, *x)).collect();
            p.line(&ring, 1.5, ink);
        }
        "m3_wall" => {
            p.fill(&[(3.0, 9.0), (14.0, 5.0), (14.0, 17.0), (3.0, 21.0)], p.tint(60));
            p.closed(&[(3.0, 9.0), (14.0, 5.0), (14.0, 17.0), (3.0, 21.0)], 1.5, ink);
            p.fill(&[(14.0, 5.0), (21.0, 8.0), (21.0, 20.0), (14.0, 17.0)], p.acc);
            p.closed(&[(14.0, 5.0), (21.0, 8.0), (21.0, 20.0), (14.0, 17.0)], 1.5, ink);
        }
        "m3_building" => {
            p.fill(&[(12.0, 2.5), (22.0, 8.0), (2.0, 8.0)], p.acc);
            p.closed(&[(12.0, 2.5), (22.0, 8.0), (2.0, 8.0)], 1.3, ink);
            p.rect(3.5, 8.0, 17.0, 13.0, Some(p.tint(40)), Some((1.4, ink)), 0.0);
            p.line(&[(3.5, 14.5), (20.5, 14.5)], 1.2, ink);
            for (x, y) in [(6.0, 10.0), (11.0, 10.0), (16.0, 10.0), (6.0, 16.5), (16.0, 16.5)] {
                p.rect(x, y, 2.4, 2.6, Some(ink), None, 0.0);
            }
            p.rect(10.6, 16.5, 2.8, 4.5, Some(p.acc), None, 0.0);
        }
        "m3_sign" => {
            p.rect(2.5, 5.0, 19.0, 9.0, Some(p.acc), Some((1.4, ink)), 1.0);
            p.line(&[(6.0, 9.5), (18.0, 9.5)], 1.8, ink);
            p.line(&[(7.0, 14.0), (7.0, 21.0)], 1.5, ink);
            p.line(&[(17.0, 14.0), (17.0, 21.0)], 1.5, ink);
        }
        "m3_roof" => {
            p.fill(&[(12.0, 4.0), (22.0, 13.0), (2.0, 13.0)], p.acc);
            p.closed(&[(12.0, 4.0), (22.0, 13.0), (2.0, 13.0)], 1.5, ink);
            p.line(&[(5.0, 13.0), (5.0, 20.5), (19.0, 20.5), (19.0, 13.0)], 1.5, ink);
        }
        "m3_stairs" => {
            let up = [(3.0, 20.0), (3.0, 16.0), (8.0, 16.0), (8.0, 12.0), (13.0, 12.0), (13.0, 8.0), (18.0, 8.0), (18.0, 4.0), (21.5, 4.0)];
            p.line(&up, 1.9, ink);
            p.line(&[(3.0, 20.0), (21.5, 20.0), (21.5, 4.0)], 1.3, p.acc);
        }
        "m3_door" => {
            p.rect(3.0, 3.0, 8.0, 18.0, Some(p.tint(70)), Some((1.5, ink)), 0.0);
            p.circle(9.0, 12.5, 1.0, Some(p.acc), None);
            p.rect(13.5, 5.5, 8.0, 8.0, Some(p.tint(40)), Some((1.5, ink)), 0.0);
            p.line(&[(17.5, 5.5), (17.5, 13.5)], 1.2, ink);
            p.line(&[(13.5, 9.5), (21.5, 9.5)], 1.2, ink);
        }
        "m3_dig" => {
            p.fill(&[(5.0, 11.0), (19.0, 11.0), (16.0, 18.5), (8.0, 18.5)], p.acc);
            p.line(&[(1.5, 8.0), (4.0, 8.0), (8.0, 18.5), (16.0, 18.5), (20.0, 8.0), (22.5, 8.0)], 1.7, ink);
        }
        "m3_paint" => {
            p.fill(&[(4.0, 11.0), (12.0, 4.0), (19.0, 11.5), (11.0, 19.0)], p.tint(80));
            p.closed(&[(4.0, 11.0), (12.0, 4.0), (19.0, 11.5), (11.0, 19.0)], 1.5, ink);
            p.line(&[(12.0, 4.0), (9.0, 1.5)], 1.5, ink);
            p.fill(&[(4.5, 11.0), (18.5, 11.5), (11.0, 18.5)], p.acc);
            p.circle(21.0, 16.5, 1.7, Some(p.acc), None);
        }
        "m3_walk" => {
            p.circle(13.0, 4.0, 2.3, Some(p.acc), None);
            p.line(&[(12.5, 7.5), (11.5, 13.5), (15.0, 17.0), (15.5, 21.5)], 1.9, ink);
            p.line(&[(11.5, 13.5), (9.5, 17.5), (6.0, 21.0)], 1.9, ink);
            p.line(&[(6.5, 12.5), (9.0, 8.8), (12.5, 7.5), (15.0, 11.0), (18.5, 12.0)], 1.7, ink);
        }
        "m3_pan" => {
            // A hand held flat.
            let hand = [(7.0, 21.0), (3.0, 13.5), (4.8, 12.3), (7.5, 14.8), (7.5, 5.5), (9.5, 5.5), (9.8, 11.0)];
            p.line(&hand, 1.6, ink);
            p.line(
                &[
                    (9.8, 11.0),
                    (10.2, 3.5),
                    (12.4, 3.5),
                    (12.7, 10.5),
                    (13.4, 4.5),
                    (15.5, 4.8),
                    (15.6, 11.0),
                    (16.6, 7.0),
                    (18.5, 7.5),
                    (18.0, 15.0),
                    (16.0, 21.0),
                    (7.0, 21.0),
                ],
                1.6,
                ink,
            );
        }
        "metro_map" => {
            // Two lines meeting at an interchange, with their stops.
            p.line(&[(2.0, 7.0), (9.0, 7.0), (15.0, 13.0), (22.0, 13.0)], 2.6, ink);
            p.line(&[(2.0, 19.0), (7.5, 19.0), (18.0, 8.5), (18.0, 2.0)], 2.6, p.acc);
            for (x, y) in [(4.5, 7.0), (19.5, 13.0), (4.5, 19.0)] {
                p.circle(x, y, 2.2, Some(Color32::WHITE), None);
            }
        }
        "calendar" => {
            // A page of a calendar: its rings over a band, and a day marked in the grid below.
            p.rect(3.0, 5.0, 18.0, 16.0, Some(p.tint(30)), Some((1.4, ink)), 2.0);
            p.line(&[(3.0, 9.5), (21.0, 9.5)], 1.4, ink);
            p.line(&[(8.0, 3.0), (8.0, 7.0)], 1.6, ink);
            p.line(&[(16.0, 3.0), (16.0, 7.0)], 1.6, ink);
            for (x, y) in [(6.5, 13.0), (10.5, 13.0), (6.5, 17.0), (10.5, 17.0), (14.5, 17.0)] {
                p.rect(x - 1.0, y - 1.0, 2.0, 2.0, Some(ink), None, 0.0);
            }
            p.rect(13.0, 11.5, 4.0, 3.5, Some(p.acc), None, 0.5);
        }
        "time_slider" => {
            // A clock over a slider track with its thumb.
            p.circle(12.0, 9.0, 7.0, Some(p.tint(40)), Some((1.4, ink)));
            p.line(&[(12.0, 5.0), (12.0, 9.0), (15.0, 10.5)], 1.5, ink);
            p.line(&[(2.0, 20.0), (22.0, 20.0)], 1.6, ink);
            p.rect(14.0, 17.5, 3.5, 5.0, Some(p.acc), None, 1.0);
        }
        "time_off" => {
            p.circle(12.0, 12.0, 8.0, Some(p.tint(30)), Some((1.4, ink)));
            p.line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)], 1.5, ink);
            p.line(&[(4.0, 4.0), (20.0, 20.0)], 1.8, red);
        }
        "time_first" | "time_last" => {
            let flip = |x: f32| if name == "time_last" { 24.0 - x } else { x };
            p.line(&[(flip(6.0), 6.0), (flip(6.0), 18.0)], 2.0, ink);
            p.fill(&[(flip(18.0), 6.0), (flip(8.0), 12.0), (flip(18.0), 18.0)], ink);
        }
        "time_prev" => p.fill(&[(17.0, 6.0), (7.0, 12.0), (17.0, 18.0)], ink),
        "time_next" => p.fill(&[(7.0, 6.0), (17.0, 12.0), (7.0, 18.0)], ink),
        "time_pause" => {
            p.rect(6.5, 5.0, 4.0, 14.0, Some(ink), None, 1.0);
            p.rect(13.5, 5.0, 4.0, 14.0, Some(ink), None, 1.0);
        }
        "environments" | "settings" => {
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                p.line(&[(12.0 + 6.5 * a.cos(), 12.0 + 6.5 * a.sin()), (12.0 + 9.5 * a.cos(), 12.0 + 9.5 * a.sin())], 2.8, ink);
            }
            p.circle(12.0, 12.0, 7.0, Some(p.tint(110)), Some((1.4, ink)));
            p.circle(12.0, 12.0, 2.6, Some(Color32::WHITE), Some((1.2, ink)));
        }
        "buffer" => {
            p.circle(12.0, 12.0, 9.5, Some(p.tint(40)), Some((1.0, ink)));
            p.circle(12.0, 12.0, 6.0, Some(p.tint(90)), Some((1.0, ink)));
            p.circle(12.0, 12.0, 2.2, Some(ink), None);
        }
        "clip" => {
            p.polygon_shape(&[(2.0, 4.0), (16.0, 3.0), (20.0, 14.0), (9.0, 20.0)], 60);
            p.dashed_rect(8.0, 8.0, 13.0, 13.0, red);
            p.rect(8.0, 8.0, 13.0, 13.0, Some(p.tint(110)), None, 0.0);
        }
        "erase" => {
            p.polygon_shape(&[(2.0, 4.0), (16.0, 3.0), (20.0, 14.0), (9.0, 20.0)], 110);
            p.circle(16.0, 16.0, 6.0, Some(Color32::WHITE), Some((1.3, red)));
        }
        "intersect" => {
            // Two overlapping polygons, only their shared part filled.
            p.rect(9.0, 9.0, 6.0, 6.0, Some(accent), None, 0.0);
            p.rect(3.0, 3.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
        }
        "identity" => {
            // Intersect's two squares, with all of the input's square kept: the overlap marked, the
            // rest of the input lighter.
            p.rect(3.0, 3.0, 12.0, 12.0, Some(p.tint(60)), None, 0.0);
            p.rect(9.0, 9.0, 6.0, 6.0, Some(accent), None, 0.0);
            p.rect(3.0, 3.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
        }
        "union" => {
            // Both squares kept, their shared part marked.
            p.rect(3.0, 3.0, 12.0, 12.0, Some(p.tint(60)), None, 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, Some(p.tint(60)), None, 0.0);
            p.rect(9.0, 9.0, 6.0, 6.0, Some(accent), None, 0.0);
            p.rect(3.0, 3.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
        }
        "symDiff" => {
            // Both squares kept but their shared part, left empty.
            p.rect(3.0, 3.0, 12.0, 12.0, Some(accent), None, 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, Some(accent), None, 0.0);
            p.rect(9.0, 9.0, 6.0, 6.0, Some(p.paper()), None, 0.0);
            p.rect(3.0, 3.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, None, Some((1.3, ink)), 0.0);
        }
        "updatePolygons" => {
            // The input's square, the update's square laid over it whole.
            p.rect(3.0, 3.0, 12.0, 12.0, Some(p.tint(60)), Some((1.3, ink)), 0.0);
            p.rect(9.0, 9.0, 12.0, 12.0, Some(accent), Some((1.3, ink)), 0.0);
        }
        "split" => {
            // One shape cut in two along a line, its halves apart.
            p.polygon_shape(&[(2.0, 5.0), (10.5, 3.0), (10.5, 20.0), (4.0, 18.0)], 110);
            p.polygon_shape(&[(13.5, 3.0), (22.0, 6.0), (20.0, 19.0), (13.5, 20.0)], 60);
            p.line(&[(12.0, 1.0), (12.0, 23.0)], 1.3, red);
        }
        "near" => {
            // A point, and the shortest line from it to a polygon.
            p.polygon_shape(&[(12.0, 3.0), (21.0, 4.0), (20.0, 12.0), (13.0, 11.0)], 60);
            p.line(&[(6.0, 18.0), (13.0, 11.0)], 1.2, ink);
            p.circle(13.0, 11.0, 1.6, Some(ink), None);
            p.circle(6.0, 18.0, 2.8, Some(red), Some((1.0, Color32::WHITE)));
        }
        "dissolve" => {
            p.polygon_shape(&[(2.0, 6.0), (12.0, 3.0), (22.0, 6.0), (20.0, 19.0), (4.0, 19.0)], 110);
            p.line(&[(12.0, 3.5), (12.0, 18.5)], 1.0, ink.gamma_multiply(0.35));
            p.line(&[(3.0, 12.0), (21.0, 12.0)], 1.0, ink.gamma_multiply(0.35));
        }
        "hull" => {
            p.polygon_shape(&[(3.0, 14.0), (8.0, 3.0), (19.0, 5.0), (22.0, 16.0), (12.0, 21.0)], 50);
            for (x, y) in [(7.0, 9.0), (12.0, 7.0), (16.0, 12.0), (10.0, 15.0), (18.0, 8.0)] {
                p.circle(x, y, 1.7, Some(accent), None);
            }
        }
        "centroid" => {
            p.polygon_shape(&[(3.0, 8.0), (11.0, 3.0), (21.0, 7.0), (19.0, 19.0), (6.0, 20.0)], 60);
            p.circle(12.0, 12.0, 2.8, Some(red), Some((1.0, Color32::WHITE)));
        }
        "simplify" => {
            p.line(
                &[
                    (2.0, 16.0),
                    (4.0, 10.0),
                    (6.0, 13.0),
                    (8.0, 6.0),
                    (10.0, 11.0),
                    (12.0, 8.0),
                    (14.0, 14.0),
                    (16.0, 9.0),
                    (18.0, 12.0),
                    (22.0, 5.0),
                ],
                1.0,
                ink.gamma_multiply(0.4),
            );
            p.line(&[(2.0, 16.0), (8.0, 6.0), (14.0, 14.0), (22.0, 5.0)], 2.0, accent);
        }
        "stats" | "chart" => {
            p.line(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)], 1.4, ink);
            for (i, h) in [8.0, 13.0, 6.0, 16.0].iter().enumerate() {
                let x = 5.5 + i as f32 * 4.0;
                p.rect(x, 20.0 - h, 3.0, *h, Some(if i == 3 { accent } else { p.tint(120) }), None, 0.5);
            }
        }
        "point_cloud" => {
            // A cloud of dots over the ground, a building's corner picked out in the accent.
            p.line(&[(2.0, 20.0), (22.0, 20.0)], 1.2, ink);
            for (x, y) in [
                (4.0, 17.0),
                (7.0, 18.0),
                (10.0, 17.5),
                (13.0, 18.0),
                (17.0, 17.5),
                (20.0, 18.0),
                (5.0, 14.0),
                (8.0, 12.5),
                (6.0, 9.0),
                (9.0, 7.0),
                (11.0, 10.0),
            ] {
                p.circle(x, y, 1.1, Some(p.tint(150)), None);
            }
            for (x, y) in [(15.0, 5.0), (18.0, 5.0), (21.0, 5.0), (15.0, 9.0), (15.0, 13.0), (21.0, 9.0), (21.0, 13.0)] {
                p.circle(x, y, 1.2, Some(accent), None);
            }
        }
        "chart_gallery" => {
            // A pie with a slice pulled out, beside small bars: the gallery's many kinds.
            p.circle(8.5, 9.0, 6.5, Some(p.tint(120)), Some((1.2, ink)));
            let (cx, cy, r) = (9.8f32, 7.7f32, 6.5f32);
            let mut wedge = vec![(cx, cy)];
            for k in 0..=8 {
                let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::FRAC_PI_2 / 8.0;
                wedge.push((cx + r * a.cos(), cy + r * a.sin()));
            }
            p.fill(&wedge, accent);
            p.line(&[(3.0, 21.0), (21.0, 21.0)], 1.3, ink);
            for (i, h) in [5.0, 9.0, 7.0].iter().enumerate() {
                p.rect(12.0 + i as f32 * 3.2, 20.0 - h, 2.4, *h, Some(if i == 1 { accent } else { ink }), None, 0.4);
            }
        }
        "count" => {
            p.polygon_shape(&[(3.0, 6.0), (14.0, 3.0), (20.0, 12.0), (11.0, 20.0), (3.0, 16.0)], 50);
            for (x, y) in [(7.0, 8.0), (11.0, 12.0), (8.0, 15.0), (14.0, 8.0)] {
                p.circle(x, y, 1.6, Some(ink), None);
            }
            p.circle(19.0, 19.0, 4.5, Some(accent), None);
            p.text(19.0, 19.2, "4", 6.5, Color32::WHITE);
        }
        "calc_geom" => {
            p.polygon_shape(&[(3.0, 4.0), (16.0, 3.0), (17.0, 15.0), (4.0, 16.0)], 60);
            p.rect(11.0, 13.0, 11.0, 8.0, Some(Color32::from_gray(250)), Some((1.2, ink)), 1.0);
            p.text(16.5, 17.2, "km²", 4.6, ink);
        }
        "table" => p.table(2.0, 4.0, 20.0, 16.0),
        "field" => {
            p.table(2.0, 4.0, 15.0, 16.0);
            p.plus_badge(19.0, 18.5);
        }
        "calculate" => {
            p.rect(4.0, 2.0, 16.0, 20.0, Some(p.tint(60)), Some((1.3, ink)), 2.0);
            p.rect(6.5, 4.5, 11.0, 5.0, Some(Color32::WHITE), Some((1.0, ink)), 0.5);
            for (i, j) in [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)] {
                p.rect(6.5 + i as f32 * 4.0, 12.0 + j as f32 * 4.5, 3.0, 3.0, Some(ink), None, 0.5);
            }
        }
        "add_group" => {
            // A folder with a plus, as QGIS's Add Group.
            let folder = [(2.0, 6.0), (9.0, 6.0), (11.0, 8.5), (20.0, 8.5), (20.0, 19.0), (2.0, 19.0)];
            p.fill(&folder, p.tint(110));
            p.closed(&folder, 1.3, ink);
            p.plus_badge(19.0, 18.5);
        }
        "expand_all" | "collapse_all" => {
            p.rect(4.0, 4.0, 16.0, 16.0, Some(Color32::WHITE), Some((1.3, ink)), 2.0);
            p.line(&[(8.0, 12.0), (16.0, 12.0)], 1.7, ink);
            if name == "expand_all" {
                p.line(&[(12.0, 8.0), (12.0, 16.0)], 1.7, ink);
            }
        }
        "remove_layer" => {
            p.layers(1.0, 2.0, 0.8);
            p.line(&[(14.0, 14.0), (21.0, 21.0)], 2.3, red);
            p.line(&[(21.0, 14.0), (14.0, 21.0)], 2.3, red);
        }
        "def_query" | "filter" => {
            p.fill(&[(3.0, 4.0), (21.0, 4.0), (14.0, 12.0), (10.0, 12.0)], accent);
            p.rect(10.0, 11.5, 4.0, 8.5, Some(accent), None, 0.0);
            p.closed(&[(3.0, 4.0), (21.0, 4.0), (14.0, 12.0), (14.0, 20.0), (10.0, 20.0), (10.0, 12.0)], 1.3, ink);
        }
        "export_map" | "export" => {
            p.rect(2.0, 4.0, 16.0, 14.0, Some(p.tint(60)), Some((1.3, ink)), 1.0);
            p.polygon_shape(&[(4.0, 15.0), (8.0, 9.0), (11.0, 13.0), (13.0, 11.0), (16.0, 15.0)], 160);
            p.line(&[(15.0, 20.0), (22.0, 13.0)], 1.8, green);
            p.line(&[(17.5, 13.0), (22.0, 13.0), (22.0, 17.5)], 1.8, green);
        }
        "export_layer" => {
            p.layers(1.0, 4.0, 0.85);
            p.line(&[(14.0, 20.0), (21.5, 12.5)], 1.8, green);
            p.line(&[(17.0, 12.5), (21.5, 12.5), (21.5, 17.0)], 1.8, green);
        }
        // Share: three linked nodes.
        "share" => {
            p.line(&[(17.0, 5.5), (7.0, 12.0), (17.0, 18.5)], 1.6, ink);
            for (x, y) in [(17.0, 5.5), (7.0, 12.0), (17.0, 18.5)] {
                p.circle(x, y, 3.3, Some(accent), Some((1.2, ink)));
            }
        }
        "web_map" => {
            p.circle(8.0, 13.0, 5.0, Some(p.tint(120)), None);
            p.circle(14.0, 9.5, 6.5, Some(p.tint(120)), None);
            p.circle(18.0, 14.0, 4.5, Some(p.tint(120)), None);
            p.rect(5.0, 13.0, 16.0, 5.5, Some(p.tint(120)), None, 2.0);
            p.arc(14.0, 9.5, 6.5, 190.0, 340.0, 1.3, ink);
            p.line(&[(4.5, 18.5), (20.5, 18.5)], 1.3, ink);
        }
        "print" => {
            p.rect(6.0, 2.5, 12.0, 6.0, Some(Color32::WHITE), Some((1.2, ink)), 0.5);
            p.rect(2.0, 8.0, 20.0, 9.0, Some(p.tint(110)), Some((1.3, ink)), 2.0);
            p.rect(6.0, 14.0, 12.0, 7.5, Some(Color32::WHITE), Some((1.2, ink)), 0.5);
        }
        "package" => {
            p.fill(&[(3.0, 7.0), (12.0, 3.0), (21.0, 7.0), (12.0, 11.0)], p.tint(150));
            p.fill(&[(3.0, 7.0), (12.0, 11.0), (12.0, 21.0), (3.0, 17.0)], amber);
            p.fill(&[(12.0, 11.0), (21.0, 7.0), (21.0, 17.0), (12.0, 21.0)], Color32::from_rgb(0xC9, 0x86, 0x10));
            p.closed(&[(3.0, 7.0), (12.0, 3.0), (21.0, 7.0), (21.0, 17.0), (12.0, 21.0), (3.0, 17.0)], 1.3, ink);
            p.line(&[(3.0, 7.0), (12.0, 11.0), (21.0, 7.0)], 1.1, ink);
            p.line(&[(12.0, 11.0), (12.0, 21.0)], 1.1, ink);
        }
        "contents" => {
            for (i, c) in [accent, green, amber].iter().enumerate() {
                let y = 4.0 + i as f32 * 6.0;
                p.rect(3.0, y, 4.0, 4.0, Some(*c), Some((1.0, ink)), 0.5);
                p.line(&[(9.5, y + 2.0), (21.0, y + 2.0)], 1.5, ink);
            }
        }
        "catalog" => {
            p.rect(3.0, 3.0, 7.5, 7.5, Some(p.tint(150)), Some((1.2, ink)), 1.0);
            p.rect(13.5, 3.0, 7.5, 7.5, Some(amber), Some((1.2, ink)), 1.0);
            p.rect(3.0, 13.5, 7.5, 7.5, Some(green), Some((1.2, ink)), 1.0);
            p.rect(13.5, 13.5, 7.5, 7.5, Some(red), Some((1.2, ink)), 1.0);
        }
        "symbology" => {
            p.circle(12.0, 12.0, 9.5, Some(Color32::from_gray(245)), Some((1.3, ink)));
            for (x, y, c) in [(8.0, 8.0, red), (13.0, 6.5, amber), (17.0, 10.0, green), (16.0, 15.5, accent)] {
                p.circle(x, y, 2.2, Some(c), None);
            }
            p.circle(9.0, 15.0, 2.6, Some(Color32::WHITE), Some((1.0, ink)));
        }
        "transparency" => {
            for i in 0..4 {
                for j in 0..4 {
                    if (i + j) % 2 == 0 {
                        p.rect(3.0 + i as f32 * 4.5, 3.0 + j as f32 * 4.5, 4.5, 4.5, Some(ink.gamma_multiply(0.35)), None, 0.0);
                    }
                }
            }
            p.rect(3.0, 3.0, 18.0, 18.0, Some(p.tint(110)), Some((1.3, ink)), 1.0);
        }
        "scale_range" => {
            p.globe(12.0, 9.0, 5.5);
            p.line(&[(3.0, 19.0), (21.0, 19.0)], 1.6, ink);
            p.rect(8.0, 17.0, 3.0, 4.0, Some(accent), None, 0.5);
            p.rect(14.0, 17.0, 3.0, 4.0, Some(accent), None, 0.5);
        }
        "save" => {
            p.rect(3.0, 3.0, 18.0, 18.0, Some(accent), Some((1.3, ink)), 2.0);
            p.rect(7.0, 3.0, 10.0, 6.0, Some(Color32::WHITE), None, 0.0);
            p.rect(6.0, 13.0, 12.0, 8.0, Some(Color32::WHITE), None, 0.5);
        }
        "save_as" => {
            paint(painter, Rect::from_min_size(r.min, r.size() * 0.85), "save", ink, accent);
            p.line(&[(13.0, 21.0), (21.0, 13.0)], 2.2, amber);
        }
        "new" => {
            p.page(5.0, 2.0, 14.0, 20.0);
            p.plus_badge(18.0, 18.0);
        }
        "undo" | "redo" => {
            let d = if name == "undo" { 1.0 } else { -1.0 };
            let cx = 12.0;
            let pts: Vec<(f32, f32)> = (0..=16)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 16.0f32).to_radians();
                    (cx + d * 6.5 * a.cos(), 13.0 + 6.0 * a.sin())
                })
                .collect();
            p.line(&pts, 1.8, ink);
            p.line(&[(cx, 19.0), (cx - d * 6.0, 19.0)], 1.8, ink);
            p.fill(&[(cx - d * 1.0, 3.5), (cx - d * 1.0, 10.5), (cx - d * 5.5, 7.0)], ink);
        }
        "delete" => {
            p.rect(5.0, 6.0, 14.0, 16.0, Some(p.tint(50)), Some((1.3, ink)), 1.5);
            p.line(&[(3.0, 6.0), (21.0, 6.0)], 1.6, ink);
            p.line(&[(9.0, 6.0), (9.0, 3.0), (15.0, 3.0), (15.0, 6.0)], 1.3, ink);
            for x in [9.5, 12.0, 14.5] {
                p.line(&[(x, 9.5), (x, 18.5)], 1.1, ink);
            }
        }
        "create" | "edit" => {
            p.fill(&[(4.0, 16.5), (15.5, 5.0), (19.0, 8.5), (7.5, 20.0)], amber);
            p.fill(&[(15.5, 5.0), (17.5, 3.0), (21.0, 6.5), (19.0, 8.5)], red);
            p.closed(&[(4.0, 16.5), (17.5, 3.0), (21.0, 6.5), (7.5, 20.0), (3.0, 21.0)], 1.3, ink);
            if name == "create" {
                p.plus_badge(6.0, 6.0);
            }
        }
        "point_tool" => {
            p.circle(12.0, 12.0, 4.5, Some(accent), Some((1.5, Color32::WHITE)));
            p.circle(12.0, 12.0, 6.0, None, Some((1.0, ink)));
        }
        "line_tool" => {
            p.line(&[(3.0, 18.0), (9.0, 8.0), (15.0, 15.0), (21.0, 5.0)], 2.2, accent);
            for (x, y) in [(3.0, 18.0), (9.0, 8.0), (15.0, 15.0), (21.0, 5.0)] {
                p.rect(x - 1.6, y - 1.6, 3.2, 3.2, Some(Color32::WHITE), Some((1.0, ink)), 0.0);
            }
        }
        "polygon_tool" => {
            p.polygon_shape(&[(3.0, 17.0), (6.0, 5.0), (18.0, 3.0), (21.0, 15.0), (12.0, 21.0)], 120);
            for (x, y) in [(3.0, 17.0), (6.0, 5.0), (18.0, 3.0), (21.0, 15.0), (12.0, 21.0)] {
                p.rect(x - 1.6, y - 1.6, 3.2, 3.2, Some(Color32::WHITE), Some((1.0, ink)), 0.0);
            }
        }
        "vertices" => {
            // A shape with one vertex dragged out of place.
            p.line(&[(3.0, 19.0), (6.0, 6.0), (12.0, 11.0)], 1.4, ink);
            p.line(&[(12.0, 11.0), (21.0, 19.0), (3.0, 19.0)], 1.4, ink);
            p.line(&[(12.0, 11.0), (17.0, 3.0)], 1.0, accent);
            for (x, y) in [(3.0, 19.0), (6.0, 6.0), (21.0, 19.0), (12.0, 11.0)] {
                p.rect(x - 1.6, y - 1.6, 3.2, 3.2, Some(Color32::WHITE), Some((1.0, ink)), 0.0);
            }
            p.rect(15.0, 1.0, 4.0, 4.0, Some(accent), Some((1.0, Color32::WHITE)), 0.0);
        }
        "dark" => {
            p.circle(12.0, 12.0, 8.0, Some(Color32::from_rgb(0x3B, 0x44, 0x60)), None);
            p.circle(15.5, 9.0, 6.5, Some(if ink.r() > 128 { Color32::from_rgb(0x24, 0x29, 0x31) } else { Color32::WHITE }), None);
        }
        "graticule" => {
            p.circle(12.0, 12.0, 9.0, Some(p.tint(40)), Some((1.3, ink)));
            for y in [7.0, 12.0, 17.0] {
                p.line(&[(4.0, y), (20.0, y)], 0.9, ink);
            }
            for x in [7.0, 12.0, 17.0] {
                p.line(&[(x, 3.5), (x, 20.5)], 0.9, ink);
            }
        }
        "search" => p.magnifier(10.0, 10.0, 6.0),
        "command" => {
            p.rect(2.0, 5.0, 20.0, 14.0, Some(p.tint(40)), Some((1.3, ink)), 3.0);
            p.magnifier(9.0, 11.0, 3.3);
            p.line(&[(15.0, 12.0), (19.0, 12.0)], 1.4, ink);
        }
        "pane" => {
            p.rect(2.0, 4.0, 20.0, 16.0, None, Some((1.3, ink)), 1.5);
            p.rect(2.0, 4.0, 7.0, 16.0, Some(p.tint(110)), Some((1.3, ink)), 1.5);
        }
        "pane_right" => {
            p.rect(2.0, 4.0, 20.0, 16.0, None, Some((1.3, ink)), 1.5);
            p.rect(15.0, 4.0, 7.0, 16.0, Some(p.tint(110)), Some((1.3, ink)), 1.5);
        }
        "unique" => {
            for (i, c) in [accent, amber, green, red].iter().enumerate() {
                let (x, y) = (3.0 + (i % 2) as f32 * 10.0, 3.0 + (i / 2) as f32 * 10.0);
                p.rect(x, y, 8.0, 8.0, Some(*c), Some((1.0, ink)), 1.5);
            }
        }
        "graduated" => {
            for i in 0..5 {
                p.rect(2.5 + i as f32 * 4.0, 5.0, 3.6, 14.0, Some(teal.gamma_multiply(0.2 + i as f32 * 0.2)), None, 0.5);
            }
            p.rect(2.5, 5.0, 19.6, 14.0, None, Some((1.2, ink)), 0.5);
        }
        "proportional" => {
            for (x, y, rr) in [(5.0, 18.0, 2.5), (11.0, 15.0, 4.0), (17.5, 10.5, 5.5)] {
                p.circle(x, y, rr, Some(accent.gamma_multiply(0.7)), Some((1.0, ink)));
            }
        }
        "single" => {
            p.rect(4.0, 4.0, 16.0, 16.0, Some(accent), Some((1.3, ink)), 2.0);
        }
        "eye" => {
            p.arc(12.0, 18.0, 10.0, 210.0, 330.0, 1.5, ink);
            p.arc(12.0, 6.0, 10.0, 30.0, 150.0, 1.5, ink);
            p.circle(12.0, 12.0, 3.0, Some(accent), None);
        }
        "close" => {
            p.line(&[(6.0, 6.0), (18.0, 18.0)], 1.8, ink);
            p.line(&[(18.0, 6.0), (6.0, 18.0)], 1.8, ink);
        }
        "dropdown" => p.fill(&[(7.0, 9.5), (17.0, 9.5), (12.0, 15.0)], ink),
        "chevron_right" => p.line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)], 1.8, ink),
        "chevron_left" => p.line(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)], 1.8, ink),
        "chevron_down" => p.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)], 1.8, ink),
        "globe_lang" => {
            p.globe(9.5, 9.5, 7.0);
            p.rect(11.5, 11.5, 11.0, 11.0, Some(accent), None, 2.5);
            p.text(17.0, 17.2, "A", 7.5, Color32::WHITE);
        }
        "back" => {
            p.line(&[(20.0, 12.0), (4.5, 12.0)], 2.0, ink);
            p.line(&[(10.5, 6.0), (4.5, 12.0), (10.5, 18.0)], 2.0, ink);
        }
        "run" => p.fill(&[(7.0, 4.0), (20.0, 12.0), (7.0, 20.0)], green),
        "update" => {
            // A circular arrow around a downward arrow: fetch the newer version.
            p.arc(12.0, 12.0, 8.0, 40.0, 320.0, 1.7, ink);
            p.line(&[(15.6, 5.2), (18.4, 6.9), (18.0, 3.7)], 1.7, ink);
            p.line(&[(12.0, 8.0), (12.0, 15.0)], 1.8, p.acc);
            p.line(&[(9.2, 12.4), (12.0, 15.2), (14.8, 12.4)], 1.8, p.acc);
        }
        // A folder: its tab, tinted inside.
        "folder" => {
            p.fill(&[(2.5, 7.0), (21.5, 7.0), (21.5, 19.0), (2.5, 19.0)], p.tint(70));
            p.closed(&[(2.5, 5.0), (9.0, 5.0), (11.0, 7.0), (21.5, 7.0), (21.5, 19.0), (2.5, 19.0)], 1.4, ink);
            p.line(&[(2.5, 9.5), (21.5, 9.5)], 1.1, ink);
        }
        // Favorites: a star.
        "favorites" => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = (-90.0 + 36.0 * i as f32).to_radians();
                    let r = if i % 2 == 0 { 9.5 } else { 4.0 };
                    (12.0 + r * a.cos(), 12.5 + r * a.sin())
                })
                .collect();
            for i in 0..10 {
                let (a, b) = (pts[i], pts[(i + 1) % 10]);
                p.fill(&[(12.0, 12.5), a, b], Color32::from_rgb(242, 184, 36));
            }
            p.closed(&pts, 1.2, ink);
        }
        // Home: a house.
        "home" => {
            p.fill(&[(5.5, 11.0), (18.5, 11.0), (18.5, 20.0), (5.5, 20.0)], p.tint(60));
            p.closed(&[(5.5, 11.0), (5.5, 20.0), (18.5, 20.0), (18.5, 11.0)], 1.4, ink);
            p.line(&[(3.0, 12.5), (12.0, 4.0), (21.0, 12.5)], 1.6, ink);
            p.rect(10.0, 14.0, 4.0, 6.0, Some(ink), None, 0.5);
        }
        // The project's folder: a folder with the KHGIS dot.
        "project_home" => {
            p.fill(&[(2.5, 7.0), (21.5, 7.0), (21.5, 19.0), (2.5, 19.0)], p.tint(70));
            p.closed(&[(2.5, 5.0), (9.0, 5.0), (11.0, 7.0), (21.5, 7.0), (21.5, 19.0), (2.5, 19.0)], 1.4, ink);
            p.circle(12.0, 13.5, 3.2, Some(accent), Some((1.0, ink)));
        }
        // A disk drive.
        "drive" => {
            p.rect(2.5, 8.0, 19.0, 9.0, Some(p.tint(50)), Some((1.4, ink)), 2.0);
            p.circle(17.5, 12.5, 1.3, Some(accent), None);
            p.line(&[(5.5, 12.5), (12.0, 12.5)], 1.4, ink);
        }
        // XYZ tiles: a 2×2 grid of map tiles.
        "xyz" => {
            p.rect(3.0, 3.0, 8.5, 8.5, Some(p.tint(90)), Some((1.2, ink)), 0.5);
            p.rect(12.5, 3.0, 8.5, 8.5, Some(p.tint(40)), Some((1.2, ink)), 0.5);
            p.rect(3.0, 12.5, 8.5, 8.5, Some(p.tint(40)), Some((1.2, ink)), 0.5);
            p.rect(12.5, 12.5, 8.5, 8.5, Some(p.tint(90)), Some((1.2, ink)), 0.5);
            p.text(12.0, 12.0, "XYZ", 6.0, ink);
        }
        // A database: a cylinder.
        "database" => {
            // Flat ellipses (a cylinder seen from a little above): `a0`..`a1` degrees of one.
            let ell = |cy: f32, a0: f32, a1: f32| -> Vec<(f32, f32)> {
                (0..=20)
                    .map(|i| (a0 + (a1 - a0) * i as f32 / 20.0).to_radians())
                    .map(|a| (12.0 + 7.5 * a.cos(), cy + 2.6 * a.sin()))
                    .collect()
            };
            p.rect(4.5, 5.5, 15.0, 13.0, Some(p.tint(70)), None, 0.0);
            p.fill(&ell(18.5, 0.0, 180.0), p.tint(70));
            p.fill(&ell(5.5, 0.0, 360.0), p.tint(140));
            p.closed(&ell(5.5, 0.0, 360.0), 1.3, ink);
            p.line(&[(4.5, 5.5), (4.5, 18.5)], 1.3, ink);
            p.line(&[(19.5, 5.5), (19.5, 18.5)], 1.3, ink);
            p.line(&ell(18.5, 0.0, 180.0), 1.3, ink);
            p.line(&ell(12.0, 0.0, 180.0), 1.0, ink);
        }
        // Delimited text: a sheet with comma-separated columns.
        "delimited" => {
            p.page(4.0, 2.5, 16.0, 19.0);
            for y in [8.0, 12.0, 16.0] {
                p.line(&[(6.5, y), (10.0, y)], 1.3, ink);
                p.text(11.5, y + 0.6, ",", 6.0, accent);
                p.line(&[(13.0, y), (17.5, y)], 1.3, ink);
            }
        }
        // The layout's tools and items.
        "zoom_actual" => {
            p.magnifier(10.0, 10.0, 6.5);
            p.text(10.0, 10.3, "1:1", 5.0, ink);
        }
        "zoom_layer" => {
            p.layers(2.0, 4.0, 0.8);
            p.magnifier(15.0, 14.5, 4.5);
        }
        "move_content" => {
            p.rect(2.5, 2.5, 19.0, 19.0, Some(p.tint(40)), Some((1.2, ink)), 1.0);
            for (a, b, c) in [
                ((12.0, 5.0), (10.0, 7.5), (14.0, 7.5)),
                ((12.0, 19.0), (10.0, 16.5), (14.0, 16.5)),
                ((5.0, 12.0), (7.5, 10.0), (7.5, 14.0)),
                ((19.0, 12.0), (16.5, 10.0), (16.5, 14.0)),
            ] {
                p.fill(&[a, b, c], ink);
            }
            p.line(&[(12.0, 6.5), (12.0, 17.5)], 1.4, ink);
            p.line(&[(6.5, 12.0), (17.5, 12.0)], 1.4, ink);
        }
        "label_item" => {
            p.dashed_rect(2.5, 5.0, 19.0, 14.0, ink);
            p.text(12.0, 12.3, "Aa", 10.0, accent);
        }
        "attribute_table" => p.table(2.5, 4.0, 19.0, 16.0),
        "save_layout" => {
            p.page(3.0, 2.0, 14.0, 18.0);
            p.rect(5.0, 5.0, 8.0, 6.0, Some(p.tint(110)), Some((0.9, ink)), 0.0);
            p.rect(12.5, 13.0, 9.5, 9.0, Some(accent), Some((1.1, ink)), 1.0);
            p.rect(14.5, 13.0, 5.5, 3.0, Some(Color32::WHITE), None, 0.0);
        }
        "export_image" => {
            p.rect(2.5, 4.0, 15.0, 13.0, Some(p.paper()), Some((1.3, ink)), 1.0);
            p.circle(7.0, 8.5, 1.8, Some(amber), None);
            p.fill(&[(4.0, 15.5), (9.0, 10.5), (12.0, 13.5), (14.0, 11.5), (16.5, 15.5)], green);
            p.line(&[(14.0, 21.0), (21.5, 13.5)], 1.8, green);
            p.line(&[(17.0, 13.5), (21.5, 13.5), (21.5, 18.0)], 1.8, green);
        }
        "export_pdf" => {
            p.page(4.0, 2.0, 15.0, 20.0);
            p.rect(2.0, 11.0, 14.0, 7.0, Some(red), None, 1.0);
            p.text(9.0, 14.6, "PDF", 5.2, Color32::WHITE);
        }
        "raise" | "lower" => {
            p.rect(3.0, 3.0, 11.0, 11.0, Some(p.tint(if name == "raise" { 60 } else { 150 })), Some((1.2, ink)), 1.0);
            p.rect(10.0, 10.0, 11.0, 11.0, Some(p.tint(if name == "raise" { 150 } else { 60 })), Some((1.2, ink)), 1.0);
            let (y0, y1) = if name == "raise" { (21.0, 15.0) } else { (15.0, 21.0) };
            p.line(&[(4.5, y0), (4.5, y1)], 1.6, green);
            p.line(&[(2.5, (y1 + 2.0 * (y0 - y1).signum())), (4.5, y1), (6.5, (y1 + 2.0 * (y0 - y1).signum()))], 1.6, green);
        }
        "bring_front" | "send_back" => {
            let front = name == "bring_front";
            p.rect(2.5, 2.5, 9.0, 9.0, Some(p.tint(50)), Some((1.1, ink)), 1.0);
            p.rect(12.5, 12.5, 9.0, 9.0, Some(p.tint(50)), Some((1.1, ink)), 1.0);
            p.rect(7.0, 7.0, 10.0, 10.0, Some(if front { accent } else { p.tint(25) }), Some((1.3, ink)), 1.0);
        }
        "duplicate" => {
            p.rect(2.5, 2.5, 12.0, 12.0, Some(p.tint(50)), Some((1.2, ink)), 1.0);
            p.rect(8.5, 8.5, 12.0, 12.0, Some(p.paper()), Some((1.3, ink)), 1.0);
            p.plus_badge(14.5, 14.5);
        }
        "unlock" => {
            p.rect(5.0, 11.0, 14.0, 10.0, Some(p.tint(30)), Some((1.4, ink)), 1.5);
            p.arc(16.5, 8.0, 4.5, 180.0, 360.0, 1.8, ink);
            p.line(&[(12.0, 8.0), (12.0, 11.0)], 1.8, ink);
        }
        "page_setup" => {
            p.page(4.0, 2.0, 13.0, 17.0);
            p.line(&[(4.0, 21.5), (17.0, 21.5)], 1.1, accent);
            p.line(&[(20.0, 2.0), (20.0, 19.0)], 1.1, accent);
            p.line(&[(4.0, 20.5), (4.0, 22.5)], 1.1, accent);
            p.line(&[(17.0, 20.5), (17.0, 22.5)], 1.1, accent);
        }
        "atlas" => {
            for (o, a) in [(4.0, 50u8), (2.0, 90), (0.0, 150)] {
                p.rect(3.0 + o, 2.0 + o, 14.0, 16.0, Some(p.tint(a)), Some((1.1, ink)), 0.5);
            }
            p.text(10.0, 10.5, "1", 6.0, ink);
        }
        // Map projection: a graticule on a globe.
        "crs" => {
            p.globe(11.0, 11.0, 8.5);
            p.text(18.0, 19.5, "CRS", 5.0, ink);
        }
        // Snapping: a magnet.
        "snapping" => {
            p.arc(12.0, 11.0, 6.5, 0.0, 180.0, 4.0, red);
            p.line(&[(5.5, 11.0), (5.5, 4.0)], 4.0, red);
            p.line(&[(18.5, 11.0), (18.5, 4.0)], 4.0, red);
            p.line(&[(5.5, 4.0), (5.5, 6.5)], 4.0, Color32::from_gray(200));
            p.line(&[(18.5, 4.0), (18.5, 6.5)], 4.0, Color32::from_gray(200));
            p.circle(12.0, 21.0, 1.5, Some(accent), None);
        }
        "select_all" => {
            p.rect(3.0, 3.0, 18.0, 18.0, Some(p.tint(90)), None, 0.0);
            p.dashed_rect(3.0, 3.0, 18.0, 18.0, accent);
            p.fill(&[(7.0, 8.0), (12.0, 6.0), (15.0, 10.0), (10.0, 13.0)], amber);
            p.circle(16.0, 16.0, 2.0, Some(amber), None);
        }
        "select_invert" => {
            p.rect(3.0, 3.0, 18.0, 18.0, Some(p.tint(90)), None, 0.0);
            p.dashed_rect(3.0, 3.0, 18.0, 18.0, accent);
            p.circle(12.0, 12.0, 5.0, Some(p.paper()), Some((1.2, ink)));
            p.arc(12.0, 12.0, 7.5, 200.0, 340.0, 1.4, ink);
            p.fill(&[(17.5, 8.5), (19.5, 11.0), (16.0, 11.5)], ink);
        }
        // The Data Source Manager: stacked layers under a plug.
        "data_source" => {
            p.layers(1.5, 8.0, 0.8);
            p.rect(13.0, 3.0, 7.0, 6.0, Some(accent), Some((1.1, ink)), 1.0);
            p.line(&[(15.0, 1.0), (15.0, 3.0)], 1.3, ink);
            p.line(&[(18.0, 1.0), (18.0, 3.0)], 1.3, ink);
            p.line(&[(16.5, 9.0), (16.5, 12.0), (12.0, 14.0)], 1.3, ink);
        }
        // OpenStreetMap data: a map pin over a street grid.
        "osm" => {
            p.rect(2.5, 6.0, 19.0, 15.0, Some(p.tint(40)), Some((1.2, ink)), 1.0);
            p.line(&[(2.5, 13.0), (21.5, 11.0)], 1.6, amber);
            p.line(&[(9.0, 6.0), (11.0, 21.0)], 1.6, amber);
            p.circle(16.0, 7.0, 4.0, Some(green), Some((1.2, ink)));
            p.fill(&[(13.0, 8.5), (19.0, 8.5), (16.0, 14.0)], green);
            p.circle(16.0, 7.0, 1.4, Some(Color32::WHITE), None);
        }
        // Administrative boundaries: countries' outlines, one picked.
        "boundaries" => {
            p.polygon_shape(&[(3.0, 5.0), (11.0, 3.0), (12.0, 11.0), (4.0, 13.0)], 50);
            p.polygon_shape(&[(12.0, 11.0), (11.0, 3.0), (20.0, 5.0), (21.0, 12.0)], 140);
            p.polygon_shape(&[(4.0, 13.0), (12.0, 11.0), (21.0, 12.0), (18.0, 21.0), (6.0, 20.0)], 70);
        }
        // Check for Updates: a download arrow into a tray.
        "check_updates" => {
            p.line(&[(12.0, 3.0), (12.0, 15.0)], 2.0, green);
            p.line(&[(7.5, 10.5), (12.0, 15.0), (16.5, 10.5)], 2.0, green);
            p.line(&[(3.5, 15.0), (3.5, 20.5), (20.5, 20.5), (20.5, 15.0)], 1.5, ink);
        }
        // A new layer from the selected features.
        "layer_from_selection" => {
            p.layers(2.0, 3.0, 0.8);
            p.dashed_rect(11.0, 11.0, 10.0, 10.0, accent);
            p.plus_badge(16.0, 16.0);
        }
        // LEE RS Lab: a satellite.
        "satellite" => {
            p.rect(9.0, 9.0, 6.0, 6.0, Some(accent), Some((1.2, ink)), 1.0);
            p.rect(1.5, 10.0, 6.0, 4.0, Some(Color32::from_rgb(0x2B, 0x5C, 0xA8)), Some((1.0, ink)), 0.3);
            p.rect(16.5, 10.0, 6.0, 4.0, Some(Color32::from_rgb(0x2B, 0x5C, 0xA8)), Some((1.0, ink)), 0.3);
            p.line(&[(7.5, 12.0), (9.0, 12.0)], 1.2, ink);
            p.line(&[(15.0, 12.0), (16.5, 12.0)], 1.2, ink);
            p.arc(12.0, 19.0, 3.0, 200.0, 340.0, 1.2, ink);
            p.arc(12.0, 19.0, 5.5, 210.0, 330.0, 1.2, ink);
        }
        // Cambodia 3D: a landscape block.
        "landscape_3d" => {
            p.fill(&[(2.0, 9.0), (12.0, 4.0), (22.0, 9.0), (12.0, 14.0)], green);
            p.fill(&[(2.0, 9.0), (12.0, 14.0), (12.0, 21.0), (2.0, 16.0)], Color32::from_rgb(0x8B, 0x6A, 0x45));
            p.fill(&[(12.0, 14.0), (22.0, 9.0), (22.0, 16.0), (12.0, 21.0)], Color32::from_rgb(0x6E, 0x52, 0x34));
            p.closed(&[(2.0, 9.0), (12.0, 4.0), (22.0, 9.0), (22.0, 16.0), (12.0, 21.0), (2.0, 16.0)], 1.2, ink);
            p.line(&[(2.0, 9.0), (12.0, 14.0), (22.0, 9.0)], 1.0, ink);
            p.line(&[(12.0, 14.0), (12.0, 21.0)], 1.0, ink);
            p.fill(&[(9.0, 9.0), (12.0, 5.5), (15.0, 9.0)], Color32::WHITE);
        }
        // Select/Move Item (the layout): the pointer over a dashed item.
        "select_item" => {
            p.dashed_rect(9.0, 9.0, 12.5, 10.0, ink);
            p.cursor(4.0, 3.0, 1.15);
        }
        // Site Planner: a grey street cross between four green lots, a white house on each.
        // Layer Explorer and exploded layer diagrams: three slabs stacked apart, the top one lit.
        "explode_layers" => {
            for (i, y) in [17.0f32, 11.5, 6.0].into_iter().enumerate() {
                let slab = [(12.0, y - 4.0), (21.0, y), (12.0, y + 4.0), (3.0, y)];
                let fill = if i == 2 { p.acc } else { p.acc.gamma_multiply(0.35 + 0.2 * i as f32) };
                p.fill(&slab, fill);
                p.closed(&slab, 1.1, ink);
            }
        }
        // The Console: a window with a prompt and a small chart in it.
        "console" => {
            p.rect(2.5, 4.0, 19.0, 16.0, None, Some((1.4, ink)), 2.0);
            p.line(&[(2.5, 7.5), (21.5, 7.5)], 1.2, ink);
            p.line(&[(5.0, 11.0), (7.5, 13.0), (5.0, 15.0)], 1.3, ink);
            p.line(&[(10.0, 17.0), (13.0, 13.0), (15.5, 15.0), (19.0, 10.0)], 1.4, p.acc);
        }
        // Motion Studio: a film frame over a timeline with a keyframe.
        "motion" => {
            p.rect(2.5, 3.0, 19.0, 12.5, None, Some((1.4, ink)), 1.5);
            p.fill(&[(10.0, 6.0), (15.0, 9.25), (10.0, 12.5)], p.acc);
            p.line(&[(2.5, 19.0), (21.5, 19.0)], 1.3, ink);
            p.fill(&[(15.0, 16.5), (17.5, 19.0), (15.0, 21.5), (12.5, 19.0)], p.acc);
        }
        // The touch interface: a phone, its screen and button.
        "phone" => {
            p.rect(7.0, 2.5, 10.0, 19.0, None, Some((1.4, ink)), 2.0);
            p.rect(8.6, 5.0, 6.8, 12.5, Some(p.acc.gamma_multiply(0.5)), None, 0.5);
            p.line(&[(11.0, 19.5), (13.0, 19.5)], 1.2, ink);
        }
        // The desktop interface: a screen on its stand.
        "desktop" => {
            p.rect(2.5, 4.0, 19.0, 12.5, None, Some((1.4, ink)), 1.5);
            p.rect(4.2, 5.7, 15.6, 9.1, Some(p.acc.gamma_multiply(0.5)), None, 0.5);
            p.line(&[(12.0, 16.5), (12.0, 19.5)], 1.4, ink);
            p.line(&[(8.0, 20.0), (16.0, 20.0)], 1.4, ink);
        }
        // Isometric view: a cube drawn isometrically (its three visible edges equal), its top lit.
        "isometric" => {
            let (top, left, right) = (
                [(12.0, 3.0), (20.0, 7.5), (12.0, 12.0), (4.0, 7.5)],
                [(4.0, 7.5), (12.0, 12.0), (12.0, 21.0), (4.0, 16.5)],
                [(12.0, 12.0), (20.0, 7.5), (20.0, 16.5), (12.0, 21.0)],
            );
            p.fill(&top, p.acc.gamma_multiply(0.45));
            p.fill(&left, p.acc);
            p.fill(&right, p.acc.gamma_multiply(0.75));
            p.closed(&[(12.0, 3.0), (20.0, 7.5), (20.0, 16.5), (12.0, 21.0), (4.0, 16.5), (4.0, 7.5)], 1.4, ink);
            p.line(&[(4.0, 7.5), (12.0, 12.0), (20.0, 7.5)], 1.2, ink);
            p.line(&[(12.0, 12.0), (12.0, 21.0)], 1.2, ink);
        }
        // A quarter turn of the view: an arrow three quarters round, about a small cube.
        "turn_quarter" => {
            p.arc(12.0, 12.0, 8.0, -90.0, 180.0, 1.6, ink);
            p.fill(&[(4.0, 7.5), (1.0, 13.0), (7.5, 12.5)], ink);
            p.fill(&[(12.0, 9.0), (15.0, 10.7), (12.0, 12.4), (9.0, 10.7)], p.acc.gamma_multiply(0.5));
            p.fill(&[(9.0, 10.7), (12.0, 12.4), (12.0, 15.6), (9.0, 13.9)], p.acc);
            p.fill(&[(12.0, 12.4), (15.0, 10.7), (15.0, 13.9), (12.0, 15.6)], p.acc.gamma_multiply(0.75));
        }
        "site_planner" => {
            let road = Color32::from_rgb(0x5B, 0x60, 0x68);
            let lot = Color32::from_rgb(0x5E, 0x8E, 0x4C);
            p.rect(2.5, 2.5, 19.0, 19.0, Some(road), Some((1.2, ink)), 2.0);
            for (x, y) in [(4.0, 4.0), (13.5, 4.0), (4.0, 13.5), (13.5, 13.5)] {
                p.rect(x, y, 6.5, 6.5, Some(lot), None, 1.0);
                p.rect(x + 1.8, y + 1.8, 3.0, 3.0, Some(Color32::WHITE), None, 0.5);
            }
        }
        // GEE LULC Toolkit: a globe whose land is a classified map (forest, crop, water, built).
        // Earth Engine Code: a globe between code's brackets.
        "gee_code" => {
            p.circle(12.0, 12.0, 5.2, Some(Color32::from_rgb(0x2B, 0x7C, 0xB5)), Some((1.1, ink)));
            p.fill(&[(8.6, 10.0), (12.0, 7.6), (13.6, 11.4), (10.2, 13.4)], Color32::from_rgb(0x7A, 0xC1, 0x43));
            p.fill(&[(12.4, 13.0), (15.6, 12.2), (14.6, 15.6), (12.2, 16.2)], Color32::from_rgb(0x7A, 0xC1, 0x43));
            p.line(&[(6.0, 4.5), (2.2, 12.0), (6.0, 19.5)], 1.8, ink);
            p.line(&[(18.0, 4.5), (21.8, 12.0), (18.0, 19.5)], 1.8, ink);
        }
        "gee_lulc" => {
            p.circle(12.0, 12.0, 9.5, Some(Color32::from_rgb(0x2B, 0x7C, 0xB5)), None);
            p.fill(&[(5.0, 8.0), (11.0, 4.0), (12.5, 11.0), (6.5, 13.5)], Color32::from_rgb(0x1A, 0x74, 0x31));
            p.fill(&[(12.5, 11.0), (11.0, 4.0), (17.5, 5.5), (19.0, 12.0)], Color32::from_rgb(0xF2, 0xD4, 0x3D));
            p.fill(&[(6.5, 13.5), (12.5, 11.0), (14.0, 18.5), (8.5, 19.0)], Color32::from_rgb(0xA3, 0xD9, 0x77));
            p.fill(&[(12.5, 11.0), (19.0, 12.0), (17.0, 17.0), (14.0, 18.5)], Color32::from_rgb(0xD7, 0x19, 0x1C));
            p.circle(12.0, 12.0, 9.5, None, Some((1.4, ink)));
            p.line(&[(2.5, 12.0), (21.5, 12.0)], 0.8, Color32::WHITE.gamma_multiply(0.7));
        }
        // Layer Properties: stacked layers and a gear.
        "layer_properties" => {
            p.layers(1.0, 3.0, 0.8);
            let (cx, cy) = (17.0, 16.5);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                p.line(&[(cx + 3.2 * a.cos(), cy + 3.2 * a.sin()), (cx + 5.6 * a.cos(), cy + 5.6 * a.sin())], 2.0, ink);
            }
            p.circle(cx, cy, 4.0, Some(accent), Some((1.1, ink)));
            p.circle(cx, cy, 1.5, Some(Color32::WHITE), None);
        }
        // A database layer: a cylinder with a plus.
        "add_database" => {
            paint(painter, Rect::from_min_size(r.min, r.size() * 0.85), "database", ink, accent);
            p.plus_badge(18.5, 18.0);
        }
        "add_delimited" => {
            paint(painter, Rect::from_min_size(r.min, r.size() * 0.85), "delimited", ink, accent);
            p.plus_badge(18.5, 18.0);
        }
        "add_gpkg" => {
            paint(painter, Rect::from_min_size(r.min, r.size() * 0.85), "package", ink, accent);
            p.plus_badge(18.5, 18.0);
        }
        "plus" => {
            p.line(&[(12.0, 5.0), (12.0, 19.0)], 2.2, accent);
            p.line(&[(5.0, 12.0), (19.0, 12.0)], 2.2, accent);
        }
        "minus" => p.line(&[(5.0, 12.0), (19.0, 12.0)], 2.2, ink),
        "replace" | "replace_all" => {
            // The word and what takes its place: the old one as a bare letter, the new one in a box of the
            // accent, as the other icons draw a thing (a box, its outline), and the action in green, as Export and Add
            // draw theirs. The arrow alone for Replace (this match), with an asterisk for Replace All.
            // Regular weight, not the semibold the other icons' letters take: it is the plain word.
            painter.text(p.pt(6.0, 5.5), egui::Align2::CENTER_CENTER, "a", egui::FontId::proportional(14.0 * p.s()), ink);
            if name == "replace_all" {
                // An asterisk in the free corner: every match, as a code editor's pattern marks it.
                for deg in [90.0_f32, 30.0, 150.0] {
                    let (s, c) = deg.to_radians().sin_cos();
                    p.line(&[(19.0 - 3.4 * c, 6.0 - 3.4 * s), (19.0 + 3.4 * c, 6.0 + 3.4 * s)], 1.7, green);
                }
            }
            p.rect(9.5, 11.5, 14.0, 11.0, Some(accent), Some((1.3, ink)), 1.5);
            p.text(16.5, 17.0, "b", 10.0, Color32::WHITE);
            // From the old word down and over to the new one.
            p.line(&[(6.0, 10.0), (6.0, 17.0), (7.2, 17.0)], 1.7, green);
            p.fill(&[(6.8, 15.0), (9.3, 17.0), (6.8, 19.0)], green);
        }
        "up" => p.line(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)], 1.8, ink),
        "down" => p.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)], 1.8, ink),
        "logo" => {
            // The KHGIS mark: a graticule globe on deep teal, matching the app icon.
            let deep = Color32::from_rgb(0x0E, 0x3F, 0x44);
            let sea = Color32::from_rgb(0x10, 0x56, 0x5C);
            let grid = Color32::from_rgb(0x9F, 0xD8, 0xDF);
            p.rect(1.5, 1.5, 21.0, 21.0, Some(deep), None, 5.0);
            p.circle(12.0, 12.0, 8.6, Some(sea), None);
            for dy in [-4.6_f32, 0.0, 4.6] {
                let half = (8.6_f32 * 8.6 - dy * dy).max(0.0).sqrt();
                p.line(&[(12.0 - half, 12.0 + dy), (12.0 + half, 12.0 + dy)], 0.9, grid);
            }
            for rx in [3.2_f32, 8.6] {
                let arc: Vec<(f32, f32)> = (0..=24)
                    .map(|i| {
                        let a = (-90.0 + 180.0 * i as f32 / 24.0).to_radians();
                        (12.0 + rx * a.cos(), 12.0 + 8.6 * a.sin())
                    })
                    .collect();
                let mirror: Vec<(f32, f32)> = arc.iter().map(|(x, y)| (24.0 - x, *y)).collect();
                p.line(&arc, 0.9, grid);
                p.line(&mirror, 0.9, grid);
            }
        }
        // Cambodia's outline, drawn from the bundled national boundary: the Cambodia Data pane.
        // Cambodia's outline, drawn from the bundled national boundary: the Cambodia Data pane.
        // Cambodia's outline, drawn from the bundled national boundary: the Cambodia Data pane.
        "cambodia" => {
            let fill = Color32::WHITE;
            let mut mesh = egui::Mesh::default();
            for (x, y) in CAMBODIA {
                mesh.colored_vertex(p.pt(x, y), fill);
            }
            for t in CAMBODIA_TRIS {
                mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
            }
            p.p.add(Shape::mesh(mesh));
            p.closed(&CAMBODIA, 1.2, ink);
        }
        "point_layer" => p.circle(12.0, 12.0, 5.0, Some(accent), Some((1.2, ink))),
        "line_layer" => p.line(&[(3.0, 17.0), (9.0, 8.0), (15.0, 15.0), (21.0, 6.0)], 2.2, accent),
        "polygon_layer" => p.polygon_shape(&[(3.0, 8.0), (11.0, 3.0), (21.0, 7.0), (19.0, 20.0), (5.0, 19.0)], 180),
        // Sort by geometry: a point over a line over a polygon, and an arrow down their side.
        "sort_geometry" => {
            p.circle(6.0, 4.5, 2.6, Some(accent), Some((1.0, ink)));
            p.line(&[(2.0, 12.5), (6.0, 9.5), (10.0, 12.0)], 1.8, accent);
            p.polygon_shape(&[(2.0, 16.0), (10.0, 15.5), (11.0, 21.0), (3.0, 21.0)], 180);
            p.line(&[(17.0, 3.0), (17.0, 20.0)], 1.6, ink);
            p.line(&[(13.5, 16.5), (17.0, 20.5), (20.5, 16.5)], 1.6, ink);
        }
        // A block raised over the ground: what an extrusion stands on (Style › Extrusion › Base).
        "extrusion_base" => {
            p.line(&[(2.0, 20.0), (22.0, 20.0)], 1.4, ink);
            p.line(&[(8.0, 19.0), (8.0, 14.0)], 1.0, p.tint(160));
            p.line(&[(16.0, 19.0), (16.0, 14.0)], 1.0, p.tint(160));
            p.rect(5.0, 4.0, 14.0, 9.0, Some(p.tint(110)), Some((1.3, ink)), 1.0);
        }
        // A lit globe with an orbit: the 3D view.
        "globe_view" => {
            p.circle(11.0, 12.0, 8.0, Some(teal.gamma_multiply(0.85)), None);
            p.circle(9.0, 9.5, 4.0, Some(Color32::from_white_alpha(70)), None);
            p.globe(11.0, 12.0, 8.0);
            let orbit: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let a = (i as f32 * 15.0).to_radians();
                    (11.0 + 11.5 * a.cos(), 12.0 + 3.6 * a.sin() - 2.0 * a.cos())
                })
                .collect();
            p.line(&orbit, 1.3, amber);
        }
        // A box and a tree standing on a patch of ground: 3D models placed on the map.
        "models_3d" => {
            p.fill(&[(2.0, 18.0), (12.0, 14.0), (22.0, 18.0), (12.0, 22.0)], teal.gamma_multiply(0.3));
            p.fill(&[(4.0, 10.0), (9.0, 8.0), (9.0, 16.0), (4.0, 18.0)], p.tint(110));
            p.fill(&[(9.0, 8.0), (14.0, 10.0), (14.0, 18.0), (9.0, 16.0)], p.tint(60));
            p.closed(&[(4.0, 10.0), (9.0, 8.0), (14.0, 10.0), (14.0, 18.0), (9.0, 16.0), (4.0, 18.0)], 1.1, ink);
            p.line(&[(9.0, 8.0), (9.0, 16.0)], 1.0, ink);
            p.line(&[(18.0, 19.0), (18.0, 13.0)], 1.4, ink);
            p.circle(18.0, 10.0, 3.6, Some(teal), Some((1.0, ink)));
        }
        // A flat patch of ground seen at a slant, rings round its centre and a pin there: a
        // local scene (azimuthal equidistant about the view's centre).
        "local_scene" => {
            p.fill(&[(5.0, 9.0), (21.0, 9.0), (23.0, 20.0), (1.0, 20.0)], teal.gamma_multiply(0.35));
            p.closed(&[(5.0, 9.0), (21.0, 9.0), (23.0, 20.0), (1.0, 20.0)], 1.2, ink);
            let ring = |rx: f32, ry: f32| -> Vec<(f32, f32)> {
                (0..=24)
                    .map(|i| {
                        let a = (i as f32 * 15.0).to_radians();
                        (12.0 + rx * a.cos(), 14.5 + ry * a.sin())
                    })
                    .collect()
            };
            p.line(&ring(7.5, 3.6), 1.0, ink);
            p.line(&ring(3.8, 1.8), 1.0, ink);
            p.line(&[(12.0, 14.5), (12.0, 5.5)], 1.4, ink);
            p.circle(12.0, 4.5, 2.2, Some(amber), None);
        }
        // A ringed planet: the celestial body switcher.
        "planet" => {
            let ring = |a0: f32, a1: f32| -> Vec<(f32, f32)> {
                (0..=16)
                    .map(|i| {
                        let a = (a0 + (a1 - a0) * i as f32 / 16.0).to_radians();
                        (12.0 + 10.5 * a.cos(), 12.5 + 3.4 * a.sin() - 2.6 * a.cos())
                    })
                    .collect()
            };
            // The ring's far half behind the planet, its near half in front.
            p.line(&ring(180.0, 360.0), 1.3, ink);
            p.circle(12.0, 12.0, 6.5, Some(amber.gamma_multiply(0.9)), Some((1.3, ink)));
            p.circle(10.0, 9.8, 2.2, Some(Color32::from_white_alpha(80)), None);
            p.line(&ring(0.0, 180.0), 1.3, ink);
        }
        // A grid of cells shaded low to high.
        "raster_layer" => {
            for (i, a) in [40u8, 90, 150, 70, 130, 200, 110, 180, 240].into_iter().enumerate() {
                let (x, y) = (4.0 + (i % 3) as f32 * 5.4, 4.0 + (i / 3) as f32 * 5.4);
                p.rect(x, y, 5.4, 5.4, Some(teal.gamma_multiply(a as f32 / 255.0)), None, 0.0);
            }
            p.rect(4.0, 4.0, 16.2, 16.2, None, Some((1.2, ink)), 1.0);
        }
        // A smooth ramp.
        "stretch" => {
            for i in 0..8 {
                p.rect(3.0 + i as f32 * 2.25, 6.0, 2.4, 12.0, Some(Color32::from_gray((20 + i * 32) as u8)), None, 0.0);
            }
            p.rect(3.0, 6.0, 18.0, 12.0, None, Some((1.2, ink)), 1.0);
        }
        "rgb" => {
            p.circle(9.0, 9.5, 5.0, Some(red.gamma_multiply(0.75)), None);
            p.circle(15.0, 9.5, 5.0, Some(green.gamma_multiply(0.75)), None);
            p.circle(12.0, 14.5, 5.0, Some(Color32::from_rgb(0x2E, 0x6F, 0xD8).gamma_multiply(0.75)), None);
        }
        "classify" => {
            for (i, a) in [0.25f32, 0.5, 0.75, 1.0].into_iter().enumerate() {
                p.rect(3.0 + i as f32 * 4.6, 6.0, 4.6, 12.0, Some(amber.gamma_multiply(a)), None, 0.0);
            }
            p.rect(3.0, 6.0, 18.4, 12.0, None, Some((1.2, ink)), 1.0);
        }
        // A lit and a shaded mountain face.
        "relief" => {
            p.fill(&[(2.0, 20.0), (10.0, 6.0), (10.0, 20.0)], Color32::from_gray(225));
            p.fill(&[(10.0, 6.0), (18.0, 20.0), (10.0, 20.0)], Color32::from_gray(110));
            p.fill(&[(12.0, 20.0), (17.0, 11.0), (22.0, 20.0)], Color32::from_gray(160));
            p.line(&[(2.0, 20.0), (10.0, 6.0), (14.0, 13.0), (17.0, 11.0), (22.0, 20.0)], 1.3, ink);
            p.circle(19.0, 5.0, 2.2, Some(amber), None);
        }
        // A histogram with a view window.
        "dra" => {
            for (i, hgt) in [3.0f32, 7.0, 12.0, 9.0, 5.0, 2.0].into_iter().enumerate() {
                p.rect(3.0 + i as f32 * 3.0, 19.0 - hgt, 2.4, hgt, Some(p.tint(150)), None, 0.0);
            }
            p.rect(6.0, 4.0, 9.0, 16.0, None, Some((1.4, ink)), 1.5);
        }
        "bands" => {
            for (i, c) in [red, green, Color32::from_rgb(0x2E, 0x6F, 0xD8)].into_iter().enumerate() {
                let o = i as f32 * 3.5;
                p.rect(3.0 + o, 3.0 + o, 11.0, 11.0, Some(c.gamma_multiply(0.85)), Some((1.0, ink)), 1.5);
            }
        }
        "resample" => {
            for i in 0..4 {
                p.line(&[(4.0 + i as f32 * 5.3, 4.0), (4.0 + i as f32 * 5.3, 20.0)], 1.0, ink.gamma_multiply(0.5));
                p.line(&[(4.0, 4.0 + i as f32 * 5.3), (20.0, 4.0 + i as f32 * 5.3)], 1.0, ink.gamma_multiply(0.5));
            }
            p.circle(12.0, 12.0, 3.5, Some(accent), Some((1.2, ink)));
        }
        "brightness" => {
            p.circle(12.0, 12.0, 4.0, Some(amber), Some((1.2, ink)));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                p.line(&[(12.0 + 6.5 * a.cos(), 12.0 + 6.5 * a.sin()), (12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin())], 1.5, ink);
            }
        }
        "contrast" => {
            p.circle(12.0, 12.0, 8.5, Some(Color32::WHITE), Some((1.3, ink)));
            p.fill(
                &(0..=12)
                    .map(|i| {
                        let a = (-90.0 + i as f32 * 15.0).to_radians();
                        (12.0 + 8.5 * a.cos(), 12.0 + 8.5 * a.sin())
                    })
                    .collect::<Vec<_>>(),
                ink,
            );
        }
        "gamma" => {
            p.line(
                &(0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (4.0 + 16.0 * t, 20.0 - 16.0 * t.powf(0.5))
                    })
                    .collect::<Vec<_>>(),
                2.0,
                accent,
            );
            p.line(&[(4.0, 4.0), (4.0, 20.0), (20.0, 20.0)], 1.2, ink);
        }
        "paste" => {
            p.rect(4.0, 4.0, 13.0, 17.0, Some(p.tint(60)), Some((1.3, ink)), 1.5);
            p.rect(7.5, 2.5, 6.0, 3.5, Some(accent), Some((1.1, ink)), 1.0);
            p.page(11.0, 9.0, 10.0, 13.0);
        }
        "copy" => {
            p.page(3.0, 3.0, 11.0, 14.0);
            p.page(9.0, 7.0, 11.0, 14.0);
            p.rect(11.5, 12.0, 6.0, 1.2, Some(accent), None, 0.5);
            p.rect(11.5, 15.0, 6.0, 1.2, Some(accent), None, 0.5);
        }
        "eyedropper" => {
            // A pipette with a drop at its tip.
            p.fill(&[(14.5, 5.5), (18.0, 2.0), (22.0, 6.0), (18.5, 9.5)], accent);
            p.line(&[(12.0, 5.0), (19.0, 12.0)], 2.0, ink);
            p.closed(&[(13.5, 7.5), (16.5, 10.5), (7.5, 19.5), (4.0, 20.0), (4.5, 16.5)], 1.5, ink);
            p.circle(3.2, 22.0, 1.3, Some(accent), None);
        }
        "cut" => {
            p.circle(7.0, 17.0, 3.2, Some(p.tint(60)), Some((1.4, ink)));
            p.circle(17.0, 17.0, 3.2, Some(p.tint(60)), Some((1.4, ink)));
            p.line(&[(9.0, 14.5), (16.0, 3.0)], 1.6, ink);
            p.line(&[(15.0, 14.5), (8.0, 3.0)], 1.6, ink);
        }
        "copy_path" => {
            p.page(3.0, 3.0, 12.0, 15.0);
            p.line(&[(6.0, 9.0), (12.0, 9.0)], 1.1, ink);
            p.line(&[(6.0, 12.0), (10.0, 12.0)], 1.1, ink);
            p.rect(10.0, 14.0, 12.0, 7.0, Some(accent), None, 2.0);
            p.text(16.0, 17.5, "C:\\", 5.0, Color32::WHITE);
        }
        "popup" => {
            p.rect(3.0, 3.0, 18.0, 12.0, Some(p.tint(50)), Some((1.3, ink)), 2.0);
            p.fill(&[(8.0, 15.0), (13.0, 15.0), (9.0, 20.0)], ink);
            p.line(&[(6.0, 7.0), (17.0, 7.0)], 1.1, ink);
            p.line(&[(6.0, 10.5), (13.0, 10.5)], 1.1, ink);
        }
        "label_lock" => {
            paint(painter, r, "label", ink, accent);
            p.rect(14.0, 14.5, 8.0, 7.0, Some(amber), Some((1.0, ink)), 1.0);
            p.arc(18.0, 14.5, 2.6, 180.0, 360.0, 1.3, ink);
        }
        "lock" => {
            p.rect(5.0, 11.0, 14.0, 10.0, Some(p.tint(60)), Some((1.4, ink)), 1.5);
            p.arc(12.0, 11.0, 4.5, 180.0, 360.0, 1.8, ink);
            p.circle(12.0, 16.0, 1.4, Some(ink), None);
        }
        "label_properties" => {
            // The label with a gear at its lower right: its settings (the Labeling pane).
            paint(painter, r, "label", ink, accent);
            // At the corner, clear of the text: the teeth are turned so that a gap, not a tooth,
            // faces the "c", and only the body reaches towards it.
            let (cx, cy) = (18.8, 18.8);
            for i in 0..8 {
                let a = (i as f32 * 45.0 + 22.5).to_radians();
                p.line(&[(cx + 3.0 * a.cos(), cy + 3.0 * a.sin()), (cx + 5.0 * a.cos(), cy + 5.0 * a.sin())], 1.9, ink);
            }
            p.circle(cx, cy, 3.6, Some(accent), Some((1.0, ink)));
            p.circle(cx, cy, 1.25, Some(Color32::WHITE), None);
        }
        "label_pause" => {
            paint(painter, r, "label", ink, accent);
            p.circle(18.0, 18.0, 4.5, Some(amber), None);
            p.line(&[(16.8, 16.0), (16.8, 20.0)], 1.4, Color32::WHITE);
            p.line(&[(19.2, 16.0), (19.2, 20.0)], 1.4, Color32::WHITE);
        }
        "label_unplaced" => {
            p.fill(&[(2.0, 7.0), (17.0, 7.0), (22.0, 12.0), (17.0, 17.0), (2.0, 17.0)], red.gamma_multiply(0.25));
            p.closed(&[(2.0, 7.0), (17.0, 7.0), (22.0, 12.0), (17.0, 17.0), (2.0, 17.0)], 1.3, red);
            p.text(10.0, 12.0, "Abc", 6.8, red);
        }
        "label_convert" => {
            paint(painter, r, "label", ink, accent);
            p.line(&[(13.0, 21.0), (21.0, 21.0)], 1.5, green);
            p.fill(&[(19.0, 18.5), (23.0, 21.0), (19.0, 23.5)], green);
        }
        "placement" => {
            p.circle(8.0, 15.0, 3.0, Some(accent), Some((1.2, ink)));
            p.rect(11.0, 4.0, 11.0, 7.0, Some(p.tint(60)), Some((1.2, ink)), 1.5);
            p.line(&[(10.0, 12.5), (12.0, 10.5)], 1.2, ink);
        }
        "scale_label" => {
            paint(painter, r, "scale_range", ink, accent);
            p.text(17.0, 6.0, "A", 7.0, ink);
        }
        "g_point" => {
            p.circle(12.0, 12.0, 5.0, Some(accent), Some((1.4, ink)));
        }
        "g_line" => {
            p.line(&[(3.0, 19.0), (10.0, 8.0), (15.0, 14.0), (21.0, 5.0)], 1.8, ink);
        }
        "g_arrow" => {
            p.line(&[(4.0, 20.0), (16.0, 8.0)], 1.8, ink);
            p.fill(&[(21.0, 3.0), (11.5, 6.5), (17.5, 12.5)], ink);
        }
        "g_curve" => {
            let pts: Vec<(f32, f32)> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    (3.0 + 18.0 * t, 12.0 - 7.0 * (t * std::f32::consts::TAU).sin())
                })
                .collect();
            p.line(&pts, 1.8, ink);
        }
        "g_person" => {
            // Someone standing in the street, on the spot looked from.
            p.fill(&[(10.0, 3.5), (12.0, 2.5), (14.0, 3.5), (14.5, 5.5), (12.0, 7.5), (9.5, 5.5)], ink);
            p.fill(&[(8.5, 8.5), (15.5, 8.5), (15.0, 14.0), (13.5, 14.0), (13.0, 19.5), (11.0, 19.5), (10.5, 14.0), (9.0, 14.0)], accent);
            p.line(&[(6.0, 19.0), (9.0, 21.5), (15.0, 21.5), (18.0, 19.0)], 1.4, ink);
        }
        "form" => {
            // A sheet with two boxes to fill in and a tick.
            p.rect(4.0, 3.0, 16.0, 18.0, None, Some((1.6, ink)), 1.5);
            p.rect(7.0, 6.5, 10.0, 3.5, None, Some((1.3, accent)), 0.0);
            p.rect(7.0, 12.0, 10.0, 3.5, None, Some((1.3, accent)), 0.0);
            p.line(&[(8.0, 18.2), (13.0, 18.2)], 1.4, ink);
        }
        "g_swatch" => {
            // A legend's swatch: a box with a hatch in it, told from the plain rectangle.
            p.rect(3.0, 5.0, 18.0, 14.0, None, Some((1.6, ink)), 0.0);
            for x in [6.0, 11.0, 16.0] {
                p.line(&[(x - 2.0, 17.0), (x + 4.0, 7.0)], 1.4, accent);
            }
        }
        "g_brush" => {
            // A brush, its handle and its tip, and the stroke it left.
            p.line(&[(20.0, 3.0), (12.0, 11.0)], 2.6, ink);
            p.fill(&[(13.5, 11.5), (11.0, 9.5), (6.5, 13.0), (5.0, 17.5), (10.0, 16.5)], accent);
            p.line(&[(3.0, 21.0), (9.0, 19.5), (15.0, 21.5), (21.0, 20.0)], 2.0, accent);
        }
        "g_freehand" => {
            p.line(&[(3.0, 15.0), (5.0, 10.0), (8.0, 12.0), (10.0, 7.0), (13.0, 13.0), (15.0, 9.0), (18.0, 14.0), (21.0, 8.0)], 1.6, ink);
        }
        "g_polygon" => p.polygon_shape(&[(3.0, 9.0), (11.0, 3.0), (21.0, 7.0), (18.0, 20.0), (6.0, 19.0)], 70),
        "g_lasso" => {
            p.polygon_shape(&[(4.0, 10.0), (7.0, 5.0), (13.0, 4.0), (19.0, 7.0), (20.0, 13.0), (15.0, 17.0), (8.0, 16.0)], 50);
            p.line(&[(8.0, 16.0), (7.0, 20.0), (9.0, 22.0)], 1.3, ink);
        }
        "no_fill" => p.rect(3.0, 4.0, 18.0, 16.0, None, Some((1.6, ink)), 0.0),
        "restore_fill" => {
            // No Fill's outline filled again, and Undo's arrow over its corner: the fill put back.
            p.rect(3.0, 8.0, 14.0, 13.0, Some(p.tint(150)), Some((1.6, ink)), 0.0);
            paint(painter, Rect::from_min_size(p.pt(10.0, 0.0), r.size() * 0.6), "undo", ink, accent);
        }
        "reload" => {
            // Two arrows chasing round a circle: read again from the source.
            p.arc(12.0, 12.0, 7.5, 200.0, 340.0, 1.8, ink);
            p.arc(12.0, 12.0, 7.5, 20.0, 160.0, 1.8, ink);
            let head = |a: f32, turn: f32| {
                let (c, s) = (a.to_radians().cos(), a.to_radians().sin());
                let (x, y) = (12.0 + 7.5 * c, 12.0 + 7.5 * s);
                // Pointing along the circle, the way it turns.
                let (tx, ty) = (-s * turn, c * turn);
                p.fill(&[(x + tx * 3.5, y + ty * 3.5), (x + c * 2.6, y + s * 2.6), (x - c * 2.6, y - s * 2.6)], accent);
            };
            head(340.0, 1.0);
            head(160.0, 1.0);
        }
        "g_pen" => {
            // A pen's nib, its slit and the curve it drew.
            p.fill(&[(12.0, 3.0), (18.0, 12.0), (14.5, 20.0), (9.5, 20.0), (6.0, 12.0)], ink);
            p.line(&[(12.0, 7.0), (12.0, 15.0)], 1.2, Color32::WHITE);
            p.circle(12.0, 15.5, 1.4, Some(Color32::WHITE), None);
            p.line(&[(3.0, 22.0), (8.0, 20.5), (16.0, 22.5), (21.0, 21.0)], 1.3, accent);
        }
        "g_star" => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / 10.0;
                    let r = if i % 2 == 0 { 9.5 } else { 4.2 };
                    (12.0 + r * a.cos(), 12.5 + r * a.sin())
                })
                .collect();
            p.polygon_shape(&pts, 70);
        }
        "g_rect" => {
            p.rect(3.0, 6.0, 18.0, 12.0, Some(p.tint(70)), Some((1.4, ink)), 0.5);
        }
        "g_circle" => {
            p.circle(12.0, 12.0, 8.5, Some(p.tint(70)), Some((1.4, ink)));
        }
        "callout" => {
            p.circle(13.2, 13.6, 8.6, Some(p.tint(40)), None);
            p.circle(12.0, 11.6, 8.4, Some(p.tint(28)), Some((2.2, ink)));
            p.circle(12.0, 11.6, 5.6, None, Some((0.9, p.tint(150))));
        }
        "callout_box" => {
            p.rect(4.6, 6.8, 17.4, 13.2, Some(p.tint(40)), None, 3.0);
            p.rect(3.0, 5.0, 17.4, 13.2, Some(p.tint(28)), Some((2.2, ink)), 3.0);
            p.rect(5.8, 7.8, 11.8, 7.6, None, Some((0.9, p.tint(150))), 1.5);
        }
        "g_ellipse" => {
            let pts: Vec<(f32, f32)> = (0..48)
                .map(|i| {
                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                    (12.0 + 9.5 * t.cos(), 12.0 + 6.0 * t.sin())
                })
                .collect();
            // One convex fill: a fan of slivers draws each one's soft edge as a spike.
            p.fill(&pts, p.tint(70));
            p.closed(&pts, 1.4, ink);
        }
        "g_text" => {
            p.text(12.0, 12.5, "A", 17.0, ink);
            p.line(&[(5.0, 21.0), (19.0, 21.0)], 1.6, accent);
        }
        "dynamic_text" => {
            p.text(9.0, 11.0, "A", 13.0, ink);
            p.rect(13.0, 13.0, 9.0, 8.0, Some(amber), None, 1.5);
            p.text(17.5, 17.0, "{}", 6.0, Color32::WHITE);
        }
        "picture" => {
            p.rect(3.0, 4.0, 18.0, 16.0, Some(p.tint(40)), Some((1.4, ink)), 1.5);
            p.fill(&[(4.0, 19.0), (10.0, 11.0), (14.0, 16.0), (16.0, 13.0), (20.0, 19.0)], green);
            p.circle(16.0, 8.5, 2.0, Some(amber), None);
        }
        "gallery" => {
            // A framed map on a wall, someone before it.
            p.rect(3.0, 3.5, 12.0, 9.0, Some(p.tint(50)), Some((1.8, ink)), 0.5);
            p.line(&[(5.5, 10.0), (8.0, 6.5), (10.0, 8.5), (12.5, 6.0)], 1.3, green);
            p.line(&[(2.0, 21.0), (22.0, 21.0)], 1.4, ink);
            p.circle(18.5, 9.5, 2.0, Some(accent), None);
            p.fill(&[(16.0, 12.5), (21.0, 12.5), (20.2, 20.5), (16.8, 20.5)], accent);
        }
        "keep_tool" => {
            p.cursor(5.0, 4.0, 1.0);
            p.arc(15.0, 15.0, 5.0, 200.0, 520.0, 1.5, accent);
            p.fill(&[(19.5, 9.5), (21.5, 13.5), (17.0, 12.5)], accent);
        }
        "graphics_layer" => {
            p.layers(2.0, 4.0, 0.9);
            p.circle(17.0, 16.0, 4.0, Some(accent), Some((1.2, ink)));
            p.rect(4.0, 15.0, 6.0, 5.0, Some(amber), Some((1.0, ink)), 0.5);
        }
        "north_arrow" => {
            p.fill(&[(12.0, 4.0), (6.5, 21.0), (12.0, 17.0)], ink);
            p.closed(&[(12.0, 4.0), (17.5, 21.0), (12.0, 17.0)], 1.2, ink);
            p.text(19.5, 6.0, "N", 6.5, accent);
        }
        "scale_bar" => {
            p.rect(2.0, 11.0, 5.0, 4.0, Some(ink), None, 0.0);
            p.rect(7.0, 11.0, 5.0, 4.0, None, Some((1.0, ink)), 0.0);
            p.rect(12.0, 11.0, 5.0, 4.0, Some(ink), None, 0.0);
            p.rect(17.0, 11.0, 5.0, 4.0, None, Some((1.0, ink)), 0.0);
            p.text(12.0, 7.0, "km", 6.0, accent);
        }
        "legend" => {
            p.rect(3.0, 3.0, 18.0, 18.0, Some(p.tint(30)), Some((1.2, ink)), 2.0);
            p.rect(6.0, 6.5, 4.0, 3.0, Some(accent), None, 0.5);
            p.circle(8.0, 12.0, 1.8, Some(green), None);
            p.line(&[(6.0, 17.0), (10.0, 15.5)], 1.4, amber);
            for y in [8.0, 12.0, 16.0] {
                p.line(&[(12.0, y), (18.0, y)], 1.1, ink);
            }
        }
        // A ridge's profile over its base and distance ticks, a dashed section line above it.
        "layout_profile" => {
            let ridge = [(3.0, 15.0), (6.0, 12.0), (9.0, 13.0), (12.5, 7.0), (15.5, 10.0), (18.0, 9.0), (21.0, 14.0)];
            for w in ridge.windows(2) {
                if let [a, b] = w {
                    p.fill(&[(a.0, 17.0), *a, *b, (b.0, 17.0)], p.tint(60));
                }
            }
            p.line(&ridge, 1.4, ink);
            p.line(&[(3.0, 17.0), (21.0, 17.0)], 1.2, ink);
            for x in [3.0, 9.0, 15.0, 21.0] {
                p.line(&[(x, 17.0), (x, 19.5)], 1.0, ink);
            }
            for x in [3.0, 8.0, 13.0, 18.0] {
                p.line(&[(x, 4.0), (x + 3.0, 4.0)], 1.3, accent);
            }
        }
        // A gradient bar over its tick marks.
        "colorbar" => {
            for i in 0..9 {
                let t = i as f32 / 8.0;
                p.rect(3.0 + i as f32 * 2.0, 5.0, 2.2, 7.0, Some(accent.lerp_to_gamma(amber, t)), None, 0.0);
            }
            p.rect(3.0, 5.0, 18.0, 7.0, None, Some((1.2, ink)), 0.5);
            for x in [3.6, 12.0, 20.4] {
                p.line(&[(x, 12.0), (x, 15.0)], 1.1, ink);
                p.line(&[(x - 1.6, 18.5), (x + 1.6, 18.5)], 1.3, ink);
            }
        }
        "extension" => {
            // A puzzle piece with an on/off switch.
            p.rect(2.5, 4.5, 12.0, 11.0, Some(p.tint(40)), Some((1.3, ink)), 2.0);
            p.circle(8.5, 4.0, 2.4, Some(accent), Some((1.2, ink)));
            p.rect(10.0, 15.0, 12.0, 6.5, Some(green), Some((1.1, ink)), 3.25);
            p.circle(18.75, 18.25, 2.2, Some(Color32::WHITE), None);
        }
        "plugin" | "plugin_add" => {
            // A puzzle piece: a body with two knobs.
            p.rect(3.5, 7.5, 13.0, 13.0, Some(p.tint(40)), Some((1.3, ink)), 2.0);
            p.circle(10.0, 6.5, 2.6, Some(accent), Some((1.2, ink)));
            p.circle(17.5, 14.0, 2.6, Some(accent), Some((1.2, ink)));
            if name == "plugin_add" {
                p.plus_badge(15.0, 2.0);
            }
        }
        _ => {
            p.rect(4.0, 4.0, 16.0, 16.0, Some(p.tint(60)), Some((1.2, ink)), 3.0);
        }
    }
}

/// Every icon name, for the gallery test.
pub const ALL: &[&str] = &[
    "isometric",
    "turn_quarter",
    "site_planner",
    "gee_lulc",
    "tilt_more",
    "tilt_less",
    "turn_left",
    "turn_right",
    "orbit",
    "select_item",
    "layer_properties",
    "folder",
    "favorites",
    "home",
    "project_home",
    "drive",
    "xyz",
    "database",
    "delimited",
    "plus",
    "minus",
    "zoom_actual",
    "zoom_layer",
    "move_content",
    "label_item",
    "attribute_table",
    "save_layout",
    "export_image",
    "export_pdf",
    "raise",
    "lower",
    "bring_front",
    "send_back",
    "duplicate",
    "unlock",
    "page_setup",
    "atlas",
    "crs",
    "snapping",
    "select_all",
    "select_invert",
    "data_source",
    "osm",
    "boundaries",
    "check_updates",
    "layer_from_selection",
    "satellite",
    "landscape_3d",
    "add_database",
    "add_delimited",
    "add_gpkg",
    "directions",
    "maneuver_straight",
    "maneuver_slight_right",
    "maneuver_right",
    "maneuver_sharp_right",
    "maneuver_uturn",
    "maneuver_slight_left",
    "maneuver_left",
    "maneuver_sharp_left",
    "maneuver_depart",
    "maneuver_arrive",
    "maneuver_roundabout",
    "maneuver_merge",
    "plugin",
    "plugin_add",
    "extension",
    "explore",
    "pan",
    "zoom_full",
    "zoom_world",
    "zoom_in",
    "zoom_out",
    "zoom_box",
    "prev_extent",
    "next_extent",
    "bookmark",
    "bookmark_new",
    "bookmark_export",
    "bookmark_import",
    "bookmark_update",
    "goto_xy",
    "locate",
    "basemap",
    "add_data",
    "web_data",
    "add_folder",
    "open",
    "select",
    "select_attr",
    "select_loc",
    "clear_sel",
    "zoom_sel",
    "measure",
    "measure_area",
    "identify",
    "message_log",
    "about",
    "help",
    "label",
    "label_off",
    "label_properties",
    "new_map",
    "map",
    "new_layout",
    "auto_layout",
    "local_scene",
    "models_3d",
    "toolbox",
    "tools",
    "geoprocessing",
    "modelbuilder",
    "python",
    "history",
    "calendar",
    "time_slider",
    "time_off",
    "time_first",
    "time_last",
    "time_prev",
    "time_next",
    "time_pause",
    "environments",
    "settings",
    "buffer",
    "clip",
    "erase",
    "intersect",
    "identity",
    "union",
    "symDiff",
    "updatePolygons",
    "split",
    "near",
    "dissolve",
    "hull",
    "centroid",
    "simplify",
    "stats",
    "chart",
    "chart_gallery",
    "point_cloud",
    "colorbar",
    "layout_profile",
    "explode_layers",
    "console",
    "motion",
    "phone",
    "desktop",
    "count",
    "calc_geom",
    "table",
    "field",
    "calculate",
    "def_query",
    "filter",
    "add_group",
    "expand_all",
    "collapse_all",
    "remove_layer",
    "export_map",
    "export",
    "export_layer",
    "web_map",
    "share",
    "print",
    "package",
    "contents",
    "catalog",
    "symbology",
    "transparency",
    "scale_range",
    "save",
    "save_as",
    "new",
    "undo",
    "redo",
    "reload",
    "restore_fill",
    "delete",
    "create",
    "edit",
    "point_tool",
    "line_tool",
    "polygon_tool",
    "vertices",
    "dark",
    "graticule",
    "search",
    "command",
    "pane",
    "pane_right",
    "unique",
    "graduated",
    "proportional",
    "single",
    "eye",
    "close",
    "back",
    "globe_lang",
    "dropdown",
    "chevron_right",
    "chevron_left",
    "chevron_down",
    "run",
    "up",
    "down",
    "replace",
    "replace_all",
    "logo",
    "cambodia",
    "point_layer",
    "line_layer",
    "polygon_layer",
    "sort_geometry",
    "extrusion_base",
    "globe_view",
    "planet",
    "raster_layer",
    "stretch",
    "rgb",
    "classify",
    "relief",
    "dra",
    "bands",
    "resample",
    "brightness",
    "contrast",
    "gamma",
];

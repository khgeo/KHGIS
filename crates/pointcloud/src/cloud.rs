//! A point cloud held column by column: coordinates in the cloud's own projected system (metres),
//! and the attributes drone, SLAM and mobile-mapping sensors record.

use serde::{Deserialize, Serialize};

/// ASPRS classes (LAS 1.4) and the classes KHGIS adds in the user range for street furniture.
pub mod class {
    pub const CREATED: u8 = 0;
    pub const UNCLASSIFIED: u8 = 1;
    pub const GROUND: u8 = 2;
    pub const LOW_VEGETATION: u8 = 3;
    pub const MEDIUM_VEGETATION: u8 = 4;
    pub const HIGH_VEGETATION: u8 = 5;
    pub const BUILDING: u8 = 6;
    pub const NOISE: u8 = 7;
    pub const WATER: u8 = 9;
    pub const ROAD: u8 = 11;
    /// User classes (64 and up in LAS 1.4).
    pub const CURB: u8 = 64;
    pub const MANHOLE: u8 = 65;
    pub const POLE: u8 = 66;

    /// The classes KHGIS names, with their names.
    pub const NAMED: [(u8, &str); 13] = [
        (CREATED, "Never classified"),
        (UNCLASSIFIED, "Unclassified"),
        (GROUND, "Ground"),
        (LOW_VEGETATION, "Low vegetation"),
        (MEDIUM_VEGETATION, "Medium vegetation"),
        (HIGH_VEGETATION, "High vegetation"),
        (BUILDING, "Building"),
        (NOISE, "Noise"),
        (WATER, "Water"),
        (ROAD, "Road surface"),
        (CURB, "Curb"),
        (MANHOLE, "Manhole"),
        (POLE, "Pole"),
    ];

    pub fn name(c: u8) -> String {
        NAMED.iter().find(|(k, _)| *k == c).map_or_else(|| format!("Class {c}"), |(_, n)| (*n).to_string())
    }

    /// Ground of any kind: what a terrain model is made of.
    pub fn is_ground(c: u8) -> bool {
        matches!(c, GROUND | ROAD | CURB | MANHOLE | WATER)
    }

    pub fn is_vegetation(c: u8) -> bool {
        matches!(c, LOW_VEGETATION | MEDIUM_VEGETATION | HIGH_VEGETATION)
    }

    /// The colour the class is drawn in (ASPRS's customary palette).
    pub fn color(c: u8) -> [u8; 3] {
        match c {
            GROUND => [166, 128, 87],
            LOW_VEGETATION => [173, 214, 120],
            MEDIUM_VEGETATION => [92, 176, 72],
            HIGH_VEGETATION => [30, 120, 40],
            BUILDING => [230, 92, 70],
            NOISE => [255, 0, 255],
            WATER => [60, 130, 220],
            ROAD => [90, 90, 96],
            CURB => [250, 210, 40],
            MANHOLE => [0, 200, 220],
            POLE => [140, 60, 220],
            _ => [190, 190, 190],
        }
    }
}

/// What kind of sensor a source came from: it sets the defaults of its processing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Sensor {
    /// Drone LiDAR or photogrammetry: seen from above, sparse walls.
    #[default]
    Drone,
    /// Handheld or backpack SLAM: dense, close range, walls and undersides.
    Slam,
    /// Vehicle mobile mapping: very dense along streets, curbs and manholes visible.
    Mobile,
    /// Terrestrial (static) scanning.
    Terrestrial,
}

impl Sensor {
    pub const ALL: [Sensor; 4] = [Sensor::Drone, Sensor::Slam, Sensor::Mobile, Sensor::Terrestrial];

    pub fn name(self) -> &'static str {
        match self {
            Sensor::Drone => "Drone",
            Sensor::Slam => "SLAM",
            Sensor::Mobile => "Mobile mapping",
            Sensor::Terrestrial => "Terrestrial",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Sensor::Drone => "drone",
            Sensor::Slam => "slam",
            Sensor::Mobile => "mobile",
            Sensor::Terrestrial => "terrestrial",
        }
    }

    pub fn parse(s: &str) -> Option<Sensor> {
        match s.trim().to_ascii_lowercase().as_str() {
            "drone" | "uav" | "aerial" | "als" => Some(Sensor::Drone),
            "slam" | "handheld" | "backpack" => Some(Sensor::Slam),
            "mobile" | "mls" | "mobile mapping" | "vehicle" => Some(Sensor::Mobile),
            "terrestrial" | "tls" | "static" => Some(Sensor::Terrestrial),
            _ => None,
        }
    }
}

/// The cloud. Every column is as long as `x`; `rgb` holds zeros when the sources had no colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointCloud {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    pub intensity: Vec<u16>,
    pub class: Vec<u8>,
    pub return_number: Vec<u8>,
    pub returns: Vec<u8>,
    /// LAS point source id: which source (flight line, scan, drive) each point came from.
    pub source: Vec<u16>,
    pub time: Vec<f64>,
    pub rgb: Vec<[u16; 3]>,
    pub has_rgb: bool,
}

/// One point, for building clouds a point at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub intensity: u16,
    pub class: u8,
    pub return_number: u8,
    pub returns: u8,
    pub source: u16,
    pub time: f64,
    pub rgb: Option<[u16; 3]>,
}

impl PointCloud {
    pub fn with_capacity(n: usize) -> Self {
        PointCloud {
            x: Vec::with_capacity(n),
            y: Vec::with_capacity(n),
            z: Vec::with_capacity(n),
            intensity: Vec::with_capacity(n),
            class: Vec::with_capacity(n),
            return_number: Vec::with_capacity(n),
            returns: Vec::with_capacity(n),
            source: Vec::with_capacity(n),
            time: Vec::with_capacity(n),
            rgb: Vec::with_capacity(n),
            has_rgb: false,
        }
    }

    pub fn len(&self) -> usize {
        self.x.len()
    }

    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    pub fn push(&mut self, p: Point) {
        self.x.push(p.x);
        self.y.push(p.y);
        self.z.push(p.z);
        self.intensity.push(p.intensity);
        self.class.push(p.class);
        self.return_number.push(p.return_number.max(1));
        self.returns.push(p.returns.max(1));
        self.source.push(p.source);
        self.time.push(p.time);
        if let Some(c) = p.rgb {
            self.has_rgb = true;
            self.rgb.push(c);
        } else {
            self.rgb.push([0; 3]);
        }
    }

    pub fn point(&self, i: usize) -> Point {
        Point {
            x: self.x[i],
            y: self.y[i],
            z: self.z[i],
            intensity: self.intensity[i],
            class: self.class[i],
            return_number: self.return_number[i],
            returns: self.returns[i],
            source: self.source[i],
            time: self.time[i],
            rgb: self.has_rgb.then(|| self.rgb[i]),
        }
    }

    /// Appends another cloud.
    pub fn extend(&mut self, o: &PointCloud) {
        self.x.extend_from_slice(&o.x);
        self.y.extend_from_slice(&o.y);
        self.z.extend_from_slice(&o.z);
        self.intensity.extend_from_slice(&o.intensity);
        self.class.extend_from_slice(&o.class);
        self.return_number.extend_from_slice(&o.return_number);
        self.returns.extend_from_slice(&o.returns);
        self.source.extend_from_slice(&o.source);
        self.time.extend_from_slice(&o.time);
        self.rgb.extend_from_slice(&o.rgb);
        self.has_rgb |= o.has_rgb;
    }

    /// The points at `idx`, in that order.
    pub fn subset(&self, idx: &[usize]) -> PointCloud {
        let mut out = PointCloud::with_capacity(idx.len());
        for &i in idx {
            out.x.push(self.x[i]);
            out.y.push(self.y[i]);
            out.z.push(self.z[i]);
            out.intensity.push(self.intensity[i]);
            out.class.push(self.class[i]);
            out.return_number.push(self.return_number[i]);
            out.returns.push(self.returns[i]);
            out.source.push(self.source[i]);
            out.time.push(self.time[i]);
            out.rgb.push(self.rgb[i]);
        }
        out.has_rgb = self.has_rgb;
        out
    }

    /// Keeps the points `keep` says.
    pub fn retain(&mut self, keep: &[bool]) {
        let idx: Vec<usize> = (0..self.len()).filter(|&i| keep[i]).collect();
        *self = self.subset(&idx);
    }

    /// min x, min y, min z, max x, max y, max z (all infinite when empty).
    pub fn bounds(&self) -> [f64; 6] {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for i in 0..self.len() {
            b[0] = b[0].min(self.x[i]);
            b[1] = b[1].min(self.y[i]);
            b[2] = b[2].min(self.z[i]);
            b[3] = b[3].max(self.x[i]);
            b[4] = b[4].max(self.y[i]);
            b[5] = b[5].max(self.z[i]);
        }
        b
    }

    /// Applies a rigid or affine transform: `m` row-major 3×4 (rotation/scale, then translation).
    pub fn transform(&mut self, m: &[[f64; 4]; 3]) {
        for i in 0..self.len() {
            let (x, y, z) = (self.x[i], self.y[i], self.z[i]);
            self.x[i] = m[0][0] * x + m[0][1] * y + m[0][2] * z + m[0][3];
            self.y[i] = m[1][0] * x + m[1][1] * y + m[1][2] * z + m[1][3];
            self.z[i] = m[2][0] * x + m[2][1] * y + m[2][2] * z + m[2][3];
        }
    }

    /// How many points of each class, by class.
    pub fn class_counts(&self) -> Vec<(u8, usize)> {
        let mut n = [0usize; 256];
        for &c in &self.class {
            n[usize::from(c)] += 1;
        }
        n.iter().enumerate().filter(|(_, k)| **k > 0).map(|(c, k)| (c as u8, *k)).collect()
    }
}

/// The identity transform.
pub const IDENTITY: [[f64; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// A transform of a shift and a rotation about the vertical axis (degrees).
pub fn shift_rotate(dx: f64, dy: f64, dz: f64, heading_deg: f64) -> [[f64; 4]; 3] {
    let (s, c) = heading_deg.to_radians().sin_cos();
    [[c, -s, 0.0, dx], [s, c, 0.0, dy], [0.0, 0.0, 1.0, dz]]
}

/// `a` after `b`: applying the result is applying `b`, then `a`.
pub fn compose(a: &[[f64; 4]; 3], b: &[[f64; 4]; 3]) -> [[f64; 4]; 3] {
    let mut out = [[0.0; 4]; 3];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = if c == 3 { a[r][3] } else { 0.0 };
            for k in 0..3 {
                v += a[r][k] * b[k][c];
            }
            out[r][c] = v;
        }
    }
    out
}

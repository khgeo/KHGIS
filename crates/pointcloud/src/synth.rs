//! A made-up street, to try the tools on and test them with: a road between curbs and raised
//! pavements, manhole covers, buildings, trees, lamp posts, a car and a few stray points; seen from
//! a drone (sparse, from above) or from a mapping vehicle (dense, walls and curbs), the vehicle's
//! cloud a little off, as GNSS leaves it. Placed in UTM zone 37N (EPSG:32637), near Makkah.

use crate::{Point, PointCloud};

/// Where the street lies (UTM 37N metres).
pub const ORIGIN: [f64; 3] = [586_000.0, 2_369_000.0, 280.0];
pub const EPSG: u16 = 32637;

/// How the mapping vehicle's cloud is off.
pub const MOBILE_OFFSET: [f64; 3] = [0.35, -0.25, 0.08];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn jitter(&mut self, a: f64) -> f64 {
        (self.next() - 0.5) * 2.0 * a
    }
}

/// The street's buildings: x0, y0, x1, y1, height.
pub const BUILDINGS: [[f64; 5]; 4] =
    [[5.0, 56.0, 25.0, 76.0, 12.0], [35.0, 56.0, 62.0, 73.0, 21.0], [8.0, 2.0, 40.0, 18.0, 9.0], [55.0, 3.0, 92.0, 19.0, 15.0]];
/// Trees: x, y, height.
pub const TREES: [[f64; 3]; 6] =
    [[12.0, 27.0, 7.0], [30.0, 26.5, 8.5], [48.0, 27.0, 6.5], [66.0, 47.5, 9.0], [84.0, 47.0, 7.5], [20.0, 47.5, 8.0]];
pub const POLES: [[f64; 2]; 3] = [[22.0, 29.0], [52.0, 45.2], [80.0, 29.0]];
pub const MANHOLES: [[f64; 2]; 2] = [[30.0, 37.0], [70.0, 34.0]];
const ROAD: (f64, f64) = (31.0, 43.0);
const CURB_STEP: f64 = 0.15;
const WIDTH: f64 = 100.0;
const DEPTH: f64 = 80.0;

fn ground_z(x: f64, y: f64) -> f64 {
    let base = 0.01 * x + 0.004 * y;
    if (ROAD.0..ROAD.1).contains(&y) { base } else { base + CURB_STEP }
}

fn in_building(x: f64, y: f64) -> Option<&'static [f64; 5]> {
    BUILDINGS.iter().find(|b| x >= b[0] && x < b[2] && y >= b[1] && y < b[3])
}

/// The street seen from a mapping vehicle (`mobile`, every `spacing` metres, walls and curbs
/// seen, off by [`MOBILE_OFFSET`]) or from a drone (roofs and ground, no walls).
pub fn street(spacing: f64, mobile: bool, seed: u64) -> PointCloud {
    let s = if spacing.is_finite() && spacing > 0.02 { spacing } else { 0.1 };
    let mut rng = Rng(seed);
    let mut pc = PointCloud::default();
    let source = if mobile { 2 } else { 1 };
    let add = |pc: &mut PointCloud, rng: &mut Rng, x: f64, y: f64, z: f64, intensity: f64, rgb: [u16; 3], returns: u8, ret: u8| {
        let (ox, oy, oz) = if mobile { (MOBILE_OFFSET[0], MOBILE_OFFSET[1], MOBILE_OFFSET[2]) } else { (0.0, 0.0, 0.0) };
        pc.push(Point {
            x: ORIGIN[0] + x + ox,
            y: ORIGIN[1] + y + oy,
            z: ORIGIN[2] + z + oz + rng.jitter(0.008),
            intensity: (intensity + rng.jitter(intensity * 0.08)).clamp(0.0, 65535.0) as u16,
            class: 0,
            return_number: ret,
            returns,
            source,
            time: 0.0,
            rgb: Some(rgb),
        });
    };
    // Ground: road, pavements; nothing under the buildings.
    let mut y = 0.0;
    while y < DEPTH {
        let mut x = 0.0;
        while x < WIDTH {
            let (px, py) = (x + rng.jitter(s * 0.3), y + rng.jitter(s * 0.3));
            // The vehicle sees only the street, not behind the buildings.
            let seen = !mobile || (22.0..52.0).contains(&py);
            if in_building(px, py).is_none() && seen {
                let road = (ROAD.0..ROAD.1).contains(&py);
                let manhole = MANHOLES.iter().any(|m| (px - m[0]).powi(2) + (py - m[1]).powi(2) < 0.35f64.powi(2));
                let (i, c) = if manhole {
                    (5200.0, [70 * 257, 70 * 257, 75 * 257])
                } else if road {
                    (900.0, [55 * 257, 55 * 257, 60 * 257])
                } else {
                    (2600.0, [190 * 257, 180 * 257, 165 * 257])
                };
                add(&mut pc, &mut rng, px, py, ground_z(px, py), i, c, 1, 1);
            }
            x += s;
        }
        y += s;
    }
    // The curbs' faces, for the vehicle.
    if mobile {
        for edge in [ROAD.0, ROAD.1] {
            let mut x = 0.0;
            while x < WIDTH {
                let mut z = 0.02;
                while z < CURB_STEP {
                    add(&mut pc, &mut rng, x, edge, 0.01 * x + 0.004 * edge + z, 2000.0, [150 * 257; 3], 1, 1);
                    z += s * 0.5;
                }
                x += s;
            }
        }
    }
    // Buildings: roofs from above; walls facing the street from the vehicle.
    for b in BUILDINGS {
        let gz = ground_z(b[0], b[1]);
        if !mobile {
            let mut y = b[1];
            while y < b[3] {
                let mut x = b[0];
                while x < b[2] {
                    let (jx, jy, jz) = (rng.jitter(s * 0.3), rng.jitter(s * 0.3), rng.jitter(0.03));
                    add(&mut pc, &mut rng, x + jx, y + jy, gz + b[4] + jz, 1800.0, [170 * 257, 90 * 257, 70 * 257], 1, 1);
                    x += s;
                }
                y += s;
            }
        }
        let wall_y = if b[1] > 40.0 { b[1] } else { b[3] };
        let step = if mobile { s * 1.5 } else { s * 4.0 };
        if mobile || b[4] > 0.0 {
            let mut x = b[0];
            while x < b[2] {
                let mut z = 0.0;
                let top = if mobile { b[4].min(14.0) } else { b[4] };
                while z < top {
                    if mobile || rng.next() < 0.15 {
                        add(&mut pc, &mut rng, x, wall_y, gz + z, 1500.0, [210 * 257, 200 * 257, 180 * 257], 1, 1);
                    }
                    z += step;
                }
                x += step;
            }
        }
    }
    // Trees: a trunk and a round crown that the laser passes through.
    for t in TREES {
        let (tx, ty, h) = (t[0], t[1], t[2]);
        let gz = ground_z(tx, ty);
        let r = 0.3 * h;
        let centre = h - r;
        let mut z = 0.0;
        while z < centre - r * 0.5 {
            for k in 0..6 {
                let a = f64::from(k) / 6.0 * std::f64::consts::TAU;
                add(&mut pc, &mut rng, tx + 0.15 * a.cos(), ty + 0.15 * a.sin(), gz + z, 1200.0, [90 * 257, 70 * 257, 50 * 257], 1, 1);
            }
            z += s * 1.5;
        }
        let n = ((4.0 / 3.0 * std::f64::consts::PI * r.powi(3)) / (s * s * s * 8.0)).clamp(400.0, 40_000.0) as usize;
        for _ in 0..n {
            // A point in the ball: leaves.
            let (mut dx, mut dy, mut dz);
            loop {
                dx = rng.jitter(r);
                dy = rng.jitter(r);
                dz = rng.jitter(r);
                if dx * dx + dy * dy + dz * dz <= r * r {
                    break;
                }
            }
            let ret = if rng.next() < 0.5 { 1 } else { 2 };
            add(&mut pc, &mut rng, tx + dx, ty + dy, gz + centre + dz, 700.0, [60 * 257, 130 * 257, 50 * 257], 3, ret);
        }
    }
    // Lamp posts.
    for p in POLES {
        let gz = ground_z(p[0], p[1]);
        let mut z = 0.0;
        while z < 7.5 {
            for k in 0..8 {
                let a = f64::from(k) / 8.0 * std::f64::consts::TAU;
                add(&mut pc, &mut rng, p[0] + 0.12 * a.cos(), p[1] + 0.12 * a.sin(), gz + z, 3000.0, [120 * 257; 3], 1, 1);
            }
            z += s * if mobile { 0.6 } else { 2.0 };
        }
    }
    // A car on the road.
    let (cx, cy) = (45.0, 34.0);
    let mut x = 0.0;
    while x < 4.5 {
        let mut y = 0.0;
        while y < 1.8 {
            add(&mut pc, &mut rng, cx + x, cy + y, ground_z(cx, cy) + 1.45, 4000.0, [200 * 257, 30 * 257, 30 * 257], 1, 1);
            y += s;
        }
        let mut z = 0.3;
        while z < 1.45 {
            add(&mut pc, &mut rng, cx + x, cy, ground_z(cx, cy) + z, 4000.0, [200 * 257, 30 * 257, 30 * 257], 1, 1);
            z += s;
        }
        x += s;
    }
    // Stray points: birds, dust.
    for k in 0..5 {
        add(&mut pc, &mut rng, 10.0 + 17.0 * f64::from(k), 30.0 + 5.0 * f64::from(k % 3), 45.0 + 3.0 * f64::from(k), 100.0, [0; 3], 1, 1);
    }
    pc
}

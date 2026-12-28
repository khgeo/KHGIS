//! What faces are made of: brick, tiles, wood, glass and the like, each a small square of pattern
//! made here once and laid over a face at its true size, and any plain colour.

use std::sync::OnceLock;

/// A material: its name, its mean colour, how many metres its square covers and how solid it is.
pub(crate) struct Stuff {
    pub name: &'static str,
    pub color: [u8; 3],
    pub size: f32,
    pub solid: f32,
    pattern: Pattern,
}

#[derive(Clone, Copy)]
enum Pattern {
    Plain,
    /// Fine grain, by how much.
    Grain(f32),
    /// Bricks: how many across and up, and the mortar's colour.
    Brick(i32, i32, [u8; 3]),
    /// Rounded tiles in rows.
    Tiles(i32, i32),
    /// Ribs of a metal sheet.
    Ribs(i32),
    /// Boards side by side.
    Boards(i32),
    /// Slabs with joints.
    Slabs(i32, [u8; 3]),
    Grass,
    Water,
    Thatch,
}

const fn stuff(name: &'static str, color: [u8; 3], size: f32, solid: f32, pattern: Pattern) -> Stuff {
    Stuff { name, color, size, solid, pattern }
}

/// In the order shown; a face's paint is its place here, from 1.
pub(crate) const ALL: [Stuff; 24] = [
    stuff("White Plaster", [243, 241, 236], 2.0, 1.0, Pattern::Grain(0.03)),
    stuff("Cream Plaster", [240, 221, 176], 2.0, 1.0, Pattern::Grain(0.03)),
    stuff("Yellow Ochre", [226, 176, 88], 2.0, 1.0, Pattern::Grain(0.05)),
    stuff("Concrete", [176, 176, 172], 2.0, 1.0, Pattern::Grain(0.09)),
    stuff("Red Brick", [168, 84, 62], 0.88, 1.0, Pattern::Brick(4, 10, [205, 196, 184])),
    stuff("Laterite", [142, 74, 48], 1.6, 1.0, Pattern::Brick(4, 6, [96, 52, 38])),
    stuff("Sandstone", [196, 178, 146], 1.8, 1.0, Pattern::Brick(3, 5, [160, 142, 114])),
    stuff("Red Clay Tiles", [170, 82, 58], 1.2, 1.0, Pattern::Tiles(6, 5)),
    stuff("Golden Tiles", [214, 150, 44], 1.2, 1.0, Pattern::Tiles(6, 5)),
    stuff("Green Tiles", [52, 124, 82], 1.2, 1.0, Pattern::Tiles(6, 5)),
    stuff("Blue Metal Sheet", [66, 112, 168], 1.0, 1.0, Pattern::Ribs(5)),
    stuff("Zinc Sheet", [184, 190, 196], 1.0, 1.0, Pattern::Ribs(10)),
    stuff("Thatch", [172, 140, 88], 1.0, 1.0, Pattern::Thatch),
    stuff("Light Wood", [196, 152, 100], 1.2, 1.0, Pattern::Boards(6)),
    stuff("Dark Wood", [110, 72, 46], 1.2, 1.0, Pattern::Boards(6)),
    stuff("White Paint", [250, 250, 248], 1.0, 1.0, Pattern::Plain),
    stuff("Glass", [150, 196, 214], 1.0, 0.42, Pattern::Plain),
    stuff("Floor Tiles", [222, 214, 200], 1.2, 1.0, Pattern::Slabs(2, [178, 168, 152])),
    stuff("Paving", [188, 172, 158], 1.2, 1.0, Pattern::Brick(4, 8, [150, 138, 126])),
    stuff("Asphalt", [84, 86, 90], 2.0, 1.0, Pattern::Grain(0.16)),
    stuff("Grass", [112, 150, 74], 2.0, 1.0, Pattern::Grass),
    stuff("Soil", [146, 108, 74], 2.0, 1.0, Pattern::Grain(0.2)),
    stuff("Sand", [222, 200, 154], 2.0, 1.0, Pattern::Grain(0.1)),
    stuff("Water", [74, 134, 164], 3.0, 0.72, Pattern::Water),
];

pub(crate) const WALL: [u8; 3] = [240, 238, 230];
/// Paints from here on are plain colours.
const COLOR: u32 = 0x0100_0000;

/// The paint of a material by its English name.
pub(crate) fn named(name: &str) -> u32 {
    ALL.iter().position(|s| s.name == name).map_or(0, |k| k as u32 + 1)
}

pub(crate) fn of_color([r, g, b]: [u8; 3]) -> u32 {
    COLOR | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

pub(crate) fn get(paint: u32) -> Option<&'static Stuff> {
    ALL.get(paint.checked_sub(1)? as usize)
}

/// A paint's colour, over all of it.
pub(crate) fn color(paint: u32) -> [u8; 3] {
    match get(paint) {
        Some(s) => s.color,
        None if paint >= COLOR => [(paint >> 16) as u8, (paint >> 8) as u8, paint as u8],
        None => WALL,
    }
}

pub(crate) fn solid(paint: u32) -> f32 {
    get(paint).map_or(1.0, |s| s.solid)
}

/// The side of a pattern's square, in pixels.
const SIDE: usize = 128;

/// A pattern at its full size and at each half of it, to be looked at from any distance.
pub(crate) struct Cloth {
    /// Metres the square covers.
    pub size: f32,
    levels: Vec<(usize, Vec<[u8; 3]>)>,
}

impl Cloth {
    /// `side` is a power of two.
    pub(crate) fn new(size: f32, side: usize, whole: Vec<[u8; 3]>) -> Cloth {
        let mut levels = vec![(side, whole)];
        while let Some((n, of)) = levels.last().filter(|l| l.0 > 1) {
            let h = n / 2;
            let half = (0..h * h)
                .map(|i| {
                    let (x, y) = (i % h * 2, i / h * 2);
                    let four = [of[y * n + x], of[y * n + x + 1], of[(y + 1) * n + x], of[(y + 1) * n + x + 1]];
                    [0, 1, 2].map(|c| (four.iter().map(|p| u32::from(p[c])).sum::<u32>() / 4) as u8)
                })
                .collect();
            levels.push((h, half));
        }
        Cloth { size, levels }
    }

    /// It as it was made, and its side in pixels.
    pub(crate) fn whole(&self) -> (usize, &[[u8; 3]]) {
        (self.levels[0].0, &self.levels[0].1)
    }

    /// The level to use where a pixel covers so many metres.
    pub(crate) fn level(&self, metres: f32) -> usize {
        let texel = self.size / self.levels[0].0 as f32;
        (metres / texel).max(1.0).log2().round().min(self.levels.len() as f32 - 1.0) as usize
    }

    /// Its colour at a place in metres, across and up.
    pub(crate) fn at(&self, level: usize, u: f32, v: f32) -> [u8; 3] {
        let (n, of) = &self.levels[level];
        let place = |w: f32| ((w / self.size).rem_euclid(1.0) * *n as f32) as usize % n;
        of[(n - 1 - place(v)) * n + place(u)]
    }
}

/// A material's pattern, made the first time it is asked for; none for what is plain.
pub(crate) fn cloth(paint: u32) -> Option<&'static Cloth> {
    static MADE: [OnceLock<Cloth>; ALL.len()] = [const { OnceLock::new() }; ALL.len()];
    let s = get(paint)?;
    if matches!(s.pattern, Pattern::Plain) {
        return None;
    }
    Some(MADE[paint as usize - 1].get_or_init(|| Cloth::new(s.size, SIDE, weave(s))))
}

/// A number from 0 to 1 that is always the same for a place.
fn chance(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ seed.wrapping_mul(1_274_126_177)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Smooth chance over cells `cell` pixels wide, that meets itself at the square's edges.
fn cloud(x: usize, y: usize, cell: usize, seed: i32) -> f32 {
    let n = (SIDE / cell) as i32;
    let (cx, cy) = ((x / cell) as i32, (y / cell) as i32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease((x % cell) as f32 / cell as f32), ease((y % cell) as f32 / cell as f32));
    let c = |i: i32, j: i32| chance((cx + i) % n, (cy + j) % n, seed);
    let (a, b) = (c(0, 0) * (1.0 - fx) + c(1, 0) * fx, c(0, 1) * (1.0 - fx) + c(1, 1) * fx);
    a * (1.0 - fy) + b * fy
}

fn weave(s: &Stuff) -> Vec<[u8; 3]> {
    let lit = |c: [u8; 3], k: f32| c.map(|v| (f32::from(v) * k).clamp(0.0, 255.0) as u8);
    let n = SIDE as i32;
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let (px, py) = (x as i32, y as i32);
            let grain = chance(px, py, 7) - 0.5;
            let soft = cloud(x, y, 16, 3) - 0.5;
            match s.pattern {
                Pattern::Plain => s.color,
                Pattern::Grain(k) => lit(s.color, 1.0 + grain * k + soft * k),
                Pattern::Brick(across, up, joint) => {
                    let (h, row) = (n as f32 / up as f32, py * up / n);
                    let w = n as f32 / across as f32;
                    let shift = if row % 2 == 1 { w / 2.0 } else { 0.0 };
                    let u = (px as f32 + shift).rem_euclid(n as f32);
                    let col = (u / w) as i32;
                    let (dx, dy) = (u - col as f32 * w, py as f32 - row as f32 * h);
                    if dx < 1.6 || dy < 1.6 {
                        lit(joint, 1.0 + grain * 0.1)
                    } else {
                        lit(s.color, 0.86 + 0.28 * chance(col, row, 5) + grain * 0.12)
                    }
                }
                Pattern::Tiles(across, up) => {
                    let (w, h) = (n as f32 / across as f32, n as f32 / up as f32);
                    let row = (py as f32 / h) as i32;
                    let shift = if row % 2 == 1 { w / 2.0 } else { 0.0 };
                    let u = (px as f32 + shift).rem_euclid(n as f32);
                    let col = (u / w) as i32;
                    let (dx, dy) = ((u / w).fract() - 0.5, (py as f32 / h).fract());
                    // Each hangs over the one below: darkest just under its foot.
                    let round = 1.08 - dx * dx * 1.5;
                    let under = if dy < 0.14 { 0.62 + dy * 2.0 } else { 0.94 + dy * 0.1 };
                    lit(s.color, round * under * (0.9 + 0.2 * chance(col, row, 9)))
                }
                Pattern::Ribs(k) => {
                    let d = (px as f32 * k as f32 / n as f32).fract();
                    lit(
                        s.color,
                        if d < 0.14 {
                            1.18
                        } else if d < 0.26 {
                            0.72
                        } else {
                            0.98 + soft * 0.05
                        },
                    )
                }
                Pattern::Boards(k) => {
                    let (board, d) = (py * k / n, (py as f32 * k as f32 / n as f32).fract());
                    let line = cloud((x / 2 + (board * 37) as usize) % SIDE, y, 4, 11) - 0.5;
                    if d < 0.07 { lit(s.color, 0.55) } else { lit(s.color, 0.9 + 0.2 * chance(board, 0, 13) + line * 0.22) }
                }
                Pattern::Slabs(k, joint) => {
                    let w = n / k;
                    if px % w < 2 || py % w < 2 { joint } else { lit(s.color, 0.97 + 0.06 * chance(px / w, py / w, 2) + soft * 0.05) }
                }
                Pattern::Grass => {
                    let tuft = cloud(x, y, 4, 21) - 0.5;
                    let c = lit(s.color, 1.0 + tuft * 0.5 + soft * 0.3 + grain * 0.2);
                    [(f32::from(c[0]) * (1.0 + soft * 0.3)).min(255.0) as u8, c[1], c[2]]
                }
                Pattern::Water => lit(s.color, 1.0 + (cloud(x, y, 32, 4) - 0.5) * 0.2 + (cloud(x, y, 8, 6) - 0.5) * 0.12),
                Pattern::Thatch => {
                    let row = (py as f32 * 4.0 / n as f32).fract();
                    let straw = chance(px, py / 24, 17) - 0.5;
                    lit(s.color, 0.8 + row * 0.3 + straw * 0.35)
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_keep_their_mean_colour_and_repeat() {
        for (k, s) in ALL.iter().enumerate() {
            let paint = k as u32 + 1;
            assert_eq!(named(s.name), paint);
            let Some(c) = cloth(paint) else { continue };
            let far = c.at(c.level(1e4), 0.3, 0.3);
            assert!((0..3).all(|i| (i32::from(far[i]) - i32::from(s.color[i])).abs() < 34), "{} {far:?}", s.name);
            assert_eq!(c.at(0, 0.1, 0.2), c.at(0, 0.1 + c.size * 3.0, 0.2 - c.size * 2.0));
        }
        assert_eq!(color(of_color([1, 2, 3])), [1, 2, 3]);
        assert!(cloth(0).is_none() && color(0) == WALL && solid(named("Glass")) < 1.0);
    }
}

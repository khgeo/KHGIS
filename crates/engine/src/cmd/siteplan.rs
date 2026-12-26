//! Site Planner: a TestFit-style test fit of a site drawn or picked on the map, as land lots (a
//! ring road with its markings, streets, blocks, numbered lots, a 3D house and a tree on each) or
//! as a car park (aisles, stalls at an angle, accessible and EV stalls by the entrance, parked
//! cars), with the counts by parcel. Run again, it replaces its layers, so a site edited on the map
//! is planned afresh (the Site Planner panel does it as the site changes).
//!
//! It is drawn in one of the [`Look`]s of an architect's site analysis sheets: a toy town (bright
//! toy houses, round trees and cars on a play mat), a master plan, a figure ground, a program by
//! block and a site location with the site picked out in orange. [`preview`] plans an outline
//! that is still being drawn or moved, for the panel's live preview, without making layers.
//!
//! The geometry is [`rustgis_analysis::siteplan`]'s, in metres: a layer in a projected system is
//! planned in its own units; one in longitude/latitude on a local plane around the site's middle
//! (close within a site's few kilometres). Each feature's polygon (each part of a multipart one) is
//! a parcel, planned on its own; the selection and definition query pick which.

use rustgis_analysis::siteplan::{self, LotsParams, ParkParams, Poly};
use rustgis_data::{Dataset, Date, Field, FieldType, Geometry, GeometryType, Value as Attr};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The largest parcel planned as lots, and as a car park (square metres): past these the plan
/// would take many seconds (a district's worth of lots); a smaller site is planned instead.
const MAX_LOTS_AREA: f64 = 4_000_000.0;
const MAX_PARKING_AREA: f64 = 1_000_000.0;
/// The largest outline [`preview`] plans as it is drawn (square metres): it is planned every
/// time the pointer moves, so it stays within a frame's time.
pub const MAX_PREVIEW_AREA: f64 = 600_000.0;
/// The most parcels one run plans.
const MAX_PARCELS: usize = 200;
/// A toy town's houses take turns of this many roof colours.
const ROOF_TURNS: usize = 5;
/// The house types a plan builds.
pub const HOUSE_TYPES: [&str; 4] = ["villa", "house", "shophouse", "stilt house"];

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("site.plan", "Site Planner", "Analyze › Workflows", plan)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": polygons (the site: each polygon a parcel; the selection, if any, picks which), "mode"?: "lots"|"parking" (lots by default), "look"?: "toy"|"masterPlan"|"figureGround"|"program"|"siteLocation" (how the plan is drawn; toy by default), "road"?: metres (a road's width with its sidewalks; 8), "lotWidth"?: metres along the street (10), "lotDepth"?: metres from the street (20), "blockLots"?: lots along a block before a cross street (10), "ringRoad"?: bool (a road all round inside the edge; true), "angle"?: degrees clockwise from north the streets run, or "auto" (the site's longest side), "setback"?: metres a house stands back from its street (3), "houseWidth"?: metres (7), "houseDepth"?: metres (11), "houseType"?: "villa"|"house"|"shophouse"|"stilt house" (villa), "floors"?: 1 to 10 (2), "trees"?: bool (a tree by each house; true), "markings"?: bool (the streets' centre lines; true), "stallWidth"?: metres (2.5), "stallLength"?: metres (5), "stallAngle"?: 90|60|45 (90), "aisle"?: metres (6 at 90°, 5 at 60°, 4 at 45°), "edge"?: metres of planting along the site's edge (1.5), "orientation"?: degrees the aisles run, or "auto" (the way that holds the most stalls), "entrance"?: [lon, lat] or [x, y] in the layer's system (accessible and EV stalls nearest it; the middle of the longest side), "accessible"?: stalls (one for each 25), "ev"?: share of stalls with EV charging, 0 to 1 (0.05), "cars"?: share of stalls with a parked car, 0 to 1 (0.6), "seed"?: number, "name"?: the new layers' first word (the site's name)} → the layers made and the counts by parcel"#),
        C::new("site.look", "Site Plan Look", "Analyze › Workflows", look)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": the site's polygons, "look": "toy"|"masterPlan"|"figureGround"|"program"|"siteLocation", "name"?: the plan's layers' first word (the site's name)} → the plan's layers drawn the new way"#),
        C::new("site.shape", "Shape Site", "Analyze › Workflows", shape)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": polygons (the selected ones, else all), "op": "offset"|"round"|"square"|"smooth"|"simplify", "distance"?: metres (offset: out, negative in; round: the corners' radius; simplify: how far a point may stray; 5), "angle"?: degrees (square: corners within this of a right angle are squared; 15)} → the features reshaped, as one edit"#),
    ]
}

/// How a plan is drawn: the looks of an architect's site analysis sheets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Bright toy houses with coloured roofs, round trees and toy cars on a play mat, the roads
    /// with white markings.
    Toy,
    /// Pale greens, white roads and buildings, the site's edge dashed orange.
    MasterPlan,
    /// The buildings black on white, nothing else.
    FigureGround,
    /// The lots coloured by block, as a plan of uses.
    Program,
    /// Quiet greys and greens with the site filled orange and named in a pill.
    SiteLocation,
}

/// A look's colours (`#RRGGBB` or `#RRGGBBAA`).
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub road: &'static str,
    pub road_edge: &'static str,
    /// The roads' centre lines; `None`: none drawn.
    pub marking: Option<&'static str>,
    pub lot: &'static str,
    pub lot_edge: &'static str,
    pub green: &'static str,
    pub drive: &'static str,
    pub walls: &'static str,
    /// The roofs, taken in turn house by house.
    pub roofs: &'static [&'static str],
    pub tree: &'static str,
    pub car: &'static str,
    /// The site's outline, its width (points) and dashes.
    pub site: &'static str,
    pub site_width: f64,
    pub site_dash: Option<[f64; 2]>,
    /// The site's fill; `None`: none.
    pub site_fill: Option<&'static str>,
    /// The lots by block (a program); empty: all in the lot colour.
    pub blocks: &'static [&'static str],
}

impl Look {
    pub const ALL: [Look; 5] = [Look::Toy, Look::MasterPlan, Look::FigureGround, Look::Program, Look::SiteLocation];

    pub fn id(self) -> &'static str {
        match self {
            Look::Toy => "toy",
            Look::MasterPlan => "masterPlan",
            Look::FigureGround => "figureGround",
            Look::Program => "program",
            Look::SiteLocation => "siteLocation",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Look::Toy => "Toy Town",
            Look::MasterPlan => "Master Plan",
            Look::FigureGround => "Figure Ground",
            Look::Program => "Program",
            Look::SiteLocation => "Site Location",
        }
    }

    pub fn parse(s: &str) -> Option<Look> {
        let s = s.trim().to_ascii_lowercase().replace([' ', '-', '_'], "");
        Look::ALL.into_iter().find(|l| l.id().eq_ignore_ascii_case(&s) || l.label().to_ascii_lowercase().replace(' ', "") == s)
    }

    pub fn palette(self) -> Palette {
        match self {
            Look::Toy => Palette {
                road: "#474D57",
                road_edge: "#ECE6D6",
                marking: Some("#FFFFFF"),
                lot: "#86C56E",
                lot_edge: "#F4F8EC",
                green: "#A8DA8C",
                drive: "#4E545E",
                walls: "#FFFDF7",
                roofs: &["#E2533D", "#3B7DD8", "#F2B233", "#2BAA96", "#F07A2E"],
                tree: "#58AB46",
                car: "#E2533D",
                site: "#F07A2E",
                site_width: 2.5,
                site_dash: None,
                site_fill: None,
                blocks: &[],
            },
            Look::MasterPlan => Palette {
                road: "#FFFFFF",
                road_edge: "#C9CFC3",
                marking: None,
                lot: "#E3EDD3",
                lot_edge: "#FFFFFF",
                green: "#BCDDA3",
                drive: "#F4F4F2",
                walls: "#FFFFFF",
                roofs: &["#ECEDEA"],
                tree: "#8DBF6A",
                car: "#9AA3AD",
                site: "#F07A2E",
                site_width: 3.0,
                site_dash: Some([6.0, 3.0]),
                site_fill: None,
                blocks: &[],
            },
            Look::FigureGround => Palette {
                road: "#FFFFFF",
                road_edge: "#FFFFFF",
                marking: None,
                lot: "#FFFFFF",
                lot_edge: "#E4E4E4",
                green: "#FFFFFF",
                drive: "#FFFFFF",
                walls: "#1B1B1B",
                roofs: &["#1B1B1B"],
                tree: "#CFCFCF",
                car: "#BDBDBD",
                site: "#1B1B1B",
                site_width: 2.0,
                site_dash: Some([4.0, 3.0]),
                site_fill: None,
                blocks: &[],
            },
            Look::Program => Palette {
                road: "#E9E9E6",
                road_edge: "#FFFFFF",
                marking: None,
                lot: "#F7DC7A",
                lot_edge: "#FFFFFF",
                green: "#A9D18E",
                drive: "#E9E9E6",
                walls: "#FFFFFF",
                roofs: &["#FFFFFF"],
                tree: "#7FB65A",
                car: "#8E99A4",
                site: "#333333",
                site_width: 2.0,
                site_dash: None,
                site_fill: None,
                blocks: &["#F7DC7A", "#F4B183", "#9DC3E6", "#C5A3D9", "#F8CBAD", "#B4D99A"],
            },
            Look::SiteLocation => Palette {
                road: "#D5D8DC",
                road_edge: "#FFFFFF",
                marking: None,
                lot: "#E6E8E3",
                lot_edge: "#FFFFFF",
                green: "#C9DDB8",
                drive: "#D5D8DC",
                walls: "#FFFFFF",
                roofs: &["#F5F5F2"],
                tree: "#9CC27E",
                car: "#A0A7AF",
                site: "#F07A2E",
                site_width: 3.0,
                site_dash: None,
                site_fill: Some("#F07A2E40"),
                blocks: &[],
            },
        }
    }
}

/// A local plane around `o` in metres (longitude/latitude), or the layer's own units.
pub(super) struct Plane {
    o: Coord,
    kx: f64,
    ky: f64,
}

impl Plane {
    /// The plane for `parts`: in their own units, or in metres around their middle.
    pub(super) fn around(parts: &[Vec<Vec<Coord>>], own: bool) -> Plane {
        let all: Vec<Coord> = parts.iter().flatten().flatten().copied().filter(|c| c.is_finite()).collect();
        let n = all.len().max(1) as f64;
        let mid = Coord::new(all.iter().map(|c| c.x).sum::<f64>() / n, all.iter().map(|c| c.y).sum::<f64>() / n);
        if own {
            Plane { o: mid, kx: 1.0, ky: 1.0 }
        } else {
            let k = 111_320.0;
            Plane { o: mid, kx: k * mid.y.to_radians().cos().max(1e-6), ky: k }
        }
    }
    pub(super) fn to(&self, c: Coord) -> [f64; 2] {
        [(c.x - self.o.x) * self.kx, (c.y - self.o.y) * self.ky]
    }
    pub(super) fn back(&self, p: [f64; 2]) -> Coord {
        Coord::new(self.o.x + p[0] / self.kx, self.o.y + p[1] / self.ky)
    }
    fn ring(&self, r: &[[f64; 2]]) -> Vec<Coord> {
        let mut ring: Vec<Coord> = r.iter().map(|q| self.back(*q)).collect();
        if let (Some(a), Some(z)) = (ring.first().copied(), ring.last().copied())
            && a != z
        {
            ring.push(a);
        }
        ring
    }
    pub(super) fn poly(&self, p: &[siteplan::Ring]) -> Vec<Vec<Coord>> {
        p.iter().map(|r| self.ring(r)).collect()
    }
    fn sites(&self, parts: &[Vec<Vec<Coord>>]) -> Vec<Vec<Poly>> {
        parts.iter().map(|poly| vec![poly.iter().map(|r| r.iter().map(|c| self.to(*c)).collect()).collect()]).collect()
    }
}

/// Mulberry32, so a seed parks the same cars.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

pub(super) fn area(polys: &[Poly]) -> f64 {
    polys
        .iter()
        .map(|p| {
            p.iter()
                .enumerate()
                .map(|(i, r)| {
                    let n = r.len();
                    let a2: f64 = (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum();
                    if i == 0 { a2.abs() / 2.0 } else { -a2.abs() / 2.0 }
                })
                .sum::<f64>()
        })
        .sum()
}

/// The build-up animation's day for step `n` (the time slider shows the plan growing).
fn day(n: i64) -> Attr {
    Date::from_ymd(2026, 1, 1).and_then(|d| Date::from_days(i64::from(d.days()) + n)).map_or(Attr::Null, Attr::Date)
}

/// What `site.plan`'s parameters ask for.
struct Opts {
    parking: bool,
    look: Look,
    lots: LotsParams,
    park: ParkParams,
    house_type: String,
    floors: f64,
    trees: bool,
    markings: bool,
    cars: f64,
    seed: u32,
}

fn opts(p: &Value) -> Result<Opts, String> {
    let parking = match ps(p, "mode").unwrap_or("lots") {
        "lots" => false,
        "parking" => true,
        m => return Err(format!("mode is lots or parking, not {m}")),
    };
    let look = match ps(p, "look") {
        None => Look::Toy,
        Some(l) => Look::parse(l).ok_or_else(|| format!("look is toy, masterPlan, figureGround, program or siteLocation, not {l}"))?,
    };
    let num = |k: &str, lo: f64, hi: f64, d: f64| -> Result<f64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(v) => v.as_f64().filter(|x| x.is_finite() && (lo..=hi).contains(x)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
        }
    };
    let auto = |k: &str| -> Result<Option<f64>, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(a)) if a.eq_ignore_ascii_case("auto") => Ok(None),
            Some(v) => {
                v.as_f64().filter(|x| x.is_finite()).map(|x| Some(x.rem_euclid(180.0))).ok_or_else(|| format!("{k} is degrees or \"auto\""))
            }
        }
    };
    let house_type = ps(p, "houseType").unwrap_or("villa").to_string();
    let lots = LotsParams {
        road: num("road", 2.0, 60.0, 8.0)?,
        lot_width: num("lotWidth", 3.0, 500.0, 10.0)?,
        lot_depth: num("lotDepth", 5.0, 500.0, 20.0)?,
        block_lots: num("blockLots", 1.0, 200.0, 10.0)? as usize,
        ring_road: b(p, "ringRoad").unwrap_or(true),
        angle: auto("angle")?,
        setback: num("setback", 0.0, 100.0, 3.0)?,
        house_width: num("houseWidth", 3.0, 200.0, 7.0)?,
        house_depth: num("houseDepth", 3.0, 200.0, 11.0)?,
    };
    let stall_angle = num("stallAngle", 30.0, 90.0, 90.0)?;
    let default_aisle = if stall_angle >= 75.0 {
        6.0
    } else if stall_angle >= 52.0 {
        5.0
    } else {
        4.0
    };
    let park = ParkParams {
        stall_width: num("stallWidth", 1.5, 6.0, 2.5)?,
        stall_length: num("stallLength", 3.0, 20.0, 5.0)?,
        aisle: num("aisle", 2.5, 20.0, default_aisle)?,
        stall_angle,
        setback: num("edge", 0.0, 50.0, 1.5)?,
        orientation: auto("orientation")?,
        entrance: None,
        accessible: match p.get("accessible") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_u64().filter(|n| *n <= 100_000).ok_or("accessible is a number of stalls")? as usize),
        },
        ev_share: num("ev", 0.0, 1.0, 0.05)?,
    };
    Ok(Opts {
        parking,
        look,
        lots,
        park,
        house_type,
        floors: num("floors", 1.0, 10.0, 2.0)?.round(),
        trees: b(p, "trees").unwrap_or(true),
        markings: b(p, "markings").unwrap_or(true),
        cars: num("cars", 0.0, 1.0, 0.6)?,
        seed: f(p, "seed").map_or(7, |v| v.clamp(0.0, f64::from(u32::MAX)) as u32),
    })
}

/// A parcel's plan: its lots, or its car park.
enum Planned {
    Lots(siteplan::LotsPlan),
    Park(siteplan::ParkPlan),
}

/// Plans each of `sites` (in the plane), looking at Cancel between them.
fn compute(sites: &[Vec<Poly>], o: &Opts, park: &ParkParams) -> Result<Vec<Planned>, String> {
    let mut out = Vec::with_capacity(sites.len());
    for site in sites {
        rustgis_data::progress::check().map_err(|e| e.to_string())?;
        out.push(if o.parking {
            Planned::Park(siteplan::plan_parking(site, park))
        } else {
            Planned::Lots(siteplan::plan_lots(site, &o.lots))
        });
    }
    Ok(out)
}

/// The stalls with a parked car, the seed's way.
fn parked(stalls: &[siteplan::Stall], share: f64, rng: &mut Rng) -> Vec<bool> {
    stalls.iter().map(|st| st.kind == siteplan::StallKind::Standard && rng.next() < share).collect()
}

/// The parcels' counts, and all of them together.
fn counts(sites: &[Vec<Poly>], plans: &[Planned]) -> (Vec<Value>, Value) {
    let mut counts = Vec::new();
    for (i, (site, pl)) in sites.iter().zip(plans).enumerate() {
        let parcel = i as i64 + 1;
        counts.push(match pl {
            Planned::Park(pl) => {
                let mut by_kind = [0usize; 3];
                for st in &pl.stalls {
                    by_kind[st.kind as usize] += 1;
                }
                json!({
                    "parcel": parcel, "stalls": pl.stalls.len(), "standard": by_kind[0], "accessible": by_kind[1], "ev": by_kind[2],
                    "orientation": pl.orientation, "area": area(site),
                })
            }
            Planned::Lots(pl) => {
                let (site_a, roads_a, open_a) = (area(site), area(&pl.roads), area(&pl.open));
                let lots_a: f64 = pl.lots.iter().map(|l| l.area).sum();
                json!({
                    "parcel": parcel, "lots": pl.lots.len(), "houses": pl.houses.len(), "blocks": pl.blocks, "angle": pl.angle,
                    "area": site_a, "lotArea": lots_a, "roadArea": roads_a, "greenArea": open_a,
                    "averageLot": if pl.lots.is_empty() { 0.0 } else { lots_a / pl.lots.len() as f64 },
                })
            }
        });
    }
    let total = |k: &str| counts.iter().map(|c| c[k].as_u64().unwrap_or(0)).sum::<u64>();
    let area: f64 = counts.iter().map(|c| c["area"].as_f64().unwrap_or(0.0)).sum();
    let totals = if plans.iter().any(|p| matches!(p, Planned::Park(_))) {
        json!({"stalls": total("stalls"), "standard": total("standard"), "accessible": total("accessible"), "ev": total("ev"), "area": area})
    } else {
        json!({"lots": total("lots"), "houses": total("houses"), "blocks": total("blocks"), "area": area})
    };
    (counts, totals)
}

/// What a piece of a [`Preview`]'s ground is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Road,
    Green,
    Lot,
    Drive,
    Planting,
}

/// A house of a [`Preview`]: its footprint (longitude/latitude), how high its walls stand and its
/// roof rises (metres), whether the roof is hipped (else gabled), its roof's colour turn and its
/// block.
#[derive(Clone, Debug)]
pub struct PreviewHouse {
    pub ring: Vec<Coord>,
    pub walls: f64,
    pub roof: f64,
    pub hip: bool,
    pub turn: usize,
    pub block: usize,
}

/// A plan of an outline still being drawn or moved, in longitude/latitude: what the live
/// preview draws.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub parking: bool,
    /// The ground, bottom up: roads or drive, green, then lots (each with its block).
    pub ground: Vec<(Ground, usize, Vec<Vec<Coord>>)>,
    /// The road markings.
    pub lanes: Vec<Vec<Coord>>,
    pub houses: Vec<PreviewHouse>,
    pub trees: Vec<Coord>,
    /// The stalls and their kind (standard, accessible, ev).
    pub stalls: Vec<(Vec<Coord>, &'static str)>,
    /// The parked cars and the way each faces (degrees clockwise from north).
    pub cars: Vec<(Coord, f64)>,
    /// The counts: lots, houses and blocks, or stalls by kind, and the area in square metres.
    pub totals: Value,
}

/// How high a house of `kind` with `floors` stands: its walls and its roof (metres), and whether
/// its roof is hipped.
pub fn house_height(kind: &str, floors: f64, width: f64) -> (f64, f64, bool) {
    let types = rustgis_map::roof::khmer_building_types();
    let t = types.iter().find(|t| t.names.iter().any(|n| n.eq_ignore_ascii_case(kind)));
    let fh = t.and_then(|t| t.floor_height).unwrap_or(3.2);
    let base = t.and_then(|t| t.base).unwrap_or(0.0);
    let pitch = t.and_then(|t| t.pitch).unwrap_or(30.0);
    let hip = t.and_then(|t| t.roof) == Some(rustgis_map::roof::RoofShape::Hip);
    (base + floors * fh, (width / 2.0) * pitch.to_radians().tan(), hip)
}

/// Plans `polygons` (each a parcel's rings in longitude/latitude) with `site.plan`'s parameters,
/// for the live preview: no layer is made. An outline past [`MAX_PREVIEW_AREA`] is refused.
pub fn preview(polygons: &[Vec<Vec<Coord>>], p: &Value) -> Result<Preview, String> {
    let o = opts(p)?;
    let parts: Vec<Vec<Vec<Coord>>> =
        polygons.iter().filter(|q| q.first().is_some_and(|r| r.iter().filter(|c| c.is_finite()).count() >= 3)).cloned().collect();
    if parts.is_empty() {
        return Err("an outline of three points or more".into());
    }
    let plane = Plane::around(&parts, false);
    let sites = plane.sites(&parts);
    let big: f64 = sites.iter().map(Vec::as_slice).map(area).sum();
    if big > MAX_PREVIEW_AREA {
        return Err(format!("{:.0} ha is too big to plan as it is drawn", big / 10_000.0));
    }
    let plans = compute(&sites, &o, &o.park)?;
    let (_, totals) = counts(&sites, &plans);
    let mut out = Preview { parking: o.parking, totals, ..Preview::default() };
    let mut rng = Rng(o.seed);
    let (walls, roof, hip) = house_height(&o.house_type, o.floors, o.lots.house_width);
    for pl in &plans {
        match pl {
            Planned::Lots(pl) => {
                out.ground.extend(pl.roads.iter().map(|q| (Ground::Road, 0, plane.poly(q))));
                out.ground.extend(pl.open.iter().map(|q| (Ground::Green, 0, plane.poly(q))));
                out.ground.extend(pl.lots.iter().map(|l| (Ground::Lot, l.block, plane.poly(&l.poly))));
                if o.markings {
                    out.lanes.extend(pl.lanes.iter().map(|l| l.iter().map(|q| plane.back(*q)).collect()));
                }
                for h in &pl.houses {
                    let block = pl.lots.get(h.lot).map_or(0, |l| l.block);
                    out.houses.push(PreviewHouse { ring: plane.ring(&h.ring), walls, roof, hip, turn: h.lot % ROOF_TURNS, block });
                }
                if o.trees {
                    out.trees.extend(pl.trees.iter().map(|t| plane.back(*t)));
                }
            }
            Planned::Park(pl) => {
                out.ground.extend(pl.landscape.iter().map(|q| (Ground::Planting, 0, plane.poly(q))));
                out.ground.extend(pl.drive.iter().map(|q| (Ground::Drive, 0, plane.poly(q))));
                let cars = parked(&pl.stalls, o.cars, &mut rng);
                for (st, car) in pl.stalls.iter().zip(cars) {
                    out.stalls.push((plane.ring(&st.ring), st.kind.name()));
                    if car {
                        out.cars.push((plane.back(st.center), st.heading));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// `site.plan`: plans each parcel of the site layer as lots or as a car park, replacing the
/// layers an earlier plan of the same name made, and answers the counts by parcel. Runs on the
/// UI thread so the plan follows the site as it is edited: its work is bounded by
/// [`MAX_LOTS_AREA`], [`MAX_PARKING_AREA`] and [`MAX_PARCELS`] (a plan of a hectare takes a few
/// milliseconds), and it looks at Cancel between parcels.
fn plan(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("a site is a polygon layer: draw the site's outline, or pick a parcel layer".into());
    }
    let o = opts(p)?;
    let prefix = super::workflows::out_name(p, l.name.clone())?;
    // The parcels, in the plane.
    let resolved = l.resolve_rows(&l.dataset, rustgis_map::rows::Policy::SelectionAndQuery, None)?;
    let rows: Vec<usize> = match resolved.rows {
        rustgis_map::rows::Rows::All => (0..l.dataset.features.len()).collect(),
        rustgis_map::rows::Rows::Subset(rows) => rows,
    };
    let system = (l.dataset.coord_crs(), l.dataset.crs);
    let own = rustgis_analysis::works_in(system.0);
    let polygons = if own { std::borrow::Cow::Borrowed(&l.dataset) } else { l.dataset.in_lonlat_leaving_out()?.0 };
    let mut parts: Vec<Vec<Vec<Coord>>> = Vec::new();
    for &r in &rows {
        if let Some(Geometry::Polygon(ps)) = polygons.features.row(r).and_then(|f| f.geometry()) {
            parts.extend(ps.iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3)).cloned());
        }
    }
    if parts.is_empty() {
        return Err("the site layer has no polygon to plan: draw the site's outline first".into());
    }
    if parts.len() > MAX_PARCELS {
        return Err(format!("{} parcels are more than {MAX_PARCELS} planned at once: select the parcels to plan", parts.len()));
    }
    let plane = Plane::around(&parts, own);
    let mut park = o.park.clone();
    if let Some(e) = p.get("entrance").and_then(Value::as_array) {
        let (Some(x), Some(y)) = (e.first().and_then(Value::as_f64), e.get(1).and_then(Value::as_f64)) else {
            return Err("entrance is [x, y]".into());
        };
        park.entrance = Some(plane.to(Coord::new(x, y)));
    }
    let sites = plane.sites(&parts);
    let cap = if o.parking { MAX_PARKING_AREA } else { MAX_LOTS_AREA };
    if let Some(big) = sites.iter().map(Vec::as_slice).map(area).find(|a| *a > cap) {
        return Err(format!(
            "a parcel of {:.0} ha is more than the {:.0} ha planned at once as {}: draw a smaller site, or split it into parcels",
            big / 10_000.0,
            cap / 10_000.0,
            if o.parking { "a car park" } else { "lots" }
        ));
    }
    let plans = compute(&sites, &o, &park)?;
    let (counts, totals) = counts(&sites, &plans);
    let named = |what: &str| format!("{prefix} {what}");
    let made = if o.parking { park_layers(&plans, &plane, &o, &named) } else { lots_layers(&plans, &plane, &o, &named) };
    // An earlier plan's layers give way to this one's.
    let names: Vec<String> = made.iter().map(|d| d.name.clone()).collect();
    let mut old: Vec<String> = names.clone();
    old.extend(PLAN_LAYERS.iter().map(|w| named(w)));
    old.sort();
    old.dedup();
    for name in &old {
        if s.map().layer_by_name(name).is_some() {
            s.run("layer.remove", &json!({"layer": name}))?;
        }
    }
    let mut layers = Vec::new();
    for mut ds in made {
        if own {
            (ds.held_in, ds.crs) = system;
        } else {
            super::workflows::hold_as(s, &mut ds, system)?;
        }
        let name = ds.name.clone();
        let nid = super::layer::add_dataset(s, ds);
        style(s, nid, &name, &prefix, o.look)?;
        layers.push(name);
    }
    style_site(s, id, o.look)?;
    Ok(
        json!({"mode": if o.parking { "parking" } else { "lots" }, "look": o.look.id(), "parcels": counts, "totals": totals, "layers": layers}),
    )
}

/// The layers a plan makes, by their last word.
const PLAN_LAYERS: [&str; 10] = ["roads", "markings", "green", "lots", "houses", "trees", "drive", "planting", "stalls", "cars"];

fn parcel_fields() -> Vec<Field> {
    vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)]
}

fn park_layers(plans: &[Planned], plane: &Plane, o: &Opts, named: &dyn Fn(&str) -> String) -> Vec<Dataset> {
    let mut drive = Dataset::new(named("drive"), GeometryType::Polygon, parcel_fields());
    let mut green = Dataset::new(named("planting"), GeometryType::Polygon, parcel_fields());
    let mut stalls = Dataset::new(
        named("stalls"),
        GeometryType::Polygon,
        vec![
            Field::new("parcel", FieldType::Integer),
            Field::new("stall", FieldType::Integer),
            Field::new("kind", FieldType::Text),
            Field::new("heading", FieldType::Double),
            Field::new("built", FieldType::Date),
        ],
    );
    let mut cars = Dataset::new(
        named("cars"),
        GeometryType::Point,
        vec![Field::new("parcel", FieldType::Integer), Field::new("heading", FieldType::Double), Field::new("built", FieldType::Date)],
    );
    let mut rng = Rng(o.seed);
    for (i, pl) in plans.iter().enumerate() {
        let Planned::Park(pl) = pl else { continue };
        let parcel = i as i64 + 1;
        for q in &pl.drive {
            drive.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
        }
        for q in &pl.landscape {
            green.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
        }
        let step = (pl.stalls.len() / 20).max(1);
        let with_car = parked(&pl.stalls, o.cars, &mut rng);
        for (k, (st, car)) in pl.stalls.iter().zip(with_car).enumerate() {
            stalls.push(
                Some(Geometry::Polygon(vec![plane.poly(std::slice::from_ref(&st.ring))])),
                vec![
                    Attr::Int(parcel),
                    Attr::Int(k as i64 + 1),
                    Attr::Text(st.kind.name().into()),
                    Attr::Float(st.heading),
                    day(1 + (k / step) as i64),
                ],
            );
            if car {
                cars.push(
                    Some(Geometry::Point(plane.back(st.center))),
                    vec![Attr::Int(parcel), Attr::Float(st.heading), day(22 + (k / step) as i64)],
                );
            }
        }
    }
    vec![green, drive, stalls, cars]
}

fn lots_layers(plans: &[Planned], plane: &Plane, o: &Opts, named: &dyn Fn(&str) -> String) -> Vec<Dataset> {
    let mut roads = Dataset::new(named("roads"), GeometryType::Polygon, parcel_fields());
    let mut markings = Dataset::new(named("markings"), GeometryType::Polyline, parcel_fields());
    let mut open = Dataset::new(named("green"), GeometryType::Polygon, parcel_fields());
    let mut lots = Dataset::new(
        named("lots"),
        GeometryType::Polygon,
        vec![
            Field::new("parcel", FieldType::Integer),
            Field::new("lot", FieldType::Integer),
            Field::new("block", FieldType::Integer),
            Field::new("area_m2", FieldType::Double),
            Field::new("whole", FieldType::Boolean),
            Field::new("built", FieldType::Date),
        ],
    );
    let mut houses = Dataset::new(
        named("houses"),
        GeometryType::Polygon,
        vec![
            Field::new("parcel", FieldType::Integer),
            Field::new("lot", FieldType::Integer),
            Field::new("type", FieldType::Text),
            Field::new("floors", FieldType::Integer),
            Field::new("look", FieldType::Text),
            Field::new("built", FieldType::Date),
        ],
    );
    let mut tree_pts = Dataset::new(named("trees"), GeometryType::Point, parcel_fields());
    let mut numbered = 0i64;
    for (i, pl) in plans.iter().enumerate() {
        let Planned::Lots(pl) = pl else { continue };
        let parcel = i as i64 + 1;
        let blocks = pl.blocks.max(1) as i64;
        for q in &pl.roads {
            roads.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
        }
        for l in &pl.lanes {
            markings.push(Some(Geometry::Line(vec![l.iter().map(|q| plane.back(*q)).collect()])), vec![Attr::Int(parcel), day(0)]);
        }
        for q in &pl.open {
            open.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(1)]);
        }
        let first = numbered;
        for lot in &pl.lots {
            numbered += 1;
            lots.push(
                Some(Geometry::Polygon(vec![plane.poly(&lot.poly)])),
                vec![
                    Attr::Int(parcel),
                    Attr::Int(numbered),
                    Attr::Int(lot.block as i64 + 1),
                    Attr::Float((lot.area * 10.0).round() / 10.0),
                    Attr::Bool(lot.whole),
                    day(1 + lot.block as i64),
                ],
            );
        }
        for h in &pl.houses {
            let block = pl.lots.get(h.lot).map_or(0, |l| l.block as i64);
            let lot = first + h.lot as i64;
            houses.push(
                Some(Geometry::Polygon(vec![plane.poly(std::slice::from_ref(&h.ring))])),
                vec![
                    Attr::Int(parcel),
                    Attr::Int(lot + 1),
                    Attr::Text(o.house_type.clone()),
                    Attr::Int(o.floors as i64),
                    Attr::Text(format!("{} {}", o.house_type, lot as usize % ROOF_TURNS + 1)),
                    day(1 + blocks + block),
                ],
            );
        }
        if o.trees {
            for t in &pl.trees {
                tree_pts.push(Some(Geometry::Point(plane.back(*t))), vec![Attr::Int(parcel), day(1 + 2 * blocks)]);
            }
        }
    }
    let mut out = vec![roads];
    if o.markings && !markings.features.is_empty() {
        out.push(markings);
    }
    out.extend([open, lots, houses]);
    if o.trees {
        out.push(tree_pts);
    }
    out
}

/// `site.look`: draws a site's plan another way, its layers as they are.
fn look(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let prefix = super::workflows::out_name(p, l.name.clone())?;
    let look = ps(p, "look").and_then(Look::parse).ok_or("look is toy, masterPlan, figureGround, program or siteLocation")?;
    let mut styled = Vec::new();
    for w in PLAN_LAYERS {
        let name = format!("{prefix} {w}");
        if let Some(nid) = s.map().layer_by_name(&name).map(|l| l.id) {
            style(s, nid, &name, &prefix, look)?;
            styled.push(name);
        }
    }
    if styled.is_empty() {
        return Err(format!("{prefix} has no plan to draw: plan it with site.plan first"));
    }
    style_site(s, id, look)?;
    Ok(json!({"look": look.id(), "layers": styled}))
}

/// The site's own outline in `look`: picked out over its plan, filled only in a site location.
fn style_site(s: &mut Session, id: u32, look: Look) -> Result<(), String> {
    let pal = look.palette();
    let l = json!(id);
    match pal.site_fill {
        Some(c) => {
            s.run("layer.color", &json!({"layer": l, "color": c}))?;
        }
        None => {
            let _ = s.run("layer.noFill", &json!({"layer": l}));
        }
    }
    let dash = pal.site_dash.map_or(Value::Null, |d| json!(d));
    s.run("layer.outline", &json!({"layer": l, "color": pal.site, "width": pal.site_width, "dash": dash}))?;
    // A site location names the site in a pill, when it has names.
    let name_field = s.map().layer(id).and_then(|l| {
        l.dataset.fields.iter().find(|f| ["name", "Name", "NAME", "site", "Site"].contains(&f.name.as_str())).map(|f| f.name.clone())
    });
    if let Some(field) = name_field {
        let on = look == Look::SiteLocation;
        let _ = s.run("labels.enable", &json!({"layer": l, "on": on}));
        if on {
            s.run("labels.field", &json!({"layer": l, "field": field}))?;
            let _ = s.run(
                "labels.style",
                &json!({"layer": l, "size": 11, "bold": true, "color": "#FFFFFF", "halo": false,
                    "background": {"fill": pal.site, "stroke": "", "padding": [8, 3], "radius": 50}}),
            );
        }
    }
    Ok(())
}

/// The house types of `look`: each type the plan builds in every roof turn, its walls and roof in
/// the look's colours.
fn house_types(look: Look) -> Value {
    let pal = look.palette();
    let preset = rustgis_map::roof::khmer_building_types();
    let mut types = Vec::new();
    for kind in HOUSE_TYPES {
        let Some(t) = preset.iter().find(|t| t.names.iter().any(|n| n == kind)) else { continue };
        for turn in 0..ROOF_TURNS {
            types.push(json!({
                "names": [format!("{kind} {}", turn + 1)],
                "floorHeight": t.floor_height, "base": t.base, "roof": t.roof.map(|r| r.name()), "pitch": t.pitch,
                "walls": pal.walls, "roofColor": pal.roofs[turn % pal.roofs.len()],
            }));
        }
    }
    Value::Array(types)
}

/// Each layer's look in `look`: the roads and their markings, green, lots (by block in a
/// program), 3D houses with roofs in turn, round trees, stall lines (accessible blue, EV green)
/// and parked toy cars.
fn style(s: &mut Session, id: u32, name: &str, prefix: &str, look: Look) -> Result<(), String> {
    let what = name.strip_prefix(prefix).map(str::trim).unwrap_or(name);
    let pal = look.palette();
    let l = json!(id);
    let solid = |c: &str| if c.len() == 7 { format!("{c}FF") } else { c.to_string() };
    match what {
        "roads" | "drive" => {
            s.run("layer.color", &json!({"layer": l, "color": solid(if what == "roads" { pal.road } else { pal.drive })}))?;
            s.run("layer.outline", &json!({"layer": l, "color": pal.road_edge, "width": 0.8}))?;
        }
        "markings" => {
            let shown = pal.marking.is_some();
            s.run("layer.visibility", &json!({"layer": l, "visible": shown})).ok();
            if let Some(c) = pal.marking {
                s.run("layer.lineStrokes", &json!({"layer": l, "strokes": [{"color": c, "width": 0.7, "dash": [4, 3], "cap": "flat"}]}))?;
            }
        }
        "green" | "planting" => {
            s.run("layer.color", &json!({"layer": l, "color": solid(pal.green)}))?;
            s.run("layer.outline", &json!({"layer": l, "color": pal.lot_edge, "width": 0.6}))?;
        }
        "lots" => {
            if pal.blocks.is_empty() {
                s.run("layer.symbology", &json!({"layer": l, "type": "single"}))?;
                s.run("layer.color", &json!({"layer": l, "color": solid(pal.lot)}))?;
            } else {
                s.run("layer.symbology", &json!({"layer": l, "type": "unique", "field": "block"}))?;
                let blocks: Vec<i64> = {
                    let lay = s.map().layer(id).ok_or("no such layer")?;
                    let col = lay.dataset.fields.iter().position(|f| f.name == "block");
                    let mut v: Vec<i64> = col
                        .map(|c| {
                            (0..lay.dataset.features.len()).filter_map(|r| lay.dataset.value(r, c).as_f64().map(|x| x as i64)).collect()
                        })
                        .unwrap_or_default();
                    v.sort_unstable();
                    v.dedup();
                    v
                };
                for b in blocks {
                    let c = solid(pal.blocks[(b.max(1) as usize - 1) % pal.blocks.len()]);
                    if s.run("layer.classStyle", &json!({"layer": l, "value": b, "color": c, "outline": pal.lot_edge, "outlineWidth": 0.9}))
                        .is_err()
                    {
                        let _ = s.run(
                            "layer.classStyle",
                            &json!({"layer": l, "value": b.to_string(), "color": c, "outline": pal.lot_edge, "outlineWidth": 0.9}),
                        );
                    }
                }
            }
            s.run("layer.outline", &json!({"layer": l, "color": pal.lot_edge, "width": 0.9}))?;
        }
        "houses" => {
            s.run("layer.color", &json!({"layer": l, "color": solid(pal.walls)}))?;
            s.run(
                "layer.outline",
                &json!({"layer": l, "color": if look == Look::FigureGround { "#1B1B1B" } else { "#8C8C8C" }, "width": 0.4}),
            )?;
            s.run("layer.buildingTypes", &json!({"layer": l, "field": "look", "types": house_types(look)}))?;
            s.run("layer.floors", &json!({"layer": l, "field": "floors"}))?;
        }
        "trees" => {
            s.run("layer.model", &json!({"layer": l, "model": "toyTree", "height": 6, "color": pal.tree}))?;
        }
        "stalls" => {
            s.run("layer.color", &json!({"layer": l, "color": "#00000000"}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#FFFFFF", "width": 0.8}))?;
            s.run("layer.symbology", &json!({"layer": l, "type": "unique", "field": "kind"}))?;
            for (v, c) in [("standard", "#00000000"), ("accessible", "#2F80EDFF"), ("ev", "#27AE60FF")] {
                // A kind the plan has none of has no class.
                let _ = s.run("layer.classStyle", &json!({"layer": l, "value": v, "color": c, "outline": "#FFFFFF", "outlineWidth": 0.8}));
            }
        }
        "cars" => {
            s.run("layer.model", &json!({"layer": l, "model": "car", "rotationField": "heading", "color": pal.car}))?;
        }
        _ => {}
    }
    Ok(())
}

/// A ring without its closing point.
fn open_ring(r: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut r = r.to_vec();
    while r.len() > 1 && r.first() == r.last() {
        r.pop();
    }
    r
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}

/// The corners of `r` rounded to arcs of radius `radius` (less where its sides are short), as
/// Illustrator's Round Corners does.
fn round_corners(r: &[[f64; 2]], radius: f64) -> Vec<[f64; 2]> {
    let n = r.len();
    if n < 3 || radius <= 0.0 {
        return r.to_vec();
    }
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b, c) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
        let (u, v) = (sub(a, b), sub(c, b));
        let (lu, lv) = (len(u), len(v));
        if lu < 1e-9 || lv < 1e-9 {
            continue;
        }
        let (u, v) = ([u[0] / lu, u[1] / lu], [v[0] / lv, v[1] / lv]);
        let cos = (u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0);
        let theta = cos.acos();
        // A straight run (or a spike) keeps its point.
        if !(0.05..std::f64::consts::PI - 0.05).contains(&theta) {
            out.push(b);
            continue;
        }
        let half = theta / 2.0;
        let t = (radius / half.tan()).min(lu * 0.5).min(lv * 0.5);
        let rr = t * half.tan();
        let p1 = [b[0] + u[0] * t, b[1] + u[1] * t];
        let p2 = [b[0] + v[0] * t, b[1] + v[1] * t];
        let bis = [u[0] + v[0], u[1] + v[1]];
        let lb = len(bis).max(1e-12);
        let k = rr / half.sin() / lb;
        let centre = [b[0] + bis[0] * k, b[1] + bis[1] * k];
        let (a1, mut a2) = ((p1[1] - centre[1]).atan2(p1[0] - centre[0]), (p2[1] - centre[1]).atan2(p2[0] - centre[0]));
        // The short way round.
        let tau = std::f64::consts::TAU;
        while a2 - a1 > std::f64::consts::PI {
            a2 -= tau;
        }
        while a1 - a2 > std::f64::consts::PI {
            a2 += tau;
        }
        let steps = ((a2 - a1).abs() / (std::f64::consts::PI / 16.0)).ceil().max(2.0) as usize;
        for k in 0..=steps {
            let t = a1 + (a2 - a1) * k as f64 / steps as f64;
            out.push([centre[0] + rr * t.cos(), centre[1] + rr * t.sin()]);
        }
    }
    out
}

/// `r` smoothed by cutting its corners twice (Chaikin's way), as Illustrator's Smooth tool.
fn smooth(r: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut r = r.to_vec();
    for _ in 0..2 {
        let n = r.len();
        if n < 3 {
            break;
        }
        let mut out = Vec::with_capacity(2 * n);
        for i in 0..n {
            let (a, b) = (r[i], r[(i + 1) % n]);
            out.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            out.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        r = out;
    }
    r
}

/// `r` with the points that stray less than `tol` from a straight run between their neighbours
/// left out (Douglas and Peucker's way), at least three kept.
fn simplify(r: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    fn dp(pts: &[[f64; 2]], tol: f64, keep: &mut [bool], lo: usize, hi: usize) {
        if hi <= lo + 1 {
            return;
        }
        let (a, b) = (pts[lo], pts[hi]);
        let ab = sub(b, a);
        let l = len(ab);
        let mut best = (0.0, lo);
        for (i, &p) in pts.iter().enumerate().take(hi).skip(lo + 1) {
            let d = if l < 1e-12 { len(sub(p, a)) } else { ((p[0] - a[0]) * ab[1] - (p[1] - a[1]) * ab[0]).abs() / l };
            if d > best.0 {
                best = (d, i);
            }
        }
        if best.0 > tol {
            keep[best.1] = true;
            dp(pts, tol, keep, lo, best.1);
            dp(pts, tol, keep, best.1, hi);
        }
    }
    let n = r.len();
    if n <= 3 {
        return r.to_vec();
    }
    // The ring closed on itself, split at its farthest point from the first.
    let far = (1..n).max_by(|&i, &j| len(sub(r[i], r[0])).total_cmp(&len(sub(r[j], r[0])))).unwrap_or(n / 2);
    let mut pts = r.to_vec();
    pts.push(r[0]);
    let mut keep = vec![false; n + 1];
    keep[0] = true;
    keep[far] = true;
    keep[n] = true;
    dp(&pts, tol, &mut keep, 0, far);
    dp(&pts, tol, &mut keep, far, n);
    let out: Vec<[f64; 2]> = (0..n).filter(|&i| keep[i]).map(|i| r[i]).collect();
    if out.len() >= 3 { out } else { r.to_vec() }
}

/// `r` squared up: each side within `within` degrees of the outline's main way (or square to it)
/// turned to it, and the corners put where the turned sides meet; sides running on in line become
/// one.
fn square(r: &[[f64; 2]], within: f64) -> Vec<[f64; 2]> {
    let n = r.len();
    if n < 3 {
        return r.to_vec();
    }
    // The main way: the sides' directions folded to a quarter turn, weighted by length.
    let (mut sx, mut sy) = (0.0, 0.0);
    for i in 0..n {
        let d = sub(r[(i + 1) % n], r[i]);
        let a = d[1].atan2(d[0]) * 4.0;
        let l = len(d);
        sx += l * a.cos();
        sy += l * a.sin();
    }
    let main = sy.atan2(sx) / 4.0;
    let lim = within.clamp(0.0, 45.0).to_radians();
    // Each side as a line: a point on it and its direction.
    let mut lines: Vec<([f64; 2], f64)> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (r[i], r[(i + 1) % n]);
        let d = sub(b, a);
        if len(d) < 1e-9 {
            continue;
        }
        let ang = d[1].atan2(d[0]);
        let q = std::f64::consts::FRAC_PI_2;
        let k = ((ang - main) / q).round();
        let snapped = main + k * q;
        let dir = if (ang - snapped).abs() <= lim { snapped } else { ang };
        lines.push(([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], dir));
    }
    // Sides in line with the one before become one.
    let mut merged: Vec<([f64; 2], f64)> = Vec::new();
    for l in lines {
        if let Some(last) = merged.last()
            && ((l.1 - last.1).sin()).abs() < 1e-6
        {
            continue;
        }
        merged.push(l);
    }
    while merged.len() > 3 && merged.first().zip(merged.last()).is_some_and(|(a, z)| ((a.1 - z.1).sin()).abs() < 1e-6) {
        merged.pop();
    }
    let m = merged.len();
    if m < 3 {
        return r.to_vec();
    }
    let mut out = Vec::with_capacity(m);
    for i in 0..m {
        let (p, a) = merged[(i + m - 1) % m];
        let (q, b) = merged[i];
        let (d1, d2) = ([a.cos(), a.sin()], [b.cos(), b.sin()]);
        let den = d1[0] * d2[1] - d1[1] * d2[0];
        if den.abs() < 1e-9 {
            continue;
        }
        let w = sub(q, p);
        let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
        out.push([p[0] + d1[0] * t, p[1] + d1[1] * t]);
    }
    if out.len() >= 3 { out } else { r.to_vec() }
}

/// `site.shape`: reshapes the site's polygons as Illustrator's path tools do: Offset Path out or
/// in, Round Corners, square up, Smooth and Simplify, each feature one edit.
fn shape(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let op = ps(p, "op").ok_or("op is offset, round, square, smooth or simplify")?.to_string();
    if !["offset", "round", "square", "smooth", "simplify"].contains(&op.as_str()) {
        return Err(format!("op is offset, round, square, smooth or simplify, not {op}"));
    }
    let d = match p.get("distance") {
        None | Some(Value::Null) => 5.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && x.abs() <= 10_000.0).ok_or("distance is metres, -10000 to 10000")?,
    };
    let within = f(p, "angle").unwrap_or(15.0);
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("a site is a polygon layer".into());
    }
    let resolved = l.resolve_rows(&l.dataset, rustgis_map::rows::Policy::SelectionAndQuery, None)?;
    let rows: Vec<usize> = match resolved.rows {
        rustgis_map::rows::Rows::All => (0..l.dataset.features.len()).collect(),
        rustgis_map::rows::Rows::Subset(rows) => rows,
    };
    if rows.len() > MAX_PARCELS {
        return Err(format!("{} polygons are more than {MAX_PARCELS} shaped at once: select the ones to shape", rows.len()));
    }
    let mut jobs = Vec::new();
    for r in rows {
        let Some(feature) = l.dataset.features.row(r) else { continue };
        let Some(g) = feature.geometry() else { continue };
        let Ok(Geometry::Polygon(polys)) = l.dataset.feature_to_lonlat(feature.id(), g).map(|g| g.into_owned()) else { continue };
        jobs.push((r, polys));
    }
    let mut changed = 0;
    for (row, polys) in jobs {
        let plane = Plane::around(&polys, false);
        let sites = plane.sites(&polys);
        let out: Vec<Poly> = match op.as_str() {
            "offset" => {
                let site: Vec<Poly> = sites.into_iter().flatten().collect();
                if d >= 0.0 { siteplan::outset(&site, d) } else { siteplan::inset(&site, -d) }
            }
            _ => sites
                .into_iter()
                .flatten()
                .map(|poly| {
                    poly.iter()
                        .map(|ring| {
                            let r = open_ring(ring);
                            match op.as_str() {
                                "round" => round_corners(&r, d.abs()),
                                "square" => square(&r, within),
                                "smooth" => smooth(&r),
                                _ => simplify(&r, d.abs().max(0.01)),
                            }
                        })
                        .filter(|r| r.len() >= 3)
                        .collect::<Poly>()
                })
                .filter(|p: &Poly| !p.is_empty())
                .collect(),
        };
        if out.is_empty() {
            continue;
        }
        let g = Geometry::Polygon(out.iter().map(|q| plane.poly(q)).collect());
        super::design::replace_geometry(s, id, row, g)?;
        changed += 1;
    }
    Ok(json!({"op": op, "features": changed}))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn site(s: &mut Session) {
        // About 200 m × 120 m near Phnom Penh.
        let fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {"name": "A"}, "geometry": {"type": "Polygon", "coordinates": [[[104.90, 11.55], [104.90184, 11.55], [104.90184, 11.55108], [104.90, 11.55108], [104.90, 11.55]]]}}]});
        s.run("layer.addDataText", &json!({"fileName": "site.geojson", "text": fc.to_string(), "name": "Site"})).unwrap();
    }

    #[test]
    fn a_site_plans_as_lots_and_again_as_a_car_park_replacing_its_layers() {
        let mut s = Session::new(crate::Project::default());
        site(&mut s);
        let r = s.run("site.plan", &json!({"layer": "Site"})).unwrap();
        let lots = r["totals"]["lots"].as_u64().unwrap();
        assert!(lots >= 60, "{r}");
        assert!(r["totals"]["houses"].as_u64().unwrap() >= lots * 8 / 10, "{r}");
        for n in ["Site roads", "Site lots", "Site houses", "Site trees", "Site green"] {
            assert!(s.map().layer_by_name(n).is_some(), "{n}: {r}");
        }
        // Planned again, the layers are replaced, not doubled.
        let before = s.map().layers.len();
        s.run("site.plan", &json!({"layer": "Site", "lotWidth": 12})).unwrap();
        assert_eq!(s.map().layers.len(), before);
        // As a car park: the lots' layers give way to stalls.
        let r = s.run("site.plan", &json!({"layer": "Site", "mode": "parking", "cars": 1.0})).unwrap();
        assert!(r["totals"]["stalls"].as_u64().unwrap() >= 300, "{r}");
        assert!(r["totals"]["accessible"].as_u64().unwrap() >= 1);
        assert!(s.map().layer_by_name("Site lots").is_none() && s.map().layer_by_name("Site stalls").is_some());
        assert!(s.map().layer_by_name("Site cars").is_some_and(|l| !l.dataset.features.is_empty()));
        // Junk and refusals.
        assert!(s.run("site.plan", &json!({"layer": "Site", "mode": "zoo"})).is_err());
        assert!(s.run("site.plan", &json!({"layer": "Site", "lotWidth": -3})).is_err());
        assert!(s.run("site.plan", &json!({"layer": "Site cars"})).is_err(), "points are no site");
    }

    #[test]
    fn a_plan_is_drawn_in_each_look_and_its_roads_have_markings() {
        let mut s = Session::new(crate::Project::default());
        site(&mut s);
        let r = s.run("site.plan", &json!({"layer": "Site"})).unwrap();
        assert_eq!(r["look"], "toy");
        assert!(s.map().layer_by_name("Site markings").is_some_and(|l| !l.dataset.features.is_empty()), "{r}");
        for look in ["masterPlan", "figureGround", "program", "siteLocation", "Toy Town"] {
            let r = s.run("site.look", &json!({"layer": "Site", "look": look})).unwrap();
            assert!(r["layers"].as_array().is_some_and(|a| a.len() >= 5), "{look}: {r}");
        }
        assert!(s.run("site.look", &json!({"layer": "Site", "look": "neon"})).is_err());
        assert!(s.run("site.plan", &json!({"layer": "Site", "look": "neon"})).is_err());
        // A toy house's type names its roof's turn.
        let houses = s.map().layer_by_name("Site houses").unwrap();
        let col = houses.dataset.fields.iter().position(|f| f.name == "look").unwrap();
        assert!(houses.dataset.value(0, col).to_string().starts_with("villa "));
    }

    #[test]
    fn an_outline_being_drawn_is_previewed_without_layers() {
        let ring = vec![
            Coord::new(104.90, 11.55),
            Coord::new(104.90184, 11.55),
            Coord::new(104.90184, 11.55108),
            Coord::new(104.90, 11.55108),
            Coord::new(104.90, 11.55),
        ];
        let p = preview(&[vec![ring.clone()]], &json!({})).unwrap();
        assert!(p.totals["lots"].as_u64().unwrap() >= 60, "{}", p.totals);
        assert!(!p.houses.is_empty() && !p.trees.is_empty() && !p.lanes.is_empty());
        assert!(p.ground.iter().any(|g| g.0 == Ground::Road) && p.ground.iter().any(|g| g.0 == Ground::Lot));
        let (walls, roof) = (p.houses[0].walls, p.houses[0].roof);
        assert!(walls > 5.0 && roof > 1.0, "{walls} {roof}");
        let p = preview(&[vec![ring.clone()]], &json!({"mode": "parking"})).unwrap();
        assert!(p.stalls.len() >= 300 && !p.cars.is_empty());
        // Too few points, or too big a site, is no preview.
        assert!(preview(&[vec![vec![ring[0], ring[1]]]], &json!({})).is_err());
        let big = vec![Coord::new(104.0, 11.0), Coord::new(104.1, 11.0), Coord::new(104.1, 11.1), Coord::new(104.0, 11.1)];
        assert!(preview(&[vec![big]], &json!({})).is_err());
    }

    #[test]
    fn a_site_is_offset_rounded_squared_smoothed_and_simplified() {
        let mut s = Session::new(crate::Project::default());
        site(&mut s);
        let area_of = |s: &Session| {
            let l = s.map().layer_by_name("Site").unwrap();
            let Some(Geometry::Polygon(p)) = l.dataset.features.row(0).and_then(|f| f.geometry()).cloned() else { panic!() };
            let plane = Plane::around(&p, false);
            area(&plane.sites(&p)[0])
        };
        let a0 = area_of(&s);
        s.run("site.shape", &json!({"layer": "Site", "op": "offset", "distance": 10})).unwrap();
        let a1 = area_of(&s);
        assert!(a1 > a0 + 5_000.0, "{a0} → {a1}");
        s.run("site.shape", &json!({"layer": "Site", "op": "offset", "distance": -10})).unwrap();
        assert!((area_of(&s) - a0).abs() < a0 * 0.03, "back in: {}", area_of(&s));
        s.run("site.shape", &json!({"layer": "Site", "op": "round", "distance": 20})).unwrap();
        assert!(area_of(&s) < a0, "rounded corners take the corners off");
        s.run("site.shape", &json!({"layer": "Site", "op": "simplify", "distance": 2})).unwrap();
        s.run("site.shape", &json!({"layer": "Site", "op": "smooth"})).unwrap();
        assert!(s.run("site.shape", &json!({"layer": "Site", "op": "melt"})).is_err());
        // A skewed quadrilateral squares up to right angles.
        let q = square(&[[0.0, 0.0], [100.0, 4.0], [98.0, 60.0], [-3.0, 58.0]], 15.0);
        assert_eq!(q.len(), 4);
        for i in 0..4 {
            let (a, b, c) = (q[(i + 3) % 4], q[i], q[(i + 1) % 4]);
            let (u, v) = (sub(a, b), sub(c, b));
            assert!((u[0] * v[0] + u[1] * v[1]).abs() / (len(u) * len(v)) < 1e-6, "{q:?}");
        }
        let r = round_corners(&[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0], [0.0, 50.0]], 10.0);
        assert!(r.len() > 12 && r.iter().all(|p| p[0] >= -1e-9 && p[0] <= 50.0 + 1e-9));
    }
}

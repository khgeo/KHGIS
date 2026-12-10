//! The whole job over clouds larger than memory: every source read a chunk at a time, placed (a
//! shift and turn given, then fitted onto the first source by ICP), and cut into square tiles
//! with a margin on disk; then tile after tile, on every core: thinned, cleaned of noise, its
//! ground found, its points classified (by rules, by a trained model, or kept as they came), its
//! features extracted and its terrain and surface models made; the classified points written
//! tile by tile as LAZ, and a city model of it all.

use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::classify::RuleParams;
use crate::extract::{ExtractParams, Extracted, Geom, Layer};
use crate::forest::{Model, TrainParams};
use crate::grid::Grid;
use crate::ground::GroundParams;
use crate::io::CloudReader;
use crate::las::Vlr;
use crate::{Ctl, PcError, Point, PointCloud, Result, Sensor, class};

/// One source cloud and how to place it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub path: String,
    pub sensor: Sensor,
    /// A shift (metres) and a turn about the vertical (degrees, anticlockwise) applied first: for
    /// a SLAM walk in its own local coordinates, or a known offset.
    pub shift: [f64; 3],
    pub heading: f64,
    /// Fitted onto the first source by ICP after the shift.
    pub align: bool,
}

impl Default for Source {
    fn default() -> Self {
        Source { path: String::new(), sensor: Sensor::Drone, shift: [0.0; 3], heading: 0.0, align: false }
    }
}

/// How the points are classified.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase", tag = "by")]
pub enum Classifier {
    /// By the rules of [`crate::classify`].
    #[default]
    Rules,
    /// By a trained model saved at `path`.
    Model { path: String },
    /// By a model trained now on clouds someone classified (`from`), saved at `save` when given.
    Train {
        from: Vec<String>,
        #[serde(default)]
        save: Option<String>,
        #[serde(default)]
        params: TrainParams,
    },
    /// The classes the sources came with, as they are.
    Keep,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub sources: Vec<Source>,
    /// The folder the results are written to.
    pub out_dir: String,
    /// The tiles' size and the margin each is read with (metres): the margin should be wider than
    /// half the largest building.
    pub tile: f64,
    pub margin: f64,
    /// Thinned to one point a cube of this size first (0: every point).
    pub thin: f64,
    pub denoise: bool,
    pub ground: GroundParams,
    pub classifier: Classifier,
    pub rules: RuleParams,
    /// Each point takes its neighbours' class where it is outvoted.
    pub smooth: bool,
    /// The neighbourhood each point's shape is measured over (metres).
    pub radius: f64,
    pub extract: ExtractParams,
    /// The terrain, surface and height models' cell (metres; 0: none).
    pub raster_cell: f64,
    pub cityjson: bool,
    /// The classified points written, tile by tile.
    pub write_points: bool,
    /// The coordinate system (EPSG code), when the sources don't say.
    pub epsg: Option<u16>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            sources: Vec::new(),
            out_dir: String::new(),
            tile: 250.0,
            margin: 25.0,
            thin: 0.0,
            denoise: true,
            ground: GroundParams::default(),
            classifier: Classifier::Rules,
            rules: RuleParams::default(),
            smooth: true,
            radius: 0.6,
            extract: ExtractParams::default(),
            raster_cell: 0.5,
            cityjson: true,
            write_points: true,
            epsg: None,
        }
    }
}

impl Options {
    /// Settings that suit the sensors: a drone survey alone sees no curbs, and its ground is
    /// coarser.
    pub fn suit_sensors(&mut self) {
        let ground_level = self.sources.iter().any(|s| matches!(s.sensor, Sensor::Mobile | Sensor::Slam | Sensor::Terrestrial));
        if !ground_level {
            self.rules.ground_cell = self.rules.ground_cell.max(0.5);
            self.extract.curbs = false;
            self.extract.manholes = false;
            self.radius = self.radius.max(1.0);
        }
    }
}

/// What a run made.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub extracted: Option<Extracted>,
    pub dtm: Option<Grid>,
    pub dsm: Option<Grid>,
    pub ndsm: Option<Grid>,
    /// Points of each class, over every tile's own points.
    pub counts: Vec<(u8, usize)>,
    pub points_read: u64,
    pub points_kept: u64,
    pub tiles: usize,
    /// The files written.
    pub files: Vec<String>,
    /// A sample of the classified points (at most 1.5 million), for the map.
    pub preview: Option<String>,
    pub epsg: Option<u16>,
    pub wkt: Option<String>,
    /// The newest creation date the sources give (seconds since 1970): the survey's date.
    pub surveyed: Option<i64>,
    /// Each fitted source: its name, the RMS before and after (m), the share that overlapped and
    /// how far the fit moved its centre (m).
    pub fits: Vec<(String, f64, f64, f64, [f64; 3])>,
    /// A model trained in the run: its out-of-bag accuracy and where it was saved.
    pub trained: Option<(f64, Option<String>)>,
    /// What the run left out, approximated or couldn't do, a line each.
    pub notes: Vec<String>,
}

/// Most points read whole (a training cloud, a source fitted).
const MAX_WHOLE: usize = 60_000_000;
/// Most points a tile holds: past it, the tile is thinned (and the run says so).
const MAX_TILE: usize = 30_000_000;
const PREVIEW: usize = 1_500_000;
/// Bytes of a point in a tile's scratch file.
const RECORD: usize = 45;

fn record(p: &Point) -> [u8; RECORD] {
    let mut b = [0u8; RECORD];
    let mut at = 0;
    let mut put = |s: &[u8]| {
        if let Some(d) = b.get_mut(at..at + s.len()) {
            d.copy_from_slice(s);
        }
        at += s.len();
    };
    put(&p.x.to_le_bytes());
    put(&p.y.to_le_bytes());
    put(&p.z.to_le_bytes());
    put(&p.intensity.to_le_bytes());
    put(&[p.class, p.return_number, p.returns]);
    put(&p.source.to_le_bytes());
    put(&p.time.to_le_bytes());
    let c = p.rgb.unwrap_or([0; 3]);
    put(&c[0].to_le_bytes());
    put(&c[1].to_le_bytes());
    put(&c[2].to_le_bytes());
    b
}

fn unrecord(b: &[u8], rgb: bool) -> Option<Point> {
    let f = |a: usize| b.get(a..a + 8).and_then(|s| s.try_into().ok()).map(f64::from_le_bytes);
    let u = |a: usize| b.get(a..a + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes);
    Some(Point {
        x: f(0)?,
        y: f(8)?,
        z: f(16)?,
        intensity: u(24)?,
        class: *b.get(26)?,
        return_number: *b.get(27)?,
        returns: *b.get(28)?,
        source: u(29)?,
        time: f(31)?,
        rgb: rgb.then_some([u(39)?, u(41)?, u(43)?]),
    })
}

/// The tiles' scratch files, appended to as the sources stream through.
struct Tiler {
    dir: PathBuf,
    size: f64,
    margin: f64,
    origin: [f64; 2],
    open: HashMap<(i64, i64), BufWriter<std::fs::File>>,
    counts: HashMap<(i64, i64), u64>,
    bounds: [f64; 6],
}

impl Tiler {
    fn path(&self, k: (i64, i64)) -> PathBuf {
        self.dir.join(format!("tile_{}_{}.bin", k.0, k.1))
    }

    fn add(&mut self, p: &Point) -> Result<()> {
        let (tx, ty) = (((p.x - self.origin[0]) / self.size).floor() as i64, ((p.y - self.origin[1]) / self.size).floor() as i64);
        let rec = record(p);
        for dy in -1..=1i64 {
            for dx in -1..=1i64 {
                let k = (tx + dx, ty + dy);
                // In this tile or within the margin of it.
                let (x0, y0) = (self.origin[0] + k.0 as f64 * self.size, self.origin[1] + k.1 as f64 * self.size);
                if p.x < x0 - self.margin
                    || p.x >= x0 + self.size + self.margin
                    || p.y < y0 - self.margin
                    || p.y >= y0 + self.size + self.margin
                {
                    continue;
                }
                if !self.open.contains_key(&k) {
                    // Few files open at once: the rest are closed and opened again to append.
                    if self.open.len() >= 128
                        && let Some(old) = self.open.keys().next().copied()
                        && let Some(mut w) = self.open.remove(&old)
                    {
                        w.flush()?;
                    }
                    let f = std::fs::OpenOptions::new().create(true).append(true).open(self.path(k))?;
                    self.open.insert(k, BufWriter::with_capacity(1 << 16, f));
                }
                if let Some(w) = self.open.get_mut(&k) {
                    w.write_all(&rec)?;
                }
                *self.counts.entry(k).or_insert(0) += 1;
            }
        }
        self.bounds = [
            self.bounds[0].min(p.x),
            self.bounds[1].min(p.y),
            self.bounds[2].min(p.z),
            self.bounds[3].max(p.x),
            self.bounds[4].max(p.y),
            self.bounds[5].max(p.z),
        ];
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        for (_, mut w) in self.open.drain() {
            w.flush()?;
        }
        Ok(())
    }

    fn read(&self, k: (i64, i64), rgb: bool) -> Result<PointCloud> {
        let mut f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(self.path(k))?);
        let mut pc = PointCloud::with_capacity(self.counts.get(&k).copied().unwrap_or(0).min(MAX_TILE as u64 * 2) as usize);
        let mut buf = vec![0u8; RECORD * 4096];
        loop {
            let mut got = 0;
            while got < buf.len() {
                match f.read(buf.get_mut(got..).unwrap_or_default())? {
                    0 => break,
                    n => got += n,
                }
            }
            for rec in buf.get(..got - got % RECORD).unwrap_or(&[]).as_chunks::<RECORD>().0 {
                if let Some(p) = unrecord(rec, rgb) {
                    pc.push(p);
                }
            }
            if got < buf.len() {
                break;
            }
        }
        pc.has_rgb = rgb;
        Ok(pc)
    }
}

/// What each source holds, from its header.
pub fn info(paths: &[String]) -> Vec<std::result::Result<crate::io::Info, String>> {
    paths.iter().map(|p| CloudReader::open(Path::new(p)).map(|r| r.info()).map_err(|e| e.to_string())).collect()
}

/// A source's transform: its shift and turn, about its first point (so a turn doesn't swing a
/// cloud in map coordinates far away).
fn placement(s: &Source) -> [[f64; 4]; 3] {
    crate::cloud::shift_rotate(s.shift[0], s.shift[1], s.shift[2], s.heading)
}

/// A source read whole, thinned to `cell` as it streams (for fitting).
fn thinned(path: &str, m: &[[f64; 4]; 3], cell: f64, ctl: &Ctl) -> Result<PointCloud> {
    let mut r = CloudReader::open(Path::new(path))?;
    let mut out = PointCloud::default();
    let mut chunk = PointCloud::default();
    loop {
        ctl.check()?;
        chunk = PointCloud { has_rgb: chunk.has_rgb, ..PointCloud::default() };
        if r.read_into(1 << 20, &mut chunk, None)? == 0 {
            break;
        }
        chunk.transform(m);
        out.extend(&chunk.subset(&crate::align::thin(&chunk, cell)));
        if out.len() > MAX_WHOLE {
            out = out.subset(&crate::align::thin(&out, cell));
        }
    }
    Ok(out.subset(&crate::align::thin(&out, cell)))
}

/// Runs the pipeline.
pub fn run(o: &Options, threads: usize, ctl: &Ctl) -> Result<Outcome> {
    if o.sources.is_empty() {
        return Err(PcError::Other("no sources: give one or more point cloud files".into()));
    }
    let out = PathBuf::from(&o.out_dir);
    if o.out_dir.trim().is_empty() {
        return Err(PcError::Other("no output folder".into()));
    }
    std::fs::create_dir_all(&out).map_err(|e| PcError::Io(format!("{}: {e}", out.display())))?;
    let scratch = out.join(format!(".khgis-tiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch)?;
    let result = run_in(o, &out, &scratch, threads, ctl);
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn run_in(o: &Options, out: &Path, scratch: &Path, threads: usize, ctl: &Ctl) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let tile = if o.tile.is_finite() && o.tile >= 20.0 { o.tile } else { 250.0 };
    let margin = if o.margin.is_finite() && o.margin >= 0.0 { o.margin.min(tile) } else { 25.0 };
    // What the sources say of their coordinate system.
    let mut crs: Vec<Vlr> = Vec::new();
    let mut rgb = false;
    for s in &o.sources {
        let r = CloudReader::open(Path::new(&s.path))?;
        let i = r.info();
        outcome.surveyed = outcome.surveyed.max(i.created);
        rgb |= i.rgb || i.format != "LAS" && i.format != "LAZ";
        if crs.is_empty() && !i.crs.is_empty() {
            crs = i.crs.clone();
            outcome.epsg = i.epsg;
            outcome.wkt = i.wkt.clone();
        }
    }
    if outcome.epsg.is_none() && outcome.wkt.is_none() {
        match o.epsg {
            Some(e) => {
                outcome.epsg = Some(e);
                crs = vec![Vlr::for_epsg(e, e == 4326 || (4000..5000).contains(&e))];
            }
            None => outcome.notes.push("the sources don't say their coordinate system and none was given: the results have none".into()),
        }
    }
    // Placing: shifts and turns, then fits onto the first source.
    let mut transforms: Vec<[[f64; 4]; 3]> = o.sources.iter().map(placement).collect();
    if o.sources.iter().skip(1).any(|s| s.align) {
        let first = transforms.first().copied().unwrap_or(crate::cloud::IDENTITY);
        let reference = thinned(&o.sources.first().map(|s| s.path.clone()).unwrap_or_default(), &first, 0.3, ctl)?;
        for (k, s) in o.sources.iter().enumerate().skip(1) {
            if !s.align {
                continue;
            }
            let m = transforms.get(k).copied().unwrap_or(crate::cloud::IDENTITY);
            let src = thinned(&s.path, &m, 0.3, ctl)?;
            let name = Path::new(&s.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            match crate::align::icp(&reference, &src, 0.3, 2.0, ctl) {
                Ok(fit) => {
                    if let Some(t) = transforms.get_mut(k) {
                        *t = crate::cloud::compose(&fit.transform, &m);
                    }
                    let n = src.len().max(1) as f64;
                    let c = [src.x.iter().sum::<f64>() / n, src.y.iter().sum::<f64>() / n, src.z.iter().sum::<f64>() / n];
                    let t = fit.transform;
                    let moved = [0, 1, 2].map(|r| t[r][0] * c[0] + t[r][1] * c[1] + t[r][2] * c[2] + t[r][3] - c[r]);
                    outcome.fits.push((name, fit.rms_before, fit.rms_after, fit.overlap, moved));
                }
                Err(PcError::Cancelled) => return Err(PcError::Cancelled),
                Err(e) => outcome.notes.push(format!("{name} wasn't fitted onto the first source: {e}")),
            }
        }
    }
    // Training, before the tiles need the model.
    let model = match &o.classifier {
        Classifier::Model { path } => {
            let text = std::fs::read_to_string(path).map_err(|e| PcError::Io(format!("{path}: {e}")))?;
            Some(Model::from_json(&text)?)
        }
        Classifier::Train { from, save, params } => {
            let m = train_on(from, o, params, threads, ctl, &mut outcome.notes)?;
            let saved = match save.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(p) => {
                    std::fs::write(p, m.to_json()).map_err(|e| PcError::Io(format!("{p}: {e}")))?;
                    outcome.files.push(p.to_string());
                    Some(p.to_string())
                }
                None => None,
            };
            outcome.trained = Some((m.accuracy, saved));
            Some(m)
        }
        _ => None,
    };
    // Into tiles.
    let mut tiler = Tiler {
        dir: scratch.to_path_buf(),
        size: tile,
        margin,
        origin: [f64::NAN; 2],
        open: HashMap::new(),
        counts: HashMap::new(),
        bounds: [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
    };
    let total: u64 = o.sources.iter().filter_map(|s| CloudReader::open(Path::new(&s.path)).ok()?.info().count).sum();
    ctl.begin("Reading the sources into tiles", total.min(usize::MAX as u64) as usize);
    for (k, s) in o.sources.iter().enumerate() {
        let mut r = CloudReader::open(Path::new(&s.path))?;
        let m = transforms.get(k).copied().unwrap_or(crate::cloud::IDENTITY);
        loop {
            ctl.check()?;
            let mut chunk = PointCloud::default();
            let n = r.read_into(1 << 19, &mut chunk, Some(k as u16 + 1))?;
            if n == 0 {
                break;
            }
            chunk.transform(&m);
            if tiler.origin[0].is_nan()
                && let Some((x, y)) = chunk.x.first().zip(chunk.y.first())
            {
                tiler.origin = [(x / tile).floor() * tile, (y / tile).floor() * tile];
            }
            for i in 0..chunk.len() {
                let p = chunk.point(i);
                if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() {
                    tiler.add(&p)?;
                }
            }
            outcome.points_read += n as u64;
            ctl.advance(n);
        }
        outcome.notes.extend(r.notes());
    }
    tiler.finish()?;
    if outcome.points_read == 0 {
        return Err(PcError::Other("the sources hold no points".into()));
    }
    // The whole area's rasters, at most 50 million cells each.
    let b = tiler.bounds;
    let mut cell = o.raster_cell;
    if cell > 0.0 {
        let cells = ((b[3] - b[0]) / cell) * ((b[4] - b[1]) / cell);
        if cells > 5e7 {
            let wider = cell * (cells / 5e7).sqrt().ceil();
            outcome.notes.push(format!(
                "the terrain and surface models were made at {wider:.2} m, not {cell} m: the area is too large for that at once"
            ));
            cell = wider;
        }
    }
    let mut mosaic = (cell > 0.0).then(|| {
        let g = Grid::new(b[0], b[1], b[3], b[4], cell);
        (g.clone(), g.clone(), g)
    });
    let mut keys: Vec<(i64, i64)> = tiler.counts.keys().copied().collect();
    keys.sort_unstable();
    outcome.tiles = keys.len();
    let mut extracted: Option<Extracted> = None;
    let mut counts = [0usize; 256];
    let mut preview = PointCloud::default();
    let preview_step = (outcome.points_read as usize / PREVIEW).max(1);
    let mut seen = 0usize;
    let points_dir = out.join("classified");
    if o.write_points {
        std::fs::create_dir_all(&points_dir)?;
    }
    let mut cut_tiles = 0usize;
    let mut thinned_away = 0usize;
    let mut noise = 0usize;
    let mut rule_notes: Vec<String> = Vec::new();
    for (t, key) in keys.iter().enumerate() {
        ctl.check()?;
        ctl.set_stage(&format!("Tile {} of {}", t + 1, keys.len()));
        let mut pc = tiler.read(*key, rgb)?;
        if pc.is_empty() {
            continue;
        }
        // Thinned: by choice, or to fit.
        let before = pc.len();
        if o.thin > 0.0 {
            pc = pc.subset(&crate::align::thin(&pc, o.thin));
        }
        if pc.len() > MAX_TILE {
            let mut c = 0.05;
            while pc.len() > MAX_TILE && c < 2.0 {
                pc = pc.subset(&crate::align::thin(&pc, c));
                c *= 1.5;
            }
            cut_tiles += 1;
        }
        thinned_away += before - pc.len();
        let input_classes = pc.class.clone();
        if !matches!(o.classifier, Classifier::Keep) {
            pc.class.iter_mut().for_each(|c| *c = class::CREATED);
        }
        if o.denoise {
            noise += crate::align::mark_noise(&mut pc, 8, 3.0, 2.0, threads, ctl)?;
        }
        let ground = crate::ground::classify(&mut pc, &o.ground, ctl)?;
        match (&o.classifier, &model) {
            (Classifier::Keep, _) => pc.class = input_classes,
            (_, Some(m)) => {
                let f = crate::features::compute(&pc, &ground.hag, o.radius, threads, ctl)?;
                let (pred, _) = m.predict(&f, pc.len(), threads, ctl)?;
                for (c, p) in pc.class.iter_mut().zip(pred) {
                    if *c != class::NOISE {
                        *c = p;
                    }
                }
            }
            _ => {
                let f = crate::features::compute(&pc, &ground.hag, o.radius, threads, ctl)?;
                let r = crate::classify::classify(&mut pc, &ground.hag, &f, &o.rules, ctl)?;
                for n in r.notes {
                    if !rule_notes.contains(&n) {
                        rule_notes.push(n);
                    }
                }
            }
        }
        if o.smooth && !matches!(o.classifier, Classifier::Keep) {
            crate::classify::smooth(&mut pc, o.radius.max(0.5), 12, threads, ctl)?;
        }
        // The tile's own area.
        let (x0, y0) = (tiler.origin[0] + key.0 as f64 * tile, tiler.origin[1] + key.1 as f64 * tile);
        let own = |x: f64, y: f64| x >= x0 && x < x0 + tile && y >= y0 && y < y0 + tile;
        let ex = crate::extract::extract(&pc, &ground.hag, &ground.dtm, &o.extract, ctl)?;
        let ex = Extracted { layers: ex.layers.into_iter().map(|l| keep_own(l, &own)).collect() };
        extracted = Some(match extracted.take() {
            None => ex,
            Some(mut all) => {
                for (a, b) in all.layers.iter_mut().zip(ex.layers) {
                    a.append(b);
                }
                all
            }
        });
        if let Some((dtm, dsm, ndsm)) = mosaic.as_mut() {
            let (t_dtm, t_dsm, t_ndsm) = crate::extract::models(&pc, &ground.dtm, cell);
            for (whole, part) in [(dtm, &t_dtm), (dsm, &t_dsm), (ndsm, &t_ndsm)] {
                for r in 0..whole.h {
                    for c in 0..whole.w {
                        let (x, y) = whole.centre(c, r);
                        if own(x, y) {
                            let v = part.col_row(x, y).map_or(f32::NAN, |(pc_, pr)| part.at(pc_, pr));
                            if v.is_finite() {
                                whole.set(c, r, v);
                            }
                        }
                    }
                }
            }
        }
        let mine: Vec<usize> = (0..pc.len()).filter(|&i| own(pc.x[i], pc.y[i])).collect();
        for &i in &mine {
            if let Some(n) = counts.get_mut(usize::from(pc.class[i])) {
                *n += 1;
            }
            if seen.is_multiple_of(preview_step) && preview.len() < PREVIEW {
                preview.push(pc.point(i));
            }
            seen += 1;
        }
        outcome.points_kept += mine.len() as u64;
        if o.write_points && !mine.is_empty() {
            let path = points_dir.join(format!("tile_{}_{}.laz", key.0, key.1));
            crate::las::write_file(&path, &pc.subset(&mine), &crs)?;
            outcome.files.push(path.display().to_string());
        }
        ctl.advance(0);
    }
    if thinned_away > 0 {
        outcome.notes.push(format!("{thinned_away} points thinned away (the tiles' margins counted again)"));
    }
    if cut_tiles > 0 {
        outcome.notes.push(format!(
            "{cut_tiles} tiles held more than {MAX_TILE} points and were thinned to fit: use smaller tiles to keep every point"
        ));
    }
    if noise > 0 {
        outcome.notes.push(format!("{noise} points marked as noise (class 7)"));
    }
    outcome.counts = counts.iter().enumerate().filter(|(_, n)| **n > 0).map(|(c, n)| (c as u8, *n)).collect();
    // What the rules couldn't tell, where no tile could.
    let found = |c: u8| outcome.counts.iter().any(|(k, _)| *k == c);
    for n in rule_notes {
        let relevant = if n.contains("manhole") { !found(class::MANHOLE) } else { !found(class::ROAD) };
        if relevant {
            outcome.notes.push(n);
        }
    }
    if !preview.is_empty() {
        let path = out.join("classified-preview.laz");
        crate::las::write_file(&path, &preview, &crs)?;
        outcome.preview = Some(path.display().to_string());
        outcome.files.push(path.display().to_string());
    }
    if let Some((mut dtm, dsm, ndsm)) = mosaic {
        dtm.fill(4);
        outcome.dtm = Some(dtm);
        outcome.dsm = Some(dsm);
        outcome.ndsm = Some(ndsm);
    }
    if let Some(ex) = &extracted
        && o.cityjson
    {
        let path = out.join("city-model.city.json");
        let text = crate::twin::cityjson(ex, outcome.dtm.as_ref(), outcome.epsg, "KHGIS point cloud city model");
        std::fs::write(&path, text).map_err(|e| PcError::Io(format!("{}: {e}", path.display())))?;
        outcome.files.push(path.display().to_string());
    }
    outcome.extracted = extracted;
    Ok(outcome)
}

/// A tile's features that lie in its own area (not its margin): each kept by one tile only.
fn keep_own(mut l: Layer, own: &impl Fn(f64, f64) -> bool) -> Layer {
    l.features.retain(|f| {
        let p = match &f.geom {
            Geom::Point(p) => [p[0], p[1]],
            Geom::Line(ps) => ps.get(ps.len() / 2).map_or([f64::NAN; 2], |p| [p[0], p[1]]),
            Geom::Polygon(rs) => rs.first().map_or([f64::NAN; 2], |r| {
                let n = r.len().max(1) as f64;
                [r.iter().map(|p| p[0]).sum::<f64>() / n, r.iter().map(|p| p[1]).sum::<f64>() / n]
            }),
        };
        own(p[0], p[1])
    });
    l
}

/// Trains a model on classified clouds.
fn train_on(from: &[String], o: &Options, params: &TrainParams, threads: usize, ctl: &Ctl, notes: &mut Vec<String>) -> Result<Model> {
    if from.is_empty() {
        return Err(PcError::Other("training needs one or more classified clouds".into()));
    }
    let mut rows: Vec<f32> = Vec::new();
    let mut labels: Vec<u8> = Vec::new();
    for path in from {
        let (pc, n) = crate::io::read_all(Path::new(path), MAX_WHOLE, None)?;
        notes.extend(n);
        if pc.class.iter().all(|c| *c <= 1) {
            notes.push(format!("{path}: no classes to learn from"));
            continue;
        }
        // The height above ground from the ground filter, on a copy (the classes are the lesson).
        let mut copy = pc.clone();
        let ground = crate::ground::classify(&mut copy, &o.ground, ctl)?;
        drop(copy);
        // An even sample of each class, at most four per kept: the trainer samples again.
        let mut by_class: HashMap<u8, Vec<usize>> = HashMap::new();
        for (i, c) in pc.class.iter().enumerate() {
            by_class.entry(*c).or_default().push(i);
        }
        let mut idx = Vec::new();
        for (_, v) in by_class {
            let step = (v.len() / (params.per_class.max(50) * 4)).max(1);
            idx.extend(v.into_iter().step_by(step));
        }
        idx.sort_unstable();
        let f = crate::features::compute_for(&pc, &ground.hag, Some(&idx), o.radius, threads, ctl)?;
        rows.extend_from_slice(&f.rows);
        labels.extend(idx.iter().map(|&i| pc.class.get(i).copied().unwrap_or(0)));
    }
    let f = crate::features::Features { rows };
    crate::forest::train(&f, &labels, params, threads, ctl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_street_from_a_drone_and_a_vehicle_comes_out_classified_and_extracted() {
        let dir = std::env::temp_dir().join(format!("khgis-pipeline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let crs = vec![Vlr::for_epsg(crate::synth::EPSG, false)];
        let drone = crate::synth::street(0.5, false, 1);
        let mobile = crate::synth::street(0.12, true, 2);
        crate::las::write_file(&dir.join("drone.laz"), &drone, &crs).unwrap();
        crate::las::write_file(&dir.join("mobile.las"), &mobile, &[]).unwrap();
        let o = Options {
            sources: vec![
                Source { path: dir.join("drone.laz").display().to_string(), sensor: Sensor::Drone, ..Source::default() },
                Source { path: dir.join("mobile.las").display().to_string(), sensor: Sensor::Mobile, align: true, ..Source::default() },
            ],
            out_dir: dir.join("out").display().to_string(),
            tile: 60.0,
            margin: 25.0,
            ..Options::default()
        };
        let r = run(&o, 2, &Ctl::default()).unwrap();
        assert_eq!(r.epsg, Some(crate::synth::EPSG));
        assert!(r.tiles >= 4, "{}", r.tiles);
        // The vehicle's offset found again.
        let (_, before, after, _, moved) = r.fits.first().cloned().unwrap();
        assert!(after < before, "{before} → {after}");
        let off = crate::synth::MOBILE_OFFSET;
        assert!((0..3).all(|k| (moved[k] + off[k]).abs() < 0.06), "{moved:?}");
        let count = |c: u8| r.counts.iter().find(|(k, _)| *k == c).map_or(0, |(_, n)| *n);
        for c in [class::GROUND, class::ROAD, class::BUILDING, class::HIGH_VEGETATION, class::CURB] {
            assert!(count(c) > 50, "class {c}: {:?}", r.counts);
        }
        let ex = r.extracted.as_ref().unwrap();
        let n = |name: &str| ex.layer(name).map_or(0, |l| l.features.len());
        assert_eq!(
            n(crate::extract::BUILDINGS),
            4,
            "{:?}",
            ex.layer(crate::extract::BUILDINGS).map(|l| l.features.iter().map(|f| f.attrs.clone()).collect::<Vec<_>>())
        );
        assert!((5..=8).contains(&n(crate::extract::TREES)), "{}", n(crate::extract::TREES));
        assert!(n(crate::extract::CURBS) >= 2, "{}", n(crate::extract::CURBS));
        assert!(n(crate::extract::ROADS) >= 1);
        assert!((5..=8).contains(&n(crate::extract::TREES)), "{}", n(crate::extract::TREES));
        assert!(n(crate::extract::CURBS) >= 2, "{}", n(crate::extract::CURBS));
        assert!(n(crate::extract::ROADS) >= 1);
        assert!((2..=3).contains(&n(crate::extract::MANHOLES)), "{}", n(crate::extract::MANHOLES));
        assert!((2..=4).contains(&n(crate::extract::POLES)), "{}", n(crate::extract::POLES));
        // Building heights within half a metre.
        for f in &ex.layer(crate::extract::BUILDINGS).unwrap().features {
            let h = match f.attrs[0] {
                crate::extract::Val::Num(h) => h,
                _ => f64::NAN,
            };
            assert!(crate::synth::BUILDINGS.iter().any(|b| (b[4] - h).abs() < 0.6), "{h}");
        }
        assert!(r.files.iter().any(|f| f.ends_with("city-model.city.json")));
        let city: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("out/city-model.city.json")).unwrap()).unwrap();
        assert_eq!(city["type"], "CityJSON");
        assert!(city["CityObjects"].as_object().unwrap().values().filter(|o| o["type"] == "Building").count() == 4);
        assert!(r.dtm.is_some() && r.preview.is_some());
        // A model trained on the result classifies a new street alike.
        let o2 = Options {
            sources: vec![Source { path: dir.join("mobile.las").display().to_string(), sensor: Sensor::Mobile, ..Source::default() }],
            out_dir: dir.join("out2").display().to_string(),
            tile: 200.0,
            classifier: Classifier::Train {
                from: vec![r.files.iter().find(|f| f.ends_with("classified-preview.laz")).cloned().unwrap()],
                save: Some(dir.join("model.json").display().to_string()),
                params: TrainParams { trees: 16, ..TrainParams::default() },
            },
            cityjson: false,
            write_points: false,
            epsg: Some(crate::synth::EPSG),
            ..Options::default()
        };
        let r2 = run(&o2, 2, &Ctl::default()).unwrap();
        let (acc, saved) = r2.trained.clone().unwrap();
        assert!(acc > 0.8, "{acc}");
        assert!(saved.is_some());
        let count2 = |c: u8| r2.counts.iter().find(|(k, _)| *k == c).map_or(0, |(_, n)| *n);
        assert!(count2(class::BUILDING) > 100 && count2(class::ROAD) > 100, "{:?}", r2.counts);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

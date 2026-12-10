//! L3: point clouds from drones, SLAM scanners and mobile mapping, brought into one place and
//! turned into a classified base for digital twins.
//!
//! - [`io`]: LAS and LAZ (read in chunks, written as LAS 1.4 or LAZ), E57, PLY and XYZ text.
//! - [`align`]: sources shifted, rotated and fitted onto each other (point-to-plane ICP), thinned
//!   and cleaned of noise.
//! - [`ground`]: the ground found under everything else (a simple morphological filter) and each
//!   point's height above it.
//! - [`features`] and [`classify`]: each point's shape around it, classified by rules, or by a
//!   random forest trained on clouds someone classified ([`forest`]): the AI that carries one
//!   corrected area over to the rest.
//! - [`extract`]: roads, curbs, manholes, buildings, trees and poles as map features, and the
//!   terrain, surface and canopy rasters ([`grid`]).
//! - [`twin`]: a CityJSON city model of it all: the base a digital twin starts from.
//! - [`pipeline`]: all of it over clouds larger than memory, a tile at a time on every core.
//!
//! The algorithms follow their papers: the ground filter Pingel, Clarke & McBride (2013, SMRF),
//! the shape features Weinmann et al. (2015), ICP Chen & Medioni (1992), the forest Breiman
//! (2001), thinning Zhang & Suen (1984), line simplification Douglas & Peucker (1973).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod align;
pub mod classify;
pub mod cloud;
pub mod e57;
pub mod extract;
pub mod features;
pub mod forest;
pub mod grid;
pub mod ground;
pub mod index;
pub mod io;
pub mod las;
pub mod pipeline;
pub mod synth;
pub mod text;
pub mod twin;

pub use cloud::{Point, PointCloud, Sensor, class};

use std::sync::Arc;

/// What went wrong.
#[derive(Debug, Clone, PartialEq)]
pub enum PcError {
    /// The run was asked to stop.
    Cancelled,
    /// A file that isn't what it says, or is damaged.
    Format(String),
    /// Reading or writing.
    Io(String),
    /// Anything else: parameters, a cloud too large, nothing to work on.
    Other(String),
}

impl std::fmt::Display for PcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PcError::Cancelled => write!(f, "cancelled"),
            PcError::Format(s) | PcError::Io(s) | PcError::Other(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for PcError {}

impl From<std::io::Error> for PcError {
    fn from(e: std::io::Error) -> Self {
        PcError::Io(e.to_string())
    }
}

impl From<PcError> for String {
    fn from(e: PcError) -> String {
        e.to_string()
    }
}

pub type Result<T> = std::result::Result<T, PcError>;

/// The run's Cancel and progress: the analysis run on the calling thread's control, carried to the
/// threads the work starts, so Cancel stops them all and their items count.
#[derive(Clone, Default)]
pub struct Ctl {
    probe: Option<Arc<dyn rustgis_data::progress::Probe>>,
    /// What the run is doing now, for its progress line.
    stage: Arc<std::sync::Mutex<String>>,
}

impl Ctl {
    /// The control of the run on this thread (none outside one: the work then only runs).
    pub fn current() -> Ctl {
        Ctl { probe: rustgis_analysis::control::current().map(|c| c as Arc<dyn rustgis_data::progress::Probe>), stage: Arc::default() }
    }

    /// A control of its own (a test's, or a front end's).
    pub fn with(probe: Arc<dyn rustgis_data::progress::Probe>) -> Ctl {
        Ctl { probe: Some(probe), stage: Arc::default() }
    }

    /// Stops the work once the run was asked to.
    pub fn check(&self) -> Result<()> {
        if self.probe.as_ref().is_some_and(|p| p.cancelled()) { Err(PcError::Cancelled) } else { Ok(()) }
    }

    /// Starts counting a step of `total` items, called `stage`.
    pub fn begin(&self, stage: &str, total: usize) {
        if let Ok(mut s) = self.stage.lock() {
            *s = stage.to_string();
        }
        if let Some(p) = &self.probe {
            p.begin(total as u64);
        }
    }

    /// Counts `n` more items done.
    pub fn advance(&self, n: usize) {
        if let Some(p) = &self.probe {
            p.advance(n as u64);
        }
    }

    /// Says what the run is doing now, its count unchanged.
    pub fn set_stage(&self, stage: &str) {
        if let Ok(mut s) = self.stage.lock() {
            *s = stage.to_string();
        }
    }

    /// What the run is doing now.
    pub fn stage(&self) -> String {
        self.stage.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Runs `f` over `0..n` in contiguous ranges on up to `threads` threads (this one among them) and
/// returns the ranges' results in order: the same result as on one thread. Each range looks at
/// Cancel through `ctl` before it starts; a thread the system refuses runs its range here.
pub fn par_ranges<R: Send>(n: usize, threads: usize, ctl: &Ctl, f: impl Fn(std::ops::Range<usize>) -> Result<R> + Sync) -> Result<Vec<R>> {
    // Small work on one thread, in one piece: starting threads costs more than it saves.
    let threads = if n < 20_000 { 1 } else { threads.clamp(1, n.max(1)) };
    // Several ranges a thread, so ranges that cost more are shared out.
    let parts = if threads == 1 { 1 } else { threads * 4 };
    let size = n.div_ceil(parts).max(1);
    let ranges: Vec<std::ops::Range<usize>> = (0..n).step_by(size).map(|a| a..(a + size).min(n)).collect();
    if threads == 1 || ranges.len() <= 1 {
        let mut out = Vec::with_capacity(ranges.len());
        for r in ranges {
            ctl.check()?;
            out.push(f(r)?);
        }
        return Ok(out);
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Result<R>>>> = ranges.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let work = || {
        let _probe = ctl.probe.clone().map(|p| rustgis_data::progress::install(Some(p)));
        loop {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (Some(r), Some(slot)) = (ranges.get(i), slots.get(i)) else { break };
            let res = ctl.check().and_then(|()| f(r.clone()));
            let stop = res.is_err();
            if let Ok(mut s) = slot.lock() {
                *s = Some(res);
            }
            if stop {
                break;
            }
        }
    };
    std::thread::scope(|scope| {
        let mut started = 0;
        for k in 1..threads {
            if std::thread::Builder::new().name(format!("pointcloud-{k}")).spawn_scoped(scope, work).is_ok() {
                started += 1;
            }
        }
        let _ = started;
        work();
    });
    let mut out = Vec::with_capacity(slots.len());
    for s in slots {
        match s.into_inner().ok().flatten() {
            Some(Ok(r)) => out.push(r),
            Some(Err(e)) => return Err(e),
            // A range not reached: another failed first, and its error came before.
            None => return Err(PcError::Cancelled),
        }
    }
    Ok(out)
}

/// The threads to use for `items` items: the user's setting ([`rustgis_data::threads`]).
pub fn threads_for(items: usize) -> usize {
    rustgis_data::threads::for_items(items)
}

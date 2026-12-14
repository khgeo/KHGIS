//! Export a styled raster as Web Mercator PNG tiles in a PMTiles archive.

use rustgis_data::capped::Limit;
use rustgis_geom::{Coord, MERCATOR_R, extent_to_merc};
use rustgis_map::{camera::Camera, projection::Flat, raster::RasterLayer};
use serde_json::json;
use tiny_skia::Pixmap;

use crate::rustgis_tiles::pmtiles::{self, NewArchive, TileType};
use crate::{View, raster};

const MAX_TILES: u64 = 512;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const TILE_SIZE: u32 = 256;
const MAX_LAT: f64 = 85.051_128_779_806_6;
/// Waits in a row that bring nothing new before an export stops waiting for them.
const IDLE_WAITS: usize = 6;

/// Half-open tile interval, retaining a tile for a zero-width extent.
fn tile_range(start: f64, end: f64, n: u32) -> (u32, u32) {
    let first = ((start * f64::from(n)).floor() as i64).clamp(0, i64::from(n) - 1) as u32;
    // One representable step absorbs projection rounding at an exact tile boundary.
    let last = ((end * f64::from(n)).next_down().ceil() as i64 - 1).clamp(i64::from(first), i64::from(n) - 1) as u32;
    (first, last)
}

/// Raster pixels are rendered with the same style and resampling as the map.
pub fn export(layer: &RasterLayer, min_zoom: u8, max_zoom: u8, opacity: f32) -> Result<Vec<u8>, String> {
    export_within(layer, layer.anonymous, min_zoom, max_zoom, opacity, &Limit::none())
}

/// [`export`] with the archive held to `limit`: no tile is drawn after the one that passes it
/// ([`Limit::passed`] then says so). `anonymous` also honors the parent
/// [`rustgis_map::Layer::anonymous`] flag so in-place COG reads match the map render path even
/// when only the layer flag is set.
pub fn export_within(
    layer: &RasterLayer,
    anonymous: bool,
    min_zoom: u8,
    max_zoom: u8,
    opacity: f32,
    limit: &Limit,
) -> Result<Vec<u8>, String> {
    if min_zoom > max_zoom || max_zoom > 16 {
        return Err("zoom range must satisfy 0 <= minZoom <= maxZoom <= 16".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let mut reading;
    #[cfg(not(target_arch = "wasm32"))]
    let layer = if layer.overview_reading() {
        reading = layer.clone();
        reading.wait_for_overview()?;
        &reading
    } else {
        layer
    };
    let r = layer.data.as_deref().ok_or("the raster's pixels are not loaded")?;
    r.require_coordinates()?;
    if layer.style.dra || layer.style.rotation.rem_euclid(360.0) != 0.0 {
        return Err("turn off dynamic range adjustment and raster rotation before exporting tiles".into());
    }
    let e = r.extent();
    if e.is_empty()
        || ![e.min_x, e.min_y, e.max_x, e.max_y].iter().all(|x| x.is_finite())
        || e.min_x < -180.0
        || e.max_x > 180.0
        || e.max_y < -MAX_LAT
        || e.min_y > MAX_LAT
    {
        return Err("the raster must have bounds within one Web Mercator world".into());
    }
    let e = rustgis_geom::Extent::new(e.min_x, e.min_y.max(-MAX_LAT), e.max_x, e.max_y.min(MAX_LAT));
    let m = extent_to_merc(&e);
    let half = std::f64::consts::PI * MERCATOR_R;
    let mut ranges = Vec::new();
    let mut count = 0u64;
    for z in min_zoom..=max_zoom {
        let n = 1u32 << z;
        let (x0, x1) = tile_range((m.min_x + half) / (2.0 * half), (m.max_x + half) / (2.0 * half), n);
        let (y0, y1) = tile_range((half - m.max_y) / (2.0 * half), (half - m.min_y) / (2.0 * half), n);
        count = count.saturating_add(u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1));
        if count > MAX_TILES {
            return Err(format!("raster export exceeds {MAX_TILES} tiles; reduce the zoom range or raster extent"));
        }
        ranges.push((z, x0, x1, y0, y1));
    }
    let stats = layer.masked_stats();
    // Its cast shadows, sky and texture, waited for; ones that can't be drawn leave the archive unwritten,
    // as a part drawn from less than it needs does.
    let lit = |got: rustgis_map::raster::CastShadows, what: &str| match got {
        rustgis_map::raster::CastShadows::Ready(grid) => Ok(Some(grid)),
        rustgis_map::raster::CastShadows::Unavailable(why) => Err(format!("{}: {why}, so the archive isn't written", r.name)),
        // Only when the run is cancelled: nothing is written.
        rustgis_map::raster::CastShadows::Pending => {
            Err(format!("{}: its {what} worked out (the export was cancelled), so the archive isn't written", r.name))
        }
        rustgis_map::raster::CastShadows::None => Ok(None),
    };
    let shadow = lit(layer.cast_shadows(true, (u64::MAX, u64::MAX), || {}), "cast shadows weren't")?;
    let sky = lit(layer.sky_view(true, (u64::MAX, u64::MAX), || {}), "sky visibility wasn't")?;
    let turns = lit(layer.light_turns(true, (u64::MAX, u64::MAX), || {}), "light's turns toward the landforms weren't")?;
    let texture = lit(layer.texture_light(true, (u64::MAX, u64::MAX), || {}), "texture wasn't")?;
    let light = raster::Lights {
        shadow: shadow.as_deref().map(Vec::as_slice),
        sky: sky.as_deref().map(Vec::as_slice),
        texture: texture.as_deref().map(Vec::as_slice),
        water: None,
        turns: turns.as_deref().map(Vec::as_slice),
    };
    // A raster read in place waits for its tiles natively, two minutes at most in all.
    let deadline = web_time::Instant::now() + rustgis_data::raster::IN_PLACE_WAIT;
    // In the order the archive holds them, so each goes straight into it.
    let mut places: Vec<(u64, u8, u32, u32)> = ranges
        .into_iter()
        .flat_map(|(z, x0, x1, y0, y1)| (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (pmtiles::tile_id(z, x, y), z, x, y))))
        .collect();
    places.sort_unstable();
    let mut archive = pmtiles::Builder::new(limit);
    let mut bytes = 0usize;
    for (_, z, x, y) in places {
        let size = 2.0 * half / f64::from(1u32 << z);
        rustgis_data::progress::check().map_err(|e| e.to_string())?;
        if crate::cancel::requested() {
            return Err(rustgis_data::DataError::Cancelled.to_string());
        }
        let center = Coord::new(-half + (f64::from(x) + 0.5) * size, half - (f64::from(y) + 0.5) * size);
        let view = View { width: 256.0, height: 256.0, pixels_per_point: 1.0, camera: Camera::new(center, size / 256.0), sky: false };
        let place = raster::Place::Flat(&Flat::Mercator, "EPSG:3857");
        let stats = stats.as_deref().map(Vec::as_slice);
        let mut image = Pixmap::new(TILE_SIZE, TILE_SIZE).ok_or("couldn't allocate a raster tile")?;
        let address = layer.path.as_deref().filter(|_| layer.reads_in_place()).map(|a| {
            if anonymous || layer.anonymous {
                std::borrow::Cow::Owned(crate::rustgis_tiles::s3::anonymous_once(a))
            } else {
                std::borrow::Cow::Borrowed(a)
            }
        });
        match address.as_deref() {
            // Read in place: at the tile's level, once its parts have arrived (natively;
            // the browser draws what has).
            Some(address) => {
                let mut idle = 0;
                loop {
                    rustgis_data::progress::check().map_err(|e| e.to_string())?;
                    if crate::cancel::requested() {
                        return Err(rustgis_data::DataError::Cancelled.to_string());
                    }
                    let drawn_at = crate::rustgis_tiles::cache::generation();
                    match raster::draw_in_place(&mut image, address, r, &layer.style, stats, &view, opacity, true, place, light) {
                        Ok(false) => break,
                        Ok(true) => {}
                        // Drawn from less than the tile needs: not written in its place.
                        Err(e) => return Err(format!("{}: {e}, so the archive isn't written", r.name)),
                    }
                    // An archive of the overview where the image is wanted isn't written.
                    let left = deadline.saturating_duration_since(web_time::Instant::now());
                    if cfg!(target_arch = "wasm32") {
                        return Err(format!(
                            "{}: its tiles are still being read (this export asked for the rest): export again once they are in",
                            r.name
                        ));
                    }
                    if left.is_zero() || idle >= IDLE_WAITS {
                        return Err(format!("{}: its tiles didn't all arrive, so the archive isn't written", r.name));
                    }
                    crate::rustgis_tiles::cache::wait_for_news_unless(drawn_at, left.min(web_time::Duration::from_secs(30)), || {
                        crate::cancel::requested() || rustgis_data::progress::check().is_err()
                    });
                    if crate::rustgis_tiles::cache::generation() == drawn_at {
                        idle += 1;
                    } else {
                        idle = 0;
                    }
                    image.fill(tiny_skia::Color::TRANSPARENT);
                }
            }
            None => raster::draw(&mut image, r, &layer.style, stats, &view, opacity, true, place, light),
        }
        if image.data().as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
            continue;
        }
        let png = image.encode_png().map_err(|e| format!("couldn't encode a raster tile: {e}"))?;
        bytes = bytes.checked_add(png.len()).ok_or("raster tile data is too large")?;
        if bytes > MAX_BYTES {
            return Err("raster export exceeds 64 MiB of tile data; reduce the zoom range or raster extent".into());
        }
        archive.push(z, x, y, &png)?;
    }
    rustgis_data::progress::check().map_err(|e| e.to_string())?;
    if crate::cancel::requested() {
        return Err(rustgis_data::DataError::Cancelled.to_string());
    }
    if archive.is_empty() {
        return Err("the raster has no visible pixels in the requested tiles".into());
    }
    archive.finish(&NewArchive {
        tile_type: TileType::Png,
        gzipped_tiles: false,
        bounds: [e.min_x, e.min_y, e.max_x, e.max_y],
        metadata: json!({"name": r.name}),
    })
}

/// The zooms a raster's tiles go between: the one whose pixels are about the raster's own (finer
/// by a level when between two), and the one where the whole raster fits a tile or two.
pub fn zooms(layer: &RasterLayer) -> Result<(u8, u8), String> {
    let r = layer.data.as_deref().ok_or("the raster's pixels are not loaded")?;
    let e = r.extent();
    let m = extent_to_merc(&rustgis_geom::Extent::new(e.min_x, e.min_y.max(-MAX_LAT), e.max_x, e.max_y.min(MAX_LAT)));
    let across = f64::from(r.width.max(1));
    let res = (m.max_x - m.min_x) / across;
    if !res.is_finite() || res <= 0.0 {
        return Err("the raster has no size on the map".into());
    }
    let world = 2.0 * std::f64::consts::PI * MERCATOR_R;
    let max = (world / (f64::from(TILE_SIZE) * res)).log2().ceil().clamp(0.0, 16.0) as u8;
    let span = (m.max_x - m.min_x).max(m.max_y - m.min_y);
    let min = (world / span).log2().floor().clamp(0.0, f64::from(max)) as u8;
    Ok((min, max))
}

/// The raster as Web Mercator PNG tiles `(zoom, column, row from the top, png)`, drawn as the map
/// draws it, from `min_zoom` to `max_zoom`; at most `max_tiles` tiles and `max_bytes` of them (a
/// GeoPackage's tiles, KHGIS's QGIS package). A raster read in place is refused: its pixels are
/// drawn from its file as an archive is written ([`export`]).
pub fn tiles(
    layer: &RasterLayer,
    min_zoom: u8,
    max_zoom: u8,
    opacity: f32,
    max_tiles: u64,
    max_bytes: usize,
) -> Result<Vec<(u8, u32, u32, Vec<u8>)>, String> {
    if min_zoom > max_zoom || max_zoom > 16 {
        return Err("zoom range must satisfy 0 <= minZoom <= maxZoom <= 16".into());
    }
    if layer.reads_in_place() {
        return Err("it is read in place from its file: its pixels aren't all here to save".into());
    }
    let r = layer.data.as_deref().ok_or("the raster's pixels are not loaded")?;
    r.require_coordinates()?;
    if layer.style.dra || layer.style.rotation.rem_euclid(360.0) != 0.0 {
        return Err("turn off dynamic range adjustment and raster rotation before exporting tiles".into());
    }
    let e = r.extent();
    if e.is_empty()
        || ![e.min_x, e.min_y, e.max_x, e.max_y].iter().all(|x| x.is_finite())
        || e.min_x < -180.0
        || e.max_x > 180.0
        || e.max_y < -MAX_LAT
        || e.min_y > MAX_LAT
    {
        return Err("the raster must have bounds within one Web Mercator world".into());
    }
    let e = rustgis_geom::Extent::new(e.min_x, e.min_y.max(-MAX_LAT), e.max_x, e.max_y.min(MAX_LAT));
    let m = extent_to_merc(&e);
    let half = std::f64::consts::PI * MERCATOR_R;
    let mut places = Vec::new();
    let mut count = 0u64;
    for z in min_zoom..=max_zoom {
        let n = 1u32 << z;
        let (x0, x1) = tile_range((m.min_x + half) / (2.0 * half), (m.max_x + half) / (2.0 * half), n);
        let (y0, y1) = tile_range((half - m.max_y) / (2.0 * half), (half - m.min_y) / (2.0 * half), n);
        count = count.saturating_add(u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1));
        if count > max_tiles {
            return Err(format!("raster export exceeds {max_tiles} tiles; reduce the zoom range or raster extent"));
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                places.push((z, x, y));
            }
        }
    }
    let stats = layer.masked_stats();
    let lit = |got: rustgis_map::raster::CastShadows, what: &str| match got {
        rustgis_map::raster::CastShadows::Ready(grid) => Ok(Some(grid)),
        rustgis_map::raster::CastShadows::Unavailable(why) => Err(format!("{}: {why}, so its tiles aren't saved", r.name)),
        rustgis_map::raster::CastShadows::Pending => Err(format!("{}: its {what} worked out, so its tiles aren't saved", r.name)),
        rustgis_map::raster::CastShadows::None => Ok(None),
    };
    let shadow = lit(layer.cast_shadows(true, (u64::MAX, u64::MAX), || {}), "cast shadows weren't")?;
    let sky = lit(layer.sky_view(true, (u64::MAX, u64::MAX), || {}), "sky visibility wasn't")?;
    let light = raster::Lights { shadow: shadow.as_deref().map(Vec::as_slice), sky: sky.as_deref().map(Vec::as_slice), water: None };
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for (z, x, y) in places {
        if crate::cancel::requested() {
            return Err(rustgis_data::DataError::Cancelled.to_string());
        }
        let size = 2.0 * half / f64::from(1u32 << z);
        let center = Coord::new(-half + (f64::from(x) + 0.5) * size, half - (f64::from(y) + 0.5) * size);
        let view = View { width: 256.0, height: 256.0, pixels_per_point: 1.0, camera: Camera::new(center, size / 256.0), sky: false };
        let place = raster::Place::Flat(&Flat::Mercator, "EPSG:3857");
        let mut image = Pixmap::new(TILE_SIZE, TILE_SIZE).ok_or("couldn't allocate a raster tile")?;
        raster::draw(&mut image, r, &layer.style, stats.as_deref().map(Vec::as_slice), &view, opacity, true, place, light);
        if image.data().as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
            continue;
        }
        let png = image.encode_png().map_err(|e| format!("couldn't encode a raster tile: {e}"))?;
        bytes = bytes.checked_add(png.len()).ok_or("raster tile data is too large")?;
        if bytes > max_bytes {
            return Err(format!("raster export exceeds {} MiB of tile data; reduce the zoom range or raster extent", max_bytes >> 20));
        }
        out.push((z, x, y, png));
    }
    if out.is_empty() {
        return Err("the raster has no visible pixels in the requested tiles".into());
    }
    Ok(out)
}

/// The value a value tile gives a cell with no data.
pub const VALUE_NODATA: u16 = u16::MAX;

/// Band `band` of the raster as Web Mercator tiles of its values `(zoom, column, row from the
/// top, png)`: 16-bit grey PNGs holding each cell's whole-number value (nearest cell), and
/// [`VALUE_NODATA`] where it has none (outside it, no data, or masked), for a GeoPackage's gridded
/// coverage, which GDAL and QGIS read as the class values. From `min_zoom` to `max_zoom`; at most
/// `max_tiles` tiles and `max_bytes` of them. Values that aren't whole numbers from 0 to 65 534
/// are refused (a class map's are).
pub fn value_tiles(
    layer: &RasterLayer,
    band: usize,
    min_zoom: u8,
    max_zoom: u8,
    max_tiles: u64,
    max_bytes: usize,
) -> Result<Vec<(u8, u32, u32, Vec<u8>)>, String> {
    if min_zoom > max_zoom || max_zoom > 16 {
        return Err("zoom range must satisfy 0 <= minZoom <= maxZoom <= 16".into());
    }
    if layer.reads_in_place() {
        return Err("it is read in place from its file: its pixels aren't all here to save".into());
    }
    let r = layer.data.as_deref().ok_or("the raster's pixels are not loaded")?;
    r.require_coordinates()?;
    if band >= r.bands.len() {
        return Err("it has no such band".into());
    }
    let e = r.extent();
    if e.is_empty() || ![e.min_x, e.min_y, e.max_x, e.max_y].iter().all(|x| x.is_finite()) || e.max_y < -MAX_LAT || e.min_y > MAX_LAT {
        return Err("the raster must have bounds within one Web Mercator world".into());
    }
    let e = rustgis_geom::Extent::new(e.min_x.max(-180.0), e.min_y.max(-MAX_LAT), e.max_x.min(180.0), e.max_y.min(MAX_LAT));
    let m = extent_to_merc(&e);
    let half = std::f64::consts::PI * MERCATOR_R;
    let value = |col: i64, row: i64| -> Option<Result<u16, String>> {
        let v = r.value(band, col, row)?;
        if !v.is_finite() || r.nodata.is_some_and(|n| f64::from(v) == n) || layer.style.mask.hides(v) {
            return None;
        }
        if v.fract() != 0.0 || v < 0.0 || v >= f32::from(VALUE_NODATA) {
            return Some(Err(format!("its value {v} isn't a whole number from 0 to 65534")));
        }
        Some(Ok(v as u16))
    };
    let mut out = Vec::new();
    let mut count = 0u64;
    let mut bytes = 0usize;
    for z in min_zoom..=max_zoom {
        let n = 1u32 << z;
        let (x0, x1) = tile_range((m.min_x + half) / (2.0 * half), (m.max_x + half) / (2.0 * half), n);
        let (y0, y1) = tile_range((half - m.max_y) / (2.0 * half), (half - m.min_y) / (2.0 * half), n);
        count = count.saturating_add(u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1));
        if count > max_tiles {
            return Err(format!("raster export exceeds {max_tiles} tiles; reduce the zoom range or raster extent"));
        }
        let size = 2.0 * half / f64::from(n);
        let cell = size / f64::from(TILE_SIZE);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if crate::cancel::requested() {
                    return Err(rustgis_data::DataError::Cancelled.to_string());
                }
                let mut pixels = vec![VALUE_NODATA; (TILE_SIZE * TILE_SIZE) as usize];
                let mut any = false;
                for (i, px) in pixels.iter_mut().enumerate() {
                    let (c, rr) = ((i as u32 % TILE_SIZE) as f64, (i as u32 / TILE_SIZE) as f64);
                    let at = Coord::new(-half + f64::from(x) * size + (c + 0.5) * cell, half - f64::from(y) * size - (rr + 0.5) * cell);
                    let Some((col, row)) = r.pixel_at(rustgis_geom::merc_to_lonlat(at)) else { continue };
                    match value(col, row) {
                        Some(Ok(v)) => {
                            *px = v;
                            any = true;
                        }
                        Some(Err(e)) => return Err(e),
                        None => {}
                    }
                }
                if !any {
                    continue;
                }
                let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(TILE_SIZE, TILE_SIZE, pixels)
                    .ok_or("couldn't make a value tile")?;
                let mut png = std::io::Cursor::new(Vec::new());
                img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| format!("couldn't encode a value tile: {e}"))?;
                let png = png.into_inner();
                bytes = bytes.checked_add(png.len()).ok_or("raster tile data is too large")?;
                if bytes > max_bytes {
                    return Err(format!(
                        "raster export exceeds {} MiB of tile data; reduce the zoom range or raster extent",
                        max_bytes >> 20
                    ));
                }
                out.push((z, x, y, png));
            }
        }
    }
    if out.is_empty() {
        return Err("the raster has no visible pixels in the requested tiles".into());
    }
    Ok(out)
}

#[expect(clippy::disallowed_methods, reason = "a thread the system refuses fails the test, as it should")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::rustgis_tiles::cache::{self, Payload, State, Want};
    use rustgis_data::raster::{ColorHint, Crs, GeoTransform, Raster};

    #[test]
    fn cancelling_a_pending_raster_read_returns_no_archive() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        struct Probe(Arc<AtomicBool>);
        impl rustgis_data::progress::Probe for Probe {
            fn cancelled(&self) -> bool {
                self.0.load(Ordering::Relaxed)
            }
            fn begin(&self, _: u64) {}
            fn advance(&self, _: u64) {}
        }
        let address = "https://tiles.test/waits/cancelled-raster.tif";
        let fetch = crate::tiles::tests::hold_fetch(&format!("{address}{}0-65535", cache::RANGE));
        let mut overview = Raster::new(
            "pending",
            4,
            4,
            vec![(0..16).map(|v| v as f32).collect()],
            GeoTransform { origin_x: -180.0, origin_y: 80.0, pixel_width: 90.0, pixel_height: -40.0 },
            Crs::LonLat,
            None,
            ColorHint::Gray,
            "Float32",
        )
        .unwrap();
        overview.overview = Some((4096, 4096));
        let layer = RasterLayer::in_place(overview, address);
        let flag = Arc::new(AtomicBool::new(false));
        let cancel = flag.clone();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let _probe = rustgis_data::progress::install(Some(Arc::new(Probe(flag))));
            tx.send(export(&layer, 0, 0, 1.0)).unwrap();
        });
        let done = fetch.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        cancel.store(true, Ordering::Relaxed);
        // test-wait: export cancellation must complete while the raster header remains held.
        let result = rx.recv_timeout(std::time::Duration::from_secs(2));
        done(Err("test fetch released".into()));
        assert_eq!(result.unwrap(), Err(rustgis_data::DataError::Cancelled.to_string()));
        worker.join().unwrap();
    }

    #[test]
    fn tile_ranges_respect_exact_and_near_boundaries() {
        let n = 65_536;
        let start = 1000.0 / f64::from(n);
        let end = 1022.0 / f64::from(n);
        assert_eq!(tile_range(start, end, n), (1000, 1021));
        assert_eq!(tile_range(start, 1022.0_f64.next_up() / f64::from(n), n), (1000, 1021));
        assert_eq!(tile_range(start, end + 1e-12, n), (1000, 1022));
        assert_eq!(tile_range(start, end - 1e-12, n), (1000, 1021));
        assert_eq!(tile_range(start, start, n), (1000, 1000));
        let (first, last) = tile_range(start, end, n);
        assert_eq!((last - first + 1).pow(2), 484);
    }

    /// A raster read in place whose image can't be read isn't exported from its overview.
    #[test]
    fn an_in_place_raster_unread_is_not_exported_from_its_overview() {
        let mut overview = Raster::new(
            "gone",
            4,
            4,
            vec![(0..16).map(|v| v as f32).collect()],
            GeoTransform { origin_x: -180.0, origin_y: 80.0, pixel_width: 90.0, pixel_height: -40.0 },
            Crs::LonLat,
            None,
            ColorHint::Gray,
            "Float32",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        overview.overview = Some((4096, 4096));
        let layer = RasterLayer::in_place(overview, "http://127.0.0.1:9/gone.tif");
        let e = export(&layer, 2, 2, 1.0).err().unwrap_or_else(|| panic!("an archive of the overview"));
        assert!(e.contains("the archive isn't written"), "{e}");
        // With cast shadows, which only the whole image could have: refused for them, and said.
        let mut layer = layer;
        layer.style.renderer = rustgis_map::RasterRenderer::ShadedRelief {
            band: 0,
            ramp: None,
            azimuth: 315.0,
            altitude: 30.0,
            z_factor: 1.0,
            shadow: 1.0,
            sky: 0.0,
            texture: 0.0,
            fill: 0.0,
            rock: None,
            ambient: None,
            balanced: false,
            shadow_softness: None,
            aerial: 0.0,
            terrain_type: 0.0,
            flats: None,
            generalize: 0.0,
            neutral: false,
            sun_color: None,
            shadow_color: None,
            adapt: 0.0,
        };
        let e = export(&layer, 2, 2, 1.0).err().unwrap_or_else(|| panic!("an archive without its shadows"));
        assert!(e.contains("cast shadows") && e.contains("read in place"), "{e}");
    }

    /// An export cancelled while it waits for a layer's cast shadows writes nothing, and says why.
    #[test]
    fn a_cancelled_wait_for_cast_shadows_writes_no_archive() {
        struct Cancelled;
        impl rustgis_data::progress::Probe for Cancelled {
            fn cancelled(&self) -> bool {
                true
            }
            fn begin(&self, _: u64) {}
            fn advance(&self, _: u64) {}
        }
        let n = 1500u32;
        let data: Vec<f32> = (0..n * n).map(|i| (i % n) as f32 * 0.01).collect();
        let gt = GeoTransform { origin_x: 0.0, origin_y: 1.0, pixel_width: 1.0 / f64::from(n), pixel_height: -1.0 / f64::from(n) };
        let raster =
            Raster::new("plain", n, n, vec![data], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap_or_else(|e| panic!("{e}"));
        let mut layer = RasterLayer::from_path(raster, "plain.tif");
        layer.style.renderer = rustgis_map::RasterRenderer::ShadedRelief {
            band: 0,
            ramp: None,
            azimuth: 90.0,
            altitude: 2.0,
            z_factor: 1.0,
            shadow: 1.0,
            sky: 0.0,
            texture: 0.0,
            fill: 0.0,
            rock: None,
            ambient: None,
            balanced: false,
            shadow_softness: None,
            aerial: 0.0,
            terrain_type: 0.0,
            flats: None,
            generalize: 0.0,
            neutral: false,
            sun_color: None,
            shadow_color: None,
            adapt: 0.0,
        };
        let _cancelled = rustgis_data::progress::install(Some(std::sync::Arc::new(Cancelled)));
        let e = export(&layer, 0, 0, 1.0).err().unwrap_or_else(|| panic!("an archive without its shadows"));
        assert!(e.contains("cancelled") && e.contains("isn't written"), "{e}");
    }

    #[test]
    fn exports_png_tiles_and_rejects_unbounded_or_unsupported_requests() {
        let raster = Raster::new(
            "test",
            4,
            4,
            vec![(0..16).map(|v| v as f32).collect()],
            GeoTransform { origin_x: -180.0, origin_y: 80.0, pixel_width: 90.0, pixel_height: -40.0 },
            Crs::LonLat,
            None,
            ColorHint::Gray,
            "Float32",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let mut layer = RasterLayer::from_path(raster, "test.tif");
        let data = export(&layer, 0, 1, 1.0).unwrap_or_else(|e| panic!("{e}"));
        let path = std::env::temp_dir().join(format!("rustgis-raster-tiles-{}.pmtiles", std::process::id()));
        std::fs::write(&path, data).unwrap_or_else(|e| panic!("{e}"));
        let archive = path.to_string_lossy();
        let info = pmtiles::info_blocking(&archive, std::time::Duration::from_secs(10)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(info.tile_type, TileType::Png);
        assert_eq!((info.min_zoom, info.max_zoom), (0, 1));
        let url = format!("pmtiles:0/0/0@{archive}");
        let _ = cache::get(&url, Want::Image);
        cache::wait(web_time::Duration::from_secs(10));
        let State::Ready(payload) = cache::get(&url, Want::Image) else { panic!("tile did not load") };
        let Payload::Image(image) = payload.as_ref() else { panic!("tile was not an image") };
        assert_eq!((image.width(), image.height()), (256, 256));
        assert!(image.data().as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let faded_path = std::env::temp_dir().join(format!("rustgis-raster-tiles-faded-{}.pmtiles", std::process::id()));
        std::fs::write(&faded_path, export(&layer, 0, 0, 0.25).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
        let faded_url = format!("pmtiles:0/0/0@{}", faded_path.display());
        let _ = cache::get(&faded_url, Want::Image);
        cache::wait(web_time::Duration::from_secs(10));
        let State::Ready(faded) = cache::get(&faded_url, Want::Image) else { panic!("faded tile did not load") };
        let Payload::Image(faded) = faded.as_ref() else { panic!("faded tile was not an image") };
        let original_alpha = image.data().as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap_or_default();
        let faded_alpha = faded.data().as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap_or_default();
        assert_eq!(original_alpha, 255);
        assert!((63..=64).contains(&faded_alpha), "faded alpha: {faded_alpha}");
        assert!(export(&layer, 3, 2, 1.0).is_err());
        assert!(export(&layer, 0, 16, 1.0).is_err());
        layer.style.mask.min = Some(100.0);
        layer.style.mask.max = Some(200.0);
        assert!(export(&layer, 0, 0, 1.0).is_err());
        layer.style.mask = Default::default();
        layer.style.dra = true;
        assert!(export(&layer, 0, 0, 1.0).is_err());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(faded_path);
    }
}

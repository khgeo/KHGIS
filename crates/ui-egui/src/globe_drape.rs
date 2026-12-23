//! The moving globe. While the globe turns or zooms, the map drawn flat once (in Web Mercator)
//! is laid over the sphere as a textured mesh, so a frame only moves vertices, as MapLibre's
//! globe does; the atmosphere and lighting are sprites scaled with the disc. The exact frame is
//! drawn again once the globe settles. Space around it is the live night sky (`nightsky`).

use egui::epaint::Vertex;
use egui::{Color32, Mesh, Painter, Rect, Shape, TextureFilter, TextureHandle, TextureOptions, pos2, vec2};
use rustgis_engine::geom::{Coord, Extent, extent_to_merc, merc_to_lonlat};
use rustgis_engine::map::{Globe, Map, Rgba};
use rustgis_engine::render::{self, GLOBE_GLOW, View};

use crate::theme::c32;

/// How far past the view the drape reaches on each side, as a fraction of its size: the globe
/// can turn this far before the drape is drawn again.
const MARGIN: f64 = 0.25;
/// Zooming out past the drape draws it this much coarser and with this margin instead, so it
/// keeps covering the view while the zoom goes on, for about the same work.
const ZOOM_OUT_COARSER: f64 = 2.0;
const ZOOM_OUT_MARGIN: f64 = 1.0;
/// Zooming in past this factor of the drape's scale draws it again, sharper.
const MAX_ZOOM_IN: f64 = 2.0;
/// Seconds between drawing the drape again for tiles that have arrived meanwhile.
const TILE_REFRESH: f64 = 0.5;
/// The sprites' disc radius in pixels: drawn once at this size and scaled with the disc (they
/// are smooth gradients, so scaling doesn't show).
const SPRITE_R: f32 = 512.0;

/// The view a drape of `boxes` is drawn with: the camera's scale, at up to `ppp` pixels per
/// point and no finer than `detail` (metres per point at `ppp`).
fn drape_view(map: &Map, w: f64, h: f64, ppp: f32, detail: f64, boxes: &[Extent]) -> View {
    // A whole-world drape can otherwise grow to tens of millions of pixels as the camera
    // zooms in, despite showing only a screen's worth of detail. Bound the combined area,
    // including both antimeridian patches, as well as each side. Its margins and Web
    // Mercator's stretched high latitudes take a few screens' worth of pixels to show the view
    // near screen density; more sharpens it little and stalls the frames that draw it.
    let area: f64 = boxes.iter().map(extent_to_merc).map(|b| b.width() * b.height()).sum();
    let p = f64::from(ppp);
    let pixels = (2.0 * w * h * p * p).clamp(131_072.0, 2_097_152.0);
    let sample_res = detail.max((area / pixels).sqrt() * p);
    // Coarsen the pixels, never the camera's scale: symbols and strokes are sized in points,
    // so drawing at a coarser scale would bake them in larger than they are.
    View { width: w, height: h, pixels_per_point: p * map.camera.res / sample_res, camera: map.camera, sky: true }
}

/// What a drape shows, besides the view: a change draws it again.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct DrapeKey {
    /// The session's revision.
    pub rev: u64,
    /// Streamed layers' reads finished so far.
    pub sources: u64,
}

struct Drape {
    key: DrapeKey,
    /// Pixels per point it was drawn at.
    ppp: f32,
    /// Its detail, in Web Mercator metres per point.
    res: f64,
    /// The camera's resolution when it was drawn.
    cam_res: f64,
    /// The tile cache's generation when it was drawn, and when (seconds).
    tiles: u64,
    built: f64,
    /// Each picture: its longitude/latitude box, its Web Mercator box and its texture.
    patches: Vec<(Extent, Extent, TextureHandle)>,
    /// Each picture's ground, where it stands up.
    relief: Option<Vec<Relief>>,
}

/// The cells across and down of a picture's ground.
const RELIEF: usize = 176;

/// The ground under a picture of a drape, on a grid of [`RELIEF`] cells each way.
struct Relief {
    /// Heights in Earth radii, by rows from the north-west.
    up: Vec<f64>,
    /// How light each place is, lit from the north-west.
    light: Vec<u8>,
}

impl Relief {
    fn read(ground: &render::terrain::Ground, merc: &Extent) -> Relief {
        let n = RELIEF;
        let at = |i: usize, j: usize| {
            Coord::new(merc.min_x + merc.width() * i as f64 / n as f64, merc.max_y - merc.height() * j as f64 / n as f64)
        };
        // The sea is flat: its floor isn't shown.
        let metres: Vec<f64> =
            (0..=n).flat_map(|j| (0..=n).map(move |i| (i, j))).map(|(i, j)| ground.height(at(i, j)).unwrap_or(0.0).max(0.0)).collect();
        let height = |i: usize, j: usize| metres[j.min(n) * (n + 1) + i.min(n)];
        let mut light = Vec::with_capacity(metres.len());
        for j in 0..=n {
            let across = merc.width() / n as f64 * ground.per_unit(at(0, j));
            let down = merc.height() / n as f64 * ground.per_unit(at(0, j));
            for i in 0..=n {
                let (w, e) = (i.saturating_sub(1), (i + 1).min(n));
                let (u, d) = (j.saturating_sub(1), (j + 1).min(n));
                let east = (height(e, j) - height(w, j)) / ((e - w) as f64 * across).max(1e-9);
                let south = (height(i, d) - height(i, u)) / ((d - u) as f64 * down).max(1e-9);
                // The slope's normal against light from the north-west, 45 degrees up.
                let lit = (1.0 + (east + south) / std::f64::consts::SQRT_2) / (1.0 + east * east + south * south).sqrt();
                // Level ground keeps the picture as it is; a slope away from the light darkens it.
                light.push((lit.clamp(0.42, 1.0) * 255.0) as u8);
            }
        }
        let up = metres.iter().map(|m| m / rustgis_engine::geom::MERCATOR_R).collect();
        Relief { up, light }
    }
}

struct Sprites {
    key: (Rgba, render::Atmosphere),
    under: TextureHandle,
    over: TextureHandle,
}

/// The drape and sprites of the moving globe, kept between drags while the map doesn't change.
#[derive(Default)]
pub(crate) struct GlobeDrape {
    drape: Option<Drape>,
    sprites: Option<Sprites>,
    /// The 3D models standing on the globe (`render::globe_models`), for the map they were found
    /// on, and each one's pictures as a texture (`None` for one of colours alone).
    models: Option<(DrapeKey, Vec<render::Standing>, Vec<Option<egui::TextureId>>)>,
    /// The models' pictures as textures, by the model they belong to (kept while it is).
    skins: Vec<(std::sync::Arc<rustgis_engine::data::mesh3d::Mesh3d>, TextureHandle)>,
}

/// The most model triangles a moving globe draws in a frame: past it, every so many of each
/// model's (the settled frame draws them all).
const MOVING_TRIANGLES: usize = 150_000;
/// The most vertices of one mesh: within 16-bit indices, which some screens' painters need.
const MESH_VERTICES: usize = 60_000;

impl GlobeDrape {
    /// Lets go of the textures (the map is no longer a globe).
    pub fn clear(&mut self) {
        self.drape = None;
        self.sprites = None;
        self.models = None;
        self.skins.clear();
    }

    /// Makes sure the drape covers the `w × h` view, drawing it again when the view has turned
    /// or zoomed past it or the map changed. False when there is nothing to drape.
    pub fn prepare(&mut self, ctx: &egui::Context, map: &mut Map, key: DrapeKey, tiles: u64, w: f64, h: f64, ppp: f32, time: f64) -> bool {
        let g = Globe::new(&map.camera, w, h);
        // A screen's worth of detail: at most one point per pixel, so a dense screen keeps the
        // drawing cheap (the settled frame is sharp).
        // A globe whose ground stands up is shown so at rest too, so sharper.
        let raised = render::terrain::Ground::on_globe(map, &map.camera).is_some();
        let drape_ppp = ppp.min(if raised { 1.5 } else { 1.0 });
        let res = map.camera.res;
        let fresh = self.drape.as_ref().is_some_and(|d| {
            let boxes: Vec<Extent> = d.patches.iter().map(|p| p.0).collect();
            d.key == key
                && d.relief.is_some() == raised
                && d.ppp == drape_ppp
                && res * MAX_ZOOM_IN >= d.res
                && (d.tiles == tiles || time - d.built < TILE_REFRESH)
                && g.drape_covers(w, h, &boxes)
        });
        if !fresh {
            // Zooming out: coarser and wider, so the next steps out are covered too.
            let zooming_out = self.drape.as_ref().is_some_and(|d| res > d.cam_res * 1.01);
            let (detail, margin) = if zooming_out { (res * ZOOM_OUT_COARSER, ZOOM_OUT_MARGIN) } else { (res, MARGIN) };
            let boxes = g.drape_extents(w, h, margin);
            let max_side = ctx.input(|i| i.max_texture_side).clamp(256, 4096) as u32;
            let view = drape_view(map, w, h, drape_ppp, detail, &boxes);
            let pictures = render::render_globe_drape(map, &view, &boxes, max_side);
            if pictures.is_empty() {
                self.drape = None;
                return false;
            }
            let options = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
            let mut old = self.drape.take().map(|d| d.patches).unwrap_or_default().into_iter().map(|p| p.2);
            let patches = pictures
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    let size = [p.pixmap.width() as usize, p.pixmap.height() as usize];
                    let img = egui::ColorImage::from_rgba_premultiplied(size, p.pixmap.data());
                    let tex = match old.next() {
                        Some(mut t) => {
                            t.set(img, options);
                            t
                        }
                        None => ctx.load_texture(format!("globe_drape_{i}"), img, options),
                    };
                    let ll = Extent::from_points(
                        merc_to_lonlat(Coord::new(p.merc.min_x, p.merc.min_y)),
                        merc_to_lonlat(Coord::new(p.merc.max_x, p.merc.max_y)),
                    );
                    (ll, p.merc, tex)
                })
                .collect::<Vec<(Extent, Extent, TextureHandle)>>();
            let relief = render::terrain::Ground::on_globe(map, &map.camera)
                .map(|g| patches.iter().map(|(_, merc, _)| Relief::read(&g, merc)).collect());
            self.drape = Some(Drape { key, ppp: drape_ppp, res: detail, cam_res: res, tiles, built: time, patches, relief });
        }
        // Tiles that came since are drawn once their turn comes.
        if raised && self.drape.as_ref().is_some_and(|d| d.tiles != tiles) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(TILE_REFRESH));
        }
        // The models standing on it, found again when the map changes.
        if self.models.as_ref().is_none_or(|(k, ..)| *k != key) {
            let models = render::globe_models(map);
            // Their pictures, uploaded once a model.
            let mut old = std::mem::take(&mut self.skins);
            let mut kept: Vec<(std::sync::Arc<rustgis_engine::data::mesh3d::Mesh3d>, TextureHandle)> = Vec::new();
            let mut textures = Vec::with_capacity(models.len());
            for (_, _, skin) in &models {
                let Some((sp, sk)) = skin.as_ref().and_then(|sp| Some((sp, sp.skin()?))) else {
                    textures.push(None);
                    continue;
                };
                if let Some((_, t)) = kept.iter().find(|(m, _)| std::sync::Arc::ptr_eq(m, &sp.mesh)) {
                    textures.push(Some(t.id()));
                    continue;
                }
                let tex = match old.iter().position(|(m, _)| std::sync::Arc::ptr_eq(m, &sp.mesh)) {
                    Some(i) => old.swap_remove(i).1,
                    None => {
                        let img = egui::ColorImage::from_rgba_unmultiplied([sk.width as usize, sk.height as usize], &sk.rgba);
                        ctx.load_texture("model_skin", img, TextureOptions::LINEAR)
                    }
                };
                textures.push(Some(tex.id()));
                kept.push((sp.mesh.clone(), tex));
            }
            self.skins = kept;
            self.models = Some((key, models, textures));
        }
        // The atmosphere and lighting, drawn once for the background and the body (no
        // atmosphere off the Earth).
        let skey = (map.palette().0, render::atmosphere_of(map));
        if self.sprites.as_ref().is_none_or(|s| s.key != skey)
            && let Some((under, over)) = render::globe_sprites(skey.0, skey.1, SPRITE_R)
        {
            let tex = |name: &str, pm: &render::Pixmap| {
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                ctx.load_texture(name, img, TextureOptions::LINEAR)
            };
            self.sprites = Some(Sprites { key: skey, under: tex("globe_under", &under), over: tex("globe_over", &over) });
        }
        true
    }

    /// How high the drawn ground stands at a longitude/latitude, in Earth radii.
    pub fn height(&self, c: Coord) -> f64 {
        let Some((d, relief)) = self.drape.as_ref().and_then(|d| Some((d, d.relief.as_ref()?))) else { return 0.0 };
        let m = rustgis_engine::geom::lonlat_to_merc(c);
        let n = RELIEF as f64;
        for ((_, b, _), r) in d.patches.iter().zip(relief) {
            let (x, y) = ((m.x - b.min_x) / b.width() * n, (b.max_y - m.y) / b.height() * n);
            if (0.0..=n).contains(&x) && (0.0..=n).contains(&y) {
                return r.up.get(y.round() as usize * (RELIEF + 1) + x.round() as usize).copied().unwrap_or(0.0);
            }
        }
        0.0
    }

    /// Paints the space around the globe in `rect`: the live night sky, through the globe's
    /// camera at this moment (`nightsky`).
    pub fn paint_space(&mut self, _ctx: &egui::Context, painter: &Painter, rect: Rect, map: &Map, _ppp: f32) {
        crate::nightsky::paint(painter, rect, map);
    }

    /// Paints the globe in `rect`: space, the atmosphere and ocean, the draped map and the
    /// lighting.
    pub fn paint(&mut self, ctx: &egui::Context, painter: &Painter, rect: Rect, map: &Map, ppp: f32) {
        let (w, h) = (rect.width() as f64, rect.height() as f64);
        let g = Globe::new(&map.camera, w, h);
        self.paint_space(ctx, painter, rect, map, ppp);
        let (cx, cy) = g.center();
        let centre = pos2(rect.min.x + cx as f32, rect.min.y + cy as f32);
        let disc = g.disc_radius() as f32;
        let sprites = self.sprites.as_ref().filter(|_| g.disc_radius() < 3.0 * w.hypot(h));
        // Stretched up and down to a tilted globe's ellipse.
        let sprite_rect = Rect::from_center_size(centre, vec2(2.0 * disc, 2.0 * g.disc_height() as f32) * GLOBE_GLOW);
        let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        match sprites {
            Some(s) => {
                painter.image(s.under.id(), sprite_rect, full, Color32::WHITE);
            }
            None => {
                painter.rect_filled(rect, 0.0, c32(map.palette().0));
            }
        }
        for mesh in self.meshes(rect, &g) {
            painter.add(Shape::mesh(mesh));
        }
        for mesh in self.model_meshes(rect, &g, map) {
            painter.add(Shape::mesh(mesh));
        }
        if let Some(s) = sprites {
            painter.image(s.over.id(), sprite_rect, full, Color32::WHITE);
        }
    }

    /// The 3D models standing on the globe `g` in `rect`, far ones first, as meshes: their
    /// pictures painted on them, the rest in their colours.
    fn model_meshes(&self, rect: Rect, g: &Globe, map: &Map) -> Vec<Mesh> {
        let Some((_, models, textures)) = self.models.as_ref().filter(|(_, m, _)| !m.is_empty()) else { return Vec::new() };
        let radius = rustgis_engine::geom::MERCATOR_R * map.body().ratio();
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        let tris = render::globe_triangles(g, radius, models, size, MOVING_TRIANGLES);
        let mut out = Vec::new();
        let mut mesh = Mesh::default();
        let c32 = |c: Rgba| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), c.a());
        for t in tris {
            let painted = t.painted.and_then(|(mi, uv, tint)| Some((textures.get(mi).copied().flatten()?, uv, tint)));
            let tex = painted.map_or(egui::TextureId::default(), |p| p.0);
            // A mesh is one texture: a new one where the texture changes, or it is full.
            if mesh.texture_id != tex || mesh.vertices.len() + 3 > MESH_VERTICES {
                if !mesh.indices.is_empty() {
                    out.push(std::mem::take(&mut mesh));
                }
                mesh = Mesh::with_texture(tex);
            }
            let base = mesh.vertices.len() as u32;
            for (k, (x, y)) in t.pts.into_iter().enumerate() {
                let (uv, colour) = match painted {
                    Some((_, uv, tint)) => (pos2(uv[k][0], uv[k][1]), c32(tint)),
                    None => (egui::epaint::WHITE_UV, c32(t.colour)),
                };
                mesh.vertices.push(Vertex { pos: pos2(rect.min.x + x, rect.min.y + y), uv, color: colour });
            }
            mesh.indices.extend([base, base + 1, base + 2]);
        }
        if !mesh.indices.is_empty() {
            out.push(mesh);
        }
        out
    }

    /// The drape's meshes for the globe `g` in `rect`. A picture wholly behind the horizon has
    /// no triangles and is left out: the GPU can't draw an empty mesh (egui-wgpu panics on an
    /// empty buffer).
    fn meshes(&self, rect: Rect, g: &Globe) -> Vec<Mesh> {
        let Some(d) = &self.drape else { return Vec::new() };
        d.patches
            .iter()
            .enumerate()
            .filter_map(|(k, (_, merc, tex))| {
                let relief = d.relief.as_ref().and_then(|r| r.get(k));
                let m = g.drape_mesh_over(merc, relief.map(|r| (RELIEF, RELIEF, r.up.as_slice())));
                // (A pole's row, before the grid's, is lit as the first.)
                let extra =
                    if relief.is_some() && m.pos.len() > (RELIEF + 1) * (RELIEF + 1) && m.uv.get(RELIEF + 1).is_some_and(|uv| uv[1] == 0.0)
                    {
                        RELIEF + 1
                    } else {
                        0
                    };
                let light = |i: usize| match relief {
                    Some(r) => Color32::from_gray(r.light.get(i.saturating_sub(extra)).copied().unwrap_or(255)),
                    None => Color32::WHITE,
                };
                if m.indices.is_empty() || !m.pos.iter().flatten().all(|v| v.is_finite()) {
                    return None;
                }
                let mut mesh = Mesh::with_texture(tex.id());
                mesh.vertices = m
                    .pos
                    .iter()
                    .zip(&m.uv)
                    .enumerate()
                    .map(|(i, (p, uv))| Vertex { pos: pos2(rect.min.x + p[0], rect.min.y + p[1]), uv: pos2(uv[0], uv[1]), color: light(i) })
                    .collect();
                mesh.indices = m.indices;
                Some(mesh)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use rustgis_engine::geom::lonlat_to_merc;
    use rustgis_engine::map::{Camera, Projection};

    use super::*;

    fn globe(lon: f64, res: f64) -> Map {
        let mut m = Map::new("m");
        m.projection = Projection::Globe;
        m.camera = Camera { center: lonlat_to_merc(Coord::new(lon, 0.0)), res, bearing: 0.0, pitch: 0.0, isometric: false };
        m
    }

    #[test]
    fn a_picture_behind_the_horizon_gives_no_empty_mesh() {
        // Zoomed out, facing 70°E: the drape's margin runs past the antimeridian, so its second
        // picture (180°–170°W) is all on the far side. Its empty mesh crashed egui-wgpu.
        let ctx = egui::Context::default();
        let mut m = globe(70.0, 20_000.0);
        let key = DrapeKey { rev: 0, sources: 0 };
        let mut d = GlobeDrape::default();
        assert!(d.prepare(&ctx, &mut m, key, 0, 800.0, 600.0, 1.0, 0.0));
        assert_eq!(d.drape.as_ref().map(|d| d.patches.len()), Some(2));
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let meshes = d.meshes(rect, &Globe::new(&m.camera, 800.0, 600.0));
        assert_eq!(meshes.len(), 1);
        assert!(meshes.iter().all(|mesh| !mesh.indices.is_empty() && mesh.is_valid()));
    }

    #[test]
    fn the_ground_stands_up_where_the_look_asks_for_it() {
        use rustgis_engine::data::raster::{ColorHint, Crs, GeoTransform, Raster};
        use rustgis_engine::map::view::{EarthLook, Terrain, TerrainSource};
        let ctx = egui::Context::default();
        // A 4000 m hill around (10°, 0°).
        let n = 32usize;
        let heights: Vec<f32> = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 / n as f32 - 0.5, (i / n) as f32 / n as f32 - 0.5);
                4000.0 * (-(x * x + y * y) * 20.0).exp()
            })
            .collect();
        let gt = GeoTransform { origin_x: 9.0, origin_y: 1.0, pixel_width: 2.0 / n as f64, pixel_height: -2.0 / n as f64 };
        let dem = Raster::new("dem", n as u32, n as u32, vec![heights], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap();
        let mut m = globe(10.0, 300.0);
        m.camera.pitch = 60.0;
        m.add_raster("dem", rustgis_engine::map::RasterLayer::from_path(dem, "dem.tif"));
        m.view.terrain = Some(Terrain { source: TerrainSource::Layer("dem".into()), exaggeration: 5.0, block: None, water: None });
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut d = GlobeDrape::default();
        let top = |d: &GlobeDrape, m: &Map| {
            let meshes = d.meshes(rect, &Globe::new(&m.camera, 800.0, 600.0));
            assert!(!meshes.is_empty() && meshes.iter().all(Mesh::is_valid));
            meshes[0].vertices.iter().filter(|v| v.color != Color32::WHITE).count()
        };
        // Terrain alone (Orbit's) leaves the globe smooth.
        assert!(d.prepare(&ctx, &mut m, DrapeKey { rev: 0, sources: 0 }, 0, 800.0, 600.0, 1.0, 0.0));
        assert_eq!((d.height(Coord::new(10.0, 0.0)), top(&d, &m)), (0.0, 0));
        m.view.earth = Some(EarthLook { relief: true, ..EarthLook::default() });
        assert!(d.prepare(&ctx, &mut m, DrapeKey { rev: 0, sources: 0 }, 0, 800.0, 600.0, 1.0, 0.0));
        let high = d.height(Coord::new(10.0, 0.0)) * rustgis_engine::geom::MERCATOR_R;
        assert!((17_000.0..=20_000.0).contains(&high), "{high}");
        assert!(top(&d, &m) > 1000, "its slopes are shaded");
    }

    #[test]
    fn zooming_out_draws_a_wider_drape_and_keeps_it() {
        let ctx = egui::Context::default();
        let mut m = globe(10.0, 500.0);
        let key = DrapeKey { rev: 0, sources: 0 };
        let mut d = GlobeDrape::default();
        assert!(d.prepare(&ctx, &mut m, key, 0, 800.0, 600.0, 1.0, 0.0));
        // Out past the margin: drawn again, coarser and wider ...
        m.camera.res = 900.0;
        assert!(d.prepare(&ctx, &mut m, key, 0, 800.0, 600.0, 1.0, 0.1));
        assert_eq!(d.drape.as_ref().map(|d| d.res), Some(1800.0));
        // ... so a further step out is still covered, and nothing is drawn.
        m.camera.res = 1_300.0;
        let built = d.drape.as_ref().map(|d| d.built);
        assert!(d.prepare(&ctx, &mut m, key, 0, 800.0, 600.0, 1.0, 0.2));
        assert_eq!(d.drape.as_ref().map(|d| d.built), built);
        // The sprites are drawn once and kept while zooming.
        assert!(d.sprites.is_some());
    }

    #[test]
    fn a_drape_keeps_the_camera_scale() {
        // Zoomed out over the whole globe, and zooming out further: the drape is coarse, but
        // drawn at the camera's scale, or its point symbols would grow on the moving globe.
        let m = globe(15.0, 10_000.0);
        let (w, h) = (1100.0, 800.0);
        let g = Globe::new(&m.camera, w, h);
        for (detail, margin) in [(10_000.0, MARGIN), (10_000.0 * ZOOM_OUT_COARSER, ZOOM_OUT_MARGIN)] {
            let boxes = g.drape_extents(w, h, margin);
            let view = drape_view(&m, w, h, 1.0, detail, &boxes);
            assert_eq!(view.camera, m.camera);
            assert!(view.pixels_per_point < 1.0, "a whole-globe drape is coarser than the screen");
            let pixels: f64 = boxes.iter().map(extent_to_merc).map(|b| b.width() * b.height()).sum::<f64>()
                * (view.pixels_per_point / m.camera.res).powi(2);
            assert!(pixels <= 2_097_152.0 * 1.001, "{pixels} pixels");
        }
    }

    #[test]
    fn navigating_a_planet_reuses_the_drape() {
        for lat in [0.0, 25.0, 70.0] {
            let ctx = egui::Context::default();
            let mut m = globe(15.0, 20_000.0);
            m.body = "moon".into();
            m.camera.center = lonlat_to_merc(Coord::new(15.0, lat));
            let key = DrapeKey { rev: 0, sources: 0 };
            let mut d = GlobeDrape::default();
            assert!(d.prepare(&ctx, &mut m, key, 0, 1100.0, 800.0, 2.0, 0.0));
            let mut rebuilt = 0;
            for i in 1..=60 {
                m.camera.center = lonlat_to_merc(Coord::new(15.0 + i as f64 * 0.1, lat));
                m.camera.res = 20_000.0 * (1.0 - i as f64 * 0.001);
                let built = d.drape.as_ref().map(|d| d.built);
                assert!(d.prepare(&ctx, &mut m, key, 0, 1100.0, 800.0, 2.0, i as f64 / 60.0));
                let pixels: usize =
                    d.drape.as_ref().into_iter().flat_map(|d| &d.patches).map(|p| p.2.size().iter().product::<usize>()).sum();
                assert!(pixels <= 2_097_152, "navigation textures grew to {pixels} pixels");
                rebuilt += usize::from(d.drape.as_ref().map(|d| d.built) != built);
                let g = Globe::new(&m.camera, 1100.0, 800.0);
                let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 800.0));
                assert!(!d.meshes(rect, &g).is_empty());
            }
            assert!(rebuilt <= 2, "a small pan/zoom rebuilt the drape {rebuilt} times at {lat}°");
        }
    }
}

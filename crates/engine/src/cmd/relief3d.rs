//! 3D Relief (`map.relief3d`): a land cover map (or any raster or map) draped over a DEM as a
//! lit block cut to an area, like a printed 3D land cover poster, in one step: the DEM lit as
//! grey shaded relief and multiplied over the layer below it, the terrain raised from the DEM and
//! exaggerated to suit the area, its walls drawn, and the view tilted onto it.

use serde_json::{Value, json};

use super::{f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// How tall the relief stands against the area's width once exaggerated, when no exaggeration is
/// given: about the share the sample 3D land cover posters show.
const RELIEF_SHARE: f64 = 0.04;

pub fn commands() -> Vec<C> {
    vec![C::new("map.relief3d", "3D Relief", "View › Scene", relief3d).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r##"{"dem"?: a DEM raster layer (heights in metres; default: the raster layer named like a DEM, SRTM, elevation or height), "layer"?: the raster layer to drape (default: the selected raster layer when it isn't the DEM, else the topmost other shown raster), "area"?: a polygon layer the block is cut to (default: the DEM's whole extent, a box), "exaggeration"?: 1..20 (default: the relief made about 4% of the area's width), "walls"?: "#RRGGBB" (default #8B6B4A, soil brown), "shade"?: 0..1 (how dark the slopes turned from the sun are, default 0.45), "pitch"?: 20..80 degrees (default 55), "bearing"?: degrees (default -15), "hideArea"?: bool (hide the area's own polygon layer, default true)}"##,
    )]
}

fn is_dem_name(n: &str) -> bool {
    let n = n.to_lowercase();
    ["dem", "srtm", "elev", "height", "dtm", "dsm", "alos", "copernicus glo", "relief", "terrain"].iter().any(|k| n.contains(k))
}

fn raster_layer(s: &Session, name: &str) -> Result<u32, String> {
    let l = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    if l.raster.is_none() {
        return Err(format!("'{name}' isn't a raster layer"));
    }
    Ok(l.id)
}

/// The DEM's height range (2nd to 98th percentile, metres) over `e` (longitude/latitude),
/// sampled on a 96 × 96 grid; `None` when nothing of it lies there.
fn relief_range(r: &rustgis_data::raster::Raster, e: &rustgis_geom::Extent) -> Option<f64> {
    const N: usize = 96;
    let mut v = Vec::with_capacity(N * N);
    for j in 0..N {
        for i in 0..N {
            let lon = e.min_x + (i as f64 + 0.5) / N as f64 * (e.max_x - e.min_x);
            let lat = e.min_y + (j as f64 + 0.5) / N as f64 * (e.max_y - e.min_y);
            let m = rustgis_geom::lonlat_to_merc(rustgis_geom::Coord { x: lon, y: lat });
            let Some(n) = r.transformer().from_merc(m) else { continue };
            let (px, py) = r.transform.to_pixel(n);
            if px < 0.0 || py < 0.0 || px >= f64::from(r.width) || py >= f64::from(r.height) {
                continue;
            }
            if let Some(h) =
                r.value(0, px as i64, py as i64).map(f64::from).filter(|h| h.is_finite() && Some(*h) != r.nodata && *h > -500.0)
            {
                v.push(h);
            }
        }
    }
    if v.len() < 16 {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    Some(at(0.98) - at(0.02))
}

/// The exaggeration that makes relief `range` metres tall about [`RELIEF_SHARE`] of an area
/// `width` metres wide, to the half, from 1 to 20.
pub(crate) fn auto_exaggeration(width: f64, range: f64) -> f64 {
    if !(width > 0.0 && range.is_finite()) {
        return 2.0;
    }
    ((RELIEF_SHARE * width / range.max(1.0)) * 2.0).round() / 2.0
}

fn relief3d(s: &mut Session, p: &Value) -> CmdResult {
    let names: Vec<(u32, String, bool, bool)> =
        s.map().layers.iter().map(|l| (l.id, l.name.clone(), l.raster.is_some(), l.visible)).collect();
    let dem = match ps(p, "dem") {
        Some(n) => raster_layer(s, n)?,
        None => names
            .iter()
            .find(|(_, n, r, _)| *r && is_dem_name(n))
            .map(|(id, ..)| *id)
            .ok_or("give dem: a raster layer of heights in metres (no layer is named like a DEM)")?,
    };
    let drape = match ps(p, "layer") {
        Some(n) => {
            let id = raster_layer(s, n)?;
            if id == dem {
                return Err("the layer to drape is the DEM itself: give another layer".into());
            }
            Some(id)
        }
        None => s
            .active_layer
            .filter(|a| *a != dem && names.iter().any(|(id, _, r, _)| id == a && *r))
            .or_else(|| names.iter().find(|(id, _, r, v)| *id != dem && *r && *v).map(|(id, ..)| *id)),
    };
    let area = match ps(p, "area") {
        Some(n) => {
            let l = s.map().layer_by_name(n).ok_or_else(|| format!("no layer '{n}'"))?;
            if l.raster.is_some() {
                return Err(format!("'{n}' is a raster: the area is a polygon layer"));
            }
            Some((l.id, l.name.clone(), l.extent()))
        }
        None => None,
    };
    let dem_layer = s.map().layer(dem).ok_or("no DEM")?;
    let dem_name = dem_layer.name.clone();
    let data = dem_layer
        .raster
        .as_ref()
        .and_then(|r| r.data.clone())
        .ok_or_else(|| format!("'{dem_name}' isn't read yet: try again in a moment"))?;
    let ext = area.as_ref().map_or_else(|| data.extent(), |a| a.2);
    if ext.is_empty() {
        return Err("the area has no extent".into());
    }

    let exaggeration = match f(p, "exaggeration") {
        Some(e) if (1.0..=20.0).contains(&e) => e,
        Some(_) => return Err("exaggeration is from 1 to 20".into()),
        None => {
            let lat = ((ext.min_y + ext.max_y) / 2.0).to_radians().cos();
            let width = (ext.max_x - ext.min_x).max(ext.max_y - ext.min_y) * 111_320.0 * lat.max(0.1);
            relief_range(&data, &ext).map_or(3.0, |r| auto_exaggeration(width, r).clamp(1.0, 20.0))
        }
    };
    let shade = f(p, "shade").unwrap_or(0.45).clamp(0.0, 1.0);
    let walls = ps(p, "walls").unwrap_or("#8B6B4A");
    let pitch = f(p, "pitch").unwrap_or(55.0).clamp(20.0, 80.0);
    let bearing = f(p, "bearing").unwrap_or(-15.0);

    // The DEM lit grey and multiplied over what's below it: the slopes darken the land cover's
    // own colours, as a printed relief map's do.
    s.run(
        "raster.symbology",
        &json!({"layer": dem_name, "type": "shadedRelief", "grey": true, "zFactor": (exaggeration / 2.0).clamp(1.0, 5.0),
                "shadow": shade, "sky": 0.5, "ambient": 1.0 - shade}),
    )?;
    s.run("layer.blend", &json!({"layer": dem_name, "mode": "multiply"}))?;
    s.run("layer.visibility", &json!({"layer": dem_name, "visible": true}))?;
    if let Some(d) = drape {
        // Just above the draped layer, so nothing between them is lit and nothing above is.
        let m = s.map();
        if let (Some(i), Some(j)) = (m.layer_index(dem), m.layer_index(d))
            && m.group_of(dem).map(|g| g.id) == m.group_of(d).map(|g| g.id)
        {
            let to = if i < j { j - 1 } else { j };
            s.run("layer.move", &json!({"layer": dem_name, "to": to}))?;
        }
        let dn = s.map().layer(d).map(|l| l.name.clone()).unwrap_or_default();
        s.run("layer.visibility", &json!({"layer": dn, "visible": true}))?;
    }
    let block = match &area {
        Some((_, n, _)) => json!({"shape": {"layer": n}, "walls": walls}),
        None => json!({"walls": walls}),
    };
    s.run("map.terrain", &json!({"layer": dem_name, "exaggeration": exaggeration, "block": block}))?;
    let hide = p.get("hideArea").and_then(Value::as_bool).unwrap_or(true);
    if let (Some((_, n, _)), true) = (&area, hide) {
        s.run("layer.visibility", &json!({"layer": n, "visible": false}))?;
    }
    // Framed on the area, then tilted and turned a little: the camera keeps its centre.
    s.zoom_to(&ext);
    s.run("map.setPitch", &json!({"pitch": pitch}))?;
    s.run("map.setBearing", &json!({"bearing": bearing}))?;
    Ok(json!({"dem": dem_name, "exaggeration": exaggeration, "area": area.map(|a| a.1)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exaggeration_makes_the_relief_a_share_of_the_width() {
        // A 40 km district with 300 m of relief: about 5×; flat ground stays within 20.
        assert!((auto_exaggeration(40_000.0, 300.0) - 5.5).abs() < 0.01);
        assert!((auto_exaggeration(10_000.0, 2.0).clamp(1.0, 20.0) - 20.0).abs() < 0.01);
        assert!((auto_exaggeration(0.0, 100.0) - 2.0).abs() < 0.01);
        assert!(is_dem_name("Cambodia_SRTM_DEM_30m") && !is_dem_name("LULC 2023"));
    }
}

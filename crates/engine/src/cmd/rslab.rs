//! The remote sensing lab's raster commands (LEE RS Lab in KHGIS, see `rustgis_analysis::rslab`):
//! spatial filters, principal components, GLCM texture, the sieve, from → to change matrices,
//! class areas, accuracy assessment and sample points for it, and class names.

use rustgis_analysis::rasterops::{self, NODATA};
use rustgis_analysis::rslab;
use rustgis_data::raster::Raster;
use rustgis_data::{Geometry, GeometryType};
use serde_json::{Value, json};

use super::imagery::{bands_param, class_layer, name, raster, raster_name, raster_named};
use super::{ps, uint};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.filter", "Spatial Filter", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.filter"))
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "filter": "mean"|"median"|"gaussian"|"sharpen"|"sobel"|"laplacian"|"emboss"|"majority"|"min"|"max", "size"?: 3..15 (odd; default 3), "bands"?: [1-based] (default all), "name"?: output, "ran"?: (internal)}"#),
        C::new("raster.pca", "Principal Components", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.pca"))
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "bands"?: [1-based] (default all), "components"?: n (default 3), "name"?: output, "ran"?: (internal)} → the components as bands, with each one's eigenvalue, share of the variance and loadings"#),
        C::new("raster.texture", "GLCM Texture", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.texture"))
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "band"?: 1-based (default 1), "window"?: 3..11 (odd; default 5), "measures"?: ["contrast"|"dissimilarity"|"homogeneity"|"entropy"|"asm"|"mean"|"variance"] (default contrast, homogeneity, entropy), "name"?: output, "ran"?: (internal)}"#),
        C::new("raster.temporal", "Temporal Metrics", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.temporal"))
            .inputs(temporal_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layers": [rasters, a date each, 2 to 60] (the others put on the first's grid, nearest), "bands"?: [1-based] (default all of the first's; every date needs them), "metrics"?: ["median"|"mean"|"min"|"max"|"std"|"p0".."p100" (a percentile, such as "p20")] (each band's, across the dates; default ["median"]; [] for none), "indices"?: [{"name": text, "expression": band math over each date's own bands, such as "(b4 - b3) / (b4 + b3)", "metrics"?: [as metrics] (this index's own)}] (worked out at every date), "indexMetrics"?: [as metrics] (the indices' without their own; default ["median"]), "minDates"?: n (a pixel with fewer dates with a value has none; default 1), "name"?: output, "ran"?: (internal)} → one raster: a band for each metric of each band, metric by metric ("Blue_p20", "Green_p20"… then "Blue_p80"…), then each index's ("NDVI_mean"), and how many dates"#),
        C::new("raster.timeSeries", "Time-Series Applications", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.timeSeries"))
            .inputs(timeseries_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layers": [rasters, a date each, in date order] (the others put on the first's grid, nearest; with objects, on theirs), "method": "spri" (paddy rice by the SAR-based Paddy Rice Index, Xu et al. 2023: Sentinel-1 VH in dB, short rain dips filtered out, SPRI = f(D) f(W) f(V) against the local vegetation and water levels; 0 other, 1 rice where SPRI ≥ threshold, 2 water all along; SPRI; start of season; seasons; VH's low and range) | "rice" (a simpler rule: VH under the threshold then rising by rise dB) | "flood" (radar in dB, the first layer a dry reference: 0 dry, 1 flooded, 2 permanent water; how many dates flooded) | "vci" (vegetation condition 0–100 of the last date against all: the same season of several years) | "tci" (temperature condition, hotter worse) | "phenology" (a vegetation index: start, peak and end of season as days of the year, peak value, length, integral) | "water" (how often water: an index over the threshold, or radar dB under it when the threshold is under -1; 1 seasonal, 2 permanent) | "breaks" (each pixel's largest lasting fall from one date to the next, as forest loss: 1 loss, its year, the drop) | "onset" (the first date from which the value stays over the threshold, as land built up: 1 from the start, 2 new, its year) | "zscore" (the first layer's standard score and classes 1 much lower … 5 much higher: hot spots), "dates"?: [YYYY-MM-DD, one a layer] (rice, phenology; breaks and onset take the year from them), "band"?: 1-based (default 1; rice 2, VH), "expression"?: band math over each date's bands instead of a band (vci: "(b4 - b3) / (b4 + b3)"), "objects"?: raster of field (segment) numbers (spri: each field's mean series classified, no speckle), "optical"?: raster, band 1 NDVImax and band 2 NDWImax over the year (spri: the V line from vegetation, NDVImax over 0.4, and the W line from flooded fields, also NDWImax over 0.3; without, from the radar), "cropland"?: an ESA WorldCover raster (spri: only grassland 30, cropland 40 and herbaceous wetland 90 looked at, as paddies are mapped; permanent water 80 is water; trees, buildings and the rest left out), "hilly"?: true (spri: hilly ground, the V line at the 25th percentile and the W line at the 75th; default flat, 10th and 10th), "v"?, "w"?: dB (spri: the V and W lines set by hand), "threshold"?: (spri: rice from this SPRI, default 0.6; rice: flooded under it, dB, default -19; flood: water under it, dB, default -16; phenology: the share of the amplitude that starts and ends the season, default 0.2; water and onset: default 0; breaks: the least fall, default 0.2), "rise"?: dB (rice: the rise after flooding, default 5; flood: the drop from the reference, default 3), "gap"?: days (rice: floodings closer are one season, default 60), "name"?: output, "ran"?: (internal)} → the result's bands, and the hectares found"#),
        C::new("raster.pansharpen", "Pan-sharpening", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.pansharpen"))
            .inputs(sharpen_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (the bands to sharpen), "pan"?: raster (the sharp band, such as Landsat's 15 m panchromatic; the bands are put on its grid, bilinear… nearest), "panBand"?: 1-based (the sharp band: pan's, or without pan one of layer's own, such as Sentinel-2's 10 m NIR for its 20 m SWIR bands; default 1), "bands"?: [1-based] (default all of layer's but panBand when it is layer's own), "method"?: "hpf" (high-pass filter addition, the default: keeps the colours) | "brovey" (each band × sharp / their mean), "ratio"?: the coarse cell over the sharp one, 2..8 (hpf's window; default 2), "weight"?: 0.05..1 (hpf; default 0.3), "name"?: output, "ran"?: (internal)} → the bands sharpened, on the sharp band's grid"#),
        C::new("raster.topoCorrect", "Topographic Correction", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.topoCorrect"))
            .inputs(topo_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (reflectance), "dem": elevation raster (put on layer's grid), "sunAzimuth": degrees clockwise from north, "sunElevation": degrees over the horizon (both from the scene's metadata), "method"?: "c" (C-correction, the default) | "cosine", "bands"?: [1-based] (default all), "name"?: output, "ran"?: (internal)} → the bands corrected for the sun's angle on each slope, and each band's c"#),
        C::new("raster.unmix", "Spectral Unmixing", "Analyze › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.unmix"))
            .inputs(unmix_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "bands"?: [1-based] (default all), "endmembers"?: n (2 to the number of bands; found in the image automatically, by ATGP; default 3), "training"?: polygon layer (instead: each class's mean spectrum under its polygons is an endmember), "classField"?: its class field, "name"?: output, "ran"?: (internal)} → a band per endmember with its fraction of each pixel (0 to 1, summing to 1), then the fit's error (RMSE), and the endmembers' spectra"#),
        C::new("raster.segment", "Segmentation", "Analyze › Image Classification", |s, p| super::workflows::made_or_ran(s, p, "raster.segment"))
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "bands"?: [1-based] (default all), "method"?: "slic" (default: even superpixels)|"felzenszwalb" (graph-based: segments follow the land, large over even ground)|"watershed" (marker-controlled: tree crowns, buildings)|"multiresolution" (region merging, as eCognition's), "size"?: pixels (slic: a segment's side, about; watershed: the markers' spacing; 3..500, default 10; felzenszwalb: the least segment is size²/4 pixels), "compactness"?: 0.01..100 (slic: higher, rounder segments; default 10), "scale"?: 1..10000 (felzenszwalb and multiresolution: higher, larger segments; default 100 and 30), "shape"?: 0..0.9 (multiresolution: the weight of shape against colour; default 0.1), "output"?: "mean" (default: each segment's mean in every band, an image to classify as objects)|"segments" (each pixel's segment number)|"features" (each band's mean and standard deviation, area in hectares, shape index and elongation of each segment: object features to classify), "name"?: output, "ran"?: (internal)} → the segments, and how many"#),
        C::new("raster.sieve", "Sieve (Minimum Mapping Unit)", "Analyze › Image Classification", |s, p| {
            super::workflows::made_or_ran(s, p, "raster.sieve")
        })
        .inputs(one_input)
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .params(r#"{"layer": class raster, "minPixels"?: n (regions smaller take their neighbours' class; default 8), "majority"?: 0|3|5|7 (a majority filter first; default 0), "name"?: output, "ran"?: (internal)}"#),
        C::new("raster.cva", "Change Vector Analysis", "Analyze › Change Detection", |s, p| super::workflows::made_or_ran(s, p, "raster.cva"))
            .inputs(cva_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"before": raster (date 1), "after": raster (date 2, put on before's grid, its bands in the same order), "bands"?: [1-based] (default all both have), "threshold"?: standard deviations over the mean magnitude that count as change (default 1), "name"?: output, "ran"?: (internal)} → bands: the change magnitude, its direction in degrees (bands 1 and 2) and the change map (0 no change, else the sector: 1 + which bands rose, band 1 adding 1, band 2 adding 2, …)"#),
        C::new("raster.crossTab", "From–To Change", "Analyze › Change Detection", |s, p| super::workflows::made_or_ran(s, p, "raster.crossTab"))
            .inputs(cross_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"from": class raster (date 1), "to": class raster (date 2, put on from's grid), "name"?: output, "ran"?: (internal)} → the change map (from × 1000 + to where they differ, 0 where they don't) and the from → to matrix in hectares"#),
        C::new("raster.classAreas", "Class Areas", "Analyze › Image Classification", class_areas)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .view()
            .params(r#"{"layer": class raster, "band"?: 1-based} → each class's pixels and hectares"#),
        C::new("raster.accuracy", "Accuracy Assessment", "Analyze › Image Classification", accuracy)
            .inputs(accuracy_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .view()
            .params(r#"{"layer": class raster, "reference": point or polygon layer, "classField": its field of the true class (a class name or value)} → error matrix, overall accuracy, kappa, user's and producer's accuracy, and area-adjusted estimates with 95% confidence intervals (Olofsson et al. 2014), also as sentences ("say") and tables ("tables") for a paper"#),
        C::new("raster.samplePoints", "Create Accuracy Points", "Analyze › Image Classification", sample_points)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": class raster, "design"?: "fixed" (perClass in each class, the default) | "proportional" (Cochran's total shared out by class area, each class at least minPerClass) | "equal" (Cochran's total shared out equally), "perClass"?: n (default 30), "expectedAccuracy"?: p (default 0.85), "margin"?: e (± the accuracy, default 0.05), "minPerClass"?: n (default 20), "name"?: output layer} → a stratified random point layer: map_class (the map's), ref_class (empty, to fill in)"#),
        // Runs here, not in the background: it stops at maxPixels (at most 500,000).
        C::new("raster.magicWand", "Magic Wand", "Analyze › Image Classification", magic_wand)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "lon", "lat": the seed, "tolerance"?: n (how far in standard deviations a pixel's values may be from the seed's; default 1.5), "maxPixels"?: n (default 20000, at most 500000), "bands"?: [1-based] (default all), "addTo"?: polygon layer (the region added to it as a feature), "class"?: text (its classField), "classField"?: field (default "name")} → the region's polygon (GeoJSON) and pixels"#),
        // Runs here: one pass over the raster and its edges; refused past 25 million pixels.
        C::new("raster.toPolygons", "Class Map to Polygons", "Analyze › Image Classification", to_polygons)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .inputs(polygons_inputs)
            .params(r#"{"layer": class raster, "minPixels"?: n (smaller regions left out; default 1), "segments"?: true (a raster of segment numbers, as raster.segment makes: any number of values, each region a polygon), "image"?: raster on its grid (each polygon given its mean of every band, as fields), "name"?: output layer} → a polygon layer: value, class, hectares (segments: also perimeter_m and compactness, 4πA/P², and the image's band means)"#),
        // Runs here: thinning passes and one to follow the lines, each looking at Cancel; refused
        // past 25 million pixels.
        C::new("raster.toLines", "Raster to Lines (Centerline)", "Analyze › Raster", to_lines)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "band"?: 1-based (default 1), "threshold"?: number (cells at or above it are line work; left out: every cell that isn't 0 or no data), "below"?: true (the cells at or below the threshold instead: dark lines on a light scan), "minLength"?: cells (shorter lines left out; default 3), "simplify"?: cells (how far a line may leave the cells it follows to drop a vertex; default 0.8, 0: a vertex every cell), "name"?: output layer} → a line layer along the middle of the raster's line work (roads, rivers, boundaries or contour lines of a scanned map): length_m, cells"#),
        // Runs here: one pass, looking at Cancel; refused past 25 million pixels, and a million
        // points at most (says so).
        C::new("raster.toPoints", "Raster to Points", "Analyze › Raster", to_points)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "every"?: n (one cell in n along each side; default 1), "skipZero"?: true (cells of 0 left out), "name"?: output layer} → a point layer at the cells' centres: value (and band_2, band_3… of a multiband raster); no-data cells left out"#),
        C::new("raster.classNames", "Class Names", "Analyze › Image Classification", class_names)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r##"{"layer": class raster, "names": {"value": "name", …}, "colors"?: {"value": "#rrggbb", …} (each class drawn in its colour), "colorsByName"?: {"class name": "#rrggbb", …} (the same, for the classes of those names)}"##),
        // Runs here: one pass over the class map, and the image's pixels a sample at most.
        C::new("raster.clusterStats", "Cluster Statistics", "Analyze › Image Classification", cluster_stats)
            .inputs(image_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": class raster, "image": raster on its grid (the one classified), "bands"?: [1-based] (default all), "examples"?: n (default 10)} → each class's pixels, hectares, percent, mean of each band (its spectrum) and example pixels [lon, lat], and the bands' names"#),
        // Runs here: the pixels under the training polygons, 5,000 a class at most.
        C::new("raster.signatures", "Training Signatures", "Analyze › Image Classification", signatures)
            .inputs(training_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster, "training": polygon layer, "classField": field, "bands"?: [1-based] (default all)} → each training class's pixels, mean and standard deviation in each band (its spectral signature), and the bands' names"#),
        // Runs here: one pass over the class map.
        C::new("raster.recode", "Recode Classes", "Analyze › Image Classification", recode)
            .inputs(one_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r##"{"layer": class raster, "map": {"value": new value, …} (values not given become no data), "names"?: {"new value": "name"}, "colors"?: {"new value": "#rrggbb"}, "name"?: output} → a class map (clusters merged into classes, say)"##),
        // Runs here: k-means over one class's pixels (its centres from a sample of them).
        C::new("raster.splitCluster", "Split Cluster", "Analyze › Image Classification", split_cluster)
            .inputs(image_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": class raster, "image": raster on its grid, "value": the class split, "classes"?: 2–6 (default 3), "bands"?: [1-based] (default all), "name"?: output} → the class map with that class's pixels in new classes numbered after its largest"#),
    ]
}

fn one_input(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [raster_name(p)?])
}

fn training_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [raster_name(p)?, super::imagery::training_name(p)?])
}

fn signatures(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands = all_bands(p, &r)?;
    let polygons = training_polygons(s, p)?;
    let samples = rslab::samples_from_polygons(&r, &bands, &polygons, 5_000)?;
    if samples.is_empty() {
        return Err("no pixel of the image is under the training polygons".into());
    }
    let classes: Vec<Value> = samples
        .iter()
        .map(|(name, px)| {
            let n = px.len().max(1) as f64;
            let mean: Vec<f64> = (0..bands.len()).map(|b| px.iter().filter_map(|p| p.get(b)).sum::<f64>() / n).collect();
            let sd: Vec<f64> = (0..bands.len())
                .map(|b| (px.iter().filter_map(|p| p.get(b)).map(|v| (v - mean[b]).powi(2)).sum::<f64>() / n).sqrt())
                .collect();
            let r5 = |v: &Vec<f64>| v.iter().map(|x| (x * 1e5).round() / 1e5).collect::<Vec<_>>();
            json!({"class": name, "pixels": px.len(), "means": r5(&mean), "std": r5(&sd)})
        })
        .collect();
    let names: Vec<String> = bands
        .iter()
        .map(|b| r.bands.get(*b).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("b{}", b + 1)))
        .collect();
    Ok(json!({"classes": classes, "bands": names}))
}

fn image_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [raster_name(p)?, ps(p, "image").ok_or("image is required")?])
}

fn cross_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [ps(p, "from").ok_or("from is required")?, ps(p, "to").ok_or("to is required")?])
}

fn sharpen_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), std::iter::once(raster_name(p)?).chain(ps(p, "pan")))
}

fn topo_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [raster_name(p)?, ps(p, "dem").ok_or("dem is required")?])
}

fn timeseries_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let mut names: Vec<&str> =
        p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    names.extend(ps(p, "objects"));
    names.extend(ps(p, "optical"));
    names.extend(ps(p, "cropland"));
    super::Inputs::named(input.map(), names)
}

fn temporal_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let names: Vec<&str> =
        p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    super::Inputs::named(input.map(), names)
}

fn cva_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [ps(p, "before").ok_or("before is required")?, ps(p, "after").ok_or("after is required")?])
}

fn unmix_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), std::iter::once(raster_name(p)?).chain(ps(p, "training")))
}

fn polygons_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), std::iter::once(raster_name(p)?).chain(ps(p, "image")))
}

fn accuracy_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [raster_name(p)?, ps(p, "reference").ok_or("reference is required")?])
}

/// All bands, or those asked for.
fn all_bands(p: &Value, r: &Raster) -> Result<Vec<usize>, String> {
    if p.get("bands").is_some_and(|v| !v.is_null()) { bands_param(p, r) } else { Ok((0..r.band_count()).collect()) }
}

fn one_band(p: &Value, r: &Raster) -> Result<usize, String> {
    match p.get("band") {
        None | Some(Value::Null) => Ok(0),
        Some(_) => uint(p, "band")
            .map(|b| b as usize)
            .filter(|b| *b >= 1 && *b <= r.band_count())
            .map(|b| b - 1)
            .ok_or_else(|| format!("{} has bands 1 to {}", r.name, r.band_count())),
    }
}

/// The name of a class value of band `b`: its class name when the raster has one, else the value.
pub(crate) fn class_label(r: &Raster, b: usize, v: f32) -> String {
    r.bands.get(b).and_then(|band| band.class_name(f64::from(v))).map(str::to_string).unwrap_or_else(|| format!("{v}"))
}

pub(crate) fn filter_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let kind = rslab::Filter::parse(ps(p, "filter").ok_or("filter is required")?)?;
    let size = match p.get("size") {
        None | Some(Value::Null) => 3,
        Some(_) => uint(p, "size").filter(|n| (3..=15).contains(n) && n % 2 == 1).ok_or("size is an odd number, 3 to 15")? as usize,
    };
    let bands = all_bands(p, &r)?;
    let out = name(p, format!("{}_{}", r.name, ps(p, "filter").unwrap_or("filter")))?;
    Ok(Box::new(move || {
        let mut made = Vec::with_capacity(bands.len());
        for b in &bands {
            made.push(rslab::filter(&r, *b, kind, size)?);
        }
        let mut res = rasterops::derive(&r, &out, made)?;
        for (band, b) in res.bands.iter_mut().zip(&bands) {
            if let Some(src) = r.bands.get(*b) {
                band.name.clone_from(&src.name);
                band.classes.clone_from(&src.classes);
            }
        }
        if kind == rslab::Filter::Majority {
            let layer = class_layer(res)?;
            return Ok(super::workflows::made_layer(out, layer, None, None));
        }
        super::workflows::made(res, None)
    }))
}

pub(crate) fn pca_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands = all_bands(p, &r)?;
    let k = match p.get("components") {
        None | Some(Value::Null) => 3.min(bands.len()),
        Some(_) => uint(p, "components")
            .filter(|n| *n >= 1 && (*n as usize) <= bands.len())
            .ok_or("components is 1 to the number of bands")? as usize,
    };
    let out = name(p, format!("{}_pca", r.name))?;
    Ok(Box::new(move || {
        let pc = rslab::pca(&r, &bands, k)?;
        let mut res = rasterops::derive(&r, &out, pc.components)?;
        for (i, band) in res.bands.iter_mut().enumerate() {
            band.name = format!("PC{}", i + 1);
        }
        let extra = json!({
            "eigenvalues": pc.eigenvalues,
            "explained": pc.explained,
            "loadings": pc.loadings,
            "inputBands": bands.iter().map(|b| r.bands.get(*b).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Band {}", b + 1))).collect::<Vec<_>>(),
        });
        super::workflows::made(res, Some(extra))
    }))
}

pub(crate) fn texture_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let b = one_band(p, &r)?;
    let window = match p.get("window") {
        None | Some(Value::Null) => 5,
        Some(_) => uint(p, "window").filter(|n| (3..=11).contains(n) && n % 2 == 1).ok_or("window is an odd number, 3 to 11")? as usize,
    };
    let measures: Vec<rslab::Texture> = match p.get("measures").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a.iter().map(|v| rslab::Texture::parse(v.as_str().unwrap_or(""))).collect::<Result<_, _>>()?,
        _ => vec![rslab::Texture::Contrast, rslab::Texture::Homogeneity, rslab::Texture::Entropy],
    };
    let source = r.bands.get(b).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("b{}", b + 1));
    let out = name(p, format!("{}_texture", r.name))?;
    Ok(Box::new(move || {
        let made = rslab::texture(&r, b, window, &measures)?;
        let mut res = rasterops::derive(&r, &out, made)?;
        for (band, m) in res.bands.iter_mut().zip(&measures) {
            band.name = format!("{source}_{}", m.name());
        }
        super::workflows::made(res, None)
    }))
}

/// `raster.segment`: SLIC superpixels ([`rslab::slic`]), the image as its segments' means (for
/// object-based classification: classified, each segment is one class) or their numbers.
pub(crate) fn segment_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands = all_bands(p, &r)?;
    let method = ps(p, "method").unwrap_or("slic").to_string();
    if !["slic", "felzenszwalb", "watershed", "multiresolution"].contains(&method.as_str()) {
        return Err(format!("unknown method '{method}': slic, felzenszwalb, watershed or multiresolution"));
    }
    let size = match p.get("size") {
        None | Some(Value::Null) => 10,
        Some(_) => uint(p, "size").filter(|n| (3..=500).contains(n)).ok_or("size is 3 to 500 pixels")? as usize,
    };
    let compactness = match p.get("compactness") {
        None | Some(Value::Null) => 10.0,
        Some(_) => super::f(p, "compactness").filter(|c| (0.01..=100.0).contains(c)).ok_or("compactness is 0.01 to 100")?,
    };
    let scale = match p.get("scale") {
        None | Some(Value::Null) => {
            if method == "multiresolution" {
                30.0
            } else {
                100.0
            }
        }
        Some(_) => super::f(p, "scale").filter(|c| (1.0..=10_000.0).contains(c)).ok_or("scale is 1 to 10000")?,
    };
    let shape = match p.get("shape") {
        None | Some(Value::Null) => 0.1,
        Some(_) => super::f(p, "shape").filter(|c| (0.0..=0.9).contains(c)).ok_or("shape is 0 to 0.9")?,
    };
    let output = ps(p, "output").unwrap_or("mean").to_string();
    let suffix = match output.as_str() {
        "mean" => "objects",
        "segments" => "segments",
        "features" => "object_features",
        o => return Err(format!("unknown output '{o}': mean, segments or features")),
    };
    let out = name(p, format!("{}_{suffix}", r.name))?;
    Ok(Box::new(move || {
        let seg = match method.as_str() {
            "felzenszwalb" => rustgis_analysis::rsobjects::felzenszwalb(&r, &bands, scale, (size * size / 4).max(1))?,
            "watershed" => rustgis_analysis::rsobjects::watershed(&r, &bands, size)?,
            "multiresolution" => rustgis_analysis::rsobjects::multiresolution(&r, &bands, scale, shape)?,
            _ => rslab::slic(&r, &bands, size, compactness)?,
        };
        let extra =
            json!({"segments": seg.count, "method": method, "size": size, "compactness": compactness, "scale": scale, "shape": shape});
        match output.as_str() {
            "segments" => {
                let res = rasterops::derive(&r, &out, vec![seg.labels])?;
                super::workflows::made(res, Some(extra))
            }
            "features" => {
                let features = rustgis_analysis::rsobjects::object_features(&r, &bands, &seg)?;
                let (names, data): (Vec<String>, Vec<Vec<f32>>) = features.into_iter().unzip();
                let mut res = rasterops::derive(&r, &out, data)?;
                for (band, n) in res.bands.iter_mut().zip(names) {
                    band.name = n;
                }
                super::workflows::made(res, Some(extra))
            }
            _ => {
                let mut res = rasterops::derive(&r, &out, seg.means)?;
                // The bands keep their names and the image its look (true or false colour).
                for (band, b) in res.bands.iter_mut().zip(&bands) {
                    if let Some(src) = r.bands.get(*b) {
                        band.name.clone_from(&src.name);
                    }
                }
                res.color = r.color.clone();
                super::workflows::made(res, Some(extra))
            }
        }
    }))
}

pub(crate) fn cva_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let before = raster_named(s, ps(p, "before").ok_or("before is required")?)?;
    let after = raster_named(s, ps(p, "after").ok_or("after is required")?)?;
    before.require_coordinates()?;
    after.require_coordinates()?;
    let both = before.band_count().min(after.band_count());
    let bands: Vec<usize> = if p.get("bands").is_some_and(|v| !v.is_null()) {
        let b = bands_param(p, &before)?;
        if let Some(x) = b.iter().find(|b| **b >= both) {
            return Err(format!("{} has bands 1 to {both}", if *x >= after.band_count() { &after.name } else { &before.name }));
        }
        b
    } else {
        (0..both).collect()
    };
    if bands.is_empty() {
        return Err("give at least one band".into());
    }
    let k = match p.get("threshold") {
        None | Some(Value::Null) => 1.0,
        Some(_) => super::f(p, "threshold").filter(|c| (0.0..=10.0).contains(c)).ok_or("threshold is 0 to 10 standard deviations")?,
    };
    let out = name(p, format!("{}_cva", before.name))?;
    Ok(Box::new(move || {
        let mut a = Vec::with_capacity(bands.len());
        let mut b = Vec::with_capacity(bands.len());
        for band in &bands {
            let x = before.bands.get(*band).map(|x| x.data.as_slice()).ok_or("before has fewer bands")?;
            a.push(x.iter().map(|v| if before.is_valid(*v) { *v } else { NODATA }).collect::<Vec<f32>>());
            // Date 2 on date 1's grid.
            b.push(rasterops::resample_to(&after, *band, &before)?);
            if rustgis_analysis::control::stop_requested() {
                return Err(rustgis_analysis::control::CANCELLED.to_string());
            }
        }
        let cv = rustgis_analysis::rsobjects::change_vector(&a, &b, k)?;
        let mut res = rasterops::derive(&before, &out, vec![cv.magnitude, cv.direction, cv.change])?;
        let band_name =
            |i: usize| before.bands.get(i).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Band {}", i + 1));
        for (band, n) in res.bands.iter_mut().zip(["Change magnitude", "Change direction (°)", "Change sector"]) {
            band.name = n.to_string();
        }
        if let Some(band) = res.bands.get_mut(2) {
            // Each sector named by which bands rose and fell, for the first eight bands.
            let shown = bands.len().min(8);
            let mut names = vec!["No change".to_string()];
            for code in 0..(1usize << shown) {
                let parts: Vec<String> =
                    (0..shown).map(|i| format!("{}{}", band_name(bands[i]), if code & (1 << i) != 0 { "+" } else { "−" })).collect();
                names.push(parts.join(" "));
            }
            band.classes = names;
        }
        let ha = rslab::pixel_hectares(&before);
        let extra = json!({"threshold": cv.threshold, "changedPixels": cv.changed, "changedHectares": cv.changed as f64 * ha});
        super::workflows::made(res, Some(extra))
    }))
}

/// The metrics named at `key` (default only the median; an empty list, none).
fn stats_param(p: &Value, key: &str) -> Result<Vec<rustgis_analysis::rstemporal::Stat>, String> {
    use rustgis_analysis::rstemporal::Stat;
    match p.get(key) {
        None | Some(Value::Null) => Ok(vec![Stat::Median]),
        Some(Value::Array(a)) if a.len() <= 20 => a
            .iter()
            .map(|v| v.as_str().and_then(Stat::parse).ok_or_else(|| format!("{key}: {v} is not median, mean, min, max, std or p0 to p100")))
            .collect(),
        Some(_) => Err(format!("{key} is a list of up to 20 metrics")),
    }
}

pub(crate) fn timeseries_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    use rustgis_analysis::rasterops::BandExpr;
    use rustgis_analysis::rsapps;
    let names: Vec<&str> = p
        .get("layers")
        .and_then(Value::as_array)
        .ok_or("layers is required: a raster for each date")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    const METHODS: &str = "spri, rice, flood, vci, tci, phenology, water, breaks, onset or zscore";
    let method = ps(p, "method").ok_or_else(|| format!("method is required: {METHODS}"))?.to_string();
    let least = match method.as_str() {
        "rice" | "spri" => 4,
        "phenology" => 5,
        "flood" | "vci" | "tci" | "water" | "breaks" | "onset" => 2,
        "zscore" => 1,
        m => return Err(format!("unknown method '{m}': {METHODS}")),
    };
    if names.len() < least || names.len() > 120 {
        return Err(format!("{method} takes {least} to 120 dates (rasters) in layers"));
    }
    let dates: Vec<std::sync::Arc<Raster>> = names.iter().map(|n| raster_named(s, n)).collect::<Result<_, _>>()?;
    // SPRI's fields and Sentinel-2 maxima; with fields, the result is on their grid.
    let objects = match ps(p, "objects") {
        Some(o) if method == "spri" => Some(raster_named(s, o)?),
        _ => None,
    };
    let optical = match ps(p, "optical") {
        Some(o) if method == "spri" => {
            let r = raster_named(s, o)?;
            if r.band_count() < 2 {
                return Err(format!("{} needs two bands: NDVImax and NDWImax", r.name));
            }
            Some(r)
        }
        _ => None,
    };
    let cropland = match ps(p, "cropland") {
        Some(o) if method == "spri" => Some(raster_named(s, o)?),
        _ => None,
    };
    let first = objects.clone().unwrap_or_else(|| dates[0].clone());
    first.require_coordinates()?;
    let expression = ps(p, "expression").map(str::to_string);
    let band = match (uint(p, "band"), &expression) {
        (Some(b), _) => b as usize,
        (None, None) if method == "rice" || method == "spri" => 2,
        _ => 1,
    }
    .saturating_sub(1);
    for d in &dates {
        match &expression {
            Some(e) => {
                BandExpr::parse(e, d.band_count()).map_err(|why| format!("{}: {why}", d.name))?;
            }
            None if band >= d.band_count() => return Err(format!("{} has no band {}", d.name, band + 1)),
            None => {}
        }
    }
    let num = |k: &str, d: f64| -> Result<f64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{k} is a number")),
        }
    };
    let threshold = num(
        "threshold",
        match method.as_str() {
            "rice" => -19.0,
            "spri" => 0.6,
            "flood" => -16.0,
            "phenology" | "breaks" => 0.2,
            _ => 0.0,
        },
    )?;
    let rise = num("rise", if method == "rice" { 5.0 } else { 3.0 })?;
    let gap = num("gap", 60.0)?.clamp(1.0, 365.0);
    let mut days = Vec::new();
    let mut doy = Vec::new();
    let mut labels: Vec<f64> = Vec::new();
    let hilly = p.get("hilly").and_then(Value::as_bool).unwrap_or(false);
    let level = |k: &str| -> Result<Option<f64>, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_f64().filter(|x| (-40.0..=5.0).contains(x)).map(Some).ok_or_else(|| format!("{k} is dB, -40 to 5")),
        }
    };
    let (v_line, w_line) = (level("v")?, level("w")?);
    if matches!(method.as_str(), "rice" | "phenology" | "spri") {
        let list =
            p.get("dates").and_then(Value::as_array).ok_or_else(|| format!("{method} needs dates: one YYYY-MM-DD for each layer"))?;
        if list.len() != dates.len() {
            return Err(format!("{} dates for {} layers", list.len(), dates.len()));
        }
        for d in list {
            let (n, y) = d.as_str().and_then(rsapps::day_number).ok_or_else(|| format!("{d} is not a date YYYY-MM-DD"))?;
            days.push(n);
            doy.push(y);
        }
    }
    if matches!(method.as_str(), "breaks" | "onset") {
        // Each layer's year (or its order, 1, 2, 3…, without dates).
        labels = match p.get("dates").and_then(Value::as_array) {
            Some(list) if list.len() == dates.len() => list
                .iter()
                .map(|d| d.as_str().and_then(|t| t.get(..4)).and_then(|y| y.parse::<f64>().ok()).ok_or_else(|| format!("{d} has no year")))
                .collect::<Result<_, _>>()?,
            Some(list) => return Err(format!("{} dates for {} layers", list.len(), dates.len())),
            None => (1..=dates.len()).map(|k| k as f64).collect(),
        };
    }
    let out = name(p, format!("{}_{method}", first.name))?;
    Ok(Box::new(move || {
        let n = first.width as usize * first.height as usize;
        let same = |d: &Raster| d.width == first.width && d.height == first.height && d.transform == first.transform && d.crs == first.crs;
        let band_of = |d: &Raster, b: usize| -> Result<Vec<f32>, String> {
            if same(d) {
                let data = d.bands.get(b).map(|x| x.data.as_slice()).ok_or("a date lacks a band")?;
                Ok(data.iter().map(|v| if d.is_valid(*v) { *v } else { NODATA }).collect())
            } else {
                rasterops::resample_to(d, b, &first)
            }
        };
        let mut series: Vec<Vec<f32>> = Vec::with_capacity(dates.len());
        for d in &dates {
            series.push(match &expression {
                Some(e) => {
                    let ex = BandExpr::parse(e, d.band_count())?;
                    let own: Vec<Vec<f32>> = (0..d.band_count()).map(|b| band_of(d, b)).collect::<Result<_, _>>()?;
                    let refs: Vec<&[f32]> = own.iter().map(Vec::as_slice).collect();
                    rustgis_analysis::rstemporal::index_at(&refs, &ex, n)?
                }
                None => band_of(d, band)?,
            });
        }
        let ha = rslab::pixel_hectares(&first);
        let (data, names, classes, extra): (Vec<Vec<f32>>, Vec<&str>, Vec<&str>, Value) = match method.as_str() {
            "spri" => {
                let fields = match &objects {
                    Some(o) => Some(band_of(o, 0)?),
                    None => None,
                };
                let maxima = match &optical {
                    Some(o) => Some((band_of(o, 0)?, band_of(o, 1)?)),
                    None => None,
                };
                let land = match &cropland {
                    Some(c) => Some(band_of(c, 0)?),
                    None => None,
                };
                let levels = rsapps::SpriLevels { objects: fields, optical: maxima, hilly, v: v_line, w: w_line, cropland: land };
                let r = rsapps::spri(&series, &days, &doy, first.width as usize, first.height as usize, &levels, threshold)?;
                (
                    vec![r.class, r.index, r.sos, r.seasons, r.low, r.range],
                    vec!["Rice (1) / water (2)", "SPRI", "Start of season (day of year)", "Seasons", "VH low (dB)", "VH range (dB)"],
                    vec!["Other", "Paddy rice", "Water"],
                    json!({"riceHectares": r.rice as f64 * ha, "waterHectares": r.water as f64 * ha, "dates": dates.len(), "v": r.v, "w": r.w,
                        "fields": if objects.is_some() { json!(r.units) } else { Value::Null }}),
                )
            }
            "rice" => {
                let r = rsapps::rice(&series, &days, &doy, n, threshold, rise, gap)?;
                (
                    vec![r.class, r.sos, r.seasons, r.low, r.range],
                    vec!["Rice (1) / water (2)", "Start of season (day of year)", "Seasons", "VH low (dB)", "VH range (dB)"],
                    vec!["Other", "Paddy rice", "Water"],
                    json!({"riceHectares": r.rice as f64 * ha, "waterHectares": r.water as f64 * ha, "dates": dates.len()}),
                )
            }
            "flood" => {
                let (reference, rest) = series.split_first().ok_or("give the dry reference first")?;
                let (class, count, flooded) = rsapps::flood(reference, rest, threshold, rise)?;
                (
                    vec![class, count],
                    vec!["Flood (1) / permanent water (2)", "Dates flooded"],
                    vec!["Dry", "Flooded", "Permanent water"],
                    json!({"floodedHectares": flooded as f64 * ha, "dates": rest.len()}),
                )
            }
            "phenology" => {
                let ph = rsapps::phenology(&series, &days, &doy, n, threshold)?;
                (
                    vec![ph.sos, ph.pos, ph.eos, ph.peak, ph.length, ph.integral],
                    vec![
                        "Start of season (day of year)",
                        "Peak (day of year)",
                        "End of season (day of year)",
                        "Peak value",
                        "Season length (days)",
                        "Season integral",
                    ],
                    Vec::new(),
                    json!({"dates": dates.len()}),
                )
            }
            "water" => {
                // Radar backscatter (dB, under −1): water under the threshold; an index: over it.
                let (pct, class) = rsapps::water_frequency(&series, n, threshold, threshold < -1.0)?;
                let count = |c: f32| class.iter().filter(|v| **v == c).count() as f64 * ha;
                let extra = json!({"permanentHectares": count(2.0), "seasonalHectares": count(1.0), "dates": dates.len()});
                (
                    vec![class, pct],
                    vec!["Water: 1 seasonal, 2 permanent", "Water frequency (%)"],
                    vec!["Dry", "Seasonal water", "Permanent water"],
                    extra,
                )
            }
            "breaks" => {
                let (when, size, class) = rsapps::breaks(&series, &labels, n, threshold)?;
                let lost = class.iter().filter(|v| **v == 1.0).count() as f64 * ha;
                (
                    vec![class, when, size],
                    vec!["Loss (1)", "Year of loss", "Drop"],
                    vec!["No loss", "Loss"],
                    json!({"lostHectares": lost, "dates": dates.len()}),
                )
            }
            "onset" => {
                let (when, class) = rsapps::onset(&series, &labels, n, threshold)?;
                let new = class.iter().filter(|v| **v == 2.0).count() as f64 * ha;
                let before = class.iter().filter(|v| **v == 1.0).count() as f64 * ha;
                (
                    vec![class, when],
                    vec!["Onset: 1 from the start, 2 new", "Year from"],
                    vec!["Not", "From the start", "New"],
                    json!({"newHectares": new, "startHectares": before, "dates": dates.len()}),
                )
            }
            "zscore" => {
                let first_series = series.first().ok_or("no layer")?;
                let (z, class, mean, sd) = rsapps::zscore(first_series)?;
                (
                    vec![class, z],
                    vec!["Class by standard score", "Standard score"],
                    vec!["", "Much lower", "Lower", "Usual", "Higher", "Much higher"],
                    json!({"mean": mean, "sd": sd}),
                )
            }
            m => {
                let inverse = m == "tci";
                let c = rsapps::condition(&series, inverse)?;
                let valid: Vec<f64> = c.iter().filter(|v| **v != NODATA).map(|v| f64::from(*v)).collect();
                let mean = valid.iter().sum::<f64>() / valid.len().max(1) as f64;
                (vec![c], vec![if inverse { "TCI" } else { "VCI" }], Vec::new(), json!({"mean": mean, "dates": dates.len()}))
            }
        };
        let mut res = rasterops::derive(&first, &out, data)?;
        for (b, nm) in res.bands.iter_mut().zip(names) {
            b.name = nm.to_string();
        }
        if let Some(b) = res.bands.first_mut().filter(|_| !classes.is_empty()) {
            b.classes = classes.iter().map(|c| c.to_string()).collect();
        }
        super::workflows::made(res, Some(extra))
    }))
}

pub(crate) fn pansharpen_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let pan_layer = match ps(p, "pan") {
        Some(n) => Some(raster_named(s, n)?),
        None => None,
    };
    let pan_band = uint(p, "panBand").map_or(0, |b| (b as usize).saturating_sub(1));
    let pan_src = pan_layer.clone().unwrap_or_else(|| r.clone());
    if pan_band >= pan_src.band_count() {
        return Err(format!("{} has no band {}", pan_src.name, pan_band + 1));
    }
    let bands: Vec<usize> = if p.get("bands").is_some_and(|v| !v.is_null()) {
        bands_param(p, &r)?
    } else {
        (0..r.band_count()).filter(|b| pan_layer.is_some() || *b != pan_band).collect()
    };
    if bands.is_empty() {
        return Err("no bands to sharpen".into());
    }
    let brovey = match ps(p, "method").unwrap_or("hpf") {
        "hpf" => false,
        "brovey" => true,
        m => return Err(format!("unknown method '{m}': hpf or brovey")),
    };
    let ratio = uint(p, "ratio").map_or(2, |v| v as usize).clamp(2, 8);
    let weight = super::f(p, "weight").unwrap_or(0.3).clamp(0.05, 1.0);
    let out = name(p, format!("{}_sharpened", r.name))?;
    Ok(Box::new(move || {
        let grid = pan_src.clone();
        let (w, h) = (grid.width as usize, grid.height as usize);
        let same = |d: &Raster| d.width == grid.width && d.height == grid.height && d.transform == grid.transform && d.crs == grid.crs;
        let band_of = |d: &Raster, b: usize| -> Result<Vec<f32>, String> {
            if same(d) {
                let data = d.bands.get(b).map(|x| x.data.as_slice()).ok_or("a band is missing")?;
                Ok(data.iter().map(|v| if d.is_valid(*v) { *v } else { NODATA }).collect())
            } else {
                rasterops::resample_to(d, b, &grid)
            }
        };
        let pan = band_of(&grid, pan_band)?;
        let data: Vec<Vec<f32>> = bands.iter().map(|b| band_of(&r, *b)).collect::<Result<_, _>>()?;
        let sharp = rustgis_analysis::rsapps::pansharpen(&data, &pan, w, h, ratio, weight, brovey)?;
        let mut res = rasterops::derive(&grid, &out, sharp)?;
        for (band, b) in res.bands.iter_mut().zip(&bands) {
            if let Some(src) = r.bands.get(*b) {
                band.name.clone_from(&src.name);
            }
        }
        if pan_layer.is_none() {
            res.color = r.color.clone();
        }
        super::workflows::made(res, Some(json!({"bands": bands.len(), "method": if brovey { "brovey" } else { "hpf" }})))
    }))
}

pub(crate) fn topo_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let dem = raster_named(s, ps(p, "dem").ok_or("dem is required: an elevation raster")?)?;
    let bands = all_bands(p, &r)?;
    let az =
        super::f(p, "sunAzimuth").filter(|v| (0.0..=360.0).contains(v)).ok_or("sunAzimuth is required: 0 to 360 degrees from north")?;
    let el = super::f(p, "sunElevation").filter(|v| (1.0..=90.0).contains(v)).ok_or("sunElevation is required: 1 to 90 degrees")?;
    let cosine = match ps(p, "method").unwrap_or("c") {
        "c" => false,
        "cosine" => true,
        m => return Err(format!("unknown method '{m}': c or cosine")),
    };
    let out = name(p, format!("{}_topocorrected", r.name))?;
    Ok(Box::new(move || {
        let (w, h) = (r.width as usize, r.height as usize);
        let elevation = rasterops::resample_to(&dem, 0, &r)?;
        let data: Vec<Vec<f32>> = bands
            .iter()
            .map(|b| {
                r.bands
                    .get(*b)
                    .map(|x| x.data.iter().map(|v| if r.is_valid(*v) { *v } else { NODATA }).collect())
                    .ok_or("a band is missing")
            })
            .collect::<Result<_, _>>()?;
        let cell = (rslab::pixel_hectares(&r) * 10_000.0).sqrt();
        let (fixed, cs) = rustgis_analysis::rsapps::topo_correct(&data, &elevation, w, h, cell, az, el, cosine)?;
        let mut res = rasterops::derive(&r, &out, fixed)?;
        for (band, b) in res.bands.iter_mut().zip(&bands) {
            if let Some(src) = r.bands.get(*b) {
                band.name.clone_from(&src.name);
            }
        }
        res.color = r.color.clone();
        let c: Vec<Value> = cs.iter().map(|v| if v.is_finite() { json!(v) } else { Value::Null }).collect();
        super::workflows::made(res, Some(json!({"c": c, "method": if cosine { "cosine" } else { "c" }})))
    }))
}

pub(crate) fn temporal_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    use rustgis_analysis::rasterops::BandExpr;
    use rustgis_analysis::rstemporal::{Stat, index_at, reduce};
    let names: Vec<&str> = p
        .get("layers")
        .and_then(Value::as_array)
        .ok_or("layers is required: a raster for each date")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !(2..=60).contains(&names.len()) {
        return Err("give 2 to 60 dates (rasters) in layers".into());
    }
    let dates: Vec<std::sync::Arc<Raster>> = names.iter().map(|n| raster_named(s, n)).collect::<Result<_, _>>()?;
    let first = dates[0].clone();
    first.require_coordinates()?;
    let bands: Vec<usize> =
        if p.get("bands").is_some_and(|v| !v.is_null()) { bands_param(p, &first)? } else { (0..first.band_count()).collect() };
    for d in &dates {
        if let Some(b) = bands.iter().find(|b| **b >= d.band_count()) {
            return Err(format!("{} has no band {}", d.name, b + 1));
        }
    }
    let metrics = stats_param(p, "metrics")?;
    let index_metrics = stats_param(p, "indexMetrics")?;
    let mut indices: Vec<(String, String, Vec<Stat>)> = Vec::new();
    if let Some(list) = p.get("indices").filter(|v| !v.is_null()) {
        let list = list.as_array().filter(|a| a.len() <= 60).ok_or("indices is a list of up to 60 {name, expression}")?;
        let least = dates.iter().map(|d| d.band_count()).min().unwrap_or(0);
        for item in list {
            let (Some(n), Some(e)) = (item["name"].as_str(), item["expression"].as_str()) else {
                return Err("each index needs a name and an expression".into());
            };
            BandExpr::parse(e, least).map_err(|why| format!("index {n}: {why}"))?;
            let own = if item.get("metrics").is_some_and(|v| !v.is_null()) { stats_param(item, "metrics")? } else { index_metrics.clone() };
            if !own.is_empty() {
                indices.push((n.to_string(), e.to_string(), own));
            }
        }
    }
    if metrics.is_empty() && indices.is_empty() {
        return Err("nothing to make: give metrics or indices".into());
    }
    let min_dates = uint(p, "minDates").map_or(1, |v| v as usize).clamp(1, dates.len());
    let out = name(p, format!("{}_temporal", first.name))?;
    Ok(Box::new(move || {
        let n = first.width as usize * first.height as usize;
        let same = |d: &Raster| d.width == first.width && d.height == first.height && d.transform == first.transform && d.crs == first.crs;
        let resampled = dates.iter().filter(|d| !same(d)).count();
        // One band of every date, on the first's grid, no value as NODATA.
        let band_of = |d: &Raster, b: usize| -> Result<Vec<f32>, String> {
            if same(d) {
                let data = d.bands.get(b).map(|x| x.data.as_slice()).ok_or("a date lacks a band")?;
                Ok(data.iter().map(|v| if d.is_valid(*v) { *v } else { NODATA }).collect())
            } else {
                rasterops::resample_to(d, b, &first)
            }
        };
        let label =
            |b: usize| first.bands.get(b).map(|x| x.name.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| format!("Band {}", b + 1));
        // Metric by metric, each in the bands' order: the first metric's bands are an image of
        // their own (Blue, Green, Red… as b1, b2, b3…).
        let mut per_band: Vec<Vec<Vec<f32>>> = Vec::with_capacity(bands.len());
        if !metrics.is_empty() {
            for b in &bands {
                let series: Vec<Vec<f32>> = dates.iter().map(|d| band_of(d, *b)).collect::<Result<_, _>>()?;
                per_band.push(reduce(&series, &metrics, n, min_dates)?);
            }
        }
        let mut data: Vec<Vec<f32>> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for (m, stat) in metrics.iter().enumerate() {
            for (k, b) in bands.iter().enumerate() {
                if let Some(band) = per_band.get_mut(k).and_then(|x| x.get_mut(m)) {
                    names.push(format!("{}_{}", label(*b), stat.label()));
                    data.push(std::mem::take(band));
                }
            }
        }
        drop(per_band);
        for (iname, expr, index_metrics) in &indices {
            let mut series = Vec::with_capacity(dates.len());
            for d in &dates {
                let e = BandExpr::parse(expr, d.band_count())?;
                let own: Vec<Vec<f32>> = (0..d.band_count()).map(|b| band_of(d, b)).collect::<Result<_, _>>()?;
                let refs: Vec<&[f32]> = own.iter().map(Vec::as_slice).collect();
                series.push(index_at(&refs, &e, n)?);
            }
            for (stat, band) in index_metrics.iter().zip(reduce(&series, index_metrics, n, min_dates)?) {
                names.push(format!("{iname}_{}", stat.label()));
                data.push(band);
            }
        }
        let mut res = rasterops::derive(&first, &out, data)?;
        for (band, nm) in res.bands.iter_mut().zip(&names) {
            band.name.clone_from(nm);
        }
        let medians = metrics.iter().filter(|m| **m == Stat::Median).count();
        let extra = json!({"dates": dates.len(), "bands": names, "resampledDates": resampled, "medianBands": medians > 0});
        super::workflows::made(res, Some(extra))
    }))
}

pub(crate) fn unmix_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands = all_bands(p, &r)?;
    let count = match p.get("endmembers") {
        None | Some(Value::Null) => 3usize.min(bands.len()),
        Some(_) => uint(p, "endmembers")
            .filter(|n| *n >= 2 && *n as usize <= bands.len())
            .ok_or_else(|| format!("endmembers is 2 to {} (no more than the bands)", bands.len()))? as usize,
    };
    let polygons = if ps(p, "training").is_some() { Some(training_polygons(s, p)?) } else { None };
    let out = name(p, format!("{}_fractions", r.name))?;
    Ok(Box::new(move || {
        let (ems, names): (Vec<Vec<f64>>, Vec<String>) = match &polygons {
            Some(polys) => {
                let samples = rslab::samples_from_polygons(&r, &bands, polys, 5000)?;
                if samples.len() < 2 {
                    return Err("the training polygons need at least two classes with pixels under them".into());
                }
                samples
                    .iter()
                    .map(|(n, px)| {
                        let d = bands.len();
                        let m: Vec<f64> =
                            (0..d).map(|k| px.iter().filter_map(|v| v.get(k)).sum::<f64>() / px.len().max(1) as f64).collect();
                        (m, n.clone())
                    })
                    .unzip()
            }
            None => {
                let ems = rustgis_analysis::rsobjects::endmembers(&r, &bands, count)?;
                let names = (1..=ems.len()).map(|i| format!("Endmember {i}")).collect();
                (ems, names)
            }
        };
        let (fractions, rmse) = rustgis_analysis::rsobjects::unmix(&r, &bands, &ems)?;
        let mut res = rasterops::derive(&r, &out, fractions.into_iter().chain([rmse]).collect())?;
        for (band, n) in res.bands.iter_mut().zip(names.iter().map(String::as_str).chain(["Error (RMSE)"])) {
            band.name = n.to_string();
        }
        let extra = json!({"endmembers": names.iter().zip(&ems).map(|(n, e)| json!({"name": n, "spectrum": e})).collect::<Vec<_>>()});
        super::workflows::made(res, Some(extra))
    }))
}

pub(crate) fn sieve_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let min = match p.get("minPixels") {
        None | Some(Value::Null) => 8,
        Some(_) => uint(p, "minPixels").filter(|n| (1..=1_000_000).contains(n)).ok_or("minPixels is 1 or more")? as usize,
    };
    let majority = match p.get("majority") {
        None | Some(Value::Null) => 0,
        Some(_) => uint(p, "majority").filter(|n| [0, 3, 5, 7].contains(n)).ok_or("majority is 0, 3, 5 or 7")? as usize,
    };
    let out = name(p, format!("{}_clean", r.name))?;
    Ok(Box::new(move || {
        let mut work = r.clone();
        if majority > 0 {
            let smoothed = rslab::filter(&r, 0, rslab::Filter::Majority, majority)?;
            let mut m = (*r).clone();
            if let Some(b) = m.bands.get_mut(0) {
                b.data = smoothed;
            }
            work = std::sync::Arc::new(m);
        }
        let (cleaned, changed) = rslab::sieve(&work, 0, min)?;
        let mut res = rasterops::derive(&r, &out, vec![cleaned])?;
        if let (Some(band), Some(src)) = (res.bands.get_mut(0), r.bands.first()) {
            band.classes.clone_from(&src.classes);
        }
        let layer = class_layer(res)?;
        Ok(super::workflows::made_layer(out, layer, Some(json!({"changed": changed, "minPixels": min, "majority": majority})), None))
    }))
}

pub(crate) fn cross_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let from = raster_named(s, ps(p, "from").ok_or("from is required")?)?;
    let to = raster_named(s, ps(p, "to").ok_or("to is required")?)?;
    from.require_coordinates()?;
    to.require_coordinates()?;
    let out = name(p, format!("{}_to_{}", from.name, to.name))?;
    Ok(Box::new(move || {
        let a = from.bands.first().map(|b| b.data.clone()).ok_or("from has no band")?;
        let a: Vec<f32> = a.into_iter().map(|v| if from.is_valid(v) { v } else { NODATA }).collect();
        // Date 2 on date 1's grid (each cell the class under its centre).
        let mut b = rasterops::resample_to(&to, 0, &from)?;
        // Maps numbered differently (a land cover map and a classification trained on it) are
        // compared by class name: date 2's values become date 1's where their names match.
        let from_values: Vec<f32> = rslab::counts(&from, 0)?.into_iter().map(|c| c.0).collect();
        let to_values: Vec<f32> = rslab::counts(&to, 0)?.into_iter().map(|c| c.0).collect();
        let named = |r: &Raster, v: f32| r.bands.first().and_then(|band| band.class_name(f64::from(v))).map(str::to_lowercase);
        let renumber: Vec<(f32, f32)> = to_values
            .iter()
            .filter_map(|t| {
                let name = named(&to, *t)?;
                from_values.iter().find(|f| named(&from, **f).as_deref() == Some(name.as_str())).map(|f| (*t, *f))
            })
            .collect();
        if !renumber.is_empty() {
            for v in &mut b {
                if let Some((_, f)) = renumber.iter().find(|(t, _)| *t == *v) {
                    *v = *f;
                }
            }
        }
        if rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
        let (matrix, map) = rslab::cross_tab(&a, &b)?;
        let ha = rslab::pixel_hectares(&from);
        let rows: Vec<Value> = matrix
            .iter()
            .map(|((x, y), n)| {
                json!({"from": x, "to": y, "fromClass": class_label(&from, 0, *x), "toClass": class_label(if renumber.is_empty() { &to } else { &from }, 0, *y), "pixels": n, "hectares": *n as f64 * ha})
            })
            .collect();
        let changed: f64 = matrix.iter().filter(|((x, y), _)| x != y).map(|(_, n)| *n as f64 * ha).sum();
        let mut res = rasterops::derive(&from, &out, vec![map])?;
        if let Some(band) = res.bands.get_mut(0) {
            // Names for the change codes, so the legend reads "from → to".
            let mut names = Vec::new();
            for ((x, y), _) in matrix.iter().filter(|((x, y), _)| x != y) {
                let code = (*x * 1000.0 + *y) as usize;
                if code < 200_000 {
                    if names.len() <= code {
                        names.resize(code + 1, String::new());
                    }
                    names[code] =
                        format!("{} → {}", class_label(&from, 0, *x), class_label(if renumber.is_empty() { &to } else { &from }, 0, *y));
                }
            }
            if !names.is_empty() {
                names[0] = "No change".into();
            }
            band.classes = names;
        }
        let layer = class_layer(res)?;
        Ok(super::workflows::made_layer(out, layer, Some(json!({"matrix": rows, "changedHectares": changed, "pixelHectares": ha})), None))
    }))
}

fn class_areas(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    let b = one_band(p, &r)?;
    let ha = rslab::pixel_hectares(&r);
    let rows: Vec<Value> = rslab::counts(&r, b)?
        .into_iter()
        .map(|(v, n)| json!({"value": v, "class": class_label(&r, b, v), "pixels": n, "hectares": n as f64 * ha}))
        .collect();
    Ok(json!({"classes": rows, "pixelHectares": ha}))
}

/// The reference's class (its field's text) at each of its points, or the pixels under its
/// polygons, paired with the map's.
fn accuracy(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let reference = ps(p, "reference").ok_or("reference is required")?;
    let l =
        s.map().layer_by_name(reference).filter(|l| !l.is_raster()).ok_or_else(|| format!("no point or polygon layer '{reference}'"))?;
    let field = ps(p, "classField").ok_or("classField is required")?;
    let fi = l.dataset.field_index(field).ok_or_else(|| format!("{reference} has no field '{field}'"))?;
    let counts = rslab::counts(&r, 0)?;
    let ha = rslab::pixel_hectares(&r);
    // The map's classes, by name; reference classes the map doesn't have are added after them.
    let mut classes: Vec<String> = counts.iter().filter(|(v, _)| *v != 0.0).map(|(v, _)| class_label(&r, 0, *v)).collect();
    let mut mapped: Vec<f64> = counts.iter().filter(|(v, _)| *v != 0.0).map(|(_, n)| *n as f64 * ha).collect();
    let index_of = |classes: &mut Vec<String>, mapped: &mut Vec<f64>, name: &str| -> usize {
        let key = name.trim();
        match classes
            .iter()
            .position(|c| c.eq_ignore_ascii_case(key) || c.parse::<f64>().ok().zip(key.parse::<f64>().ok()).is_some_and(|(a, b)| a == b))
        {
            Some(i) => i,
            None => {
                classes.push(key.to_string());
                mapped.push(0.0);
                classes.len() - 1
            }
        }
    };
    let mut pairs = Vec::new();
    let (mut skipped, mut unlabelled) = (0usize, 0usize);
    for (row, ft) in l.dataset.features.iter().enumerate() {
        let truth = l.dataset.value(row, fi).to_string();
        if truth.trim().is_empty() || truth == "null" {
            unlabelled += 1;
            continue;
        }
        let t = index_of(&mut classes, &mut mapped, &truth);
        let mut cells: Vec<(i64, i64)> = Vec::new();
        match &ft.geometry {
            Some(Geometry::Point(c)) => cells.extend(r.pixel_at(*c)),
            Some(Geometry::MultiPoint(cs)) => cells.extend(cs.iter().filter_map(|c| r.pixel_at(*c))),
            Some(Geometry::Polygon(polys)) => {
                for rings in polys {
                    if let Some((cols, rows, mask)) = rasterops::polygon_mask(&r, std::slice::from_ref(rings))? {
                        let w = (cols.end - cols.start) as usize;
                        for (ri, rr) in rows.clone().enumerate() {
                            for ci in 0..w {
                                if mask.get(ri * w + ci).copied().unwrap_or(false) {
                                    cells.push((i64::from(cols.start) + ci as i64, i64::from(rr)));
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if cells.is_empty() {
            skipped += 1;
        }
        for (c, rr) in cells {
            match r.value(0, c, rr).filter(|v| *v != NODATA && *v != 0.0) {
                Some(v) => {
                    let m = index_of(&mut classes, &mut mapped, &class_label(&r, 0, v));
                    pairs.push((m, t));
                }
                None => skipped += 1,
            }
        }
    }
    let areas = l.dataset.features.rows().any(|r| matches!(r.geometry(), Some(Geometry::Polygon(_))));
    if pairs.is_empty() {
        return Err(format!("no reference sample of {reference} falls on a classified pixel of {} (fill in {field} first)", r.name));
    }
    if skipped > 0 {
        s.notify(format!("Accuracy: {skipped} reference sample(s) outside the map or on no class, left out"), false);
    }
    if unlabelled > 0 {
        s.notify(format!("Accuracy: {unlabelled} reference feature(s) with no {field}, left out"), false);
    }
    let a = rslab::accuracy(&classes, &pairs, &mapped);
    let mut told = super::statistics::accuracy_found(&a);
    if areas {
        told.caution(
            "Every pixel in the reference polygons is counted as a sample; neighbours are alike, so the true intervals are wider: points picked at random are better.",
        );
    }
    let told = told.answer();
    Ok(json!({
        "title": told["title"], "say": told["say"], "chart": told["chart"], "tables": told["tables"],
        "overallCi95": a.overall_ci, "usersCi95": a.users_ci, "producersCi95": a.producers_ci,
        "classes": a.classes, "matrix": a.matrix, "samples": pairs.len(),
        "overall": a.overall, "kappa": a.kappa, "users": a.users, "producers": a.producers,
        "weightedOverall": a.weighted_overall, "weightedProducers": a.weighted_producers,
        "mappedHectares": a.mapped_ha, "estimatedHectares": a.estimated_ha, "ci95Hectares": a.ci95_ha,
        "skipped": skipped, "unlabelled": unlabelled,
    }))
}

fn sample_points(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let per = match p.get("perClass") {
        None | Some(Value::Null) => 30,
        Some(_) => uint(p, "perClass").filter(|n| (1..=1000).contains(n)).ok_or("perClass is 1 to 1000")? as usize,
    };
    // The design: a fixed number per class, or Cochran's total shared out equally or by area.
    let design = ps(p, "design").unwrap_or("fixed");
    let total = rslab::cochran_n(super::f(p, "expectedAccuracy").unwrap_or(0.85), super::f(p, "margin").unwrap_or(0.05));
    let min = uint(p, "minPerClass").map_or(20, |n| n as usize).clamp(0, 1000);
    let counts: Vec<(f32, usize)> = rslab::counts(&r, 0)?.into_iter().filter(|(v, _)| *v != 0.0).collect();
    let all: usize = counts.iter().map(|c| c.1).sum::<usize>().max(1);
    let k = counts.len().max(1);
    let pts = match design {
        "fixed" => rslab::sample_points(&r, 0, per, 0x5A3D)?,
        "equal" => rslab::sample_points_by(&r, 0, |_, _| total.div_ceil(k).max(min), 0x5A3D)?,
        "proportional" => {
            rslab::sample_points_by(&r, 0, |_, n| ((total as f64 * n as f64 / all as f64).round() as usize).max(min), 0x5A3D)?
        }
        other => return Err(format!("design is \"fixed\", \"equal\" or \"proportional\", not '{other}'")),
    };
    let features: Vec<Value> = pts
        .iter()
        .filter(|(_, v)| *v != 0.0)
        .enumerate()
        .map(|(i, (c, v))| {
            json!({"type": "Feature", "properties": {"id": i + 1, "map_class": class_label(&r, 0, *v), "map_value": v, "ref_class": ""},
                "geometry": {"type": "Point", "coordinates": [c.x, c.y]}})
        })
        .collect();
    if features.is_empty() {
        return Err(format!("{} has no classified pixel", r.name));
    }
    let n = features.len();
    let layer = name(p, format!("{}_accuracy_points", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["points"] = json!(n);
    out["cochran"] = json!(total);
    Ok(out)
}

fn class_names(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    let names = p.get("names").and_then(Value::as_object).ok_or("names is {\"value\": \"name\", …}")?;
    let mut list: Vec<String> = r.bands.first().map(|b| b.classes.clone()).unwrap_or_default();
    for (k, v) in names {
        let value = k
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|x| *x >= 0.0 && x.fract() == 0.0 && *x < 100_000.0)
            .ok_or_else(|| format!("'{k}' isn't a class value (a whole number)"))? as usize;
        let text = v.as_str().ok_or("class names are text")?.chars().take(80).collect::<String>();
        if list.len() <= value {
            list.resize(value + 1, String::new());
        }
        list[value] = text;
    }
    let mut new = (*r).clone();
    if let Some(b) = new.bands.get_mut(0) {
        b.classes = list;
    }
    let layer = raster_name(p)?.to_string();
    let out = super::imagery::replace(s, &layer, new.clone())?;
    let mut colors = p.get("colors").and_then(Value::as_object).cloned().unwrap_or_default();
    // Colours by class name: for the classes the map has by those names.
    if let Some(by_name) = p.get("colorsByName").and_then(Value::as_object) {
        let names = new.bands.first().map(|b| b.classes.clone()).unwrap_or_default();
        for (v, n) in names.iter().enumerate() {
            if let Some(c) = by_name.iter().find(|(k, _)| !n.is_empty() && k.trim().eq_ignore_ascii_case(n.trim())).map(|(_, c)| c.clone())
            {
                colors.insert(v.to_string(), c);
            }
        }
    }
    if !colors.is_empty() {
        set_class_colors(s, &layer, &colors)?;
    }
    Ok(out)
}

/// A `#rrggbb` colour.
fn hex_color(t: &str) -> Option<rustgis_map::Rgba> {
    let h = t.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some(rustgis_map::Rgba::rgb(c(0)?, c(2)?, c(4)?))
}

/// Draws a class raster's classes in the colours given ({"value": "#rrggbb"}); the others keep
/// theirs (a ramp's, for a class with none yet). A class the raster has no pixel of isn't added:
/// the legend lists the classes the map shows (a product's eleven classes, say, where a commune
/// has six).
pub(crate) fn set_class_colors(s: &mut Session, layer: &str, colors: &serde_json::Map<String, Value>) -> Result<(), String> {
    let mut given: Vec<(f64, rustgis_map::Rgba)> = Vec::new();
    for (k, v) in colors {
        let value = k.trim().parse::<f64>().map_err(|_| format!("'{k}' isn't a class value"))?;
        let c = v.as_str().and_then(hex_color).ok_or_else(|| format!("'{v}' isn't a colour (#rrggbb)"))?;
        given.push((value, c));
    }
    let id = s.map().layer_by_name(layer).map(|l| l.id).ok_or_else(|| format!("no raster layer '{layer}'"))?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    let rl = l.raster.as_mut().ok_or("not a raster layer")?;
    let Some(data) = rl.data.clone() else { return Err("its pixels aren't loaded".into()) };
    let mut values = match &rl.style.renderer {
        rustgis_map::raster::RasterRenderer::UniqueValues { values, .. } => values.clone(),
        _ => match rustgis_map::raster::unique_values(&data, 0, rustgis_map::Ramp::Harbour) {
            rustgis_map::raster::RasterRenderer::UniqueValues { values, .. } => values,
            _ => Vec::new(),
        },
    };
    // The values the band has, where its statistics list them (a band of too many values keeps
    // every class given).
    let present: Option<Vec<f64>> = data.bands.first().and_then(|b| b.stats.categories.clone());
    for (v, c) in given {
        match values.iter_mut().find(|x| x.0 == v) {
            Some(x) => x.1 = c,
            None if present.as_ref().is_none_or(|p| p.contains(&v)) => values.push((v, c)),
            None => {}
        }
    }
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    rl.style.renderer = rustgis_map::raster::RasterRenderer::UniqueValues { band: 0, ramp: rustgis_map::Ramp::Harbour, values };
    Ok(())
}

/// The image read on the class map's grid (the one it was made from).
fn same_grid(class: &Raster, image: &Raster) -> Result<(), String> {
    if class.width != image.width || class.height != image.height {
        return Err(format!(
            "{} ({}×{}) and {} ({}×{}) aren't on the same grid: choose the image the classes were made from",
            class.name, class.width, class.height, image.name, image.width, image.height
        ));
    }
    Ok(())
}

fn cluster_stats(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let image = raster_named(s, ps(p, "image").ok_or("image is required")?)?;
    same_grid(&r, &image)?;
    let bands = all_bands(p, &image)?;
    let examples = uint(p, "examples").map_or(10, |n| n as usize).clamp(0, 50);
    let classes = r.bands.first().ok_or("the class map has no band")?;
    let n = r.width as usize * r.height as usize;
    let counts = rslab::counts(&r, 0)?;
    let total: usize = counts.iter().filter(|(v, _)| *v != 0.0).map(|(_, c)| c).sum();
    let ha = rslab::pixel_hectares(&r);
    // The means from at most some 2 million pixels.
    let step = (n / 2_000_000).max(1);
    let mut sums: std::collections::HashMap<i64, (Vec<f64>, usize)> = std::collections::HashMap::new();
    for i in (0..n).step_by(step) {
        let Some(v) = classes.data.get(i).copied().filter(|v| r.is_valid(*v) && *v != 0.0) else { continue };
        let px: Option<Vec<f64>> =
            bands.iter().map(|b| image.bands.get(*b)?.data.get(i).copied().filter(|x| image.is_valid(*x)).map(f64::from)).collect();
        let Some(px) = px else { continue };
        let e = sums.entry(v as i64).or_insert_with(|| (vec![0.0; bands.len()], 0));
        e.0.iter_mut().zip(&px).for_each(|(a, b)| *a += b);
        e.1 += 1;
    }
    // Examples: pixels spread through each class (every so many of its pixels).
    let mut seen: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    let mut picked: std::collections::HashMap<i64, Vec<[f64; 2]>> = std::collections::HashMap::new();
    let tr = r.transformer();
    for (i, v) in classes.data.iter().enumerate() {
        if !r.is_valid(*v) || *v == 0.0 || examples == 0 {
            continue;
        }
        let key = *v as i64;
        let count = counts.iter().find(|(c, _)| *c as i64 == key).map_or(1, |x| x.1);
        let every = (count / examples).max(1);
        let k = seen.entry(key).or_insert(0);
        // Offset half a stride, so the first isn't always a corner pixel.
        if (*k + every / 2).is_multiple_of(every) && picked.get(&key).map_or(0, Vec::len) < examples {
            let (col, row) = ((i % r.width as usize) as f64 + 0.5, (i / r.width as usize) as f64 + 0.5);
            if let Some(ll) = tr.to_lonlat(r.transform.to_world(col, row)) {
                picked.entry(key).or_default().push([(ll.x * 1e6).round() / 1e6, (ll.y * 1e6).round() / 1e6]);
            }
        }
        *k += 1;
    }
    let rows: Vec<Value> = counts
        .iter()
        .filter(|(v, _)| *v != 0.0)
        .map(|(v, c)| {
            let key = *v as i64;
            let means: Vec<Value> = match sums.get(&key) {
                Some((sum, m)) if *m > 0 => sum.iter().map(|x| json!((x / *m as f64 * 1e5).round() / 1e5)).collect(),
                _ => Vec::new(),
            };
            json!({
                "value": v, "class": class_label(&r, 0, *v), "pixels": c, "hectares": *c as f64 * ha,
                "percent": if total > 0 { *c as f64 * 100.0 / total as f64 } else { 0.0 },
                "means": means, "examples": picked.remove(&key).unwrap_or_default(),
            })
        })
        .collect();
    let names: Vec<String> = bands
        .iter()
        .map(|b| image.bands.get(*b).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("b{}", b + 1)))
        .collect();
    Ok(json!({"clusters": rows, "bands": names, "layer": r.name, "image": image.name}))
}

fn recode(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let map = p.get("map").and_then(Value::as_object).ok_or("map is {\"value\": new value, …}")?;
    let mut lut: std::collections::HashMap<i64, f32> = std::collections::HashMap::new();
    for (k, v) in map {
        let from = k.trim().parse::<f64>().map_err(|_| format!("'{k}' isn't a class value"))? as i64;
        let to = v
            .as_f64()
            .filter(|x| *x >= 0.0 && x.fract() == 0.0 && *x < 100_000.0)
            .ok_or_else(|| format!("'{v}' isn't a class value (a whole number)"))?;
        lut.insert(from, to as f32);
    }
    if lut.is_empty() {
        return Err("map gives no class".into());
    }
    let src = r.bands.first().ok_or("the class map has no band")?;
    let data: Vec<f32> =
        src.data.iter().map(|v| if r.is_valid(*v) { lut.get(&(*v as i64)).copied().unwrap_or(NODATA) } else { NODATA }).collect();
    let out = name(p, format!("{}_recoded", r.name))?;
    let mut res = rasterops::derive(&r, &out, vec![data])?;
    if let (Some(names), Some(b)) = (p.get("names").and_then(Value::as_object), res.bands.get_mut(0)) {
        for (k, v) in names {
            let (Ok(i), Some(t)) = (k.trim().parse::<usize>(), v.as_str()) else { continue };
            if i < 100_000 {
                if b.classes.len() <= i {
                    b.classes.resize(i + 1, String::new());
                }
                b.classes[i] = t.chars().take(80).collect();
            }
        }
    }
    let mut v = super::imagery::add(s, res, true)?;
    if let Some(colors) = p.get("colors").and_then(Value::as_object) {
        set_class_colors(s, &out, colors)?;
    }
    v["name"] = json!(out);
    Ok(v)
}

fn split_cluster(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let image = raster_named(s, ps(p, "image").ok_or("image is required")?)?;
    same_grid(&r, &image)?;
    let bands = all_bands(p, &image)?;
    let value = super::f(p, "value").ok_or("value is required")? as i64;
    let k = uint(p, "classes").map_or(3, |n| n as usize).clamp(2, 6);
    let src = r.bands.first().ok_or("the class map has no band")?;
    let inside: Vec<bool> = src.data.iter().map(|v| r.is_valid(*v) && *v as i64 == value).collect();
    let n_in = inside.iter().filter(|x| **x).count();
    if n_in < k * 10 {
        return Err(format!("class {value} has {n_in} pixels: too few to split into {k}"));
    }
    // The image with only that class's pixels.
    let mut part = (*image).clone();
    for b in &mut part.bands {
        for (x, keep) in b.data.iter_mut().zip(&inside) {
            if !keep {
                *x = f32::NAN;
            }
        }
    }
    let sub = rasterops::kmeans(&part, &bands, k, 20)?;
    let largest = rslab::counts(&r, 0)?.iter().map(|(v, _)| *v as i64).max().unwrap_or(0);
    let next = largest + 1;
    let mut made: Vec<i64> = Vec::new();
    let data: Vec<f32> = src
        .data
        .iter()
        .zip(&inside)
        .zip(&sub)
        .map(|((v, inn), s)| {
            if *inn && s.is_finite() && *s > 0.0 && *s < 1e30 {
                let nv = next + *s as i64 - 1;
                if !made.contains(&nv) {
                    made.push(nv);
                }
                nv as f32
            } else {
                *v
            }
        })
        .collect();
    made.sort_unstable();
    let out = name(p, format!("{}_split{value}", r.name))?;
    let mut res = rasterops::derive(&r, &out, vec![data])?;
    if let (Some(b), Some(srcb)) = (res.bands.get_mut(0), r.bands.first()) {
        b.classes.clone_from(&srcb.classes);
    }
    let mut v = super::imagery::add(s, res, true)?;
    v["name"] = json!(out);
    v["newValues"] = json!(made);
    Ok(v)
}

/// Training pixels from a class raster (`trainingRaster`), used by `raster.classifySupervised`.
pub(crate) fn raster_samples(r: &Raster, bands: &[usize], labels: &Raster, per_class: usize) -> Result<rslab::Samples, String> {
    let on_grid = rasterops::resample_to(labels, 0, r)?;
    rslab::samples_from_labels(r, bands, &on_grid, per_class, 10, |v| class_label(labels, 0, v))
}

/// The training polygons (lon/lat rings) and their classes, for `raster.classifySupervised`.
pub(crate) fn training_polygons(s: &Session, p: &Value) -> Result<Vec<(String, Vec<Vec<rustgis_geom::Coord>>)>, String> {
    let tl = super::imagery::training_name(p)?;
    let l = s
        .map()
        .layer_by_name(tl)
        .filter(|l| l.geometry_type() == GeometryType::Polygon)
        .ok_or_else(|| format!("no polygon layer '{tl}'"))?;
    let fi = l.dataset.field_index(ps(p, "classField").ok_or("classField is required")?).ok_or("no such class field")?;
    let mut polygons = Vec::new();
    for (row, ft) in l.dataset.features.iter().enumerate() {
        let Some(Geometry::Polygon(polys)) = &ft.geometry else { continue };
        let key = l.dataset.value(row, fi).to_string();
        polygons.extend(polys.iter().map(|rings| (key.clone(), rings.clone())));
    }
    Ok(polygons)
}

/// A traced polygon (pixel corners) as GeoJSON coordinates on the raster's grid, in lon/lat.
fn rings_lonlat(r: &Raster, poly: &[Vec<(f64, f64)>], dx: f64, dy: f64) -> Vec<Vec<[f64; 2]>> {
    let tr = r.transformer();
    poly.iter()
        .map(|ring| {
            ring.iter()
                .filter_map(|(c, rr)| tr.to_lonlat(r.transform.to_world(c + dx, rr + dy)))
                .map(|ll| [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7])
                .collect()
        })
        .collect()
}

fn magic_wand(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands = all_bands(p, &r)?;
    let at = rustgis_geom::Coord::new(super::f(p, "lon").ok_or("lon is required")?, super::f(p, "lat").ok_or("lat is required")?);
    let (c, row) = r.pixel_at(at).ok_or("the point is outside the image")?;
    let tolerance = super::f(p, "tolerance").unwrap_or(1.5).clamp(0.01, 20.0);
    let max = uint(p, "maxPixels").map_or(20_000, |v| v as usize).clamp(1, 500_000);
    let (mask, n) = rslab::region_grow(&r, &bands, (c as usize, row as usize), tolerance, max)?;
    let polys = rslab::trace(&mask, r.width as usize, r.height as usize);
    // The largest piece (the region is one: holes are its rings).
    let poly = polys.into_iter().max_by_key(|p| p.first().map_or(0, Vec::len)).ok_or("the region has no outline")?;
    let geometry = json!({"type": "Polygon", "coordinates": rings_lonlat(&r, &poly, 0.0, 0.0)});
    let mut out = json!({"geometry": geometry, "pixels": n, "hectares": n as f64 * rslab::pixel_hectares(&r), "full": n >= max});
    if n >= max {
        s.notify(format!("Magic wand: stopped at {max} pixels: the region may go on (lower the tolerance)"), false);
    }
    if let Some(layer) = ps(p, "addTo") {
        let field = ps(p, "classField").unwrap_or("name");
        let mut q = json!({"layer": layer, "geometry": out["geometry"].clone()});
        if let Some(class) = ps(p, "class") {
            q["attributes"] = json!({field: class});
        }
        out["added"] = s.run("edit.addFeature", &q)?;
    }
    Ok(out)
}

fn to_polygons(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 25_000_000;
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > MOST {
        return Err(format!("{} has {} pixels; this makes polygons of {MOST} at most: resample it first", r.name, w * h));
    }
    let min = uint(p, "minPixels").map_or(1, |v| v as usize).max(1);
    if p.get("segments").and_then(Value::as_bool) == Some(true) || p.get("image").is_some_and(|v| !v.is_null()) {
        return segments_to_polygons(s, p, &r, min);
    }
    let classes = rslab::counts(&r, 0)?;
    let ha = rslab::pixel_hectares(&r);
    let data = r.bands.first().map(|b| b.data.as_slice()).unwrap_or(&[]);
    let mut features = Vec::new();
    let mut small = 0usize;
    for (v, _) in &classes {
        let mask: Vec<bool> = data.iter().map(|x| x == v).collect();
        for poly in rslab::trace(&mask, w, h) {
            // The region's pixels, from its rings' areas (outside less holes).
            let area = |ring: &Vec<(f64, f64)>| ring.windows(2).map(|q| q[0].0 * q[1].1 - q[1].0 * q[0].1).sum::<f64>().abs() / 2.0;
            let px = poly.first().map_or(0.0, area) - poly.iter().skip(1).map(area).sum::<f64>();
            if (px.round() as usize) < min {
                small += 1;
                continue;
            }
            features.push(json!({"type": "Feature", "properties": {"value": v, "class": class_label(&r, 0, *v), "hectares": px * ha},
                "geometry": {"type": "Polygon", "coordinates": rings_lonlat(&r, &poly, 0.0, 0.0)}}));
        }
        if rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
    }
    if small > 0 {
        s.notify(format!("Class map to polygons: {small} region(s) under {min} pixel(s) left out"), false);
    }
    let n = features.len();
    let layer = name(p, format!("{}_polygons", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["polygons"] = json!(n);
    Ok(out)
}

/// The raster's band `band` (1-based) as a mask of line work.
fn line_mask(r: &Raster, p: &Value) -> Result<Vec<bool>, String> {
    let b = uint(p, "band").map_or(1, |v| v as usize).max(1);
    let band = r.bands.get(b - 1).ok_or_else(|| format!("{} has no band {b}", r.name))?;
    let threshold = super::f(p, "threshold");
    let below = p.get("below").and_then(Value::as_bool) == Some(true);
    Ok(band
        .data
        .iter()
        .map(|v| {
            r.is_valid(*v)
                && match threshold {
                    Some(t) if below => f64::from(*v) <= t,
                    Some(t) => f64::from(*v) >= t,
                    None => *v != 0.0,
                }
        })
        .collect())
}

fn to_lines(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 25_000_000;
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > MOST {
        return Err(format!("{} has {} pixels; this traces lines in {MOST} at most: clip or resample it first", r.name, w * h));
    }
    let mut mask = line_mask(&r, p)?;
    let on = mask.iter().filter(|x| **x).count();
    if on == 0 {
        return Err(format!("{} has no cells to trace: set threshold (and below, for dark lines on a light scan)", r.name));
    }
    use rustgis_analysis::vectorize;
    if !vectorize::thin(&mut mask, w, h) {
        return Err(rustgis_analysis::control::CANCELLED.to_string());
    }
    let lines = vectorize::trace(&mask, w, h).ok_or_else(|| rustgis_analysis::control::CANCELLED.to_string())?;
    let min = super::f(p, "minLength").unwrap_or(3.0).max(0.0);
    let tolerance = super::f(p, "simplify").unwrap_or(0.8).clamp(0.0, 1000.0);
    let cell_m = rslab::pixel_hectares(&r).sqrt() * 100.0;
    let tr = r.transformer();
    let mut features = Vec::new();
    let mut short = 0usize;
    for line in &lines {
        let cells = vectorize::length(line);
        if cells < min {
            short += 1;
            continue;
        }
        let pts: Vec<[f64; 2]> = vectorize::simplify(line, tolerance)
            .iter()
            .filter_map(|(c, rr)| tr.to_lonlat(r.transform.to_world(*c, *rr)))
            .map(|ll| [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7])
            .collect();
        if pts.len() < 2 {
            continue;
        }
        features.push(json!({"type": "Feature", "properties": {"length_m": cells * cell_m, "cells": cells.round()},
            "geometry": {"type": "LineString", "coordinates": pts}}));
    }
    if short > 0 {
        s.notify(format!("Raster to lines: {short} line(s) shorter than {min} cell(s) left out"), false);
    }
    if features.is_empty() {
        return Err(format!("no lines in {} as long as {min} cells", r.name));
    }
    let n = features.len();
    let layer = name(p, format!("{}_lines", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["lines"] = json!(n);
    Ok(out)
}

fn to_points(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 25_000_000;
    const POINTS: usize = 1_000_000;
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > MOST {
        return Err(format!("{} has {} pixels; this makes points of {MOST} at most: set every, or resample it first", r.name, w * h));
    }
    let every = uint(p, "every").map_or(1, |v| v as usize).clamp(1, 10_000);
    let skip_zero = p.get("skipZero").and_then(Value::as_bool) == Some(true);
    let tr = r.transformer();
    let mut features = Vec::new();
    let mut cut = false;
    'rows: for row in (0..h).step_by(every) {
        if rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
        for c in (0..w).step_by(every) {
            let i = row * w + c;
            let Some(v) = r.bands.first().and_then(|b| b.data.get(i)).copied() else { continue };
            if !r.is_valid(v) || (skip_zero && v == 0.0) {
                continue;
            }
            if features.len() >= POINTS {
                cut = true;
                break 'rows;
            }
            let Some(ll) = tr.to_lonlat(r.transform.to_world(c as f64 + 0.5, row as f64 + 0.5)) else { continue };
            let mut props = serde_json::Map::new();
            props.insert("value".into(), json!(v));
            for (k, b) in r.bands.iter().enumerate().skip(1) {
                if let Some(x) = b.data.get(i).copied().filter(|x| r.is_valid(*x)) {
                    props.insert(format!("band_{}", k + 1), json!(x));
                }
            }
            features.push(json!({"type": "Feature", "properties": props,
                "geometry": {"type": "Point", "coordinates": [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7]}}));
        }
    }
    if cut {
        s.notify(format!("Raster to points: the first {POINTS} points made; set every to take one cell in n"), false);
    }
    if features.is_empty() {
        return Err(format!("{} has no cells with a value to make points of", r.name));
    }
    let n = features.len();
    let layer = name(p, format!("{}_points", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["points"] = json!(n);
    Ok(out)
}

/// `raster.toPolygons` of segments: every region of every value traced in one pass, with its
/// hectares and, from `image`, its mean of every band.
fn segments_to_polygons(s: &mut Session, p: &Value, r: &Raster, min: usize) -> CmdResult {
    let (w, h) = (r.width as usize, r.height as usize);
    let image = match ps(p, "image") {
        Some(n) => {
            let im = raster_named(s, n)?;
            if im.width != r.width || im.height != r.height || im.transform != r.transform || im.crs != r.crs {
                return Err(format!("{} is not on {}'s grid", im.name, r.name));
            }
            Some(im)
        }
        None => None,
    };
    let data: Vec<f32> =
        r.bands.first().map(|b| b.data.iter().map(|v| if r.is_valid(*v) { *v } else { NODATA }).collect()).unwrap_or_default();
    let polys = rustgis_analysis::rsobjects::trace_values(&data, w, h);
    if rustgis_analysis::control::stop_requested() {
        return Err(rustgis_analysis::control::CANCELLED.to_string());
    }
    // Each value's band means from the image.
    let mut means: std::collections::HashMap<u32, (Vec<f64>, usize)> = std::collections::HashMap::new();
    let mut band_names = Vec::new();
    if let Some(im) = &image {
        band_names =
            im.bands.iter().enumerate().map(|(i, b)| if b.name.is_empty() { format!("band_{}", i + 1) } else { b.name.clone() }).collect();
        for (i, v) in data.iter().enumerate() {
            if *v == NODATA {
                continue;
            }
            let e = means.entry(v.to_bits()).or_insert_with(|| (vec![0.0; im.bands.len()], 0));
            let mut ok = true;
            for (k, b) in im.bands.iter().enumerate() {
                match b.data.get(i).copied().filter(|x| im.is_valid(*x)) {
                    Some(x) => e.0[k] += f64::from(x),
                    None => ok = false,
                }
            }
            if ok {
                e.1 += 1;
            }
        }
    }
    let ha = rslab::pixel_hectares(r);
    let mut features = Vec::with_capacity(polys.len());
    let mut small = 0usize;
    for (v, poly) in &polys {
        let area = |ring: &Vec<(f64, f64)>| ring.windows(2).map(|q| q[0].0 * q[1].1 - q[1].0 * q[0].1).sum::<f64>().abs() / 2.0;
        let px = poly.first().map_or(0.0, area) - poly.iter().skip(1).map(area).sum::<f64>();
        if (px.round() as usize) < min {
            small += 1;
            continue;
        }
        let mut props = serde_json::Map::new();
        props.insert("value".into(), json!(v));
        props.insert("class".into(), json!(class_label(r, 0, *v)));
        props.insert("hectares".into(), json!(px * ha));
        // The outline's length (pixel edges, holes included) and how compact the shape is:
        // 4πA/P², 1 for a circle, about 0.79 for a square, low for a long or ragged one.
        let edges: f64 =
            poly.iter().map(|ring| ring.windows(2).map(|q| (q[1].0 - q[0].0).abs() + (q[1].1 - q[0].1).abs()).sum::<f64>()).sum();
        props.insert("perimeter_m".into(), json!(edges * (ha * 10_000.0).sqrt()));
        props.insert("compactness".into(), json!(if edges > 0.0 { 4.0 * std::f64::consts::PI * px / (edges * edges) } else { 0.0 }));
        if let Some((sum, n)) = means.get(&v.to_bits()).filter(|m| m.1 > 0) {
            for (field, total) in band_names.iter().zip(sum) {
                props.insert(field.clone(), json!(total / *n as f64));
            }
        }
        features.push(json!({"type": "Feature", "properties": props, "geometry": {"type": "Polygon", "coordinates": rings_lonlat(r, poly, 0.0, 0.0)}}));
    }
    if small > 0 {
        s.notify(format!("Segments to polygons: {small} region(s) under {min} pixel(s) left out"), false);
    }
    let n = features.len();
    let layer = name(p, format!("{}_polygons", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["polygons"] = json!(n);
    Ok(out)
}

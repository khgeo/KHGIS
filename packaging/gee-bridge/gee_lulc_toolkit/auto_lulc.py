# -*- coding: utf-8 -*-
"""Fully automated LULC classification (no manual labelling).

This is a distinct method from the six-step manual toolkit: labels come
from ESA WorldCover, a hierarchical Random Forest (water / non-water /
vegetation) is trained on a reference year, and the model is applied to a
target year. Accuracy is measured with a spatial block hold-out and is
reported honestly as agreement with the WorldCover reference, not as
field-validated accuracy.

Everything here builds Earth Engine objects only; it does not touch QGIS,
so the pipeline can be unit-reasoned about without a running QGIS.

Adapted from Sarath's "Optimized Automated LULC Classification" script,
with two deliberate changes agreed up front:
  * train once on the reference year and APPLY to the target year (the
    original re-trained target-year classifiers against reference-year
    labels, which mislabels every pixel that actually changed);
  * the accuracy line is labelled "vs WorldCover reference".
"""

# 7-class scheme this method produces.
AUTO_CLASSES = [
    (0, "Water", "#0000ff"),
    (1, "Vegetation", "#228b22"),
    (2, "Built-up", "#ff0000"),
    (3, "Bare soil", "#d2b48c"),
    (4, "Wetland", "#00ced1"),
    (5, "Cropland", "#ffa500"),
    (6, "Grassland", "#7fff00"),
]
AUTO_CLASS_IDS = [c for c, _n, _h in AUTO_CLASSES]
AUTO_PALETTE = [h.lstrip("#") for _c, _n, h in AUTO_CLASSES]

# WorldCover code -> our class. 10 tree, 20 shrub, 30 grass, 40 crop,
# 50 built, 60 bare, 70 snow, 80 water, 90 herb-wetland, 95 mangrove,
# 100 moss/lichen.
_WC_FROM = [10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 100]
_WC_TO = [1, 1, 6, 5, 2, 3, 3, 0, 4, 4, 1]

_S2_BANDS = ["B2", "B3", "B4", "B5", "B6", "B7", "B8", "B8A", "B11", "B12"]


# ------------------------------------------------------------------ masking
def _mask_s2(image):
    scl = image.select("SCL")
    scl_mask = scl.gte(4).And(scl.lte(7))
    qa = image.select("QA60")
    cloud = 1 << 10
    cirrus = 1 << 11
    qa_mask = qa.bitwiseAnd(cloud).eq(0).And(qa.bitwiseAnd(cirrus).eq(0))
    return (image.updateMask(scl_mask).updateMask(qa_mask)
            .select(_S2_BANDS).divide(10000)
            .copyProperties(image, ["system:time_start"]))


def _add_indices(image):
    ndvi = image.normalizedDifference(["B8", "B4"]).rename("NDVI")
    ndwi = image.normalizedDifference(["B3", "B8"]).rename("NDWI")
    mndwi = image.normalizedDifference(["B3", "B11"]).rename("MNDWI")
    ndbi = image.normalizedDifference(["B11", "B8"]).rename("NDBI")
    ndre = image.normalizedDifference(["B8A", "B5"]).rename("NDRE")
    savi = image.expression(
        "1.5 * ((NIR - RED) / (NIR + RED + 0.5))",
        {"NIR": image.select("B8"), "RED": image.select("B4")}).rename("SAVI")
    evi = image.expression(
        "2.5 * ((NIR - RED) / (NIR + 6 * RED - 7.5 * BLUE + 1))",
        {"NIR": image.select("B8"), "RED": image.select("B4"),
         "BLUE": image.select("B2")}).rename("EVI")
    bsi = image.expression(
        "((SWIR1 + RED) - (NIR + BLUE)) / ((SWIR1 + RED) + (NIR + BLUE))",
        {"SWIR1": image.select("B11"), "RED": image.select("B4"),
         "NIR": image.select("B8"), "BLUE": image.select("B2")}).rename("BSI")
    return image.addBands([ndvi, ndwi, mndwi, ndbi, ndre, savi, evi, bsi])


# --------------------------------------------------------------- composites
def _season(collection, prefix):
    import ee
    base = _S2_BANDS + ["NDVI", "NDWI", "MNDWI", "NDBI",
                        "NDRE", "SAVI", "EVI", "BSI"]
    median = (collection.median().select(base)
              .rename([prefix + "_" + b for b in base]))
    ndvi = collection.select("NDVI")
    extras = [
        ndvi.mean().rename(prefix + "_NDVI_MEAN"),
        ndvi.reduce(ee.Reducer.stdDev()).rename(prefix + "_NDVI_STD"),
        ndvi.reduce(ee.Reducer.percentile([20])).rename(prefix + "_NDVI_P20"),
        ndvi.reduce(ee.Reducer.percentile([80])).rename(prefix + "_NDVI_P80"),
    ]
    p20 = (collection.select(_S2_BANDS).reduce(ee.Reducer.percentile([20]))
           .rename([prefix + "_P20_" + b for b in _S2_BANDS]))
    p80 = (collection.select(_S2_BANDS).reduce(ee.Reducer.percentile([80]))
           .rename([prefix + "_P80_" + b for b in _S2_BANDS]))
    return median.addBands(extras + [p20, p80])


def _s2_collection(aoi, start, end, cloud=80):
    import ee
    return (ee.ImageCollection("COPERNICUS/S2_SR_HARMONIZED")
            .filterBounds(aoi).filterDate(start, end)
            .filter(ee.Filter.lte("CLOUDY_PIXEL_PERCENTAGE", cloud))
            .map(_mask_s2).map(_add_indices))


def _difference(dry, wet, valid_mask, year):
    import ee
    def ch(idx):
        return (wet.select(year + "_WET_" + idx)
                .subtract(dry.select(year + "_DRY_" + idx))
                .rename(year + "_" + idx + "_CHANGE"))
    return ee.Image.cat([ch("NDVI"), ch("NDWI"), ch("MNDWI"),
                         ch("NDRE")]).updateMask(valid_mask)


def _s1(aoi, start, end, prefix):
    import ee
    s1 = (ee.ImageCollection("COPERNICUS/S1_GRD")
          .filterBounds(aoi).filterDate(start, end)
          .filter(ee.Filter.eq("instrumentMode", "IW"))
          .filter(ee.Filter.listContains(
              "transmitterReceiverPolarisation", "VV"))
          .filter(ee.Filter.listContains(
              "transmitterReceiverPolarisation", "VH"))
          .select(["VV", "VH"]))
    vv = s1.median().select("VV").rename(prefix + "_VV")
    vh = s1.median().select("VH").rename(prefix + "_VH")
    diff = vv.subtract(vh).rename(prefix + "_VV_MINUS_VH")
    return ee.Image.cat([vv, vh, diff])


def _lst(aoi, start, end, prefix):
    import ee
    col = (ee.ImageCollection("LANDSAT/LC08/C02/T1_L2")
           .filterBounds(aoi).filterDate(start, end)
           .filter(ee.Filter.lt("CLOUD_COVER", 80))
           .select(["ST_B10", "QA_PIXEL"]))

    def mask_lst(image):
        qa = image.select("QA_PIXEL")
        m = (qa.bitwiseAnd(1 << 3).eq(0)
             .And(qa.bitwiseAnd(1 << 4).eq(0))
             .And(qa.bitwiseAnd(1 << 5).eq(0)))
        return (image.select("ST_B10").updateMask(m)
                .multiply(0.00341802).add(149.0)
                .rename(prefix + "_LST_K"))
    return col.map(mask_lst).median()


def _terrain():
    import ee
    dem = ee.Image("NASA/NASADEM_HGT/001").select("elevation").rename(
        "Elevation")
    slope = ee.Terrain.slope(dem).rename("Slope")
    return dem, slope


def _selected_bands(year):
    """The reduced feature set, mirroring the source script."""
    y = year
    return [
        y + "_DRY_B2", y + "_DRY_B3", y + "_DRY_B4", y + "_DRY_B8",
        y + "_DRY_B11", y + "_DRY_B12",
        y + "_DRY_NDVI", y + "_DRY_NDWI", y + "_DRY_MNDWI", y + "_DRY_NDBI",
        y + "_WET_NDVI", y + "_WET_NDWI", y + "_WET_MNDWI",
        y + "_NDVI_CHANGE", y + "_NDWI_CHANGE", y + "_MNDWI_CHANGE",
        y + "_S1_VV", y + "_S1_VH", y + "_S1_VV_MINUS_VH",
        y + "_LST_K", "Elevation", "Slope",
    ]


def build_features(aoi, year_prefix, year_num, cloud=80):
    """The clipped feature image + its band-name list for one year.

    year_num is the four-digit year as an int; year_prefix is the short tag
    that prefixes every band (e.g. "Y21").
    """
    y = str(year_num)
    dry = _season(_s2_collection(aoi, y + "-01-01", y + "-04-30", cloud),
                  year_prefix + "_DRY")
    wet_raw = _season(_s2_collection(aoi, y + "-05-01", y + "-10-31", cloud),
                      year_prefix + "_WET")
    wet_valid = wet_raw.select(year_prefix + "_WET_NDVI").mask()
    wet = wet_raw.unmask(dry)
    diff = _difference(dry, wet, wet_valid, year_prefix)
    s1 = _s1(aoi, y + "-01-01", y + "-12-31", year_prefix + "_S1")
    lst = _lst(aoi, y + "-01-01", y + "-12-31", year_prefix)
    dem, slope = _terrain()
    complete = (dry.addBands(wet).addBands(diff).addBands(s1)
                .addBands(lst).addBands(dem).addBands(slope).toFloat())
    feats = complete.select(_selected_bands(year_prefix)).clip(aoi)
    return feats, feats.bandNames()


def worldcover_labels(aoi):
    import ee
    wc = ee.ImageCollection("ESA/WorldCover/v200").first().select("Map")
    return wc.remap(_WC_FROM, _WC_TO).rename("class").clip(aoi)


# --------------------------------------------------------------- sampling
def _blocks(block_size_m=2000):
    import ee
    ll = ee.Image.pixelLonLat()
    bx = ll.select("longitude").multiply(111000).divide(block_size_m).floor()
    by = ll.select("latitude").multiply(111000).divide(block_size_m).floor()
    bid = bx.multiply(100000).add(by).rename("block_id")
    return bid.mod(2).eq(0), bid.mod(2).eq(1)   # train, test


def _pure(labels):
    return labels.focalMode(radius=1, units="pixels").eq(labels)


def _stratified(features, labels, mask, pure, aoi, points, seed, scale):
    per = points // len(AUTO_CLASS_IDS)
    img = (features.addBands(labels).updateMask(mask)
           .updateMask(pure).clip(aoi))
    return img.stratifiedSample(
        numPoints=points, classBand="class", classValues=AUTO_CLASS_IDS,
        classPoints=[per] * len(AUTO_CLASS_IDS), region=aoi, scale=scale,
        seed=seed, geometries=False, tileScale=16)


def _rf(seed, trees=80):
    import ee
    return ee.Classifier.smileRandomForest(
        numberOfTrees=trees, variablesPerSplit=6, minLeafPopulation=3,
        bagFraction=0.7, seed=seed)


def _veg_mask(labels):
    return (labels.eq(1).Or(labels.eq(4))
            .Or(labels.eq(5)).Or(labels.eq(6)))


def _distinct_values(sample, prop):
    """Distinct values of a property across a sample (blocking getInfo).

    Returns a list, or None if it could not be determined. Used to detect
    the 'only one class' case before training, which Earth Engine's Random
    Forest rejects.
    """
    try:
        vals = sample.aggregate_array(prop).distinct().getInfo()
        return [int(v) for v in (vals or [])]
    except Exception:                                # noqa: BLE001
        return None


def _train_stage(sample, prop, seed, trees, band_names):
    """A trained RF, or an int constant when the sample has one class.

    Homogeneous AOIs (e.g. an all-forest commune with no water) leave a
    stage with a single class; training an RF on that fails with 'Only one
    class.'. Here we return that class as a constant instead, so the
    cascade still produces a valid map.
    """
    vals = _distinct_values(sample, prop)
    if vals is not None:
        if len(vals) == 0:
            return None                              # no samples at all
        if len(vals) == 1:
            return int(vals[0])                      # single class -> constant
    return _rf(seed, trees).train(
        features=sample, classProperty=prop, inputProperties=band_names)


def train_hierarchical(features, labels, train_blocks, aoi, scale,
                       band_names, trees=80, seed_base=200):
    """Train the three-level RF cascade on the reference year.

    Each stage is either a trained classifier or an int constant (when its
    training sample holds a single class), so a homogeneous AOI no longer
    aborts the whole run.
    """
    import ee
    pure = _pure(labels)

    water_s = _stratified(features, labels, train_blocks, pure, aoi,
                          2800, 101, scale).map(
        lambda f: f.set("target",
                        ee.Number(f.get("class")).eq(0).int()))
    nonwater_s = _stratified(features, labels,
                             train_blocks.And(labels.neq(0)), pure, aoi,
                             3500, 102, scale)
    veg_s = _stratified(features, labels,
                        train_blocks.And(_veg_mask(labels)), pure, aoi,
                        2800, 103, scale)

    water_stage = _train_stage(water_s, "target", seed_base + 1, trees,
                               band_names)
    nonwater_stage = _train_stage(nonwater_s, "class", seed_base + 2, trees,
                                  band_names)
    veg_stage = _train_stage(veg_s, "class", seed_base + 3, trees,
                             band_names)
    return water_stage, nonwater_stage, veg_stage


def _apply_stage(image, stage, fallback):
    """Classify with `stage`, or paint a constant when it is an int / None.

    A constant inherits the image footprint via multiply-by-zero-plus-value,
    so downstream masking and .where() behave exactly as with a classifier.
    """
    const = image.select([0]).multiply(0)
    if stage is None:
        return const.add(int(fallback)).toInt()
    if isinstance(stage, int):
        return const.add(stage).toInt()
    return image.classify(stage)


def classify_hierarchical(image, water_clf, nonwater_clf, veg_clf,
                          out_name="Automated_LULC"):
    """Apply the cascade: non-water base, vegetation refined, water on top.

    Each stage may be a classifier, an int constant, or None (fallbacks:
    water=non-water, non-water=vegetation, vegetation=non-water result).
    """
    water = _apply_stage(image, water_clf, 0).rename("water_binary")
    nonwater = _apply_stage(image, nonwater_clf, 1).rename("nonwater_class")
    if veg_clf is None:
        veg = nonwater
    else:
        veg = _apply_stage(image, veg_clf, 1).rename("vegetation_class")
    is_veg = (nonwater.eq(1).Or(nonwater.eq(4))
              .Or(nonwater.eq(5)).Or(nonwater.eq(6)))
    out = nonwater.where(is_veg, veg)
    out = out.where(water.eq(1), 0)
    return out.rename(out_name)


# --------------------------------------------------------------- accuracy
def spatial_holdout_accuracy(features, labels, prediction, test_blocks,
                             aoi, scale, n_pixels=3000, seed=900):
    """Confusion matrix on the held-out blocks, evaluated against WorldCover.

    Returns a plain dict (already .getInfo()'d) so the caller need not know
    it came from Earth Engine.
    """
    import ee
    val = (features.addBands(labels).addBands(prediction)
           .updateMask(test_blocks).clip(aoi))
    samples = val.sample(region=aoi, scale=scale, numPixels=n_pixels,
                         seed=seed, geometries=False, tileScale=16)
    pred_band = prediction.bandNames().get(0)
    em = samples.errorMatrix("class", ee.String(pred_band), AUTO_CLASS_IDS)
    pa = ee.Array(em.producersAccuracy()).project([0])
    ua = ee.Array(em.consumersAccuracy()).project([1])
    f1 = pa.multiply(ua).multiply(2).divide(pa.add(ua))
    out = ee.Dictionary({
        "n": samples.size(),
        "oa": em.accuracy(),
        "kappa": em.kappa(),
        "pa": em.producersAccuracy(),
        "ua": em.consumersAccuracy(),
        "matrix": em.array(),
        "macro_f1": f1.reduce(ee.Reducer.mean(), [0]).get([0]),
        "balanced": pa.reduce(ee.Reducer.mean(), [0]).get([0]),
    })
    return out.getInfo()


def run_pipeline(aoi, ref_year, target_year, cloud=80, scale=30, trees=80,
                 progress=None):
    """Full pipeline. Returns a dict of EE objects + the accuracy report.

    progress(frac, message) is an optional callback for a QGIS task.
    """
    def _tick(frac, msg):
        if progress:
            progress(frac, msg)

    ref_tag = "Y{}".format(str(ref_year)[-2:])
    tgt_tag = "Y{}".format(str(target_year)[-2:])

    _tick(0.05, "building reference-year features ({})".format(ref_year))
    ref_feats, ref_bands = build_features(aoi, ref_tag, ref_year, cloud)
    labels = worldcover_labels(aoi)

    _tick(0.25, "training classifiers on {}".format(ref_year))
    train_blocks, test_blocks = _blocks()
    water_clf, nonwater_clf, veg_clf = train_hierarchical(
        ref_feats, labels, train_blocks, aoi, scale, ref_bands, trees)

    _tick(0.45, "validating on held-out blocks")
    ref_pred = classify_hierarchical(
        ref_feats, water_clf, nonwater_clf, veg_clf,
        "Automated_LULC_{}".format(ref_year))
    report = spatial_holdout_accuracy(
        ref_feats, labels, ref_pred, test_blocks, aoi, scale)

    if int(target_year) == int(ref_year):
        target_map = ref_pred
    else:
        _tick(0.7, "building target-year features ({})".format(target_year))
        tgt_feats, _tgt_bands = build_features(
            aoi, tgt_tag, target_year, cloud)
        # Apply the SAME reference-year model. The classifier was trained on
        # bands named with the reference tag (Y21_...), so the target bands
        # (Y25_...) must be renamed to match. Both come from _selected_bands
        # in the same order, so this pairs like-for-like feature-by-feature.
        renamed = tgt_feats.rename(_selected_bands(ref_tag))
        target_map = classify_hierarchical(
            renamed, water_clf, nonwater_clf, veg_clf,
            "Automated_LULC_{}".format(target_year))

    _tick(0.9, "finalising")
    return {
        "target_map": target_map.toByte(),
        "labels": labels,
        "report": report,
        "ref_year": ref_year,
        "target_year": target_year,
        "scale": scale,
    }


# ===================================================================
# CHANGE DETECTION  (two dates, one shared model)
# ===================================================================
#
# The guiding principle: TRAIN THE CLASSIFIER ONCE, APPLY IT TO BOTH
# DATES. If each date were classified by its own independently trained
# model, the two maps would disagree wherever the models disagree -
# and that disagreement would masquerade as land-cover change. Training
# a single hierarchical RF on the WorldCover reference year and running
# that same model over both dates means a pixel only changes class when
# its imagery genuinely changed, so the transition matrix reflects real
# change, not classifier noise.

def _classify_year(aoi, year, ref_tag, ref_bands, water_clf, nonwater_clf,
                   veg_clf, cloud, ref_year, ref_feats):
    """LULC byte image for one year using the shared reference-year model."""
    if int(year) == int(ref_year):
        feats = ref_feats
    else:
        tag = "Y{}".format(str(year)[-2:])
        f, _b = build_features(aoi, tag, year, cloud)
        # rename to the reference tag so band names match the trained model
        feats = f.rename(_selected_bands(ref_tag))
    return classify_hierarchical(
        feats, water_clf, nonwater_clf, veg_clf,
        "LULC_{}".format(year)).toByte()


def transition_matrix(map_a, map_b, aoi, scale, class_ids=None):
    """7x7 from->to area matrix in hectares, as a plain Python list.

    Encodes each pixel as from*10 + to (classes are 0..6, so the code is
    unique) and sums pixel area grouped by that code. Only pixels valid in
    BOTH years contribute, which is exactly what a change analysis wants.
    """
    import ee
    ids = class_ids or AUTO_CLASS_IDS
    coded = map_a.multiply(10).add(map_b).rename("trans").toInt()
    area_ha = ee.Image.pixelArea().divide(10000.0)
    img = area_ha.addBands(coded)
    res = img.reduceRegion(
        reducer=ee.Reducer.sum().group(groupField=1, groupName="trans"),
        geometry=aoi, scale=scale, maxPixels=1e13, bestEffort=True,
        tileScale=16).getInfo()
    n = len(ids)
    mat = [[0.0] * n for _ in range(n)]
    for g in (res.get("groups") or []):
        code = int(g.get("trans", -1))
        ha = float(g.get("sum", 0.0) or 0.0)
        a, b = code // 10, code % 10
        if a in ids and b in ids:
            mat[ids.index(a)][ids.index(b)] = ha
    return mat


def change_coded_map(map_a, map_b):
    """from*10+to image, masked to CHANGED pixels only (for display/export).

    Also returns the 'to' class on changed pixels, which answers
    'what did it become' when styled with the class palette.
    """
    coded = map_a.multiply(10).add(map_b).rename("transition").toInt()
    changed = map_a.neq(map_b)
    to_on_change = map_b.updateMask(changed).rename("to_class").toByte()
    return coded.updateMask(changed), to_on_change


def summarize_change(matrix, class_defs=None):
    """Turn a transition matrix into headline numbers.

    Returns a dict with per-class area at each date, gains, losses, net
    change, and the single largest transitions - the things a change report
    actually reports.
    """
    defs = class_defs or AUTO_CLASSES
    names = [n for _c, n, _h in defs]
    n = len(names)
    from_tot = [sum(matrix[i][j] for j in range(n)) for i in range(n)]
    to_tot = [sum(matrix[i][j] for i in range(n)) for j in range(n)]
    persist = [matrix[i][i] for i in range(n)]
    gain = [to_tot[j] - persist[j] for j in range(n)]       # came from elsewhere
    loss = [from_tot[i] - persist[i] for i in range(n)]     # went elsewhere
    net = [to_tot[j] - from_tot[j] for j in range(n)]
    flows = []
    for i in range(n):
        for j in range(n):
            if i != j and matrix[i][j] > 0:
                flows.append((names[i], names[j], matrix[i][j]))
    flows.sort(key=lambda t: -t[2])
    total = sum(from_tot)
    changed = total - sum(persist)
    return {
        "names": names,
        "area_from": from_tot, "area_to": to_tot,
        "persist": persist, "gain": gain, "loss": loss, "net": net,
        "top_flows": flows[:12],
        "total_ha": total, "changed_ha": changed,
        "changed_pct": (100.0 * changed / total) if total else 0.0,
    }


def run_change_pipeline(aoi, year_a, year_b, cloud=80, scale=30, trees=80,
                        ref_year=2021, progress=None):
    """Classify two dates with one shared model and cross-tabulate change.

    Returns EE objects (the two maps, the change map) plus already-computed
    results (transition matrix, change summary, model accuracy).
    """
    def _tick(frac, msg):
        if progress:
            progress(frac, msg)

    ref_tag = "Y{}".format(str(ref_year)[-2:])
    _tick(0.05, "building reference features ({})".format(ref_year))
    ref_feats, ref_bands = build_features(aoi, ref_tag, ref_year, cloud)
    labels = worldcover_labels(aoi)

    _tick(0.20, "training one shared model on {}".format(ref_year))
    train_blocks, test_blocks = _blocks()
    water_clf, nonwater_clf, veg_clf = train_hierarchical(
        ref_feats, labels, train_blocks, aoi, scale, ref_bands, trees)

    _tick(0.35, "checking model accuracy vs WorldCover")
    ref_pred = classify_hierarchical(
        ref_feats, water_clf, nonwater_clf, veg_clf, "ref_pred")
    report = spatial_holdout_accuracy(
        ref_feats, labels, ref_pred, test_blocks, aoi, scale)

    _tick(0.55, "classifying {}".format(year_a))
    map_a = _classify_year(aoi, year_a, ref_tag, ref_bands, water_clf,
                           nonwater_clf, veg_clf, cloud, ref_year, ref_feats)
    _tick(0.70, "classifying {}".format(year_b))
    map_b = _classify_year(aoi, year_b, ref_tag, ref_bands, water_clf,
                           nonwater_clf, veg_clf, cloud, ref_year, ref_feats)

    _tick(0.82, "cross-tabulating change")
    matrix = transition_matrix(map_a, map_b, aoi, scale)
    summary = summarize_change(matrix)
    coded, to_on_change = change_coded_map(map_a, map_b)

    _tick(0.95, "finalising")
    return {
        "map_a": map_a, "map_b": map_b,
        "change_coded": coded, "change_to": to_on_change,
        "matrix": matrix, "summary": summary, "report": report,
        "year_a": year_a, "year_b": year_b, "scale": scale,
    }


# ------------------------------------------------------------- true colour
# Sentinel-2 SR true-colour vis (reflectance already /10000 in _mask_s2).
TRUECOLOR_VIS = {"bands": ["B4", "B3", "B2"],
                 "min": 0.02, "max": 0.30, "gamma": 1.2}


def truecolor_image(aoi, year, cloud=80):
    """Whole-year Sentinel-2 true-colour median (R=B4,G=B3,B=B2), clipped."""
    col = _s2_collection(aoi, "{}-01-01".format(year), "{}-12-31".format(year),
                         cloud)
    return col.select(["B4", "B3", "B2"]).median().clip(aoi)

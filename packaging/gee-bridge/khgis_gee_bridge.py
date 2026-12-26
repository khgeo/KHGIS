#!/usr/bin/env python3
"""KHGIS GEE bridge: the GEE LULC Toolkit's Earth Engine work, for KHGIS's GEE LULC panel.

KHGIS (desktop or browser) posts a tool and its parameters; this service builds the Earth Engine
objects with the toolkit's own code (gee_lulc_toolkit/gee_utils.py and auto_lulc.py, unchanged),
runs them on Earth Engine and answers with JSON: tables, accuracy, points, and links to the
GeoTIFFs Earth Engine made (fetched back through /proxy, so a browser can read them).

    python khgis_gee_bridge.py --project gee-geotech          # on this computer
    PORT=8080 EE_PROJECT=gee-geotech python khgis_gee_bridge.py  # Cloud Run (see README.md)

Earth Engine credentials: on this computer, `earthengine authenticate` once; on Cloud Run, the
service's own account (registered for Earth Engine on the project). Nothing is kept between
requests.

GPL-2.0-or-later, like the toolkit it runs. It is a separate program from KHGIS (Apache-2.0).
"""

import argparse
import base64
import json
import math
import os
import re
import sys
import threading
import traceback
import types
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

BRIDGE_VERSION = 3
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


# --------------------------------------------------------------- the toolkit, without QGIS
class _Anything:
    """Stands in for every QGIS class and value gee_utils names at import; the functions the
    bridge calls never use them."""

    def __init__(self, *a, **k):
        pass

    def __call__(self, *a, **k):
        return _Anything()

    def __getattr__(self, name):
        return _Anything()

    def value(self, key, default=None, type=None):  # QSettings().value(...)
        return os.environ.get("EE_PROJECT", "") if "project" in key else default


def _stub_qgis():
    for name in ("qgis", "qgis.core", "qgis.gui", "qgis.PyQt", "qgis.PyQt.QtCore", "qgis.PyQt.QtGui", "qgis.PyQt.QtWidgets"):
        mod = types.ModuleType(name)
        mod.__getattr__ = lambda attr: _Anything  # noqa: E731 (module-level __getattr__)
        sys.modules.setdefault(name, mod)


_stub_qgis()
from gee_lulc_toolkit import auto_lulc as al  # noqa: E402
from gee_lulc_toolkit import gee_utils as gu  # noqa: E402

_ee = None
_creds = None
_ee_lock = threading.Lock()


def ee():
    """Earth Engine, initialised once: the service account on Cloud Run, the user's own
    credentials (`earthengine authenticate`) on a computer."""
    global _ee, _creds
    with _ee_lock:
        if _ee is None:
            import ee as e
            project = os.environ.get("EE_PROJECT") or None
            try:
                import google.auth
                creds, default_project = google.auth.default(
                    scopes=["https://www.googleapis.com/auth/earthengine", "https://www.googleapis.com/auth/cloud-platform"])
                e.Initialize(creds, project=project or default_project)
                _creds = creds
            except Exception:  # noqa: BLE001 - fall back to the user's saved credentials
                e.Initialize(project=project)
                _creds = e.data.get_persistent_credentials()
            _ee = e
        return _ee


class Refused(Exception):
    """A request this bridge can't do, said to the user as it is."""


# --------------------------------------------------------------- parameters
def flat(g):
    """A GeoJSON geometry with x and y only: Earth Engine refuses coordinates that carry a
    height or measure (boundary files often do)."""
    def xy(c):
        if isinstance(c, (list, tuple)) and c and all(isinstance(v, (int, float)) for v in c):
            return [c[0], c[1]] if len(c) >= 2 else c
        if isinstance(c, (list, tuple)):
            return [xy(v) for v in c]
        return c
    if g.get("type") == "GeometryCollection":
        return {"type": "GeometryCollection", "geometries": [flat(x) for x in g.get("geometries") or [] if isinstance(x, dict)]}
    return {"type": g.get("type"), "coordinates": xy(g.get("coordinates"))}


def _aoi(p):
    g = p.get("aoi")
    if isinstance(g, dict) and g.get("type") == "Feature":
        g = g.get("geometry")
    if not isinstance(g, dict) or "type" not in g:
        raise Refused("aoi is the study area: a GeoJSON geometry in degrees")
    return ee().Geometry(flat(g), "EPSG:4326", False)


def _num(p, key, default, lo, hi):
    v = p.get(key, default)
    try:
        v = float(v)
    except (TypeError, ValueError):
        raise Refused("{} is a number".format(key)) from None
    if not (lo <= v <= hi) or math.isnan(v):
        raise Refused("{} is {} to {}".format(key, lo, hi))
    return v


SENSORS = ("S2", "L8", "L9", "L89", "S1", "FUSION", "EMBED")


def build_stack(p):
    """The toolkit's Tool 1 stack: a composite with its indices and extras, as loader_dialog's
    build_stack makes it. Returns (stack, aoi, scale, kind)."""
    e = ee()
    aoi = _aoi(p)
    sensor = p.get("sensor", "S2")
    if sensor not in SENSORS:
        raise Refused("sensor is one of " + ", ".join(SENSORS))
    start, end = str(p.get("start", "")), str(p.get("end", ""))
    if sensor != "EMBED" and (len(start) != 10 or len(end) != 10 or start >= end):
        raise Refused("start and end are dates (YYYY-MM-DD), start first")
    cloud = _num(p, "cloud", 30, 0, 100)
    method = p.get("method", "Median")
    if method not in ("Median", "Mean", "Min", "Max"):
        raise Refused("method is Median, Mean, Min or Max")
    indices = [n for n in p.get("indices", []) if n in gu.OPTICAL_INDICES + gu.S2_ONLY_INDICES]
    sar = [n for n in p.get("sarIndices", []) if n in gu.SAR_INDICES]

    def temporal(stack, col, base):
        if p.get("percentiles"):
            stack = gu.add_percentile_bands(stack, col, base)
        if p.get("std"):
            stack = gu.add_std_bands(stack, col, base)
        if p.get("ndviTemporal"):
            stack = gu.add_temporal_ndvi(stack, col)
        return stack

    kind = "optical"
    if sensor in ("S2", "L8", "L9", "L89"):
        base = gu.S2_BASE if sensor == "S2" else gu.LS_BASE
        col, scale = gu.optical_collection(sensor, aoi, start, end, cloud)
        if col.size().getInfo() == 0:
            raise Refused("no clear images of the area between {} and {}: widen the dates or allow more cloud".format(start, end))
        names = [n for n in indices if sensor == "S2" or n not in gu.S2_ONLY_INDICES]
        stack = temporal(gu.add_optical_indices(gu.composite(col, method), names, sensor), col, base)
    elif sensor == "S1":
        col, scale = gu.s1_collection(aoi, start, end)
        if col.size().getInfo() == 0:
            raise Refused("no Sentinel-1 images of the area between {} and {}".format(start, end))
        stack, kind = gu.add_sar_indices(gu.composite(col, method), sar), "sar"
    elif sensor == "FUSION":
        col2, scale = gu.optical_collection("S2", aoi, start, end, cloud)
        opt = temporal(gu.add_optical_indices(gu.composite(col2, method), indices, "S2"), col2, gu.S2_BASE)
        col1, _ = gu.s1_collection(aoi, start, end)
        stack, kind = opt.addBands(gu.add_sar_indices(gu.composite(col1, method), sar)), "fusion"
    else:
        year = int(_num(p, "year", 2024, 2017, 2100))
        stack, size = gu.embedding_image(aoi, year)
        if size.getInfo() == 0:
            raise Refused("no Satellite Embedding image for {} here: it starts in 2017, and the newest year may not be out yet".format(year))
        scale, kind = 10, "embedding"
    if p.get("lst") and kind != "embedding":
        stack = stack.addBands(gu.landsat_lst(aoi, start, end))
    if p.get("terrain"):
        stack = stack.addBands(gu.terrain_bands())
    if p.get("important") and kind != "embedding":
        stack = gu.select_important_bands(stack)
    return stack.clip(aoi).toFloat(), aoi, int(p.get("scale") or scale), kind


# Earth Engine's limit for one download, and the share of it aimed at.
EE_DOWNLOAD_LIMIT = 50331648
AIM = 0.8


def download_scale(box_m2, n_bands, bytes_per_cell, native):
    """The finest scale (m), no finer than `native`, at which `n_bands` bands of
    `bytes_per_cell` bytes over a box of `box_m2` square metres fit the download limit."""
    needed = math.sqrt(max(box_m2, 1.0) * n_bands * bytes_per_cell / (EE_DOWNLOAD_LIMIT * AIM))
    return max(int(native), int(math.ceil(needed)))


def scale_after_refusal(message, scale):
    """The scale to try after Earth Engine refused a download as too large ("Total request size
    (N bytes) must be less than or equal to M bytes"), from the sizes it said; None for any
    other refusal."""
    import re
    m = re.search(r"Total request size \((\d+) bytes\).*?(\d+) bytes", message)
    if not m:
        return None
    size, limit = int(m.group(1)), int(m.group(2))
    return int(math.ceil(scale * math.sqrt(size / (limit * AIM))))


def _download(image, aoi, scale, n_bands, name, byte=False):
    """A GeoTIFF of `image` over the area: its Earth Engine link and the scale it was made at
    (coarser than asked when the file would be over Earth Engine's download limit). The file is
    the area's box, so the box sizes it; bands go as 32-bit floats (indices are 64-bit otherwise)."""
    if not byte:
        image = image.toFloat()
    box = aoi.bounds(1).area(1).getInfo()
    fit = download_scale(box, n_bands, 1 if byte else 4, scale)
    url = None
    for _ in range(4):
        try:
            url = gu._retry(lambda: image.getDownloadURL({"region": aoi, "scale": fit, "format": "GEO_TIFF", "filePerBand": False}))
            break
        except Exception as e:  # Earth Engine's own refusal, its sizes said
            again = scale_after_refusal(str(e), fit)
            if again is None or again <= fit:
                raise
            fit = again
    if url is None:
        raise Refused("{}: too large to download even at {} m: choose a smaller area".format(name, fit))
    out = {"name": name, "url": url, "scale": fit}
    if fit > scale:
        out["note"] = "{}: downloaded at {} m, not {} m, to stay under Earth Engine's download limit (the classification itself runs at {} m)".format(name, fit, scale, scale)
    return out


def _tiles(image, vis, name):
    """The image as a map tile layer, as the toolkit adds it to QGIS (gee_utils.add_ee_image_layer):
    Earth Engine draws each tile asked for, at the map's scale, so a district shows at full
    resolution with no download limit. Its address lasts some hours; the downloaded file is the
    copy kept."""
    m = gu._retry(lambda: image.getMapId(vis))
    return {"name": name, "url": m["tile_fetcher"].url_format}


def stack_vis(kind):
    """The toolkit's look for a stack (loader_dialog): true colour, radar VV/VH, or the
    embedding's A01/A16/A09."""
    if kind == "sar":
        return {"bands": ["VV", "VH", "VV"], "min": -25, "max": 0}
    if kind == "embedding":
        return {"bands": ["A01", "A16", "A09"], "min": -0.3, "max": 0.3}
    return {"bands": ["red", "green", "blue"], "min": 0.02, "max": 0.35, "gamma": 1.4}


def class_vis(colors):
    """A class map's look: each code its colour (`colors`, {code: "#rrggbb"}), codes between
    them grey."""
    codes = sorted(int(c) for c in colors)
    lo, hi = codes[0], codes[-1]
    pal = [str(colors.get(str(c), colors.get(c, "#9e9e9e"))).lstrip("#") for c in range(lo, hi + 1)]
    return {"min": lo, "max": hi, "palette": pal}


CLUSTER_PALETTE = ["e6194b", "3cb44b", "ffe119", "4363d8", "f58231", "911eb4", "46f0f0", "f032e6", "bcf60c", "fabebe",
                   "008080", "e6beff", "9a6324", "fffac8", "800000", "aaffc3", "808000", "ffd8b1", "000075", "808080"]


def _file(image, aoi, scale, n_bands, name, notes, byte=False):
    """[_download], or nothing and why in `notes`: the tile layer shows the result anyway."""
    try:
        return [_download(image, aoi, scale, n_bands, name, byte=byte)]
    except Refused as e:
        notes.append(str(e))
    except Exception as e:  # noqa: BLE001 - Earth Engine's refusal, said
        notes.append("{}: no file to download ({}); its map layer shows it".format(name, explain(e)))
    return []


# --------------------------------------------------------------- the tools
def tool_stack(p):
    stack, aoi, scale, kind = build_stack(p)
    bands = stack.bandNames().getInfo()
    name = p.get("name") or "GEE stack"
    notes = []
    tiles = [_tiles(stack.clip(aoi), stack_vis(kind), name)]
    files = _file(stack, aoi, scale, len(bands), name, notes)
    return {"bands": bands, "scale": scale, "kind": kind, "files": files, "tiles": tiles, "notes": notes,
            "areaHa": aoi.area(1).getInfo() / 1e4}


def allocate(n_target, weights, min_per_class, equal=False):
    """Points per stratum: the toolkit's allocation (sampling_dialog.allocate): equal or in
    proportion to area, largest-remainder rounding, each stratum raised to the minimum."""
    k = len(weights)
    if k == 0:
        return [], "No strata found."
    if equal:
        base, rem = n_target // k, n_target - (n_target // k) * k
        raw = [base + (1 if i < rem else 0) for i in range(k)]
    else:
        total_w = float(sum(weights)) or 1.0
        exact = [n_target * w / total_w for w in weights]
        raw = [int(math.floor(v)) for v in exact]
        for i in sorted(range(k), key=lambda i: exact[i] - raw[i], reverse=True)[: max(0, n_target - sum(raw))]:
            raw[i] += 1
    pts = [max(min_per_class, v) for v in raw]
    lifted = sum(1 for a, b in zip(raw, pts) if b > a)
    note = "Cochran n = {} -> allocated {} across {} strata".format(n_target, sum(raw), k)
    note += ("; {} stratum/strata raised to the {}-point minimum -> {} requested".format(lifted, min_per_class, sum(pts))
             if lifted else " -> {} requested".format(sum(pts)))
    return pts, note


def cochran(expected, margin, z=1.96):
    """Cochran's sample size for an expected accuracy and margin of error."""
    return int(math.ceil(z * z * expected * (1 - expected) / (margin * margin)))


def tool_samples(p):
    """The toolkit's Tool 2: points stratified by ESA WorldCover (or simple random), a share of
    them for training and the rest for validation."""
    e = ee()
    aoi = _aoi(p)
    n = int(p.get("n") or cochran(_num(p, "expected", 0.85, 0.5, 0.99), _num(p, "margin", 0.05, 0.01, 0.2)))
    n = max(10, min(n, 5000))
    min_pc = int(_num(p, "minPerClass", 30, 0, 500))
    train = _num(p, "trainShare", 0.7, 0.1, 0.9)
    area_km2 = aoi.area(1).getInfo() / 1e6
    scale = 10 if area_km2 <= 2000 else 100
    note, short = "", []
    if p.get("method", "worldcover") == "random":
        pts = e.FeatureCollection.randomPoints(region=aoi, points=n, seed=42)
        feats = pts.getInfo().get("features", [])
        rows = [(f["geometry"]["coordinates"], None) for f in feats]
        note = "{} random points".format(len(rows))
    else:
        wc = gu.worldcover_image()
        hist = wc.reduceRegion(reducer=e.Reducer.frequencyHistogram(), geometry=aoi, scale=max(scale, 50),
                               maxPixels=1e13, bestEffort=True).get("Map").getInfo() or {}
        hist = {int(float(k)): v for k, v in hist.items()}
        classes = sorted(hist)
        if not classes:
            raise Refused("WorldCover has no pixels inside this area")
        per, note = allocate(n, [hist[c] for c in classes], min_pc, equal=p.get("allocation") == "equal")
        sample = wc.stratifiedSample(numPoints=max(1, min_pc), classBand="Map", region=aoi, scale=scale, seed=42,
                                     geometries=True, classValues=classes, classPoints=per)
        feats = sample.getInfo().get("features", [])
        rows = [(f["geometry"]["coordinates"], int(f["properties"].get("Map", 0))) for f in feats]
        made = {}
        for _, c in rows:
            made[c] = made.get(c, 0) + 1
        short = ["{} {}/{}".format(gu.WC_LABELS.get(c, c), made.get(c, 0), r) for c, r in zip(classes, per) if made.get(c, 0) < r]
    if not rows:
        raise Refused("Earth Engine returned no points")
    import random
    rng = random.Random(42)
    rng.shuffle(rows)
    n_train = int(round(len(rows) * train))
    features = []
    for i, ((x, y), code) in enumerate(rows):
        props = {"point_id": i + 1, "use": "train" if i < n_train else "valid", "class_code": None, "class_name": None}
        if code is not None:
            props["wc_code"] = code
            props["wc_hint"] = gu.WC_LABELS.get(code, str(code))
        features.append({"type": "Feature", "properties": props, "geometry": {"type": "Point", "coordinates": [x, y]}})
    return {"points": {"type": "FeatureCollection", "features": features}, "note": note, "short": short,
            "train": n_train, "valid": len(rows) - n_train}


def _labelled(p, field="class_code"):
    """The labelled points as an Earth Engine collection: (all, train, valid, count)."""
    e = ee()
    fc = p.get("points") or {}
    feats = []
    for f in fc.get("features", []):
        pr = f.get("properties") or {}
        g = f.get("geometry") or {}
        try:
            code = int(pr.get(field))
        except (TypeError, ValueError):
            continue
        if code <= 0 or g.get("type") != "Point":
            continue
        x, y = g["coordinates"][:2]
        feats.append(e.Feature(e.Geometry.Point([x, y]), {"class_code": code, "point_id": int(pr.get("point_id") or 0),
                                                          "use": str(pr.get("use") or "train")}))
    allf = e.FeatureCollection(feats)
    return allf, allf.filter(e.Filter.eq("use", "train")), allf.filter(e.Filter.eq("use", "valid")), len(feats)


def _post_process(classified, aoi, scale, post):
    """The toolkit's cartographic cleaning (classify_dialog._post_process)."""
    notes = []
    if post.get("majority"):
        classified = classified.focal_mode(1, "square", "pixels")
        notes.append("3x3 majority filter")
    mmu = float(post.get("mmuHa") or 0)
    if mmu > 0:
        px = int(round(mmu * 10000.0 / (scale * scale)))
        if px > 1:
            patch = classified.connectedPixelCount(px + 1, True)
            classified = classified.where(patch.lt(px), classified.focal_mode(2, "square", "pixels"))
            notes.append("MMU {} ha (< {} px replaced by mode)".format(mmu, px))
    if post.get("fill"):
        single = classified.connectedPixelCount(2, True).eq(1)
        classified = classified.where(single, classified.focal_mode(1, "square", "pixels"))
        notes.append("single-pixel holes filled")
    for _ in range(int(post.get("smooth") or 0)):
        classified = classified.focal_mode(1, "circle", "pixels")
    if post.get("smooth"):
        notes.append("{} boundary smoothing pass(es)".format(int(post["smooth"])))
    return classified.clip(aoi).toByte(), notes


def olofsson(matrix, groups):
    """Area-adjusted accuracy and areas with 95% intervals, Olofsson et al. (2014), as the
    toolkit's report computes them. `matrix` rows are reference, columns map (Earth Engine's)."""
    area = {int(g["class_code"]): float(g["sum"]) for g in groups}
    codes = [c for c in sorted(area) if 0 < c < len(matrix) and area[c] > 0]
    if len(codes) < 2:
        return None
    a_tot = sum(area[c] for c in codes)
    n = {i: {j: float(matrix[j][i]) for j in codes} for i in codes}
    n_row = {i: sum(n[i].values()) for i in codes}
    if any(n_row[i] < 2 for i in codes):
        return {"skipped": "a mapped class has fewer than 2 validation points"}
    w = {i: area[i] / a_tot for i in codes}
    pij = {i: {j: w[i] * n[i][j] / n_row[i] for j in codes} for i in codes}
    p_col = {j: sum(pij[i][j] for i in codes) for j in codes}
    p_row = {i: sum(pij[i][j] for j in codes) for i in codes}
    rows = []
    for j in codes:
        se = math.sqrt(sum((w[i] ** 2) * (n[i][j] / n_row[i]) * (1.0 - n[i][j] / n_row[i]) / (n_row[i] - 1.0) for i in codes))
        rows.append({"class": j, "pa": pij[j][j] / p_col[j] if p_col[j] > 0 else 0.0,
                     "ua": pij[j][j] / p_row[j] if p_row[j] > 0 else 0.0,
                     "areaHa": a_tot * p_col[j], "ciHa": 1.96 * se * a_tot, "mappedHa": area[j]})
    return {"oa": sum(pij[i][i] for i in codes), "rows": rows}


def tool_classify(p):
    """The toolkit's Tool 4: supervised (Random Forest, Gradient Tree Boost, CART, SVM) or
    unsupervised (K-Means, X-Means, Cascade K-Means, LVQ), the map cleaned and its accuracy."""
    e = ee()
    stack, aoi, scale, _kind = build_stack(p.get("stack") or {})
    scale = int(p.get("scale") or scale)
    name = p.get("name") or "LULC"
    if p.get("mode") == "unsupervised":
        k = int(_num(p, "clusters", 8, 2, 30))
        algo = p.get("algorithm") or "K-Means (wekaKMeans)"
        img = gu.unsupervised_classify(stack, aoi, n_clusters=k, scale=scale, algorithm=algo)
        notes = []
        tiles = [_tiles(img, {"min": 0, "max": k - 1, "palette": CLUSTER_PALETTE[:k]}, name)]
        return {"files": _file(img, aoi, scale, 1, name, notes, byte=True), "tiles": tiles, "notes": notes, "clusters": k, "algorithm": algo}
    _all, train, valid, labelled = _labelled(p)
    if labelled < 20:
        raise Refused("only {} labelled points: label at least about 20, across your classes, then classify".format(labelled))
    n_train, n_valid = train.size().getInfo(), valid.size().getInfo()
    if n_train < 10 or n_valid < 10:
        raise Refused("the train/validation split is uneven (train {}, valid {}): every point needs use = train or valid".format(n_train, n_valid))
    bands = stack.bandNames()
    t_samples = stack.sampleRegions(collection=train, properties=["class_code"], scale=scale, tileScale=4, geometries=False)
    v_samples = stack.sampleRegions(collection=valid, properties=["class_code"], scale=scale, tileScale=4, geometries=False)
    if t_samples.size().getInfo() == 0:
        raise Refused("none of the training points has image values: they're outside the image, or on cloud or no data")
    clf_name = p.get("classifier") or "Random Forest"
    if clf_name not in gu.CLASSIFIERS:
        raise Refused("classifier is one of " + ", ".join(gu.CLASSIFIERS))
    trees = int(_num(p, "trees", 300, 10, 1000))
    comparison = None
    if p.get("compare"):
        comp = {}
        for c in gu.CLASSIFIERS:
            em = v_samples.classify(gu.make_classifier(c, trees).train(t_samples, "class_code", bands)).errorMatrix("class_code", "classification")
            comp[c] = e.Dictionary({"oa": em.accuracy(), "kappa": em.kappa()})
        comparison = e.Dictionary(comp).getInfo()
    clf = gu.make_classifier(clf_name, trees).train(t_samples, "class_code", bands)
    classified, notes = _post_process(stack.classify(clf).clip(aoi).toByte(), aoi, scale, p.get("post") or {})
    vmap = classified.rename("classification").sampleRegions(collection=valid, properties=["class_code", "point_id"],
                                                               scale=scale, tileScale=4, geometries=False)
    em = vmap.errorMatrix("class_code", "classification")
    areas = e.Image.pixelArea().divide(10000).addBands(classified).reduceRegion(
        reducer=e.Reducer.sum().group(1, "class_code"), geometry=aoi, scale=scale, maxPixels=1e13, bestEffort=True)
    mism = vmap.filter(e.Filter.notEquals(leftField="class_code", rightField="classification"))
    r = e.Dictionary({"matrix": em.array(), "oa": em.accuracy(), "kappa": em.kappa(), "pa": em.producersAccuracy(),
                      "ua": em.consumersAccuracy(), "areas": areas,
                      "importance": e.Dictionary(clf.explain()).get("importance", e.Dictionary({}))}).getInfo()
    try:
        mm = [(int(f["properties"].get("point_id", -1)), int(f["properties"].get("class_code", 0)), int(f["properties"].get("classification", 0)))
              for f in mism.getInfo().get("features", [])]
    except Exception:  # noqa: BLE001 - the list of mistakes is extra
        mm = []
    groups = (r.get("areas") or {}).get("groups", [])
    notes = []
    colors = p.get("colors") if isinstance(p.get("colors"), dict) and p.get("colors") else {str(c): h for c, _n, h in gu.LULC_CLASSES}
    tiles = [_tiles(classified, class_vis(colors), name)]
    files = _file(classified, aoi, scale, 1, name, notes, byte=True)
    return {"files": files, "tiles": tiles, "notes": notes, "classifier": clf_name, "train": n_train, "valid": n_valid,
            "matrix": r.get("matrix"), "oa": r.get("oa"), "kappa": r.get("kappa"), "pa": r.get("pa"), "ua": r.get("ua"),
            "areas": {str(int(g["class_code"])): g["sum"] for g in groups}, "importance": r.get("importance"),
            "olofsson": olofsson(r.get("matrix") or [], groups), "comparison": comparison, "post": notes, "mismatches": mm}


def _det_inv(m):
    """Determinant and inverse of a small square matrix (Gauss-Jordan with partial pivoting);
    the inverse is None when it is singular."""
    k = len(m)
    a = [row[:] + [1.0 if i == j else 0.0 for j in range(k)] for i, row in enumerate(m)]
    det = 1.0
    for c in range(k):
        piv = max(range(c, k), key=lambda r: abs(a[r][c]))
        if abs(a[piv][c]) < 1e-15:
            return 0.0, None
        if piv != c:
            a[c], a[piv] = a[piv], a[c]
            det = -det
        det *= a[c][c]
        d = a[c][c]
        a[c] = [v / d for v in a[c]]
        for r in range(k):
            if r != c and a[r][c] != 0.0:
                f = a[r][c]
                a[r] = [v - f * w for v, w in zip(a[r], a[c])]
    return det, [row[k:] for row in a]


def jeffries_matusita(m1, s1, m2, s2):
    """Jeffries-Matusita distance (0 to 2) between two classes' means and covariances, as the
    toolkit's signatures dialog computes it (Bhattacharyya distance B; JM = 2(1 - e^-B))."""
    k = len(m1)
    sm = [[(s1[i][j] + s2[i][j]) / 2.0 for j in range(k)] for i in range(k)]
    det_m, inv = _det_inv(sm)
    if inv is None:
        return None
    d = [m1[i] - m2[i] for i in range(k)]
    a = 0.125 * sum(d[i] * inv[i][j] * d[j] for i in range(k) for j in range(k))
    det1, _ = _det_inv(s1)
    det2, _ = _det_inv(s2)
    denom = math.sqrt(abs(det1 * det2)) or 1e-12
    b = 0.5 * math.log(abs(det_m) / denom) if det_m > 0 else 0.0
    return 2.0 * (1.0 - math.exp(-(a + b)))


def signatures(data):
    """Each class's mean, covariance and count, from sampled point values (rows of band values
    with their class)."""
    bands = sorted({k for f in data for k in f if k != "cls"})
    by = {}
    for f in data:
        c = int(f.get("cls", 0))
        row = [f.get(b) for b in bands]
        if c > 0 and all(v is not None for v in row):
            by.setdefault(c, []).append([float(v) for v in row])
    sig = {}
    for c, rows in by.items():
        m, k = len(rows), len(bands)
        means = [sum(r[j] for r in rows) / m for j in range(k)]
        cov = [[0.0] * k for _ in range(k)]
        if m > 1:
            for r in rows:
                d = [r[j] - means[j] for j in range(k)]
                for x in range(k):
                    for y in range(k):
                        cov[x][y] += d[x] * d[y] / (m - 1)
        for x in range(k):
            cov[x][x] += 1e-6
        sig[c] = (means, cov, m)
    return bands, sig


def tool_signatures(p):
    """The toolkit's Tool 5: each class's mean spectral signature and the Jeffries-Matusita
    separability of every pair of classes."""
    stack, _aoi_g, scale, _kind = build_stack(p.get("stack") or {})
    e = ee()
    allf, _t, _v, n = _labelled(p)
    if n < 10:
        raise Refused("too few labelled points ({})".format(n))
    samples = stack.sampleRegions(collection=allf.map(lambda f: f.set("cls", f.get("class_code"))), properties=["cls"],
                                  scale=scale, tileScale=4, geometries=False)
    data = [f["properties"] for f in gu._retry(lambda: samples.getInfo()).get("features", [])]
    bands, sig = signatures(data)
    classes = sorted(sig)
    jm = [[None if a == b else jeffries_matusita(sig[a][0], sig[a][1], sig[b][0], sig[b][1]) for b in classes] for a in classes]
    _ = e
    return {"bands": bands, "classes": classes, "means": {str(c): sig[c][0] for c in classes},
            "counts": {str(c): sig[c][2] for c in classes}, "jm": jm}


def tool_auto(p):
    """The toolkit's automated LULC (auto_lulc): a hierarchical Random Forest trained on ESA
    WorldCover for a reference year and applied to the target year, or to two years for
    change."""
    aoi = _aoi(p)
    cloud = _num(p, "cloud", 80, 0, 100)
    scale = int(_num(p, "scale", 30, 10, 500))
    trees = int(_num(p, "trees", 80, 10, 500))
    ref = int(_num(p, "refYear", 2021, 2020, 2021))
    classes = [{"code": c, "name": n, "color": h} for c, n, h in al.AUTO_CLASSES]
    vis = {"min": 0, "max": 6, "palette": al.AUTO_PALETTE}
    if p.get("change"):
        ya, yb = int(_num(p, "yearA", 2019, 2017, 2100)), int(_num(p, "yearB", 2024, 2017, 2100))
        r = al.run_change_pipeline(aoi, ya, yb, cloud=cloud, scale=scale, trees=trees, ref_year=ref)
        notes = []
        tiles = [_tiles(r["map_a"], vis, "LULC {}".format(ya)), _tiles(r["map_b"], vis, "LULC {}".format(yb))]
        files = (_file(r["map_a"], aoi, scale, 1, "LULC {}".format(ya), notes, byte=True)
                 + _file(r["map_b"], aoi, scale, 1, "LULC {}".format(yb), notes, byte=True)
                 + _file(r["change_to"], aoi, scale, 1, "LULC change {}-{}".format(ya, yb), notes, byte=True))
        return {"files": files, "tiles": tiles, "notes": notes, "classes": classes, "report": r["report"], "matrix": r["matrix"],
                "summary": r["summary"], "yearA": ya, "yearB": yb, "scale": scale}
    year = int(_num(p, "year", 2024, 2017, 2100))
    r = al.run_pipeline(aoi, ref, year, cloud=cloud, scale=scale, trees=trees)
    notes = []
    tiles = [_tiles(r["target_map"], vis, "LULC {}".format(year))]
    if p.get("trueColor", True):
        tc = al.truecolor_image(aoi, year, cloud)
        tiles.insert(0, _tiles(tc, al.TRUECOLOR_VIS, "Sentinel-2 {} true colour".format(year)))
    files = _file(r["target_map"], aoi, scale, 1, "LULC {}".format(year), notes, byte=True)
    return {"files": files, "tiles": tiles, "notes": notes, "classes": classes, "report": r["report"], "year": year, "refYear": ref,
            "scale": scale}


def tool_recipe(p):
    """A ready-made lab of the phone's GEE Lab (recipes.py): map tiles, figures, a chart or table,
    and the work as Code Editor JavaScript."""
    import recipes
    g = p.get("aoi")
    if isinstance(g, dict) and g.get("type") == "Feature":
        g = g.get("geometry")
    try:
        bbox = recipes.bbox_of(flat(g) if isinstance(g, dict) else {})
        return recipes.run(p, ee(), _aoi(p), _tiles, _file, bbox)
    except recipes.Refused as e:
        raise Refused(str(e)) from None


TOOLS = {"stack": tool_stack, "samples": tool_samples, "classify": tool_classify, "signatures": tool_signatures, "auto": tool_auto,
         "recipe": tool_recipe}


def run(body):
    tool = body.get("tool")
    if tool not in TOOLS:
        raise Refused("tool is one of " + ", ".join(TOOLS))
    params = body.get("params") or {}
    if not isinstance(params, dict):
        raise Refused("params is an object")
    return TOOLS[tool](params)


def explain(err):
    """An Earth Engine error said plainly (the toolkit's explain_ee_error where it applies)."""
    try:
        return gu.explain_ee_error(err)
    except Exception:  # noqa: BLE001
        return str(err)


# --------------------------------------------------------------- Earth Engine Code
# What a script run in KHGIS's Earth Engine Code may ask of Earth Engine through this bridge:
# reading and computing. Exports, imports, tasks and changes to assets are refused, since they
# would be made as the bridge's own account; for those a user signs in with their own.
EE_API = "https://earthengine.googleapis.com"
EE_READS = re.compile(r"^/v1/projects/[^/:]+/(algorithms|assets/.+)$|^/v1/projects/[^/:]+/assets(:listAssets)?$")
EE_COMPUTES = re.compile(r"^/v1/projects/[^/:]+/(value:compute|maps|thumbnails|filmstripThumbnails|videoThumbnails|tables)$")


def ee_path(method, path, project):
    """The Earth Engine address a request goes on to, its computing charged to `project`; None for
    one this bridge doesn't pass on."""
    path = urllib.parse.unquote(path)
    if ".." in path or "\\" in path:
        return None
    if method == "POST" and EE_COMPUTES.match(path):
        return re.sub(r"^/v1/projects/[^/:]+/", "/v1/projects/{}/".format(project), path)
    if method == "GET" and EE_READS.match(path):
        if path.endswith("/algorithms"):
            return "/v1/projects/{}/algorithms".format(project)
        return path
    return None


def ee_pass(method, path, query, body):
    """A script's request passed on to Earth Engine, signed in as this bridge: (status, bytes)."""
    import google.auth.transport.requests
    ee()
    to = ee_path(method, path, os.environ.get("EE_PROJECT") or "earthengine-legacy")
    if to is None:
        return 403, json.dumps({"error": {"code": 403, "message": "The KHGIS bridge only reads and computes. "
                                          "Sign in with your own Google account to export or change assets."}}).encode()
    s = google.auth.transport.requests.AuthorizedSession(_creds)
    url = EE_API + urllib.parse.quote(to, safe="/:@!$&'()*+,;=-._~") + ("?" + query if query else "")
    r = s.request(method, url, data=body, headers={"Content-Type": "application/json"}, timeout=600)
    return r.status_code, r.content


# --------------------------------------------------------------- the service
ORIGINS = [o.strip() for o in os.environ.get("KHGIS_BRIDGE_ORIGINS", "*").split(",") if o.strip()]
TOKEN = os.environ.get("KHGIS_BRIDGE_TOKEN", "")
MAX_BYTES = int(os.environ.get("KHGIS_BRIDGE_MAX_MB", "50")) * 1024 * 1024
PROXY_HOSTS = ("earthengine.googleapis.com", "earthengine-highvolume.googleapis.com")


class Handler(BaseHTTPRequestHandler):
    server_version = "KHGIS-GEE-bridge/{}".format(BRIDGE_VERSION)

    def _cors(self):
        origin = self.headers.get("Origin", "")
        if "*" in ORIGINS:
            self.send_header("Access-Control-Allow-Origin", "*")
        elif origin in ORIGINS:
            self.send_header("Access-Control-Allow-Origin", origin)
            self.send_header("Vary", "Origin")
        self.send_header("Access-Control-Allow-Headers", "Authorization, Content-Type")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")

    def _json(self, code, obj):
        data = json.dumps(obj, allow_nan=False, default=str).encode()
        self.send_response(code)
        self._cors()
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _allowed(self):
        return not TOKEN or self.headers.get("Authorization", "") == "Bearer " + TOKEN

    def do_OPTIONS(self):  # noqa: N802
        self.send_response(204)
        self._cors()
        self.end_headers()

    def do_GET(self):  # noqa: N802
        path = urllib.parse.urlparse(self.path)
        if path.path == "/health":
            try:
                e = ee()
                e.Number(1).getInfo()
                return self._json(200, {"ok": {"bridge": BRIDGE_VERSION, "earthEngine": e.__version__,
                                               "project": os.environ.get("EE_PROJECT", "")}})
            except Exception as err:  # noqa: BLE001
                return self._json(200, {"error": "Earth Engine isn't reachable: " + explain(err)})
        if path.path == "/proxy":
            # A GeoTIFF Earth Engine made, passed on so a browser may read it (Earth Engine's
            # links are only fetched from its own hosts).
            u = urllib.parse.parse_qs(path.query).get("u", [""])[0]
            if urllib.parse.urlparse(u).hostname not in PROXY_HOSTS or not u.startswith("https://"):
                return self._json(400, {"error": "only Earth Engine's download links are passed on"})
            try:
                with urllib.request.urlopen(u, timeout=600) as r:
                    data = r.read(MAX_BYTES + 1)
            except Exception as err:  # noqa: BLE001
                return self._json(502, {"error": "Earth Engine's file couldn't be read: {}".format(err)})
            if len(data) > MAX_BYTES:
                return self._json(413, {"error": "the file is over {} MB".format(MAX_BYTES >> 20)})
            self.send_response(200)
            self._cors()
            self.send_header("Content-Type", "image/tiff")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return None
        if path.path.startswith("/ee/"):
            return self._ee("GET", path, None)
        return self._json(404, {"error": "GET /health, GET /proxy?u=…, GET /ee/…, POST /run"})

    def _ee(self, method, path, body):
        if not self._allowed():
            return self._json(401, {"error": {"code": 401, "message": "this bridge needs its token"}})
        try:
            code, data = ee_pass(method, path.path[3:], path.query, body)
        except Exception as err:  # noqa: BLE001
            return self._json(502, {"error": {"code": 502, "message": "Earth Engine isn't reachable: " + explain(err)}})
        self.send_response(code)
        self._cors()
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        return None

    def do_POST(self):  # noqa: N802
        path = urllib.parse.urlparse(self.path)
        if path.path.startswith("/ee/"):
            n = int(self.headers.get("Content-Length") or 0)
            if n > MAX_BYTES:
                return self._json(413, {"error": {"code": 413, "message": "the script's request is too large"}})
            return self._ee("POST", path, self.rfile.read(n))
        if urllib.parse.urlparse(self.path).path != "/run":
            return self._json(404, {"error": "POST /run"})
        if not self._allowed():
            return self._json(401, {"error": "this bridge needs its token (KHGIS: Settings in the GEE LULC panel)"})
        n = int(self.headers.get("Content-Length") or 0)
        if n > MAX_BYTES:
            return self._json(413, {"error": "the request is over {} MB".format(MAX_BYTES >> 20)})
        try:
            body = json.loads(self.rfile.read(n) or b"{}")
            return self._json(200, {"ok": run(body)})
        except Refused as err:
            return self._json(200, {"error": str(err)})
        except Exception as err:  # noqa: BLE001
            traceback.print_exc()
            return self._json(200, {"error": explain(err)})

    def log_message(self, fmt, *args):
        sys.stderr.write("%s %s\n" % (self.address_string(), fmt % args))


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--port", type=int, default=int(os.environ.get("PORT", "8765")))
    ap.add_argument("--host", default=os.environ.get("HOST", "127.0.0.1" if "PORT" not in os.environ else "0.0.0.0"))
    ap.add_argument("--project", default=os.environ.get("EE_PROJECT", ""), help="Google Cloud project registered for Earth Engine")
    a = ap.parse_args()
    if a.project:
        os.environ["EE_PROJECT"] = a.project
    srv = ThreadingHTTPServer((a.host, a.port), Handler)
    print("KHGIS GEE bridge on http://{}:{} (project {})".format(a.host, a.port, os.environ.get("EE_PROJECT") or "default"))
    srv.serve_forever()


if __name__ == "__main__":
    main()

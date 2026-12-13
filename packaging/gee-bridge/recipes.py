"""Ready-made Earth Engine labs for KHGIS's phone GEE Lab (Applied GIS and Remote Sensing).

Each recipe takes the study area and a few choices, runs on Earth Engine and answers with map
tiles, figures, a chart or a table, and the same work written as Earth Engine Code Editor
JavaScript with the student's own choices in it, to read, learn from and paste into
https://code.earthengine.google.com on a computer.

    run(p, ee, aoi, tiles, file) -> dict

`p` holds "recipe" and its choices; `aoi` is the study area as an ee.Geometry; `tiles(image, vis,
name)` and `file(image, aoi, scale, n_bands, name, notes)` are the bridge's own.

GPL-2.0-or-later, like the bridge.
"""

import datetime
import json
import re


class Refused(Exception):
    """A choice a recipe can't take, said as it is."""


# ------------------------------------------------------------------ choices
def _date(p, key, default):
    v = str(p.get(key) or default)
    try:
        datetime.date.fromisoformat(v)
    except ValueError:
        raise Refused("{} is a date, as 2026-01-31".format(key)) from None
    return v


def _period(p, a="start", b="end", da="2025-01-01", db="2025-12-31"):
    s, e = _date(p, a, da), _date(p, b, db)
    if s >= e:
        raise Refused("the start date comes before the end date")
    return s, e


def _num(p, key, default, lo, hi):
    try:
        v = float(p.get(key, default))
    except (TypeError, ValueError):
        raise Refused("{} is a number".format(key)) from None
    if not lo <= v <= hi:
        raise Refused("{} is {} to {}".format(key, lo, hi))
    return v


def months(start, end, most=48):
    """The months from `start` to `end` (dates, YYYY-MM-DD), as (first day, first day of the next
    month) pairs; at most `most`, the latest kept."""
    y, m = int(start[:4]), int(start[5:7])
    out = []
    while True:
        first = "{:04d}-{:02d}-01".format(y, m)
        if first > end:
            break
        ny, nm = (y + 1, 1) if m == 12 else (y, m + 1)
        out.append((first, "{:04d}-{:02d}-01".format(ny, nm)))
        y, m = ny, nm
    return out[-most:]


FORMULA = re.compile(r"^[A-Za-z0-9_+\-*/(). ,<>=!?:&|]{1,300}$")
S2_BANDS = ["B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B8A", "B9", "B11", "B12"]


def check_formula(expr):
    """A band formula on Sentinel-2's bands (B2 … B12): letters, numbers, arithmetic and
    comparisons only, and every name a band or a function Earth Engine's expressions know."""
    expr = (expr or "").strip()
    if not FORMULA.match(expr):
        raise Refused("the formula uses band names (B2 … B12), numbers and + - * / ( ) < > == ? : only")
    known = set(S2_BANDS) | {"abs", "sqrt", "exp", "log", "log10", "min", "max", "pow", "sin", "cos", "tan", "hypot"}
    for name in re.findall(r"[A-Za-z_][A-Za-z0-9_]*", expr):
        if name not in known:
            raise Refused("{} isn't a band: the bands are {}".format(name, ", ".join(S2_BANDS)))
    return expr


PALETTES = {
    "ndvi": ["8c510a", "d8b365", "f6e8c3", "c7eae5", "5ab4ac", "01665e"],
    "greens": ["f7fcf5", "c7e9c0", "74c476", "238b45", "00441b"],
    "diverging": ["b2182b", "ef8a62", "fddbc7", "f7f7f7", "d1e5f0", "67a9cf", "2166ac"],
    "change": ["d73027", "fc8d59", "fee08b", "ffffbf", "d9ef8b", "91cf60", "1a9850"],
    "heat": ["313695", "4575b4", "74add1", "fee090", "fdae61", "f46d43", "d73027", "a50026"],
    "rain": ["ffffcc", "a1dab4", "41b6c4", "2c7fb8", "253494"],
    "terrain": ["0b6623", "a6d96a", "fee08b", "d8a35d", "8c510a", "ffffff"],
    "lights": ["000000", "3b0f70", "8c2981", "de4968", "fe9f6d", "fcfdbf"],
    "water": ["ffffff", "08519c"],
    "grey": ["000000", "ffffff"],
}

WORLDCOVER = [
    (10, "Tree cover", "006400"), (20, "Shrubland", "ffbb22"), (30, "Grassland", "ffff4c"), (40, "Cropland", "f096ff"),
    (50, "Built-up", "fa0000"), (60, "Bare / sparse vegetation", "b4b4b4"), (70, "Snow and ice", "f0f0f0"),
    (80, "Permanent water bodies", "0064c8"), (90, "Herbaceous wetland", "0096a0"), (95, "Mangroves", "00cf75"),
    (100, "Moss and lichen", "fae6a0"),
]

HANSEN = "UMD/hansen/global_forest_change_2023_v1_11"


# ------------------------------------------------------------------ the code shown
def code_area(bbox):
    w, s, e, n = (round(v, 5) for v in bbox)
    return ("// Your study area: its bounding box. In the Code Editor you can draw your own\n"
            "// with the geometry tools, or import a boundary.\n"
            "var aoi = ee.Geometry.Rectangle([{}, {}, {}, {}]);\n"
            "Map.centerObject(aoi);\n").format(w, s, e, n)


S2_CODE = """
// Sentinel-2 surface reflectance, clouds and their shadows masked (the SCL band), scaled to 0-1.
function maskS2(img) {
  var scl = img.select('SCL');
  var clear = scl.neq(3).and(scl.neq(8)).and(scl.neq(9)).and(scl.neq(10));
  return img.updateMask(clear).divide(10000).copyProperties(img, ['system:time_start']);
}
var s2 = ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
  .filterBounds(aoi)
  .filterDate('%(start)s', '%(end)s')
  .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', %(cloud)s))
  .map(maskS2);
print('Images used', s2.size());
var image = s2.median().clip(aoi);
"""


def code(recipe, p, bbox):
    """The recipe as Earth Engine Code Editor JavaScript, with the student's choices in it."""
    head = "// KHGIS GEE Lab: {}\n// Paste into https://code.earthengine.google.com and press Run.\n\n".format(TITLES.get(recipe, recipe))
    body = BODIES[recipe] % p
    return head + code_area(bbox) + body


BODIES = {
    "composite": S2_CODE + """
Map.addLayer(image, {bands: ['B4', 'B3', 'B2'], min: 0.02, max: 0.3, gamma: 1.2}, 'True colour');
Map.addLayer(image, {bands: ['B8', 'B4', 'B3'], min: 0.02, max: 0.45}, 'False colour (NIR)', false);
""",
    "ndvi": S2_CODE + """
// NDVI = (NIR - Red) / (NIR + Red)
var ndvi = image.normalizedDifference(['B8', 'B4']).rename('NDVI');
Map.addLayer(ndvi, {min: -0.2, max: 0.9, palette: ['8c510a', 'd8b365', 'f6e8c3', 'c7eae5', '5ab4ac', '01665e']}, 'NDVI');
print('NDVI mean, min, max', ndvi.reduceRegion({
  reducer: ee.Reducer.mean().combine(ee.Reducer.minMax(), '', true),
  geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10}));
// Dense vegetation: NDVI above 0.6, its area in hectares.
var dense = ndvi.gt(0.6);
print('Dense vegetation (ha)', dense.multiply(ee.Image.pixelArea()).divide(1e4)
  .reduceRegion({reducer: ee.Reducer.sum(), geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10}));
""",
    "series": """
// MODIS 16-day NDVI (MOD13Q1, 250 m), scaled to -1..1.
var modis = ee.ImageCollection('MODIS/061/MOD13Q1')
  .filterBounds(aoi)
  .filterDate('%(start)s', '%(end)s')
  .select('NDVI')
  .map(function (img) { return img.multiply(0.0001).copyProperties(img, ['system:time_start']); });
print(ui.Chart.image.series({imageCollection: modis, region: aoi, reducer: ee.Reducer.mean(), scale: 250})
  .setOptions({title: 'Mean NDVI of the study area', vAxis: {title: 'NDVI'}}));
Map.addLayer(modis.mean().clip(aoi), {min: 0, max: 0.9, palette: ['8c510a', 'f6e8c3', '5ab4ac', '01665e']}, 'Mean NDVI');
""",
    "change": """
function maskS2(img) {
  var scl = img.select('SCL');
  var clear = scl.neq(3).and(scl.neq(8)).and(scl.neq(9)).and(scl.neq(10));
  return img.updateMask(clear).divide(10000);
}
function ndviOf(start, end) {
  return ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
    .filterBounds(aoi).filterDate(start, end)
    .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', %(cloud)s))
    .map(maskS2).median().normalizedDifference(['B8', 'B4']);
}
var before = ndviOf('%(start)s', '%(end)s');
var after = ndviOf('%(startB)s', '%(endB)s');
var change = after.subtract(before).rename('dNDVI').clip(aoi);
Map.addLayer(change, {min: -0.5, max: 0.5, palette: ['d73027', 'fc8d59', 'fee08b', 'ffffbf', 'd9ef8b', '91cf60', '1a9850']}, 'NDVI change');
// Loss: NDVI fell by more than %(threshold)s; gain: rose by more than %(threshold)s.
var ha = ee.Image.pixelArea().divide(1e4);
var sum = function (mask) {
  return ha.updateMask(mask).reduceRegion({reducer: ee.Reducer.sum(), geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10});
};
print('Loss (ha)', sum(change.lt(-%(threshold)s)));
print('Gain (ha)', sum(change.gt(%(threshold)s)));
""",
    "flood": """
// Sentinel-1 radar sees through clouds: water is smooth and dark in VH.
var s1 = ee.ImageCollection('COPERNICUS/S1_GRD')
  .filterBounds(aoi)
  .filter(ee.Filter.eq('instrumentMode', 'IW'))
  .filter(ee.Filter.listContains('transmitterReceiverPolarisation', 'VH'))
  .select('VH');
var before = s1.filterDate('%(start)s', '%(end)s').median().focalMedian(50, 'circle', 'meters').clip(aoi);
var after = s1.filterDate('%(startB)s', '%(endB)s').min().focalMedian(50, 'circle', 'meters').clip(aoi);
// Flooded: darker by more than 3 dB, dark in itself, not permanent water, not on slopes.
var water = ee.Image('JRC/GSW1_4/GlobalSurfaceWater').select('seasonality').gte(10).unmask(0);
var slope = ee.Terrain.slope(ee.ImageCollection('COPERNICUS/DEM/GLO30').select('DEM').mosaic());
var flooded = after.subtract(before).lt(-3).and(after.lt(-18)).and(water.not()).and(slope.lt(5)).selfMask();
Map.addLayer(before, {min: -25, max: 0}, 'Before (VH)', false);
Map.addLayer(after, {min: -25, max: 0}, 'After (VH)');
Map.addLayer(flooded, {palette: ['08519c']}, 'Flooded');
print('Flooded (ha)', flooded.multiply(ee.Image.pixelArea()).divide(1e4)
  .reduceRegion({reducer: ee.Reducer.sum(), geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10}));
""",
    "lst": """
// Landsat 8 and 9 surface temperature (Collection 2, level 2), clouds and shadows masked.
function prep(img) {
  var qa = img.select('QA_PIXEL');
  var clear = qa.bitwiseAnd(1 << 3).eq(0).and(qa.bitwiseAnd(1 << 4).eq(0));
  return img.select('ST_B10').multiply(0.00341802).add(149.0).subtract(273.15).updateMask(clear);
}
var lst = ee.ImageCollection('LANDSAT/LC08/C02/T1_L2')
  .merge(ee.ImageCollection('LANDSAT/LC09/C02/T1_L2'))
  .filterBounds(aoi).filterDate('%(start)s', '%(end)s')
  .filter(ee.Filter.lt('CLOUD_COVER', %(cloud)s))
  .map(prep).median().rename('LST').clip(aoi);
Map.addLayer(lst, {min: 20, max: 45, palette: ['313695', '4575b4', '74add1', 'fee090', 'fdae61', 'f46d43', 'd73027', 'a50026']}, 'LST (°C)');
print('LST °C mean, min, max', lst.reduceRegion({
  reducer: ee.Reducer.mean().combine(ee.Reducer.minMax(), '', true),
  geometry: aoi, scale: 30, bestEffort: true, maxPixels: 1e10}));
""",
    "rain": """
// CHIRPS daily rainfall (mm), about 5.5 km.
var chirps = ee.ImageCollection('UCSB-CHG/CHIRPS/DAILY').filterBounds(aoi).filterDate('%(start)s', '%(end)s');
var total = chirps.sum().clip(aoi);
Map.addLayer(total, {min: 0, max: %(maxRain)s, palette: ['ffffcc', 'a1dab4', '41b6c4', '2c7fb8', '253494']}, 'Rainfall (mm)');
print('Mean rainfall over the area (mm)', total.reduceRegion({reducer: ee.Reducer.mean(), geometry: aoi, scale: 5566, bestEffort: true}));
// Each month's total.
var months = ee.List.sequence(0, ee.Date('%(end)s').difference(ee.Date('%(start)s'), 'month').floor());
var monthly = ee.ImageCollection(months.map(function (m) {
  var start = ee.Date('%(start)s').advance(m, 'month');
  return chirps.filterDate(start, start.advance(1, 'month')).sum().set('system:time_start', start.millis());
}));
print(ui.Chart.image.series({imageCollection: monthly, region: aoi, reducer: ee.Reducer.mean(), scale: 5566})
  .setChartType('ColumnChart').setOptions({title: 'Monthly rainfall (mm)'}));
""",
    "landcover": """
// ESA WorldCover 2021, 10 m.
var lc = ee.ImageCollection('ESA/WorldCover/v200').first().clip(aoi);
Map.addLayer(lc, {}, 'Land cover');
// Each class's area in hectares.
var areas = ee.Image.pixelArea().divide(1e4).addBands(lc).reduceRegion({
  reducer: ee.Reducer.sum().group({groupField: 1, groupName: 'class'}),
  geometry: aoi, scale: 10, bestEffort: true, maxPixels: 1e10});
print('Hectares by class', areas);
""",
    "terrain": """
// Copernicus 30 m elevation, its slope and hillshade.
var dem = ee.ImageCollection('COPERNICUS/DEM/GLO30').filterBounds(aoi).select('DEM').mosaic().clip(aoi);
var slope = ee.Terrain.slope(dem);
var hill = ee.Terrain.hillshade(dem);
Map.addLayer(hill, {min: 0, max: 255}, 'Hillshade');
Map.addLayer(dem, {min: %(minElev)s, max: %(maxElev)s, palette: ['0b6623', 'a6d96a', 'fee08b', 'd8a35d', '8c510a', 'ffffff'], opacity: 0.6}, 'Elevation (m)');
Map.addLayer(slope, {min: 0, max: 30, palette: ['ffffff', 'fdae61', 'd7191c']}, 'Slope (°)', false);
print('Elevation (m) mean, min, max', dem.reduceRegion({
  reducer: ee.Reducer.mean().combine(ee.Reducer.minMax(), '', true), geometry: aoi, scale: 30, bestEffort: true, maxPixels: 1e10}));
""",
    "forest": """
// Hansen Global Forest Change: tree cover in 2000 and the year of loss (1 = 2001 … 23 = 2023).
var gfc = ee.Image('%(hansen)s').clip(aoi);
var forest = gfc.select('treecover2000').gte(%(canopy)s);
var loss = gfc.select('lossyear').updateMask(forest);
Map.addLayer(forest.selfMask(), {palette: ['1a9850']}, 'Forest 2000 (canopy ≥ %(canopy)s%%)');
Map.addLayer(loss, {min: 1, max: 23, palette: ['ffff00', 'ff8000', 'ff0000']}, 'Loss year');
var byYear = ee.Image.pixelArea().divide(1e4).addBands(loss).reduceRegion({
  reducer: ee.Reducer.sum().group({groupField: 1, groupName: 'year'}),
  geometry: aoi, scale: 30, bestEffort: true, maxPixels: 1e10});
print('Forest loss (ha) by year', byYear);
""",
    "lights": """
// VIIRS night-time lights, monthly average radiance.
var viirs = ee.ImageCollection('NOAA/VIIRS/DNB/MONTHLY_V1/VCMSLCFG')
  .filterBounds(aoi).filterDate('%(start)s', '%(end)s').select('avg_rad');
var lights = viirs.median().clip(aoi);
Map.addLayer(lights, {min: 0, max: 40, palette: ['000000', '3b0f70', '8c2981', 'de4968', 'fe9f6d', 'fcfdbf']}, 'Night lights');
print(ui.Chart.image.series({imageCollection: viirs, region: aoi, reducer: ee.Reducer.mean(), scale: 500})
  .setOptions({title: 'Mean night-time radiance'}));
""",
    "seasons": """
// Sentinel-2 for each of Cambodia's seasons of one year, clouds and shadows masked (the SCL band).
function maskS2(img) {
  var scl = img.select('SCL');
  var clear = scl.neq(3).and(scl.neq(8)).and(scl.neq(9)).and(scl.neq(10));
  return img.updateMask(clear).divide(10000).copyProperties(img, ['system:time_start']);
}
function season(start, end, cloud) {
  return ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
    .filterBounds(aoi)
    .filterDate(start, end)
    .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', cloud))
    .map(maskS2)
    .median().clip(aoi);
}
var year = %(year)s;
var dry1 = season((year - 1) + '-12-01', year + '-03-01', %(cloud)s);  // early dry, Dec-Feb
var dry2 = season(year + '-03-01', year + '-06-01', %(cloud)s);        // late dry, Mar-May
var wet = season(year + '-06-01', year + '-11-01', %(wetCloud)s);      // wet, Jun-Oct (cloudier)
function ndvi(img, name) { return img.normalizedDifference(['B8', 'B4']).rename(name); }
// Each season's NDVI as red, green and blue: forest is green all year (white), wet-season rice
// only in the wet season (blue), dry-season rice in the dry seasons (red to yellow), water none (black).
var ndvis = ndvi(dry1, 'NDVI_dry1').addBands(ndvi(dry2, 'NDVI_dry2')).addBands(ndvi(wet, 'NDVI_wet'));
Map.addLayer(ndvis, {min: 0, max: 0.8}, 'NDVI by season (R early dry, G late dry, B wet)');
Map.addLayer(wet, {bands: ['B8', 'B11', 'B4'], min: 0.02, max: 0.45}, 'Wet season (NIR, SWIR1, red)', false);
print('Mean NDVI by season', ndvis.reduceRegion({
  reducer: ee.Reducer.mean(), geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10}));
// The multi-season stack to classify: red, NIR, SWIR1 and NDVI of each season (12 bands).
function bands(img, s) {
  return img.select(['B4', 'B8', 'B11']).rename([s + '_Red', s + '_NIR', s + '_SWIR1']).addBands(ndvi(img, s + '_NDVI'));
}
var stack = bands(dry1, 'dry1').addBands(bands(dry2, 'dry2')).addBands(bands(wet, 'wet'));
Export.image.toDrive({image: stack.float(), description: 'seasons_' + year, region: aoi, scale: 20, maxPixels: 1e10});
""",
    "formula": S2_CODE + """
// Your own formula on the bands (B2 blue, B3 green, B4 red, B8 NIR, B11 and B12 SWIR).
var result = image.expression('%(formula)s', {
  B1: image.select('B1'), B2: image.select('B2'), B3: image.select('B3'), B4: image.select('B4'),
  B5: image.select('B5'), B6: image.select('B6'), B7: image.select('B7'), B8: image.select('B8'),
  B8A: image.select('B8A'), B9: image.select('B9'), B11: image.select('B11'), B12: image.select('B12')
}).rename('result');
Map.addLayer(result, {min: %(min)s, max: %(max)s, palette: %(paletteJs)s}, 'My formula');
print('Mean, min, max', result.reduceRegion({
  reducer: ee.Reducer.mean().combine(ee.Reducer.minMax(), '', true), geometry: aoi, scale: 20, bestEffort: true, maxPixels: 1e10}));
""",
}

TITLES = {
    "composite": "Cloud-free Sentinel-2 image",
    "ndvi": "Vegetation (NDVI)",
    "series": "NDVI through the year (MODIS)",
    "change": "Vegetation change between two periods",
    "flood": "Flood map from Sentinel-1 radar",
    "lst": "Land surface temperature (Landsat)",
    "rain": "Rainfall (CHIRPS)",
    "landcover": "Land cover (ESA WorldCover)",
    "terrain": "Elevation, slope and hillshade",
    "forest": "Forest loss (Hansen)",
    "lights": "Night-time lights (VIIRS)",
    "formula": "Your own band formula",
    "seasons": "Multi-season stack (Sentinel-2)",
}


# ------------------------------------------------------------------ running them
class Ctx:
    """What a recipe builds: tiles, files, figures, a chart, a table and notes."""

    def __init__(self, ee, aoi, tiles, file, download):
        self.ee, self.aoi, self._tiles, self._file, self.download = ee, aoi, tiles, file, download
        self.out = {"tiles": [], "files": [], "stats": [], "chart": None, "table": [], "notes": []}

    def layer(self, image, vis, name, legend=None, keep=None):
        t = self._tiles(image, vis, name)
        t["legend"] = legend or ({"min": vis["min"], "max": vis["max"], "palette": vis["palette"]} if "palette" in vis and "min" in vis else None)
        self.out["tiles"].append(t)
        # The main result as a GeoTIFF too, when asked for.
        if keep and self.download:
            self.out["files"] += self._file(image, self.aoi, keep, 1, name, self.out["notes"])

    def stat(self, label, value, unit=""):
        if value is not None:
            self.out["stats"].append({"label": label, "value": round(float(value), 3), "unit": unit})

    def reduce(self, image, scale, reducer=None):
        e = self.ee
        reducer = reducer or e.Reducer.mean().combine(e.Reducer.minMax(), "", True)
        return image.reduceRegion(reducer=reducer, geometry=self.aoi, scale=scale, bestEffort=True, maxPixels=1e10, tileScale=4).getInfo()

    def hectares(self, mask, scale):
        e = self.ee
        r = e.Image.pixelArea().divide(1e4).updateMask(mask).rename("ha").reduceRegion(
            reducer=e.Reducer.sum(), geometry=self.aoi, scale=scale, bestEffort=True, maxPixels=1e10, tileScale=4).getInfo()
        return (r or {}).get("ha") or 0.0


def mean_min_max(r, band):
    r = r or {}
    return r.get(band + "_mean"), r.get(band + "_min"), r.get(band + "_max")


def _s2(c, start, end, cloud):
    e = c.ee

    def mask(img):
        scl = img.select("SCL")
        clear = scl.neq(3).And(scl.neq(8)).And(scl.neq(9)).And(scl.neq(10))
        return e.Image(img.updateMask(clear).divide(10000).copyProperties(img, ["system:time_start"]))

    col = (e.ImageCollection("COPERNICUS/S2_SR_HARMONIZED").filterBounds(c.aoi).filterDate(start, end)
           .filter(e.Filter.lt("CLOUDY_PIXEL_PERCENTAGE", cloud)).map(mask))
    n = col.size().getInfo()
    if n == 0:
        raise Refused("no Sentinel-2 image of the area from {} to {} under {:.0f}% cloud: choose more months or more cloud".format(start, end, cloud))
    return col.median().clip(c.aoi), n


def r_composite(c, p):
    s, e = _period(p)
    img, n = _s2(c, s, e, p["cloud"])
    c.stat("Images used", n)
    c.layer(img, {"bands": ["B4", "B3", "B2"], "min": 0.02, "max": 0.3, "gamma": 1.2}, "True colour", keep=None)
    c.layer(img, {"bands": ["B8", "B4", "B3"], "min": 0.02, "max": 0.45}, "False colour (NIR)")
    if c.download:
        c.out["files"] += c._file(img.select(["B2", "B3", "B4", "B8", "B11", "B12"]), c.aoi, 20, 6, "Sentinel-2 composite", c.out["notes"])


def r_ndvi(c, p):
    s, e = _period(p)
    img, n = _s2(c, s, e, p["cloud"])
    ndvi = img.normalizedDifference(["B8", "B4"]).rename("NDVI")
    c.layer(ndvi, {"min": -0.2, "max": 0.9, "palette": PALETTES["ndvi"]}, "NDVI", keep=20)
    mean, lo, hi = mean_min_max(c.reduce(ndvi, 20), "NDVI")
    c.stat("Images used", n)
    c.stat("NDVI mean", mean)
    c.stat("NDVI min", lo)
    c.stat("NDVI max", hi)
    c.stat("Dense vegetation (NDVI > 0.6)", c.hectares(ndvi.gt(0.6), 20), "ha")


def r_series(c, p):
    e = c.ee
    s, end = _period(p, da="2025-01-01", db="2025-12-31")
    col = (e.ImageCollection("MODIS/061/MOD13Q1").filterBounds(c.aoi).filterDate(s, end).select("NDVI")
           .map(lambda i: e.Image(i.multiply(0.0001).copyProperties(i, ["system:time_start"]))))
    feats = e.FeatureCollection(col.map(lambda i: e.Feature(None, {
        "date": i.date().format("YYYY-MM-dd"),
        "ndvi": i.reduceRegion(reducer=e.Reducer.mean(), geometry=c.aoi, scale=250, bestEffort=True, maxPixels=1e10).get("NDVI")})))
    rows = feats.getInfo().get("features", [])
    xs, ys = [], []
    for f in rows:
        pr = f.get("properties", {})
        if pr.get("ndvi") is not None:
            xs.append(pr["date"])
            ys.append(round(pr["ndvi"], 4))
    if not xs:
        raise Refused("no MODIS NDVI of the area in these dates")
    c.out["chart"] = {"title": "Mean NDVI of the study area (MODIS, 16 days)", "x": xs, "y": ys, "unit": "NDVI", "kind": "line"}
    c.layer(col.mean().clip(c.aoi), {"min": 0, "max": 0.9, "palette": PALETTES["ndvi"]}, "Mean NDVI (MODIS)", keep=250)
    c.stat("Highest", max(ys), "NDVI")
    c.stat("Lowest", min(ys), "NDVI")
    c.out["notes"].append("Highest on {}, lowest on {}".format(xs[ys.index(max(ys))], xs[ys.index(min(ys))]))


def r_change(c, p):
    s, e = _period(p, da="2024-01-01", db="2024-04-30")
    s2, e2 = _period(p, "startB", "endB", "2025-01-01", "2025-04-30")
    t = p["threshold"]
    a, _ = _s2(c, s, e, p["cloud"])
    b, _ = _s2(c, s2, e2, p["cloud"])
    change = b.normalizedDifference(["B8", "B4"]).subtract(a.normalizedDifference(["B8", "B4"])).rename("dNDVI")
    c.layer(change, {"min": -0.5, "max": 0.5, "palette": PALETTES["change"]}, "NDVI change", keep=20)
    c.stat("Loss (NDVI fell by more than {})".format(t), c.hectares(change.lt(-t), 20), "ha")
    c.stat("Gain (NDVI rose by more than {})".format(t), c.hectares(change.gt(t), 20), "ha")


def r_flood(c, p):
    e = c.ee
    s, end = _period(p, da="2025-06-01", db="2025-07-15")
    s2, e2 = _period(p, "startB", "endB", "2025-09-15", "2025-10-15")
    s1 = (e.ImageCollection("COPERNICUS/S1_GRD").filterBounds(c.aoi).filter(e.Filter.eq("instrumentMode", "IW"))
          .filter(e.Filter.listContains("transmitterReceiverPolarisation", "VH")).select("VH"))
    nb, na = s1.filterDate(s, end).size().getInfo(), s1.filterDate(s2, e2).size().getInfo()
    if not nb or not na:
        raise Refused("no Sentinel-1 image of the area {}: choose longer periods".format("before" if not nb else "after"))
    before = s1.filterDate(s, end).median().focalMedian(50, "circle", "meters").clip(c.aoi)
    after = s1.filterDate(s2, e2).min().focalMedian(50, "circle", "meters").clip(c.aoi)
    water = e.Image("JRC/GSW1_4/GlobalSurfaceWater").select("seasonality").gte(10).unmask(0)
    slope = e.Terrain.slope(e.ImageCollection("COPERNICUS/DEM/GLO30").select("DEM").mosaic())
    flooded = after.subtract(before).lt(-3).And(after.lt(-18)).And(water.Not()).And(slope.lt(5)).selfMask().rename("flooded")
    c.layer(before, {"min": -25, "max": 0}, "Before (VH)", legend={"min": -25, "max": 0, "palette": PALETTES["grey"]})
    c.layer(after, {"min": -25, "max": 0}, "After (VH)", legend={"min": -25, "max": 0, "palette": PALETTES["grey"]})
    c.layer(flooded, {"palette": ["08519c"]}, "Flooded", legend={"min": 1, "max": 1, "palette": ["08519c"]}, keep=20)
    c.stat("Radar images before", nb)
    c.stat("Radar images after", na)
    c.stat("Flooded", c.hectares(flooded, 20), "ha")


def r_lst(c, p):
    e = c.ee
    s, end = _period(p, da="2025-03-01", db="2025-05-31")

    def prep(img):
        qa = img.select("QA_PIXEL")
        clear = qa.bitwiseAnd(1 << 3).eq(0).And(qa.bitwiseAnd(1 << 4).eq(0))
        return img.select("ST_B10").multiply(0.00341802).add(149.0).subtract(273.15).updateMask(clear)

    col = (e.ImageCollection("LANDSAT/LC08/C02/T1_L2").merge(e.ImageCollection("LANDSAT/LC09/C02/T1_L2"))
           .filterBounds(c.aoi).filterDate(s, end).filter(e.Filter.lt("CLOUD_COVER", p["cloud"])))
    n = col.size().getInfo()
    if not n:
        raise Refused("no Landsat image of the area in these dates under this cloud: choose more months or more cloud")
    lst = col.map(prep).median().rename("LST").clip(c.aoi)
    c.layer(lst, {"min": 20, "max": 45, "palette": PALETTES["heat"]}, "LST (°C)", keep=30)
    mean, lo, hi = mean_min_max(c.reduce(lst, 30), "LST")
    c.stat("Landsat images", n)
    c.stat("Mean", mean, "°C")
    c.stat("Coolest", lo, "°C")
    c.stat("Hottest", hi, "°C")


def r_rain(c, p):
    e = c.ee
    s, end = _period(p, da="2025-01-01", db="2025-12-31")
    chirps = e.ImageCollection("UCSB-CHG/CHIRPS/DAILY").filterBounds(c.aoi).filterDate(s, end)
    total = chirps.sum().clip(c.aoi).rename("rain")
    mean = (c.reduce(total, 5566, e.Reducer.mean()) or {}).get("rain")
    top = max(200.0, round((mean or 0) * 1.5, -2))
    c.layer(total, {"min": 0, "max": top, "palette": PALETTES["rain"]}, "Rainfall (mm)", keep=5566)
    c.stat("Mean rainfall", mean, "mm")
    xs = [first[:7] for first, _ in months(s, end)]
    if xs:
        def month_total(m):
            start = e.Date(m)
            return chirps.filterDate(start, start.advance(1, "month")).sum().rename("rain").reduceRegion(
                reducer=e.Reducer.mean(), geometry=c.aoi, scale=5566, bestEffort=True).get("rain")
        vals = e.List([month_total(m + "-01") for m in xs]).getInfo()
        ys = [round(v, 1) if v is not None else None for v in vals]
        c.out["chart"] = {"title": "Monthly rainfall (mm)", "x": xs, "y": ys, "unit": "mm", "kind": "bars"}
    p["maxRain"] = int(top)


def class_vis(classes):
    codes = [k for k, _, _ in classes]
    lo, hi = min(codes), max(codes)
    by = {k: col for k, _, col in classes}
    return {"min": lo, "max": hi, "palette": [by.get(v, "000000") for v in range(lo, hi + 1)]}


def r_landcover(c, p):
    e = c.ee
    lc = e.ImageCollection("ESA/WorldCover/v200").first().clip(c.aoi)
    c.layer(lc, class_vis(WORLDCOVER), "Land cover (WorldCover 2021)",
            legend={"classes": [{"code": k, "name": n, "color": col} for k, n, col in WORLDCOVER]}, keep=10)
    r = e.Image.pixelArea().divide(1e4).addBands(lc).reduceRegion(
        reducer=e.Reducer.sum().group(groupField=1, groupName="class"), geometry=c.aoi, scale=10,
        bestEffort=True, maxPixels=1e10, tileScale=4).getInfo()
    groups = (r or {}).get("groups", [])
    total = sum(g.get("sum", 0) for g in groups) or 1
    names = {k: (n, col) for k, n, col in WORLDCOVER}
    for g in sorted(groups, key=lambda g: -g.get("sum", 0)):
        n, col = names.get(int(g["class"]), (str(g["class"]), "9e9e9e"))
        c.out["table"].append({"name": n, "ha": round(g["sum"], 1), "percent": round(100 * g["sum"] / total, 1), "color": col})


def r_terrain(c, p):
    e = c.ee
    dem = e.ImageCollection("COPERNICUS/DEM/GLO30").filterBounds(c.aoi).select("DEM").mosaic().clip(c.aoi).rename("DEM")
    mean, lo, hi = mean_min_max(c.reduce(dem, 30), "DEM")
    lo, hi = int(lo or 0), int(hi or 100)
    if hi <= lo:
        hi = lo + 10
    p["minElev"], p["maxElev"] = lo, hi
    slope = e.Terrain.slope(dem).rename("slope")
    c.layer(e.Terrain.hillshade(dem), {"min": 0, "max": 255}, "Hillshade", legend={"min": 0, "max": 255, "palette": PALETTES["grey"]})
    c.layer(dem, {"min": lo, "max": hi, "palette": PALETTES["terrain"]}, "Elevation (m)", keep=30)
    c.layer(slope, {"min": 0, "max": 30, "palette": ["ffffff", "fdae61", "d7191c"]}, "Slope (°)")
    c.stat("Mean elevation", mean, "m")
    c.stat("Lowest", lo, "m")
    c.stat("Highest", hi, "m")
    c.stat("Mean slope", (c.reduce(slope, 30, e.Reducer.mean()) or {}).get("slope"), "°")


def r_forest(c, p):
    e = c.ee
    canopy = p["canopy"]
    gfc = e.Image(HANSEN).clip(c.aoi)
    forest = gfc.select("treecover2000").gte(canopy)
    loss = gfc.select("lossyear").updateMask(forest)
    c.layer(forest.selfMask(), {"palette": ["1a9850"]}, "Forest 2000", legend={"min": 1, "max": 1, "palette": ["1a9850"]})
    c.layer(loss, {"min": 1, "max": 23, "palette": ["ffff00", "ff8000", "ff0000"]}, "Forest loss year (2001-2023)", keep=30)
    r = e.Image.pixelArea().divide(1e4).addBands(loss).reduceRegion(
        reducer=e.Reducer.sum().group(groupField=1, groupName="year"), geometry=c.aoi, scale=30,
        bestEffort=True, maxPixels=1e10, tileScale=4).getInfo()
    by = {int(g["year"]): g["sum"] for g in (r or {}).get("groups", [])}
    xs = [str(2000 + y) for y in range(1, 24)]
    ys = [round(by.get(y, 0.0), 1) for y in range(1, 24)]
    c.out["chart"] = {"title": "Forest loss (ha) by year", "x": xs, "y": ys, "unit": "ha", "kind": "bars"}
    c.stat("Forest in 2000", c.hectares(forest, 30), "ha")
    c.stat("Lost 2001-2023", sum(ys), "ha")
    p["hansen"] = HANSEN


def r_lights(c, p):
    e = c.ee
    s, end = _period(p, da="2024-01-01", db="2024-12-31")
    viirs = e.ImageCollection("NOAA/VIIRS/DNB/MONTHLY_V1/VCMSLCFG").filterBounds(c.aoi).filterDate(s, end).select("avg_rad")
    if not viirs.size().getInfo():
        raise Refused("no VIIRS month in these dates: VIIRS monthly runs a few months behind")
    lights = viirs.median().clip(c.aoi)
    c.layer(lights, {"min": 0, "max": 40, "palette": PALETTES["lights"]}, "Night lights", keep=500)
    feats = e.FeatureCollection(viirs.map(lambda i: e.Feature(None, {
        "date": i.date().format("YYYY-MM"),
        "v": i.reduceRegion(reducer=e.Reducer.mean(), geometry=c.aoi, scale=500, bestEffort=True).get("avg_rad")}))).getInfo()
    xs, ys = [], []
    for f in feats.get("features", []):
        pr = f.get("properties", {})
        if pr.get("v") is not None:
            xs.append(pr["date"])
            ys.append(round(pr["v"], 3))
    if xs:
        c.out["chart"] = {"title": "Mean night-time radiance (nW/cm²/sr)", "x": xs, "y": ys, "unit": "radiance", "kind": "line"}
    c.stat("Mean radiance", (c.reduce(lights, 500, e.Reducer.mean()) or {}).get("avg_rad"), "nW/cm²/sr")


SEASONS = (("Early dry", "dry1"), ("Late dry", "dry2"), ("Wet", "wet"))


def season_dates(year):
    """Cambodia's seasons of a year: early dry (December before to February), late dry (March to
    May), wet (June to October), as [start, end) dates."""
    return [("{}-12-01".format(year - 1), "{}-03-01".format(year)), ("{}-03-01".format(year), "{}-06-01".format(year)),
            ("{}-06-01".format(year), "{}-11-01".format(year))]


def r_seasons(c, p):
    y = p["year"]
    ndvis, stack = [], []
    for (label, short), (s, e) in zip(SEASONS, season_dates(y)):
        cloud = p["wetCloud"] if short == "wet" else p["cloud"]
        img, n = _s2(c, s, e, cloud)
        c.stat("{} images ({} to {})".format(label, s, e), n)
        nd = img.normalizedDifference(["B8", "B4"]).rename("NDVI_" + short)
        ndvis.append(nd)
        stack.append(img.select(["B4", "B8", "B11"]).rename([short + "_Red", short + "_NIR", short + "_SWIR1"]).addBands(
            nd.rename(short + "_NDVI")))
    rgb = ndvis[0].addBands(ndvis[1]).addBands(ndvis[2])
    c.layer(rgb, {"bands": ["NDVI_dry1", "NDVI_dry2", "NDVI_wet"], "min": 0, "max": 0.8},
            "NDVI by season (R early dry, G late dry, B wet)")
    r = c.reduce(rgb, 20, c.ee.Reducer.mean()) or {}
    xs, ys = [], []
    for (label, short) in SEASONS:
        v = r.get("NDVI_" + short)
        if v is not None:
            xs.append(label)
            ys.append(round(v, 3))
            c.stat("{} mean NDVI".format(label), v)
    if xs:
        c.out["chart"] = {"title": "Mean NDVI by season, {}".format(y), "x": xs, "y": ys, "unit": "NDVI", "kind": "bars"}
    c.out["notes"].append("White: green all year (forest). Blue: green only in the wet season (wet-season rice). "
                          "Red to yellow: green in the dry seasons (dry-season rice, irrigated crops). Black: water or bare.")
    if c.download:
        full = stack[0].addBands(stack[1]).addBands(stack[2]).toFloat()
        c.out["files"] += c._file(full, c.aoi, 20, 12, "Multi-season stack {}".format(y), c.out["notes"])


def r_formula(c, p):
    s, end = _period(p)
    expr = check_formula(p.get("formula"))
    img, n = _s2(c, s, end, p["cloud"])
    result = img.expression(expr, {b: img.select(b) for b in S2_BANDS}).rename("result")
    lo, hi = p["min"], p["max"]
    if p["autoRange"] or lo >= hi:
        r = c.reduce(result, 20, c.ee.Reducer.percentile([2, 98])) or {}
        lo, hi = r.get("result_p2"), r.get("result_p98")
        if lo is None or hi is None or lo >= hi:
            lo, hi = 0, 1
    lo, hi = round(float(lo), 3), round(float(hi), 3)
    pal = PALETTES.get(p.get("palette") or "ndvi", PALETTES["ndvi"])
    p["min"], p["max"], p["paletteJs"] = lo, hi, json.dumps(pal)
    c.layer(result, {"min": lo, "max": hi, "palette": pal}, "My formula", keep=20)
    mean, mn, mx = mean_min_max(c.reduce(result, 20), "result")
    c.stat("Images used", n)
    c.stat("Mean", mean)
    c.stat("Min", mn)
    c.stat("Max", mx)


RECIPES = {
    "composite": r_composite, "ndvi": r_ndvi, "series": r_series, "change": r_change, "flood": r_flood, "lst": r_lst,
    "rain": r_rain, "landcover": r_landcover, "terrain": r_terrain, "forest": r_forest, "lights": r_lights, "formula": r_formula,
    "seasons": r_seasons,
}


def choices(p):
    """The recipe's choices with their defaults, checked, for the recipe and its code."""
    q = dict(p)
    q["recipe"] = str(p.get("recipe", ""))
    if q["recipe"] not in RECIPES:
        raise Refused("recipe is one of " + ", ".join(RECIPES))
    q["cloud"] = int(_num(p, "cloud", 30, 0, 100))
    q["threshold"] = round(_num(p, "threshold", 0.2, 0.01, 1.5), 2)
    q["canopy"] = int(_num(p, "canopy", 30, 1, 100))
    for k, d in (("start", "2025-01-01"), ("end", "2025-12-31"), ("startB", "2025-06-01"), ("endB", "2025-12-31")):
        q[k] = _date(p, k, d)
    q["year"] = int(_num(p, "year", 2025, 2018, 2035))
    # The wet season is cloudy: its images are taken up to 80% cloud, their clouds masked.
    q["wetCloud"] = max(q["cloud"], 80)
    q.setdefault("formula", "(B8 - B4) / (B8 + B4)")
    q["autoRange"] = p.get("min") is None or p.get("max") is None
    for k, d in (("min", 0.0), ("max", 1.0)):
        q[k] = _num(p, k, d, -1e9, 1e9)
    q.setdefault("maxRain", 2000)
    q.setdefault("minElev", 0)
    q.setdefault("maxElev", 1000)
    q.setdefault("hansen", HANSEN)
    q.setdefault("paletteJs", json.dumps(PALETTES["ndvi"]))
    return q


def bbox_of(g):
    """[west, south, east, north] of a GeoJSON geometry's coordinates."""
    xs, ys = [], []

    def walk(c):
        if isinstance(c, (list, tuple)) and len(c) >= 2 and all(isinstance(v, (int, float)) for v in c[:2]):
            xs.append(c[0])
            ys.append(c[1])
        elif isinstance(c, (list, tuple)):
            for v in c:
                walk(v)
    if isinstance(g, dict):
        walk(g.get("coordinates"))
        for part in g.get("geometries") or []:
            if isinstance(part, dict):
                walk(part.get("coordinates"))
    if not xs:
        raise Refused("the study area has no coordinates")
    return [min(xs), min(ys), max(xs), max(ys)]


def run(p, ee, aoi, tiles, file, bbox):
    """Runs the recipe `p["recipe"]` over `aoi`; `bbox` ([w, s, e, n]) is written into its code."""
    q = choices(p)
    c = Ctx(ee, aoi, tiles, file, bool(p.get("download")))
    RECIPES[q["recipe"]](c, q)
    out = c.out
    out["recipe"] = q["recipe"]
    out["title"] = TITLES[q["recipe"]]
    out["code"] = code(q["recipe"], q, bbox)
    return out

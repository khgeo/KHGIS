//! Earth Engine Code's examples: short scripts as the Code Editor takes them, over Cambodia.

pub(super) const EXAMPLES: &[(&str, &str)] = &[
    (
        "Sentinel-2 image without clouds",
        r#"// A cloud-free Sentinel-2 image of the dry season.
var aoi = ee.Geometry.Rectangle([104.75, 11.40, 105.05, 11.70]);  // Phnom Penh

var clear = ee.ImageCollection('GOOGLE/CLOUD_SCORE_PLUS/V1/S2_HARMONIZED');
var image = ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
  .filterBounds(aoi)
  .filterDate('2025-01-01', '2025-04-01')
  .linkCollection(clear, ['cs'])
  .map(function (i) { return i.updateMask(i.select('cs').gte(0.6)); })
  .median()
  .clip(aoi);

print('Image', image);
Map.centerObject(aoi, 11);
Map.addLayer(image, {bands: ['B8', 'B4', 'B3'], min: 0, max: 4000}, 'False colour', false);
Map.addLayer(image, {bands: ['B4', 'B3', 'B2'], min: 0, max: 2500}, 'True colour');
"#,
    ),
    (
        "NDVI through the year",
        r#"// MODIS NDVI every 16 days: a rice field's seasons.
var place = ee.Geometry.Point([104.98, 11.20]).buffer(1500);

var ndvi = ee.ImageCollection('MODIS/061/MOD13Q1')
  .filterDate('2023-01-01', '2026-01-01')
  .select('NDVI')
  .map(function (i) { return i.multiply(0.0001).copyProperties(i, ['system:time_start']); });

print(ui.Chart.image.series(ndvi, place, ee.Reducer.mean(), 250)
  .setOptions({
    title: 'NDVI, MODIS 250 m',
    vAxis: {title: 'NDVI'},
    lineWidth: 2,
    pointSize: 3,
    colors: ['#2e7d32']
  }));

Map.centerObject(place, 11);
Map.addLayer(ndvi.mean(), {min: 0.1, max: 0.8, palette: ['#d7b98e', '#f6f0b5', '#7fbf5f', '#1b6b2a']}, 'Mean NDVI');
Map.addLayer(place, {color: 'red'}, 'Place');
"#,
    ),
    (
        "Flooded area (Sentinel-1 radar)",
        r#"// Radar sees water through clouds: before and during a flood on the Mekong.
var aoi = ee.Geometry.Rectangle([104.8, 11.0, 105.6, 12.2]);

function radar(from, to) {
  return ee.ImageCollection('COPERNICUS/S1_GRD')
    .filterBounds(aoi).filterDate(from, to)
    .filter(ee.Filter.eq('instrumentMode', 'IW'))
    .filter(ee.Filter.listContains('transmitterReceiverPolarisation', 'VH'))
    .select('VH').median().focal_median(50, 'circle', 'meters').clip(aoi);
}
var before = radar('2024-04-01', '2024-05-31');
var during = radar('2024-09-15', '2024-10-31');

// Water is dark now and was not before.
var flood = during.lt(-20).and(before.gte(-20)).selfMask().rename('flood');
var area = flood.multiply(ee.Image.pixelArea()).divide(1e4)
  .reduceRegion({reducer: ee.Reducer.sum(), geometry: aoi, scale: 100, maxPixels: 1e10});
print('Flooded, hectares', area.getNumber('flood').round());

Map.centerObject(aoi, 9);
Map.addLayer(before, {min: -25, max: -8}, 'Before', false);
Map.addLayer(during, {min: -25, max: -8}, 'During');
Map.addLayer(flood, {palette: ['#1565c0']}, 'Flood');
"#,
    ),
    (
        "Rainfall by month",
        r#"// CHIRPS rainfall over a province, month by month.
var province = ee.FeatureCollection('FAO/GAUL/2015/level1')
  .filter(ee.Filter.eq('ADM0_NAME', 'Cambodia'))
  .filter(ee.Filter.eq('ADM1_NAME', 'Kampong Speu'));

var rain = ee.ImageCollection('UCSB-CHG/CHIRPS/DAILY').filterDate('2024-01-01', '2025-01-01');
var months = ee.ImageCollection(ee.List.sequence(1, 12).map(function (m) {
  return rain.filter(ee.Filter.calendarRange(m, m, 'month')).sum()
    .rename('Rain').set('month', m);
}));

print(ui.Chart.image.series(months, province, ee.Reducer.mean(), 5000, 'month')
  .setChartType('ColumnChart')
  .setOptions({title: 'Rainfall 2024, Kampong Speu', hAxis: {title: 'Month'}, vAxis: {title: 'mm'}, colors: ['#1e88e5']}));

Map.centerObject(province, 9);
Map.addLayer(rain.sum().clip(province), {min: 900, max: 2200, palette: ['#fff7bc', '#7fcdbb', '#1d91c0', '#0c2c84']}, 'Rain 2024 (mm)');
"#,
    ),
    (
        "Land surface temperature",
        r#"// Landsat 8 and 9: how hot the ground is, in degrees Celsius.
var aoi = ee.Geometry.Rectangle([104.75, 11.40, 105.05, 11.70]);

function prepare(i) {
  var clear = i.select('QA_PIXEL').bitwiseAnd(parseInt('11111', 2)).eq(0);
  return i.select('ST_B10').multiply(0.00341802).add(149).subtract(273.15).rename('LST').updateMask(clear);
}
var lst = ee.ImageCollection('LANDSAT/LC08/C02/T1_L2').merge(ee.ImageCollection('LANDSAT/LC09/C02/T1_L2'))
  .filterBounds(aoi).filterDate('2025-02-01', '2025-05-01')
  .map(prepare).median().clip(aoi);

print(ui.Chart.image.histogram(lst, aoi, 100).setOptions({title: 'Temperature, °C', legend: {position: 'none'}}));
Map.centerObject(aoi, 11);
Map.addLayer(lst, {min: 28, max: 45, palette: ['#313695', '#74add1', '#fee090', '#f46d43', '#a50026']}, 'LST (°C)');
"#,
    ),
    (
        "Land cover and its areas",
        r#"// ESA WorldCover 2021 and how much of each class there is.
var aoi = ee.Geometry.Rectangle([104.6, 11.3, 105.2, 11.9]);
var cover = ee.ImageCollection('ESA/WorldCover/v200').first().clip(aoi);
var names = {10: 'Trees', 20: 'Shrubland', 30: 'Grassland', 40: 'Cropland', 50: 'Built-up', 60: 'Bare',
  80: 'Water', 90: 'Wetland', 95: 'Mangroves'};

var areas = ee.Image.pixelArea().divide(1e6).addBands(cover.select('Map'))
  .reduceRegion({
    reducer: ee.Reducer.sum().group({groupField: 1, groupName: 'class'}),
    geometry: aoi, scale: 50, maxPixels: 1e10
  });
areas.evaluate(function (r) {
  var rows = r.groups.map(function (g) { return [names[g['class']] || g['class'], Math.round(g.sum * 10) / 10]; });
  print(ui.Chart([['Class', 'km²']].concat(rows), 'ColumnChart', {title: 'Area by class, km²', colors: ['#6d4c41']}));
});
Map.centerObject(aoi, 10);
Map.addLayer(cover, {bands: ['Map']}, 'WorldCover 2021');
"#,
    ),
    (
        "Random Forest classification",
        r#"// Trained on WorldCover, tested on points it hasn't seen.
var aoi = ee.Geometry.Rectangle([104.75, 11.40, 105.05, 11.70]);
var bands = ['B2', 'B3', 'B4', 'B8', 'B11', 'B12'];
var image = ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
  .filterBounds(aoi).filterDate('2025-01-01', '2025-04-01')
  .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', 15))
  .median().select(bands).clip(aoi);
var label = ee.ImageCollection('ESA/WorldCover/v200').first()
  .remap([10, 20, 30, 40, 50, 60, 80, 90], [0, 1, 1, 2, 3, 3, 4, 4], 5).rename('class');

var points = image.addBands(label).stratifiedSample({
  numPoints: 200, classBand: 'class', region: aoi, scale: 20, seed: 1, geometries: true
}).filter(ee.Filter.lt('class', 5)).randomColumn('r', 1);
var trained = ee.Classifier.smileRandomForest(100)
  .train(points.filter('r < 0.7'), 'class', bands);
var test = points.filter('r >= 0.7').classify(trained);
var matrix = test.errorMatrix('class', 'classification');
print('Confusion matrix', matrix);
print('Overall accuracy', matrix.accuracy(), 'Kappa', matrix.kappa());

Map.centerObject(aoi, 11);
Map.addLayer(image, {bands: ['B4', 'B3', 'B2'], min: 0, max: 2500}, 'Sentinel-2', false);
Map.addLayer(image.classify(trained), {min: 0, max: 4, palette: ['#1b7837', '#a6d96a', '#fdae61', '#d7191c', '#2b83ba']}, 'Land cover');
"#,
    ),
    (
        "A small app: pick a year",
        r#"// Widgets work as in the Code Editor: move the slider and the map follows.
var aoi = ee.Geometry.Rectangle([104.75, 11.40, 105.05, 11.70]);
var title = ui.Label('Phnom Penh from space', {fontWeight: 'bold', fontSize: '16px'});
var said = ui.Label('');

function show(year) {
  var image = ee.ImageCollection('COPERNICUS/S2_HARMONIZED')
    .filterBounds(aoi).filterDate(year + '-01-01', year + '-04-01')
    .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', 15)).median().clip(aoi);
  Map.layers().reset([ui.Map.Layer(image, {bands: ['B4', 'B3', 'B2'], min: 400, max: 2800}, 'Year ' + year)]);
  said.setValue('Dry season of ' + year);
}
var year = ui.Slider({min: 2017, max: 2025, value: 2025, step: 1, onChange: show});
Map.add(ui.Panel([title, year, said]));
Map.centerObject(aoi, 11);
show(2025);
"#,
    ),
    (
        "Two years, wiped by a line",
        r#"// A split panel: drag the line to see what was built between two dry seasons.
var aoi = ee.Geometry.Rectangle([104.80, 11.42, 105.00, 11.62]);  // Phnom Penh

function season(year) {
  return ee.ImageCollection('COPERNICUS/S2_HARMONIZED')
    .filterBounds(aoi).filterDate(year + '-01-01', year + '-04-01')
    .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', 15)).median();
}
function map(year) {
  var m = ui.Map();
  m.add(ui.Label('Dry season ' + year));
  m.addLayer(season(year), {bands: ['B4', 'B3', 'B2'], min: 400, max: 2800}, 'Sentinel-2 ' + year);
  return m;
}
var left = map(2017), right = map(2025);
ui.Map.Linker([left, right]);
left.centerObject(aoi, 12);

// wipe: false puts them side by side.
ui.root.widgets().reset([
  ui.SplitPanel({firstPanel: left, secondPanel: right, orientation: 'horizontal', wipe: true})
]);
"#,
    ),
    (
        "Four maps that move together",
        r#"// One image seen four ways, in a grid of linked maps.
var aoi = ee.Geometry.Rectangle([103.9, 12.9, 104.3, 13.3]);  // East of the Tonle Sap
var image = ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
  .filterBounds(aoi).filterDate('2025-01-01', '2025-03-01')
  .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', 15)).median();
var index = {min: -0.2, max: 0.8, palette: ['#d7b98e', '#f6f0b5', '#7fbf5f', '#1b6b2a']};
var views = [
  ['True colour', image, {bands: ['B4', 'B3', 'B2'], min: 0, max: 2500}],
  ['False colour', image, {bands: ['B8', 'B4', 'B3'], min: 0, max: 4000}],
  ['NDVI', image.normalizedDifference(['B8', 'B4']), index],
  ['Water (MNDWI)', image.normalizedDifference(['B3', 'B11']), {min: -0.5, max: 0.6, palette: ['#f7f4ec', '#9ecae1', '#08519c']}]
];
var maps = views.map(function (v) {
  var m = ui.Map();
  m.add(ui.Label(v[0]));
  m.addLayer(v[1], v[2], v[0]);
  return m;
});
ui.Map.Linker(maps);
maps[0].centerObject(aoi, 11);

ui.root.widgets().reset([ui.Panel([
  ui.Panel([maps[0], maps[1]], ui.Panel.Layout.flow('horizontal'), {stretch: 'both'}),
  ui.Panel([maps[2], maps[3]], ui.Panel.Layout.flow('horizontal'), {stretch: 'both'})
], ui.Panel.Layout.flow('vertical'), {stretch: 'both'})]);
"#,
    ),
    (
        "Values where you click",
        r#"// Click the map: the elevation and slope there.
var dem = ee.Image('USGS/SRTMGL1_003');
var slope = ee.Terrain.slope(dem);

Map.setCenter(104.2, 11.6, 9);
Map.addLayer(ee.Terrain.hillshade(dem), {min: 120, max: 230}, 'Hillshade');
Map.addLayer(dem, {min: 0, max: 1200, palette: ['#2c7f5e', '#b9d48b', '#efdf9b', '#b98352', '#ffffff']}, 'Elevation', true, 0.6);

print('Click the map.');
Map.onClick(function (at) {
  var point = ee.Geometry.Point([at.lon, at.lat]);
  var here = dem.addBands(slope).reduceRegion({reducer: ee.Reducer.first(), geometry: point, scale: 30});
  print(at.lon.toFixed(4) + ', ' + at.lat.toFixed(4), here);
});
"#,
    ),
    (
        "Export an image and a table",
        r#"// Exports wait in Tasks: bring one into KHGIS, or run it to your Google Drive.
var aoi = ee.Geometry.Rectangle([104.85, 11.50, 104.97, 11.62]);
var ndvi = ee.ImageCollection('COPERNICUS/S2_SR_HARMONIZED')
  .filterBounds(aoi).filterDate('2025-01-01', '2025-04-01')
  .filter(ee.Filter.lt('CLOUDY_PIXEL_PERCENTAGE', 15)).median()
  .normalizedDifference(['B8', 'B4']).rename('NDVI').clip(aoi);
var provinces = ee.FeatureCollection('FAO/GAUL/2015/level1').filter(ee.Filter.eq('ADM0_NAME', 'Cambodia'));

Map.centerObject(aoi, 12);
Map.addLayer(ndvi, {min: 0, max: 0.8, palette: ['#d7b98e', '#f6f0b5', '#1b6b2a']}, 'NDVI');

Export.image.toDrive({image: ndvi, description: 'NDVI_Phnom_Penh', region: aoi, scale: 20});
Export.table.toDrive({collection: provinces, description: 'Provinces', fileFormat: 'GeoJSON'});
"#,
    ),
];

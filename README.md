<h1 align="center">KHGIS</h1>

<p align="center">
  <b>A free, open-source GIS for mapping, remote sensing and publishing, anywhere in the world.</b><br>
  In your browser or on your computer, in 23 languages.
</p>

<p align="center">
  <b>កម្មវិធី GIS ឥតគិតថ្លៃ និងបើកចំហកូដ សម្រាប់ធ្វើផែនទី ការយកព័ត៌មានពីចម្ងាយ និងការបោះពុម្ពផ្សាយ</b>
</p>

<p align="center">
  <a href="https://khgeo.github.io/KHGIS/"><b>Open KHGIS</b></a> |
  <a href="https://khgeo.github.io/KHGIS/docs/getting-started/">Your first map</a> |
  <a href="https://khgeo.github.io/KHGIS/docs/user-guide/">User Guide</a> |
  <a href="https://khgeo.github.io/KHGIS/docs/km/">មគ្គុទ្ទេសក៍ជាភាសាខ្មែរ</a> |
  <a href="https://github.com/khgeo/KHGIS/releases">Download</a>
</p>

<p align="center">
  <img alt="licence Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-blue">
  <img alt="23 languages" src="https://img.shields.io/badge/languages-23-0891B2">
  <img alt="runs in the browser and on Windows, macOS and Linux" src="https://img.shields.io/badge/runs%20on-Web%20%7C%20Windows%20%7C%20macOS%20%7C%20Linux-0f766e">
</p>

<p align="center">
  <img src="docs/assets/guide/en/hero.jpg" alt="KHGIS with a world map coloured by population, the Layers panel and Layer Styling">
</p>

One project file holds your maps, satellite imagery, tables, statistics, reports and even a whole atlas.
KHGIS began as a GIS for Cambodia and now works for any place in the world.

- **Map any place.** Shapefile, GeoPackage, GeoJSON, GeoTIFF, Excel and many more. Open boundaries,
  OpenStreetMap and satellite imagery for any country.
- **Familiar panels.** Menus, toolbars, Browser, Layers and Layer Styling laid out as in QGIS. Projects go
  to and from QGIS.
- **Analysis and statistics.** Overlay, proximity, zonal statistics, spatial statistics, and tests that
  explain their result in plain words.
- **Remote sensing.** Sentinel, Landsat and radar, indices, classification and accuracy, with no account.
- **Publishing.** Print layouts, dashboards, research papers, and books of maps.
- **Field work.** GPS, forms and photos on a phone, in the browser.

## An atlas made with KHGIS

<p align="center">
  <img src="docs/assets/guide/atlas/samples.jpg" alt="Five pages of the Atlas of Cambodia: cover, chapter opening, land cover of Phnom Penh and a province page">
</p>

The *Atlas of Cambodia* by YAM Sarath has 106 pages in English and Khmer, all designed, laid out and exported in
KHGIS. [See how it was made](https://khgeo.github.io/KHGIS/docs/guide/atlas/), and make one of your own
country, province or city.

## Demo video

<p align="center">
  <a href="https://www.youtube.com/watch?v=t9KHClgGL4s"><img src="https://img.youtube.com/vi/t9KHClgGL4s/hqdefault.jpg" width="640" alt="Watch the KHGIS v0.1 demo on YouTube"></a><br>
  <sub><b><a href="https://www.youtube.com/watch?v=t9KHClgGL4s">▶ KHGIS v0.1: one project, one file, one environment</a></b> (6 min 17 s, YouTube)</sub>
</p>

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/globe.jpg" alt="KHGIS showing the Earth as a 3D globe with Google Hybrid imagery, among stars"><br><sub><b>Globe view.</b> Google Hybrid imagery on a 3D globe in a live night sky.</sub></td>
    <td width="50%"><img src="docs/assets/screenshots/3d-trees.jpg" alt="Mango and cashew trees from Rupa 3D standing on Google Satellite imagery in a tilted view"><br><sub><b>3D models.</b> Mango and cashew trees made in Rupa 3D, placed on satellite imagery and seen from the side.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/screenshots/bivariate.jpg" alt="Cambodia's communes in bivariate colours by total and registered households, with the Layer Styling panel"><br><sub><b>Bivariate colours.</b> Census communes by two fields at once, with the legend made for you.</sub></td>
    <td><img src="docs/assets/screenshots/geology.jpg" alt="Cambodia's geology in categorized colours with the Browser and Layer Styling panels"><br><sub><b>QGIS-style layout.</b> The Browser, Layers and Layer Styling panels, here with Cambodia's geology.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/screenshots/print-layout.jpg" alt="A print layout of a geologic map poster of Cambodia, with Khmer and English titles and a legend table"><br><sub><b>Print layout.</b> A Geologic Map of Cambodia poster with Khmer and English titles.</sub></td>
    <td><img src="docs/assets/screenshots/ribbon.jpg" alt="KHGIS with the ribbon interface on a Google Terrain world map"><br><sub><b>Ribbon interface.</b> Settings › Interface switches between the QGIS layout and the ribbon.</sub></td>
  </tr>
</table>

### LEE RS Lab: land cover, from imagery to map

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/lee-enhance.jpg" alt="A Sentinel-2 multi-season stack of Chheu Teal commune in colour infrared, with a histogram and a feature space plot"><br><sub><b>1–2 Data and Enhance.</b> A multi-season Sentinel-2 stack of Chheu Teal commune, Battambang, downloaded with no account, with a histogram and a feature space plot.</sub></td>
    <td width="50%"><img src="docs/assets/screenshots/lee-classify.jpg" alt="K-means clusters of Kong Pisei district labelled as forest, rice and cropland, built-up and water, over Esri World Imagery"><br><sub><b>3 Classify: clusters.</b> K-means clusters of Kong Pisei district, Kampong Speu, each with its seasonal profile and a hint, named and merged into classes.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/screenshots/lee-supervised.jpg" alt="A Random Forest land cover map of Kong Pisei district, with training classes drawn with the magic wand and the most important bands"><br><sub><b>3 Classify: Random Forest.</b> Training areas grown with the magic wand, the map, and the bands that mattered most (dry-season NDVI first).</sub></td>
    <td><img src="docs/assets/screenshots/lee-accuracy.jpg" alt="Validation points over the land cover map, with an error matrix, kappa and area-adjusted estimates"><br><sub><b>Accuracy.</b> 250 validation points labelled one by one, the error matrix, kappa and area-adjusted estimates with 95 % confidence intervals.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/screenshots/lee-scripts.jpg" alt="EVI, SAVI, NDMI, NDBI and BSI layers made by an Earth-Engine-style script in the 5 LEE tab"><br><sub><b>5 LEE.</b> Earth-Engine-style scripts run with no Python installed: here five indices from one dry-season composite.</sub></td>
    <td><img src="docs/assets/screenshots/lee-map.jpg" alt="An A4 print layout titled LULC map of Kong Pisei district, with a locator inset, legend, scale bar and sources"><br><sub><b>6 Map.</b> The A4 layout, with a locator inset, legend, scale bar and sources, ready to print or save as PDF.</sub></td>
  </tr>
</table>

### Bomb–Soil Dot Map: a data story, after The Economist

<table>
  <tr>
    <td width="64%"><img src="docs/assets/screenshots/bomb-soil-app.jpg" alt="KHGIS map view of Cambodia with dots sized by the tonnes of US bombs dropped in each 9 km cell and coloured by soil fertility, with the Layers and Layer Styling panels"><br><sub><b>Map view.</b> Cambodia › Maps › Bomb–Soil Dot Map bins the US Air Force bombing records of 1965–73 into 9 km cells, sizes each dot by its tonnes and colours it by the soil fertility under it: 1,482 cells, 2.64 million tonnes.</sub></td>
    <td width="36%"><img src="docs/assets/screenshots/bomb-soil-map.jpg" alt="A portrait print layout titled Cambodia, soil fertility and American bombs dropped 1965-73, with a fertility key, a size key, the dot map and a locator inset"><br><sub><b>Print layout.</b> The portrait page made with it, after the Economist's original: fertility and size keys, the map and a locator inset, saved as PNG, SVG or PDF.</sub></td>
  </tr>
</table>

**Play the bombing.** Bomb–Soil Dot Map › Play the Bombing, Month by Month replays 1965–73 on the time slider: each cell's dot grows as the tonnes fall, each month's strikes send out a ring that fades, and the tonnes dropped so far count up in the corner. Pause, drag through the months, or save it as an animated GIF from the time slider.

## Special tools

- **Khmer that reads correctly.** The interface, labels, layouts and PDF draw Khmer script properly, with
  the Moul and Battambang fonts included.
- **Data for Cambodia, built in.** 25 provinces, 209 districts and 1,702 communes (2024), the 2008 census,
  geology and protected areas. It is the first country pack; for other countries, KHGIS finds open data online.
- **One-click area loading (Cambodia).** `khgis.loadArea` takes a province or district and adds its boundary plus
  roads, rivers, schools, health facilities and villages from OpenStreetMap, named in Khmer or English.
- **Workflows (Cambodia).** `khgis.recipe` runs four chains end to end:
  | id | what it answers |
  |---|---|
  | `floodExposure` | villages within a distance of rivers and water |
  | `schoolAccess` | villages farther than a distance from any school |
  | `healthAccess` | villages farther than a distance from any health facility |
  | `districtSchools` | schools counted per district, as a choropleth |
- **A4 maps in one step.** `khgis.autoLayout` produces a print-ready layout — title, legend,
  scale bar, north arrow, regional inset, data sources and date — in Khmer or English.
- **A QGIS-style interface.** Menu bar, toolbars, Browser and Layers docks, Processing Toolbox
  and status bar laid out as in QGIS (Settings › Interface switches to the ribbon), on the
  desktop and in the browser.
- **QGIS plugins and algorithms.** Connect your own QGIS (Plugins › QGIS Plugins & Tools) and
  its Processing algorithms — QGIS's and every installed QGIS plugin's — run on KHGIS layers from
  the Processing Toolbox and the Vector and Raster menus; the web app uses a QGIS bridge service
  (`packaging/qgis-bridge`). See [QGIS layout and QGIS plugins](docs/user-guide/qgis.md).
- **LEE RS Lab, built in.** A remote sensing lab for any place in the world, after the LEE RS Lab QGIS plugin, docked beside
  Layer Styling and in **Raster › LEE RS Lab**: a province, district, commune, the view or your
  own polygon; Sentinel-2, Landsat 4–9, Sentinel-1, Copernicus DEM, WorldCover, Esri land cover or
  JRC water, clouds masked, median composites and multi-season stacks; spectral profiles,
  histograms and feature-space plots; band combinations, stretches, ten indices, band
  math, filters, PCA and a feature stack with GLCM texture; K-means, ISODATA and seven supervised
  classifiers (Random Forest, kNN, Maximum Likelihood, Mahalanobis, Minimum Distance, SAM,
  Parallelepiped), trained from polygons (drawn, or grown with the magic wand) or a land cover
  map; clean-up, accuracy assessment with
  area-adjusted estimates; from → to change with a Sankey diagram; and an A4 map with a Khmer
  title and a PDF report; and **LEE scripts**, Earth-Engine-style Python
  (`lee.ImageCollection("sentinel-2").filterDate(…).median()`, `Map.addLayer`…) run in the app
  — in the browser too, no QGIS, Python or login needed. Cambodia's 2024 provinces, districts and
  1,702 communes, in English and Khmer, are bundled. See the
  [LEE RS Lab guide](docs/user-guide/qgis.md#lee-rs-lab).
- **GEE LULC Toolkit, built in.** The GEE LULC Toolkit QGIS plugin as a panel in
  **Raster › GEE LULC Toolkit**, in the same numbered step cards as LEE RS Lab, its work done on
  Google Earth Engine through the KHGIS GEE bridge (`packaging/gee-bridge`, which runs the
  plugin's own Earth Engine code, on Cloud Run or this computer): Sentinel-2, Landsat 8/9,
  Sentinel-1, fusion or Google Satellite Embedding stacks with 27 indices, LST and terrain;
  WorldCover-stratified sample points sized by Cochran's formula; a point-by-point labeller;
  Random Forest, Gradient Tree Boost, CART or SVM (or four compared), cleaning, the error matrix
  and Olofsson's area-adjusted estimates; class signatures with Jeffries-Matusita separability;
  automated hierarchical LULC and change from WorldCover; and the A4 map. Students need no Earth
  Engine account. See the [guide](docs/user-guide/qgis.md#gee-lulc-toolkit).
- **3D models.** The **3D Models** pane places trees, crops, street lights, cars and people on
  the map with a click, all on one layer. Models made in
  [Rupa 3D Studio](https://khgeo.github.io/rupa-3d/) come in with their textures. Tilt and
  turn the map, or use Orbit, to see them from any side, on the flat map or the globe.
- **Cambodia 3D.** **View › Open in Cambodia 3D** opens the middle of the map in
  [Cambodia 3D](https://khgeo.github.io/cambodia-3d/): terrain, imagery, trees, houses and roads.
- **An assistant that knows Cambodia.** The bundled `cambodia` skill understands province names in
  Khmer, English and loose romanisations ("Kompong Cham", "Siemreap"), and replies in Khmer when
  you write in Khmer.

## Khmer place names

All 25 provinces are matched in either language, so ភ្នំពេញ, Phnom Penh and "Phnom Penh Capital"
all resolve to the same area. `khgis.areas` lists them with both names, and a province's
districts.

## Get KHGIS

- **In the browser:** [khgeo.github.io/KHGIS](https://khgeo.github.io/KHGIS/), nothing to install.
- **On your computer:** installers for Windows, macOS and Linux are on the
  [releases page](https://github.com/khgeo/KHGIS/releases). They are development builds for now.
- **From source** (Rust 1.92 or later):

```sh
git clone https://github.com/khgeo/KHGIS
cd KHGIS
cargo run --release -p rustgis
```

> The program's internal crate and command names (`rustgis`, `rustgis-cli`, `rustgis-engine`…)
> are kept as they are so the code builds; the app itself is KHGIS.

## Quick start

```sh
cargo run --release -p rustgis                  # the desktop app
cargo run --release -p rustgis -- data.geojson  # open data (or a .kgis project)
```

Every action is a command, so the Cambodia tools work from the command line too:

```sh
rustgis-cli run \
  --cmd 'project.cambodia={"khmer":true}' \
  --cmd 'khgis.loadArea={"province":"Kandal","themes":["water","places"],"lang":"km"}' \
  --cmd 'khgis.recipe={"id":"floodExposure","distance":3,"lang":"km"}' \
  --cmd 'khgis.autoLayout={"lang":"km"}' \
  --save kandal.kgis
```

## License and credits

KHGIS is made by YAM Sarath ([@khgeo](https://github.com/khgeo)) and licensed under
[Apache-2.0](LICENSE). Its engine comes from [RustGIS](https://github.com/opengeos/RustGIS), an open-source project by
Qiusheng Wu ([@giswqs](https://github.com/giswqs)) and its contributors, under the same licence;
its copyright notice is kept in [LICENSE](LICENSE), as the licence asks.

- Noto Sans Khmer — Google, [SIL Open Font License 1.1](third-party/NotoSansKhmer-OFL.txt)
- Cambodian administrative boundaries, OpenStreetMap data via Overpass — see [ATTRIBUTION.md](ATTRIBUTION.md)
- Every other bundled asset and dependency licence: [ATTRIBUTION.md](ATTRIBUTION.md) and
  [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)

<h1 align="center">KHGIS</h1>
<h2 align="center">ប្រព័ន្ធព័ត៌មានភូមិសាស្ត្រសម្រាប់កម្ពុជា</h2>

<p align="center">
  <b>A desktop GIS for Cambodia, in Khmer and English.</b><br>
  Cambodian boundaries, OpenStreetMap data and one-click workflows built in, with a full Khmer
  interface and print-ready A4 maps in either language.
</p>

<p align="center">
  <img alt="written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b7410e">
  <img alt="licence Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-blue">
  <img alt="interface Khmer and English" src="https://img.shields.io/badge/interface-ខ្មែរ%20%7C%20English-0891B2">
</p>

---

KHGIS is a desktop and web GIS made for Cambodian work, usable without setup: the interface speaks Khmer, the country's provinces and districts
are bundled, and the everyday tasks — load a province, find villages far from a school, print an
A4 map — are single commands.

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

## What KHGIS adds

- **Khmer interface.** 1,255 translated strings (`crates/ui-egui/src/i18n/km.tsv`). Switch the
  whole app between English and ភាសាខ្មែរ; anything untranslated falls back to English.
- **Khmer text that renders correctly.** Noto Sans Khmer is bundled and the renderer shapes
  Khmer properly, so labels, legends and exported maps are readable rather than broken clusters.
- **Cambodia built in.** Province (ADM1) and district (ADM2) boundaries ship with the app — no
  download, no projection fiddling before you start.
- **One-click area loading.** `khgis.loadArea` takes a province or district and adds its
  boundary plus roads, rivers, schools, health facilities and villages from OpenStreetMap,
  clipped to the area, with layer names in Khmer or English.
- **Workflows.** `khgis.recipe` runs four chains end to end:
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
- **LEE RS Lab, built in.** A remote sensing lab after the LEE RS Lab QGIS plugin, docked beside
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
- **A Cambodia-aware assistant.** The bundled `cambodia` skill understands province names in
  Khmer, English and loose romanisations ("Kompong Cham", "Siemreap"), and replies in Khmer when
  you write in Khmer.

## Khmer place names

All 25 provinces are matched in either language, so ភ្នំពេញ, Phnom Penh and "Phnom Penh Capital"
all resolve to the same area. `khgis.areas` lists them with both names, and a province's
districts.

## Get KHGIS

Build from source (Rust 1.90 or later):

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
cargo run --release -p rustgis -- data.geojson  # open data (or a .rgis project)
```

Every action is a command, so the Cambodia tools work from the command line too:

```sh
rustgis-cli run \
  --cmd 'project.cambodia={"khmer":true}' \
  --cmd 'khgis.loadArea={"province":"Kandal","themes":["water","places"],"lang":"km"}' \
  --cmd 'khgis.recipe={"id":"floodExposure","distance":3,"lang":"km"}' \
  --cmd 'khgis.autoLayout={"lang":"km"}' \
  --save kandal.rgis
```

## License and credits

KHGIS is licensed under [Apache-2.0](LICENSE). Its engine comes from an open-source project by
Qiusheng Wu ([@giswqs](https://github.com/giswqs)) and its contributors, under the same licence;
its copyright notice is kept in [LICENSE](LICENSE), as the licence asks.

- Noto Sans Khmer — Google, [SIL Open Font License 1.1](third-party/NotoSansKhmer-OFL.txt)
- Cambodian administrative boundaries, OpenStreetMap data via Overpass — see [ATTRIBUTION.md](ATTRIBUTION.md)
- Every other bundled asset and dependency licence: [ATTRIBUTION.md](ATTRIBUTION.md) and
  [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)

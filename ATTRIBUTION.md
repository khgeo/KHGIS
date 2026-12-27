# Attribution

Every asset file in this repository, with its source and licence. The licences of the Rust
crates KHGIS is built from, with their copyright notices, are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) (the Python package's in
[apps/rustgis-python/THIRD-PARTY-LICENSES.txt](apps/rustgis-python/THIRD-PARTY-LICENSES.txt)),
which every package ships next to LICENSE. They are generated from `Cargo.lock` by
`cargo xtask notices` (it needs `cargo install --locked --features cli cargo-about@0.9.2`);
`deny.toml` lists the licences a dependency may have. The code and data KHGIS's own crates
take from other projects (the colour maps, coordinate-system tables and borrowed code below) are
listed in `INCLUDED` in [xtask/src/notices.rs](xtask/src/notices.rs), which adds them to the
same files: each with its licence texts, kept in [third-party/](third-party/) as published, and
the EPSG tables with the acknowledgement of IOGP's ownership and a link to the dataset's terms
of use.

| File | Author / source | Licence |
|---|---|---|
| Paired binary reader-loss fixtures (`crates/engine/testdata/reading-losses/xy.*`, `xyz.*`) | The RustGIS project: one made-up point, written offline with [GDAL](https://gdal.org) 3.13.3 (FlatGeobuf and FileGDB) and [PyArrow](https://arrow.apache.org/docs/python/) 26.0.1 (GeoParquet); [fixture notes](crates/engine/testdata/reading-losses/README.md) describe the minimal data and retained files | Apache-2.0 |
| Historical release projects and preferences (`crates/engine/testdata/releases/v*.rgis`, `v*.prefs.json`) | The RustGIS project: unchanged output of the published binaries, with made-up layer data. The [fixture README](crates/engine/testdata/releases/README.md) lists writers and archive checksums. | Apache-2.0 |
| Shapefile Z/M reader-loss fixtures (`crates/engine/testdata/reading-losses/shp-*`) | The RustGIS project: independently encoded, made-up point and line records following the published Shapefile specification; byte layout in [SHAPEFILE.md](crates/engine/testdata/reading-losses/SHAPEFILE.md) | Apache-2.0 |
| XLSX reader-loss fixtures (`crates/engine/testdata/reading-losses/book-*.xlsx`) | The RustGIS project: made-up one-row workbooks, encoded as Office Open XML with Python standard-library ZIP/XML writing; [fixture notes](crates/engine/testdata/reading-losses/README.md#xlsx) describe their contents | Apache-2.0 |
| ODS reader-loss fixtures (`crates/engine/testdata/reading-losses/book-*.ods`) | The RustGIS project: made-up one-row OpenDocument workbooks, independently encoded with Python standard-library ZIP/XML writing; [fixture notes](crates/engine/testdata/reading-losses/README.md#ods) describe their contents | Apache-2.0 |
| XLS/XLSB reader-loss fixtures (`crates/engine/testdata/reading-losses/book-*.xls`, `book-*.xlsb`) | The RustGIS project: made-up one-row workbooks generated offline with SheetJS CE 0.18.5; XLSB package parts were minimized; except in `book-short.xlsb`, short cell records were independently re-encoded to the published full-cell layout; [fixture notes](crates/engine/testdata/reading-losses/README.md#xls-and-xlsb) describe contents and checks | Apache-2.0 |
| Feature-service PBF reader-loss fixtures (`crates/engine/testdata/reading-losses/feature-*.pbf`) | The RustGIS project: independently encoded, made-up point answers following the published FeatureCollection protocol buffer schema; [fixture notes](crates/engine/testdata/reading-losses/README.md#feature-service-pbf) describe contents and checks | Apache-2.0 |
| OSM PBF ring-loss fixtures (`crates/engine/testdata/reading-losses/hole-*.osm.pbf`) | The RustGIS project: independently encoded, made-up nodes, ways and relation from the published OSM PBF schema; contents and checksums in [OSM.md](crates/engine/testdata/reading-losses/OSM.md) | Apache-2.0 |
| Interface themes (`crates/ui-egui/themes/light.json`, `dark.json`) | The RustGIS project | Apache-2.0 |
| Bright stars for the night sky (`crates/render/data/bright_stars.bin`) | Positions, magnitudes and B−V colours of the 5,044 stars to magnitude 6 of the Yale Bright Star Catalogue (5th revised edition, Hoffleit and Warren, NASA Astronomical Data Center), as listed in the sky data of [khgeo/cambodia-3d](https://github.com/khgeo/cambodia-3d), repacked in 6 bytes a star | Public domain (catalogue data) |
| Cambodian administrative boundaries (`crates/engine/data/cambodia_adm0.geojson`) | Official Cambodian admin boundary shapefiles (ADM0, pcodes, v01), converted to GeoJSON; the national outline's Tonle Sap interior rings filled | As published by the data provider |
| Cambodian provinces, districts and communes 2024 (`crates/engine/data/cambodia_adm1.geojson`, `cambodia_adm2.geojson`, `cambodia_adm3.geojson.zz`) | Cambodia's 2024 administrative boundaries (province, district and commune shapefiles with Khmer and English names and codes), provided by YAM Sarath (Geoinformatics and Research Lab, RUPP) for KHGIS; Tonle Sap left out, simplified as one coverage (about 80 m for communes), reprojected to WGS 84; the communes zlib-compressed | As published by the data provider |
| Geology of Cambodia 2006 (`crates/engine/data/cambodia_geology_2006.geojson.zz`) | Save Cambodia's Wildlife, *Atlas of Cambodia*, as published by Open Development Cambodia (its GeoServer layer `map_geology_2006`), provided by YAM Sarath for KHGIS; unsimplified, reprojected from UTM 48N to WGS 84, Khmer unit names (`name_km`) added from the Geology Poster's glossary, zlib-compressed | CC BY-SA 4.0, as Open Development Cambodia publishes it |
| Census of Cambodia 2008 (`crates/engine/data/cambodia_census_2008.json.zz`, `crates/engine/data/cambodia_villages_2008.geojson.zz`) | General Population Census of Cambodia 2008, National Institute of Statistics (Ministry of Planning), its GIS data by province, district, commune and village, provided by YAM Sarath for KHGIS; reprojected from UTM 48N to WGS 84, the areas simplified to some 60 m, Khmer names (`name_km`) added from Cambodia's 2024 boundaries where code and name match, the parents' codes added to each unit, zlib-compressed | Government statistics published by the National Institute of Statistics for public use, with credit to it |
| Protected areas of Cambodia 2018 (`crates/engine/data/cambodia_protected_areas_2018.geojson.zz`) | Ministry of Environment of Cambodia, protected areas (`Kh_PA_MOE2018`), provided by YAM Sarath for KHGIS; reprojected from UTM 48N to WGS 84, simplified to some 40 m, the type's spelling corrected and its Khmer name (`type_km`) added, zlib-compressed | Government data published by the Ministry of Environment for public use, with credit to it |
| Field boundary model of Cambodia (`crates/ui-egui/data/cambodia_field_boundary.onnx`) | AgriMapper 0.10.5 by YAM Sarath: a U-Net of 0.93 million weights taught on Cambodian reference parcels, unchanged from the plugin | The author's own work, provided by YAM Sarath for KHGIS |
| Tonle Sap (`crates/engine/data/cambodia_tonlesap.geojson`) | OpenStreetMap contributors, via the HOT Export Tool "Waterways of Cambodia" (Geofabrik KHM, 2026-11-03) | ODbL-1.0 |
| KHGIS project file icon (`packaging/document.png`, `packaging/windows/document.ico`, `apps/rustgis-web/khgis-document.png`) | A sheet of paper drawn for the project, with the KHGIS emblem (the KHGIS author's own artwork, by YAM Sarath) on it | Apache-2.0 |
| KHGIS logo and app icon (`apps/rustgis-web/khgis-logo.svg`, `apps/rustgis-web/khgis-loading.svg`, `apps/rustgis-web/khgis-icon.svg`, `docs/assets/khgis-logo.svg`, `docs/assets/khgis-icon.svg`, `crates/render/src/logo.rs`) | The emblem's two layers (the ring of Khmer flame peaks with its lettering, and the globe with Cambodia and the satellite) are the KHGIS author's own artwork, given to the project by YAM Sarath and embedded in the SVG files as WebP pictures; the window icon drawn in `logo.rs` is an earlier emblem drawn for the project. The ring lettering baked into `logo.rs` is outlines of Noto Sans Khmer, the font bundled below | Apache-2.0; lettering outlines under SIL OFL 1.1 |
| KHGIS screenshots (`docs/assets/screenshots/*.jpg`) | Screenshots of KHGIS taken by YAM Sarath (khgeo). The maps in them show basemaps credited on screen: Google imagery and map data (© Google), Esri Shaded Relief (Esri, USGS, NOAA), Esri World Imagery (Esri, Maxar, Earthstar Geographics, and the GIS User Community) and Natural Earth; the LEE RS Lab screenshots show Copernicus Sentinel-2 data (modified) from Microsoft Planetary Computer and Cambodia's 2024 commune boundaries; Cambodia's census communes and geology are from Open Development Cambodia; the trees are models made in Rupa 3D Studio; the 3D relief map shows Esri 10 m Annual Land Cover 2023 (Impact Observatory, Microsoft, Esri; CC BY 4.0) on SRTM 30 m elevation (NASA/USGS) | Screenshots: Apache-2.0; basemap imagery and data remain under their providers' terms |
| User guide figures (`docs/assets/guide/en/*.jpg`, `docs/assets/guide/km/*.jpg`, `docs/assets/guide/atlas/*.jpg`) | Screenshots of KHGIS showing the World Atlas sample (Natural Earth, public domain), and pages and screens of the *Atlas of Cambodia* by YAM Sarath (2026), whose data sources are named on its pages (National Institute of Statistics, Open Development Cambodia, OpenStreetMap contributors, Copernicus Sentinel and others) | Screenshots: Apache-2.0; atlas pages © YAM Sarath, used with permission; data remain under their providers' terms |
| Khmer word list (`crates/render/data/khmer_words.z`), which says where a line of Khmer may end | The Khmer dictionary of [ICU4X](https://github.com/unicode-org/icu4x) (Unicode, Inc.), with a few words of mapping's added | Unicode-3.0 (`third-party/ICU-khmer-dictionary-LICENSE.txt`) |
| Noto Sans Khmer Regular (`crates/render/fonts/NotoSansKhmer-Regular.ttf`, `landing/NotoSansKhmer-Regular.ttf`), the Khmer interface and map text face | [notofonts/khmer](https://github.com/notofonts/khmer) (Google / Noto project) | OFL-1.1 (`third-party/NotoSansKhmer-OFL.txt`) |
| KHGIS Serif (`crates/render/fonts/KhgisSerif-*.ttf`): Liberation Serif cut to Latin, Greek and mathematical letters and renamed, for papers and equations | [liberation-fonts](https://github.com/liberationfonts/liberation-fonts) (Google, Red Hat) | OFL-1.1 (`third-party/LiberationFonts-OFL.txt`) |
| Detailed world outline (`crates/render/data/ne_10m_admin_0_countries.geojson.zz`), drawn when the map is zoomed in | [Natural Earth](https://www.naturalearthdata.com) 1:10m Admin 0 Countries, v5.1.2; every vertex kept, coordinates rounded to 5 decimal places, attributes trimmed to `ADM0_A3`, zlib-compressed | Public domain |
| Tree photo atlas (`crates/map/assets/plants.png`) | Photos by YAM Sarath (khgeo) from Rupa 3D Studio: cashew, mango and tamarind twigs, a cashew flush and cashew and mango bark, cut out of their backgrounds and packed for KHGIS | Apache-2.0 |
| `crates/map/assets/north/*.png` (32 north arrows) | A sheet of north arrows supplied by YAM Sarath, cut out with clear backgrounds; its original author isn't recorded | Supplied by the maintainer for KHGIS; no other licence stated |
| Sample data (`countries`, `cities`, `rivers`, `lakes` GeoJSON), embedded at build time from [rustgis-assets](https://github.com/opengeos/rustgis-assets/tree/main/data) | Natural Earth 1:110m, attributes trimmed | Public domain |
| Worldviews (`countries_<code>.geojson` and `original/countries_<code>.geojson.gz` on [source.coop](https://source.coop/opengeos/data/rustgis/worldviews)), downloaded by the app when one is chosen, not part of it | Natural Earth's Admin 0 Countries (1:10m) and its points of view, with the sample countries' attributes by `scripts/worldviews.py` in [rustgis-assets](https://github.com/opengeos/rustgis-assets): simplified to 1:110m density, or at their original detail | Public domain |
| QGIS test corpus (`crates/map/testdata/qgis/generated/`: styles, projects and their sample data) | Dominik Strebel ([@pick2510](https://github.com/pick2510)) for the RustGIS project: written by [QGIS](https://qgis.org) 4.2.3 through its API, from `generate.py` there; the raster image marker styles and their two images (`marker.png`, `marker.jpg`) added the same way by the RustGIS project, as were the SVG marker styles and project (QGIS 4.4.0) and their two SVGs (`icon.svg`, `marker.svg`, written by `generate.py` itself); the data is made up | Apache-2.0 |
| CFF test font (`crates/render/testdata/test-cff.otf`), read only by the PDF font tests | The RustGIS project: generated for this test with [fontTools](https://github.com/fonttools/fonttools) by the script in `crates/render/testdata/README.md`; its glyphs are made up | Apache-2.0 |
| Script-only and fallback test fonts (`crates/render/testdata/test-script-only.otf`, `crates/render/testdata/test-fallback.otf`, `crates/render/testdata/test-latin-catalog.otf`) | The RustGIS project: original square outlines and script cmap variants ([generation](crates/render/testdata/README.md)) | Apache-2.0 |
| JAXA Earth catalog test copy (`crates/tiles/tests/data/jaxa_catalog.v2.md`), read only by tests | JAXA: the [JAXA Earth API](https://data.earth.jaxa.jp/) dataset catalog ([catalog.v2.md](https://data.earth.jaxa.jp/app/mcp/catalog.v2.md)), copied on 2026-11-08 | JAXA's [terms of use](https://earth.jaxa.jp/en/data/policy/): free to use and redistribute, with credit to JAXA |
| CityGML test mesh (`crates/data/tests/data/rocking-chair.gml`), read only by tests | 97 faces of the rocking chair in OGC's CityGML 3.0 sample `Building_LOD3-EPSG25832.gml` ([CityGML-3.0Encodings](https://github.com/opengeospatial/CityGML-3.0Encodings/blob/master/Moved_to_CITYGML-3.0Encoding_CityGML/Examples/Examples-from-CityGML-2.0/building/CityGMLv3/Building_LOD3-EPSG25832.gml)), copyright (c) 2013 3DXScape, copied on 2026-11-12 and rewritten as a CityGML 2.0 object, coordinates unchanged | MIT |
| Datum grid test files (`crates/data/tests/data/grids/us_noaa_conus.tif`, `us_noaa_ethpgn.tif`), read only by the datum grid tests | NOAA's NADCON and HARN grids as converted by [PROJ-data](https://github.com/OSGeo/PROJ-data) (`us_noaa`), copied unchanged from [cdn.proj.org](https://cdn.proj.org) | Public domain |
| LERC GeoTIFF test files (`crates/data/tests/data/lerc/*.tif`), read only by the LERC tests | Written for the RustGIS project by `make_lerc.py` there with [GDAL](https://gdal.org) 3.9.3 through [rasterio](https://rasterio.readthedocs.io) 1.4.3, run only to write them; the values are made up | Apache-2.0 |
| Dissolve contour regression (`crates/analysis/testdata/dissolve-contours.json`), read only by tests | Three polygons reduced to ten vertices from the U.S. Census Bureau's [2024 TIGER/Line Census Blocks for Oregon](https://www2.census.gov/geo/tiger/TIGER2024/TABBLOCK20/tl_2024_41_tabblock20.zip) | Public domain |
| Analysis reference corpus (`crates/analysis/tests/reference/`: layers and expected results) | Written for the RustGIS project from `generate.py` there: the layers are made up; the expected results were computed by [GEOS](https://libgeos.org) 3.13.1 through [Shapely](https://shapely.readthedocs.io) 2.1.2, and distances, buffers, areas and lengths by GeographicLib in [PROJ](https://proj.org) 9.5.1 through [pyproj](https://pyproj4.github.io/pyproj/) 3.7.2, run only to write them (GEOS is LGPL-2.1, Shapely BSD-3-Clause, PROJ and pyproj MIT; none is included in or linked into KHGIS) | Apache-2.0 |

Coordinate systems are looked up by EPSG and ESRI code in the catalog of
[terrio-crs](https://github.com/opengeos/terrio) (see below), written as PROJ definitions as GDAL
3.13.3 writes them. Two EPSG codes it doesn't compute (EPSG:3752 and 22700, in
`crates/data/src/raster/crs.rs`) keep the definitions KHGIS read them by before, from PostGIS's
`spatial_ref_sys`, itself derived from the
[EPSG Geodetic Parameter Dataset](https://epsg.org) (owned by IOGP, under its
[terms of use](https://epsg.org/terms-of-use.html)): PROJ definitions that approximate it, not the
dataset itself. Two ESRI codes it lacks (ESRI:10820 and 65162, in the same file) are
Esri's projected coordinate systems from Esri's
[projection-engine-db-doc](https://github.com/Esri/projection-engine-db-doc)
(Apache-2.0), as imported into the [PROJ](https://proj.org) database (MIT) and written as
PROJ definitions by PROJ 9.7.1.
Coordinates are transformed by [terrio-crs](https://github.com/opengeos/terrio) (MIT), which
carries its own tables derived from the EPSG Geodetic Parameter Dataset (© IOGP, under its terms
of use) through PROJ's database; its NOTICE, with their sources, is in THIRD-PARTY-LICENSES.txt.
The WKT2 test corpus (`crates/data/src/raster/wkt2_corpus.tsv`) is 84 of those EPSG and Esri
coordinate systems written as WKT2 by PROJ 9.7.1 through pyproj 3.7.2 (the Italian and Swiss
rows by PROJ 9.8.1).
The ESRI datum test corpus (`crates/data/src/raster/esri_datum_corpus.tsv`) contains 42 EPSG
coordinate systems written as ESRI WKT1, 13 of them through pyproj 3.7.2, 17 Italian ones by
GDAL 3.13 and 12 on datums known by their Esri name by a PROJ 9.9.0 build. Reference coordinates
in both corpora are PROJ 9.8.1's (pyproj 3.8.0) for each row's WKT.

The GeoLibre tool suite ([geolibre-rust](https://github.com/opengeos/geolibre-rust), MIT, built
on [whitebox-wasm](https://github.com/opengeos/whitebox-wasm), MIT OR Apache-2.0) is not part of
KHGIS: the desktop app and command line run its separately downloaded `geolibre` runner, and
the web app loads its WebAssembly runner (the `geolibre-wasm` npm package, from jsDelivr, which
carries its own licence and third-party notices) when asked. Its tool names, descriptions and
categories come from the runner's manifests.

The scientific colour ramps (`crates/map/src/color/scientific.rs`) are sampled from published
colour maps: Viridis, Plasma, Inferno and Magma by Stéfan van der Walt and Nathaniel Smith (CC0),
and Cividis by Jamie R. Nuñez, Christopher R. Anderton and Ryan S. Renslow, as
[matplotlib](https://matplotlib.org) ships them (matplotlib licence); Turbo by Anton Mikhailov,
Copyright 2019 Google LLC (Apache-2.0); Batlow, Vik, Roma and Oleron from Fabio Crameri's
[Scientific colour maps](https://www.fabiocrameri.ch/colourmaps/), Copyright (c) 2020 Fabio
Crameri (MIT, through [cmcrameri](https://github.com/callumrollo/cmcrameri)); and Balance,
Haline, Deep and Topo from [cmocean](https://matplotlib.org/cmocean/), Copyright (c) 2015
Kristen M. Thyng (MIT). The Matplotlib group's colour maps (`crates/map/src/color/matplotlib.rs`)
are sampled from [rio-tiler](https://github.com/cogeotiff/rio-tiler)'s tables, Copyright (c) 2021
cogeotiff (BSD-3-Clause): matplotlib's own maps (matplotlib licence; its
ColorBrewer maps, such as Blues and RdYlBu, Copyright (c) 2002 Cynthia Brewer, Mark Harrower and
The Pennsylvania State University, Apache-2.0; its gist maps, such as gist_earth, from Yorick,
Copyright (c) 1996 The Regents of the University of California, under a BSD-style licence),
cmocean's (MIT, as above) and rio-tiler's cfastie, rplumbo and schwarzwald. The full licence
texts are in THIRD-PARTY-LICENSES.txt.
The Hydraulics group's ramps (`crates/map/src/color/hydraulic.rs`) are sampled from the map type
colours of HEC-RAS's RAS Mapper, by the US Army Corps of Engineers Hydrologic Engineering Center:
a work of the United States Government, in the public domain.

Three pieces of code follow other projects' code, and their licences are in
THIRD-PARTY-LICENSES.txt too: the reader of ArcGIS feature-service answers as protocol buffers
(`crates/data/src/esripbf.rs`) follows [Terrio](https://github.com/opengeos/terrio)'s ESRIPBF reader
(Copyright (c) 2026 Qiusheng Wu and Terrio contributors, MIT), and both follow Esri's published
[`FeatureCollection.proto`](https://github.com/Esri/arcgis-pbf) (Apache-2.0); where a label goes in an area (`pole_of_inaccessibility` in
`crates/tiles/src/symbols.rs`) follows [polylabel](https://github.com/mapbox/polylabel)
(Copyright (c) 2016 Mapbox, ISC); and telling expression filters from legacy ones
(`is_expression_filter` in `crates/tiles/src/style.rs`) follows the
[MapLibre style specification](https://github.com/maplibre/maplibre-style-spec) (Copyright (c)
2020 MapLibre contributors and Mapbox, BSD-3-Clause).

Icons are original vector drawings in code (`crates/ui-egui/src/icons.rs`). Fonts are not
bundled: the interface uses an installed system sans-serif when one is found, otherwise the
Ubuntu Light face that ships inside `epaint_default_fonts` (Ubuntu Font Licence 1.0). For an
interface language those faces cannot draw, the app downloads a fallback from
[rustgis-assets](https://github.com/opengeos/rustgis-assets/tree/main/fonts), where each font's
licence is kept beside it: Noto Sans SC, TC, JP or KR for Simplified Chinese, Traditional Chinese,
Japanese or Korean; Noto Sans for extended Latin, Noto Sans Bengali, Noto Sans Lao; and
Vazirmatn for Arabic script (all SIL Open Font License 1.1). Khmer uses Noto Sans Khmer Regular, bundled in
`crates/render/fonts/` so it needs no download ([notofonts/khmer](https://github.com/notofonts/khmer),
SIL Open Font License 1.1; licence in `third-party/NotoSansKhmer-OFL.txt`).

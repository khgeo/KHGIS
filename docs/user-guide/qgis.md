# QGIS layout and QGIS plugins

KHGIS opens in a layout QGIS users know: a menu bar, icon toolbars, the **Browser** and
**Layers** docked on the left, the **Processing Toolbox** on the right and the status bar along
the bottom. It also runs the Processing algorithms of your own QGIS — QGIS's toolbox and every
installed QGIS plugin that adds Processing algorithms — on KHGIS's layers.

## The layout

<figure markdown="span">
  ![KHGIS in the QGIS layout, with the Browser, Layers and Layer Styling panels and Cambodia's geology](../assets/screenshots/geology.jpg)
  <figcaption>The QGIS layout: menus, toolbars, Browser and Layer Styling.</figcaption>
</figure>

<figure markdown="span">
  ![KHGIS with the ribbon interface on a Google Terrain world map](../assets/screenshots/ribbon.jpg)
  <figcaption>The ribbon, from Settings › Interface.</figcaption>
</figure>

| QGIS | KHGIS |
|---|---|
| Project, Edit, View, Layer, Settings, Plugins, Vector, Raster, Web, Processing, Help menus | the same menus, plus **Cambodia** (load a province or district, one-click workflows, A4 map) |
| Project, Map Navigation, Attributes, Digitizing, Data Source Manager and Plugins toolbars | the same toolbars, moved as in QGIS: drag a toolbar by its grip (the dots at its start) between two others, onto another row, or above or below the rows for a row of its own. A row too long for the window goes on over another line, so no button is hidden. Right-click the toolbars (or **View › Toolbars**) to show or hide each, or **Reset Toolbar Positions**. KHGIS remembers where they are |
| Browser and Layers panels | docked on the left; drag the bar between panels to resize. The Layers panel has QGIS's toolbar: Layer Styling, Add Group (with the layers picked), Add Layer, Attribute Table, Expand All, Collapse All and **Remove Layer** |
| Basemap | the **Basemap** row at the bottom of the Layers panel: click it to switch between Google Satellite (the default), the other Google maps, Esri Shaded Relief, Esri World Imagery, Esri World Topographic, Esri Light Gray Canvas, OpenStreetMap and the basemaps KHGIS draws without internet |
| Status bar: Coordinate, Scale, Rotation, CRS | the same, in that order: the pointer's coordinates (click to change their format), the scale (type one or pick it), the rotation in degrees, and the coordinate system (click to change it) |
| Dock panels: drag a panel's title to tab it with another, stack it, or move it to the other side | the same: drag a panel's tab onto another panel's tabs or middle to tab them, onto its top or bottom edge to stack, or to the window's left or right edge; right-click a tab to move it without dragging. KHGIS remembers the arrangement |
| Processing Toolbox | the Tools pane on the right (**Processing › Toolbox**) |
| Locator bar | **Command Search** (Ctrl+K), top right |
| Layer Styling panel | **Layer › Layer Styling**: the layer at the top, Symbology / Labels / Diagrams / Information down the left (a raster: Symbology / Information), the renderer (Single Symbol, Categorized, Graduated, Proportional Symbols) or a raster's render type in a list |
| Feature Attributes form after digitizing | the same: finishing a point, line or polygon (double-click, right-click or Enter) opens a form with a box for each field; **OK** adds the feature with its values (one step to undo), **Cancel** leaves it out. A text field's **▾** lists the values it already has (the classes of a training layer). **Remember the last values** fills the form with the last ones; **Settings › Suppress Attribute Form After Feature Creation** turns the form off |
| Print Layout window | opening a layout swaps in the layout's own menus (Layout, Edit, View, Add Item, Atlas), QGIS's Layout, Navigation and Actions toolbars along the top, the **Toolbox** down the left (Select/Move Item, Move Item Content, then each item to add) and **Items** over **Item Properties** on the right; **← Back to Map** returns |

Every menu entry and toolbar button runs a KHGIS command, and the ribbon's tools are in the menus
too: **Project** (Publication Layout, Layout Wizard, Import Layout, Reports, Presentations, New
Notebook, Thumbnail; Import/Export adds Capture Map to Clipboard and the report, presentation and
animation exports), **Edit** (Transform Selected, Move Shared Vertices, Trace Edges, new features'
elevation, Dynamic Text), **View** (Navigation, Display, Animation, Browser View, Layer Explorer,
more Panels, bookmarks to go to or remove), **Layer** (DXF, Sample Data, New Layer From Template,
Copy Layer Path, Reload Data, Drawing, Display Filters, Styles, Data), **Raster** (Raster Analysis,
Rotation, Export Raster), **Web** (Open Data Portals), **Processing** (Environments, Tasks,
Workflow Manager), **Settings** (Measurement Units, Theme, Interface Scale, Threads, Autosave,
Datum Grids, Sharp Tiles, the Mobile interface) and **Help** (Command Search, Diagnostic Monitor,
Report a Problem). The layout designer's **Add Item** has the Topographic Sheet (margin,
declination, sheet index, legend items) and Exploded Layers; its **Layout** menu Capture Layout to
Clipboard and Refresh Map Series.
**View › Toolbars › Ribbon** shows the ribbon below the toolbars at any time.

The **ខ្មែរ | EN** switch at the top right changes the interface language in one click.

**Settings › Interface** switches between the QGIS layout and the ribbon; KHGIS remembers the
choice. **Settings › Options…** has the rest of the settings (theme, interface scale, language,
start-up project, autosave…).

## Browser panel

As QGIS's Browser: a toolbar (**Add Folder…**, **Refresh**, **Collapse All** and a filter) over
a tree of **Favorites**, **Spatial Bookmarks**, **Project Home**, **Home**, the computer's drives,
**XYZ Tiles** and the **Project**'s maps and layouts. Folders open in place; a double-click adds
a file to the map (a Shapefile is listed by its `.shp` and opens with its `.dbf`, `.shx` and
`.prj`), opens a project, or adds an XYZ basemap.

In the web app, **Add Folder…** asks for a folder on the computer (Chrome and Edge; Firefox and
Safari can't open local folders): it is listed under Favorites, kept for the next visit, and the
browser asks once per visit to read it again. Right-click a folder to remove it from Favorites.

## Print layout

<figure markdown="span">
  ![A print layout of a geologic map poster of Cambodia, with Khmer and English titles and a legend table](../assets/screenshots/print-layout.jpg)
  <figcaption>A Geologic Map of Cambodia poster in the print layout.</figcaption>
</figure>

As QGIS's Layout window: the **Layout** toolbar (Save, Save as Template, Print, Export, Undo,
Redo), **Navigation** (Zoom Full, Zoom In, Zoom Out, Zoom to 100%) and **Actions** (Raise,
Lower, Bring to Front, Send to Back, Duplicate, Lock/Unlock, Delete) along the top; the
**Toolbox** down the left: **Select/Move Item**, **Move Item Content** (pan and zoom the map in a
map frame), then Add Map, Picture, Label, Dynamic Text, Legend, Scale Bar, North Arrow, Rectangle,
Ellipse, Arrow, Attribute Table, Chart and Color Bar. On the right, **Items** lists every item,
the top one first, with a box to show it and a lock; a click selects it, and its settings are in
**Item Properties** below.

Every toolbar tool has an icon of its own, and a test keeps it so: a new tool without one, or
two tools sharing one, fails it.

## Layer Styling

**Single Symbol** is laid out as in QGIS: the symbol's preview beside its tree of symbol layers
(**Fill › Simple Fill**, **Line › Simple Line** or **Marker › Simple Marker**), and the
properties of the one picked below it. The top node has the symbol's **Color** and **Opacity**;
the simple layer has its colours, outline width and (points) size and shape. For a polygon, **+**
stacks a fill on it (a line pattern to start with; change it to a colour, a point pattern, a
gradient or a shapeburst), **−** removes the one picked, and the arrows move it up or down.

Below is the symbol gallery: KHGIS's symbols (hatched, outlined, gradient, water, forest… for
polygons; roads, rivers and dashed lines; coloured markers), searched by name, and **My
Symbols**: **Save Symbol…** keeps the layer's symbol there for any layer of its kind
(right-click one to remove it). A click on a symbol styles the layer with it, one step to undo.
**Advanced** has **No Fill**, data-defined size and colours, and **Import QGIS Style…**. A line's
stacked strokes and a point's marks are in **Strokes** and **Marks** below.

**Categorized** and **Graduated** list their classes as QGIS does: a checkbox to draw a class
or not (the one in the header switches every class), its symbol (click to change its colour), its
value (a Graduated class's range) and its legend label (type to change it). Below are
**Classify** (the classes again from the data), **+** (Categorized: a value of the field without
a class, or one typed; Graduated: the widest class split in two), **−** (the class picked by its
value; a Graduated class is joined to the next) and **Delete All** (Categorized; its features are
then drawn as all other values). A switched-off class isn't drawn, labelled or picked on the map,
nor listed in a layout's legend, and goes to QGIS switched off in **Save As GeoPackage for
QGIS**.

A raster's **Render type** uses QGIS's names: Multiband color, Paletted/Unique values,
Singleband pseudocolor (stretched, or in classes), the file's own palette, and Hillshade.
**Paletted/Unique values** lists its values in a table with their colour and label: click a
colour to change it, type a label (whole-number classes), and use **Classify** (a colour for
each value in the band), **+**, **−** (the value picked) and **Delete All** below.

**Layer Rendering** (at the bottom) has the blending mode and opacity, and for a raster its
brightness, saturation, contrast, gamma and **Invert colors** (QGIS styles bring their
saturation and inverted colours with them). Diagrams (pie and bar charts of numeric fields) are
on their own page, as in QGIS.

At the foot of **Layer Styling** are undo and redo, and **Live update** (on by default), which
shows every change on the map at once. Turn it off to change the style first and see it on the
map when you press **Apply**, as in QGIS. A raster's style always shows at once.

## Continue in QGIS: Save As GeoPackage for QGIS

**Project › Save As GeoPackage for QGIS…** saves the map as one `.gpkg` file that QGIS opens and
keeps working with — on the desktop and in the browser (where it downloads):

- every vector layer as a GeoPackage table, in longitude/latitude (EPSG:4326);
- each layer's style (single symbol, categories, graduated classes, proportional symbols, labels,
  transparency, scale range) as the table's default style, so the style comes with a layer
  however it is added in QGIS;
- a class map (a classification, a labelled map, WorldCover: a colour per class value) with its
  class values, as a GeoPackage gridded coverage that QGIS reads as one band, drawn by QGIS's
  Paletted/Unique values renderer with each class's colour and name, so its legend, areas and
  reclassification work in QGIS;
- every other raster layer (a downloaded image, an index) as GeoPackage tiles, drawn as KHGIS
  shows it, so a false-colour composite looks the same in QGIS; its values stay in KHGIS (export a
  GeoTIFF with **Layer › Save As** for analysis in QGIS);
- the print layouts, as QGIS print layouts (**Project › Layout Manager** in QGIS): map frames
  with their extent, grid and extent indicator, text, legend, scale bar, north arrow, pictures,
  rectangles, ellipses and lines, where they were on the page; tables, charts and colourbars are
  named in a message, as QGIS has no matching item here;
- a QGIS project inside the GeoPackage with the layers in their order, the XYZ web tile layers
  (satellite imagery, OpenStreetMap…) and the view.

In QGIS: **Project › Open From › GeoPackage**, or drag the file into QGIS and open the project
listed under it in the Browser. QGIS can edit the layers and save the project back into the same
file. The project finds its layers by the file's name, so name the file as you save it: the
desktop asks where to save, and the browser asks for the name before it downloads (an untitled
project is offered a name with the date and time). Don't rename the file afterwards; if the
browser saved it as `name (1).gpkg`, rename it back. If QGIS shows **Handle Unavailable
Layers**, the file was renamed: press **Auto-Find**, then **Apply Changes**. What isn't saved is
listed in the messages.

Back in KHGIS, **Project › Open** opens such a GeoPackage as its project (a GeoPackage without one
has its layers added), on the desktop and in the browser. In the browser's **Browser** panel a
GeoPackage in a connected folder opens to list its layers and tables, and **QGIS project** at
the top when one is stored in it: double-click it to open the project, its layers read from the
GeoPackage.

KHGIS projects themselves save as `.kgis` (older `.rgis` projects still open).

## LEE RS Lab

The **LEE RS Lab** panel (a tab beside Layer Styling; also **Raster › LEE RS Lab** and the
Cambodia menu) brings the LEE RS Lab QGIS plugin's lessons into KHGIS, so a class can do them in
the browser with no QGIS installed. Slow steps run in the background on the desktop, with their
progress and Cancel at the top of the lab; a run of steps (download, merge, clip…) goes one after
another by itself. Each step is a card: click its title (or the arrow before its number) to fold it to
its title and back, so a long card, such as the clusters' list, stays out of the way.

**1 Data**

- **Study area**: a province, district or commune (the 2024 boundaries are bundled: 25
  provinces, 209 districts and 1,702 communes, named in English and Khmer, so no network is
  needed to pick one), the map view, or a polygon layer of your own. *Clip to the area's shape*
  cuts the image to the boundary, not just its box.
- **Datasets** (Microsoft Planetary Computer, no account): Sentinel-2 (10 m), Landsat 8–9 and
  Landsat 4–7 (30 m), Sentinel-1 radar VV/VH in dB, the Copernicus 30 m DEM (with slope), ESA
  WorldCover and Esri land cover (10 m, class names filled in), and JRC surface water occurrence.
- Imagery is searched by date and scene cloud cover. *Mask clouds and shadows* uses Sentinel-2's
  scene classes (SCL) or Landsat's QA_PIXEL bits. *Dates in the composite* above 1 makes a median
  composite of the picked date and the next clearest ones, which fills the clouds.
- Each tile is downloaded clipped to the area, and the tiles merged into one image: six bands of
  surface reflectance (Blue, Green, Red, NIR, SWIR1, SWIR2) for optical imagery. A large area gets
  larger cells (at most 2,500 across), and the lab says so.
- **Multi-season stack** (Sentinel-2 and Landsat): a median composite of each season of one year
  (early dry Dec–Feb, late dry Mar–May, wet Jun–Oct) and its NDVI, all in one image with bands
  named `dry1_NIR`, `wet_NDVI`…, ready to classify: rice, other crops and forest differ most
  between seasons.

**2 Enhance**: band combinations (natural colour, colour infrared, agriculture, urban,
land/water, vegetation, or any R/G/B); stretches (min–max, percent clip, standard deviation,
histogram equalization); ten indices (NDVI, GNDVI, SAVI, EVI, NDWI, MNDWI, NDMI, NDBI, BSI, NBR);
band math with your own formula; spatial filters (mean, median, Gaussian, sharpen, Sobel,
Laplacian, emboss, minimum, maximum); principal components (with each one's explained
variance); and a **feature stack** for classification: the image's bands plus NDVI, NDWI, NDBI,
GLCM texture of the NIR band (contrast, homogeneity, entropy) and another layer (another date,
radar or elevation).
**Look at the image**: the **spectral profile tool** (click the map; each click adds that pixel's
value in every band to a line chart, up to six), a histogram of any band and a **feature space**
plot (the density of two bands' values against each other).


<figure markdown="span">
  ![A Sentinel-2 multi-season stack of Chheu Teal commune in colour infrared, with the LEE RS Lab's histogram and feature space plot](../assets/screenshots/lee-enhance.jpg)
  <figcaption>2 Enhance: a multi-season Sentinel-2 stack of Chheu Teal commune (Battambang) in colour infrared, with a histogram and a feature space plot.</figcaption>
</figure>

![K-means clusters of Kong Pisei district named and merged into classes](../assets/screenshots/lee-classify.jpg)

**3 Classify**

- **Classes (legend)**: one class list (id, name, colour) for the whole tab — cluster labelling,
  the magic wand, classification colours, point labelling and change. Start from a scheme (RS Lab
  default 6 classes, LULC level 1, Auto 7 from WorldCover, ESA WorldCover's 11), edit, add or
  remove classes, and save or open the list as CSV.
- Unsupervised: K-means or ISODATA (clusters split and merged between a fewest and most). The
  clusters are then listed with their area, %, a **hint** read from their spectrum (water,
  built-up, bare, crop, forest…; from the seasons in a multi-season stack) and a **→ class**
  box. Click a cluster to zoom to an example pixel of it on imagery (again for another);
  **Suggest classes from hints** fills the empty boxes; **Split selected cluster into** 2–6
  re-clusters a mixed one; **Plot cluster spectra** draws their mean spectra; **Create labelled
  map** merges the clusters into their classes, named and coloured from the list.
- **Spectral library (no training).** A spectral signature is how a kind of surface looks to a
  satellite: its reflectance in each band from blue to shortwave infrared (water is dark
  everywhere, plants are dark in red and bright in near infrared, soil and built-up areas grow
  brighter towards the shortwave infrared), its radar backscatter, and how both change through
  the year. The library keeps signatures by name, colour and **Level 1 class** (Forest,
  Agriculture, Grassland / shrubland, Wetland, Water, Built-up, Barren, Other), and classifies an
  image with them without drawing anything:
  1. Pick the image in step 1. Bands are read by name or wavelength: Blue, Red, NIR, SWIR1,
     B04, B8A, nir08 for optical bands (stored as reflectance × 10,000 they are read as
     reflectance); VV, VH (C-band, Sentinel-1) and HH, HV (L-band, ALOS-2 PALSAR, NISAR) for radar,
     in dB (`VV dB`), as linear power or as PALSAR's numbers (turned to dB, and said); elevation,
     slope, LST and the Satellite Embedding's A00–A63. The card says what the image gives.
  2. Tick the classes to look for, one by one or a whole Level 1 class at once. The chart shows
     the ticked signatures' **Spectrum**, or an index or radar band **Through the year**: classes
     whose lines lie close together will be mixed up.
  3. Under **Compare**, tick what to compare: **Optical bands**, **Radar**, **Indices**,
     **Temporal metrics** and **Other** values. The defaults are optical bands and radar for one
     date, and radar, indices and temporal metrics for a time series. **Indices** lists them all:
     the optical ones of the GEE LULC Toolkit (NDVI, GNDVI, EVI, EVI2, SAVI, MSAVI, OSAVI, ARVI,
     VARI, GCVI, NDWI, MNDWI, NDMI, AWEI_NSH, AWEI_SH, WRI, NDBI, UI, IBI, BSI, NBR, the
     tasselled cap's TCB, TCG and TCW, and the red-edge NDRE1, NDRE2 and CIre) and the radar ones
     (VH/VV and HV/HH in dB, RVI of C- and L-band, RFDI, NDPI), worked out from each period's
     bands; a few that tell land covers apart best are ticked to begin with (NDVI, NDWI, MNDWI,
     NDMI, NDBI, BSI, NBR, VH/VV, RVI, HV/HH, RFDI). Ticking every vegetation index weighs
     vegetation many times over, so tick few.
  4. Choose how: **Automatic** (the default), **Spectral angle (SAM)**, which compares the shape
     of optical spectra so shade and brightness don't matter, or **Standardized distance**, which
     counts each feature's difference in its spread within a class — from the training pixels a
     signature was saved from, else a typical one (0.03 of reflectance, 1.5 dB of backscatter,
     0.08 of NDVI…) — so reflectance, decibels and indices weigh alike. **Leave unclassified
     beyond** an angle (8–15°) or a distance (3 spreads) leaves pixels like no signature black,
     to show what the library is missing.
  5. Choose the **Map**: **Level 2** (each signature a class), **Level 1** (their Level 1
     classes) or **Both** (two maps). **Confidence layer** adds how much nearer the best class was
     than the next (0–100): low values show where to check or add training. **Refine with a
     random forest** trains a random forest on the most certain pixels of each class (up to
     1,500 each), from every feature compared, and classifies the image again: usually the most
     accurate, as it learns the image's own spread of each class.
  6. **Classify with library**: the class map is named and coloured by the signatures, with each
     class's share of the image (and each Level 1 class's).

  **Time series, indices and temporal metrics.** Many covers look alike on one date and differ
  through the year: rice is flooded in July (dark to radar, low NDVI), green in September and
  harvested in November; evergreen forest stays green; deciduous forest browns in the dry season;
  dry-season rice is green in February. A signature can hold, for each date or season, bands,
  radar and indices, and the **temporal metrics** of each index and radar band through the
  year: maximum, minimum, mean, amplitude, standard deviation, and from five periods up the 20th
  and 80th percentiles. A time series is read from its band names: RS Lab's **multi-season
  stack** (1 Data: `dry1_Red`, `wet_NDVI`, … for Dec–Feb, Mar–May and Jun–Oct) works as it is;
  so does a stack of dates or months named like `2026-03-15_B04`, `NDVI_2026-03`, `VH_dB_Jul`,
  `NDVI_Mar` or `September_EVI`, and a stack of temporal metrics such as the GEE LULC Toolkit's
  (`blue_p20`, `NDVI_stdDev`). Any date in a month counts as that month, of any year, so a
  signature saved one year fits the next, and monthly values give the seasons too.

  The library starts with **starter** signatures, typical values for Cambodia's lowlands written
  to get you going, not measured: water, turbid water, forest, deciduous forest, tree plantation
  (rubber, cashew), green rice, flooded paddy, shrub/grassland, bare soil, built-up, sand and
  cloud with reflectance in six bands and C- and L-band backscatter; and a year of monthly NDVI
  (and Sentinel-1 VH for rice, water, forest, built-up and seasonally flooded land) for the
  covers that differ by season, with wet-season, dry-season and double-crop rice, upland crop
  (cassava) and seasonally flooded land too. Signatures from your own image fit it far better —
  season, haze and sensor all shift a spectrum — so under **Add signatures from your image**:
  **Save training classes** saves each class of the training polygons (step 4) with its mean and
  spread in every feature the image gives; **Save profile points** saves the mean of the spectral
  profile's points on the image (Identify a pixel to add one) under the class name typed, in the
  **Level 1** class chosen (else read from the name: rice and paddy are Agriculture, …). A saved
  signature with a starter's name takes its place. **Export CSV…** saves the library (name,
  colour, group, source, a column a feature and `±` columns for the spreads) to keep or share,
  and **Import CSV…** reads one back, or a table of your own (feature columns named Blue, Red,
  NIR, SWIR1, VV, VH, B02, wet_NDVI, m03:ndvi…). On the desktop the library is kept in KHGIS's
  data folder for every project; in the browser it lasts until the page closes, so export it.
  Commands: `raster.signatureLibrary` and `raster.classifyLibrary`.
- Supervised, trained from polygons you draw (**Create training layer**, then Toggle Editing and
  Add Polygon Feature; when the polygon is finished, type its class in the form's name box) or **from a land cover map** (WorldCover or Esri
  downloaded in 1 Data): Random Forest (with each band's importance), k-Nearest Neighbours,
  Maximum Likelihood, Mahalanobis Distance, Minimum Distance, Spectral Angle Mapper and
  Parallelepiped. **Training signatures** plots each training class's mean spectrum (classes
  whose lines lie close will be confused). The **magic wand** draws training polygons for you:
  press a class's button (or type the class) and click the map, **Undo last** takes the last one
  back, and each button counts its polygons; the pixels around the click that are like it (within the similarity
  tolerance, in standard deviations of each band) become one polygon of that class. The training accuracy is shown (optimistic: the pixels taught it).
- Clean-up: a majority filter and a minimum mapping unit (sieve). **Class map to polygons** turns
  each patch into a polygon with its class and hectares.
- A classification is drawn in the class list's colours; **Apply class colours** does the same
  for any class map, and the class areas show as a bar chart.
- Accuracy: **Generate validation points** with a sample design — Cochran's total for the
  accuracy expected and its margin, shared out by class area with a minimum per class
  (recommended), or equally, or a fixed number per class. **Label the points** goes through
  them one by one: the map zooms to each, a button per class labels it, **Next unlabelled**
  moves on, and the map's class can be hidden for blind labelling. Then **Compute accuracy**: error matrix, overall accuracy,
  kappa, user's and producer's accuracy, and area-adjusted estimates with 95 % confidence
  intervals (Olofsson et al. 2014). Polygons of known classes work as reference too. **Export CSV**
  saves the error matrix and the figures. **Send to: Document** puts them as a paper has them: each class's user's and
  producer's accuracy and area with 95 % intervals, and the error matrix in samples and as shares of the area. The
  result is kept in the **Statistics** tab, whose **Accuracy of a Classification** does the same for a table with the
  map's class and the true one (with the classes' mapped areas when you give them).


<figure markdown="span">
  ![A K-means classification of Chheu Teal commune labelled as forest, agriculture, built-up and water, with the supervised classification settings](../assets/screenshots/lee-classify.jpg)
  <figcaption>3 Classify: K-means clusters labelled into classes, and the Random Forest settings with the magic wand's class buttons.</figcaption>
</figure>

<figure markdown="span">
  ![A Random Forest land cover map of Chheu Teal commune with validation points, an error matrix and area-adjusted estimates](../assets/screenshots/lee-accuracy.jpg)
  <figcaption>Accuracy: validation points from Cochran's sample design, the error matrix, kappa and area-adjusted estimates with 95 % confidence intervals.</figcaption>
</figure>

**4 Change**: two class maps compared from → to: the change map, a Sankey diagram, gains and
losses per class and the largest changes. Maps numbered differently (WorldCover and a
classification trained on it) are matched by class name. Image differencing (difference, ratio,
percent) compares two images or indices.

![Validation points, the error matrix and area-adjusted estimates](../assets/screenshots/lee-accuracy.jpg)

![Five indices made by a script in 5 LEE](../assets/screenshots/lee-scripts.jpg)

**5 LEE**: Earth-Engine-style scripts, as in LEE RS Lab, run here with no Python installed and
no account. Ten examples (true colour and NDVI, water with MNDWI and Otsu, terrain, WorldCover
statistics, land-cover change, burn severity dNBR, Sentinel-1 floods, K-means, surface water, an
indices pack) load into the editor; **Run script** runs it. The study area of 1 Data is `aoi`.

```python
s2 = (lee.ImageCollection("sentinel-2").filterDate("2025-11-01", "2026-03-31")
        .filterMetadata("eo:cloud_cover", "lt", 30).limit(6))
img = s2.median()
ndvi = img.normalizedDifference("nir", "red").rename("NDVI")
Map.addLayer(ndvi, {"min": 0, "max": 0.9, "palette": "RdYlGn"}, "NDVI")
print("mean NDVI:", ndvi.reduceRegion("mean"))
```

The language is the part of Python these scripts use: assignments (also `d[k] = v`), lists,
dicts, `for` loops, `print`, `%` formatting, `round`, `len`, `min`, `max`, `sum`, `sorted`,
`range`. Images: `lee.ImageCollection(name)` with `filterDate`, `filterBounds`,
`filterMetadata("eo:cloud_cover", "lt", n)`, `limit`, `select`, `size`, `median`, `mean`,
`mosaic`, `first`; `lee.Image.load("dem"|"worldcover"|"lulc-annual"|"surface-water", year)`;
`lee.Image("a layer")`; and on images `normalizedDifference`, `expression` (band names in the
formula), `select`, `rename`, `+ - * / **`, `add`, `subtract`, `multiply`, `divide`, `gt`, `lt`,
`gte`, `lte`, `eq`, `neq`, `And`, `Or`, `Not`, `updateMask`, `clip`, `slope`, `aspect`,
`hillshade`, `cluster(k=…)`, `otsu()`, `reduceRegion("mean"|"median"|"min"|"max"|"sum"|"count"|"stdDev")`,
`classAreas()`, `bandNames()` and `grid.scale`. `Map.addLayer(image, vis, name)` takes `bands`,
`min`, `max` and a `palette` name (ColorBrewer and matplotlib names, `_r` reversed);
`Map.centerObject(aoi)`; `Chart.bars(dict, title)`; `lee.config(scale=30)` sets the cell size.
Images are made only when needed (downloads and steps run in the background, then the script
runs again from the top, with what it already made, printed or drew kept). **Save…** and **Open…** keep scripts as `.py` files; **API** lists what scripts can use. Not yet: `lambda`,
`map` over a collection, `if`, `def` and `import`.

![The A4 layout of Kong Pisei district's land cover](../assets/screenshots/lee-map.jpg)

**7 Map**: the A4 layout with a title made from the area and the date (in Khmer, e.g.
*ផែនទីការប្រើប្រាស់ដី និងគម្របដី ស្រុក/ខណ្ឌ … ខេត្ត… ឆ្នាំ២០២៥*), the **PDF report** (an A4
page with the map, north arrow, scale bar and legend, the class areas as a table and a bar
chart, the accuracy and the largest changes, and the data credits, then saved as PDF), the
**3D relief map** and Cambodia 3D.

<figure markdown="span">
  ![An A4 print layout titled LULC of Chheu Teal commune, 2026, with the land cover map, an overview map, a legend and data sources](../assets/screenshots/lee-map.jpg)
  <figcaption>7 Map: the A4 layout of the land cover map, with an overview, legend, scale bar, graticule and data sources.</figcaption>
</figure>

Commands the lab uses, which scripts can use too: `raster.process` (`stack`, and `merge` with
`maskBand`/`maskValues`/`maskBits`, `combine: "median"`, `nodata`, `scale`, `offset`,
`decibels`), `raster.classify` (`method: "isodata"`), `raster.classifySupervised` (`method`,
`trainingRaster`), `raster.filter`, `raster.pca`, `raster.texture`, `raster.sieve`,
`raster.crossTab`, `raster.classAreas`, `raster.accuracy`, `raster.samplePoints` and
`raster.classNames`, `raster.magicWand {layer, lon, lat, tolerance, addTo, class}` and
`raster.toPolygons`; band math also takes comparisons (`>`, `==`…, giving 1 or 0), `&`, `|`, `^`
and `sqrt`, `abs`, `log`, `ln`, `log10`, `exp`, `min`, `max`.


### Temporal signature

**Temporal signature** (in 1 Data › Look at the image, 3 Classify, or the Console's header)
opens in the **Console** on the right (**⇩ Under the map** moves it to a panel under the map, and
**⇥ Console** back) with a year of Sentinel-2
indices (NDVI, LSWI, MNDWI; or the six bands) and Sentinel-1 radar (VV, VH) for a pixel (**Pick a
pixel**) or a training polygon (the one drawn or selected, while **Follow training** is ticked),
read date by date from the Planetary Computer. It is matched with reference curves of Cambodia's
land covers and your own (**Keep as reference**) by dynamic time warping, so a field planted
weeks later still matches; it runs rice's flood-then-growth test; and **Check all training**
flags the training polygons unlike their label.

- **Years** reads one agricultural year (starting in the month beside it, May by default), or up
  to six together: set the first and last year, or click **2 years**, **3 years** or **5 years**.
  Fewer dates a month are read the more years there are.
- With several years, **Timeline** draws them one after another, each year's start marked; drag
  across the chart to zoom into a date range (**All dates** or a double-click shows them all again).
  **Compare years** draws one value (chosen under the chart, NDVI first) through each year's season
  over the others, each year in its colour; click a year in the legend to hide it.
- **Save to Spectral Library** saves the year matched as a signature (its monthly bands, indices
  and radar with their spreads) under a name and Level 1 class: it is kept after KHGIS closes (on
  the desktop in KHGIS's data folder, in the browser with its settings), matched with from then on
  (★), and used by **Classify with library**. After **Check all training**, **Save classes to
  Spectral Library** saves each training class's polygons together (the flagged ones left out) as
  one signature.
- **📌 Pin** keeps the chart (and the years' table) in the Console, to compare with others.
- **Year by year** lists what each year looks like, whether it passed the rice test, and its NDVI
  peak, and flags a year whose land cover changed from the year before (forest cleared for rice,
  say). **Match** (or a click on a year in the table) chooses the year matched below, tested,
  checked with Check all training and kept as a reference: the last unless you pick another.

### Console

The **Console** (Raster › Console, the Console toolbar button, or View › Panels; the ribbon's
Imagery › Labs) is a pane on the right for results, as Google Earth Engine's Console: the temporal
signature with room for its chart, what the LEE script prints and charts, and a feed of charts and
tables pinned with 📌 and the lab's messages, newest first. **Copy** copies one (a table or chart
as CSV), **Copy all** every one, **✕** removes one and **Clear** all of them. Dock it beside or
under LEE RS Lab to see both.

Index layers (NDVI, MNDWI, NDBI, LST…, named so) are added in colour: vegetation indices from red
through yellow to green, water and moisture indices from brown to blue-green, built-up and bare
ground from yellow to red, and temperature in the heat ramp.

## GEE LULC Toolkit

The GEE LULC Toolkit QGIS plugin, built in: **Raster › GEE LULC Toolkit (Google Earth Engine)**,
the globe button on the data toolbar, or `ui.pane.geeLulc` (with `{"step": n}` to open a tab).
Its tabs are numbered step cards like LEE RS Lab's; the next step has the accent border, a done
step a green ✓. The study area is LEE RS Lab's, so a commune chosen in one is the area in both.

The work runs on Google Earth Engine through the **KHGIS GEE bridge** (`packaging/gee-bridge`), a
small Python service that runs the plugin's own `gee_utils` and `auto_lulc` code unchanged, under
one Earth Engine service account. Students only need its address (and token, if it has one).

| Tab | What it does |
|---|---|
| Setup | The bridge's address and token, **Connect** (checks `/health`), and the study area. |
| 1 Data | Sentinel-2, Landsat 8/9, Sentinel-1, S2 + S1 fusion or Google Satellite Embedding; dates, cloud cover, median/mean/min/max; vegetation, water, built-up, tasseled cap and red-edge indices, radar ratios, dry/wet percentiles, temporal std, NDVI over time, LST and NASADEM terrain. **Build Stack** adds the stack and a true-colour image. |
| 2 Samples | Cochran's sample size from the expected accuracy and margin, a minimum per class, stratified by ESA WorldCover (proportional or equal) or simple random, split into training and validation. |
| 3 Label | A point at a time, zoomed and flashed on the Esri imagery basemap: click its class (the toolkit's eight, or LEE RS Lab's list). The WorldCover hint can be hidden for blind labelling. |
| 4 Classify | Random Forest, Gradient Tree Boost, CART or SVM (or all four compared), or K-Means, X-Means, Cascade K-Means or LVQ clusters; a 3×3 majority filter, a minimum mapping unit, hole filling and smoothing. The report: overall accuracy and kappa, the error matrix, Olofsson's area-adjusted accuracy and areas with 95 % intervals, band importance and the validation points that disagree. |
| 5 Signatures | Class means in every band (a spectral chart) and Jeffries-Matusita separability (under 1.9 in red or plain: worth a look). |
| 6 Map | The A4 layout of the class map with the accuracy note, in Khmer or English. |
| Auto LULC | The toolkit's automated hierarchical Random Forest trained on WorldCover 2020/2021: one year, or change between two with the main from → to flows. Its accuracy is agreement with WorldCover, not field-checked. |

### Running the bridge

On this computer: `pip install -r packaging/gee-bridge/requirements.txt`, `earthengine
authenticate`, then `python packaging/gee-bridge/khgis_gee_bridge.py --project <project>` and
**Use this computer's bridge**. For the web app and a class, deploy it to Cloud Run with a service
account registered for Earth Engine; see `packaging/gee-bridge/README.md`. GeoTIFFs come back as
Earth Engine download links read through the bridge's `/proxy`, so large areas are downloaded at
a coarser scale (the panel says so). Each result is also shown at once as Earth Engine's own map
tiles, as the toolkit shows it in QGIS: the stack in true colour, clusters and classes in their
colours, at full resolution however large the area. Those tiles last some hours (Earth Engine's
map links expire), so the downloaded file is the copy a project keeps.

## Earth Engine Code

Write JavaScript for Google Earth Engine and run it, as in Earth Engine's own Code Editor:
**Raster › Earth Engine Code**, the ribbon's Imagery › Labs, or `ui.pane.geeCode`. Scripts run in
KHGIS in the browser.

- **Run** (or Ctrl+Enter) runs the script. Its `Map.addLayer` layers go on the map and into the
  Layers pane, and `Map.centerObject` moves the view. Running it again takes the last run's layers
  away first. An error names its line, which is washed red.
- **Console** shows what `print` prints (images, collections, dictionaries as trees to open) and
  `ui.Chart` charts: `image.series`, `seriesByRegion`, `doySeries`, `histogram`, `byRegion`,
  `byClass`, `regions`, `feature.byFeature`, `byProperty`, `groups`, `histogram`, `array.values` and
  a chart of your own table. Point at a chart for its values; copy it as CSV, or add it as a table.
- **Inspector**: click the map for every layer's values there.
- **Tasks** lists the script's `Export` calls. **Bring into KHGIS** adds the image as a raster layer
  or the table as features (at most 5,000), with nothing to download by hand. **Run** sends it to
  your Google Drive, assets or Cloud Storage; it needs your own account.
- **Widgets** (`ui.Label`, `Button`, `Slider`, `Select`, `Checkbox`, `Textbox`, `Panel`, a chart)
  added to `Map` or `ui.root` show in a window over the map and work as in an Earth Engine app.
- **Several maps**: a script's `ui.SplitPanel`, or two to four `ui.Map`s put in `ui.root` or in
  panels, show as KHGIS's own [map views](workspace.md#views-and-tools), each with its own layers
  over what the map shows. They stand side by side, one above the other or in a grid as the script
  sets them, or either side of a line you drag (`wipe: true`). `ui.Map.Linker` moves them together;
  without it each moves by itself (**Linked**, in a view's header, changes that). The first label on
  a map names its view. Running again, or closing the views, gives one map.
- **Insert** writes KHGIS's places into the script: the study area, the map's view, or the active
  layer's features. **Scripts** saves yours in this browser, and the script open goes with the
  project. **Copy and open the Code Editor** takes it to Google's.

- **Link › Get link** copies a link that opens this script, at this place on the map, in KHGIS in any
  browser: `https://khgeo.github.io/KHGIS/#gee=…`. The script is inside the link itself, so nothing
  is kept on a server; a very long script makes a long link. Opening one never runs it: read it,
  then press **Run**. The script that was open goes to **Scripts**.
- **Links of Google's Code Editor** (`https://code.earthengine.google.com/…`): only Google's own page
  can read them, for the account signed in there. Set up **Link › Send to KHGIS button…** once (a
  button dragged to the bookmarks bar); then open the link and click it, and the script opens in
  KHGIS. Things drawn or imported there are kept apart from the script: click the icon beside
  **Imports** first, or copy the code it shows and paste it at the top.

Not here: `require` of other scripts, `Map.drawingTools`, more than four maps at once and
`Export.map`.

### How it reaches Earth Engine

**KHGIS bridge** needs no sign-in: the script's requests go through the KHGIS GEE bridge, which
reads and computes only. A bridge deployed before version 3 can't do this: run its deploy command
again (`packaging/gee-bridge/README.md`).

**My Google account** uses your own Earth Engine access. It asks for your Cloud project (registered
for Earth Engine) and an OAuth client ID, made once in the Google Cloud console: **Create
credentials › OAuth client ID › Web application**, with `https://khgeo.github.io` as the authorized
JavaScript origin and `https://khgeo.github.io/KHGIS/gee-callback.html` as the authorized redirect
URI. The sign-in lasts an hour, is kept in memory only, and is not shown to the script.

A script can reach Earth Engine and nothing else: it can't read your projects or other sites.

## 3D relief map

**3D relief map** in the LEE RS Lab's **7 Map** step (or `map.relief3d`) shows a land cover map
as a printed 3D poster does: the map draped over a DEM and lit by it. The DEM's light and shade
are laid over the map with an Overlay blend (flat ground mid grey, which keeps the land cover's
own colours; slopes turned from the sun darker, slopes facing it brighter, with cast shadows and
the sky's light), so mountains and valleys read through the colours. The ground is raised and
exaggerated (the relief about 8% of the area's width by default, at most 8 times, or 1 to 20
times as you set it), with soft brown walls round the area on plain paper, the other layers that
would draw over the map hidden (the message names them) and the view tilted onto it from the
south. Pick the map, the DEM and the area: the study area's outline, an AOI layer, or the province or
district is picked for you; with none, the block is cut to the map's box. With no DEM on the map,
the button downloads the Copernicus DEM (GLO-30, 30 m) of the area first, then makes the 3D map;
your own DEM (an SRTM 30 m GeoTIFF, or a finer one) is used when it's there. A DEM much larger
than the area (all of Cambodia for a province) or finer than needed is cut to the area first, at
most 3,000 cells across (in the browser at most 500,000 cells, the most it lights with cast
shadows and sky light), as a layer named "… (3D relief)", the whole DEM hidden: lighting and
turning the 3D view then stay quick. A land cover map (classes) is never taken as the DEM: given
the wrong way round, the two are swapped and the message says so. Land cover downloaded in
**1 Data** (ESA WorldCover, Esri land cover) keeps its product's own colours, and its legend
lists only the classes the area has (no snow and ice or mangroves inland). Flat land (most of Kampong Cham, say) stays nearly flat even exaggerated; its
walls show its 3D shape. Then drag with
**Orbit** on the map to turn it, and **Export Orbit** (GIF) or **Export Block** (glTF) to save it.
On the map, the 3D buttons are **Tilt: more 3D** and **Orbit**: Orbit's drag turns the view and
tilts it either way. Undo puts the map back as it was.

Too dark? Three settings soften it, before the map is made or on one already made (they change
at once, without lighting the DEM again): **Shade** (how dark the slopes turned from the sun are;
60% by default, lower for softer valleys), **Strength** (how strongly the light and shade show over
the map: lower keeps the land cover's own colours, softer and greyer) and **Cast shadows** (the
shadows the hills throw on the land behind them; off for an even, lighter relief). **Walls** sets
the colour of the block's sides under the map (a soft soil brown by default; lighter for a softer
block, the paper's colour to hide them): they belong to the 3D view, not to a layer, so they stay
when layers are hidden; turn the 3D view off with the terrain button to remove them. The command
is `map.relief3dShade {"shade": 0.4, "strength": 0.7, "shadows": false, "walls": "#D9D2C5"}`.

![Aoral district's 2023 land cover as a 3D relief map, made with 3D relief map in LEE's 7 Map step](../assets/screenshots/lee-relief3d.jpg)

```
map.relief3d {"layer": "LULC 2023", "dem": "Cambodia_SRTM_DEM_30m", "area": "Aoral"}
```

## Cambodia 3D

**View › Open in Cambodia 3D** (also in the Cambodia menu and the LEE RS Lab's Map step) opens
[Cambodia 3D](https://khgeo.github.io/cambodia-3d/) on the middle of the map view, up to 4 × 4 km:
terrain on satellite imagery, with trees, houses, roads and land cover built from it.
`ui.cambodia3d {"bbox": [w, s, e, n]}` opens a given area.

## QGIS plugins and algorithms

QGIS plugins are Python programs written for QGIS's own window (PyQt) and API (PyQGIS), so they
can't run inside KHGIS itself. KHGIS runs **your QGIS** instead, without a window, and uses what
QGIS plugins add to its Processing toolbox:

- every QGIS algorithm (native, GDAL, GRASS and SAGA when installed…), and
- every algorithm of an installed QGIS plugin whose `metadata.txt` says
  `hasProcessingProvider=yes`.

A plugin's own dialogs and dock panels stay in QGIS.

### Connecting QGIS (desktop)

1. Install [QGIS](https://qgis.org) (3.22 or later; the LTR is a good choice).
2. In KHGIS: **Plugins › QGIS Plugins & Tools… › Connect QGIS**.

KHGIS finds QGIS in the usual places: `C:\Program Files\QGIS …\bin\python-qgis-ltr.bat` (or
`python-qgis.bat`, or OSGeo4W's) on Windows, `/Applications/QGIS*.app/Contents/MacOS/bin/python3`
on macOS, and `python3` with PyQGIS on Linux. Pick another with **Browse…**, or set
`KHGIS_QGIS_PYTHON`. Connecting starts QGIS, loads its plugins and lists every algorithm (this
takes a few seconds to a minute); the list is kept, so later starts are instant. Connect again
after installing or updating a QGIS plugin.

The algorithms appear in the Processing Toolbox under **QGIS › provider › group**, in the
**Vector** and **Raster** menus under **QGIS Processing**, and in Command Search. Their forms are
made from QGIS's parameter definitions.

**Install a QGIS plugin** takes a plugin `.zip` (from [plugins.qgis.org](https://plugins.qgis.org)
or your own) and puts it in your QGIS profile, where QGIS and KHGIS both find it. Plugins run
Python code on your computer: install only those you trust.

### How a run works

KHGIS writes the input layers (their selection, if any) to a scratch folder — vector layers as
GeoJSON in the UTM zone of the data, so distances are in metres, rasters as GeoTIFF or by their
file — and QGIS runs the algorithm there. Vector outputs come back as layers in
longitude/latitude, rasters as raster layers, and numbers or reports as messages. The run shows
its progress and can be cancelled, and it is one undo step.

### In the browser

The web app has no QGIS on the computer, so it uses a **KHGIS QGIS bridge service**: the same
bridge script serving a headless QGIS over HTTPS. `packaging/qgis-bridge` builds it as a Docker
image (for Cloud Run or any server), with the QGIS plugins you choose. Enter its address in
**Plugins › QGIS Plugins & Tools** and **Connect**; the web app reconnects on later visits.

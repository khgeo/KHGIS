# Field Work

KHGIS runs on Android phones and tablets and on iPhones and iPads, for collecting and editing
data away from a desk. A map is prepared on the computer, carried to the phone as a field package
with its basemap for working offline, edited there with the device's position and camera, and
brought back into the project it came from.

!!! note "Getting the app"
    KHGIS has no phone app of its own in the stores yet. To build it, see
    [`apps/rustgis-mobile`](https://github.com/khgeo/KHGIS/tree/main/apps/rustgis-mobile); the
    phone interface also opens in a phone's browser at
    [khgeo.github.io/KHGIS](https://khgeo.github.io/KHGIS/).

## The touch interface

A phone opens in the touch interface: the map, with a **Layers** button at its top-right corner
and a bar of large buttons under it.

| Button | What it does |
| --- | --- |
| **Layers** (on the map) | Shows and hides layers, zooms to one, makes one the active layer, and switches between the project's maps and layouts; the layer tapped can be renamed, moved up or down, made more transparent or removed (tapped twice) |
| **Add Data** | Opens files with the system's picker (Android's Files, iOS's document picker) |
| **Capture** | Adds and edits features at the cross in the middle of the map |
| **Assistant** | The [AI Assistant](assistant.md#on-a-phone), once it is set up |
| **Labs** | The courses' labs: [GIS](#gis-lab) (with cartography), [GPS](#gps-lab), [RS](#lee-rs-lab-on-a-phone) and [GEE](#gee-lab), in steps sized for a finger; they open on GIS |
| **More** | Full Extent, Undo and Redo, the project, the position, tracks and the rest |

Under **Layers**, when the screen has room, are **Zoom In**, **Zoom Out** and **Full Extent** (every
layer, or Cambodia on an empty map).

KHGIS starts on Google Satellite, on the desktop, in the browser and on a phone: a tile
basemap that pans and zooms quickly. The KHGIS map styles (Standard and the rest) are drawn on the
device itself, with hill shading and contours, and move more slowly, most of all on a phone. The
GIS lab's Basemap step offers the web basemaps (Esri's shaded relief among them), and Settings ›
Start-up › Basemap chooses another to start with (**Google Satellite (default)** goes back to it).

Each button opens a sheet that rises over the map. To close it, tap its **×**, swipe down on its
heading, tap the map above it, or use Android's Back. Pinch the map to zoom. **Use the Desktop
Interface**, in the More sheet, brings back the ribbon and panes; **Touch Interface**, on the View
tab (or Use the Touch Interface in Command Search), returns to the phone's interface.

The desktop app and a browser on a computer can switch to it too: the **phone** at the left of the
status bar opens the touch interface, in a phone-sized screen in the middle of a wide window, with
**Back to the Desktop Interface** at the top left (or More › Use the Desktop Interface).

In a browser the touch interface opens on a phone's screen (a touch screen no wider than about
600 pixels across); add `?phone` to the address to have it on any screen, or `?desktop` to keep the
desktop's on a phone. `?lab` opens it on the Labs sheet at the GIS lab, and `?lab=gps`, `?lab=rs` or `?lab=gee` on another
course's lab (`?lab=carto` on the GIS lab's Symbols step): links to give students. The labs open on
GIS each time the page opens or is refreshed.

Each course keeps a project of its own while the phone stays on the page: switching from RS to GIS
puts RS's layers and layouts away and opens GIS's (on Cambodia's view the first time); switching
back to RS brings them back as they were left. Save a project (each lab's Save step) to keep it
after the page closes.

When a lab's map layout is open, **Layout Properties** edits it in place: each text (title,
subtitle, sources, credits, with **A−**/**A+** for its size), the map frame's scale (typed, or
**Zoom In**/**Zoom Out**, **Fit All Layers**, **As the Map Shows**), its grid (UTM in metres,
latitude and longitude, or none; its interval chosen, typed or Auto; its labels), which parts show
(legend, north arrow, scale bar, locator map), and which layers the legend lists. Elements also move
by dragging them on the page, and Undo takes any change back.

## LEE RS Lab on a phone

For students with a phone and no computer, the **RS Lab** sheet does the lab's first classes in
seven steps, with buttons a finger can hit. The map stays above the sheet.

1. **Image**: choose the study area (Cambodia, a province, district or commune, the map's view or a
   layer), the dates and the most cloud, then **Get the Clearest Image**: it searches Sentinel-2,
   picks the clearest date, masks its clouds and adds it to the map, clipped to the area.
2. **Look**: true and false colour band combinations, and the indices NDVI, NDWI, MNDWI, NDBI,
   SAVI and NDMI, each as a layer.
3. **Train**: tap a class, move the map until the cross is on a place of that class, and tap
   **Add … Here**: a square of 3 × 3 pixels goes in the *training* layer. Add at least three of each
   of two classes or more; **Undo** takes the last one off.
4. **Classify**, two ways:
   - **With Training Areas**: Random Forest, Maximum Likelihood, Minimum Distance or k-Nearest
     Neighbours, with the training accuracy.
   - **Unsupervised**: K-means or ISODATA groups the pixels into the number of groups chosen, with
     no training; then choose a class for each group (groups given the same class are merged).

   **Class Areas** gives each class's area, and **Clean Up** takes specks of a few pixels into the
   class around them.
5. **Compare**: the image, NDVI, MNDWI and the class map in views that move together. **Back to One
   Map** ends it.
6. **Layout**: the lab's A4 map sheet of the map as it shows: the title (**Image title** and
   **Land cover title** write one from the area and the year), the legend, scale bar, north arrow,
   inset and sources, and **Made by** with the student's name, group and class beside the lab's
   credit. It opens in place of the map; **Back to the Map** returns. **PDF Report** makes the A4
   report with the class areas as a table and chart.
7. **Save**: the layout as a PDF or a picture, the map as a picture, the class map as a GeoTIFF, the
   training areas and the project, to the phone's downloads.

The work runs in the phone's browser, so a phone with 3 GB of memory or more is best; a small area
(a commune or district) keeps it quick on older phones. The desktop's LEE RS Lab pane has every
other step and option.

## GPS lab

**GPS** on the Labs sheet, for field work in the GIS and Cartography courses, surveys and land cover
validation. In the browser, KHGIS asks for the phone's position when **Start GPS** is tapped
(allow it when the browser asks; it needs the site's https address). Without a position (a
computer), the map's cross in the middle stands in.

1. **GPS**: the position in decimal degrees, degrees-minutes-seconds, UTM and MGRS, its accuracy
   (good under 5 m, fair under 15 m), the GPS height, and the ground's elevation from a 90 m
   elevation model (**Elevation Here**, through Open-Meteo); **Copy Coordinates**, **Open in Google
   Maps**, and **Average for 30 Seconds**, a steadier position for the next point.
2. **Collect**: a point, a line or an area, at the GPS position or the map's cross, with a name,
   notes and a photo from the phone's camera (kept small, inside the feature). Lines and areas take
   **Add Vertex** taps, or **Walk it**, a vertex every few metres walked; their length or area shows
   as they grow. They go in the layers GPS Points, GPS Lines and GPS Areas, with the time,
   accuracy, coordinates, elevation, length or area. **More** opens Capture, for any layer with its
   form, editing and recording a track.
3. **Validate**: land cover validation in the field. **Make Validation Points** picks random points
   in each class of the RS lab's class map; the lab leads to the nearest one not yet checked (its
   distance and bearing, with an arrow), and a tap on a class records what is really there. The
   agreement so far shows as you go, and **Accuracy Report** gives the overall accuracy and kappa.
4. **Go To**: a place by its coordinates (latitude, longitude; UTM; or MGRS) or at the cross: its
   distance and bearing from the GPS position, and directions in Google Maps.
5. **Save**: each GPS layer and the validation points as GeoJSON or KML (with their photos), CSV or a
   zipped Shapefile, the map and the project.

## GIS lab

For the GIS and Cartography courses: data, attributes, geoprocessing and analysis, then the map
made of it, in ten steps.

1. **Data**: **Add the World Atlas Layers** (Countries, Cities, Rivers, Lakes) to practise on, which
   the exercises use; the [built-in Cambodian data](#built-in-cambodian-data); or load a province
   or district of Cambodia (boundaries, roads, water, schools, health, villages), as the Cambodia
   Data pane does.
2. **Table**: a layer's first 50 rows (scroll sideways for more fields), the count, sum, mean,
   minimum, maximum and standard deviation of a number field, and **Select by attributes** with a
   condition such as `continent = 'Asia'`. **Edit the Table** changes the data:
   - tap a cell, type its new value and **Set Value**;
   - **Add Field** (text, whole number, decimal or date);
   - the **Field Calculator** fills a field with an [expression](expressions.md) for every
     feature, or only the selected ones, with buttons that add the fields and operators
     (`"TOTPOP" / "AREA"`, `round("T_LIT15", 0)`);
   - **Calculate Geometry** adds area (km² or ha) and perimeter, length, or longitude and latitude;
   - **Delete Field** (tapped twice), **Delete Selected Features** and **Undo**.
3. **Tools**: the course's tools by kind (Proximity: Buffer, Near; Overlay: Clip, Intersect,
   Union, Erase, Dissolve, Spatial Join; Selection; Statistics: Count Points in Polygons, Summary
   Statistics, Calculate Geometry, Zonal Statistics; Surfaces: Kernel Density, IDW; Geometry), each
   opening the desktop's own form; **Find Any Tool** searches all of them.
4. **Exercises**: questions to answer with the World Atlas sample (cities near rivers, population
   by continent, cities per country, each city's country, where cities crowd) and with the
   [built-in Cambodian data](#built-in-cambodian-data) (people in protected areas, villages adding
   up to provinces, where literacy is low, density by hand), each step's tool opening filled in;
   and the Cambodia workflows (flood exposure, school and health access, schools
   per district) in one tap, each saying the tools it chains.
5. **Symbols**: pick a layer (the one the Table step was on), then **Single Colour** (a fill from
   twelve colours and an outline), **Categories** (by a field, with a colour ramp), **Graduated** (a
   number field, 3 to 9 classes by natural breaks, quantile, equal interval or standard deviation,
   and a colour ramp) or **Proportional** symbols; transparency; and **Auto Style**, which draws a
   layer as a topographic map does from its name. A raster takes a colour ramp.
6. **Labels**: on or off, the field, the size, and dark-on-light, light-on-dark or water colours.
7. **Basemap**: the web basemaps (shaded relief, light grey, imagery, OpenStreetMap…) and the ones
   KHGIS draws itself, and a grid of latitude and longitude on the map.
8. **Layout**: the paper (A4, A3, A2, Letter) and its orientation, the style (Classic, Banner,
   Panel, Editorial, Modular, Poster, Edge, each described), the locator map (a globe, the region
   or none), the **grid** (UTM in metres, the default, latitude and longitude, or none, with its
   interval: Auto, a choice or typed), and the title, subtitle, sources and who made it. **Make the
   Map Layout** builds the sheet with legend, scale bar, north arrow and grid; it shows in place of
   the map. The RS and GEE labs' layouts take the same grid.
9. **Check**: a cartographic checklist of the map: a layout, a title saying what, where and when,
   the legend, scale bar and north arrow or grid, the sources, who made it, at most 7 layers and
   7 classes, layers named for readers, and labels; each item not done says how to do it.
10. **Save**: a layer as GeoJSON, a zipped Shapefile, KML or CSV; the layout as a PDF or a picture,
   the map as a picture, and the project.

## GEE lab

For the Applied GIS and Remote Sensing course, whose work runs in Google Earth Engine's Code Editor
on a computer. On a phone, the GEE lab runs ready-made Earth Engine labs through the
[KHGIS GEE bridge](https://github.com/khgeo/KHGIS/tree/main/packaging/gee-bridge), so students need
no Earth Engine account:

1. **Area**: the study area, as in RS Lab.
2. **Lab**: a cloud-free Sentinel-2 image; NDVI with its figures; NDVI through the year (MODIS);
   vegetation change between two periods; a flood map from Sentinel-1 radar; land surface
   temperature (Landsat); rainfall with each month's (CHIRPS); land cover with each class's area
   (ESA WorldCover); elevation, slope and hillshade; forest loss by year (Hansen); night-time
   lights (VIIRS); or **your own formula** on Sentinel-2's bands (NDVI, NDWI, MNDWI, NDBI, EVI to
   start from).
3. **Run**: the dates (before and after for change and floods), the most cloud, and the lab's own
   choices; **Run on Earth Engine**. A GeoTIFF of the result can be downloaded too.
4. **Result**: the layers on the map, drawn by Earth Engine at every zoom, with their figures,
   chart, class areas and legends; and a quick map layout.
5. **Code**: the same lab as Earth Engine Code Editor JavaScript, with the student's area and
   dates in it and comments on each part, to read on the phone, copy, and run in the Code Editor
   on a computer.

## Built-in Cambodian data

KHGIS carries these, ready to map and analyse without a network: in the Cambodia data pane (and
the labs' Data step) under **Built-in Data**, in the Cambodia menu's **Built-in Data**, and as
commands.

| Data | Command | What it holds |
| --- | --- | --- |
| General Population Census of Cambodia 2008 (National Institute of Statistics): 24 provinces, 193 districts, 1,621 communes and 14,073 villages | `khgis.census {"level": "province"\|"district"\|"commune"\|"village", "field"?, "province"?}` | Every census field: households, population by sex and age, religion, marital status, literacy and school attendance, education, disability, work by sector and unemployment, housing tenure, lighting, cooking fuel, toilets and drinking water. Each field's alias says what it holds (`T_LIT15`: literacy rate, 15 and over, %). Codes to join on (`PROV_CODE`, `DIST_CODE`, `COMM_CODE`, `VILL_CODE`) and Khmer names (`name_km`) where the 2024 boundaries share the unit. Mapped by density (areas) or population (villages), or the field chosen. |
| Protected areas of the Ministry of Environment (2018): 50 areas | `khgis.protectedAreas` | `Name_E`, `PA_TYPE` (National Park, Wildlife Sanctuary, Multiple Use Area, Protected Landscape, Natural Heritage Park, Ramsar) with `type_km`, and `Decree_ha`, coloured by type. |
| Geology of Cambodia (2006) | `khgis.geology` | 22 units, with Khmer names. |

**Census field to map** picks the field the census layers are coloured by. Villages come for the
province chosen in the pane, or all of them. The census boundaries are those of 2008 (Tboung
Khmum was then part of Kampong Cham) and are simplified to about 60 m; the protected areas to
about 40 m. In a browser the census is downloaded beside the app the first time it is asked for
(about 2 MB, and 5 MB more for the villages): if it says it is downloading, tap again in a moment.

## Opening data

**Add Data** and **Open Project** use the system's own picker. Several files can be picked at
once, which a Shapefile needs (its `.shp`, `.dbf`, `.shx` and `.prj`). On an iPhone, documents in
iCloud Drive are downloaded first.

The app copies each file picked into its own storage and works on the copy: edits are saved to the
copy, not to the original, and a project saved on the phone names its data by the copies. Copies
are never removed by themselves. **Remove Unused Copies**, in the More sheet, finds the copies the
project in the window doesn't use, says how many there are and how much room they take, and
removes them once you agree. A copy still being made is kept.

A project (`.rgis`) opened with **Open Project** is different: **Save** writes it back to the file
it was opened from, where the system lets the app write there (the device's storage, and storage
apps that allow it). **Save As** asks where, and **Save** then writes to the file chosen. Where the
app may not write the original (a read-only file, a field package, a project recovered after a
restart), **Save** asks where, as Save As does.

On an iPhone the project is written whole beside the original and then put in its place, so a
failed save leaves the original as it was. Android has no way to swap a file in like that: the app
first keeps a complete copy of the project in its own storage, then writes over the original. If
that write fails partway, the original may be damaged; the message says so and names the copy,
and the next **Save** asks where to save. If the app is ended while it writes, the next start says so
in the same way.

!!! warning
    Remove Unused Copies looks only at the project in the window. A copy that another project
    saved on the phone uses counts as unused, and removing it breaks that project. Open the project
    whose data you want to keep before removing copies, or keep the copies.

Formats read through GDAL, DuckDB databases and the GeoLibre tools need programs a phone can't
run: the app says so where they would appear. Convert such data on a computer first. Database
connections (PostGIS, MySQL, SQL Server) work on a phone too, as they need no program.

## Memory

A phone gives an app much less memory than a computer, and ends one that takes too much. KHGIS
plans each job from what the system allows and has free at the time (see
[the limits](analysis.md#analysis-workflows)), so a raster that opens whole on a computer can open
at a lower resolution on a phone, and a tool's output can be refused there. KHGIS says so either
way; a refused tool says what to change, such as giving a larger cell size or a smaller extent.

When the system warns that memory is short, KHGIS drops the map tiles and drawings it keeps to
draw faster, and says so once. Layers, results and Undo history are kept. Tiles from the web are
downloaded again when the map needs them, so offline they stay blank until there is a network.

## Capturing features

**Capture** adds features to one of the map's point, line or polygon layers. A cross marks the
middle of the map: move the map under it, then fill in the sheet's fields.

With an in-place elevation surface, **Saving feature…** keeps the fields, photos and drawn
vertices while heights are read. The draft is frozen until the edit finishes: success clears it,
and Cancel or a failed save keeps it for another try.

- For a point layer, **Add Point Here** puts the point at the cross.
- For a line or polygon layer, **Add Vertex Here** places a vertex at the cross. The shape so far
  is drawn over the map. **Undo Vertex** and **Start Over** take vertices back, and **Finish Line**
  or **Finish Polygon** adds the feature once it has two or three vertices.

The sheet stays open, emptied, for the next feature. Editing is turned on for the map if it was
off.

### The form

The form has a field for each of the layer's attributes, and follows the layer's data design
(**Data › Data Design** on the computer):

- A field with a list of values (a coded-value domain, subtypes, or yes and no) shows a chip for
  each value. Tap one to choose it, and tap it again to leave the field empty.
- A field with a range shows its limits.
- When the layer has feature templates, a **Template** row chooses one, and its defaults fill
  what the form leaves empty.
- A field a constraint rule requires is marked with `*`. A feature with it empty is not added, and
  the sheet names the fields to fill in.
- A field in a contingent value set offers only the values that fit the set's other fields.
- A date field has a calendar button, with **Today** and, for a date and time, **Now**. On a date
  field, **Today** sets the phone's date, in its own time zone, and the calendar rings that day.
  On a date and time it keeps the time: a time without a zone stays as written, and a time with a
  zone (`Z`, or an offset such as `+09:00`) is written in the phone's offset today, at the time it
  shows there. On a phone at UTC−03:00 on 10 December, `2026-12-11T01:00:00Z` becomes
  `2026-12-10T22:00:00-03:00`, the same moment.
  **Now** fills in the moment in UTC, ending in `Z`.

While you type in a field, the sheet stays above the soft keyboard. Tapping a text or number field
opens the phone's own text box above the keyboard (Android's, or iOS's on an iPhone or iPad), so
paste, suggestions, glide typing and dictation work there. The form shows the value as you type.
**Done**, the keyboard's Done key (Return on an iPhone, where the box has one line), Android's Back
or a tap outside the box closes it, as turning an iPhone does: what you typed is kept, and a tap
opens the box again. Text copied in KHGIS goes on Android's clipboard too, where other apps can
paste it.

### Photos

**Take Photo**, over the form, opens the camera. Each photo taken shows as a chip (tap it to take
it off), and the next feature added lists them in its layer's `photos` text field, separated by
`;`. A layer without one gets one when its first photo is attached, and the sheet says so. To add
a photo to a feature already on the map, pick it in **Edit** mode and tap **Add Photo**.

### Snapping

**Snap** turns the map's snapping on and off (its settings are the computer's: **Edit ›
Snapping**). With it on, the cross snaps to a vertex, a line's end or an edge within reach,
marked with a green ring, when adding and editing alike.

## Editing features

**Edit**, beside **Add** at the top of the Capture sheet, changes shapes already on the map, again
at the cross:

- **Pick Feature at Cross** picks the feature under the cross and draws its vertices. A feature
  with a place that can't be given in longitude/latitude can't be reshaped here: a notice names it
  and the pick ends.
- For a line or polygon, **Pick Vertex at Cross** picks the nearest vertex. Then **Move Here**
  moves it to the cross, **Add After** adds a vertex there after it, and **Delete Vertex** removes
  it.
- For a point, **Move Point Here** moves it.
- **Delete Feature** deletes the picked feature, and **Done** lets it go.

Each change is one edit, which **Undo** in the More sheet takes back. Changing an existing
feature's attributes on the phone is not supported yet.

## The device's position

**Show My Position**, in the More sheet, shows where the device is: a dot in a ring as wide as the
position's accuracy, following the device about once a second. The system asks once for leave to
use the location. **Go to My Position** (in the More sheet, and at the top of the Capture sheet)
moves the map so the cross is on the position, so a point or vertex added next is where you
stand. **Hide My Position** stops it and spares the battery.

**Average Position**, in the Capture sheet, averages the positions that come in while it runs,
giving the more accurate ones more weight, and says how many it has and how far they spread.
**Use Average** puts the cross on the average, which can place a point more precisely than a
single position.

### Tracks

**Record a Track**, in the More sheet while the position is shown, draws where the device goes,
with a bar that counts its positions and a **Stop** button. Stopping adds the track as one line to
the map's **Tracks** layer (made if the map has none), named for when it started, with its count
of positions and its length in minutes. Positions less exact than 50 m are left out, and the
notice says how many.

When an in-place elevation surface is selected, **Saving track…** keeps the recorded positions
while heights are read. Recording pauses while saving. The track is cleared only when
the edit succeeds; Cancel or a failed save keeps it for another **Stop** attempt.

Recording goes on while the app is out of sight or the screen is off. Android shows a notice,
"KHGIS is recording a track"; iOS shows its indicator that an app is using the location. The
track is kept in memory until saving succeeds: if the app is closed or the system ends it, the track
is lost.

## Offline basemaps

A phone in the field often has no network. Basemaps from MBTiles and PMTiles archives draw with
none: adding an `.mbtiles` or `.pmtiles` file with **Add Data** adds it as a tile layer, and a
field package carries the archives its map draws from. Tile layers from the web show only online.

## Field packages

A field package (`.rgisfield`) carries a map to the phone and its edits back.

1. **On the computer**, with the map in view, **Data › Offline › Package for the Field** makes
   the package: a project of that map, the features in view, the MBTiles and PMTiles archives its
   tile layers use, and the photos its loaded layers' features name (pictures named by their full
   path, while they fit the package; the notice counts any left out). A layer read in place keeps
   its photos at home: the notice counts them for a layer copied for reference, and names a layer
   left out whole. The package records the area it was made from in your project,
   so save the project after packaging. A layer read in place from a supported local file is
   copied within the area while it fits the package budget. The copy is for reference, and
   Bring Back skips edits to it. The sender gets a notice about anything left behind, including
   rasters and streamed layers that could not be copied.
2. **On the phone**, open the package with **Open Project** (or **Add Data**). It is unpacked into
   a folder of its own and its map opens. Any notices about what stayed behind appear as it opens.
3. **In the field**, capture and edit as above.
4. **Back from the field**, **Send Field Package**, in the More sheet, saves the map as a field
   package again, with the photos its features name, wherever you choose (a cloud drive, email,
   a USB connection to the computer).
5. **On the computer**, in the project the package was made from, **Data › Offline › Bring Back**
   reads it and applies what changed on the phone: features added there are added, features
   deleted there are removed, and the attributes and shapes changed there are changed. The photos
   go in a folder beside the project. Nothing else is compared, so a field added on the computer
   meanwhile, or another phone's edits, are left as they are. When one phone deletes a feature
   another phone edited, the order the packages come back in decides: the edit first keeps the
   feature, the deletion first drops the edit, and either way the notice names the feature.

When a phone opens a package made on the computer, it keeps a copy of the rows the package gave it
in the app's own folder (`field bases`), found by the package's identity, so it is still found after
the field project is saved and opened again, or recovered. It writes the copy in the background once
the map is open, with progress and **Cancel** in the status bar; cancelled, no copy is kept, and
opening the package again starts a fresh one. A returned package opened on another device keeps no
copy. Once **Send Field Package** has written the return, the copy is removed and the package is
marked as sent in that folder: a package comes back once, so opening it again, even after a restart,
keeps no copy and says so; make a new one for more edits. If the return file is lost after **Send
Field Package**, sending again goes back as a whole map, which the computer may refuse once another
package of the area has come back, so keep the return file until the computer has it. The copy of a
package opened but never sent stays in that folder until it is removed by hand.

**Send Field Package** compares the map with that copy and sends the list of changes with the map. A
package opened on a device that doesn't keep its rows (the browser, or a field project copied to
another device) goes back as a whole map, and the phone says so: Bring Back then compares the map
with the area as it was last synced, and refuses it if the area has been brought back or synced
since the package was made. A package made before packages carried that return check has none: it
comes back with a notice, and can undo or repeat what came home since.

Where a change meets one made on the computer since the package was made:

- An attribute or shape changed in both places takes the phone's value. The summary names the
  features; **Undo** brings the computer's versions back.
- A feature deleted on the phone but changed on the computer is kept, and named. So is one given a
  value on the computer in a field added there since the package was made.
- A feature changed on the phone but deleted on the computer stays deleted, and is named.
- These protections need the list of changes. A package that goes back as a whole map applies the
  phone's deletions even where the computer changed the feature, and names those features.
- A change to an attribute the computer's layer no longer has, or has with another type, refuses
  the whole return and changes nothing: add the field back, then Bring Back again. So does a field
  removed on the phone that the computer's layer still has, as its values in the field aren't
  known.
- A feature of a computer's layer held in its own coordinate system with a place that can't be
  given in longitude/latitude (one far past where that system reaches) stays as stored when it
  lies outside the area when the area is synced (**Sync**, or a package that goes back as a whole
  map); one the area holds can't be compared with the phone's, and the sync is refused, naming it.
  Send Field Package lists the changes of a layer held in its own system in that system, so such
  a feature comes back exactly as the phone holds it, while the computer's layer is still held in
  the same system. A layer the computer has put in another system since (Define Projection) is
  brought back through longitude/latitude: Bring Back then refuses only for such a feature that
  the list changes, naming it: one of the computer's features that the list edits or deletes, or
  one of the package's features that it adds or edits. The others stay as stored. A change that
  would keep among the conflicts a version with such a place refuses it too, naming the feature,
  as conflicts are kept in longitude/latitude.
- A list of changes with a layer in its own system is version 2, which RustGIS reads from v0.9.0
  on. A computer on an older release refuses it as made by a newer RustGIS: update it, then Bring
  Back again. A package of layers all in longitude/latitude sends version 1, which every release
  reads. A package opened on a phone with v0.9.0 or older keeps its copy in longitude/latitude, so a
  feature with no place there makes it go back as a whole map, as before, naming it.

Each of these keeps the version that lost on the offline area: the computer's values and shape
the phone's replaced, the phone's edits to a feature deleted on the computer, the computer's feature
a whole-map return deleted, and a deletion the computer's change beat. **Data › Offline ›
Conflicts** lists them by area. **Show** selects a feature the map still has and zooms to it, and
**Dismiss** forgets one once it has been dealt with (Undo brings it back). They are saved with the
project until dismissed, and Undo of the Bring Back takes them away with it. From a script, the
command line or Python, `offline.conflicts` lists them with the project's `state`, and `offline.dismissConflicts` dismisses
them by index with that state, refusing a list read before the project changed.

A photo the package took from the computer isn't sent back: the feature names the file it was taken
from again, and nothing is copied. A return opened on another device and sent again from there does
carry it; Bring Back then keeps the computer's file where it still holds the same photo.

Of the photos taken in the field, a return with its list of changes brings back only those of features
the phone added, or whose photos it changed. A photo of a feature whose photos it left alone is left
out, and the summary says how many.

A return that goes back as a whole map brings back every photo it carries, except a photo that only
layers copied for reference or added in the field name: those layers' edits stay in the field, and so
do their photos.

Bring Back refuses a package while the area's offline map is open with edits not synced yet, as
renewing the area would replace them: **Sync** the area first. Syncing moves the area on, so a
package that goes back as a whole map and was made before the sync can no longer be brought back:
make a new package and redo that phone's edits on it. A package that goes back with its list of
changes isn't affected. Bring Back also refuses a package made on the computer to go out, which is
not a return.

Give each phone a package of its own: several packages of one area can be out at once, and each
whose phone kept its rows comes back with only its own changes. A package that goes back as a whole
map is refused once another package of the same area has come back, or the area has been synced.
Make one from the area's offline map with **Package for the Field** again. A package comes back
once: the same package returned again, from the same phone or from a copy on a second one, is
refused and changes nothing. A feature added on the phone is given an id above every id its package
gave, and one added on the computer an id above every id the area's packages gave, so neither is
taken for a feature a package holds. A feature added on the phone keeps its id when that is above
every id the computer's layer has or keeps; otherwise it takes the next free one above them, and the
summary says how many did. A package made before packages had an identity of their own comes back as
a whole map, as described above; one made before packages carried a return check comes back with a
notice and no such protection: it can undo or repeat what came home since. A package for an area the
project doesn't have is refused.

### Origin identities and older field copies

Download Map gives each new offline area and its home project stable identities. New field
packages preserve those identities, including after Save As and reopening. Bring Back checks
both before applying edits or writing photos. Packaging an older area can also add identities
to its home project: save that project so the return can be matched to it. Undo can remove the
newly created area and identities too.

Saving a project with these identities declares the `field-origin` capability, even when the
offline area has never been sent as a field package. Earlier KHGIS releases that do not
support this capability refuse the saved project rather than discard its return association.
A project whose area has been packaged also declares `field-generation`, for the return check
of a whole-map return, so a release without it can't save the project and then accept any copy.
A field package's identity, and the packages an area has brought back, declare `field-package`:
an older release refuses such a package or project rather than lose them and then apply a
package's changes twice.

A field copy made before these identities were introduced still opens, and Send Field Package
preserves its edits and photos as an unverified legacy return. Ordinary Bring Back refuses to
guess its home from names. After verifying which original home offline area it belongs to, a
user can explicitly recover it from the native command line:

```sh
rustgis-cli run --project home.rgis \
  --cmd 'offline.bringBack={"path":"legacy-return.rgisfield","legacyArea":"Site"}' \
  --save recovered-home.rgis
```

`legacyArea` accepts entirely ID-less returns and direct User dispatch. Assistant, MCP, plugin
and imported-item calls cannot select this recovery path, and it cannot override present,
malformed or incomplete identities. The result reports the unverified origin; normal conflict,
photo and Undo handling still apply. Make a fresh field package for further edits and save its
home project.

If the older field copy was saved as a plain `.rgis` project, send its existing edits and photos
first with the explicit legacy-return option:

```sh
rustgis-cli run --project edited-field.rgis \
  --cmd 'offline.package={"path":"legacy-return.rgisfield","legacyReturn":true}'
```

Use the project and photo files on the device where those edits were saved, or copy its
referenced photos along with it. This preserves the old copy's data without inventing an origin
identity. A newly identified package whose home cannot be found requires the home project saved
after packaging; legacy recovery cannot change that association.

## What differs on a phone

- **Plugins** can't be installed on an iPhone or iPad: App Store rules don't allow an app to
  download code that adds to what it does.
- **Choosing a folder** is not possible with the phone's picker; the app says so where one is
  asked for.
- **Recovery** keeps a copy of completed edits in the app's private storage. On the next launch,
  the app offers to recover unsaved work if a complete copy is available. The first edit submits
  a copy immediately. Edits made within two seconds of a submission are grouped into another copy
  due at the end of that interval. When the exit hook runs, it submits any waiting edit and gives
  the writer up to two seconds to finish. The system can stop the app without running that hook.
  If a copy is still waiting or being written when the process ends, recovery uses the most recent
  completed copy, if one exists. Recovered field packages can still be sent back with their photos.
- **Preferences and saved passwords** are not available on a phone yet.
- **HTTPS** on Android is checked against a bundled list of trusted roots rather than the
  device's own, and the app says so once. An iPhone or iPad uses the device's own.

# Editing

## Creating features

**Edit › Features › Create ▾ › Point by Coordinates…** creates points from known X/Y coordinates.
Turn editing on (also offered in the dialog), enter X and Y, optionally a name, and click
**Add Point** or press ++enter++. Leave the coordinate system blank for longitude/latitude
in decimal degrees or degrees, minutes and seconds, or enter a system such as `EPSG:3857`
for numeric eastings and northings. Enter `map` to use the map's current flat projection,
or a layer's name to use that layer's coordinate system. Otherwise, changing the map's
display projection does not change the entered coordinates' meaning.
The dialog stays open and clears X, Y and Name after success; ++esc++ closes it when
its fields have focus or no other work owns the key. On the map, Escape still cancels a sketch.

Points join the selected loaded point layer. Otherwise, a new **Points** layer is created
in the project using the existing point-layer template and the project's coordinate system;
a layer read in place must first be loaded to receive edits. A name uses a
text field named `name` (ignoring case); new Points layers include it. Leave Name blank if
an existing layer has no such field. Each addition, including a new layer, is one Undo step.
The same operation is available through Command Search and `edit.addPoint`, for example:
`edit.addPoint {"x":14.3,"y":-41.2,"name":"Survey"}`.

**By Coordinates…**, in the map's right-click menu under **Create Here** (and `ui.coordinates`, or
the button beside the Vertex Tool), makes a **Point**, a **Line** or a **Polygon** by typing where
each node is. The boxes start with the place clicked.

- Choose the system: the UTM zone there (WGS 84), latitude and longitude (`11.55` or `11°33′N`),
  or another by its code (`EPSG:32647`). Two numbers pasted in the first box fill both. A system
  with no known shift to WGS 84 there, as Indian 1960 (`EPSG:3148`) over Cambodia, says so: its
  places may be some hundreds of metres off.
- A line's next node can also be a **Distance** and a bearing from north, or metres east and north
  (**ΔX, ΔY**) of the last one. Clicks on the map add nodes to the same line.
- Every node is listed and numbered on the map: type over its numbers, delete it, or put one
  halfway to the next. The side before it shows its length and bearing. **Create** makes the
  feature.
- **Paste a list…** takes rows from Excel or a GPS: a name if there is one, then two numbers.

With one feature selected, **Edit Coordinates…** in the right-click menu lists its own nodes the
same way; each change is one undo step.

**Edit › Create** draws new points, lines and polygons into the layer selected in Layers:
click once for a point, or click each vertex and double-click to finish a line or polygon
(++esc++ cancels). **Delete** (++delete++) removes the selected features across the map's layers.
Edit attributes in the attribute table (++ctrl+t++): double-click a cell
to change it. **Data › Data Design** (and **Data › Fields**) adds and deletes fields and calculates a
field from an expression; **Calculate Geometry** (in the attribute table's toolbar) fills a new or
existing numeric field with each feature's area, perimeter, length or X/Y coordinate, in the units
you choose, for all features or the selected ones. Length and perimeter include feet and miles;
area includes square feet (`ft2`), acres (`ac`) and square miles (`mi2`). An unrecognized
`edit.calculateGeometry` unit is refused with the valid unit keys for the chosen property. A feature
with a place that can't be given in longitude/latitude (one far past where its layer's own system
reaches) is left empty, and a notice counts them.
Every edit is one undo step. Areas, perimeters and lengths measure on the WGS 84 ellipsoid, the same measure as the network tools and the Measure panel (Spatial Join still
measures on the sphere). A ring with a full-turn edge, -180° to 180° along a parallel that the
ring reaches down one meridian and leaves back up the other (a globe-wide band, or a cap closed
along the pole), counts that whole parallel, as long as the ring's turns leave it closed around
the globe; an edge from 180° to -180° anywhere else is a seam along the antimeridian (a polygon
split there), so a 1° cell written that way is the cell. A ring winding around a pole is measured as the region it
traces, where [Geoprocessing](analysis.md#geoprocessing-tools) gives the smaller polar cap.

Undo (++ctrl+z++) and Redo (++ctrl+y++ or ++ctrl+shift+z++) restore project changes, not just
feature edits; use ++cmd++ instead of ++ctrl++ on macOS. While typing in a text field, those
shortcuts undo or redo the typing instead. Saving keeps the undo history; opening or creating
a project clears it. Undo does not reverse files already written by an export.

In the desktop and browser toolbar, open **Undo History** next to Undo and Redo to see the
current project state and the available steps. Select a row to go directly to the state after
that change, or **Earliest available state** to undo every retained step. You can select a newer
row to redo those changes. On a narrow window, Undo History may be under **More Quick Access
commands**. For longer jumps, **Cancel** in the status bar stops at the state reached so far.
Making a new edit after going back discards the redo steps.

### From the map's right-click menu

Right-click a place on the map for **Create Here**:

- **Point**, **Line From Here** and **Polygon From Here** start at that place. They go in the layer
  chosen in Layers when it holds that kind of shape (the row then names it), else in a new layer.
- **Sample Plot** makes a square of 10, 20, 30, 50 or 100 m a side about the place, numbered on in a
  **Sample Plots** layer with its side and area.
- **Text**, **New Layer…**, **Paste Features** and **Bookmark This View**.

The menu also has **What's Here** (what the layers hold there), **Measure From Here**, **Add Data…** and
**Basemap**.

### Shapes, Pen and Pencil

With editing on and a polygon or line layer selected, the shape button of the Digitizing toolbar (**▾** beside it, or
**Edit › Draw a Shape**) draws features as an illustration program does: rectangles, ellipses, triangles, polygons,
stars, rings, ponds, and L, T, U and courtyard buildings. Drag a shape's box (Shift keeps it regular), or type its
width, height and turn in the bar over the map and click to put it down at that size. The **Pen** takes a click for a
corner and a drag for a curve; the **Pencil** draws freehand and smooths the line.

The bar's list says what a shape does: **New** makes a feature, **Add** joins it to the selected polygon, **Cut Out**
takes it out of the polygons selected or under it (a pond in a field), **Keep Inside** and **Exclude** do as they say.
**Edit › Combine Selected Polygons** joins, cuts or intersects polygons already drawn.

### CAD tools

The **CAD Tools** button of the Digitizing toolbar (**▾** beside it, or **Edit › CAD Tools**) has the tools of a CAD
program. Each works by a click or two on the map, its numbers in the small bar above:

- **Offset Lines**: pick a line or polygon, then click the side its copy goes to.
- **Mirror**: click the two ends of the mirror line. **Array**: copies in rows and columns, or round a place.
- **Fillet** and **Chamfer**: click by a corner to round or cut it. **All Corners** does those of the selected features;
  two selected lines are carried on to meet, and joined.
- **Trim Lines**: click the part of a line to take out, back to what crosses it. **Extend Lines**: click by the end of a
  line to carry it on to the next one.
- **Dimension**: click two places, then where the dimension goes. It is drawn in the layer **Dimensions**.

While a line or polygon is drawn, its length and angle show by the pointer. Type `25` and ++enter++ to go 25 m the way the
pointer lies, `25<90` for 25 m at an angle (anticlockwise from east), `@10,5` for 10 m east and 5 m north, or
`489100,1276700` for a place on the grid. ++shift++ keeps the line level, upright or half way between.

Lengths are measured on the layer's own grid or the map's (UTM, a national grid), else on the UTM zone there.

## Which parcel area to report

**Calculate Geometry** and `area('ac')` measure the polygon on the WGS 84 ellipsoid, regardless
of the display projection, with holes subtracted. Acres use 4,046.8564224 square metres per acre.
This is a measurement of the mapped boundary, not a deed acreage or a terrain-surface area.

A State Plane area is measured on that projection's flat grid, so its scale distortion and units
(often US survey square feet rather than international ones) make it differ slightly: on Shelby
County, Tennessee parcels, by about 0.01% from the same boundaries in EPSG:2274.

A stored `Shape__Area` field is the area when the file was made, in that file's units; it isn't
updated when a boundary is edited, so check both before comparing. A deed acreage describes the
recorded parcel, which can differ from the mapped boundary.

## Modifying features


The Edit tab's **Edit** button turns feature editing on or off for the map; with it off,
feature creation, geometry changes and attribute edits are disabled. The Editing pane
(Settings, Templates, Status, Modify) holds the rest. Its **Distance units**
selector sets the units used for Move and constant elevation. The choice is remembered independently
of the live map's measurement units. The entered numbers are interpreted in the selected units when
you click **Move**, **Constant** or **Apply elevation**. The current elevation stays in effect while
you edit the value or choose units; click **Apply elevation** to apply the new inputs.

- **Modify**: move the selected features by distances east and north, rotate them, scale them,
  merge them (polygons are unioned), explode multipart features, split a line where you click,
  and flip line direction. A single point turns and scales on itself, so Rotate and Scale leave
  points (text graphics included) as they are: with only points selected they change nothing,
  say so, and add no undo step. Edit › Tools lists every editing tool.
  In a layer held in a projected system (UTM, a national grid; not Web Mercator, another world
  projection or a geographic system), Move, Rotate and Scale work in the layer's own coordinates,
  as the analysis tools do: Move steps the distances east and north along its grid, measured flat
  in its unit (so in UTM a kilometre on the grid is between about 0.999 and 1.0004 km on the
  ground, and its north is grid north; Ground to grid below corrects ground distances and
  directions to it), following the system's axes when they point west, south or north first; Rotate turns clockwise
  with grid north up, and Scale scales, about the middle of the feature's extent there. A Move
  whose selection spans layers in more than one system (or some in one and some in
  longitude/latitude; graphics don't count) moves them all as below, so places they share stay
  together, and says so. Rotate and Scale turn each feature about its own middle anyway, so
  they take each layer's own grid even then. The rest of this paragraph, about Web Mercator and
  the ground, is for the other layers.
  A selected feature with a place that can't be given in longitude/latitude (one far past where
  its layer's own system reaches) is left as it is by Move, Rotate and Scale, Split and Cut
  Polygon (in a layer edited in its own grid, each of these changes it with the rest), and a
  notice counts them by layer; Flip Line flips it in the layer's own coordinates. An edit of that
  one feature (a vertex, a shape conversion; Reshape, Trace or Merge with it, outside a layer
  edited in its own grid) is refused, naming the layer and the feature; Set Geometry gives it a
  new shape, and Delete removes it.
  Beyond 85.05°, where Web Mercator stops, Move, Rotate and Scale work on the ground: a feature
  that reaches beyond it, or that the edit would take beyond it, moves rigidly, together with the
  selected features sharing a vertex with it (their center goes the distance and direction asked,
  along the ground and across a pole if that's the way, and the rest turn with the world around
  it), and turns or scales about its own center. Within ±85.05° an edit is made in Web Mercator, as
  before (where a long move north covers less ground than asked, and Rotate and Scale turn about
  the middle of the feature's extent), so an edit that just stays within 85.05° and one that just
  passes it can land far apart. Only the vertices move rigidly: edges stay straight in longitude
  and latitude between them, so long edges bend, the more so the nearer the pole one end is than
  the other, and far less for moves north–south than east–west: an edge from 87° to 89° bends
  333 m for each kilometer moved east; one from 89.5° to 89.99° bends much more. Add vertices along them first to keep their shape. A moved
  feature's longitudes run on from where they were written, past ±180° if it crosses there (to
  188°, say, rather than −172°), as within ±85.05°; one carried more than halfway around a pole
  is written within half a turn of where it was.
  Rotate and Scale use each feature's own center, so selected neighbors sharing a corner can
  separate at that corner.
  Right by a pole a move's directions turn quickly with its center's place: a center at
  the pole takes "east" from the prime meridian (toward 90°E), one a meter away from its own
  longitude. The whole edit is refused, and nothing changes, when a selected line or polygon
  edited on the ground reaches a pole (so moving every feature of a world layer fails while
  Antarctica is selected), spans 180° of longitude or more in one edge, or would be carried onto
  or around a pole, or when the edit would move a feature more than 10,000 km on the ground or
  carry a vertex more than 10,000 km from the center it's edited about. A move of no distance
  leaves features beyond 85.05° as they are. Moving neighbors one at a time, one within ±85.05°
  and one beyond, can leave their shared corners apart, by about the distance moved times
  2·sin(Δλ/2), Δλ being the corner's longitude from the center of the one moved on the ground (a
  tenth of it 6° away, half of it 30° away): select them together. Split cuts beyond 85.05° where
  it's asked: where the point or the line reaches beyond it, at the line's point nearest on the
  ground (once a split has worked out a million distances along segments near the point, a
  segment counts as near as the nearest point found on it so far, its nearer end at first, and the
  split says how many lines it cut that way, or left whole when that point was an end).
- **On a layer's own segments:** in a layer held in a projected system (as for Move above),
  Cut Polygon, Reshape, Split, Merge and Trace work on its segments as they run straight in its
  own coordinates. The line drawn (or the point Split is given) is converted into them, a point
  snapped to a place of a layer in that system being that place as stored; the points a cut, a
  reshape or a split makes lie on the layer's segments there, every other place stays as
  stored, and Merge unions the shapes as stored, converting nothing. Their distances (a
  centimetre at a line's end, Trace's `fromOffM` and `toOffM`) are metres of its grid. Other
  layers are edited in Web Mercator, as below.
- **Cut Polygon** (Edit › Tools, or the Editing pane): select polygons, then click a line across
  them and double-click to finish. Each polygon the line crosses from edge to edge is cut into
  pieces; a zigzag line can make several. The pieces keep the original's attributes. The
  original row keeps the largest piece, together with any parts of a multipart polygon that the
  line missed; every other piece becomes a feature of its own, and the pieces end up selected.
  Holes the line misses stay in the piece around them. A line that stops inside a polygon cuts
  nothing there; a line end within a centimetre of an edge counts as on it. When the cut
  succeeds, a notice says how many selected features the line didn't cut (`missed` in the
  result). A line that cuts none of them gives an error instead.
  `edit.cutPolygon={"line": {"type": "LineString", "coordinates": [[0.3, -1], [0.3, 2]]}}`.
- **Reshape** (Edit › Tools, or the Editing pane): select one line or polygon, then draw a line
  that leaves its edge and comes back to it. For a polygon, the stretch of boundary between the
  line's first and last crossings is replaced by the line, keeping whichever of the two possible
  shapes is larger. A hole left wholly outside the new boundary goes with the part reshaped away,
  and a notice says how many (`holesRemoved` in the result). A reshape that would make the
  boundary cross itself, or a hole cross its outer ring, is refused. For a line, the stretch between two crossings is replaced. A drawn
  line that crosses only once replaces the shorter end, so start on the line and draw out to
  extend or redirect an end (`edit.reshape={"line": …}`).
- **Trace** (Edit › Features): while drawing a feature, a cut or a reshape, click a point on a
  line or polygon edge, then another point on the same edge. The sketch follows the edge between
  them, going the shorter way round a ring; click a point partway to go the other way. Turn on
  snapping so clicks land exactly on the edge. From scripts,
  `edit.trace={"from": [lon, lat], "to": [lon, lat]}` returns the path along the nearest edge
  passing within the snapping tolerance of both points (`"layer"` keeps the search to one layer;
  add `"row"` to trace a given feature), and how far each point was from the edge (`fromOffM`, `toOffM`, in Web Mercator metres, which
  run longer than ground metres away from the equator; for a layer held in a projected system,
  in metres of its grid).
- **Edit Vertices** (Edit › Features): reshape the selected features on the map. Their vertices
  show as square handles and each edge has a round midpoint handle. Drag a vertex to move it;
  drag a midpoint, or click an edge, to insert a vertex; click a vertex and press ++delete++ to
  remove it (a line keeps at least two vertices, a polygon ring three). The handles sit where
  the map draws the vertices. On a map in the layer's own coordinate system they are its stored
  coordinates: a vertex you drag is written where you let go, in the layer's coordinates, and
  every other vertex stays exactly as stored. On another map, a selected feature with a place
  that can't be given in longitude/latitude (see [Places with no longitude/latitude](data-formats.md#places-with-no-longitudelatitude))
  gets no handles, and a notice says so once, naming it or counting them; on a map in its
  layer's own system it gets its handles. Clicking elsewhere
  selects the feature there (++shift++ adds it). Multipart features and polygon holes work the
  same way, dragged vertices snap when snapping is on, and each move, insertion or deletion is
  one undo step. ++esc++ finishes. From scripts and the command line, `edit.vertex` does the
  same to one vertex, given in longitude/latitude (`lon`, `lat`) or in the layer's own
  coordinates (`x`, `y`), and `edit.setGeometry` (Set Geometry) replaces a feature's whole shape.
- **Feature templates**: named default values for new features, made from a selected feature;
  the Create tool uses the chosen template.
- **Snapping** (**Edit › Snapping**): new and dragged vertices snap to nearby vertices, edges and
  line ends of visible feature layers at the current scale (magenta marker; graphics and rasters
  are not targets). Vertices and ends take priority over edges within the tolerance. Snapping
  starts off; its vertex, edge and end options start on. Both Point features and individual
  MultiPoint members use the vertex option; they supply neither edges nor line ends. Dragging
  a Point or MultiPoint member excludes its entire source feature. The tolerance is how near, in screen
  pixels, a vertex must come to snap (10 by default, 1 to 100):
  `edit.snapping={"on": true, "tolerancePx": 12, "edge": false}` (without `"on"` it toggles
  snapping, even when other options are supplied). `edit.snap={"lon":12.5,"lat":41.9}` queries
  the current snap target without editing a feature.
- **Settings**: **Show Vertices** marks the vertices of the selected features even when Edit
  Vertices isn't on (`edit.settings={"showVertices": true}`).
- **Elevation**: new features get a `z` attribute, constant or sampled from a raster surface at
  the feature's label point, as the layer holds it, placed on the surface by the transformation
  between the two systems; this is not a change to its geometry's coordinates. An edit whose
  label point the surface's system can't give is refused.
- **Ground to grid**: a scale factor and rotation applied to entered distances and directions
  (Move, and `edit.traverse`, which draws a line or polygon from distances and bearings). Into a
  layer held in a projected system, a traverse starts at the given longitude/latitude converted
  into that system and steps each leg on its grid, flat in its unit from grid north, as Move does;
  into any other layer, each leg goes east and north in Web Mercator stretched to the latitude.
- **Topology**: rules (must not overlap, must not have gaps, must not self-intersect, must not
  have dangles, must be covered by); Validate lists the errors, and clicking one zooms to it.
  Primary rows follow the layer's definition query, independently of selection, time windows
  and display filters. For **must be covered by**, every resident row of the covering layer
  supplies the reference coverage; its map filters do not narrow that reference set.
  A layer held in a projected system is checked in its own coordinates, as the analysis tools
  work in it. The dangle tolerance (`toleranceM`, 1 m by default) is measured flat there in its
  unit, an overlap or gap counts from a square metre of it, and a covering layer is converted
  into it, with a notice when its long edges, taken straight there, run more than a metre from
  where a check in longitude/latitude takes them. A rule whose covering layer that system can't
  hold is checked in longitude/latitude instead, and says so. A layer in Web Mercator, another
  world projection or a geographic system is checked in longitude/latitude, its dangle tolerance
  on the ground; there, a feature with a place that can't be given in longitude/latitude (one
  far past where its layer's own system reaches) is left out of the check, and a notice names
  the rules and counts them. An error at a place that can't be given in longitude/latitude is
  listed with its features but has no place for the Error Inspector to zoom to (in
  `topology.validate`'s answer, `located` is false and `lon` and `lat` are null), and a notice
  counts them. A rule that left a feature out is said to be checked incompletely, since its
  neighbours' issues there (a gap where it lay, a dangle where it joined) may not be real.
  On the desktop the check runs in the background, so the map stays in use: the status bar
  shows **Error Inspector** with its progress and **Cancel**, and a check that can be cancelled
  takes any amount of work (a gaps rule first joins all its polygons in one step, which
  **Cancel** stops only once it is done). A layer edited while it is checked makes the check say
  so: run Validate again. Headless script, assistant and command-line calls check on their
  caller's thread; when they cannot be cancelled, they stop after a fixed amount of work,
  saying which rules weren't checked completely (a gaps rule's join has no such limit).
  A desktop window requires the background queue instead of running the check inline. A line or
  ring too complex to check for self-intersections within the limit is listed at its first point,
  to be looked at, and its rule is said to be incomplete.
  Beyond 85.05° they follow the geometry tools (see
  [Geoprocessing tools](analysis.md#geoprocessing-tools), **Near the poles**).
- **Status**: features added, changed and deleted per layer since the last save.

### Annotating an image

**Analyze → Annotate** opens the annotation pane. It is also available from **View → Windows**
and Command Search. Add a GeoTIFF and a polygon feature layer first, then choose the **Image**
and **Target layer** in the pane, enable editing, and choose Circle or Rotated Box.
The ordinary tools remain available under Edit and share these settings.

Selecting an image defaults the **New shape grid** to **Original image pixels**. KHGIS reads
its original TIFF header, including rotation and shear, independently of any displayed overview.
New box widths/heights and circle radii are then expressed in source-image pixels. A circle in
image coordinates may appear elliptical on the map; a rectangle may appear skewed. The image is
not resampled by this choice, and shapes are not clipped to its boundary.

Choose **Web Mercator grid metres** explicitly to draw in map coordinates instead; those are not
ground-distance metres. Choosing **No image** restores that grid. When the target layer is held
in a projected system with an EPSG code (UTM, a national grid; not Web Mercator, another world
projection or a geographic system), that choice is the **Layer's own grid** instead: one grid
unit per unit of the layer's system, y down (a grid x is the system's x and a grid y minus its y,
whichever way its axes point), and a shape built
in it is written in the layer's own coordinates as built, with no conversion. Web Mercator grid
metres are then not offered for new shapes; a command takes them with `"frame": {"epsg": 3857}`. Under Edit, the same choices
are in Editing → New shape grid when a circle or rotated box tool is active. Grid changes affect
new shapes; existing shapes retain their own construction grid when moved, resized or rotated.
Undo/Redo retain those constructions within the session.

On desktop, header reads run in the background with progress and Cancel. Changing images,
switching to Web Mercator (or the layer's own grid) or using **Cancel Grid Read** stops only that lookup and preserves
unrelated queued work. The status-bar Cancel retains its queue-wide behaviour. Pixel-based
drawing waits for a valid grid; a failed or cancelled read never silently substitutes map metres.
After changing a source file externally, reload the image layer first, then use **Reload Grid**.
Original-pixel drawing and conversion share the same [source checks](#image-source-checks).
Removing/replacing an image invalidates its cached grid. Local and embedded GeoTIFFs are supported;
download remote originals first. In the browser, upload the original GeoTIFF. Other local formats
(including PNG, JPEG, ASCII grids and GDAL-converted images) are refused with guidance to export
the image as a GeoTIFF and add that file; reloading the unsupported source cannot supply its grid.
Construction grids require a supported EPSG coordinate system. Unsupported or custom systems
are refused during the grid read; choose a supported image or **Web Mercator grid metres** (the **Layer's own grid** on a layer that has one).
Changing projects or maps clears the old image binding, keeps pixel mode selected and reports a
warning. Drawing stays blocked until you choose an image again or explicitly choose Web Mercator
grid metres (or the layer's own grid); opening the pane does not clear the warning.
An image removed from the map keeps its last name as **Unavailable image**. Pixel drawing stays
blocked and **Reload Grid** is disabled until the image is restored or another image is chosen.
Choose **No image** to return explicitly to Web Mercator grid metres (or the layer's own grid).
**Original Image Grid** in Command Search reports the active image's original dimensions and
EPSG coordinate system in a notice, while keeping the Annotate pane open.

Space or middle-drag pans; releasing Space keeps the drawing tool. Use the selected object's
existing handles, Undo/Redo, and **Export GeoJSON…**. **Shape details** is collapsed by default;
expand it for numeric dimensions and additional editing controls. Map handles remain available
while the section is hidden. Refused drawing gestures show an error notification even when
**Shape details** is collapsed. The reason stays visible in the pane, and repeated refusals with
the same message do not add duplicate notices. Changing the image/grid or invalidating its source
cancels an unfinished new shape with an explanation; releasing afterwards does not save that
preview or create an Undo step. Exports contain
ordinary geographic polygons and feature properties; circles are polygon approximations.
Check **Use image filename** to suggest `img1.geojson` for an image named `img1.tiff`.
The preview shows the suggested basename; the save dialog still chooses the folder and lets
you change the name. The option starts unchecked and applies only to this pane’s GeoJSON
export; ordinary layer exports keep their layer-based names.

Image selection, grid choices and exact constructions are session-only. Reopened polygons can
be explicitly converted again. No image-binding metadata or palette sidecars are added.

For CLI, Python, Assistant/MCP and permitted plugins, `raster.imageGrid={"layer":"Image"}`
returns the original `epsg`, `width`, `height` and six affine coefficients in the same format
accepted by `edit.addBox.box.frame` and `edit.addCircle.circle.frame`. The query is read-only,
requires Files permission, and uses the shared read worker on desktop/MCP. Headless synchronous
callers must run file reads off their own UI thread. The desktop Script pane prepares grid queries
on its worker and shows the actual frame in each line's result, rather than a queue acknowledgement.
Queries may follow replayable selection/edit steps or query embedded rasters produced by
`gp.run` earlier in the same script. Accepted tool outputs retain their prepared raster data;
repeated queries and tools with multiple raster outputs use the matching output's grid without
rereading headers on the UI thread. Live output IDs and display styles are preserved. If a tool's
inputs change while the script is being prepared, all dependent grid results are discarded and
the script must be run again. File-opening or project-changing setup must run in a separate
script first. Scoped callers should use the individually approved query.

### Image source checks

Local GeoTIFF loading records the file revision with its decoded pixels. If a verified file changes
or becomes unverifiable during decoding, **Add Data** and **Reload Data** refuse that load rather
than accepting potentially inconsistent pixels. Wait for writes/cloud synchronization to finish,
then retry **Add Data**, or **Reload Data** for an existing layer. Or copy the image to a stable
local location: for a new layer, add the copy with **Add Data**; for an existing layer, point it at
the copy with **Repair Data Source** (**Reload Data** reads only the layer's current source, so it
does not pick up the copy). This load-time check also applies outside annotation workflows.

Original image grids are not offered for an image opened as a scan or laid over the view, which is
drawn where it was placed rather than where its file puts it, nor for an image read in place a view
at a time; choose map metres, or add the georeferenced GeoTIFF (clipped, if it is too large to open
whole).

Grid reads require loaded pixels and a matching verified revision. After known external edits,
reload the image layer and retry the operation. Detection compares metadata, not content hashes:
length and modification time, plus device/inode/change time on Unix or creation time on Windows.
Rewrites preserving every compared field go undetected, so reload after known edits even without
a warning. A cached grid remains aligned with the pixels retained in the session.

If the initial revision capture fails, viewing can still load, but grid reads report the original
metadata error. Check filesystem metadata support/access, or export the image as a GeoTIFF to
another location and add it; repeated reloads cannot repair unsupported metadata.

### Rotated boxes

Choose a loaded, visible polygon layer, turn **Edit › Edit** on, and select **Edit › Features ›
Rotated Box**. The existing **Editing** pane opens with precise controls for the selected box.
These are ordinary polygon features: the layer's fields, feature templates, symbology and edit
rules continue to apply. Box tools do not create annotation or class fields.

- Drag to create a box. Drag inside one to move it, or drag a corner or side handle to resize it.
  The opposite corner or side stays fixed. Hold ++shift++ to draw a square or preserve the
  aspect ratio while resizing a corner.
- Drag the round paddle outside the top edge to rotate; ++shift++ snaps rotation to 15°.
  Width, height and angle are regenerated from the construction, avoiding accumulated vertex
  rotation error. The pane also edits centre X/Y, width, height and angle numerically.
- Click a box to select it. ++alt++-click cycles overlapping features; ++shift++ adds to the
  selection. ++ctrl++/++cmd++-drag starts a new box even over an existing box.
- Hold ++space++ and drag, or drag with the middle mouse button, to pan. Releasing ++space++
  keeps Rotated Box active so the next click selects an object. The wheel still zooms.
- Right-click a box for **Edit Box Dimensions** or **Delete Selected Box**. The delete action
  removes only that object; the ordinary ++delete++ shortcut removes the selection. Each
  completed move, resize, rotation or deletion is undoable. ++esc++ cancels a held gesture;
  press it again to leave the tool.

The interactive tool starts in the layer's own grid when it has one (see
[Annotating an image](#annotating-an-image)), and otherwise in Web Mercator grid metres, **not
ground metres**; angles run clockwise from grid east. `edit.addBox` without `box.frame` uses
Web Mercator grid metres, as before; `"frame": {"epsg": 32632}` builds in that system's own grid
(the layer's own when it is held in it). Activating the interactive tool, including through `tool.set`, requires
an untilted, non-globe Earth view. The geometry commands (`edit.addBox`, `edit.updateBox` and
`edit.deleteBox`) work independently of the map's projection and pitch, using the construction
grid on an Earth map. Boxes crossing the antimeridian, the polar editing limit, and unsupported
projection or datum transformations are refused. The grid is frozen for an existing box.
Scripts can supply an original image grid
from `raster::geotiff::read_image_grid` through `rustgis_engine::box_edit::Frame::from_grid`;
then the box dimensions and centre are original image pixels, including for rotated/skewed
GeoTIFFs. This does not bind a layer to an image or save image metadata.

Construction is kept only in the current session. An independent vertex edit disables the
box handles rather than silently fitting a new box; undo restores them. Saving/reopening or
sharing GeoJSON leaves **ordinary polygons** and ordinary feature properties. In-session edits
preserve feature identity; import uses the normal GeoJSON reader. Copy/paste transfers ordinary polygon geometry and attributes, not construction parameters;
the original keeps its constrained handles. There is no automatic recognition of imported polygons. Use **Edit Vertices** to edit those polygons.
**Export Features** (`share.exportLayer`) includes one counted note explaining that box
construction does not round-trip. Explicit project saves/downloads, map/layer files, project
and map packages, data conversions and feature-bearing web shares report the same loss.
Source polygons contain four transformed corners joined by straight edges; curved grid edges
are approximated. The target format may further approximate or omit geometry: CSV writes
representative points and GPX does not retain polygon areas, with their own format-specific notes.

Commands use the same editing and undo paths. The follow-up examples assume `edit.addBox`
returned `{"row":0,...}`; replace `0` with the returned row when the layer already has features.
Pass that feature's ID as `featureId` when updating or deleting after other edits:

```text
edit.addBox={"layer":"Training polygons","box":{"center":[1000,1000],"width":200,"height":100,"angle":30},"attributes":{"class":"vehicle"}}
edit.updateBox={"layer":"Training polygons","row":0,"box":{"center":[1000,1000],"width":240,"height":100,"angle":45}}
edit.boxInfo={"layer":"Training polygons","row":0}
edit.deleteBox={"layer":"Training polygons","row":0}
```

`attributes` names must already exist in the layer. `edit.updateBox` and `edit.deleteBox` also
accept `featureId` to refuse a stale row. `edit.boxInfo` returns the current construction;
updates keep its frame when `box.frame` is omitted, and preserve the feature's identity/attributes.
`edit.updateBox` changes only the shape and rejects an `attributes` parameter; use `edit.setValue`
to change attribute values.
An optional `box.frame` holds `epsg`, original `width`/`height` and the full GDAL-order `affine` array. Only recognised EPSG
frames with supported datum transformations are accepted. These parameters are command input,
not GeoJSON properties or a new saved-file representation.

### Circles

On a loaded polygon layer, turn **Edit › Edit** on and choose **Edit › Features › Circle**.
This creates ordinary feature polygons, independently of the annotation workflow or graphics.
The existing **Editing** pane opens with centre X/Y, radius and polygon tolerance controls.

- Drag from the centre to the edge to create a circle. Drag inside an existing circle to select and move
  it, or drag its round radius handle to resize with the centre fixed.
- Click to select, ++alt++-click to cycle overlaps, ++shift++-click to extend the selection.
  ++ctrl++/++cmd++-drag forces a new circle over existing features.
- Hold ++space++ and drag, or middle-drag, to pan; releasing ++space++ keeps Circle active.
  Right-click for **Edit Circle Dimensions** or **Delete Selected Circle** (just that object).
- Each completed gesture is one undo step. ++esc++ cancels the preview before another press
  leaves the tool. Templates, ordinary attributes and edit rules work as for other features.

The interactive tool uses the same flat Earth view and frozen construction grids as Rotated
Box: the layer's own grid when it has one, else **Web Mercator grid metres, not ground
metres**; `edit.addCircle` without `circle.frame` uses Web Mercator grid metres, as before. Scripts may
supply `circle.frame` from an original GeoTIFF grid via `box_edit::Frame::from_grid`; centre,
radius and tolerance then use original image pixels, including rotated or skewed grids.
A pixel circle may look elliptical on the map. Geometry commands remain view-independent.
Antimeridian crossings, polar editing limits and unsupported transformations are refused.

The exact centre/radius are session-only. Geometry is regenerated with 32–2048 straight edges;
`tolerance` (command default **0.25 grid units**) bounds the local-circle sagitta **before projection**,
not error in geographic coordinates or ground distance. New mouse-drawn circles choose the
larger of 0.25 grid units and radius/10000; this value is shown in the pane and preserved by
moves and resizes. Requests needing more than 2048 edges
are refused; increase tolerance or reduce radius. Commands report the edge count and approximation.
Changing a radius does not repeatedly rescale old vertices.

Exported GeoJSON holds only ordinary polygons and feature properties. **Export Features**
reports a counted circle-construction/approximation note, separately from any box or format
losses. Explicit project saves/downloads, map/layer files, project and map packages, data
conversions and feature-bearing web shares report this loss too. Reopening a project or
importing GeoJSON leaves polygons; use **Edit Vertices** for those. There is no automatic
circle detection, image binding or custom metadata. Independent geometry edits disable the
circle handles; undo restores them when the original geometry returns. Copy/paste produces
ordinary polygons in the target; the original retains its circle construction.

```text
edit.addCircle={"layer":"Training polygons","circle":{"center":[1000,1000],"radius":100,"tolerance":0.25},"attributes":{"class":"tree"}}
edit.updateCircle={"layer":"Training polygons","row":0,"circle":{"center":[1010,1000],"radius":120,"tolerance":0.25}}
edit.circleInfo={"layer":"Training polygons","row":0}
edit.deleteCircle={"layer":"Training polygons","row":0}
```

Replace `row:0` with the row returned by `edit.addCircle`. Update/delete accept `featureId`
to refuse stale rows. Updates preserve IDs and attributes, inherit an omitted frame and refuse
an explicitly changed frame. `edit.updateCircle` changes shape only; use `edit.setValue` for
attributes. Attribute names must already exist. `edit.circleInfo` returns the current construction.
`circle.frame` has the same EPSG, dimensions and affine input fields as `box.frame`, with no
new saved-file representation.

### Moving shared polygon vertices

**Edit › Features › Shared Vertices** opts polygon moves into linked editing. It starts off,
lasts only for the current app session, and is not saved in projects or preferences. With it on,
dragging a polygon vertex moves every polygon vertex in that layer stored at exactly the same
original coordinate, including unselected and filtered-out rows, point-only contacts, other
polygon parts and holes. Unrelated polygons touching by chance at that point move together too;
turn the switch off to move just the source feature. Inserting and deleting vertices, and moving
line or point vertices, keep their existing behaviour. Changing the switch cancels a held drag.

The command uses row positions and the same vertex addresses as `edit.vertex`:

```json
{"layer":"Parcels","row":0,"part":0,"ring":0,"index":3,"lon":12.5,"lat":41.9}
```

Run these parameters with `edit.moveSharedVertex`. In place of `lon` and `lat`, `x` and `y` give
the place in the layer's own coordinates, written as given. It returns the source `part`, `ring` and
`index`, plus `modified`: the number of features whose geometry or attributes actually changed.
Every matched feature runs through attribute rules and archiving in one transaction; a rejection
rolls back the whole edit. A successful command is one undo step. As with `edit.vertex`, a direct
same-position command still runs the rules and records an edit, even if `modified` is zero.
Undo retains cumulative edit counts. Streamed layers require **Load All Features** first.

This moves coincident **vertices**, not every shared boundary. For a boundary stored as P–Q
on one polygon and P–R–Q on its neighbour, moving Q moves the two stored Q vertices but leaves
R in place. It does not remap intermediate vertices, insert missing ones or refuse the edit
because vertex densities differ; the two boundaries can separate. There is no tolerance or
nearby-coordinate matching. Use the `mustNotOverlap` and `mustNotHaveGaps` topology rules, then
**Edit › Manage Edits › Topology › Error Inspector (validate)** (`topology.validate`) to inspect a coverage.

### Distance units in commands

`edit.move`, `edit.traverse` and constant `edit.elevation` accept `"units": "Feet"`,
`"Meters"`, `"Kilometers"` or `"Miles"` (case insensitive). Omitting `units` keeps the
existing metre default. All traverse legs use the command's units. Conversion to metres
happens before ground-to-grid corrections and distance limits; stored elevation stays in
metres. Feet mean international feet (0.3048 m), independently of the source CRS's units.

For example, `edit.move={"dx":500,"dy":0,"units":"Feet"}` moves selected features
152.4 metres east.

## Data design

The Data tab's Data Design pane keeps attributes valid, on every edit (creating, pasting,
attribute edits, Calculate Field):

- **Domains**: coded values (`code=description`) or a numeric range for a field.
- **Subtypes**: an integer field's codes, each with a name and default values for new features;
  the layer is symbolized by subtype.
- **Attribute rules**: calculations (a field set from an expression on every insert and update)
  and constraints (a SQL condition every feature must meet).
- **Contingent values**: the combinations of values allowed across fields.
- **Archiving**: keeps every edit with its time; restore the layer as it was minutes ago.
- **Relationships**: link two layers by key fields; **Related Data** selects the rows related to
  the selection.

## Clipboard and pop-ups

Copy (++ctrl+c++) and Cut (++ctrl+x++) take selected features from one layer: the active layer
if it has a selection, otherwise the first layer with selected features. Paste (++ctrl+v++)
adds them to the layer selected in Layers, matching fields by name and converting values to the
destination field types; unmatched fields stay empty. Geometry types must match. A feature with a
place the destination layer's coordinate system can't hold is left out, and a notice counts them.
**Paste Special** adds them as a new layer instead. Copied features also go on the system clipboard as GeoJSON, so
they can be pasted into another KHGIS window or a text editor, and GeoJSON copied elsewhere
pastes into KHGIS. **Copy Path** copies the selected layer's data source path.

Whole-layer copying is separate: use **Copy Layer** or **Copy Group** and **Paste Layer** in the
Layers pane's context menus to preserve symbology and other layer settings, including when
moving layers between maps.

Pop-ups (Home › Navigate) choose which layers a click with Identify identifies: the topmost layer
under the click, every visible layer, only selectable layers, only the layer selected in Layers, or
nothing. The pop-up lists every feature under the click in those layers, overlapping ones included
(up to 100): step through them with ‹ ›. The feature shown is the one selected; when the pop-up
shows a raster's pixel or a web tile layer's feature, nothing is selected. The topmost and
visible modes take a raster's pixel values too, placed among the features by the drawing order: a
raster drawn over a polygon (rain clipped to an area whose outline stays on the map, say) shows its
pixel, and a polygon drawn over a raster shows its feature. The other two modes show the topmost
raster's pixel only when no feature is under the click. The magnifier in
the pop-up's header zooms to it. Long feature titles and layer names are shortened with an
ellipsis to leave room for the header controls; hover over either name to read it in full.

A value that is a web address is a link: click it to open the page in your browser (a new tab in the
web app), or right-click it for **Copy Link**. It must be the whole value: `http://` or `https://`
(in any case), a host name or IP address with no user name before it
(`https://bank.example@other.example/` stays text), at most 2048 bytes, and no spaces, control
characters, quotes or backticks, angle brackets, braces, backslashes or `^`. A picture kept with a
feature (a geotagged photo's thumbnail, a `data:image/jpeg`, `png` or `webp` value) shows at the top
of the pop-up. Without one, the pop-up can show a picture from the web: the `https://` address in a
field named `image`, `image_url`, `photo`, `photo_url`, `picture`, `picture_url`, `thumbnail` or
`thumbnail_url` (in any case, with or without `_`, `-` or spaces), or else the first address whose
path ends in `.jpg`, `.jpeg`, `.png` or `.webp`, with fields taken in the order of their names. An
address that can be fetched comes before a plain `http://` one or one on the local network. Fields
such as `image_page_url` or `image_credit` stay links or text in the list.

A picture from KHGIS's own asset server (`https://assets.rustgis.app/…`) is fetched as the pop-up
opens. A picture from any other server isn't: the pop-up shows **Show Picture** and the server's
name, and fetches nothing until you click it, because the request tells that server that someone
opened the data (see [Privacy](../privacy.md)). A spinner shows while a picture is fetched. PNG, JPEG,
WebP and GIF pictures of up to 4 MB and 2048 × 2048 pixels are shown (on every platform; any other
format, such as BMP or TIFF, shows "Picture unavailable: … pictures aren't supported"); the last 16 addresses' pictures are kept for the
session, so opening the pop-up again shows the picture without asking again; they are forgotten with
the web layers' cached tiles (signing out of ArcGIS, a login that ends, **Reload Web Layers**). When
one can't be shown, the pop-up says why ("Picture unavailable: …": the server's answer, a network
error, a server that stops sending it, not a picture, a picture format that isn't supported, too
large) and doesn't ask again; its address stays a link. A plain `http://` picture, or one on this
computer or the local network, is never fetched. In the web app the picture's server must allow it
to be read from another site (CORS); many photo sites do, some don't. It must also give the picture
at that address: the web app refuses a redirect, as it does for every download.

The topmost and visible modes also identify the features of vector tile layers under the click:
PMTiles and MBTiles archives and vector tiles added as data (not catalog basemaps or MapLibre
styles), beneath the map's own layers. Each shows its tile layer and source layer (`firenze ›
buildings`) and its attributes; tile features can't be selected or zoomed to.

They ask WMS layers too (WMS tile layers that are shown and, as far as their service's
capabilities say, queryable): KHGIS sends the service a standard GetFeatureInfo request for the
point (WMS 1.3.0 or 1.1.1, as in the layer's address), asking for GeoJSON when it offers it, else
GML, other XML, plain text or HTML. While it asks, the pop-up says "Asking the map service…".
When something else is under the click, it waits up to 4 seconds for every layer asked to answer,
then shows the features found and answered together, in drawing order; answers that come later
join it as they arrive. When nothing else is, it waits until an answer has features, and closes
once every layer asked has answered (or failed) without any.
When the service answers with an error in that format (swisstopo's MapServer can't write some of
its layers as GeoJSON, but answers them in GML), KHGIS asks again in the next format it offers,
and keeps asking that layer in it for the rest of the session.
Topmost asks only the highest WMS layer that can be asked at the point (one that covers it and is
queryable), and only when it is drawn over the feature found, or nothing was found; its features
then take that feature's place. A project doesn't save the request: a WMS layer from a project reads its service's
capabilities again on its first click (once for all the map's layers from that service), so until
then Topmost takes it as one that can be asked.
`identify` lists the requests in `featureInfo`, and `identify.featureInfo` reads an answer (or, on
the command line, asks the service and waits).

A tile layer's row in Layers can be clicked to select it, as a map layer's can (`map.selectTiles`;
no map layer is active then, and clicking one ends it). With **Selected in Layers**, a click on
the map then identifies that tile layer alone: a WMS layer is asked as above, and a vector tile
layer, archive or MapLibre style lists its features. This works for catalog basemaps and MapLibre
styles too, which the topmost and visible modes leave out.

### Manually converting imported polygons

Circles and rotated boxes shared as GeoJSON reopen as ordinary polygons. To edit one with
constrained handles again, turn **Edit › Edit** on, select its loaded polygon layer, right-click
the object and choose **Convert Polygon…**. Choose Circle or Rotated Box once, in the conversion
pane. The **Editing** pane also has
**Convert Selected Polygon…**, and Command Search has **Convert Polygon to Shape…**. These tools
are available independently of any annotation workflow. A right-click keeps the selected object
under the pointer; Alt-right-click cycles overlapping objects. In Explore, selection tools and
Edit Vertices, right-clicking a polygon selects that object for the menu. Right-clicking empty
space preserves the selection but offers no conversion target. Circle and Rotated Box instead
clear the selection on empty space, ready to draw another shape. Drawing and measurement tools
keep their current selection when opening the map menu.

1. Choose Circle or Rotated Box and a construction grid. The shape defaults to the active
   Circle or Rotated Box tool when opening conversion; other tools default to Circle. The default is the layer's own grid when
   it has one (as for drawing), else **Web Mercator grid metres**, not ground metres, also for
   `edit.previewShapeConversion` without `frame` (`"frame": {"epsg": 3857}` asks for Web
   Mercator there). Choose an open GeoTIFF to fit in its **original image pixels**,
   preserving the source affine transform, including rotation and shear, rather than using a
   display overview. Local GeoTIFFs and embedded/browser-uploaded GeoTIFFs are supported; remote
   original grids must be downloaded and added first. An unreadable or unsupported source gives
   an error, without falling back to a different grid.
   The same [image source checks](#image-source-checks) apply. If asked to reload, use
   **Reload Data** on the image, then retry **Preview Conversion** or **Convert Now**.
2. For a quick conversion, click **Convert Now** to fit and apply using the chosen shape and
   grid, without a preview or another confirmation. Alternatively, click **Preview Conversion**
   to show an orange outline without changing the feature or undo history, review or adjust the
   centre and dimensions, then **Apply Conversion** or **Close**. Apply replaces Convert Now
   in the same button position; the actions and Construction Grid stay in place after preview.
3. Both routes replace only this feature, preserve its ID and attributes, and enable the existing
   Circle or Rotated Box editor. One Undo restores the original polygon and construction state;
   Redo restores the conversion. The desktop performs fitting and header reads in the background,
   with progress and Cancel in the status bar. Cancel or a changed source/selection before fitting
   finishes leaves the geometry and history unchanged. **Close** abandons an uncommitted
   preview; **Cancel Fitting** stops an active fit. After applying, use the regular **Undo**
   action to restore the original polygon. Drag the map to pan while fitting or
   reviewing a preview.

Conversion is not captured by **Record Task**: the proposal belongs to the current session and
cannot safely be replayed after reopening a project. A notice explains when a conversion is
omitted from the recording.

A rotated box uses the minimum-area enclosing rectangle of the input vertices in the chosen
planar grid (longer side as width, clockwise angle in `[0,180)`). A circle uses the centre of
the vertices' axis-aligned bounds and the maximum vertex distance as radius. This deterministic
circle encloses the vertices; it is not a least-squares or minimum-enclosing-circle fit.
The tolerance starts at the larger of 0.25 grid units and radius/10000, before projection.
Both operations can change the boundary; neither promises recovery of the original construction.
Transformed edges are still represented by straight polygon edges, with the limits described above.

Conversion accepts a single closed polygon without holes, with at most 4096 vertices (excluding
its closing duplicate). Multipart features, holes, degenerate grids/polygons and unsupported
projection boundaries are refused, never silently discarded. A source or selection changed while
reviewing the preview invalidates it; preview again. Edit rules that change the proposed geometry,
attributes or identity cause the whole conversion to be refused. Larger polygons must be simplified
explicitly before fitting.

The result remains an ordinary polygon on disk. Centre, radius and box dimensions live only in
this session; saves and exports retain the existing counted construction-loss notes. No custom
GeoJSON metadata, image bindings, class palette format or saved-file changes are introduced.

Scripts, CLI, Python, the Assistant/MCP and permitted plugins use the same commands:

```text
edit.previewShapeConversion={"layer":"Annotations","row":0,"kind":"rotatedBox","image":"Original TIFF"}
```

Pass that command's complete answer as `preview` to
`edit.applyShapeConversion={"preview":…,"confirm":true}` in the **same live session**. Preview is
read-only and does not grant consent to Apply. Preview tokens cannot be reused after reopening
a project; saved workflows must obtain a fresh preview. Omit `image` to use Web Mercator, or supply `frame`
with the same EPSG, dimensions and affine fields accepted by `edit.addBox` (image and frame are
mutually exclusive). Preview may read a source file and therefore declares the Files permission.
Synchronous API callers must invoke fitting off their own UI thread. On the phone the commands
are usable through its existing command interface; the desktop-style right-click menu is not a
new touch-bar destination.

## Excel files, joins and survey corners

**Open File…** in the Spreadsheet opens an Excel (`.xlsx`, `.xlsm`, `.xlsb`, `.xls`), OpenDocument (`.ods`)
or CSV file, each of its sheets as a sheet, with formulas, colours, number formats, column widths, merged
cells and frozen rows (these looks from `.xlsx` only). A formula KHGIS can't work out keeps the value Excel
gave it. Bar, line and pie charts come as cards on the Dashboard, drawn from the same cells.
**Export ▾ › Excel** saves all the sheets as an `.xlsx`, without the charts.

Cells copied in Excel or Google Sheets paste with Ctrl+V; `12.5%` and `$1,200` stay numbers. A chart copied
in Excel can't be pasted, as Excel gives a browser only its picture: open its file instead.

**To Map**, in the Spreadsheet and under **Tools** in the attribute table, makes layers from the coordinates in the rows, as
the corners of a land survey: points with their numbers, each side with its length in metres, and polygons
with their area in hectares. The columns, the system (UTM 48N, or longitude and latitude) and one polygon per
parcel are told from the headings and values; change what is wrong and click **Make Layers**. Corners are
joined by their number, or in the rows' order where that boundary would cross itself. X and Y the wrong way
round are turned, and places outside Cambodia are said.

**Join** brings columns by a name or code both tables have, such as an Excel sheet's figures into a commune
layer. The two columns that match the most are chosen, and the names that match on neither side are listed
before you click **Join**. **Update columns of the same name** writes a newer file into the columns joined
before.

```
table.toShapes={"text":"Parcel,No,X,Y\nP1,1,500000,1270000\nP1,2,500100,1270000\nP1,3,500100,1270100\n","name":"Survey"}
table.join={"layer":"Communes","with":{"table":"Population"},"by":"COM_CODE","theirs":"code"}
```

### An interactive dashboard from a sheet

**Chart ▾ › Whole Dashboard** in the Spreadsheet (or **Auto ▾** on the Dashboard) makes cards for the sheet:
its totals, a map where a column names Cambodia's provinces, districts or communes, and charts by its other
columns. Click a province on the map, a bar or a slice, and every other card shows that one alone; click it
again, or its name with ✕ at the top, to show all. Rows headed *Total* or *សរុប* aren't counted.

Where a column has years, **▶ Years** plays every card year by year on one scale; the slider goes to any year.

**Chart ▾ › Map of Provinces** makes the map alone, coloured by the column the cursor is in; with a
PivotTable, or names and numbers selected, by those. Names may be in English or Khmer, with or without
*Province* or *ខេត្ត*, in their usual spellings, or codes. Names that aren't found are said under the map. Two
districts of one name are told apart by a column with their province.

A Map card colours a layer too: under **Edit › ⚙**, **By** counts or sums the layer's features by the places a
field names (facilities by province), and **(its own shapes)** colours its polygons by a number.

## Statistics

The **Statistics** tab (**+ › Statistics**, or its button beside the Chart Gallery's) asks a question of a layer or a
sheet and says what it found in plain words, with its tables and a chart. The definitions are R's: summaries,
normality (Shapiro-Wilk), t-tests, Mann-Whitney, ANOVA with Tukey's comparisons, Kruskal-Wallis with Dunn's,
chi-square, correlation, linear and logistic regression, Mann-Kendall trends, principal components and k-means.
**Compare Groups** looks at the data and picks the test itself.

A layer has the map's own too: **Moran's I**, **Local Clusters (LISA)**, **Hot Spots (Gi\*)**, **Nearest Neighbour**,
**Centre and Spread** and the **Variogram**. **Show on the Map** makes a new layer coloured by what each feature got:
its cluster, hot spot or residual. Neighbours are areas that touch, the nearest places, or those within a distance.

**Send to** puts a result, or any chart of the **Chart Gallery**, on the Map Layout, in the Document, on a slide, on
the Dashboard (drawn again as the data changes) or in the Spreadsheet. The gallery charts sheets as well as layers.

## Research papers

In the **Document** tab, **Paper ▾ › New Research Paper** lays out a paper: title, authors, abstract, keywords,
the usual sections and the references, in a serif face with a journal's margins. **Set as a paper** does the same
to a document already written.

**References…** keeps the paper's library. **Import** reads EndNote (XML, `.enw`), RIS (Zotero, Mendeley, journals'
pages), BibTeX and PubMed (`.nbib`) files; a work already there isn't added twice, only what it lacked is. **Find**
asks Crossref for a DOI or a title. **Export** writes RIS or BibTeX.

**Cite ▾** puts a work where the cursor is: `[@Yam2024]` in the text, `(Yam et al., 2024)` or `[1]` on the page.
`[@Yam2024, p. 12; @Lee2023]` cites a page and several works, `[-@Yam2024]` the year alone, `@Yam2024` reads
`Yam et al. (2024)`. The list of references follows by itself, in APA 7, Harvard, Chicago, Elsevier Harvard,
IEEE, MDPI, Vancouver or Nature style. `*italic*`, `**bold**`, `km^2^` and `CO~2~` are set as they read.

Figures, tables, equations and headings are numbered; **Cross-reference ▾** speaks of one (`Figure 2`), and the
number follows when it moves. An **Equation** is typed as in LaTeX, or picked from ready ones (NDVI, EVI, kappa,
RMSE, Moran's I…). Tables are ruled as journals rule them, charts drawn for a journal, map pictures taken at 300
dots an inch, 85 mm (a column) or as wide as the text.

**Check the Paper** lists what a reviewer or an editor would send it back for: works cited but not in the library,
references that lack a year, a journal or a DOI, figures without a caption or never spoken of, pictures under 300
dots an inch, a long abstract. It doesn't check what the paper says.

**Export Word** keeps the numbers, captions and cross references as Word's own fields and the equations as Word
equations. With **Word: EndNote citations** on, citations go as `{Yam, 2024 #12}`, which EndNote formats in Word
(Update Citations and Bibliography) from the library they came from.

## One project file, and its contents

**Project › Project Contents** (also under **＋** by the map tabs) lists all the project holds: maps and their
layers, layouts, sheets, the Dashboard, statistics results, the Document with its references, forms, slides and
notebooks. A click opens one. Each says whether it is in the project file, a file linked on this computer, or read
from the web as it is drawn. Statistics results are kept with the project from one session to the next.

**Files** keeps anything else with it, up to 40 MB each and 150 MB together: a questionnaire, a permit, photos, an
article, a script. **About the Research** holds its title, authors, summary, data sources and licence. **Ready to
Share** says what is still missing, and **How the Results Were Made** lists the tools and tests run, in order, to
put in the Document.

**Save as One File** saves it all: the project file in the browser, a project package (`.rgispkg`), with linked
rasters in it, on the desktop. Basemaps and web layers still need the internet.

## Project plan

**Project › Project Plan** (also under **＋**) keeps the work's phases, tasks and milestones, in a table beside a
timeline. Start from a ready plan (a research project, a household survey, a mapping project) or an empty one. Click a
date for a calendar; drag a bar to move the task, or its right end to make it longer. The wheel pans and Ctrl with it
zooms; **Fit** shows it all. The red line is today, and a task past its last day and not done is outlined in red.

Click a row for the rest: the task it comes **After** (it starts when that one has ended, and moves with it), a note,
and **Count**, which takes its progress from a layer's records: 120 interviews of the 400 planned are 30%. Several
people in **Who** are parted by commas, and the list above shows one person's tasks.

**Send to ▾** puts the timeline and its table in the Document, on a slide, in the Spreadsheet or on a layout, or
writes a calendar file (`.ics`) for a phone's calendar. In Project Contents, **Put What Is Missing in the Plan**
makes tasks of what Ready to Share still lacks.

## 3D models

**Project › 3D Model** (also under **＋**) builds in 3D by drawing a flat shape and pushing or pulling it, in true
metres. Red is east, green north and blue up. A project keeps its models.

Begin with an **Empty Model**, the **Example House**, or **From the Map**: the buildings selected in the active
polygon layer, to true size, and already raised when the layer has an **Extrusion**.

| Tool | Key | What it does |
| --- | --- | --- |
| Select | Space | A click picks a face or an edge, two its sides too, three all of it. A box dragged to the right picks what is all within; to the left, whatever it touches. Shift adds. Delete removes |
| Line | L | From place to place. A closed loop is a face; a line across a face parts it |
| Rectangle, Circle, Polygon | R, C, G | On the ground or on any face |
| Push/Pull | P | Raises a face, sinks it, or opens a hole where it is even with the far side |
| Offset | F | A second outline within a face, or around it |
| Move | M | What is picked, or the edge or face dragged: raise the line along a flat roof and it is a gable. With Alt or Ctrl, a copy |
| Rotate, Scale | Q, S | About a middle; by a grip |
| Wall | W | From corner to corner, 3 m high and 20 cm thick. The first corner again closes a room; Enter or a double-click ends it |
| Building | N | A long building of rooms, with doors, windows, a corridor, stairs in the last bay when it has more than one floor and is over 7 m deep, and the roof chosen under Roof: its front from end to end. `40,9` is its length and depth, `3s` its floors |
| Roof | U | A click on a level face, such as the top of the walls: gable, hip, pyramid, shed, flat with a parapet, or Khmer in tiers |
| Stairs | J | From their foot to their head; the steps are worked out |
| Insert | I | Doors and windows in a wall, columns, a fence, a water jar, trees and palms, a person, a car |
| Sign | A | Write it in the menu beside the tool, in Khmer or any other script, then click the wall it goes on, or the ground |
| Pond | D | Digs a level face to a depth, with sloping banks, and gives the earth to be moved |
| Materials | B | Bricks, tiles, wood, plaster, metal sheet, water, or any colour. With Shift, everywhere the same material is |
| Tape Measure | T | Between two places |
| Eraser | E | Edges, and the faces they closed; or a whole group |
| Walk | K | At eye height, indoors and up the stairs: hold the button and move, or the arrow keys |

Click and click, or drag. The pointer finds corners, midpoints and edges, and keeps to an axis when near one; the arrow
keys hold it to one (right: east, left: north, up).

**Exact sizes**: just type while drawing or right after, then Enter. `5` is a length, a height or a radius; `5,3` a
rectangle; `30` an angle; `8s` a polygon's sides; `4x` after a copy makes four. A wall also takes `3h` for its height and
`0.1t` its thickness; a roof its height, then how far it hangs over; a door its width and height; a pond its depth, then
how far the bank runs for each metre down. Sizes are in metres unless `cm` or `mm`
follows.

Turn with the middle button, slide with the right, and scroll to come nearer; or use **Orbit** (O) and **Pan** (H).
**View** has the top and the four sides, and parallel lines without **Perspective**. Shift+Z shows all of it. The line
under the picture gives an edge's length, a face's area, and the volume of what is closed.

**Groups**. A roof, a door or a tree is one thing: a click picks it whole. **Make a Group** (Ctrl+G, or the right
button's menu) does the same with what is picked. A double-click opens a group to change it inside, and its copies change
with it; **Make Unique** parts one from the rest.

**Sun** casts the shadows of any day and hour at the model's place. **Section** cuts the model open, upright or level as a
floor plan. **Ground** lays the satellite picture under it, or **The Map as It Is Now**: a picture of the map's own layers, your drone image with them, which the project keeps. The ground's heights, if
wanted, come from about 30 m apart, so they show hills and not a field's own level. **View › Keep This View** keeps where you look from with its
sun and section, and **Play the Views** goes from one to the next.

**Ground** also has the model's **Place**, a latitude and a longitude such as `11.930555, 104.713915` for its zero, and
**Turn All of It**, by degrees clockwise.

**Send to ▾** stands the model on the map as a layer of its own, puts a picture of it on a layout, in the Document or on a
slide, and saves PNG, glTF, OBJ and STL. The map's ground can't be dug, so a pond is a level patch there. SketchUp's own
`.skp` can't be read or written: use glTF or OBJ between the two.

**＋ › Add a 3D File…**, or a drop on the tab, brings in a `.glb` or `.obj` of up to 600,000 triangles, its pictures
kept. Each thing in the file can be moved, turned, copied, deleted and painted over (**No Material** brings back what it
came with). The right button's menu goes further: **Take Apart** gives each separate building, tree or window on its
own, and **Make Faces of It** turns what is plain, such as walls, into faces to push and pull, up to 8,000 triangles at a
time; what has pictures stays as it is. Large models turn more coarsely while they move.

**Room** shows the model on a table in a room over a city, one side as it is and the other as light; the slider beside it
moves the line between them. A ground with its heights glows with a line at each step of height. All tools work there as
they do outside it, **View › Top** looks straight down, and **Send to › Picture (PNG)** keeps the room in the picture.

## Metro maps

**Project › Metro Map** (also under **＋**) draws a map in the style of a metro's: stations on a grid, joined by
coloured lines that keep to straight and 45 degree ways and run side by side where they share the way. It suits a bus
or rail network, and as an infographic what only has an order: a course, a workflow, a project's timeline.

Start from a ready map, or:

- **Empty: Draw It**. With **Line**, click to add stations one after another; click a station there is, or another
  line, to meet it. Enter, or the last station again, ends the line; the first one closes a ring. **River** and **Park**
  are drawn the same way and go under the lines.
- **From a List…**. A row for each line: `Red #E05A2B: Market > River > School`. A station named on two lines is where
  they meet; `A = B` gives a second name, in another language or a note; `(ring)` after a line's name closes it.
- **From the Spreadsheet**. The sheet in view, a line and a station in each row, with a second name and a colour if
  there are (headings **Line**, **Station**, **Second name**, **Colour**, in English or Khmer).

With **Move**, drag a station (the arrow keys move the one picked half a cell), double-click a line to add a station
on it, and drag the legend, a river or a park's corners. The panel has what is picked: names, the side its name is on,
its mark. Names find the clearest side by themselves. **Dots**, **Ticks**, **Badges** and **Night** are the styles.
**List** shows the lines as text: change it and **Apply**, and stations that keep their name keep their place.
Under **…**, **Arrange Again** gives all stations new places, and **Untangle Lines** puts lines that run together in
the order that crosses least.

**Send to ▾** makes a layout of it, each line, mark and name an item to edit, or puts it as a picture on a layout, in
the Document or on a slide; it saves as SVG, PDF or PNG, and its lines and stations go to the Spreadsheet as a table.

## Data package for a repository

**Data Package**, in Project Contents, makes one zip as Zenodo, Dataverse and Figshare take it:

- `data/`: layers as GeoJSON in longitude and latitude (points as CSV too), rasters as GeoTIFF with all their bands,
  tables and sheets as CSV
- `README.md` and `data_dictionary.csv`: each file, each column's type, unit, meaning, missing values and range, where
  the data are from, how the results were made, and how to cite them
- `CITATION.cff`, `.zenodo.json` and `datapackage.json`, the same facts for repositories and programs, and the licence
- `files/`: the files kept with the project; with **With the Document**, the paper as PDF and its references

Open a layer or a sheet there to say what its columns hold and in what unit, and untick what stays out: a whole
file or a column. Columns whose names say they may tell who somebody is (names, telephone numbers, birth dates) are in
red; this goes by the names of the columns only, so look at the data too. **Points** rounds places to about 100 m or
1 km, so a household is harder to find by them; where homes stand far apart that may not be enough. Web layers and what was left out are listed in the README. The package is
made on your computer; nothing is sent anywhere until you upload it.

## Tabs side by side and in groups

Right-click a document's tab for **Split View: Beside** or **Under**, or drag the tab to the right or the foot of the
view: write in the Document beside the map, or see the Spreadsheet and the Dashboard together. The bar between them
shares the room; Undo is of the side last clicked.

Right-click any tab for **Tab Group**: a group has a name and a colour, folds to its name with a click, and takes
tabs dragged onto it. **▾** beside **＋** lists every tab, finds one by name, and groups them by kind. Groups and the
split are kept with the project.

## Forms

The **Form** tab (**＋** beside the map tabs) shows a layer's or a table's records one at a time, to
look through and fill in, as a form in Microsoft Access does. **New Form ▾** makes one for any
feature layer of the map or table of the project, with all its fields; **Household Survey (sample)**
makes a layer of households, a table of their members and a form for each, to start from or learn by.

**Fill In** goes through the records: first, back, on and last, a search (Enter shows the first
found), **New**, and **Delete** (clicked twice). Going to another record saves the one before; what
can't be saved is said at the field and the record stays. Each save and each delete is one step for
Undo. A record of a layer is selected on the map, which moves to it; **Show on Map** goes there. A
new point is placed at your GPS position or the middle of the map; a line or area is drawn on the
map first, then filled in here.

**Linked records** belong to the record shown: a household's members, a parcel's plots. They are
listed under it, with Add, Edit and Delete, and follow it when its key changes; deleting the record
deletes them too.

**Design** sets the form up. Drag ≡ to move an item; click one to set its label, a second label (in
another language), how it is filled in (by its type, long text, choices, a photo, or the next
number: `HH-009` gives `HH-010`), a hint, whether it is needed, and when it is shown (only when
another field holds a value). **New Field ▾** adds a field to the layer. Sections and notes divide
the form. A field of a layer with a list of values in its data design offers that list, and its
rules are checked when the record is saved.

Clicking a feature on the map shows its pop-up, whose form button (beside the pencil) opens the
feature's record in the layer's form, or in one made for it with all its fields. **On a phone** the
form comes in the panel under the map; tapping another feature of the layer then shows that one, the
one before saved. **Form** beside the study area opens the forms too; **✕** goes back to the labs.

The forms are kept with the project.

### Forms from KoBoToolbox

**New Form ▾ › KoBo Form (XLSForm)…** opens a questionnaire designed in KoBoToolbox or ODK (in
KoBoToolbox: the form's ⋮ › Download XLS, or Download XML). It makes a point layer for the records (a table, where the
form asks for no place), a table for each repeated group, and their forms. KHGIS follows the form's
own rules: which questions are asked, what an answer may be, which choices follow from another (a
district's communes), what is required and what is calculated. Labels show in the form's language
with a second one, Khmer where it has it. What it can't ask is listed over the form: a repeated group
inside another, sound and video, matrix questions as a matrix, and functions such as `pulldata`.

**Share ▾ › Answers from KoBo…** puts what was already collected into the form shown: in KoBoToolbox,
Data › Downloads, as XLS (with the repeated groups) or CSV, headed by names or by labels. Each record
keeps KoBo's own number (`K501`), so a later download adds only what is new. An answer edited in KoBo
after it was added isn't changed here.

With no form at hand, pick the answers themselves under **KoBo Form (XLSForm)…**: KHGIS makes the form
from them (the lists from the answers given, the place, photos as links to KoBo) and puts them in it.
When a question is asked isn't in the answers, so every question shows.

The same rules work in any form, under **Design**: **Asked if** (`${age} >= 15`), **Allowed if**
(`. >= 0 and . <= 120`, where `.` is the answer), and **Calculated** fields
(`sum(${income}) div count(${member})`).

### Cleaning a survey

**Clean**, beside Summary, puts the answers right. The answers as collected are kept first, in a table
named *(as collected)*: at once for answers from KoBoToolbox, else with **Start Cleaning** or the first
fix. What is changed after that is found by comparing the two, so it doesn't matter where it is changed.

- **To Check** lists what is missing, not allowed, not among its choices, unusual, numbered twice, on
  another's spot or far from the others. Type or pick the right answer and click **Set**, or click
  **It's Right** to leave it and not be asked again. **Map** shows the record on the map, to look at or
  move; **Sheet** goes to its cell in the spreadsheet; **All on Map** selects all those listed.
  **Delete Blank Records** takes out those sent with nothing filled in.
- **Spelling** puts together answers that look like one, spelt in several ways. Pick or type the right
  one, then **Use for All**.
- **Compare** takes a second entry of the same records (a file from EpiData, Epi Info or Excel, saved as
  Excel or CSV) or an official list (a file, or a layer or table of the project). Records are matched by
  their number, else by the field that matches the most, which you can change. Click a value to keep it
  or to take the other.
- **Changes** lists every value changed, place moved and record deleted, as it was and as it is, with a
  box for why. **Put Back** undoes one; **Log to Spreadsheet** makes the list a table to send.

In a sheet loaded from the survey's layer, cells to check are amber and cells changed since collected are
green; **Write to Layer** puts what you type there in the survey. Linked records (a household's members)
are checked for unusual numbers, but their changes aren't in the list.

```
form.keep={"layer":"Households","key":"hh_id"}
form.fix={"layer":"Households","values":[{"row":0,"field":"village","value":"Trapeang"}]}
form.changes={"layer":"Households","key":"hh_id","save":true}
```

### Summary

**Summary** sums the records up as they come in. **Progress by** counts them by village, by any other
field, or by who sent them. **To check** lists what is missing where it is needed, not allowed by its
rule, numbered twice, on one spot, far from the others, without a place, or unusual (far outside the
middle half of the answers, from eight answers on); click one to open its record. **Answers** counts
each choice, and gives the least, middle, mean and greatest of each number. **Copy** takes a table to
a spreadsheet.

### Several phones, one survey

KHGIS has no server of its own: each person fills in a copy, and the copies are combined.

1. Make the survey in the office, save the project and give everyone the file.
2. Each opens it on their phone and fills it in. In the evening, **Form › More ▾ › Send My Survey…**
   (**Share ▾** on a computer): type your name, then **Send** (Telegram, mail…) or save it.
3. In the office, open the project and choose **Form › Share ▾ › Combine Surveys…**. In a browser
   several files can be picked at once; each is reviewed in turn. Then save the project.

The review counts the records that are new, the same here, and combined before, and lists those of
one number that differ. For each, **Keep Both** when they are two households (each phone gave the
next number to one of its own): the one from the file gets the next number here, its members with
it. **Take the File's** or **Keep This One** when they are one household. KHGIS suggests one:
households made on two phones are always two, and a record someone else also changed is kept as it is
here.

A file can be combined again and again as the work goes on: what was combined is remembered with the
project, so only what is new is added, and a phone's older copy of a record doesn't undo a newer
one. A record deleted on a phone is not deleted here. Combining is one step for Undo.

```text
form.save={"table":"Household members","attributes":{"hh_id":"HH-001","name":"Dara","age":4}}
form.combine={"text":"…","forms":[{"layer":"Households","key":"hh_id","linked":[{"table":"Household members","key":"hh_id","parentKey":"hh_id"}]}]}
form.delete={"layer":"Households","row":2,"linked":[{"table":"Household members","key":"hh_id","parentKey":"hh_id"}]}
```

//! Home › Project (New Layout, Import Layout), Publish › Map Frames, Map Surrounds and Text, and
//! Publish › Output (Export Layout) and Save As (Layout File): page layouts.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use rustgis_geom::{Coord, Extent};
use rustgis_map::layout::{
    Arrange, ArrowStyle, Background, CHART_BAR, CHART_BARS, CHART_OUTLINE, ChartOrder, ChartOutline, ClassLabels, CoordFormat, ElementKind,
    FeatureCounts, FontFamily, FrameShape, GRID_LABEL_PT, Grid, GridEdges, GridKind, GridStyle, Guides, LAYOUT_TEXT_SIZE, LINE_SPACING,
    LayerNames, Layout, LegendFit, LegendSizes, LineDir, LineHead, MAX_CHART_BARS, MAX_CHART_DECIMALS, MAX_CHART_OUTLINE_WIDTH,
    MAX_COLORBAR_TICKS, MAX_GRID_WIDTH, MAX_GUIDES, MAX_LEGEND_COLUMNS, MAX_LEGEND_LABEL_CHARS, MAX_LEGEND_LABELS, MAX_LINE_SPACING,
    MAX_SCALE_BEFORE_ZERO, MAX_SCALE_DECIMALS, MAX_SCALE_DIVISIONS, MAX_SCALE_SUBDIVISIONS, MAX_SECTIONS, MAX_TICK_MM,
    MAX_UNIT_LABEL_CHARS, MIN_ELEMENT_MM, MIN_LINE_SPACING, MapSeries, Orientation, PAGES, SCALE_BAR_TEXT_PT, ScaleBarFit, ScaleBarStyle,
    ScaleLabelPosition, ScaleUnits, Section, SectionLine, TABLE_TEXT_PT, TextAlign, TextCase, TextVAlign, TickSide, UnitLabelPosition,
    fit_scale, line_angle, line_at_angle, line_length,
};
use rustgis_map::report::StatKind;
use rustgis_map::symbology::{Dash, MAX_DASH_STEP, MAX_DASH_STEPS};
use rustgis_map::{Map, Rgba};
use serde_json::{Value, json};

use super::{b, f, numbered, ps};
use crate::{CmdResult, CommandSpec as C, Session};

mod chart;
use chart::*;
mod elements;
pub(crate) use elements::*;
mod export;
pub(in crate::cmd) use export::chart_notice_lines_in;
pub use export::*;
mod files;
pub(crate) use files::*;
mod frame;
#[cfg(test)]
pub(crate) use frame::scale_box_auto;
use frame::*;
mod inputs;
pub(crate) use inputs::*;
mod kit;
pub use kit::*;
mod signs;
pub use signs::{MapSign, SignSet, map_signs, sign_sets};
mod legend;
pub(in crate::cmd) use legend::say_unfitted_legends_in;
use legend::*;
pub(crate) use legend::{
    legend_columns_param, legend_counts_param, legend_fit_param, legend_look_param, legend_names_param, legend_sizes_param,
    legend_subtitle_param,
};
mod picture;
pub(crate) use picture::gives_picture;
pub(in crate::cmd) use picture::say_pictures_not_drawn;
use picture::*;
mod page;
use page::*;
pub mod look;
pub mod pop;
use look::*;
mod paths;
use paths::*;
mod profile;
use profile::*;
pub(crate) mod publication;
pub use publication::*;
mod pages;
pub use pages::{page_info, pages_of};
mod series;
pub use series::*;
mod text;
pub(crate) use text::*;
mod cells;
use cells::*;
mod trace;
use trace::*;
mod update;
use update::*;

/// Most compressed page data a PDF export holds (less in the browser).
const PDF_BUDGET: usize = if cfg!(target_arch = "wasm32") { 256 << 20 } else { 1 << 30 };

/// Layout files: JSON with this extension.
pub const LAYOUT_EXTENSION: &str = "rgislayout";
/// Largest layout file read (64 MiB, pictures included).
const MAX_LAYOUT: u64 = 64 << 20;

pub fn commands() -> Vec<C> {
    vec![
        C::new("layout.legendKit", "Legend Kit", "Publish › Map Surrounds", legend_kit).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "rows"?: [a look's name, or {"label"?: text, "look"?: name, "fill"?: color, "fills"?, "strokes"?: as layout.addPath's}, ...] (looks: plain, road, minorRoad, railway, track, boundary, river, arrow, rice, floodedRice, crops, orchard, plantation, trees, forest, openForest, grass, marsh, floodedForest, water, builtUp, sand, hatched, crossHatched, gradient, glow; default a whole topographic legend), "signs"?: "all" | [a set or a sign, ...] (drawn signs in place of rows; sets: boundaries, water, riverside, roads, places, relief, land; signs: state, province, district, commune, waters, canals, falls, rapids, tank, dam, footbridge, ford, embankment, stoneWall, ferry, flow, saltPan, port, bridge, floatingVillage, nationalRoad, nationalRoad2, provincialRoad, track, footpath, railway, railStation, airport, powerLine, city, houses, provinceHall, districtHall, communeHall, schoolPagoda, churchMosque, health, marketWell, height, contours, survey, cliff, rice, crops, plantation, orchard, shifting, palms, forest, shrubGrass, floodedGrass, floodedShrub, floodedForest, marshMangrove, sand), "headings"?: bool (signs: the sets' names; default true), "columns"?: 1..6 (default 1; signs: as many as fit the page), "x"?, "y"?: mm (default under the page's last row), "w"?: mm (a column's width, 30 to 300, default 70), "size"?: points (default 9; signs 7, or less for whole sets to fit the page, their drawings growing with it), "lang"?: "km"|"en"|"both" (the looks' own labels; "both", the default, for signs)} → a legend row each: its label, a dotted leader and its symbol, grouped"#,
        ),
        C::new("layout.group", "Group", "Publish › Element", group).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids]} → the elements as one group: picked, moved, copied and arranged together (a group they were in comes whole)"#),
        C::new("layout.ungroup", "Ungroup", "Publish › Element", ungroup).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids]} → the groups they are in taken apart"#),
        C::new("layout.combine", "Combine Shapes", "Publish › Element", combine).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids] (drawn shapes, rectangles, ellipses), "how": "union"|"subtract" (the upper ones cut out of the lowest)|"intersect"|"exclude" (all but where they overlap)} → one drawn path in the lowest one's look and place; curves become short straight pieces"#),
        C::new("layout.copyStyle", "Copy Style", "Publish › Element", copy_style).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "from": id (a drawn path), "elements": [ids] (drawn paths)} → its fill, pattern and strokes put on the others"#),
        C::new("layout.addCells", "Add Spreadsheet Cells", "Publish › Element", add_cells).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r##"{"layout"?, "rows": [[cell, ...], ...] (texts and numbers, the header first; 500 rows of 40 columns at most), "source"?: "sheet:Name" (a PivotTable's sheet) or "Sheet1!A1:D10" (where the app fills them again from), "frozen"?: bool (kept as they are when the source changes), "show"?: "table" (default)|"columns"|"bars"|"line"|"pie", "title"?, "header"?: bool (the first row is one; default true), "total"?: bool (the last row is totals: bold, and in no chart), "totalColumns"?: how many of the last columns are totals, "textSize"?: points (default 8), "decimals"?: 0..6|null (as they are), "accent"?: "#RRGGBB" (the header's and the first series' colour), "color"?: "#RRGGBB"|null (its text), "stripes"?: bool, "values"?: bool (written on a chart), "stacked"?: bool, "x"?, "y"?, "w"?, "h"?: mm} → a table fitted to its box, or a chart: the columns before the first of numbers name the bars, each column of numbers is a series"##),
        C::new("layout.setCells", "Set Spreadsheet Cells", "Publish › Element", set_cells).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r##"{"layout"?, "element": id (a table or chart of cells), "rows"?, "source"?: "sheet:Name" (a PivotTable's sheet) or "Sheet1!A1:D10" (where the app fills them again from), "frozen"?: bool (kept as they are when the source changes), "show"?: "table" (default)|"columns"|"bars"|"line"|"pie", "title"?, "header"?: bool (the first row is one; default true), "total"?: bool (the last row is totals: bold, and in no chart), "totalColumns"?: how many of the last columns are totals, "textSize"?: points (default 8), "decimals"?: 0..6|null (as they are), "accent"?: "#RRGGBB" (the header's and the first series' colour), "color"?: "#RRGGBB"|null (its text), "stripes"?: bool, "values"?: bool (written on a chart), "stacked"?: bool}"##),
        C::new("layout.tracePicture", "Trace Picture", "Publish › Element", trace_picture).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "element": id (a picture on the page), "mode"?: "shapes" (default: each colour's areas outlined)|"lines" (line work followed along its middle), "colors"?: 1..8 (shapes; default 2), "detail"?: 0..1 (how closely it is followed; default 0.5), "keep"?: true (false: the picture is deleted)} → drawings over the picture, grouped; its background colour is left out"#),
        C::new("layout.look", "Layer Look", "Publish › Element", look).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layout"?, "element"?: id, "elements"?: [ids] (one or the other), "opacity"?: 0..1, "blend"?: "normal"|"multiply"|"screen"|"overlay"|"darken"|"lighten"|"difference"|"softLight"|"hardLight"|"colorDodge"|"colorBurn"|"color"|"luminosity" (with what is under it), "shadow"?: true|{"color", "x", "y", "blur"} (points)|false, "glow"?: true|{"color", "blur"}|false, "outline"?: true|{"color", "width"} (points, round what it draws)|false, "adjust"?: "vivid"|"soft"|"faded"|"mono"|"sepia"|"warm"|"cool"|{"preset"?, "brightness"?, "contrast"?, "saturation"?, "warmth"?: -100..100, "hue"?: -180..180, "blur"?: 0..60 (points), "tint"?: #RRGGBBAA|null}|false, "mask"?: {"marks"?: [mark, ...] (in place of those it has), "add"?: [mark, ...], "undo"?: how many of the last marks to take back, "layer"?: a map layer's name | {"name", "frame"?: map frame id, "grow"?: 0..25 mm}|null (its shapes show), "invert"?: bool, "feather"?: 0..40 mm}|false, "popOut"?: as mask (map frames: where its map shows past the frame's edge, over its border; a layer lets its shapes out), "border"?: "atlas"|"checker"|"double"|"band"|"fine"|"triple"|"inlay"|"rounded"|"roundChecker"|"squares"|"dashed"|"dotted"|"roundDashed"|"plaque"|"deco"|"stars"|"octagon"|"octagonInlay"|"mount"|"stripes"|"ruler"|"crest"|"ornate"|"leaves"|"facets"|true|{"kind"?, "color"?, "paper"?: colour between the lines, "width"?: mm outside its box, "degrees"?: bool (written along a map frame's)}|false, "texture"?: "paper"|"folded"|"crumpled"|"canvas"|"worn"|true|{"kind"?, "strength"?: 0..100, "size"?: 5..300 mm}|false, "gradient"?: true|{"from"?, "to"?: #RRGGBBAA, "angle"?: degrees}|false, "innerShadow"?: true|{"color", "x", "y", "blur"}|false, "bevel"?: true|{"depth"?: points, "strength"?: 0..100, "angle"?: degrees the light comes from}|false, "light"?: "atmosphere" (the planet's edge and space past it)|"sparks"|"flare"|"vignette"|true|{"kind"?, "color"?, "strength"?: 0..100, "size"?: 0..100, "angle"?: degrees (the side the planet's edge is on)}|false (laid over its box, whatever it draws), "sink"?: 0..100|bool (stood in the ground of the map under it, hills in front of its foot: from the map's terrain or a layer of heights), "preset"?: "raised"|"lifted"|"neon"|"sticker"|"carved"|"gold"|"sunset"|"printed" (finished effects, in place of those it had), "bend"?: -100..100 (into an arc: down to up), "turn"?: degrees clockwise, "clip"?: bool (shows only where the item under it does: a picture inside letters), "from"?: id (starts from that element's look), "reset"?: bool} → each element's look; any kind of element takes one, as an image editor's layers do. A mark is {"points": [[x, y], ...] (mm on the page) | "shape": "rectangle"|"ellipse", "x", "y", "w", "h"; "width"?: mm (a brush stroke along the points; left out: the closed shape), "hide"?: bool (hides rather than shows)}; a mask whose first mark hides starts from the whole"##,
        ),
        C::new("layout.outOfFrame", "Out of the Frame", "Publish › Element", pop::out_of_frame).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r##"{"layout"?, "element"?: map frame id (default: the largest), "style"?: "atlas" (the default: folded paper, an atlas's border with degrees, a fine grid)|"parchment"|"chart"|"clean"|"night"|"bold"|"none" (takes away what a style put there), "layer"?: a polygon layer whose land runs out of the frame (default: the one that suits the frame; over Cambodia with none, its provinces are added, hidden), "buffer"?: 0..25 mm of sea kept round the land outside (default 4), "zoom"?: bool (default true: the land made large enough to run past the frame), "room"?: bool (default true: the frame drawn in where the page has too little room round it)} → the finished look on a map frame, each part of it changed with layout.look and layout.update"##),
        C::new("layout.cover", "Cover Design", "Publish › Element", pop::cover).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r##"{"layout"?, "style"?: "planet" (the default: the map from space, the title standing in its mountains)|"letters" (the map inside the title's letters)|"mist" (the title over a map fading into mist)|"none" (takes the cover's items away), "title"?: text (its lines as typed), "subtitle"?, "note"?: text (a corner's words), "color"?: the title's colour, "sink"?: 0..100 (how deep the title stands in the ground)} → the title and the items made: the map frame over the whole page (one is added showing the map view if there is none), and the title, words and lights as items to move and change"##),
        C::new("layout.eraseColor", "Magic Eraser", "Publish › Element", erase_color).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "element": id (a picture on the page), "x"?, "y"?: mm on the page (the colour there; left out: the colours at the picture's corners, its background), "tolerance"?: 0..100 (how near a colour counts as the same; default 12), "everywhere"?: bool (not only what joins on to it)} → that colour made clear in the picture"#),
        C::new("layout.addItems", "Place Items", "Publish › Element", add_items).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "items": [elements as a layout file saves them] (drawn paths, lines, shapes and texts, at most 200), "x"?, "y"?: mm (their top-left corner; default the page's middle)} → the items placed, as a group"#),
        C::new("layout.addPath", "Draw Path", "Publish › Map Surrounds", add_path).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "nodes"?: [[x, y] or {"x", "y", "in"?: [x, y], "out"?: [x, y]}, ...] (mm on the page; in and out are the curve's handles either side of the node, none a corner), "shape"?: "rectangle"|"polygon"|"star" (in place of nodes: a rectangle, a regular polygon or a star filling x, y, w, h), "sides"?: 3..64, "inner"?: 0.05..1 (a star's inner points, of its outer), "closed"?: bool, "fill"?: color|null, "fills"?: [fill, ...] (over fill, bottom first, as layer.fillLayers takes them: hatch, dots of a shape or character, gradient, shapeburst, tiling; images aside), "strokes"?: [{"color"?, "width"?: points, "dash"?: [points, ...], "cap"?: "round"|"flat"|"square", "join"?: "round"|"miter"|"bevel", "head"?: "none"|"end"|"start"|"both", "ticks"?: [spacing, length] mm (cross-ticks, as a railway's), "brush"?: "nib"|"taper"|"grow"|"dry"|null (a calligraphy nib, ink thin at its ends, a river growing, a dry brush)}, ...] (drawn first under last, at most 8), "color"?, "width"?, "dash"?, "cap"?, "join"?, "head"?, "ticks"?, "brush"? (the one stroke, in place of strokes), "opacity"?: 0..1, "blend"?: "normal"|"multiply"|"screen"|"overlay"|"darken"|"lighten"|"difference"|"softLight"|"hardLight"|"colorDodge"|"colorBurn"|"color"|"luminosity", "shadow"?: true|null|{"color"?, "x"?, "y"?, "blur"?: points}, "glow"?: true|null|{"color"?, "blur"?: points}, "x"?, "y"?, "w"?, "h"?: mm (a shape's box), "name"?} → the element; it stretches with its box"#,
        ),
        C::new("layout.setPath", "Change Path", "Publish › Map Surrounds", set_path).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "element": id (a drawn path), "nodes"?: as layout.addPath's (its box follows them), "closed"?: bool, "fill"?: color|null, "fills"?: as layout.addPath's, "strokes"?: as layout.addPath's, "color"?, "width"?, "dash"?, "cap"?, "join"?, "head"?, "ticks"?, "brush"? (its first stroke's), "opacity"?, "blend"?, "shadow"?, "glow"?: as layout.addPath's} → the element"#,
        ),
        C::new("layout.new", "New Layout", "Home › Project", new_layout).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"name"?: string, "page"?: "letter"|"legal"|"tabloid"|"a5"|"a4"|"a3"|"a2"|"a1"|"a0", "orientation"?: "landscape"|"portrait", "width"?: mm, "height"?: mm (both given without a page: the page as given, upright or across; else landscape unless orientation says), "template"?: "map" (frame, title, legend, north arrow, scale bar; the default)|"blank"}"#,
        ),
        C::new("layout.publication", "New Publication Layout", "Publish › Layout", publication).inputs(publication_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            concat!(
                r#"{"profile"?: "a4" (the default) | "letter"|"legal"|"tabloid"|"a5"|"a3"|"a2"|"a1"|"a0" (a sheet turned to portrait or landscape, whichever the area's map comes out larger on: its extent east to west against north to south, on the map's projection) | a size with its orientation: "a4-portrait"|"a4-landscape"|"letter-portrait"|"tabloid-landscape"|… for each of those sizes (a sheet: frame, title, subtitle, the map, a boxed footer, all scaled to the sheet)|"figure-1col" (90 mm)|"figure-1.5col" (140 mm)|"figure-2col" (190 mm)|"thesis-full" (160 × 225 mm)|"thesis-half" (160 × 110 mm) (a figure: the map edge to edge, its title and sources left to the caption), "#,
                r#""extent"?: [west, south, east, north] in degrees that must fit (default: the map view), or in the map's coordinates with "crs", "#,
                r#""crs"?: the map's own coordinate system ("EPSG:32633" on a map in it, "EPSG:3857" on a Web Mercator map): "extent" is then a rectangle in it, framed as it is rather than as the box in degrees around it; refused for any other system, on the globe and on another body's map, "#,
                r#""name"?: string, "#,
                r#""title"?: text, "#,
                r#""subtitle"?: text, "#,
                r#""sources"?: text | [texts] (any of the texts may hold a layer's figure as the layout's texts do: {count:Layer}, {sum:Layer:field}, {mean:…}, {min:…}, {max:…}, filled in when the page is drawn), "#,
                r#""reference"?: text | [texts] (default: the projection, datum and graticule; the projection and datum alone with "grid": "none"), "#,
                r#""note"?: text, "#,
                r#""author"?: text (default: "Made with KHGIS, {date}"; "" or [] for none), "#,
                r#""headings"?: [the sources' heading, the reference's heading, an editorial column's heading], "#,
                r#""locator"?: "globe" (a globe with the area outlined; the default on sheets, but for a map on the globe with no extent, the globe seen whole, which by default has no locator (one asked for by name is drawn) and no scale bar, the globe filling its frame) | "inset" (the surrounding region, the area outlined) | ["inset", "globe"] (both side by side, the globe outlining the inset) | "none" (the default on figures), "#,
                r#""decimal"?: "." (the default) | "," (graticule, scale bar and colorbar numbers and {scale} with a decimal comma: 0,05 and 1:6.300.000), "#,
                r#""colorbar"?: "auto" (the default: the top visible raster with a colour scale, not drawn by classes, gets one, under the legend in its box; a raster drawn by classes has them in the legend's rows instead) | "none" (no colorbar, and the legend's box has no room for one), "#,
                r#""veil"?: true (the default: when no shape of the legend fits, a map that runs on past the extent, with a long legend, has what is outside the extent veiled and its surrounds grouped there, at up to half the scale on a sheet) | false (never veiled, and drawn at its scale; the map may still move aside), "#,
                r#""contextInLegend"?: false (the default: layers the placement takes as context around the data, polygons only outlined or, beside a layer drawn by classes or a raster, in one colour and running on past the frame, are left out of the legend, which a warning names) | true (the legend lists them), "#,
                r#""northArrow"?: "auto" (the default: none when the extent spans 20° or more on its longer side, where the graticule gives north, which a warning says) | "always" | "none" | {"show"?: "auto" | "always", "style"?, "fill"?, "outline"? as layout.update takes a north arrow's}, "#,
                r#""grid"?: "none" (no grid on the map frame, and no label strips inside it) | {a frame grid's options as layout.addElement takes them: type, crs, step, short, mgrs, color, width, labels, labelSize, style, tickLength, format, hemisphere, edges, labelOrientation; a graticule takes no crs, short or mgrs, a measured grid no format or hemisphere} over the default graticule (its step by the extent, labelled left and bottom, on a sheet all round); the label strips follow its labels, edges and labelSize (in points as given, not scaled with the sheet), and without a graticule the default reference names none and {grid} in a text reads "—", "#,
                r#""scaleBar"?: "none" | {a scale bar's options as layout.update takes them: style, units, divisions, color, fill, textSize, decimals, subdivisions, divisionsBeforeZero, labelPosition, unitLabel, unitLabelPosition, fit; textSize in points as given, not scaled with the sheet} (none on a globe shown whole, whatever is asked), "#,
                r#""legend"?: "none" (no legend; a colorbar keeps its box, and the answer's "legendColumns" is null) | {"title"?: text, "columns"?: 1 to 6 (that many; the placement picks 1 to 3 otherwise), "exclude"?: [layer names] (left out besides the context ones)}, "#,
                r#""legendBox"?: "auto" (the default: over the map, the legend has no box where the map shows nothing under it but its light plain paper or water, with no layer, context, basemap shape or graticule line there and no veil; the answer's "legendBox" says whether it has one) | "always", "#,
                r#""style"?: "classic" (the default: the title over the map, the footer under it) | "banner" (the title and subtitle in a band of the accent colour across the top) | "panel" (the map at the left, a panel at the right with the title, locator, legend, sources and reference) | "editorial" (the title large in serif, a column at the right with the note, the locator and the legend) | "modular" (cards on a light page: the map, the locator and the legend each in one, the sources and reference in tinted ones) | "poster" (the page in the accent colour, the title in light text, the map in a light card, the footer in darker blocks) | "edge" (the map from one side of the page to the other with no border, a kicker and the title over it, the footer with no boxes under a thin rule) (a sheet's arrangement; figures leave it to the caption), "#,
                r##""paper"?: "#RRGGBB" (an edge sheet's page colour, as layout.page's "color"; white by default; on a dark one its texts are light), "##,
                r#""kicker"?: text (an edge sheet's short line in spaced capitals over the title, in the accent colour), "#,
                r#""figures"?: up to three {"value": text, "label"?: text} (a sheet's headline figures: an edge sheet's in columns under the map, a panel sheet's stacked in its panel; a value may hold layer statistics such as {count:Layer}), "#,
                r#""accent"?: a colour as #RRGGBB (the style's colour: its band, panel tint, headings and rules, a poster's page), "#,
                r#""arrangement"?: "best" (the default: the favourite, each arrangement by name and each saved with layout.arrangement laid out, the one moving the least area off its corners kept, then the one leaving the least over the data, the favourite on a tie) | "favourite" (layout.arrangement's) | an arrangement by name (built in or saved) or corner by corner, as layout.arrangement takes (the corners the locator, north arrow, legend and scale bar are at home in; one covering what the map draws there still moves), "#,
                r#""coverage"?: "*.png" (writes the coverage grid the placement searched, as it settled on it, three pixels a cell: what the map draws dark, the free cells white, both tinted blue in the strips the graticule's labels keep, the surrounds placed over the map outlined in red; the answer gives its path)} → a new layout of the active map at a round scale, its texts wrapped to their boxes; {projection}, {datum} and {grid} in the texts are filled from the map"#,
            ),
        ),
        C::new("layout.arrangement", "Favourite Arrangement", "Publish › Layout", arrangement).roles(&[]).effects(crate::policy::Effects::NONE).view().params(
            concat!(
                r#"{"favourite"?: "classic" (the locator top left, the north arrow top right, the legend bottom left, the scale bar bottom right) | "mirrored" | "legendRight" | "legendTop" | {"locator", "northArrow", "legend", "scaleBar": "top-left"|"top-right"|"bottom-left"|"bottom-right", each a corner of its own} | a saved arrangement's name, "#,
                r#""save"?: a name (1 to 40 characters, not a built-in one nor "best", "favourite", "custom" or "veil"; one saved under it already, case aside, is replaced) to save "arrangement" under (at most 20 saved), "#,
                r#""arrangement"?: what "save" saves: an arrangement by name, or a corner for each surround as "favourite" takes them (refused without "save"), "#,
                r#""remove"?: a saved arrangement's name (a favourite named after it keeps its corners, unless "favourite" gives another)} → the favourite arrangement of publication layouts and those saved by name (kept with the app's preferences), the favourite's corners, the arrangements by name and the saved ones' corners; a removal, then a save, then the favourite; with none of them given, they are only shown"#,
            ),
        ),
        C::new("layout.activate", "Open Layout", "Browser", |s, p| {
            let i = index(s, &by_name(p))?;
            s.active_layout = Some(i);
            Ok(json!({"layout": i}))
        }).inputs(named_object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .view()
        .params(r#"{"name": string | "layout": name|index}"#),
        C::new("layout.close", "Show Map", "Browser", |s, _| {
            s.active_layout = None;
            Ok(Value::Null)
        }).inputs(close_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .view(),
        C::new("layout.remove", "Delete Layout", "Browser", |s, p| {
            let i = index(s, &by_name(p))?;
            // Its other pages go with it.
            let all = pages_of(s, i);
            pages::take_out(s, &all);
            Ok(Value::Null)
        }).inputs(named_object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"name"?: string, "layout"?: name|index (instead of name; default: the open layout)} (one of several pages: all of them; layout.removePage removes one)"#),
        // The order of the layout tabs and the Browser's layouts (#2802); the open one stays open.
        C::new("layout.move", "Move Layout", "Browser", |s, p| {
            let from = index(s, &by_name(p))?;
            let all = pages_of(s, from);
            if all.len() > 1 {
                // Its pages together, in their order, by the layout now there.
                let to = usize::try_from(super::uint(p, "to").ok_or("to is required (an index)")?).unwrap_or(usize::MAX).min(s.project.layouts.len() - 1);
                if all.contains(&to) {
                    s.request_only = true;
                    return Ok(Value::Null);
                }
                let after = to > all[0];
                let (open, there) = (s.active_layout.map(|i| s.project.layouts[i].instance_id()), s.project.layouts[to].instance_id());
                let (mut taken, mut rest) = (Vec::new(), Vec::new());
                for (i, l) in std::mem::take(&mut s.project.layouts).into_iter().enumerate() {
                    if all.contains(&i) { taken.push(l) } else { rest.push(l) }
                }
                let at = rest.iter().position(|l| l.instance_id() == there).map_or(rest.len(), |i| i + usize::from(after));
                rest.splice(at..at, taken);
                s.project.layouts = rest;
                s.active_layout = s.project.layouts.iter().position(|l| Some(l.instance_id()) == open);
                return Ok(Value::Null);
            }
            let to = super::move_item(s, |s| &mut s.project.layouts, from, p)?;
            s.active_layout = s.active_layout.map(|a| super::after_move(a, from, to));
            Ok(Value::Null)
        }).inputs(named_object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"name"?: string, "layout"?: name|index (instead of name; default: the open layout), "to": index (0: first; past the end: last)}"#),
        C::new("layout.rename", "Rename Layout", "Browser", |s, p| {
            let name = ps(p, "newName").map(str::trim).filter(|n| !n.is_empty()).ok_or("newName is required")?;
            let i = index(s, &by_name(p))?;
            let name = super::within("newName", "a layout's name", name, super::MAX_NAME)?;
            let all = pages_of(s, i);
            if all.len() > 1 {
                // The layout's name, its pages' after it.
                pages::settle(s, &all, &name);
                let unique = s.project.layouts.get(i).map(|l| l.title().to_string()).unwrap_or_default();
                super::say_name_cut(s, "Rename Layout", "the name given", &name, &unique);
                return Ok(json!({"name": unique}));
            }
            // Unique among the other layouts, so names keep finding one layout.
            let unique = numbered(&name, |n| s.project.layouts.iter().enumerate().any(|(j, l)| j != i && l.name.eq_ignore_ascii_case(n)));
            let old = s.project.layouts.get_mut(i).map(|l| std::mem::replace(&mut l.name, unique.clone())).unwrap_or_default();
            // The presentations' pages that show it still do.
            use rustgis_map::presentation::{PageKind, Show};
            for page in s.project.presentations.iter_mut().flat_map(|x| &mut x.pages) {
                if let Some(Show::Layout { layout }) = &mut page.show
                    && layout.eq_ignore_ascii_case(&old)
                {
                    layout.clone_from(&unique);
                    if let PageKind::Blank { text, .. } = &mut page.kind
                        && text.eq_ignore_ascii_case(&old)
                    {
                        text.clone_from(&unique);
                    }
                }
            }
            for page in s.project.books.iter_mut().flat_map(|x| &mut x.pages).filter(|x| x.layout.eq_ignore_ascii_case(&old)) {
                page.layout.clone_from(&unique);
            }
            super::say_name_cut(s, "Rename Layout", "the name given", &name, &unique);
            Ok(json!({"name": unique}))
        }).inputs(named_object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"name"?: string, "layout"?: name|index (instead of name; default: the open layout), "newName": string}"#),
        // A copy of a layout with all its elements (#288), right after it and open. Element ids
        // are per layout, so legends and scale bars stay on their frames, which show the same maps.
        C::new("layout.duplicate", "Duplicate Layout", "Browser", |s, p| {
            let i = index(s, &by_name(p))?;
            // A name given past the limit is refused, as layout.rename refuses it, not cut (#2639).
            let given = ps(p, "newName").map(str::trim).filter(|n| !n.is_empty());
            let given = given.map(|n| super::within("newName", "a layout's name", n, super::MAX_NAME)).transpose()?;
            let all = pages_of(s, i);
            if all.len() > 1 {
                // All its pages, after the last.
                if s.project.layouts.len() + all.len() > crate::project::MAX_LAYOUTS {
                    return Err(format!("a project holds at most {} layouts and pages; remove one first", crate::project::MAX_LAYOUTS));
                }
                let of = s.project.layouts.get(i).map(|l| l.title().to_string()).unwrap_or_default();
                let (name, _) = super::copy_name("Duplicate Layout", given.as_deref(), &of, |n| {
                    s.project.layouts.iter().any(|x| x.name.eq_ignore_ascii_case(n))
                });
                let at = all[all.len() - 1] + 1;
                for (k, from) in all.iter().enumerate() {
                    let mut l = s.project.layouts[*from].clone();
                    l.renew_instance_id();
                    // (No name of the pages copied, for what shows those to keep showing them.)
                    (l.name, l.pages_of) = (format!("{name} \u{1} {k}"), Some(name.clone()));
                    s.project.layouts.insert(at + k, l);
                }
                pages::settle(s, &(at..at + all.len()).collect::<Vec<_>>(), &name);
                s.active_layout = Some(at);
                return Ok(json!({"name": s.project.layouts[at].name, "layout": at}));
            }
            let mut l = s.project.layouts.get(i).ok_or("open a layout first")?.clone();
            let (name, cut) = super::copy_name("Duplicate Layout", given.as_deref(), &l.name, |n| {
                s.project.layouts.iter().any(|x| x.name.eq_ignore_ascii_case(n))
            });
            l.name = name.clone();
            l.renew_instance_id();
            if s.project.layouts.len() >= crate::project::MAX_LAYOUTS {
                return Err(format!("a project holds at most {} layouts; remove one first", crate::project::MAX_LAYOUTS));
            }
            s.project.layouts.insert(i + 1, l);
            s.active_layout = Some(i + 1);
            if let Some(cut) = cut {
                s.notify(cut, false);
            }
            Ok(json!({"name": name, "layout": i + 1}))
        }).inputs(named_object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"name"?: string, "layout"?: name|index (instead of name; default: the open layout), "newName"?: string (default: "<layout> copy")}"#),
        C::new("layout.page", "Page Size", "Publish › Page Setup", page).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layout"?, "page"?: page id, "orientation"?: "landscape"|"portrait", "width"?: mm, "height"?: mm, "scaleItems"?: bool (everything on it grows or shrinks with the paper, each map frame showing the same ground), "fitItems"?: bool (then everything on it is made as large as the page holds), "decimal"?: "."|"," (the decimal mark of the numbers its surrounds print), "color"?: "#RRGGBB" (the page's colour, painted under every element in the view and every export; opaque only; null or #FFFFFF: white, the default; left out: as it was)}"##,
        ),
        C::new("layout.addPage", "Add Page", "Publish › Pages", pages::add_page).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?: any of its pages (default: the open one), "with"?: "nothing" (default)|"map" (a frame of the map in view, filling the page)|"copy" (all this page holds), "count"?: 1..100 (default 1), "at"?: page number it takes (default: after this page), "page"?: page id, "orientation"?: "landscape"|"portrait", "width"?, "height"?: mm (default: this page's size)} → the page, open, with its number and how many there are. Each page is a layout of its own, taken by every layout command by its name ("<layout>, page 2") or index, in one tab; {page} and {pages} in a text count them"#,
        ),
        C::new("layout.goToPage", "Go to Page", "Publish › Pages", pages::go_to_page).roles(&[]).effects(crate::policy::Effects::NONE).view()
            .params(r#"{"layout"?, "page": number, from 1}"#),
        C::new("layout.movePage", "Move Page", "Publish › Pages", pages::move_page).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: the page (default: the open one), "to": page number, from 1}"#),
        C::new("layout.removePage", "Delete Page", "Publish › Pages", pages::remove_page).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: the page (default: the open one)} (the last page left can't be removed)"#),
        C::new("layout.splitPage", "Page to Its Own Layout", "Publish › Pages", pages::split_page).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?: the page (default: the open one)}"#),
        C::new("layout.joinPages", "Add Layouts as Pages", "Publish › Pages", pages::join_pages).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "add": a layout's name | [names] (each with all its pages, put after the last page)}"#),
        C::new("layout.repeatElement", "Repeat on Pages", "Publish › Pages", pages::repeat_element).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?: the page they are on (default: the open one), "element"?: id, "elements"?: [ids] (one or the other), "pages"?: [page numbers] (default: every other page)} → a title, logo or legend at the same place on the other pages, in place of any of the same name and kind there (so repeating it again updates them); what belongs to a map frame goes to the frame of the same name there, or the first"#,
        ),
        C::new("layout.pageNumbers", "Page Numbers", "Publish › Pages", pages::page_numbers).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "on"?: bool (default true; false: taken off), "text"?: default "{page} / {pages}", "place"?: "bottom" (default)|"bottom-left"|"bottom-right"|"top"|"top-left"|"top-right", "size"?: 4..72 points (default 9), "from"?: page number (default 1; 2: none on the cover)} → a text on every page, changed on each as any other"#,
        ),
        C::new("layout.addFrame", "Map Frame", "Publish › Map Frames", add_frame).inputs(add_frame_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "shape"?: "rectangle"|"circle"|"ellipse"|"polygon"|"lasso", "points"?: [[u, v], …] (polygon/lasso, 0..1 across the frame), "map"?: name, "x"?, "y"?, "w"?, "h"?: mm}"#,
        ),
        C::new("layout.addElement", "Add Element", "Publish › Map Surrounds", add_element).inputs(element_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files)).params(
            concat!(
                r##"{"layout"?, "##,
                r##""kind": "northArrow"|"scaleBar"|"legend"|"colorbar"|"text"|"dynamicText"|"picture"|"table"|"chart"|"rectangle" (a neatline framing the page unless any of x, y, w, h is given)|"ellipse"|"circle"|"line"|"arrow"|"extentIndicator"|"grid"|"section" (a section line over a map frame, named at both ends, A and A', up to 26 a frame; as a grid or an extentIndicator, it adds no element: the reply's "element" is its frame, the one layout.update changes it on with "section", and "section" its name)|"profile" (a raster's profile along a section line of the frame, beside the frame on the side the line runs along, lined up with it: each sample is read at its point of the page line, through the frame's projection, so the curve is straight across from the place it comes from; its box is the frame's side, which it follows when the frame is moved or resized; a tilted frame, one on the globe, or a raster read in place draws none, which a notice and exports say), "##,
                r##""frame"?: element id (default: the first map frame), "##,
                r##""of"?: frame id (extentIndicator, which also takes "color" and "width" in points, default red and 2), "##,
                r##""text"? (a text's words; {count:Layer}, {sum:Layer:field}, {mean:Layer:field}, {min:Layer:field} and {max:Layer:field} show the layer's figure, as {scale} shows the scale: of the first map frame's map, over the features the layer's definition query keeps, with the layout's decimal mark; one with no figure shows as written and says why), "##,
                r##""size"?, "##,
                r##""color"?: "#RRGGBB"|"#RRGGBBAA" (text, dynamicText, line, arrow, rectangle, ellipse, circle: its outline; extentIndicator; grid; section, default #A8431F; scaleBar; legend, colorbar, table, chart, profile: the ink of its text and lines, default #222222, a chart's bars and a colorbar's colours keeping theirs, and a table drawn without its white cells; refused for other kinds), "##,
                r##""bold"?: bool (text), "##,
                r##""italic"?: bool, "##,
                r##""align"?: "left"|"center"|"right", "##,
                r##""letterSpacing"?: points, -5 to 50 (text, dynamicText), "##,
                r##""rotation"?: degrees clockwise about the box's centre, 90 reading top to bottom and -90 bottom to top, kept within -180 to 180 (text, dynamicText; refused for other kinds), "##,
                r##""wrap"?: bool (text, dynamicText: broken into lines at spaces to fit the box's width when drawn, after its dynamic text is filled in, a word wider than the box broken across lines; default false, lines breaking only at the text's own line breaks; refused for other kinds), "##,
                r##""valign"?: "top"|"middle"|"bottom" (text, dynamicText: where its block of lines sits down its box; default top; a block taller than its box is drawn from the top, its last lines left out, which a warning says; refused for other kinds), "##,
                r##""lineSpacing"?: 0.5 to 3 (text, dynamicText: the distance between its lines, a multiple of the usual; default 1; refused outside that range, and for other kinds), "##,
                r##""case"?: "none"|"upper"|"lower" (text, dynamicText: drawn in upper or lower case once its dynamic text is filled in, its text kept as typed; default none; refused for other kinds), "##,
                r##""font"?: "sans"|"serif"|an installed font family's name, as labels.fonts lists them (text, dynamicText; a family not installed here is drawn in its fallback, and a serif where none is installed in the sans, with a warning; refused for other kinds), "##,
                r##""fallback"?: "sans"|"serif" (a named font's, where it isn't installed; default its own class, else sans), "##,
                r##""title"?: legend title (default "Legend"); chart: its own title ("" for none; default: its field, or the statistic of its field by the group); profile: written over its curve ("" for none; default its layer's name), "##,
                r##""subtitle"?: text (legend: one line under its title, at the rows' text size, up to 200 characters; "" for none, the default; refused for other kinds), "##,
                r##""allClasses"?: bool (legend: every class, not only those the frame draws), "##,
                r##""hideOther"?: bool (legend: leave out <all other values>), "##,
                r##""showNoData"?: bool (legend: include Graduated Colors’ missing-value symbol; default false), "##,
                r##""exclude"?: [layer names] (legend: layers it leaves out though the map draws them), "##,
                r##""layerOrder"?: [layer names] (legend: these layers first, in this order, the others after them as the map draws them; the map is not changed), "##,
                r##""columns"?: 1..6 (legend: the columns its rows are laid in; default 1; with a fit that adds columns, the fewest it starts from), "##,
                r##""textSize"?: points, 4 to 100 (legend: its layers' names and classes' labels, its title, rows, swatches and gaps following in proportion and a point symbol keeping the size the map draws it at; default 9; scaleBar: its labels, the room over the bar and between them following, the bar keeping its size; default 8; table: its text, its rows and columns following; default 8; refused outside that range, and for other kinds unless null, as showNoData is), "##,
                r##""classLabels"?: {"<layer>": {"<class label>": "<text>"}} (legend: its own text for a class, by the label the layer shows for it, up to 200 characters; the layer keeps its label; a layer or class it can't find is refused), "##,
                r##""sizes"?: "rows" (default) | "nested" (legend: a point layer's rows of marker sizes drawn as one block, the markers one inside another on a common base, each led to its value; refused for other kinds), "##,
                r##""look"?: "standard" (default: each symbol, then its label) | "topographic" (legend: as a topographic or military map sheet's legend, each layer's name a heading, each label on the left led by a dotted line to its symbol at the right, a line's symbol long enough to show its pattern; refused for other kinds), "##,
                r##""showCounts"?: bool (legend: each class row, and a one-symbol layer's row, ends in the number of features the layer's filters keep; default false; none for rasters, web layers, size and diagram rows, layers read in place other than from a local Shapefile, GeoPackage, FlatGeobuf or GeoParquet (each of those is read whole to count), or Unique Values by an expression over too many features and classes; refused for other kinds), "##,
                r##""showLayerNames"?: bool (legend: the name over each layer's classes and over a web layer's legend picture; default true; a layer drawn in one symbol keeps its name; refused for other kinds), "##,
                r##""orientation"?: "horizontal"|"vertical" (colorbar; chart: bars running across, the default, or columns standing up, each label centred under its column), "##,
                r##""ticks"?: 2..21 (colorbar: labelled values, ends included), "##,
                r##""tickSide"?: "below"|"above"|"right"|"left" (colorbar), "##,
                r##""reverse"?: bool (colorbar: high values first), "##,
                r##""fill"?: "#RRGGBBAA" (rectangle, ellipse, circle, northArrow; scaleBar: the alternating bar's light divisions, default white; profile: under its curve, default #D8C8A8, null for none; refused for other kinds), "##,
                r##""width"?: outline width in points (rectangle, ellipse, circle; 0 for none) or line width in points (line, grid; section, 0.1 to 20, default 1.5), "##,
                r##""radius"?: mm, 0 to 50 (rectangle: rounded corners), "##,
                r##""dash"?: [points, …] (line, arrow, section, and a rectangle's, ellipse's or circle's outline: dash, gap, … in turn, as layer.lineStrokes takes it, at most 8, each 0 to 500; an arrow's heads stay solid; [] or null for solid; refused, null too, for other kinds), "##,
                r##""dir"?: "horizontal"|"vertical"|"falling"|"rising" (line), "##,
                r##""head"?: "none"|"end"|"start"|"both" (line; default "end" for an arrow), "##,
                r##""angle"?: degrees anticlockwise from pointing right, centred on the page unless x or y is given (line, arrow; it sets the box and the direction, so w, h and dir are not used with it), "##,
                r##""length"?: mm (line, arrow), "##,
                r##""image"?: base64, "##,
                r##""path"?: picture file (picture: read, and remembered as its file, so a picture whose image goes missing names it and layout.update can read it again; an address is refused, and image and path together; refused in the browser, which has no file paths: give its image; refused for other kinds), "##,
                r##""layer"?: (table, chart; colorbar: a raster layer, default the top visible raster with a colour scale, not drawn by classes, which a legend lists; profile: a raster layer held whole, not read in place, default the top one shown), "##,
                r##""field"?: (chart: a numeric field, default the layer's first; any field when it groups and counts, default then the field it groups by), "##,
                r##""label"?: a field (chart: each bar's label when not grouped), "##,
                r##""group"?: a field (chart: a bar per value of this field, its statistic of field over that value's features; blank values make one "(blank)" bar; default none, a bar per feature), "##,
                r##""statistic"?: "sum" (the default)|"count" (features, numbers or not)|"mean"|"min"|"max" (chart, grouped), "##,
                r##""order"?: "descending" (the default: largest first)|"ascending"|"category" (by label, A to Z)|"layer" (as the features come) (chart), "##,
                r##""bars"?: 1..100 (chart: the most bars drawn, default 20), "##,
                r##""other"?: bool (chart: the bars past "bars" gathered in a last Other bar, its statistic over their features, their sum when not grouped, last whatever the order; default false: left out, which a warning says, as it says features with no number left out), "##,
                r##""stack"?: a field (chart, grouped by another field, summing or counting: each bar split by this field's values, a stretch per value in the key over the bars, the values its bars show by their total, largest first (A to Z when ordered by category), past 8 values 7 and a grey Other, which a warning counts; in the palette diagrams take, or with classes in the colour each value's features share on the map, a value with several keeping its palette colour, which a warning counts; values written are the bar's total; default none), "##,
                r##""values"?: bool (chart: each bar's value written past its end, its thousands apart with commas; default false), "##,
                r##""decimals"?: "auto" (the default: a chart's values up to 2, the zeros they end in dropped; a scale bar's labels each the decimals it needs, as before)|0..6 (chart: its values' decimals)|0..3 (scaleBar: its labels' decimals, fixed, with the thousands set apart), "##,
                r##""barColor"?: "#RRGGBB"|"#RRGGBBAA" (chart: its bars' colour, default #3B82C4), "##,
                r##""classes"?: bool (chart: each bar in the colour its features have on the map, by the layer's symbology classes: a bar per feature its feature's, a grouped bar the colour its features share; a bar whose features have several, which a warning counts, and an Other bar keep barColor; default false), "##,
                r##""labelAlign"?: "left" (the default)|"right" (chart: bars running across have their labels at the left of their column, or at its right against the bars), "##,
                r##""mirror"?: bool (chart: drawn as its mirror image, its text reading as ever: bars running across from the right, their labels at the right, or columns hanging from the top, their labels over them; beside a chart drawn the usual way the two face each other; default false), "##,
                r##""max"?: a number above 0|"auto" (chart: the value at the far end of its bars' room, so charts given the same one share a scale; a bar past it runs to that end, which a warning counts; default "auto", its bars' own; profile: any number, the value at its top, above "min"; default the samples' most, rounded up), "##,
                r##""hideLabels"?: bool (chart: its labels left out, their room given to the bars; default false), "##,
                r##""barOutline"?: {"color"?: "#RRGGBB"|"#RRGGBBAA" (default #222222), "width"?: points, 0 to 5 (default 0.5; 0 for none)} (chart: a line round each bar, or each stretch of a stacked one; default none) (label, group, statistic, order, bars, other, stack, values, decimals, barColor, classes, labelAlign, mirror, max, hideLabels and barOutline refused for other kinds unless null, as showNoData is, a scaleBar's decimals aside), "##,
                r##""rows"?, "##,
                r##""fields"?: [field names] (table: its columns, in this order; default [], every field in the layer's order), "##,
                r##""header"?: bool (table: the row of field names; default true), "##,
                r##""step"?: degrees, or a measured grid's units (metres) (0 picks one), "##,
                r##""type"?: "graticule" (latitudes and longitudes, default) | "measured" (eastings and northings in a projected system), "##,
                r##""crs"?: a measured grid's coordinate system: EPSG:25832, WKT or a PROJ string ("" or none: the map's when projected, else the UTM zone at the frame's centre), "##,
                r##""short"?: bool (a measured grid's labels as their kilometres' last two digits, 43 for 543000), "##,
                r##""mgrs"?: bool (a measured grid labelled as MGRS: each 100 km square named with its grid zone designation, 32T MT, and the lines by their kilometres' last two digits; its crs a WGS 84 UTM zone by EPSG code, EPSG:32601–32660 or 32701–32760, or none: the map's when it is one, else the zone at the frame's centre), "##,
                r##""labels"?: bool (grid) | {"<layer>": "<label>"} (legend: what it shows instead of a layer's name, as in layout.update; a layer the map hasn't is refused), "##,
                r##""style"?: "lines"|"ticks"|"linesAndTicks" (grid) or "blue-rose"|"classic"|"blue"|"needle"|"gold-ring"|"fleur"|"gold-star"|"mountain"|"blue-chevrons"|"red"|"arcs"|"facets"|"leaf"|"world"|"ring"|"outline"|"red-blue-rose"|"compass"|"gold"|"red-ring"|"silver"|"brush"|"letter"|"leaves"|"gold-rose"|"globe"|"broken-ring"|"navy-star"|"arch"|"grey-chevrons"|"red-white"|"color-ring" (northArrow: a picture in its own colours, whatever its fill and outline) or "alternating"|"stepped"|"line"|"checkered"|"capsule"|"slider"|"spectrum"|"block"|"leaf"|"ridge"|"beads"|"diamonds"|"arrows"|"hanging"|"crossed"|"dual" (scaleBar; dual: miles or feet along the other side of a metric bar, kilometres or metres along any other), "##,
                r##""tickLength"?: mm, "##,
                r##""format"?: "decimal"|"dms", "##,
                r##""hemisphere"?: bool (N/S/E/W rather than a sign), "##,
                r##""edges"?: ["top","bottom","left","right"] (labelled edges), "##,
                r##""labelOrientation"?: "horizontal"|"vertical", "##,
                r##""labelSize"?: points, 4 to 100 (its labels, their room from the frame's edge and MGRS squares' names following; default 8; null gives it back; refused outside that range, and for other kinds unless null), "##,
                r##""off"?: bool (grid; options not given keep the grid's), "##,
                r##""name"?: a section's name, up to 20 characters, its frame's only one of that name (section, default the first free letter; a grid and an extent indicator refuse it, other kinds say they ignore it), "##,
                r##""direction"?: "horizontal" (the default)|"vertical" (section: across the whole frame, straight on the page, named at its left and right ends or its top and bottom ones; refused for other kinds), "##,
                r##""at"?: [longitude, latitude] (section: the place the line runs through and keeps to when the frame is moved, turned or rescaled, default the frame's centre; a line whose place is outside the frame isn't drawn, which a notice and exports say; refused for other kinds), "##,
                r##""section"?: a section line's name (profile: the line it follows, default the frame's first; refused for other kinds), "##,
                r##""band"?: 1-based (profile: the band read, default 1, its value whatever the raster holds), "##,
                r##""side"?: "bottom"|"top" (profile of a horizontal section line, default bottom)|"left"|"right" (of a vertical one, default right), "##,
                r##""gap"?: mm, 0 to 100 (profile: between the frame and it, default 3), "##,
                r##""thickness"?: mm, 10 to 300 (profile: across it, default 30), "##,
                r##""unit"?: text, one line, up to 100 characters (profile: after its value axis' numbers, such as "m"; default none), "##,
                r##""lineColor"?: "#RRGGBB"|"#RRGGBBAA" (profile: its curve, default #3C3228), "##,
                r##""lineWidth"?: points, 0.1 to 10 (profile: its curve, default 1), "##,
                r##""min"?: number (profile: the value at its base; with "max", which must be above it, two profiles share a scale; default the samples' least, rounded down), "##,
                r##""guides"?: bool (profile: lines at its value axis' numbers, default true), "##,
                r##""outline"?: "#RRGGBB" (northArrow, or a rectangle's, ellipse's or circle's outline instead of color; refused for other kinds), "##,
                r##""units"?: "auto"|"kilometers"|"meters"|"miles"|"feet"|"nauticalMiles" (scaleBar; profile: its distance axis, from the section line's A end along the ground), "##,
                r##""divisions"?: 1..10, at most 10 with divisionsBeforeZero together, more refused (scaleBar, whose "color" is its lines, dark divisions and labels, default #222222), "##,
                r##""subdivisions"?: 0..10 (scaleBar: parts the first division after zero is cut into, not labelled; 0 or 1 leaves it whole), "##,
                r##""divisionsBeforeZero"?: 0..2 (scaleBar: whole divisions left of zero, labelled with negatives, counted toward the ten in all with "divisions", more refused), "##,
                r##""labelPosition"?: "above"|"below" (scaleBar: its division labels, default above), "##,
                r##""unitLabel"?: text, one line, up to 100 characters (scaleBar: the unit's name as printed, default its abbreviation; "" prints none), "##,
                r##""unitLabelPosition"?: "afterLabels"|"afterBar"|"above"|"below" (scaleBar: default afterLabels, after the last label), "##,
                r##""fit"?: "adjustDivisionValue"|"adjustDivision"|"adjustWidth" (scaleBar: when round divisions don't fill the box: adjustDivisionValue, the default, divides the roundest length that fits, so a division may not be round; adjustDivision keeps a round division and adds or drops divisions, at most ten in all, the divisions before zero included, to fill the width; adjustWidth keeps the divisions and draws the bar only as wide as they need) or "manual"|"adjustSize"|"adjustColumns"|"adjustColumnsAndSize" (legend: manual, the default, keeps its size and columns and leaves out what its box doesn't hold; adjustSize shrinks its rows' text, down to 4 points, until they fit; adjustColumns adds columns, up to 6, until they fit, never more than fit across; adjustColumnsAndSize adds columns first, then shrinks the text; its title keeps its size; one that can't fit says so) (a value out of range or not one of the names is refused, and these are refused for other kinds, fit for any but a legend or a scale bar), "##,
                r##""x"?, "##,
                r##""y"?, "##,
                r##""w"?, "##,
                r##""h"?: mm, "##,
                r##""background"?: {"fill"?: "#RRGGBB"|"#RRGGBBAA" (default white), "outline"?: colour (default #222222), "width"?: the outline's points (default 0, none), "radius"?: mm, its corners (0 to 50), "padding"?: mm it reaches past the box on every side (0 to 50)} | null (a box drawn behind the element, turned with a turned text; none by default; a map frame takes none, so it is refused for grid, extentIndicator and section)}"##,
            ),
        ),
        C::new("layout.update", "Element Properties", "Publish › Element", update).inputs(update_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files)).params(
            concat!(
                r##"{"layout"?, "##,
                r##""element": id, "##,
                r##""x"?, "##,
                r##""y"?, "##,
                r##""w"?, "##,
                r##""h"?: mm, "##,
                r##""name"?, "##,
                r##""visible"?, "##,
                r##""locked"?: bool (a locked element takes no other change until unlocked; "locked": false unlocks it and may come with changes), "##,
                r##""text"? (a text's words; {count:Layer}, {sum:Layer:field}, {mean:Layer:field}, {min:Layer:field} and {max:Layer:field} show the layer's figure, as {scale} shows the scale: of the first map frame's map, over the features the layer's definition query keeps, with the layout's decimal mark; one with no figure shows as written and says why), "##,
                r##""size"?, "##,
                r##""color"? (text, line, rectangle, ellipse: its outline; scaleBar: its lines, dark divisions and labels; legend, colorbar, table, chart, profile: its ink, as in layout.addElement, null giving it the default again; refused for other elements), "##,
                r##""bold"?, "##,
                r##""italic"?, "##,
                r##""align"?, "##,
                r##""letterSpacing"?, "##,
                r##""rotation"?: degrees clockwise (text, as in layout.addElement; refused for other elements), "##,
                r##""wrap"?: bool (text, as in layout.addElement; refused for other elements), "##,
                r##""valign"?, "##,
                r##""lineSpacing"?, "##,
                r##""case"? (text, as in layout.addElement; null leaves each as it is; refused for other elements), "##,
                r##""font"?: "sans"|"serif"|an installed font family's name, "##,
                r##""fallback"?: "sans"|"serif" (text, as in layout.addElement; refused for other elements), "##,
                r##""title"? (legend, colorbar; chart: its own title ("" for none; null giving it the title it is given again)), "##,
                r##""subtitle"?: text (legend, as in layout.addElement; "" takes it away, null leaves it as it is), "##,
                r##""allClasses"?: bool (legend), "##,
                r##""hideOther"?: bool (legend), "##,
                r##""showNoData"?: bool (legend; default false), "##,
                r##""exclude"?: [layer names] (legend; [] lists every layer again), "##,
                r##""layerOrder"?: [layer names] (legend, as in layout.addElement; [] returns to the map's order), "##,
                r##""labels"?: {"<layer>": "<label>"|null} (legend: what it shows instead of a layer's name, up to 200 characters, a longer one is refused; each entry replaces that layer's label, null or "" shows its name again, {} every layer's; a layer the map hasn't is refused), "##,
                r##""classLabels"?: {"<layer>": {"<class label>": "<text>"|null}|null} (legend, as in layout.addElement; each entry replaces that class's text, null or "" shows the layer's label again, a layer's null or {} all of its classes', {} every layer's), "##,
                r##""columns"?: 1..6 (legend), "##,
                r##""textSize"?: points, 4 to 100 (legend, scaleBar, table, as in layout.addElement, null giving each its default again; refused outside that range, and for other elements unless null), "##,
                r##""showLayerNames"?: bool (legend, as in layout.addElement; null leaves it as it is), "##,
                r##""sizes"?: "rows"|"nested" (legend, as in layout.addElement; null leaves it as it is), "##,
                r##""look"?: "standard"|"topographic" (legend, as in layout.addElement; null leaves it as it is), "##,
                r##""showCounts"?: bool (legend, as in layout.addElement; null leaves it as it is), "##,
                r##""orientation"? (colorbar, chart), "##,
                r##""ticks"?, "##,
                r##""tickSide"?, "##,
                r##""reverse"?: (colorbar), "##,
                r##""style"?: (northArrow, scaleBar), "##,
                r##""fill"?, "##,
                r##""outline"? (northArrow, rectangle, ellipse, and a scaleBar's fill; refused for other elements; for a rectangle or ellipse, color sets it when outline is not given; a scaleBar's fill is the alternating bar's light divisions), "##,
                r##""radius"?: mm (rectangle: rounded corners), "##,
                r##""width"?: points (rectangle, ellipse, line), "##,
                r##""dash"?: [points, …]|[]|null (line, rectangle, ellipse, as in layout.addElement; [] or null makes it solid; refused, null too, for other elements), "##,
                r##""dir"?, "##,
                r##""head"?, "##,
                r##""angle"?, "##,
                r##""length"? (line: turned or sized about its centre, then moved by any x or y; dir does not come with angle or length), "##,
                r##""units"?, "##,
                r##""divisions"? (scaleBar; at most 10 with divisionsBeforeZero together, more refused), "##,
                r##""subdivisions"?, "##,
                r##""divisionsBeforeZero"?, "##,
                r##""labelPosition"?, "##,
                r##""unitLabel"? (null: the unit's abbreviation again), "##,
                r##""unitLabelPosition"?, "##,
                r##""fit"? (scaleBar or legend, as in layout.addElement, each by its own names; refused for other elements, a null unitLabel too), "##,
                r##""map"?, "##,
                r##""scale"?, "##,
                r##""center"?: [lon, lat], "##,
                r##""bearing"?: degrees clockwise from north, "##,
                r##""pitch"?: degrees of tilt (0 to 85), "##,
                r##""grid"?: {grid options as in layout.addElement} | false (map frame; a grid's "labelSize" goes in it, and is refused outside it unless null), "##,
                r##""extentIndicator"?: {"color"?, "width"?: points} | false (map frame: its extent indicator's style, or removes it), "##,
                r##""border"?: {"color"?: "#RRGGBB"|"#RRGGBBAA", "width"?: points, 0 to 20, 0 for none} | null (map frame: the outline along its shape, default #303030 and 0.8, the keys not given keeping theirs; null gives the default back; refused for other elements), "##,
                r##""section"?: {"name": the section line it changes, "newName"?, "direction"?, "at"?, "color"?, "width"?, "dash"? ([] or null for solid), as in layout.addElement, the keys not given keeping theirs, "remove"?: true to remove it} (map frame; refused for other elements), "##,
                r##""layer"?: (colorbar: "" for the top visible raster with a colour scale, not drawn by classes), "##,
                r##""field"?, "##,
                r##""label"?, "##,
                r##""group"?, "##,
                r##""statistic"?, "##,
                r##""order"?, "##,
                r##""bars"?, "##,
                r##""other"?, "##,
                r##""stack"? (chart, as in layout.addElement: "" for a label, group or stack takes it away; on a new layer a label, group or stack field it hasn't is let go, a stack the chart can no longer draw (ungrouped, grouped by the stack field, or not summing or counting) too, and a field not named that it no longer measures gives way to the first numeric field, which warnings say; refused for other elements), "##,
                r##""values"?: bool, "##,
                r##""decimals"?: 0..6|"auto" (a scaleBar's 0..3|"auto", as in layout.addElement), "##,
                r##""barColor"? (null giving the default again), "##,
                r##""classes"?: bool, "##,
                r##""labelAlign"?: "left"|"right", "##,
                r##""mirror"?: bool, "##,
                r##""max"?: a number above 0|"auto"|null (null or "auto" giving it its bars' own again; profile: a number, or null for its samples' own), "##,
                r##""band"?, "##,
                r##""side"?, "##,
                r##""gap"?, "##,
                r##""thickness"?, "##,
                r##""unit"?, "##,
                r##""lineColor"?, "##,
                r##""lineWidth"?, "##,
                r##""min"?, "##,
                r##""guides"? (profile, as in layout.addElement: "section" its line's name, "layer" its raster, "fill", "min" and "max" null for none or its samples' own, "color" its ink; its x, y, w and h set its gap and thickness, along its frame it keeping the frame's), "##,
                r##""barOutline"?: {"color"?, "width"?: points, 0 to 5, a wider one held to 5, the keys not given keeping the outline's}|null (null or a width of 0 for none), "##,
                r##""hideLabels"?: bool (chart, as in layout.addElement: null leaves each other one as it is; refused for other elements unless null), "##,
                r##""rows"?, "##,
                r##""fields"?: [field names] (table, as in layout.addElement, of the layer it will show; [] returns to every field, null leaves them; another "layer" without them drops them), "##,
                r##""header"?: bool (table, as in layout.addElement; null leaves it as it is), "##,
                r##""image"?: base64 (picture: its new image, its file no longer remembered, which is said when it had one), "##,
                r##""path"?: a PNG or JPEG file (picture: read again, its image replacing the one it has, and remembered as its file; a file missing, over 16 MB, not a PNG or JPEG, or one that can't be drawn is refused and the picture left as it was; image and path together are refused; refused in the browser, which has no file paths: give its image; null leaves each as it is; refused for other elements), "##,
                r##""background"?: {"fill"?, "outline"?, "width"?, "radius"?, "padding"?, as in layout.addElement, the keys not given keeping theirs} | null (removes it); a map frame takes none}"##,
            ),

        ),
        C::new("layout.guides", "Guides", "Publish › Page Setup", guides).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "x"?: [mm] (vertical guides, from the page's left edge), "y"?: [mm] (horizontal guides, from its top edge), "clear"?: bool (remove every guide first)}"#,
        ),
        C::new("layout.duplicateElement", "Duplicate Element", "Publish › Element", duplicate_element).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "element": id, "dx"?, "dy"?: mm (offset of the copy, default 5)}"#,
        ),
        C::new("layout.arrange", "Arrange Element", "Publish › Element", arrange).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "element": id, "to": "front"|"forward"|"backward"|"back"|a place in the drawing order (0: the lowest) (later elements are drawn over earlier ones: front puts it over every other, forward over the one above it, backward under the one below, back under every other)}"#,
        ),
        C::new("layout.removeElement", "Delete Element", "Publish › Element", |s, p| {
            let id = element_id(p)?;
            let named = maps_layouts_name(&s.project);
            let l = active(s, p)?;
            // A frame's surrounds go with it: a locked one keeps the frame too.
            if let Some(locked) = l.locked_in_removal(id).map(|e| e.id) {
                unlocked(l, locked)?;
            }
            if !l.remove(id) {
                return Err(format!("no element {id}"));
            }
            say_map_texts(s, &named);
            Ok(Value::Null)
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
        .params(r#"{"layout"?, "element": id}"#),
        C::new("layout.moveElements", "Move Elements", "Publish › Element", move_elements).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids], "dx"?: mm, "dy"?: mm} → the elements moved together (locked ones stay put, and are said)"#),
        C::new("layout.removeElements", "Delete Elements", "Publish › Element", remove_elements).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids]} → how many were deleted (locked ones stay, and are said)"#),
        C::new("layout.align", "Align Elements", "Publish › Element", align).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "elements": [ids] (two or more), "to": "left"|"center"|"right"|"top"|"middle"|"bottom" (their edges or centres in line with the outermost one's, as QGIS's Align Items)|"distributeH"|"distributeV" (evenly spaced across, or down, between the outermost two)}"#),
        C::new("layout.frameZoom", "Zoom Frame", "Publish › Map Frame", frame_zoom).inputs(frame_zoom_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "element"?: frame id, "frame"?: (as element), "to"?: "view" (the map view's extent, bearing and pitch; the default)|"full"|"selection"|"layer", "layer"?}"#,
        ),
        C::new("layout.series", "Map Series", "Publish › Map Frames", series).inputs(series_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layout"?, "layer": index layer, "nameField"?: string, "frame"?: id, "margin"?: 0..1, "off"?: bool}"#,
        ),
        C::new("layout.seriesPage", "Map Series Page", "Publish › Map Frames", series_page).inputs(series_page_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(r#"{"layout"?, "page": number|"next"|"previous"}"#),
        C::new("layout.seriesRefresh", "Refresh Map Series", "Publish › Map Frames", |s, p| series_page(s, &json!({"layout": p.get("layout"), "page": "current"}))).inputs(series_page_inputs).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?}"#),
        C::new("layout.export", "Export Layout", "Publish › Output", |s, p| super::exports::write_here(s, p, "layout.export")).inputs(layout_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
            .view()
            .params(r#"{"layout"?, "path": "*.png|*.pdf|*.svg" (PNG/SVG: current page; SVG: each element a group of its own; text and shapes as SVG, map frames and surrounds as vectors, rasters and tiles in them as pictures at dpi), "dpi"?: 72..600, "allPages"?: bool (PDF only; default true: every page of the layout, and of a map series up to 500; false: the current page), "georeference"?: bool (PDF only; default true: map frames carry their coordinates, a GeoPDF; false: none), "pdf"?: {"layers"?: bool (default true: each element, and in a map frame each layer and its labels, a PDF layer that vector editors open as a layer; false: none), "text"?: "fonts" (default: text in its faces, embedded as subsets, editable in a vector editor; a face that can't be is set in outlines, and said)|"outlines" (glyphs as outlines, as print shops ask)}}"#),
        C::new("layout.save", "Save Layout File", "Publish › Save As", |s, p| {
            super::exports::file_command(s, "layout.save", p, |s, out| {
                let l = active(s, p)?.clone();
                Ok(super::exports::Made::new(crate::project::layout_file_within(&l, out)?, json!({"path": out.path})))
            })
        }).inputs(object_inputs).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .view()
        .params(r#"{"layout"?, "path": "*.rgislayout"}"#),
        C::new("layout.import", "Import Layout", "Home › Project", |s, p| {
            let text = match (ps(p, "text"), ps(p, "path")) {
                (Some(t), _) => t.to_string(),
                (None, Some(path)) => {
                    let bytes = crate::project::read_file(std::path::Path::new(path), MAX_LAYOUT)?;
                    String::from_utf8(bytes).map_err(|_| format!("{path} isn't a KHGIS layout"))?
                }
                (None, None) => return Err("path or text is required".into()),
            };
            import(s, &text)
        }).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
        .params(r#"{"path"?: "*.rgislayout", "text"?: layout JSON}"#),
    ]
}

/// The layout named or numbered by `layout`, else the active one, else the only one.
pub(crate) fn index(input: &impl super::InputSource, p: &Value) -> Result<usize, String> {
    let context = input.input_context();
    let s = &context;
    let ls = &s.project.layouts;
    // A `layout` that is neither a name nor an index is an error, never the open layout.
    match p.get("layout") {
        None | Some(Value::Null) => {}
        Some(Value::String(n)) => {
            return ls.iter().position(|l| l.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("no layout '{n}'"));
        }
        Some(_) => {
            let i = super::uint(p, "layout").ok_or("layout must be a layout's name or index")?;
            return usize::try_from(i).ok().filter(|i| *i < ls.len()).ok_or_else(|| format!("no layout {i}"));
        }
    }
    s.active_layout
        .filter(|i| *i < ls.len())
        .or(if ls.len() == 1 { Some(0) } else { None })
        .ok_or_else(|| "open a layout first".to_string())
}

/// Parameters where `name` names the layout (Open, Delete and Rename Layout) as `layout`.
fn by_name(p: &Value) -> Value {
    match (ps(p, "name"), p.get("layout")) {
        (Some(n), None) => json!({"layout": n}),
        _ => p.clone(),
    }
}

fn active<'a>(s: &'a mut Session, p: &Value) -> Result<&'a mut Layout, String> {
    let i = index(s, p)?;
    s.project.layouts.get_mut(i).ok_or_else(|| "open a layout first".to_string())
}

/// The most elements one call moves, deletes or aligns.
const MAX_SELECTED: usize = 10_000;

/// The ids an `elements` list names, each once, in its order.
fn element_ids(p: &Value) -> Result<Vec<u32>, String> {
    let list = p.get("elements").and_then(Value::as_array).ok_or("elements is a list of element ids")?;
    super::at_most("elements", "a call", list, MAX_SELECTED)?;
    let mut out: Vec<u32> = Vec::with_capacity(list.len());
    for v in list {
        let id = v.as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("elements is a list of element ids")?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        return Err("elements names no element".into());
    }
    Ok(out)
}

/// `layout.moveElements`: several elements moved together by the same offset, one undo step (a
/// drag of a selection on the page). A locked element stays put; an id the layout lacks is refused.
fn move_elements(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let (dx, dy) = (f(p, "dx").unwrap_or(0.0), f(p, "dy").unwrap_or(0.0));
    if !(dx.is_finite() && dy.is_finite()) || dx.abs() > 10_000.0 || dy.abs() > 10_000.0 {
        return Err("dx and dy are offsets in mm, up to 10,000".into());
    }
    let li = index(s, p)?;
    let l = active(s, p)?;
    if let Some(id) = ids.iter().find(|id| l.element(**id).is_none()) {
        return Err(format!("no element {id}"));
    }
    let (mut moved, mut kept) = (Vec::new(), 0usize);
    for id in &ids {
        let Some(e) = l.element_mut(*id) else { continue };
        if e.locked {
            kept += 1;
            continue;
        }
        e.x = (e.x + dx).clamp(-5000.0, 5000.0);
        e.y = (e.y + dy).clamp(-5000.0, 5000.0);
        moved.push(*id);
    }
    if kept > 0 {
        s.notify(format!("Move Elements: {kept} locked element(s) stayed put"), false);
    }
    // A text moved can take its ink past the page's edge (#2703).
    for id in &moved {
        say_text_fit(s, li, *id, false);
    }
    Ok(json!({"moved": moved.len(), "locked": kept}))
}

/// `layout.removeElements`: several elements deleted at once, one undo step, a frame's surrounds
/// with it as Delete Element does. A locked one stays, and is said.
fn remove_elements(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let named = maps_layouts_name(&s.project);
    let l = active(s, p)?;
    let (mut gone, mut kept) = (0usize, 0usize);
    for id in ids {
        if l.element(id).is_none() {
            // Already gone with a frame deleted before it.
            continue;
        }
        if l.locked_in_removal(id).is_some() {
            kept += 1;
            continue;
        }
        if l.remove(id) {
            gone += 1;
        }
    }
    say_map_texts(s, &named);
    if kept > 0 {
        s.notify(format!("Delete Elements: {kept} locked element(s), or frames with locked surrounds, were kept"), false);
    }
    Ok(json!({"deleted": gone, "locked": kept}))
}

/// `layout.align`: elements lined up by an edge or centre with the outermost one, or spread evenly
/// between the outermost two, as QGIS's Align and Distribute Items. Locked elements stay put.
fn align(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    if ids.len() < 2 {
        return Err("align two or more elements".into());
    }
    let to = ps(p, "to").ok_or("to is left, center, right, top, middle, bottom, distributeH or distributeV")?.to_string();
    let li = index(s, p)?;
    let l = active(s, p)?;
    let boxes: Vec<(u32, f64, f64, f64, f64)> = ids.iter().filter_map(|id| l.element(*id).map(|e| (*id, e.x, e.y, e.w, e.h))).collect();
    if boxes.len() < 2 {
        return Err("align two or more elements of this layout".into());
    }
    let min_x = boxes.iter().map(|b| b.1).fold(f64::INFINITY, f64::min);
    let max_x = boxes.iter().map(|b| b.1 + b.3).fold(f64::NEG_INFINITY, f64::max);
    let min_y = boxes.iter().map(|b| b.2).fold(f64::INFINITY, f64::min);
    let max_y = boxes.iter().map(|b| b.2 + b.4).fold(f64::NEG_INFINITY, f64::max);
    let mut place: Vec<(u32, f64, f64)> = Vec::new();
    match to.as_str() {
        "left" => place.extend(boxes.iter().map(|b| (b.0, min_x, b.2))),
        "right" => place.extend(boxes.iter().map(|b| (b.0, max_x - b.3, b.2))),
        "center" => place.extend(boxes.iter().map(|b| (b.0, (min_x + max_x) / 2.0 - b.3 / 2.0, b.2))),
        "top" => place.extend(boxes.iter().map(|b| (b.0, b.1, min_y))),
        "bottom" => place.extend(boxes.iter().map(|b| (b.0, b.1, max_y - b.4))),
        "middle" => place.extend(boxes.iter().map(|b| (b.0, b.1, (min_y + max_y) / 2.0 - b.4 / 2.0))),
        "distributeH" | "distributeV" => {
            let across = to == "distributeH";
            let mut sorted = boxes.clone();
            sorted.sort_by(|a, b| if across { a.1.total_cmp(&b.1) } else { a.2.total_cmp(&b.2) });
            // Equal gaps between them, the outermost two where they are.
            let total: f64 = sorted.iter().map(|b| if across { b.3 } else { b.4 }).sum();
            let span = if across { max_x - min_x } else { max_y - min_y };
            let gap = (span - total) / (sorted.len() - 1) as f64;
            let mut at = if across { min_x } else { min_y };
            for b in &sorted {
                place.push(if across { (b.0, at, b.2) } else { (b.0, b.1, at) });
                at += (if across { b.3 } else { b.4 }) + gap;
            }
        }
        other => return Err(format!("unknown alignment '{other}': left, center, right, top, middle, bottom, distributeH or distributeV")),
    }
    let mut kept = 0usize;
    let mut moved = Vec::new();
    for (id, x, y) in place {
        let Some(e) = l.element_mut(id) else { continue };
        if e.locked {
            kept += 1;
            continue;
        }
        (e.x, e.y) = (x.clamp(-5000.0, 5000.0), y.clamp(-5000.0, 5000.0));
        moved.push(id);
    }
    if kept > 0 {
        s.notify(format!("Align Elements: {kept} locked element(s) stayed put"), false);
    }
    for id in &moved {
        say_text_fit(s, li, *id, false);
    }
    Ok(json!({"moved": moved.len()}))
}

fn element_id(p: &Value) -> Result<u32, String> {
    p.get("element").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| "element is required".to_string())
}

/// Moves an element in the layout's drawing order: a legend brought to the front is drawn over
/// the map frame under it, and is the one a click there picks.
fn arrange(s: &mut Session, p: &Value) -> CmdResult {
    let id = element_id(p)?;
    // A place in the drawing order: an item dragged in a list of them, its group with it.
    if let Some(at) = p.get("to").and_then(Value::as_u64) {
        let named = maps_layouts_name(&s.project);
        let l = active(s, p)?;
        if l.element(id).is_none() {
            return Err(format!("no element {id}"));
        }
        unlocked(l, id)?;
        let all = l.group_of(id);
        let (moved, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut l.elements).into_iter().partition(|e| all.contains(&e.id));
        let at = usize::try_from(at).unwrap_or(usize::MAX).min(rest.len());
        rest.splice(at..at, moved);
        l.elements = rest;
        let of = l.elements.len();
        say_map_texts(s, &named);
        return Ok(json!({"element": id, "index": at, "of": of}));
    }
    let to = ps(p, "to").and_then(Arrange::from_name).ok_or("to is front, forward, backward or back")?;
    let named = maps_layouts_name(&s.project);
    let l = active(s, p)?;
    if l.element(id).is_none() {
        return Err(format!("no element {id}"));
    }
    unlocked(l, id)?;
    // A group moves whole, its own order kept: none moves when a step would push one of them
    // into the page's top or bottom.
    let all = l.group_of(id);
    if all.len() > 1 {
        let n = l.elements.len();
        let places: Vec<usize> = all.iter().filter_map(|id| l.draw_order(*id)).map(|(i, _)| i).collect();
        let (low, high) = (places.iter().min().copied().unwrap_or(0), places.iter().max().copied().unwrap_or(0));
        let still = match to {
            Arrange::Front => low + all.len() == n,
            Arrange::Back => high + 1 == all.len(),
            Arrange::Forward => high + 1 == n,
            Arrange::Backward => low == 0,
        };
        if !still {
            let up = matches!(to, Arrange::Front | Arrange::Backward);
            let order: Vec<u32> = if up { all } else { all.into_iter().rev().collect() };
            for id in order {
                l.arrange(id, to);
            }
        }
        let index = l.draw_order(id).map(|(i, _)| i);
        if still {
            s.request_only = true;
        }
        say_map_texts(s, &named);
        return Ok(json!({"element": id, "index": index, "of": n}));
    }
    let before = l.draw_order(id).map(|(i, _)| i);
    let index = l.arrange(id, to).ok_or_else(|| format!("no element {id}"))?;
    let of = l.elements.len();
    // A move that changes nothing (front for the element already on top) is no step to undo.
    if before == Some(index) {
        s.request_only = true;
    }
    // The first map frame is the lowest: sending a frame back, or another forward, can change it.
    say_map_texts(s, &named);
    Ok(json!({"element": id, "index": index, "of": of}))
}

/// Refuses to change a locked element (#536).
fn unlocked(l: &Layout, id: u32) -> Result<(), String> {
    match l.element(id) {
        Some(e) if e.locked => Err(format!("'{}' is locked: unlock it first", e.name)),
        _ => Ok(()),
    }
}

/// `base` (trimmed; "Layout" when blank), numbered when another layout has it, with the notice to
/// give when that cuts it ([`super::name_cut`]): `command` is the command's title and `whose` says
/// where the name came from.
fn unique_name(s: &Session, command: &str, whose: &str, base: &str) -> (String, Option<String>) {
    let base = base.trim();
    let base = if base.is_empty() { "Layout" } else { base };
    let name = numbered(base, |n| s.project.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(n)));
    let cut = super::name_cut(command, whose, base, &name);
    (name, cut)
}

/// (width, height) in mm from page/orientation/width/height parameters.
pub(crate) fn page_size(p: &Value, current: Option<(f64, f64)>) -> Result<(f64, f64), String> {
    let (mut w, mut h) = match ps(p, "page") {
        Some(id) => PAGES
            .iter()
            .find(|(pid, label, ..)| pid.eq_ignore_ascii_case(id) || label.eq_ignore_ascii_case(id))
            .map(|(_, _, w, h)| (*w, *h))
            .ok_or_else(|| format!("unknown page size '{id}'"))?,
        None => current.unwrap_or((215.9, 279.4)),
    };
    if let Some(v) = f(p, "width") {
        w = v;
    }
    if let Some(v) = f(p, "height") {
        h = v;
    }
    match ps(p, "orientation") {
        Some("landscape") if h > w => std::mem::swap(&mut w, &mut h),
        Some("portrait") if w > h => std::mem::swap(&mut w, &mut h),
        Some("landscape" | "portrait") | None => {}
        Some(o) => return Err(format!("unknown orientation '{o}'")),
    }
    if !(20.0..=5000.0).contains(&w) || !(20.0..=5000.0).contains(&h) {
        return Err("pages are 20 to 5000 mm on a side".into());
    }
    Ok((w, h))
}

/// The active map's view as a frame centre and scale for a frame `w_mm` wide.
fn view_frame(s: &Session, w_mm: f64) -> (Coord, f64) {
    let m = s.map();
    let ground_w = s.view_size.0 * m.ground_res();
    (m.center_lonlat(), (ground_w / (w_mm / 1000.0)).clamp(rustgis_map::layout::MIN_FRAME_SCALE, rustgis_map::layout::MAX_FRAME_SCALE))
}

/// The active map's bearing and pitch, for a frame showing its view.
fn view_turn(s: &Session) -> (f64, f64) {
    let m = s.map();
    (m.camera.bearing, m.camera.pitch)
}

/// The smallest scale a new layout's frame gets a UTM grid at; beyond, a graticule.
pub(crate) const UTM_GRID_SCALE: f64 = 15_000_000.0;

fn frame_kind(s: &Session, map: &str, w: f64, shape: FrameShape) -> ElementKind {
    let (center, scale) = view_frame(s, w);
    let scale = publication::round_scale(scale).min(rustgis_map::layout::MAX_FRAME_SCALE);
    let (bearing, pitch) = view_turn(s);
    ElementKind::MapFrame {
        map: map.to_string(),
        center,
        scale,
        shape,
        grid: None,
        sections: Vec::new(),
        extent_of: None,
        extent_color: rustgis_map::layout::INDICATOR_COLOR,
        extent_width: rustgis_map::layout::INDICATOR_WIDTH,
        border_color: rustgis_map::layout::FRAME_BORDER_COLOR,
        border_width: rustgis_map::layout::FRAME_BORDER_WIDTH,
        bearing,
        pitch,
    }
}

/// Creates a template and returns its addressable elements without changing the existing layout keys.
pub(crate) fn new_layout(s: &mut Session, p: &Value) -> CmdResult {
    // A page given as its width and height is kept as given (190 × 215 mm stays upright); a named
    // page is landscape unless asked otherwise.
    let exact = f(p, "width").is_some() && f(p, "height").is_some() && ps(p, "page").is_none();
    let orientation = ps(p, "orientation").or(if exact { None } else { Some("landscape") });
    let (w, h) = page_size(
        &json!({"page": ps(p, "page").unwrap_or("letter"), "orientation": orientation, "width": p.get("width"), "height": p.get("height")}),
        None,
    )?;
    let given = super::within("name", "a layout's name", ps(p, "name").unwrap_or("Layout").trim(), super::MAX_NAME)?;
    let (name, cut) = unique_name(s, "New Layout", "the name given", &given);
    let mut l = Layout::new(name.clone(), w, h);
    match ps(p, "template").unwrap_or("map") {
        "blank" => {}
        "map" => {
            let map = s.map().name.clone();
            let m = 10.0;
            let fw = (w - 2.0 * m) * 0.72;
            let fh = h - 2.0 * m - 18.0;
            let frame = l.add("Map Frame", (m, m + 16.0, fw, fh), frame_kind(s, &map, fw, FrameShape::Rectangle));
            // A UTM grid, as a printed map has: eastings and northings in the WGS 84 UTM zone at
            // the view's centre, the left and right labels running up their edges. A view wider
            // than a zone or two (smaller than 1:15,000,000) gets latitudes and longitudes instead.
            if let Some(ElementKind::MapFrame { grid: g, scale, center, .. }) =
                l.elements.iter_mut().find(|e| e.id == frame).map(|e| &mut e.kind)
            {
                let utm = *scale <= UTM_GRID_SCALE;
                *g = Some(rustgis_map::layout::Grid {
                    kind: if utm { rustgis_map::layout::GridKind::Measured } else { rustgis_map::layout::GridKind::Graticule },
                    crs: utm.then(|| format!("EPSG:{}", rustgis_map::layout::utm_epsg(center.x, center.y))),
                    label_orientation: rustgis_map::layout::Orientation::Vertical,
                    ..rustgis_map::layout::Grid::default()
                });
            }
            let side = m + fw + 6.0;
            let sw = w - side - m;
            // The token, not the map's name as typed text: the title follows a rename of the map in
            // the first map frame, as the layout draws it.
            l.add("Title", (m, m, w - 2.0 * m, 14.0), ElementKind::text("{map}", 22.0, Rgba::rgb(0x1F, 0x29, 0x37), true));
            l.add(
                "Legend",
                (side, m + 16.0, sw, fh * 0.6),
                ElementKind::Legend {
                    frame,
                    title: "Legend".into(),
                    all_classes: false,
                    hide_other: false,
                    show_no_data: false,
                    exclude: Vec::new(),
                    layer_order: Vec::new(),
                    columns: 1,
                    labels: Default::default(),
                    color: None,
                    text_size: rustgis_map::layout::LEGEND_TEXT_PT,
                    fit: rustgis_map::layout::LegendFit::Manual,
                    show_layer_names: rustgis_map::layout::LayerNames::Shown,
                    class_labels: Default::default(),
                    show_counts: Default::default(),
                    subtitle: Default::default(),
                    sizes: Default::default(),
                    look: Default::default(),
                },
            );
            l.add("North Arrow", (side + sw / 2.0 - 8.0, m + 16.0 + fh * 0.62, 16.0, 24.0), ElementKind::north_arrow(frame));
            l.add("Scale Bar", (side, m + 16.0 + fh * 0.62 + 28.0, sw, 12.0), ElementKind::scale_bar(frame));
            l.add(
                "Credits",
                (side, h - m - 10.0, sw, 10.0),
                ElementKind::text("Scale {scale}, {date}", 8.0, Rgba::rgb(0x55, 0x5B, 0x66), false),
            );
        }
        t => return Err(format!("unknown template '{t}'")),
    }
    if s.project.layouts.len() >= crate::project::MAX_LAYOUTS {
        return Err(format!("a project holds at most {} layouts; remove one first", crate::project::MAX_LAYOUTS));
    }
    let elements = element_list(&l);
    s.project.layouts.push(l);
    let i = s.project.layouts.len() - 1;
    s.active_layout = Some(i);
    if let Some(cut) = cut {
        s.notify(cut, false);
    }
    Ok(json!({"layout": i, "name": name, "elements": elements}))
}

/// Stable element addresses shared by layout creation and project info, as publication uses.
pub(crate) fn element_list(l: &Layout) -> Vec<Value> {
    l.elements.iter().map(|e| json!({"element": e.id, "name": e.name, "kind": e.kind.code()})).collect()
}

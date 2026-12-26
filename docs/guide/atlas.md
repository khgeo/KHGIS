# Make an atlas

An atlas is a book of maps with a cover, contents, chapters and page numbers. KHGIS makes it, shows it as
an open book, and exports it for print or the web.

This chapter uses the *Atlas of Cambodia* (YAM Sarath, 2026) as its example: 106 A4 pages in English and
Khmer. The same steps work for a country, a province, a watershed or a city.

![Pages from the Atlas of Cambodia](../assets/guide/atlas/samples.jpg)

## The quick way

1. Open a layer with the areas you want, such as provinces with a name field.
2. Choose **Project › Map Book**, then **Make an Atlas…**.
3. Give the title, author, layer, name field, page size and colour.

You get a cover, contents, a map across two pages, one page for each area, and a back cover. Then change
what you like.

## How the Atlas of Cambodia was made

### 1. A few maps with many layers

The whole atlas is one project with three maps: *Cambodia*, *South-East Asia* and *Phnom Penh*. The Cambodia
map holds 20 layers: relief, rivers, roads, geology, soils, provinces, communes and more. Data is loaded
once, so a correction reaches every page.

![The Cambodia map of the atlas project, with its layers and Tonle Sap lake](../assets/guide/atlas/map.jpg)

### 2. One theme for each subject

The communes are one layer with many census fields. A [map theme](style.md#map-themes) keeps
each way of showing them: density, change, literacy, electricity. The names are short, such as `density`,
`lit_f` and `elec`, with a second theme where the page also needs province names.

![The list of map themes in the atlas project](../assets/guide/atlas/themes.jpg)

### 3. A design that repeats

Each subject is two facing pages, drawn as one A3 landscape layout. The left page explains and the right page
shows the map.

![The pages "Where people live": text, three figures and charts on the left, the density map on the right](../assets/guide/atlas/spread.jpg)

| Part | How it is made |
| --- | --- |
| Colour bar at the left edge | A rectangle in the chapter's colour |
| Titles in two languages | Two text items, Moul for Khmer and a sans serif for English |
| Three large figures | Text items with a thin line above |
| Bar and line charts | **Add from Spreadsheet**, coloured to match the chapter |
| "Look for" box | A pale rectangle and text, to tell the reader what to notice |
| The map | A map frame to the edge of the page, following a theme |
| Legend | Rectangles and text, so the classes sit in one neat row |
| Sources | One small line at the foot of every page |

To repeat a design, finish one spread, duplicate it, then change the theme, text and figures.

### 4. Edit any page

In the Map Book, go to the page and choose **Page › Page 24 › Edit Page**. It opens as a normal
layout. **← Back to Book** returns.

![The spread open as a layout, with its 48 items listed](../assets/guide/atlas/edit.jpg)

### 5. Provinces from one template

The 25 province pages share one design: a heading band, a small locator, the province map with others
faded, five figures, and bars that compare it with the whole country. Two themes for each province do the
work, one for the main map and one for the locator.

### 6. Put the book together

**Pages** shows all pages. Drag one to move it. In the **Page** menu, **Starts a chapter** sets a chapter,
and the contents and page numbers follow by themselves. **Add** puts in maps, text, pictures or layouts
you already have.

![All pages of the atlas in the Map Book](../assets/guide/atlas/pages.jpg)

### 7. Export

![The Export menu of the Map Book, over an open spread](../assets/guide/atlas/export.jpg)

| Choose | For |
| --- | --- |
| **PDF, Page by Page** | A print shop, or reading on a screen |
| **PDF, Facing Pages** | Showing the spreads as designed |
| **PDF Booklet to Fold** | Printing on both sides and stapling |
| **Web Page to Turn** | One file that opens in any browser and turns like a book |

## Advice for your own atlas

- **Decide the pages first.** Write the list of subjects, and one sentence for what each map shows.
- **Keep the scale and the frame the same** for maps readers will compare.
- **Use round class limits**, and the same direction of colour throughout.
- **Give each chapter one colour**, and use it for headings, charts and figures.
- **Date everything.** The atlas says which year each figure is from, and which boundaries are drawn.
- **Print one spread** before you finish the rest, to check text size and colour.
- **Save often**, and keep a copy before large changes. The atlas project is about 37 MB.

[Map books and atlases](../user-guide/layouts.md#map-books-and-atlases) lists every option.

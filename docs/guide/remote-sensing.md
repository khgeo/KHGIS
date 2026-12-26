# Remote sensing

**LEE RS Lab** takes you from a satellite image to a checked land cover map. It works for any place in the
world, needs no account, and runs in the browser. Open it from the tab beside Layer Styling, or
**Raster › LEE RS Lab…**.

Its seven tabs follow the order of the work.

![The LEE RS Lab panel, on its first step](../assets/guide/en/lee.jpg)

## 1. Get an image

1. **Study area.** For any country, choose **Map extent**, **Draw a box**, **Draw a polygon** or **Polygon
   layer**. For Cambodia, you can choose a province, district or commune by name.
2. **Dataset.** Sentinel-2 (10 m), Landsat (30 m), Sentinel-1 radar, a 30 m elevation model, or
   ready-made land cover.
3. **Dates and cloud.** Set the period and the most cloud you accept, then press **Search**.
4. Pick a date and press **Download**.

Start with a small area, such as one district. It is quicker, and easier to check.

For farmland, choose the **multi-season stack**. Rice, other crops and forest look alike on one date but differ
through the year. If your seasons are not Cambodia's (dry December to May, wet June to October), download your
own dates instead.

## 2. Look at it

Try colour infrared, where plants are red. Compute an index: NDVI for plants, MNDWI for water, NDBI for
built-up land. Click with the spectral profile tool to see how a surface reflects in each band.

![A Sentinel-2 stack in colour infrared with a histogram and a feature space plot](../assets/screenshots/lee-enhance.jpg)

## 3. Classify

| Way | When to use it |
| --- | --- |
| **K-means or ISODATA** | You have no training data. KHGIS groups the pixels, and you name each group |
| **Random Forest** and others | You can show examples. Draw them, or grow them with the magic wand |
| **Spectral library** | You want a quick first map from known signatures |

The starter signatures of the library are typical of Cambodia's lowlands. Elsewhere, save signatures from
your own image first.

![A Random Forest land cover map with training areas and band importance](../assets/screenshots/lee-supervised.jpg)

## 4. Check the accuracy

Never publish a class map on its training accuracy. That number is too good, because the pixels taught the
model.

1. Choose **Generate validation points**.
2. Label each point by looking at imagery, or [visit it with a phone](phone.md).
3. Read the error matrix, overall accuracy and kappa, and report areas with their confidence intervals.

![Validation points, the error matrix and area estimates](../assets/screenshots/lee-accuracy.jpg)

## 5. Go further

- **4 Change** compares two class maps and draws what became what.
- **5 LEE** runs short scripts in the style of Google Earth Engine.
- **6 Applications** has ready workflows: flood, drought, burned area, forest loss, urban growth, heat
  islands and paddy rice.
- **7 Map** makes the A4 page and a PDF report.

![An A4 land cover map with a locator, legend and sources](../assets/screenshots/lee-map.jpg)

**Raster › GEE LULC Toolkit** does the same work on Google Earth Engine, for large areas. A teacher or
team sets up a [bridge](../user-guide/qgis.md#running-the-bridge) once, and its users need no Earth Engine account.

**Raster › Earth Engine Code (JavaScript)…** runs your own Earth Engine scripts, with a console, charts and an
inspector, as in Google's Code Editor. See [Earth Engine Code](../user-guide/qgis.md#earth-engine-code).

The [full lab guide](../user-guide/qgis.md#lee-rs-lab) describes every option.

# Draw and edit

## Make a new layer

1. Choose **Layer › Create Layer** and the kind: points, lines or polygons.
2. Click the pencil in the toolbar to turn editing on.
3. Choose the point, line or polygon tool beside it.
4. Click to place points. For a line or polygon, click each corner, and double-click to finish.
5. A form opens. Fill in the values and press **OK**.

++esc++ cancels the shape. ++ctrl+z++ undoes the last change, and undo goes back through many steps.

## Trace cleanly

Turn on **Project › Snapping Options** before you draw neighbouring polygons. Corners then meet
exactly, with no gaps or overlaps between them.

## Change shapes and values

- The vertex tool in the toolbar moves the corners of a shape.
- **Edit › Merge Selected Features** joins shapes, and **Multipart to Singleparts** separates them.
- In the attribute table, double-click a cell to change it.
- **Layer › Field Calculator…** fills a field for all features, for example `"population" / "area_km2"`.

## Areas and lengths

Use **Calculate Geometry** in the attribute table to add area, perimeter, length or coordinates, in the
unit you choose. The result is measured on the ellipsoid.

## From a land survey

Open the list of corners in the Spreadsheet and choose **To Map**. KHGIS makes the points, each side
with its length, and the parcel with its area. **Project › Parcel Sheet** then makes one page for each
parcel.

See [Editing](../user-guide/editing.md) for all tools.

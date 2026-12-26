# Add data

## Your own files

Drag files onto the map, or choose **Layer › Add Layer › Add Vector or Raster Layer…**.

| You have | Do this |
| --- | --- |
| A Shapefile | Pick the `.shp`, `.dbf`, `.shx` and `.prj` together, or one `.zip` |
| GeoPackage, GeoJSON, KML | Open it directly |
| A GeoTIFF or other raster | Open it directly |
| Excel or CSV with coordinates | **＋ › Spreadsheet**, **Open File…**, then **To Map** |
| CSV with longitude and latitude | **Layer › Add Layer › Add Delimited Text Layer…** |
| A PostGIS, MySQL or SQL Server database | **Add Database Layer…**, on the desktop |

[Supported data formats](../user-guide/data-formats.md) has the full list, with what the browser and the desktop
can each read.

!!! note "If a layer lands in the wrong place"
    Its coordinate system is probably missing or wrong. A Shapefile without a `.prj` doesn't say where it
    is. KHGIS tells you when it had to assume a system. See
    [Define Projection](../user-guide/data-formats.md#define-projection).

## A basemap

Click **Basemap** at the bottom of the Layers panel. Choose satellite imagery, OpenStreetMap, shaded
relief, or one of the basemaps KHGIS draws itself, which work offline.

**Web › Basemaps and XYZ Tiles…** adds any tile address. **Web › WMS/WMTS, WFS and ArcGIS Services…** connects to a
national or agency map service.

## Open data for any country

| You need | Menu |
| --- | --- |
| Country, province and district boundaries | **Web › Administrative Boundaries…** |
| Roads, rivers, buildings, schools | **Web › OpenStreetMap…** |
| Satellite images | **Web › Satellite Imagery (STAC)**, or [Remote sensing](remote-sensing.md) |
| Datasets from government portals | **Web › Search Open Data…** |

Zoom to your area first: most of these search inside the map view. [Web data](../user-guide/web-data.md)
describes each source.

## Set the coordinate system

A new map uses Web Mercator (EPSG:3857), which suits web basemaps. For measuring and printing, a UTM zone or your
national system is better. Click the `EPSG` button in the status bar and search by name or code.

Areas and lengths are measured on the Earth's ellipsoid, so they stay right in Web Mercator too.

## Keep it together

**Project › Project Contents** lists what the project holds and where each part is kept. Use it before
you send a project to someone else, to see what still points to a file on your computer.

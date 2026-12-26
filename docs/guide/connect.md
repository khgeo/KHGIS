# Work with QGIS, AI and code

## QGIS

KHGIS and QGIS work well together, and you don't need to choose.

- **From QGIS to KHGIS:** open a `.qgs` or `.qgz` project, or a GeoPackage, with **Project › Open…**.
- **From KHGIS to QGIS:** choose **Project › Save As GeoPackage for QGIS…**. Layers, styles and print
  layouts go into one file. Name it as you save, and don't rename it afterwards.
- **QGIS tools inside KHGIS:** on the desktop, **Plugins › QGIS Plugins & Tools…** connects your own QGIS. Its
  algorithms, and those of your QGIS plugins, then appear in the Processing Toolbox.

[KHGIS and QGIS](../comparison/qgis.md) compares the two.

## AI Assistant

Open it from **View › Panels › AI Assistant**. Choose a provider and enter your key, then ask in your own
language:

- "Which five countries have the largest GDP?"
- "Buffer the cities by 200 km and colour the result by population."

The assistant runs KHGIS commands, and each step is shown. You can undo its changes, and by default it asks
before it opens files or uses the internet. Check its answers against the map. What you send goes to the
provider you chose, so don't use it with private data unless you are allowed to.
[More about the assistant](../user-guide/assistant.md)

## Scripts

Every action in KHGIS is a command, so work can be repeated exactly.

=== "Command line"

    ```sh
    rustgis-cli run --sample \
      --cmd 'gp.run={"tool":"buffer","params":{"input":"Cities","distance":100}}' \
      --cmd 'share.exportMap={"path":"cities.png"}'
    ```

=== "LEE script"

    ```python
    s2 = lee.ImageCollection("sentinel-2").filterDate("2026-01-01", "2026-03-31").limit(6)
    img = s2.median()
    ndvi = img.normalizedDifference("nir", "red").rename("NDVI")
    Map.addLayer(ndvi, {"min": 0, "max": 0.9, "palette": "RdYlGn"}, "NDVI")
    ```

For Google Earth Engine scripts in JavaScript, use
[Earth Engine Code](../user-guide/qgis.md#earth-engine-code).

- [Command line](../cli.md)
- [Python](../python.md)
- [MCP server](../mcp.md), for AI agents
- [Plugins](../plugins.md)

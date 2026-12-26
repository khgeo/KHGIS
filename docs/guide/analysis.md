# Select and analyse

## Select

- **By clicking:** choose the Select tool in the toolbar, then click or drag on the map.
- **By value:** search for `Select By Attributes` with ++ctrl+k++. Write a condition such as
  `continent = 'Asia'` or `pop_max > 1000000`. Fields and operators are there to click.
- **By place:** search for `Select By Location`, to find features near or inside others.

Selected features are outlined on the map and marked in the table. Most tools then work on the selection
only, so clear it when you want the whole layer.

![The attribute table under the map, with 13 of 177 countries selected](../assets/guide/en/table.jpg)

## Run a tool

*Which places are within 100 km of a city?*

1. Click the **Cities** layer.
2. Press ++ctrl+k++, type `buffer` and press ++enter++.
3. Check **Input Features**, set **Distance** to 100 and **Units** to Kilometers.
4. Press **Run**. The result is a new layer, and a message says how many features it has.

![The Buffer tool after a run, with a new Cities_Buffer layer](../assets/guide/en/buffer.jpg)

All tools are in **Processing › Toolbox**. The ones used most:

| Question | Tool |
| --- | --- |
| What is near? | Buffer, Near |
| What is inside my area? | Clip, Count Points in Polygons |
| Where do two things overlap? | Intersect, Union, Erase |
| How do I merge areas by name? | Dissolve |
| How do I bring one layer's values to another? | Spatial Join |
| What is the average height or rainfall of each area? | Zonal Statistics |

**Load Whitebox and GeoLibre tools**, at the top of the toolbox, adds over 1,000 more for terrain, water
and LiDAR. **Processing › History** lists each run and its settings, and **Graphical Modeler** chains tools into one.

## Statistics

**＋ › Statistics** asks a question of a layer or a sheet and answers in words, with a table and a chart.

![A statistical summary of two fields, in words, with a histogram](../assets/guide/en/stats.jpg)

- Not sure which test to use? **Compare Groups** looks at the data and picks one.
- For patterns on the map, use **Moran's I**, **Local Clusters (LISA)** and **Hot Spots**.
- **Send to** puts the result on a layout, in a document, on a slide or on the dashboard.

## Charts

**Chart Gallery** has over 50 kinds, grouped by what they show: distribution, correlation, ranking, parts of a whole,
change and flow. Choose one, set its fields, then **Save** or **Send to**. **For a journal** sets a plain
style for print.

![The Chart Gallery beside the map](../assets/guide/en/chart.jpg)

The [Analysis reference](../user-guide/analysis.md) explains each tool and how it measures.

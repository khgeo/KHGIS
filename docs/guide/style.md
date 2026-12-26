# Style the map

Click a layer, then use **Layer Styling** on the right. The icons down its side are Symbology, Labels,
Diagrams and Information. **Live update** shows each change at once.

## Choose how a layer is drawn

| Your data | Use | Example |
| --- | --- | --- |
| One kind of thing | **Single Symbol** | A river network |
| Kinds, with names | **Categorized** | Land cover, soil, rock |
| An amount for each area, as a rate | **Graduated** | People per km², literacy in percent |
| A count at a place | **Proportional Symbols** | Population of cities |
| Two amounts together | **Bivariate Colors** | Households, and those registered |

![Communes in bivariate colours by two household counts](../assets/screenshots/bivariate.jpg)

!!! tip "Counts and rates"
    Don't fill areas by a count, such as total population. Large areas look important only because they are
    large. Divide by area or by population first, or use proportional symbols.

## Classes and colours

In **Graduated**, choose the field, the method and the number of classes. Five to seven classes are easy to
read.

- **Natural Breaks (Jenks)** follows the groups in the data. It is a good first choice for one map.
- **Round numbers** are better for several maps that readers compare. Type them in the class table. The
  *Atlas of Cambodia* does this: its density classes step at 25, 75, 150, 300, 600 and 1,500 people per km².
- Darker should mean more. For a change up or down, use a ramp with two colours and a pale middle.

**Auto Style** draws a layer from its name, as a topographic map would: roads, rivers, schools, boundaries.

## Labels

Open the **Labels** page, turn labels on and choose the field. Set the size, colour and halo there. Labels
can also come from an [expression](../user-guide/expressions.md), and from a second field for a name in
another language.

## Map themes

A theme remembers which layers are shown and how they are drawn. One map can then serve many pages.

1. Set the layers as you want them.
2. Click the eye in the Layers toolbar, type a name and choose **Add Theme**.
3. Click a theme's name to go back to it. **Replace** updates it.

![The theme list of the Atlas of Cambodia project](../assets/guide/atlas/themes.jpg)

In a print layout, a map frame can follow a theme. This is how a [whole atlas](atlas.md) comes from three
maps.

## Globe and 3D

**View › Map View** changes between a flat map, a globe and a local scene. The buttons on the map tilt it,
and **3D Models** places trees, houses and people.

![The World Atlas on a 3D globe](../assets/guide/en/globe.jpg)

## Drawn and stitched maps

**View › Drawn and Stitched Maps…** remakes the whole map as cross-stitch, a landscape sketch or a storybook map.

![A world map in cross-stitch](../assets/guide/en/cross-stitch.jpg)

[Cartography](../user-guide/cartography.md) and [Maps and basemaps](../user-guide/maps.md) have every
option.

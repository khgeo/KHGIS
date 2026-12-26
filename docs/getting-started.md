# Your first map

In about ten minutes you will open a world map, colour it, ask it a question and save it as a PDF. No
data of your own is needed.

## 1. Open KHGIS

Go to **[khgeo.github.io/KHGIS](https://khgeo.github.io/KHGIS/)** in Chrome, Edge, Firefox or Safari. To
use the desktop program instead, see [Installation](installation.md).

The switch at the top right changes the language between **ខ្មែរ** and **EN**. Other languages are in
**Settings › Language**.

## 2. Open the World Atlas

Press ++ctrl+k++ (++cmd+k++ on a Mac), type `World Atlas` and press ++enter++. This opens a sample project with
four layers: Cities, Rivers, Lakes and Countries.

![The World Atlas sample in KHGIS](assets/guide/en/window.jpg)

Drag the map to move it, and turn the mouse wheel to zoom. Click a country to see its figures.

!!! tip "Command Search finds everything"
    If you can't find a button, press ++ctrl+k++ and type what you want: `buffer`, `globe`, `layout`.

## 3. Colour the countries

1. Click **Countries** in the Layers panel.
2. In **Layer Styling** on the right, choose **Graduated**.
3. Set **Field** to `pop_est`, the population.
4. Set **Classes** to 5, and open **Color ramp** to try other colours.

The map changes as you choose.

## 4. Ask a question

*Which Asian countries have more than 50 million people?*

1. Press ++ctrl+k++, type `Select By Attributes` and press ++enter++.
2. Under **Where**, type:

    ```
    continent = 'Asia' AND pop_est > 50000000
    ```

3. KHGIS checks it as you type and says how many rows match. Press **Apply**.

![Select By Attributes with a valid expression that matches 13 rows](assets/guide/en/select.jpg)

Press ++ctrl+t++ for the attribute table. The 13 countries are outlined on the map.

## 5. Make a page to print

1. Choose **Project › New Print Layout**.
2. The page already has the map, title, legend, north arrow and scale bar. Click one to select it, drag
   it to move it, and change it under **Item Properties**.
3. Choose **Layout › Export as PDF…**.

![A print layout of the world map with a title, legend, north arrow and scale bar](assets/guide/en/layout.jpg)

## 6. Save the project

Press ++ctrl+s++. The project is one `.kgis` file with your maps, styles and layouts, packed to take little space. In the browser it
downloads to your computer, so check that the download finished before you close the page.

## Next

- [Add your own data](guide/data.md)
- [Style the map](guide/style.md)
- [Make an atlas](guide/atlas.md)

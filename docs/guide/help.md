# Questions and shortcuts

## Common questions

**KHGIS doesn't start in the browser.**
It needs WebGPU or WebGL2. Update the browser, and turn on hardware acceleration in its settings.

**The basemap is blank.**
The network or a browser extension may block it. Choose another in the **Basemap** row, or one that KHGIS
draws itself.

**My layer isn't where it should be.**
Check its coordinate system. See [Add data](data.md).

**A tool gave an empty result.**
Look for an old selection: tools use only the selected features. Then check that the two layers overlap.

**The browser is slow or runs out of memory.**
A browser has less memory than the computer. Clip the data to your area, or use the
[desktop program](../installation.md).

**Where did my project go?**
In the browser, **Save** downloads a `.kgis` file to your downloads folder. If KHGIS closed by itself, it
offers to recover unsaved work the next time it opens.

**Can I open older projects?**
Yes. `.rgis` projects still open, and save as `.kgis`. A `.kgis` file is packed (a zip archive), so it is much
smaller and shows no text. `.kgis` files saved before that open as they did; a packed one needs this version of
KHGIS or a later one. To keep a project as plain text, save it under a name ending in `.rgis`.

**Is my data uploaded?**
Files you open are processed on your computer. Web services, the AI Assistant and bridges receive only
what you send them. See [Privacy](../privacy.md).

**I see a message about lost data.**
KHGIS says when a format can't hold everything. [Data loss codes](../user-guide/loss-codes.md) explains each
message.

## Shortcuts

On a Mac, use ++cmd++ for ++ctrl++.

| Keys | Does |
| --- | --- |
| ++ctrl+k++ | Command Search |
| ++ctrl+n++, ++ctrl+o++, ++ctrl+s++ | New, open, save |
| ++ctrl+z++, ++ctrl+y++ | Undo, redo |
| ++ctrl+t++ | Attribute table |
| ++delete++ | Delete the selected features |
| ++esc++ | Cancel the shape being drawn |
| ++f2++ | Rename the layer |

**Settings › Keyboard Shortcuts…** shows them all and lets you change them.

## Get help

Choose **Help › Report a Problem…**, or write on the [issues page](https://github.com/khgeo/KHGIS/issues). Say
what you did, what you expected and what happened, and add a picture.

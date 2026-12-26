<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Views, columns and sorting

## Four views

| View | Key | Good for |
|---|---|---|
| Details | <kbd>Ctrl</kbd>+<kbd>1</kbd> | Sizes, dates and other columns |
| List | <kbd>Ctrl</kbd>+<kbd>2</kbd> | Many names at once |
| Grid | <kbd>Ctrl</kbd>+<kbd>3</kbd> | Pictures |
| Gallery | <kbd>Ctrl</kbd>+<kbd>4</kbd> | Looking at one picture after the other |

The buttons at the bottom right do the same. A right click on empty space has the views too.

<!-- picture: view-gallery | The folder Pictures as a gallery, with one large picture above a strip of thumbnails. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/view-gallery-dark-1156.jxl 1156w, ../../assets/img/view-gallery-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/view-gallery-dark-1156.avif 1156w, ../../assets/img/view-gallery-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/view-gallery-dark-1156.webp 1156w, ../../assets/img/view-gallery-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/view-gallery-dark-1156.png" alt="The folder Pictures as a gallery, with one large picture above a strip of thumbnails." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/view-gallery-light-1156.jxl 1156w, ../../assets/img/view-gallery-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/view-gallery-light-1156.avif 1156w, ../../assets/img/view-gallery-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/view-gallery-light-1156.webp 1156w, ../../assets/img/view-gallery-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/view-gallery-light-1156.png" alt="The folder Pictures as a gallery, with one large picture above a strip of thumbnails." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

usrfm remembers the view of each folder. All other folders use the one from **Settings > Files**. **Forget them** on that page clears what usrfm has remembered. To use one view everywhere, switch off **Remember the view of each folder**.

In the details view, the arrow in front of a folder opens it in place. usrfm makes thumbnails for PNG, JPEG, GIF, WebP, BMP, ICO, TIFF and SVG files.

## Columns

Right click a column title to show or hide columns. Drag a title to move the column, and drag its edge to change the width.

<!-- picture: details | A project folder in the details view with the columns name, type, size, permissions and modified. A folder is open in place. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/details-dark-1156.jxl 1156w, ../../assets/img/details-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/details-dark-1156.avif 1156w, ../../assets/img/details-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/details-dark-1156.webp 1156w, ../../assets/img/details-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/details-dark-1156.png" alt="A project folder in the details view with the columns name, type, size, permissions and modified. A folder is open in place." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/details-light-1156.jxl 1156w, ../../assets/img/details-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/details-light-1156.avif 1156w, ../../assets/img/details-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/details-light-1156.webp 1156w, ../../assets/img/details-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/details-light-1156.png" alt="A project folder in the details view with the columns name, type, size, permissions and modified. A folder is open in place." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

There are twelve:

| Column | What it shows |
|---|---|
| Name | Always there, but you can move it |
| Size | Folders have one too when **Calculate folder sizes** is on |
| Type | Such as "Image" |
| Extension | Such as `png` |
| Modified, Created, Opened | Date and time |
| Items | How many things are in a folder |
| Dimensions | Width and height of a picture |
| Owner, Permissions | Linux and macOS only. Permissions look like `rwxr-xr-x` |
| Link target | Where a link points to |

**Git status** in **Settings > Plugins** adds the column **Git**, and [plugins](../customize/plugins.md) can add more.

## Sorting

Click a column title to sort by it, and again to turn the order around. This changes only the open folder, and usrfm remembers it. Everything else uses the order from **Settings > Files**.

To have one order everywhere, switch off **Remember the order of each folder**. A click on a title then sorts every folder.

## Sizes and types

**Settings > Files** decides how sizes are written: 1 kB as 1000 bytes, 1 KiB as 1024 bytes, or 1 KB as 1024 bytes like Windows does. You can also show all file sizes in one unit.

The type column says "Image", "PNG image" or "PNG file". You can add names of your own for any extension.

## Changes by other programs

The list follows when another program adds, changes or removes files. Some network drives do not report changes. Press <kbd>F5</kbd> there.

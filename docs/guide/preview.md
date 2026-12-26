<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Preview

Press <kbd>Space</kbd> to see the selected file in large. The arrow keys go to the next file, <kbd>Enter</kbd> opens it in its program, and <kbd>Esc</kbd> or <kbd>Space</kbd> closes the preview. If several files are selected, the arrow keys go through those.

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> opens a pane beside the files that shows the same all the time. Drag its edge to change the width, and double click the edge for the usual width. The pane hides itself when the window is too narrow.

<!-- picture: preview-code | The large preview of a Rust file. Keywords, text and numbers have colors. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/preview-code-dark-1156.jxl 1156w, ../assets/img/preview-code-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/preview-code-dark-1156.avif 1156w, ../assets/img/preview-code-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/preview-code-dark-1156.webp 1156w, ../assets/img/preview-code-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/preview-code-dark-1156.png" alt="The large preview of a Rust file. Keywords, text and numbers have colors." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/preview-code-light-1156.jxl 1156w, ../assets/img/preview-code-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/preview-code-light-1156.avif 1156w, ../assets/img/preview-code-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/preview-code-light-1156.webp 1156w, ../assets/img/preview-code-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/preview-code-light-1156.png" alt="The large preview of a Rust file. Keywords, text and numbers have colors." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

| File | What you see |
|---|---|
| Pictures | PNG, JPEG, GIF, WebP, BMP, ICO, TIFF and SVG |
| Text and code | The first 256 kB, with colors for code |
| Markdown | Formatted text. Pictures and links in it are not loaded |
| Folders | The names inside |
| Everything else | The icon and the facts, such as type, size and dates |

There are no previews for files on [servers](servers.md) yet. Previews only read. They run nothing, open no links and load nothing from the internet. [Plugins](../plugins.md) can add previews for more types.

You can switch previews off in **Settings > Plugins**.

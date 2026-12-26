<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Search and the path bar

## Search

Press <kbd>Ctrl</kbd>+<kbd>F</kbd>. The search bar takes the place of the path at the top.

<!-- picture: part-search | The search bar with the word tide. Three results from folders below the home folder. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/part-search-dark-924.jxl 924w, ../assets/img/part-search-dark-1848.jxl 1848w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-search-dark-924.avif 924w, ../assets/img/part-search-dark-1848.avif 1848w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-search-dark-924.webp 924w, ../assets/img/part-search-dark-1848.webp 1848w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-search-dark-924.png" alt="The search bar with the word tide. Three results from folders below the home folder." width="924" height="205" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/part-search-light-924.jxl 924w, ../assets/img/part-search-light-1848.jxl 1848w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-search-light-924.avif 924w, ../assets/img/part-search-light-1848.avif 1848w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-search-light-924.webp 924w, ../assets/img/part-search-light-1848.webp 1848w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-search-light-924.png" alt="The search bar with the word tide. Three results from folders below the home folder." width="924" height="205" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

- **This folder** filters the open folder while you type.
- **Subfolders too** looks for names in everything below it. Results show their path. The list has the first 1000, and the bar says how many there are.

The best match is selected, so <kbd>Enter</kbd> opens it. <kbd>Esc</kbd> closes the search. In the results you can do everything you can do in a folder: rename, copy, preview, or drag files somewhere else.

usrfm searches names and not what is inside files. It keeps no index. It reads the folders when you start the search, so the first results of a very large folder can take a moment.

## Jump to a name

Without opening the search, type the first letters of a name. The selection jumps to it. After a pause of about a second, the next letter starts a new word. The same letter several times goes through all names that start with it. If no name starts with what you type, usrfm takes one that contains it.

## The path bar

Click the empty part of the path, or press <kbd>Ctrl</kbd>+<kbd>L</kbd>. The button at the right copies the path.

These shortcuts work in a typed path:

| Text | Means |
|---|---|
| `~` | Your home folder |
| `$HOME` or `${HOME}` | The same. Every environment variable works |
| `%APPDATA%` | The same on Windows, with the variables of Windows |

Addresses of [servers](servers.md), such as `sftp://mia@example.com`, work there too.

A click on a part of the path goes to that folder. **Settings > Appearance** decides whether the path starts with "Home", your name, `~` or the full path.

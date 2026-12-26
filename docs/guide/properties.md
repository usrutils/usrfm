<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Properties

Press <kbd>Alt</kbd>+<kbd>Enter</kbd>, or choose **Properties** in the right-click menu. It works for one file, for several, and for folders.

<!-- picture: part-properties | The properties of a picture. Its signature says JPEG image, and below are four checksums. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/part-properties-dark-510.jxl 510w, ../../assets/img/part-properties-dark-1020.jxl 1020w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-properties-dark-510.avif 510w, ../../assets/img/part-properties-dark-1020.avif 1020w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-properties-dark-510.webp 510w, ../../assets/img/part-properties-dark-1020.webp 1020w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-properties-dark-510.png" alt="The properties of a picture. Its signature says JPEG image, and below are four checksums." width="510" height="671" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/part-properties-light-510.jxl 510w, ../../assets/img/part-properties-light-1020.jxl 1020w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-properties-light-510.avif 510w, ../../assets/img/part-properties-light-1020.avif 1020w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-properties-light-510.webp 510w, ../../assets/img/part-properties-light-1020.webp 1020w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-properties-light-510.png" alt="The properties of a picture. Its signature says JPEG image, and below are four checksums." width="510" height="671" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

**General** has the type, location, size, dates, and the program that opens the file. If you choose another program, usrfm uses it for all files with this extension. Other programs do not change.

**Permissions** (Linux and macOS) shows who can read, write and run a file, as switches, as text (`rw-r--r--`) and as a number (`644`). For a folder you can apply them to everything inside.

**Content** looks into the file:

- **File signature:** what the first bytes say, no matter what the name is. usrfm warns you when a file that is called `.jpg` is a program.
- **Checksums:** SHA-256, SHA-1, MD5 and CRC32. Paste a checksum from a website to compare it.
- **Pictures:** width, height, colors and format.
- **Text:** lines, encoding and line endings.

**Details** has the disk the file is on and more technical facts.

You can copy all of it as JSON, or save it as a file like `Photo.jpg.properties.json`.

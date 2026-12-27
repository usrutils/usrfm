<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# My PC

My PC is the page that usrfm opens with. <kbd>Alt</kbd>+<kbd>Home</kbd> leads to it from everywhere.

<!-- picture: my-pc | My PC with the time and date, processor, memory, system, one disk, own folders and two pinned folders. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/my-pc-dark-1156.jxl 1156w, ../assets/img/my-pc-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/my-pc-dark-1156.avif 1156w, ../assets/img/my-pc-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/my-pc-dark-1156.webp 1156w, ../assets/img/my-pc-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/my-pc-dark-1156.png" alt="My PC with the time and date, processor, memory, system, one disk, own folders and two pinned folders." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/my-pc-light-1156.jxl 1156w, ../assets/img/my-pc-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/my-pc-light-1156.avif 1156w, ../assets/img/my-pc-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/my-pc-light-1156.webp 1156w, ../assets/img/my-pc-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/my-pc-light-1156.png" alt="My PC with the time and date, processor, memory, system, one disk, own folders and two pinned folders." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

| Part | Name in the settings file |
|---|---|
| Time, date, processor, memory, system, and how long the computer has been running | `overview` |
| Disks and how full they are | `disks` |
| Your folders, such as Documents and Pictures | `personal` |
| [Cloud folders](../customize/sidebar.md#cloud-folders), if there are any | `clouds` |
| Folders you added to the sidebar | `pinned` |
| Folders you opened last | `recent` |
| Files you opened last | `files` |

To hide a part, move the pointer over it and click **Hide**, right click the page, or use **Settings > Start**. In the settings file:

```toml
[computer]
hidden = ["overview", "files"]
```

**Settings > Start** also decides what usrfm opens with: My PC, the last folder, or a folder of your choice.

usrfm keeps the last 50 folders and files in a database on your computer. **Settings > Files** has a switch for that, and **Clear** deletes the list.

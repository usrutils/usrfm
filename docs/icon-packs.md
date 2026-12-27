<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

# Your own icon packs

usrfm can use four kinds of icon packs:

1. [a folder of SVG files](#1-a-folder-of-svg-files)
2. [a folder with a `pack.toml`](#2-a-folder-with-packtoml), which can also have icons for file types
3. [an Iconify set](#3-an-iconify-set)
4. [a Linux icon theme](#4-a-linux-icon-theme)

You choose the pack in the settings under Icons. You can also write it into the settings file:

```toml
[icons]
pack = "custom"
custom = "/home/mia/my-icons"
```

A pack does not need every icon. usrfm takes the missing ones from Phosphor.

## 1. A folder of SVG files

Make a folder and put SVG files into it, named after the icons in [the list below](#names-of-the-icons):

```text
my-icons/
  folder.svg
  file.svg
  home.svg
  music.svg
```

One file is enough to start. Many icon collections use other names for the same thing, so usrfm knows
some of them too. For example, `house.svg` works for `home`. It ignores all other files.

Icons look best when they are square. Others are centered in a square. Convert text in a drawing to
paths, because usrfm does not draw text in icons.

## 2. A folder with pack.toml

Add a text file with the name `pack.toml` to the folder when you want

- to say who made the pack
- several styles, such as line and filled
- icons for certain file types, files or folders
- your own file names

Everything in it is optional. A full example:

```toml
name = "Berries"
author = "Mia"
license = "CC0-1.0"
url = "https://example.org/berries"

# Leave this out and usrfm decides for each icon, see "Colors".
colors = "original"

# The first style is used until you choose another one.
[[styles]]
name = "Line"
folder = "line"

[[styles]]
name = "Filled"
folder = "filled"

# Name of the usrfm icon = file
[icons]
folder = "basket.svg"
home = "bush.svg"

# File extension = file
[extensions]
rs = "crab.svg"
"tar.gz" = "jam.png"

# Exact name of a file or folder = file
[names]
node_modules = "heavy-basket.svg"
Dockerfile = "whale.svg"
```

The folder for it:

```text
berries/
  pack.toml
  crab.svg
  jam.png
  heavy-basket.svg
  whale.svg
  line/
    basket.svg
    bush.svg
  filled/
    basket.svg
    bush.svg
```

- usrfm looks for each file in the folder of the style first, then next to `pack.toml`.
- Icons that are not under `[icons]` are found by their file name, as in a simple folder.
- For extensions, upper and lower case are the same. For names they are different.
- A name wins over an extension, and `tar.gz` wins over `gz`.
- Files must be SVG or PNG and stay inside the pack folder.

usrfm tells you about mistakes, such as a missing file or an unknown word. The rest of the pack still works.

## Names of the icons

| Name | Used for |
| --- | --- |
| `folder` | folders |
| `file` | files of an unknown type |
| `text` | text files and documents |
| `code` | source code |
| `archive` | zip files and other archives |
| `pictures` | picture files, and the Pictures folder |
| `music` | sound files, and the Music folder |
| `videos` | video files, and the Videos folder |
| `documents` | the Documents folder |
| `downloads` | the Downloads folder |
| `desktop` | the Desktop folder |
| `home` | your home folder |
| `computer` | My PC |
| `disk` | built-in disks |
| `usb` | USB sticks and other disks you can remove |
| `back`, `forward`, `up` | the arrows in the title bar |
| `refresh` | read the folder again |
| `settings` | settings |
| `visible`, `hidden` | show or hide hidden files |
| `copy` | copy |
| `terminal` | open a terminal |
| `add` | add something |
| `cut`, `paste`, `rename`, `trash` | the entries of the right-click menu |
| `window` | open a new window |
| `menu` | open a menu |
| `check` | the chosen entry in a list |
| `chevron` | small arrow for lists. Draw it pointing to the right, usrfm turns it |
| `info` | details and notes |
| `lock` | open as root |
| `search` | search |
| `cloud` | the Cloud section, and clouds without a logo |
| `user` | the section with your own folders |
| `nextcloud`, `owncloud`, `dropbox`, `google-drive`, `onedrive`, `icloud`, `box-cloud`, `mega`, `proton-drive`, `seafile` | the logos of cloud services |
| `server`, `star`, `heart`, `work`, `games`, `book`, `camera`, `phone`, `school`, `globe`, `key`, `calendar`, `mail`, `chat`, `art`, `tools`, `money`, `package`, `branch` | folders in the sidebar. usrfm chooses some of them by the name of the folder |

If a pack uses other names for its files, usrfm also looks for these, in this order:

| Icon | Other names |
| --- | --- |
| `add` | `plus`, `add-01`, `plus-sign` |
| `archive` | `file-zip`, `file-archive`, `folder-zip`, `zip`, `box` |
| `art` | `palette`, `color-palette`, `color`, `paint`, `colors`, `paint-board`, `paint-palette`, `platte`, `color-swatch`, `brush`, `paint-brush` |
| `back` | `arrow-left`, `left`, `arrow-back` |
| `book` | `book-open`, `open-book`, `menu-book`, `book-open-01`, `book-2` |
| `box-cloud` | `box-logo`, `box-com` |
| `branch` | `git-branch`, `branches`, `git-merge`, `fork-right`, `source-branch`, `branch-two` |
| `calendar` | `calendar-blank`, `calendar-today`, `calendar-01`, `calendar-month` |
| `camera` | `photo-camera`, `camera-01`, `device-camera` |
| `chat` | `chat-circle`, `message`, `message-circle`, `comment`, `chat-bubble`, `message-01`, `bubble-chat` |
| `check` | `tick`, `checkmark`, `done`, `check-tick` |
| `chevron` | `caret-right`, `chevron-right`, `right`, `arrow-right-s`, `chevron-forward` |
| `code` | `file-code`, `document-code`, `code-file` |
| `computer` | `laptop`, `device-laptop`, `monitor`, `desktop` |
| `copy` | `content-copy`, `duplicate`, `file-copy`, `files` |
| `cut` | `scissors`, `content-cut`, `scissor`, `scissor-01` |
| `desktop` | `monitor`, `device-desktop`, `computer` |
| `disk` | `hard-drive`, `hard-drives`, `hdd`, `drive`, `storage`, `server` |
| `documents` | `file-text`, `document-text`, `file-detail`, `document`, `docs`, `file` |
| `downloads` | `download`, `arrow-download`, `download-simple` |
| `dropbox` | `dropbox-logo` |
| `file` | `document` |
| `forward` | `arrow-right`, `right`, `arrow-forward` |
| `games` | `game-controller`, `gamepad`, `device-gamepad`, `gamepad-2`, `game`, `sports-esports`, `controller`, `game-controller-03`, `xbox-controller`, `game-2`, `joystick`, `game-two` |
| `globe` | `world`, `earth`, `language`, `global`, `public`, `globe-02`, `planet` |
| `google-drive` | `googledrive`, `google-drive-logo` |
| `heart` | `favorite`, `favourite` |
| `hidden` | `eye-slash`, `eye-off`, `eye-closed`, `eye-close`, `visibility-off`, `hide` |
| `home` | `house` |
| `icloud` | `apple-icloud` |
| `info` | `info-circle`, `information-circle`, `information`, `info-box` |
| `key` | `vpn-key`, `key-01`, `key-2` |
| `lock` | `lock-simple`, `lock-closed`, `lock-01`, `lock-on`, `locked`, `padlock`, `lock-alt`, `square-lock-01` |
| `mail` | `envelope`, `email`, `mail-01`, `envelope-simple` |
| `mega` | `megasync` |
| `menu` | `list`, `list-bullets`, `menu-fold` |
| `money` | `wallet`, `payments`, `wallet-01`, `bank`, `coin`, `cash` |
| `music` | `music-notes`, `music-note` |
| `onedrive` | `microsoftonedrive`, `one-drive` |
| `package` | `box`, `cube`, `inventory-2`, `box-3`, `package-2`, `product` |
| `paste` | `clipboard`, `clipboard-paste`, `content-paste`, `clipboard-text`, `copy-paste` |
| `phone` | `device-mobile`, `smartphone`, `mobile`, `smart-phone-01`, `cellphone`, `device-phone`, `iphone` |
| `pictures` | `image`, `photo`, `picture` |
| `proton-drive` | `protondrive` |
| `refresh` | `arrow-clockwise`, `refresh-cw`, `arrow-sync`, `reload` |
| `rename` | `pencil-simple`, `pencil`, `edit`, `pen`, `pencil-edit-01`, `edit-02`, `edit-2`, `write` |
| `school` | `graduation-cap`, `mortarboard`, `hat-graduation`, `graduation`, `academic-cap`, `degree-hat`, `education` |
| `search` | `magnifying-glass`, `search-01`, `magnifier`, `search-2`, `magnify` |
| `server` | `hard-drives`, `dns`, `servers`, `database` |
| `settings` | `gear-six`, `cog`, `gear`, `setting` |
| `star` | `grade` |
| `terminal` | `terminal-window`, `terminal-2`, `command-line`, `console`, `window-terminal`, `terminal-box`, `code-box` |
| `text` | `file-text`, `document-text`, `file-detail`, `document`, `docs`, `file` |
| `tools` | `wrench`, `tool`, `build`, `repair`, `wrench-01`, `spanner`, `hammer` |
| `trash` | `delete`, `delete-bin`, `delete-02`, `bin`, `delete-2`, `trash-2` |
| `up` | `arrow-up`, `arrow-upward` |
| `user` | `person`, `account-circle`, `user-circle`, `user-3` |
| `videos` | `film-strip`, `film`, `video`, `movie` |
| `visible` | `eye`, `visibility`, `show` |
| `window` | `app-window`, `window-new`, `browser`, `browser-window`, `application`, `open-in-new` |
| `work` | `briefcase`, `portfolio`, `bag` |

## 3. An Iconify set

[Iconify](https://icon-sets.iconify.design) has most free icon sets in one format. Each set is a JSON
file. To get one, download the package `@iconify-json/<set>` from npm, for example
[`@iconify-json/solar`](https://www.npmjs.com/package/@iconify-json/solar), and unpack it. Then choose
the unpacked folder or the `icons.json` in it.

usrfm picks the icons it needs by their names. When the set has several styles, such as `folder-bold` and
`folder-outline`, you can choose one in the settings.

Check the license of the set before you share it with others.

## 4. A Linux icon theme

usrfm can use the icon themes of Linux desktops, such as Papirus or Breeze. A theme is a folder with a file
called `index.theme`. Installed themes are in one of these folders:

- `~/.local/share/icons`
- `~/.icons`
- `/usr/share/icons`

A downloaded theme works too, on every system. Choose its folder. Themes can build on other themes. If one of
those is not installed, some icons may be missing. Themes that only have mouse pointers do not work.

Thickness and fill strength cannot be changed for these themes.

## Colors

You choose in the settings what happens to the colors of icons:

| Setting | In the settings file | What it does |
| --- | --- | --- |
| Automatic | `auto` | The pack decides |
| Theme | `theme` | Every icon has one color, which comes from usrfm |
| Original | `original` | Every icon keeps its own colors |

With Automatic, `colors` in `pack.toml` counts. Without it, usrfm looks at each icon:

- An icon with a single black, gray or white color follows the theme, so it can be read on light and dark
  backgrounds. Parts of it may be see-through.
- An icon with any other color, with several grays, a gradient or a picture inside keeps its colors.

Use `currentColor` in an SVG for a color that comes from usrfm. This works for the whole icon, not for a part of a
colorful one. With Theme, a colorful icon becomes a flat shape, so this fits line icons best.

## Limits

- SVG files can have up to 256 kB, PNG files up to 1 MB and 1024 × 1024 pixels.
- An Iconify set can have up to 32 MB.
- Scripts, links to other files and text in SVG files are ignored.

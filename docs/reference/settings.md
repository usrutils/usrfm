<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Settings file

The settings page and `settings.toml` are the same thing. **Settings > Settings file** opens the file, and `usrfm --paths` shows where it is. On Linux that is `~/.config/usrutils/usrfm/settings.toml`.

- usrfm reads the file again when you switch back to its window.
- It only writes what you change on the settings page. Your comments, and keys it does not know, stay.
- A key that is missing has its default. An empty or missing file is fine.
- If there is a mistake in the file, usrfm shows it on the settings page and does not overwrite the file.
- The file can be a link, for example to your dotfiles. usrfm writes through it.

A number outside of its range counts as the nearest allowed one.

## At the top

These come before the first `[table]`.

| Key | Default | Values |
|---|---|---|
| `show_hidden` | `false` | Show hidden files |
| `recent` | `true` | Remember the folders and files you opened last |
| `folder_sizes` | `false` | Add up the content of folders for the size column |
| `view` | `"details"` | `details`, `list`, `grid` or `gallery` |
| `view_per_folder` | `true` | Remember the view of each folder. `view` is for the others |
| `sort_per_folder` | `true` | Remember the order of each folder. The one in `[columns]` is for the others |

## `[appearance]`

| Key | Default | Values |
|---|---|---|
| `theme` | `"system"` | `system`, `light` or `dark` |
| `accent` | usrfm green | A color like `"#8b61e3"` |
| `row_height` | `34` | 26 to 56 |
| `font_size` | `13` | 11 to 18 |
| `animations` | `true` | |
| `home` | `"home"` | How the path of your home folder starts: `home` for "Home", `user` for your name, `tilde` for `~`, `path` for the full path |
| `logo` | `"full"` | At the top left: `full`, `short` for only `#u`, or `none` |

## `[icons]`

| Key | Default | Values |
|---|---|---|
| `pack` | `"ph"` | A pack that comes with usrfm, see below, or `custom` |
| `style` | `"Bold"` | A style of the pack |
| `size` | `20` | 14 to 32 |
| `thickness` | as drawn | 0.5 to 3, for the lines |
| `fill` | as drawn | 0.05 to 0.8, the strength of the second tone |
| `colors` | `"auto"` | `auto`, `theme` or `original` |
| `custom` | | The path of [your own pack](../icon-packs.md), used when `pack` is `custom` |

| `pack` | Name | `style` |
|---|---|---|
| `ph` | Phosphor | `Thin`, `Light`, `Regular`, `Bold`, `Filled`, `Duotone` |
| `boxicons` | Boxicons | `Line`, `Filled` |
| `fluent` | Fluent UI | `Line`, `Filled` |
| `hugeicons` | Hugeicons | `Line` |
| `iconaut` | Iconaut | `Line`, `Duotone`, `Filled` |
| `iconmind` | IconMind | `Thin`, `Regular`, `Bold`, `Thin duotone`, `Duotone`, `Bold duotone` |
| `icon-park-twotone` | IconPark | `Two-tone` |
| `lucide` | Lucide | `Line` |
| `majesticons` | Majesticons | `Line`, `Filled` |
| `material-symbols-light` | Material Symbols Light | `Line`, `Filled` |
| `mingcute` | MingCute | `Line`, `Filled` |
| `pixelarticons` | Pixelarticons | `Pixel` |
| `proicons` | ProIcons | `Line` |
| `qlementine-icons` | Qlementine | `Line` |
| `ri` | Remix Icon | `Line`, `Filled` |
| `tabler` | Tabler | `Line` |

If the pack does not have the style, usrfm takes `Regular` or the first one.

### `[icons.single]`

Another drawing for one icon. The value is the name of another icon, an icon from another pack, or a file:

```toml
[icons.single]
home = "folder"
disk = "lucide:usb"
music = "/home/mia/icons/record.svg"
```

The names are in [the list of icons](../icon-packs.md#names-of-the-icons).

## `[columns]`

| Key | Default | Values |
|---|---|---|
| `sort` | `"name"` | A column |
| `descending` | `false` | Largest first |
| `shown` | `["name", "size", "modified"]` | Columns from left to right |

The columns are `name`, `size`, `kind`, `extension`, `modified`, `created`, `opened`, `items`, `dimensions`, `owner`, `permissions` and `target`. The Git column is `usrfm/git`, and a column of a plugin is `folder/id`. If `name` is missing, it comes first.

### `[columns.widths]`

Widths in pixels, 56 to 600:

```toml
[columns.widths]
size = 110
permissions = 130
```

Defaults: 96 for `size`, `extension`, `items` and `owner`, 120 for `kind`, `dimensions` and `permissions`, 220 for `target`, and 152 for the dates.

## `[sizes]`

| Key | Default | Values |
|---|---|---|
| `units` | `"decimal"` | `decimal`: 1 kB is 1000 bytes. `binary`: 1 KiB is 1024 bytes. `windows`: 1 KB is 1024 bytes |
| `unit` | `"auto"` | `auto`, `bytes`, `kilo`, `mega` or `giga`. For files only |

## `[types]`

| Key | Default | Values |
|---|---|---|
| `style` | `"simple"` | `simple`: "Image". `detailed`: "PNG image". `extension`: "PNG file" |

### `[types.names]`

Your own names by extension, in lower case:

```toml
[types.names]
peltontheme = "Pelton theme"
gpx = "Bike tour"
```

## `[computer]`

| Key | Default | Values |
|---|---|---|
| `hidden` | `[]` | Hidden parts of [My PC](../guide/my-pc.md): `overview`, `disks`, `personal`, `pinned`, `recent`, `files` |

## `[sidebar]`

| Key | Default | Values |
|---|---|---|
| `sections` | `["personal", "disks"]` | Order of the built-in sections. With numbers like `100-personal` they sort together with your categories |
| `collapsed` | `[]` | Closed sections |
| `hidden` | `[]` | Hidden sections and entries |
| `order` | `[]` | Paths of folders and disks, in your order |

Your own entries are files, see [Sidebar](../customize/sidebar.md).

## `[start]`

| Key | Default | Values |
|---|---|---|
| `page` | `"my-pc"` | `my-pc`, `last-folder` or `folder` |
| `folder` | | The folder to open when `page` is `folder` |
| `keep_ready` | `true` | Linux only: stay running after the last window, see [Memory and start time](memory.md) |
| `at_login` | `false` | Linux only: start in the background when you log in |

## `[open]`

| Key | Default | Values |
|---|---|---|
| `single_click` | `false` | Open with one click |
| `tabs_in_front` | `false` | Show a new tab at once, instead of opening it in the background |
| `terminal` | `[]` | The command for "Open in terminal", such as `["kitty", "--single-instance"]`. Empty: usrfm finds one |

Without a command, usrfm on Linux tries the variable `TERMINAL`, `xdg-terminal-exec`, the terminal chosen in KDE, and then common terminals.

### `[open.programs]`

Programs by extension, without the dot. All other files open in the default program of your system.

```toml
[open.programs]
md = ["zed"]
svg = ["inkscape"]
```

## `[keymap]`

| Key | Default | Values |
|---|---|---|
| `preset` | `"usrfm"` | `usrfm`, `windows`, `macos` or `vim` |

`[keymap.keys]` has your own shortcuts, see [Keys](../customize/keys.md).

## `[preview]`

| Key | Default | Values |
|---|---|---|
| `pane` | `false` | Show the pane beside the files |
| `width` | `320` | 220 to 800 |

## `[wormhole]`

| Key | Default | Values |
|---|---|---|
| `asked` | `false` | You have chosen the servers |
| `mailbox` | public server | Like `"ws://wormhole.example.org:4000/v1"` |
| `relay` | public server | Like `"wormhole.example.org:4001"` |

## `[plugins]`

| Key | Default | Values |
|---|---|---|
| `on` | `[]` | Folder names of plugins that are on, and `usrfm/git-status` |
| `off` | `[]` | Parts of usrfm that are off: `previews`, `archives`, `wormhole` |

## Example

```toml
show_hidden = true
view = "grid"

[appearance]
theme = "dark"
accent = "#8b61e3"
row_height = 30

[icons]
pack = "lucide"

[columns]
shown = ["name", "kind", "size", "permissions", "modified"]

[start]
page = "last-folder"

[keymap]
preset = "vim"
```

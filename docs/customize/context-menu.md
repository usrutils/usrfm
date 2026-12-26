<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Right-click menu

Every entry of the right-click menu can be changed, moved or removed, also the ones that come with usrfm. You can add your own.

<!-- picture: part-menu-editor | The editor for the right-click menu in the settings. Every entry has buttons to move, change and remove it. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/part-menu-editor-dark-727.jxl 727w, ../assets/img/part-menu-editor-dark-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-menu-editor-dark-727.avif 727w, ../assets/img/part-menu-editor-dark-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-menu-editor-dark-727.webp 727w, ../assets/img/part-menu-editor-dark-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-menu-editor-dark-727.png" alt="The editor for the right-click menu in the settings. Every entry has buttons to move, change and remove it." width="727" height="505" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/part-menu-editor-light-727.jxl 727w, ../assets/img/part-menu-editor-light-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-menu-editor-light-727.avif 727w, ../assets/img/part-menu-editor-light-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-menu-editor-light-727.webp 727w, ../assets/img/part-menu-editor-light-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-menu-editor-light-727.png" alt="The editor for the right-click menu in the settings. Every entry has buttons to move, change and remove it." width="727" height="505" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

**Settings > Right-click menu** has an editor for this. Drag entries to move them. **Add entry** makes a new one, either with a built-in action or with a command.

## The files behind it

Each entry is a file in the folder `context-menu` next to `settings.toml`. Folders are submenus. A number at the start of a name sets the order and is not shown:

```text
context-menu/
  05-New/
    10-folder.toml
    20-text-file.toml
  10-open.toml
  30-separator.toml
  40-copy-absolute-path.toml
```

usrfm fills the folder once. If you delete an entry, it does not come back. When a new version of usrfm has new entries, it adds only those.

### An entry that runs a command

This one makes images half as large with ImageMagick. Save it as `context-menu/Images/10-resize.toml`:

```toml
name = "Resize to 50 %"
command = ["magick", "mogrify", "-resize", "50%", "{paths}"]
icon = "pictures"
show_for = "files"
extensions = ["png", "jpg"]
```

This one opens the folder in an editor:

```toml
name = "Open in Zed"
command = ["zed", "{dir}"]
icon = "code"
show_for = "empty"
```

| Key | |
|---|---|
| `command` | The program and its arguments, each in quotes |
| `action` | A built-in action from [the list below](#built-in-actions). An entry has a `command` or an `action`, not both |
| `name` | Without it, usrfm uses the name of the file |
| `icon` | One of the [icon names](../icon-packs.md#names-of-the-icons) |
| `show_for` | When the entry is shown, see below. Default: `any` |
| `extensions` | Only for files with these extensions |

usrfm does not accept other keys. An entry with a mistake is shown in gray with the reason.

### Placeholders

| Text | Becomes |
|---|---|
| `{path}` | The first selected file or folder |
| `{paths}` | Everything selected, each as its own argument. It has to stand alone in its quotes |
| `{dir}` | The open folder |

Without a selection, `{path}` and `{paths}` are the open folder. The command starts in the open folder.

No shell reads the command. Names with spaces or quotes are safe, but `*`, `|` and `$HOME` do not work. If you need them, use a script.

### When an entry is shown

| `show_for` | |
|---|---|
| `any` | Always |
| `selection` | Something is selected |
| `files` | Only files are selected |
| `folders` | Only folders are selected, or nothing, which means the open folder |
| `empty` | Nothing is selected |

On a [server](../guide/servers.md), the menu has no commands, no scripts, and no actions that need a file on your computer.

### Scripts

An executable file in the folder is an entry too. It gets the selected paths as arguments, and its name without the extension is the name of the entry. On Windows this works with `.bat`, `.cmd`, `.exe` and `.ps1`.

Save this as `context-menu/60-Count lines.sh` and make it executable with `chmod +x`:

```sh
#!/bin/sh
wc -l "$@" > line-counts.txt
```

## Built-in actions

| `action` | What it does |
|---|---|
| `open` | Opens the selection |
| `open-in-new-tab` | Opens the folder in a new tab |
| `open-in-new-window` | Opens the folder in a second window |
| `open-in-terminal` | Opens your terminal in the folder |
| `open-as-root` | Opens the folder in a window with all rights. Linux only. The system asks for your password |
| `preview` | Shows the file in large |
| `toggle-preview-pane` | Shows or hides the pane beside the files |
| `cut`, `copy`, `paste` | As with the keys |
| `rename`, `trash` | As with the keys |
| `copy-absolute-path` | Copies the whole path, one line for each file |
| `copy-relative-path` | Copies the path as seen from the open folder |
| `copy-name` | Copies the name |
| `new-folder`, `new-text-file`, `new-markdown-file` | Makes one and lets you type its name |
| `new-document`, `new-spreadsheet`, `new-presentation` | Makes an empty OpenDocument file |
| `extract-here`, `extract-to-folder`, `extract-to` | Extracts [archives](../guide/archives.md) |
| `compress` | Makes an archive |
| `send-with-wormhole`, `receive-with-wormhole` | [Wormhole](../guide/wormhole.md) |
| `add-to-sidebar` | Adds the folder to the [sidebar](sidebar.md) |
| `select-all` | Selects everything |
| `toggle-hidden` | Shows or hides hidden files |
| `refresh` | Reads the folder again |
| `properties` | Opens the [properties](../guide/properties.md) |
| `separator` | A line between two groups |

In the name of `extract-to-folder`, `{archive}` becomes the name of the archive.

## Limits

Submenus can go five levels deep. The menu shows up to 200 entries, and a file can have up to 64 KiB.

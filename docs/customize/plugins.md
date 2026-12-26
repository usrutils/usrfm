<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

# Plugins

A plugin is a program that talks to usrfm over its input and output, in any language. It can add

- **actions** to the right-click menu
- **columns** to the details view
- **previews** for files that usrfm cannot show

<!-- picture: part-plugins | The plugins page of the settings. At the top are four parts of usrfm with switches, below them the plugin Checksum files. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/part-plugins-dark-727.jxl 727w, ../../assets/img/part-plugins-dark-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-plugins-dark-727.avif 727w, ../../assets/img/part-plugins-dark-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-plugins-dark-727.webp 727w, ../../assets/img/part-plugins-dark-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-plugins-dark-727.png" alt="The plugins page of the settings. At the top are four parts of usrfm with switches, below them the plugin Checksum files." width="727" height="540" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/part-plugins-light-727.jxl 727w, ../../assets/img/part-plugins-light-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-plugins-light-727.avif 727w, ../../assets/img/part-plugins-light-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-plugins-light-727.webp 727w, ../../assets/img/part-plugins-light-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-plugins-light-727.png" alt="The plugins page of the settings. At the top are four parts of usrfm with switches, below them the plugin Checksum files." width="727" height="540" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

The source code of usrfm has two in the folder `examples/plugins` that you can use as they are: `git-status` and `checksum-file`. Both need Python 3, and the first one needs Git. It is a smaller version of the Git column that comes with usrfm.

## Install one

1. Copy the folder of the plugin into the `plugins` folder next to `settings.toml`. **Settings > Plugins** opens it.
2. Press **Reload** there and switch the plugin on.

New plugins are off, so that a copied folder does not run anything by itself. usrfm asks no further questions: a plugin that is on can do everything you can do on your computer.

The settings file lists the plugins that are on by the names of their folders:

```toml
[plugins]
on = ["git-status"]
```

## Parts of usrfm

**Settings > Plugins** also has switches for parts of usrfm itself:

| Part | In the settings file | |
|---|---|---|
| Previews | `off = ["previews"]` | On at first. While it is off, previews of plugins are not shown either |
| Archives | `off = ["archives"]` | On at first |
| Wormhole | `off = ["wormhole"]` | On at first |
| Git status | `on = ["usrfm/git-status"]` | Off at first. Adds the column **Git** |

A part that is off has no menu entries, shortcuts, columns or settings, and a transfer that is running stops. Its settings stay in the file for when you switch it on again. These parts belong to the program and do not use the protocol below.

## A complete example

This plugin has one of each: it shows how large a `.gz` file is when it is unpacked, previews the text in it, and unpacks it. Make a folder `gz` with two files.

`plugin.toml`:

```toml
name = "Gzip"
version = "1.0"
description = "Looks into .gz files and unpacks them."
author = "Mia"
command = ["python3", "main.py"]

[[actions]]
id = "unpack"
name = "Unpack here"
icon = "archive"
show_for = "files"
extensions = ["gz"]

[[columns]]
id = "size"
title = "Unpacked"
align = "right"
sort = "number"

[[previews]]
extensions = ["gz"]
```

`main.py`:

```python
import gzip, json, os, shutil, sys

def size(path):
    if not path.endswith(".gz"):
        return None
    with open(path, "rb") as file:
        file.seek(-4, os.SEEK_END)
        count = int.from_bytes(file.read(4), "little")
    return {"text": f"{count:,} B", "sort": count}

def handle(method, params):
    if method == "hello":
        return {"protocol": 1}
    if method == "column":
        return {"values": [size(path) for path in params["paths"]]}
    if method == "preview":
        with gzip.open(params["path"], "rt", errors="replace") as file:
            return {"text": file.read(100_000)}
    if method == "action":
        made = [path[:-3] for path in params["paths"]]
        for path, new in zip(params["paths"], made):
            with gzip.open(path) as source, open(new, "xb") as target:
                shutil.copyfileobj(source, target)
        return {"select": made}

sys.stdin.reconfigure(encoding="utf-8")
for line in sys.stdin:
    request = json.loads(line)
    try:
        answer = {"result": handle(request["method"], request["params"])}
    except Exception as error:
        answer = {"error": str(error)}
    print(json.dumps({"id": request["id"], **answer}), flush=True)
```

`flush=True` matters: without it, Python keeps the answer back and usrfm waits for nothing.

You can try a plugin without usrfm. Give it one request and look at the answer:

```sh
echo '{"id": 1, "method": "column", "params": {"column": "size", "paths": ["/home/mia/a.gz"]}}' | python3 main.py
```

## plugin.toml

usrfm refuses a file with a key it does not know and shows the line on the settings page.

| Key | Meaning |
|---|---|
| `name` | Required |
| `command` | Required. The program and its arguments. It starts in the folder of the plugin. `./run.sh` is a file in that folder, a name without a slash is an installed program |
| `version`, `author`, `description` | One line each |
| `homepage` | Starts with `https://` |

Ids and the name of the folder can have letters, digits, `-`, `_` and `.`. The folder cannot be called `usrfm`. Keep them once people use the plugin, because their settings use them as `folder/id`.

### `[[actions]]`

| Key | Meaning |
|---|---|
| `id`, `name` | Required |
| `icon` | A name from [the list of icons](../icon-packs.md#names-of-the-icons) |
| `show_for` | `any` (default), `selection`, `files`, `folders` or `empty`, as in the files of the right-click menu |
| `extensions` | Only for files with these extensions |
| `key` | Such as `ctrl-alt-g`. usrfm ignores it if a command has it already |

More than three actions for a selection go into the submenu **Plugins**. To change a key, write it into the settings file:

```toml
[keymap.keys]
"gz/unpack" = ["ctrl-alt-u"]
```

### `[[columns]]`

| Key | Meaning |
|---|---|
| `id`, `title` | Required |
| `width` | In pixels, 56 to 600. Default: 120 |
| `align` | `left` (default) or `right` |
| `sort` | `text` (default) or `number` |
| `cache` | `true` (default): usrfm keeps a value until the file changes. `false`: it asks again whenever it reads the folder or its window gets the focus, for values such as a Git state |

The column is shown when someone switches the plugin on. A right click on the column titles hides it, and so does **Settings > Files**. <kbd>F5</kbd> asks for all values again.

### `[[previews]]`

| Key | Meaning |
|---|---|
| `extensions` | Required, such as `["epub", "tar.gz"]` |
| `replace` | `true`: comes before the preview of usrfm. `false` (default): only when usrfm has none |

### `[[places]]`

Coming: folders that a plugin adds to the sidebar. usrfm accepts the table and ignores it for now. The method names `list`, `read` and `write` are reserved for it.

## Protocol

usrfm writes one JSON object per line to the input of the program and reads one per line from its output. Text is UTF-8.

```json
{"id": 2, "method": "column", "params": {"column": "size", "paths": ["/home/mia/a.gz"]}}
```

The answer has the same `id`, and either a `result` or an `error` with a text for people:

```json
{"id": 2, "result": {"values": ["12 B"]}}
{"id": 2, "error": "This file is damaged"}
```

usrfm sends the next request after the answer to the last one, so a loop that reads a line and writes a line is enough. Actions come first, then previews, then columns. Write nothing else to the output. What you write to stderr appears in the log on the settings page.

### `hello`

The first request after every start:

```json
{"protocol": 1, "usrfm": "1-rw"}
```

The result is `{"protocol": 1}`. usrfm does not use a plugin that names another version.

### `action`

```json
{"action": "unpack", "paths": ["/home/mia/a.gz"], "dir": "/home/mia"}
```

`paths` is the selection and can be empty, `dir` is the open folder. Everything in the result is optional, and so is the result itself:

| Key | What usrfm does |
|---|---|
| `message` | Shows a text below the files |
| `open` | Opens a folder |
| `select` | Reads the folder again and selects these files |
| `refresh` | `true`: reads the folder and the columns again |
| `ask` | Asks a question |

Paths can be relative to `dir`. usrfm ignores `open`, `select` and `refresh` when the person has gone to another folder in the meantime.

A question has a text field, or a list if there are `choices`:

```json
{"ask": {"text": "Name of the new file?", "value": "photos.pdf"}}
{"ask": {"text": "Paper size?", "choices": ["A4", "Letter"]}}
```

usrfm then sends the same `action` again with `"answer": "A4"`. It sends nothing when the person cancels.

### `column`

```json
{"column": "size", "paths": ["/home/mia/a.gz", "/home/mia/b.txt"]}
```

`paths` has up to 100 files and folders. usrfm asks for the rows on screen, and for all others only when the list is sorted by this column. The result has one value for each path, in the same order:

```json
{"values": [{"text": "1.5 kB", "sort": 1500}, null]}
```

A value is a text, a number, `null` for nothing, or a `text` with what it is sorted by.

### `preview`

```json
{"path": "/home/mia/a.gz", "folder": "/home/mia/.cache/usrutils/usrfm/plugins/01a2/7"}
```

The result has one of these:

| Key | Shown as |
|---|---|
| `text` | Text, with colors when `language` is a file extension such as `"rs"` |
| `markdown` | Formatted text |
| `image` | A picture that the plugin wrote into `folder`: PNG, JPEG, WebP, GIF or SVG, up to 50 MiB and 60 megapixels. usrfm deletes the folder later |

`{}` means that there is no preview.

### File names that are not Unicode

Linux allows file names that are not valid UTF-8, and JSON does not. usrfm never sends a changed name, because it could belong to another file. Such files have no plugin values and previews, and an action that includes one is refused with a message.

## Start, end and limits

usrfm starts the program with the first request and keeps it running. It closes the input after five minutes without a request, and gives the program one second to end. It ends the program and everything it started at once when the plugin is switched off or loaded again, when someone stops an action, and when usrfm closes. If usrfm crashes, the input closes too, so end when there is nothing more to read.

| Limit | |
|---|---|
| `hello` | 10 seconds |
| `column` | 10 seconds |
| `preview` | 20 seconds |
| `action` | 10 minutes |
| One line of output | 4 MiB |

A plugin breaks when it takes longer, writes something that is not an answer, or ends without one. usrfm then ends it and starts it again with the next request. After three times in ten minutes, or when the program cannot start at all, it stays off until you press **Reload**, switch it off and on, or start usrfm again. An `error` in an answer does not count.

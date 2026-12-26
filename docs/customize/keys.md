<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Keys

usrfm has four sets of shortcuts. Choose one in **Settings > Keymap**:

| Preset | Like |
|---|---|
| usrfm | Its own keys, the same on every system |
| Windows | Windows Explorer |
| macOS | Finder. <kbd>Enter</kbd> renames instead of opening |
| Vim | `h` `j` `k` `l`, `g g`, `d d`, `y y` and others |

<!-- picture: part-keys | The keymap page of the settings with the preset Vim. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/part-keys-dark-727.jxl 727w, ../../assets/img/part-keys-dark-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-keys-dark-727.avif 727w, ../../assets/img/part-keys-dark-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-keys-dark-727.webp 727w, ../../assets/img/part-keys-dark-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-keys-dark-727.png" alt="The keymap page of the settings with the preset Vim." width="727" height="500" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/part-keys-light-727.jxl 727w, ../../assets/img/part-keys-light-1454.jxl 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-keys-light-727.avif 727w, ../../assets/img/part-keys-light-1454.avif 1454w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-keys-light-727.webp 727w, ../../assets/img/part-keys-light-1454.webp 1454w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-keys-light-727.png" alt="The keymap page of the settings with the preset Vim." width="727" height="500" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

To change a shortcut, click it on that page and press the new keys. usrfm tells you when another command already has them. A command can have several shortcuts, or none.

On a Mac, the usrfm preset uses <kbd>Cmd</kbd> in place of <kbd>Ctrl</kbd>. On other systems, the macOS preset uses <kbd>Ctrl</kbd> in place of <kbd>Cmd</kbd> wherever that key is free.

## In the settings file

```toml
[keymap]
preset = "vim"

[keymap.keys]
search = ["ctrl-f", "f3"]
terminal = ["shift-enter"]
new-folder = ["g n"]
wormhole-send = []
```

A line under `[keymap.keys]` replaces all keys the preset has for that command. An empty list means no shortcut. `g n` is a sequence: first `g`, then `n`.

Write the modifiers as `ctrl`, `alt`, `shift` and `cmd`, joined with `-`. Named keys are `enter`, `space`, `escape`, `tab`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `menu` and `f1` to `f35`. All other keys are the character itself.

A shortcut of a [plugin](plugins.md) has the name of its folder in front:

```toml
[keymap.keys]
"gz/unpack" = ["ctrl-alt-u"]
```

A plain letter without a modifier stops you from [jumping to names](../guide/search.md#jump-to-a-name) with that letter.

## All commands

"same" means that the preset has the same keys as usrfm.

### Go to

| Command | Name in the file | usrfm | Windows | macOS | Vim |
|---|---|---|---|---|---|
| Back | `back` | `alt-left` | `alt-left` or `backspace` | `cmd-[` | `ctrl-o` or `alt-left` |
| Forward | `forward` | `alt-right` | same | `cmd-]` | `ctrl-i` or `alt-right` |
| Parent folder | `up` | `alt-up` or `backspace` | `alt-up` | `cmd-up` | `-` or `alt-up` or `backspace` |
| My PC | `my-pc` | `alt-home` | same | `cmd-shift-c` | same |
| Edit address | `address` | `ctrl-l` or `f6` | `alt-d` or `ctrl-l` or `f4` | `cmd-shift-g` | `:` or `ctrl-l` or `f6` |
| Search | `search` | `ctrl-f` or `f3` | same | `cmd-f` | `/` or `ctrl-f` |
| Refresh | `refresh` | `f5` or `ctrl-r` | same | `cmd-r` | same |

### Files

| Command | Name in the file | usrfm | Windows | macOS | Vim |
|---|---|---|---|---|---|
| Open | `open` | `enter` | same | `cmd-down` or `cmd-o` | `enter` or `o` |
| Open in terminal | `terminal` | `ctrl-alt-t` | same | same | same |
| New window | `new-window` | `ctrl-n` | same | `cmd-n` | same |
| Preview | `preview` | `space` | same | `space` or `cmd-y` | same |
| Open the menu | `menu` | `menu` or `shift-f10` | same | `ctrl-enter` | same |
| Copy absolute path | `copy-path` | `ctrl-shift-c` | same | `cmd-alt-c` | `y p` or `ctrl-shift-c` |
| Copy relative path | `copy-relative-path` | `ctrl-alt-c` | same | `cmd-alt-shift-c` | `y r` or `ctrl-alt-c` |
| Properties | `properties` | `alt-enter` | same | `cmd-i` | same |
| Send with Wormhole | `wormhole-send` | `ctrl-shift-s` | same | `cmd-shift-s` | same |
| Receive with Wormhole | `wormhole-receive` | `ctrl-shift-r` | same | `cmd-shift-r` | same |
| Copy | `copy` | `ctrl-c` | same | `cmd-c` | `y y` or `ctrl-c` |
| Cut | `cut` | `ctrl-x` | same | `cmd-x` | `x` or `ctrl-x` |
| Paste | `paste` | `ctrl-v` | same | `cmd-v` | `p` or `ctrl-v` |
| Rename | `rename` | `f2` | same | `enter` or `f2` | `r` or `f2` |
| Move to trash | `trash` | `delete` | same | `cmd-backspace` or `delete` | `d d` or `delete` |
| New folder | `new-folder` | `ctrl-shift-n` | same | `cmd-shift-n` | same |
| Undo | `undo` | `ctrl-z` | same | `cmd-z` | `u` or `ctrl-z` |

### Select

| Command | Name in the file | usrfm | Windows | macOS | Vim |
|---|---|---|---|---|---|
| Select up | `select-up` | `up` | same | same | `k` or `up` |
| Select down | `select-down` | `down` | same | same | `j` or `down` |
| Select left | `select-left` | `left` | same | same | `h` or `left` |
| Select right | `select-right` | `right` | same | same | `l` or `right` |
| Select first | `select-first` | `home` | same | `alt-up` or `home` | `g g` or `home` |
| Select last | `select-last` | `end` | same | `alt-down` or `end` | `shift-g` or `end` |
| Extend selection up | `extend-up` | `shift-up` | same | same | `shift-k` or `shift-up` |
| Extend selection down | `extend-down` | `shift-down` | same | same | `shift-j` or `shift-down` |
| Extend selection left | `extend-left` | `shift-left` | same | same | `shift-h` or `shift-left` |
| Extend selection right | `extend-right` | `shift-right` | same | same | `shift-l` or `shift-right` |
| Extend selection to first | `extend-first` | `shift-home` | same | `alt-shift-up` or `shift-home` | same |
| Extend selection to last | `extend-last` | `shift-end` | same | `alt-shift-down` or `shift-end` | same |
| Select all | `select-all` | `ctrl-a` | same | `cmd-a` | same |
| Select nothing | `select-none` | `escape` | same | `cmd-alt-a` or `escape` | same |

### View

| Command | Name in the file | usrfm | Windows | macOS | Vim |
|---|---|---|---|---|---|
| Details | `view-details` | `ctrl-1` | `ctrl-shift-6` or `ctrl-1` | `cmd-2` | same |
| List | `view-list` | `ctrl-2` | `ctrl-shift-5` or `ctrl-2` | `cmd-3` | same |
| Grid | `view-grid` | `ctrl-3` | `ctrl-shift-2` or `ctrl-3` | `cmd-1` | same |
| Gallery | `view-gallery` | `ctrl-4` | `ctrl-shift-1` or `ctrl-4` | `cmd-4` | same |
| Show preview pane | `preview-pane` | `ctrl-shift-p` | same | `cmd-shift-p` | same |
| Show hidden files | `hidden` | `ctrl-h` | same | `cmd-shift-.` | `z h` or `ctrl-h` |

### Settings

| Command | Name in the file | usrfm | Windows | macOS | Vim |
|---|---|---|---|---|---|
| Open settings | `settings` | `ctrl-,` | same | `cmd-,` | same |
| Save settings | `save-settings` | `ctrl-s` | same | `cmd-s` | same |

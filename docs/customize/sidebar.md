<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Sidebar

The sidebar has your personal folders, your cloud folders, your disks, and what you add to it.

- **Add a folder:** drag it onto the sidebar, or right click it and choose **Add to sidebar**.
- **Add a server:** right click empty space in the sidebar and choose **New > Server…**. [Servers](../guide/servers.md) explains the rest.
- **Add a category:** right click empty space in the sidebar and choose **New > Category**.
- **Change the order:** drag entries and sections. A right click has **Move up** and **Move down**.
- **Hide something:** right click it and choose **Hide from sidebar**. **Show hidden entries** brings it back.
- **Close a section:** click its title.

**Settings > Sidebar** does the same on one page.

<!-- picture: settings-sidebar | The settings page of the sidebar with the category Work, which has two folders. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/settings-sidebar-dark-1156.jxl 1156w, ../assets/img/settings-sidebar-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/settings-sidebar-dark-1156.avif 1156w, ../assets/img/settings-sidebar-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/settings-sidebar-dark-1156.webp 1156w, ../assets/img/settings-sidebar-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/settings-sidebar-dark-1156.png" alt="The settings page of the sidebar with the category Work, which has two folders." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/settings-sidebar-light-1156.jxl 1156w, ../assets/img/settings-sidebar-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/settings-sidebar-light-1156.avif 1156w, ../assets/img/settings-sidebar-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/settings-sidebar-light-1156.webp 1156w, ../assets/img/settings-sidebar-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/settings-sidebar-light-1156.png" alt="The settings page of the sidebar with the category Work, which has two folders." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

## Cloud folders

usrfm finds the folders that cloud programs keep in sync, and shows them under **Cloud**. The section is only there when it finds one. <kbd>F5</kbd> looks again.

| Found by the settings of the program | Found when it is mounted or in its usual place |
|---|---|
| Nextcloud and ownCloud | Everything in `~/Library/CloudStorage` on macOS, such as Google Drive |
| Dropbox | iCloud Drive on macOS and Windows |
| OneDrive on Windows, and with the program [onedrive](https://github.com/abraunegg/onedrive) on Linux | Accounts from the settings of GNOME, once they are open |
| Seafile | rclone on Linux |
| | MEGA, pCloud, and on Windows Proton Drive and Box |

usrfm only reads where the folder is. It does not sign in anywhere and does not sync by itself, so the program of the service still has to run.

A folder that is missing can be added by hand, and there is an icon for every service in this table except rclone and pCloud.

## The files behind it

Everything you add is a file in the folder `sidebar` next to `settings.toml`. A folder in there is a category, and a `.toml` file is an entry:

```text
sidebar/
  10-Work/
    category.toml
    10-projects.toml
    20-mountains.toml
  20-downloads-disk.toml
```

A number at the start of a name sets the order and is not shown. usrfm leaves room between the numbers, so that a new entry fits in without renaming the others.

### An entry

```toml
name = "Projects"
path = "~/Projects"
icon = "code"
color = "blue"
```

| Key | |
|---|---|
| `path` | Required. A whole path, or one that starts with `~`. A [server](../guide/servers.md#the-file-in-the-sidebar) has a `url` instead |
| `name` | Without it, usrfm uses the name of the file: `10-projects.toml` is shown as "projects" |
| `icon` | One of the [icon names](../icon-packs.md#names-of-the-icons). Without it, usrfm chooses one that fits the folder |
| `color` | `accent`, `blue`, `violet`, `pink`, `red`, `orange` or `yellow` |

### category.toml

This file is optional. It gives a category another name than its folder, or an icon:

```toml
name = "Work"
icon = "code"
```

usrfm shows an entry with a mistake in it and says what is wrong. The sidebar shows up to 200 entries.

## Order of the sections

The order of your own categories comes from their numbers. The built-in sections have numbers in the settings file, so you can sort them in between:

```toml
[sidebar]
sections = ["100-personal", "200-clouds", "300-disks"]
```

A category called `150-Work` is then between your folders and the clouds.

<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Versions

usrfm has its own version numbers. One looks like this:

```
13.1-rwx
```

The number says which code it is. The letters say how far you can trust it.

## The number

- **13** is the release. It goes up by one when a new release is worth it, and that is a decision, not a calculation.
- **.1** is the first fix to that release. Fixes count up by themselves: 13.1, 13.2, 13.3. A release without a fix is just 13.

A higher number is always newer, so 13.10 is newer than 13.9. A number never tells you that something will stop working. If a release changes how usrfm behaves, its release notes say so.

## The letters

They work like the permissions of a file: more letters, more allowed.

| Letters | Meaning | Use it for |
|---|---|---|
| `r` | Early test | Having a look. Not with files you need |
| `rw` | Late test | Daily use, if you have a backup |
| `rwx` | Finished | Everything |

The letters are always there, also on finished releases.

Code that has proven itself can get more letters and then keeps its number: 13.1-rw becomes 13.1-rwx. Changed code always gets a new number.

## An example

| Version | What happened |
|---|---|
| `13-r` | The first test build of release 13 |
| `13.1-rw` | A bug was fixed, and it is good enough for daily use |
| `13.1-rwx` | The same code, now finished |
| `13.2-rwx` | A fix |
| `14-r` | The first test build of the next release |

usrfm starts with `1-rw`.

## The exact build

`usrfm --version` and Settings > About also show the commit it was built from:

```
13.1-rwx@a1b2c3d
```

Please copy this into bug reports.

## Where it is written

| Place | Form | Why |
|---|---|---|
| Program, Git tags, downloads | `13.1-rwx` | |
| Packages for pacman, apt and dnf | `13.1rwx` | A hyphen has another meaning there |
| `Cargo.toml` | `13.1.0-rwx` | Cargo needs three numbers. The last one is always 0 |

All three forms sort in the right order: first by number, then `r`, `rw`, `rwx`.

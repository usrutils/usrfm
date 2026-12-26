<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Build and contribute

## Build

You need the current stable [Rust](https://rustup.rs) and the [system packages for GPUI](https://gpui.rs/get-started).

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run            # opens My PC
cargo run -- /etc    # opens another folder
```

The first build compiles GPUI and takes a while. The libraries are compiled with optimization in debug builds too, because GPUI is slow without it.

Before you send a change:

```sh
cargo fmt
cargo clippy
cargo test
```

## Send a change

Open an [issue](https://github.com/usrutils/usrfm/issues) first if the change is large. Commits need a sign-off:

```sh
git commit -s
```

With it you confirm the [Developer Certificate of Origin](https://developercertificate.org): the work is yours, or you have the right to pass it on.

Every file says who owns it and which license it has, in the way of [REUSE](https://reuse.software).

## This website

It is made with [Zensical](https://zensical.org). The pages are Markdown files in `docs/`, and the first page is `overrides/home.html`.

```sh
python3 -m venv .venv
.venv/bin/pip install zensical
.venv/bin/zensical serve
```

Pictures are made with `tools/site-pictures.py`. It turns a screenshot into JPEG XL, AVIF, WebP and PNG, in two sizes, and writes the code for the pages.

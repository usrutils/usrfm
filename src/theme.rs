// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Colors for light and dark mode. Views use these names, never raw values.

use gpui::{Rgba, Window, WindowAppearance, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
    pub background: Rgba,
    pub sidebar: Rgba,
    pub hover: Rgba,
    pub selected: Rgba,
    pub border: Rgba,
    pub track: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
}

impl Theme {
    pub fn of(window: &Window) -> Self {
        match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    fn dark() -> Self {
        Self {
            background: rgb(0x0c0c0c),
            sidebar: rgb(0x141414),
            hover: rgb(0x1c1c1c),
            selected: rgb(0x16321e),
            border: rgb(0x262626),
            track: rgb(0x2e2e2e),
            text: rgb(0xe8e8e8),
            muted: rgb(0xa0a0a0),
            accent: rgb(0x3fd15f),
            danger: rgb(0xff7a6e),
        }
    }

    fn light() -> Self {
        Self {
            background: rgb(0xffffff),
            sidebar: rgb(0xf6f6f6),
            hover: rgb(0xeeeeee),
            selected: rgb(0xd7efdd),
            border: rgb(0xe2e2e2),
            track: rgb(0xdcdcdc),
            text: rgb(0x0c0c0c),
            muted: rgb(0x595959),
            accent: rgb(0x007a2b),
            danger: rgb(0xb3261e),
        }
    }
}

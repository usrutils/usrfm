// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Colors and fonts. Views use these names, never raw values.

use std::borrow::Cow;
use std::cell::Cell;

use gpui::{App, Rgba, Window, WindowAppearance, rgb};

use crate::highlight::Token;
use crate::icon::Icon;
use crate::settings::{Appearance, ThemeChoice};

/// Text.
pub const SANS: &str = "DejaVu Sans";
/// Numbers, paths and headings.
pub const MONO: &str = "Hack";

pub fn load_fonts(cx: &App) -> gpui::Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/DejaVuSans.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Hack-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Hack-Bold.ttf")),
    ])
}

thread_local! {
    // The interface runs on one thread; every view can ask for the theme without the settings.
    static CHOICE: Cell<(ThemeChoice, Option<Rgba>)> = const { Cell::new((ThemeChoice::System, None)) };
}

/// Reads `#rrggbb`.
pub fn color(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(rgb)
}

/// Applies the settings to every `Theme::of` from now on.
pub fn choose(look: &Appearance) {
    let accent = look.accent.as_deref().and_then(color);
    CHOICE.set((look.theme, accent));
}

/// Names of the colors that a user can give to something.
pub const COLORS: [&str; 7] = [
    "accent", "blue", "violet", "pink", "red", "orange", "yellow",
];

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// Title bar and sidebar.
    pub frame: Rgba,
    /// The page, one step above the frame.
    pub panel: Rgba,
    /// Tiles on the page.
    pub raised: Rgba,
    pub hover: Rgba,
    pub selected: Rgba,
    pub border: Rgba,
    /// Empty part of meters and sliders.
    pub track: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    // File types. Same lightness, so none stands out.
    violet: Rgba,
    pink: Rgba,
    orange: Rgba,
    yellow: Rgba,
    blue: Rgba,
}

impl Theme {
    pub fn of(window: &Window) -> Self {
        let (choice, accent) = CHOICE.get();
        let dark = match choice {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let mut theme = if dark { Self::dark() } else { Self::light() };
        if let Some(accent) = accent {
            theme.accent = accent;
            theme.selected = theme.panel.blend(Rgba { a: 0.25, ..accent });
        }
        theme
    }

    /// Without the settings.
    #[cfg(test)]
    pub fn plain(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// The accent when none is chosen.
    pub fn usrfm_green(dark: bool) -> Rgba {
        if dark { Self::dark() } else { Self::light() }.accent
    }

    fn dark() -> Self {
        Self {
            dark: true,
            frame: rgb(0x0c0c0c),
            panel: rgb(0x151515),
            raised: rgb(0x1e1e1e),
            hover: rgb(0x272727),
            selected: rgb(0x1b3a24),
            border: rgb(0x2a2a2a),
            track: rgb(0x343434),
            text: rgb(0xe8e8e8),
            muted: rgb(0xa3a3a3),
            accent: rgb(0x3fd15f),
            danger: rgb(0xff7a6e),
            violet: rgb(0xbca1ed),
            pink: rgb(0xea91bc),
            orange: rgb(0xec9c63),
            yellow: rgb(0xdcc363),
            blue: rgb(0x73baea),
        }
    }

    fn light() -> Self {
        Self {
            dark: false,
            frame: rgb(0xebebeb),
            panel: rgb(0xfcfcfc),
            raised: rgb(0xf1f1f1),
            hover: rgb(0xe4e4e4),
            selected: rgb(0xcfeed7),
            border: rgb(0xd9d9d9),
            track: rgb(0xd2d2d2),
            text: rgb(0x0c0c0c),
            muted: rgb(0x565656),
            accent: rgb(0x007a2b),
            danger: rgb(0xb3261e),
            violet: rgb(0x724aab),
            pink: rgb(0xa13170),
            orange: rgb(0x9e511e),
            yellow: rgb(0x7f6612),
            blue: rgb(0x0068a5),
        }
    }

    /// The color of a part of source code. Does not depend on the chosen accent.
    pub fn of_code(&self, token: Token) -> Rgba {
        match token {
            Token::Comment => self.muted,
            Token::Text => Self::usrfm_green(self.dark),
            Token::Number => self.orange,
            Token::Keyword => self.violet,
            Token::Name => self.blue,
            Token::Type => self.yellow,
        }
    }

    /// A color by its name in files.
    pub fn named(&self, name: &str) -> Option<Rgba> {
        Some(match name {
            "accent" => self.accent,
            "blue" => self.blue,
            "violet" => self.violet,
            "pink" => self.pink,
            "red" => self.danger,
            "orange" => self.orange,
            "yellow" => self.yellow,
            _ => return None,
        })
    }

    /// The color of a folder or file type.
    pub fn of_icon(&self, icon: Icon) -> Rgba {
        match icon {
            Icon::Folder | Icon::Home => self.accent,
            Icon::Pictures => self.violet,
            Icon::Music => self.pink,
            Icon::Videos => self.orange,
            Icon::Archive | Icon::Downloads => self.yellow,
            Icon::Code | Icon::Documents | Icon::Desktop => self.blue,
            icon if icon.is_cloud() => self.blue,
            _ => self.muted,
        }
    }
}

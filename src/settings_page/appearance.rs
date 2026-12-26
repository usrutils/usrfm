// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Theme, accent color and sizes.

use gpui::{AnyElement, Context, Div, div, prelude::*, px};

use super::fields::Field;
use super::slider::Slider;
use crate::explorer::Explorer;
use crate::settings::{Appearance, HomeName, Logo, ThemeChoice};
use crate::theme::{Theme, color};
use crate::widgets::{action_button, keyboard, setting, setting_row, settings_panel, wide_setting};

/// Equally light, with a contrast of at least 4 on the dark and on the light page.
const ACCENTS: [(&str, &str); 7] = [
    ("Teal", "#068888"),
    ("Blue", "#0d7dd4"),
    ("Violet", "#8b61e3"),
    ("Pink", "#cf4491"),
    ("Orange", "#c25e13"),
    ("Gold", "#9b7405"),
    ("Gray", "#7a7a7a"),
];

impl Explorer {
    pub(super) fn appearance_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let look = &self.settings.appearance;
        let choice = self.choice(
            &[
                ("System", ThemeChoice::System),
                ("Light", ThemeChoice::Light),
                ("Dark", ThemeChoice::Dark),
            ],
            look.theme,
            |settings, theme| settings.appearance.theme = theme,
            theme,
            cx,
        );
        let home = self.choice(
            &[
                ("Home", HomeName::Home),
                ("Username", HomeName::User),
                ("~", HomeName::Tilde),
                ("Full path", HomeName::Path),
            ],
            look.home,
            |settings, home| settings.appearance.home = home,
            theme,
            cx,
        );
        let logo = self.choice(
            &[
                ("#usrfm", Logo::Full),
                ("#u", Logo::Short),
                ("None", Logo::None),
            ],
            look.logo,
            |settings, logo| settings.appearance.logo = logo,
            theme,
            cx,
        );
        let changed = *look != Appearance::default();
        let reset =
            action_button("Reset appearance", false, changed, theme).when(changed, |button| {
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.change(|settings| settings.appearance = Appearance::default(), cx);
                }))
            });
        let rows = vec![
            wide_setting(
                "Theme",
                "System follows your desktop",
                choice,
                narrow,
                theme,
            )
            .into_any_element(),
            wide_setting(
                "Accent color",
                "For what is selected or active",
                self.accents(theme, cx),
                narrow,
                theme,
            )
            .into_any_element(),
            self.slider(Slider::RowHeight, look.row_height, narrow, theme, cx)
                .into_any_element(),
            self.slider(Slider::FontSize, look.font_size, narrow, theme, cx)
                .into_any_element(),
            wide_setting(
                "Home folder in the address bar",
                "How a path inside your home folder starts",
                home,
                narrow,
                theme,
            )
            .into_any_element(),
            setting("Logo", "At the top left of the window", theme)
                .child(logo)
                .into_any_element(),
            setting(
                "Animations",
                "Short movements when something changes",
                theme,
            )
            .child(self.toggle(
                "animations",
                |settings| &mut settings.appearance.animations,
                theme,
                cx,
            ))
            .into_any_element(),
            setting_row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child("Other accent colors work too, written like #8b61e3."),
                )
                .child(reset)
                .into_any_element(),
        ];
        vec![
            self.preview(narrow, theme).into_any_element(),
            settings_panel(rows, theme).into_any_element(),
        ]
    }

    fn accents(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let current = self.settings.appearance.accent.as_deref();
        let green = Theme::usrfm_green(theme.dark);
        let swatches = std::iter::once(("usrfm green", None))
            .chain(ACCENTS.map(|(name, hex)| (name, Some(hex))))
            .map(|(name, hex)| {
                let chosen = current == hex;
                let swatch = div()
                    .id(name)
                    .debug_selector(|| format!("accent {name}"))
                    .size(px(26.))
                    .flex_none()
                    .p(px(3.))
                    .rounded(px(5.))
                    .bg(theme.raised)
                    .border_2()
                    .border_color(if chosen { theme.text } else { theme.raised })
                    .cursor_pointer()
                    .when(!chosen, |swatch| {
                        swatch.hover(|swatch| swatch.border_color(theme.track))
                    })
                    .child(
                        div()
                            .size_full()
                            .rounded(px(2.))
                            .bg(hex.and_then(color).unwrap_or(green)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let accent = hex.map(String::from);
                        this.change(|settings| settings.appearance.accent = accent, cx);
                    }));
                keyboard(swatch, theme)
            });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(div().flex().gap(px(2.)).children(swatches))
            .child(self.field(Field::Accent, theme, cx).w(px(88.)))
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What usrfm is, which version, and where to find more.

use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, Image, Window, div, img, prelude::*, px,
};

use crate::explorer::{Explorer, Page, svg_image, usrfm_logo};
use crate::format;
use crate::report;
use crate::theme::Theme;
use crate::widgets::{
    action_button, button, keyboard, mono, setting, setting_label, setting_row, settings_panel,
    window_glyph,
};

static ORG_ON_DARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    svg_image(include_bytes!(
        "../../assets/logo/usrutils-lockup-on-dark.svg"
    ))
});
static ORG_ON_LIGHT: LazyLock<Arc<Image>> = LazyLock::new(|| {
    svg_image(include_bytes!(
        "../../assets/logo/usrutils-lockup-on-light.svg"
    ))
});

const LINKS: [(&str, &str, &str); 5] = [
    ("Website", "fm.usrutils.org", env!("CARGO_PKG_HOMEPAGE")),
    ("usrutils", "usrutils.org", "https://usrutils.org"),
    (
        "GitHub",
        "github.com/usrutils/usrfm",
        env!("CARGO_PKG_REPOSITORY"),
    ),
    (
        "Report a problem",
        "github.com/usrutils/usrfm/issues",
        concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
    ),
    (
        "License",
        "EUPL 1.2",
        concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE"),
    ),
];

impl Explorer {
    pub(super) fn about(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let copy = if self.settings_view.copied {
            "Copied"
        } else {
            "Copy"
        };
        let head = div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(img(Arc::clone(usrfm_logo(theme))).h(px(50.)).w(px(185.)))
            .child(
                div().flex().items_center().gap(px(24.)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            mono(format!("Version {}", report::version()))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            div()
                                .text_color(theme.muted)
                                .child("The same file manager on Linux, macOS and Windows."),
                        ),
                ),
            );
        let details = report::details(&self.settings, window, cx);
        report::remember(&details);
        let text = report::as_text(&details);
        let copy = keyboard(button(copy, theme).w(px(76.)), theme).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                this.show_copied(cx);
            },
        ));
        let facts = details.into_iter().map(|(name, value)| {
            div()
                .flex()
                .gap(px(16.))
                .line_height(px(22.))
                .child(
                    div()
                        .w(px(90.))
                        .flex_none()
                        .text_color(theme.muted)
                        .child(name),
                )
                .child(mono(value).flex_1().min_w_0())
        });
        let facts = div().p(px(16.)).flex().flex_col().children(facts);
        let mut help = vec![
            setting("This computer", "Helps when you report a problem", theme)
                .child(copy)
                .into_any_element(),
            facts.into_any_element(),
        ];
        if let Some(paths) = &self.paths {
            let dir = report::folder(&paths.state);
            let count = report::reports(&dir).len();
            let note = match count {
                0 => "None yet. When usrfm crashes, it writes one here and sends nothing.".into(),
                _ => format!(
                    "{} on this computer. usrfm sends nothing.",
                    format::count(count, "report", "reports")
                ),
            };
            let open = action_button("Open folder", false, count > 0, theme);
            help.push(
                setting("Crash reports", note, theme)
                    .child(open.when(count > 0, |button| {
                        button.on_click(cx.listener(move |this, _, _, cx| {
                            this.go(Page::Folder(dir.clone()), cx);
                        }))
                    }))
                    .into_any_element(),
            );
        }
        let last = LINKS.len() - 1;
        let mut ix = 0;
        let links = LINKS.map(|(name, text, url)| {
            let (is_first, is_last) = (ix == 0, ix == last);
            ix += 1;
            let row = setting_row()
                .id(name)
                // The highlight has the corners of the card.
                .when(is_first, |row| row.rounded_t(px(12.)))
                .when(is_last, |row| row.rounded_b(px(12.)))
                .debug_selector(|| format!("link {name}"))
                .cursor_pointer()
                .hover(|row| row.bg(theme.hover))
                .child(setting_label(name, text, theme.muted))
                // An arrow that leaves its box.
                .child(window_glyph("M3 9L9 3M4.5 3H9V7.5", theme.muted))
                .on_click(move |_, _, cx| cx.open_url(url));
            keyboard(row, theme).into_any_element()
        });
        let logo = if theme.dark {
            &ORG_ON_DARK
        } else {
            &ORG_ON_LIGHT
        };
        let org = div()
            .p(px(24.))
            .flex()
            .items_center()
            .gap(px(24.))
            .child(img(Arc::clone(logo)).h(px(40.)).w(px(166.)).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(theme.muted)
                    .line_height(px(20.))
                    .child("usrfm is part of usrutils, together with vetctl and odfs."),
            );
        vec![
            settings_panel(vec![head.into_any_element()], theme).into_any_element(),
            settings_panel(links.into(), theme).into_any_element(),
            settings_panel(help, theme).into_any_element(),
            settings_panel(vec![org.into_any_element()], theme).into_any_element(),
        ]
    }
}

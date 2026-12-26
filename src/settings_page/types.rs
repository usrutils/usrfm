// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Names of file types.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::fields::{Field, split_extensions};
use crate::explorer::Explorer;
use crate::settings::TypeNames;
use crate::theme::Theme;
use crate::widgets::{action_button, button, keyboard, mono, setting, setting_row, wide_setting};

impl Explorer {
    fn new_type(&self) -> Option<(Vec<String>, String)> {
        let extensions = split_extensions(self.field_text(Field::TypeExtensions));
        let name = self.field_text(Field::TypeName).trim().to_string();
        (!extensions.is_empty() && !name.is_empty()).then_some((extensions, name))
    }

    pub(super) fn add_type(&mut self, cx: &mut Context<Self>) {
        let Some((extensions, name)) = self.new_type() else {
            return;
        };
        self.change(
            |settings| {
                for extension in extensions {
                    settings.types.names.insert(extension, name.clone());
                }
            },
            cx,
        );
        self.clear_field(Field::TypeExtensions, cx);
        self.clear_field(Field::TypeName, cx);
    }

    pub(super) fn type_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let styles = self.choice(
            &[
                ("Image", TypeNames::Simple),
                ("PNG image", TypeNames::Detailed),
                ("PNG file", TypeNames::Extension),
            ],
            self.settings.types.style,
            |settings, style| settings.types.style = style,
            theme,
            cx,
        );
        let mut rows = vec![
            wide_setting(
                "File types",
                "What the Type column says",
                styles,
                narrow,
                theme,
            )
            .into_any_element(),
            setting(
                "Your own names",
                "For types that usrfm does not know, or that you call something else.",
                theme,
            )
            .into_any_element(),
        ];
        let word = |text: &'static str| div().flex_none().text_color(theme.muted).child(text);
        for (extension, name) in &self.settings.types.names {
            let key = extension.clone();
            let remove = button("Remove", theme)
                .debug_selector(|| format!("remove type {extension}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(|settings| drop(settings.types.names.remove(&key)), cx);
                }));
            let row = setting_row()
                .gap(px(12.))
                .child(mono(format!(".{extension}")).w(px(110.)).truncate())
                .child(word("is called"))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .child(keyboard(remove, theme));
            rows.push(row.into_any_element());
        }
        let ready = self.new_type().is_some();
        let add = action_button("Add name", true, ready, theme).when(ready, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.add_type(cx)))
        });
        let row = setting_row()
            .gap(px(12.))
            .child(word("Call"))
            .child(
                self.field(Field::TypeExtensions, theme, cx)
                    .w(px(110.))
                    .flex_none(),
            )
            .child(word("files"))
            .child(self.field(Field::TypeName, theme, cx).flex_1().min_w_0())
            .child(add);
        rows.push(row.into_any_element());
        rows
    }
}

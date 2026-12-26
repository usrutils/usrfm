// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The window with everything about a file, a folder or a selection.

mod attributes;
mod checksum;
mod content;
mod count;
mod facts;
mod mount;
mod page;
mod permissions;
mod report;
mod signature;
mod system;
mod view;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, Bounds, SharedString, TitlebarOptions, WeakEntity, WindowBounds, WindowDecorations,
    WindowOptions, point, prelude::*, px, size,
};

use crate::explorer::Explorer;
use crate::icon::{Icon, IconSet};
use crate::settings;
use crate::thumbs::Thumbs;

use page::Properties;

/// What a window needs to know when it opens.
#[derive(Clone)]
pub struct Start {
    pub paths: Vec<PathBuf>,
    /// The folder that is open. When it was opened through a link, the folder is meant.
    pub is_open_folder: bool,
    pub icons: Rc<IconSet>,
    pub thumbs: Option<Thumbs>,
    /// For the dialog that asks where to save.
    pub places: Vec<(SharedString, PathBuf, Icon)>,
    pub show_hidden: bool,
    pub font_size: f32,
    pub programs: Programs,
}

/// The programs for file types in the settings.
#[derive(Clone)]
pub struct Programs {
    /// Keeps the settings of its window up to date. It may be closed already.
    pub explorer: WeakEntity<Explorer>,
    pub file: Option<PathBuf>,
}

impl Programs {
    fn get(&self, extension: &str, cx: &App) -> Option<Vec<String>> {
        if let Some(explorer) = self.explorer.upgrade() {
            let programs = &explorer.read(cx).settings.open.programs;
            return programs.get(extension).cloned();
        }
        let settings = settings::load(self.file.as_ref()?).ok()?;
        settings.open.programs.get(extension).cloned()
    }

    /// None: the default program of the system.
    fn set(
        &self,
        extension: &str,
        command: Option<Vec<String>>,
        cx: &mut App,
    ) -> Result<(), String> {
        let change = |settings: &mut settings::Settings| {
            let programs = &mut settings.open.programs;
            match &command {
                Some(command) => programs.insert(extension.into(), command.clone()),
                None => programs.remove(extension),
            };
        };
        if let Some(explorer) = self.explorer.upgrade() {
            return explorer.update(cx, |explorer, cx| {
                explorer.change_now(change, cx);
                explorer.settings_error.clone().map_or(Ok(()), Err)
            });
        }
        let Some(file) = &self.file else {
            return Err("there is no settings file".into());
        };
        let mut settings = settings::load(file)?;
        change(&mut settings);
        settings::save(file, &settings).map_err(|error| error.to_string())
    }
}

pub fn open(start: Start, cx: &mut App) {
    let title = match &start.paths[..] {
        [] => return,
        [path] => name_of(path),
        paths => format!("{} items", paths.len()),
    };
    let bounds = Bounds::centered(None, size(px(544.), px(704.)), cx);
    let window = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(440.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{title} – Properties").into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(16.))),
            }),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("org.usrutils.usrfm".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Properties::new(start, window, cx)),
    );
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            eprintln!("usrfm: cannot open the properties: {error:#}");
        }
    })
    .detach();
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

#[cfg(test)]
#[path = "properties/tests.rs"]
mod tests;

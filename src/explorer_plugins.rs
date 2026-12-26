// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What plugins add to the window: entries of the menu, values of columns, and previews.

use std::cell::RefCell;
use std::time::SystemTime;

use gpui::{Animation, AnimationExt, Div, pulsating_between};
use serde_json::json;
use smol::channel::Sender;
use smol::future;

use super::*;
use crate::custom_menu;
use crate::git_status;
use crate::menu::Item;
use crate::parts::{self, Part};
use crate::plugin_question::{Answered, PluginQuestion};
use crate::plugins::{
    self, BATCH, ColumnAnswer, ColumnInfo, Kind, Plugin, PluginColumn, Plugins, PreviewAnswer,
    Problem, Request, RunPlugin, Values, Wishes, as_text, read_answer, read_values,
};
use crate::preview::{self, Body, Event, Loaded};
use crate::settings::Column;
use crate::widgets::{button, window_glyph};

/// More actions than this go into a submenu.
const IN_MENU: usize = 3;
/// Quick scrolling passes without questions.
const SETTLE: Duration = Duration::from_millis(40);
/// Shorter actions do not show up.
const SHOW_AFTER: Duration = Duration::from_millis(400);
const SHOW_NOTE: Duration = Duration::from_secs(8);
const MAX_NOTE: usize = 300;
/// Larger pictures cost too much memory to show.
const MAX_PICTURE: u64 = 50 * 1024 * 1024;
const MAX_PIXELS: u64 = 60_000_000;

/// A file, and when it was changed.
type Asked = (PathBuf, Option<SystemTime>);

pub struct PluginParts {
    pub(super) host: Entity<Plugins>,
    _events: [Subscription; 2],
    values: Rc<RefCell<Values>>,
    /// Rows that were drawn last.
    on_screen: Range<usize>,
    /// The read of the folder that `round` belongs to.
    seen: Option<usize>,
    round: u64,
    /// One question at a time for each column.
    asking: HashMap<PluginColumn, Task<()>>,
    /// Columns whose values are all known, with the round and the number of entries then.
    complete: HashMap<PluginColumn, (u64, usize)>,
    running: Vec<Running>,
    note: Option<SharedString>,
    question: Option<(Entity<PluginQuestion>, Subscription)>,
    count: usize,
    /// A dialog with the focus is gone.
    lost_focus: bool,
}

/// Who answers a question about a column.
enum Source {
    Plugin(Request),
    Git(Vec<PathBuf>),
}

/// An action that waits for its answer.
struct Running {
    id: usize,
    request: usize,
    plugin: String,
    title: SharedString,
    is_long: bool,
    _task: Task<()>,
}

/// What an action was started with.
#[derive(Clone)]
struct Call {
    plugin: String,
    action: String,
    title: SharedString,
    paths: Vec<PathBuf>,
    dir: PathBuf,
}

impl PluginParts {
    pub(super) fn new(
        paths: Option<&Paths>,
        window: &mut Window,
        cx: &mut Context<Explorer>,
    ) -> Self {
        let host = Plugins::of(paths, cx);
        let events = cx.subscribe_in(&host, window, |this, _, event, _, cx| match event {
            plugins::Event::Changed => {
                bind_keys(&this.settings.keymap, cx);
                this.filter();
                cx.notify();
            }
            plugins::Event::GaveUp(text) => this.report(text.clone(), cx),
        });
        let changes = cx.observe(&host, |_, _, cx| cx.notify());
        Self {
            values: host.read(cx).values.clone(),
            host,
            _events: [events, changes],
            on_screen: 0..0,
            seen: None,
            round: 0,
            asking: HashMap::new(),
            complete: HashMap::new(),
            running: Vec::new(),
            note: None,
            question: None,
            count: 0,
            lost_focus: false,
        }
    }

    /// Another page opens. Dropping the questions takes them back.
    pub(super) fn leave(&mut self) {
        self.asking.clear();
        self.complete.clear();
        self.on_screen = 0..0;
        self.values.borrow_mut().tidy();
    }

    pub(super) fn dialog(&self) -> Option<Entity<PluginQuestion>> {
        self.question.as_ref().map(|(dialog, _)| dialog.clone())
    }
}

impl Explorer {
    pub fn plugin_host(&self) -> Entity<Plugins> {
        self.plugins.host.clone()
    }

    /// Uses what the settings say.
    pub(super) fn switch_plugins(&mut self, cx: &mut Context<Self>) {
        parts::choose(&self.settings.plugins);
        bind_keys(&self.settings.keymap, cx);
        self.end_switched_off();
        self.plugins.asking.clear();
        self.plugins.seen = None;
        self.filter();
        let on = self.settings.plugins.on.clone();
        let host = self.plugins.host.clone();
        host.update(cx, |host, cx| host.set_on(&on, cx));
    }

    /// Ends what belongs to parts that are off now. Their settings and data stay.
    fn end_switched_off(&mut self) {
        // Dropping the dialog cancels the transfer.
        if !parts::is_on(Part::Wormhole) && self.wormhole.take().is_some() {
            // It may have asked for a folder.
            self.path_dialog = None;
            self.path_answer = None;
            self.plugins.lost_focus = true;
        }
        // Dropping it stops the job, which removes its unfinished files.
        if !parts::is_on(Part::Archives) && self.archive.take().is_some() {
            self.path_dialog = None;
            self.path_answer = None;
            self.plugins.lost_focus = true;
        }
        if !parts::is_on(Part::Previews) && self.drop_look() {
            self.plugins.lost_focus = true;
        }
        if !parts::is_on(Part::GitStatus) {
            self.plugins.values.borrow_mut().forget_plugin(parts::OWNER);
        }
    }

    /// The files get the focus of a dialog that was closed by `end_switched_off`.
    pub(super) fn focus_after_switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.plugins.lost_focus) {
            window.focus(&self.focus, cx);
        }
    }

    /// Picks up new and changed plugins. What other programs did can also change values.
    pub(super) fn look_for_plugins(&mut self, cx: &mut Context<Self>) {
        self.plugins.seen = None;
        self.plugins.host.update(cx, |host, cx| host.look(cx));
    }

    // Columns

    pub(super) fn plugin_value(&self, column: PluginColumn, entry: &Entry) -> String {
        let values = self.plugins.values.borrow();
        values.text(column, &entry.path).to_string()
    }

    pub(super) fn compare_by_plugin(
        &self,
        column: PluginColumn,
        a: &Entry,
        b: &Entry,
    ) -> std::cmp::Ordering {
        let values = self.plugins.values.borrow();
        values.compare(column, &a.path, &b.path)
    }

    /// The user wants everything in this folder to be read again.
    pub(super) fn forget_plugin_values(&mut self) {
        let paths = self.entries.iter().map(|entry| &entry.path);
        self.plugins.values.borrow_mut().forget(paths);
        self.plugins.complete.clear();
        self.plugins.seen = None;
    }

    /// `rows` are about to be drawn. Starts to ask for what is missing in them.
    pub(super) fn ask_for_columns(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        self.plugins.on_screen = rows;
        if self.view != View::Details {
            return;
        }
        let columns = &self.settings.columns;
        let mut wanted: Vec<ColumnInfo> = Vec::new();
        for column in columns.visible().into_iter().chain([self.order.0]) {
            if let Column::Plugin(column) = column
                && let Some(info) = plugins::column(column)
                && !wanted.contains(&info)
            {
                wanted.push(info);
            }
        }
        if wanted.is_empty() {
            return;
        }
        if self.plugins.seen != Some(self.read) {
            self.plugins.seen = Some(self.read);
            self.plugins.round = self.plugins.values.borrow_mut().next_round();
        }
        for info in wanted {
            if self.plugins.asking.contains_key(&info.column)
                || !(info.column.plugin() == parts::OWNER
                    || self.plugins.host.read(cx).is_ready(info.column.plugin()))
                || (self.missing_on_screen(&info).is_empty() && !self.needs_all(&info))
            {
                continue;
            }
            let task = self.ask_column(info, cx);
            self.plugins.asking.insert(info.column, task);
        }
    }

    fn missing(&self, info: &ColumnInfo, rows: Range<usize>) -> Vec<Asked> {
        let values = self.plugins.values.borrow();
        let rows = rows.start.min(self.shown.len())..rows.end.min(self.shown.len());
        let entries = self.shown[rows].iter().map(|&ix| &self.entries[ix]);
        let round = self.plugins.round;
        let is_own = info.column.plugin() == parts::OWNER;
        entries
            .filter(|entry| values.is_missing(info, &entry.path, entry.modified, round))
            .filter(|entry| is_own || as_text(&entry.path).is_some())
            .map(|entry| (entry.path.clone(), entry.modified))
            .collect()
    }

    fn missing_on_screen(&self, info: &ColumnInfo) -> Vec<Asked> {
        self.missing(info, self.plugins.on_screen.clone())
    }

    /// Sorting needs the values of all rows.
    fn needs_all(&self, info: &ColumnInfo) -> bool {
        let now = (self.plugins.round, self.entries.len());
        self.order.0 == Column::Plugin(info.column)
            && self.plugins.complete.get(&info.column) != Some(&now)
    }

    fn ask_column(&mut self, info: ColumnInfo, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            // What is not on screen, with the state it belongs to.
            let mut rest = None;
            loop {
                let next = this.update(cx, |this, cx| this.next_rows(&info, &mut rest, cx));
                let Ok(Some((asked, round, source))) = next else {
                    break;
                };
                let count = asked.len();
                let values = match source {
                    Source::Plugin(request) => {
                        let answer = request.answer.recv().await;
                        let answer = answer.unwrap_or(Err(Problem::Stopped));
                        answer.and_then(|answer| read_values(answer, count))
                    }
                    Source::Git(paths) => {
                        let states = cx.background_spawn(git_status::read(paths)).await;
                        let text = |state: &'static str| ColumnAnswer::Text(state.into());
                        let states = states.map_err(|git_status::Failed| Problem::Stopped);
                        states.map(|all| all.into_iter().map(|one| one.map(text)).collect())
                    }
                };
                let shown = this.update(cx, |this, cx| {
                    if let Err(problem @ Problem::Refused(_)) = &values {
                        let host = this.plugins.host.clone();
                        host.update(cx, |host, _| host.note(info.column.plugin(), problem));
                    }
                    let mut known = this.plugins.values.borrow_mut();
                    known.store(&info, asked, values.ok(), round);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                // This is the task itself, so it must not be dropped here.
                if let Some(task) = this.plugins.asking.remove(&info.column) {
                    task.detach();
                }
                if this.order.0 == Column::Plugin(info.column) {
                    let now = (this.plugins.round, this.entries.len());
                    this.plugins.complete.insert(info.column, now);
                    this.filter();
                }
                cx.notify();
            })
            .ok();
        })
    }

    /// The next question: first about the rows on screen, then about the others if they are
    /// needed. None when there is nothing left to ask.
    fn next_rows(
        &mut self,
        info: &ColumnInfo,
        rest: &mut Option<((u64, usize), Vec<Asked>)>,
        cx: &mut Context<Self>,
    ) -> Option<(Vec<Asked>, u64, Source)> {
        let is_own = info.column.plugin() == parts::OWNER;
        // Git reads the whole folder anyway.
        let batch = if is_own { usize::MAX } else { BATCH };
        let mut asked = self.missing_on_screen(info);
        asked.truncate(batch);
        if asked.is_empty() && self.needs_all(info) {
            let now = (self.plugins.round, self.entries.len());
            if rest.as_ref().is_none_or(|(state, _)| *state != now) {
                let mut all = self.missing(info, 0..self.shown.len());
                all.reverse();
                *rest = Some((now, all));
            }
            let (_, rest) = rest.as_mut()?;
            let round = self.plugins.round;
            let values = self.plugins.values.borrow();
            while asked.len() < batch
                && let Some((path, modified)) = rest.pop()
            {
                // It may have been on screen in the meantime.
                if values.is_missing(info, &path, modified, round) {
                    asked.push((path, modified));
                }
            }
        }
        if asked.is_empty() {
            return None;
        }
        if is_own {
            let paths = asked.iter().map(|(path, _)| path.clone()).collect();
            return Some((asked, self.plugins.round, Source::Git(paths)));
        }
        let paths: Vec<_> = asked.iter().filter_map(|(path, _)| as_text(path)).collect();
        let params = json!({ "column": info.column.id(), "paths": paths });
        let request = self.plugins.host.update(cx, |host, cx| {
            host.ask(info.column.plugin(), Kind::Column, params, cx)
        })?;
        Some((asked, self.plugins.round, Source::Plugin(request)))
    }

    // Actions

    /// Puts the actions that fit the selection above the last group of the menu.
    pub(super) fn add_plugin_items(&self, items: &mut Vec<Item>, cx: &mut Context<Self>) {
        let (Some(dir), paths) = (self.dir(), self.selected_paths()) else {
            return;
        };
        let active = plugins::active();
        let host = self.plugins.host.read(cx);
        let actions: Vec<_> = active
            .iter()
            .filter(|plugin| host.is_ready(&plugin.id))
            .flat_map(|plugin| plugin.actions.iter().map(move |action| (plugin, action)))
            .collect();
        let rules = actions
            .iter()
            .map(|(_, action)| (action.show_for, &*action.extensions));
        let fits = custom_menu::which_fit(rules, &paths);
        let actions: Vec<_> = actions
            .into_iter()
            .zip(fits)
            .filter_map(|(action, fits)| fits.then_some(action))
            .collect();
        if actions.is_empty() {
            return;
        }
        let several = actions
            .iter()
            .any(|(plugin, _)| plugin.id != actions[0].0.id);
        let in_submenu = actions.len() > IN_MENU;
        let mut group = Vec::new();
        let mut last: Option<&Plugin> = None;
        for (plugin, action) in actions {
            if in_submenu && several && last.is_none_or(|last| last.id != plugin.id) {
                group.push(Item::label(plugin.name.clone()));
            }
            last = Some(plugin);
            let call = Call {
                plugin: plugin.id.clone(),
                action: action.id.clone(),
                title: action.name.clone().into(),
                paths: paths.clone(),
                dir: dir.clone(),
            };
            let weak = cx.weak_entity();
            let item = Item::action(action.name.clone(), move |window, cx| {
                let call = call.clone();
                weak.update(cx, |this, cx| this.run_plugin(call, None, window, cx))
                    .ok();
            });
            let keys = plugins::keys(&self.settings.keymap, plugin, action);
            let item = item.icon(action.icon);
            group.push(match keys.first() {
                Some(key) => item.keys(keymap::display(key)),
                None => item,
            });
        }
        if in_submenu {
            group = vec![Item::submenu("Plugins", group).icon(Icon::Usb)];
        }
        let end = items
            .iter()
            .rposition(|item| matches!(item, Item::Separator))
            .unwrap_or(items.len());
        group.insert(0, Item::Separator);
        items.splice(end..end, group);
    }

    pub(super) fn run_plugin_by_key(
        &mut self,
        run: &RunPlugin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.dir() else { return };
        let active = plugins::active();
        let Some(action) = active
            .iter()
            .filter(|plugin| plugin.id == run.plugin)
            .find_map(|plugin| plugin.actions.iter().find(|a| a.id == run.action))
        else {
            return;
        };
        let paths = self.selected_paths();
        let rule = [(action.show_for, &*action.extensions)];
        if custom_menu::which_fit(rule.into_iter(), &paths) != [true] {
            let text = format!("“{}” does not work with this selection", action.name);
            return self.report(text, cx);
        }
        let call = Call {
            plugin: run.plugin.clone(),
            action: run.action.clone(),
            title: action.name.clone().into(),
            paths,
            dir,
        };
        self.run_plugin(call, None, window, cx);
    }

    /// `answer` is the one to a question of the same action.
    fn run_plugin(
        &mut self,
        call: Call,
        answer: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all = call.paths.iter().chain([&call.dir]);
        if let Some(path) = all.into_iter().find(|path| as_text(path).is_none()) {
            let name = path.file_name().unwrap_or(path.as_os_str());
            let text = format!(
                "“{}” has characters that are not valid Unicode, so plugins cannot work with it",
                name.to_string_lossy()
            );
            return self.report(text, cx);
        }
        let paths: Vec<_> = call.paths.iter().filter_map(|path| as_text(path)).collect();
        let mut params =
            json!({ "action": call.action, "paths": paths, "dir": as_text(&call.dir) });
        if let Some(answer) = answer {
            params["answer"] = answer.into();
        }
        let host = self.plugins.host.clone();
        let request = host.update(cx, |host, cx| {
            host.ask(&call.plugin, Kind::Action, params, cx)
        });
        let Some(request) = request else {
            let name = host.read(cx).name(&call.plugin);
            return self.report(format!("The plugin {name} cannot be used right now"), cx);
        };
        self.plugins.note = None;
        self.plugins.count += 1;
        let id = self.plugins.count;
        let (plugin, title) = (call.plugin.clone(), call.title.clone());
        let number = request.id;
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = request.answer.recv().await.unwrap_or(Err(Problem::Stopped));
            this.update_in(cx, |this, window, cx| {
                // Kept until the end of this, since it is the task itself.
                let ix = this.plugins.running.iter().position(|one| one.id == id);
                if let Some(ix) = ix {
                    this.plugins.running.remove(ix)._task.detach();
                }
                match answer.and_then(read_answer::<Wishes>) {
                    Ok(wishes) => this.grant(call, wishes, window, cx),
                    Err(Problem::Stopped) => {}
                    Err(problem) => {
                        let host = this.plugins.host.clone();
                        host.update(cx, |host, _| {
                            if matches!(problem, Problem::Refused(_)) {
                                host.note(&call.plugin, &problem);
                            }
                        });
                        // When it gave up, that is what the message is about.
                        if host.read(cx).is_ready(&call.plugin) {
                            this.report(format!("{}: {}", call.title, problem.text()), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.plugins.running.push(Running {
            id,
            request: number,
            plugin,
            title,
            is_long: false,
            _task: task,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_AFTER).await;
            this.update(cx, |this, cx| {
                let one = this.plugins.running.iter_mut().find(|one| one.id == id);
                if let Some(one) = one {
                    one.is_long = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn stop_plugin(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(ix) = self.plugins.running.iter().position(|one| one.id == id) else {
            return;
        };
        let one = self.plugins.running.remove(ix);
        self.plugins
            .host
            .update(cx, |host, _| host.stop(&one.plugin, one.request));
        cx.notify();
    }

    /// Does what an action asks for.
    fn grant(&mut self, call: Call, wishes: Wishes, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = wishes.message.filter(|text| !text.trim().is_empty()) {
            self.show_note(text.trim().chars().take(MAX_NOTE).collect(), cx);
        }
        // Someone who went on to another folder is not taken away from it.
        if self.dir().as_ref() == Some(&call.dir) {
            let full = |path: PathBuf| call.dir.join(path);
            let select: Vec<_> = wishes.select.into_iter().map(full).collect();
            let page = wishes.open.map(|dir| Page::Folder(full(dir)));
            if wishes.refresh {
                self.forget_plugin_values();
            }
            match page.filter(|page| *page != self.page) {
                Some(page) => self.go(page, cx),
                None if wishes.refresh || !select.is_empty() => self.read_folder(cx),
                None => {}
            }
            // Set after `go`, which forgets it.
            if !select.is_empty() {
                self.selected.clear();
                self.work.select = select;
            }
        }
        let Some(question) = wishes.ask else { return };
        let icons = self.icons.clone();
        let title = call.title.clone();
        let dialog = cx.new(|cx| PluginQuestion::new(title, question, icons, window, cx));
        let before = window.focused(cx);
        let events = cx.subscribe_in(
            &dialog,
            window,
            move |this, _, event: &Answered, window, cx| {
                this.plugins.question = None;
                window.focus(before.as_ref().unwrap_or(&this.focus), cx);
                if let Answered(Some(answer)) = event {
                    this.run_plugin(call.clone(), Some(answer.clone()), window, cx);
                }
                cx.notify();
            },
        );
        self.plugins.question = Some((dialog, events));
    }

    fn show_note(&mut self, text: String, cx: &mut Context<Self>) {
        let text = SharedString::from(text);
        self.plugins.note = Some(text.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_NOTE).await;
            this.update(cx, |this, cx| {
                if this.plugins.note.as_ref() == Some(&text) {
                    this.plugins.note = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Below the files: actions that take a while, and what the last one said.
    pub(super) fn plugin_strip(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let row = || div().flex().items_center().gap(px(12.)).min_h(px(24.));
        let mut rows = Vec::new();
        for one in self.plugins.running.iter().filter(|one| one.is_long) {
            let id = one.id;
            let pulse = Animation::new(Duration::from_millis(1600))
                .repeat()
                .with_easing(pulsating_between(0.25, 1.));
            let dot = div().size(px(8.)).flex_none().rounded_full();
            let dot =
                dot.bg(theme.accent)
                    .with_animation(("plugin runs", id), pulse, |dot, part| dot.opacity(part));
            let stop = button("Stop", theme)
                .id(("stop plugin", id))
                .on_click(cx.listener(move |this, _, _, cx| this.stop_plugin(id, cx)));
            rows.push(
                row()
                    .child(dot)
                    .child(div().min_w_0().truncate().child(one.title.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted)
                            .child(self.plugins.host.read(cx).name(&one.plugin)),
                    )
                    .child(stop),
            );
        }
        if let Some(note) = &self.plugins.note {
            let close = div()
                .id("close plugin note")
                .debug_selector(|| "close plugin note".into())
                .size(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|button| button.bg(theme.hover))
                .child(window_glyph("M2 2L10 10M10 2L2 10", theme.muted).size(px(10.)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.plugins.note = None;
                    cx.notify();
                }));
            rows.push(
                row()
                    .child(self.icons.draw(Icon::Check, 16., theme.accent))
                    .child(div().flex_1().min_w_0().child(note.clone()))
                    .child(close),
            );
        }
        (!rows.is_empty()).then(|| {
            div()
                .debug_selector(|| "plugin strip".into())
                .flex_none()
                .px(px(20.))
                .py(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .border_t_1()
                .border_color(theme.border)
                .children(rows)
        })
    }

    // Previews

    #[cfg(test)]
    fn previews_loaded(&self) -> Option<&Loaded> {
        self.previews.loaded()
    }

    /// The first plugin that knows this kind of file, and whether it comes before usrfm.
    fn preview_plugin(
        &self,
        request: &preview::Request,
        cx: &Context<Self>,
    ) -> Option<(String, bool)> {
        if request.is_dir || as_text(&request.path).is_none() {
            return None;
        }
        let name = request.path.file_name()?.to_string_lossy().to_lowercase();
        // Also `tar.gz`.
        let ends = |extension: &String| {
            let start = name.strip_suffix(extension.as_str());
            start.is_some_and(|start| start.len() > 1 && start.ends_with('.'))
        };
        let host = self.plugins.host.read(cx);
        let active = plugins::active();
        let ready = active.iter().filter(|plugin| host.is_ready(&plugin.id));
        let mut previews =
            ready.flat_map(|plugin| plugin.previews.iter().map(move |one| (plugin, one)));
        let (plugin, preview) = previews.find(|(_, one)| one.extensions.iter().any(ends))?;
        Some((plugin.id.clone(), preview.replace))
    }

    /// Reads a preview and sends it to `events`. Ends early when nobody listens any more.
    pub(super) fn read_preview(
        &mut self,
        request: preview::Request,
        events: Sender<Event>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let thumbs = self.thumbs.clone();
        let Some((plugin, replace)) = self.preview_plugin(&request, cx) else {
            return cx.background_spawn(async move {
                preview::load(&request, thumbs.as_ref(), &events);
            });
        };
        let path = request.path.clone();
        cx.spawn(async move |this, cx| {
            let own = |cx: &mut gpui::AsyncApp, events: Sender<Event>| {
                let (request, thumbs) = (request.clone(), thumbs.clone());
                cx.background_spawn(async move {
                    preview::load(&request, thumbs.as_ref(), &events);
                })
            };
            if !replace {
                let (send, own_events) = smol::channel::unbounded();
                let _reading = own(cx, send);
                let mut is_first = true;
                loop {
                    let Ok(event) = own_events.recv().await else {
                        return;
                    };
                    let is_empty = matches!(&event, Event::Loaded(l) if l.body == Body::None);
                    if std::mem::take(&mut is_first) && is_empty {
                        break;
                    }
                    if events.send(event).await.is_err() {
                        return;
                    }
                }
            }
            let made = async {
                let made = this.update(cx, |this, cx| this.ask_preview(&plugin, &path, cx));
                Some(made.ok()?.await)
            };
            let left = async {
                events.closed().await;
                None
            };
            let Some(made) = future::or(made, left).await else {
                return;
            };
            match made {
                Ok((loaded, language)) => {
                    let name = format!("text.{}", language.unwrap_or_else(|| "txt".into()));
                    cx.background_spawn(async move {
                        preview::send(loaded, Path::new(&name), &events);
                    })
                    .await;
                }
                Err(_) if replace => own(cx, events).await,
                Err(problem) => {
                    let body = match problem {
                        Problem::Refused(text) => Body::Message(text.into()),
                        Problem::Stopped => Body::None,
                        _ => Body::Message("The plugin could not make a preview".into()),
                    };
                    let facts = Vec::new();
                    events
                        .send(Event::Loaded(Loaded { body, facts }))
                        .await
                        .ok();
                }
            }
        })
    }

    fn ask_preview(
        &mut self,
        plugin: &str,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<(Loaded, Option<String>), Problem>> {
        let host = self.plugins.host.clone();
        let folder = host.update(cx, |host, _| host.picture_folder());
        let (plugin, path) = (plugin.to_string(), path.to_path_buf());
        cx.spawn(async move |_, cx| {
            let folder = folder.ok_or(Problem::Stopped)?;
            let made = cx.background_spawn(async move { folder.create() }).await;
            let folder = made.map_err(|error| {
                Problem::Refused(format!("Cannot make a folder for the picture: {error}"))
            })?;
            let params = json!({ "path": as_text(&path), "folder": as_text(&folder) });
            let request = host.update(cx, |host, cx| host.ask(&plugin, Kind::Preview, params, cx));
            let request = request.ok_or(Problem::Stopped)?;
            let answer = request
                .answer
                .recv()
                .await
                .unwrap_or(Err(Problem::Stopped))?;
            let read = cx.background_spawn(async move { read_plugin_preview(answer, &folder) });
            let result = read.await;
            if let Err(problem) = &result {
                host.update(cx, |host, _| host.note(&plugin, problem));
            }
            result
        })
    }
}

/// What the answer to `preview` shows, and the language of its text.
fn read_plugin_preview(
    answer: serde_json::Value,
    folder: &Path,
) -> Result<(Loaded, Option<String>), Problem> {
    let answer: PreviewAnswer = read_answer(answer)?;
    let refuse = |text: &str| Err(Problem::Refused(text.into()));
    let loaded = match answer {
        PreviewAnswer {
            text: Some(text),
            markdown: None,
            image: None,
            language,
        } => return Ok((preview::from_text(&text, false), language)),
        PreviewAnswer {
            text: None,
            markdown: Some(text),
            image: None,
            ..
        } => preview::from_text(&text, true),
        PreviewAnswer {
            text: None,
            markdown: None,
            image: Some(image),
            ..
        } => {
            let Ok(image) = folder.join(image).canonicalize() else {
                return refuse("The picture of the preview is missing");
            };
            if !image.starts_with(folder) {
                return refuse("The picture of the preview is not in the folder for it");
            }
            let size = std::fs::metadata(&image).map_or(u64::MAX, |meta| meta.len());
            // An SVG file has no size in pixels, and is drawn as large as it is shown.
            let pixels = image::image_dimensions(&image).ok();
            let pixels = pixels.map_or(0, |(w, h)| u64::from(w) * u64::from(h));
            if size > MAX_PICTURE || pixels > MAX_PIXELS {
                return refuse("The picture of the preview is too large");
            }
            Loaded {
                body: Body::Picture(image),
                facts: Vec::new(),
            }
        }
        PreviewAnswer {
            text: None,
            markdown: None,
            image: None,
            ..
        } => Loaded::default(),
        _ => return refuse("The preview has more than one of text, markdown and image"),
    };
    Ok((loaded, None))
}

#[cfg(test)]
#[path = "explorer_plugins_tests.rs"]
mod tests;

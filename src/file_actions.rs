// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Copy, cut, paste, rename, new files, trash, and dragging files onto folders.

use std::cell::OnceCell;

use gpui::{
    AnyElement, Div, Empty, ExternalDragPayload, ExternalPaths, FileDragPaths, Modifiers,
    MouseDownEvent, Point, Stateful, WeakEntity, deferred,
};

use super::server_actions::leaves_home;
use super::*;
use crate::custom_menu::BuiltIn;
use crate::file_ops::{self, Kind, name_of, reason};
use crate::operations::{Finished, Operations, describe};

/// What the window knows about work with files.
pub(super) struct Work {
    pub(super) operations: Entity<Operations>,
    _events: [Subscription; 2],
    /// Selected once the folder is read again.
    pub(super) select: Vec<PathBuf>,
    /// Gets a text field once the folder is read again.
    rename_next: Option<PathBuf>,
    pub(super) rename: Option<Rename>,
    /// The mouse went down on a selected file. Moving it now drags the files, and releasing it
    /// is the click that did not happen yet.
    grab: Option<(usize, MouseDownEvent)>,
    pub(super) drag: Option<Drag>,
    /// Whether the key that switches between copying and moving is held. None: not known.
    drag_key: Option<bool>,
    /// The folder below the mouse, while files are dragged.
    over: Option<Spot>,
    /// Answer all conflicts at once.
    pub(super) for_all: bool,
    /// The outcome whose problems are listed.
    pub(super) problems_of: Option<usize>,
    pub(super) dialog: FocusHandle,
    pub(super) before_dialog: Option<Option<FocusHandle>>,
}

pub(super) struct Rename {
    path: PathBuf,
    is_dir: bool,
    /// The name before, as text.
    old: String,
    input: Entity<Input>,
    problem: Option<SharedString>,
    /// The new name is being written.
    is_busy: bool,
    _events: [Subscription; 2],
}

pub(super) struct Drag {
    pub(super) paths: Rc<[PathBuf]>,
    pub(super) at: Point<Pixels>,
    /// From another program. Those are copied, unless the key for the other way is held.
    pub(super) is_external: bool,
    pub(super) copy: bool,
    pub(super) target: Option<PathBuf>,
    /// Goes to the sidebar, and the files stay where they are.
    pub(super) pins: bool,
    pub(super) problem: Option<&'static str>,
}

/// Something that takes files.
#[derive(Clone)]
pub(super) enum Spot {
    /// The open folder, or a folder in its list.
    Page,
    Folder(PathBuf),
    /// Beside the folders in it: keeps the dragged folders there.
    Sidebar,
}

/// The dragged value. The files are looked up when the drag starts.
struct DraggedFiles {
    window: WeakEntity<Explorer>,
    paths: OnceCell<Rc<[PathBuf]>>,
}

/// The window draws the label itself, the same for its own files and those of others.
struct NoLabel;

impl Render for NoLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

const ODT: &[u8] = include_bytes!("../assets/templates/empty.odt");
const ODS: &[u8] = include_bytes!("../assets/templates/empty.ods");
const ODP: &[u8] = include_bytes!("../assets/templates/empty.odp");

/// Name and content of a new file. No content: a folder.
fn new_file(action: BuiltIn) -> Option<(&'static str, Option<&'static [u8]>)> {
    Some(match action {
        BuiltIn::NewFolder => ("New folder", None),
        BuiltIn::NewText => ("New text file.txt", Some(b"")),
        BuiltIn::NewMarkdown => ("New Markdown file.md", Some(b"")),
        BuiltIn::NewDocument => ("New document.odt", Some(ODT)),
        BuiltIn::NewSpreadsheet => ("New spreadsheet.ods", Some(ODS)),
        BuiltIn::NewPresentation => ("New presentation.odp", Some(ODP)),
        _ => return None,
    })
}

/// The ending of a new file, with the dot.
pub(super) fn new_ending(action: BuiltIn) -> Option<String> {
    let (name, _) = new_file(action)?;
    let ending = Path::new(name).extension()?.to_str()?;
    Some(format!(".{ending}"))
}

impl Work {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Explorer>) -> Self {
        let operations = Operations::of(cx);
        let events = [
            cx.observe_in(&operations, window, |this, _, window, cx| {
                this.focus_dialog(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &operations,
                window,
                |this, _, event: &Finished, window, cx| {
                    this.files_changed(event, window, cx);
                },
            ),
        ];
        cx.on_release_in(window, |this, _, cx| {
            // Without its window, nobody could answer this question.
            this.work.operations.update(cx, |operations, _| {
                operations.closing = None;
            });
        })
        .detach();
        Self {
            operations,
            _events: events,
            select: Vec::new(),
            rename_next: None,
            rename: None,
            grab: None,
            drag: None,
            drag_key: None,
            over: None,
            for_all: false,
            problems_of: None,
            dialog: cx.focus_handle(),
            before_dialog: None,
        }
    }

    /// Another folder opens.
    pub(super) fn leave(&mut self) {
        self.rename = None;
        self.rename_next = None;
        self.grab = None;
    }
}

impl Explorer {
    /// The actions of the file list, and what dragging files needs from the whole window.
    pub(super) fn with_file_actions(&self, content: Div, cx: &mut Context<Self>) -> Div {
        // Keys that are letters only work inside of a context, see `keymap::bindings`.
        let content = content.key_context("Explorer");
        if self.page == Page::Settings {
            return content;
        }
        macro_rules! on {
            ($content:expr, $($action:ident => $built_in:ident),+ $(,)?) => {
                $content$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.run_file_key(BuiltIn::$built_in, window, cx);
                })))+
            };
        }
        let content = on!(
            content,
            CopyFiles => Copy,
            CutFiles => Cut,
            PasteFiles => Paste,
            RenameFile => Rename,
            MoveToTrash => Trash,
            NewFolder => NewFolder,
        );
        content
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                if !this.focus.is_focused(window) {
                    return cx.propagate();
                }
                let id = window.window_handle().window_id();
                let undone = this.work.operations.update(cx, |all, cx| all.undo(id, cx));
                if let Err(text) = undone {
                    this.report(text, cx);
                }
            }))
            .on_drag_move(
                cx.listener(|this, event: &gpui::DragMoveEvent<DraggedFiles>, _, cx| {
                    let paths = event.drag(cx).paths.get().cloned().unwrap_or_default();
                    // The system does not report keys with the mouse once it has taken over.
                    let copy = copies(&event.event.modifiers) || this.work.drag_key == Some(true);
                    this.dragged(paths, event.event.position, false, copy);
                }),
            )
            .on_drag_move(
                cx.listener(|this, event: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                    let paths = event.drag(cx).paths().into();
                    let copy = this.work.drag_key != Some(true);
                    this.dragged(paths, event.event.position, true, copy);
                }),
            )
            // Runs after those of the folders inside.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if !event.dragging() {
                    this.work.grab = None;
                    this.work.drag_key = None;
                }
                if cx.has_active_drag() && this.work.drag.is_some() {
                    this.aim_drag(cx);
                }
            }))
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    if cx.has_active_drag()
                        && let Some(drag) = &mut this.work.drag
                    {
                        let is_held = copies(&event.modifiers);
                        this.work.drag_key = Some(is_held);
                        // What comes from another program is copied, so the key is for moving.
                        drag.copy = is_held != drag.is_external;
                        this.aim_drag(cx);
                    }
                },
            ))
            .on_drop(cx.listener(|this, _: &DraggedFiles, window, cx| this.drop_files(window, cx)))
            .on_drop(cx.listener(|this, _: &ExternalPaths, window, cx| {
                this.drop_files(window, cx);
            }))
    }

    /// A key only means the files while nothing else has the focus, like a text field.
    fn run_file_key(&mut self, action: BuiltIn, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.open_folder().filter(|_| self.focus.is_focused(window)) else {
            return cx.propagate();
        };
        let paths = match action {
            // Into the open folder, even when another one is selected.
            BuiltIn::Paste => Vec::new(),
            _ => self.selected_paths(),
        };
        self.run_file_action(action, &paths, &dir, window, cx);
    }

    /// From the menu or a key. `paths` are selected, `dir` is the open folder.
    pub(super) fn run_file_action(
        &mut self,
        action: BuiltIn,
        paths: &[PathBuf],
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = window.window_handle().window_id();
        let operations = self.work.operations.clone();
        match action {
            BuiltIn::Paste => {
                let target = match paths {
                    [folder] if self.is_folder(folder) => folder,
                    _ => dir,
                };
                self.paste(target.to_path_buf(), window, cx);
            }
            BuiltIn::Copy | BuiltIn::Cut if !paths.is_empty() => {
                let cut = action == BuiltIn::Cut;
                operations.update(cx, |all, cx| all.set_clip(paths.to_vec(), cut, cx));
            }
            BuiltIn::Trash if paths.iter().any(|path| is_address(path)) => {
                self.ask_to_delete(paths.to_vec(), window, cx);
            }
            BuiltIn::Trash if !paths.is_empty() => {
                self.work.select.extend(self.neighbor());
                operations.update(cx, |all, cx| all.trash(paths.to_vec(), id, cx));
            }
            BuiltIn::Rename => {
                let entry = self.selected_entry().map(|entry| entry.path.clone());
                if let Some(path) = entry.filter(|_| paths.len() == 1) {
                    self.start_rename(&path, window, cx);
                }
            }
            action => {
                if let Some((name, content)) = new_file(action) {
                    let content = content.map(<[u8]>::to_vec);
                    self.make_new(name.into(), content, true, dir.to_path_buf(), window, cx);
                }
            }
        }
    }

    /// Whether `Paste` in the menu can do something.
    pub(super) fn can_paste(&self, cx: &gpui::App) -> bool {
        self.work.operations.read(cx).clipped(cx).is_some() || Operations::picture(cx).is_some()
    }

    fn paste(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let operations = self.work.operations.clone();
        let Some(clipped) = operations.read(cx).clipped(cx) else {
            if let Some(picture) = Operations::picture(cx) {
                let bytes = Some(picture.bytes);
                return self.make_new(picture.name, bytes, false, dir, window, cx);
            }
            return self.report("There are no files or pictures to paste".into(), cx);
        };
        let id = window.window_handle().window_id();
        operations.update(cx, |operations, cx| {
            let kind = if clipped.cut {
                operations.end_cut(cx);
                Kind::Move
            } else {
                Kind::Copy
            };
            operations.transfer(kind, clipped.paths, &dir, id, cx);
        });
    }

    /// The file to select when the selected ones are gone.
    pub(super) fn neighbor(&self) -> Option<PathBuf> {
        let last = *self.selected.last()?;
        let first = *self.selected.first()?;
        let rest = (last + 1..self.shown.len()).chain((0..first).rev());
        // Not one inside a selected folder, it goes too.
        let paths = self.selected_paths();
        rest.map(|ix| &self.entries[self.shown[ix]].path)
            .find(|path| !paths.iter().any(|gone| path.starts_with(gone)))
            .cloned()
    }

    /// Makes a file with this content, or a folder. `rename` asks for its name afterwards.
    fn make_new(
        &mut self,
        name: String,
        content: Option<Vec<u8>>,
        rename: bool,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = window.window_handle().window_id();
        if is_address(&dir) {
            return self.make_on_server(name, content, rename, dir, window, cx);
        }
        let wanted = name.clone();
        let made = cx.background_spawn(async move {
            let path = file_ops::create(&dir, &wanted, content.as_deref())?;
            Ok::<_, std::io::Error>((file_ops::made(&path), path))
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            this.update(cx, |this, cx| match made {
                Ok((change, path)) => {
                    if rename {
                        this.work.rename_next = Some(path.clone());
                    }
                    let operations = this.work.operations.clone();
                    operations.update(cx, |all, cx| all.did(change, path, id, cx));
                }
                Err(error) => {
                    let text = format!("Cannot make “{name}” here: {}", reason(&error));
                    this.report(text, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn files_changed(&mut self, event: &Finished, window: &mut Window, cx: &mut Context<Self>) {
        self.server_work_done(event, window, cx);
        let shows = |this: &Self, dir: &Path| {
            this.open_folder().is_some_and(|open| open == dir) || this.is_expanded(dir)
        };
        if event.window == window.window_handle().window_id() {
            let results = event.results.iter();
            let here = results.filter(|path| path.parent().is_some_and(|dir| shows(self, dir)));
            let here: Vec<_> = here.cloned().collect();
            if !here.is_empty() {
                self.selected.clear();
                self.work.select = here;
            }
        }
        if event.folders.iter().any(|dir| shows(self, dir)) {
            self.read_folder(cx);
        }
        // Free space and the numbers of files are different now.
        self.load_places(cx);
        cx.notify();
    }

    // Rename

    /// Opens the text field over the name.
    pub(super) fn start_rename(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut shown = self.shown.iter().map(|&ix| &self.entries[ix]);
        let Some(entry) = shown.find(|entry| entry.path == path) else {
            return;
        };
        // The name of a search result has its folder in front.
        let name = entry.path.file_name().unwrap_or(&entry.name);
        let old = name.to_string_lossy().into_owned();
        let (stem, _) = file_ops::split_name(name, entry.is_dir);
        let stem = stem.to_string_lossy().len();
        let is_dir = entry.is_dir;
        let input = cx.new(|cx| Input::new(old.clone(), "Name", cx));
        input.update(cx, |input, cx| input.select_part(0..stem, cx));
        let events = [
            cx.subscribe_in(&input, window, |this, input, event, window, cx| {
                match event {
                    InputEvent::Submit => this.submit_rename(true, window, cx),
                    InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                        this.end_rename(window, cx);
                    }
                    // A click somewhere else.
                    InputEvent::Cancel => this.submit_rename(false, window, cx),
                }
            }),
            cx.observe(&input, |this, _, cx| this.check_rename(cx)),
        ];
        window.focus(&input.focus_handle(cx), cx);
        self.work.rename = Some(Rename {
            path: path.into(),
            is_dir,
            old,
            input,
            problem: None,
            is_busy: false,
            _events: events,
        });
        cx.notify();
    }

    fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.work.rename.take() else {
            return;
        };
        if rename.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn check_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.work.rename else {
            return;
        };
        let name = rename.input.read(cx).text();
        let problem = if name == rename.old {
            None
        } else if let Some(problem) = file_ops::name_problem(name) {
            Some(problem.into())
        } else {
            let new = rename.path.with_file_name(name);
            let mut others = self.entries.iter();
            let other = others.find(|entry| entry.path == new && entry.path != rename.path);
            other.map(|other| taken(other.is_dir))
        };
        if let Some(rename) = &mut self.work.rename
            && rename.problem != problem
        {
            rename.problem = problem;
            cx.notify();
        }
    }

    /// `stays`: with a problem the field stays open. Otherwise the old name does.
    fn submit_rename(&mut self, stays: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.check_rename(cx);
        let Some(rename) = &mut self.work.rename else {
            return;
        };
        let name = rename.input.read(cx).text().to_string();
        if rename.is_busy || (stays && rename.problem.is_some()) {
            return;
        }
        if name == rename.old || rename.problem.is_some() {
            return self.end_rename(window, cx);
        }
        rename.is_busy = true;
        let (from, is_dir) = (rename.path.clone(), rename.is_dir);
        let renamed = cx.background_spawn(async move {
            if is_address(&from) {
                let to = smol::unblock(move || server_actions::rename(&from, &name)).await?;
                return Ok((None, to));
            }
            let to = file_ops::rename(&from, std::ffi::OsStr::new(&name));
            to.map(|to| (file_ops::moved(&from, &to), to))
        });
        cx.spawn_in(window, async move |this, cx| {
            let renamed = renamed.await;
            this.update_in(cx, |this, window, cx| match renamed {
                Ok((change, to)) => {
                    this.end_rename(window, cx);
                    let id = window.window_handle().window_id();
                    let operations = this.work.operations.clone();
                    operations.update(cx, |all, cx| all.did(change, to, id, cx));
                }
                Err(error) => {
                    let text = match error.kind() {
                        std::io::ErrorKind::AlreadyExists => taken(is_dir),
                        _ => format!("Cannot rename: {}", reason(&error)).into(),
                    };
                    match &mut this.work.rename {
                        Some(rename) if stays => {
                            rename.problem = Some(text);
                            rename.is_busy = false;
                        }
                        _ => {
                            this.end_rename(window, cx);
                            this.report(text.to_string(), cx);
                        }
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Before drawing: a new file gets its field as soon as it is listed.
    pub(super) fn continue_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if let Some(path) = self.work.rename_next.take() {
            cx.defer_in(window, move |this, window, cx| {
                this.start_rename(&path, window, cx);
            });
        }
        let is_shown = |rename: &Rename| {
            let mut shown = self.shown.iter();
            shown.any(|&ix| self.entries[ix].path == rename.path)
        };
        // The file is gone, or hidden now.
        if self.work.rename.as_ref().is_some_and(|r| !is_shown(r)) {
            cx.defer_in(window, |this, window, cx| this.end_rename(window, cx));
        }
    }

    /// Names something new as soon as it is listed.
    pub(super) fn name_next(&mut self, path: PathBuf) {
        self.work.rename_next = Some(path);
    }

    pub(super) fn is_renaming(&self) -> bool {
        self.work.rename.is_some()
    }

    pub(super) fn is_renamed(&self, path: &Path) -> bool {
        let rename = self.work.rename.as_ref();
        rename.is_some_and(|rename| rename.path == path)
    }

    /// The text field in place of the name.
    pub(super) fn rename_field(&self, path: &Path, theme: Theme) -> Option<Div> {
        let rename = self.work.rename.as_ref();
        let rename = rename.filter(|rename| rename.path == path)?;
        let wrong = rename.problem.is_some();
        let problem = rename.problem.clone().map(|text| {
            let bubble = div().absolute().top(px(32.)).left_0().child(
                div()
                    .debug_selector(|| "rename problem".into())
                    .whitespace_nowrap()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.danger)
                    .shadow_md()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme.text)
                    .child(text),
            );
            deferred(bubble).with_priority(1)
        });
        let field = div()
            .debug_selector(|| "rename field".into())
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .px(px(7.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(theme.panel)
            .border_1()
            .border_color(if wrong { theme.danger } else { theme.accent })
            .text_color(theme.text)
            // Clicks here belong to the text, not to the row.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(rename.input.clone())
            .children(problem);
        Some(field)
    }

    // Dragging

    /// The name or icon of an entry. When it is selected already, it can be dragged.
    pub(super) fn grip(&self, ix: usize, content: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        let content = content
            .id(("grip", ix))
            .debug_selector(|| format!("grip {ix}"));
        let path = &self.entries[self.shown[ix]].path;
        if !self.selected.contains(&ix) || self.is_renamed(path) {
            return content;
        }
        let dragged = DraggedFiles {
            window: cx.weak_entity(),
            paths: OnceCell::new(),
        };
        content
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    if event.click_count == 1 && !event.modifiers.shift {
                        this.work.grab = Some((ix, event.clone()));
                    }
                }),
            )
            .on_drag(dragged, |dragged: &DraggedFiles, _, _, cx| {
                if let Some(this) = dragged.window.upgrade() {
                    let paths = this.update(cx, |this, _| {
                        this.work.grab = None;
                        this.work.drag = None;
                        this.work.drag_key = None;
                        this.selected_paths()
                    });
                    dragged.paths.set(paths.into()).ok();
                }
                cx.new(|_| NoLabel)
            })
            // Outside of the window the system goes on, so other programs can take the files.
            .external_drag_payload(|dragged: &DraggedFiles, _, _| {
                let paths = dragged.paths.get()?.iter();
                // Other programs do not know what to do with an address.
                if paths.clone().any(|path| is_address(path)) {
                    return None;
                }
                let files = paths.map(|path| (path.clone(), path.is_dir()));
                Some(ExternalDragPayload::Files(FileDragPaths::new(files)))
            })
    }

    pub(super) fn is_grabbed(&self) -> bool {
        self.work.grab.is_some()
    }

    /// The mouse button is up and nothing was dragged, so this was a click.
    pub(super) fn end_grab(
        &mut self,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((ix, event)) = self.work.grab.take() else {
            return false;
        };
        if ix < self.shown.len() {
            self.press_cell(Some(ix), &event, window, cx);
            if self.settings.open.single_click && plain && self.selected.len() == 1 {
                self.open_selected(&Open, window, cx);
            }
        }
        true
    }

    /// Makes something take files.
    pub(super) fn takes_files<E: InteractiveElement>(
        &self,
        element: E,
        spot: Spot,
        cx: &mut Context<Self>,
    ) -> E {
        element.on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
            if cx.has_active_drag() && this.work.over.is_none() {
                this.work.over = Some(spot.clone());
            }
        }))
    }

    /// The files are being dragged onto this folder.
    pub(super) fn is_drop_target(&self, path: &Path, cx: &gpui::App) -> bool {
        let drag = self.work.drag.as_ref().filter(|_| cx.has_active_drag());
        drag.is_some_and(|drag| drag.target.as_deref() == Some(path))
    }

    /// The files would go into the open folder itself.
    pub(super) fn is_page_target(&self, cx: &gpui::App) -> bool {
        self.open_folder()
            .is_some_and(|dir| self.is_drop_target(&dir, cx))
    }

    fn dragged(&mut self, paths: Rc<[PathBuf]>, at: Point<Pixels>, is_external: bool, copy: bool) {
        self.work.over = None;
        self.work.drag = Some(Drag {
            paths,
            at,
            is_external,
            copy,
            target: None,
            pins: false,
            problem: None,
        });
    }

    /// Finds out where the files would go. What is shown is exactly what a drop does.
    fn aim_drag(&mut self, cx: &mut Context<Self>) {
        let at = self.work.drag.as_ref().map(|drag| drag.at);
        let target = match (&self.work.over, at) {
            (Some(Spot::Folder(path)), _) => Some(path.clone()),
            (Some(Spot::Page), Some(at)) => self.folder_at(at),
            _ => None,
        };
        let is_folder = |path: &PathBuf| {
            let mut entries = self.entries.iter();
            entries.any(|entry| entry.is_dir && entry.path == *path && !is_address(path))
        };
        // What other programs drag is looked at after the drop.
        let pins = matches!(self.work.over, Some(Spot::Sidebar))
            && self
                .work
                .drag
                .as_ref()
                .is_some_and(|drag| drag.is_external || drag.paths.iter().any(is_folder));
        let Some(drag) = &mut self.work.drag else {
            return;
        };
        drag.pins = pins;
        drag.target = None;
        drag.problem = None;
        if let Some(target) = target {
            // Between this computer and a server, or two servers, the originals always stay.
            drag.copy |= drag.paths.iter().any(|path| leaves_home(path, &target));
            let into_itself = drag.paths.iter().any(|path| target.starts_with(path));
            let stays = drag.paths.iter().all(|path| path.parent() == Some(&target));
            if into_itself && !stays {
                drag.problem = Some("A folder cannot go into itself");
            } else if drag.copy || !stays {
                drag.target = Some(target);
            }
        }
        cx.notify();
    }

    /// The folder in the list below the mouse, or the one around the file there.
    fn folder_at(&self, at: Point<Pixels>) -> Option<PathBuf> {
        let open = self.open_folder().filter(|_| self.error.is_none())?;
        let list = self.scroll.0.borrow().base_handle.bounds();
        let has_list = self.view != View::Gallery && !self.shown.is_empty();
        let row = Some(at).filter(|at| has_list && list.contains(at));
        let Some(ix) = row.and_then(|at| self.cell_at(at)) else {
            return Some(open);
        };
        let entry = &self.entries[self.shown[ix]];
        if entry.is_dir {
            return Some(entry.path.clone());
        }
        entry.path.parent().map(Path::to_path_buf)
    }

    fn drop_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.work.drag_key = None;
        let Some(drag) = self.work.drag.take() else {
            return;
        };
        cx.notify();
        if drag.pins {
            return self.add_folders(drag.paths.to_vec(), cx);
        }
        let Some(target) = drag.target else { return };
        let kind = if drag.copy { Kind::Copy } else { Kind::Move };
        let id = window.window_handle().window_id();
        self.work.operations.update(cx, |operations, cx| {
            operations.transfer(kind, drag.paths.to_vec(), &target, id, cx);
        });
    }

    /// Escape while files are dragged.
    pub(super) fn stop_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_ours = self.work.drag.take().is_some();
        is_ours && cx.stop_active_drag(window)
    }

    /// Says next to the mouse what will happen.
    pub(super) fn drag_label(&self, theme: Theme, cx: &gpui::App) -> Option<AnyElement> {
        let drag = self.work.drag.as_ref().filter(|_| cx.has_active_drag())?;
        let what = describe(&drag.paths);
        let text = match &drag.target {
            Some(target) => {
                let verb = if drag.copy { "Copy" } else { "Move" };
                format!("{verb} {what} to {}", name_of(target))
            }
            None if drag.pins => format!("Add {what} to the sidebar"),
            None => what,
        };
        let hint = match (drag.problem, &drag.target) {
            (Some(problem), _) => Some(problem),
            (None, Some(_)) if !drag.copy && !drag.is_external => {
                Some(if cfg!(target_os = "macos") {
                    "Hold Option to copy"
                } else {
                    "Hold Ctrl to copy"
                })
            }
            // Not every system says which keys are held.
            (None, Some(_)) if drag.is_external && self.work.drag_key == Some(false) => {
                Some("Hold Ctrl to move")
            }
            _ => None,
        };
        let border = match (&drag.target, drag.problem) {
            (_, Some(_)) => theme.danger,
            (Some(_), _) => theme.accent,
            _ if drag.pins => theme.accent,
            _ => theme.border,
        };
        let label = div()
            .debug_selector(|| "drag label".into())
            .max_w(px(360.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(8.))
            .bg(theme.raised)
            .border_1()
            .border_color(border)
            .shadow_md()
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(div().truncate().child(text))
            .children(
                hint.map(|hint| div().text_size(px(12.)).text_color(theme.muted).child(hint)),
            );
        let place = gpui::anchored()
            .position(drag.at + gpui::point(px(16.), px(18.)))
            .snap_to_window_with_margin(px(28.))
            .child(label);
        Some(deferred(place).with_priority(2).into_any_element())
    }
}

/// Copying needs a key, as in other file managers.
fn copies(modifiers: &Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.alt
    } else {
        modifiers.control
    }
}

fn taken(is_dir: bool) -> SharedString {
    let what = if is_dir { "folder" } else { "file" };
    format!("There is already a {what} with this name").into()
}

#[cfg(test)]
#[path = "file_actions_tests.rs"]
mod tests;

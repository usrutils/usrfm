// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Folders on servers in the window: reading them, what is asked and said about the connection,
//! and the servers in the sidebar. `remote` does the work, always in the background.

use gpui::{AnyElement, AnyView, Div, WindowId};

use super::*;
use crate::remote::{self, Error, HostKey, Kind, address, is_address, pool};
use crate::server_panel::{Filled, FormEvent, ServerPanel, changed_key, usual_icon};
use crate::server_question::{Ask, QuestionEvent, ServerQuestion, capital, column, key_box};
use crate::sidebar_files::{Entry as SideEntry, Item, Target};
use crate::widgets::{action_button, tip};

pub(super) struct Servers {
    /// Known since the first frame.
    pub(super) window: Option<WindowId>,
    pub(super) files: Entity<server_actions::OpenedFiles>,
    _files: Subscription,
    /// Files that are on their way to be opened.
    pub(super) fetching: Vec<server_actions::Fetch>,
    /// By the part of an address that names the server.
    links: HashMap<String, Link>,
    /// Entries of the open folder whose names cannot be used.
    left_out: usize,
    /// Why the open folder cannot be shown.
    error: Option<Error>,
    /// Asked as soon as there is a window to ask in.
    wanted: Option<Ask>,
    panel: Option<Panel>,
}

/// The form or a question. There is only one at a time.
struct Panel {
    view: AnyView,
    _events: Subscription,
}

/// How a server is doing, as this window knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Link {
    Connecting,
    Connected,
    Offline(String),
}

/// Where the form puts the server.
#[derive(Clone)]
enum Place {
    New(Option<String>),
    Change(Box<Item>),
}

struct Loaded {
    dir: PathBuf,
    entries: Vec<Entry>,
    left_out: usize,
    inside: Vec<(Vec<Entry>, PathBuf)>,
}

enum Answer {
    Folder(Loaded),
    /// The address leads to a file.
    File,
}

impl Page {
    /// The page of a folder, wherever it is.
    pub fn of(folder: PathBuf) -> Self {
        if is_address(&folder) {
            Self::Remote(folder)
        } else {
            Self::Folder(folder)
        }
    }
}

impl Servers {
    pub(super) fn new(cx: &mut Context<Explorer>) -> Self {
        let files = server_actions::OpenedFiles::of(cx);
        Self {
            window: None,
            _files: cx.observe(&files, |_, _, cx| cx.notify()),
            files,
            fetching: Vec::new(),
            links: HashMap::new(),
            left_out: 0,
            error: None,
            wanted: None,
            panel: None,
        }
    }

    pub(super) fn panel(&self) -> Option<AnyElement> {
        let panel = self.panel.as_ref()?;
        Some(panel.view.clone().into_any_element())
    }
}

fn server_key(address: &Path) -> String {
    address::split(address).map_or_else(String::new, |(key, _)| key)
}

/// The name of the computer, without the user. For S3 the bucket.
fn host_of(address: &Path) -> String {
    match pool::server_of(address) {
        Some(server) if server.kind == Kind::S3 => server.user,
        Some(server) => server.host,
        None => String::new(),
    }
}

pub(super) fn entries_of(dir: &Path, listing: &remote::Listing) -> Vec<Entry> {
    let entry = |item: &remote::Item| Entry {
        name: item.name.clone().into(),
        path: address::child(dir, &item.name),
        is_dir: item.is_dir,
        is_hidden: item.name.starts_with('.'),
        size: (!item.is_dir).then_some(item.size),
        modified: item.modified,
        created: None,
        opened: None,
        mode: None,
        owner: None,
        target: None,
    };
    let mut entries: Vec<_> = listing.items.iter().map(entry).collect();
    entries.sort_by(crate::listing::compare);
    entries
}

fn load(dir: &Path, expanded: &[PathBuf]) -> remote::Result<Answer> {
    let (dir, listing) = match pool::list(dir) {
        Err(error @ (Error::NotFound | Error::Denied | Error::Other(_))) => {
            let item = pool::with(dir, |source, path| source.look(path));
            let is_file = matches!(item, Ok(Some(item)) if !item.is_dir);
            return if is_file {
                Ok(Answer::File)
            } else {
                Err(error)
            };
        }
        listing => listing?,
    };
    // Folders that are gone are not opened again.
    let inside = expanded.iter().filter_map(|path| {
        let (_, listing) = pool::list(path).ok()?;
        Some((entries_of(path, &listing), path.clone()))
    });
    Ok(Answer::Folder(Loaded {
        inside: inside.collect(),
        entries: entries_of(&dir, &listing),
        left_out: listing.left_out,
        dir,
    }))
}

impl Explorer {
    /// The open folder, on this computer or on a server. `dir` is only for the first.
    pub(super) fn open_folder(&self) -> Option<PathBuf> {
        match &self.page {
            Page::Folder(dir) | Page::Remote(dir) => Some(dir.clone()),
            _ => None,
        }
    }

    /// Whether this is a folder. What is on a server is only known from the list.
    pub(super) fn is_folder(&self, path: &Path) -> bool {
        if is_address(path) {
            let mut entries = self.entries.iter();
            return entries.any(|entry| entry.is_dir && entry.path == path);
        }
        path.is_dir()
    }

    pub(super) fn read_remote(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.loading = true;
        let (read, key) = (self.read, server_key(&dir));
        if !pool::is_connected(&dir) {
            self.servers.links.insert(key.clone(), Link::Connecting);
        }
        let expanded: Vec<_> = self.expanded.keys().cloned().collect();
        let asked = dir.clone();
        let answer = smol::unblock(move || load(&asked, &expanded));
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                let link = match &answer {
                    Err(Error::Offline(text)) => Some(Link::Offline(text.clone())),
                    Err(Error::ChangedKey(_)) => Some(Link::Offline("it has another key".into())),
                    // Not signed in yet.
                    Err(Error::Secret(_) | Error::UnknownKey(_)) => None,
                    _ => Some(Link::Connected),
                };
                match link {
                    Some(link) => this.servers.links.insert(key, link),
                    None => this.servers.links.remove(&key),
                };
                // Another page is open now.
                if this.read == read {
                    this.show_remote(dir, answer, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn show_remote(
        &mut self,
        dir: PathBuf,
        answer: remote::Result<Answer>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        let offset = self.held_scroll();
        // The indexes belong to the old entries, so look the paths up again.
        let selected = self.selected_paths();
        let mut selected: std::collections::HashSet<_> = selected
            .into_iter()
            .chain(self.select_path.take())
            .chain(std::mem::take(&mut self.work.select))
            .chain(std::mem::take(&mut self.select_made))
            .collect();
        self.expanded.clear();
        self.found = None;
        self.facts.clear();
        self.is_locked = false;
        self.error = None;
        self.servers.error = None;
        self.servers.left_out = 0;
        self.entries.clear();
        self.top = 0;
        match answer {
            Ok(Answer::File) => {
                let around = address::parent(&dir).unwrap_or_else(|| dir.clone());
                self.select_path = Some(dir);
                self.page = Page::Remote(around);
                self.filter();
                return self.read_folder(cx);
            }
            Ok(Answer::Folder(loaded)) => {
                // Now the real path of the home folder is known.
                self.page = Page::Remote(loaded.dir);
                self.top = loaded.entries.len();
                self.entries = loaded.entries;
                self.servers.left_out = loaded.left_out;
                for (entries, path) in loaded.inside {
                    self.add_children(path, entries);
                }
            }
            Err(error) => {
                self.error = Some(self.why_not(&dir, &error));
                self.servers.wanted = match &error {
                    Error::Secret(wanted) => Some(Ask::Secret(dir, *wanted)),
                    Error::UnknownKey(key) => Some(Ask::Key(key.clone())),
                    _ => None,
                };
                self.servers.error = Some(error);
                selected.clear();
            }
        }
        self.selected.clear();
        self.filter();
        let is_selected = |ix: &usize| selected.contains(&self.entries[self.shown[*ix]].path);
        self.selected = (0..self.shown.len()).filter(is_selected).collect();
        self.cursor = self.selected.first().copied();
        self.anchor = self.cursor.unwrap_or(0);
        self.scroll_to_cursor();
        if let Some(offset) = offset {
            self.hold_scroll(offset);
        }
        self.watch_folders(cx);
        self.search_again(cx);
    }

    fn why_not(&self, dir: &Path, error: &Error) -> String {
        let host = host_of(dir);
        match error {
            Error::Offline(_) => format!("{host} cannot be reached"),
            Error::Secret(wanted) if wanted.was_wrong => format!("{host} did not let you in"),
            Error::Secret(_) => format!("{host} needs you to sign in"),
            Error::UnknownKey(_) => format!("{host} is new for usrfm"),
            Error::ChangedKey(_) => format!("The key of {host} is not the same any more"),
            error => format!("Cannot open this folder: {error}"),
        }
    }

    /// Shown in the empty page while there is no connection yet.
    pub(super) fn connecting(&self) -> Option<String> {
        let Page::Remote(dir) = &self.page else {
            return None;
        };
        let link = self.servers.links.get(&server_key(dir));
        (link == Some(&Link::Connecting)).then(|| format!("Connecting to {}", host_of(dir)))
    }

    /// What can be done when a folder on a server cannot be shown.
    pub(super) fn server_help(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let error = self.servers.error.as_ref()?;
        let text = match error {
            Error::Offline(text) => capital(text) + ".",
            Error::ChangedKey(key) => changed_key(key),
            Error::Secret(_) => capital(&error.to_string()) + ".",
            _ => String::new(),
        };
        let key: Option<&HostKey> = match error {
            Error::ChangedKey(key) => Some(key),
            _ => None,
        };
        let name = match error {
            Error::Secret(_) => "Sign in",
            Error::UnknownKey(_) => "Look at the key",
            _ => "Try again",
        };
        let again =
            action_button(name, false, true, theme).on_click(cx.listener(|this, _, _, cx| {
                this.read_folder(cx);
                cx.notify();
            }));
        Some(
            column(16.)
                .debug_selector(|| "server help".into())
                .max_w(px(460.))
                .items_center()
                .when(!text.is_empty(), |help| {
                    help.child(
                        div()
                            .text_center()
                            .line_height(px(20.))
                            .text_color(theme.muted)
                            .child(text),
                    )
                })
                .children(key.map(|key| key_box(key, theme).text_color(theme.text)))
                .child(again),
        )
    }

    /// In the status bar: how the open folder is reached.
    pub(super) fn server_note(&self, theme: Theme) -> Option<AnyElement> {
        let Page::Remote(dir) = &self.page else {
            return None;
        };
        let server = pool::server_of(dir).filter(|_| self.servers.error.is_none())?;
        let name = match server.kind {
            Kind::Sftp => "SFTP",
            Kind::Ftp | Kind::Ftps => "FTP",
            Kind::S3 => "S3",
        };
        let (text, color, note) = if server.is_open_text() {
            (
                format!("{name}, not encrypted"),
                theme.danger,
                crate::server_question::open_text(server.kind),
            )
        } else {
            (
                format!("{name}, encrypted"),
                theme.muted,
                "Others in the network cannot read what is sent.",
            )
        };
        Some(
            div()
                .id("server note")
                .debug_selector(|| "server note".into())
                .flex_none()
                .text_color(color)
                .tooltip(tip(note))
                .child(text)
                .into_any_element(),
        )
    }

    /// For the line that counts what is in the folder.
    pub(super) fn left_out(&self) -> String {
        match self.servers.left_out {
            _ if !matches!(self.page, Page::Remote(_)) => String::new(),
            0 => String::new(),
            1 => ", 1 left out because of its name".into(),
            count => format!(", {count} left out because of their names"),
        }
    }

    pub(super) fn server_crumbs(&self, dir: &Path) -> Vec<(SharedString, Page)> {
        let place = |item: &&Item| {
            item.server()
                .is_some_and(|server| server.key() == server_key(dir))
        };
        let name = self.own.files.all().find(place);
        let name = name.map_or_else(|| host_of(dir), |item| item.name.clone());
        let crumbs = address::crumbs(dir, name).into_iter();
        crumbs
            .map(|(name, path)| (name.into(), Page::Remote(path)))
            .collect()
    }

    /// Goes to an address that was typed. False if it is no address of a server.
    pub(super) fn go_to_address(
        &mut self,
        text: &str,
        input: &Entity<Input>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Below the open folder of the server, like for local folders.
        let below = match &self.page {
            Page::Remote(dir) if !text.starts_with(['/', '~']) && !text.contains("://") => {
                Some(address::child(dir, text).display().to_string())
            }
            _ => None,
        };
        match pool::complete(below.as_deref().unwrap_or(text)) {
            None => false,
            Some(Ok(address)) => {
                self.close_address(window, cx);
                let page = Page::Remote(address);
                if self.page == page {
                    self.read_folder(cx);
                }
                self.go(page, cx);
                true
            }
            Some(Err(problem)) => {
                input.update(cx, |input, cx| input.set_error(true, cx));
                self.report(problem, cx);
                true
            }
        }
    }

    // Questions

    /// Before each frame: asks what a server wants to know.
    pub(super) fn continue_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.servers.window = Some(window.window_handle().window_id());
        if self.servers.wanted.is_some() && self.servers.panel.is_none() {
            cx.defer_in(window, |this, window, cx| {
                if let Some(ask) = this.servers.wanted.take() {
                    this.ask_about_server(ask, window, cx);
                }
            });
        }
    }

    pub(super) fn ask_to_delete(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_about_server(Ask::Delete(paths), window, cx);
    }

    fn ask_about_server(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if self.servers.panel.is_some() {
            return;
        }
        self.menu = None;
        let question = cx.new(|cx| ServerQuestion::new(ask, window, cx));
        let events = cx.subscribe_in(&question, window, |this, _, event, window, cx| {
            this.close_server_panel(window, cx);
            match event {
                QuestionEvent::Close => {}
                QuestionEvent::Answered(note) => {
                    if let Some(note) = note {
                        this.report(note.clone(), cx);
                    }
                    this.read_folder(cx);
                }
                QuestionEvent::Delete(paths) => {
                    this.work.select.extend(this.neighbor());
                    let id = window.window_handle().window_id();
                    let paths = paths.clone();
                    this.work
                        .operations
                        .update(cx, |all, cx| all.delete(paths, id, cx));
                }
            }
        });
        self.servers.panel = Some(Panel {
            view: question.into(),
            _events: events,
        });
        cx.notify();
    }

    fn close_server_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.servers.panel = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // The form

    pub fn add_server(
        &mut self,
        category: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_server_form(Place::New(category), None, window, cx);
    }

    pub fn edit_server(&mut self, item: &Item, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(entry) = &item.entry {
            let place = Place::Change(Box::new(item.clone()));
            self.open_server_form(place, Some(entry.clone()), window, cx);
        }
    }

    fn open_server_form(
        &mut self,
        place: Place,
        old: Option<SideEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.servers.panel.is_some() || self.sidebar_folder(cx).is_none() {
            return;
        }
        self.menu = None;
        let icons = self.icons.clone();
        let form = cx.new(|cx| ServerPanel::new(old, icons, window, cx));
        let events = cx.subscribe_in(
            &form,
            window,
            move |this, form, event, window, cx| match event {
                FormEvent::Close => this.close_server_panel(window, cx),
                FormEvent::Save(filled) => this.save_server(&place, filled, window, cx),
                FormEvent::AskKeyFile => {
                    let wanted = Wanted {
                        title: "Choose your key file",
                        button: "Choose",
                        files: true,
                    };
                    let form = form.clone();
                    let set = move |_: &mut Self,
                                    path: PathBuf,
                                    _: &mut Window,
                                    cx: &mut Context<Self>| {
                        form.update(cx, |form, cx| form.set_key_file(path, cx));
                    };
                    let start = std::env::home_dir().map(|home| home.join(".ssh"));
                    let start = start.filter(|dir| dir.is_dir());
                    this.ask_path(wanted, start, set, window, cx);
                }
            },
        );
        self.servers.panel = Some(Panel {
            view: form.into(),
            _events: events,
        });
        cx.notify();
    }

    fn save_server(
        &mut self,
        place: &Place,
        filled: &Filled,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Target::Server(server) = &filled.entry.target else {
            return;
        };
        let Some(folder) = self.sidebar_folder(cx) else {
            return;
        };
        let key = server.key();
        let (result, start) = match place {
            Place::New(category) => (
                folder
                    .add(category.as_deref(), None, &filled.entry)
                    .map(drop),
                Some(server.start()),
            ),
            Place::Change(item) => (folder.change(item, &filled.entry).map(drop), None),
        };
        // The form stays open with everything in it, and the reason is below the page.
        if self.sidebar_changed(result, cx).is_none() {
            return;
        }
        self.close_server_panel(window, cx);
        if let Place::Change(old) = place
            && old.server().is_some_and(|old| old.key() != key)
        {
            self.forget_server(old);
        }
        if let Some(secret) = filled.secret.clone() {
            pool::use_secret(&key, Some(secret.clone()));
            // A connection with the old password must not stay.
            pool::drop_connection(&server.start());
            if filled.keep {
                let saved = smol::unblock(move || crate::remote::secrets::save(&key, &secret));
                cx.spawn(async move |this, cx| {
                    if saved.await.is_err() {
                        let text = "The password store did not take the password, so usrfm asks \
                                    for it next time.";
                        this.update(cx, |this, cx| this.report(text.into(), cx))
                            .ok();
                    }
                })
                .detach();
            }
        }
        match start {
            Some(start) => self.go(Page::Remote(start), cx),
            None if matches!(self.page, Page::Remote(_)) => self.read_folder(cx),
            None => {}
        }
    }

    // The sidebar

    /// The files of the sidebar were read.
    pub(super) fn use_servers(&mut self) {
        let servers = self.own.files.all().filter_map(Item::server);
        pool::set_saved(servers.cloned().collect());
    }

    /// The page of an entry with a server.
    pub(super) fn server_page(&self, item: &Item) -> Option<Page> {
        item.server().map(|server| Page::Remote(server.start()))
    }

    /// Whether the open page is below this entry.
    pub(super) fn is_server_open(&self, item: &Item) -> bool {
        let (Some(server), Page::Remote(dir)) = (item.server(), &self.page) else {
            return false;
        };
        let start = server.start();
        address::same_server(dir, &start) && (start.ends_with("~") || dir.starts_with(&start))
    }

    pub(super) fn server_icon(item: &Item) -> Option<Icon> {
        item.server().map(|server| usual_icon(server.kind))
    }

    /// The state of the connection at the end of a line in the sidebar, and in words.
    pub(super) fn server_state(&self, item: &Item, theme: Theme) -> Option<(Div, String)> {
        let server = item.server()?;
        let key = server.key();
        let (color, words) = match self.servers.links.get(&key) {
            Some(Link::Connecting) => (Some(theme.track), "Connecting".to_string()),
            Some(Link::Offline(why)) => (Some(theme.danger), format!("Not connected: {why}")),
            Some(Link::Connected) if pool::is_connected(&server.start()) => {
                (Some(theme.accent), "Connected".into())
            }
            _ => (None, "Not connected".into()),
        };
        let dot = div()
            .debug_selector(|| format!("server state {words}"))
            .flex_none()
            .size(px(6.))
            .rounded_full()
            .when_some(color, |dot, color| dot.bg(color));
        Some((dot, format!("{key}\n{words}")))
    }

    pub(super) fn is_server_connected(&self, item: &Item) -> bool {
        item.server()
            .is_some_and(|server| pool::is_connected(&server.start()))
    }

    pub(super) fn disconnect(&mut self, item: &Item, cx: &mut Context<Self>) {
        let Some(server) = item.server() else { return };
        pool::drop_connection(&server.start());
        self.servers.links.remove(&server.key());
        if self.is_server_open(item) {
            self.go(Page::Computer, cx);
        }
        cx.notify();
    }

    /// The entry is gone. Nothing else needs its password.
    pub(super) fn forget_server(&mut self, item: &Item) {
        let Some(key) = item.server().map(remote::Server::key) else {
            return;
        };
        let mut others = self.own.files.all().filter_map(Item::server);
        if others.any(|server| server.key() == key) {
            return;
        }
        pool::use_secret(&key, None);
        self.servers.links.remove(&key);
        // Without a password store there is nothing to forget.
        smol::unblock(move || crate::remote::secrets::forget(&key).ok()).detach();
    }

    /// Keeps a folder on a server in the sidebar.
    pub(super) fn add_server_folder(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let (Some(mut server), Some((_, path))) = (pool::server_of(dir), address::split(dir))
        else {
            return;
        };
        server.folder = path;
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let entry = SideEntry {
            name: name.into_owned(),
            target: Target::Server(Box::new(server)),
            icon: None,
            color: None,
        };
        if let Some(folder) = self.sidebar_folder(cx) {
            let added = folder.add(None, None, &entry);
            self.sidebar_changed(added, cx);
        }
    }
}

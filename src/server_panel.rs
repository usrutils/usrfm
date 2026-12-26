// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The form for a server in the sidebar.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, SharedString, Stateful, Subscription, Window, div, prelude::*, px,
};

use crate::format;
use crate::icon::{Icon, IconSet};
use crate::input::{Input, InputEvent};
use crate::remote::secrets::{self, Secret};
use crate::remote::{
    Error, HostKey, Kind, Server, SignIn, address, host_keys, pool, server, ssh_config,
};
use crate::server_files::short;
use crate::server_question::{
    NO_STORE, buttons, capital, choice, column, cross, field, header, key_box, open_text, panel,
    problem, shade,
};
use crate::settings_page::move_focus;
use crate::sidebar_files::{Entry, Target};
use crate::theme::Theme;
use crate::widgets::{action_button, button, keyboard, segment, segments, tip};

const LABEL: f32 = 116.;
const ICONS: [(Icon, &str); 12] = [
    (Icon::Computer, "Computer"),
    (Icon::Disk, "Disk"),
    (Icon::Folder, "Folder"),
    (Icon::Home, "House"),
    (Icon::Documents, "Documents"),
    (Icon::Pictures, "Pictures"),
    (Icon::Music, "Music"),
    (Icon::Videos, "Videos"),
    (Icon::Downloads, "Downloads"),
    (Icon::Archive, "Archive"),
    (Icon::Code, "Code"),
    (Icon::Lock, "Lock"),
];

/// What the user filled in.
pub struct Filled {
    pub entry: Entry,
    /// Typed just now. None: what was known stays.
    pub secret: Option<Secret>,
    /// Put it into the password store.
    pub keep: bool,
}

pub enum FormEvent {
    Close,
    Save(Box<Filled>),
    AskKeyFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Host,
    Port,
    User,
    KeyFile,
    Folder,
    Region,
    AccessKey,
    Secret,
}

const FIELDS: [Field; 9] = [
    Field::Name,
    Field::Host,
    Field::Port,
    Field::User,
    Field::KeyFile,
    Field::Folder,
    Field::Region,
    Field::AccessKey,
    Field::Secret,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Only for entries that have it, from a typed address or a hand-made file.
    Any,
    Password,
    KeyFile,
    Agent,
}

/// What came out of "Test connection".
enum Test {
    Running,
    Good(String),
    Bad(String),
    /// The user has to look at the key first.
    Key(Box<HostKey>),
}

pub struct ServerPanel {
    /// The entry that is changed. None: a new one.
    old: Option<Entry>,
    kind: Kind,
    way: Way,
    path_style: bool,
    icon: Option<Icon>,
    color: Option<&'static str>,
    keep: bool,
    has_store: Option<bool>,
    inputs: [Entity<Input>; 9],
    wrong: Option<(Field, String)>,
    test: Option<Test>,
    /// Counts tests, so an old one cannot answer for a newer one.
    tests: usize,
    icons: Rc<IconSet>,
    focus: FocusHandle,
    _events: Vec<Subscription>,
}

impl EventEmitter<FormEvent> for ServerPanel {}

impl Focusable for ServerPanel {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ServerPanel {
    pub fn new(
        old: Option<Entry>,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let server = match old.as_ref().map(|entry| &entry.target) {
            Some(Target::Server(server)) => (**server).clone(),
            _ => Server {
                kind: Kind::Sftp,
                sign_in: SignIn::Password,
                path_style: true,
                ..Server::default()
            },
        };
        let mut events = Vec::new();
        let inputs = FIELDS.map(|name| {
            let text = first_text(name, old.as_ref(), &server);
            let input = cx.new(|cx| {
                let input = Input::new(text, "", cx).tab_stop();
                if name == Field::Secret {
                    input.secret()
                } else {
                    input
                }
            });
            events.push(cx.subscribe_in(&input, window, Self::on_input));
            events.push(cx.observe(&input, move |this, _, cx| {
                // Also sent when only the cursor moved, but a new look costs nothing.
                if this.wrong.as_ref().is_some_and(|(wrong, _)| *wrong == name) {
                    this.wrong = None;
                }
                cx.notify();
            }));
            input
        });
        let mut form = Self {
            kind: server.kind,
            way: match server.sign_in {
                SignIn::Any => Way::Any,
                SignIn::Password => Way::Password,
                SignIn::KeyFile(_) => Way::KeyFile,
                SignIn::Agent => Way::Agent,
            },
            path_style: server.path_style,
            icon: old.as_ref().and_then(|entry| entry.icon),
            color: old.as_ref().and_then(|entry| entry.color),
            keep: true,
            has_store: None,
            inputs,
            wrong: None,
            test: None,
            tests: 0,
            icons,
            focus: cx.focus_handle(),
            _events: events,
            old,
        };
        form.write_hints(cx);
        window.focus(&form.input(Field::Host).focus_handle(cx), cx);
        let has_store = smol::unblock(secrets::has_store);
        cx.spawn(async move |this, cx| {
            let has_store = has_store.await;
            this.update(cx, |this, cx| {
                this.has_store = Some(has_store);
                cx.notify();
            })
            .ok();
        })
        .detach();
        form
    }

    fn input(&self, field: Field) -> &Entity<Input> {
        &self.inputs[field as usize]
    }

    fn text(&self, field: Field, cx: &gpui::App) -> String {
        let text = self.input(field).read(cx).text();
        // A password can start or end with a space.
        match field {
            Field::Secret => text.into(),
            _ => text.trim().into(),
        }
    }

    fn write_hints(&mut self, cx: &mut Context<Self>) {
        let is_s3 = self.kind == Kind::S3;
        let is_new = self.old.is_none();
        for name in FIELDS {
            let hint = match name {
                Field::Name => "Like Web server",
                Field::Host if is_s3 => "https://s3.example.org",
                Field::Host => "host.example.org",
                Field::Port if self.kind == Kind::Sftp => "22",
                Field::Port => "21",
                Field::User if is_s3 => "Name of the bucket",
                Field::User if self.kind == Kind::Sftp => "User name",
                Field::User => "anonymous",
                Field::KeyFile => "~/.ssh/id_ed25519",
                Field::Folder if is_s3 => "The whole bucket",
                Field::Folder => "The home folder",
                Field::Region => "us-east-1",
                Field::AccessKey => "Access key",
                Field::Secret if !is_new => "Unchanged",
                Field::Secret if self.way == Way::KeyFile && !is_s3 => "Only if the key has one",
                Field::Secret => "Asked when it is needed",
            };
            self.input(name)
                .update(cx, |input, cx| input.set_placeholder(hint, cx));
        }
    }

    fn on_input(
        &mut self,
        input: &Entity<Input>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submit => self.save(window, cx),
            // Escape leaves the field first, so one key does not throw a whole form away.
            InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                window.focus(&self.focus, cx);
            }
            InputEvent::Cancel => {}
        }
    }

    pub fn set_key_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let text = short(&path);
        self.input(Field::KeyFile)
            .update(cx, |input, cx| input.set_text(text, cx));
        cx.notify();
    }

    fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.kind = kind;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.wrong = None;
        self.test = None;
        self.write_hints(cx);
        cx.notify();
    }

    /// The server as it is filled in, or what is wrong.
    fn server(&self, cx: &gpui::App) -> Result<Server, (Field, String)> {
        let text = |field| self.text(field, cx);
        let mut host = text(Field::Host);
        let folder = text(Field::Folder);
        if address::clean(&folder).is_none() {
            return Err((Field::Folder, "This is not a folder on a server".into()));
        }
        let mut server = Server {
            kind: self.kind,
            folder,
            user: text(Field::User),
            ..Server::default()
        };
        if self.kind == Kind::S3 {
            if !host.contains("://") && !host.is_empty() {
                host = format!("https://{host}");
            }
            let place = host
                .strip_prefix("https://")
                .or_else(|| host.strip_prefix("http://"));
            let Some(place) = place else {
                return Err((Field::Host, "It starts with https://".into()));
            };
            let place = place.trim_end_matches('/');
            let (name, port) =
                address::split_port(place).map_err(|problem| (Field::Host, problem))?;
            if let Some(problem) = address::host_problem(&name) {
                return Err((Field::Host, problem.into()));
            }
            if server.user.is_empty() || !address::is_user(&server.user) {
                return Err((Field::User, "Enter the name of the bucket".into()));
            }
            server.access_key = text(Field::AccessKey);
            if server.access_key.is_empty() {
                return Err((Field::AccessKey, "Enter the access key".into()));
            }
            server.host = name;
            server.port = port;
            server.endpoint = host.trim_end_matches('/').into();
            server.region = Some(text(Field::Region))
                .filter(|region| !region.is_empty())
                .unwrap_or_else(|| "us-east-1".into());
            server.path_style = self.path_style;
            return Ok(server);
        }
        // A whole address can be pasted into the first field.
        if let Some(pasted) = address::parse(&host) {
            let pasted = pasted.map_err(|problem| (Field::Host, problem))?;
            host = match pasted.port {
                Some(port) => format!("{}:{port}", pasted.host),
                None => pasted.host,
            };
            if server.user.is_empty() {
                server.user = pasted.user.unwrap_or_default();
            }
            if server.folder.is_empty() && pasted.path != "/" {
                server.folder = pasted.path;
            }
        }
        let (name, port) = address::split_port(&host).map_err(|problem| (Field::Host, problem))?;
        if let Some(problem) = address::host_problem(&name) {
            return Err((Field::Host, problem.into()));
        }
        server.host = name;
        server.port = port;
        let port = text(Field::Port);
        if !port.is_empty() {
            let number = port.parse::<u16>().ok().filter(|&port| port > 0);
            let wrong = || (Field::Port, "A port is a number between 1 and 65535".into());
            server.port = Some(number.ok_or_else(wrong)?);
        }
        server.port = server.port.filter(|&port| Some(port) != self.kind.port());
        if server.user.is_empty() {
            server.user = server::usual_user(self.kind, &server.host);
        }
        if !address::is_user(&server.user) {
            return Err((Field::User, "This is not a user name".into()));
        }
        server.sign_in = match self.way {
            _ if self.kind != Kind::Sftp => SignIn::Password,
            Way::Any => SignIn::Any,
            Way::Password => SignIn::Password,
            Way::Agent => SignIn::Agent,
            Way::KeyFile => {
                let path = text(Field::KeyFile);
                if path.is_empty() {
                    return Err((Field::KeyFile, "Choose the file with your key".into()));
                }
                let path = ssh_config::expand(&path);
                if !path.is_absolute() {
                    return Err((
                        Field::KeyFile,
                        "Enter the whole path, like ~/.ssh/key".into(),
                    ));
                }
                SignIn::KeyFile(path)
            }
        };
        Ok(server)
    }

    fn secret(&self, cx: &gpui::App) -> Option<Secret> {
        let is_used = self.kind != Kind::Sftp || self.way != Way::Agent;
        let text = self.text(Field::Secret, cx);
        (is_used && !text.is_empty()).then(|| Secret::new(text))
    }

    /// Goes to the first field that is wrong.
    fn checked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Server> {
        cx.notify();
        match self.server(cx) {
            Ok(server) => {
                self.wrong = None;
                Some(server)
            }
            Err((field, text)) => {
                window.focus(&self.input(field).focus_handle(cx), cx);
                self.wrong = Some((field, text));
                None
            }
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.checked(window, cx) else {
            return;
        };
        let name = self.text(Field::Name, cx).replace(char::is_control, " ");
        let name = match (name.is_empty(), self.kind) {
            (false, _) => name,
            (true, Kind::S3) => server.user.clone(),
            (true, _) => server.host.clone(),
        };
        let entry = Entry {
            name,
            target: Target::Server(Box::new(server)),
            icon: self.icon,
            color: self.color,
        };
        cx.emit(FormEvent::Save(Box::new(Filled {
            entry,
            secret: self.secret(cx),
            keep: self.keep && self.has_store != Some(false),
        })));
    }

    // Test connection

    fn start_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.checked(window, cx) else {
            return;
        };
        self.tests += 1;
        let test = self.tests;
        self.test = Some(Test::Running);
        let secret = self.secret(cx);
        let result = smol::unblock(move || try_out(&server, secret));
        cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                if this.tests != test || !matches!(this.test, Some(Test::Running)) {
                    return;
                }
                this.test = Some(match result {
                    Ok(text) => Test::Good(text),
                    Err(Error::UnknownKey(key)) => Test::Key(key),
                    Err(Error::ChangedKey(key)) => Test::Bad(changed_key(&key)),
                    Err(error) => Test::Bad(capital(&error.to_string()) + "."),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Test::Key(key)) = &self.test else {
            return;
        };
        match host_keys::accept(key) {
            Ok(()) => self.start_test(window, cx),
            Err(error) => {
                self.test = Some(Test::Bad(capital(&error.to_string()) + "."));
                cx.notify();
            }
        }
    }

    // Drawing

    fn row(&self, label: &'static str, control: impl IntoElement, theme: Theme) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .w(px(LABEL))
                    .flex_none()
                    .text_color(theme.muted)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(control))
    }

    fn box_of(&self, name: Field, theme: Theme, window: &Window, cx: &gpui::App) -> Div {
        let input = self.input(name);
        let is_editing = input.focus_handle(cx).is_focused(window);
        let is_wrong = self.wrong.as_ref().is_some_and(|(wrong, _)| *wrong == name);
        field(input, is_editing, is_wrong, theme)
            .debug_selector(move || format!("server field {name:?}"))
    }

    /// A field with its name, and below it what is wrong.
    fn line(
        &self,
        label: &'static str,
        name: Field,
        theme: Theme,
        window: &Window,
        cx: &gpui::App,
    ) -> Div {
        let content = self.box_of(name, theme, window, cx);
        self.row(label, self.with_problem(content, &[name], theme), theme)
    }

    fn with_problem(&self, content: Div, names: &[Field], theme: Theme) -> Div {
        let wrong = self.wrong.as_ref();
        let wrong = wrong.filter(|(wrong, _)| names.contains(wrong));
        column(5.)
            .child(content)
            .children(wrong.map(|(_, text)| problem(text.clone(), theme).text_size(px(12.))))
    }

    fn kinds(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let kinds = [("SFTP", Kind::Sftp), ("FTP", Kind::Ftps), ("S3", Kind::S3)];
        let is_chosen = |kind| self.kind == kind || (kind == Kind::Ftps && self.kind == Kind::Ftp);
        let kinds = kinds.map(|(name, kind)| {
            let chosen = is_chosen(kind);
            segment(name, chosen, theme).on_click(cx.listener(move |this, _, _, cx| {
                if !chosen {
                    this.set_kind(kind, cx);
                }
            }))
        });
        div().flex().child(segments(theme).children(kinds))
    }

    fn ways(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let any = matches!(
            self.old.as_ref().map(|entry| &entry.target),
            Some(Target::Server(server)) if server.sign_in == SignIn::Any
        );
        let ways = [
            ("Automatic", Way::Any),
            ("Password", Way::Password),
            ("Key file", Way::KeyFile),
            ("SSH agent", Way::Agent),
        ];
        let ways = ways.into_iter().filter(|(_, way)| any || *way != Way::Any);
        let ways: Vec<_> = ways
            .map(|(name, way)| {
                segment(name, self.way == way, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.way = way;
                        this.changed(cx);
                    },
                ))
            })
            .collect();
        div().flex().child(segments(theme).children(ways))
    }

    fn icon_row(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let usual = usual_icon(self.kind);
        let chosen = self.icon.unwrap_or(usual);
        div()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .children(ICONS.map(|(icon, name)| {
                let is_chosen = icon == chosen;
                let color = if is_chosen { theme.accent } else { theme.muted };
                let choice = div()
                    .id(SharedString::from(format!("server icon {name}")))
                    .debug_selector(|| format!("server icon {name}"))
                    .size(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .bg(if is_chosen {
                        theme.selected
                    } else {
                        theme.raised
                    })
                    .cursor_pointer()
                    .when(!is_chosen, |choice| {
                        choice.hover(|choice| choice.bg(theme.hover))
                    })
                    .tooltip(tip(name))
                    .child(self.icons.draw(icon, 17., color))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.icon = Some(icon).filter(|icon| *icon != usual);
                        cx.notify();
                    }));
                keyboard(choice, theme)
            }))
    }

    fn rows(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let line = |label, name, cx: &mut Context<Self>| {
            self.line(label, name, theme, window, cx).into_any_element()
        };
        let note = |text: &'static str| {
            let text = div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(theme.muted)
                .child(text);
            self.row("", text, theme).into_any_element()
        };
        let mut rows = vec![
            self.row("Type", self.kinds(theme, cx), theme)
                .into_any_element(),
        ];
        if self.kind == Kind::S3 {
            rows.extend([
                line("Address", Field::Host, cx),
                line("Region", Field::Region, cx),
                line("Bucket", Field::User, cx),
                line("Access key", Field::AccessKey, cx),
                line("Secret key", Field::Secret, cx),
                self.store_row(theme, cx),
            ]);
            let on = self.path_style;
            let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.path_style = !on;
                this.changed(cx);
            });
            let style = choice("Bucket in the path", "path style", on, theme, toggle);
            rows.push(self.row("", style, theme).into_any_element());
            if self.text(Field::Host, cx).starts_with("http://") {
                rows.push(self.row("", self.warning(theme), theme).into_any_element());
            }
        } else {
            let places = div()
                .flex()
                .gap(px(8.))
                .child(self.box_of(Field::Host, theme, window, cx).flex_1())
                .child(self.box_of(Field::Port, theme, window, cx).w(px(76.)));
            let places = self.with_problem(places, &[Field::Host, Field::Port], theme);
            rows.push(self.row("Address, port", places, theme).into_any_element());
            rows.push(line("User", Field::User, cx));
        }
        match self.kind {
            Kind::Sftp => {
                rows.push(
                    self.row("Sign in with", self.ways(theme, cx), theme)
                        .into_any_element(),
                );
                match self.way {
                    Way::Any | Way::Password => {
                        rows.push(line("Password", Field::Secret, cx));
                        rows.push(self.store_row(theme, cx));
                    }
                    Way::Agent => rows.push(note(
                        "usrfm asks the SSH agent that runs on this computer. Your keys stay there.",
                    )),
                    Way::KeyFile => {
                        let browse = keyboard(button("Browse", theme), theme).h(px(34.)).on_click(
                            cx.listener(|_, _, _, cx| cx.emit(FormEvent::AskKeyFile)),
                        );
                        let file = div()
                            .flex()
                            .gap(px(8.))
                            .child(self.box_of(Field::KeyFile, theme, window, cx).flex_1())
                            .child(browse);
                        let file = self.with_problem(file, &[Field::KeyFile], theme);
                        rows.push(self.row("Key file", file, theme).into_any_element());
                        rows.push(line("Passphrase", Field::Secret, cx));
                        rows.push(self.store_row(theme, cx));
                    }
                }
            }
            Kind::Ftp | Kind::Ftps => {
                rows.push(line("Password", Field::Secret, cx));
                rows.push(self.store_row(theme, cx));
                let on = self.kind == Kind::Ftps;
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_kind(if on { Kind::Ftp } else { Kind::Ftps }, cx);
                });
                let encrypt = choice("Encrypt the connection", "encrypt", on, theme, toggle);
                rows.push(self.row("", encrypt, theme).into_any_element());
                if !on {
                    rows.push(self.row("", self.warning(theme), theme).into_any_element());
                }
            }
            Kind::S3 => {}
        }
        rows.push(line("Folder to open", Field::Folder, cx));
        rows.push(line("Name", Field::Name, cx));
        rows.push(
            self.row("Icon", self.icon_row(theme, cx), theme)
                .into_any_element(),
        );
        rows
    }

    fn warning(&self, theme: Theme) -> Div {
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(theme.danger)
            .child(open_text(self.kind))
    }

    /// Below the password: whether it is kept.
    fn store_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.has_store == Some(false) {
            let note = div()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(NO_STORE);
            return self.row("", note, theme).into_any_element();
        }
        let keep = self.keep;
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.keep = !keep;
            cx.notify();
        });
        let text = "Keep it in the password store";
        let store = choice(text, "keep secret", keep, theme, toggle);
        self.row("", store, theme).into_any_element()
    }

    fn test_view(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let view = column(10.)
            .debug_selector(|| "server test".into())
            .flex_none()
            .line_height(px(19.));
        Some(match self.test.as_ref()? {
            Test::Running => view.text_color(theme.muted).child("Connecting"),
            Test::Good(text) => view.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(self.icons.draw(Icon::Check, 16., theme.accent))
                    .child(div().flex_1().min_w_0().child(text.clone())),
            ),
            Test::Bad(text) => view.child(problem(text.clone(), theme)),
            Test::Key(key) => view
                .child(
                    "This server is new for usrfm. Is this the key you got from the people who \
                     run it?",
                )
                .child(key_box(key, theme))
                .child(
                    buttons().child(
                        action_button("Trust this key", false, true, theme)
                            .on_click(cx.listener(|this, _, window, cx| this.trust(window, cx))),
                    ),
                ),
        })
    }

    fn footer(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let is_testing = matches!(self.test, Some(Test::Running));
        let test = action_button("Test connection", false, !is_testing, theme).when(
            !is_testing,
            |button| {
                button.on_click(cx.listener(|this, _, window, cx| this.start_test(window, cx)))
            },
        );
        let name = if self.old.is_some() { "Save" } else { "Add" };
        div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(test)
            .child(div().flex_1())
            .child(
                action_button("Cancel", false, true, theme)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FormEvent::Close))),
            )
            .child(
                action_button(name, true, true, theme)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
    }
}

/// The text of a field when the form opens.
fn first_text(name: Field, old: Option<&Entry>, server: &Server) -> String {
    let Some(entry) = old else {
        return String::new();
    };
    match name {
        Field::Name => entry.name.clone(),
        Field::Host if server.kind == Kind::S3 => server.endpoint.clone(),
        Field::Host => server.host.clone(),
        Field::Port if server.kind == Kind::S3 => String::new(),
        Field::Port => server.port.map(|port| port.to_string()).unwrap_or_default(),
        Field::User => server.user.clone(),
        Field::KeyFile => match &server.sign_in {
            SignIn::KeyFile(path) => short(path),
            _ => String::new(),
        },
        Field::Folder => server.folder.clone(),
        Field::Region => server.region.clone(),
        Field::AccessKey => server.access_key.clone(),
        // Never shown again.
        Field::Secret => String::new(),
    }
}

/// Connects like the page would, and looks into the first folder.
fn try_out(server: &Server, secret: Option<Secret>) -> Result<String, Error> {
    let secret = secret.or_else(|| pool::known_secret(&server.key()));
    let source = pool::connect(server, secret.as_ref())?;
    let (_, path) = address::split(&server.start()).ok_or(Error::NotFound)?;
    let path = if path == address::HOME {
        source.home()?
    } else {
        path
    };
    let listing = source.list(&path).map_err(|error| match error {
        Error::NotFound | Error::Denied | Error::Other(_) => {
            Error::Other(format!("connected, but {path} cannot be opened: {error}"))
        }
        error => error,
    })?;
    let count = listing.items.len() + listing.left_out;
    Ok(format!(
        "It works. There are {} in {path}.",
        format::count(count, "entry", "entries")
    ))
}

/// Why nothing goes on when a server has another key.
pub fn changed_key(key: &HostKey) -> String {
    let file = key.known_in.as_ref();
    let file = file.map(|file| short(file)).unwrap_or_default();
    format!(
        "{} has another key than the one in {file}. Someone may be between you and the server, so \
         usrfm does not connect. If you know that the key was changed, remove the old one from \
         this file.",
        capital(&key.host)
    )
}

pub fn usual_icon(kind: Kind) -> Icon {
    match kind {
        Kind::S3 => Icon::Disk,
        Kind::Sftp | Kind::Ftp | Kind::Ftps => Icon::Computer,
    }
}

impl Render for ServerPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let title = if self.old.is_some() {
            "Edit the server"
        } else {
            "Add a server"
        };
        let close: Stateful<Div> =
            cross(theme).on_click(cx.listener(|_, _, _, cx| cx.emit(FormEvent::Close)));
        let rows = div()
            .id("server rows")
            .flex_1()
            .min_h_0()
            // Room for the rings of the keyboard focus.
            .mx(px(-4.))
            .px(px(4.))
            .py(px(2.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(
                self.rows(theme, window, cx)
                    .into_iter()
                    .map(|row| div().flex_none().child(row)),
            );
        let test = self.test_view(theme, cx);
        let panel = panel("server form", 560., window, theme)
            .gap(px(18.))
            .child(header(title.into(), close))
            .child(rows)
            .children(test)
            .child(self.footer(theme, cx));
        shade(panel, &self.focus, window, theme).on_key_down(cx.listener(
            |_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(FormEvent::Close);
                    cx.stop_propagation();
                } else {
                    move_focus(event, window, cx);
                }
            },
        ))
    }
}

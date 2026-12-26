// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What usrfm has to ask about servers: a password, a key it does not know yet, and whether
//! files should really be deleted.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Stateful,
    Subscription, Window, black, div, prelude::*, px,
};

use crate::format;
use crate::frame::rounding;
use crate::input::{Input, InputEvent};
use crate::motion::drop_in;
use crate::operations::describe;
use crate::remote::secrets::{self, NoStore, Secret};
use crate::remote::transfer::{self, Count};
use crate::remote::{self, Error, HostKey, Kind, SecretKind, Wanted, host_keys, pool};
use crate::settings_page::move_focus;
use crate::theme::{MONO, SANS, Theme};
use crate::widgets::{action_button, danger_button, heading, mono, switch, window_glyph};

const CLOSE: &str = "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5";

#[derive(Debug, Clone)]
pub enum Ask {
    /// The address that needs it.
    Secret(PathBuf, Wanted),
    Key(Box<HostKey>),
    Delete(Vec<PathBuf>),
}

pub enum QuestionEvent {
    Close,
    /// Try again now. The text is something the user should know.
    Answered(Option<String>),
    Delete(Vec<PathBuf>),
}

pub struct ServerQuestion {
    ask: Ask,
    input: Entity<Input>,
    /// Put the password into the password store.
    keep: bool,
    /// None while nobody knows.
    has_store: Option<bool>,
    is_busy: bool,
    problem: Option<String>,
    count: Option<Count>,
    stop: Arc<AtomicBool>,
    focus: FocusHandle,
    _events: Subscription,
}

impl EventEmitter<QuestionEvent> for ServerQuestion {}

impl Focusable for ServerQuestion {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for ServerQuestion {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl ServerQuestion {
    pub fn new(ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hint = match &ask {
            Ask::Secret(_, wanted) => secret_name(wanted.what),
            _ => "",
        };
        let input = cx.new(|cx| Input::new("", hint, cx).secret().tab_stop());
        let events = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Submit => this.sign_in(cx),
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    cx.emit(QuestionEvent::Close);
                }
                InputEvent::Cancel => {}
            },
        );
        let mut question = Self {
            input,
            keep: true,
            has_store: None,
            is_busy: false,
            problem: None,
            count: None,
            stop: Arc::default(),
            focus: cx.focus_handle(),
            _events: events,
            ask,
        };
        match &question.ask {
            Ask::Secret(..) => {
                window.focus(&question.input.focus_handle(cx), cx);
                question.look_for_store(cx);
            }
            Ask::Key(_) => window.focus(&question.focus, cx),
            Ask::Delete(paths) => {
                let paths = paths.clone();
                window.focus(&question.focus, cx);
                question.count(paths, cx);
            }
        }
        question
    }

    fn look_for_store(&mut self, cx: &mut Context<Self>) {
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
    }

    fn count(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let stop = self.stop.clone();
        let count = smol::unblock(move || transfer::count(&paths, &stop));
        cx.spawn(async move |this, cx| {
            let count = count.await;
            this.update(cx, |this, cx| {
                match count {
                    Ok(count) => this.count = Some(count),
                    Err(error) => {
                        this.problem = Some(format!("Cannot look at everything in there: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tries the password. The question stays open while it is wrong.
    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Ask::Secret(address, _) = &self.ask else {
            return;
        };
        let secret = Secret::new(self.input.read(cx).text());
        if self.is_busy || secret.reveal().is_empty() {
            return;
        }
        self.is_busy = true;
        self.problem = None;
        cx.notify();
        let (address, keep) = (address.clone(), self.keep && self.has_store != Some(false));
        let answer = smol::unblock(move || pool::answer(&address, secret, keep));
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.is_busy = false;
                match answer {
                    Ok(Ok(())) => cx.emit(QuestionEvent::Answered(None)),
                    Ok(Err(NoStore)) => cx.emit(QuestionEvent::Answered(Some(
                        "The password store did not take it, so usrfm asks again next time.".into(),
                    ))),
                    Err(Error::UnknownKey(key)) => this.ask = Ask::Key(key),
                    Err(error) => {
                        this.problem = Some(capital(&error.to_string()) + ".");
                        this.input.update(cx, |input, cx| input.select_all_text(cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let Ask::Key(key) = &self.ask else { return };
        match host_keys::accept(key) {
            Ok(()) => cx.emit(QuestionEvent::Answered(None)),
            Err(error) => self.problem = Some(capital(&error.to_string()) + "."),
        }
        cx.notify();
    }

    fn secret_view(
        &self,
        address: &std::path::Path,
        wanted: Wanted,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let server = remote::address::split(address).map(|(server, _)| server);
        let text = match wanted.what {
            SecretKind::Password => "Password for",
            SecretKind::Passphrase => "Passphrase of the key file for",
            SecretKind::SecretKey => "Secret key for",
        };
        let is_editing = self.input.focus_handle(cx).is_focused(window);
        let open = pool::server_of(address).filter(|server| server.is_open_text());
        let has_text = !self.input.read(cx).text().is_empty();
        let connect = action_button(
            if self.is_busy {
                "Connecting"
            } else {
                "Connect"
            },
            true,
            has_text && !self.is_busy,
            theme,
        )
        .when(has_text && !self.is_busy, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.sign_in(cx)))
        });
        column(16.)
            .child(
                column(4.)
                    .child(div().text_color(theme.muted).child(text))
                    .child(mono(server.unwrap_or_default()).truncate()),
            )
            .child(field(&self.input, is_editing, false, theme))
            .children(
                open.map(|server| div().text_color(theme.danger).child(open_text(server.kind))),
            )
            .child(match self.has_store {
                Some(false) => div()
                    .text_color(theme.muted)
                    .line_height(px(19.))
                    .child(NO_STORE),
                _ => {
                    let keep = self.keep;
                    choice(
                        "Keep it in the password store",
                        "keep secret",
                        keep,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.keep = !keep;
                            cx.notify();
                        }),
                    )
                }
            })
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(buttons().child(self.cancel(theme, cx)).child(connect))
    }

    fn key_view(&self, key: &HostKey, theme: Theme, cx: &mut Context<Self>) -> Div {
        column(16.)
            .child(
                div()
                    .text_color(theme.muted)
                    .line_height(px(20.))
                    .child(format!(
                        "usrfm has not been connected to {} before. Compare its key with the one \
                         you got from the people who run it. If they are the same, you talk to the \
                         right server.",
                        key.host
                    )),
            )
            .child(key_box(key, theme))
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(
                buttons().child(self.cancel(theme, cx)).child(
                    action_button("Trust this key", true, true, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.accept(cx))),
                ),
            )
    }

    fn delete_view(&self, paths: &[PathBuf], theme: Theme, cx: &mut Context<Self>) -> Div {
        let what = match &self.count {
            Some(count) => {
                let mut parts = vec![format::count(count.files, "file", "files")];
                if count.folders > 0 {
                    parts.push(format::count(count.folders, "folder", "folders"));
                }
                parts.push(format::size(count.bytes));
                parts.join(", ")
            }
            None if self.problem.is_some() => String::new(),
            None => "Counting what is in there".into(),
        };
        let delete = match self.count {
            Some(_) => {
                let paths = paths.to_vec();
                danger_button("Delete", theme).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(QuestionEvent::Delete(paths.clone()));
                }))
            }
            None => action_button("Delete", false, false, theme),
        };
        column(16.)
            .child(
                div()
                    .text_color(theme.muted)
                    .line_height(px(20.))
                    .child("There is no trash on a server, so this cannot be undone."),
            )
            .when(!what.is_empty(), |view| {
                view.child(
                    div()
                        .px(px(14.))
                        .py(px(12.))
                        .rounded(px(8.))
                        .bg(theme.panel)
                        .child(mono(what).text_size(px(12.))),
                )
            })
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(buttons().child(self.cancel(theme, cx)).child(delete))
    }

    fn cancel(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        action_button("Cancel", false, true, theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(QuestionEvent::Close)))
    }
}

impl Render for ServerQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let (title, body) = match self.ask.clone() {
            Ask::Secret(address, wanted) => (
                match wanted.what {
                    SecretKind::Password => "Enter the password".to_string(),
                    SecretKind::Passphrase => "Enter the passphrase".into(),
                    SecretKind::SecretKey => "Enter the secret key".into(),
                },
                self.secret_view(&address, wanted, theme, window, cx),
            ),
            Ask::Key(key) => (
                "Is this the right server?".into(),
                self.key_view(&key, theme, cx),
            ),
            Ask::Delete(paths) => (
                format!("Delete {} permanently?", describe(&paths)),
                self.delete_view(&paths, theme, cx),
            ),
        };
        let close = cross(theme).on_click(cx.listener(|_, _, _, cx| cx.emit(QuestionEvent::Close)));
        let panel = panel("server question", 440., window, theme)
            .gap(px(16.))
            .child(header(title, close))
            .child(body);
        shade(panel, &self.focus, window, theme).on_key_down(cx.listener(
            |_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(QuestionEvent::Close);
                    cx.stop_propagation();
                } else {
                    move_focus(event, window, cx);
                }
            },
        ))
    }
}

// Parts that the form for servers has too

/// What others can see without encryption.
pub fn open_text(kind: Kind) -> &'static str {
    match kind {
        // The secret key only signs what is sent.
        Kind::S3 => "Not encrypted: others in the network can read the files.",
        _ => "Not encrypted: others in the network can read the password and the files.",
    }
}

pub const NO_STORE: &str =
    "This system has no password store that usrfm can use, so it asks every time.";

pub fn secret_name(what: SecretKind) -> &'static str {
    match what {
        SecretKind::Password => "Password",
        SecretKind::Passphrase => "Passphrase",
        SecretKind::SecretKey => "Secret key",
    }
}

pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

pub fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

pub fn buttons() -> Div {
    div().flex().flex_none().justify_end().gap(px(8.))
}

pub fn problem(text: String, theme: Theme) -> Div {
    div()
        .debug_selector(|| "server problem".into())
        .line_height(px(19.))
        .text_color(theme.danger)
        .child(text)
}

/// The key of a server, to compare it.
pub fn key_box(key: &HostKey, theme: Theme) -> Div {
    column(4.)
        .debug_selector(|| "server key".into())
        .px(px(14.))
        .py(px(12.))
        .rounded(px(8.))
        .bg(theme.panel)
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(key.kind.clone()),
        )
        .child(mono(key.fingerprint.clone()).text_size(px(12.)))
}

/// A switch with a text that also reacts to clicks.
pub fn choice(
    text: &'static str,
    id: &'static str,
    on: bool,
    theme: Theme,
    toggle: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    let line = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(11.))
        // The ring of the keyboard focus is drawn below it.
        .bg(theme.raised)
        .cursor_pointer()
        .on_click(toggle)
        .child(switch(format!("{id} switch"), on, theme))
        .child(text);
    div()
        .flex()
        .child(crate::widgets::keyboard(line, theme).pr(px(8.)))
}

pub fn field(input: &Entity<Input>, is_editing: bool, is_wrong: bool, theme: Theme) -> Div {
    let border = match (is_wrong, is_editing) {
        (true, _) => theme.danger,
        (false, true) => theme.accent,
        (false, false) => theme.border,
    };
    div()
        .h(px(34.))
        .min_w_0()
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(theme.panel)
        .border_1()
        .border_color(border)
        .font_family(MONO)
        .child(div().flex_1().min_w_0().child(input.clone()))
}

pub fn cross(theme: Theme) -> Stateful<Div> {
    div()
        .id("dialog close")
        .debug_selector(|| "dialog close".into())
        .size(px(28.))
        .mr(px(-6.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|button| button.bg(theme.hover))
        .child(window_glyph(CLOSE, theme.muted).size(px(10.)))
}

pub fn header(title: String, close: Stateful<Div>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .child(heading(title).flex_1().min_w_0().truncate())
        .child(close)
}

pub fn panel(name: &'static str, width: f32, window: &Window, theme: Theme) -> Div {
    let room = window.viewport_size();
    div()
        .debug_selector(|| name.into())
        .w(px(width))
        .max_w(room.width - px(48.))
        .max_h(room.height - px(48.))
        .p(px(24.))
        .flex()
        .flex_col()
        .rounded(px(12.))
        .bg(theme.raised)
        .shadow_lg()
}

/// Darkens the window around a panel. Nothing below reacts to the mouse.
pub fn shade(panel: Div, focus: &FocusHandle, window: &Window, theme: Theme) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .track_focus(focus)
        .flex()
        .items_center()
        .justify_center()
        .rounded(rounding(window))
        .bg(black().opacity(0.55))
        .text_color(theme.text)
        .font_family(SANS)
        .text_size(px(13.))
        .child(drop_in(panel, 10., "server panel in"))
}

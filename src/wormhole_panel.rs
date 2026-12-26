// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialog for sending and receiving with Magic Wormhole.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use fast_qr::qr::QRBuilder;
use gpui::{
    Animation, AnimationExt, App, Bounds, ClipboardItem, Context, Div, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, KeyDownEvent, PathPromptOptions, Pixels, SharedString,
    Stateful, Subscription, Task, Transformation, Window, black, canvas, div, fill, percentage,
    point, prelude::*, px, size, svg, white,
};

use crate::format;
use crate::frame::rounding;
use crate::icon::{Icon, IconSet};
use crate::input::{Input, InputEvent};
use crate::motion::drop_in;
use crate::settings;
use crate::theme::{MONO, SANS, Theme};
use crate::widgets::{bar, button, heading, mono, problem, window_glyph};
use crate::wormhole::{self, Event, Offer, Transfer};

const WIDTH: f32 = 460.;
const PADDING: f32 = 24.;
const QR_SIZE: f32 = 172.;
/// Empty modules around a QR code. Scanners need them.
const QUIET: usize = 4;
/// The speed is the average over this time.
const SPEED_TIME: Duration = Duration::from_secs(4);

pub enum PanelEvent {
    Close,
    /// The user chose the servers. Save these settings.
    Settings(settings::Wormhole),
    /// Show this file in its folder.
    Show(PathBuf),
}

#[derive(Clone)]
enum Job {
    Send(Vec<PathBuf>),
    /// The open folder.
    Receive(PathBuf),
}

enum Stage {
    /// Asks for the servers. True: the user enters their own.
    Servers(bool),
    EnterCode,
    Preparing,
    Connecting,
    Waiting(Code),
    /// Both sides are there, but nothing moves yet.
    Connected,
    Offered,
    Moving {
        done: u64,
        total: u64,
    },
    Done(Option<PathBuf>),
    Failed(String),
}

struct Code {
    text: String,
    qr: Option<Rc<Qr>>,
}

type Start = fn(&Job, &str, &settings::Wormhole) -> Result<Transfer, String>;

fn start(job: &Job, code: &str, servers: &settings::Wormhole) -> Result<Transfer, String> {
    match job {
        Job::Send(paths) => wormhole::send(paths.clone(), servers),
        Job::Receive(_) => wormhole::receive(code, servers),
    }
}

const CODE_EXAMPLE: &str = "7-crossover-clockwork";

pub struct WormholePanel {
    job: Job,
    servers: settings::Wormhole,
    start: Start,
    icons: Rc<IconSet>,
    stage: Stage,
    transfer: Option<Transfer>,
    /// Reads the events of `transfer`.
    listener: Option<Task<()>>,
    offer: Option<Offer>,
    speed: Speed,
    /// Shown next to the fields and the offer.
    problem: Option<String>,
    copied: bool,
    /// "Stop the transfer?" is open.
    leaving: bool,
    code: Field,
    mailbox: Field,
    relay: Field,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for WormholePanel {}

impl Focusable for WormholePanel {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WormholePanel {
    /// Sends files and folders.
    pub fn send(
        paths: Vec<PathBuf>,
        servers: settings::Wormhole,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(Job::Send(paths), servers, icons, start, window, cx)
    }

    /// Receives a file. `dir` is the open folder.
    pub fn receive(
        dir: PathBuf,
        servers: settings::Wormhole,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(Job::Receive(dir), servers, icons, start, window, cx)
    }

    fn new(
        job: Job,
        servers: settings::Wormhole,
        icons: Rc<IconSet>,
        start: Start,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A stopped transfer removes its unfinished file. Give it that moment.
        cx.on_app_quit(|this, _| {
            let events = this.transfer.take().map(|transfer| {
                transfer.cancel();
                transfer.events.clone()
            });
            async move {
                if let Some(events) = events {
                    while events.recv().await.is_ok() {}
                }
            }
        })
        .detach();
        let mut panel = Self {
            code: Field::new(None, CODE_EXAMPLE, Self::submit_code, window, cx),
            mailbox: Field::new(
                servers.mailbox.clone(),
                "relay.example.org:4000",
                Self::use_own_servers,
                window,
                cx,
            ),
            relay: Field::new(
                servers.relay.clone(),
                "relay.example.org:4001",
                Self::use_own_servers,
                window,
                cx,
            ),
            job,
            start,
            icons,
            stage: Stage::Servers(false),
            transfer: None,
            listener: None,
            offer: None,
            speed: Speed::default(),
            problem: None,
            copied: false,
            leaving: false,
            focus: cx.focus_handle(),
            servers,
        };
        window.focus(&panel.focus, cx);
        if panel.servers.asked {
            panel.begin(window, cx);
        }
        panel
    }

    /// The first step after the servers are known, and again after a failure.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.offer = None;
        self.problem = None;
        self.leaving = false;
        if matches!(self.job, Job::Send(_)) {
            window.focus(&self.focus, cx);
            self.launch(cx);
        } else {
            // A code works once.
            self.code = Field::new(None, CODE_EXAMPLE, Self::submit_code, window, cx);
            self.stage = Stage::EnterCode;
            self.code.focus(window, cx);
        }
        cx.notify();
    }

    fn launch(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        self.copied = false;
        self.speed = Speed::default();
        match (self.start)(&self.job, &self.code.text(cx), &self.servers) {
            Ok(transfer) => {
                let events = transfer.events.clone();
                self.transfer = Some(transfer);
                self.stage = Stage::Preparing;
                self.listener = Some(cx.spawn(async move |this, cx| {
                    while let Ok(event) = events.recv().await {
                        if this
                            .update(cx, |this, cx| this.on_event(event, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
            }
            Err(error) if matches!(self.stage, Stage::EnterCode) => self.problem = Some(error),
            Err(error) => self.stage = Stage::Failed(error),
        }
        cx.notify();
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Prepared(offer) => self.offer = Some(offer),
            Event::Connecting => self.stage = Stage::Connecting,
            Event::Code { code, uri } => {
                self.stage = Stage::Waiting(Code {
                    text: code,
                    qr: Qr::new(&uri).map(Rc::new),
                });
            }
            Event::Connected => self.stage = Stage::Connected,
            Event::Offer(offer) => {
                self.offer = Some(offer);
                self.stage = Stage::Offered;
            }
            Event::Refused(text) => {
                self.problem = Some(text);
                self.stage = Stage::Offered;
            }
            Event::Progress { done, total } => {
                self.speed.add(Instant::now(), done);
                self.stage = Stage::Moving { done, total };
            }
            Event::Done(path) => self.finish(Stage::Done(path)),
            Event::Failed(text) => self.finish(Stage::Failed(text)),
            Event::Cancelled => cx.emit(PanelEvent::Close),
        }
        cx.notify();
    }

    fn finish(&mut self, stage: Stage) {
        self.stage = stage;
        self.leaving = false;
        self.transfer = None;
    }

    /// Asks first when a transfer would be lost.
    fn close(&mut self, cx: &mut Context<Self>) {
        let answered = matches!(self.job, Job::Receive(_)) && self.offer.is_some();
        let busy = match self.stage {
            Stage::Moving { .. } => true,
            Stage::Connected => answered,
            _ => false,
        };
        if busy && !self.leaving {
            self.leaving = true;
            cx.notify();
        } else {
            self.stop(cx);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        // The thread says goodbye to the other side on its own.
        self.listener = None;
        self.transfer = None;
        cx.emit(PanelEvent::Close);
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.leaving) {
            cx.notify();
        } else {
            self.close(cx);
        }
    }

    fn use_public_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_servers(None, None, window, cx);
    }

    fn use_own_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = |field: &Field| Some(field.text(cx)).filter(|text| !text.is_empty());
        let (mailbox, relay) = (text(&self.mailbox), text(&self.relay));
        let checked = match (&mailbox, &relay) {
            (None, None) => Err("Enter at least one server.".to_string()),
            _ => mailbox
                .as_deref()
                .map_or(Ok(()), |url| wormhole::mailbox_url(url).map(|_| ()))
                .and_then(|()| {
                    relay
                        .as_deref()
                        .map_or(Ok(()), |url| wormhole::relay_url(url).map(|_| ()))
                }),
        };
        match checked {
            Ok(()) => self.set_servers(mailbox, relay, window, cx),
            Err(error) => {
                self.problem = Some(error);
                cx.notify();
            }
        }
    }

    fn set_servers(
        &mut self,
        mailbox: Option<String>,
        relay: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.servers = settings::Wormhole {
            asked: true,
            mailbox,
            relay,
        };
        cx.emit(PanelEvent::Settings(self.servers.clone()));
        self.begin(window, cx);
    }

    fn submit_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.launch(cx);
        if self.transfer.is_some() {
            window.focus(&self.focus, cx);
        }
    }

    fn accept(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if let Some(transfer) = &self.transfer {
            transfer.accept(dir);
            self.problem = None;
            self.stage = Stage::Connected;
            cx.notify();
        }
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        // GPUI cannot tell the picker where to start.
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save here".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |this, cx| {
                if !matches!(this.stage, Stage::Offered) {
                    return;
                }
                match picked {
                    Ok(Ok(Some(mut dirs))) if !dirs.is_empty() => {
                        this.accept(dirs.swap_remove(0), cx);
                    }
                    Ok(Err(error)) => {
                        this.problem = Some(format!("Cannot open the folder picker: {error}"));
                        cx.notify();
                    }
                    _ => {}
                }
            })
            .ok();
        })
        .detach();
    }

    fn decline(&mut self, cx: &mut Context<Self>) {
        if let Some(transfer) = self.transfer.take() {
            transfer.decline();
            // Dropping the transfer now would cancel it before the answer is read.
            let events = transfer.events.clone();
            cx.background_spawn(async move {
                while events.recv().await.is_ok() {}
                drop(transfer);
            })
            .detach();
        }
        self.listener = None;
        cx.emit(PanelEvent::Close);
    }

    // Drawing

    fn title(&self) -> &'static str {
        match (&self.stage, &self.job) {
            (Stage::Servers(_), _) => "Magic Wormhole",
            (_, Job::Send(paths)) if paths.len() > 1 => "Send files",
            (_, Job::Send(_)) => match &self.offer {
                Some(offer) if offer.is_archive => "Send folder",
                _ => "Send file",
            },
            (_, Job::Receive(_)) => "Receive file",
        }
    }

    fn header(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(heading(self.title()))
            .child(
                div()
                    .id("wormhole close")
                    .debug_selector(|| "wormhole close".into())
                    .size(px(32.))
                    .mr(px(-8.))
                    .my(px(-8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.hover))
                    .child(window_glyph(
                        "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5",
                        theme.muted,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
    }

    fn offer_row(&self, offer: &Offer, theme: Theme) -> Div {
        let sending = match &self.job {
            Job::Send(paths) => Some(paths),
            Job::Receive(_) => None,
        };
        // While sending, show what was picked instead of the archive it becomes.
        let (name, icon) = match sending.map(Vec::as_slice) {
            Some([path]) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let icon = if offer.is_archive {
                    Icon::Folder
                } else {
                    Icon::for_file(path)
                };
                (name.to_string_lossy().into_owned(), icon)
            }
            Some(paths) => (format::count(paths.len(), "item", "items"), Icon::Documents),
            None => (offer.name.clone(), Icon::for_file(Path::new(&offer.name))),
        };
        let note = match sending {
            Some(_) if offer.is_archive => Some(format!("Arrives as {}", offer.name)),
            None if offer.is_archive => Some("Folders arrive as an archive".into()),
            _ => None,
        };
        div()
            .p(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(8.))
            .bg(theme.panel)
            .child(self.icons.draw(icon, 28., theme.of_icon(icon)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().truncate().child(name))
                    .children(note.map(|note| {
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(note)
                    })),
            )
            .child(
                mono(format::size(offer.size))
                    .flex_none()
                    .text_color(theme.muted),
            )
    }

    fn servers_view(
        &self,
        own: bool,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = column(16.).child(div().text_color(theme.muted).line_height(px(20.)).child(
            "Files are end-to-end encrypted and go through the public servers of \
                     Magic Wormhole, unless you use your own. \
                     The servers and the other side see your IP address.",
        ));
        if !own {
            return view.child(
                buttons()
                    .child(button("Use own servers", theme).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.stage = Stage::Servers(true);
                            this.mailbox.focus(window, cx);
                            cx.notify();
                        },
                    )))
                    .child(primary("Use public servers", theme).on_click(
                        cx.listener(|this, _, window, cx| this.use_public_servers(window, cx)),
                    )),
            );
        }
        let named = |name: &'static str, field: Stateful<Div>| {
            column(6.)
                .child(div().text_color(theme.muted).child(name))
                .child(field)
        };
        let field = |field: &Field, id, cx: &mut Context<Self>| {
            field.draw(id, theme, window, cx).on_key_down(cx.listener(
                |this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key != "tab" {
                        return;
                    }
                    if this.mailbox.input.focus_handle(cx).is_focused(window) {
                        this.relay.focus(window, cx);
                    } else {
                        this.mailbox.focus(window, cx);
                    }
                    cx.stop_propagation();
                },
            ))
        };
        let mailbox = field(&self.mailbox, "mailbox", cx);
        let relay = field(&self.relay, "relay", cx);
        view.child(named("Mailbox server", mailbox))
            .child(named("Transit relay", relay))
            .child(small("An empty field uses the public server.", theme))
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(
                buttons()
                    .child(
                        button("Back", theme).on_click(cx.listener(|this, _, window, cx| {
                            this.stage = Stage::Servers(false);
                            this.problem = None;
                            window.focus(&this.focus, cx);
                            cx.notify();
                        })),
                    )
                    .child(primary("Use these servers", theme).on_click(
                        cx.listener(|this, _, window, cx| this.use_own_servers(window, cx)),
                    )),
            )
    }

    fn enter_code_view(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let field = self
            .code
            .draw("code", theme, window, cx)
            .h(px(46.))
            .text_size(px(16.));
        column(12.)
            .child(
                div()
                    .text_color(theme.muted)
                    .child("Enter the code from the other device."),
            )
            .child(field)
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(
                buttons()
                    .child(self.cancel_button("Cancel", theme, cx))
                    .child(
                        primary("Receive", theme).on_click(
                            cx.listener(|this, _, window, cx| this.submit_code(window, cx)),
                        ),
                    ),
            )
    }

    fn waiting_view(&self, code: &Code, theme: Theme, cx: &mut Context<Self>) -> Div {
        let copy = code.text.clone();
        let (label, icon) = if self.copied {
            ("Copied", Icon::Check)
        } else {
            ("Copy", Icon::Copy)
        };
        let copy = div()
            .id("copy")
            .debug_selector(|| "copy code".into())
            .h(px(32.))
            .w(px(88.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(theme.hover)
            .cursor_pointer()
            .hover(|button| button.bg(theme.track))
            .child(self.icons.draw(icon, 15., theme.text))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                this.copied = true;
                cx.notify();
            }));
        // Hack is 0.602 em wide. Long codes get smaller, so they are always readable whole.
        let room = WIDTH - 2. * PADDING - 88. - 34.;
        let size = (room / (code.text.chars().count() as f32 * 0.602)).clamp(11., 20.);
        let step = |title: &'static str, text: &'static str| {
            column(4.)
                .child(div().font_weight(FontWeight::BOLD).child(title))
                .child(small(text, theme).line_height(px(18.)))
        };
        column(16.)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.))
                    .children(code.qr.clone().map(|qr| {
                        div()
                            .flex_none()
                            .rounded(px(8.))
                            .overflow_hidden()
                            .bg(white())
                            .child(qr.draw())
                    }))
                    .child(
                        column(16.)
                            .flex_1()
                            .min_w_0()
                            .child(step("On a phone", "Scan the picture with a Wormhole app."))
                            .child(step(
                                "On a computer",
                                "Choose “Receive with Wormhole” in usrfm, or run \
                                 “wormhole receive”. Then enter the code below.",
                            )),
                    ),
            )
            .child(
                div()
                    .h(px(52.))
                    .pl(px(14.))
                    .pr(px(10.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .bg(theme.panel)
                    .child(
                        mono(code.text.clone())
                            .min_w_0()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(size.floor())),
                    )
                    .child(copy),
            )
            .child(self.busy("Waiting for the other device", theme, cx))
    }

    /// A line for steps that take an unknown time, with a way out.
    fn busy(&self, text: &'static str, theme: Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(spinner(theme))
            .child(div().flex_1().text_color(theme.muted).child(text))
            .child(self.cancel_button("Cancel", theme, cx))
    }

    fn cancel_button(
        &self,
        name: &'static str,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        button(name, theme).on_click(cx.listener(|this, _, _, cx| this.close(cx)))
    }

    fn offered_view(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        // Only a receiver gets an offer.
        let dir = match &self.job {
            Job::Receive(dir) => dir.clone(),
            Job::Send(_) => PathBuf::new(),
        };
        let place = column(4.)
            .child(small("Saves in", theme))
            .child(mono(dir.display().to_string()).truncate());
        column(16.)
            .child(place)
            .children(self.problem.clone().map(|text| problem(text, theme)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        button("Decline", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.decline(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        button("Other folder…", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
                    )
                    .child(
                        primary("Save", theme).on_click(
                            cx.listener(move |this, _, _, cx| this.accept(dir.clone(), cx)),
                        ),
                    ),
            )
    }

    fn moving_view(&self, done: u64, total: u64, theme: Theme, cx: &mut Context<Self>) -> Div {
        let part = if total == 0 {
            1.
        } else {
            (done as f64 / total as f64) as f32
        };
        let speed = self.speed.per_second();
        let left = speed.and_then(|speed| time_left(total - done, speed));
        let speed = speed.map(|speed| format!("{}/s", format::size(speed as u64)));
        // Fixed widths, so nothing moves while the numbers change.
        let number = |text: Option<String>, width: f32| {
            mono(text.unwrap_or_else(|| "–".into()))
                .w(px(width))
                .flex()
                .justify_end()
        };
        column(10.)
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(
                        mono(format!("{:.0} %", (part * 100.).floor()))
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(22.)),
                    )
                    .child(
                        div()
                            .flex()
                            .pb(px(3.))
                            .text_color(theme.muted)
                            .child(number(speed, 96.))
                            .child(number(left, 72.)),
                    ),
            )
            .child(bar("progress", part, theme.accent, theme))
            .child(
                div()
                    .pt(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        mono(format!("{} of {}", format::size(done), format::size(total)))
                            .text_color(theme.muted),
                    )
                    .child(self.cancel_button("Cancel", theme, cx)),
            )
    }

    fn done_view(&self, path: Option<&PathBuf>, theme: Theme, cx: &mut Context<Self>) -> Div {
        let text = match path {
            Some(path) => {
                let folder = path.parent().unwrap_or(path);
                let name = folder.file_name().unwrap_or(folder.as_os_str());
                format!("Saved in {}", name.to_string_lossy())
            }
            None => "Sent".into(),
        };
        let path = path.cloned();
        column(16.)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(self.icons.draw(Icon::Check, 18., theme.accent))
                    .child(div().flex_1().min_w_0().truncate().child(text)),
            )
            .child(
                buttons()
                    .children(path.map(|path| {
                        button("Show in folder", theme).on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(PanelEvent::Show(path.clone()));
                            cx.emit(PanelEvent::Close);
                        }))
                    }))
                    .child(
                        primary("Done", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    ),
            )
    }

    fn failed_view(&self, text: &str, theme: Theme, cx: &mut Context<Self>) -> Div {
        column(16.)
            .child(problem(text.to_string(), theme).line_height(px(20.)))
            .child(
                buttons()
                    .child(self.cancel_button("Close", theme, cx))
                    .child(
                        primary("Try again", theme)
                            .on_click(cx.listener(|this, _, window, cx| this.begin(window, cx))),
                    ),
            )
    }

    fn leaving_view(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let text = match self.job {
            Job::Send(_) => "The other side does not get the file.",
            Job::Receive(_) => "What has arrived so far is deleted.",
        };
        column(16.)
            .child(
                column(6.)
                    .child(div().text_size(px(15.)).child("Stop the transfer?"))
                    .child(div().text_color(theme.muted).child(text)),
            )
            .child(
                buttons()
                    .child(
                        button("Stop", theme)
                            .text_color(theme.danger)
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    )
                    .child(
                        primary("Keep going", theme).on_click(cx.listener(|this, _, _, cx| {
                            this.leaving = false;
                            cx.notify();
                        })),
                    ),
            )
    }
}

impl Render for WormholePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let body = match &self.stage {
            _ if self.leaving => self.leaving_view(theme, cx),
            Stage::Servers(own) => self.servers_view(*own, theme, window, cx),
            Stage::EnterCode => self.enter_code_view(theme, window, cx),
            Stage::Preparing => self.busy("Preparing", theme, cx),
            Stage::Connecting => self.busy("Connecting", theme, cx),
            Stage::Waiting(code) => self.waiting_view(code, theme, cx),
            Stage::Connected => {
                let text = match (&self.job, &self.offer) {
                    (Job::Send(_), _) => "Waiting for the other side to accept",
                    (Job::Receive(_), None) => "Waiting for the offer",
                    (Job::Receive(_), Some(_)) => "Starting the transfer",
                };
                self.busy(text, theme, cx)
            }
            Stage::Offered => self.offered_view(theme, cx),
            Stage::Moving { done, total } => self.moving_view(*done, *total, theme, cx),
            Stage::Done(path) => self.done_view(path.as_ref(), theme, cx),
            Stage::Failed(text) => self.failed_view(text, theme, cx),
        };
        let offer = self
            .offer
            .as_ref()
            .map(|offer| self.offer_row(offer, theme));
        div()
            .absolute()
            .inset_0()
            // Nothing below reacts to the mouse.
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.escape(cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(drop_in(
                div()
                    .id("wormhole panel")
                    .debug_selector(|| "wormhole panel".into())
                    .w(px(WIDTH))
                    // Scrolls when the window is lower than the QR code needs.
                    .max_h(window.viewport_size().height - px(48.))
                    .overflow_y_scroll()
                    .rounded(px(12.))
                    .bg(theme.raised)
                    .shadow_lg()
                    .child(
                        column(16.)
                            .p(px(PADDING))
                            .child(self.header(theme, cx))
                            .children(offer)
                            .child(body),
                    ),
                10.,
                "wormhole in",
            ))
    }
}

fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

fn buttons() -> Div {
    div().flex().justify_end().gap(px(8.))
}

fn small(text: &'static str, theme: Theme) -> Div {
    div().text_size(px(12.)).text_color(theme.muted).child(text)
}

/// Like `button`, for what most people want.
fn primary(name: impl Into<SharedString>, theme: Theme) -> Stateful<Div> {
    let name = name.into();
    div()
        .debug_selector(|| format!("button {name}"))
        .id(name.clone())
        .h(px(32.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(8.))
        .bg(theme.accent)
        .text_color(theme.panel)
        .cursor_pointer()
        .hover(|button| button.opacity(0.88))
        .child(name)
}

/// A turning ring for steps that take an unknown time.
fn spinner(theme: Theme) -> impl IntoElement {
    const ARC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6.5" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-dasharray="11 100"/></svg>"##;
    div().flex_none().size(px(16.)).rounded_full().child(
        svg()
            .data(ARC)
            .size_full()
            .text_color(theme.accent)
            .with_animation(
                "spinner",
                Animation::new(Duration::from_millis(900)).repeat(),
                |arc, time| arc.with_transformation(Transformation::rotate(percentage(time))),
            ),
    )
}

/// Remaining time, or None when it is too long to mean anything.
fn time_left(bytes: u64, per_second: f64) -> Option<String> {
    let seconds = (bytes as f64 / per_second).ceil();
    if !seconds.is_finite() || seconds >= 100. * 3600. {
        return None;
    }
    let seconds = seconds as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    Some(if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    })
}

/// How much arrived when, over the last seconds.
#[derive(Default)]
struct Speed(VecDeque<(Instant, u64)>);

impl Speed {
    fn add(&mut self, at: Instant, done: u64) {
        self.0.push_back((at, done));
        while self.0.len() > 2 && at.duration_since(self.0[0].0) > SPEED_TIME {
            self.0.pop_front();
        }
    }

    fn per_second(&self) -> Option<f64> {
        let (start, first) = self.0.front()?;
        let (end, last) = self.0.back()?;
        let time = end.duration_since(*start).as_secs_f64();
        // The first moments say little.
        (time >= 0.5).then(|| last.saturating_sub(*first) as f64 / time)
    }
}

/// A QR code with its quiet zone, always black on white.
struct Qr {
    size: usize,
    dark: Vec<bool>,
}

impl Qr {
    fn new(text: &str) -> Option<Self> {
        let code = QRBuilder::new(text).build().ok()?;
        let size = code.size + 2 * QUIET;
        let mut dark = vec![false; size * size];
        for row in 0..code.size {
            for column in 0..code.size {
                dark[(row + QUIET) * size + column + QUIET] = code[row][column].value();
            }
        }
        Some(Self { size, dark })
    }

    fn draw(self: Rc<Self>) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let scale = window.scale_factor();
                for (x, y, width, module) in self.squares(area, scale) {
                    let at = point(px(x / scale), px(y / scale));
                    let bar = size(px(width / scale), px(module / scale));
                    window.paint_quad(fill(Bounds::new(at, bar), black()));
                }
            },
        )
        .size(px(QR_SIZE))
    }

    /// Dark runs as x, y, width and height, in whole device pixels so every edge is sharp.
    fn squares(&self, area: Bounds<Pixels>, scale: f32) -> Vec<(f32, f32, f32, f32)> {
        let room = f32::from(area.size.width) * scale;
        let module = (room / self.size as f32).floor().max(1.);
        let margin = (room - module * self.size as f32) / 2.;
        let left = (f32::from(area.origin.x) * scale + margin).round();
        let top = (f32::from(area.origin.y) * scale + margin).round();
        let mut squares = Vec::new();
        for (row, line) in self.dark.chunks(self.size).enumerate() {
            let mut column = 0;
            for run in line.chunk_by(|a, b| a == b) {
                if run[0] {
                    squares.push((
                        left + column as f32 * module,
                        top + row as f32 * module,
                        run.len() as f32 * module,
                        module,
                    ));
                }
                column += run.len();
            }
        }
        squares
    }
}

/// A small text field, until the shared `Input` is here.
struct Field {
    input: Entity<Input>,
    _events: Subscription,
}

type Submit = fn(&mut WormholePanel, &mut Window, &mut Context<WormholePanel>);

impl Field {
    fn new(
        text: Option<String>,
        example: &'static str,
        submit: Submit,
        window: &mut Window,
        cx: &mut Context<WormholePanel>,
    ) -> Self {
        let input = cx.new(|cx| Input::new(text.unwrap_or_default(), example, cx));
        let events = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
            match event {
                InputEvent::Submit => submit(this, window, cx),
                // Also sent when the focus goes elsewhere, and then the dialog stays.
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    this.escape(cx);
                }
                InputEvent::Cancel => {}
            }
        });
        Self {
            input,
            _events: events,
        }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().trim().to_string()
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn draw(&self, id: &'static str, theme: Theme, window: &Window, cx: &App) -> Stateful<Div> {
        let focused = self.input.focus_handle(cx).is_focused(window);
        div()
            .id(id)
            .debug_selector(|| format!("field {id}"))
            .h(px(38.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .font_family(MONO)
            .child(div().flex_1().min_w_0().child(self.input.clone()))
    }
}

#[cfg(test)]
#[path = "wormhole_panel_tests.rs"]
mod tests;

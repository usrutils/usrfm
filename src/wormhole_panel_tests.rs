// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialog with a transfer that only exists in the test.

use std::cell::RefCell;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::icon::bundled;
use crate::settings::IconSettings;
use crate::wormhole::{Link, channels};

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

fn fake(_: &Job, code: &str, _: &settings::Wormhole) -> Result<Transfer, String> {
    if code == "bad" {
        return Err("bad code".into());
    }
    let (transfer, link) = channels();
    LINK.set(Some(link));
    Ok(transfer)
}

fn send(cx: &mut VisualTestContext, event: Event) {
    LINK.with_borrow(|link| link.as_ref().unwrap().events.try_send(event).unwrap());
    cx.run_until_parked();
}

type Seen = Rc<RefCell<Vec<&'static str>>>;

fn open(
    job: Job,
    asked: bool,
    cx: &mut TestAppContext,
) -> (Entity<WormholePanel>, Seen, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(crate::input::keys()));
    let servers = settings::Wormhole {
        asked,
        ..Default::default()
    };
    let (panel, cx) = cx.add_window_view(|window, cx| {
        let icons = Rc::new(IconSet::new(&bundled(), &IconSettings::default()));
        WormholePanel::new(job, servers, icons, fake, window, cx)
    });
    let seen = Seen::default();
    cx.update(|_, cx| {
        let seen = seen.clone();
        cx.subscribe(&panel, move |_, event, _| {
            seen.borrow_mut().push(match event {
                PanelEvent::Close => "close",
                PanelEvent::Settings(settings) if settings.mailbox.is_some() => "own",
                PanelEvent::Settings(_) => "public",
                PanelEvent::AskFolder => "ask",
                PanelEvent::Received(_) => "received",
                PanelEvent::Show(_) => "show",
            });
        })
        .detach();
    });
    cx.run_until_parked();
    (panel, seen, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn offer(name: &str) -> Offer {
    Offer {
        name: name.into(),
        size: 1000,
        is_archive: false,
    }
}

#[gpui::test]
fn sends_after_asking_for_the_servers(cx: &mut TestAppContext) {
    let (_, seen, cx) = open(Job::Send(vec!["/a.txt".into()]), false, cx);
    LINK.with_borrow(|link| assert!(link.is_none()));
    click(cx, "button Use public servers");
    assert_eq!(*seen.borrow(), ["public"]);
    send(cx, Event::Prepared(offer("a.txt")));
    send(
        cx,
        Event::Code {
            code: "7-crossover-clockwork".into(),
            uri: "wormhole-transfer:7-crossover-clockwork".into(),
        },
    );
    click(cx, "copy code");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("7-crossover-clockwork"));
    send(cx, Event::Connected);
    send(
        cx,
        Event::Progress {
            done: 10,
            total: 1000,
        },
    );
    send(cx, Event::Done(None));
    click(cx, "button Done");
    assert_eq!(*seen.borrow(), ["public", "close"]);
}

#[gpui::test]
fn own_servers_are_checked(cx: &mut TestAppContext) {
    let (panel, seen, cx) = open(Job::Send(vec!["/a.txt".into()]), false, cx);
    click(cx, "button Use own servers");
    cx.simulate_input("wss://a.org");
    cx.simulate_keystrokes("enter");
    assert!(panel.read_with(cx, |panel, _| panel.problem.is_some()));
    let all = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    cx.simulate_keystrokes(if all.platform { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("a.org:4000");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("a.org:4001");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(*seen.borrow(), ["own"]);
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.servers.relay.as_deref(), Some("a.org:4001"));
        assert!(matches!(panel.stage, Stage::Preparing));
    });
}

#[gpui::test]
fn receives_into_the_open_or_another_folder(cx: &mut TestAppContext) {
    let (panel, seen, cx) = open(Job::Receive("/open".into()), true, cx);
    cx.simulate_input("bad");
    cx.simulate_keystrokes("enter");
    assert!(panel.read_with(cx, |panel, _| panel.problem.is_some()));
    cx.simulate_input("ger-code");
    cx.simulate_keystrokes("enter");
    send(cx, Event::Offer(offer("a.txt")));

    let answer = LINK.with_borrow(|link| link.as_ref().unwrap().answer.clone());
    // Into the open folder without another question.
    click(cx, "button Save");
    assert_eq!(answer.try_recv(), Ok(Some("/open".into())));
    // A folder without room leaves the offer open.
    send(cx, Event::Refused("Not enough space".into()));
    click(cx, "button Other folder…");
    panel.update(cx, |panel, cx| panel.accept("/other".into(), cx));
    assert_eq!(answer.try_recv(), Ok(Some("/other".into())));
    send(cx, Event::Done(Some("/other/a.txt".into())));
    click(cx, "button Show in folder");
    assert_eq!(*seen.borrow(), ["ask", "received", "show", "close"]);
}

#[gpui::test]
fn declining_answers_the_other_side(cx: &mut TestAppContext) {
    let (_, seen, cx) = open(Job::Receive("/open".into()), true, cx);
    cx.simulate_keystrokes("enter");
    send(cx, Event::Offer(offer("a.txt")));
    click(cx, "button Decline");
    let link = LINK.with_borrow(|link| link.clone().unwrap());
    assert_eq!(link.answer.try_recv(), Ok(None));
    assert!(!link.cancel.is_closed());
    assert_eq!(*seen.borrow(), ["close"]);
}

#[gpui::test]
fn closing_asks_only_while_something_moves(cx: &mut TestAppContext) {
    let (panel, seen, cx) = open(Job::Send(vec!["/a.txt".into()]), true, cx);
    let leaving = |cx: &mut VisualTestContext| panel.read_with(cx, |panel, _| panel.leaving);
    send(
        cx,
        Event::Progress {
            done: 10,
            total: 1000,
        },
    );
    cx.simulate_keystrokes("escape");
    assert!(leaving(cx));
    cx.simulate_keystrokes("escape");
    assert!(!leaving(cx) && seen.borrow().is_empty());
    click(cx, "wormhole close");
    // The transfer ends while the question is open.
    send(cx, Event::Failed("lost".into()));
    assert!(!leaving(cx));
    click(cx, "button Try again");
    send(
        cx,
        Event::Progress {
            done: 10,
            total: 1000,
        },
    );
    click(cx, "wormhole close");
    let cancel = LINK.with_borrow(|link| link.as_ref().unwrap().cancel.clone());
    assert!(!cancel.is_closed());
    click(cx, "button Stop");
    assert!(cancel.is_closed());
    assert_eq!(*seen.borrow(), ["close"]);
}

#[gpui::test]
fn escape_closes_while_waiting(cx: &mut TestAppContext) {
    let (_, seen, cx) = open(Job::Send(vec!["/a.txt".into()]), true, cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(*seen.borrow(), ["close"]);
}

#[gpui::test]
fn fits_into_the_smallest_window(cx: &mut TestAppContext) {
    let (_, _, cx) = open(Job::Send(vec!["/a.txt".into()]), true, cx);
    cx.simulate_resize(size(px(720.), px(440.)));
    send(cx, Event::Prepared(offer("a.txt")));
    send(
        cx,
        Event::Code {
            code: "7-crossover-clockwork".into(),
            uri: "wormhole-transfer:7-crossover-clockwork".into(),
        },
    );
    let panel = cx.debug_bounds("wormhole panel").unwrap();
    assert!(
        panel.top() >= px(0.) && panel.bottom() <= px(440.),
        "{panel:?}"
    );
    assert!(cx.debug_bounds("wormhole close").unwrap().top() >= panel.top());
}

#[test]
fn qr_code_is_sharp_and_has_a_quiet_zone() {
    let qr = Qr::new("wormhole-transfer:7-crossover-clockwork").unwrap();
    let dark = |row: usize, column: usize| qr.dark[row * qr.size + column];
    for ix in 0..qr.size {
        for edge in (0..QUIET).chain(qr.size - QUIET..qr.size) {
            assert!(!dark(ix, edge) && !dark(edge, ix));
        }
    }
    // The three finder patterns: 1 dark, 1 light, 3 dark, 1 light, 1 dark.
    let far = qr.size - QUIET - 7;
    for (row, column) in [(QUIET, QUIET), (QUIET, far), (far, QUIET)] {
        let line: Vec<_> = (0..7).map(|ix| dark(row + 3, column + ix)).collect();
        assert_eq!(line, [true, false, true, true, true, false, true]);
    }

    for scale in [1., 1.25, 1.5, 2.] {
        let area = Bounds::new(point(px(10.3), px(20.7)), size(px(QR_SIZE), px(QR_SIZE)));
        let squares = qr.squares(area, scale);
        let mut modules = 0;
        for (x, y, width, height) in squares {
            assert!([x, y, width, height].iter().all(|n| n.fract() == 0.));
            assert!(x >= 10.3 * scale && x + width <= (10.3 + QR_SIZE) * scale);
            modules += (width / height) as usize;
        }
        assert_eq!(modules, qr.dark.iter().filter(|dark| **dark).count());
    }
}

#[test]
fn speed_and_time() {
    let start = Instant::now();
    let mut speed = Speed::default();
    speed.add(start, 0);
    assert_eq!(speed.per_second(), None);
    for second in 1..=10 {
        // Slow at first, then 200 bytes per second.
        let done = if second <= 5 {
            second
        } else {
            (second - 5) * 200
        };
        speed.add(start + Duration::from_secs(second), done);
    }
    assert_eq!(speed.per_second(), Some(200.));
    assert_eq!(time_left(1000, 200.).as_deref(), Some("0:05"));
    assert_eq!(time_left(3_723_000, 1000.).as_deref(), Some("1:02:03"));
    assert_eq!(time_left(1, 0.), None);
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Clicks and keys on the keymap page.

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, size};

use super::*;
use crate::actions::{Open, Refresh, ToggleHidden};
use crate::icon::bundled;
use crate::settings::IconSettings;

/// Counts the actions that get through to the rest of the app.
struct Host {
    page: Entity<KeymapPage>,
    shown: bool,
    outside: FocusHandle,
    actions: usize,
    changes: Vec<Keymap>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .track_focus(&self.outside)
            .on_action(cx.listener(|this, _: &Refresh, _, _| this.actions += 1))
            .on_action(cx.listener(|this, _: &ToggleHidden, _, _| this.actions += 1))
            .on_action(cx.listener(|this, _: &Open, _, _| this.actions += 1))
            .when(self.shown, |host| host.child(self.page.clone()))
    }
}

fn open(keymap: Keymap, cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
    cx.update(|cx| keymap::apply(&keymap, vec![], cx));
    let (host, cx) = cx.add_window_view(|window, cx| {
        let icons = Rc::new(IconSet::new(&bundled(), &IconSettings::default()));
        let page = cx.new(|cx| KeymapPage::new(keymap, icons, window, cx));
        cx.subscribe(&page, |this: &mut Host, _, event: &Changed, _| {
            this.changes.push(event.0.clone());
        })
        .detach();
        let outside = cx.focus_handle();
        window.focus(&outside, cx);
        Host {
            page,
            shown: true,
            outside,
            actions: 0,
            changes: Vec::new(),
        }
    });
    // Tall enough to show every row.
    cx.simulate_resize(size(px(900.), px(3200.)));
    cx.run_until_parked();
    (host, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.executor().advance_clock(SEQUENCE);
    cx.run_until_parked();
}

fn keys(host: &Entity<Host>, cx: &mut VisualTestContext, id: &str) -> Vec<String> {
    host.read_with(cx, |host, cx| {
        keymap::keys_of(&host.page.read(cx).keymap, id)
    })
}

fn actions(host: &Entity<Host>, cx: &mut VisualTestContext) -> usize {
    host.read_with(cx, |host, _| host.actions)
}

fn shown(host: &Entity<Host>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    host.read_with(cx, |host, cx| {
        let page = host.page.read(cx);
        let shown = COMMANDS.iter().filter(|command| page.is_shown(command));
        shown.map(|command| command.id).collect()
    })
}

/// The keys that show hidden files.
const HIDDEN: &str = if cfg!(target_os = "macos") {
    "cmd-shift-."
} else {
    "ctrl-h"
};

/// The preset has cmd-r on a Mac. Keys that were pressed in the test stay as they are.
fn own(keys: &[&str]) -> Vec<String> {
    let own = |key: &&str| match *key {
        "ctrl-r" => crate::testing::keys(key),
        key => key.into(),
    };
    keys.iter().map(own).collect()
}

#[gpui::test]
fn records_keys_without_running_them(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    press(cx, "f5");
    assert_eq!(actions(&host, cx), 1);

    click(cx, "add refresh");
    assert!(cx.debug_bounds("recording").is_some());
    // Runs a command normally, and this one has it already.
    press(cx, "f5");
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r"]));
    click(cx, "add refresh");
    press(cx, "ctrl-shift-k");
    assert_eq!(
        keys(&host, cx, "refresh"),
        own(&["f5", "ctrl-r", "ctrl-shift-k"])
    );
    assert_eq!(actions(&host, cx), 1);
    assert!(cx.debug_bounds("changed refresh").is_some());
    let changes = host.read_with(cx, |host, _| host.changes.clone());
    assert_eq!(changes.len(), 1);
    assert_eq!(
        changes[0].keys["refresh"],
        own(&["f5", "ctrl-r", "ctrl-shift-k"])
    );

    // Replaces the first one, with a sequence.
    click(cx, "key refresh 0");
    press(cx, "z r");
    assert_eq!(keys(&host, cx, "refresh")[0], "z r");

    // Shortcuts work again afterwards.
    press(cx, "f5");
    assert_eq!(actions(&host, cx), 2);
}

#[gpui::test]
fn modifiers_escape_and_backspace(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    click(cx, "key refresh 0");
    cx.simulate_modifiers_change(Modifiers::control());
    cx.simulate_modifiers_change(Modifiers::default());
    cx.executor().advance_clock(SEQUENCE);
    cx.run_until_parked();
    assert!(cx.debug_bounds("recording").is_some());
    press(cx, "escape");
    assert!(cx.debug_bounds("recording").is_none());
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r"]));

    click(cx, "key refresh 0");
    press(cx, "backspace");
    assert_eq!(keys(&host, cx, "refresh"), own(&["ctrl-r"]));

    // Both can still be shortcuts.
    click(cx, "key select-none 0");
    click(cx, "Use Backspace");
    assert!(cx.debug_bounds("conflict").is_some());
    click(cx, "Use here");
    assert_eq!(keys(&host, cx, "select-none"), ["backspace"]);
    assert_eq!(keys(&host, cx, "up"), ["alt-up"]);
    click(cx, "add refresh");
    click(cx, "Use Esc");
    assert_eq!(keys(&host, cx, "refresh"), own(&["ctrl-r", "escape"]));
}

#[gpui::test]
fn conflicts_ask_first(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    click(cx, "add refresh");
    press(cx, HIDDEN);
    assert!(cx.debug_bounds("conflict").is_some());
    click(cx, "Cancel");
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r"]));
    assert_eq!(keys(&host, cx, "hidden"), [HIDDEN]);

    click(cx, "add refresh");
    press(cx, HIDDEN);
    click(cx, "Use here");
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r", HIDDEN]));
    assert!(keys(&host, cx, "hidden").is_empty());
    assert_eq!(actions(&host, cx), 0);

    // Back to the preset, and now both have the key.
    click(cx, "reset hidden");
    host.read_with(cx, |host, cx| {
        assert_eq!(host.page.read(cx).conflicts.len(), 1);
    });
    click(cx, "Reset all");
    host.read_with(cx, |host, cx| {
        let page = host.page.read(cx);
        assert!(page.conflicts.is_empty() && page.keymap == Keymap::default());
    });
}

#[gpui::test]
fn removes_and_resets(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    click(cx, "remove refresh 1");
    assert_eq!(keys(&host, cx, "refresh"), ["f5"]);
    assert!(cx.debug_bounds("recording").is_none());
    click(cx, "remove refresh 0");
    assert!(keys(&host, cx, "refresh").is_empty());
    click(cx, "reset refresh");
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r"]));
    assert!(cx.debug_bounds("changed refresh").is_none());
}

#[gpui::test]
fn finds_commands_by_name_and_by_keys(cx: &mut TestAppContext) {
    let keymap = Keymap {
        preset: Preset::Vim,
        ..Default::default()
    };
    let (host, cx) = open(keymap, cx);
    click(cx, "search");
    // Every letter is a shortcut in this preset.
    cx.simulate_input("hiddex");
    cx.simulate_keystrokes("backspace n");
    assert_eq!(shown(&host, cx), ["hidden"]);
    cx.simulate_keystrokes("escape");
    cx.simulate_input("alt+c");
    assert_eq!(shown(&host, cx), ["copy-relative-path"]);

    click(cx, "Find by keys");
    assert_eq!(shown(&host, cx).len(), COMMANDS.len());
    cx.simulate_keystrokes("ctrl-r");
    assert_eq!(shown(&host, cx), ["refresh"]);
    cx.simulate_keystrokes("y");
    let copies = ["copy-path", "copy-relative-path", "copy"];
    assert_eq!(shown(&host, cx), copies);
    cx.simulate_keystrokes("r");
    assert_eq!(shown(&host, cx), ["copy-relative-path"]);
    cx.simulate_keystrokes("escape");
    assert_eq!(shown(&host, cx), ["select-none"]);
    cx.simulate_keystrokes("f9");
    assert!(cx.debug_bounds("nothing found").is_some());
    assert_eq!(actions(&host, cx), 0);

    click(cx, "Find by keys");
    cx.simulate_keystrokes("f5");
    assert_eq!(actions(&host, cx), 1);
}

#[gpui::test]
fn preset_keeps_own_keys(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    click(cx, "add refresh");
    press(cx, "ctrl-shift-k");
    click(cx, "remove up 1");
    click(cx, "Windows");
    // Explorer has no backspace here, so this is no change anymore.
    assert_eq!(keys(&host, cx, "up"), ["alt-up"]);
    assert_eq!(keys(&host, cx, "back"), ["alt-left", "backspace"]);
    host.read_with(cx, |host, _| {
        let last = host.changes.last().unwrap();
        assert_eq!(last.preset, Preset::Windows);
        assert_eq!(last.keys.keys().collect::<Vec<_>>(), ["refresh"]);
    });
}

#[gpui::test]
fn recording_ends_with_the_focus(cx: &mut TestAppContext) {
    let (host, cx) = open(Keymap::default(), cx);
    click(cx, "add refresh");
    let beside = cx.debug_bounds("Find by keys").unwrap().top_right() + point(px(20.), px(5.));
    cx.simulate_click(beside, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("recording").is_none());

    // Another settings category is open: the page must not catch keys anymore.
    click(cx, "add refresh");
    host.update(cx, |host, cx| {
        host.shown = false;
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, "ctrl-shift-k");
    assert_eq!(keys(&host, cx, "refresh"), own(&["f5", "ctrl-r"]));

    // An invalid key from a hand edit is shown and can be removed.
    host.update(cx, |host, cx| {
        host.shown = true;
        host.page.update(cx, |page, cx| {
            let mut keymap = Keymap::default();
            keymap.keys.insert("open".into(), vec!["entr".into()]);
            page.set(keymap, page.icons.clone(), cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "remove open 0");
    assert!(keys(&host, cx, "open").is_empty());
}

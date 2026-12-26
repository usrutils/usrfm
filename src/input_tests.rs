// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Keys and clicks in a text field.

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;

actions!(input_test, [Global]);

/// A narrow field inside a page that has global keys and reacts to the mouse.
struct Page {
    input: Entity<Input>,
    focus: FocusHandle,
    events: Vec<InputEvent>,
    global_keys: usize,
    mouse_downs: usize,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Global, _, _| this.global_keys += 1))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.mouse_downs += 1),
            )
            .text_size(px(10.))
            .child(div().w(px(200.)).child(self.input.clone()))
    }
}

struct Field<'a> {
    page: Entity<Page>,
    input: Entity<Input>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Field<'a> {
    fn new(text: &'static str, cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            let global = ["backspace", "home", "end", "enter", "up", "down"];
            cx.bind_keys(global.map(|key| KeyBinding::new(key, Global, None)));
            cx.bind_keys(keys());
        });
        let (page, cx) = cx.add_window_view(|window, cx| {
            let input = cx.new(|cx| Input::new(text, "Path", cx));
            cx.subscribe(&input, |this: &mut Page, _, event, _| {
                this.events.push(*event);
            })
            .detach();
            window.focus(&input.focus_handle(cx), cx);
            Page {
                input,
                focus: cx.focus_handle(),
                events: Vec::new(),
                global_keys: 0,
                mouse_downs: 0,
            }
        });
        let input = page.read_with(cx, |page, _| page.input.clone());
        cx.run_until_parked();
        Self { page, input, cx }
    }

    fn keys(&mut self, keys: &str) {
        // Keys are written as on Linux.
        let keys = if cfg!(target_os = "macos") {
            keys.replace("ctrl", "cmd")
        } else {
            keys.into()
        };
        self.cx.simulate_keystrokes(&keys);
    }

    fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Input, &mut Window, &mut Context<Input>) -> R,
    ) -> R {
        let input = self.input.clone();
        let result = self
            .cx
            .update(|window, cx| input.update(cx, |input, cx| f(input, window, cx)));
        self.cx.run_until_parked();
        result
    }

    /// The text with `[` and `]` around the selection, or `|` at the cursor.
    fn state(&mut self) -> String {
        self.update(|input, _, _| {
            let selection = input.selection();
            let mut text = input.text().to_string();
            if selection.is_empty() {
                text.insert(input.cursor, '|');
            } else {
                text.insert(selection.end, ']');
                text.insert(selection.start, '[');
            }
            text
        })
    }

    fn events(&mut self) -> Vec<InputEvent> {
        self.page.read_with(self.cx, |page, _| page.events.clone())
    }

    /// The window position of a place in the text.
    fn position(&mut self, offset: usize) -> Point<Pixels> {
        self.update(|input, _, _| {
            let x = input.line.as_ref().unwrap().x_for_index(offset) - input.scroll;
            point(input.bounds.left() + x, input.bounds.center().y)
        })
    }

    fn click(&mut self, offset: usize, click_count: usize, modifiers: Modifiers) {
        // Slightly to the right, so the click is clearly on the character after `offset`.
        let position = self.position(offset) + point(px(1.), px(0.));
        self.cx.simulate_event(MouseDownEvent {
            position,
            modifiers,
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        self.cx.simulate_event(MouseUpEvent {
            position,
            modifiers,
            button: MouseButton::Left,
            click_count,
        });
    }
}

#[gpui::test]
fn types_and_deletes(cx: &mut TestAppContext) {
    let mut field = Field::new("", cx);
    field.cx.simulate_input("/tüß🙂");
    assert_eq!(field.state(), "/tüß🙂|");
    field.keys("backspace");
    assert_eq!(field.state(), "/tüß|");
    field.keys("left left backspace delete");
    assert_eq!(field.state(), "/|ß");
    field.keys("home backspace");
    assert_eq!(field.state(), "|/ß");
    field.keys("end delete shift-backspace");
    assert_eq!(field.state(), "/|");
}

#[gpui::test]
fn a_joined_emoji_is_one_character(cx: &mut TestAppContext) {
    let mut field = Field::new("a👩‍👩‍👧e\u{301}", cx);
    field.keys("left left");
    assert_eq!(field.state(), "a|👩‍👩‍👧e\u{301}");
    field.keys("right right backspace backspace");
    assert_eq!(field.state(), "a|");
}

#[gpui::test]
fn selects_with_keys(cx: &mut TestAppContext) {
    let mut field = Field::new("abcd", cx);
    field.keys("shift-left shift-left");
    assert_eq!(field.state(), "ab[cd]");
    field.keys("left");
    assert_eq!(field.state(), "ab|cd");
    field.keys("shift-right");
    assert_eq!(field.state(), "ab[c]d");
    // The other side of the anchor.
    field.keys("shift-left shift-left");
    assert_eq!(field.state(), "a[b]cd");
    field.keys("shift-home");
    assert_eq!(field.state(), "[ab]cd");
    field.keys("shift-end");
    assert_eq!(field.state(), "ab[cd]");
    field.keys("right");
    assert_eq!(field.state(), "abcd|");
    field.keys("ctrl-a x");
    assert_eq!(field.state(), "x|");
    field.update(|input, _, cx| input.select_all_text(cx));
    assert_eq!(field.state(), "[x]");
}

#[gpui::test]
fn moves_by_words(cx: &mut TestAppContext) {
    let mut field = Field::new("/home/Jürgen Größe/🙂/a.txt", cx);
    for expected in [
        "/home/Jürgen Größe/🙂/|a.txt",
        "/home/Jürgen Größe/|🙂/a.txt",
        "/home/Jürgen |Größe/🙂/a.txt",
        "/home/|Jürgen Größe/🙂/a.txt",
        "/|home/Jürgen Größe/🙂/a.txt",
        "|/home/Jürgen Größe/🙂/a.txt",
    ] {
        field.keys("ctrl-left");
        assert_eq!(field.state(), expected);
    }
    field.keys("ctrl-right alt-right");
    assert_eq!(field.state(), "/home/Jürgen| Größe/🙂/a.txt");
    field.keys("ctrl-shift-right");
    assert_eq!(field.state(), "/home/Jürgen[ Größe]/🙂/a.txt");
    field.keys("right alt-shift-left");
    assert_eq!(field.state(), "/home/Jürgen [Größe]/🙂/a.txt");
    field.keys("right ctrl-backspace ctrl-delete");
    assert_eq!(field.state(), "/home/Jürgen |/a.txt");
}

#[gpui::test]
fn uses_the_clipboard(cx: &mut TestAppContext) {
    let mut field = Field::new("größe", cx);
    let clipboard = |field: &Field| field.cx.read_from_clipboard().and_then(|item| item.text());
    // Without a selection there is nothing to copy.
    field.keys("ctrl-c ctrl-x");
    assert_eq!(clipboard(&field), None);
    field.keys("shift-left shift-left ctrl-c");
    assert_eq!(clipboard(&field).as_deref(), Some("ße"));
    field.keys("ctrl-x");
    assert_eq!(field.state(), "grö|");
    field.keys("home ctrl-v");
    assert_eq!(field.state(), "ße|grö");
    let item = ClipboardItem::new_string("a\nb\r\nc\n".into());
    field.cx.write_to_clipboard(item);
    field.keys("ctrl-a ctrl-v");
    assert_eq!(field.state(), "a b c|");
}

#[gpui::test]
fn its_keys_win_over_the_global_ones(cx: &mut TestAppContext) {
    let mut field = Field::new("abc", cx);
    field.keys("backspace home end up down enter escape");
    assert_eq!(field.state(), "ab|");
    assert_eq!(field.events(), [InputEvent::Submit, InputEvent::Cancel]);
    field
        .page
        .read_with(field.cx, |page, _| assert_eq!(page.global_keys, 0));
}

#[gpui::test]
fn losing_the_focus_cancels(cx: &mut TestAppContext) {
    let mut field = Field::new("abc", cx);
    // Another window in front is no reason to stop.
    field.cx.deactivate_window();
    field
        .cx
        .update(|window, _| assert!(!window.is_window_active()));
    assert_eq!(field.events(), []);
    field.cx.update(|window, _| window.activate_window());
    field.cx.run_until_parked();
    assert_eq!(field.events(), []);

    let page = field.page.clone();
    field.cx.update(|window, cx| {
        assert!(window.is_window_active());
        let focus = page.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    field.cx.run_until_parked();
    assert_eq!(field.events(), [InputEvent::Cancel]);
}

#[gpui::test]
fn selects_with_the_mouse(cx: &mut TestAppContext) {
    let mut field = Field::new("/home/grün x", cx);
    field.click(3, 1, Modifiers::default());
    assert_eq!(field.state(), "/ho|me/grün x");
    field.click(1, 1, Modifiers::shift());
    assert_eq!(field.state(), "/[ho]me/grün x");
    // The last letter of the word still belongs to it.
    field.click(4, 2, Modifiers::default());
    assert_eq!(field.state(), "/[home]/grün x");
    field.click(6, 2, Modifiers::default());
    assert_eq!(field.state(), "/home/[grün] x");
    field.click(6, 3, Modifiers::default());
    assert_eq!(field.state(), "[/home/grün x]");

    // Drag, also outside the field.
    let from = field.position(1);
    let to = field.position(5) + point(px(0.), px(300.));
    let none = Modifiers::default();
    field.cx.simulate_mouse_down(from, MouseButton::Left, none);
    field.cx.simulate_mouse_move(to, MouseButton::Left, none);
    assert_eq!(field.state(), "/[home]/grün x");
    field.cx.simulate_mouse_up(to, MouseButton::Left, none);
    field.cx.simulate_mouse_move(from, None, none);
    assert_eq!(field.state(), "/[home]/grün x");

    field
        .page
        .read_with(field.cx, |page, _| assert_eq!(page.mouse_downs, 0));
}

#[gpui::test]
fn long_text_scrolls_to_the_cursor(cx: &mut TestAppContext) {
    let text = "a long path that does not fit into the narrow field of this test";
    let mut field = Field::new(text, cx);
    let visible = |field: &mut Field| {
        field.update(|input, _, _| {
            assert_eq!(input.bounds.size.width, px(200.));
            let line = input.line.as_ref().unwrap();
            assert!(line.width > px(200.));
            let x = line.x_for_index(input.cursor) - input.scroll;
            assert!(x >= px(0.) && x + CURSOR_WIDTH <= px(200.), "{x:?}");
            input.scroll
        })
    };
    assert!(visible(&mut field) > px(0.));
    for _ in 0..text.len() {
        field.keys("left");
        visible(&mut field);
    }
    assert_eq!(visible(&mut field), px(0.));
    field.keys("end");
    assert!(visible(&mut field) > px(0.));
    // A click finds the right place in scrolled text.
    let offset = text.len() - 4;
    field.click(offset, 1, Modifiers::default());
    field.update(|input, _, _| assert_eq!(input.cursor, offset));
    field.keys("ctrl-a a");
    assert_eq!(field.update(|input, _, _| input.scroll), px(0.));
}

#[gpui::test]
fn composes_text(cx: &mut TestAppContext) {
    let mut field = Field::new("🙂", cx);
    field.update(|input, window, cx| {
        input.replace_and_mark_text_in_range(None, "にほ", Some(1..1), window, cx);
        assert_eq!(input.marked_text_range(window, cx), Some(2..4));
        let selected = input.selected_text_range(false, window, cx).unwrap();
        assert_eq!(selected.range, 3..3);
    });
    assert_eq!(field.state(), "🙂に|ほ");
    field.update(|input, window, cx| {
        input.replace_text_in_range(None, "日本", window, cx);
        assert_eq!(input.marked_text_range(window, cx), None);
        let mut actual = None;
        let text = input.text_for_range(2..3, &mut actual, window, cx);
        assert_eq!((text.as_deref(), actual), (Some("日"), Some(2..3)));
    });
    assert_eq!(field.state(), "🙂日本|");
}

#[gpui::test]
fn an_edit_clears_the_error(cx: &mut TestAppContext) {
    let mut field = Field::new("abc", cx);
    field.update(|input, _, cx| input.set_error(true, cx));
    field.keys("left");
    assert!(field.update(|input, _, _| input.error));
    field.keys("x");
    assert!(!field.update(|input, _, _| input.error));
}

#[gpui::test]
fn keeps_line_breaks_of_a_file_name(cx: &mut TestAppContext) {
    let mut field = Field::new("a\nb", cx);
    field.click(2, 1, Modifiers::default());
    field.keys("x");
    assert_eq!(field.state(), "a\nx|b");
}

#[gpui::test]
fn a_secret_is_only_drawn_as_dots(cx: &mut TestAppContext) {
    let mut field = Field::new("", cx);
    field.update(|input, _, cx| {
        input.set_masked(true, cx);
    });
    field.cx.simulate_input("ä b€d");
    let drawn = field.update(|input, _, _| input.line.as_ref().unwrap().text.to_string());
    assert_eq!(drawn, "•••••");
    // One click is between two characters, two select everything.
    field.click(2 * DOT.len(), 1, Modifiers::default());
    assert_eq!(field.state(), "ä |b€d");
    field.click(2 * DOT.len(), 2, Modifiers::default());
    assert_eq!(field.state(), "[ä b€d]");
    // It cannot be taken away.
    field.keys("ctrl-c ctrl-x");
    assert_eq!(field.state(), "[ä b€d]");
    assert!(field.cx.read_from_clipboard().is_none());
    field.keys("ctrl-left ctrl-right backspace");
    assert_eq!(field.state(), "ä b€|");
}

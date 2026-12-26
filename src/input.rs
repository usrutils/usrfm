// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! A text field with one line. The parent draws the box around it.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId,
    InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style, Subscription,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point,
    prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::Theme;

actions!(
    input,
    [
        Left,
        Right,
        SelectLeft,
        SelectRight,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Start,
        End,
        SelectToStart,
        SelectToEnd,
        SelectAll,
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        CopyText,
        CutText,
        PasteText,
        Submit,
        Cancel,
        /// Keeps a key from reaching the page behind the field.
        Ignore,
    ]
);

const CONTEXT: Option<&str> = Some("Input");
const CURSOR_WIDTH: Pixels = px(2.);
/// Stands for a character of a password.
const DOT: &str = "•";

#[cfg(target_os = "macos")]
macro_rules! main_key {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}

#[cfg(not(target_os = "macos"))]
macro_rules! main_key {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}

/// Bind these after the global keys: for the focused field both match equally well,
/// and then the later one wins.
pub fn keys() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("left", Left, CONTEXT),
        KeyBinding::new("right", Right, CONTEXT),
        KeyBinding::new("shift-left", SelectLeft, CONTEXT),
        KeyBinding::new("shift-right", SelectRight, CONTEXT),
        KeyBinding::new("home", Start, CONTEXT),
        KeyBinding::new("end", End, CONTEXT),
        KeyBinding::new("shift-home", SelectToStart, CONTEXT),
        KeyBinding::new("shift-end", SelectToEnd, CONTEXT),
        KeyBinding::new("backspace", Backspace, CONTEXT),
        KeyBinding::new("shift-backspace", Backspace, CONTEXT),
        KeyBinding::new("delete", Delete, CONTEXT),
        KeyBinding::new("enter", Submit, CONTEXT),
        KeyBinding::new("escape", Cancel, CONTEXT),
        KeyBinding::new("up", Ignore, CONTEXT),
        KeyBinding::new("down", Ignore, CONTEXT),
        KeyBinding::new(main_key!("a"), SelectAll, CONTEXT),
        KeyBinding::new(main_key!("c"), CopyText, CONTEXT),
        KeyBinding::new(main_key!("x"), CutText, CONTEXT),
        KeyBinding::new(main_key!("v"), PasteText, CONTEXT),
        KeyBinding::new(main_key!("left"), WordLeft, CONTEXT),
        KeyBinding::new(main_key!("right"), WordRight, CONTEXT),
        KeyBinding::new(main_key!("shift-left"), SelectWordLeft, CONTEXT),
        KeyBinding::new(main_key!("shift-right"), SelectWordRight, CONTEXT),
        KeyBinding::new(main_key!("backspace"), DeleteWordLeft, CONTEXT),
        KeyBinding::new(main_key!("delete"), DeleteWordRight, CONTEXT),
        KeyBinding::new("alt-left", WordLeft, CONTEXT),
        KeyBinding::new("alt-right", WordRight, CONTEXT),
        KeyBinding::new("alt-shift-left", SelectWordLeft, CONTEXT),
        KeyBinding::new("alt-shift-right", SelectWordRight, CONTEXT),
        KeyBinding::new("alt-backspace", DeleteWordLeft, CONTEXT),
        KeyBinding::new("alt-delete", DeleteWordRight, CONTEXT),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Enter.
    Submit,
    /// Escape, or something else in the window got the focus.
    Cancel,
}

pub struct Input {
    text: SharedString,
    placeholder: SharedString,
    /// The selection reaches from here to the cursor. Both are byte offsets.
    anchor: usize,
    cursor: usize,
    /// Text that an input method is still composing.
    marked: Option<Range<usize>>,
    error: bool,
    /// Draws dots instead of the text, for passwords.
    masked: bool,
    /// The mouse button is down and extends the selection.
    selecting: bool,
    /// How far the text is moved to the left.
    scroll: Pixels,
    /// What was drawn last, to find the text below the mouse.
    line: Option<ShapedLine>,
    bounds: Bounds<Pixels>,
    focus: FocusHandle,
    blur: Option<Subscription>,
}

impl EventEmitter<InputEvent> for Input {}

impl Focusable for Input {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Input {
    pub fn new(
        text: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = text.into();
        Self {
            anchor: text.len(),
            cursor: text.len(),
            text,
            placeholder: placeholder.into(),
            marked: None,
            error: false,
            masked: false,
            selecting: false,
            scroll: px(0.),
            line: None,
            bounds: Bounds::default(),
            focus: cx.focus_handle(),
            blur: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Tab stops here. The box around the field must not track the same focus, or Shift+Tab
    /// only goes from the field to its box.
    pub fn tab_stop(mut self) -> Self {
        self.focus = self.focus.tab_index(0).tab_stop(true);
        self
    }

    /// For passwords.
    pub fn secret(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn set_placeholder(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }

    /// Replaces everything, for example with a suggestion.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.marked = None;
        self.error = false;
        self.anchor = self.text.len();
        self.cursor = self.text.len();
        cx.notify();
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.cursor = self.text.len();
        cx.notify();
    }

    /// Selects a part. The range is in bytes, between two characters.
    pub fn select_part(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.anchor = range.start;
        self.cursor = range.end;
        cx.notify();
    }

    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }

    /// Shows the text as wrong until the next edit.
    pub fn set_error(&mut self, error: bool, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn select(&mut self, anchor: usize, cursor: usize, window: &Window, cx: &mut Context<Self>) {
        self.anchor = anchor;
        self.cursor = cursor;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.select(offset, offset, window, cx);
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.select(self.anchor, offset, window, cx);
    }

    /// Replaces a part of the text and puts the cursor behind the new part.
    /// Returns where the new part is.
    fn replace(
        &mut self,
        range: Range<usize>,
        new: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let new = new.replace("\r\n", " ").replace(['\r', '\n'], " ");
        self.text = [&self.text[..range.start], &new, &self.text[range.end..]]
            .concat()
            .into();
        let new = range.start..range.start + new.len();
        self.anchor = new.end;
        self.cursor = new.end;
        self.marked = None;
        self.error = false;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
        new
    }

    /// Deletes the selection, or everything between the cursor and `offset`.
    fn delete_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            range = self.cursor.min(offset)..self.cursor.max(offset);
        }
        if !range.is_empty() {
            self.replace(range, "", window, cx);
        }
    }

    fn previous_char(&self, offset: usize) -> usize {
        let mut chars = self.text.grapheme_indices(true).rev();
        chars.find(|(ix, _)| *ix < offset).map_or(0, |(ix, _)| ix)
    }

    fn next_char(&self, offset: usize) -> usize {
        let mut chars = self.text.grapheme_indices(true);
        chars
            .find(|(ix, _)| *ix > offset)
            .map_or(self.text.len(), |(ix, _)| ix)
    }

    /// The start of the word before `offset`.
    fn previous_word(&self, offset: usize) -> usize {
        // Nothing may tell where the words of a password are.
        if self.masked {
            return 0;
        }
        let mut words = self.text.split_word_bound_indices().rev();
        words
            .find(|(ix, part)| *ix < offset && is_word(part))
            .map_or(0, |(ix, _)| ix)
    }

    /// The end of the word after `offset`.
    fn next_word(&self, offset: usize) -> usize {
        if self.masked {
            return self.text.len();
        }
        self.text
            .split_word_bound_indices()
            .filter(|(_, part)| is_word(part))
            .map(|(ix, part)| ix + part.len())
            .find(|end| *end > offset)
            .unwrap_or(self.text.len())
    }

    /// The word, or the space or sign between words, that covers `offset`.
    fn word_at(&self, offset: usize) -> Range<usize> {
        if self.masked {
            return 0..self.text.len();
        }
        let mut words = self.text.split_word_bound_indices().rev();
        words
            .find(|(ix, _)| *ix <= offset)
            .map_or(0..0, |(ix, part)| ix..ix + part.len())
    }

    /// What is drawn for the text. A file name can hold line breaks, but GPUI cannot draw them.
    /// Offsets stay the same, except in a secret, see `drawn_offset`.
    fn shown(&self) -> SharedString {
        if self.masked {
            DOT.repeat(self.text.graphemes(true).count()).into()
        } else if self.text.contains('\n') {
            self.text.replace('\n', " ").into()
        } else {
            self.text.clone()
        }
    }

    /// Where an offset of the text is in what is drawn.
    fn drawn_offset(&self, offset: usize) -> usize {
        if self.masked {
            self.text[..offset].graphemes(true).count() * DOT.len()
        } else {
            offset
        }
    }

    /// The other way round.
    fn text_offset(&self, offset: usize) -> usize {
        if !self.masked {
            return offset;
        }
        let mut chars = self.text.grapheme_indices(true);
        chars
            .nth(offset / DOT.len())
            .map_or(self.text.len(), |(ix, _)| ix)
    }

    /// The last drawn line, if it still shows the current text.
    fn current_line(&self) -> Option<&ShapedLine> {
        self.line.as_ref().filter(|line| line.text == self.shown())
    }

    /// The start of the character below `x`.
    fn char_at(&self, x: Pixels) -> usize {
        let index = self
            .current_line()
            .and_then(|line| line.index_for_x(x - self.bounds.left() + self.scroll));
        match index.map(|index| self.text_offset(index)) {
            // The end of the character first, because a character can have several glyphs.
            Some(index) => self.previous_char(self.next_char(index)),
            None => self.text.len(),
        }
    }

    /// The place between two characters that is nearest to `x`.
    fn offset_at(&self, x: Pixels) -> usize {
        let start = self.char_at(x);
        let end = self.next_char(start);
        let Some(line) = self.current_line() else {
            return start;
        };
        let middle = (line.x_for_index(self.drawn_offset(start))
            + line.x_for_index(self.drawn_offset(end)))
            / 2.;
        if x - self.bounds.left() + self.scroll < middle {
            start
        } else {
            end
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection();
        let to = if selection.is_empty() {
            self.previous_char(self.cursor)
        } else {
            selection.start
        };
        self.move_to(to, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection();
        let to = if selection.is_empty() {
            self.next_char(self.cursor)
        } else {
            selection.end
        };
        self.move_to(to, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_char(self.cursor), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_char(self.cursor), window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.previous_word(self.cursor), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.next_word(self.cursor), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.previous_word(self.cursor), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.next_word(self.cursor), window, cx);
    }

    fn start(&mut self, _: &Start, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), window, cx);
    }

    fn select_to_start(&mut self, _: &SelectToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.text.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select(0, self.text.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_to(self.previous_char(self.cursor), window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_to(self.next_char(self.cursor), window, cx);
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_to(self.previous_word(self.cursor), window, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_to(self.next_word(self.cursor), window, cx);
    }

    fn copy(&mut self, _: &CopyText, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection();
        // Dots stay on the screen, and so does what they stand for.
        if !selection.is_empty() && !self.masked {
            let text = self.text[selection].to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &CutText, window: &mut Window, cx: &mut Context<Self>) {
        if self.masked {
            return;
        }
        self.copy(&CopyText, window, cx);
        self.delete_to(self.cursor, window, cx);
    }

    fn paste_text(&mut self, _: &PasteText, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste(item, window, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Cancel);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.selecting = event.click_count == 1;
        match event.click_count {
            1 if event.modifiers.shift => {
                self.select_to(self.offset_at(event.position.x), window, cx);
            }
            1 => self.move_to(self.offset_at(event.position.x), window, cx),
            2 => {
                let word = self.word_at(self.char_at(event.position.x));
                self.select(word.start, word.end, window, cx);
            }
            _ => self.select(0, self.text.len(), window, cx),
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The button may have been released outside the window.
        self.selecting &= event.dragging();
        if self.selecting {
            self.select_to(self.offset_at(event.position.x), window, cx);
        }
    }

    fn utf16_to_bytes(&self, range: &Range<usize>) -> Range<usize> {
        let start = byte_offset(&self.text, range.start);
        start..byte_offset(&self.text, range.end).max(start)
    }

    fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        utf16_len(&self.text[..range.start])..utf16_len(&self.text[..range.end])
    }

    /// What an input method replaces when it names no range.
    fn input_range(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.utf16_to_bytes(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection())
    }
}

fn is_word(part: &str) -> bool {
    part.chars()
        .any(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut passed = 0;
    for (ix, c) in text.char_indices() {
        if passed >= utf16 {
            return ix;
        }
        passed += c.len_utf16();
    }
    text.len()
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.utf16_to_bytes(&range);
        actual_range.replace(self.to_utf16(&range));
        if self.masked {
            return Some("*".repeat(utf16_len(&self.text[range])));
        }
        Some(self.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.to_utf16(&self.selection()),
            reversed: self.cursor < self.anchor,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.utf16_to_bytes(&range);
        self.select(range.start, range.end, window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(utf16_len(&self.text))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            // Text from a terminal often ends with a line break, which is not part of the path.
            let text = text.trim_end_matches(['\r', '\n']);
            self.replace(self.input_range(None), text, window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(self.input_range(range), text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new = self.replace(self.input_range(range), text, window, cx);
        if let Some(selected) = selected {
            let offset = |utf16| new.start + byte_offset(&self.text[new.clone()], utf16);
            (self.anchor, self.cursor) = (offset(selected.start), offset(selected.end));
        }
        self.marked = (!new.is_empty()).then_some(new);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.text.is_empty() {
            return Some(Bounds::new(bounds.origin, size(px(0.), bounds.size.height)));
        }
        let range = self.utf16_to_bytes(&range);
        let line = self.current_line()?;
        let x = |offset| bounds.left() + line.x_for_index(self.drawn_offset(offset)) - self.scroll;
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.bounds
            .contains(&point)
            .then(|| utf16_len(&self.text[..self.offset_at(point.x)]))
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.blur.is_none() {
            let focus = self.focus.clone();
            self.blur = Some(cx.on_blur(&focus, window, |_, window, cx| {
                // Switching to another window also blurs, but the field gets the focus back.
                if window.is_window_active() {
                    cx.emit(InputEvent::Cancel);
                }
            }));
        }
        div()
            .debug_selector(|| "input".into())
            .key_context("Input")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .w_full()
            .min_w_0()
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::start))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_to_start))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste_text))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(|_: &Ignore, _, _| {})
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .child(Line(cx.entity()))
    }
}

/// Draws the text, the selection and the cursor.
struct Line(Entity<Input>);

struct Drawn {
    line: ShapedLine,
    scroll: Pixels,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Drawn;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let input = self.0.read(cx);
        let theme = Theme::of(window);
        let style = window.text_style();

        let (text, color) = if input.text.is_empty() {
            (input.placeholder.clone(), theme.muted)
        } else if input.error {
            (input.shown(), theme.danger)
        } else {
            (input.shown(), theme.text)
        };
        let marked = input.marked.clone().filter(|_| !input.masked);
        let marked = marked.unwrap_or(0..0);
        let run = |len, underline| TextRun {
            len,
            font: style.font(),
            color: color.into(),
            background_color: None,
            underline,
            strikethrough: None,
        };
        let underline = UnderlineStyle {
            color: Some(color.into()),
            thickness: px(1.),
            wavy: false,
        };
        let mut runs = vec![
            run(marked.start, None),
            run(marked.len(), Some(underline)),
            run(text.len() - marked.end, None),
        ];
        runs.retain(|run| run.len > 0);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        // Move the text only as far as needed to show the cursor, and leave no gap at its end.
        let cursor = line.x_for_index(input.drawn_offset(input.cursor));
        let width = (bounds.size.width - CURSOR_WIDTH).max(px(0.));
        let scroll = input
            .scroll
            .min(cursor)
            .max(cursor - width)
            .min(line.width - width)
            .max(px(0.));

        let x = |offset| bounds.left() + line.x_for_index(input.drawn_offset(offset)) - scroll;
        let selected = input.selection();
        let selection = (!selected.is_empty()).then(|| {
            let area = Bounds::from_corners(
                point(x(selected.start), bounds.top()),
                point(x(selected.end), bounds.bottom()),
            );
            fill(area, theme.selected)
        });
        let active = input.focus.is_focused(window) && window.is_window_active();
        let cursor = (active && selected.is_empty()).then(|| {
            let origin = point(x(input.cursor), bounds.top());
            fill(
                Bounds::new(origin, size(CURSOR_WIDTH, bounds.size.height)),
                theme.accent,
            )
        });
        Drawn {
            line,
            scroll,
            selection,
            cursor,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);

        // On the window and not on the field, so the mouse can leave the field while it selects.
        let input = self.0.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() && input.read(cx).selecting {
                input.update(cx, |input, cx| input.mouse_move(event, window, cx));
            }
        });
        // Capture, because another element may stop the event.
        let input = self.0.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                input.update(cx, |input, _| input.selecting = false);
            }
        });

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = drawn.selection.take() {
                window.paint_quad(selection);
            }
            let origin = point(bounds.left() - drawn.scroll, bounds.top());
            let height = window.line_height();
            if let Err(error) = drawn
                .line
                .paint(origin, height, TextAlign::Left, None, window, cx)
            {
                eprintln!("usrfm: cannot draw the text field: {error:#}");
            }
            if let Some(cursor) = drawn.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        self.0.update(cx, |input, _| {
            input.line = Some(drawn.line.clone());
            input.scroll = drawn.scroll;
            input.bounds = bounds;
        });
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;

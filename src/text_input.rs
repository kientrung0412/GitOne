//! A text field for GPUI with IME support (needed for Vietnamese input methods
//! such as Unikey / ibus-bamboo), selection, clipboard and optional multiple lines.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    actions, anchored, deferred, div, fill, point, prelude::*, px, relative, size, App, Bounds,
    ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
};
use unicode_segmentation::*;

use crate::completion::{self, Completer, Item, Kind};
use crate::theme;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        WordLeft,
        WordRight,
        Paste,
        Cut,
        Copy,
        Enter,
        Submit,
        Cancel,
        AcceptCompletion,
        ShowCompletions,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("TextInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("shift-insert", Paste, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("ctrl-insert", Copy, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("ctrl-left", WordLeft, ctx),
        KeyBinding::new("ctrl-right", WordRight, ctx),
        KeyBinding::new("enter", Enter, ctx),
        KeyBinding::new("ctrl-enter", Submit, ctx),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("tab", AcceptCompletion, ctx),
        KeyBinding::new("ctrl-space", ShowCompletions, ctx),
        // macOS style bindings, harmless elsewhere.
        KeyBinding::new("cmd-a", SelectAll, ctx),
        KeyBinding::new("cmd-v", Paste, ctx),
        KeyBinding::new("cmd-c", Copy, ctx),
        KeyBinding::new("cmd-x", Cut, ctx),
        KeyBinding::new("cmd-enter", Submit, ctx),
    ]);
}

pub enum InputEvent {
    Changed,
    Submit,
    Cancel,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    multiline: bool,
    pub min_rows: usize,
    pub mono: bool,
    pub small: bool,
    /// Fits in a 22px diff row.
    pub inline: bool,
    last_lines: Vec<(usize, ShapedLine)>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    is_selecting: bool,
    goal_x: Option<Pixels>,
    /// Word completion and spell checking (commit messages).
    completer: Option<Arc<Completer>>,
    /// Paths offered by the "list of files" snippet.
    snippet_files: Vec<String>,
    popup: Option<Popup>,
    misspelled: Vec<Range<usize>>,
}

struct Popup {
    items: Vec<Item>,
    sel: usize,
    /// Text replaced when an item is accepted.
    range: Range<usize>,
    /// Opened with Ctrl+Space / right click, or navigated with the arrows:
    /// only then does Enter accept (otherwise it starts a new line).
    explicit: bool,
}

const POPUP_MAX: usize = 12;

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        multiline: bool,
    ) -> Self {
        TextInput {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            multiline,
            min_rows: if multiline { 4 } else { 1 },
            mono: false,
            small: false,
            inline: false,
            last_lines: Vec::new(),
            last_bounds: None,
            last_line_height: px(18.),
            is_selecting: false,
            goal_x: None,
            completer: None,
            snippet_files: Vec::new(),
            popup: None,
            misspelled: Vec::new(),
        }
    }

    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn rows(mut self, rows: usize) -> Self {
        self.min_rows = rows;
        self
    }

    pub fn text(&self) -> String {
        self.content.clone()
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let mut t: String = text.into();
        if !self.multiline {
            t = t.replace(['\r', '\n'], " ");
        }
        self.content = t;
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.popup = None;
        self.recheck_spelling();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Turns on completion and spell checking with the given word sources.
    pub fn set_completer(&mut self, completer: Arc<Completer>, cx: &mut Context<Self>) {
        self.completer = Some(completer);
        self.recheck_spelling();
        cx.notify();
    }

    pub fn set_snippet_files(&mut self, files: Vec<String>) {
        self.snippet_files = files;
    }

    fn recheck_spelling(&mut self) {
        self.misspelled = match &self.completer {
            Some(c) => c.misspelled(&self.content),
            None => Vec::new(),
        };
    }

    /// The word ending at the cursor (letters, digits and `_ - . / '`).
    fn word_before_cursor(&self) -> Range<usize> {
        let end = self.cursor_offset();
        let start = self.content[..end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\''))
            .last()
            .map(|(i, _)| i)
            .unwrap_or(end);
        // A word never starts with punctuation.
        let lead = self.content[start..end].len()
            - self.content[start..end]
                .trim_start_matches(['.', '-', '\'', '/'])
                .len();
        start + lead..end
    }

    fn subject_start(&self, at: usize) -> bool {
        !self.content[..at].contains('\n') && self.content[..at].trim().is_empty()
    }

    /// Recomputes the suggestion list. `force` (Ctrl+Space) also shows
    /// snippets for an empty word and corrections for a misspelled one.
    fn update_popup(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(c) = self.completer.clone() else {
            return;
        };
        if !self.selected_range.is_empty() || self.marked_range.is_some() {
            self.popup = None;
            return;
        }
        let range = self.word_before_cursor();
        let prefix = &self.content[range.clone()];
        let subject = self.subject_start(range.start);
        let mut items = Vec::new();
        let mut replace = range.clone();
        if prefix.is_empty() {
            if force {
                items = c.snippets(subject, &self.snippet_files);
            }
        } else {
            if force {
                // The whole word under the cursor, if it is misspelled.
                let word_end = range.end
                    + self.content[range.end..]
                        .find(|ch: char| !(ch.is_alphanumeric() || ch == '\''))
                        .unwrap_or(self.content.len() - range.end);
                if let Some(bad) = self
                    .misspelled
                    .iter()
                    .find(|r| r.start <= range.start && r.end >= range.start)
                    .cloned()
                {
                    let bad = bad.start..bad.end.max(word_end);
                    items = self.spelling_items(&c, &self.content[bad.clone()]);
                    replace = bad;
                }
            }
            if items.is_empty() && (force || prefix.chars().count() >= 2) {
                items = c.suggest(prefix, subject, POPUP_MAX);
            }
        }
        self.popup = (!items.is_empty()).then_some(Popup {
            items,
            sel: 0,
            range: replace,
            explicit: force,
        });
        cx.notify();
    }

    fn spelling_items(&self, c: &Completer, word: &str) -> Vec<Item> {
        let mut items: Vec<Item> = c
            .corrections(word, 6)
            .into_iter()
            .map(|w| Item {
                label: w.clone(),
                insert: w,
                kind: Kind::Spelling,
                detail: None,
            })
            .collect();
        items.push(Item {
            label: format!("Add “{word}” to dictionary"),
            insert: word.to_string(),
            kind: Kind::Learn,
            detail: None,
        });
        items
    }

    /// Opens corrections for the misspelled word at `idx` (right click).
    fn spelling_popup_at(&mut self, idx: usize, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.completer.clone() else {
            return false;
        };
        let Some(bad) = self
            .misspelled
            .iter()
            .find(|r| r.start <= idx && idx <= r.end)
            .cloned()
        else {
            return false;
        };
        let items = self.spelling_items(&c, &self.content[bad.clone()]);
        self.selected_range = bad.end..bad.end;
        self.selection_reversed = false;
        self.popup = Some(Popup {
            items,
            sel: 0,
            range: bad,
            explicit: true,
        });
        cx.notify();
        true
    }

    fn accept(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.popup.take() else { return };
        let Some(item) = p.items.get(index).cloned() else {
            return;
        };
        if item.kind == Kind::Learn {
            completion::learn(&item.insert);
            self.recheck_spelling();
            cx.notify();
            return;
        }
        let r = p.range.start.min(self.content.len())..p.range.end.min(self.content.len());
        self.selected_range = r;
        self.replace_text_in_range(None, &item.insert, window, cx);
        self.popup = None;
    }

    fn accept_completion(
        &mut self,
        _: &AcceptCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.popup {
            Some(p) => {
                let sel = p.sel;
                self.accept(sel, window, cx);
            }
            None => cx.propagate(),
        }
    }

    fn show_completions(&mut self, _: &ShowCompletions, _: &mut Window, cx: &mut Context<Self>) {
        if self.completer.is_none() {
            cx.propagate();
            return;
        }
        self.update_popup(true, cx);
    }

    fn move_popup(&mut self, delta: i32, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.popup.as_mut() else {
            return false;
        };
        let n = p.items.len() as i32;
        p.sel = ((p.sel as i32 + delta).rem_euclid(n)) as usize;
        p.explicit = true;
        cx.notify();
        true
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    // ------------------------------------------------------------ actions

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_popup(-1, cx) {
            return;
        }
        let t = self.vertical_target(-1);
        let goal = self.goal_x;
        self.move_to(t, cx);
        self.goal_x = goal;
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_popup(1, cx) {
            return;
        }
        let t = self.vertical_target(1);
        let goal = self.goal_x;
        self.move_to(t, cx);
        self.goal_x = goal;
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let t = self.vertical_target(-1);
        let goal = self.goal_x;
        self.select_to(t, cx);
        self.goal_x = goal;
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let t = self.vertical_target(1);
        let goal = self.goal_x;
        self.select_to(t, cx);
        self.goal_x = goal;
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_start(self.cursor_offset()), cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_end(self.cursor_offset()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_start(self.cursor_offset()), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_end(self.cursor_offset()), cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let off = self.cursor_offset();
        let target = self
            .content
            .unicode_word_indices()
            .map(|(i, _)| i)
            .filter(|i| *i < off)
            .last()
            .unwrap_or(0);
        self.move_to(target, cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let off = self.cursor_offset();
        let target = self
            .content
            .unicode_word_indices()
            .map(|(i, w)| i + w.len())
            .find(|e| *e > off)
            .unwrap_or(self.content.len());
        self.move_to(target, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx)
        }
        let had_popup = self.popup.is_some();
        self.replace_text_in_range(None, "", window, cx);
        if had_popup {
            self.update_popup(false, cx);
        }
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.popup {
            if p.explicit {
                let sel = p.sel;
                self.accept(sel, window, cx);
                return;
            }
            self.popup = None;
        }
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.emit(InputEvent::Submit);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        cx.notify();
        cx.emit(InputEvent::Submit);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            cx.notify();
            return;
        }
        cx.emit(InputEvent::Cancel);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;
        let idx = self.index_for_mouse_position(event.position);
        if event.click_count >= 2 {
            // Select the word under the cursor.
            let mut start = 0;
            let mut end = self.content.len();
            for (i, w) in self.content.split_word_bound_indices() {
                if i <= idx && idx <= i + w.len() {
                    start = i;
                    end = i + w.len();
                    break;
                }
            }
            self.selected_range = start..end;
            self.selection_reversed = false;
            cx.notify();
            return;
        }
        if event.modifiers.shift {
            self.select_to(idx, cx);
        } else {
            self.move_to(idx, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n");
            let text = if self.multiline {
                text
            } else {
                text.replace('\n', " ")
            };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    // ------------------------------------------------------------ helpers

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.popup = None;
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.goal_x = None;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.popup = None;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.goal_x = None;
        cx.notify()
    }

    fn line_start(&self, offset: usize) -> usize {
        self.content[..offset]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0)
    }

    fn line_end(&self, offset: usize) -> usize {
        self.content[offset..]
            .find('\n')
            .map(|i| i + offset)
            .unwrap_or(self.content.len())
    }

    /// Byte ranges of each logical line.
    fn line_ranges(&self) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        for (i, c) in self.content.char_indices() {
            if c == '\n' {
                out.push(start..i);
                start = i + 1;
            }
        }
        out.push(start..self.content.len());
        out
    }

    fn line_index_of(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .matches('\n')
            .count()
    }

    fn vertical_target(&mut self, dir: i32) -> usize {
        let off = self.cursor_offset();
        let ranges = self.line_ranges();
        let li = self.line_index_of(off);
        let x = self.goal_x.unwrap_or_else(|| self.x_for_offset(off));
        self.goal_x = Some(x);
        let target_line = li as i32 + dir;
        if target_line < 0 {
            return 0;
        }
        if target_line as usize >= ranges.len() {
            return self.content.len();
        }
        let tl = target_line as usize;
        let r = ranges[tl].clone();
        match self.last_lines.iter().find(|(s, _)| *s == r.start) {
            Some((_, line)) => r.start + line.closest_index_for_x(x).min(r.len()),
            None => r.start + (off - ranges[li].start).min(r.len()),
        }
    }

    fn x_for_offset(&self, offset: usize) -> Pixels {
        let ls = self.line_start(offset);
        self.last_lines
            .iter()
            .find(|(s, _)| *s == ls)
            .map(|(_, l)| l.x_for_index(offset - ls))
            .unwrap_or(px(0.))
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds.as_ref() else {
            return 0;
        };
        if self.last_lines.is_empty() {
            return 0;
        }
        if position.y < bounds.top() {
            return 0;
        }
        let row = ((position.y - bounds.top()) / self.last_line_height).floor() as usize;
        if row >= self.last_lines.len() {
            return self.content.len();
        }
        let (start, line) = &self.last_lines[row];
        start + line.closest_index_for_x(position.x - bounds.left())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = if self.multiline {
            new_text.to_string()
        } else {
            new_text.replace(['\r', '\n'], " ")
        };
        self.content =
            self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..];
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        self.goal_x = None;
        self.recheck_spelling();
        if self.completer.is_some() {
            let typed_word = !new_text.is_empty()
                && new_text.chars().count() <= 2
                && new_text
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'));
            if typed_word {
                self.update_popup(false, cx);
            } else {
                self.popup = None;
            }
        }
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            self.content[0..range.start].to_owned() + new_text + &self.content[range.end..];
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|range_utf16| {
                // The selection range is relative to the inserted text.
                let start = range.start
                    + new_text
                        .chars()
                        .scan(0usize, |acc, c| {
                            let r = *acc;
                            *acc += c.len_utf16();
                            Some((r, c))
                        })
                        .take_while(|(u, _)| *u < range_utf16.start)
                        .map(|(_, c)| c.len_utf8())
                        .sum::<usize>();
                let end = range.start
                    + new_text
                        .chars()
                        .scan(0usize, |acc, c| {
                            let r = *acc;
                            *acc += c.len_utf16();
                            Some((r, c))
                        })
                        .take_while(|(u, _)| *u < range_utf16.end)
                        .map(|(_, c)| c.len_utf8())
                        .sum::<usize>();
                start..end
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.recheck_spelling();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let li = self.line_index_of(range.start);
        let (start, line) = self.last_lines.get(li)?;
        let top = bounds.top() + self.last_line_height * li as f32;
        let end_in_line = (range.end.max(range.start) - start).min(line.len);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(range.start - start), top),
            point(
                bounds.left() + line.x_for_index(end_in_line),
                top + self.last_line_height,
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let idx = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(idx))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    lines: Vec<(usize, ShapedLine)>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
    line_height: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let rows = input.content.matches('\n').count() + 1;
        let rows = rows.max(input.min_rows);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (window.line_height() * rows as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let cursor = input.cursor_offset();
        let selected = input.selected_range.clone();
        let marked = input.marked_range.clone();

        let mut lines = Vec::new();
        if input.content.is_empty() {
            let run = TextRun {
                len: input.placeholder.len(),
                font: style.font(),
                color: theme::text_faint(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line =
                window
                    .text_system()
                    .shape_line(input.placeholder.clone(), font_size, &[run], None);
            lines.push((0usize, line));
        } else {
            for r in input.line_ranges() {
                let text = &input.content[r.clone()];
                let base = TextRun {
                    len: text.len(),
                    font: style.font(),
                    color: style.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                // Underlines: IME composition (solid) and misspellings (wavy red).
                // The word being typed at the cursor is not flagged yet.
                let mut marks: Vec<(Range<usize>, UnderlineStyle)> = Vec::new();
                for m in input.misspelled.iter() {
                    if m.end == cursor && selected.is_empty() {
                        continue;
                    }
                    if m.start >= r.start && m.end <= r.end {
                        marks.push((
                            m.start - r.start..m.end - r.start,
                            UnderlineStyle {
                                color: Some(theme::red()),
                                thickness: px(1.),
                                wavy: true,
                            },
                        ));
                    }
                }
                if let Some(m) = &marked {
                    if m.start < r.end && m.end > r.start {
                        let ms = m.start.max(r.start) - r.start;
                        let me = m.end.min(r.end) - r.start;
                        marks.retain(|(x, _)| x.end <= ms || x.start >= me);
                        marks.push((
                            ms..me,
                            UnderlineStyle {
                                color: Some(base.color),
                                thickness: px(1.),
                                wavy: false,
                            },
                        ));
                    }
                }
                marks.sort_by_key(|(x, _)| x.start);
                let mut runs = Vec::new();
                let mut at = 0;
                for (x, u) in marks {
                    if x.start > at {
                        runs.push(TextRun {
                            len: x.start - at,
                            ..base.clone()
                        });
                    }
                    runs.push(TextRun {
                        len: x.end - x.start,
                        underline: Some(u),
                        ..base.clone()
                    });
                    at = x.end;
                }
                if at < text.len() || runs.is_empty() {
                    runs.push(TextRun {
                        len: text.len() - at,
                        ..base
                    });
                }
                let line = window.text_system().shape_line(
                    SharedString::from(text.to_string()),
                    font_size,
                    &runs,
                    None,
                );
                lines.push((r.start, line));
            }
        }

        let mut selections = Vec::new();
        let mut cursor_quad = None;
        if !input.content.is_empty() || selected.is_empty() {
            for (i, (start, line)) in lines.iter().enumerate() {
                let top = bounds.top() + line_height * i as f32;
                let end = start
                    + if input.content.is_empty() {
                        0
                    } else {
                        line.len
                    };
                if !selected.is_empty() && selected.start <= end && selected.end >= *start {
                    let s = selected.start.max(*start) - start;
                    let e = selected.end.min(end) - start;
                    let mut x1 = line.x_for_index(e);
                    if selected.end > end {
                        x1 += px(6.);
                    }
                    selections.push(fill(
                        Bounds::from_corners(
                            point(bounds.left() + line.x_for_index(s), top),
                            point(bounds.left() + x1, top + line_height),
                        ),
                        theme::selection(),
                    ));
                }
                if selected.is_empty() && cursor >= *start && cursor <= end {
                    let x = if input.content.is_empty() {
                        px(0.)
                    } else {
                        line.x_for_index(cursor - start)
                    };
                    cursor_quad = Some(fill(
                        Bounds::new(
                            point(bounds.left() + x, top + px(2.)),
                            size(px(1.5), line_height - px(4.)),
                        ),
                        theme::accent(),
                    ));
                }
            }
        }
        PrepaintState {
            lines,
            cursor: cursor_quad,
            selections,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for s in prepaint.selections.drain(..) {
            window.paint_quad(s);
        }
        let lh = prepaint.line_height;
        for (i, (_, line)) in prepaint.lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + lh * i as f32);
            let _ = line.paint(origin, lh, window, cx);
        }
        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }
        let lines = std::mem::take(&mut prepaint.lines);
        let is_empty = self.input.read(cx).content.is_empty();
        self.input.update(cx, |input, _cx| {
            input.last_lines = if is_empty { Vec::new() } else { lines };
            input.last_bounds = Some(bounds);
            input.last_line_height = lh;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        if !focused {
            self.popup = None;
        }
        let popup = self.render_popup(cx);
        let mut frame = div()
            .id("text-input-frame")
            .w_full()
            .bg(theme::input_bg())
            .border_1()
            .border_color(if focused {
                theme::accent()
            } else {
                theme::border_strong()
            })
            .rounded(px(if self.inline { 2. } else { 5. }))
            .px(px(if self.inline { 3. } else { 8. }))
            .py(px(if self.inline {
                1.
            } else if self.small {
                3.
            } else {
                6.
            }))
            .overflow_hidden();
        if self.mono {
            frame = frame
                .font_family(theme::MONO_FONT)
                .text_size(px(12.5))
                .line_height(px(18.));
        } else {
            frame = frame.text_size(px(13.)).line_height(px(18.));
        }
        if self.multiline {
            frame = frame.overflow_y_scroll();
        }
        div()
            .flex()
            .w_full()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle);
                    let idx = this.index_for_mouse_position(ev.position);
                    if this.spelling_popup_at(idx, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .on_action(cx.listener(Self::accept_completion))
            .on_action(cx.listener(Self::show_completions))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .text_color(theme::text())
            .child(frame.child(TextElement { input: cx.entity() }))
            .children(popup)
    }
}

impl TextInput {
    fn render_popup(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let p = self.popup.as_ref()?;
        let bounds = self.last_bounds?;
        let start = p.range.start.min(self.content.len());
        let row = self.line_index_of(start);
        let x = if self.content.is_empty() {
            px(0.)
        } else {
            self.x_for_offset(start)
        };
        let pos = point(
            bounds.left() + x - px(6.),
            bounds.top() + self.last_line_height * (row as f32 + 1.) + px(4.),
        );
        let sel = p.sel;
        let typed = self.content[start..self.cursor_offset().max(start).min(self.content.len())]
            .chars()
            .count();
        let rows = p.items.iter().enumerate().map(|(i, item)| {
            let active = i == sel;
            let kind_color = match item.kind {
                Kind::Type => theme::purple(),
                Kind::File | Kind::Path => theme::blue(),
                Kind::Snippet => theme::yellow(),
                Kind::History => theme::green(),
                Kind::Spelling | Kind::Learn => theme::orange(),
                Kind::Common | Kind::Word => theme::text_faint(),
            };
            // Bold the part that matches what was typed.
            let label = item.label.clone();
            let split = if matches!(item.kind, Kind::Spelling | Kind::Learn | Kind::Snippet) {
                0
            } else {
                label
                    .char_indices()
                    .nth(typed)
                    .map(|(b, _)| b)
                    .unwrap_or(label.len())
            };
            let (head, tail) = label.split_at(split);
            div()
                .id(("completion", i))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(22.))
                .px(px(8.))
                .rounded(px(3.))
                .cursor_pointer()
                .when(active, |d| d.bg(theme::selected()))
                .when(!active, |d| d.hover(|s| s.bg(theme::hover())))
                .child(
                    div()
                        .w(px(6.))
                        .h(px(6.))
                        .rounded(px(3.))
                        .flex_none()
                        .bg(kind_color),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(theme::text())
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::white())
                                .child(head.to_string()),
                        )
                        .child(tail.to_string()),
                )
                .child(div().flex_1())
                .when_some(item.detail.clone(), |d, t| {
                    d.child(
                        div()
                            .max_w(px(260.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(theme::text_faint())
                            .child(t),
                    )
                })
                .when(!item.kind.label().is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_color(theme::text_faint())
                            .child(item.kind.label()),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.accept(i, window, cx);
                    }),
                )
        });
        Some(
            deferred(
                anchored()
                    .position(pos)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .id("completion-popup")
                            .occlude()
                            .min_w(px(280.))
                            .max_w(px(620.))
                            .max_h(px(22. * POPUP_MAX as f32 + 30.))
                            .overflow_y_scroll()
                            .p(px(3.))
                            .bg(theme::panel())
                            .border_1()
                            .border_color(theme::border_strong())
                            .rounded(px(6.))
                            .shadow_lg()
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.5))
                            .children(rows)
                            .child(
                                div()
                                    .px(px(8.))
                                    .pt(px(3.))
                                    .border_t_1()
                                    .border_color(theme::border())
                                    .text_size(px(11.))
                                    .text_color(theme::text_faint())
                                    .child(
                                        "Tab insert · ↑↓ then Enter · Esc close · Ctrl+Space more",
                                    ),
                            ),
                    ),
            )
            .with_priority(2),
        )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

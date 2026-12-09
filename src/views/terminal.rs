//! Integrated terminal panel backed by `alacritty_terminal`.
//!
//! The PTY and VT parser run on alacritty's own I/O thread; this view only
//! locks the grid while rendering and forwards key presses as bytes.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use alacritty_terminal::event::{Event as TermEvent, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{test::TermSize, Config, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    canvas, div, font, px, rgb, App, Bounds, ClipboardItem, Context, EventEmitter, FocusHandle,
    Focusable, FontWeight, HighlightStyle, Hsla, KeyBinding, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, NoAction, Pixels, ScrollWheelEvent, StyledText, Task,
    UnderlineStyle, Window,
};

use crate::theme;

const FONT_SIZE: f32 = 13.;
const LINE_H: f32 = 17.;
const PAD: f32 = 6.;

/// Keys the workspace binds globally; inside the terminal they go to the shell.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("Terminal");
    let keys = [
        "f5",
        "ctrl-r",
        "ctrl-shift-f",
        "escape",
        "ctrl-o",
        "ctrl-1",
        "ctrl-2",
        "ctrl-3",
        "ctrl-4",
        "ctrl-5",
        "ctrl-6",
        "ctrl-7",
        "ctrl-8",
        "ctrl-,",
        "ctrl-q",
        "up",
        "down",
        "k",
        "j",
        "ctrl-k",
        "ctrl-t",
        "ctrl-b",
        "ctrl-f",
        "ctrl-d",
        "ctrl-a",
        "ctrl-/",
        "ctrl-alt-c",
        "ctrl-shift-k",
        "ctrl-shift-n",
        "ctrl-alt-s",
        "ctrl-alt-z",
        "f1",
        "enter",
        "delete",
        "home",
        "end",
        "space",
    ];
    cx.bind_keys(keys.iter().map(|k| KeyBinding::new(k, NoAction, ctx)));
}

#[derive(Clone)]
struct Listener(UnboundedSender<TermEvent>);

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.unbounded_send(event);
    }
}

pub struct Pending {
    term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    rx: futures::channel::mpsc::UnboundedReceiver<TermEvent>,
    cols: u16,
    lines: u16,
}

pub enum TerminalEvent {
    Exited,
}

pub struct TerminalView {
    focus: FocusHandle,
    term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    cols: u16,
    lines: u16,
    cell_w: f32,
    /// Top-left of the text area in window coordinates.
    origin: (f32, f32),
    selecting: bool,
    pub title: String,
    _events: Task<()>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn default_shell() -> tty::Shell {
    #[cfg(windows)]
    {
        let ps = std::env::var("SystemRoot")
            .map(|r| format!("{r}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
            .unwrap_or_else(|_| "powershell.exe".into());
        if Path::new(&ps).exists() {
            return tty::Shell::new(ps, vec!["-NoLogo".into()]);
        }
        tty::Shell::new(
            std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()),
            vec![],
        )
    }
    #[cfg(not(windows))]
    {
        let sh = std::env::var("SHELL")
            .ok()
            .filter(|s| Path::new(s).exists())
            .unwrap_or_else(|| {
                if Path::new("/bin/bash").exists() {
                    "/bin/bash".into()
                } else {
                    "/bin/sh".into()
                }
            });
        tty::Shell::new(sh, vec![])
    }
}

impl TerminalView {
    /// Starts the shell. Done outside `cx.new` so a failure can be reported.
    pub fn spawn(cwd: &Path) -> anyhow::Result<Pending> {
        let (cols, lines) = (100u16, 16u16);
        let mut env = std::collections::HashMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
        let opts = tty::Options {
            shell: Some(default_shell()),
            working_directory: Some(cwd.to_path_buf()),
            drain_on_exit: true,
            env,
            #[cfg(windows)]
            escape_args: true,
        };
        let size = WindowSize {
            num_lines: lines,
            num_cols: cols,
            cell_width: 8,
            cell_height: LINE_H as u16,
        };
        let pty = tty::new(&opts, size, 0)?;
        let (tx, rx) = unbounded();
        let listener = Listener(tx);
        let config = Config {
            scrolling_history: 10_000,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &TermSize::new(cols as usize, lines as usize),
            listener.clone(),
        )));
        let ev_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let notifier = Notifier(ev_loop.channel());
        ev_loop.spawn();
        Ok(Pending {
            term,
            notifier,
            rx,
            cols,
            lines,
        })
    }

    pub fn new(p: Pending, cx: &mut Context<Self>) -> Self {
        let Pending {
            term,
            notifier,
            mut rx,
            cols,
            lines,
        } = p;
        let events = cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut batch = vec![first];
                while let Ok(Some(e)) = rx.try_next() {
                    batch.push(e);
                }
                let alive = this.update(cx, |t, cx| {
                    for e in batch {
                        t.on_term_event(e, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });

        Self {
            focus: cx.focus_handle(),
            term,
            notifier,
            cols,
            lines,
            cell_w: 8.,
            origin: (0., 0.),
            selecting: false,
            title: String::new(),
            _events: events,
        }
    }

    fn on_term_event(&mut self, e: TermEvent, cx: &mut Context<Self>) {
        match e {
            TermEvent::Title(t) => self.title = t,
            TermEvent::ResetTitle => self.title.clear(),
            TermEvent::PtyWrite(s) => self.notifier.notify(s.into_bytes()),
            TermEvent::ClipboardStore(_, s) => cx.write_to_clipboard(ClipboardItem::new_string(s)),
            TermEvent::ClipboardLoad(_, f) => {
                let text = cx
                    .read_from_clipboard()
                    .and_then(|c| c.text())
                    .unwrap_or_default();
                self.notifier.notify(f(&text).into_bytes());
            }
            TermEvent::ColorRequest(i, f) => {
                let c = self.term.lock().colors()[i].unwrap_or_else(|| palette(i));
                self.notifier.notify(f(c).into_bytes());
            }
            TermEvent::TextAreaSizeRequest(f) => {
                let ws = self.window_size();
                self.notifier.notify(f(ws).into_bytes());
            }
            TermEvent::Exit | TermEvent::ChildExit(_) => cx.emit(TerminalEvent::Exited),
            _ => {}
        }
    }

    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.cols,
            cell_width: self.cell_w.round() as u16,
            cell_height: LINE_H as u16,
        }
    }

    fn write(&mut self, bytes: impl Into<Cow<'static, [u8]>>) {
        {
            let mut t = self.term.lock();
            t.scroll_display(Scroll::Bottom);
            t.selection = None;
        }
        self.notifier.notify(bytes);
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            return;
        };
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            self.write(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes());
        } else {
            self.write(text.into_bytes());
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self
            .term
            .lock()
            .selection_to_string()
            .filter(|s| !s.is_empty());
        match text {
            Some(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                true
            }
            None => false,
        }
    }

    /// Called during prepaint with the text area; resizes the PTY to fit.
    fn fit(&mut self, bounds: Bounds<Pixels>, cell_w: f32, cx: &mut Context<Self>) {
        self.origin = (
            f32::from(bounds.origin.x) + PAD,
            f32::from(bounds.origin.y) + 2.,
        );
        self.cell_w = cell_w;
        let w = f32::from(bounds.size.width) - PAD * 2.;
        let h = f32::from(bounds.size.height) - 4.;
        let cols = ((w / cell_w).floor() as u16).max(10);
        let lines = ((h / LINE_H).floor() as u16).max(2);
        if (cols, lines) != (self.cols, self.lines) {
            self.cols = cols;
            self.lines = lines;
            self.term
                .lock()
                .resize(TermSize::new(cols as usize, lines as usize));
            let ws = self.window_size();
            self.notifier.on_resize(ws);
            cx.notify();
        }
    }

    fn grid_point(&self, pos: gpui::Point<Pixels>) -> (GridPoint, Side) {
        let x = (f32::from(pos.x) - self.origin.0).max(0.);
        let y = (f32::from(pos.y) - self.origin.1).max(0.);
        let col = ((x / self.cell_w) as usize).min(self.cols.saturating_sub(1) as usize);
        let side = if x - col as f32 * self.cell_w > self.cell_w / 2. {
            Side::Right
        } else {
            Side::Left
        };
        let row = ((y / LINE_H) as i32).min(self.lines as i32 - 1);
        let offset = self.term.lock().grid().display_offset() as i32;
        (GridPoint::new(Line(row - offset), Column(col)), side)
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        let key = ks.key.as_str();
        // Clipboard and scrollback shortcuts stay with the app.
        if m.control && m.shift && key == "v" || m.shift && key == "insert" {
            self.paste(cx);
            cx.stop_propagation();
            return;
        }
        if m.control && m.shift && key == "c" {
            self.copy(cx);
            cx.stop_propagation();
            return;
        }
        if m.shift && (key == "pageup" || key == "pagedown") {
            self.term.lock().scroll_display(if key == "pageup" {
                Scroll::PageUp
            } else {
                Scroll::PageDown
            });
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let app_cursor = self.term.lock().mode().contains(TermMode::APP_CURSOR);
        if let Some(bytes) = key_bytes(ks, app_cursor) {
            self.write(bytes);
            cx.stop_propagation();
        }
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(ev.delta.pixel_delta(px(LINE_H)).y) / LINE_H;
        let n = dy.round() as i32;
        if n == 0 {
            return;
        }
        let mode = *self.term.lock().mode();
        if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let seq: &[u8] = match (n > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            self.notifier.notify(seq.repeat(n.unsigned_abs() as usize));
        } else {
            self.term.lock().scroll_display(Scroll::Delta(n));
        }
        cx.notify();
    }

    fn rows(&self, focused: bool) -> Vec<(String, Vec<(std::ops::Range<usize>, HighlightStyle)>)> {
        let term = self.term.lock();
        let content = term.renderable_content();
        let colors = content.colors;
        let offset = content.display_offset as i32;
        let show_cursor = content.mode.contains(TermMode::SHOW_CURSOR);
        let cursor = content.cursor.point;
        let selection = content.selection;
        let n = term.screen_lines();
        let mut rows: Vec<(String, Vec<(std::ops::Range<usize>, HighlightStyle)>)> =
            (0..n).map(|_| (String::new(), Vec::new())).collect();
        let fg_default = resolve(colors, AnsiColor::Named(NamedColor::Foreground));
        let bg_default = resolve(colors, AnsiColor::Named(NamedColor::Background));
        for cell in content.display_iter {
            let row = (cell.point.line.0 + offset) as usize;
            let Some((text, hl)) = rows.get_mut(row) else {
                continue;
            };
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER)
                || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let start = text.len();
            text.push(if cell.c == '\0' || cell.c == '\t' {
                ' '
            } else {
                cell.c
            });
            if let Some(zw) = cell.zerowidth() {
                text.extend(zw.iter());
            }
            let end = text.len();

            let mut fg = resolve(colors, cell.fg);
            let mut bg = resolve(colors, cell.bg);
            if flags.contains(Flags::BOLD) {
                if let AnsiColor::Named(c) = cell.fg {
                    if (c as usize) < 8 {
                        fg = resolve(colors, AnsiColor::Named(c.to_bright()));
                    }
                }
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if flags.contains(Flags::DIM) {
                fg.a *= 0.66;
            }
            if flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            let selected = selection.is_some_and(|s| s.contains(cell.point));
            let at_cursor = show_cursor && cell.point == cursor;
            let mut style = HighlightStyle::default();
            if at_cursor && focused {
                style.color = Some(bg_default);
                style.background_color = Some(theme::text());
            } else {
                if fg != fg_default {
                    style.color = Some(fg);
                }
                if selected {
                    style.background_color = Some(theme::selection());
                } else if at_cursor {
                    style.background_color = Some(theme::border_strong());
                } else if bg != bg_default {
                    style.background_color = Some(bg);
                }
            }
            if flags.intersects(Flags::BOLD) {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if flags.contains(Flags::ITALIC) {
                style.font_style = Some(gpui::FontStyle::Italic);
            }
            if flags.intersects(Flags::ALL_UNDERLINES) {
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: flags.contains(Flags::UNDERCURL),
                });
            }
            if flags.contains(Flags::STRIKEOUT) {
                style.strikethrough = Some(gpui::StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                });
            }
            if style == HighlightStyle::default() {
                continue;
            }
            match hl.last_mut() {
                Some((r, s)) if r.end == start && *s == style => r.end = end,
                _ => hl.push((start..end, style)),
            }
        }
        // Trim trailing blanks that carry no styling: less text to shape.
        for (text, hl) in rows.iter_mut() {
            let keep = hl.last().map_or(0, |(r, _)| r.end);
            let trimmed = text.trim_end_matches(' ').len().max(keep);
            text.truncate(trimmed);
        }
        rows
    }
}

fn key_bytes(ks: &gpui::Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let m = ks.modifiers;
    let key = ks.key.as_str();
    let modcode = 1 + (m.shift as u8) + 2 * (m.alt as u8) + 4 * (m.control as u8);
    let csi = |final_: char, app: bool| -> Vec<u8> {
        if modcode > 1 {
            format!("\x1b[1;{modcode}{final_}").into_bytes()
        } else if app {
            format!("\x1bO{final_}").into_bytes()
        } else {
            format!("\x1b[{final_}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if modcode > 1 {
            format!("\x1b[{n};{modcode}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    let seq = match key {
        "enter" => {
            if m.alt {
                b"\x1b\r".to_vec()
            } else {
                b"\r".to_vec()
            }
        }
        "backspace" => match (m.control, m.alt) {
            (true, _) => vec![0x08],
            (_, true) => b"\x1b\x7f".to_vec(),
            _ => vec![0x7f],
        },
        "tab" => {
            if m.shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        "escape" => vec![0x1b],
        "up" => csi('A', app_cursor),
        "down" => csi('B', app_cursor),
        "right" => csi('C', app_cursor),
        "left" => csi('D', app_cursor),
        "home" => csi('H', app_cursor),
        "end" => csi('F', app_cursor),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => csi('P', true),
        "f2" => csi('Q', true),
        "f3" => csi('R', true),
        "f4" => csi('S', true),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "space" if m.control => vec![0],
        _ if m.control && !m.platform => {
            let mut chars = key.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return None;
            };
            let b = match c.to_ascii_lowercase() {
                c @ 'a'..='z' => c as u8 - b'a' + 1,
                '@' | '2' => 0,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '7' => 0x1f,
                '/' => 0x1f,
                '8' | '?' => 0x7f,
                _ => return None,
            };
            if m.alt {
                vec![0x1b, b]
            } else {
                vec![b]
            }
        }
        _ => {
            if m.platform {
                return None;
            }
            let text = ks
                .key_char
                .clone()
                .or_else(|| (key == "space").then(|| " ".to_string()))?;
            if m.alt && ks.key_char.as_deref().map_or(true, |c| c.len() == 1) {
                let mut v = vec![0x1b];
                v.extend(if key.len() == 1 {
                    key.as_bytes().to_vec()
                } else {
                    text.into_bytes()
                });
                v
            } else {
                text.into_bytes()
            }
        }
    };
    Some(seq)
}

/// xterm default palette (JetBrains-ish for the 16 base colours).
fn palette(i: usize) -> Rgb {
    const BASE: [u32; 16] = [
        0x1e1f22, 0xe06c75, 0x5fb865, 0xd6b656, 0x548af7, 0xb07fd9, 0x2aacb8, 0xbcbec4, 0x6f737a,
        0xf28b94, 0x7fd486, 0xf2d272, 0x7ba7ff, 0xc9a2ec, 0x4ccad6, 0xffffff,
    ];
    let hex = |v: u32| Rgb {
        r: (v >> 16) as u8,
        g: (v >> 8) as u8,
        b: v as u8,
    };
    match i {
        0..=15 => hex(BASE[i]),
        16..=231 => {
            let i = i - 16;
            let step = |v: usize| if v == 0 { 0 } else { (v * 40 + 55) as u8 };
            Rgb {
                r: step(i / 36),
                g: step(i / 6 % 6),
                b: step(i % 6),
            }
        }
        232..=255 => {
            let v = (8 + (i - 232) * 10) as u8;
            Rgb { r: v, g: v, b: v }
        }
        256 => hex(0xdfe1e5), // foreground
        257 => hex(0x1e1f22), // background
        258 => hex(0xdfe1e5), // cursor
        259..=266 => {
            let c = palette(i - 259);
            Rgb {
                r: (c.r as u16 * 2 / 3) as u8,
                g: (c.g as u16 * 2 / 3) as u8,
                b: (c.b as u16 * 2 / 3) as u8,
            }
        }
        267 => hex(0xffffff), // bright foreground
        _ => hex(0x9da0a8),   // dim foreground
    }
}

fn resolve(colors: &Colors, c: AnsiColor) -> Hsla {
    let rgb_v = match c {
        AnsiColor::Spec(v) => v,
        AnsiColor::Named(n) => colors[n as usize].unwrap_or_else(|| palette(n as usize)),
        AnsiColor::Indexed(i) => colors[i as usize].unwrap_or_else(|| palette(i as usize)),
    };
    rgb(((rgb_v.r as u32) << 16) | ((rgb_v.g as u32) << 8) | rgb_v.b as u32).into()
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let font_id = window.text_system().resolve_font(&font(theme::MONO_FONT));
        let cell_w = window
            .text_system()
            .advance(font_id, px(FONT_SIZE), 'm')
            .map(|s| f32::from(s.width))
            .unwrap_or(8.);
        let rows = self.rows(focused);
        let me = cx.entity().downgrade();
        let fit = canvas(
            move |bounds, _, cx| {
                let _ = me.update(cx, |t, cx| t.fit(bounds, cell_w, cx));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme::bg())
            .px(px(PAD))
            .py(px(2.))
            .font_family(theme::MONO_FONT)
            .text_size(px(FONT_SIZE))
            .line_height(px(LINE_H))
            .text_color(theme::text())
            .cursor_text()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            .on_scroll_wheel(
                cx.listener(|this, ev: &ScrollWheelEvent, _, cx| this.on_scroll(ev, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    let (p, side) = this.grid_point(ev.position);
                    let ty = match ev.click_count {
                        2 => SelectionType::Semantic,
                        3 => SelectionType::Lines,
                        _ => SelectionType::Simple,
                    };
                    this.term.lock().selection = Some(Selection::new(ty, p, side));
                    this.selecting = true;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.selecting && ev.pressed_button == Some(MouseButton::Left) {
                    let (p, side) = this.grid_point(ev.position);
                    if let Some(s) = this.term.lock().selection.as_mut() {
                        s.update(p, side);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.selecting = false;
                    let mut t = this.term.lock();
                    if t.selection.as_ref().is_some_and(|s| s.is_empty()) {
                        t.selection = None;
                    }
                    drop(t);
                    cx.notify();
                }),
            )
            // Right click: copy the selection if there is one, else paste.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus);
                    if this.copy(cx) {
                        this.term.lock().selection = None;
                    } else {
                        this.paste(cx);
                    }
                    cx.notify();
                }),
            )
            .child(fit)
            .children(rows.into_iter().map(|(text, hl)| {
                div()
                    .h(px(LINE_H))
                    .whitespace_nowrap()
                    .child(StyledText::new(text).with_highlights(hl))
            }))
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        let _ = self
            .notifier
            .0
            .send(alacritty_terminal::event_loop::Msg::Shutdown);
    }
}

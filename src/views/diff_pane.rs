//! Self-contained diff viewer/editor used by the Commit screen and by detached diff
//! windows: syntax highlighting, search (Ctrl+F), side-by-side / unified, and — for
//! working-tree files — rollback of single lines or whole blocks and in-place editing.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, anchored, deferred, div, prelude::*, px, uniform_list, AnyElement, App, ClickEvent,
    Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent,
    Pixels, Point, ScrollStrategy, SharedString, StyledText, Subscription, UniformListScrollHandle,
    Window,
};

use crate::diff::{self, FileDiff, LineKind};
use crate::git::{ChangedFile, FileStatus, Repo};
use crate::highlight::{self, Highlighter, Spans};
use crate::syntax_check::{self, Issue};
use crate::text_file::TextFile;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::ui::{self, Btn};

const ROW_H: f32 = 22.;

actions!(diff_pane, [Find, FindNext, FindPrev, CloseFind]);

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("DiffPane");
    cx.bind_keys([
        KeyBinding::new("ctrl-f", Find, ctx),
        KeyBinding::new("cmd-f", Find, ctx),
        KeyBinding::new("f3", FindNext, ctx),
        KeyBinding::new("shift-f3", FindPrev, ctx),
        KeyBinding::new("escape", CloseFind, ctx),
    ]);
}

#[derive(Clone)]
pub enum DiffSource {
    /// Working tree against HEAD.
    Working(ChangedFile),
    /// A file in a commit against its first parent.
    Commit { rev: String, path: String },
    /// Between two revisions (or a revision and the working tree when `to` is None).
    Revs {
        from: String,
        to: Option<String>,
        path: String,
    },
}

impl DiffSource {
    pub fn path(&self) -> &str {
        match self {
            DiffSource::Working(f) => &f.path,
            DiffSource::Commit { path, .. } | DiffSource::Revs { path, .. } => path,
        }
    }

    fn same(&self, other: &DiffSource) -> bool {
        match (self, other) {
            (DiffSource::Working(a), DiffSource::Working(b)) => {
                a.path == b.path && a.status == b.status
            }
            (DiffSource::Commit { rev: a, path: p }, DiffSource::Commit { rev: b, path: q }) => {
                a == b && p == q
            }
            (
                DiffSource::Revs {
                    from: a,
                    to: t,
                    path: p,
                },
                DiffSource::Revs {
                    from: b,
                    to: u,
                    path: q,
                },
            ) => a == b && t == u && p == q,
            _ => false,
        }
    }

    fn titles(&self) -> (String, String) {
        match self {
            DiffSource::Working(f) if f.status == FileStatus::Untracked => {
                ("(not in HEAD)".into(), "Working tree".into())
            }
            DiffSource::Working(f) if f.status == FileStatus::Moved => (
                format!("HEAD · {}", f.old_path.as_deref().unwrap_or("")),
                "Working tree".into(),
            ),
            DiffSource::Working(_) => ("HEAD · committed".into(), "Working tree".into()),
            DiffSource::Commit { rev, .. } => ("Parent".into(), short(rev)),
            DiffSource::Revs { from, to, .. } => (
                short(from),
                to.as_deref()
                    .map(short)
                    .unwrap_or_else(|| "Working tree".into()),
            ),
        }
    }

    /// The right side is the file on disk.
    fn on_disk(&self) -> bool {
        match self {
            DiffSource::Working(f) => f.status != FileStatus::Deleted,
            DiffSource::Revs { to: None, .. } => true,
            _ => false,
        }
    }

    /// Whether the right side is checked for syntax errors, and the committed
    /// version to compare with (its issues are not reported again).
    fn syntax_base(&self) -> Option<Option<String>> {
        if !self.on_disk() {
            return None;
        }
        Some(match self {
            DiffSource::Working(f) => match f.status {
                FileStatus::Untracked | FileStatus::Added => None,
                _ => Some(format!("HEAD:{}", f.old_path.as_deref().unwrap_or(&f.path))),
            },
            DiffSource::Revs { from, path, .. } => Some(format!("{from}:{path}")),
            DiffSource::Commit { .. } => None,
        })
    }

    /// The left side is HEAD, so restoring it is a rollback.
    fn can_rollback(&self) -> bool {
        matches!(self, DiffSource::Working(f) if !matches!(f.status, FileStatus::Untracked | FileStatus::Deleted | FileStatus::Moved))
    }
}

fn short(rev: &str) -> String {
    if rev.len() == 40 && rev.chars().all(|c| c.is_ascii_hexdigit()) {
        rev[..8].to_string()
    } else {
        rev.to_string()
    }
}

pub enum DiffPaneEvent {
    /// The file on disk was changed (edit or rollback).
    FileChanged,
    /// Open the current diff in its own window.
    PopOut(DiffSource),
}

/// A line's display text and syntax spans.
type Line = (SharedString, Spans);

pub struct Prepared {
    pub diff: FileDiff,
    /// Indexed by line number (1-based; index 0 unused).
    old: Vec<Line>,
    new: Vec<Line>,
    gutter: f32,
    /// Syntax issues of the file on disk (right side), by 1-based line.
    pub issues: Vec<Issue>,
    issue_at: HashMap<usize, String>,
}

fn prepare(diff: FileDiff, path: &str) -> Prepared {
    let mut old: Vec<Option<String>> = vec![None];
    let mut new: Vec<Option<String>> = vec![None];
    for r in &diff.split {
        if r.left.kind == LineKind::Hunk {
            continue;
        }
        if let Some(n) = r.left.no {
            if old.len() <= n {
                old.resize(n + 1, None);
            }
            old[n] = Some(ui::display_line(&r.left.text));
        }
        if let Some(n) = r.right.no {
            if new.len() <= n {
                new.resize(n + 1, None);
            }
            new[n] = Some(ui::display_line(&r.right.text));
        }
    }
    let lang = highlight::detect(path);
    let run = |lines: Vec<Option<String>>| -> Vec<Line> {
        let mut h = lang.map(Highlighter::new);
        lines
            .into_iter()
            .map(|l| {
                let text = l.unwrap_or_default();
                let spans = match (&mut h, text.len() < 4000) {
                    (Some(h), true) => h.line(&text),
                    _ => Vec::new(),
                };
                (SharedString::from(text), spans)
            })
            .collect()
    };
    let max_no = old.len().max(new.len()).saturating_sub(1).max(1);
    let digits = max_no.to_string().len().max(2) as f32;
    Prepared {
        old: run(old),
        new: run(new),
        gutter: 22. + digits * 8.,
        diff,
        issues: Vec::new(),
        issue_at: HashMap::new(),
    }
}

impl Prepared {
    fn set_issues(&mut self, issues: Vec<Issue>) {
        self.issue_at = issues.iter().map(|i| (i.line, i.message.clone())).collect();
        self.issues = issues;
    }
}

#[derive(Clone)]
struct Match {
    row: usize,
    /// 0 = left / unified, 1 = right
    side: u8,
    range: Range<usize>,
}

#[derive(Clone)]
enum PaneAct {
    RevertBlock(usize),
    RevertRow(usize, usize),
    Edit(usize),
    InsertBelow(usize),
    DeleteLine(usize),
    Copy(String),
}

struct EditState {
    line: usize,
    input: Entity<TextInput>,
    _sub: Subscription,
}

pub struct DiffPane {
    focus: FocusHandle,
    repo: Option<Repo>,
    source: Option<DiffSource>,
    data: Option<Rc<Prepared>>,
    loading: bool,
    error: Option<String>,
    generation: u64,
    pub unified: bool,
    pub ignore_ws: bool,
    /// Embedded in the main window (shows the pop-out button).
    embedded: bool,
    scroll: UniformListScrollHandle,
    search: Entity<TextInput>,
    search_open: bool,
    query: String,
    matches: Vec<Match>,
    current: usize,
    edit: Option<EditState>,
    /// Line to open in the editor once the next reload finishes (after "insert line").
    pending_edit: Option<usize>,
    menu: Option<(Point<Pixels>, Vec<(String, PaneAct, bool)>)>,
    /// Syntax issue shown in the header (cycled by clicking it).
    issue_cur: usize,
    /// Line to scroll to once the next load finishes.
    pending_line: Option<usize>,
    issue_seen: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DiffPaneEvent> for DiffPane {}

impl Focusable for DiffPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffPane {
    pub fn new(embedded: bool, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(cx, "Find in file", false).small());
        let subs = vec![cx.subscribe(
            &search,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Changed => {
                    this.query = this.search.read(cx).text();
                    this.recompute_matches();
                    this.current = 0;
                    this.reveal_current();
                    cx.notify();
                }
                InputEvent::Submit => this.step(1, cx),
                InputEvent::Cancel => {
                    this.search_open = false;
                    this.matches.clear();
                    cx.notify();
                }
            },
        )];
        DiffPane {
            focus: cx.focus_handle(),
            repo: None,
            source: None,
            data: None,
            loading: false,
            error: None,
            generation: 0,
            unified: false,
            ignore_ws: false,
            embedded,
            scroll: UniformListScrollHandle::new(),
            search,
            search_open: false,
            query: String::new(),
            matches: Vec::new(),
            current: 0,
            edit: None,
            pending_edit: None,
            menu: None,
            issue_cur: 0,
            pending_line: None,
            issue_seen: false,
            _subs: subs,
        }
    }

    pub fn set_repo(&mut self, repo: Option<Repo>) {
        self.repo = repo;
        self.source = None;
        self.data = None;
    }

    pub fn crlf(&self) -> bool {
        self.data.as_ref().is_some_and(|d| d.diff.crlf)
    }

    /// Show `source`; reloads (keeping the scroll position) when it is the same file.
    pub fn set_source(&mut self, source: Option<DiffSource>, cx: &mut Context<Self>) {
        let same = match (&self.source, &source) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.edit = None;
            self.pending_edit = None;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.data = None;
        }
        self.source = source;
        self.reload(cx);
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let (Some(repo), Some(source)) = (self.repo.clone(), self.source.clone()) else {
            self.data = None;
            cx.notify();
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        let ignore_ws = self.ignore_ws;
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let text = match &source {
                        DiffSource::Working(f) => repo.working_diff(f, ignore_ws),
                        DiffSource::Commit { rev, path } => {
                            repo.commit_file_diff(rev, path, ignore_ws)
                        }
                        DiffSource::Revs { from, to, path } => {
                            repo.diff_revs(from, to.as_deref(), path, ignore_ws)
                        }
                    };
                    text.map(|t| {
                        let mut p = prepare(diff::parse(&t), source.path());
                        if let Some(base) = source.syntax_base() {
                            if let Some((issues, _)) =
                                syntax_check::check_file(&repo, source.path(), base)
                            {
                                p.set_issues(issues);
                            }
                        }
                        p
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(p) => {
                        this.data = Some(Rc::new(p));
                        this.error = None;
                    }
                    Err(e) => {
                        this.data = None;
                        this.error = Some(e.to_string());
                    }
                }
                this.recompute_matches();
                if this.current >= this.matches.len() {
                    this.current = 0;
                }
                if let Some(line) = this.pending_edit.take() {
                    this.start_edit(line, cx);
                }
                if this
                    .data
                    .as_ref()
                    .is_none_or(|d| this.issue_cur >= d.issues.len())
                {
                    this.issue_cur = 0;
                    this.issue_seen = false;
                }
                if let Some(line) = this.pending_line.take() {
                    if let Some(i) = this
                        .data
                        .as_ref()
                        .and_then(|d| d.issues.iter().position(|x| x.line == line))
                    {
                        this.issue_cur = i;
                        this.issue_seen = true;
                    }
                    this.reveal_line(line);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------ search

    fn recompute_matches(&mut self) {
        self.matches.clear();
        let q = self.query.trim().to_string();
        let Some(data) = &self.data else { return };
        if q.is_empty() {
            return;
        }
        let ql = q.to_lowercase();
        let find_all = |text: &str, out: &mut Vec<Range<usize>>| {
            // Case-insensitive when lowercasing keeps byte offsets (ASCII and most text).
            let lower = text.to_lowercase();
            let (hay, needle) = if lower.len() == text.len() {
                (lower.as_str(), ql.as_str())
            } else {
                (text, q.as_str())
            };
            let mut start = 0;
            while let Some(p) = hay[start..].find(needle) {
                out.push(start + p..start + p + needle.len());
                start += p + needle.len().max(1);
            }
        };
        let mut ranges = Vec::new();
        if self.unified {
            for (row, r) in data.diff.unified.iter().enumerate() {
                let text = row_text_unified(data, r);
                ranges.clear();
                find_all(&text, &mut ranges);
                self.matches.extend(ranges.drain(..).map(|range| Match {
                    row,
                    side: 0,
                    range,
                }));
            }
        } else {
            for (row, r) in data.diff.split.iter().enumerate() {
                if r.left.kind == LineKind::Hunk {
                    continue;
                }
                for (side, s) in [(0u8, &r.left), (1u8, &r.right)] {
                    if let Some(n) = s.no {
                        let lines = if side == 0 { &data.old } else { &data.new };
                        if let Some((text, _)) = lines.get(n) {
                            ranges.clear();
                            find_all(text, &mut ranges);
                            self.matches.extend(ranges.drain(..).map(|range| Match {
                                row,
                                side,
                                range,
                            }));
                        }
                    }
                }
            }
        }
    }

    fn reveal_current(&self) {
        if let Some(m) = self.matches.get(self.current) {
            self.scroll.scroll_to_item(m.row, ScrollStrategy::Center);
        }
    }

    /// Row showing a line of the right side (the file on disk).
    fn row_of_line(&self, line: usize) -> Option<usize> {
        let data = self.data.as_ref()?;
        if self.unified {
            data.diff
                .unified
                .iter()
                .position(|r| r.new_no == Some(line) && r.kind != LineKind::Removed)
        } else {
            data.diff
                .split
                .iter()
                .position(|r| r.right.no == Some(line))
        }
    }

    fn reveal_line(&self, line: usize) {
        if let Some(row) = self.row_of_line(line) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    /// Scrolls to a line of the right side now, or once the diff has loaded.
    pub fn show_line(&mut self, line: usize, cx: &mut Context<Self>) {
        if self.loading || self.data.is_none() {
            self.pending_line = Some(line);
        } else {
            if let Some(i) = self
                .data
                .as_ref()
                .and_then(|d| d.issues.iter().position(|x| x.line == line))
            {
                self.issue_cur = i;
                self.issue_seen = true;
            }
            self.reveal_line(line);
        }
        cx.notify();
    }

    fn step_issue(&mut self, cx: &mut Context<Self>) {
        let Some(n) = self
            .data
            .as_ref()
            .map(|d| d.issues.len())
            .filter(|n| *n > 0)
        else {
            return;
        };
        // The first click goes to the issue shown, later ones to the next.
        if self.issue_seen {
            self.issue_cur = (self.issue_cur + 1) % n;
        }
        self.issue_seen = true;
        let line = self.data.as_ref().unwrap().issues[self.issue_cur % n].line;
        self.reveal_line(line);
        cx.notify();
    }

    fn step(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len() as i32;
        self.current = ((self.current as i32 + delta).rem_euclid(n)) as usize;
        self.reveal_current();
        cx.notify();
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        self.search.update(cx, |i, cx| i.select_all_text(cx));
        window.focus(&self.search.focus_handle(cx));
        cx.notify();
    }

    // ------------------------------------------------------------ editing

    fn file_path(&self) -> Option<std::path::PathBuf> {
        let repo = self.repo.as_ref()?;
        let src = self.source.as_ref()?;
        src.on_disk().then(|| repo.root.join(src.path()))
    }

    fn modify(&mut self, f: impl FnOnce(&mut TextFile), cx: &mut Context<Self>) {
        let Some(path) = self.file_path() else { return };
        let result = TextFile::load(&path).and_then(|mut file| {
            f(&mut file);
            file.save(&path)
        });
        match result {
            Ok(()) => {
                cx.emit(DiffPaneEvent::FileChanged);
                self.reload(cx);
            }
            Err(e) => {
                self.error = Some(e.to_string());
                cx.notify();
            }
        }
    }

    fn start_edit(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some(path) = self.file_path() else { return };
        let Ok(file) = TextFile::load(&path) else {
            return;
        };
        let text = file
            .line(line.saturating_sub(1))
            .unwrap_or_default()
            .to_string();
        let input = cx.new(|cx| {
            let mut i = TextInput::new(cx, "", false).mono().inline();
            i.set_text(text, cx);
            i
        });
        let sub = cx.subscribe(
            &input,
            move |this: &mut Self, input, ev: &InputEvent, cx| match ev {
                InputEvent::Submit => {
                    let text = input.read(cx).text();
                    this.edit = None;
                    this.modify(|f| f.set_line(line - 1, &text), cx);
                }
                InputEvent::Cancel => {
                    this.edit = None;
                    cx.notify();
                }
                InputEvent::Changed => {}
            },
        );
        self.edit = Some(EditState {
            line,
            input,
            _sub: sub,
        });
        // Focus is applied on the next render, when the editor exists in the tree.
        cx.notify();
    }

    fn run(&mut self, act: PaneAct, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(data) = self.data.clone() else {
            return;
        };
        match act {
            PaneAct::RevertBlock(b) => {
                if let Some(block) = data.diff.blocks.get(b).cloned() {
                    self.modify(|f| f.revert_block(&block), cx);
                }
            }
            PaneAct::RevertRow(b, k) => {
                if let Some(block) = data.diff.blocks.get(b).cloned() {
                    self.modify(|f| f.revert_row(&block, k), cx);
                }
            }
            PaneAct::Edit(line) => self.start_edit(line, cx),
            PaneAct::InsertBelow(line) => {
                self.pending_edit = Some(line + 1);
                self.modify(|f| f.splice(line, 0, &[String::new()]), cx);
            }
            PaneAct::DeleteLine(line) => self.modify(|f| f.splice(line - 1, 1, &[]), cx),
            PaneAct::Copy(text) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)),
        }
        cx.notify();
    }

    fn rollback_enabled(&self) -> bool {
        // With "ignore whitespace" the blocks do not describe the whole difference.
        !self.ignore_ws && self.source.as_ref().is_some_and(|s| s.can_rollback())
    }

    fn open_menu(
        &mut self,
        pos: Point<Pixels>,
        new_no: Option<usize>,
        change: Option<(usize, usize)>,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let mut items: Vec<(String, PaneAct, bool)> = Vec::new();
        if let (Some((b, k)), true) = (change, self.rollback_enabled()) {
            items.push(("Rollback line".into(), PaneAct::RevertRow(b, k), false));
            items.push(("Rollback block".into(), PaneAct::RevertBlock(b), false));
        }
        let editable = self.source.as_ref().is_some_and(|s| s.on_disk());
        if let (Some(n), true) = (new_no, editable) {
            items.push(("Edit line".into(), PaneAct::Edit(n), false));
            items.push(("Insert line below".into(), PaneAct::InsertBelow(n), false));
            items.push(("Delete line".into(), PaneAct::DeleteLine(n), true));
        }
        items.push(("Copy line".into(), PaneAct::Copy(text), false));
        self.menu = Some((pos, items));
        cx.notify();
    }

    // ------------------------------------------------------------ rendering

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self
            .source
            .as_ref()
            .map(|s| s.path().to_string())
            .unwrap_or_default();
        let (added, removed) = self
            .data
            .as_ref()
            .map(|d| (d.diff.added, d.diff.removed))
            .unwrap_or((0, 0));
        let seg = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px(px(10.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .text_color(if active {
                    theme::white()
                } else {
                    theme::text()
                })
                .when(active, |d| d.bg(theme::active_tab()))
                .child(label)
        };
        let unified = self.unified;
        let ignore_ws = self.ignore_ws;
        let issue_chip = self.data.as_ref().filter(|d| !d.issues.is_empty()).map(|d| {
            let n = d.issues.len();
            let cur = &d.issues[self.issue_cur % n];
            let label = if n == 1 {
                format!("Line {}: {}", cur.line, cur.message)
            } else {
                format!("{n} syntax errors · line {}: {}", cur.line, cur.message)
            };
            div()
                .id("dp-issues")
                .flex()
                .flex_shrink()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .px(px(8.))
                .rounded(px(5.))
                .bg(theme::red().opacity(0.14))
                .border_1()
                .border_color(theme::red().opacity(0.5))
                .text_color(theme::red())
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::red().opacity(0.22)))
                .tooltip(ui::tooltip("Possible syntax error in the file on disk. Click to go to it (again for the next one)."))
                .child(ui::icon("icons/warning.svg", 12., theme::red()))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
                .on_click(cx.listener(|this, _, _, cx| this.step_issue(cx)))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            .px(px(12.))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .items_center()
                    .font_family(theme::MONO_FONT)
                    .text_size(px(12.5))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(path.clone()),
                    )
                    .when(!path.is_empty(), |h| {
                        h.child(
                            div()
                                .flex_none()
                                .text_color(theme::green())
                                .child(format!("+{added}")),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(theme::red())
                                .child(format!("−{removed}")),
                        )
                    }),
            )
            .children(issue_chip)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .p(px(1.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme::border_strong())
                    .child(
                        seg("dp-split", "Side-by-side", !unified).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.unified = false;
                                this.recompute_matches();
                                cx.notify();
                            },
                        )),
                    )
                    .child(seg("dp-unified", "Unified", unified).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.unified = true;
                            this.recompute_matches();
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .id("dp-ws")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if ignore_ws {
                        theme::accent()
                    } else {
                        theme::border_strong()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .when(ignore_ws, |d| {
                        d.child(ui::icon("icons/check.svg", 11., theme::text()))
                    })
                    .child("Ignore whitespace")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ignore_ws = !this.ignore_ws;
                        this.reload(cx);
                    })),
            )
            .child(
                ui::icon_button("dp-find", "icons/search.svg")
                    .tooltip(ui::tooltip("Find in file (Ctrl+F)"))
                    .on_click(cx.listener(|this, _, w, cx| this.open_search(w, cx))),
            )
            .when(self.embedded, |d| {
                d.child(
                    ui::icon_button("dp-popout", "icons/popout.svg")
                        .tooltip(ui::tooltip("Open in a separate window"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this.source.clone() {
                                cx.emit(DiffPaneEvent::PopOut(s));
                            }
                        })),
                )
            })
    }

    fn render_search_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.matches.len();
        let label = if self.query.trim().is_empty() {
            String::new()
        } else if n == 0 {
            "No matches".into()
        } else {
            format!("{} / {}", self.current + 1, n)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(38.))
            .px(px(12.))
            .bg(theme::panel_alt())
            .border_b_1()
            .border_color(theme::border())
            .child(ui::icon("icons/search.svg", 13., theme::text_muted()))
            .child(div().w(px(320.)).child(self.search.clone()))
            .child(
                div()
                    .min_w(px(80.))
                    .text_size(px(12.))
                    .text_color(if n == 0 {
                        theme::red_light()
                    } else {
                        theme::text_muted()
                    })
                    .child(label),
            )
            .child(
                ui::icon_button("dp-prev", "icons/arrow-up.svg")
                    .tooltip(ui::tooltip("Previous (Shift+F3)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))),
            )
            .child(
                ui::icon_button("dp-next", "icons/arrow-down.svg")
                    .tooltip(ui::tooltip("Next (Enter, F3)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(1, cx))),
            )
            .child(div().flex_1())
            .child(
                ui::icon_button("dp-close-find", "icons/close.svg").on_click(cx.listener(
                    |this, _, w, cx| {
                        this.search_open = false;
                        this.matches.clear();
                        window_focus(this, w);
                        cx.notify();
                    },
                )),
            )
    }

    fn marks_for(&self, row: usize, side: u8) -> Vec<(Range<usize>, bool)> {
        if self.matches.is_empty() {
            return Vec::new();
        }
        let start = self.matches.partition_point(|m| m.row < row);
        self.matches[start..]
            .iter()
            .enumerate()
            .take_while(|(_, m)| m.row == row)
            .filter(|(_, m)| m.side == side)
            .map(|(i, m)| (m.range.clone(), start + i == self.current))
            .collect()
    }

    fn render_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(data) = self.data.clone() else {
            let msg = if let Some(e) = &self.error {
                e.clone()
            } else if self.source.is_none() {
                "Select a file to see its changes".into()
            } else {
                "Loading…".into()
            };
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(msg)
                .into_any_element();
        };
        if data.diff.binary {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child("Binary file — no text diff to show")
                .into_any_element();
        }
        if data.diff.split.is_empty() {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child("No changes")
                .into_any_element();
        }
        let (lt, rt) = self.source.as_ref().map(|s| s.titles()).unwrap_or_default();
        let gutter = data.gutter;
        let header = div()
            .flex()
            .flex_none()
            .h(px(28.))
            .items_center()
            .border_b_1()
            .border_color(theme::border())
            .text_size(px(11.5))
            .text_color(theme::text_muted());
        let header = if self.unified {
            header.child(
                div()
                    .flex_1()
                    .pl(px(gutter * 2.))
                    .child(format!("{lt} → {rt}")),
            )
        } else {
            header
                .child(div().flex_1().pl(px(gutter)).child(lt))
                .child(div().w(px(20.)))
                .child(div().flex_1().pl(px(gutter)).child(rt))
        };
        let n = if self.unified {
            data.diff.unified.len()
        } else {
            data.diff.split.len()
        };
        let list = uniform_list(
            "diff-pane-rows",
            n,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                let data = data.clone();
                range
                    .map(|i| {
                        if this.unified {
                            this.unified_row(&data, i, gutter, window, cx)
                        } else {
                            this.split_row(&data, i, gutter, window, cx)
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.scroll.clone())
        .flex_1()
        .font_family(theme::MONO_FONT)
        .text_size(px(12.5));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(list)
            .into_any_element()
    }

    fn text_cell(
        &self,
        text: SharedString,
        spans: &Spans,
        marks: Vec<(Range<usize>, bool)>,
    ) -> StyledText {
        let hl = highlight::merge(text.len(), spans, &marks);
        StyledText::new(text).with_highlights(hl)
    }

    fn editor_or_text(
        &mut self,
        new_no: Option<usize>,
        text: StyledText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let (Some(n), Some(edit)) = (new_no, &self.edit) {
            if edit.line == n {
                let input = edit.input.clone();
                let fh = input.focus_handle(cx);
                if !fh.contains_focused(window, cx) && !fh.is_focused(window) {
                    window.focus(&fh);
                }
                return div()
                    .flex_1()
                    .min_w_0()
                    .pr(px(6.))
                    .child(input)
                    .into_any_element();
            }
        }
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(text)
            .into_any_element()
    }

    fn row_events(
        &self,
        el: gpui::Stateful<gpui::Div>,
        new_no: Option<usize>,
        change: Option<(usize, usize)>,
        raw: String,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let editable = self.source.as_ref().is_some_and(|s| s.on_disk());
        el.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.open_menu(ev.position, new_no, change, raw.clone(), cx);
            }),
        )
        .when(editable && new_no.is_some(), |d| {
            d.on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    if let Some(n) = new_no {
                        this.start_edit(n, cx);
                    }
                }
            }))
        })
    }

    fn revert_button(
        &self,
        row: usize,
        change: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match change {
            Some((b, 0)) if self.rollback_enabled() => div()
                .id(("revert", row))
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_color(theme::text_muted())
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                .child(ui::icon("icons/undo.svg", 12., theme::text_muted()))
                .tooltip(ui::tooltip("Rollback this block"))
                .on_click(cx.listener(move |this, _, _, cx| this.run(PaneAct::RevertBlock(b), cx)))
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }

    fn split_row(
        &mut self,
        data: &Prepared,
        i: usize,
        gutter: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let r = &data.diff.split[i];
        if r.left.kind == LineKind::Hunk {
            return div()
                .id(("drow", i))
                .w_full()
                .h(px(ROW_H))
                .flex()
                .items_center()
                .pl(px(gutter))
                .bg(theme::panel_alt())
                .text_color(theme::text_faint())
                .child(r.left.text.clone())
                .into_any_element();
        }
        let side = |this: &mut Self,
                    s: &diff::Side,
                    lines: &[Line],
                    sidx: u8,
                    window: &mut Window,
                    cx: &mut Context<Self>|
         -> AnyElement {
            let bg = line_bg(s.kind);
            let issue = if sidx == 1 {
                s.no.and_then(|n| data.issue_at.get(&n).cloned())
            } else {
                None
            };
            let (text, spans) = s.no.and_then(|n| lines.get(n)).cloned().unwrap_or_default();
            let styled = this.text_cell(text, &spans, this.marks_for(i, sidx));
            let content = if sidx == 1 {
                with_issue(this.editor_or_text(s.no, styled, window, cx), issue.clone())
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(styled)
                    .into_any_element()
            };
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h(px(ROW_H))
                .items_center()
                .when_some(bg, |d, c| d.bg(c))
                .child(
                    div()
                        .w(px(gutter))
                        .h_full()
                        .flex_none()
                        .pr(px(14.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .text_color(theme::text_faint())
                        .when(issue.is_some(), |d| {
                            d.bg(theme::red().opacity(0.25)).text_color(theme::red())
                        })
                        .child(s.no.map(|n| n.to_string()).unwrap_or_default()),
                )
                .child(content)
                .into_any_element()
        };
        let left = side(self, &r.left, &data.old, 0, window, cx);
        let right = side(self, &r.right, &data.new, 1, window, cx);
        let raw = if r.right.kind != LineKind::Filler {
            r.right.text.clone()
        } else {
            r.left.text.clone()
        };
        let el = div()
            .id(("drow", i))
            .w_full()
            .flex()
            .h(px(ROW_H))
            .child(left)
            .child(
                div()
                    .w(px(20.))
                    .flex_none()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_l_1()
                    .border_r_1()
                    .border_color(theme::border())
                    .child(self.revert_button(i, r.change, cx)),
            )
            .child(right);
        self.row_events(el, r.right.no, r.change, raw, cx)
            .into_any_element()
    }

    fn unified_row(
        &mut self,
        data: &Prepared,
        i: usize,
        gutter: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let r = &data.diff.unified[i];
        let bg = line_bg(r.kind);
        let (sign, sign_color) = match r.kind {
            LineKind::Added => ("+", theme::green()),
            LineKind::Removed => ("-", theme::red()),
            _ => (" ", theme::text_faint()),
        };
        let (text, spans) = match (r.kind, r.old_no, r.new_no) {
            (LineKind::Hunk, _, _) => (SharedString::from(r.text.clone()), Vec::new()),
            (LineKind::Removed, Some(n), _) => data.old.get(n).cloned().unwrap_or_default(),
            (_, _, Some(n)) => data.new.get(n).cloned().unwrap_or_default(),
            _ => Default::default(),
        };
        let styled = self.text_cell(text, &spans, self.marks_for(i, 0));
        let issue = r
            .new_no
            .filter(|_| r.kind != LineKind::Removed)
            .and_then(|n| data.issue_at.get(&n).cloned());
        let content = if r.kind == LineKind::Hunk {
            div()
                .flex_1()
                .text_color(theme::text_faint())
                .child(r.text.clone())
                .into_any_element()
        } else {
            with_issue(
                self.editor_or_text(r.new_no, styled, window, cx),
                issue.clone(),
            )
        };
        let num = |n: Option<usize>| {
            div()
                .h_full()
                .items_center()
                .w(px(gutter - 10.))
                .flex_none()
                .flex()
                .justify_end()
                .pr(px(8.))
                .text_color(theme::text_faint())
                .child(n.map(|n| n.to_string()).unwrap_or_default())
        };
        let el = div()
            .id(("urow", i))
            .w_full()
            .flex()
            .h(px(ROW_H))
            .items_center()
            .when_some(bg, |d, c| d.bg(c))
            .child(num(r.old_no))
            .child(num(r.new_no).when(issue.is_some(), |d| {
                d.bg(theme::red().opacity(0.25)).text_color(theme::red())
            }))
            .child(
                div()
                    .w(px(20.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(self.revert_button(i, r.change, cx)),
            )
            .child(
                div()
                    .w(px(14.))
                    .flex_none()
                    .text_color(sign_color)
                    .child(sign),
            )
            .child(content);
        self.row_events(el, r.new_no, r.change, r.text.clone(), cx)
            .into_any_element()
    }

    fn render_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (pos, items) = self.menu.clone()?;
        let panel = div()
            .id("dp-menu")
            .min_w(px(200.))
            .py(px(6.))
            .bg(theme::panel())
            .border_1()
            .border_color(theme::border_strong())
            .rounded(px(8.))
            .shadow_lg()
            .text_size(px(13.))
            .font_family(theme::ui_font())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .children(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, act, danger))| {
                        div()
                            .id(("dp-mi", i))
                            .flex()
                            .items_center()
                            .mx(px(6.))
                            .px(px(10.))
                            .h(px(28.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::selected()))
                            .text_color(if danger { theme::red() } else { theme::text() })
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| this.run(act.clone(), cx)))
                    }),
            );
        Some(
            deferred(anchored().position(pos).snap_to_window().child(panel))
                .with_priority(3)
                .into_any_element(),
        )
    }
}

fn window_focus(this: &DiffPane, window: &mut Window) {
    window.focus(&this.focus);
}

fn row_text_unified(data: &Prepared, r: &diff::UnifiedRow) -> SharedString {
    match (r.kind, r.old_no, r.new_no) {
        (LineKind::Hunk, _, _) => SharedString::default(),
        (LineKind::Removed, Some(n), _) => data.old.get(n).map(|l| l.0.clone()).unwrap_or_default(),
        (_, _, Some(n)) => data.new.get(n).map(|l| l.0.clone()).unwrap_or_default(),
        _ => SharedString::default(),
    }
}

/// A line's content followed by its syntax issue, if any (red, at the end).
fn with_issue(content: AnyElement, issue: Option<String>) -> AnyElement {
    let Some(msg) = issue else { return content };
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(12.))
        .child(div().flex().flex_1().min_w_0().child(content))
        .child(
            div()
                .flex()
                .flex_none()
                .max_w(px(360.))
                .items_center()
                .gap(px(4.))
                .pr(px(8.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(11.5))
                .text_color(theme::red())
                .child(ui::icon("icons/warning.svg", 11., theme::red()))
                .child(msg),
        )
        .into_any_element()
}

fn line_bg(kind: LineKind) -> Option<gpui::Hsla> {
    match kind {
        LineKind::Added => Some(theme::diff_add()),
        LineKind::Removed => Some(theme::diff_del()),
        LineKind::Changed => Some(theme::diff_chg()),
        LineKind::Filler => Some(theme::filler()),
        LineKind::Hunk => Some(theme::panel_alt()),
        LineKind::Context => None,
    }
}

impl Render for DiffPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.render_header(cx);
        let search = self.search_open.then(|| self.render_search_bar(cx));
        let body = self.render_body(cx);
        let menu = self.render_menu(cx);
        let error_bar = self.error.clone().filter(|_| self.data.is_some()).map(|e| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .bg(theme::error_bg())
                .text_size(px(12.))
                .child(div().flex_1().child(e))
                .child(
                    ui::button("dp-err-x", "Dismiss", Btn::Default).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        },
                    )),
                )
        });
        div()
            .id("diff-pane")
            .key_context("DiffPane")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Find, w, cx| this.open_search(w, cx)))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &FindPrev, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, w, cx| {
                if this.menu.take().is_none() && this.edit.take().is_none() {
                    this.search_open = false;
                    this.matches.clear();
                }
                window_focus(this, w);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    if this.edit.is_none() && !this.search_open {
                        window_focus(this, w);
                    }
                    let _ = cx;
                }),
            )
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .size_full()
            .bg(theme::bg())
            .text_color(theme::text())
            .font_family(theme::ui_font())
            .text_size(px(13.))
            .child(header)
            .children(search)
            .children(error_bar)
            .child(body)
            .children(menu)
    }
}

/// Root view of a detached diff window.
pub struct DiffWindow {
    pub pane: Entity<DiffPane>,
}

impl Render for DiffWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().child(self.pane.clone())
    }
}

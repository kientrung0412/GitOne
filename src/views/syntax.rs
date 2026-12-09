//! Syntax check of the changed files: kept up to date in the background
//! (badges in the change list), shown on demand (Ctrl+Alt+C) and before a commit.

use std::time::{Instant, SystemTime};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::app::{Modal, Workspace};
use crate::git::{ChangedFile, FileStatus, Repo};
use crate::syntax_check::{self, Issue};
use crate::theme;
use crate::ui::{self, Btn};

/// Most files checked per refresh (the rest wait for the next one).
const MAX_FILES: usize = 8000;

pub type Stamp = (u64, Option<SystemTime>);

pub struct SyntaxEntry {
    pub stamp: Stamp,
    pub issues: Vec<Issue>,
    /// Issues the committed version has too (not shown).
    pub hidden: usize,
}

/// What to do once a background check finishes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum After {
    Nothing,
    ShowResults,
    /// Go on with the commit (and push).
    Commit(bool),
}

struct Job {
    path: String,
    base: Option<String>,
    stamp: Stamp,
}

fn stamp(repo: &Repo, path: &str) -> Option<Stamp> {
    let m = std::fs::metadata(repo.root.join(path)).ok()?;
    Some((m.len(), m.modified().ok()))
}

fn checkable(f: &ChangedFile) -> bool {
    f.status != FileStatus::Deleted && syntax_check::supported(&f.path)
}

fn run_jobs(repo: &Repo, jobs: Vec<Job>) -> Vec<(String, SyntaxEntry)> {
    jobs.into_iter()
        .map(|j| {
            let (issues, hidden) =
                syntax_check::check_file(repo, &j.path, j.base).unwrap_or_default();
            (
                j.path,
                SyntaxEntry {
                    stamp: j.stamp,
                    issues,
                    hidden,
                },
            )
        })
        .collect()
}

impl Workspace {
    /// Files (among `only`, or all changes) whose check result is missing or stale.
    fn syntax_jobs(&self, only: Option<&std::collections::HashSet<String>>) -> Vec<Job> {
        let Some(repo) = &self.repo else {
            return Vec::new();
        };
        self.snap
            .status
            .iter()
            .filter(|f| checkable(f) && only.is_none_or(|o| o.contains(&f.path)))
            .filter_map(|f| {
                let st = stamp(repo, &f.path)?;
                if self.syntax.get(&f.path).is_some_and(|e| e.stamp == st) {
                    return None;
                }
                let base = match f.status {
                    FileStatus::Untracked | FileStatus::Added => None,
                    _ => Some(format!("HEAD:{}", f.old_path.as_deref().unwrap_or(&f.path))),
                };
                Some(Job {
                    path: f.path.clone(),
                    base,
                    stamp: st,
                })
            })
            .take(MAX_FILES)
            .collect()
    }

    /// Re-checks changed files whose contents changed, in the background.
    pub fn refresh_syntax(&mut self, after: After, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        // Forget files that are no longer changed.
        let current: std::collections::HashSet<&str> =
            self.snap.status.iter().map(|f| f.path.as_str()).collect();
        self.syntax.retain(|p, _| current.contains(p.as_str()));
        let only = match after {
            After::Commit(_) => Some(self.commit_checked.clone()),
            _ => None,
        };
        let jobs = self.syntax_jobs(only.as_ref());
        if jobs.is_empty() {
            self.syntax_done(after, 0, cx);
            return;
        }
        self.syntax_gen += 1;
        let generation = self.syntax_gen;
        self.syntax_running = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let start = Instant::now();
            let results = cx
                .background_executor()
                .spawn(async move { run_jobs(&repo, jobs) })
                .await;
            let ms = start.elapsed().as_millis();
            this.update(cx, |this, cx| {
                for (path, entry) in results {
                    this.syntax.insert(path, entry);
                }
                if this.syntax_gen == generation {
                    this.syntax_running = false;
                }
                this.syntax_done(after, ms, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Issues of the changed files, in list order (only files that have some).
    fn syntax_report(&self, only_checked: bool) -> (Vec<(String, Vec<Issue>)>, usize, usize) {
        let mut files = Vec::new();
        let (mut checked, mut hidden) = (0, 0);
        for f in &self.snap.status {
            if only_checked && !self.commit_checked.contains(&f.path) {
                continue;
            }
            if let Some(e) = self.syntax.get(&f.path) {
                checked += 1;
                hidden += e.hidden;
                if !e.issues.is_empty() {
                    files.push((f.path.clone(), e.issues.clone()));
                }
            }
        }
        (files, checked, hidden)
    }

    fn syntax_done(&mut self, after: After, ms: u128, cx: &mut Context<Self>) {
        match after {
            After::Nothing => {}
            After::ShowResults => {
                let (files, checked, hidden) = self.syntax_report(false);
                if files.is_empty() {
                    let extra = if hidden > 0 {
                        format!(" ({hidden} already in HEAD)")
                    } else {
                        String::new()
                    };
                    let time = if ms > 0 {
                        format!(" in {ms} ms")
                    } else {
                        String::new()
                    };
                    self.show_toast(
                        format!("No syntax errors in {checked} changed files{time}{extra}."),
                        false,
                        cx,
                    );
                } else {
                    self.modal = Some(Modal::Syntax {
                        files,
                        checked,
                        hidden,
                        commit: None,
                    });
                }
            }
            After::Commit(and_push) => {
                let (files, checked, hidden) = self.syntax_report(true);
                if files.is_empty() {
                    self.commit_step(and_push, true, cx);
                } else {
                    self.modal = Some(Modal::Syntax {
                        files,
                        checked,
                        hidden,
                        commit: Some(and_push),
                    });
                }
            }
        }
        cx.notify();
    }

    /// Number of syntax issues of a changed file (0 when unchecked or clean).
    pub fn syntax_issues_of(&self, path: &str) -> usize {
        self.syntax.get(path).map_or(0, |e| e.issues.len())
    }

    /// Opens a file of the change list at a line.
    pub fn open_issue(&mut self, path: String, line: usize, cx: &mut Context<Self>) {
        self.modal = None;
        self.tab = crate::app::Tab::Commit;
        let same = self.commit_file.as_deref() == Some(path.as_str());
        self.commit_file = Some(path);
        if !same {
            self.load_commit_diff(cx);
        }
        self.commit_pane.update(cx, |p, cx| p.show_line(line, cx));
        cx.notify();
    }

    pub fn render_syntax_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Modal::Syntax {
            files,
            checked,
            hidden,
            commit,
        }) = &self.modal
        else {
            return div().into_any_element();
        };
        let (checked, hidden, commit) = (*checked, *hidden, *commit);
        let total: usize = files.iter().map(|(_, i)| i.len()).sum();
        let mut list = div()
            .id("syntax-list")
            .flex()
            .flex_col()
            .max_h(px(420.))
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(8.));
        let mut row_id = 0usize;
        for (path, issues) in files.clone() {
            let (name, dir) = ui::split_path(&path);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(10.))
                    .pb(px(2.))
                    .px(px(8.))
                    .child(
                        div()
                            .text_color(theme::text())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::text_faint())
                            .child(dir),
                    ),
            );
            for issue in issues {
                row_id += 1;
                let p = path.clone();
                let line = issue.line;
                list = list.child(
                    div()
                        .id(("syntax-row", row_id))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(26.))
                        .px(px(8.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::hover()))
                        .child(ui::icon("icons/warning.svg", 12., theme::red()))
                        .child(
                            div()
                                .w(px(70.))
                                .flex_none()
                                .font_family(theme::MONO_FONT)
                                .text_size(px(12.))
                                .text_color(theme::text_muted())
                                .child(format!("{}:{}", issue.line, issue.col)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(issue.message.clone()),
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_issue(p.clone(), line, cx)),
                        ),
                );
            }
        }
        let title = if commit.is_some() {
            "Syntax errors in the files to commit"
        } else {
            "Syntax check"
        };
        let summary = format!(
            "{total} possible error{} in {} of {checked} files{}. Click one to open it.",
            if total == 1 { "" } else { "s" },
            files.len(),
            if hidden > 0 {
                format!(" ({hidden} more were already in HEAD and are not shown)")
            } else {
                String::new()
            }
        );
        let buttons = match commit {
            Some(and_push) => div()
                .flex()
                .gap(px(8.))
                .child(
                    ui::button("syntax-cancel", "Fix First", Btn::Default)
                        .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
                )
                .child(
                    ui::button(
                        "syntax-commit",
                        if and_push {
                            "Commit and Push Anyway"
                        } else {
                            "Commit Anyway"
                        },
                        Btn::Danger,
                    )
                    .bg(theme::error_bg())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.modal = None;
                        this.commit_step(and_push, true, cx);
                    })),
                ),
            None => div().flex().gap(px(8.)).child(
                ui::button("syntax-close", "Close", Btn::Primary)
                    .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
            ),
        };
        div()
            .w(px(640.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(20.))
                    .pt(px(18.))
                    .pb(px(8.))
                    .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                    .child(div().text_color(theme::text_muted()).child(summary)),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(20.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(theme::border())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(theme::text_faint())
                            .child("Grammars can lag behind new language features: treat these as warnings."),
                    )
                    .child(buttons.flex_none()),
            )
            .into_any_element()
    }
}

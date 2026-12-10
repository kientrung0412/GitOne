//! Commit screen: changed files, diff against HEAD and the commit form.

use std::collections::HashMap;

use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, Context, MouseButton, MouseDownEvent, Window,
};

use crate::app::Split;
use crate::app::{Act, MenuItem, Workspace};
use crate::git::{ChangedFile, FileStatus};
use crate::theme;
use crate::tree::{self, TreeRow};
use crate::ui::{self, Btn};
use crate::views::diff_pane::DiffSource;

/// A row of the changed-files list.
#[derive(Clone)]
pub enum CommitRow {
    /// "Changes" / "Unversioned files".
    Group {
        key: &'static str,
        title: String,
        open: bool,
        items: Vec<usize>,
    },
    Folder {
        key: String,
        label: String,
        depth: usize,
        items: Vec<usize>,
        open: bool,
    },
    /// Index into the status list.
    File {
        idx: usize,
        depth: usize,
        flat: bool,
    },
}

const ROW_H: f32 = 28.;
/// Above this many files, folders below the top level start closed.
const BIG_TREE: usize = 1500;

impl Workspace {
    /// Point the diff pane at the selected changed file (it loads in the background).
    pub fn load_commit_diff(&mut self, cx: &mut Context<Self>) {
        let file = self
            .commit_file
            .as_ref()
            .and_then(|p| self.snap.status.iter().find(|f| &f.path == p))
            .cloned();
        self.commit_pane.update(cx, |pane, cx| {
            pane.set_source(file.map(DiffSource::Working), cx)
        });
        cx.notify();
    }

    /// Lists the files of a grouped untracked folder.
    pub fn expand_untracked(&mut self, dir: String, cx: &mut Context<Self>) {
        self.untracked_expanded.insert(dir);
        self.reload(cx);
    }

    pub fn collapse_untracked(&mut self, dir: String, cx: &mut Context<Self>) {
        self.untracked_expanded.remove(&dir);
        self.reload(cx);
    }

    fn toggle_amend(&mut self, cx: &mut Context<Self>) {
        self.amend = !self.amend;
        if self.amend {
            let current = self.commit_msg.read(cx).text();
            if current.trim().is_empty() {
                if let Some(msg) = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.commit_message("HEAD").ok())
                {
                    self.saved_msg = Some(current);
                    self.commit_msg.update(cx, |i, cx| i.set_text(msg, cx));
                }
            }
        } else if let Some(prev) = self.saved_msg.take() {
            self.commit_msg.update(cx, |i, cx| i.set_text(prev, cx));
        }
        cx.notify();
    }

    fn check_state(&self, items: &[usize]) -> Option<bool> {
        let n = items
            .iter()
            .filter(|i| {
                self.snap
                    .status
                    .get(**i)
                    .is_some_and(|f| self.commit_checked.contains(&f.path))
            })
            .count();
        if n == 0 {
            Some(false)
        } else if n == items.len() {
            Some(true)
        } else {
            None
        }
    }

    fn set_checked(&mut self, items: &[usize], on: bool) {
        for i in items {
            if let Some(f) = self.snap.status.get(*i) {
                if on {
                    self.commit_checked.insert(f.path.clone());
                } else {
                    self.commit_checked.remove(&f.path);
                }
            }
        }
    }

    fn paths_of(&self, items: &[usize]) -> Vec<String> {
        items
            .iter()
            .filter_map(|i| self.snap.status.get(*i))
            .map(|f| f.path.clone())
            .collect()
    }

    /// Rebuilds the visible rows from the status list, filter and open folders.
    fn build_commit_rows(&mut self, cx: &mut Context<Self>) {
        let filter = self.commit_filter.read(cx).text().to_lowercase();
        let filtering = !filter.is_empty();
        let flat = self.settings.commit_flat;
        let mut rows = Vec::new();
        for (key, title, untracked) in [
            ("changes", "Changes", false),
            ("unversioned", "Unversioned files", true),
        ] {
            let items: Vec<usize> = self
                .snap
                .status
                .iter()
                .enumerate()
                .filter(|(_, f)| (f.status == FileStatus::Untracked) == untracked)
                .filter(|(_, f)| !filtering || f.path.to_lowercase().contains(&filter))
                .map(|(i, _)| i)
                .collect();
            if items.is_empty() {
                continue;
            }
            let open = filtering || !self.collapsed.contains(key);
            rows.push(CommitRow::Group {
                key,
                title: format!("{title} · {}", items.len()),
                open,
                items: items.clone(),
            });
            if !open {
                continue;
            }
            if flat {
                rows.extend(items.iter().map(|&idx| CommitRow::File {
                    idx,
                    depth: 0,
                    flat: true,
                }));
                continue;
            }
            let names: Vec<(usize, &str)> = items
                .iter()
                .map(|&i| (i, self.snap.status[i].path.trim_end_matches('/')))
                .collect();
            let big = items.len() > BIG_TREE;
            let default_open = move |depth: usize| !big || depth == 0;
            let opts = tree::Options {
                scope: key,
                compress: true,
                task_groups: false,
                overrides: &self.commit_tree_open,
                default_open: &default_open,
                expand_all: filtering,
            };
            for r in tree::build(&names, &opts) {
                rows.push(match r {
                    TreeRow::Folder {
                        key,
                        label,
                        depth,
                        items,
                        open,
                        ..
                    } => CommitRow::Folder {
                        key,
                        label,
                        depth,
                        items,
                        open,
                    },
                    TreeRow::Leaf { item, depth, .. } => CommitRow::File {
                        idx: item,
                        depth,
                        flat: false,
                    },
                });
            }
        }
        self.commit_rows = rows;
    }

    /// Opens or closes every folder of the tree.
    fn set_all_folders(&mut self, open: bool, cx: &mut Context<Self>) {
        let all_open = HashMap::new();
        for (key, untracked) in [("changes", false), ("unversioned", true)] {
            let names: Vec<(usize, &str)> = self
                .snap
                .status
                .iter()
                .enumerate()
                .filter(|(_, f)| (f.status == FileStatus::Untracked) == untracked)
                .map(|(i, f)| (i, f.path.as_str()))
                .collect();
            let opts = tree::Options {
                scope: key,
                compress: true,
                task_groups: false,
                overrides: &all_open,
                default_open: &|_| true,
                expand_all: true,
            };
            let keys: Vec<String> = tree::build(&names, &opts)
                .into_iter()
                .filter_map(|r| match r {
                    TreeRow::Folder { key, .. } => Some(key),
                    _ => None,
                })
                .collect();
            for k in keys {
                self.commit_tree_open.insert(k, open);
            }
        }
        cx.notify();
    }

    fn render_commit_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.commit_rows.get(ix).cloned() else {
            return div().into_any_element();
        };
        match row {
            CommitRow::Group {
                key,
                title,
                open,
                items,
            } => {
                let state = self.check_state(&items);
                div()
                    .id(("cgroup", ix))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(ROW_H))
                    .px(px(10.))
                    .cursor_pointer()
                    .child(ui::icon(
                        if open {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        },
                        9.,
                        theme::text_muted(),
                    ))
                    .child(div().flex_1().child(title))
                    .child(
                        ui::checkbox3(("cgroup-check", ix), state).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_checked(&items, state != Some(true));
                                cx.notify();
                            },
                        )),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed.remove(key) {
                            this.collapsed.insert(key);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            CommitRow::Folder {
                key,
                label,
                depth,
                items,
                open,
            } => {
                let state = self.check_state(&items);
                let count = items.len();
                let items2 = items.clone();
                div()
                    .id(("cfolder", ix))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(ROW_H))
                    .pl(px(14. + depth as f32 * 16.))
                    .pr(px(8.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(ui::icon(
                        if open {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        },
                        9.,
                        theme::text_muted(),
                    ))
                    .child(
                        ui::checkbox3(("cfolder-check", ix), state).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_checked(&items, state != Some(true));
                                cx.notify();
                            },
                        )),
                    )
                    .child(ui::icon("icons/folder.svg", 13., theme::text_muted()))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme::text_faint())
                            .child(count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let now = this.commit_tree_open.get(&key).copied();
                        this.commit_tree_open
                            .insert(key.clone(), !now.unwrap_or(open));
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            let paths = this.paths_of(&items2);
                            let items = vec![
                                MenuItem::new(
                                    format!(
                                        "Rollback {} file{}…",
                                        paths.len(),
                                        if paths.len() == 1 { "" } else { "s" }
                                    ),
                                    Act::DiscardFiles(paths),
                                )
                                .danger(),
                                MenuItem::sep(),
                                MenuItem::new("Stash Changes…", Act::PromptStash),
                                MenuItem::new("Shelve Changes…", Act::PromptShelve),
                            ];
                            this.open_menu(ev.position, items, cx);
                        }),
                    )
                    .into_any_element()
            }
            CommitRow::File { idx, depth, flat } => match self.snap.status.get(idx).cloned() {
                Some(f) => self.file_row(ix, &f, depth, flat, cx),
                None => div().into_any_element(),
            },
        }
    }

    /// Moves the file selection through the visible file rows.
    fn move_file_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        let files: Vec<usize> = self
            .commit_rows
            .iter()
            .filter_map(|r| match r {
                CommitRow::File { idx, .. } => Some(*idx),
                _ => None,
            })
            .collect();
        if files.is_empty() {
            return;
        }
        let cur = self
            .commit_file
            .as_ref()
            .and_then(|p| files.iter().position(|&i| &self.snap.status[i].path == p));
        let next = match cur {
            Some(c) => (c as i64 + delta as i64).clamp(0, files.len() as i64 - 1) as usize,
            None => 0,
        };
        self.commit_file = Some(self.snap.status[files[next]].path.clone());
        self.load_commit_diff(cx);
    }

    fn toggle_selected_file(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.commit_file.clone() {
            if !self.commit_checked.remove(&p) {
                self.commit_checked.insert(p);
            }
            cx.notify();
        }
    }

    fn open_selected_file_diff(&mut self, cx: &mut Context<Self>) {
        let file = self
            .commit_file
            .as_ref()
            .and_then(|p| self.snap.status.iter().find(|f| &f.path == p))
            .cloned();
        if let Some(f) = file {
            self.open_diff_window(DiffSource::Working(f), cx);
        }
    }

    fn file_row(
        &self,
        i: usize,
        f: &ChangedFile,
        depth: usize,
        flat: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checked = self.commit_checked.contains(&f.path);
        let selected = self.commit_file.as_deref() == Some(f.path.as_str());
        let is_dir = f.is_dir();
        let (name, dir) = ui::split_path(f.path.trim_end_matches('/'));
        let name = if is_dir { format!("{name}/") } else { name };
        let p1 = f.path.clone();
        let p2 = f.path.clone();
        let p3 = f.path.clone();
        let p4 = f.path.clone();
        // An untracked file listed because its folder was opened: it can be grouped again.
        let opened_parent = (f.status == FileStatus::Untracked && !is_dir)
            .then(|| {
                self.untracked_expanded
                    .iter()
                    .find(|d| f.path.starts_with(d.as_str()))
                    .cloned()
            })
            .flatten();
        let color = ui::status_color(f.status);
        let issues = self.syntax_issues_of(&f.path);
        // Moves and renames say where the file came from.
        let moved_from = f
            .old_path
            .as_deref()
            .filter(|_| matches!(f.status, FileStatus::Moved | FileStatus::Renamed))
            .map(|old| {
                let (old_name, old_dir) = ui::split_path(old);
                let old_name = old_name.to_string();
                if old_name == name.to_string() {
                    format!(
                        "← {}",
                        if old_dir.is_empty() {
                            "(root)".to_string()
                        } else {
                            old_dir.to_string()
                        }
                    )
                } else {
                    format!("← {old}")
                }
            });
        // Files line up with the folder names above them (past chevron and checkbox).
        let indent = if flat {
            18.
        } else {
            14. + depth as f32 * 16. + 15.
        };
        div()
            .id(("cfile", i))
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(ROW_H))
            .pl(px(indent))
            .pr(px(8.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::selected()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
            .child(ui::checkbox(("ccheck", i), checked).on_click(cx.listener(
                move |this, _, _, cx| {
                    if !this.commit_checked.remove(&p1) {
                        this.commit_checked.insert(p1.clone());
                    }
                    cx.stop_propagation();
                    cx.notify();
                },
            )))
            .when(is_dir, |d| {
                d.child(ui::icon("icons/folder.svg", 13., theme::orange()))
            })
            .child(
                div()
                    .text_color(color)
                    .when(f.status == FileStatus::Deleted, |d| d.line_through())
                    .whitespace_nowrap()
                    .child(name),
            )
            .when(is_dir, |d| {
                let p = f.path.clone();
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_faint())
                        .whitespace_nowrap()
                        .child("new folder"),
                )
                .child(div().flex_1())
                .child(
                    ui::icon_button(("cdir-open", i), "icons/list.svg")
                        .tooltip(ui::tooltip("List the files in this folder"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.expand_untracked(p.clone(), cx);
                            cx.stop_propagation();
                        })),
                )
            })
            .when(flat, |d| {
                d.child(
                    div()
                        .text_color(theme::text_muted())
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(dir),
                )
            })
            .when_some(moved_from, |d, from| {
                d.child(
                    div()
                        .text_color(theme::text_faint())
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(from),
                )
            })
            .when(issues > 0, |d| {
                d.child(div().flex_1()).child(
                    div()
                        .id(("csyntax", i))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(3.))
                        .px(px(5.))
                        .h(px(18.))
                        .rounded(px(4.))
                        .bg(theme::red().opacity(0.16))
                        .text_color(theme::red())
                        .text_size(px(11.))
                        .tooltip(ui::tooltip(format!(
                            "{issues} possible syntax error{} (Ctrl+Alt+C to list)",
                            if issues == 1 { "" } else { "s" }
                        )))
                        .child(ui::icon("icons/warning.svg", 10., theme::red()))
                        .child(issues.to_string()),
                )
            })
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, w, cx| {
                w.focus(&this.focus);
                this.commit_file = Some(p2.clone());
                this.load_commit_diff(cx);
                if ev.click_count() >= 2 {
                    this.open_selected_file_diff(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let mut items = Vec::new();
                    if is_dir {
                        items.push(MenuItem::new(
                            "List Files in Folder",
                            Act::ExpandUntracked(p4.clone()),
                        ));
                        items.push(MenuItem::sep());
                    }
                    if let Some(d) = &opened_parent {
                        items.push(MenuItem::new(
                            format!("Group as Folder {d}"),
                            Act::CollapseUntracked(d.clone()),
                        ));
                        items.push(MenuItem::sep());
                    }
                    items.extend([
                        MenuItem::new("Rollback…", Act::DiscardFiles(vec![p3.clone()])).danger(),
                        MenuItem::sep(),
                        MenuItem::new("Stash Changes…", Act::PromptStash),
                        MenuItem::new("Shelve Changes…", Act::PromptShelve),
                    ]);
                    this.open_menu(ev.position, items, cx);
                }),
            )
            .into_any_element()
    }

    pub fn render_commit(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total = self.snap.status.len();
        let selected_n = self
            .snap
            .status
            .iter()
            .filter(|f| self.commit_checked.contains(&f.path))
            .count();
        // The "list of files" snippet offers the files that will be committed.
        let checked: Vec<String> = self
            .snap
            .status
            .iter()
            .filter(|f| self.commit_checked.contains(&f.path))
            .take(200)
            .map(|f| f.path.clone())
            .collect();
        self.commit_msg
            .update(cx, |i, _| i.set_snippet_files(checked));

        self.build_commit_rows(cx);
        let n = self.commit_rows.len();
        let list: AnyElement = if total == 0 {
            div()
                .flex_1()
                .p(px(16.))
                .text_color(theme::text_muted())
                .child(if self.amend {
                    "No local changes. Amend will only change the message."
                } else {
                    "No local changes."
                })
                .into_any_element()
        } else if n == 0 {
            div()
                .flex_1()
                .p(px(16.))
                .text_color(theme::text_muted())
                .child("No files match the filter.")
                .into_any_element()
        } else {
            uniform_list(
                "commit-files",
                n,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|ix| this.render_commit_row(ix, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h_0()
            .px(px(4.))
            .py(px(4.))
            .into_any_element()
        };

        let list =
            div()
                .id("commit-files-keys")
                .key_context("List")
                .track_focus(&self.focus)
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .on_action(cx.listener(|this, _: &crate::app::SelectPrev, _, cx| {
                    this.move_file_selection(-1, cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::SelectNext, _, cx| {
                    this.move_file_selection(1, cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::FirstRow, _, cx| {
                    this.move_file_selection(i32::MIN / 2, cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::LastRow, _, cx| {
                    this.move_file_selection(i32::MAX / 2, cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::ToggleCheck, _, cx| {
                    this.toggle_selected_file(cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::OpenSelected, _, cx| {
                    this.open_selected_file_diff(cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::ShowDiff, _, cx| {
                    this.open_selected_file_diff(cx)
                }))
                .on_action(cx.listener(|this, _: &crate::app::DropSelected, w, cx| {
                    this.rollback_checked(w, cx)
                }))
                .child(list);

        let flat = self.settings.commit_flat;
        let toolbar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .px(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(px(4.))
                    .child(self.commit_filter.clone()),
            )
            .when(!flat, |d| {
                d.child(
                    ui::icon_button("c-expand", "icons/expand.svg")
                        .tooltip(ui::tooltip("Expand all"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_all_folders(true, cx))),
                )
                .child(
                    ui::icon_button("c-collapse", "icons/collapse.svg")
                        .tooltip(ui::tooltip("Collapse all"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_all_folders(false, cx))),
                )
            })
            .child(
                ui::icon_button("c-syntax", "icons/syntax.svg")
                    .tooltip(ui::tooltip("Check syntax (Ctrl+Alt+C)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_syntax(crate::views::syntax::After::ShowResults, cx)
                    })),
            )
            .child(
                ui::icon_button(
                    "c-view",
                    if flat {
                        "icons/tree.svg"
                    } else {
                        "icons/list.svg"
                    },
                )
                .tooltip(ui::tooltip(if flat {
                    "Group by directory"
                } else {
                    "Flat list"
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.commit_flat = !this.settings.commit_flat;
                    this.settings.save();
                    cx.notify();
                })),
            );

        let checked_paths: Vec<String> = self.commit_checked.iter().cloned().collect();
        let left_header = div()
            .flex()
            .items_center()
            .h(px(44.))
            .px(px(12.))
            .border_b_1()
            .border_color(theme::border())
            .child(ui::section_label(format!(
                "CHANGES · {selected_n} OF {total} SELECTED"
            )))
            .child(div().flex_1())
            .child(
                ui::icon_button("c-refresh", "icons/refresh.svg")
                    .tooltip(ui::tooltip("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .child(
                ui::icon_button("c-rollback", "icons/undo.svg")
                    .tooltip(ui::tooltip("Rollback selected files"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if !checked_paths.is_empty() {
                            this.dispatch(Act::DiscardFiles(checked_paths.clone()), w, cx);
                        }
                    })),
            )
            .child(
                ui::icon_button("c-stash", "icons/archive.svg")
                    .tooltip(ui::tooltip("Stash changes"))
                    .on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptStash, w, cx))),
            );

        let op = self.snap.op();
        let merge_note = if op != crate::git::OpState::None {
            Some(format!(
                "A {} is in progress; committing records it.",
                op.label().trim_end_matches("ing")
            ))
        } else {
            None
        };

        let form = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .p(px(12.))
            .child(ui::section_label("COMMIT MESSAGE"))
            .child(
                div()
                    .h(px(self.settings.layout.commit_msg_h))
                    .flex()
                    .child(self.commit_msg.clone()),
            )
            .when_some(merge_note, |d, n| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::orange())
                        .child(n),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(18.))
                    .gap_y(px(6.))
                    .child(
                        div()
                            .id("amend")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .child(ui::checkbox("amend-box", self.amend))
                            .child(div().text_color(theme::text_muted()).child("Amend previous commit"))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_amend(cx))),
                    )
                    .child(
                        div()
                            .id("syntax-before")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .tooltip(ui::tooltip(
                                "Before committing, check the syntax of the checked files and list any errors",
                            ))
                            .child(ui::checkbox("syntax-before-box", !self.settings.skip_syntax_check))
                            .child(div().text_color(theme::text_muted()).child("Check syntax"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.skip_syntax_check = !this.settings.skip_syntax_check;
                                this.settings.save();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        ui::button("do-commit", "Commit", Btn::Primary)
                            .px(px(16.))
                            .tooltip(ui::tooltip("Ctrl+Enter"))
                            .on_click(cx.listener(|this, _, w, cx| this.do_commit(false, w, cx))),
                    )
                    .child(
                        ui::button("do-commit-push", "Commit and Push…", Btn::Default)
                            .on_click(cx.listener(|this, _, w, cx| this.do_commit(true, w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .mt(px(4.))
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child("Not ready to commit?"),
                    )
                    .child(ui::link("stash-link", "Stash changes").on_click(
                        cx.listener(|this, _, w, cx| this.dispatch(Act::PromptStash, w, cx)),
                    )),
            )
            .child(
                ui::link("shelve-link", "Shelve changes").on_click(
                    cx.listener(|this, _, w, cx| this.dispatch(Act::PromptShelve, w, cx)),
                ),
            );

        let left = div()
            .flex()
            .flex_col()
            .w(px(self.settings.layout.commit_list_w))
            .flex_none()
            .child(left_header)
            .child(toolbar)
            .child(list)
            .child(self.splitter("split-commit-msg", Split::CommitMsg, cx))
            .child(form);

        div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(left)
            .child(self.splitter("split-commit-list", Split::CommitList, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(self.commit_pane.clone()),
            )
            .into_any_element()
    }
}

//! Commit screen: changed files, diff against HEAD and the commit form.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, MouseDownEvent, Window};

use crate::app::{Act, MenuItem, Workspace};
use crate::app::Split;
use crate::views::diff_pane::DiffSource;
use crate::git::{ChangedFile, FileStatus};
use crate::theme;
use crate::ui::{self, Btn};

impl Workspace {
    /// Point the diff pane at the selected changed file (it loads in the background).
    pub fn load_commit_diff(&mut self, cx: &mut Context<Self>) {
        let file = self
            .commit_file
            .as_ref()
            .and_then(|p| self.snap.status.iter().find(|f| &f.path == p))
            .cloned();
        self.commit_pane.update(cx, |pane, cx| pane.set_source(file.map(DiffSource::Working), cx));
        cx.notify();
    }

    fn toggle_amend(&mut self, cx: &mut Context<Self>) {
        self.amend = !self.amend;
        if self.amend {
            let current = self.commit_msg.read(cx).text();
            if current.trim().is_empty() {
                if let Some(msg) = self.repo.as_ref().and_then(|r| r.commit_message("HEAD").ok()) {
                    self.saved_msg = Some(current);
                    self.commit_msg.update(cx, |i, cx| i.set_text(msg, cx));
                }
            }
        } else if let Some(prev) = self.saved_msg.take() {
            self.commit_msg.update(cx, |i, cx| i.set_text(prev, cx));
        }
        cx.notify();
    }

    fn file_row(&self, i: usize, f: &ChangedFile, cx: &mut Context<Self>) -> AnyElement {
        let checked = self.commit_checked.contains(&f.path);
        let selected = self.commit_file.as_deref() == Some(f.path.as_str());
        let (name, dir) = ui::split_path(&f.path);
        let p1 = f.path.clone();
        let p2 = f.path.clone();
        let p3 = f.path.clone();
        let color = ui::status_color(f.status);
        div()
            .id(("cfile", i))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(29.))
            .pl(px(18.))
            .pr(px(8.))
            .mx(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::selected()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
            .child(ui::checkbox(("ccheck", i), checked).on_click(cx.listener(move |this, _, _, cx| {
                if !this.commit_checked.remove(&p1) {
                    this.commit_checked.insert(p1.clone());
                }
                cx.stop_propagation();
                cx.notify();
            })))
            .child(
                div()
                    .text_color(color)
                    .when(f.status == FileStatus::Deleted, |d| d.line_through())
                    .whitespace_nowrap()
                    .child(name),
            )
            .child(div().text_color(theme::text_muted()).text_size(px(12.)).whitespace_nowrap().overflow_hidden().child(dir))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.commit_file = Some(p2.clone());
                this.load_commit_diff(cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                let items = vec![
                    MenuItem::new("Rollback…", Act::DiscardFiles(vec![p3.clone()])).danger(),
                    MenuItem::sep(),
                    MenuItem::new("Stash Changes…", Act::PromptStash),
                    MenuItem::new("Shelve Changes…", Act::PromptShelve),
                ];
                this.open_menu(ev.position, items, cx);
            }))
            .into_any_element()
    }

    pub fn render_commit(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tracked: Vec<ChangedFile> = self.snap.status.iter().filter(|f| f.status != FileStatus::Untracked).cloned().collect();
        let untracked: Vec<ChangedFile> = self.snap.status.iter().filter(|f| f.status == FileStatus::Untracked).cloned().collect();
        let total = self.snap.status.len();
        let selected_n = self.snap.status.iter().filter(|f| self.commit_checked.contains(&f.path)).count();
        // The "list of files" snippet offers the files that will be committed.
        let checked: Vec<String> =
            self.snap.status.iter().filter(|f| self.commit_checked.contains(&f.path)).take(200).map(|f| f.path.clone()).collect();
        self.commit_msg.update(cx, |i, _| i.set_snippet_files(checked));
        let changes_open = !self.collapsed.contains("changes");
        let unver_open = !self.collapsed.contains("unversioned");

        let group = |key: &'static str, title: String, open: bool, all_checked: bool, paths: Vec<String>, cx: &mut Context<Self>| {
            div()
                .id(key)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .px(px(10.))
                .cursor_pointer()
                .child(ui::icon(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, 9., theme::text_muted()))
                .child(div().flex_1().child(title))
                .child(ui::checkbox((key, 1usize), all_checked).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if all_checked {
                        for p in &paths {
                            this.commit_checked.remove(p);
                        }
                    } else {
                        for p in &paths {
                            this.commit_checked.insert(p.clone());
                        }
                    }
                    cx.notify();
                })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.remove(key) {
                        this.collapsed.insert(key);
                    }
                    cx.notify();
                }))
        };

        let tracked_paths: Vec<String> = tracked.iter().map(|f| f.path.clone()).collect();
        let untracked_paths: Vec<String> = untracked.iter().map(|f| f.path.clone()).collect();
        let tracked_all = !tracked.is_empty() && tracked_paths.iter().all(|p| self.commit_checked.contains(p));
        let untracked_all = !untracked.is_empty() && untracked_paths.iter().all(|p| self.commit_checked.contains(p));

        let mut list = div().id("commit-files").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().py(px(6.));
        if total == 0 {
            list = list.child(
                div()
                    .p(px(16.))
                    .text_color(theme::text_muted())
                    .child(if self.amend { "No local changes. Amend will only change the message." } else { "No local changes." }),
            );
        }
        if !tracked.is_empty() {
            list = list.child(group("changes", format!("Changes · {}", tracked.len()), changes_open, tracked_all, tracked_paths, cx));
            if changes_open {
                for (i, f) in tracked.iter().enumerate() {
                    list = list.child(self.file_row(i, f, cx));
                }
            }
        }
        if !untracked.is_empty() {
            list = list.child(group("unversioned", format!("Unversioned files · {}", untracked.len()), unver_open, untracked_all, untracked_paths, cx));
            if unver_open {
                for (i, f) in untracked.iter().enumerate() {
                    list = list.child(self.file_row(10000 + i, f, cx));
                }
            }
        }

        let checked_paths: Vec<String> = self.commit_checked.iter().cloned().collect();
        let left_header = div()
            .flex()
            .items_center()
            .h(px(44.))
            .px(px(12.))
            .border_b_1()
            .border_color(theme::border())
            .child(ui::section_label(format!("CHANGES · {selected_n} OF {total} SELECTED")))
            .child(div().flex_1())
            .child(ui::icon_button("c-refresh", "icons/refresh.svg").tooltip(ui::tooltip("Refresh")).on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
            .child(
                ui::icon_button("c-rollback", "icons/undo.svg")
                    .tooltip(ui::tooltip("Rollback selected files"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if !checked_paths.is_empty() {
                            this.dispatch(Act::DiscardFiles(checked_paths.clone()), w, cx);
                        }
                    })),
            )
            .child(ui::icon_button("c-stash", "icons/archive.svg").tooltip(ui::tooltip("Stash changes")).on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptStash, w, cx))));

        let op = self.snap.op();
        let merge_note = if op != crate::git::OpState::None {
            Some(format!("A {} is in progress; committing records it.", op.label().trim_end_matches("ing")))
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
            .child(div().h(px(self.settings.layout.commit_msg_h)).flex().child(self.commit_msg.clone()))
            .when_some(merge_note, |d, n| d.child(div().text_size(px(12.)).text_color(theme::orange()).child(n)))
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
                    .flex()
                    .gap(px(8.))
                    .child(ui::button("do-commit", "Commit", Btn::Primary).px(px(16.)).tooltip(ui::tooltip("Ctrl+Enter")).on_click(cx.listener(|this, _, w, cx| this.do_commit(false, w, cx))))
                    .child(ui::button("do-commit-push", "Commit and Push…", Btn::Default).on_click(cx.listener(|this, _, w, cx| this.do_commit(true, w, cx)))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .mt(px(4.))
                    .child(div().text_color(theme::text_muted()).child("Not ready to commit?"))
                    .child(ui::link("stash-link", "Stash changes").on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptStash, w, cx)))),
            )
            .child(ui::link("shelve-link", "Shelve changes").on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptShelve, w, cx))));

        let left = div()
            .flex()
            .flex_col()
            .w(px(self.settings.layout.commit_list_w))
            .flex_none()
            .child(left_header)
            .child(list)
            .child(self.splitter("split-commit-msg", Split::CommitMsg, cx))
            .child(form);

        div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(left)
            .child(self.splitter("split-commit-list", Split::CommitList, cx))
            .child(div().flex().flex_1().min_w_0().child(self.commit_pane.clone()))
            .into_any_element()
    }
}

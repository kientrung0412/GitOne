//! Stash & Shelf screen.

use gpui::{div, prelude::*, px, AnyElement, Context, Window};

use crate::app::{Act, ConfirmPurpose, InputPurpose, StashMode, Workspace};
use crate::diff;
use crate::git::{ChangedFile, FileStatus};
use crate::theme;
use crate::ui::{self, Btn};
use crate::views::diff_view;

impl Workspace {
    pub fn load_stash_detail(&mut self) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.stash_diff = None;
        match self.stash_mode {
            StashMode::Stashes => {
                self.shelf_patches.clear();
                let Some(st) = self.snap.stashes.get(self.stash_sel).cloned() else {
                    self.stash_files.clear();
                    return;
                };
                self.stash_files = repo.stash_files(&st.reference);
                if self.stash_file_sel >= self.stash_files.len() {
                    self.stash_file_sel = 0;
                }
                if let Some(f) = self.stash_files.get(self.stash_file_sel) {
                    if let Ok(t) = repo.stash_file_diff(&st.reference, f, self.ignore_ws) {
                        self.stash_diff = Some(diff::parse(&t));
                    }
                }
            }
            StashMode::Shelf => {
                let Some(sh) = self.snap.shelves.get(self.stash_sel).cloned() else {
                    self.stash_files.clear();
                    self.shelf_patches.clear();
                    return;
                };
                self.shelf_patches = diff::split_patch(&repo.shelf_patch(&sh));
                self.stash_files = self
                    .shelf_patches
                    .iter()
                    .map(|(p, _, c)| ChangedFile {
                        path: p.clone(),
                        old_path: None,
                        status: match c {
                            'A' => FileStatus::Added,
                            'D' => FileStatus::Deleted,
                            'R' => FileStatus::Renamed,
                            _ => FileStatus::Modified,
                        },
                    })
                    .collect();
                if self.stash_file_sel >= self.stash_files.len() {
                    self.stash_file_sel = 0;
                }
                if let Some((_, text, _)) = self.shelf_patches.get(self.stash_file_sel) {
                    self.stash_diff = Some(diff::parse(text));
                }
            }
        }
    }

    pub fn render_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.stash_mode;
        let seg = |id: &'static str,
                   label: String,
                   active: bool,
                   m: StashMode,
                   cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(px(28.))
                .rounded(px(5.))
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme::active_tab()).text_color(theme::white())
                })
                .when(!active, |d| {
                    d.text_color(theme::text()).hover(|s| s.bg(theme::hover()))
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stash_mode = m;
                    this.stash_sel = 0;
                    this.stash_file_sel = 0;
                    this.load_stash_detail();
                    cx.notify();
                }))
        };

        let description = match mode {
            StashMode::Stashes => "Git stash: put unfinished work aside, switch branches, and bring it back later.",
            StashMode::Shelf => "Shelf: save changes as a temporary commit (a patch kept inside .git), independent of branches.",
        };

        let mut items = div()
            .id("stash-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .overflow_y_scroll()
            .p(px(6.));
        match mode {
            StashMode::Stashes => {
                if self.snap.stashes.is_empty() {
                    items = items.child(
                        div()
                            .p(px(12.))
                            .text_color(theme::text_muted())
                            .child("No stashes"),
                    );
                }
                for (i, s) in self.snap.stashes.iter().enumerate() {
                    let meta = format!(
                        "{} · {} · {} · {} file{}",
                        s.reference,
                        if s.branch.is_empty() {
                            "—"
                        } else {
                            &s.branch
                        },
                        ui::relative_time(s.time),
                        s.files,
                        if s.files == 1 { "" } else { "s" }
                    );
                    items = items.child(self.stash_item(i, s.message.clone(), meta, cx));
                }
            }
            StashMode::Shelf => {
                if self.snap.shelves.is_empty() {
                    items = items.child(
                        div()
                            .p(px(12.))
                            .text_color(theme::text_muted())
                            .child("Nothing shelved"),
                    );
                }
                for (i, s) in self.snap.shelves.iter().enumerate() {
                    let n = s.meta.files.len();
                    let meta = format!(
                        "{} · {} · {n} file{}",
                        s.meta.branch,
                        ui::relative_time(s.meta.time),
                        if n == 1 { "" } else { "s" }
                    );
                    items = items.child(self.stash_item(i, s.meta.message.clone(), meta, cx));
                }
            }
        }

        let left = div()
            .flex()
            .flex_col()
            .w(px(340.))
            .flex_none()
            .border_r_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .p(px(12.))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        div()
                            .flex()
                            .p(px(1.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme::border_strong())
                            .child(seg(
                                "seg-stash",
                                format!("Stashes · {}", self.snap.stashes.len()),
                                mode == StashMode::Stashes,
                                StashMode::Stashes,
                                cx,
                            ))
                            .child(seg(
                                "seg-shelf",
                                format!("Shelf · {}", self.snap.shelves.len()),
                                mode == StashMode::Shelf,
                                StashMode::Shelf,
                                cx,
                            )),
                    )
                    .child(div().text_color(theme::text_muted()).child(description))
                    .child(
                        ui::button(
                            "stash-new",
                            if mode == StashMode::Stashes {
                                "Stash Changes…"
                            } else {
                                "Shelve Changes…"
                            },
                            Btn::Primary,
                        )
                        .w_full()
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.snap.status.is_empty() {
                                this.show_toast("There are no local changes.", true, cx);
                                return;
                            }
                            let act = if mode == StashMode::Stashes {
                                Act::PromptStash
                            } else {
                                Act::PromptShelve
                            };
                            this.dispatch(act, w, cx);
                        })),
                    ),
            )
            .child(items);

        let detail = self.render_stash_detail(window, cx);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(left)
            .child(detail)
            .into_any_element()
    }

    fn stash_item(
        &self,
        i: usize,
        title: String,
        meta: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = i == self.stash_sel;
        div()
            .id(("stash-item", i))
            .flex()
            .flex_col()
            .gap(px(3.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::selected()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(meta),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.stash_sel = i;
                this.stash_file_sel = 0;
                this.load_stash_detail();
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_stash_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.stash_mode;
        let (title, reference, saved_from, exists) = match mode {
            StashMode::Stashes => match self.snap.stashes.get(self.stash_sel) {
                Some(s) => (
                    s.message.clone(),
                    s.reference.clone(),
                    format!(
                        "Saved from {} · {}",
                        if s.branch.is_empty() {
                            "—"
                        } else {
                            &s.branch
                        },
                        ui::relative_time(s.time)
                    ),
                    true,
                ),
                None => (String::new(), String::new(), String::new(), false),
            },
            StashMode::Shelf => match self.snap.shelves.get(self.stash_sel) {
                Some(s) => (
                    s.meta.message.clone(),
                    "shelf".into(),
                    format!(
                        "Shelved from {} · {}",
                        s.meta.branch,
                        ui::relative_time(s.meta.time)
                    ),
                    true,
                ),
                None => (String::new(), String::new(), String::new(), false),
            },
        };
        if !exists {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(if mode == StashMode::Stashes {
                    "Select a stash"
                } else {
                    "Select a shelved change"
                })
                .into_any_element();
        }
        let r1 = reference.clone();
        let r2 = reference.clone();
        let r3 = reference.clone();
        let r4 = reference.clone();
        let sel = self.stash_sel;
        let reinstate = self.reinstate_index;

        let actions = match mode {
            StashMode::Stashes => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui::button("st-apply", "Apply", Btn::Primary).on_click(cx.listener(move |this, _, _, cx| {
                    let r = r1.clone();
                    let idx = this.reinstate_index;
                    this.run_git_then(format!("Apply {r}"), cx, move |repo| {
                        if idx { repo.run(["stash", "apply", "--index", &r]) } else { repo.run(["stash", "apply", &r]) }
                    }, Workspace::after_conflicting_op);
                })))
                .child(ui::button("st-pop", "Pop", Btn::Default).on_click(cx.listener(move |this, _, _, cx| {
                    let r = r2.clone();
                    let idx = this.reinstate_index;
                    this.run_git_then(format!("Pop {r}"), cx, move |repo| {
                        if idx { repo.run(["stash", "pop", "--index", &r]) } else { repo.run(["stash", "pop", &r]) }
                    }, Workspace::after_conflicting_op);
                })))
                .child(ui::button("st-branch", "Unstash as Branch…", Btn::Default).on_click(cx.listener(move |this, _, w, cx| {
                    this.open_input(
                        "Unstash as Branch",
                        Some(format!("Create a new branch from the commit {r3} was made on, and apply it there.")),
                        "",
                        "Create Branch",
                        InputPurpose::StashBranch { reference: r3.clone() },
                        vec![],
                        w,
                        cx,
                    );
                })))
                .child(ui::button("st-drop", "Drop", Btn::Danger).on_click(cx.listener(move |this, _, w, cx| {
                    this.open_confirm("Drop Stash", format!("Delete {r4} permanently?"), "Drop", true, ConfirmPurpose::DropStash(r4.clone()), w, cx);
                })))
                .child(
                    div()
                        .id("reinstate")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .ml(px(6.))
                        .cursor_pointer()
                        .child(ui::checkbox("reinstate-box", reinstate))
                        .child(div().text_color(theme::text_muted()).child("Reinstate index"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reinstate_index = !this.reinstate_index;
                            cx.notify();
                        })),
                ),
            StashMode::Shelf => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui::button("sh-unshelve", "Unshelve", Btn::Primary).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(e) = this.snap.shelves.get(sel).cloned() {
                        this.run_git("Unshelve", cx, move |r| r.unshelve(&e, true).map(|_| String::new()));
                    }
                })))
                .child(ui::button("sh-apply", "Apply and Keep", Btn::Default).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(e) = this.snap.shelves.get(sel).cloned() {
                        this.run_git("Apply shelf", cx, move |r| r.unshelve(&e, false).map(|_| String::new()));
                    }
                })))
                .child(ui::button("sh-delete", "Delete", Btn::Danger).on_click(cx.listener(move |this, _, w, cx| {
                    this.open_confirm("Delete Shelved Changes", "Delete this shelf permanently?", "Delete", true, ConfirmPurpose::DeleteShelf(sel), w, cx);
                }))),
        };

        let header = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(16.))
            .py(px(14.))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(mode == StashMode::Stashes, |d| {
                        d.child(
                            div()
                                .font_family(theme::MONO_FONT)
                                .text_size(px(12.))
                                .text_color(theme::text_muted())
                                .child(reference.clone()),
                        )
                    }),
            )
            .child(div().text_color(theme::text_muted()).child(saved_from))
            .child(actions);

        let files = self.stash_files.clone();
        let file_sel = self.stash_file_sel;
        let file_list = div()
            .id("stash-files")
            .flex()
            .flex_col()
            .w(px(250.))
            .flex_none()
            .border_r_1()
            .border_color(theme::border())
            .overflow_y_scroll()
            .p(px(6.))
            .child(
                div()
                    .px(px(8.))
                    .py(px(8.))
                    .child(ui::section_label(format!("FILES · {}", files.len()))),
            )
            .children(files.iter().enumerate().map(|(i, f)| {
                div()
                    .id(("stash-file", i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .font_family(theme::MONO_FONT)
                    .text_size(px(12.5))
                    .when(i == file_sel, |d| d.bg(theme::selected()))
                    .when(i != file_sel, |d| d.hover(|s| s.bg(theme::hover())))
                    .child(
                        div()
                            .w(px(10.))
                            .text_color(ui::status_color(f.status))
                            .child(if f.status == FileStatus::Untracked {
                                "A"
                            } else {
                                f.status.letter()
                            }),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(f.path.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stash_file_sel = i;
                        this.load_stash_detail();
                        cx.notify();
                    }))
            }));

        let d = self.stash_diff.clone().unwrap_or_default();
        let _ = window;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(
                div().flex().flex_1().min_h_0().child(file_list).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(diff_view::render_diff(
                            &d,
                            true,
                            "Base",
                            "Stashed",
                            "stash-diff",
                        )),
                ),
            )
            .into_any_element()
    }
}

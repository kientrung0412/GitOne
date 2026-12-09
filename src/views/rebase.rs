//! Interactive rebase screen.

use gpui::{div, point, prelude::*, px, AnyElement, Context, MouseButton, MouseDownEvent, Window};

use crate::app::{Act, MenuItem, RebaseAction, RebasePlan, RebaseRow, Workspace};
use crate::git::{sh_quote_path, OpState};
use crate::text_input::TextInput;
use crate::theme;
use crate::ui::{self, Btn};

impl Workspace {
    pub fn build_default_rebase_plan(&mut self, cx: &mut Context<Self>) {
        let head = self.snap.head_branch.clone();
        // Prefer the main line of development (main/master), then the upstream.
        let onto = self
            .snap
            .default_branch
            .clone()
            .filter(|d| Some(d) != head.as_ref())
            .or_else(|| {
                self.snap
                    .upstream
                    .clone()
                    .filter(|u| Some(u) != head.as_ref())
            });
        match onto {
            Some(o) => self.build_rebase_plan_onto(&o, cx),
            None => {
                // Fall back to the last 10 commits of the current branch.
                let base = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.rev_parse("HEAD~10").or_else(|| r.rev_parse("HEAD~1")));
                if let Some(b) = base {
                    self.build_rebase_plan_from_base(b.clone(), b, cx);
                }
            }
        }
    }

    pub fn build_rebase_plan_onto(&mut self, onto: &str, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let Some(onto_hash) = repo.rev_parse(onto) else {
            return;
        };
        let Some(base) = repo.merge_base(onto, "HEAD") else {
            self.show_toast(
                format!("'{onto}' has no common history with HEAD"),
                true,
                cx,
            );
            return;
        };
        self.build_rebase_plan_inner(onto.to_string(), onto_hash, base, cx);
    }

    pub fn build_rebase_plan_from(&mut self, hash: &str, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        // Rebase starting at this commit: its parent is the base.
        let parent = format!("{hash}^");
        match repo.rev_parse(&parent) {
            Some(p) => self.build_rebase_plan_from_base(p.clone(), p, cx),
            None => self.show_toast("Cannot rebase the root commit from here.", true, cx),
        }
    }

    fn build_rebase_plan_from_base(
        &mut self,
        onto_hash: String,
        base: String,
        cx: &mut Context<Self>,
    ) {
        let label = onto_hash[..onto_hash.len().min(7)].to_string();
        self.build_rebase_plan_inner(label, onto_hash, base, cx);
    }

    fn build_rebase_plan_inner(
        &mut self,
        onto: String,
        onto_hash: String,
        base: String,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let commits = match repo.commits_between(&base, "HEAD") {
            Ok(c) => c,
            Err(e) => {
                self.show_toast(e.to_string(), true, cx);
                return;
            }
        };
        let rows = commits
            .into_iter()
            .map(|c| {
                let subject = c.subject.clone();
                let message = cx.new(|cx| {
                    let mut t = TextInput::new(cx, "Commit message", false).small();
                    t.set_text(subject, cx);
                    t
                });
                RebaseRow {
                    action: RebaseAction::Pick,
                    commit: c,
                    message,
                }
            })
            .collect();
        self.rebase = Some(RebasePlan {
            onto,
            onto_hash,
            base,
            rows,
            selected: 0,
        });
        cx.notify();
    }

    fn rebase_set_selected_action(
        &mut self,
        a: RebaseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(plan) = &self.rebase {
            let i = plan.selected;
            self.dispatch(Act::SetRebaseAction(i, a), window, cx);
        }
    }

    fn rebase_move(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(plan) = &mut self.rebase {
            let i = plan.selected as i32;
            let j = i + delta;
            if j < 0 || j as usize >= plan.rows.len() {
                return;
            }
            plan.rows.swap(i as usize, j as usize);
            plan.selected = j as usize;
            cx.notify();
        }
    }

    fn start_rebase(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = &self.rebase else { return };
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if plan.rows.is_empty() {
            return;
        }
        if matches!(
            plan.rows[0].action,
            RebaseAction::Squash | RebaseAction::Fixup
        ) {
            self.show_toast("The first commit cannot be squashed or fixed up: there is no commit above it to join.", true, cx);
            return;
        }
        if !self
            .snap
            .status
            .iter()
            .all(|f| f.status == crate::git::FileStatus::Untracked)
        {
            self.show_toast(
                "You have local changes. Commit, stash or shelve them before rebasing.",
                true,
                cx,
            );
            return;
        }
        let msg_dir = repo.git_dir.join("gitone").join("msg");
        let _ = std::fs::remove_dir_all(&msg_dir);
        let _ = std::fs::create_dir_all(&msg_dir);
        let mut todo = String::new();
        for (i, row) in plan.rows.iter().enumerate() {
            let h = &row.commit.hash;
            match row.action {
                RebaseAction::Pick => todo.push_str(&format!("pick {h}\n")),
                RebaseAction::Edit => todo.push_str(&format!("edit {h}\n")),
                RebaseAction::Squash => todo.push_str(&format!("squash {h}\n")),
                RebaseAction::Fixup => todo.push_str(&format!("fixup {h}\n")),
                RebaseAction::Drop => todo.push_str(&format!("drop {h}\n")),
                RebaseAction::Reword => {
                    let subject = row.message.read(cx).text();
                    let full = repo.commit_message(h).unwrap_or_default();
                    let body: String = full.splitn(2, '\n').nth(1).unwrap_or_default().to_string();
                    let msg = if body.trim().is_empty() {
                        subject
                    } else {
                        format!("{subject}\n{body}")
                    };
                    let file = msg_dir.join(format!("{i}.txt"));
                    let _ = std::fs::write(&file, msg);
                    todo.push_str(&format!("pick {h}\n"));
                    todo.push_str(&format!(
                        "exec git commit --amend --allow-empty --only -F {}\n",
                        sh_quote_path(&file)
                    ));
                }
            }
        }
        let onto = plan.onto_hash.clone();
        let base = plan.base.clone();
        self.run_git_then(
            "Interactive rebase",
            cx,
            move |r| r.rebase_interactive(&onto, &base, &todo),
            |this, res, cx| {
                this.rebase = None;
                Workspace::after_conflicting_op(this, res, cx);
            },
        );
    }

    pub fn render_rebase(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let op = self.snap.op();
        if op == OpState::Rebasing {
            return self.render_rebase_in_progress(cx);
        }
        let Some(plan) = &self.rebase else {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_color(theme::text_muted())
                .child("Nothing to rebase.")
                .child(
                    ui::button("pick-base", "Choose a branch to rebase onto…", Btn::Default)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let items = this.rebase_onto_items();
                                this.open_menu(ev.position, items, cx);
                            }),
                        ),
                )
                .into_any_element();
        };
        let current = self.snap.current();
        let n = plan.rows.len();
        let selected = plan.selected;
        let short_onto = plan.onto_hash[..plan.onto_hash.len().min(7)].to_string();
        let onto_label = plan.onto.clone();

        let action_btn = |id: &'static str, a: RebaseAction, cx: &mut Context<Self>| {
            let active = plan
                .rows
                .get(selected)
                .map(|r| r.action == a)
                .unwrap_or(false);
            let label = match a {
                RebaseAction::Pick => "Pick",
                RebaseAction::Reword => "Reword",
                RebaseAction::Edit => "Edit",
                RebaseAction::Squash => "Squash",
                RebaseAction::Fixup => "Fixup",
                RebaseAction::Drop => "Drop",
            };
            ui::button(id, label, Btn::Default)
                .text_color(a.color())
                .when(active, |b| b.bg(theme::active_tab()))
                .on_click(
                    cx.listener(move |this, _, w, cx| this.rebase_set_selected_action(a, w, cx)),
                )
        };

        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(46.))
            .px(px(16.))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Interactive Rebase"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(theme::text_muted())
                    .child(format!("{n} commit{} of", if n == 1 { "" } else { "s" }))
                    .child(
                        div()
                            .text_color(theme::green())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(current.clone()),
                    )
                    .child("onto")
                    .child(
                        div()
                            .id("rebase-onto")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .text_color(theme::blue())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(onto_label)
                            .child(ui::icon("icons/chevron-down.svg", 9., theme::blue()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let items = this.rebase_onto_items();
                                    this.open_menu(
                                        point(ev.position.x - px(10.), ev.position.y + px(12.)),
                                        items,
                                        cx,
                                    );
                                }),
                            ),
                    )
                    .child(
                        div()
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.5))
                            .child(short_onto),
                    ),
            );

        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .border_b_1()
            .border_color(theme::border())
            .child(action_btn("ra-pick", RebaseAction::Pick, cx))
            .child(action_btn("ra-edit", RebaseAction::Edit, cx))
            .child(action_btn("ra-reword", RebaseAction::Reword, cx))
            .child(action_btn("ra-squash", RebaseAction::Squash, cx))
            .child(action_btn("ra-fixup", RebaseAction::Fixup, cx))
            .child(action_btn("ra-drop", RebaseAction::Drop, cx))
            .child(div().w(px(1.)).h(px(20.)).mx(px(4.)).bg(theme::border()))
            .child(
                ui::button("ra-up", "↑ Move Up", Btn::Default)
                    .on_click(cx.listener(|this, _, _, cx| this.rebase_move(-1, cx))),
            )
            .child(
                ui::button("ra-down", "↓ Move Down", Btn::Default)
                    .on_click(cx.listener(|this, _, _, cx| this.rebase_move(1, cx))),
            )
            .child(div().flex_1())
            .child(
                ui::button("ra-reset", "Reset", Btn::Default)
                    .text_color(theme::text_muted())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(plan) = &mut this.rebase {
                            let onto = plan.onto.clone();
                            let oh = plan.onto_hash.clone();
                            let base = plan.base.clone();
                            this.build_rebase_plan_inner(onto, oh, base, cx);
                        }
                    })),
            );

        let col_header = div()
            .flex()
            .items_center()
            .h(px(28.))
            .px(px(12.))
            .border_b_1()
            .border_color(theme::border())
            .text_size(px(11.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::text_muted())
            .child(div().w(px(26.)))
            .child(div().w(px(130.)).child("ACTION"))
            .child(div().w(px(100.)).child("HASH"))
            .child(div().flex_1().child("MESSAGE"))
            .child(div().w(px(110.)).child("AUTHOR"));

        let mut table = div()
            .id("rebase-rows")
            .flex()
            .flex_col()
            .overflow_y_scroll();
        for (i, row) in plan.rows.iter().enumerate() {
            let a = row.action;
            let is_sel = i == selected;
            let joined = matches!(a, RebaseAction::Squash | RebaseAction::Fixup);
            let message: AnyElement = if a == RebaseAction::Reword {
                div()
                    .flex_1()
                    .pr(px(10.))
                    .child(row.message.clone())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_1()
                    .gap(px(8.))
                    .items_center()
                    .when(joined, |d| {
                        d.child(div().text_color(theme::purple()).child("↳"))
                    })
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .when(a == RebaseAction::Drop, |d| {
                                d.line_through().text_color(theme::text_faint())
                            })
                            .child(row.commit.subject.clone()),
                    )
                    .into_any_element()
            };
            table = table.child(
                div()
                    .id(("rebase-row", i))
                    .flex()
                    .items_center()
                    .h(px(41.))
                    .px(px(12.))
                    .border_b_1()
                    .border_color(theme::border())
                    .cursor_pointer()
                    .when(is_sel, |d| d.bg(theme::selected()))
                    .when(!is_sel, |d| d.hover(|s| s.bg(theme::hover())))
                    .child(
                        div()
                            .w(px(26.))
                            .text_color(theme::text_muted())
                            .child((i + 1).to_string()),
                    )
                    .child(
                        div().w(px(130.)).child(
                            div()
                                .id(("rebase-action", i))
                                .flex()
                                .items_center()
                                .justify_between()
                                .w(px(118.))
                                .h(px(28.))
                                .px(px(10.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(theme::border_strong())
                                .bg(theme::panel())
                                .text_color(a.color())
                                .child(a.name())
                                .child(ui::icon("icons/chevron-down.svg", 10., theme::text()))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(plan) = &mut this.rebase {
                                            plan.selected = i;
                                        }
                                        let items = RebaseAction::ALL
                                            .iter()
                                            .map(|act| {
                                                MenuItem::new(
                                                    act.name(),
                                                    Act::SetRebaseAction(i, *act),
                                                )
                                                .checked(*act == a)
                                            })
                                            .collect();
                                        this.open_menu(
                                            point(ev.position.x - px(40.), ev.position.y + px(12.)),
                                            items,
                                            cx,
                                        );
                                    }),
                                ),
                        ),
                    )
                    .child(
                        div()
                            .w(px(100.))
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.5))
                            .text_color(theme::text_muted())
                            .child(row.commit.short().to_string()),
                    )
                    .child(message)
                    .child(
                        div()
                            .w(px(110.))
                            .text_color(theme::text_muted())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(row.commit.author.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(plan) = &mut this.rebase {
                            plan.selected = i;
                        }
                        cx.notify();
                    })),
            );
        }
        if plan.rows.is_empty() {
            table = table.child(
                div()
                    .p(px(16.))
                    .text_color(theme::text_muted())
                    .child(format!(
                        "{current} has no commits that are not already in {}.",
                        plan.onto
                    )),
            );
        }

        let help = div()
            .px(px(16.))
            .py(px(12.))
            .text_color(theme::text_muted())
            .line_height(px(21.))
            .child("Commits are applied from top to bottom. Squash joins a commit into the one above it and keeps both messages; Fixup does the same but drops its message. Reword lets you type a new message right in the row. Edit stops so you can amend the commit.");

        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(toolbar)
            .child(col_header)
            .child(table)
            .child(help);

        // ------- result preview
        struct Card {
            title: String,
            notes: Vec<String>,
            edit: bool,
        }
        let mut cards: Vec<Card> = Vec::new();
        for row in &plan.rows {
            let subject = if row.action == RebaseAction::Reword {
                row.message.read(cx).text()
            } else {
                row.commit.subject.clone()
            };
            match row.action {
                RebaseAction::Drop => {}
                RebaseAction::Squash => {
                    if let Some(c) = cards.last_mut() {
                        c.notes.push(format!("+ squashed: {subject}"));
                    } else {
                        cards.push(Card {
                            title: subject,
                            notes: vec![],
                            edit: false,
                        });
                    }
                }
                RebaseAction::Fixup => {
                    if let Some(c) = cards.last_mut() {
                        c.notes
                            .push(format!("+ fixup (message dropped): {subject}"));
                    } else {
                        cards.push(Card {
                            title: subject,
                            notes: vec![],
                            edit: false,
                        });
                    }
                }
                _ => cards.push(Card {
                    title: subject,
                    notes: vec![],
                    edit: row.action == RebaseAction::Edit,
                }),
            }
        }
        let base_subject = self
            .snap
            .commits
            .iter()
            .find(|c| c.hash == plan.onto_hash)
            .map(|c| c.subject.clone())
            .unwrap_or_default();
        let right = div()
            .flex()
            .flex_col()
            .w(px(340.))
            .flex_none()
            .border_l_1()
            .border_color(theme::border())
            .p(px(16.))
            .child(ui::section_label(format!(
                "RESULT · {} → {} COMMITS",
                n,
                cards.len()
            )))
            .child(
                div()
                    .id("rebase-result")
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .mt(px(10.))
                    .overflow_y_scroll()
                    .children(cards.into_iter().map(|c| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .px(px(12.))
                            .py(px(10.))
                            .rounded(px(6.))
                            .bg(theme::panel())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(div().size(px(8.)).flex_none().rounded_full().bg(
                                        if c.edit {
                                            theme::yellow()
                                        } else {
                                            theme::green()
                                        },
                                    ))
                                    .child(
                                        div().overflow_hidden().whitespace_nowrap().child(c.title),
                                    )
                                    .when(c.edit, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme::yellow())
                                                .child("stops for edit"),
                                        )
                                    }),
                            )
                            .children(c.notes.into_iter().map(|nt| {
                                div()
                                    .pl(px(18.))
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(nt)
                            }))
                    })),
            )
            .child(
                div()
                    .mt(px(14.))
                    .text_color(theme::text_muted())
                    .line_height(px(20.))
                    .child(format!(
                        "Base: {} {} · {}",
                        plan.onto,
                        &plan.onto_hash[..plan.onto_hash.len().min(7)],
                        base_subject
                    )),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button("rb-cancel", "Cancel", Btn::Default).on_click(cx.listener(
                            |this, _, w, cx| {
                                this.rebase = None;
                                this.switch_tab(crate::app::Tab::Log, w, cx);
                            },
                        )),
                    )
                    .child(
                        ui::disabled(
                            ui::button("rb-start", "Start Rebasing", Btn::Primary),
                            n == 0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.start_rebase(cx))),
                    ),
            );

        let _ = window;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(div().flex().flex_1().min_h_0().child(left).child(right))
            .into_any_element()
    }

    fn rebase_onto_items(&self) -> Vec<MenuItem> {
        let mut items = vec![MenuItem::header("REBASE ONTO")];
        let head = self.snap.head_branch.clone();
        for b in &self.snap.branches.local {
            if Some(&b.name) == head.as_ref() {
                continue;
            }
            items.push(MenuItem::new(
                b.name.clone(),
                Act::SetRebaseOnto(b.name.clone()),
            ));
        }
        for b in self.snap.branches.remote.iter().take(30) {
            items.push(MenuItem::new(
                b.name.clone(),
                Act::SetRebaseOnto(b.name.clone()),
            ));
        }
        items
    }

    fn render_rebase_in_progress(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let conflicts = self.snap.conflicts.len();
        let onto = self.snap.rebase_onto.clone().unwrap_or_default();
        let head = self.snap.rebase_head.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Rebase in progress"))
            .child(div().text_color(theme::text_muted()).child(format!("Rebasing {head} onto {onto}.")))
            .child(div().text_color(if conflicts > 0 { theme::orange() } else { theme::text_muted() }).child(if conflicts > 0 {
                format!("{conflicts} file{} with conflicts. Resolve them in the Conflicts tab.", if conflicts == 1 { "" } else { "s" })
            } else {
                "Paused (edit stop or resolved conflicts). Amend the commit if needed, then continue.".to_string()
            }))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .when(conflicts > 0, |d| {
                        d.child(ui::button("rb-go-conf", "Open Conflicts", Btn::Default).on_click(cx.listener(|this, _, w, cx| this.switch_tab(crate::app::Tab::Conflicts, w, cx))))
                    })
                    .child(ui::disabled(ui::button("rb-continue", "Continue", Btn::Primary), conflicts > 0).on_click(cx.listener(move |this, _, _, cx| {
                        if conflicts == 0 {
                            this.continue_operation(cx);
                        }
                    })))
                    .child(ui::button("rb-skip", "Skip Commit", Btn::Default).on_click(cx.listener(|this, _, _, cx| {
                        this.run_git_then("Skip commit", cx, |r| r.run_env(["rebase", "--skip"], &[("GIT_EDITOR", "true".into())]), Workspace::after_conflicting_op);
                    })))
                    .child(ui::button("rb-abort", "Abort Rebase", Btn::Danger).on_click(cx.listener(|this, _, _, cx| this.abort_operation(cx)))),
            )
            .into_any_element()
    }
}

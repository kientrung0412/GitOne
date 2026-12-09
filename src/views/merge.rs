//! Merge branches screen.

use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, Context, MouseButton, MouseDownEvent,
    PathBuilder, Window,
};

use crate::app::{Act, MenuItem, MergePreview, Workspace};
use crate::theme;
use crate::ui::{self, Btn};

impl Workspace {
    pub fn load_merge_preview(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let Some(branch) = self.merge_branch.clone() else {
            self.merge_preview = None;
            return;
        };
        let current = self.snap.current();
        if self.merge_msg_auto {
            let msg = format!("Merge branch '{branch}' into {current}");
            self.merge_msg.update(cx, |i, cx| i.set_text(msg, cx));
            self.merge_msg_auto = true;
        }
        let Some(head) = self.snap.head_hash.clone() else {
            self.merge_preview = None;
            return;
        };
        let text = repo
            .run([
                "log",
                "--format=%h\u{1f}%s",
                "-n",
                "8",
                &format!("HEAD..{branch}"),
            ])
            .unwrap_or_default();
        let commits: Vec<(String, String)> = text
            .lines()
            .filter_map(|l| {
                l.split_once('\u{1f}')
                    .map(|(a, b)| (a.to_string(), b.to_string()))
            })
            .collect();
        let total = repo
            .run(["rev-list", "--count", &format!("HEAD..{branch}")])
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(commits.len());
        let mb = repo.merge_base("HEAD", &branch);
        let can_ff = mb.as_deref() == Some(head.as_str());
        let mut overlap = Vec::new();
        if let Some(mb) = &mb {
            let ours: std::collections::HashSet<String> = repo
                .run(["diff", "--name-only", mb, "HEAD"])
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect();
            for l in repo
                .run(["diff", "--name-only", mb, &branch])
                .unwrap_or_default()
                .lines()
            {
                if ours.contains(l) {
                    overlap.push(l.to_string());
                }
            }
        }
        self.merge_preview = Some(MergePreview {
            branch,
            commits,
            total,
            can_ff,
            up_to_date: total == 0,
            overlap,
        });
        cx.notify();
    }

    fn do_merge(&mut self, cx: &mut Context<Self>) {
        let Some(branch) = self.merge_branch.clone() else {
            return;
        };
        let o = self.merge_opts.clone();
        let msg = self.merge_msg.read(cx).text();
        self.run_git_then(
            format!("Merge {branch}"),
            cx,
            move |r| {
                let mut args: Vec<String> = vec!["merge".into()];
                if o.no_ff {
                    args.push("--no-ff".into());
                }
                if o.ff_only {
                    args.push("--ff-only".into());
                }
                if o.squash {
                    args.push("--squash".into());
                }
                if o.no_commit {
                    args.push("--no-commit".into());
                }
                if o.no_verify {
                    args.push("--no-verify".into());
                }
                if !o.squash && !msg.trim().is_empty() {
                    args.push("-m".into());
                    args.push(msg.trim().to_string());
                }
                args.push(branch.clone());
                r.run(&args)
            },
            |this, res, cx| {
                Workspace::after_conflicting_op(this, res, cx);
                if res.is_ok() {
                    this.merge_msg_auto = true;
                }
            },
        );
    }

    pub fn render_merge(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.snap.current();
        let branch = self.merge_branch.clone();
        let o = self.merge_opts.clone();

        let chip = |id: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(px(12.))
                .h(px(28.))
                .flex()
                .items_center()
                .rounded(px(14.))
                .border_1()
                .border_color(if on {
                    theme::accent()
                } else {
                    theme::border_strong()
                })
                .when(on, |d| d.bg(theme::selected()))
                .font_family(theme::MONO_FONT)
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let m = &mut this.merge_opts;
                    match id {
                        "o-noff" => {
                            m.no_ff = !m.no_ff;
                            if m.no_ff {
                                m.ff_only = false;
                                m.squash = false;
                            }
                        }
                        "o-ffonly" => {
                            m.ff_only = !m.ff_only;
                            if m.ff_only {
                                m.no_ff = false;
                                m.squash = false;
                            }
                        }
                        "o-squash" => {
                            m.squash = !m.squash;
                            if m.squash {
                                m.no_ff = false;
                                m.ff_only = false;
                            }
                        }
                        "o-nocommit" => m.no_commit = !m.no_commit,
                        _ => m.no_verify = !m.no_verify,
                    }
                    cx.notify();
                }))
        };

        let mut desc: Vec<&str> = Vec::new();
        if o.no_ff {
            desc.push("--no-ff: Always create a merge commit");
        }
        if o.ff_only {
            desc.push("--ff-only: Only fast-forward; refuse if a merge commit would be needed");
        }
        if o.squash {
            desc.push("--squash: Stage all changes as one commit, without merge history");
        }
        if o.no_commit {
            desc.push("--no-commit: Merge, but stop before committing");
        }
        if o.no_verify {
            desc.push("--no-verify: Skip pre-merge and commit-msg hooks");
        }
        if desc.is_empty() {
            desc.push("Fast-forward when possible, otherwise create a merge commit");
        }

        let form = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(px(520.))
            .flex_none()
            .p(px(24.))
            .border_r_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Merge into")
                    .child(div().text_color(theme::green()).child(current.clone())),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_color(theme::text_muted())
                    .child("Branch to merge"),
            )
            .child(
                div()
                    .id("merge-branch")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme::border_strong())
                    .bg(theme::input_bg())
                    .cursor_pointer()
                    .child(branch.clone().unwrap_or_else(|| "Choose a branch…".into()))
                    .child(ui::icon("icons/chevron-down.svg", 11., theme::text()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let head = this.snap.head_branch.clone();
                            let mut items = vec![MenuItem::header("LOCAL")];
                            for b in &this.snap.branches.local {
                                if Some(&b.name) == head.as_ref() {
                                    continue;
                                }
                                items.push(
                                    MenuItem::new(
                                        b.name.clone(),
                                        Act::SetMergeBranch(b.name.clone()),
                                    )
                                    .checked(this.merge_branch.as_ref() == Some(&b.name)),
                                );
                            }
                            if !this.snap.branches.remote.is_empty() {
                                items.push(MenuItem::header("REMOTE"));
                                for b in this.snap.branches.remote.iter().take(40) {
                                    items.push(
                                        MenuItem::new(
                                            b.name.clone(),
                                            Act::SetMergeBranch(b.name.clone()),
                                        )
                                        .checked(this.merge_branch.as_ref() == Some(&b.name)),
                                    );
                                }
                            }
                            let mut pos = ev.position;
                            pos = point(pos.x - px(200.), pos.y + px(16.));
                            this.open_menu(pos, items, cx);
                            if let Some(m) = &mut this.menu {
                                m.min_width = 470.;
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .mt(px(12.))
                    .text_color(theme::text_muted())
                    .child("Options"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(chip("o-noff", "--no-ff", o.no_ff, cx))
                    .child(chip("o-ffonly", "--ff-only", o.ff_only, cx))
                    .child(chip("o-squash", "--squash", o.squash, cx))
                    .child(chip("o-nocommit", "--no-commit", o.no_commit, cx))
                    .child(chip("o-noverify", "--no-verify", o.no_verify, cx)),
            )
            .children(desc.into_iter().map(|d| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(d)
            }))
            .child(
                div()
                    .mt(px(12.))
                    .text_color(theme::text_muted())
                    .child("Commit message"),
            )
            .child(div().h(px(96.)).flex().child(self.merge_msg.clone()))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(if o.squash {
                        "Not used with --squash: commit the staged result yourself."
                    } else {
                        "Used for the merge commit."
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .mt(px(12.))
                    .child(ui::button("merge-cancel", "Cancel", Btn::Default).on_click(
                        cx.listener(|this, _, w, cx| this.switch_tab(crate::app::Tab::Log, w, cx)),
                    ))
                    .child(
                        ui::disabled(
                            ui::button("merge-go", "Merge", Btn::Primary).px(px(18.)),
                            branch.is_none(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.do_merge(cx))),
                    ),
            );

        // preview
        let p = self.merge_preview.clone();
        let mut preview = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .flex_1()
            .min_w_0()
            .p(px(24.))
            .child(ui::section_label("PREVIEW"));
        match p {
            None => {
                preview = preview.child(
                    div()
                        .text_color(theme::text_muted())
                        .child("Choose a branch to see what the merge will do."),
                )
            }
            Some(p) if p.up_to_date => {
                preview = preview
                    .child(div().child(format!(
                        "{current} already contains every commit from {}.",
                        p.branch
                    )))
                    .child(
                        div()
                            .px(px(14.))
                            .py(px(12.))
                            .rounded(px(8.))
                            .bg(theme::ok_bg())
                            .child("Already up to date — nothing to merge."),
                    );
            }
            Some(p) => {
                let creates_commit = !(p.can_ff && !o.no_ff) && !o.squash;
                let result_text = if o.squash {
                    format!("All changes from {} are staged on {current}; you commit them as one commit.", p.branch)
                } else if p.can_ff && !o.no_ff {
                    format!(
                        "{current} fast-forwards to {}. No merge commit is created.",
                        p.branch
                    )
                } else if o.ff_only {
                    "A fast-forward is not possible; the merge will be refused.".to_string()
                } else {
                    format!("A new merge commit joins {} into {current}.", p.branch)
                };
                preview = preview
                    .child(div().child(format!(
                        "{} commit{} from {} {} not in {current} yet",
                        p.total,
                        if p.total == 1 { "" } else { "s" },
                        p.branch,
                        if p.total == 1 { "is" } else { "are" }
                    )))
                    .children(p.commits.iter().map(|(h, s)| {
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(div().font_family(theme::MONO_FONT).text_size(px(12.)).text_color(theme::text_muted()).child(h.clone()))
                            .child(div().whitespace_nowrap().overflow_hidden().child(s.clone()))
                    }))
                    .when(p.total > p.commits.len(), |d| d.child(div().text_color(theme::text_muted()).child(format!("… and {} more", p.total - p.commits.len()))))
                    .child(div().mt(px(6.)).text_color(theme::text_muted()).child("Result"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(18.))
                            .px(px(18.))
                            .py(px(16.))
                            .rounded(px(8.))
                            .bg(theme::panel())
                            .child(
                                canvas(|_, _, _| {}, move |b, _, window, _| {
                                    let y1 = b.top() + px(10.);
                                    let y2 = b.top() + px(32.);
                                    let x = |v: f32| b.left() + px(v);
                                    let blue = theme::blue();
                                    let green = theme::green();
                                    let mut l1 = PathBuilder::stroke(px(1.8));
                                    l1.move_to(point(x(0.), y1));
                                    l1.line_to(point(x(46.), y1));
                                    if creates_commit {
                                        l1.cubic_bezier_to(point(x(78.), y2), point(x(62.), y1), point(x(64.), y2));
                                    }
                                    if let Ok(p) = l1.build() {
                                        window.paint_path(p, blue);
                                    }
                                    let mut l2 = PathBuilder::stroke(px(1.8));
                                    l2.move_to(point(x(0.), y2));
                                    l2.line_to(point(x(92.), y2));
                                    if let Ok(p) = l2.build() {
                                        window.paint_path(p, green);
                                    }
                                    for (cxv, cy, col, r) in [(22., y1, blue, 3.5), (46., y1, blue, 3.5), (20., y2, green, 3.5), (78., y2, green, 5.)] {
                                        let c = point(x(cxv), cy);
                                        let r = px(r);
                                        let mut pb = PathBuilder::fill();
                                        pb.move_to(point(c.x + r, c.y));
                                        pb.arc_to(point(r, r), px(0.), false, false, point(c.x - r, c.y));
                                        pb.arc_to(point(r, r), px(0.), false, false, point(c.x + r, c.y));
                                        pb.close();
                                        if let Ok(p) = pb.build() {
                                            window.paint_path(p, col);
                                        }
                                    }
                                })
                                .w(px(96.))
                                .h(px(42.))
                                .flex_none(),
                            )
                            .child(div().flex_1().min_w_0().child(result_text)),
                    )
                    .child(if p.overlap.is_empty() {
                        div()
                            .flex()
                            .gap(px(10.))
                            .px(px(14.))
                            .py(px(12.))
                            .rounded(px(8.))
                            .bg(theme::ok_bg())
                            .child(div().mt(px(5.)).size(px(8.)).flex_none().rounded_full().bg(theme::green()))
                            .child(div().flex_1().min_w_0().child("No file was changed on both sides. The merge should apply cleanly."))
                    } else {
                        let names: Vec<String> = p.overlap.iter().take(6).map(|f| ui::split_path(f).0).collect();
                        let more = if p.overlap.len() > 6 { format!(" and {} more", p.overlap.len() - 6) } else { String::new() };
                        div()
                            .flex()
                            .gap(px(10.))
                            .px(px(14.))
                            .py(px(12.))
                            .rounded(px(8.))
                            .bg(theme::warn_bg())
                            .child(div().mt(px(5.)).size(px(8.)).flex_none().rounded_full().bg(theme::orange()))
                            .child(div().flex_1().min_w_0().child(format!(
                                "{} file{} changed on both sides and may conflict: {}{more}.",
                                p.overlap.len(),
                                if p.overlap.len() == 1 { "" } else { "s" },
                                names.join(", ")
                            )))
                    });
            }
        }
        let preview = preview.bg(theme::panel_alt());

        div()
            .flex()
            .flex_1()
            .justify_center()
            .items_start()
            .pt(px(40.))
            .bg(c_overlay())
            .child(
                div()
                    .flex()
                    .w(px(980.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(theme::border_strong())
                    .bg(theme::panel())
                    .shadow_lg()
                    .overflow_hidden()
                    .child(form)
                    .child(preview),
            )
            .into_any_element()
    }
}

fn c_overlay() -> gpui::Hsla {
    gpui::rgb(0x18191b).into()
}

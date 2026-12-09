//! Three-way conflict resolution screen.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, Hsla, SharedString, Window};

use crate::app::{ConfirmPurpose, Workspace};
use crate::conflict::{ConflictDoc, Resolution, Segment};
use crate::git::OpState;
use crate::theme;
use crate::ui::{self, Btn};

const ROW_H: f32 = 24.;

#[derive(Clone)]
enum Cell {
    Line {
        no: usize,
        text: String,
        bg: Option<Hsla>,
        dim: bool,
    },
    Filler {
        bg: Option<Hsla>,
    },
    Unresolved {
        block: usize,
    },
    Arrow {
        no: usize,
        text: String,
        block: usize,
        ours: bool,
    },
}

impl Workspace {
    pub fn load_conflict_doc(&mut self) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let Some(path) = self.conflict_sel.clone() else {
            self.conflict_doc = None;
            return;
        };
        let ours = repo.conflict_stage(2, &path);
        let base = repo.conflict_stage(1, &path);
        let theirs = repo.conflict_stage(3, &path);
        let text = match (ours, theirs) {
            (Some(o), Some(t)) => {
                // Recompute a clean diff3 merge from the index stages so manual
                // edits to the working file don't confuse the parser.
                let dir = repo.git_dir.join("gitone").join("tmp");
                let _ = std::fs::create_dir_all(&dir);
                let (po, pb, pt) = (dir.join("ours"), dir.join("base"), dir.join("theirs"));
                let ok = std::fs::write(&po, o).is_ok()
                    && std::fs::write(&pb, base.unwrap_or_default()).is_ok()
                    && std::fs::write(&pt, t).is_ok();
                let merged = if ok {
                    repo.run_raw([
                        "merge-file",
                        "-p",
                        "--diff3",
                        "-L",
                        "ours",
                        "-L",
                        "base",
                        "-L",
                        "theirs",
                        &po.to_string_lossy(),
                        &pb.to_string_lossy(),
                        &pt.to_string_lossy(),
                    ])
                    .ok()
                    .map(|o| o.stdout)
                } else {
                    None
                };
                let _ = std::fs::remove_dir_all(&dir);
                merged.unwrap_or_default()
            }
            _ => crate::git::read_text_lossy(&repo.root.join(&path)).unwrap_or_default(),
        };
        self.conflict_doc = Some(ConflictDoc::parse(&path, &text));
    }

    fn conflict_apply(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = &self.conflict_doc else {
            return;
        };
        if doc.unresolved() > 0 {
            self.show_toast(
                "Resolve every block first (use », « or Accept both).",
                true,
                cx,
            );
            return;
        }
        let path = doc.path.clone();
        let content = doc.render();
        self.conflict_doc = None;
        self.conflict_sel = None;
        self.run_git(format!("Resolve {path}"), cx, move |r| {
            std::fs::write(r.root.join(&path), content)?;
            r.run(["add", "--", &path])
        });
    }

    fn accept_side(&mut self, ours: bool, cx: &mut Context<Self>) {
        let Some(path) = self.conflict_sel.clone() else {
            return;
        };
        self.conflict_doc = None;
        self.conflict_sel = None;
        // During a rebase "ours" is the branch being rebased onto; keep the
        // labels the user sees (Yours = HEAD side) consistent with git's stages.
        self.run_git(
            format!(
                "Accept {} for {path}",
                if ours { "yours" } else { "theirs" }
            ),
            cx,
            move |r| {
                r.run([
                    "checkout",
                    if ours { "--ours" } else { "--theirs" },
                    "--",
                    &path,
                ])?;
                r.run(["add", "--", &path])
            },
        );
    }

    fn side_labels(&self) -> (String, String, String) {
        let op = self.snap.op();
        let head = self
            .snap
            .head_branch
            .clone()
            .unwrap_or_else(|| "HEAD".into());
        match op {
            OpState::Merging => {
                let src = self
                    .snap
                    .merge_source
                    .clone()
                    .unwrap_or_else(|| "MERGE_HEAD".into());
                (
                    head.clone(),
                    src.clone(),
                    format!("Merging {src} into {head}."),
                )
            }
            OpState::Rebasing => {
                let onto = self
                    .snap
                    .rebase_onto
                    .clone()
                    .unwrap_or_else(|| "upstream".into());
                let b = self
                    .snap
                    .rebase_head
                    .clone()
                    .unwrap_or_else(|| "your branch".into());
                (
                    onto.clone(),
                    b.clone(),
                    format!("Rebasing {b} onto {onto}."),
                )
            }
            OpState::CherryPicking => (
                head.clone(),
                "cherry-picked commit".into(),
                format!("Cherry-picking onto {head}."),
            ),
            OpState::Reverting => (
                head.clone(),
                "reverted commit".into(),
                format!("Reverting on {head}."),
            ),
            OpState::None => (
                head,
                "theirs".into(),
                "Conflicts in the working tree.".into(),
            ),
        }
    }

    pub fn render_conflicts(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let op = self.snap.op();
        let files = self.snap.conflicts.clone();
        let (yours_label, theirs_label, what) = self.side_labels();

        if files.is_empty() {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child(if op == OpState::None { "No conflicts" } else { "All conflicts resolved" }))
                .child(div().text_color(theme::text_muted()).child(if op == OpState::None {
                    "Conflicts from merges, rebases, cherry-picks and stash pops show up here.".to_string()
                } else {
                    format!("{what} Continue to finish.")
                }))
                .when(op != OpState::None, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(ui::button("op-continue", if op == OpState::Merging { "Commit Merge" } else { "Continue" }, Btn::Primary).on_click(cx.listener(|this, _, _, cx| this.continue_operation(cx))))
                            .child(ui::button("op-abort", format!("Abort {}", op_noun(op)), Btn::Danger).on_click(cx.listener(|this, _, _, cx| this.abort_operation(cx)))),
                    )
                })
                .into_any_element();
        }

        let total_left: usize = self
            .conflict_doc
            .as_ref()
            .map(|d| d.unresolved())
            .unwrap_or(0);
        let banner = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(48.))
            .px(px(14.))
            .bg(theme::warn_bg())
            .border_b_1()
            .border_color(theme::warn_border())
            .child(ui::icon("icons/warning.svg", 16., theme::orange()))
            .child(div().child(format!("{what} {} file{} with conflicts.", files.len(), if files.len() == 1 { "" } else { "s" })))
            .child(div().flex_1())
            .when(op != OpState::None, |d| {
                d.child(ui::button("abort-op", format!("Abort {}", op_noun(op)), Btn::Default).on_click(cx.listener(|this, _, w, cx| {
                    this.open_confirm(
                        "Abort",
                        "Abort the operation and restore the state before it started? Resolutions made so far are lost.",
                        "Abort",
                        true,
                        ConfirmPurpose::AbortOp,
                        w,
                        cx,
                    );
                })))
            });

        let selected = self.conflict_sel.clone();
        let doc_counts: Option<(String, usize)> = self
            .conflict_doc
            .as_ref()
            .map(|d| (d.path.clone(), d.unresolved()));
        let left = div()
            .flex()
            .flex_col()
            .w(px(200.))
            .flex_none()
            .border_r_1()
            .border_color(theme::border())
            .p(px(6.))
            .gap(px(2.))
            .child(
                div()
                    .px(px(8.))
                    .py(px(8.))
                    .child(ui::section_label("CONFLICTED FILES")),
            )
            .children(files.iter().enumerate().map(|(i, f)| {
                let (name, _) = ui::split_path(f);
                let is_sel = selected.as_deref() == Some(f.as_str());
                let sub = match &doc_counts {
                    Some((p, n)) if p == f => {
                        format!("{n} conflict{} left", if *n == 1 { "" } else { "s" })
                    }
                    _ => "conflicted".into(),
                };
                let path = f.clone();
                div()
                    .id(("conf-file", i))
                    .flex()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(is_sel, |d| d.bg(theme::selected()))
                    .when(!is_sel, |d| d.hover(|s| s.bg(theme::hover())))
                    .child(
                        div()
                            .mt(px(5.))
                            .size(px(7.))
                            .flex_none()
                            .rounded_full()
                            .bg(theme::orange()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().whitespace_nowrap().overflow_hidden().child(name))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(sub),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.conflict_sel = Some(path.clone());
                        this.load_conflict_doc();
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mt(px(10.))
                    .px(px(6.))
                    .child(
                        ui::button("accept-yours", "Accept Yours", Btn::Default)
                            .w_full()
                            .on_click(cx.listener(|this, _, _, cx| this.accept_side(true, cx))),
                    )
                    .child(
                        ui::button("accept-theirs", "Accept Theirs", Btn::Default)
                            .w_full()
                            .on_click(cx.listener(|this, _, _, cx| this.accept_side(false, cx))),
                    ),
            );

        let Some(doc) = self.conflict_doc.clone() else {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .child(banner)
                .child(
                    div().flex().flex_1().child(left).child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme::text_muted())
                            .child("Select a file"),
                    ),
                )
                .into_any_element();
        };

        // Build aligned rows for the three columns.
        let mut rows: Vec<(Cell, Cell, Cell)> = Vec::new();
        let (mut no_y, mut no_r, mut no_t) = (1usize, 1usize, 1usize);
        for (bi, seg) in doc.segments.iter().enumerate() {
            match seg {
                Segment::Common(lines) => {
                    for l in lines {
                        rows.push((
                            Cell::Line {
                                no: no_y,
                                text: l.clone(),
                                bg: None,
                                dim: false,
                            },
                            Cell::Line {
                                no: no_r,
                                text: l.clone(),
                                bg: None,
                                dim: false,
                            },
                            Cell::Line {
                                no: no_t,
                                text: l.clone(),
                                bg: None,
                                dim: false,
                            },
                        ));
                        no_y += 1;
                        no_r += 1;
                        no_t += 1;
                    }
                }
                Segment::Conflict {
                    ours,
                    theirs,
                    resolution,
                    ..
                } => {
                    let res_lines = ConflictDoc::resolved_lines(*resolution, ours, theirs);
                    let unresolved = *resolution == Resolution::Unresolved;
                    let n = ours.len().max(theirs.len()).max(if unresolved {
                        1
                    } else {
                        res_lines.len().max(1)
                    });
                    let conflict_bg = Some(theme::diff_del());
                    let taken_ours = matches!(
                        resolution,
                        Resolution::Ours | Resolution::OursThenTheirs | Resolution::TheirsThenOurs
                    );
                    let taken_theirs = matches!(
                        resolution,
                        Resolution::Theirs
                            | Resolution::OursThenTheirs
                            | Resolution::TheirsThenOurs
                    );
                    for i in 0..n {
                        let y = match ours.get(i) {
                            Some(l) if unresolved && i == 0 => Cell::Arrow {
                                no: no_y + i,
                                text: l.clone(),
                                block: bi,
                                ours: true,
                            },
                            Some(l) => Cell::Line {
                                no: no_y + i,
                                text: l.clone(),
                                bg: if unresolved {
                                    conflict_bg
                                } else if taken_ours {
                                    Some(theme::diff_chg())
                                } else {
                                    None
                                },
                                dim: !unresolved && !taken_ours,
                            },
                            None if unresolved && i == 0 => Cell::Arrow {
                                no: 0,
                                text: String::new(),
                                block: bi,
                                ours: true,
                            },
                            None => Cell::Filler {
                                bg: if unresolved {
                                    Some(theme::filler())
                                } else {
                                    None
                                },
                            },
                        };
                        let t = match theirs.get(i) {
                            Some(l) if unresolved && i == 0 => Cell::Arrow {
                                no: no_t + i,
                                text: l.clone(),
                                block: bi,
                                ours: false,
                            },
                            Some(l) => Cell::Line {
                                no: no_t + i,
                                text: l.clone(),
                                bg: if unresolved {
                                    conflict_bg
                                } else if taken_theirs {
                                    Some(theme::diff_chg())
                                } else {
                                    None
                                },
                                dim: !unresolved && !taken_theirs,
                            },
                            None if unresolved && i == 0 => Cell::Arrow {
                                no: 0,
                                text: String::new(),
                                block: bi,
                                ours: false,
                            },
                            None => Cell::Filler {
                                bg: if unresolved {
                                    Some(theme::filler())
                                } else {
                                    None
                                },
                            },
                        };
                        let r = if unresolved {
                            if i == 0 {
                                Cell::Unresolved { block: bi }
                            } else {
                                Cell::Filler {
                                    bg: Some(theme::filler()),
                                }
                            }
                        } else {
                            match res_lines.get(i) {
                                Some(l) => Cell::Line {
                                    no: no_r + i,
                                    text: l.clone(),
                                    bg: Some(theme::diff_add()),
                                    dim: false,
                                },
                                None => Cell::Filler { bg: None },
                            }
                        };
                        rows.push((y, r, t));
                    }
                    no_y += ours.len();
                    no_t += theirs.len();
                    no_r += if unresolved { 0 } else { res_lines.len() };
                }
            }
        }

        let col_head = |label: Div| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .h(px(36.))
                .px(px(10.))
                .border_b_1()
                .border_r_1()
                .border_color(theme::border())
                .child(label)
        };

        let render_cell = |cell: &Cell, column: u8, cx: &mut Context<Self>| -> AnyElement {
            let base = div()
                .flex()
                .flex_1()
                .min_w_0()
                .h(px(ROW_H))
                .items_center()
                .border_r_1()
                .border_color(theme::border())
                // Theirs keeps a gutter on the left for its « buttons.
                .when(column == 2, |d| d.pl(px(26.)));
            match cell.clone() {
                Cell::Line { no, text, bg, dim } => base
                    .when_some(bg, |d, c| d.bg(c))
                    .child(num(no))
                    .child(code(text).when(dim, |d| d.text_color(theme::text_faint())))
                    .into_any_element(),
                Cell::Filler { bg } => base.when_some(bg, |d, c| d.bg(c)).into_any_element(),
                Cell::Arrow {
                    no,
                    text,
                    block,
                    ours,
                } => {
                    let arrow = div()
                        .id(SharedString::from(format!("arrow-{column}-{block}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .bg(if ours {
                            theme::accent()
                        } else {
                            theme::orange_dark()
                        })
                        .text_color(theme::white())
                        .text_size(px(13.))
                        .child(if ours { "»" } else { "«" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(doc) = &mut this.conflict_doc {
                                doc.set(
                                    block,
                                    if ours {
                                        Resolution::Ours
                                    } else {
                                        Resolution::Theirs
                                    },
                                );
                            }
                            cx.notify();
                        }));
                    let line = if no > 0 {
                        num(no)
                    } else {
                        div().w(px(36.)).flex_none()
                    };
                    let base = base.bg(if no > 0 {
                        theme::diff_del()
                    } else {
                        theme::filler()
                    });
                    if ours {
                        base.child(line)
                            .child(code(text))
                            .child(div().px(px(3.)).child(arrow))
                            .into_any_element()
                    } else {
                        // Overlay the arrow on the gutter so the code stays aligned with the other rows.
                        base.relative()
                            .child(line)
                            .child(code(text))
                            .child(div().absolute().left(px(3.)).top(px(2.)).child(arrow))
                            .into_any_element()
                    }
                }
                Cell::Unresolved { block } => base
                    .bg(theme::diff_del())
                    .child(div().w(px(36.)).flex_none())
                    .child(
                        div()
                            .text_color(theme::red_light())
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.))
                            .child("— unresolved —"),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("both-{block}")))
                            .ml(px(10.))
                            .px(px(8.))
                            .h(px(19.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(theme::warn_border())
                            .text_size(px(11.5))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .child("Accept both")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(doc) = &mut this.conflict_doc {
                                    doc.set(block, Resolution::OursThenTheirs);
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            }
        };

        let mut col_y = div().flex().flex_col().flex_1().min_w_0();
        let mut col_r = div().flex().flex_col().flex_1().min_w_0();
        let mut col_t = div().flex().flex_col().flex_1().min_w_0();
        for (y, r, t) in &rows {
            col_y = col_y.child(render_cell(y, 0, cx));
            col_r = col_r.child(render_cell(r, 1, cx));
            col_t = col_t.child(render_cell(t, 2, cx));
        }

        let any_resolved = doc.conflict_count() > total_left;
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(44.))
                    .px(px(12.))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(div().font_family(theme::MONO_FONT).text_size(px(12.5)).child(doc.path.clone()))
                    .child(div().text_color(theme::text_muted()).child(format!("· {total_left} conflict{} left", if total_left == 1 { "" } else { "s" })))
                    .child(div().flex_1())
                    .child(ui::button("non-conflicting", "Apply non-conflicting changes", Btn::Default).on_click(cx.listener(|this, _, _, cx| {
                        let n = this.conflict_doc.as_mut().map(|d| d.apply_non_conflicting()).unwrap_or(0);
                        if n == 0 {
                            this.show_toast("Every remaining block was changed on both sides; choose a side for each.", false, cx);
                        }
                        cx.notify();
                    }))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .text_size(px(12.5))
                    .child(col_head(div().flex().gap(px(4.)).child("Yours ·").child(div().text_color(theme::blue()).font_weight(gpui::FontWeight::SEMIBOLD).child(yours_label))))
                    .child(col_head(div().child("Result")))
                    .child(col_head(div().flex().gap(px(4.)).child("Theirs ·").child(div().text_color(theme::orange()).font_weight(gpui::FontWeight::SEMIBOLD).child(theirs_label)))),
            )
            .child(
                div()
                    .id("conflict-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().flex().font_family(theme::MONO_FONT).text_size(px(12.5)).child(col_y).child(col_r).child(col_t)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(54.))
                    .px(px(12.))
                    .border_t_1()
                    .border_color(theme::border())
                    .child(div().text_color(theme::text_muted()).child("Use » or « to take a block, or Accept both."))
                    .child(div().flex_1())
                    .child(ui::disabled(ui::button("conf-reset", "Reset", Btn::Default), !any_resolved).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.conflict_doc {
                            d.reset();
                        }
                        cx.notify();
                    })))
                    .child(ui::disabled(ui::button("conf-apply", "Apply", Btn::Primary), total_left > 0).on_click(cx.listener(|this, _, _, cx| this.conflict_apply(cx)))),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(banner)
            .child(div().flex().flex_1().min_h_0().child(left).child(main))
            .into_any_element()
    }
}

fn op_noun(op: OpState) -> &'static str {
    match op {
        OpState::Merging => "Merge",
        OpState::Rebasing => "Rebase",
        OpState::CherryPicking => "Cherry-Pick",
        OpState::Reverting => "Revert",
        OpState::None => "",
    }
}

fn num(n: usize) -> Div {
    div()
        .w(px(36.))
        .flex_none()
        .flex()
        .justify_end()
        .pr(px(10.))
        .text_color(theme::text_faint())
        .child(n.to_string())
}

fn code(text: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(ui::display_line(&text))
}

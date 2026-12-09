//! Virtualized diff rendering shared by the Commit, Stash and diff dialogs.

use std::rc::Rc;

use gpui::{div, prelude::*, px, uniform_list, AnyElement, Hsla, SharedString};

use crate::diff::{FileDiff, LineKind, Side};
use crate::theme;
use crate::ui;

const ROW_H: f32 = 22.;

fn line_bg(kind: LineKind) -> Option<Hsla> {
    match kind {
        LineKind::Added => Some(theme::diff_add()),
        LineKind::Removed => Some(theme::diff_del()),
        LineKind::Changed => Some(theme::diff_chg()),
        LineKind::Filler => Some(theme::filler()),
        LineKind::Hunk => Some(theme::panel_alt()),
        LineKind::Context => None,
    }
}

fn side_cell(side: &Side, gutter_w: f32) -> impl IntoElement {
    let bg = line_bg(side.kind);
    let no = side.no.map(|n| n.to_string()).unwrap_or_default();
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .h(px(ROW_H))
        .items_center()
        .when_some(bg, |d, c| d.bg(c))
        .child(
            div()
                .w(px(gutter_w))
                .flex_none()
                .pr(px(14.))
                .flex()
                .justify_end()
                .text_color(theme::text_faint())
                .child(no),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(if side.kind == LineKind::Hunk {
                    theme::text_faint()
                } else {
                    theme::text()
                })
                .child(ui::display_line(&side.text)),
        )
}

pub fn render_diff(
    d: &FileDiff,
    unified: bool,
    left_title: &str,
    right_title: &str,
    id: &'static str,
) -> AnyElement {
    if d.binary {
        return div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_color(theme::text_muted())
            .child("Binary file — no text diff to show")
            .into_any_element();
    }
    if d.split.is_empty() {
        return div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_color(theme::text_muted())
            .child("No changes")
            .into_any_element();
    }
    let max_no = d
        .split
        .iter()
        .flat_map(|r| [r.left.no, r.right.no])
        .flatten()
        .max()
        .unwrap_or(1);
    let digits = max_no.to_string().len().max(2) as f32;
    let gutter = 22. + digits * 8.;

    let header = |l: &str, r: Option<&str>| {
        div()
            .flex()
            .flex_none()
            .h(px(30.))
            .items_center()
            .border_b_1()
            .border_color(theme::border())
            .text_size(px(11.5))
            .text_color(theme::text_muted())
            .child(
                div()
                    .flex_1()
                    .pl(px(gutter))
                    .child(SharedString::from(l.to_string())),
            )
            .when_some(r.map(|s| s.to_string()), |d, r| {
                d.child(
                    div()
                        .flex_1()
                        .pl(px(gutter))
                        .border_l_1()
                        .border_color(theme::border())
                        .child(r),
                )
            })
    };

    if unified {
        let rows = Rc::new(d.unified.clone());
        let n = rows.len();
        return div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header(&format!("{left_title} → {right_title}"), None))
            .child(
                uniform_list(id, n, move |range, _w, _cx| {
                    range
                        .map(|i| {
                            let r = &rows[i];
                            let bg = line_bg(r.kind);
                            let sign = match r.kind {
                                LineKind::Added => "+",
                                LineKind::Removed => "-",
                                _ => " ",
                            };
                            let sign_color = match r.kind {
                                LineKind::Added => theme::green(),
                                LineKind::Removed => theme::red(),
                                _ => theme::text_faint(),
                            };
                            div()
                                .w_full()
                                .flex()
                                .h(px(ROW_H))
                                .items_center()
                                .when_some(bg, |d, c| d.bg(c))
                                .child(
                                    div()
                                        .w(px(gutter - 10.))
                                        .flex_none()
                                        .flex()
                                        .justify_end()
                                        .pr(px(8.))
                                        .text_color(theme::text_faint())
                                        .child(r.old_no.map(|n| n.to_string()).unwrap_or_default()),
                                )
                                .child(
                                    div()
                                        .w(px(gutter - 10.))
                                        .flex_none()
                                        .flex()
                                        .justify_end()
                                        .pr(px(8.))
                                        .text_color(theme::text_faint())
                                        .child(r.new_no.map(|n| n.to_string()).unwrap_or_default()),
                                )
                                .child(
                                    div()
                                        .w(px(16.))
                                        .flex_none()
                                        .text_color(sign_color)
                                        .child(sign),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_color(if r.kind == LineKind::Hunk {
                                            theme::text_faint()
                                        } else {
                                            theme::text()
                                        })
                                        .child(ui::display_line(&r.text)),
                                )
                        })
                        .collect()
                })
                .flex_1()
                .font_family(theme::MONO_FONT)
                .text_size(px(12.5)),
            )
            .into_any_element();
    }

    let rows = Rc::new(d.split.clone());
    let n = rows.len();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(header(left_title, Some(right_title)))
        .child(
            uniform_list(id, n, move |range, _w, _cx| {
                range
                    .map(|i| {
                        let r = &rows[i];
                        div()
                            .w_full()
                            .flex()
                            .h(px(ROW_H))
                            .child(side_cell(&r.left, gutter))
                            .child(div().w(px(1.)).h_full().bg(theme::border()))
                            .child(side_cell(&r.right, gutter))
                    })
                    .collect()
            })
            .flex_1()
            .font_family(theme::MONO_FONT)
            .text_size(px(12.5)),
        )
        .into_any_element()
}

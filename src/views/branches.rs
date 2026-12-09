//! Branch popup (from the top bar) and the Branches page.

use gpui::{
    anchored, deferred, div, point, prelude::*, px, AnyElement, Context, MouseButton,
    MouseDownEvent, Window,
};

use crate::app::{render_menu_panel, Act, Workspace};
use crate::theme;
use crate::ui::{self, Btn};

impl Workspace {
    pub fn render_branch_popup(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let q = self.branch_search.read(cx).text().to_lowercase();
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let head = self.snap.head_branch.clone();
        let default = self.snap.default_branch.clone();
        let sub_open = self.branch_sub.as_ref().map(|(n, r, _)| (n.clone(), *r));

        let item = |id: (&'static str, usize), name: String, remote: bool, track: String, star: bool, current: bool, cx: &mut Context<Self>| {
            let open = sub_open.as_ref() == Some(&(name.clone(), remote));
            let n = name.clone();
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(8.))
                .px(px(10.))
                .h(px(30.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(open, |d| d.bg(theme::selected()))
                .when(!open, |d| d.hover(|s| s.bg(theme::hover())))
                .child(
                    div().w(px(12.)).flex().justify_center().child(if star {
                        ui::icon("icons/star.svg", 11., theme::yellow()).into_any_element()
                    } else if current {
                        div().size(px(8.)).rounded_full().bg(theme::green()).into_any_element()
                    } else {
                        ui::icon("icons/branch.svg", 11., theme::text_faint()).into_any_element()
                    }),
                )
                .child(div().flex_1().whitespace_nowrap().overflow_hidden().child(name.clone()))
                .when(!track.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(theme::text_muted()).child(track)))
                .child(ui::icon("icons/chevron-right.svg", 9., theme::text_muted()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if this.branch_sub.as_ref().map(|(a, b, _)| (a.clone(), *b)) == Some((n.clone(), remote)) {
                            this.branch_sub = None;
                        } else {
                            this.branch_sub = Some((n.clone(), remote, point(px(446.), ev.position.y - px(20.))));
                        }
                        cx.notify();
                    }),
                )
        };

        let header = |t: &'static str| div().px(px(18.)).pt(px(10.)).pb(px(4.)).child(ui::section_label(t));
        let sep = || div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(theme::border());

        let mut body = div().flex().flex_col();
        // actions
        let action = |id: &'static str, icon: &'static str, label: &'static str, act: Act, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(8.))
                .px(px(10.))
                .h(px(30.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .child(ui::icon(icon, 12., theme::blue()))
                .child(label)
                .on_click(cx.listener(move |this, _, w, cx| this.dispatch(act.clone(), w, cx)))
        };
        if q.is_empty() {
            body = body
                .child(action("bp-new", "icons/plus.svg", "New Branch…", Act::PromptNewBranch, cx))
                .child(action("bp-rev", "icons/tag.svg", "Checkout Tag or Revision…", Act::PromptCheckoutRevision, cx))
                .child(sep());
            let recent: Vec<String> = self
                .snap
                .recent
                .iter()
                .filter(|r| Some(*r) != head.as_ref() && self.snap.branches.local.iter().any(|b| &b.name == *r))
                .take(3)
                .cloned()
                .collect();
            if !recent.is_empty() {
                body = body.child(header("RECENT"));
                for (i, r) in recent.into_iter().enumerate() {
                    body = body.child(item(("bp-recent", i), r, false, String::new(), false, false, cx));
                }
                body = body.child(sep());
            }
        }
        body = body.child(header("LOCAL"));
        for (i, b) in self.snap.branches.local.iter().enumerate().filter(|(_, b)| matches(&b.name)) {
            let track = match (b.ahead, b.behind) {
                (0, 0) => String::new(),
                (a, 0) => format!("↑{a}"),
                (0, bh) => format!("↓{bh}"),
                (a, bh) => format!("↑{a} ↓{bh}"),
            };
            let star = default.as_deref() == Some(b.name.as_str());
            let current = head.as_deref() == Some(b.name.as_str());
            body = body.child(item(("bp-local", i), b.name.clone(), false, track, star, current, cx));
        }
        if !self.snap.branches.remote.is_empty() {
            let remote_name = self.snap.branches.remotes.first().cloned().unwrap_or_else(|| "origin".into());
            body = body.child(sep()).child(
                div()
                    .px(px(18.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .child(ui::section_label(format!("REMOTE · {}", remote_name.to_uppercase()))),
            );
            for (i, b) in self.snap.branches.remote.iter().enumerate().filter(|(_, b)| matches(&b.name)).take(60) {
                let star = default.as_ref().map(|d| b.name.ends_with(&format!("/{d}"))).unwrap_or(false);
                body = body.child(item(("bp-remote", i), b.name.clone(), true, String::new(), star, false, cx));
            }
        }

        let popup = div()
            .id("branch-popup")
            .w(px(380.))
            .max_h(px(620.))
            .flex()
            .flex_col()
            .bg(theme::panel())
            .border_1()
            .border_color(theme::border_strong())
            .rounded(px(10.))
            .shadow_lg()
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().p(px(8.)).child(self.branch_search.clone()))
            .child(div().id("branch-popup-scroll").flex_1().overflow_y_scroll().pb(px(8.)).child(body));

        let sub = self.branch_sub.clone().map(|(name, remote, pos)| {
            let items = self.branch_menu_items(&name, remote);
            deferred(anchored().position(pos).snap_to_window_with_margin(px(8.)).child(render_menu_panel("branch-sub", items, 320., cx))).with_priority(3)
        });

        div()
            .absolute()
            .child(deferred(anchored().position(point(px(58.), px(50.))).child(popup)).with_priority(2))
            .children(sub)
            .into_any_element()
    }

    pub fn render_branches_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let q = self.branch_page_search.read(cx).text().to_lowercase();
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let head = self.snap.head_branch.clone();
        let default = self.snap.default_branch.clone();

        let row = |id: (&'static str, usize), name: String, kind: u8, upstream: String, track: String, time: i64, current: bool, star: bool, cx: &mut Context<Self>| {
            let n = name.clone();
            let n2 = name.clone();
            let n3 = name.clone();
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(34.))
                .px(px(16.))
                .border_b_1()
                .border_color(theme::border())
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .child(
                    div().w(px(22.)).child(if star {
                        ui::icon("icons/star.svg", 11., theme::yellow()).into_any_element()
                    } else if current {
                        div().size(px(8.)).rounded_full().bg(theme::green()).into_any_element()
                    } else if kind == 2 {
                        ui::icon("icons/tag.svg", 11., theme::yellow()).into_any_element()
                    } else {
                        ui::icon("icons/branch.svg", 11., theme::text_faint()).into_any_element()
                    }),
                )
                .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().when(current, |d| d.font_weight(gpui::FontWeight::SEMIBOLD)).child(name))
                .child(div().w(px(220.)).text_color(theme::text_muted()).whitespace_nowrap().overflow_hidden().child(upstream))
                .child(div().w(px(90.)).text_color(theme::text_muted()).child(track))
                .child(div().w(px(130.)).text_color(theme::text_muted()).child(if time > 0 { ui::format_time(time) } else { String::new() }))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, w, cx| {
                    if ev.click_count() >= 2 {
                        let act = match kind {
                            0 => Act::Checkout(n.clone()),
                            1 => Act::CheckoutRemote(n.clone()),
                            _ => Act::CheckoutRevision(n.clone()),
                        };
                        this.dispatch(act, w, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let items = if kind == 2 { this.tag_menu_items(&n2) } else { this.branch_menu_items(&n2, kind == 1) };
                    this.open_menu(ev.position, items, cx);
                }))
                .child(
                    div()
                        .id(("row-menu", id.1 + kind as usize * 100000))
                        .ml(px(8.))
                        .child(ui::icon_button(("dots", id.1 + kind as usize * 100000), "icons/dots.svg"))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let items = if kind == 2 { this.tag_menu_items(&n3) } else { this.branch_menu_items(&n3, kind == 1) };
                            this.open_menu(ev.position, items, cx);
                        })),
                )
        };

        let section = |title: String| {
            div()
                .flex()
                .items_center()
                .h(px(32.))
                .px(px(16.))
                .bg(theme::panel_alt())
                .border_b_1()
                .border_color(theme::border())
                .child(ui::section_label(title))
        };

        let mut list = div().id("branches-page").flex().flex_col().flex_1().overflow_y_scroll();
        let local: Vec<_> = self.snap.branches.local.iter().filter(|b| matches(&b.name)).cloned().collect();
        list = list.child(section(format!("LOCAL · {}", local.len())));
        for (i, b) in local.iter().enumerate() {
            let track = match (b.ahead, b.behind) {
                (0, 0) => String::new(),
                (a, bh) => format!("↑{a} ↓{bh}"),
            };
            list = list.child(row(
                ("bpage-local", i),
                b.name.clone(),
                0,
                b.upstream.clone().unwrap_or_default(),
                track,
                b.time,
                head.as_ref() == Some(&b.name),
                default.as_ref() == Some(&b.name),
                cx,
            ));
        }
        let remote: Vec<_> = self.snap.branches.remote.iter().filter(|b| matches(&b.name)).cloned().collect();
        if !remote.is_empty() {
            list = list.child(section(format!("REMOTE · {}", remote.len())));
            for (i, b) in remote.iter().enumerate().take(500) {
                list = list.child(row(("bpage-remote", i), b.name.clone(), 1, String::new(), String::new(), b.time, false, false, cx));
            }
        }
        let tags: Vec<_> = self.snap.branches.tags.iter().filter(|t| matches(t)).cloned().collect();
        if !tags.is_empty() {
            list = list.child(section(format!("TAGS · {}", tags.len())));
            for (i, t) in tags.iter().enumerate().take(300) {
                list = list.child(row(("bpage-tag", i), t.clone(), 2, String::new(), String::new(), 0, false, false, cx));
            }
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(52.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Branches"))
                    .child(div().w(px(300.)).child(self.branch_page_search.clone()))
                    .child(div().flex_1())
                    .child(ui::button("bpage-new", "New Branch…", Btn::Primary).on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptNewBranch, w, cx))))
                    .child(ui::button("bpage-rev", "Checkout Tag or Revision…", Btn::Default).on_click(cx.listener(|this, _, w, cx| this.dispatch(Act::PromptCheckoutRevision, w, cx))))
                    .child(ui::button("bpage-fetch", "Fetch All", Btn::Default).on_click(cx.listener(|this, _, _, cx| this.do_fetch(cx)))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(theme::border())
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(div().w(px(22.)))
                    .child(div().flex_1().child("NAME"))
                    .child(div().w(px(220.)).child("UPSTREAM"))
                    .child(div().w(px(90.)).child("AHEAD/BEHIND"))
                    .child(div().w(px(130.)).child("LAST COMMIT"))
                    .child(div().w(px(32.))),
            )
            .child(list)
            .child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("Double-click to checkout. Right-click or ⋯ for rebase, merge, compare, push, rename and delete."),
            )
            .into_any_element()
    }
}


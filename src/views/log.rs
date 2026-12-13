//! Log & branch graph screen.

use gpui::{
    canvas, div, point, prelude::*, px, uniform_list, AnyElement, Bounds, Context, MouseButton,
    MouseDownEvent, PathBuilder, Pixels, ScrollStrategy, Window,
};

use crate::app::{Act, CommitDetail, MenuItem, Workspace};
use crate::git::{CommitInfo, RefKind};
use crate::graph::{GraphRow, Pos};
use crate::theme;
use crate::ui::{self, Btn};

const ROW_H: f32 = 28.;
const LANE_W: f32 = 16.;
const GRAPH_PAD: f32 = 14.;
/// Rows per sidebar group; the Branches tab has search for the rest.
const SIDEBAR_MAX: usize = 200;

fn more_hint(n: usize, what: &str) -> gpui::Div {
    div()
        .pl(px(24.))
        .py(px(4.))
        .text_size(px(12.))
        .text_color(theme::text_faint())
        .child(format!("+ {n} more {what} · search in Branches (Ctrl+7)"))
}

impl Workspace {
    pub fn apply_search(&mut self, cx: &mut Context<Self>) {
        let q = self.search.read(cx).text().trim().to_lowercase();
        self.log_rows = if q.is_empty() {
            (0..self.snap.commits.len()).collect()
        } else {
            self.snap
                .commits
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    c.hash.starts_with(&q)
                        || c.subject.to_lowercase().contains(&q)
                        || c.author.to_lowercase().contains(&q)
                        || c.refs.iter().any(|r| r.name.to_lowercase().contains(&q))
                })
                .map(|(i, _)| i)
                .collect()
        };
        cx.notify();
    }

    /// Load the selected commit's message and files in the background, then the
    /// branches containing it (a separate, possibly slow step on huge histories).
    pub fn load_log_detail(&mut self, cx: &mut Context<Self>) {
        let Some(hash) = self.log_sel.clone() else {
            self.log_detail = None;
            return;
        };
        if self
            .log_detail
            .as_ref()
            .map(|d| d.hash == hash)
            .unwrap_or(false)
        {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.detail_generation += 1;
        let generation = self.detail_generation;
        cx.spawn(async move |this, cx| {
            let (r, h) = (repo.clone(), hash.clone());
            let detail = cx
                .background_executor()
                .spawn(async move {
                    CommitDetail {
                        hash: h.clone(),
                        message: r.commit_message(&h).unwrap_or_default(),
                        files: r.commit_files(&h).unwrap_or_default(),
                        branches: None,
                    }
                })
                .await;
            let current = this
                .update(cx, |this, cx| {
                    if this.detail_generation != generation {
                        return false;
                    }
                    this.log_detail = Some(detail);
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !current {
                return;
            }
            let branches = cx
                .background_executor()
                .spawn(async move { repo.branches_containing(&hash) })
                .await;
            this.update(cx, |this, cx| {
                if this.detail_generation == generation {
                    if let Some(d) = &mut this.log_detail {
                        d.branches = Some(branches);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn select_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        self.log_selected = std::collections::HashSet::from([hash.clone()]);
        self.log_anchor = Some(hash.clone());
        self.focus_commit(hash, cx);
    }

    /// Shows `hash` in the detail panel without changing the selection.
    fn focus_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        self.log_sel = Some(hash);
        self.load_log_detail(cx);
        cx.notify();
    }

    fn row_of(&self, hash: &str) -> Option<usize> {
        self.log_rows
            .iter()
            .position(|&i| self.snap.commits[i].hash == hash)
    }

    /// Selects every row between the anchor and `row` (Shift+click, Shift+arrows).
    fn select_range_to(&mut self, row: usize, cx: &mut Context<Self>) {
        let anchor = self
            .log_anchor
            .as_deref()
            .and_then(|h| self.row_of(h))
            .unwrap_or(row);
        let (a, b) = if anchor <= row {
            (anchor, row)
        } else {
            (row, anchor)
        };
        self.log_selected = self.log_rows[a..=b]
            .iter()
            .map(|&i| self.snap.commits[i].hash.clone())
            .collect();
        let hash = self.snap.commits[self.log_rows[row]].hash.clone();
        self.focus_commit(hash, cx);
    }

    fn toggle_in_selection(&mut self, hash: String, cx: &mut Context<Self>) {
        if self.log_selected.contains(&hash) && self.log_selected.len() > 1 {
            self.log_selected.remove(&hash);
            if self.log_sel.as_deref() == Some(hash.as_str()) {
                if let Some(other) = self.selected_commits().into_iter().next() {
                    self.focus_commit(other, cx);
                }
            }
            cx.notify();
            return;
        }
        if let Some(cur) = self.log_sel.clone() {
            self.log_selected.insert(cur);
        }
        self.log_selected.insert(hash.clone());
        self.log_anchor = Some(hash.clone());
        self.focus_commit(hash, cx);
    }

    fn extend_log_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.log_rows.is_empty() {
            return;
        }
        if self.log_anchor.is_none() {
            self.log_anchor = self.log_sel.clone();
        }
        let cur = self
            .log_sel
            .as_deref()
            .and_then(|h| self.row_of(h))
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, self.log_rows.len() as i32 - 1) as usize;
        self.log_scroll.scroll_to_item(next, ScrollStrategy::Center);
        self.select_range_to(next, cx);
    }

    fn show_selected_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = self.log_sel.clone() {
            self.dispatch(Act::ShowCommitDiff(h, None), window, cx);
        }
    }

    fn select_all_commits(&mut self, cx: &mut Context<Self>) {
        self.log_selected = self
            .log_rows
            .iter()
            .map(|&i| self.snap.commits[i].hash.clone())
            .collect();
        cx.notify();
    }

    fn move_log_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.log_rows.is_empty() {
            return;
        }
        let cur = self
            .log_sel
            .as_ref()
            .and_then(|h| {
                self.log_rows
                    .iter()
                    .position(|&i| &self.snap.commits[i].hash == h)
            })
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, self.log_rows.len() as i32 - 1) as usize;
        let hash = self.snap.commits[self.log_rows[next]].hash.clone();
        self.log_scroll.scroll_to_item(next, ScrollStrategy::Center);
        self.select_commit(hash, cx);
    }

    pub fn render_log(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(self.render_log_sidebar(window, cx))
            .child(self.splitter("split-log-sidebar", crate::app::Split::LogSidebar, cx))
            .child(self.render_log_center(window, cx))
            .child(self.splitter("split-log-detail", crate::app::Split::LogDetail, cx))
            .child(self.render_log_detail(window, cx))
            .into_any_element()
    }

    // ------------------------------------------------------------ sidebar

    fn render_log_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current_filter = self.log_filter.revision.clone();
        let head = self.snap.head_branch.clone();
        let default = self.snap.default_branch.clone();

        let row = |id: (&'static str, usize), label: String, indent: f32, selected: bool| {
            // The icon and its color tell local, remote and tag rows apart.
            let (icon, color) = match id.0 {
                "side-tag" => ("icons/tag.svg", theme::ref_tag()),
                "side-remote" => ("icons/branch.svg", theme::ref_remote()),
                _ => ("icons/branch.svg", theme::ref_local()),
            };
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .pl(px(indent))
                .pr(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .when(selected, |d| d.bg(theme::selected()))
                .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
                .child(ui::icon(icon, 11., color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(label),
                )
        };

        let group = |this: &Self, key: &'static str, title: String, cx: &mut Context<Self>| {
            let open = !this.collapsed.contains(key);
            div()
                .id(key)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(26.))
                .px(px(6.))
                .mt(px(4.))
                .cursor_pointer()
                .text_color(theme::text_muted())
                .child(ui::icon(
                    if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    },
                    9.,
                    theme::text_muted(),
                ))
                .child(title)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.remove(key) {
                        this.collapsed.insert(key);
                    }
                    cx.notify();
                }))
        };

        let mut list = div().flex().flex_col().gap(px(1.));
        let head_label = format!("HEAD ({})", self.snap.current());
        let head_selected = current_filter.is_none();
        list = list.child(
            div()
                .id("side-head")
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(26.))
                .px(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .when(head_selected, |d| d.bg(theme::selected()))
                .when(!head_selected, |d| d.hover(|s| s.bg(theme::hover())))
                .child(
                    div()
                        .size(px(8.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme::ref_head()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(head_label),
                )
                .on_click(
                    cx.listener(|this, _, w, cx| this.dispatch(Act::SetLogBranch(None), w, cx)),
                ),
        );

        // Local
        list = list.child(group(self, "local", "Local".into(), cx));
        if !self.collapsed.contains("local") {
            let names: Vec<(usize, &str)> = self
                .snap
                .branches
                .local
                .iter()
                .enumerate()
                .map(|(i, b)| (i, b.name.as_str()))
                .collect();
            let rows = self.branch_tree("side-local", &names, false, &|_| true);
            let hidden = rows.len().saturating_sub(SIDEBAR_MAX);
            for (ri, r) in rows.into_iter().take(SIDEBAR_MAX).enumerate() {
                let (i, label, depth) = match r {
                    crate::tree::TreeRow::Folder {
                        key,
                        label,
                        depth,
                        items,
                        open,
                        task,
                    } => {
                        list = list.child(self.branch_folder_row(
                            ("side-lfold", ri),
                            key,
                            label,
                            items.len(),
                            open,
                            task,
                            10. + depth as f32 * 14.,
                            26.,
                            cx,
                        ));
                        continue;
                    }
                    crate::tree::TreeRow::Leaf { item, label, depth } => (item, label, depth),
                };
                let b = &self.snap.branches.local[i];
                let name = b.name.clone();
                let selected = current_filter.as_deref() == Some(name.as_str());
                let is_default = default.as_deref() == Some(name.as_str());
                let track = match (b.ahead, b.behind) {
                    (0, 0) => String::new(),
                    (a, 0) => format!("↑{a}"),
                    (0, bh) => format!("↓{bh}"),
                    (a, bh) => format!("↑{a} ↓{bh}"),
                };
                let n1 = name.clone();
                let n2 = name.clone();
                list = list.child(
                    row(("side-local", i), label, 24. + depth as f32 * 14., selected)
                        .when(head.as_deref() == Some(name.as_str()), |d| {
                            d.font_weight(gpui::FontWeight::SEMIBOLD)
                        })
                        .when(is_default, |d| {
                            d.child(ui::icon("icons/star.svg", 11., theme::yellow()))
                        })
                        .when(!track.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(track),
                            )
                        })
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, w, cx| {
                            if ev.click_count() >= 2 {
                                this.dispatch(Act::Checkout(n1.clone()), w, cx);
                            } else {
                                this.dispatch(Act::SetLogBranch(Some(n1.clone())), w, cx);
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                let items = this.branch_menu_items(&n2, false);
                                this.open_menu(ev.position, items, cx);
                            }),
                        ),
                );
            }
            if hidden > 0 {
                list = list.child(more_hint(hidden, "branches"));
            }
        }

        // Remotes, grouped by remote name.
        let mut remotes: Vec<String> = self.snap.branches.remotes.clone();
        if remotes.is_empty() && !self.snap.branches.remote.is_empty() {
            remotes.push("origin".into());
        }
        for (ri_index, remote) in remotes.iter().enumerate() {
            let key: &'static str = if ri_index == 0 {
                "remote0"
            } else if ri_index == 1 {
                "remote1"
            } else {
                "remote2"
            };
            list = list.child(group(self, key, format!("Remote · {remote}"), cx));
            if self.collapsed.contains(key) {
                continue;
            }
            let prefix = format!("{remote}/");
            let names: Vec<(usize, &str)> = self
                .snap
                .branches
                .remote
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.name.strip_prefix(&prefix).map(|n| (i, n)))
                .collect();
            let scope = format!("side-remote-{remote}");
            let rows = self.branch_tree(&scope, &names, false, &|_| false);
            let hidden = rows.len().saturating_sub(SIDEBAR_MAX);
            for (ri, r) in rows.into_iter().take(SIDEBAR_MAX).enumerate() {
                let (i, label, depth) = match r {
                    crate::tree::TreeRow::Folder {
                        key,
                        label,
                        depth,
                        items,
                        open,
                        task,
                    } => {
                        list = list.child(self.branch_folder_row(
                            ("side-rfold", ri_index * 100000 + ri),
                            key,
                            label,
                            items.len(),
                            open,
                            task,
                            10. + depth as f32 * 14.,
                            26.,
                            cx,
                        ));
                        continue;
                    }
                    crate::tree::TreeRow::Leaf { item, label, depth } => (item, label, depth),
                };
                let name = self.snap.branches.remote[i].name.clone();
                let selected = current_filter.as_deref() == Some(name.as_str());
                let n1 = name.clone();
                let n2 = name.clone();
                list = list.child(
                    row(
                        ("side-remote", i),
                        label,
                        24. + depth as f32 * 14.,
                        selected,
                    )
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, w, cx| {
                        if ev.click_count() >= 2 {
                            this.dispatch(Act::CheckoutRemote(n1.clone()), w, cx);
                        } else {
                            this.dispatch(Act::SetLogBranch(Some(n1.clone())), w, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            let items = this.branch_menu_items(&n2, true);
                            this.open_menu(ev.position, items, cx);
                        }),
                    ),
                );
            }
            if hidden > 0 {
                list = list.child(more_hint(hidden, "branches"));
            }
        }

        // Tags
        if !self.snap.branches.tags.is_empty() {
            list = list.child(group(self, "tags", "Tags".into(), cx));
            if !self.collapsed.contains("tags") {
                let names: Vec<(usize, &str)> = self
                    .snap
                    .branches
                    .tags
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (i, t.as_str()))
                    .collect();
                let rows = self.branch_tree("side-tags", &names, false, &|_| false);
                let rows_total = rows.len();
                for (ri, r) in rows.into_iter().take(SIDEBAR_MAX).enumerate() {
                    let (i, label, depth) = match r {
                        crate::tree::TreeRow::Folder {
                            key,
                            label,
                            depth,
                            items,
                            open,
                            task,
                        } => {
                            list = list.child(self.branch_folder_row(
                                ("side-tfold", ri),
                                key,
                                label,
                                items.len(),
                                open,
                                task,
                                10. + depth as f32 * 14.,
                                26.,
                                cx,
                            ));
                            continue;
                        }
                        crate::tree::TreeRow::Leaf { item, label, depth } => (item, label, depth),
                    };
                    let name = self.snap.branches.tags[i].clone();
                    let selected = current_filter.as_deref() == Some(name.as_str());
                    let n1 = name.clone();
                    let n2 = name.clone();
                    list = list.child(
                        row(("side-tag", i), label, 24. + depth as f32 * 14., selected)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Act::SetLogBranch(Some(n1.clone())), w, cx)
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    let items = this.tag_menu_items(&n2);
                                    this.open_menu(ev.position, items, cx);
                                }),
                            ),
                    );
                }
                let n = rows_total;
                if n > SIDEBAR_MAX {
                    list = list.child(more_hint(n - SIDEBAR_MAX, "tags"));
                }
            }
        }

        div()
            .flex()
            .flex_col()
            .w(px(self.settings.layout.log_sidebar_w))
            .flex_none()
            .child(
                div()
                    .id("log-sidebar")
                    .flex_1()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .py(px(12.))
                    .child(div().px(px(8.)).pb(px(8.)).child(ui::section_label("BRANCHES")))
                    .child(list),
            )
            .child(
                div()
                    .mx(px(8.))
                    .px(px(8.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(theme::border())
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("Right-click a commit for Cherry-Pick, Revert, Edit Message, Squash and more."),
            )
    }

    // ------------------------------------------------------------- center

    fn filter_button(
        &self,
        id: &'static str,
        label: String,
        active: bool,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(30.))
            .px(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(if active {
                theme::accent()
            } else {
                theme::border_strong()
            })
            .when(active, |d| d.bg(theme::selected()))
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(label)
            .child(ui::icon("icons/chevron-down.svg", 9., theme::text()))
    }

    fn render_log_center(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let searching = !self.search.read(cx).text().trim().is_empty();
        let graph_lanes = if searching {
            0
        } else {
            self.snap
                .graph
                .iter()
                .map(|g| g.width)
                .max()
                .unwrap_or(1)
                .min(14)
        };
        let graph_w = if searching {
            8.
        } else {
            GRAPH_PAD * 2. + LANE_W * (graph_lanes.max(1) - 1) as f32 + 6.
        };

        let branch_label = match &self.log_filter.revision {
            Some(r) => format!("Branch: {r}"),
            None => "Branch: All".into(),
        };
        let user_label = self
            .log_filter
            .author
            .clone()
            .unwrap_or_else(|| "User".into());
        let path_label = self
            .log_filter
            .path
            .clone()
            .map(|p| format!("Path: {p}"))
            .unwrap_or_else(|| "Paths".into());

        let filters = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(338.))
                    .flex_none()
                    .relative()
                    .child(self.search.clone())
                    .child(div().absolute().right(px(8.)).top(px(9.)).child(ui::icon(
                        "icons/search.svg",
                        12.,
                        theme::text_faint(),
                    ))),
            )
            .child(
                self.filter_button("f-branch", branch_label, self.log_filter.revision.is_some())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let mut items =
                                vec![MenuItem::new("All branches", Act::SetLogBranch(None))
                                    .checked(this.log_filter.revision.is_none())];
                            items.push(
                                MenuItem::new("HEAD only", Act::SetLogBranch(Some("HEAD".into())))
                                    .checked(this.log_filter.revision.as_deref() == Some("HEAD")),
                            );
                            items.push(MenuItem::header("LOCAL"));
                            for b in &this.snap.branches.local {
                                items.push(
                                    MenuItem::new(
                                        b.name.clone(),
                                        Act::SetLogBranch(Some(b.name.clone())),
                                    )
                                    .checked(
                                        this.log_filter.revision.as_deref()
                                            == Some(b.name.as_str()),
                                    ),
                                );
                            }
                            if !this.snap.branches.remote.is_empty() {
                                items.push(MenuItem::header("REMOTE"));
                                for b in this.snap.branches.remote.iter().take(40) {
                                    items.push(
                                        MenuItem::new(
                                            b.name.clone(),
                                            Act::SetLogBranch(Some(b.name.clone())),
                                        )
                                        .checked(
                                            this.log_filter.revision.as_deref()
                                                == Some(b.name.as_str()),
                                        ),
                                    );
                                }
                            }
                            this.open_menu(
                                point(ev.position.x - px(20.), ev.position.y + px(14.)),
                                items,
                                cx,
                            );
                        }),
                    ),
            )
            .child(
                self.filter_button("f-user", user_label, self.log_filter.author.is_some())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let mut items =
                                vec![MenuItem::new("All users", Act::SetLogAuthor(None))
                                    .checked(this.log_filter.author.is_none())];
                            for a in &this.snap.authors {
                                items.push(
                                    MenuItem::new(a.clone(), Act::SetLogAuthor(Some(a.clone())))
                                        .checked(
                                            this.log_filter.author.as_deref() == Some(a.as_str()),
                                        ),
                                );
                            }
                            this.open_menu(
                                point(ev.position.x - px(20.), ev.position.y + px(14.)),
                                items,
                                cx,
                            );
                        }),
                    ),
            )
            .child(
                self.filter_button(
                    "f-date",
                    self.log_since_label.to_string(),
                    self.log_filter.since.is_some(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let cur = this.log_since_label;
                        let opts: [(&'static str, Option<&str>); 6] = [
                            ("Date", None),
                            ("Last 24 hours", Some("24 hours ago")),
                            ("Last 7 days", Some("7 days ago")),
                            ("Last 30 days", Some("30 days ago")),
                            ("Last 90 days", Some("90 days ago")),
                            ("Last year", Some("1 year ago")),
                        ];
                        let items = opts
                            .iter()
                            .map(|(label, since)| {
                                let shown = if *label == "Date" { "Any time" } else { label };
                                MenuItem::new(
                                    shown,
                                    Act::SetLogSince(since.map(String::from), label),
                                )
                                .checked(cur == *label)
                            })
                            .collect();
                        this.open_menu(
                            point(ev.position.x - px(20.), ev.position.y + px(14.)),
                            items,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                self.filter_button("f-path", path_label, self.log_filter.path.is_some())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let mut items =
                                vec![MenuItem::new("Filter by Path…", Act::PromptPathFilter)];
                            if this.log_filter.path.is_some() {
                                items
                                    .push(MenuItem::new("Clear Path Filter", Act::ClearPathFilter));
                            }
                            this.open_menu(
                                point(ev.position.x - px(20.), ev.position.y + px(14.)),
                                items,
                                cx,
                            );
                        }),
                    ),
            );

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(28.))
            .border_b_1()
            .border_color(theme::border())
            .text_size(px(11.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::text_muted())
            .child(
                div()
                    .w(px(graph_w + 70.))
                    .flex_none()
                    .pl(px(graph_w))
                    .child("COMMIT"),
            )
            .child(div().flex_1())
            .child(div().w(px(130.)).flex_none().child("AUTHOR"))
            .child(div().w(px(136.)).flex_none().child("DATE"));

        let n = self.log_rows.len();
        let list = if n == 0 {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(if self.loading {
                    "Loading…"
                } else {
                    "No commits match"
                })
                .into_any_element()
        } else {
            uniform_list(
                "log-list",
                n,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    // Fetch the next page of history before the user reaches the end.
                    if this.log_more && range.end + 300 >= this.log_rows.len() {
                        this.load_more_log(cx);
                    }
                    range
                        .map(|ix| this.render_log_row(ix, graph_w, searching, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.log_scroll.clone())
            .flex_1()
            .into_any_element()
        };

        div()
            .id("log-center")
            .key_context("List")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::app::SelectPrev, _, cx| {
                this.move_log_selection(-1, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::app::SelectNext, _, cx| {
                    this.move_log_selection(1, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::app::ExtendPrev, _, cx| {
                this.extend_log_selection(-1, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::app::ExtendNext, _, cx| {
                this.extend_log_selection(1, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::app::SelectAllRows, _, cx| {
                    this.select_all_commits(cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::app::OpenSelected, w, cx| {
                this.show_selected_diff(w, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::app::ShowDiff, w, cx| this.show_selected_diff(w, cx)),
            )
            .on_action(cx.listener(|this, _: &crate::app::DropSelected, w, cx| {
                let hs = this.selected_commits();
                if !hs.is_empty() {
                    this.dispatch(Act::DropCommits(hs), w, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::app::CopySelected, w, cx| {
                let hs = this.selected_commits();
                if !hs.is_empty() {
                    this.dispatch(Act::CopyHashes(hs), w, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::app::SquashSelected, w, cx| {
                let hs = this.selected_commits();
                if hs.len() >= 2 {
                    this.dispatch(Act::SquashCommits(hs), w, cx);
                } else {
                    this.show_toast(
                        "Select two or more commits to squash (Ctrl+click or Shift+click)",
                        false,
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &crate::app::FirstRow, _, cx| {
                this.move_log_selection(i32::MIN / 2, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::app::LastRow, _, cx| {
                this.move_log_selection(i32::MAX / 2, cx)
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(filters.border_b_1().border_color(theme::border()))
            .child(header)
            .child(list)
    }

    fn render_log_row(
        &mut self,
        ix: usize,
        graph_w: f32,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ci = self.log_rows[ix];
        let c: &CommitInfo = &self.snap.commits[ci];
        let g: Option<GraphRow> = if searching {
            None
        } else {
            self.snap.graph.get(ci).cloned()
        };
        let focused = self.log_sel.as_deref() == Some(c.hash.as_str());
        let selected = focused || self.log_selected.contains(&c.hash);
        let multi = self.log_selected.len() > 1;
        let is_head = self.snap.head_hash.as_deref() == Some(c.hash.as_str());
        let hash = c.hash.clone();
        let hash2 = c.hash.clone();
        let hash3 = c.hash.clone();

        let mut labels = div().flex().flex_none().gap(px(4.)).items_center();
        for r in &c.refs {
            let (text, color, icon) = match r.kind {
                RefKind::Head => (
                    if r.name == "HEAD" {
                        "HEAD".to_string()
                    } else {
                        format!("HEAD → {}", r.name)
                    },
                    theme::ref_head(),
                    "icons/branch.svg",
                ),
                RefKind::Local => (r.name.clone(), theme::ref_local(), "icons/branch.svg"),
                RefKind::Remote => (r.name.clone(), theme::ref_remote(), "icons/branch.svg"),
                RefKind::Tag => (r.name.clone(), theme::ref_tag(), "icons/tag.svg"),
            };
            labels = labels.child(ui::ref_label(text, color, icon).when(r.kind == RefKind::Head, |d| {
                d.font_weight(gpui::FontWeight::SEMIBOLD)
            }));
        }

        let graph_cell = div()
            .w(px(graph_w))
            .flex_none()
            .h_full()
            .when_some(g, |d, g| {
                d.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _cx| paint_graph(&g, is_head, bounds, window),
                    )
                    .size_full(),
                )
            });

        div()
            .id(("log-row", ix))
            .w_full()
            .flex()
            .items_center()
            .h(px(ROW_H))
            .pr(px(4.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::selected()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::hover())))
            // The focused row of a multi-selection gets an accent edge.
            .border_l_2()
            .border_color(if multi && focused {
                theme::accent()
            } else {
                gpui::transparent_black()
            })
            .child(graph_cell)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .pr(px(12.))
                    .overflow_hidden()
                    .child(labels)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(c.subject.clone()),
                    ),
            )
            .child(
                div()
                    .w(px(130.))
                    .flex_none()
                    .pr(px(8.))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(theme::text_muted())
                    .child(c.author.clone()),
            )
            .child(
                div()
                    .w(px(132.))
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(theme::text_muted())
                    .child(ui::format_time(c.time)),
            )
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, w, cx| {
                window_focus(this, w);
                let m = ev.modifiers();
                if m.control || m.platform {
                    this.toggle_in_selection(hash.clone(), cx);
                    return;
                }
                if m.shift {
                    this.select_range_to(ix, cx);
                    return;
                }
                this.select_commit(hash.clone(), cx);
                if ev.click_count() >= 2 {
                    this.dispatch(Act::ShowCommitDiff(hash.clone(), None), w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if this.log_selected.len() > 1 && this.log_selected.contains(&hash2) {
                        let items = this.multi_commit_menu_items(this.selected_commits());
                        this.open_menu(ev.position, items, cx);
                        return;
                    }
                    this.select_commit(hash2.clone(), cx);
                    let items = this.commit_menu_items(&hash3);
                    this.open_menu(ev.position, items, cx);
                }),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------- detail

    fn render_log_detail(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel = div()
            .id("log-detail")
            .flex()
            .flex_col()
            .w(px(self.settings.layout.log_detail_w))
            .flex_none()
            .p(px(16.));
        let Some(d) = self.log_detail.clone() else {
            return panel.child(
                div()
                    .text_color(theme::text_muted())
                    .child("Select a commit"),
            );
        };
        let commit = self.snap.commits.iter().find(|c| c.hash == d.hash).cloned();
        let (author, time) = commit
            .as_ref()
            .map(|c| (c.author.clone(), c.time))
            .unwrap_or_default();
        let subject = d.message.lines().next().unwrap_or_default().to_string();
        let body: String = d
            .message
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        let short = d.hash[..d.hash.len().min(7)].to_string();
        let h = d.hash.clone();
        let (h1, h2, h3, h4, h5) = (h.clone(), h.clone(), h.clone(), h.clone(), h.clone());
        let branches = match &d.branches {
            None => "…".to_string(),
            Some(b) if b.is_empty() => "—".to_string(),
            Some(b) => b.join(", "),
        };

        panel
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .line_height(px(21.))
                    .child(subject),
            )
            .when(!body.is_empty(), |p| {
                p.child(
                    div()
                        .mt(px(8.))
                        .text_size(px(12.5))
                        .text_color(theme::text_muted())
                        .child(body),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .mt(px(12.))
                    .child(ui::avatar(&author, 32.))
                    .child(
                        div().flex().flex_col().child(author.clone()).child(
                            div()
                                .text_color(theme::text_muted())
                                .child(ui::format_time(time)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(12.))
                    .child(
                        div()
                            .px(px(8.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .rounded(px(5.))
                            .bg(theme::panel())
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.5))
                            .child(short),
                    )
                    .child(
                        ui::button("copy-hash", "Copy", Btn::Default)
                            .h(px(26.))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Act::CopyHash(h1.clone()), w, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .gap(px(4.))
                    .text_color(theme::text_muted())
                    .child("In branches:")
                    .child(div().text_color(theme::text()).child(branches)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .mt(px(14.))
                    .child(
                        ui::button("cherry", "Cherry-Pick", Btn::Primary).on_click(cx.listener(
                            move |this, _, w, cx| this.dispatch(Act::CherryPick(h2.clone()), w, cx),
                        )),
                    )
                    .child(
                        ui::button("revert", "Revert", Btn::Default).on_click(cx.listener(
                            move |this, _, w, cx| this.dispatch(Act::Revert(h3.clone()), w, cx),
                        )),
                    )
                    .child(
                        ui::button("edit-msg", "Edit Message…", Btn::Default).on_click(
                            cx.listener(move |this, _, w, cx| {
                                this.dispatch(Act::EditMessage(h4.clone()), w, cx)
                            }),
                        ),
                    )
                    .child(ui::button("more", "⋯", Btn::Default).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let items = this.commit_menu_items(&h5);
                            this.open_menu(ev.position, items, cx);
                        }),
                    )),
            )
            .child(div().h(px(1.)).bg(theme::border()).mt(px(16.)).mb(px(14.)))
            .child(ui::section_label(format!(
                "CHANGED FILES · {}",
                d.files.len()
            )))
            .child(
                div()
                    .id("detail-files")
                    .flex_1()
                    .min_h_0()
                    .mt(px(8.))
                    .overflow_y_scroll()
                    .children(d.files.iter().enumerate().map(|(i, f)| {
                        let hash = d.hash.clone();
                        let path = f.path.clone();
                        div()
                            .id(("detail-file", i))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .h(px(26.))
                            .px(px(6.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.5))
                            .child(
                                div()
                                    .w(px(10.))
                                    .text_color(ui::status_color(f.status))
                                    .child(f.status.letter()),
                            )
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(f.path.clone()),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(
                                    Act::ShowCommitDiff(hash.clone(), Some(path.clone())),
                                    w,
                                    cx,
                                )
                            }))
                    })),
            )
            .child(
                ui::link("open-diff", "Open diff for this commit →")
                    .mt(px(10.))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.dispatch(Act::ShowCommitDiff(h.clone(), None), w, cx)
                    })),
            )
    }
}

fn window_focus(this: &mut Workspace, window: &mut Window) {
    window.focus(&this.focus);
}

fn lane_x(bounds: &Bounds<Pixels>, lane: usize) -> Pixels {
    bounds.left() + px(GRAPH_PAD + LANE_W * lane as f32)
}

fn paint_graph(g: &GraphRow, is_head: bool, bounds: Bounds<Pixels>, window: &mut Window) {
    let top = bounds.top();
    let bottom = bounds.bottom();
    let mid = top + (bottom - top) / 2.;
    let y = |p: Pos| match p {
        Pos::Top => top,
        Pos::Center => mid,
        Pos::Bottom => bottom,
    };
    for e in &g.edges {
        let x1 = lane_x(&bounds, e.from_lane);
        let x2 = lane_x(&bounds, e.to_lane);
        let y1 = y(e.from);
        let y2 = y(e.to);
        let mut pb = PathBuilder::stroke(px(1.6));
        pb.move_to(point(x1, y1));
        if x1 == x2 {
            pb.line_to(point(x2, y2));
        } else {
            let dy = (y2 - y1) * 0.55;
            pb.cubic_bezier_to(point(x2, y2), point(x1, y1 + dy), point(x2, y2 - dy));
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, theme::lane(e.color));
        }
    }
    let cx = lane_x(&bounds, g.lane);
    let color = theme::lane(g.color);
    let r = if is_head { px(5.) } else { px(3.5) };
    let mut circle = PathBuilder::fill();
    circle.move_to(point(cx + r, mid));
    circle.arc_to(point(r, r), px(0.), false, false, point(cx - r, mid));
    circle.arc_to(point(r, r), px(0.), false, false, point(cx + r, mid));
    circle.close();
    if let Ok(p) = circle.build() {
        window.paint_path(p, if is_head { theme::green() } else { color });
    }
    if is_head {
        let ri = px(2.8);
        let mut inner = PathBuilder::fill();
        inner.move_to(point(cx + ri, mid));
        inner.arc_to(point(ri, ri), px(0.), false, false, point(cx - ri, mid));
        inner.arc_to(point(ri, ri), px(0.), false, false, point(cx + ri, mid));
        inner.close();
        if let Ok(p) = inner.build() {
            window.paint_path(p, theme::bg());
        }
    }
}

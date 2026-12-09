//! Small reusable widgets and formatting helpers.

use std::borrow::Cow;

use gpui::{
    div, prelude::*, px, svg, AssetSource, Div, ElementId, Hsla, SharedString, Stateful, Svg,
};

use crate::git::FileStatus;
use crate::theme;

// ----------------------------------------------------------------- assets

pub struct Assets;

const ICONS: &[(&str, &str)] = &[
    (
        "icons/warning.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.3 3.9L1.8 18.5A2 2 0 0 0 3.5 21.5h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><path d="M12 9.5v4.5M12 17.5h.01"/></svg>"#,
    ),
    (
        "icons/syntax.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 4H7a2 2 0 0 0-2 2v4l-2 2 2 2v4a2 2 0 0 0 2 2h1M16 4h1a2 2 0 0 1 2 2v4l2 2-2 2v4a2 2 0 0 1-2 2h-1"/><path d="M9 12.5l2 2 4-4.5"/></svg>"#,
    ),
    (
        "icons/logo.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="6" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/><circle cx="18" cy="8" r="2.5"/><path d="M6 7.5v9M18 10.5c0 4-6 3-11 6.5"/></svg>"#,
    ),
    (
        "icons/chevron-down.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></svg>"#,
    ),
    (
        "icons/chevron-right.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>"#,
    ),
    (
        "icons/refresh.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5"/></svg>"#,
    ),
    (
        "icons/arrow-down.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round"><path d="M12 4v15M6 13l6 6 6-6"/></svg>"#,
    ),
    (
        "icons/arrow-up.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round"><path d="M12 20V5M6 11l6-6 6 6"/></svg>"#,
    ),
    (
        "icons/search.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round"><circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/></svg>"#,
    ),
    (
        "icons/warning.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l10 18H2z"/><path d="M12 10v5M12 18v.5"/></svg>"#,
    ),
    (
        "icons/undo.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14L4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 0 12h-3"/></svg>"#,
    ),
    (
        "icons/archive.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="5" rx="1"/><path d="M5 9v10h14V9M10 13h4"/></svg>"#,
    ),
    (
        "icons/folder.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M3 6h6l2 2h10v11H3z"/></svg>"#,
    ),
    (
        "icons/plus.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#,
    ),
    (
        "icons/tag.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M3 12V3h9l9 9-9 9z"/><circle cx="7.5" cy="7.5" r="1.5"/></svg>"#,
    ),
    (
        "icons/branch.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="6" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/><circle cx="18" cy="8" r="2.5"/><path d="M6 7.5v9M18 10.5c0 4-6 3-11 6.5"/></svg>"#,
    ),
    (
        "icons/star.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="black"><path d="M12 2.5l2.9 6.1 6.6.8-4.9 4.6 1.3 6.6L12 17.3l-5.9 3.3 1.3-6.6L2.5 9.4l6.6-.8z"/></svg>"#,
    ),
    (
        "icons/check.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>"#,
    ),
    (
        "icons/close.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>"#,
    ),
    (
        "icons/popout.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 4h6v6M20 4l-9 9"/><path d="M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/></svg>"#,
    ),
    (
        "icons/terminal.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9l3 3-3 3M12 15h5"/></svg>"#,
    ),
    (
        "icons/tree.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h6M7 4v14h5M7 11h5"/><rect x="13" y="8.5" width="7" height="5" rx="1"/><rect x="13" y="15.5" width="7" height="5" rx="1"/></svg>"#,
    ),
    (
        "icons/list.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/></svg>"#,
    ),
    (
        "icons/expand.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 9l5-5 5 5M7 15l5 5 5-5"/></svg>"#,
    ),
    (
        "icons/collapse.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 4l5 5 5-5M7 20l5-5 5 5"/></svg>"#,
    ),
    (
        "icons/minus.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3" stroke-linecap="round"><path d="M6 12h12"/></svg>"#,
    ),
    (
        "icons/dots.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="black"><circle cx="5" cy="12" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="19" cy="12" r="2"/></svg>"#,
    ),
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, s)| Cow::Borrowed(s.as_bytes())))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(SharedString::new_static(name))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

// ---------------------------------------------------------------- buttons

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Default,
    Danger,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: Btn,
) -> Stateful<Div> {
    let base = div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(10.))
        .rounded(px(6.))
        .text_size(px(13.))
        .cursor_pointer()
        .child(label.into());
    match kind {
        Btn::Primary => base
            .bg(theme::accent())
            .border_1()
            .border_color(theme::accent())
            .text_color(theme::white())
            .font_weight(gpui::FontWeight::MEDIUM)
            .hover(|s| s.bg(theme::accent_hover())),
        Btn::Default => base
            .border_1()
            .border_color(theme::border_strong())
            .text_color(theme::text())
            .hover(|s| s.bg(theme::hover())),
        Btn::Danger => base
            .border_1()
            .border_color(theme::border_strong())
            .text_color(theme::red_light())
            .hover(|s| s.bg(theme::error_bg())),
    }
}

pub fn disabled(b: Stateful<Div>, is_disabled: bool) -> Stateful<Div> {
    if is_disabled {
        b.opacity(0.45).cursor_default()
    } else {
        b
    }
}

pub fn icon_button(id: impl Into<ElementId>, name: &'static str) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
        .child(icon(name, 14., theme::text_muted()))
}

pub fn link(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .text_color(theme::link())
        .cursor_pointer()
        .hover(|s| s.text_color(theme::blue()))
        .child(label.into())
}

pub fn count_badge(n: usize, bg: Hsla) -> Div {
    div()
        .px(px(6.))
        .rounded(px(9.))
        .bg(bg)
        .text_color(theme::white())
        .text_size(px(11.))
        .line_height(px(16.))
        .child(n.to_string())
}

pub fn checkbox(id: impl Into<ElementId>, checked: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(px(3.))
        .cursor_pointer()
        .when(checked, |d| {
            d.bg(theme::accent())
                .child(icon("icons/check.svg", 11., theme::white()))
        })
        .when(!checked, |d| {
            d.border_1()
                .border_color(theme::text_faint())
                .bg(theme::input_bg())
        })
}

/// Checkbox with a third, partly-checked state (`None`).
pub fn checkbox3(id: impl Into<ElementId>, state: Option<bool>) -> Stateful<Div> {
    match state {
        Some(c) => checkbox(id, c),
        None => div()
            .id(id.into())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(14.))
            .rounded(px(3.))
            .cursor_pointer()
            .bg(theme::accent())
            .child(icon("icons/minus.svg", 11., theme::white())),
    }
}

pub fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(text.into())
}

pub fn ref_label(name: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .h(px(17.))
        .flex()
        .items_center()
        .rounded(px(3.))
        .border_1()
        .border_color(color)
        .text_color(color)
        .text_size(px(11.))
        .child(name.into())
}

pub fn status_color(s: FileStatus) -> Hsla {
    match s {
        FileStatus::Added => theme::green(),
        FileStatus::Modified | FileStatus::TypeChanged => theme::blue(),
        FileStatus::Deleted => theme::red().opacity(0.75),
        FileStatus::Renamed | FileStatus::Copied | FileStatus::Moved => theme::purple(),
        FileStatus::Untracked => theme::orange(),
        FileStatus::Conflicted => theme::red(),
    }
}

pub fn avatar(name: &str, size: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .bg(theme::avatar(name))
        .text_color(theme::white())
        .text_size(px(size * 0.38))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(initials(name))
}

pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let mut s = String::new();
    if let Some(f) = parts.first().and_then(|p| p.chars().next()) {
        s.extend(f.to_uppercase());
    }
    if parts.len() > 1 {
        if let Some(l) = parts.last().and_then(|p| p.chars().next()) {
            s.extend(l.to_uppercase());
        }
    }
    if s.is_empty() {
        "?".into()
    } else {
        s
    }
}

// -------------------------------------------------------------- formatting

pub fn format_time(ts: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(t) = Local.timestamp_opt(ts, 0).single() else {
        return String::new();
    };
    let now = Local::now();
    let today = now.date_naive();
    let d = t.date_naive();
    if d == today {
        format!("Today {}", t.format("%H:%M"))
    } else if today.pred_opt() == Some(d) {
        format!("Yesterday {}", t.format("%H:%M"))
    } else if d.year() == today.year() {
        format!("{} {}", t.format("%b %-d"), t.format("%H:%M"))
    } else {
        t.format("%b %-d, %Y").to_string()
    }
}

pub fn relative_time(ts: i64) -> String {
    let now = chrono::Local::now().timestamp();
    let d = now - ts;
    if d < 60 {
        "just now".into()
    } else if d < 3600 {
        let m = d / 60;
        format!("{m} minute{} ago", if m == 1 { "" } else { "s" })
    } else if d < 6 * 3600 {
        let h = d / 3600;
        format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
    } else {
        format_time(ts)
    }
}

pub fn clock_now() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

pub fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (name.to_string(), dir.to_string()),
        None => (path.to_string(), String::new()),
    }
}

pub fn display_line(s: &str) -> String {
    if s.contains('\t') {
        s.replace('\t', "    ")
    } else {
        s.to_string()
    }
}

// ---------------------------------------------------------------- tooltip

pub struct TooltipView(SharedString);

impl gpui::Render for TooltipView {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .bg(theme::panel())
            .border_1()
            .border_color(theme::border_strong())
            .shadow_md()
            .text_size(px(12.))
            .text_color(theme::text())
            .font_family(theme::ui_font())
            .child(self.0.clone())
    }
}

pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| TooltipView(text.clone())).into()
}

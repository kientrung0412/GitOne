//! Small reusable widgets and formatting helpers.

use std::borrow::Cow;

use gpui::{
    div, prelude::*, AnimationExt, px, svg, AssetSource, Div, ElementId, Hsla, SharedString, Stateful, Svg,
};

use crate::git::FileStatus;
use crate::theme;

// ----------------------------------------------------------------- assets

pub struct Assets;

const ICONS: &[(&str, &str)] = &[
    (
        "icons/history.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l3 2"/></svg>"#,
    ),
    (
        "icons/zap.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2L4 14h7l-1 8 9-12h-7z"/></svg>"#,
    ),
    (
        "icons/copy.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#,
    ),
    (
        "icons/checkout.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><path d="M6 8.5v7"/><path d="M13 12h8M18 9l3 3-3 3"/></svg>"#,
    ),
    (
        "icons/branch-plus.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/><circle cx="17" cy="7" r="2.5"/><path d="M6 7.5v9M17 9.5c0 4-5 4-10 7"/><path d="M19 15v6M16 18h6"/></svg>"#,
    ),
    (
        "icons/cherry.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="17" r="4"/><circle cx="17" cy="17" r="4"/><path d="M7 13c1-5 4-8 9-10M17 13c-1-4-1-7-1-10"/></svg>"#,
    ),
    (
        "icons/revert.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/></svg>"#,
    ),
    (
        "icons/edit.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/></svg>"#,
    ),
    (
        "icons/rebase.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="18" r="2.5"/><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><path d="M6 8.5v7"/><path d="M18 8.5V12a3 3 0 0 1-3 3H9"/><path d="M11.5 12.5L9 15l2.5 2.5"/></svg>"#,
    ),
    (
        "icons/reset.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 19l-9-7 9-7z"/><path d="M22 19l-9-7 9-7z"/></svg>"#,
    ),
    (
        "icons/diff.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/><path d="M12 10v6M9 13h6M9 18h6"/></svg>"#,
    ),
    (
        "icons/squash.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v6M9 6l3 3 3-3"/><path d="M12 21v-6M9 18l3-3 3 3"/><path d="M4 12h16"/></svg>"#,
    ),
    (
        "icons/trash.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6M14 11v6"/></svg>"#,
    ),
    (
        "icons/compare.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="5" cy="6" r="2.5"/><circle cx="19" cy="18" r="2.5"/><path d="M12 6h3a2 2 0 0 1 2 2v7.5"/><path d="M12 18H9a2 2 0 0 1-2-2V8.5"/><path d="M14 3l-3 3 3 3M10 15l3 3-3 3"/></svg>"#,
    ),
    (
        "icons/merge.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="18" r="2.5"/><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="12" r="2.5"/><path d="M6 8.5v7"/><path d="M6 8.5c0 3 3 3.5 9.5 3.5"/></svg>"#,
    ),
    (
        "icons/push.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M5 12l7-7 7 7"/><path d="M5 21h14"/></svg>"#,
    ),
    (
        "icons/pull.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v14M5 10l7 7 7-7"/><path d="M5 21h14"/></svg>"#,
    ),
    (
        "icons/fetch.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 16.6A5 5 0 0 0 18 7h-1.3A8 8 0 1 0 4 15.3"/><path d="M12 12v9M8 17l4 4 4-4"/></svg>"#,
    ),
    (
        "icons/user.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></svg>"#,
    ),
    (
        "icons/calendar.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="18" rx="2"/><path d="M16 2v4M8 2v4M3 10h18"/></svg>"#,
    ),
    (
        "icons/filter.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 3H2l8 9.5V19l4 2v-8.5z"/></svg>"#,
    ),
    (
        "icons/folder-open.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 14l1.5-2.9A2 2 0 0 1 9.2 10H20a2 2 0 0 1 1.9 2.5l-1.5 6a2 2 0 0 1-1.9 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.7.9l.8 1.2a2 2 0 0 0 1.7.9H18a2 2 0 0 1 2 2v2"/></svg>"#,
    ),
    (
        "icons/type.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7V4h16v3M9 20h6M12 4v16"/></svg>"#,
    ),
    (
        "icons/settings.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/></svg>"#,
    ),
    (
        "icons/commit.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3.5"/><path d="M2 12h6.5M15.5 12H22"/></svg>"#,
    ),
    (
        "icons/inbox.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12h-6l-2 3h-4l-2-3H2"/><path d="M5.5 5.1L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.5-6.9A2 2 0 0 0 16.8 4H7.2a2 2 0 0 0-1.7 1.1z"/></svg>"#,
    ),
    (
        "icons/play.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4l14 8-14 8z"/></svg>"#,
    ),
    (
        "icons/skip.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4l10 8-10 8z"/><path d="M19 5v14"/></svg>"#,
    ),
    (
        "icons/save.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/><path d="M17 21v-8H7v8M7 3v5h8"/></svg>"#,
    ),
    (
        "icons/gauge.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 14l4-4"/><path d="M3.3 19a10 10 0 1 1 17.4 0"/></svg>"#,
    ),
    (
        "icons/graph.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="5" r="2"/><circle cx="6" cy="19" r="2"/><circle cx="18" cy="12" r="2"/><path d="M6 7v10M8 5.5c5 0 8 2.5 8 6.5M8 18.5c5 0 8-2.5 8-6.5"/></svg>"#,
    ),
    (
        "icons/eye.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/></svg>"#,
    ),
    (
        "icons/arrow-left.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M12 19l-7-7 7-7"/></svg>"#,
    ),
    (
        "icons/arrow-right.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14M12 5l7 7-7 7"/></svg>"#,
    ),
    (
        "icons/unstash.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="5" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M12 18v-7M9 14l3-3 3 3"/></svg>"#,
    ),
    (
        "icons/link.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/></svg>"#,
    ),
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

// ---------------------------------------------------------------- progress

/// A progress track: filled to `frac`, or, when the progress is unknown, a
/// segment sliding across it. Size and track colour are set by the caller.
pub fn progress_bar(id: &'static str, frac: Option<f32>) -> Div {
    let fill = div().absolute().top_0().bottom_0().bg(theme::accent());
    let fill = match frac {
        Some(f) => fill.left_0().w(gpui::relative(f.clamp(0.02, 1.))).into_any_element(),
        None => fill
            .w(gpui::relative(0.3))
            .with_animation(
                id,
                gpui::Animation::new(std::time::Duration::from_millis(1400))
                    .repeat()
                    .with_easing(gpui::ease_in_out),
                // From just off the left edge to just off the right one.
                |d, t| d.left(gpui::relative(t * 1.3 - 0.3)),
            )
            .into_any_element(),
    };
    div().relative().overflow_hidden().child(fill)
}

/// 75 → "1m 15s"
pub fn format_secs(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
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
        .cursor_pointer();
    let label: SharedString = label.into();
    let icon_color = match kind {
        Btn::Primary => theme::white(),
        Btn::Danger => theme::red(),
        Btn::Default => theme::text_muted(),
    };
    let base = match label_icon(&label) {
        Some(name) => base.child(icon(name, 13., icon_color)),
        None => base,
    }
    .child(label);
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

/// The icon that goes with a button's action, picked from its label so every
/// button that does the same thing looks the same.
pub fn label_icon(label: &str) -> Option<&'static str> {
    let l = label.trim_start_matches(['↑', '↓', ' ']);
    let icon = match l {
        "Commit" | "Commit Merge" | "Commit Anyway" => "icons/commit.svg",
        _ if l.starts_with("Commit and Push") => "icons/push.svg",
        _ if l.starts_with("Pull") => "icons/pull.svg",
        _ if l.starts_with("Push") => "icons/push.svg",
        _ if l.starts_with("Fetch") => "icons/fetch.svg",
        "Cherry-Pick" => "icons/cherry.svg",
        "Revert" => "icons/revert.svg",
        "Edit Message…" | "Fix First" => "icons/edit.svg",
        "Delete" | "Drop" => "icons/trash.svg",
        "Merge" => "icons/merge.svg",
        "Start Rebasing" | "Choose a branch to rebase onto…" => "icons/rebase.svg",
        "Continue" => "icons/play.svg",
        "Skip Commit" => "icons/skip.svg",
        _ if l.starts_with("Abort") => "icons/close.svg",
        "Apply" | "Apply and Keep" | "Apply non-conflicting changes" => "icons/check.svg",
        "Pop" => "icons/unstash.svg",
        "Unstash as Branch…" | "New Branch…" => "icons/branch-plus.svg",
        "Unshelve" => "icons/inbox.svg",
        "Stash Changes…" => "icons/archive.svg",
        "Checkout Tag or Revision…" | "Checkout" => "icons/checkout.svg",
        "Open Repository…" => "icons/folder-open.svg",
        "Open Conflicts" => "icons/warning.svg",
        "Accept Yours" => "icons/arrow-left.svg",
        "Accept Theirs" => "icons/arrow-right.svg",
        "Copy" => "icons/copy.svg",
        "Reload" | "Check again" => "icons/refresh.svg",
        "Save identity" => "icons/save.svg",
        "Add remote…" => "icons/link.svg",
        "Add entry…" => "icons/plus.svg",
        "Write commit-graph" | "Rewrite commit-graph" => "icons/zap.svg",
        "Measure" => "icons/gauge.svg",
        "Reset" => "icons/reset.svg",
        _ => return None,
    };
    Some(icon)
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

/// A branch or tag chip: tinted with the ref's color, with its icon.
pub fn ref_label(name: impl Into<SharedString>, color: Hsla, icon_name: &'static str) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.))
        .pl(px(4.))
        .pr(px(6.))
        .h(px(17.))
        .rounded(px(3.))
        .bg(color.opacity(0.16))
        .border_1()
        .border_color(color.opacity(0.55))
        .text_color(color)
        .text_size(px(11.))
        .child(icon(icon_name, 10., color))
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

//! Colors and fonts taken from the GitOne design (dark theme).

use gpui::{rgb, rgba, Hsla};

use gpui::SharedString;
use std::sync::Mutex;

pub const MONO_FONT: &str = "JetBrains Mono";
pub const DEFAULT_UI_FONT: &str = "JetBrains Mono";
/// Fonts bundled with the app that can be picked in Settings.
pub const UI_FONTS: [&str; 2] = ["JetBrains Mono", "Inter"];

static UI_FONT: Mutex<String> = Mutex::new(String::new());

/// The font used for the interface; JetBrains Mono unless changed in Settings.
pub fn ui_font() -> SharedString {
    let f = UI_FONT.lock().map(|g| g.clone()).unwrap_or_default();
    if f.is_empty() {
        SharedString::new_static(DEFAULT_UI_FONT)
    } else {
        SharedString::from(f)
    }
}

pub fn set_ui_font(name: &str) {
    if let Ok(mut g) = UI_FONT.lock() {
        *g = name.to_string();
    }
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn bg() -> Hsla {
    c(0x1e1f22)
}
pub fn panel() -> Hsla {
    c(0x2b2d30)
}
pub fn panel_alt() -> Hsla {
    c(0x232427)
}
pub fn filler() -> Hsla {
    c(0x26282b)
}
pub fn overlay() -> Hsla {
    rgba(0x0a0b0d8c).into()
}
pub fn input_bg() -> Hsla {
    c(0x1e1f22)
}
pub fn border() -> Hsla {
    c(0x393b40)
}
pub fn border_strong() -> Hsla {
    c(0x43454a)
}
pub fn hover() -> Hsla {
    c(0x2f3135)
}
pub fn active_tab() -> Hsla {
    c(0x393b40)
}
pub fn selected() -> Hsla {
    c(0x2e436e)
}
pub fn selection() -> Hsla {
    rgba(0x3574f066).into()
}
pub fn badge_grey() -> Hsla {
    c(0x4e5157)
}

pub fn text() -> Hsla {
    c(0xdfe1e5)
}
pub fn text_muted() -> Hsla {
    c(0x9da0a8)
}
pub fn text_faint() -> Hsla {
    c(0x6f737a)
}
pub fn white() -> Hsla {
    c(0xffffff)
}

pub fn accent() -> Hsla {
    c(0x3574f0)
}
pub fn accent_hover() -> Hsla {
    c(0x4682fa)
}
pub fn link() -> Hsla {
    c(0x548af7)
}
pub fn blue() -> Hsla {
    c(0x6b9bfa)
}
pub fn green() -> Hsla {
    c(0x5fb865)
}
pub fn orange() -> Hsla {
    c(0xe08855)
}
pub fn orange_dark() -> Hsla {
    c(0xc2603a)
}
pub fn purple() -> Hsla {
    c(0xb07fd9)
}
pub fn purple_light() -> Hsla {
    c(0xc9a2ec)
}
pub fn yellow() -> Hsla {
    c(0xd6b656)
}
pub fn red() -> Hsla {
    c(0xe06c75)
}
pub fn red_light() -> Hsla {
    c(0xe8868d)
}

pub fn diff_add() -> Hsla {
    c(0x2c3d2e)
}
pub fn diff_del() -> Hsla {
    c(0x4a2e30)
}
pub fn diff_chg() -> Hsla {
    c(0x283a55)
}
pub fn warn_bg() -> Hsla {
    c(0x3a2a22)
}
pub fn warn_border() -> Hsla {
    c(0x6a4a3a)
}
pub fn error_bg() -> Hsla {
    c(0x4a2e30)
}
pub fn ok_bg() -> Hsla {
    c(0x2c3d2e)
}

// One color per kind of ref, the same in the log, sidebar, popup and branch page.
/// The checked-out branch (HEAD).
pub fn ref_head() -> Hsla {
    green()
}
pub fn ref_local() -> Hsla {
    blue()
}
pub fn ref_remote() -> Hsla {
    purple()
}
pub fn ref_tag() -> Hsla {
    yellow()
}

/// Lane colors for the commit graph.
pub fn lane(i: usize) -> Hsla {
    const LANES: [u32; 8] = [
        0x5fb865, 0x6b9bfa, 0xe08855, 0xb07fd9, 0xd6b656, 0x4fc1c9, 0xe8868d, 0x9da0a8,
    ];
    c(LANES[i % LANES.len()])
}

/// Avatar background derived from a name.
pub fn avatar(name: &str) -> Hsla {
    const AV: [u32; 6] = [0x3f7f5a, 0x3d6ab8, 0x7a55a8, 0xa8573a, 0x8a7a2e, 0x2e7f86];
    let h: u32 = name
        .bytes()
        .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    c(AV[(h as usize) % AV.len()])
}

// Hide the console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod completion;
mod conflict;
mod diff;
mod fsmonitor;
mod git;
mod graph;
mod highlight;
mod syntax_check;
mod text_file;
mod text_input;
mod theme;
mod tree;
mod ui;
mod views;

use std::borrow::Cow;
use std::path::PathBuf;

use gpui::{
    prelude::*, px, size, App, Application, Bounds, Focusable, TitlebarOptions, WindowBounds,
    WindowOptions,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Helper mode used by interactive rebase: git calls us as its sequence
    // editor with the todo file path; we replace it with the prepared plan.
    if args.len() >= 4 && args[1] == "--sequence-editor" {
        let src = &args[2];
        let dest = &args[args.len() - 1];
        let code = match std::fs::copy(src, dest) {
            Ok(_) => 0,
            Err(e) => {
                eprintln!("gitone: could not write rebase todo: {e}");
                1
            }
        };
        std::process::exit(code);
    }
    // git's fsmonitor hook (core.fsmonitor = '<gitone>' --fsmonitor-watchman):
    // answers from Watchman which files changed, without opening a window.
    if args.len() >= 2 && args[1] == fsmonitor::HOOK_FLAG {
        std::process::exit(fsmonitor::hook_main(&args[2..]));
    }
    // Syntax check from the command line (scripts, pre-commit hooks):
    // prints `path:line:col: message`, exits with 1 when something is wrong.
    if args.len() >= 2 && args[1] == "--check-syntax" {
        use std::io::Write;
        let mut stdout = std::io::stdout().lock();
        let mut bad = false;
        for path in &args[2..] {
            let Ok(text) = std::fs::read(path) else {
                eprintln!("{path}: cannot read");
                bad = true;
                continue;
            };
            for i in syntax_check::check(path, &text).unwrap_or_default() {
                let _ = writeln!(stdout, "{path}:{}:{}: {}", i.line, i.col, i.message);
                bad = true;
            }
        }
        std::process::exit(bad as i32);
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("GitOne - a Git client\n\nUsage: gitone [REPOSITORY_PATH]\n       gitone --check-syntax FILE...");
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("gitone {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let repo_path: Option<PathBuf> = args
        .get(1)
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from);

    Application::new()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            load_fonts(cx);
            if let Some(font) = app::Settings::load().ui_font {
                theme::set_ui_font(&font);
            }
            text_input::bind_keys(cx);
            app::bind_keys(cx);
            views::diff_pane::bind_keys(cx);
            views::terminal::bind_keys(cx);
            completion::preload();

            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("GitOne".into()),
                            ..Default::default()
                        }),
                        window_min_size: Some(size(px(1000.), px(620.))),
                        app_id: Some("gitone".into()),
                        focus: true,
                        show: true,
                        ..Default::default()
                    },
                    |window, cx| cx.new(|cx| app::Workspace::new(repo_path.clone(), window, cx)),
                )
                .expect("failed to open the GitOne window");

            window
                .update(cx, |view, window, cx| {
                    window.focus(&view.focus_handle(cx));
                    cx.activate(true);
                })
                .ok();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}

fn load_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Medium.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf").as_slice()),
    ];
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("gitone: could not load bundled fonts: {e}");
    }
}

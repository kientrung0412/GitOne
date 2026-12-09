//! Settings screen: interface font and the repository's own git configuration
//! (`git config --local`), with inherited global/system values shown alongside.

use gpui::{
    div, point, prelude::*, px, AnyElement, Context, Entity, MouseButton, MouseDownEvent,
    SharedString, Window,
};

use crate::app::{Act, ConfirmPurpose, InputPurpose, MenuItem, Workspace};
use crate::text_input::TextInput;
use crate::theme;
use crate::ui::{self, Btn};

/// Options offered as a drop-down for well-known keys.
const CHOICES: &[(&str, &str, &[&str])] = &[
    (
        "core.autocrlf",
        "Convert line endings on checkout / commit",
        &["true", "false", "input"],
    ),
    (
        "core.filemode",
        "Track the executable bit of files",
        &["true", "false"],
    ),
    (
        "core.ignorecase",
        "Treat file names case-insensitively",
        &["true", "false"],
    ),
    (
        "pull.rebase",
        "Rebase instead of merge when pulling",
        &["false", "true", "merges", "interactive"],
    ),
    (
        "pull.ff",
        "Fast-forward behaviour of pull",
        &["true", "false", "only"],
    ),
    (
        "merge.ff",
        "Fast-forward behaviour of merge",
        &["true", "false", "only"],
    ),
    (
        "push.default",
        "What `git push` pushes without arguments",
        &["simple", "current", "upstream", "matching", "nothing"],
    ),
    (
        "push.autoSetupRemote",
        "Set upstream automatically on first push",
        &["true", "false"],
    ),
    (
        "fetch.prune",
        "Remove deleted remote branches on fetch",
        &["true", "false"],
    ),
    (
        "rebase.autoStash",
        "Stash local changes around a rebase",
        &["true", "false"],
    ),
    (
        "rebase.updateRefs",
        "Move stacked branches during a rebase",
        &["true", "false"],
    ),
    ("commit.gpgsign", "Sign every commit", &["true", "false"]),
    (
        "tag.gpgsign",
        "Sign every annotated tag",
        &["true", "false"],
    ),
];

const IDENTITY: &[(&str, &str)] = &[
    ("user.name", "Name"),
    ("user.email", "Email"),
    ("user.signingkey", "Signing key"),
];

pub struct GitConfigState {
    pub local: Vec<(String, String)>,
    /// global + system values, global winning.
    pub inherited: Vec<(String, String)>,
    pub remotes: Vec<(String, String)>,
    pub identity: Vec<Entity<TextInput>>,
    pub commit_graph: bool,
    pub objects: u64,
}

impl GitConfigState {
    fn local(&self, key: &str) -> Option<&str> {
        let key = key.to_lowercase();
        self.local
            .iter()
            .rev()
            .find(|(k, _)| k.to_lowercase() == key)
            .map(|(_, v)| v.as_str())
    }
    fn inherited(&self, key: &str) -> Option<&str> {
        let key = key.to_lowercase();
        self.inherited
            .iter()
            .rev()
            .find(|(k, _)| k.to_lowercase() == key)
            .map(|(_, v)| v.as_str())
    }
    fn count(&self, key: &str) -> usize {
        self.local.iter().filter(|(k, _)| k == key).count()
    }
}

/// Actions of the settings screen.
#[derive(Clone)]
pub enum SettingsAct {
    SaveIdentity,
    EditValue(String),
    AddEntry,
    Unset(String),
    EditRemote(String),
    RemoveRemote(String),
    AddRemote,
    Reload,
    WriteCommitGraph,
}

impl Workspace {
    /// Called when the Settings tab is opened: (re)read the config and fill the identity fields.
    pub fn load_git_config(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.repo.is_none() {
            self.git_cfg = None;
            return;
        }
        if self.git_cfg.is_none() {
            let identity = IDENTITY
                .iter()
                .map(|(_, label)| cx.new(|cx| TextInput::new(cx, *label, false).small()))
                .collect();
            self.git_cfg = Some(GitConfigState {
                local: vec![],
                inherited: vec![],
                remotes: vec![],
                identity,
                commit_graph: false,
                objects: 0,
            });
        }
        self.refresh_git_config(cx);
        self.fill_identity(cx);
    }

    /// Re-read config values without touching what is typed in the identity fields.
    pub fn refresh_git_config(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let Some(st) = &mut self.git_cfg else { return };
        st.local = repo.config_list("local");
        let mut inherited = repo.config_list("system");
        inherited.extend(repo.config_list("global"));
        st.inherited = inherited;
        st.remotes = repo.remotes_with_urls();
        st.commit_graph = repo.has_commit_graph();
        st.objects = repo.object_count();
        cx.notify();
    }

    pub fn fill_identity(&mut self, cx: &mut Context<Self>) {
        let Some(st) = &self.git_cfg else { return };
        for ((key, label), input) in IDENTITY.iter().zip(st.identity.iter()) {
            let value = st.local(key).unwrap_or_default().to_string();
            let placeholder: SharedString = match st.inherited(key) {
                Some(v) if !v.is_empty() => format!("{v}  (global)").into(),
                _ => format!("{label} (not set)").into(),
            };
            input.update(cx, |i, cx| {
                i.set_text(value, cx);
                i.set_placeholder(placeholder, cx);
            });
        }
    }

    pub fn dispatch_settings(
        &mut self,
        act: SettingsAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            SettingsAct::WriteCommitGraph => {
                self.run_git_then(
                    "Write commit-graph",
                    cx,
                    |r| r.run(["commit-graph", "write", "--reachable", "--changed-paths"]),
                    |this, res, cx| {
                        if res.is_ok() {
                            this.refresh_git_config(cx);
                            this.reload_log(cx);
                        }
                    },
                );
            }
            SettingsAct::Reload => {
                self.refresh_git_config(cx);
                self.fill_identity(cx);
            }
            SettingsAct::SaveIdentity => {
                let Some(st) = &self.git_cfg else { return };
                let values: Vec<(String, String, bool)> = IDENTITY
                    .iter()
                    .zip(st.identity.iter())
                    .map(|((key, _), input)| {
                        let v = input.read(cx).text().trim().to_string();
                        let was_set = st.local(key).is_some();
                        (key.to_string(), v, was_set)
                    })
                    .collect();
                self.run_git_then(
                    "Save identity",
                    cx,
                    move |r| {
                        for (key, value, was_set) in values {
                            if !value.is_empty() {
                                r.config_set(&key, &value)?;
                            } else if was_set {
                                r.config_unset(&key)?;
                            }
                        }
                        Ok(String::new())
                    },
                    |this, _, cx| {
                        this.refresh_git_config(cx);
                        this.fill_identity(cx);
                    },
                );
            }
            SettingsAct::EditValue(key) => {
                let current = self
                    .git_cfg
                    .as_ref()
                    .and_then(|s| s.local(&key))
                    .unwrap_or_default()
                    .to_string();
                self.open_input(
                    format!("Edit {key}"),
                    Some("Stored in this repository's .git/config.".into()),
                    &current,
                    "Save",
                    InputPurpose::ConfigValue { key },
                    vec![],
                    window,
                    cx,
                );
            }
            SettingsAct::AddEntry => {
                self.open_input(
                    "Add Config Entry",
                    Some("Enter key=value, e.g. core.editor=code --wait".into()),
                    "",
                    "Add",
                    InputPurpose::NewConfig,
                    vec![],
                    window,
                    cx,
                );
            }
            SettingsAct::Unset(key) => {
                self.open_confirm(
                    format!("Unset {key}?"),
                    "The local value is removed; the global value (if any) applies again.",
                    "Unset",
                    true,
                    ConfirmPurpose::UnsetConfig(key),
                    window,
                    cx,
                );
            }
            SettingsAct::EditRemote(name) => {
                let url = self
                    .git_cfg
                    .as_ref()
                    .and_then(|s| {
                        s.remotes
                            .iter()
                            .find(|(n, _)| *n == name)
                            .map(|(_, u)| u.clone())
                    })
                    .unwrap_or_default();
                self.open_input(
                    format!("Edit remote {name}"),
                    Some("Fetch and push URL".into()),
                    &url,
                    "Save",
                    InputPurpose::RemoteUrl { name },
                    vec![],
                    window,
                    cx,
                );
            }
            SettingsAct::RemoveRemote(name) => {
                self.open_confirm(
                    format!("Remove remote {name}?"),
                    "Its remote-tracking branches and configuration are deleted.",
                    "Remove",
                    true,
                    ConfirmPurpose::RemoveRemote(name),
                    window,
                    cx,
                );
            }
            SettingsAct::AddRemote => {
                self.open_input(
                    "Add Remote",
                    Some(
                        "Enter a name and URL, e.g. upstream https://github.com/org/repo.git"
                            .into(),
                    ),
                    "",
                    "Add",
                    InputPurpose::AddRemote,
                    vec![],
                    window,
                    cx,
                );
            }
        }
    }

    pub fn render_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.git_cfg.is_none() && self.repo.is_some() {
            self.load_git_config(window, cx);
        }

        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .w(px(860.))
            .max_w_full()
            .px(px(32.))
            .py(px(28.));

        // ---- appearance
        let font = theme::ui_font();
        page = page.child(
            section("Appearance", "Applies to GitOne on this computer.").child(row(
                "Interface font",
                "Font used for menus, lists and labels. Code and diffs always use JetBrains Mono.",
                dropdown(
                    "font-dd",
                    font.to_string(),
                    false,
                    cx,
                    move |this, pos, cx| {
                        let cur = theme::ui_font();
                        let items = theme::UI_FONTS
                            .iter()
                            .map(|f| {
                                MenuItem::new(*f, Act::SetUiFont(f.to_string()))
                                    .checked(cur.as_ref() == *f)
                            })
                            .collect();
                        this.open_menu(pos, items, cx);
                    },
                ),
            )),
        );

        let Some(st) = &self.git_cfg else {
            return scroll(
                page.child(
                    div()
                        .text_color(theme::text_muted())
                        .child("Open a repository to edit its git configuration."),
                ),
            );
        };

        // ---- identity
        let mut ident = section(
            "Identity",
            "Author used for commits in this repository. Leave a field empty to use the global value shown in grey.",
        );
        for ((key, label), input) in IDENTITY.iter().zip(st.identity.iter()) {
            ident = ident.child(row(
                *label,
                *key,
                div().w(px(320.)).flex().child(input.clone()),
            ));
        }
        ident = ident.child(div().flex().justify_end().pt(px(4.)).child(
            ui::button("save-identity", "Save identity", Btn::Primary).on_click(cx.listener(
                |this, _, w, cx| this.dispatch_settings(SettingsAct::SaveIdentity, w, cx),
            )),
        ));
        page = page.child(ident);

        // ---- behaviour
        let mut behaviour = section(
            "Behaviour",
            "Values set here are written to .git/config and override your global configuration.",
        );
        for (i, (key, desc, options)) in CHOICES.iter().enumerate() {
            let local = st.local(key).map(str::to_string);
            let inherited = st.inherited(key).map(str::to_string);
            let shown = match (&local, &inherited) {
                (Some(v), _) => v.clone(),
                (None, Some(v)) => format!("{v} (global)"),
                (None, None) => "default".to_string(),
            };
            let key_s = key.to_string();
            let control = dropdown(
                ("cfg-dd", i),
                shown,
                local.is_none(),
                cx,
                move |this, pos, cx| {
                    let mut items = vec![MenuItem::header(key_s.clone())];
                    for o in options.iter() {
                        items.push(
                            MenuItem::new(*o, Act::SetConfig(key_s.clone(), Some(o.to_string())))
                                .checked(local.as_deref() == Some(*o)),
                        );
                    }
                    items.push(MenuItem::sep());
                    let hint = inherited
                        .as_ref()
                        .map(|v| format!("global: {v}"))
                        .unwrap_or_else(|| "git default".into());
                    items.push(
                        MenuItem::new(
                            "Not set in this repository",
                            Act::SetConfig(key_s.clone(), None),
                        )
                        .checked(local.is_none())
                        .hint(hint),
                    );
                    this.open_menu(pos, items, cx);
                },
            );
            behaviour = behaviour.child(row(*key, *desc, control));
        }
        page = page.child(behaviour);

        // ---- remotes
        let mut remotes = section(
            "Remotes",
            "Repositories this project fetches from and pushes to.",
        );
        if st.remotes.is_empty() {
            remotes = remotes.child(
                div()
                    .text_color(theme::text_muted())
                    .child("No remotes configured."),
            );
        }
        for (i, (name, url)) in st.remotes.iter().enumerate() {
            let (n1, n2) = (name.clone(), name.clone());
            remotes = remotes.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(theme::panel())
                    .child(
                        div()
                            .w(px(120.))
                            .flex_none()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.))
                            .text_color(theme::text_muted())
                            .child(url.clone()),
                    )
                    .child(ui::link(("remote-edit", i), "Edit").on_click(cx.listener(
                        move |this, _, w, cx| {
                            this.dispatch_settings(SettingsAct::EditRemote(n1.clone()), w, cx)
                        },
                    )))
                    .child(ui::link(("remote-rm", i), "Remove").on_click(cx.listener(
                        move |this, _, w, cx| {
                            this.dispatch_settings(SettingsAct::RemoveRemote(n2.clone()), w, cx)
                        },
                    ))),
            );
        }
        remotes = remotes.child(div().flex().pt(px(4.)).child(
            ui::button("add-remote", "Add remote…", Btn::Default).on_click(
                cx.listener(|this, _, w, cx| this.dispatch_settings(SettingsAct::AddRemote, w, cx)),
            ),
        ));
        page = page.child(remotes);

        // ---- performance
        let cg = st.commit_graph;
        let mut perf = section(
            "Performance",
            "Large repositories (AOSP, the kernel): history is streamed page by page as you scroll.",
        );
        perf = perf.child(row(
            format!("Objects: {}", fmt_count(st.objects)),
            if cg {
                "Commit-graph present: branch containment, path history and ahead/behind are fast."
            } else {
                "No commit-graph. Writing one speeds up “In branches”, path filters and ahead/behind on big histories."
            },
            ui::button("write-cg", if cg { "Rewrite commit-graph" } else { "Write commit-graph" }, if cg { Btn::Default } else { Btn::Primary })
                .on_click(cx.listener(|this, _, w, cx| this.dispatch_settings(SettingsAct::WriteCommitGraph, w, cx))),
        ));
        page = page.child(perf);

        // ---- raw local config
        let mut raw = section(
            "All local entries",
            "Everything in .git/config (git config --local --list).",
        );
        let mut table = div()
            .flex()
            .flex_col()
            .rounded(px(6.))
            .border_1()
            .border_color(theme::border())
            .overflow_hidden();
        for (i, (key, value)) in st.local.iter().enumerate() {
            let editable = st.count(key) == 1;
            let (k1, k2) = (key.clone(), key.clone());
            table = table.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(30.))
                    .px(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(theme::border()))
                    .when(i % 2 == 1, |d| d.bg(theme::panel_alt()))
                    .font_family(theme::MONO_FONT)
                    .text_size(px(12.))
                    .child(
                        div()
                            .w(px(280.))
                            .flex_none()
                            .text_color(theme::blue())
                            .child(key.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(value.clone()),
                    )
                    .when(editable, |d| {
                        d.child(ui::link(("raw-edit", i), "Edit").on_click(cx.listener(
                            move |this, _, w, cx| {
                                this.dispatch_settings(SettingsAct::EditValue(k1.clone()), w, cx)
                            },
                        )))
                    })
                    .child(ui::link(("raw-unset", i), "Unset").on_click(cx.listener(
                        move |this, _, w, cx| {
                            this.dispatch_settings(SettingsAct::Unset(k2.clone()), w, cx)
                        },
                    ))),
            );
        }
        raw = raw.child(table).child(
            div()
                .flex()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    ui::button("add-entry", "Add entry…", Btn::Default).on_click(cx.listener(
                        |this, _, w, cx| this.dispatch_settings(SettingsAct::AddEntry, w, cx),
                    )),
                )
                .child(
                    ui::button("reload-cfg", "Reload", Btn::Default).on_click(cx.listener(
                        |this, _, w, cx| this.dispatch_settings(SettingsAct::Reload, w, cx),
                    )),
                ),
        );
        page = page.child(raw);

        scroll(page)
    }
}

fn scroll(page: gpui::Div) -> AnyElement {
    div()
        .id("settings-page")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .bg(theme::bg())
        .child(div().flex().justify_center().child(page))
        .into_any_element()
}

fn section(title: &'static str, subtitle: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme::text_muted())
                .pb(px(4.))
                .child(subtitle),
        )
}

fn row(
    label: impl Into<SharedString>,
    desc: impl Into<SharedString>,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .min_h(px(40.))
        .border_b_1()
        .border_color(theme::border())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).child(label.into()))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_faint())
                        .child(desc.into()),
                ),
        )
        .child(control)
}

fn dropdown(
    id: impl Into<gpui::ElementId>,
    value: String,
    inherited: bool,
    cx: &mut Context<Workspace>,
    open: impl Fn(&mut Workspace, gpui::Point<gpui::Pixels>, &mut Context<Workspace>) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .w(px(220.))
        .h(px(28.))
        .px(px(10.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme::border_strong())
        .bg(theme::input_bg())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
        .text_size(px(12.))
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(if inherited {
                    theme::text_muted()
                } else {
                    theme::text()
                })
                .child(value),
        )
        .child(ui::icon("icons/chevron-down.svg", 11., theme::text()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let pos = point(ev.position.x - px(180.), ev.position.y + px(16.));
                open(this, pos, cx);
                if let Some(m) = &mut this.menu {
                    m.min_width = 220.;
                }
            }),
        )
}

fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

//! Checkout with a size check: on a huge working tree, switching between
//! distant branches rewrites tens of thousands of files and takes minutes, so
//! the user is told first. Progress is shown in the status bar while it runs.
//!
//! Smart checkout (as in Android Studio / IntelliJ): when git refuses because
//! local changes would be overwritten, the files are listed and the user can
//! stash them, check out and unstash (Smart Checkout), overwrite them (Force
//! Checkout) or stay where they are.

use anyhow::anyhow;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::app::{ConfirmPurpose, Modal, Workspace};
use crate::git::Repo;
use crate::theme;
use crate::ui::{self, Btn};

/// Ask before a checkout that rewrites more files than this.
pub const WARN_FILES: usize = 5000;

#[derive(Clone, Debug)]
pub enum CheckoutKind {
    /// `git switch <branch>`
    Branch(String),
    /// A remote branch: switch to its local branch, creating it when missing.
    Remote {
        remote: String,
        local: String,
        exists: bool,
    },
    /// `git checkout --detach <rev>`
    Detach(String),
    /// `git checkout <anything>` (tag, revision typed by the user)
    Revision(String),
}

impl CheckoutKind {
    fn target(&self) -> String {
        match self {
            CheckoutKind::Branch(b) => b.clone(),
            CheckoutKind::Remote {
                remote,
                local,
                exists,
            } => {
                if *exists {
                    local.clone()
                } else {
                    remote.clone()
                }
            }
            CheckoutKind::Detach(r) | CheckoutKind::Revision(r) => r.clone(),
        }
    }

    /// What the user picked, for messages.
    fn name(&self) -> String {
        match self {
            CheckoutKind::Remote { remote, .. } => remote.clone(),
            CheckoutKind::Detach(r) if r.len() == 40 => r[..7].to_string(),
            _ => self.target(),
        }
    }

    fn label(&self) -> String {
        format!("Checkout {}", self.name())
    }

    /// Runs the checkout. `force` overwrites local changes and untracked files
    /// in the way. A refusal because of local files comes back as [`Blocked`].
    fn run(&self, r: &Repo, force: bool) -> anyhow::Result<String> {
        let f: &[&str] = if force { &["-f"] } else { &[] };
        let args: Vec<&str> = match self {
            CheckoutKind::Branch(b) => [&["switch"], f, &[b.as_str()]].concat(),
            CheckoutKind::Remote {
                remote,
                local,
                exists,
            } => {
                if *exists {
                    [&["switch"], f, &[local.as_str()]].concat()
                } else {
                    [&["switch"], f, &["-c", local, "--track", remote]].concat()
                }
            }
            CheckoutKind::Detach(h) => [&["checkout"], f, &["--detach", h.as_str()]].concat(),
            CheckoutKind::Revision(v) => [&["checkout"], f, &[v.as_str()]].concat(),
        };
        r.run(&args).map_err(|e| match Blocked::parse(&e.to_string()) {
            Some(b) => anyhow::Error::new(b),
            None => e,
        })
    }
}

/// Git refused a checkout because local files would be overwritten.
#[derive(Clone, Debug, Default)]
pub struct Blocked {
    /// Tracked files with local changes.
    pub changed: Vec<String>,
    /// Untracked files the target has too.
    pub untracked: Vec<String>,
    /// git's own message.
    pub message: String,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Blocked {}

impl Blocked {
    /// Reads git's "would be overwritten by checkout" message (git runs with LC_ALL=C).
    pub fn parse(err: &str) -> Option<Blocked> {
        let mut b = Blocked {
            message: err.to_string(),
            ..Default::default()
        };
        // 0: outside a list, 1: changed files, 2: untracked files
        let mut list = 0;
        for line in err.lines() {
            if line.contains("would be overwritten by") {
                list = if line.contains("untracked") { 2 } else { 1 };
            } else if list > 0 && line.starts_with('\t') {
                let path = line.trim().trim_matches('"').to_string();
                if list == 1 {
                    b.changed.push(path);
                } else {
                    b.untracked.push(path);
                }
            } else {
                list = 0;
            }
        }
        (!b.changed.is_empty() || !b.untracked.is_empty()).then_some(b)
    }
}

/// Stashes local changes, checks out, then brings the changes back.
fn smart_checkout(r: &Repo, kind: &CheckoutKind) -> anyhow::Result<String> {
    let name = kind.name();
    crate::git::set_progress("Stashing local changes");
    r.run([
        "stash",
        "push",
        "-m",
        &format!("GitOne smart checkout to {name}"),
    ])?;
    crate::git::set_progress(format!("Checking out {name}"));
    if let Err(e) = kind.run(r, false) {
        let restore = match r.run(["stash", "pop", "--index"]) {
            Ok(_) => "Your local changes were put back.".to_string(),
            Err(_) => "Your local changes are kept in stash@{0}.".to_string(),
        };
        return Err(anyhow!("{e}\n{restore}"));
    }
    crate::git::set_progress("Restoring local changes");
    let popped = match r.run(["stash", "pop", "--index"]) {
        // The staged part could not be restored as staged: bring it back unstaged.
        Err(e) if e.to_string().contains("--index") => r.run(["stash", "pop"]),
        other => other,
    };
    match popped {
        Ok(_) => Ok("local changes restored".into()),
        Err(e) => Err(anyhow!(
            "Checked out {name}, but your local changes conflict with it. Resolve the conflicts; the changes stay in stash@{{0}} until you drop it.\n{e}"
        )),
    }
}

/// Files that differ between HEAD and `target` (what a checkout rewrites).
fn impact(repo: &Repo, target: &str) -> Option<usize> {
    repo.head_hash()?;
    let out = repo
        .run([
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            "HEAD",
            target,
            "--",
        ])
        .ok()?;
    Some(out.split('\0').filter(|p| !p.is_empty()).count())
}

impl Workspace {
    /// Checks out after estimating its size; asks first when it is large.
    pub fn checkout(&mut self, kind: CheckoutKind, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let target = kind.target();
        self.busy = Some(format!("Comparing with {target}"));
        self.busy_since = Some(std::time::Instant::now());
        cx.notify();
        let local_changes = self
            .snap
            .status
            .iter()
            .filter(|f| f.status != crate::git::FileStatus::Untracked)
            .count();
        cx.spawn(async move |this, cx| {
            let n = cx.background_executor().spawn(async move { impact(&repo, &target) }).await;
            this.update(cx, |this, cx| {
                this.busy = None;
                this.busy_since = None;
                match n {
                    Some(n) if n > WARN_FILES => {
                        let keep = if local_changes > 0 {
                            format!(" Your {local_changes} local changes are carried over; if one of them is in the way you can use Smart Checkout.")
                        } else {
                            String::new()
                        };
                        this.menu = None;
                        this.modal = Some(Modal::Confirm {
                            title: kind.label(),
                            message: format!(
                                "This rewrites {n} files in the working tree and can take a while on a large repository. Progress is shown in the status bar.{keep}"
                            ),
                            confirm: "Checkout".into(),
                            danger: false,
                            purpose: ConfirmPurpose::Checkout(kind),
                        });
                        cx.notify();
                    }
                    _ => this.checkout_now(kind, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Checks out; if local changes are in the way, offers smart checkout.
    pub fn checkout_now(&mut self, kind: CheckoutKind, cx: &mut Context<Self>) {
        let label = kind.label();
        let k = kind.clone();
        self.run_git_then(
            label,
            cx,
            move |r| k.run(r, false),
            move |this, res, cx| {
                if let Some(b) = res.as_ref().err().and_then(|e| e.downcast_ref::<Blocked>()) {
                    this.menu = None;
                    this.modal = Some(Modal::SmartCheckout {
                        kind,
                        blocked: b.clone(),
                    });
                    cx.notify();
                }
            },
        );
    }

    /// Stash, checkout, unstash.
    pub fn smart_checkout(&mut self, kind: CheckoutKind, cx: &mut Context<Self>) {
        self.modal = None;
        self.run_git_then(
            format!("Smart checkout {}", kind.name()),
            cx,
            move |r| smart_checkout(r, &kind),
            Self::after_conflicting_op,
        );
    }

    /// Checkout that overwrites the local changes and untracked files in the way.
    pub fn force_checkout(&mut self, kind: CheckoutKind, cx: &mut Context<Self>) {
        self.modal = None;
        self.run_git(format!("Force checkout {}", kind.name()), cx, move |r| {
            kind.run(r, true)
        });
    }

    pub fn render_smart_checkout_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Modal::SmartCheckout { kind, blocked }) = &self.modal else {
            return div().into_any_element();
        };
        let (kind, blocked) = (kind.clone(), blocked.clone());
        let can_smart = blocked.untracked.is_empty();
        let mut list = div()
            .id("smart-checkout-list")
            .flex()
            .flex_col()
            .max_h(px(320.))
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(8.));
        let rows = blocked
            .changed
            .iter()
            .map(|p| (p, false))
            .chain(blocked.untracked.iter().map(|p| (p, true)));
        for (path, untracked) in rows {
            let (name, dir) = ui::split_path(path);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(24.))
                    .px(px(8.))
                    .child(
                        div()
                            .w(px(14.))
                            .flex_none()
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.))
                            .text_color(if untracked { theme::text_faint() } else { theme::text_muted() })
                            .child(if untracked { "?" } else { "M" }),
                    )
                    .child(div().flex_none().text_color(theme::text()).child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .text_color(theme::text_faint())
                            .child(dir),
                    ),
            );
        }
        let n = blocked.changed.len() + blocked.untracked.len();
        let message = if can_smart {
            format!(
                "Your local changes to {n} file{} would be overwritten by checkout. Smart Checkout stashes your changes, checks out {}, and puts them back (you resolve any conflicts). Force Checkout throws them away.",
                if n == 1 { "" } else { "s" },
                kind.name()
            )
        } else {
            format!(
                "Untracked files in the working tree would be overwritten by checkout. Move or delete them, or use Force Checkout to replace them with the files from {}.{}",
                kind.name(),
                if blocked.changed.is_empty() { "" } else { " Force Checkout also throws away the local changes listed." }
            )
        };
        let (k1, k2) = (kind.clone(), kind.clone());
        let mut buttons = div()
            .flex()
            .gap(px(8.))
            .child(
                ui::button("smart-checkout-cancel", "Don't Checkout", Btn::Default)
                    .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
            )
            .child(
                ui::button("smart-checkout-force", "Force Checkout", Btn::Danger)
                    .bg(theme::error_bg())
                    .on_click(cx.listener(move |this, _, _, cx| this.force_checkout(k1.clone(), cx))),
            );
        if can_smart {
            buttons = buttons.child(
                ui::button("smart-checkout-ok", "Smart Checkout", Btn::Primary)
                    .on_click(cx.listener(move |this, _, _, cx| this.smart_checkout(k2.clone(), cx))),
            );
        }
        div()
            .w(px(560.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(20.))
                    .pt(px(18.))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(ui::icon("icons/warning.svg", 14., theme::red()))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("{}: local changes in the way", kind.label())),
                            ),
                    )
                    .child(div().text_color(theme::text_muted()).child(message)),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .px(px(20.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(theme::border())
                    .child(buttons),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Blocked;

    #[test]
    fn parses_changed_and_untracked() {
        let err = "error: Your local changes to the following files would be overwritten by checkout:\n\ta\n\tdir/b.kt\nPlease commit your changes or stash them before you switch branches.\nerror: The following untracked working tree files would be overwritten by checkout:\n\tu\nPlease move or remove them before you switch branches.\nAborting";
        let b = Blocked::parse(err).unwrap();
        assert_eq!(b.changed, ["a", "dir/b.kt"]);
        assert_eq!(b.untracked, ["u"]);
    }

    #[test]
    fn ignores_other_errors() {
        assert!(Blocked::parse("fatal: invalid reference: nope").is_none());
    }
}

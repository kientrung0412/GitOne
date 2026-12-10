//! Checkout with a size check: on a huge working tree, switching between
//! distant branches rewrites tens of thousands of files and takes minutes, so
//! the user is told first. Progress is shown in the status bar while it runs.

use gpui::Context;

use crate::app::{ConfirmPurpose, Modal, Workspace};
use crate::git::Repo;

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

    fn label(&self) -> String {
        let t = match self {
            CheckoutKind::Remote { remote, .. } => remote.clone(),
            CheckoutKind::Detach(r) if r.len() == 40 => r[..7].to_string(),
            _ => self.target(),
        };
        format!("Checkout {t}")
    }

    fn run(&self, r: &Repo) -> anyhow::Result<String> {
        match self {
            CheckoutKind::Branch(b) => r.run(["switch", b]),
            CheckoutKind::Remote {
                remote,
                local,
                exists,
            } => {
                if *exists {
                    r.run(["switch", local])
                } else {
                    r.run(["switch", "-c", local, "--track", remote])
                }
            }
            CheckoutKind::Detach(h) => r.run(["checkout", "--detach", h]),
            CheckoutKind::Revision(v) => r.run(["checkout", v]),
        }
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
                match n {
                    Some(n) if n > WARN_FILES => {
                        let keep = if local_changes > 0 {
                            format!(" Your {local_changes} local changes are carried over (git stops if one of them conflicts).")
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

    pub fn checkout_now(&mut self, kind: CheckoutKind, cx: &mut Context<Self>) {
        let label = kind.label();
        self.run_git(label, cx, move |r| kind.run(r));
    }
}
